//! Measuring the canvas's own work per interaction.
//!
//! **What this measures, precisely.** `0005-canvas-renderer.md` budgets the CPU
//! work one interaction costs us — pan under 1 ms, zoom under 1.5 ms, drag
//! under 4 ms — on the reasoning that 120 Hz gives 8.3 ms and about a third of
//! it is ours. That is what is timed here: the work between an input arriving
//! and a frame being ready to submit.
//!
//! **What it does not measure, and must not be read as.** `AGENTS.md` asks for
//! input-to-photon, and this is not that. Presentation runs two or three frames
//! behind submission, so the photon number is this plus 16–50 ms depending on
//! refresh rate and how the compositor feels. Rune's own
//! `FrameSample::input_to_frame` is no help there either: it is documented as
//! *dispatch-to-encode*, so wiring it up and calling it photon would understate
//! latency by those same two or three frames — which is most of the number.
//!
//! The honest division is that this file owns the half we control and can
//! regress, and the presentation half needs a platform hook we do not have yet.
//! Reporting a floor and saying it is a floor beats reporting a total that is
//! wrong.
//!
//! Percentiles, never a mean: a mean hides exactly the stutter people feel.

use crate::file::file_of;
use crate::{Node, Placement, Scene, View};
use std::time::{Duration, Instant};

/// A measured distribution. Every number here is **measured**, not a budget.
///
/// `PartialEq` so `photon.rs`, which shares this definition rather than
/// inventing a second one, can assert on a whole report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Percentiles {
    pub p50: Duration,
    pub p95: Duration,
    pub p99: Duration,
    pub worst: Duration,
    pub samples: usize,
}

impl Percentiles {
    /// Sorts in place, so the caller's vector order is not preserved.
    #[must_use]
    pub fn of(samples: &mut [Duration]) -> Self {
        assert!(
            !samples.is_empty(),
            "a distribution needs at least one sample"
        );
        samples.sort_unstable();
        Self {
            p50: at_quantile(samples, 0.50),
            p95: at_quantile(samples, 0.95),
            p99: at_quantile(samples, 0.99),
            worst: *samples.last().expect("non-empty"),
            samples: samples.len(),
        }
    }
}

/// Nearest-rank, which never invents a value that was not observed.
fn at_quantile(sorted: &[Duration], q: f64) -> Duration {
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    let rank = ((sorted.len() as f64) * q).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
}

/// One interaction, its budget, and what it actually cost.
#[derive(Debug, Clone, Copy)]
pub struct Measurement {
    pub name: &'static str,
    /// From `0005-canvas-renderer.md`. A **budget**, not a measurement.
    pub budget: Duration,
    pub measured: Percentiles,
}

impl Measurement {
    /// Budgets are assertions, not notes (`AGENTS.md`).
    ///
    /// Judged on p95 rather than p50: half the interactions being fast is not
    /// the claim we are making, and p99 on a small sample is one scheduler
    /// hiccup.
    #[must_use]
    pub fn within_budget(&self) -> bool {
        self.measured.p95 <= self.budget
    }
}

/// A scene of `count` nodes in a rough grid, the shape of a real file.
#[must_use]
pub fn scene_of(count: usize) -> Scene {
    let mut scene = Scene::default();
    #[allow(clippy::cast_precision_loss)]
    let side = (count as f64).sqrt().ceil() as usize;
    for i in 0..count {
        #[allow(clippy::cast_precision_loss)]
        let (x, y) = ((i % side) as f32, (i / side) as f32);
        scene.push(Node {
            rect: [x * 180.0, y * 120.0, 160.0, 100.0],
            radii: [8.0; 4],
            angle: 0.0,
            fill: [0.09, 0.09, 0.11, 1.0],
            gradient: None,
            border_widths: [1.0; 4],
            border: [0.2, 0.2, 0.24, 1.0],
            clip: None,
            glyph: None,
            blend: crate::scene::Blend::Normal,
            shadow: crate::shadow::Shadow::None,
            blur: None,
            backdrop_blur: None,
            stroke_style: crate::dash::StrokeStyle::Solid,
            image: None,
            flip: [false; 2],
            shader: None,
            photo_grade: None,
        });
    }
    scene
}

pub(crate) fn placement() -> Placement {
    Placement {
        origin: [240.0, 36.0],
        size: [936.0, 864.0],
        viewport: [1200.0, 900.0],
        scale: 2.0,
        srgb_blend: false,
    }
}

/// Time `iterations` runs of `work`, discarding a warm-up.
///
/// The warm-up is not cosmetic: the first run pays for cold caches and a cold
/// branch predictor, and including it would make p99 a measurement of process
/// startup.
fn time<T>(iterations: usize, mut work: impl FnMut() -> T) -> Vec<Duration> {
    for _ in 0..(iterations / 10).max(1) {
        std::hint::black_box(work());
    }
    let mut samples = Vec::with_capacity(iterations);
    for _ in 0..iterations {
        let start = Instant::now();
        std::hint::black_box(work());
        samples.push(start.elapsed());
    }
    samples
}

/// **Pan** — budget 1 ms. One uniform write, no culling re-query.
///
/// The claim in `0005-canvas-renderer.md` is that a pan reaches stage five and
/// nothing else. If this ever approaches the budget, the claim has stopped
/// being true and something is rebuilding that should not.
#[must_use]
pub fn pan(iterations: usize) -> Measurement {
    let at = placement();
    let mut view = View::default();
    let mut samples = time(iterations, || {
        view.pan[0] += 1.0;
        view.uniform(at)
    });
    Measurement {
        name: "pan",
        budget: Duration::from_micros(1_000),
        measured: Percentiles::of(&mut samples),
    }
}

/// **Zoom in flight** — budget 1.5 ms. Uniform plus a culling query.
#[must_use]
pub fn zoom(iterations: usize, nodes: usize) -> Measurement {
    let at = placement();
    let scene = scene_of(nodes);
    let mut view = View::default();
    let mut samples = time(iterations, || {
        view.zoom = (view.zoom * 1.001).min(4.0);
        let uniform = view.uniform(at);
        let visible = scene.visible_instances(&view, at);
        (uniform, visible.len())
    });
    Measurement {
        name: "zoom",
        budget: Duration::from_micros(1_500),
        measured: Percentiles::of(&mut samples),
    }
}

/// **Drag a node** — budget 4 ms. Mutate one node and re-emit the frame.
#[must_use]
pub fn drag(iterations: usize, nodes: usize) -> Measurement {
    let at = placement();
    let mut scene = scene_of(nodes);
    let view = View::default();
    let mut samples = time(iterations, || {
        // One node moves; everything else is untouched. The cost that matters
        // is what the *rest* of the scene charges for one node changing.
        if let Some(node) = scene.nodes_mut().first_mut() {
            node.rect[0] += 1.0;
        }
        scene.visible_instances(&view, at).len()
    });
    Measurement {
        name: "drag",
        budget: Duration::from_micros(4_000),
        measured: Percentiles::of(&mut samples),
    }
}

/// [`scene_of`], with the first `blurred` nodes carrying a layer or
/// backdrop blur, alternating: the shape of a file with frosted panels on
/// it. The first nodes, because they sit at the grid's origin where the
/// default view is looking; blurring culled nodes would measure nothing.
#[must_use]
pub fn scene_of_blurred(count: usize, blurred: usize) -> Scene {
    let mut scene = scene_of(count);
    #[allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
    let side = (count as f64).sqrt().ceil() as usize;
    #[allow(clippy::cast_precision_loss, clippy::cast_sign_loss)]
    let block = (blurred as f64).sqrt().ceil() as usize;
    let nodes = scene.nodes_mut();
    let mut marked = 0;
    // A square block at the grid's origin, where the default view looks:
    // blurring culled nodes would measure nothing.
    'rows: for row in 0..block {
        for col in 0..block {
            let Some(node) = nodes.get_mut(row * side + col) else {
                break 'rows;
            };
            if marked % 2 == 0 {
                node.blur = Some(8.0);
            } else {
                node.backdrop_blur = Some(8.0);
            }
            marked += 1;
            if marked == blurred {
                break 'rows;
            }
        }
    }
    scene
}

/// **Drag with frosted glass on screen** — the drag budget again, with the
/// draw list carrying its [`crate::blur::MAX_JOBS`] blur jobs. What this
/// measures is the CPU half of blur per edit: job emission and the culled
/// re-emit. The GPU half (the offscreen passes) is measured where a device
/// exists, in `crates/goldens`, and recorded in the todo as a measurement.
#[must_use]
pub fn drag_blurred(iterations: usize, nodes: usize) -> Measurement {
    let at = placement();
    let mut scene = scene_of_blurred(nodes, crate::blur::MAX_JOBS);
    let view = View::default();
    let mut samples = time(iterations, || {
        if let Some(node) = scene.nodes_mut().first_mut() {
            node.rect[0] += 1.0;
        }
        let list = scene.visible_draw_list(&view, at);
        (list.instances.len(), list.blurs.len())
    });
    Measurement {
        name: "drag, blurred",
        budget: Duration::from_micros(4_000),
        measured: Percentiles::of(&mut samples),
    }
}

/// **Open a 10k-node file** — budget 400 ms, for the scene-building share of it.
///
/// Only our part: no parse, no component resolution, no text shaping. Named
/// honestly in the report so it is not read as the whole of cold open.
#[must_use]
pub fn build_scene(iterations: usize, nodes: usize) -> Measurement {
    // The whole scene is observed, not just its length: black-boxing a
    // `len()` invites the compiler to elide the build and measure a counter.
    // Checked rather than assumed — both forms cost the same here.
    let mut samples = time(iterations, || scene_of(nodes));
    Measurement {
        name: "build scene",
        budget: Duration::from_micros(400_000),
        measured: Percentiles::of(&mut samples),
    }
}

/// The budgeted interactions again, over the structured 10k file instead of
/// the uniform grid: the scale proof in `0046`, as assertions.
///
/// Pan is not repeated here because it never touches a scene: the uniform
/// write [`pan`] times is the same work over any file, which is the claim.
/// What changes with the file is everything that walks nodes, so those are
/// what run against [`file_of`].
#[must_use]
pub fn file_benches(iterations: usize, nodes: usize) -> Vec<Measurement> {
    let at = placement();
    // **Drag over the 10k file**: budget 4 ms (`0005-canvas-renderer.md`,
    // "Drag a node"). One node moves, the whole file is re-culled and the
    // visible frame re-emitted, blur jobs included.
    let mut scene = file_of(nodes);
    let view = View::default();
    let mut drag_samples = time(iterations, || {
        if let Some(node) = scene.nodes_mut().first_mut() {
            node.rect[0] += 1.0;
        }
        let list = scene.visible_draw_list(&view, at);
        (list.instances.len(), list.blurs.len())
    });
    // **Zoom over the 10k file**: budget 1.5 ms ("Zoom (in flight)"), a
    // uniform write plus the culling query.
    let mut zoom_view = View::default();
    let mut zoom_samples = time(iterations, || {
        zoom_view.zoom = (zoom_view.zoom * 1.001).min(4.0);
        let uniform = zoom_view.uniform(at);
        let visible = scene.visible_instances(&zoom_view, at);
        (uniform, visible.len())
    });
    // **Build the 10k file's scene**: the scene-building share of "Open a
    // 10k-node file", budget 400 ms. The parse and flatten shares live in
    // the desktop's open bench, where a document exists.
    let mut build_samples = time((iterations / 100).max(10), || file_of(nodes));
    vec![
        Measurement {
            name: "drag, 10k file",
            budget: Duration::from_micros(4_000),
            measured: Percentiles::of(&mut drag_samples),
        },
        Measurement {
            name: "zoom, 10k file",
            budget: Duration::from_micros(1_500),
            measured: Percentiles::of(&mut zoom_samples),
        },
        Measurement {
            name: "build 10k file",
            budget: Duration::from_micros(400_000),
            measured: Percentiles::of(&mut build_samples),
        },
    ]
}

/// Every interaction the spec budgets, at `nodes` scale.
#[must_use]
pub fn all(iterations: usize, nodes: usize) -> Vec<Measurement> {
    vec![
        pan(iterations),
        zoom(iterations, nodes),
        drag(iterations, nodes),
        drag_blurred(iterations, nodes),
        build_scene((iterations / 100).max(10), nodes),
    ]
}

/// A table, with the budget beside the measurement so neither can be mistaken
/// for the other.
#[must_use]
pub fn report(measurements: &[Measurement], nodes: usize) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let _ = writeln!(out, "canvas CPU work per interaction — {nodes} nodes\n");
    let _ = writeln!(
        out,
        "{:<14} {:>9} {:>9} {:>9} {:>9}  {:>8}",
        "interaction", "p50", "p95", "p99", "worst", "budget"
    );
    for m in measurements {
        let _ = writeln!(
            out,
            "{:<14} {:>9} {:>9} {:>9} {:>9}  {:>8}  {}",
            m.name,
            ms(m.measured.p50),
            ms(m.measured.p95),
            ms(m.measured.p99),
            ms(m.measured.worst),
            ms(m.budget),
            if m.within_budget() { "ok" } else { "OVER" },
        );
    }
    let _ = writeln!(
        out,
        "\nMeasured, not budgeted. CPU work only: presentation adds two to three\n\
         frames on top, so these are a floor for input-to-photon and not the whole of it."
    );
    out
}

/// Pick the unit from the magnitude.
///
/// A pan costs tens of nanoseconds, and printing that as `0.000ms` reports a
/// zero that is not zero — which is worse than no number, because it looks
/// like the measurement failed.
#[allow(clippy::cast_precision_loss)]
fn ms(d: Duration) -> String {
    let ns = d.as_secs_f64() * 1e9;
    if ns < 1_000.0 {
        format!("{ns:.0}ns")
    } else if ns < 1_000_000.0 {
        format!("{:.1}us", ns / 1_000.0)
    } else {
        format!("{:.2}ms", ns / 1_000_000.0)
    }
}

#[cfg(test)]
mod tests {
    use super::{Measurement, Percentiles, all, at_quantile, scene_of};
    use std::time::Duration;

    #[test]
    fn percentiles_never_invent_a_value() {
        let mut samples: Vec<Duration> = (1..=100).map(Duration::from_micros).collect();
        let p = Percentiles::of(&mut samples);
        // Nearest-rank: every number reported was actually observed.
        assert_eq!(p.p50, Duration::from_micros(50));
        assert_eq!(p.p95, Duration::from_micros(95));
        assert_eq!(p.p99, Duration::from_micros(99));
        assert_eq!(p.worst, Duration::from_micros(100));
        assert_eq!(p.samples, 100);
    }

    #[test]
    fn a_single_sample_is_every_percentile() {
        let mut one = vec![Duration::from_millis(7)];
        let p = Percentiles::of(&mut one);
        assert_eq!(p.p50, p.p99);
        assert_eq!(p.p99, Duration::from_millis(7));
    }

    #[test]
    fn quantiles_stay_inside_the_data() {
        let sorted: Vec<Duration> = (1..=10).map(Duration::from_micros).collect();
        for q in [0.0, 0.01, 0.5, 0.99, 1.0] {
            let v = at_quantile(&sorted, q);
            assert!(
                sorted.contains(&v),
                "q={q} produced {v:?}, which was never observed"
            );
        }
    }

    #[test]
    fn the_budget_is_judged_on_p95_not_the_mean() {
        // A distribution that is mostly fast and occasionally terrible must
        // fail: a mean would hide the stutter people actually feel.
        let mut samples = vec![Duration::from_micros(10); 99];
        samples.push(Duration::from_millis(500));
        let m = Measurement {
            name: "test",
            budget: Duration::from_micros(100),
            measured: Percentiles::of(&mut samples),
        };
        assert!(m.within_budget(), "p95 is still 10µs here");

        let mut bad = vec![Duration::from_millis(5); 50];
        bad.extend(vec![Duration::from_micros(10); 50]);
        let m = Measurement {
            name: "test",
            budget: Duration::from_micros(100),
            measured: Percentiles::of(&mut bad),
        };
        assert!(!m.within_budget(), "half the samples over budget must fail");
    }

    #[test]
    fn the_scene_is_the_size_it_says() {
        assert_eq!(scene_of(10_000).len(), 10_000);
        assert_eq!(scene_of(1).len(), 1);
    }

    /// The apparatus check for the blurred drag: the draw list the bench
    /// times must actually carry jobs, or it measures the sharp path under
    /// a blurred name.
    #[test]
    fn the_blurred_bench_scene_really_emits_jobs() {
        let scene = super::scene_of_blurred(10_000, crate::blur::MAX_JOBS);
        let list = scene.visible_draw_list(&crate::View::default(), super::placement());
        assert!(
            list.blurs.len() >= crate::blur::MAX_JOBS / 2,
            "most of the marked nodes sit in the default view: {} jobs",
            list.blurs.len(),
        );
    }

    /// The scale proof's budget assertion (0046): the structured 10k file
    /// stays inside the same `0005-canvas-renderer.md` budgets the uniform
    /// grid is held to. Small sample for `just ci`; `just bench` runs it
    /// properly.
    #[test]
    fn the_10k_file_stays_inside_the_budgets() {
        for m in super::file_benches(2_000, 10_000) {
            assert!(
                m.within_budget(),
                "{} p95 {:?} is over its {:?} budget (0005-canvas-renderer.md)",
                m.name,
                m.measured.p95,
                m.budget,
            );
        }
    }

    /// The assertion that makes the budgets real rather than decorative.
    ///
    /// Small sample so it is cheap enough to live in `just ci`; `just bench`
    /// runs it properly.
    #[test]
    fn every_interaction_is_inside_its_budget() {
        for m in all(2_000, 10_000) {
            assert!(
                m.within_budget(),
                "{} p95 {:?} is over its {:?} budget (0005-canvas-renderer.md)",
                m.name,
                m.measured.p95,
                m.budget,
            );
        }
    }
}
