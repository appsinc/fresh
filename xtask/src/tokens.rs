//! Generates `crates/ui/src/tokens.rs` from `crates/ui/tokens.css`.
//!
//! The CSS is exported from the Paper file with `get_tokens(format: "tailwind")`
//! and is the source. Nothing is hand-transcribed, because a transcription drifts
//! the first time a token changes and nobody notices until a screen looks wrong.
//!
//! The one piece of real logic: a `-lt` suffix marks the **light twin** of the
//! token without it, so the two become one field on `Palette` resolved by theme
//! rather than two constants a caller picks between. A token with no twin is
//! theme-independent and becomes a plain constant.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

pub(crate) fn generate(root: &Path) -> Result<String, String> {
    let css = std::fs::read_to_string(root.join("crates/ui/tokens.css"))
        .map_err(|e| format!("cannot read crates/ui/tokens.css: {e}"))?;

    let mut vars: BTreeMap<String, String> = BTreeMap::new();
    for line in css.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("--") else {
            continue;
        };
        let Some((name, value)) = rest.split_once(':') else {
            continue;
        };
        let value = value.trim().trim_end_matches(';').trim();
        vars.insert(name.trim().to_owned(), value.to_owned());
    }
    if vars.is_empty() {
        return Err("no tokens found in tokens.css".into());
    }

    let mut out = String::new();
    out.push_str(HEADER);

    // --- colours -----------------------------------------------------------
    // A `-lt` token is the light twin of its base. Pair them; everything else is
    // theme-independent.
    let colors: BTreeMap<&str, &str> = vars
        .iter()
        .filter_map(|(k, v)| k.strip_prefix("color-").map(|k| (k, v.as_str())))
        .collect();

    let mut paired: Vec<(&str, &str, &str)> = Vec::new(); // (field, dark, light)
    let mut solo: Vec<(&str, &str)> = Vec::new();
    for (name, dark) in &colors {
        if name.ends_with("-lt") {
            continue; // handled via its base
        }
        match colors.get(format!("{name}-lt").as_str()) {
            Some(light) => paired.push((name, dark, light)),
            None => solo.push((name, dark)),
        }
    }

    writeln!(
        out,
        "/// Colours that differ between themes. One field, resolved once."
    )
    .unwrap();
    writeln!(out, "///").unwrap();
    writeln!(
        out,
        "/// Callers take a `Palette` and never choose between a dark and a light"
    )
    .unwrap();
    writeln!(
        out,
        "/// constant — that choice is what lets a surface miss a theme."
    )
    .unwrap();
    writeln!(out, "#[derive(Debug, Clone, Copy, PartialEq, Eq)]").unwrap();
    writeln!(out, "pub struct Palette {{").unwrap();
    for (name, _, _) in &paired {
        writeln!(out, "    pub {}: Color,", ident(name)).unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    writeln!(out, "impl Palette {{").unwrap();
    for (label, idx) in [("DARK", 1usize), ("LIGHT", 2usize)] {
        writeln!(out, "    pub const {label}: Self = Self {{").unwrap();
        for entry in &paired {
            let hex = if idx == 1 { entry.1 } else { entry.2 };
            writeln!(out, "        {}: {},", ident(entry.0), color_expr(hex)?).unwrap();
        }
        writeln!(out, "    }};\n").unwrap();
    }
    writeln!(
        out,
        "    /// The only way to get a palette. `dark` comes from the app's theme state,"
    )
    .unwrap();
    writeln!(out, "    /// never from a `cfg` or a guess.").unwrap();
    writeln!(out, "    #[must_use]").unwrap();
    writeln!(out, "    pub const fn new(dark: bool) -> Self {{").unwrap();
    writeln!(
        out,
        "        if dark {{ Self::DARK }} else {{ Self::LIGHT }}"
    )
    .unwrap();
    writeln!(out, "    }}").unwrap();
    writeln!(out, "}}\n").unwrap();

    writeln!(out, "/// Colours that are the same in both themes.").unwrap();
    writeln!(out, "///").unwrap();
    writeln!(
        out,
        "/// Presence colours are deliberately here: a collaborator's colour is their"
    )
    .unwrap();
    writeln!(
        out,
        "/// identity, not chrome, so it must not flip with the theme."
    )
    .unwrap();
    writeln!(out, "pub mod fixed {{").unwrap();
    writeln!(out, "    use super::Color;").unwrap();
    for (name, hex) in &solo {
        writeln!(
            out,
            "    pub const {}: Color = {};",
            konst(name),
            color_expr(hex)?
        )
        .unwrap();
    }
    writeln!(out, "}}\n").unwrap();

    // --- scalar groups -----------------------------------------------------
    for (prefix, module, doc, unit) in [
        ("text-", "text", "Type scale, in points.", Unit::Px),
        ("leading-", "leading", "Line heights, in points.", Unit::Px),
        ("spacing-", "space", "The spacing scale.", Unit::Px),
        ("radius-", "radius", "Corner radii.", Unit::Px),
        (
            "container-",
            "container",
            "Fixed chrome widths and heights.",
            Unit::Px,
        ),
        ("breakpoint-", "breakpoint", "Design breakpoints.", Unit::Px),
        ("tracking-", "tracking", "Letter spacing, in em.", Unit::Em),
        (
            "opacity-",
            "opacity",
            "Opacity levels, 0.0 to 1.0.",
            Unit::Percent,
        ),
        ("font-weight-", "weight", "Font weights.", Unit::Int),
    ] {
        writeln!(out, "/// {doc}").unwrap();
        writeln!(out, "pub mod {module} {{").unwrap();
        for (name, value) in vars.iter().filter(|(k, _)| k.starts_with(prefix)) {
            let short = &name[prefix.len()..];
            match unit.render(value) {
                Some((ty, lit)) => {
                    writeln!(out, "    pub const {}: {ty} = {lit};", konst(short)).unwrap()
                }
                None => return Err(format!("cannot parse `{name}: {value}`")),
            }
        }
        writeln!(out, "}}\n").unwrap();
    }

    // --- font families -----------------------------------------------------
    writeln!(out, "/// Font families.").unwrap();
    writeln!(out, "pub mod font {{").unwrap();
    for (name, value) in vars
        .iter()
        .filter(|(k, _)| matches!(k.as_str(), "font-ui" | "font-mono"))
    {
        let short = name.strip_prefix("font-").unwrap_or(name);
        writeln!(
            out,
            "    pub const {}: &str = {};",
            konst(short),
            value.replace('\'', "\"")
        )
        .unwrap();
    }
    writeln!(out, "}}").unwrap();

    Ok(out)
}

#[derive(Clone, Copy)]
enum Unit {
    Px,
    Em,
    Percent,
    Int,
}

impl Unit {
    fn render(self, raw: &str) -> Option<(&'static str, String)> {
        match self {
            Self::Px => raw
                .strip_suffix("px")?
                .parse::<f32>()
                .ok()
                .map(|v| ("f32", format!("{v:?}"))),
            Self::Em => raw
                .strip_suffix("em")?
                .parse::<f32>()
                .ok()
                .map(|v| ("f32", format!("{v:?}"))),
            Self::Percent => raw
                .strip_suffix('%')?
                .parse::<f32>()
                .ok()
                .map(|v| ("f32", format!("{:?}", v / 100.0))),
            Self::Int => raw.parse::<u16>().ok().map(|v| ("u16", v.to_string())),
        }
    }
}

/// `#RGB`, `#RRGGBB` and `#RRGGBBAA`. Alpha defaults to opaque.
fn color_expr(hex: &str) -> Result<String, String> {
    let h = hex
        .trim()
        .strip_prefix('#')
        .ok_or_else(|| format!("not a hex colour: {hex}"))?;
    let expand = |s: &str| u8::from_str_radix(s, 16).map_err(|_| format!("bad hex: {hex}"));
    let (r, g, b, a) = match h.len() {
        3 => {
            let d: Vec<u8> = h
                .chars()
                .map(|c| expand(&c.to_string()).unwrap_or(0) * 17)
                .collect();
            (d[0], d[1], d[2], 255)
        }
        6 => (expand(&h[0..2])?, expand(&h[2..4])?, expand(&h[4..6])?, 255),
        8 => (
            expand(&h[0..2])?,
            expand(&h[2..4])?,
            expand(&h[4..6])?,
            expand(&h[6..8])?,
        ),
        _ => return Err(format!("unsupported hex length: {hex}")),
    };
    Ok(format!("Color::rgba({r}, {g}, {b}, {a})"))
}

fn ident(name: &str) -> String {
    name.replace('-', "_")
}

/// Rust identifiers cannot start with a digit, and the spacing scale is numeric
/// (`--spacing-1`). Prefix those with `S`, so the scale reads as `space::S4`.
fn konst(name: &str) -> String {
    let base = name.replace('-', "_").to_uppercase();
    if base.starts_with(|c: char| c.is_ascii_digit()) {
        format!("S{base}")
    } else {
        base
    }
}

const HEADER: &str = r#"//! Design tokens. **Generated — do not edit.**
//!
//! Source: `crates/ui/tokens.css`, exported from the Paper file CANVAS with
//! `get_tokens(format: "tailwind")`. Regenerate with `cargo xtask tokens`.
//!
//! Tailwind v4 `@theme` is our variable system (D-032), so this file and the
//! document format share one set of names.

/// 8-bit RGBA. Deliberately not a `rune` type: tokens are data, and keeping them
/// free of the framework means `crates/canvas` could use them without breaking
/// D-006.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    #[must_use]
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Linear `f32` components in 0.0..=1.0, the shape most render APIs want.
    #[must_use]
    pub const fn to_f32(self) -> [f32; 4] {
        [
            self.r as f32 / 255.0,
            self.g as f32 / 255.0,
            self.b as f32 / 255.0,
            self.a as f32 / 255.0,
        ]
    }
}

"#;
