//! Input-to-photon: the half that `bench.rs` deliberately does not measure.
//!
//! `bench.rs` times the work between an input arriving and a frame being ready
//! to submit. That is a **floor**. This file owns the rest of the journey — from
//! submission to the moment Metal says the drawable actually reached the screen.
//!
//! # Why this is parsing a trace rather than calling an API
//!
//! Rune does know real present times, but every type that carries them is
//! `#[doc(hidden)]` and `rune-perf-monitor` is not re-exported from `rune`. What
//! *is* public and supported is the tooling CLI: `--trace OUT.jsonl --native`
//! writes one JSON object per frame, and on macOS each carries `present_ms` from
//! the drawable's Metal `presentedTime`. Parsing that costs us no dependency on
//! Rune's internals and no patch to Rune — so this route does **not** start the
//! fork conversation (D-007).
//!
//! # The trap this module exists to make impossible
//!
//! Rune's `FrameSample::input_to_frame` is documented as *dispatch-to-encode*.
//! It stops exactly where `bench.rs` stops. Wiring it up and calling it photon
//! latency would understate the number by two or three frames — 16–50 ms — and
//! understate it **flatteringly**, which is the kind of wrong that survives
//! review.
//!
//! So [`Report::of`] **returns an error** when the trace carries no present
//! times. It will not fall back to the submit half and relabel it. A harness
//! that cannot measure must say so, not report the half it can reach.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::time::Duration;

/// One frame as the trace recorded it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    /// Wall seconds from the trace clock's zero, stamped at **CPU submit**.
    /// The header says so: `"timestamp":"cpu-submit"`.
    pub submit_s: f64,
    /// Nanoseconds of input processed in this frame, or zero. Non-zero marks the
    /// frame that carried an input.
    pub input_ns: u64,
    /// How many input events this frame carried.
    pub inputs: u64,
    /// Whether the line carried an `"inputs"` key at all. A trace whose
    /// frames never account for input is a different failure from a script
    /// that never reached the app, and the reader's next move differs: see
    /// [`Missing::NoInputAccounting`].
    pub accounted: bool,
    /// Milliseconds from the trace clock's zero at which the drawable reached
    /// the screen. `None` is Metal reporting `presentedTime == 0.0` — the
    /// drawable never made it, which is what an occluded or background window
    /// produces.
    pub present_ms: Option<f64>,
}

impl Frame {
    /// Whether this frame carried an input, and so starts a latency measurement.
    #[must_use]
    pub const fn carried_input(&self) -> bool {
        self.inputs > 0
    }
}

/// Why a trace could not be turned into a measurement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Missing {
    /// No frame lines at all.
    NoFrames,
    /// Frames, but not one carried an input: the script never reached the app.
    NoInputs { frames: usize },
    /// Frames, but not one *accounts* for input at all: no line carries an
    /// `"inputs"` key, so this trace format cannot say which frame an input
    /// landed in, whatever the script did. **Verified against rev `6069225`
    /// on 2026-12-31**: `--trace` there writes the devtools motion trace,
    /// which carries `present_ms` but no input fields; the per-frame input
    /// accounting moved to the `RUNE_FRAME_LOG` frame log, which is behind
    /// Rune's `frame-profile` feature and that feature is not in our budget
    /// (`0035-rune-feature-budget`). A harness that blamed the script here
    /// would send the reader to debug a script that is working.
    NoInputAccounting { frames: usize },
    /// **The important one.** Frames and inputs, but every `present_ms` is null,
    /// so Metal never put a drawable on screen. The window was not visible, or
    /// was occluded, or the platform has no present source.
    NoPresentTimes { frames: usize },
}

impl core::fmt::Display for Missing {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::NoFrames => write!(f, "the trace has no frame lines"),
            Self::NoInputs { frames } => write!(
                f,
                "{frames} frames, but none carried an input — the script never reached the app"
            ),
            Self::NoInputAccounting { frames } => write!(
                f,
                "{frames} frames, and not one accounts for input: this trace format has no \
                 \"inputs\" field, so no script can mark a frame. At the pinned Rune rev the \
                 input accounting lives in RUNE_FRAME_LOG (the frame-profile feature), not in \
                 --trace. Refusing to guess which frame an input landed in."
            ),
            Self::NoPresentTimes { frames } => write!(
                f,
                "{frames} frames carried inputs but every present_ms was null: Metal reported \
                 presentedTime == 0.0, so no drawable reached the screen. A visible, frontmost \
                 window is required — this cannot be measured headless or in the background. \
                 Refusing to report the submit half as though it were photon latency."
            ),
        }
    }
}

impl core::error::Error for Missing {}

/// Percentiles come from [`crate::bench::Percentiles`] on purpose.
///
/// Two definitions of "p50" in one crate would make the two halves of the same
/// report incomparable, and they are quoted together. The CPU benchmark's
/// nearest-rank definition is the one that already shipped, so it wins.
pub use crate::bench::Percentiles;

/// Both halves, kept apart on purpose.
///
/// The acceptance criterion in `0005-input-to-photon.md` is that the
/// presentation component is shown **separately so nobody can mistake one half
/// for the whole**. That is this type: `submit_to_photon` is the part
/// `bench.rs` cannot see, and `input_to_photon` is the number that matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Report {
    /// Input dispatch to the drawable reaching the screen. The real number.
    pub input_to_photon: Percentiles,
    /// Submission to the screen — what the CPU benchmark omits entirely.
    pub submit_to_photon: Percentiles,
    /// Frames that carried an input but never presented.
    pub dropped: usize,
}

impl Report {
    /// Join inputs to the frames that carried them to the screen.
    ///
    /// # Errors
    /// [`Missing`] when the trace cannot support a measurement. Never falls back
    /// to a partial number.
    pub fn of(frames: &[Frame]) -> Result<Self, Missing> {
        if frames.is_empty() {
            return Err(Missing::NoFrames);
        }
        let with_input: Vec<&Frame> = frames.iter().filter(|f| f.carried_input()).collect();
        if with_input.is_empty() {
            // Two different failures, and the reader's next move differs: a
            // trace that never accounts for input is a format problem, not a
            // script problem.
            if frames.iter().all(|f| !f.accounted) {
                return Err(Missing::NoInputAccounting {
                    frames: frames.len(),
                });
            }
            return Err(Missing::NoInputs {
                frames: frames.len(),
            });
        }

        let mut photon = Vec::new();
        let mut submit = Vec::new();
        let mut dropped = 0usize;

        for frame in &with_input {
            let Some(present_ms) = frame.present_ms else {
                dropped += 1;
                continue;
            };
            let submit_ms = frame.submit_s * 1000.0;
            // The input arrived before the frame was submitted; `input_ns` is the
            // time spent handling it inside this frame, so dispatch is that much
            // earlier than submission.
            let input_ms = submit_ms - (frame.input_ns as f64 / 1e6);
            let present_to = |from: f64| {
                let delta = (present_ms - from).max(0.0);
                Duration::from_nanos((delta * 1e6) as u64)
            };
            photon.push(present_to(input_ms));
            submit.push(present_to(submit_ms));
        }

        if photon.is_empty() {
            return Err(Missing::NoPresentTimes {
                frames: with_input.len(),
            });
        }

        Ok(Self {
            input_to_photon: Percentiles::of(&mut photon),
            submit_to_photon: Percentiles::of(&mut submit),
            dropped,
        })
    }
}

/// Read Rune's trace JSONL.
///
/// Deliberately a field scan rather than a JSON parser: the crate carries no
/// `serde`, the shape is flat, and a trace we half-understand is still a trace
/// we can take `present_ms` out of.
#[must_use]
pub fn parse_trace(text: &str) -> Vec<Frame> {
    text.lines()
        .filter(|line| line.contains("\"t\":"))
        .filter_map(parse_line)
        .collect()
}

fn parse_line(line: &str) -> Option<Frame> {
    let submit_s = number(line, "\"t\":")?;
    let inputs = number(line, "\"inputs\":");
    Some(Frame {
        submit_s,
        input_ns: number(line, "\"input\":").unwrap_or(0.0) as u64,
        inputs: inputs.unwrap_or(0.0) as u64,
        accounted: inputs.is_some(),
        present_ms: number(line, "\"present_ms\":"),
    })
}

/// The numeric value after `key`, or `None` when it is `null` or absent.
fn number(line: &str, key: &str) -> Option<f64> {
    let start = line.find(key)? + key.len();
    let rest = line[start..].trim_start();
    if rest.starts_with("null") {
        return None;
    }
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-' || c == 'e'))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// A line of the report, formatted for `just bench`.
#[must_use]
pub fn render(label: &str, report: &Report) -> String {
    let ms = |d: Duration| format!("{:.2}", d.as_secs_f64() * 1000.0);
    let mut out = String::new();
    out.push_str(&format!(
        "{label:<6} input-to-photon  p50 {:>7} ms  p95 {:>7} ms  p99 {:>7} ms  worst {:>7} ms  ({} samples)\n",
        ms(report.input_to_photon.p50),
        ms(report.input_to_photon.p95),
        ms(report.input_to_photon.p99),
        ms(report.input_to_photon.worst),
        report.input_to_photon.samples,
    ));
    out.push_str(&format!(
        "{:<6} submit-to-photon p50 {:>7} ms  p95 {:>7} ms  p99 {:>7} ms  worst {:>7} ms\n",
        "",
        ms(report.submit_to_photon.p50),
        ms(report.submit_to_photon.p95),
        ms(report.submit_to_photon.p99),
        ms(report.submit_to_photon.worst),
    ));
    if report.dropped > 0 {
        out.push_str(&format!(
            "{:<6} {} input-carrying frames never reached the screen\n",
            "", report.dropped
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line in the shape Rune actually writes, verified against a real trace
    /// from `--trace --native` at the pinned rev.
    fn line(t: f64, inputs: u64, input_ns: u64, present: &str) -> String {
        format!(
            r#"{{"t":{t},"inputs":{inputs},"input":{input_ns},"wakes":0,"total":1234,"present_ms":{present}}}"#
        )
    }

    #[test]
    fn the_header_line_is_not_a_frame() {
        let text = concat!(
            r#"{"type":"header","launch":"rune","width":1440.0,"hz":60.0,"clock":"wall"}"#,
            "\n",
        );
        assert!(parse_trace(text).is_empty(), "the header has no \"t\"");
    }

    #[test]
    fn a_frame_line_parses() {
        let frames = parse_trace(&line(1.5, 2, 400_000, "1510.25"));
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0].submit_s, 1.5);
        assert_eq!(frames[0].inputs, 2);
        assert_eq!(frames[0].input_ns, 400_000);
        assert_eq!(frames[0].present_ms, Some(1510.25));
        assert!(frames[0].carried_input());
    }

    /// `present_ms: null` is Metal saying the drawable never reached the screen.
    #[test]
    fn a_null_present_is_none_not_zero() {
        let frames = parse_trace(&line(1.0, 1, 0, "null"));
        assert_eq!(frames[0].present_ms, None, "null must not read as 0.0");
    }

    #[test]
    fn latency_is_measured_from_input_dispatch_not_submission() {
        // Submitted at 1.000 s having spent 2 ms on the input, presented at
        // 1020 ms: 22 ms from dispatch, 20 ms from submission.
        let frames = parse_trace(&line(1.0, 1, 2_000_000, "1020.0"));
        let report = Report::of(&frames).expect("measurable");
        assert_eq!(report.input_to_photon.p50, Duration::from_millis(22));
        assert_eq!(report.submit_to_photon.p50, Duration::from_millis(20));
    }

    /// **The guarantee this module exists for.** A trace with no present times
    /// must not quietly become a submit-half number wearing a photon label.
    #[test]
    fn a_trace_without_present_times_refuses_to_report() {
        let text = (0..10)
            .map(|i| line(f64::from(i) * 0.016, 1, 1_000_000, "null"))
            .collect::<Vec<_>>()
            .join("\n");
        let frames = parse_trace(&text);
        assert_eq!(frames.len(), 10, "the frames parsed");
        match Report::of(&frames) {
            Err(Missing::NoPresentTimes { frames }) => assert_eq!(frames, 10),
            other => panic!("must refuse, got {other:?}"),
        }
    }

    /// And the message has to say *why*, because the cause is environmental and
    /// the reader's next move depends on knowing it.
    #[test]
    fn the_refusal_explains_itself() {
        let message = Missing::NoPresentTimes { frames: 3 }.to_string();
        assert!(message.contains("presentedTime == 0.0"), "{message}");
        assert!(message.contains("visible, frontmost window"), "{message}");
        assert!(message.contains("Refusing"), "{message}");
    }

    /// A line in the shape the pinned rev's `--trace` actually writes (the
    /// devtools motion trace): `t` and `present_ms`, no input fields at all.
    /// Verified against a real trace from `--trace --native` at rev
    /// `6069225` on 2026-12-31.
    fn devtools_line(t: f64, present: &str) -> String {
        format!(
            r#"{{"t":{t},"n":1,"quality":{{"cpu_ms":0.12,"animating":false,"why":[]}},"present_ms":{present}}}"#
        )
    }

    /// **The refusal this rev actually produces.** A trace whose frames never
    /// account for input must be named as a format gap, not reported as "the
    /// script never reached the app": that message sends the reader to debug
    /// a script that is working.
    #[test]
    fn a_trace_without_input_accounting_names_the_format_not_the_script() {
        let text = (0..5)
            .map(|i| devtools_line(f64::from(i) * 8.3, "1010.5"))
            .collect::<Vec<_>>()
            .join("\n");
        let frames = parse_trace(&text);
        assert_eq!(frames.len(), 5, "the frames parsed");
        assert!(frames.iter().all(|f| !f.accounted));
        match Report::of(&frames) {
            Err(Missing::NoInputAccounting { frames }) => assert_eq!(frames, 5),
            other => panic!("must refuse as a format gap, got {other:?}"),
        }
        let message = Missing::NoInputAccounting { frames: 5 }.to_string();
        assert!(message.contains("RUNE_FRAME_LOG"), "{message}");
        assert!(message.contains("Refusing"), "{message}");
    }

    /// A mixed trace (some frames account, none carried an input) is still
    /// the script's problem, and must keep saying so.
    #[test]
    fn an_accounted_trace_with_zero_inputs_still_blames_the_script() {
        let text = [line(1.0, 0, 0, "1010.0"), devtools_line(2.0, "2010.0")].join("\n");
        assert!(matches!(
            Report::of(&parse_trace(&text)),
            Err(Missing::NoInputs { frames: 2 })
        ));
    }

    #[test]
    fn frames_carrying_no_input_start_no_measurement() {
        let text = [line(0.0, 0, 0, "10.0"), line(0.1, 0, 0, "110.0")].join("\n");
        let frames = parse_trace(&text);
        assert!(matches!(
            Report::of(&frames),
            Err(Missing::NoInputs { frames: 2 })
        ));
    }

    #[test]
    fn an_empty_trace_is_no_frames() {
        assert!(matches!(Report::of(&[]), Err(Missing::NoFrames)));
    }

    /// Frames that carried an input but never presented are counted, not
    /// silently dropped — they are the stutter a user would feel.
    #[test]
    fn unpresented_input_frames_are_counted() {
        let text = [
            line(1.0, 1, 0, "1016.0"),
            line(1.016, 1, 0, "null"),
            line(1.032, 1, 0, "1048.0"),
        ]
        .join("\n");
        let report = Report::of(&parse_trace(&text)).expect("two measurable");
        assert_eq!(report.input_to_photon.samples, 2);
        assert_eq!(report.dropped, 1);
    }

    #[test]
    fn a_present_before_submit_clamps_rather_than_underflowing() {
        // Clock skew must not produce a gigantic duration from a negative delta.
        let frames = parse_trace(&line(2.0, 1, 0, "1000.0"));
        let report = Report::of(&frames).expect("measurable");
        assert_eq!(report.input_to_photon.p50, Duration::ZERO);
    }

    #[test]
    fn percentiles_order_and_report_the_worst() {
        let mut samples: Vec<Duration> = (1..=100).map(Duration::from_millis).collect();
        let p = Percentiles::of(&mut samples);
        assert_eq!(p.p50, Duration::from_millis(50));
        assert_eq!(p.p99, Duration::from_millis(99));
        assert_eq!(p.worst, Duration::from_millis(100));
        assert_eq!(p.samples, 100);
    }

    #[test]
    fn malformed_lines_are_skipped_not_panicked_on() {
        for text in [
            "",
            "{",
            "{\"t\":}",
            "{\"t\":abc}",
            "null",
            "{\"t\":1.0",
            "\n\n",
        ] {
            let _ = parse_trace(text);
        }
    }

    #[test]
    fn the_rendered_report_names_both_halves() {
        let frames = parse_trace(&line(1.0, 1, 1_000_000, "1020.0"));
        let out = render("pan", &Report::of(&frames).expect("measurable"));
        assert!(out.contains("input-to-photon"), "{out}");
        assert!(out.contains("submit-to-photon"), "{out}");
    }
}
