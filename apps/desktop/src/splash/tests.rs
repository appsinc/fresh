//! What the splash has to keep being true.
//!
//! Split from `mod.rs` so neither file approaches the 800-line cap.

use super::{EXIT, FLOOR, Splash, advance, beat, settle, stage, status};
use crate::State;
use crate::signin::SignIn;
use rune::{Easing, Spring};

/// **Regression.** A posed splash must not advance.
///
/// `poll` ticks the splash on every frame for every state, so the first version
/// of `Splash::at` was overwritten to `elapsed = 0` before the frame was taken —
/// and every one of the twelve splash captures came back as the blank
/// background, because at zero the plate's alpha is zero, the trace is empty and
/// the type has no opacity. Nothing errored. `--snap` reported one frame, 60
/// fps, three instances, and wrote a perfectly valid screenshot of nothing.
///
/// This is the same trap as `main.rs`'s `auth_auto`, one layer down: setup runs
/// after the scene, so anything setup touches has to be told the scene already
/// decided it.
#[test]
fn a_posed_splash_ignores_the_clock() {
    let mut posed = Splash::at(0.9);
    // Ticked the way `poll` ticks it: several frames, from an arbitrary clock.
    for frame in 0..5 {
        let moved = posed.tick(12.0 + f64::from(frame) * 0.016);
        assert!(!moved, "a posed splash reports no movement");
    }
    assert!(
        (posed.elapsed - 0.9).abs() < f32::EPSILON,
        "a posed splash stays where it was posed, got {}",
        posed.elapsed
    );

    // The same for a pose mid-hand-off, which is a second scene and a second
    // field that the clock could have trampled.
    let mut leaving = Splash::leaving_at(1.4, 0.16);
    leaving.tick(99.0);
    assert!((leaving.elapsed - 1.4).abs() < f32::EPSILON);
    assert!(leaving.leaving(), "and it is still on its way out");
    assert!(!leaving.done(), "0.16 of a 0.30 exit is mid-flight");
}

/// A live splash does advance, from whatever clock it is first shown at.
///
/// The other half of the claim above: posing must not be achieved by breaking
/// the clock for everyone.
#[test]
fn a_live_splash_runs_from_its_first_frame() {
    let mut s = Splash::default();
    // Rune's clock is seconds since the window opened, not since the epoch, but
    // nothing here may assume it starts at zero.
    assert!(s.tick(41.0), "the first frame is a change");
    assert_eq!(s.elapsed, 0.0, "the first frame is time zero");
    s.tick(41.5);
    assert!(
        (s.elapsed - 0.5).abs() < 1e-5,
        "half a second later, got {}",
        s.elapsed
    );
}

/// The splash never cuts a stroke in half.
///
/// The one guarantee that costs the user time, so it is the one worth pinning:
/// launch may ask to leave at any moment, and the answer before the mark is
/// finished is always no.
#[test]
fn the_handoff_waits_for_the_mark_to_finish() {
    // Where the floor sits relative to the beats is checked when the crate
    // compiles — see the `const _` block in `mod.rs`, which is the right moment
    // for a claim about three constants. What is left here is the behaviour.
    let mut early = Splash::default();
    early.tick(0.0);
    assert!(!early.ready_to_leave(), "not at the first frame");
    early.tick(f64::from(FLOOR) - 0.01);
    assert!(!early.ready_to_leave(), "not a hair before the mark lands");
    early.tick(f64::from(FLOOR));
    assert!(early.ready_to_leave(), "and yes the moment it does");
}

/// Leaving is idempotent, and the exit runs once.
///
/// Launch work can answer more than once — a resume that fails is followed by
/// the idle state — and a second answer restarting the exit would make the
/// splash play its hand-off twice.
#[test]
fn the_handoff_starts_once_and_finishes() {
    let mut s = Splash::default();
    s.tick(0.0);
    s.tick(f64::from(FLOOR));

    s.leave(f64::from(FLOOR));
    assert!(s.leaving());
    s.tick(f64::from(FLOOR) + f64::from(EXIT) / 2.0);
    assert!(!s.done(), "halfway out");

    // A second answer, later. It must not rewind the exit.
    s.leave(f64::from(FLOOR) + 10.0);
    s.tick(f64::from(FLOOR) + f64::from(EXIT));
    assert!(s.done(), "the exit still finished on its own schedule");
}

/// The screen says what is happening, and the thing it used to say was false.
///
/// `setup` puts sign-in into `Waiting` at launch to resume a session from the
/// keychain. D-01 renders `Waiting` as *"Finish in your browser"* — correct for
/// a sign-in somebody pressed a button to start, and a lie at launch, when no
/// browser was opened. Every cold launch said it.
#[test]
fn the_status_line_is_true_at_launch() {
    assert_eq!(
        status(&SignIn::Waiting),
        "Restoring your session",
        "a launch-time resume is a resume, not a browser hand-off"
    );
    assert_eq!(status(&SignIn::Idle), "Ready");
    // A failed resume is D-01's problem, and D-01 is the next thing on screen.
    assert_eq!(status(&SignIn::Failed("boom".to_owned())), "Ready");
}

/// The paint chases the pen rather than waiting for it.
///
/// The single most important relationship in the choreography: if the fill
/// waits for the outline to close, the two read as a list of two events. It has
/// to begin while the pen is still moving.
#[test]
fn the_paint_starts_before_the_outline_closes() {
    assert!(
        beat::PAINT.0 < beat::TRACE.1,
        "paint begins at {} while the outline is still drawing until {}",
        beat::PAINT.0,
        beat::TRACE.1
    );
    // And the sphere fills only after its own circle has closed. The circle is
    // 103.6 of the 439.8 points of combined outline, so it draws over the last
    // 24% of the trace: anything earlier would fill an outline that is not there.
    let circle_closes = beat::TRACE.0 + (beat::TRACE.1 - beat::TRACE.0) * 0.76;
    assert!(
        beat::BEAD.0 >= circle_closes - 0.03,
        "the sphere fills at {} and its outline closes around {circle_closes}",
        beat::BEAD.0
    );
}

/// Every beat starts after the one before it and overlaps it.
///
/// The overlap is the design — a sequence that waits reads as a list of events
/// — so it is asserted rather than left to whoever edits the numbers next.
#[test]
fn the_beats_overlap_in_order() {
    let beats = [
        ("plate", beat::PLATE),
        ("trace", beat::TRACE),
        ("paint", beat::PAINT),
        ("bead", beat::BEAD),
        ("rim", beat::RIM),
        ("marks", beat::MARKS),
        ("word", beat::WORD),
        ("status", beat::STATUS),
    ];
    for (name, (from, to)) in beats {
        assert!(from < to, "{name} runs forwards");
    }
    for pair in beats.windows(2) {
        let [(a, (a_from, a_to)), (b, (b_from, _))] = pair else {
            unreachable!()
        };
        assert!(b_from > a_from, "{b} starts after {a}");
        assert!(
            b_from < a_to,
            "{b} starts before {a} ends, or the two read as separate events"
        );
    }
    assert!(
        beat::STATUS.1 <= beat::FULL,
        "the ground's reveal covers the whole choreography"
    );
}

/// A beat is clamped at both ends rather than extrapolated.
///
/// A slow first frame can hand `stage` a `t` past the end of a window. Without
/// the clamp that becomes an opacity above 1 or a scale that keeps growing —
/// both of which look like a rendering bug rather than a timing one.
#[test]
fn a_beat_lands_on_its_value_and_stays_there() {
    let w = (0.5, 1.0);
    assert_eq!(stage(0.0, w, Easing::LINEAR), 0.0, "before the window");
    assert_eq!(stage(0.49, w, Easing::LINEAR), 0.0, "still before");
    assert!(
        (stage(0.75, w, Easing::LINEAR) - 0.5).abs() < 1e-5,
        "halfway"
    );
    assert_eq!(stage(1.0, w, Easing::LINEAR), 1.0, "at the end");
    assert_eq!(stage(9.0, w, Easing::LINEAR), 1.0, "and long past it");

    // A zero-length window is a step, not a division by zero.
    assert_eq!(stage(0.4, (0.5, 0.5), Easing::LINEAR), 0.0);
    assert_eq!(stage(0.6, (0.5, 0.5), Easing::LINEAR), 1.0);
}

/// The spring is at rest before its beat and settled well before the end.
///
/// `settle` is sampled, not integrated, so this also pins that a sample taken
/// before the start is zero rather than the spring's value at a negative time.
#[test]
fn a_spring_rests_before_it_starts_and_settles_after() {
    let spring = Spring::new(0.42, 0.18);
    assert_eq!(settle(0.0, 0.3, spring), 0.0, "before its beat");
    assert_eq!(settle(0.3, 0.3, spring), 0.0, "at its beat");
    assert!(settle(0.45, 0.3, spring) > 0.2, "moving shortly after");
    assert!(
        (settle(2.0, 0.3, spring) - 1.0).abs() < 0.01,
        "and settled long after"
    );
}

/// The mark lands at the size D-01 draws it at.
///
/// This is what makes the hand-off a landing rather than a cut, and it is a
/// number in two files — so it is asserted in one of them.
#[test]
fn the_mark_lands_at_d01s_lockup_size() {
    let final_side = super::mark_side() * super::LANDING;
    assert!(
        (final_side - crate::signin::LOCKUP_MARK).abs() < 0.01,
        "the exit ends where D-01 draws its lockup ({}), got {final_side}",
        crate::signin::LOCKUP_MARK
    );
}

/// **The claim the whole screen rests on: the splash waits for launch, never
/// the other way round.**
///
/// `advance` is the rule, driven through real `State` rather than through the
/// `Splash` alone, because the condition it reads — `auth_rx` — belongs to the
/// shell. A test on `Splash` by itself would pass while the wiring was wrong.
#[test]
fn the_splash_leaves_as_soon_as_launch_has_answered() {
    let mut s = State {
        splash_on: true,
        // No resume outstanding: the keychain had nothing, or was never asked.
        auth_rx: None,
        auth_auto: false,
        ..State::default()
    };

    advance(&mut s, 0.0);
    assert!(!s.splash.leaving(), "not before the mark is finished");

    advance(&mut s, f64::from(FLOOR) - 0.05);
    assert!(!s.splash.leaving(), "still not, a frame short");

    advance(&mut s, f64::from(FLOOR));
    assert!(
        s.splash.leaving(),
        "and the instant it is, with nothing outstanding"
    );

    // It finishes, and then stops asking for frames.
    advance(&mut s, f64::from(FLOOR) + f64::from(EXIT));
    assert!(s.splash.done());
    assert!(
        !advance(&mut s, f64::from(FLOOR) + 5.0),
        "a finished splash reports no more changes, so the window may rest"
    );
}

/// A slow launch holds the splash open rather than dropping the user onto a
/// screen that cannot answer yet.
#[test]
fn a_slow_launch_holds_the_splash() {
    let (tx, rx) = std::sync::mpsc::channel();
    let mut s = State {
        splash_on: true,
        // A resume in flight, and nothing on the other end of it.
        auth_rx: Some(rx),
        auth_auto: false,
        ..State::default()
    };

    advance(&mut s, 0.0);
    advance(&mut s, f64::from(FLOOR) + 2.0);
    assert!(
        !s.splash.leaving(),
        "two seconds past the floor, still waiting on the keychain"
    );
    assert!(
        s.splash.elapsed > super::beat::FULL,
        "and the choreography has run out, so the screen is holding at rest"
    );

    // The answer arrives; the shell drops the receiver, and the next frame goes.
    drop(tx);
    s.auth_rx = None;
    advance(&mut s, f64::from(FLOOR) + 2.016);
    assert!(s.splash.leaving(), "the moment launch answers, it leaves");
}

/// The splash is off in `State::default`, which is what 100 tests construct.
///
/// Without this, every gallery capture and every existing test would open on a
/// half-drawn logo. It is the same seam `mcp::serve` uses: starting something
/// is the application's job, not the constructor's.
#[test]
fn the_splash_is_off_unless_the_application_turns_it_on() {
    assert!(
        !State::default().splash_on,
        "a default State plays no animation"
    );
}
