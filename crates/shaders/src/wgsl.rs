//! Built-in WGSL shader library and custom `@param` WGSL parser/validator.

use serde::{Deserialize, Serialize};

use crate::params::{MAX_PARAMS, ShaderError, ShaderParam};

const PRESETS_WGSL: &str = include_str!("presets.wgsl");

/// Result of parsing and validating user-authored WGSL source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParsedCustomShader {
    /// Uniform parameters declared via `// @param` pragmas (up to [`MAX_PARAMS`]).
    pub params: Vec<ShaderParam>,
    /// Validated WGSL source text.
    pub source: String,
    /// Detected entry function name (`"shade"` or the `@fragment` function name).
    pub entry_point: String,
}

/// Returns the complete, self-contained WGSL module implementing all 12 built-in presets.
///
/// Every helper is prefixed with `sh_` so this source can be concatenated directly into
/// `crates/canvas`'s shader module without symbol collisions.
pub fn presets_wgsl() -> &'static str {
    PRESETS_WGSL
}

/// Parses `// @param` pragmas and performs structural safety validation on custom WGSL.
///
/// Supported pragma format:
/// `// @param <name> <color|float|vec2|bool> <default> [min] [max] [label...]`
pub fn parse_custom_wgsl(source: &str) -> Result<ParsedCustomShader, ShaderError> {
    if source.trim().is_empty() {
        return Err(ShaderError::WgslSyntax {
            line: 1,
            message: "custom WGSL source is empty".to_owned(),
        });
    }

    let mut params = Vec::new();
    let mut seen_names = Vec::new();

    for (idx, raw_line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let trimmed = raw_line.trim();
        if let Some(rest) = strip_param_pragma(trimmed) {
            let param = parse_param_pragma(rest, line_no)?;
            if seen_names.iter().any(|n: &String| n == &param.name) {
                return Err(ShaderError::InvalidParam {
                    line: line_no,
                    message: format!("duplicate @param name '{}'", param.name),
                });
            }
            if params.len() >= MAX_PARAMS {
                return Err(ShaderError::TooManyParams {
                    count: params.len() + 1,
                    max: MAX_PARAMS,
                });
            }
            seen_names.push(param.name.clone());
            params.push(param);
        }
    }

    let entry_point = validate_wgsl_structure(source)?;

    Ok(ParsedCustomShader {
        params,
        source: source.to_owned(),
        entry_point,
    })
}

fn strip_param_pragma(trimmed: &str) -> Option<&str> {
    let after_slashes = trimmed.strip_prefix("//")?.trim_start();
    after_slashes.strip_prefix("@param").map(str::trim)
}

fn parse_param_pragma(rest: &str, line: usize) -> Result<ShaderParam, ShaderError> {
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    if tokens.len() < 3 {
        return Err(ShaderError::InvalidParam {
            line,
            message: "expected '@param <name> <kind> <default> [min] [max] [label...]'".to_owned(),
        });
    }

    let name = tokens[0];
    if !is_valid_ident(name) {
        return Err(ShaderError::InvalidParam {
            line,
            message: format!("invalid parameter name '{name}'"),
        });
    }

    let kind_raw = tokens[1].to_ascii_lowercase();
    let default_tok = tokens[2];
    let tail = &tokens[3..];

    match kind_raw.as_str() {
        "color" => {
            let rgba = parse_color_default(default_tok, line)?;
            let label = if tail.is_empty() {
                title_case_ident(name)
            } else {
                tail.join(" ")
            };
            Ok(ShaderParam::color(name, &label, rgba))
        }
        "float" => {
            let default = parse_finite_f32(default_tok, line, "float default")?;
            let (min, max, label_tokens) = parse_optional_range(tail, default, 0.0, 1.0, line)?;
            let label = label_from_tokens(name, label_tokens);
            let step = derive_step(min, max);
            Ok(ShaderParam::float(name, &label, default, min, max, step))
        }
        "vec2" => {
            let default = parse_vec2_default(default_tok, line)?;
            let seed = default[0].min(default[1]);
            let (mut min, mut max, label_tokens) =
                parse_optional_range(tail, seed, 0.0, 1.0, line)?;
            if tail.len() < 2 {
                min = min.min(default[0]).min(default[1]);
                max = max.max(default[0]).max(default[1]);
            }
            let label = label_from_tokens(name, label_tokens);
            let step = derive_step(min, max);
            Ok(ShaderParam::vec2(name, &label, default, min, max, step))
        }
        "bool" => {
            let default = match default_tok.to_ascii_lowercase().as_str() {
                "true" | "1" => true,
                "false" | "0" => false,
                _ => {
                    return Err(ShaderError::InvalidParam {
                        line,
                        message: format!(
                            "invalid bool default '{default_tok}' (expected true/false/1/0)"
                        ),
                    });
                }
            };
            let label = label_from_tokens(name, tail);
            Ok(ShaderParam::bool_param(name, &label, default))
        }
        other => Err(ShaderError::InvalidParam {
            line,
            message: format!(
                "unsupported parameter kind '{other}' (expected color, float, vec2, or bool)"
            ),
        }),
    }
}

fn parse_optional_range<'a>(
    tail: &'a [&'a str],
    default: f32,
    fallback_min: f32,
    fallback_max: f32,
    line: usize,
) -> Result<(f32, f32, &'a [&'a str]), ShaderError> {
    if tail.len() >= 2
        && let (Ok(lo), Ok(hi)) = (tail[0].parse::<f32>(), tail[1].parse::<f32>())
        && lo.is_finite()
        && hi.is_finite()
    {
        if lo > hi {
            return Err(ShaderError::InvalidParam {
                line,
                message: format!("min ({lo}) cannot exceed max ({hi})"),
            });
        }
        return Ok((lo, hi, &tail[2..]));
    }
    let lo = fallback_min.min(default);
    let hi = fallback_max.max(default);
    Ok((lo, hi, tail))
}

fn parse_color_default(tok: &str, line: usize) -> Result<[f32; 4], ShaderError> {
    if let Some(hex) = tok.strip_prefix('#') {
        if hex.len() != 6 && hex.len() != 8 {
            return Err(ShaderError::InvalidParam {
                line,
                message: format!("invalid hex color '{tok}' (expected #rrggbb or #rrggbbaa)"),
            });
        }
        let r = parse_hex_byte(&hex[0..2], line, tok)?;
        let g = parse_hex_byte(&hex[2..4], line, tok)?;
        let b = parse_hex_byte(&hex[4..6], line, tok)?;
        let a = if hex.len() == 8 {
            parse_hex_byte(&hex[6..8], line, tok)?
        } else {
            255
        };
        return Ok([
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            f32::from(a) / 255.0,
        ]);
    }

    let parts: Vec<&str> = tok.split(',').collect();
    if parts.len() == 3 || parts.len() == 4 {
        let r = parse_finite_f32(parts[0], line, "color red")?.clamp(0.0, 1.0);
        let g = parse_finite_f32(parts[1], line, "color green")?.clamp(0.0, 1.0);
        let b = parse_finite_f32(parts[2], line, "color blue")?.clamp(0.0, 1.0);
        let a = if parts.len() == 4 {
            parse_finite_f32(parts[3], line, "color alpha")?.clamp(0.0, 1.0)
        } else {
            1.0
        };
        return Ok([r, g, b, a]);
    }

    Err(ShaderError::InvalidParam {
        line,
        message: format!("invalid color default '{tok}' (use #rrggbb or r,g,b[,a])"),
    })
}

fn parse_hex_byte(pair: &str, line: usize, full: &str) -> Result<u8, ShaderError> {
    u8::from_str_radix(pair, 16).map_err(|_| ShaderError::InvalidParam {
        line,
        message: format!("invalid hex color '{full}'"),
    })
}

fn parse_vec2_default(tok: &str, line: usize) -> Result<[f32; 2], ShaderError> {
    let parts: Vec<&str> = tok.split(',').collect();
    if parts.len() != 2 {
        return Err(ShaderError::InvalidParam {
            line,
            message: format!("invalid vec2 default '{tok}' (expected x,y)"),
        });
    }
    let x = parse_finite_f32(parts[0], line, "vec2 x")?;
    let y = parse_finite_f32(parts[1], line, "vec2 y")?;
    Ok([x, y])
}

fn parse_finite_f32(tok: &str, line: usize, what: &str) -> Result<f32, ShaderError> {
    let val = tok.parse::<f32>().map_err(|_| ShaderError::InvalidParam {
        line,
        message: format!("invalid {what} '{tok}'"),
    })?;
    if !val.is_finite() {
        return Err(ShaderError::InvalidParam {
            line,
            message: format!("{what} must be finite"),
        });
    }
    Ok(val)
}

fn derive_step(min: f32, max: f32) -> f32 {
    let span = (max - min).abs();
    if span <= 0.0 {
        return 0.01;
    }
    if span >= 20.0 {
        0.5
    } else if span >= 5.0 {
        0.1
    } else {
        0.01
    }
}

fn label_from_tokens(name: &str, tokens: &[&str]) -> String {
    if tokens.is_empty() {
        title_case_ident(name)
    } else {
        tokens.join(" ")
    }
}

fn title_case_ident(name: &str) -> String {
    name.split('_')
        .filter(|part| !part.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = first.to_uppercase().to_string();
                    out.push_str(chars.as_str());
                    out
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_valid_ident(s: &str) -> bool {
    let mut chars = s.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    (first.is_ascii_alphabetic() || first == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn validate_wgsl_structure(source: &str) -> Result<String, ShaderError> {
    let mut block_comment_depth: usize = 0;
    let mut block_comment_start_line: usize = 1;
    let mut stack: Vec<(char, usize)> = Vec::new();
    let mut cleaned_lines: Vec<(usize, String)> = Vec::new();

    for (idx, line) in source.lines().enumerate() {
        let line_no = idx + 1;
        let bytes = line.as_bytes();
        let mut i = 0;
        let mut code = String::with_capacity(line.len());

        while i < bytes.len() {
            if block_comment_depth > 0 {
                if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                    block_comment_depth += 1;
                    i += 2;
                } else if i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    block_comment_depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }

            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'/' {
                break;
            }
            if i + 1 < bytes.len() && bytes[i] == b'/' && bytes[i + 1] == b'*' {
                block_comment_depth = 1;
                block_comment_start_line = line_no;
                i += 2;
                continue;
            }

            let ch = line[i..].chars().next().unwrap_or(' ');
            match ch {
                '{' | '(' | '[' => stack.push((ch, line_no)),
                '}' | ')' | ']' => {
                    let expected = match ch {
                        '}' => '{',
                        ')' => '(',
                        _ => '[',
                    };
                    match stack.pop() {
                        Some((open, _)) if open == expected => {}
                        Some((open, open_line)) => {
                            return Err(ShaderError::WgslSyntax {
                                line: line_no,
                                message: format!(
                                    "mismatched delimiter '{ch}' for '{open}' opened on line {open_line}"
                                ),
                            });
                        }
                        None => {
                            return Err(ShaderError::WgslSyntax {
                                line: line_no,
                                message: format!("unexpected closing delimiter '{ch}'"),
                            });
                        }
                    }
                }
                _ => {}
            }
            code.push(ch);
            i += ch.len_utf8();
        }

        if let Some(kw) = find_forbidden_loop_keyword(&code) {
            return Err(ShaderError::WgslSyntax {
                line: line_no,
                message: format!(
                    "unbounded '{kw}' loop is forbidden in custom shaders; use a bounded 'for' loop"
                ),
            });
        }
        if !code.trim().is_empty() {
            cleaned_lines.push((line_no, code));
        }
    }

    if block_comment_depth > 0 {
        return Err(ShaderError::WgslSyntax {
            line: block_comment_start_line,
            message: "unclosed '/*' block comment".to_owned(),
        });
    }
    if let Some((open, open_line)) = stack.pop() {
        return Err(ShaderError::WgslSyntax {
            line: open_line,
            message: format!("unclosed delimiter '{open}'"),
        });
    }
    if cleaned_lines.is_empty() {
        return Err(ShaderError::WgslSyntax {
            line: 1,
            message: "custom WGSL body contains no executable code".to_owned(),
        });
    }

    let joined: String = cleaned_lines
        .iter()
        .map(|(_, s)| s.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    if joined.contains("fn shade(") || joined.contains("fn shade (") {
        return Ok("shade".to_owned());
    }
    if let Some(frag_pos) = joined.find("@fragment") {
        let after = &joined[frag_pos + "@fragment".len()..];
        if let Some(fn_pos) = after.find("fn ") {
            let name_src = after[fn_pos + 3..].trim_start();
            let ident: String = name_src
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !ident.is_empty() {
                return Ok(ident);
            }
        }
        return Ok("fs_main".to_owned());
    }

    Err(ShaderError::WgslSyntax {
        line: cleaned_lines[0].0,
        message: "missing entry point: define 'fn shade(uv: vec2<f32>, ...)' or '@fragment'"
            .to_owned(),
    })
}

fn find_forbidden_loop_keyword(code: &str) -> Option<&'static str> {
    let bytes = code.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_alphabetic() || bytes[i] == b'_' {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            let word = &code[start..i];
            if word == "loop" {
                return Some("loop");
            }
            if word == "while" {
                return Some("while");
            }
        } else {
            i += 1;
        }
    }
    None
}

/// Checks whether a parameter list can safely be bound to the fixed uniform array.
pub fn validate_param_count(params: &[ShaderParam]) -> Result<(), ShaderError> {
    if params.len() > MAX_PARAMS {
        return Err(ShaderError::TooManyParams {
            count: params.len(),
            max: MAX_PARAMS,
        });
    }
    Ok(())
}
