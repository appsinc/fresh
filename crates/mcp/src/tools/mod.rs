//! The registry: one list, two halves.
//!
//! [`document`] reaches the node tree through [`Host`](crate::Host);
//! [`workspace`] reaches files and projects through
//! [`Workspace`](crate::workspace::Workspace). An agent sees one surface and
//! does not know there are two, which is the point — D-094 says the client
//! and the tool surface are one product, and a seam an agent can feel is a
//! seam that will diverge.
//!
//! **The list is the only source of truth about the surface.** `mutates` and
//! `scope` both live on the descriptor rather than in `apps/api`, because a
//! list kept in a transport drifts the first time a tool is added — silently,
//! and in the direction of allowing writes.

pub(crate) mod assets;
mod autolayout;
pub(crate) mod colour;
mod comments;
pub(crate) mod components;
mod creative;
mod creative_code;
pub mod document;
mod import;
mod invite_ready;
mod motion_tools;
mod pages;
mod proto;
mod reads;
mod structure;
pub(crate) mod svg;
mod theme;
mod vector_motion;
mod vector_parse;
pub mod workspace;

use crate::tool::{Scope, Tool};

/// Every tool, document first.
///
/// Order is what a harness shows a model, and the document tools are the
/// ones an agent reaches for after it has found a file. Reads come before
/// writes within each half for the same reason.
#[must_use]
pub fn all() -> Vec<Tool> {
    let mut tools = document::all();
    tools.extend(autolayout::tools());
    tools.extend(proto::tools());
    tools.extend(import::tools());
    tools.extend(invite_ready::tools());
    tools.extend(creative::tools());
    tools.extend(vector_motion::tools());
    tools.extend(workspace::all());
    tools.extend(comments::all());
    tools.extend(assets::tools());
    tools
}

/// Whether a tool changes anything, by name.
///
/// The transport asks before dispatching, so an unknown name counts as
/// mutating: refusing a read we do not recognise is recoverable, and allowing
/// a write we do not recognise is not.
#[must_use]
pub fn mutates(name: &str) -> bool {
    all()
        .into_iter()
        .find(|t| t.name == name)
        .is_none_or(|t| t.mutates)
}

/// Which half serves this tool.
///
/// `None` for a name nobody serves. The transport uses it to decide where a
/// call goes — a document call to the file's Durable Object, a workspace call
/// to the product tables — and must not guess from the name.
#[must_use]
pub fn scope(name: &str) -> Option<Scope> {
    all().into_iter().find(|t| t.name == name).map(|t| t.scope)
}

#[cfg(test)]
mod tests {
    use super::{Scope, all, mutates, scope};

    /// **No two tools share a name.** Two halves contributing to one list is
    /// exactly how a collision gets introduced, and `tools/list` would show
    /// both while `call` reached only the first.
    #[test]
    fn every_tool_name_is_unique() {
        let mut names: Vec<&str> = all().iter().map(|t| t.name).collect();
        let before = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(before, names.len(), "two tools share a name");
    }

    /// Every tool says what it is for, in a sentence an agent reads before
    /// deciding. An empty description is a tool nobody will call correctly.
    #[test]
    fn every_tool_describes_itself_and_its_arguments() {
        for tool in all() {
            assert!(
                !tool.description.is_empty(),
                "{} has no description",
                tool.name
            );
            assert_eq!(
                tool.input_schema.get("type").and_then(|t| t.as_str()),
                Some("object"),
                "{}'s schema is not an object",
                tool.name,
            );
            assert_eq!(
                tool.input_schema.get("additionalProperties"),
                Some(&serde_json::json!(false)),
                "{} accepts arguments it does not document",
                tool.name,
            );
        }
    }

    /// An unknown name is treated as a write. Stated as a test because the
    /// safe direction is not the obvious one, and someone will one day
    /// "simplify" `is_none_or` into `is_some_and`.
    #[test]
    fn an_unknown_tool_counts_as_mutating() {
        assert!(mutates("drop_everything"));
        assert!(!mutates("list_files"));
        assert!(mutates("create_file"));
    }

    /// The transport routes on this, so a name nobody serves must say so
    /// rather than defaulting to a half that would then answer it wrongly.
    #[test]
    fn scope_knows_both_halves_and_admits_a_stranger() {
        assert_eq!(scope("get_document"), Some(Scope::Document));
        assert_eq!(scope("list_files"), Some(Scope::Workspace));
        assert_eq!(scope("nonsense"), None);
    }

    /// **Parity, as a test** (D-094). Every action the dashboard performs has
    /// a tool. The list is the screen's, not the surface's — deriving it from
    /// the tools would make this test assert that the tools are the tools.
    ///
    /// When the dashboard grows an action, this fails until MCP grows with
    /// it, which is the whole mechanism D-094 asks for.
    #[test]
    fn every_dashboard_action_has_a_tool() {
        const ACTIONS: [(&str, &str); 10] = [
            ("switch workspace", "list_workspaces"),
            ("open the project list", "list_projects"),
            ("new project", "create_project"),
            ("rename project", "rename_project"),
            ("see the files", "list_files"),
            ("search", "search_files"),
            ("new file", "create_file"),
            ("rename file", "rename_file"),
            ("move file into a project", "move_file"),
            ("send to the trash", "archive_file"),
        ];
        let names: Vec<&str> = all().iter().map(|t| t.name).collect();
        for (action, tool) in ACTIONS {
            assert!(
                names.contains(&tool),
                "a person can {action} and an agent cannot: `{tool}` is missing",
            );
        }
    }

    /// Every editor action a person can take has a tool too.
    ///
    /// **The same rule as the dashboard's, one screen along.** `AGENTS.md`
    /// makes this mechanical rather than remembered: take the screen's
    /// inventory of actions and name the tool for each, and a gap is a task
    /// rather than a footnote. A capability that exists only behind a mouse is
    /// one we have not shipped (D-020).
    ///
    /// Actions still missing a tool are listed here commented out, so the list
    /// is the plan rather than only the score.
    #[test]
    fn every_editor_action_has_a_tool() {
        const ACTIONS: [(&str, &str); 35] = [
            // Phase E (0046): the context menu's Select same, answered as
            // ids because an agent has no selection to replace.
            ("select nodes sharing a trait", "select_same"),
            ("read the document", "get_document"),
            ("inspect a node", "get_node"),
            ("read the theme", "get_tokens"),
            ("change any property", "set_properties"),
            ("draw a frame", "create_frame"),
            ("write some text", "create_text"),
            ("resize a node", "resize_node"),
            ("drag a layer to reorder it", "move_node"),
            // A rename is a property, and `set_properties` writes `name` like
            // any other. A tool of its own would be a second way to say the
            // same thing, and a tool surface is a token budget.
            ("rename a layer", "set_properties"),
            ("see the pages", "list_pages"),
            ("add a page", "create_page"),
            // Aligning writes the parent's `justify-*` / `items-*`, which is
            // a class like any other. A tool of its own would have to decide
            // main-axis from cross-axis for the agent, which is the one thing
            // an agent reading the class can already see.
            ("align a selection", "set_properties"),
            ("make a component", "create_component"),
            ("place an instance", "place_instance"),
            ("detach an instance", "detach_node"),
            ("duplicate a layer", "duplicate_node"),
            ("group a selection", "group_nodes"),
            ("set a theme variable", "set_token"),
            ("delete a theme variable", "remove_token"),
            ("rename a theme variable", "rename_token"),
            ("copy a node as JSX source", "get_jsx"),
            ("search the file", "search_nodes"),
            ("delete a layer", "remove_node"),
            // Phase D (0045): the Image tool's two halves.
            ("upload an image", "upload_asset"),
            ("place an image", "place_image"),
            // Phase F (0047): import and auto-layout conversion.
            ("convert to auto layout", "convert_to_auto_layout"),
            ("import a Paper export", "import_paper"),
            ("import a Figma file", "import_figma"),
            ("read the last import report", "import_report"),
            // Phase G (0048): prototyping interactions and flow inspection.
            ("wire a prototype interaction", "set_interaction"),
            ("list prototype flows", "list_flows"),
            ("inspect a frame's interactions", "interaction_report"),
            // Phase H (0049): invite-ready token export and a11y checks.
            ("export design tokens", "export_tokens"),
            ("check accessibility", "check_a11y"),
        ];
        // Not yet, and each is a line in `0013-editor-production.md`:
        //   export a node        -> export_node       (2)
        let names: Vec<&str> = all().iter().map(|t| t.name).collect();
        for (action, tool) in ACTIONS {
            assert!(
                names.contains(&tool),
                "a person can {action} and an agent cannot: `{tool}` is missing",
            );
        }
    }
}
