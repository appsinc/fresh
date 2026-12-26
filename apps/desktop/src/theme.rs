//! Which appearance to paint, and who decides.
//!
//! **`System` is the default and it is not a fallback.** macOS switches
//! appearance on a schedule and on a keystroke, and an app that ignores that
//! is the one window on the screen with the wrong background. The OS
//! preference arrives through Rune's runtime (`Cx::system_dark`), so it
//! follows a change without us watching for one.
//!
//! The two explicit values exist for the gallery, and that is the whole reason
//! this is an enum rather than a `bool`. A headless capture must be
//! deterministic: `--scene d01-dark` has to render dark on a machine set to
//! light, or 128 reference images mean whatever the developer's Mac was set to
//! that afternoon.

/// What the user (or a scene) asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Theme {
    /// Follow macOS, and change when it does.
    #[default]
    System,
    Light,
    Dark,
}

impl Theme {
    /// Resolve against the OS preference. Only `System` consults it.
    pub(crate) fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }

    /// `T` cycles rather than toggles, so "follow the system" is reachable
    /// from the keyboard instead of being a state you can only start in.
    pub(crate) fn next(self) -> Self {
        match self {
            Self::System => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::System,
        }
    }

    /// For the gallery caption: what was asked for, and what it resolved to.
    /// Takes the already-resolved value, because the caller has it and
    /// resolving twice is how the two drift.
    pub(crate) fn caption(self, dark: bool) -> &'static str {
        match (self, dark) {
            (Self::System, true) => "system · dark",
            (Self::System, false) => "system · light",
            (_, true) => "dark",
            (_, false) => "light",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Theme;

    #[test]
    fn system_follows_the_os_and_the_explicit_values_do_not() {
        assert!(Theme::System.is_dark(true));
        assert!(!Theme::System.is_dark(false));

        // The point of the enum: a scene renders the same on any machine.
        assert!(Theme::Dark.is_dark(false), "a dark scene on a light Mac");
        assert!(!Theme::Light.is_dark(true), "a light scene on a dark Mac");
    }

    #[test]
    fn the_cycle_returns_to_system() {
        let mut t = Theme::System;
        for _ in 0..3 {
            t = t.next();
        }
        assert_eq!(t, Theme::System, "three presses is a round trip");
    }

    #[test]
    fn the_caption_names_the_source_as_well_as_the_result() {
        // "dark" alone cannot tell you whether the app is following the OS.
        assert_eq!(Theme::System.caption(true), "system · dark");
        assert_eq!(Theme::System.caption(false), "system · light");
        // An explicit theme does not claim to be following anything.
        assert_eq!(Theme::Dark.caption(true), "dark");
    }
}
