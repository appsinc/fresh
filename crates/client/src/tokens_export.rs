//! Token export: CSS custom properties, Tailwind v4 `@theme`, and Tailwind config (0049).
//!
//! Pure Rust, three-target safe (native, browser wasm, Workers wasm). Every
//! export is sorted deterministically by namespace prefix and token name so
//! repeated exports produce identical bytes regardless of insertion order.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use doc::theme::{Namespace, Theme};

/// Export a theme as CSS custom properties under `:root`.
///
/// Tokens whose name ends with `-dark` (and have a non-empty base name) are
/// separated out and emitted under both `@media (prefers-color-scheme: dark)`
/// and `[data-theme="dark"]` using the base property name.
#[must_use]
pub fn to_css_variables(theme: &Theme) -> String {
    let mut light: Vec<(String, &str)> = Vec::new();
    let mut dark: Vec<(String, &str)> = Vec::new();

    for (ns, token, value) in sorted_tokens(theme) {
        if let Some(base) = token.strip_suffix("-dark").filter(|b| !b.is_empty()) {
            dark.push((Theme::property(ns, base), value));
        } else {
            light.push((Theme::property(ns, token), value));
        }
    }

    if light.is_empty() && dark.is_empty() {
        return String::from(":root {}\n");
    }

    let mut out = String::new();
    out.push_str(":root {");
    if light.is_empty() {
        out.push_str("}\n");
    } else {
        out.push('\n');
        for (prop, value) in &light {
            out.push_str("  ");
            out.push_str(prop);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("}\n");
    }

    if !dark.is_empty() {
        out.push_str("\n@media (prefers-color-scheme: dark) {\n  :root {\n");
        for (prop, value) in &dark {
            out.push_str("    ");
            out.push_str(prop);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("  }\n}\n");

        out.push_str("\n[data-theme=\"dark\"] {\n");
        for (prop, value) in &dark {
            out.push_str("  ");
            out.push_str(prop);
            out.push_str(": ");
            out.push_str(value);
            out.push_str(";\n");
        }
        out.push_str("}\n");
    }

    out
}

/// Export a theme as a Tailwind v4 `@theme { ... }` block.
#[must_use]
pub fn to_tailwind_v4(theme: &Theme) -> String {
    let mut out = String::from("@theme {\n");
    for (ns, token, value) in sorted_tokens(theme) {
        out.push_str("  ");
        out.push_str(&Theme::property(ns, token));
        out.push_str(": ");
        out.push_str(value);
        out.push_str(";\n");
    }
    out.push_str("}\n");
    out
}

/// Export a theme as a Tailwind JS config (`export default { theme: { extend: { ... } } };`).
#[must_use]
pub fn to_tailwind_config(theme: &Theme) -> String {
    let mut groups: BTreeMap<&'static str, BTreeMap<&str, &str>> = BTreeMap::new();
    for (ns, token, value) in sorted_tokens(theme) {
        groups
            .entry(tailwind_section(ns))
            .or_default()
            .insert(token, value);
    }

    if groups.is_empty() {
        return String::from("export default {\n  theme: {\n    extend: {},\n  },\n};\n");
    }

    let mut out = String::from("export default {\n  theme: {\n    extend: {\n");
    for (section, entries) in groups {
        out.push_str(&format!("      {section}: {{\n"));
        for (token, value) in entries {
            out.push_str("        ");
            out.push_str(&js_string(token));
            out.push_str(": ");
            out.push_str(&js_string(value));
            out.push_str(",\n");
        }
        out.push_str("      },\n");
    }
    out.push_str("    },\n  },\n};\n");
    out
}

fn sorted_tokens(theme: &Theme) -> Vec<(Namespace, &str, &str)> {
    let mut tokens = theme.tokens();
    tokens.sort_by(|a, b| a.0.prefix().cmp(b.0.prefix()).then(a.1.cmp(b.1)));
    tokens
}

const fn tailwind_section(ns: Namespace) -> &'static str {
    match ns {
        Namespace::Color => "colors",
        Namespace::Spacing => "spacing",
        Namespace::Text => "fontSize",
        Namespace::Font => "fontFamily",
        Namespace::FontWeight => "fontWeight",
        Namespace::Tracking => "letterSpacing",
        Namespace::Leading => "lineHeight",
        Namespace::Radius => "borderRadius",
        Namespace::Shadow => "boxShadow",
        Namespace::InsetShadow => "insetBoxShadow",
        Namespace::DropShadow => "dropShadow",
        Namespace::Blur => "blur",
        Namespace::Breakpoint => "screens",
        Namespace::Container => "containers",
        Namespace::Aspect => "aspectRatio",
        Namespace::Ease => "transitionTimingFunction",
    }
}

fn js_string(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 2);
    out.push('"');
    for ch in input.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn empty_theme_exports_valid_empty_blocks() {
        let theme = Theme::default();
        assert_eq!(to_css_variables(&theme), ":root {}\n");
        assert_eq!(to_tailwind_v4(&theme), "@theme {\n}\n");
        assert_eq!(
            to_tailwind_config(&theme),
            "export default {\n  theme: {\n    extend: {},\n  },\n};\n"
        );
    }

    #[test]
    fn exports_are_deterministic_regardless_of_insertion_order() {
        let mut a = Theme::default();
        a.set(Namespace::Spacing, "4", "16px");
        a.set(Namespace::Color, "ink", "#11181C");
        a.set(Namespace::Radius, "md", "8px");
        a.set(Namespace::Color, "accent", "#006FEE");

        let mut b = Theme::default();
        b.set(Namespace::Color, "accent", "#006FEE");
        b.set(Namespace::Radius, "md", "8px");
        b.set(Namespace::Color, "ink", "#11181C");
        b.set(Namespace::Spacing, "4", "16px");

        assert_eq!(to_css_variables(&a), to_css_variables(&b));
        assert_eq!(to_tailwind_v4(&a), to_tailwind_v4(&b));
        assert_eq!(to_tailwind_config(&a), to_tailwind_config(&b));
    }

    #[test]
    fn dark_tokens_split_into_media_and_data_theme_blocks() {
        let mut theme = Theme::default();
        theme.set(Namespace::Color, "surface", "#FFFFFF");
        theme.set(Namespace::Color, "surface-dark", "#11181C");
        theme.set(Namespace::Color, "dark", "#09090B");

        let css = to_css_variables(&theme);
        assert_eq!(
            css,
            ":root {\n  --color-dark: #09090B;\n  --color-surface: #FFFFFF;\n}\n\n\
@media (prefers-color-scheme: dark) {\n  :root {\n    --color-surface: #11181C;\n  }\n}\n\n\
[data-theme=\"dark\"] {\n  --color-surface: #11181C;\n}\n"
        );
    }

    #[test]
    fn multiple_namespaces_export_sorted_for_all_formats() {
        let mut theme = Theme::default();
        theme.set(Namespace::Text, "sm", "14px");
        theme.set(
            Namespace::Font,
            "sans",
            "Inter, \"Helvetica Neue\", sans-serif",
        );
        theme.set(Namespace::FontWeight, "bold", "700");
        theme.set(Namespace::Color, "accent", "#006FEE");
        theme.set(Namespace::Spacing, "2", "8px");
        theme.set(Namespace::Radius, "lg", "12px");

        let v4 = to_tailwind_v4(&theme);
        assert_eq!(
            v4,
            concat!(
                "@theme {\n",
                "  --color-accent: #006FEE;\n",
                "  --font-sans: Inter, \"Helvetica Neue\", sans-serif;\n",
                "  --font-weight-bold: 700;\n",
                "  --radius-lg: 12px;\n",
                "  --spacing-2: 8px;\n",
                "  --text-sm: 14px;\n",
                "}\n",
            )
        );

        let config = to_tailwind_config(&theme);
        assert!(config.contains("borderRadius: {\n        \"lg\": \"12px\",\n      },"));
        assert!(config.contains("colors: {\n        \"accent\": \"#006FEE\",\n      },"));
        assert!(config.contains(
            "fontFamily: {\n        \"sans\": \"Inter, \\\"Helvetica Neue\\\", sans-serif\",\n      },"
        ));
        assert!(config.contains("fontSize: {\n        \"sm\": \"14px\",\n      },"));
        assert!(config.contains("fontWeight: {\n        \"bold\": \"700\",\n      },"));
        assert!(config.contains("spacing: {\n        \"2\": \"8px\",\n      },"));
    }

    #[test]
    fn only_dark_tokens_produces_valid_empty_root_plus_dark_overrides() {
        let mut theme = Theme::default();
        theme.set(Namespace::Color, "bg-dark", "#000000");
        let css = to_css_variables(&theme);
        assert!(css.starts_with(":root {}\n\n@media (prefers-color-scheme: dark) {"));
        assert!(css.contains("[data-theme=\"dark\"] {\n  --color-bg: #000000;\n}"));
    }
}
