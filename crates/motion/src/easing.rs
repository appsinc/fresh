//! Easing curves and analytical damped harmonic oscillator spring physics.

use serde::{Deserialize, Serialize};

/// Interpolation curve governing a keyframe segment.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Easing {
    /// Constant rate of change.
    Linear,
    /// CSS `ease-in` (`cubic-bezier(0.42, 0, 1, 1)`).
    EaseIn,
    /// CSS `ease-out` (`cubic-bezier(0, 0, 0.58, 1)`).
    EaseOut,
    /// CSS `ease-in-out` (`cubic-bezier(0.42, 0, 0.58, 1)`).
    EaseInOut,
    /// Parametric cubic Bezier with control points `(x1, y1)` and `(x2, y2)`.
    CubicBezier(f32, f32, f32, f32),
    /// Analytical damped harmonic oscillator spring.
    Spring {
        /// Spring constant `k` (higher values snap faster).
        stiffness: f32,
        /// Viscous damping coefficient `c` (lower values bounce more).
        damping: f32,
        /// Inertial mass `m` (higher values move heavier).
        mass: f32,
    },
    /// Holds the start value until `progress >= 1.0`, then jumps to `1.0`.
    StepEnd,
}

const PRESETS: &[(&str, Easing)] = &[
    ("Linear", Easing::Linear),
    ("Ease In", Easing::EaseIn),
    ("Ease Out", Easing::EaseOut),
    ("Ease In Out", Easing::EaseInOut),
    ("Apple Ease", Easing::apple_ease()),
    ("Snappy Spring", Easing::snappy_spring()),
    ("Bouncy Spring", Easing::bouncy_spring()),
    ("Gentle Spring", Easing::gentle_spring()),
    ("Step End", Easing::StepEnd),
];

impl Easing {
    /// Crisp, quick UI spring with subtle overshoot.
    #[must_use]
    pub const fn snappy_spring() -> Self {
        Self::Spring {
            stiffness: 380.0,
            damping: 28.0,
            mass: 1.0,
        }
    }

    /// Expressive spring with noticeable bounce.
    #[must_use]
    pub const fn bouncy_spring() -> Self {
        Self::Spring {
            stiffness: 300.0,
            damping: 16.0,
            mass: 1.0,
        }
    }

    /// Smooth, restrained spring for ambient or large-surface motion.
    #[must_use]
    pub const fn gentle_spring() -> Self {
        Self::Spring {
            stiffness: 180.0,
            damping: 24.0,
            mass: 1.0,
        }
    }

    /// Standard Apple / CSS `ease` curve (`cubic-bezier(0.25, 0.1, 0.25, 1.0)`).
    #[must_use]
    pub const fn apple_ease() -> Self {
        Self::CubicBezier(0.25, 0.1, 0.25, 1.0)
    }

    /// All built-in named easing presets.
    #[must_use]
    pub const fn all_presets() -> &'static [(&'static str, Self)] {
        PRESETS
    }

    /// Human-readable display label for inspectors and pickers.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match *self {
            Self::Linear => "Linear",
            Self::EaseIn => "Ease In",
            Self::EaseOut => "Ease Out",
            Self::EaseInOut => "Ease In Out",
            Self::CubicBezier(x1, y1, x2, y2) => {
                if approx_eq(x1, 0.25)
                    && approx_eq(y1, 0.1)
                    && approx_eq(x2, 0.25)
                    && approx_eq(y2, 1.0)
                {
                    "Apple Ease"
                } else {
                    "Cubic Bezier"
                }
            }
            Self::Spring {
                stiffness,
                damping,
                mass,
            } => {
                if approx_eq(stiffness, 380.0) && approx_eq(damping, 28.0) && approx_eq(mass, 1.0) {
                    "Snappy Spring"
                } else if approx_eq(stiffness, 300.0)
                    && approx_eq(damping, 16.0)
                    && approx_eq(mass, 1.0)
                {
                    "Bouncy Spring"
                } else if approx_eq(stiffness, 180.0)
                    && approx_eq(damping, 24.0)
                    && approx_eq(mass, 1.0)
                {
                    "Gentle Spring"
                } else {
                    "Spring"
                }
            }
            Self::StepEnd => "Step End",
        }
    }

    /// Evaluates the easing at normalized `progress` (`0.0..=1.0`) over a segment
    /// lasting `duration_s` seconds. Always returns a finite value, `0.0` at
    /// `progress <= 0.0`, and `1.0` at `progress >= 1.0`.
    #[must_use]
    pub fn sample(&self, progress: f32, duration_s: f32) -> f32 {
        if !progress.is_finite() || progress <= 0.0 {
            return 0.0;
        }
        if progress >= 1.0 {
            return 1.0;
        }
        let val = match *self {
            Self::Linear => progress,
            Self::EaseIn => solve_cubic_bezier(0.42, 0.0, 1.0, 1.0, progress),
            Self::EaseOut => solve_cubic_bezier(0.0, 0.0, 0.58, 1.0, progress),
            Self::EaseInOut => solve_cubic_bezier(0.42, 0.0, 0.58, 1.0, progress),
            Self::CubicBezier(x1, y1, x2, y2) => solve_cubic_bezier(x1, y1, x2, y2, progress),
            Self::Spring {
                stiffness,
                damping,
                mass,
            } => {
                let dur = if duration_s.is_finite() && duration_s > 0.0 {
                    duration_s
                } else {
                    1.0
                };
                sample_spring(stiffness, damping, mass, progress * dur)
            }
            Self::StepEnd => 0.0,
        };
        if val.is_finite() {
            val
        } else {
            progress.clamp(0.0, 1.0)
        }
    }

    /// Formats this easing as a CSS `animation-timing-function` value.
    #[must_use]
    pub fn css_timing(&self) -> String {
        match *self {
            Self::Linear => "linear".to_owned(),
            Self::EaseIn => "ease-in".to_owned(),
            Self::EaseOut => "ease-out".to_owned(),
            Self::EaseInOut => "ease-in-out".to_owned(),
            Self::CubicBezier(x1, y1, x2, y2) => {
                let x1 = sanitize_unit(x1, 0.25);
                let y1 = sanitize_finite(y1, 0.1);
                let x2 = sanitize_unit(x2, 0.25);
                let y2 = sanitize_finite(y2, 1.0);
                format!(
                    "cubic-bezier({}, {}, {}, {})",
                    fmt_num(x1),
                    fmt_num(y1),
                    fmt_num(x2),
                    fmt_num(y2)
                )
            }
            Self::Spring {
                stiffness,
                damping,
                mass,
            } => {
                let settle_s = spring_settling_duration(stiffness, damping, mass);
                let steps = 16usize;
                let mut parts = Vec::with_capacity(steps + 1);
                for i in 0..=steps {
                    let p = i as f32 / steps as f32;
                    let v = self.sample(p, settle_s);
                    parts.push(fmt_num(v));
                }
                format!("linear({})", parts.join(", "))
            }
            Self::StepEnd => "steps(1, end)".to_owned(),
        }
    }

    /// Returns `(response, damping_fraction)` suitable for SwiftUI `.spring(...)`
    /// when this easing is a `Spring`.
    #[must_use]
    pub fn swiftui_spring_params(&self) -> Option<(f32, f32)> {
        if let Self::Spring {
            stiffness,
            damping,
            mass,
        } = *self
        {
            let (k, c, m) = sanitize_spring(stiffness, damping, mass);
            let omega0 = (k / m).sqrt();
            let response = ((2.0 * std::f64::consts::PI) / omega0).clamp(0.05, 5.0) as f32;
            let zeta = (c / (2.0 * (k * m).sqrt())).clamp(0.05, 2.0) as f32;
            Some((response, zeta))
        } else {
            None
        }
    }

    /// Returns cubic-bezier control points `(x1, y1, x2, y2)` for Bezier-based
    /// easings (`EaseIn`, `EaseOut`, `EaseInOut`, `CubicBezier`).
    #[must_use]
    pub fn bezier_points(&self) -> Option<(f32, f32, f32, f32)> {
        match *self {
            Self::EaseIn => Some((0.42, 0.0, 1.0, 1.0)),
            Self::EaseOut => Some((0.0, 0.0, 0.58, 1.0)),
            Self::EaseInOut => Some((0.42, 0.0, 0.58, 1.0)),
            Self::CubicBezier(x1, y1, x2, y2) => Some((
                sanitize_unit(x1, 0.25),
                sanitize_finite(y1, 0.1),
                sanitize_unit(x2, 0.25),
                sanitize_finite(y2, 1.0),
            )),
            Self::Linear | Self::Spring { .. } | Self::StepEnd => None,
        }
    }
}

/// Evaluates `y(x)` for CSS `cubic-bezier(x1, y1, x2, y2)` using safeguarded
/// Newton-Raphson iteration with bisection fallback.
fn solve_cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let x1 = f64::from(sanitize_unit(x1, 0.0));
    let y1 = f64::from(sanitize_finite(y1, 0.0));
    let x2 = f64::from(sanitize_unit(x2, 1.0));
    let y2 = f64::from(sanitize_finite(y2, 1.0));
    let target = f64::from(x.clamp(0.0, 1.0));

    // Fast path for linear curves.
    if (x1 - y1).abs() < 1e-9 && (x2 - y2).abs() < 1e-9 {
        return target as f32;
    }

    let cx = 3.0 * x1;
    let bx = 3.0 * (x2 - x1) - cx;
    let ax = 1.0 - cx - bx;

    let cy = 3.0 * y1;
    let by = 3.0 * (y2 - y1) - cy;
    let ay = 1.0 - cy - by;

    let sample_x = |u: f64| ((ax * u + bx) * u + cx) * u;
    let sample_dx = |u: f64| (3.0 * ax * u + 2.0 * bx) * u + cx;
    let sample_y = |u: f64| ((ay * u + by) * u + cy) * u;

    let mut lo = 0.0_f64;
    let mut hi = 1.0_f64;
    let mut u = target;

    // Safeguarded Newton-Raphson with bracket maintenance.
    for _ in 0..8 {
        let err = sample_x(u) - target;
        if err.abs() < 1e-7 {
            return sample_y(u) as f32;
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let dx = sample_dx(u);
        if dx.abs() > 1e-7 {
            let next = u - err / dx;
            if next > lo && next < hi {
                u = next;
                continue;
            }
        }
        u = 0.5 * (lo + hi);
    }

    // Guaranteed-convergence bisection fallback.
    for _ in 0..32 {
        let err = sample_x(u) - target;
        if err.abs() < 1e-7 || (hi - lo) < 1e-7 {
            break;
        }
        if err < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        u = 0.5 * (lo + hi);
    }

    sample_y(u) as f32
}

/// Closed-form analytical damped harmonic oscillator solver for initial
/// displacement `x(0) = -1` (value `0`) and initial velocity `x'(0) = 0`,
/// targeting equilibrium `value = 1`.
fn sample_spring(stiffness: f32, damping: f32, mass: f32, t_s: f32) -> f32 {
    if !t_s.is_finite() || t_s <= 0.0 {
        return 0.0;
    }
    let (k, c, m) = sanitize_spring(stiffness, damping, mass);
    let t = f64::from(t_s);
    let omega0 = (k / m).sqrt();
    let zeta = c / (2.0 * (k * m).sqrt());

    let y = if zeta < 1.0 - 1e-6 {
        // Underdamped: exponential decay with sinusoidal oscillation.
        let omega_d = omega0 * (1.0 - zeta * zeta).sqrt();
        let decay = (-zeta * omega0 * t).exp();
        let cos_term = (omega_d * t).cos();
        let sin_term = (zeta * omega0 / omega_d) * (omega_d * t).sin();
        1.0 - decay * (cos_term + sin_term)
    } else if zeta <= 1.0 + 1e-6 {
        // Critically damped: fastest monotonic settling without overshoot.
        let decay = (-omega0 * t).exp();
        1.0 - (1.0 + omega0 * t) * decay
    } else {
        // Overdamped: two real negative exponential modes (overflow-safe).
        let gamma = omega0 * (zeta * zeta - 1.0).sqrt();
        let r1 = zeta * omega0 - gamma;
        let r2 = zeta * omega0 + gamma;
        let e1 = (-r1 * t).exp();
        let e2 = (-r2 * t).exp();
        1.0 - (r2 * e1 - r1 * e2) / (2.0 * gamma)
    };

    if y.is_finite() { y as f32 } else { 1.0 }
}

/// Estimates natural settling duration in seconds (99.7% decay envelope).
fn spring_settling_duration(stiffness: f32, damping: f32, mass: f32) -> f32 {
    let (k, c, m) = sanitize_spring(stiffness, damping, mass);
    let omega0 = (k / m).sqrt();
    let zeta = c / (2.0 * (k * m).sqrt());
    let decay_rate = if zeta < 1.0 {
        (zeta * omega0).max(0.5)
    } else {
        let gamma = omega0 * (zeta * zeta - 1.0).sqrt();
        (zeta * omega0 - gamma).max(0.5)
    };
    (6.0 / decay_rate).clamp(0.25, 4.0) as f32
}

fn sanitize_spring(stiffness: f32, damping: f32, mass: f32) -> (f64, f64, f64) {
    let k = if stiffness.is_finite() {
        f64::from(stiffness).clamp(1e-3, 100_000.0)
    } else {
        300.0
    };
    let c = if damping.is_finite() {
        f64::from(damping).clamp(0.0, 100_000.0)
    } else {
        20.0
    };
    let m = if mass.is_finite() {
        f64::from(mass).clamp(1e-3, 10_000.0)
    } else {
        1.0
    };
    (k, c, m)
}

fn sanitize_unit(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        fallback
    }
}

fn sanitize_finite(v: f32, fallback: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-10.0, 10.0)
    } else {
        fallback
    }
}

fn approx_eq(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-4
}

pub(crate) fn fmt_num(v: f32) -> String {
    let v = if v.is_finite() { v } else { 0.0 };
    let v = if v.abs() < 1e-5 { 0.0 } else { v };
    let s = format!("{v:.3}");
    let trimmed = s.trim_end_matches('0').trim_end_matches('.');
    if trimmed == "-0" || trimmed.is_empty() {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    }
}
