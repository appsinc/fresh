//! Built-in Film, Monochrome, Editorial, and Cinema grading presets.

use crate::grade::PhotoGrade;

/// Descriptor for a built-in non-destructive photo grading preset.
#[derive(Debug, Clone, Copy)]
pub struct PhotoPreset {
    /// Stable machine identifier (for example `"portra_400"`).
    pub id: &'static str,
    /// Display name shown in the Photo inspector.
    pub name: &'static str,
    /// Grouping category (`"Base"`, `"Film"`, `"Monochrome"`, `"Editorial"`, `"Cinema"`).
    pub category: &'static str,
    /// Short one-line summary of the visual look.
    pub description: &'static str,
    /// Factory constructing the preset's [`PhotoGrade`].
    pub grade: fn() -> PhotoGrade,
}

static PRESETS: [PhotoPreset; 8] = [
    PhotoPreset {
        id: "neutral",
        name: "Neutral",
        category: "Base",
        description: "Clean ungraded baseline with zero tonal or color modifications.",
        grade: neutral_grade,
    },
    PhotoPreset {
        id: "portra_400",
        name: "Portra 400",
        category: "Film",
        description: "Warm natural skin tones, gentle lifted shadows, soft highlight rolloff, and fine grain.",
        grade: portra_400_grade,
    },
    PhotoPreset {
        id: "kodachrome",
        name: "Kodachrome",
        category: "Film",
        description: "Punchy contrast, rich warm reds and yellows, crisp clarity, and deep blacks.",
        grade: kodachrome_grade,
    },
    PhotoPreset {
        id: "cinestill_800t",
        name: "CineStill 800T",
        category: "Film",
        description: "Cool tungsten shadows, warm halation highlights, subtle matte fade, and night grain.",
        grade: cinestill_800t_grade,
    },
    PhotoPreset {
        id: "fuji_velvia",
        name: "Fuji Velvia",
        category: "Film",
        description: "Vivid slide-film greens and blues with elevated vibrance and punchy contrast.",
        grade: fuji_velvia_grade,
    },
    PhotoPreset {
        id: "noir_bw",
        name: "Noir B&W",
        category: "Monochrome",
        description: "High-contrast monochrome with a bold S-curve, deep dark vignette, and crisp film grain.",
        grade: noir_bw_grade,
    },
    PhotoPreset {
        id: "matte_editorial",
        name: "Matte Editorial",
        category: "Editorial",
        description: "Soft lifted blacks, gentle magazine warmth, and smooth highlight compression.",
        grade: matte_editorial_grade,
    },
    PhotoPreset {
        id: "teal_orange",
        name: "Teal & Orange",
        category: "Cinema",
        description: "Cinematic split toning with cool teal shadows, warm amber highlights, and balanced contrast.",
        grade: teal_orange_grade,
    },
];

/// Returns the static slice of all 8 built-in photo presets.
pub fn all_presets() -> &'static [PhotoPreset] {
    &PRESETS
}

/// Looks up a built-in photo preset by its exact `id`.
pub fn find_preset(id: &str) -> Option<&'static PhotoPreset> {
    PRESETS.iter().find(|p| p.id == id)
}

fn neutral_grade() -> PhotoGrade {
    PhotoGrade {
        preset: Some("neutral".to_string()),
        ..PhotoGrade::default()
    }
}

fn portra_400_grade() -> PhotoGrade {
    PhotoGrade {
        exposure: 0.15,
        contrast: -6.0,
        highlights: -22.0,
        shadows: 18.0,
        whites: -6.0,
        blacks: 8.0,
        temperature: 14.0,
        tint: 5.0,
        vibrance: 10.0,
        saturation: -6.0,
        curve: [0.03, 0.27, 0.52, 0.76, 0.97],
        shadow_hue: 38.0,
        shadow_sat: 8.0,
        highlight_hue: 42.0,
        highlight_sat: 12.0,
        split_balance: 10.0,
        clarity: -5.0,
        grain: 16.0,
        fade: 8.0,
        preset: Some("portra_400".to_string()),
        ..PhotoGrade::default()
    }
}

fn kodachrome_grade() -> PhotoGrade {
    PhotoGrade {
        exposure: 0.05,
        contrast: 24.0,
        highlights: -10.0,
        shadows: -12.0,
        whites: 10.0,
        blacks: -22.0,
        temperature: 12.0,
        tint: 4.0,
        vibrance: 18.0,
        saturation: 12.0,
        hue: -4.0,
        curve: [0.0, 0.20, 0.50, 0.80, 1.0],
        shadow_hue: 215.0,
        shadow_sat: 10.0,
        highlight_hue: 36.0,
        highlight_sat: 16.0,
        split_balance: 15.0,
        clarity: 22.0,
        sharpen: 18.0,
        vignette: -14.0,
        grain: 12.0,
        preset: Some("kodachrome".to_string()),
        ..PhotoGrade::default()
    }
}

fn cinestill_800t_grade() -> PhotoGrade {
    PhotoGrade {
        exposure: 0.1,
        contrast: 10.0,
        highlights: -16.0,
        shadows: 14.0,
        blacks: 6.0,
        temperature: -22.0,
        tint: -6.0,
        vibrance: 12.0,
        saturation: 4.0,
        curve: [0.04, 0.26, 0.50, 0.77, 0.98],
        shadow_hue: 196.0,
        shadow_sat: 28.0,
        highlight_hue: 16.0,
        highlight_sat: 24.0,
        split_balance: -8.0,
        clarity: 6.0,
        vignette: -18.0,
        grain: 24.0,
        fade: 14.0,
        preset: Some("cinestill_800t".to_string()),
        ..PhotoGrade::default()
    }
}

fn fuji_velvia_grade() -> PhotoGrade {
    PhotoGrade {
        exposure: 0.0,
        contrast: 22.0,
        highlights: -8.0,
        shadows: -8.0,
        whites: 12.0,
        blacks: -14.0,
        temperature: -4.0,
        tint: -6.0,
        vibrance: 36.0,
        saturation: 20.0,
        hue: 4.0,
        curve: [0.0, 0.21, 0.50, 0.79, 1.0],
        shadow_hue: 225.0,
        shadow_sat: 12.0,
        highlight_hue: 145.0,
        highlight_sat: 8.0,
        split_balance: -10.0,
        clarity: 18.0,
        sharpen: 14.0,
        vignette: -10.0,
        grain: 6.0,
        preset: Some("fuji_velvia".to_string()),
        ..PhotoGrade::default()
    }
}

fn noir_bw_grade() -> PhotoGrade {
    PhotoGrade {
        exposure: 0.0,
        contrast: 36.0,
        highlights: 8.0,
        shadows: -18.0,
        whites: 14.0,
        blacks: -24.0,
        saturation: -100.0,
        curve: [0.0, 0.16, 0.50, 0.84, 1.0],
        clarity: 26.0,
        sharpen: 20.0,
        vignette: -55.0,
        grain: 30.0,
        preset: Some("noir_bw".to_string()),
        ..PhotoGrade::default()
    }
}

fn matte_editorial_grade() -> PhotoGrade {
    PhotoGrade {
        exposure: 0.1,
        contrast: -12.0,
        highlights: -26.0,
        shadows: 20.0,
        whites: -12.0,
        blacks: 16.0,
        temperature: 10.0,
        tint: 3.0,
        vibrance: -8.0,
        saturation: -14.0,
        curve: [0.07, 0.29, 0.51, 0.74, 0.94],
        shadow_hue: 32.0,
        shadow_sat: 10.0,
        highlight_hue: 44.0,
        highlight_sat: 10.0,
        clarity: -8.0,
        vignette: -8.0,
        grain: 10.0,
        fade: 26.0,
        preset: Some("matte_editorial".to_string()),
        ..PhotoGrade::default()
    }
}

fn teal_orange_grade() -> PhotoGrade {
    PhotoGrade {
        exposure: 0.0,
        contrast: 18.0,
        highlights: -10.0,
        shadows: 6.0,
        whites: 6.0,
        blacks: -12.0,
        temperature: 4.0,
        tint: -2.0,
        vibrance: 16.0,
        saturation: 4.0,
        curve: [0.02, 0.22, 0.50, 0.78, 0.98],
        shadow_hue: 192.0,
        shadow_sat: 38.0,
        highlight_hue: 32.0,
        highlight_sat: 34.0,
        split_balance: 5.0,
        clarity: 12.0,
        sharpen: 10.0,
        vignette: -22.0,
        grain: 10.0,
        fade: 6.0,
        preset: Some("teal_orange".to_string()),
        ..PhotoGrade::default()
    }
}
