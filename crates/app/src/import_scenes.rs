//! Live scenes for the Import flow and Add auto layout preview (0047).
//!
//! Kept separate from `live_scenes.rs` to stay well under the 800-line cap.
//! None of these touch the keychain or the network (`scenes!` clears
//! `auth_auto` before each setup runs).

use import::report::{Disposition, Report};

use crate::State;
use crate::importer::Tab;
use crate::scenes::scene_live;

fn sample_report() -> Report {
    let mut report = Report::new();
    report.push("hero", "flex flex-col gap-4", Disposition::Mapped);
    report.push(
        "hero/card",
        "p-6 rounded-xl bg-surface",
        Disposition::Mapped,
    );
    report.push(
        "hero/cta",
        "flex-grow-0",
        Disposition::Normalised {
            to: "grow-0".to_owned(),
        },
    );
    report.push("hero/badge", "backdrop-blur-md", Disposition::Inert);
    report.push(
        "hero/mask",
        "isMask=true",
        Disposition::Dropped {
            reason: "clipping masks are not in the v1 render subset".to_owned(),
        },
    );
    report.token_conflicts.push((
        "accent".to_owned(),
        "#111111".to_owned(),
        "#0D99FF".to_owned(),
        "accent-paper".to_owned(),
    ));
    report
}

fn persist_sample_report(s: &mut State) {
    let report = sample_report();
    let _ = s.doc.run(client::Command::Set {
        node: client::ROOT,
        key: import::REPORT_KEY.to_owned(),
        value: import::serial::to_string(&report),
    });
    s.import_report = Some(report);
}

/// Import modal open on the Paper tab.
pub(crate) fn scene_import_paper(s: &mut State) {
    scene_live(s);
    s.open_import();
    s.select_import_tab(Tab::Paper);
}

/// Import modal open on the Figma tab, showing a saved keychain state.
pub(crate) fn scene_import_figma(s: &mut State) {
    scene_live(s);
    s.open_import();
    s.select_import_tab(Tab::Figma);
    s.figma_url.text = "https://www.figma.com/design/AbC123xyz/Checkout-Flow".to_owned();
    s.figma_has_token = true;
    s.figma_convert_auto_layout = true;
}

/// Import Report modal open with mapped, normalised, preserved, dropped, and
/// token conflict entries plus expanded detail rows.
pub(crate) fn scene_import_report(s: &mut State) {
    scene_live(s);
    persist_sample_report(s);
    s.import_report_open = true;
    s.import_detail = true;
}

/// Code tab showing the persisted import report under the live JSX source.
pub(crate) fn scene_import_code(s: &mut State) {
    scene_live(s);
    persist_sample_report(s);
    s.inspector_code = true;
    s.import_detail = true;
}

/// Add auto layout preview: ghost outlines over an absolute frame plus the
/// pinned confirmation strip.
pub(crate) fn scene_autolayout_preview(s: &mut State) {
    scene_live(s);
    let Some(page) = crate::document::page(&s.doc.editor) else {
        return;
    };
    let add = |s: &mut State, parent, class: &str| {
        s.doc
            .run(client::Command::Insert {
                parent,
                place: client::Place::Last,
                props: vec![
                    (client::tree::TAG.to_owned(), "div".to_owned()),
                    (client::layout::CLASS.to_owned(), class.to_owned()),
                ],
            })
            .ok()
            .and_then(|applied| {
                applied.ops.iter().find_map(|op| match op {
                    crdt::Op::InsertNode { node, .. } => Some(*node),
                    _ => None,
                })
            })
    };
    if let Some(frame) = add(s, page, "w-[320px] h-[56px]") {
        for left in [16, 68, 120] {
            let _ = add(
                s,
                frame,
                &format!("absolute left-[{left}px] top-[12px] w-[40px] h-[32px]"),
            );
        }
        s.doc.editor.selection_mut().select(frame);
        s.begin_auto_layout();
    }
}
