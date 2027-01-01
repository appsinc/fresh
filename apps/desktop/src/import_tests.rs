//! Tests for the Paper importer, Figma connect/import, report UI, and
//! auto-layout preview refusal toast (0047, D-102).

use std::cell::RefCell;
use std::collections::HashMap;

use crate::State;
use crate::figma::TokenStore;
use crate::importer::{self, Tab};
use ui::tokens::Palette;

#[derive(Default)]
struct MockStore {
    entries: RefCell<HashMap<String, String>>,
    fail: Option<String>,
}

impl MockStore {
    fn failing(message: &str) -> Self {
        Self {
            entries: RefCell::new(HashMap::new()),
            fail: Some(message.to_owned()),
        }
    }
}

impl TokenStore for MockStore {
    fn load(&self, account: &str) -> Result<Option<String>, String> {
        if let Some(err) = &self.fail {
            return Err(err.clone());
        }
        Ok(self.entries.borrow().get(account).cloned())
    }

    fn store(&self, account: &str, secret: &str) -> Result<(), String> {
        if let Some(err) = &self.fail {
            return Err(err.clone());
        }
        self.entries
            .borrow_mut()
            .insert(account.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        if let Some(err) = &self.fail {
            return Err(err.clone());
        }
        self.entries.borrow_mut().remove(account);
        Ok(())
    }
}

fn count_key(el: &rune::El, wanted: &str) -> usize {
    usize::from(el.key.as_deref() == Some(wanted))
        + el.children
            .iter()
            .map(|child| count_key(child, wanted))
            .sum::<usize>()
}

fn test_state() -> State {
    State {
        auth_auto: false,
        ..State::default()
    }
}

#[test]
fn dialog_opens_closes_and_switches_tabs() {
    let mut s = test_state();
    assert!(!s.import_open);
    assert_eq!(s.import_tab, Tab::Paper);

    s.open_import();
    assert!(s.import_open);
    let paper_el = crate::screens::import_dialog::overlay(&s, Palette::new(true)).expect("open");
    assert_eq!(count_key(&paper_el, "imp-paper"), 1);
    assert_eq!(count_key(&paper_el, "imp-figma"), 0);

    s.import_status = Some("stale".to_owned());
    s.select_import_tab(Tab::Figma);
    assert_eq!(s.import_tab, Tab::Figma);
    assert!(s.import_status.is_none(), "tab switch clears stale status");
    let figma_el = crate::screens::import_dialog::overlay(&s, Palette::new(true)).expect("open");
    assert_eq!(count_key(&figma_el, "imp-figma"), 1);
    assert_eq!(count_key(&figma_el, "imp-go"), 1);

    s.import_paste_wanted = true;
    s.import_pick_wanted = true;
    s.close_import();
    assert!(!s.import_open);
    assert!(!s.import_paste_wanted);
    assert!(!s.import_pick_wanted);
    assert!(crate::screens::import_dialog::overlay(&s, Palette::new(true)).is_none());
}

#[test]
fn paper_import_lands_offline_persists_report_and_undo_removes_it() {
    let mut s = test_state();
    crate::scenes::scene_live(&mut s);
    let pages_before = client::page::all(&s.doc.editor).len();

    let source = r#"
export default function Hero() {
  return (
    <div className="flex flex-col gap-4 p-6">
      <span>Hello Fresh</span>
    </div>
  );
}
"#;
    s.open_import();
    s.import_source(source);

    assert!(!s.import_open, "dialog closes on successful import");
    assert!(s.import_report_open, "report modal opens after import");
    assert_eq!(
        client::page::all(&s.doc.editor).len(),
        pages_before + 1,
        "offline import adds a new page"
    );

    let stored = importer::stored(&s).expect("report persisted on root");
    assert!(stored["counts"]["mapped"].as_u64().unwrap_or(0) > 0);
    assert_eq!(stored["total"], stored["count"]);

    let report_el =
        crate::screens::import_dialog::report_overlay(&s, Palette::new(true)).expect("report");
    assert_eq!(count_key(&report_el, "import-report-card"), 1);
    assert_eq!(count_key(&report_el, "rep-detail-toggle"), 1);

    s.toggle_import_detail();
    let expanded =
        crate::screens::import_dialog::report_overlay(&s, Palette::new(true)).expect("expanded");
    assert_eq!(count_key(&expanded, "rep-entries-scroll"), 1);

    // Code tab displays the stored report section too.
    let code = crate::screens::jsx_panel::code_mode(&s, Palette::new(true));
    assert!(
        code.iter()
            .any(|el| count_key(el, "jsx-import-report") == 1),
        "Code tab renders persisted import report"
    );

    // Undo removes the last write, which is the stored import report.
    s.undo();
    assert!(
        importer::stored(&s).is_none(),
        "undo removes persisted import report"
    );
}

#[test]
fn figma_token_store_mock_saves_loads_clears_and_reports_errors() {
    let mut s = test_state();
    let store = MockStore::default();

    s.refresh_figma_token_status_with(&store);
    assert!(!s.figma_has_token);

    s.figma_token_input.text = "figd_super_secret_value".to_owned();
    s.save_figma_token_with(&store);
    assert!(s.figma_has_token);
    assert!(
        s.figma_token_input.text.is_empty(),
        "token input cleared immediately after saving"
    );
    assert_eq!(
        store.load(crate::figma::TOKEN_ACCOUNT).unwrap().as_deref(),
        Some("figd_super_secret_value")
    );
    assert!(
        !s.import_status
            .as_deref()
            .unwrap_or("")
            .contains("figd_super_secret_value")
    );

    s.clear_figma_token_with(&store);
    assert!(!s.figma_has_token);
    assert_eq!(store.load(crate::figma::TOKEN_ACCOUNT).unwrap(), None);

    let broken = MockStore::failing("keychain locked");
    s.figma_token_input.text = "figd_another_secret".to_owned();
    s.save_figma_token_with(&broken);
    assert!(!s.figma_has_token);
    let status = s.import_status.as_deref().unwrap_or("");
    assert!(status.contains("keychain locked"), "{status}");
    assert!(!status.contains("figd_another_secret"), "{status}");
}

#[test]
fn figma_url_validation_error_never_leaks_token() {
    let mut s = test_state();
    let store = MockStore::default();
    let secret = "figd_never_leak_this_token";

    s.open_import();
    s.select_import_tab(Tab::Figma);
    s.figma_url.text = "https://example.com/not-figma".to_owned();
    s.figma_token_input.text = secret.to_owned();
    s.start_figma_import_with(&store);

    assert!(!s.figma_busy, "invalid URL does not spawn a worker");
    assert!(s.figma_rx.is_none());
    let status = s.import_status.as_deref().unwrap_or("");
    assert!(status.contains("valid Figma"), "{status}");
    assert!(
        !status.contains(secret),
        "token leaked into status: {status}"
    );
}

#[test]
fn figma_prepared_merges_conflicting_tokens_without_clobbering() {
    let mut s = test_state();
    crate::scenes::scene_live(&mut s);

    // Seed a known color token in the document theme.
    let existing_val = "#112233";
    match client::theme::node(&s.doc.editor) {
        Some(node) => {
            s.doc
                .run(client::Command::Set {
                    node,
                    key: "--color-brand".to_owned(),
                    value: existing_val.to_owned(),
                })
                .expect("seed token");
        }
        None => {
            s.doc
                .run(client::theme::create(&[(
                    doc::Namespace::Color,
                    "brand",
                    existing_val,
                )]))
                .expect("create theme");
        }
    }

    let mut frame = doc::jsx::Node::element("div");
    frame.set("class", "w-[100px] h-[40px] bg-brand-figma");
    let prepared = import::figma::Prepared {
        name: "Mock Figma".to_owned(),
        pages: vec![import::figma::Page {
            name: "Imported".to_owned(),
            frames: vec![import::figma::WireNode::from_node(&frame)],
        }],
        components: Vec::new(),
        tokens: vec![("--color-brand".to_owned(), "#0D99FF".to_owned())],
        report: import::report::Report::new(),
    };

    s.apply_figma_import(prepared, Vec::new());
    let theme = client::theme::of(&s.doc.editor);
    let tokens = theme.tokens();
    assert!(
        tokens
            .iter()
            .any(|(ns, name, val)| *ns == doc::Namespace::Color
                && *name == "brand"
                && *val == existing_val),
        "existing token value preserved"
    );
    assert!(
        tokens
            .iter()
            .any(|(ns, name, val)| *ns == doc::Namespace::Color
                && *name == "brand-figma"
                && *val == "#0D99FF"),
        "conflicting token arrived suffixed"
    );
    let stored = importer::stored(&s).expect("report saved");
    assert_eq!(stored["counts"]["tokenConflicts"], 1);
    assert_eq!(stored["tokenConflicts"][0]["arrivedAs"], "brand-figma");
}

#[test]
fn apply_auto_layout_refusal_shows_reject_toast() {
    let mut s = State::default();
    crate::scenes::scene_live(&mut s);
    let page = crate::document::page(&s.doc.editor).expect("a page");
    let insert = |s: &mut State, parent, class: &str| {
        s.doc
            .run(client::Command::Insert {
                parent,
                place: client::Place::Last,
                props: vec![
                    (client::tree::TAG.to_owned(), "div".to_owned()),
                    (client::layout::CLASS.to_owned(), class.to_owned()),
                ],
            })
            .expect("insert")
            .ops
            .iter()
            .find_map(|op| match op {
                crdt::Op::InsertNode { node, .. } => Some(*node),
                _ => None,
            })
            .expect("node id")
    };
    let frame = insert(&mut s, page, "w-[320px] h-[56px]");
    for left in [16, 68, 120] {
        insert(
            &mut s,
            frame,
            &format!("absolute left-[{left}px] top-[12px] w-[40px] h-[32px]"),
        );
    }
    s.doc.editor.selection_mut().select(frame);
    s.begin_auto_layout();
    assert!(s.convert.is_some(), "preview is open");

    // Delete the frame while the preview strip is open so Apply fails.
    s.doc
        .run(client::Command::Remove { nodes: vec![frame] })
        .expect("remove frame");
    s.apply_auto_layout();

    assert!(s.convert.is_none());
    let toast = s.toasts.last().expect("reject toast shown");
    assert!(matches!(toast.tone, crate::toast::Tone::Reject));
    assert!(
        toast.title.contains("auto layout"),
        "toast title: {}",
        toast.title
    );
}
