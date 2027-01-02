//! Reverse importer: parse pasted HTML, inline CSS, `<style>` blocks, and
//! Tailwind/JSX snippets into a portable `SnippetTree` ready for CRDT insertion.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use serde::{Deserialize, Serialize};

use crate::css_map::css_decl_to_tailwind;

const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

/// Errors produced when parsing an HTML/CSS/Tailwind snippet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CodegenError {
    EmptyInput,
    UnclosedTag { tag: String },
    UnexpectedClosingTag { tag: String },
    MalformedSyntax(String),
}

impl fmt::Display for CodegenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyInput => write!(f, "snippet input is empty"),
            Self::UnclosedTag { tag } => write!(f, "unclosed tag <{tag}>"),
            Self::UnexpectedClosingTag { tag } => write!(f, "unexpected closing tag </{tag}>"),
            Self::MalformedSyntax(msg) => write!(f, "malformed snippet syntax: {msg}"),
        }
    }
}

impl core::error::Error for CodegenError {}

/// A single imported element or text node ready to be inserted into a Fresh document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetNode {
    pub name: String,
    pub tag: String,
    pub classes: Vec<String>,
    pub text: Option<String>,
    pub children: Vec<SnippetNode>,
}

/// Result of importing an HTML/CSS/Tailwind snippet.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetTree {
    pub nodes: Vec<SnippetNode>,
    pub warnings: Vec<String>,
}

/// Parse an HTML/CSS/Tailwind snippet into a portable `SnippetTree`.
///
/// Supports nested tags, `class` and `className` attributes, inline `style="..."`
/// declarations mapped to Fresh's Tailwind subset, text children, and `<style>`
/// blocks with class and tag selectors.
pub fn import_html_snippet(html: &str) -> Result<SnippetTree, CodegenError> {
    let trimmed = html.trim();
    if trimmed.is_empty() {
        return Err(CodegenError::EmptyInput);
    }

    let mut warnings = Vec::new();
    let mut style_rules: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let cleaned = extract_style_blocks(trimmed, &mut style_rules);

    let mut parser = Parser::new(&cleaned, &style_rules, &mut warnings);
    let nodes = parser.parse_nodes(None)?;

    if nodes.is_empty() {
        return Err(CodegenError::EmptyInput);
    }

    Ok(SnippetTree { nodes, warnings })
}

fn extract_style_blocks(
    input: &str,
    rules: &mut BTreeMap<String, Vec<(String, String)>>,
) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;

    while let Some(start) = find_ascii_ci(rest, "<style") {
        out.push_str(&rest[..start]);
        let after_open = &rest[start..];
        let Some(gt) = after_open.find('>') else {
            break;
        };
        let body_start = &after_open[gt + 1..];
        if let Some(end) = find_ascii_ci(body_start, "</style>") {
            parse_stylesheet(&body_start[..end], rules);
            rest = &body_start[end + "</style>".len()..];
        } else {
            parse_stylesheet(body_start, rules);
            rest = "";
            break;
        }
    }
    out.push_str(rest);
    out
}

fn find_ascii_ci(haystack: &str, needle: &str) -> Option<usize> {
    let h = haystack.as_bytes();
    let n = needle.as_bytes();
    if n.is_empty() || n.len() > h.len() {
        return None;
    }
    for i in 0..=h.len() - n.len() {
        if h[i..i + n.len()]
            .iter()
            .zip(n.iter())
            .all(|(a, b)| a.eq_ignore_ascii_case(b))
        {
            return Some(i);
        }
    }
    None
}

fn parse_stylesheet(css: &str, rules: &mut BTreeMap<String, Vec<(String, String)>>) {
    let stripped = strip_css_comments(css);
    let mut rest = stripped.as_str();
    while let Some(open) = rest.find('{') {
        let selector_part = rest[..open].trim();
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        let body = &after[..close];
        let decls = parse_css_declarations(body);
        if !selector_part.starts_with('@') && !decls.is_empty() {
            for sel in selector_part.split(',') {
                let s = sel.trim();
                if !s.is_empty() {
                    rules
                        .entry(s.to_string())
                        .or_default()
                        .extend(decls.clone());
                }
            }
        }
        rest = &after[close + 1..];
    }
}

fn strip_css_comments(css: &str) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(start) = rest.find("/*") {
        out.push_str(&rest[..start]);
        if let Some(end) = rest[start + 2..].find("*/") {
            rest = &rest[start + 2 + end + 2..];
        } else {
            return out;
        }
    }
    out.push_str(rest);
    out
}

fn parse_css_declarations(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for item in body.split(';') {
        let Some((prop, val)) = item.split_once(':') else {
            continue;
        };
        let p = prop.trim().to_ascii_lowercase();
        let v = val.trim().trim_end_matches("!important").trim().to_string();
        if !p.is_empty() && !v.is_empty() {
            out.push((p, v));
        }
    }
    out
}

struct Parser<'a> {
    src: &'a str,
    pos: usize,
    rules: &'a BTreeMap<String, Vec<(String, String)>>,
    warnings: &'a mut Vec<String>,
}

impl<'a> Parser<'a> {
    fn new(
        src: &'a str,
        rules: &'a BTreeMap<String, Vec<(String, String)>>,
        warnings: &'a mut Vec<String>,
    ) -> Self {
        Self {
            src,
            pos: 0,
            rules,
            warnings,
        }
    }

    fn remaining(&self) -> &'a str {
        &self.src[self.pos..]
    }

    fn parse_nodes(
        &mut self,
        expected_close: Option<&str>,
    ) -> Result<Vec<SnippetNode>, CodegenError> {
        let mut nodes = Vec::new();

        while self.pos < self.src.len() {
            if self.remaining().starts_with("<!--") {
                if let Some(end) = self.remaining().find("-->") {
                    self.pos += end + 3;
                    continue;
                }
                return Err(CodegenError::MalformedSyntax(
                    "unterminated HTML comment".to_string(),
                ));
            }
            if self.remaining().starts_with("{/*") {
                if let Some(end) = self.remaining().find("*/}") {
                    self.pos += end + 3;
                    continue;
                }
                return Err(CodegenError::MalformedSyntax(
                    "unterminated JSX comment".to_string(),
                ));
            }
            if self.remaining().starts_with("<!") {
                if let Some(end) = self.remaining().find('>') {
                    self.pos += end + 1;
                    continue;
                }
                return Err(CodegenError::MalformedSyntax(
                    "unterminated declaration".to_string(),
                ));
            }
            if self.remaining().starts_with("</") {
                let close_tag = self.parse_closing_tag()?;
                if let Some(exp) = expected_close
                    && close_tag.eq_ignore_ascii_case(exp)
                {
                    return Ok(nodes);
                }
                return Err(CodegenError::UnexpectedClosingTag { tag: close_tag });
            }
            if self.remaining().starts_with('<') {
                let node = self.parse_element()?;
                nodes.push(node);
            } else {
                let next_lt = self.remaining().find('<').unwrap_or(self.remaining().len());
                let raw_text = &self.remaining()[..next_lt];
                self.pos += next_lt;
                let text = collapse_text(raw_text);
                if !text.is_empty() {
                    nodes.push(SnippetNode {
                        name: "Text".to_string(),
                        tag: doc::jsx::TEXT_TAG.to_string(),
                        classes: Vec::new(),
                        text: Some(decode_html_entities(&text)),
                        children: Vec::new(),
                    });
                }
            }
        }

        if let Some(exp) = expected_close {
            return Err(CodegenError::UnclosedTag {
                tag: exp.to_string(),
            });
        }
        Ok(nodes)
    }

    fn parse_closing_tag(&mut self) -> Result<String, CodegenError> {
        self.pos += 2; // skip "</"
        let Some(gt) = self.remaining().find('>') else {
            return Err(CodegenError::MalformedSyntax(
                "unterminated closing tag".to_string(),
            ));
        };
        let tag = self.remaining()[..gt].trim().to_string();
        self.pos += gt + 1;
        Ok(tag)
    }

    fn parse_element(&mut self) -> Result<SnippetNode, CodegenError> {
        self.pos += 1; // skip '<'
        self.skip_ws();
        let tag = self.parse_ident();
        if tag.is_empty() {
            return Err(CodegenError::MalformedSyntax(
                "expected tag name after '<'".to_string(),
            ));
        }
        let attrs = self.parse_attributes()?;
        self.skip_ws();

        let self_closing = if self.remaining().starts_with("/>") {
            self.pos += 2;
            true
        } else if self.remaining().starts_with('>') {
            self.pos += 1;
            VOID_ELEMENTS.contains(&tag.to_ascii_lowercase().as_str())
        } else {
            return Err(CodegenError::MalformedSyntax(format!(
                "expected '>' closing start tag <{tag}>"
            )));
        };

        let mut raw_children = if self_closing {
            Vec::new()
        } else {
            self.parse_nodes(Some(&tag))?
        };

        let (classes, name) = self.build_classes_and_name(&tag, &attrs);

        // Collapse a single plain text child into `node.text` for ergonomics.
        let text = if raw_children.len() == 1
            && raw_children[0].tag == doc::jsx::TEXT_TAG
            && raw_children[0].classes.is_empty()
        {
            raw_children.pop().and_then(|c| c.text)
        } else {
            None
        };

        Ok(SnippetNode {
            name,
            tag,
            classes,
            text,
            children: raw_children,
        })
    }

    fn parse_attributes(&mut self) -> Result<Vec<(String, String)>, CodegenError> {
        let mut attrs = Vec::new();
        loop {
            self.skip_ws();
            if self.pos >= self.src.len()
                || self.remaining().starts_with('>')
                || self.remaining().starts_with("/>")
            {
                break;
            }
            let name = self.parse_ident();
            if name.is_empty() {
                return Err(CodegenError::MalformedSyntax(
                    "unexpected character in tag attribute list".to_string(),
                ));
            }
            self.skip_ws();
            if self.remaining().starts_with('=') {
                self.pos += 1;
                self.skip_ws();
                let value = self.parse_attr_value()?;
                attrs.push((name, value));
            } else {
                attrs.push((name, "true".to_string()));
            }
        }
        Ok(attrs)
    }

    fn parse_attr_value(&mut self) -> Result<String, CodegenError> {
        let rem = self.remaining();
        let Some(first) = rem.chars().next() else {
            return Err(CodegenError::MalformedSyntax(
                "missing attribute value".to_string(),
            ));
        };
        if first == '"' || first == '\'' {
            self.pos += 1;
            let start = self.pos;
            while self.pos < self.src.len() {
                if self.remaining().starts_with(first) {
                    let val = &self.src[start..self.pos];
                    self.pos += 1;
                    return Ok(decode_html_entities(val));
                }
                self.pos += self.remaining().chars().next().map_or(1, char::len_utf8);
            }
            return Err(CodegenError::MalformedSyntax(
                "unterminated quoted attribute value".to_string(),
            ));
        }
        if first == '{' {
            let mut depth = 0usize;
            let start = self.pos;
            while self.pos < self.src.len() {
                let ch = self.remaining().chars().next().unwrap_or('}');
                if ch == '{' {
                    depth += 1;
                } else if ch == '}' {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        self.pos += 1;
                        let raw = self.src[start + 1..self.pos - 1].trim();
                        return Ok(raw.trim_matches(|c| c == '"' || c == '\'').to_string());
                    }
                }
                self.pos += ch.len_utf8();
            }
            return Err(CodegenError::MalformedSyntax(
                "unterminated JSX expression attribute".to_string(),
            ));
        }
        let end = rem
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .unwrap_or(rem.len());
        let val = &rem[..end];
        self.pos += end;
        Ok(val.to_string())
    }

    fn build_classes_and_name(
        &mut self,
        tag: &str,
        attrs: &[(String, String)],
    ) -> (Vec<String>, String) {
        let mut classes = Vec::new();
        let mut css_decls: Vec<(String, String)> = Vec::new();
        let mut matched_rule_name: Option<String> = None;

        // Tag selector rules from `<style>`
        if let Some(tag_rules) = self.rules.get(&tag.to_ascii_lowercase()) {
            css_decls.extend(tag_rules.iter().cloned());
        }

        // `class` / `className`
        for (k, v) in attrs {
            if k == "class" || k == "className" {
                for tok in v.split_whitespace() {
                    let dot = format!(".{tok}");
                    if let Some(rule_decls) = self.rules.get(&dot) {
                        if matched_rule_name.is_none() {
                            matched_rule_name = Some(tok.to_string());
                        }
                        css_decls.extend(rule_decls.iter().cloned());
                    } else {
                        push_unique(&mut classes, tok.to_string());
                    }
                }
            }
        }

        // Inline `style="..."` overrides `<style>` rules.
        for (k, v) in attrs {
            if k == "style" {
                css_decls.extend(parse_css_declarations(v));
            }
        }

        for (prop, val) in css_decls {
            let mapped = css_decl_to_tailwind(&prop, &val);
            if mapped.is_empty() {
                self.warnings
                    .push(format!("unmapped CSS declaration '{prop}: {val}'"));
            } else {
                for cls in mapped {
                    push_unique(&mut classes, cls);
                }
            }
        }

        let name = attrs
            .iter()
            .find(|(k, _)| matches!(k.as_str(), "data-name" | "aria-label" | "id"))
            .map(|(_, v)| v.clone())
            .or(matched_rule_name)
            .unwrap_or_else(|| capitalize_first(tag));

        (classes, name)
    }

    fn parse_ident(&mut self) -> String {
        let start = self.pos;
        while let Some(ch) = self.remaining().chars().next() {
            if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | ':' | '.') {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
        self.src[start..self.pos].to_string()
    }

    fn skip_ws(&mut self) {
        while let Some(ch) = self.remaining().chars().next() {
            if ch.is_whitespace() {
                self.pos += ch.len_utf8();
            } else {
                break;
            }
        }
    }
}

fn push_unique(list: &mut Vec<String>, item: String) {
    if !list.contains(&item) {
        list.push(item);
    }
}

fn collapse_text(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn decode_html_entities(s: &str) -> String {
    s.replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
        None => "Element".to_string(),
    }
}
