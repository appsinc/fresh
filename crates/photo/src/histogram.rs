//! Fast 64-bin RGB + Luma histogram and clipping statistics for RGBA8 images.

/// Number of histogram bins per channel.
pub const BINS: usize = 64;

/// Normalized 64-bin color and luminance histogram with clipping percentages.
#[derive(Debug, Clone, PartialEq)]
pub struct Histogram {
    /// Red channel bin heights normalized to `0.0..=1.0` against the global peak.
    pub r: [f32; BINS],
    /// Green channel bin heights normalized to `0.0..=1.0` against the global peak.
    pub g: [f32; BINS],
    /// Blue channel bin heights normalized to `0.0..=1.0` against the global peak.
    pub b: [f32; BINS],
    /// Rec. 709 luminance bin heights normalized to `0.0..=1.0` against the global peak.
    pub luma: [f32; BINS],
    /// Percentage (`0.0..=100.0`) of non-transparent pixels crushed to pure black (`0, 0, 0`).
    pub shadow_clip_pct: f32,
    /// Percentage (`0.0..=100.0`) of non-transparent pixels blown to pure white (`255, 255, 255`).
    pub highlight_clip_pct: f32,
    /// Total count of non-transparent pixels (`alpha > 0`) included in the histogram.
    pub pixel_count: usize,
}

impl Default for Histogram {
    fn default() -> Self {
        Self::empty()
    }
}

impl Histogram {
    /// Returns an empty zero-filled histogram.
    pub fn empty() -> Self {
        Self {
            r: [0.0; BINS],
            g: [0.0; BINS],
            b: [0.0; BINS],
            luma: [0.0; BINS],
            shadow_clip_pct: 0.0,
            highlight_clip_pct: 0.0,
            pixel_count: 0,
        }
    }

    /// Computes a normalized 64-bin RGB + Luma histogram from tightly packed RGBA8 bytes.
    ///
    /// Fully transparent pixels (`alpha == 0`) are ignored. Any trailing bytes
    /// not forming a complete 4-byte RGBA pixel are ignored safely.
    pub fn from_rgba(rgba: &[u8]) -> Self {
        let mut r_counts = [0u32; BINS];
        let mut g_counts = [0u32; BINS];
        let mut b_counts = [0u32; BINS];
        let mut luma_counts = [0u32; BINS];
        let mut shadow_clipped: usize = 0;
        let mut highlight_clipped: usize = 0;
        let mut pixel_count: usize = 0;

        for px in rgba.as_chunks::<4>().0 {
            if px[3] == 0 {
                continue;
            }
            let r = px[0];
            let g = px[1];
            let b = px[2];
            pixel_count += 1;

            if r == 0 && g == 0 && b == 0 {
                shadow_clipped += 1;
            }
            if r == 255 && g == 255 && b == 255 {
                highlight_clipped += 1;
            }

            let luma_u8 = (0.2126 * f32::from(r) + 0.7152 * f32::from(g) + 0.0722 * f32::from(b))
                .round()
                .clamp(0.0, 255.0) as u8;

            r_counts[bin_of(r)] += 1;
            g_counts[bin_of(g)] += 1;
            b_counts[bin_of(b)] += 1;
            luma_counts[bin_of(luma_u8)] += 1;
        }

        if pixel_count == 0 {
            return Self::empty();
        }

        let peak = r_counts
            .iter()
            .chain(g_counts.iter())
            .chain(b_counts.iter())
            .chain(luma_counts.iter())
            .copied()
            .max()
            .unwrap_or(1)
            .max(1) as f32;

        let mut out = Self {
            r: [0.0; BINS],
            g: [0.0; BINS],
            b: [0.0; BINS],
            luma: [0.0; BINS],
            shadow_clip_pct: (shadow_clipped as f32 / pixel_count as f32) * 100.0,
            highlight_clip_pct: (highlight_clipped as f32 / pixel_count as f32) * 100.0,
            pixel_count,
        };

        let inv_peak = 1.0 / peak;
        for i in 0..BINS {
            out.r[i] = r_counts[i] as f32 * inv_peak;
            out.g[i] = g_counts[i] as f32 * inv_peak;
            out.b[i] = b_counts[i] as f32 * inv_peak;
            out.luma[i] = luma_counts[i] as f32 * inv_peak;
        }

        out
    }
}

#[inline]
fn bin_of(channel: u8) -> usize {
    ((usize::from(channel) * BINS) >> 8).min(BINS - 1)
}
