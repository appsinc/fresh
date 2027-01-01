//! Prototyping interaction metadata (0048, `docs/specs/0004-document-format.md`).
//!
//! Stored on nodes as `prop:interactions` (printed as `data-interactions`) and
//! `prop:fixed` (printed as `data-fixed="true"`). Follows the exact D-103
//! convention established by [`crate::chrome`]: lenient on read so one typo in
//! hand-edited JSX does not destroy sibling entries, strict on write through
//! [`validate`] so dead targets and unsafe URL schemes never enter a document.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

/// The property name interactions live under on a node (after `prop:`).
pub const INTERACTIONS_PROP: &str = "interactions";
/// The property name fixed-position presentation state lives under (after `prop:`).
pub const FIXED_PROP: &str = "fixed";
/// Maximum allowed transition duration in milliseconds.
pub const MAX_DURATION_MS: u16 = 2000;
/// Default duration when a transition is animated (`dissolve` or `slide`).
pub const DEFAULT_DURATION_MS: u16 = 200;

/// What initiates an interaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trigger {
    Click,
    Hover,
    Press,
    Key(String),
}

/// What happens when an interaction fires.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Navigate(u64),
    Overlay(u64),
    Close,
    Back,
    Url(String),
}

/// Visual transition between frames or overlays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Transition {
    #[default]
    None,
    Dissolve,
    Slide,
}

/// Anchor position for an overlay frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OverlayPos {
    #[default]
    Center,
    Top,
    Bottom,
    Left,
    Right,
}

/// One declarative interaction attached to a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interaction {
    pub trigger: Trigger,
    pub action: Action,
    pub transition: Transition,
    pub duration_ms: u16,
    pub pos: OverlayPos,
    pub scrim: bool,
    pub close_outside: bool,
}

impl Interaction {
    /// Create an interaction with documented defaults.
    #[must_use]
    pub const fn new(trigger: Trigger, action: Action) -> Self {
        Self {
            trigger,
            action,
            transition: Transition::None,
            duration_ms: 0,
            pos: OverlayPos::Center,
            scrim: true,
            close_outside: true,
        }
    }

    /// The target frame node id if this action targets a frame.
    #[must_use]
    pub const fn target(&self) -> Option<u64> {
        match self.action {
            Action::Navigate(id) | Action::Overlay(id) => Some(id),
            Action::Close | Action::Back | Action::Url(_) => None,
        }
    }
}

/// Why an authored interaction was refused.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtoError {
    EmptyKey,
    InvalidKey,
    InvalidTarget,
    UnsafeUrl,
    InvalidDuration(u16),
}

impl fmt::Display for ProtoError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyKey => f.write_str("key trigger cannot be empty"),
            Self::InvalidKey => f.write_str("key trigger cannot contain whitespace or ';'"),
            Self::InvalidTarget => f.write_str("target frame id must be greater than 0"),
            Self::UnsafeUrl => f.write_str("URL must use https://, mailto:, /, #, or ."),
            Self::InvalidDuration(ms) => {
                write!(f, "duration {ms}ms exceeds maximum {MAX_DURATION_MS}ms")
            }
        }
    }
}

/// Only non-executable URL schemes are admitted (`https://`, `mailto:`, `/`, `#`, `.`).
#[must_use]
pub fn is_safe_url(value: &str) -> bool {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().any(|c| c.is_whitespace() || c == ';') {
        return false;
    }
    let lowered = trimmed.to_ascii_lowercase();
    trimmed.starts_with('/')
        || trimmed.starts_with('#')
        || trimmed.starts_with('.')
        || lowered.starts_with("https://")
        || lowered.starts_with("mailto:")
}

/// Strictly validate an authored interaction before writing it to a document.
pub fn validate(interaction: &Interaction) -> Result<(), ProtoError> {
    if let Trigger::Key(ref key) = interaction.trigger {
        if key.is_empty() {
            return Err(ProtoError::EmptyKey);
        }
        if key.chars().any(|c| c.is_whitespace() || c == ';') {
            return Err(ProtoError::InvalidKey);
        }
    }
    match &interaction.action {
        Action::Navigate(0) | Action::Overlay(0) => return Err(ProtoError::InvalidTarget),
        Action::Url(url) if !is_safe_url(url) => return Err(ProtoError::UnsafeUrl),
        _ => {}
    }
    if interaction.duration_ms > MAX_DURATION_MS {
        return Err(ProtoError::InvalidDuration(interaction.duration_ms));
    }
    Ok(())
}

/// Parse a `prop:interactions` value. Lenient: malformed entries are skipped,
/// unreadable optional fields take defaults, durations clamp, never panics.
#[must_use]
pub fn parse(value: &str) -> Vec<Interaction> {
    value.split(';').filter_map(parse_entry).collect()
}

fn parse_entry(entry: &str) -> Option<Interaction> {
    let mut trigger: Option<Trigger> = None;
    let mut action: Option<Action> = None;
    let mut transition = Transition::None;
    let mut duration_ms: Option<u16> = None;
    let mut pos = OverlayPos::Center;
    let mut scrim = true;
    let mut close_outside = true;

    for token in entry.split_whitespace() {
        let Some((key, val)) = token.split_once(':') else {
            continue;
        };
        match key {
            "trigger" => {
                trigger = match val {
                    "click" => Some(Trigger::Click),
                    "hover" => Some(Trigger::Hover),
                    "press" => Some(Trigger::Press),
                    other => other
                        .strip_prefix("key:")
                        .filter(|k| !k.is_empty() && !k.contains(';'))
                        .map(|k| Trigger::Key(k.to_string())),
                };
            }
            "action" => {
                action = match val {
                    "close" => Some(Action::Close),
                    "back" => Some(Action::Back),
                    other => {
                        if let Some(id) = other.strip_prefix("navigate:") {
                            id.parse::<u64>()
                                .ok()
                                .filter(|n| *n > 0)
                                .map(Action::Navigate)
                        } else if let Some(id) = other.strip_prefix("overlay:") {
                            id.parse::<u64>()
                                .ok()
                                .filter(|n| *n > 0)
                                .map(Action::Overlay)
                        } else if let Some(url) = other.strip_prefix("url:") {
                            is_safe_url(url).then(|| Action::Url(url.trim().to_string()))
                        } else {
                            None
                        }
                    }
                };
            }
            "transition" => {
                transition = match val {
                    "dissolve" => Transition::Dissolve,
                    "slide" => Transition::Slide,
                    _ => Transition::None,
                };
            }
            "duration" => {
                if let Ok(raw) = val.parse::<u64>() {
                    duration_ms = Some(raw.min(u64::from(MAX_DURATION_MS)) as u16);
                }
            }
            "pos" => {
                pos = match val {
                    "top" => OverlayPos::Top,
                    "bottom" => OverlayPos::Bottom,
                    "left" => OverlayPos::Left,
                    "right" => OverlayPos::Right,
                    _ => OverlayPos::Center,
                };
            }
            "scrim" => match val {
                "false" => scrim = false,
                "true" => scrim = true,
                _ => {}
            },
            "outside" => match val {
                "false" => close_outside = false,
                "true" => close_outside = true,
                _ => {}
            },
            _ => {}
        }
    }

    let trigger = trigger?;
    let action = action?;
    let default_dur = match transition {
        Transition::None => 0,
        Transition::Dissolve | Transition::Slide => DEFAULT_DURATION_MS,
    };
    let duration_ms = match transition {
        Transition::None => 0,
        Transition::Dissolve | Transition::Slide => duration_ms.unwrap_or(default_dur),
    };
    Some(Interaction {
        trigger,
        action,
        transition,
        duration_ms,
        pos,
        scrim,
        close_outside,
    })
}

/// Canonical serialisation of one or more interactions, joined by `; `.
#[must_use]
pub fn print(interactions: &[Interaction]) -> String {
    let items: Vec<String> = interactions.iter().map(print_one).collect();
    items.join("; ")
}

fn print_one(i: &Interaction) -> String {
    let mut parts: Vec<String> = Vec::new();
    match &i.trigger {
        Trigger::Click => parts.push("trigger:click".to_string()),
        Trigger::Hover => parts.push("trigger:hover".to_string()),
        Trigger::Press => parts.push("trigger:press".to_string()),
        Trigger::Key(k) => parts.push(format!("trigger:key:{k}")),
    }
    match &i.action {
        Action::Navigate(id) => parts.push(format!("action:navigate:{id}")),
        Action::Overlay(id) => parts.push(format!("action:overlay:{id}")),
        Action::Close => parts.push("action:close".to_string()),
        Action::Back => parts.push("action:back".to_string()),
        Action::Url(u) => parts.push(format!("action:url:{u}")),
    }
    match i.transition {
        Transition::None => {}
        Transition::Dissolve => {
            parts.push("transition:dissolve".to_string());
            let dur = i.duration_ms.min(MAX_DURATION_MS);
            if dur != DEFAULT_DURATION_MS {
                parts.push(format!("duration:{dur}"));
            }
        }
        Transition::Slide => {
            parts.push("transition:slide".to_string());
            let dur = i.duration_ms.min(MAX_DURATION_MS);
            if dur != DEFAULT_DURATION_MS {
                parts.push(format!("duration:{dur}"));
            }
        }
    }
    if matches!(i.action, Action::Overlay(_)) {
        match i.pos {
            OverlayPos::Center => {}
            OverlayPos::Top => parts.push("pos:top".to_string()),
            OverlayPos::Bottom => parts.push("pos:bottom".to_string()),
            OverlayPos::Left => parts.push("pos:left".to_string()),
            OverlayPos::Right => parts.push("pos:right".to_string()),
        }
        if !i.scrim {
            parts.push("scrim:false".to_string());
        }
        if !i.close_outside {
            parts.push("outside:false".to_string());
        }
    }
    parts.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    #[cfg(target_arch = "wasm32")]
    use wasm_bindgen_test::wasm_bindgen_test as test;

    #[test]
    fn round_trips_every_spec_example() {
        let cases = [
            "trigger:click action:navigate:42 transition:dissolve",
            "trigger:click action:overlay:99 transition:slide duration:250 pos:top scrim:false outside:false",
            "trigger:hover action:navigate:42",
            "trigger:key:Enter action:close",
            "trigger:press action:url:https://freshdesign.ai",
        ];
        for raw in cases {
            let parsed = parse(raw);
            assert_eq!(parsed.len(), 1, "{raw}");
            let printed = print(&parsed);
            assert_eq!(parse(&printed), parsed, "{raw} -> {printed}");
            assert_eq!(print(&parse(&printed)), printed, "idempotent print");
        }
    }

    #[test]
    fn multiple_entries_and_junk_skip_cleanly() {
        let raw = "bogus; trigger:click action:navigate:7; trigger:click action:url:javascript:alert(1); trigger:key:Escape action:back";
        let parsed = parse(raw);
        assert_eq!(
            parsed,
            vec![
                Interaction::new(Trigger::Click, Action::Navigate(7)),
                Interaction::new(Trigger::Key("Escape".to_string()), Action::Back),
            ]
        );
    }

    #[test]
    fn validate_refuses_bad_targets_keys_urls_and_durations() {
        assert_eq!(
            validate(&Interaction::new(Trigger::Click, Action::Navigate(0))),
            Err(ProtoError::InvalidTarget)
        );
        assert_eq!(
            validate(&Interaction::new(
                Trigger::Click,
                Action::Url("javascript:alert(1)".to_string())
            )),
            Err(ProtoError::UnsafeUrl)
        );
        assert_eq!(
            validate(&Interaction::new(
                Trigger::Key(String::new()),
                Action::Close
            )),
            Err(ProtoError::EmptyKey)
        );
        let mut slow = Interaction::new(Trigger::Click, Action::Navigate(1));
        slow.transition = Transition::Dissolve;
        slow.duration_ms = 5000;
        assert_eq!(validate(&slow), Err(ProtoError::InvalidDuration(5000)));
    }

    #[test]
    fn canonical_print_is_idempotent_and_omits_defaults() {
        let mut dissolve_default = Interaction::new(Trigger::Click, Action::Navigate(42));
        dissolve_default.transition = Transition::Dissolve;
        dissolve_default.duration_ms = DEFAULT_DURATION_MS;
        assert_eq!(
            print(&[dissolve_default.clone()]),
            "trigger:click action:navigate:42 transition:dissolve"
        );

        let mut overlay = Interaction::new(Trigger::Click, Action::Overlay(99));
        overlay.transition = Transition::Slide;
        overlay.duration_ms = 350;
        overlay.pos = OverlayPos::Bottom;
        overlay.scrim = false;
        overlay.close_outside = false;

        let all = [
            dissolve_default,
            overlay,
            Interaction::new(Trigger::Hover, Action::Back),
            Interaction::new(Trigger::Press, Action::Close),
            Interaction::new(
                Trigger::Key("k".to_string()),
                Action::Url("https://freshdesign.ai".to_string()),
            ),
        ];
        let printed = print(&all);
        let parsed = parse(&printed);
        assert_eq!(parsed, all);
        assert_eq!(print(&parsed), printed);
        assert!(printed.contains("; "));
    }

    #[test]
    fn overlay_only_fields_are_omitted_for_non_overlay_actions() {
        let mut nav = Interaction::new(Trigger::Click, Action::Navigate(5));
        nav.pos = OverlayPos::Top;
        nav.scrim = false;
        nav.close_outside = false;
        let printed = print(&[nav]);
        assert_eq!(printed, "trigger:click action:navigate:5");
        assert!(!printed.contains("pos:"));
        assert!(!printed.contains("scrim:"));
        assert!(!printed.contains("outside:"));

        let from_dirty =
            parse("trigger:click action:navigate:5 pos:left scrim:false outside:false");
        assert_eq!(print(&from_dirty), "trigger:click action:navigate:5");

        let close = parse("trigger:key:Escape action:close pos:bottom scrim:false outside:false");
        assert_eq!(print(&close), "trigger:key:Escape action:close");
    }

    #[test]
    fn duration_clamps_on_read_and_print_and_resets_for_none() {
        let parsed = parse("trigger:click action:navigate:3 transition:dissolve duration:9999");
        assert_eq!(parsed[0].duration_ms, MAX_DURATION_MS);
        assert_eq!(
            print(&parsed),
            "trigger:click action:navigate:3 transition:dissolve duration:2000"
        );

        let none_dur = parse("trigger:click action:navigate:3 transition:none duration:500");
        assert_eq!(none_dur[0].duration_ms, 0);
        assert_eq!(print(&none_dur), "trigger:click action:navigate:3");

        let zero_dissolve = parse("trigger:click action:navigate:3 transition:dissolve duration:0");
        assert_eq!(zero_dissolve[0].duration_ms, 0);
        assert_eq!(
            print(&zero_dissolve),
            "trigger:click action:navigate:3 transition:dissolve duration:0"
        );

        let mut over = Interaction::new(Trigger::Click, Action::Navigate(3));
        over.transition = Transition::Slide;
        over.duration_ms = 5000;
        assert_eq!(
            print(&[over]),
            "trigger:click action:navigate:3 transition:slide duration:2000"
        );
    }

    #[test]
    fn safe_url_rejects_unsafe_and_accepts_allowed_schemes() {
        for bad in [
            "",
            "   ",
            "javascript:alert(1)",
            "JAVASCRIPT:void(0)",
            "data:text/html,<h1>x</h1>",
            "DATA:image/svg+xml,x",
            "http://example.com",
            "vbscript:msgbox(1)",
            "https://example.com/a b",
            "https://example.com/a;b",
            "ftp://example.com/file",
        ] {
            assert!(!is_safe_url(bad), "expected reject for {bad:?}");
            let interaction = Interaction::new(Trigger::Click, Action::Url(bad.to_string()));
            assert_eq!(
                validate(&interaction),
                Err(ProtoError::UnsafeUrl),
                "{bad:?}"
            );
        }

        for good in [
            "https://freshdesign.ai",
            "HTTPS://freshdesign.ai/docs",
            "mailto:hi@freshdesign.ai",
            "MAILTO:hi@freshdesign.ai",
            "/pricing",
            "#features",
            "./next",
            "../back",
        ] {
            assert!(is_safe_url(good), "expected accept for {good:?}");
            let interaction = Interaction::new(Trigger::Click, Action::Url(good.to_string()));
            assert_eq!(validate(&interaction), Ok(()), "{good:?}");
        }

        assert_eq!(
            validate(&Interaction::new(
                Trigger::Key("a b".to_string()),
                Action::Close
            )),
            Err(ProtoError::InvalidKey)
        );
        assert_eq!(
            validate(&Interaction::new(
                Trigger::Key("a;b".to_string()),
                Action::Close
            )),
            Err(ProtoError::InvalidKey)
        );
    }

    #[test]
    fn deterministic_fuzz_never_panics_and_output_validates() {
        let alphabet: &[&str] = &[
            "trigger:",
            "action:",
            "transition:",
            "duration:",
            "pos:",
            "scrim:",
            "outside:",
            "click",
            "hover",
            "press",
            "key:",
            "navigate:",
            "overlay:",
            "close",
            "back",
            "url:",
            "dissolve",
            "slide",
            "none",
            "top",
            "bottom",
            "left",
            "right",
            "center",
            "true",
            "false",
            "0",
            "1",
            "42",
            "99999",
            "-5",
            "https://a.co",
            "javascript:x",
            "data:x",
            " ",
            ";",
            ":",
            "\t",
            "\n",
            "日本語",
            "",
        ];
        let mut seed: u64 = 0x5EED_CAFE_1234_5678;
        let mut next = || {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            seed
        };

        for _ in 0..400 {
            let count = (next() % 14) as usize;
            let mut input = String::new();
            for _ in 0..count {
                let idx = (next() as usize) % alphabet.len();
                input.push_str(alphabet[idx]);
                if next() % 3 == 0 {
                    input.push(' ');
                }
            }
            let parsed = parse(&input);
            for item in &parsed {
                assert_eq!(validate(item), Ok(()), "from {input:?}: {item:?}");
            }
            let printed = print(&parsed);
            let reparsed = parse(&printed);
            assert_eq!(reparsed, parsed, "round trip failed for {input:?}");
            assert_eq!(
                print(&reparsed),
                printed,
                "print not idempotent for {input:?}"
            );
        }
    }
}
