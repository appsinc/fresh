//! Applying a Paper import through the editing loop.
//!
//! `crates/import` parses and reports; it owns no document. This is the
//! client half: the result lands through [`Live::run`] like every other
//! edit, so the import is undoable, synced, and visible to MCP's op drain.
//! There is no privileged path (D-020): what `import_paper` writes over MCP
//! and what this writes from the dialog are the same properties on the same
//! kinds of nodes.
//!
//! The report is written onto the document root under
//! [`import::REPORT_KEY`], pre-capped, which is what makes `import_report`
//! and the Code tab read the same bytes on every host; see that constant's
//! docs for why the document and not a side table.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use crdt::{NodeId, Op};
use import::paper::Import;
use sync::{Reopen, Transport};

use crate::command::{Command, Place, Refusal};
use crate::editor::ROOT;
use crate::live::Live;
use crate::{component, page, theme};

/// What an applied import left behind.
#[derive(Debug)]
pub struct Outcome {
    /// The new page, selected and ready to frame.
    pub page: NodeId,
    /// Every op the application produced, for the shell's agent log.
    pub ops: Vec<Op>,
}

/// Land an [`Import`] in the open document: tokens onto the theme node,
/// components as definitions (an existing name is updated, never
/// duplicated), the page as a new `#page`, and the report on the root.
///
/// # Errors
/// A [`Refusal`] from the editor. None is expected (every command is built
/// against ids this function just created), so a refusal means a bug, and
/// the partial import stays visible rather than vanishing.
pub fn apply<T: Transport + Reopen>(
    doc: &mut Live<T>,
    import: &Import,
    page_name: &str,
) -> Result<Outcome, Refusal> {
    let mut ops: Vec<Op> = Vec::new();
    let mut run = |doc: &mut Live<T>, command: Command| -> Result<crate::Applied, Refusal> {
        let applied = doc.run(command)?;
        ops.extend(applied.ops.iter().cloned());
        Ok(applied)
    };

    // Tokens first: classes in the arriving trees reference them.
    if !import.tokens.is_empty() {
        match theme::node(&doc.editor) {
            Some(node) => {
                for (ns, name, value) in &import.tokens {
                    run(
                        doc,
                        Command::Set {
                            node,
                            key: doc::Theme::property(*ns, name),
                            value: value.clone(),
                        },
                    )?;
                }
            }
            None => {
                let tokens: Vec<(doc::Namespace, &str, &str)> = import
                    .tokens
                    .iter()
                    .map(|(ns, name, value)| (*ns, name.as_str(), value.as_str()))
                    .collect();
                run(doc, theme::create(&tokens))?;
            }
        }
    }

    // Components: an existing definition of the same name is updated in
    // place, so a re-import never leaves two Buttons.
    for arriving in &import.components {
        let existing = component::nodes(&doc.editor).into_iter().find(|node| {
            doc.editor.document().get(*node, component::NAME) == Some(arriving.name.as_str())
        });
        match existing {
            Some(node) => run(
                doc,
                Command::Set {
                    node,
                    key: component::SOURCE.to_owned(),
                    value: arriving.source.clone(),
                },
            )?,
            None => run(doc, component::declare(&arriving.name, &arriving.source))?,
        };
    }

    // The page, then its subtree. A child's parent has to exist before the
    // child's insert can name it, so ids are scraped from each step's ops.
    let applied = run(doc, page::create(page_name))?;
    let page = created(&applied.ops).ok_or(Refusal::Empty)?;

    let mut stack: Vec<(NodeId, &doc::jsx::Node)> = alloc::vec![(page, &import.page.root)];
    while let Some((parent, source)) = stack.pop() {
        let props: Vec<(String, String)> = source
            .props()
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect();
        let applied = run(
            doc,
            Command::Insert {
                parent,
                place: Place::Last,
                props,
            },
        )?;
        let node = created(&applied.ops).ok_or(Refusal::Empty)?;
        for child in source.children().iter().rev() {
            stack.push((node, child));
        }
    }

    // The receipts, last, so a report only ever describes content that is
    // actually in the document.
    run(
        doc,
        Command::Set {
            node: ROOT,
            key: import::REPORT_KEY.to_owned(),
            value: import::serial::to_string(&import.report),
        },
    )?;

    Ok(Outcome { page, ops })
}

/// The report the document carries, if an import ever ran on it.
#[must_use]
pub fn stored_report(editor: &crate::Editor) -> Option<serde_json::Value> {
    let stored = editor.document().get(ROOT, import::REPORT_KEY)?;
    serde_json::from_str(stored).ok()
}

/// The node a batch created.
fn created(ops: &[Op]) -> Option<NodeId> {
    ops.iter().find_map(|op| match op {
        Op::InsertNode { node, .. } => Some(*node),
        _ => None,
    })
}
