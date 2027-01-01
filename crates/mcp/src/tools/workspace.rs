//! The workspace tools: everything the dashboard lets a person do.
//!
//! The inventory is taken from the screen rather than invented here — D-094
//! says parity is measured against what a person can actually do, so the list
//! is `apps/desktop/src/manage.rs`'s actions, one tool each.
//!
//! # What is deliberately absent
//!
//! - **Scrolling, the grid/list toggle, collapsing the rail.** Things a
//!   person does only in order to *look*. An agent reads state and has no
//!   viewport, so there is nothing for a tool to do (D-094).
//! - **`switch_workspace`.** Every tool takes the workspace as an argument
//!   instead, for the reason a shell tool takes a path rather than having a
//!   `cd`: hidden session state makes a call's meaning depend on what
//!   happened before it, and an agent retrying one would act somewhere else.
//! - **`delete_file`.** The trash is a state, not a delete (D-12).
//!   `archive_file` is the destructive-looking operation and it is
//!   reversible; a hard delete has no button in the product either.
//! - **Members and invitations.** D-14 is a screen we have not finished, and
//!   a tool that invited people to a workspace before the product could show
//!   them is a tool we would have to keep working forever.
//!
//! # Token budget
//!
//! Every read here returns ids, names and timestamps — never a document, and
//! never a nested tree. `list_files` pages, caps, and reports `total` beside
//! `count` so a truncated answer never looks complete. Writes acknowledge
//! what changed rather than returning the list again. D-094 is the decision;
//! this module is where it is either kept or broken.

use crate::tool::{Scope, Tool, ToolError, ToolResult};
use crate::workspace::{Command, FileRow, Kind, ProjectRow, Workspace};
use serde_json::{Value, json};

/// The workspace tools, reads first.
#[must_use]
pub fn all() -> Vec<Tool> {
    vec![
        Tool {
            name: "list_workspaces",
            mutates: false,
            scope: Scope::Workspace,
            description: "The workspaces you can use, with your role in each. Start here: \
                          every other tool takes a workspace id.",
            input_schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
        },
        Tool {
            name: "list_projects",
            mutates: false,
            scope: Scope::Workspace,
            description: "The projects in a workspace. Ids and names only.",
            input_schema: json!({
                "type": "object",
                "properties": { "workspace": ws_arg() },
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "list_files",
            mutates: false,
            scope: Scope::Workspace,
            description: "Files in a workspace, newest first. Returns ids, names and edit \
                          times — never the documents; call get_document with an id for \
                          that. Paged: check `total` against `count` and pass `cursor` for \
                          more.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "workspace": ws_arg(),
                    "project": {
                        "type": ["string", "null"],
                        "description": "Only this project. null for files not in any project. \
                                        Omit for all.",
                    },
                    "archived": { "type": "boolean", "description": "Include the trash. Default false." },
                    "limit": { "type": "integer", "description": "Rows per page, to 200. Default 50." },
                    "cursor": { "type": "string", "description": "From a previous `next`." },
                },
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "search_files",
            mutates: false,
            scope: Scope::Workspace,
            description: "Files whose name matches, the way the app's own search matches. \
                          Same shape and paging as list_files.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "What to look for." },
                    "workspace": ws_arg(),
                    "limit": { "type": "integer", "description": "Rows per page, to 200. Default 50." },
                    "cursor": { "type": "string", "description": "From a previous `next`." },
                },
                "required": ["query"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "create_file",
            mutates: true,
            scope: Scope::Workspace,
            description: "A new, empty file. Returns its id, which you can open immediately \
                          — the id exists before the write lands, and calling again with \
                          the same one is not a second file.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "name": { "type": "string", "description": "Omit and the product names it." },
                    "workspace": ws_arg(),
                    "project": { "type": ["string", "null"], "description": "Put it in this project." },
                },
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "rename_file",
            mutates: true,
            scope: Scope::Workspace,
            description: "Rename a file. The id stays the same, so anything holding it \
                          keeps working.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file": file_arg(),
                    "name": { "type": "string" },
                    "workspace": ws_arg(),
                },
                "required": ["file", "name"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "move_file",
            mutates: true,
            scope: Scope::Workspace,
            description: "Move a file into a project, or out of every project with null.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "file": file_arg(),
                    "project": { "type": ["string", "null"], "description": "null for the workspace root." },
                    "workspace": ws_arg(),
                },
                "required": ["file", "project"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "archive_file",
            mutates: true,
            scope: Scope::Workspace,
            description: "Put a file in the trash. Reversible — restore_file brings it back, \
                          and nothing in this surface deletes a file permanently.",
            input_schema: json!({
                "type": "object",
                "properties": { "file": file_arg(), "workspace": ws_arg() },
                "required": ["file"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "restore_file",
            mutates: true,
            scope: Scope::Workspace,
            description: "Take a file back out of the trash, into the project it came from.",
            input_schema: json!({
                "type": "object",
                "properties": { "file": file_arg(), "workspace": ws_arg() },
                "required": ["file"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "create_project",
            mutates: true,
            scope: Scope::Workspace,
            description: "A new project to group files in.",
            input_schema: json!({
                "type": "object",
                "properties": { "name": { "type": "string" }, "workspace": ws_arg() },
                "required": ["name"],
                "additionalProperties": false,
            }),
        },
        Tool {
            name: "rename_project",
            mutates: true,
            scope: Scope::Workspace,
            description: "Rename a project. The files in it are untouched.",
            input_schema: json!({
                "type": "object",
                "properties": {
                    "project": { "type": "string", "description": "Project id." },
                    "name": { "type": "string" },
                    "workspace": ws_arg(),
                },
                "required": ["project", "name"],
                "additionalProperties": false,
            }),
        },
    ]
}

/// Dispatch, by name.
///
/// # Errors
/// The tool's own reason, structured so an agent can fix itself.
pub fn call<W: Workspace>(host: &mut W, name: &str, args: &Value) -> Result<ToolResult, ToolError> {
    match name {
        "list_workspaces" => list_workspaces(host),
        "list_projects" => list_projects(host, args),
        "list_files" | "search_files" => list_files(host),
        "create_file" => create_file(host, args),
        "rename_file" => rename_file(host, args),
        "move_file" => move_file(host, args),
        "archive_file" => set_archived(host, args, true),
        "restore_file" => set_archived(host, args, false),
        "create_project" => create_project(host, args),
        "rename_project" => rename_project(host, args),
        "upload_asset" => super::assets::upload_asset(host, args),
        "list_comments" | "add_comment" | "resolve_comment" => {
            super::comments::call(host, name, args)
        }
        _ => Err(super::document::unknown(name)),
    }
}

// ---- reads -----------------------------------------------------------------

fn list_workspaces<W: Workspace>(host: &W) -> Result<ToolResult, ToolError> {
    Ok(ToolResult::read(json!({
        "workspaces": host.workspaces(),
        "current": host.current(),
    })))
}

fn list_projects<W: Workspace>(host: &W, args: &Value) -> Result<ToolResult, ToolError> {
    // Resolved even though the rows are already scoped to it, so naming a
    // workspace you are not in is an error rather than an empty list. An
    // empty list is the answer to a different question.
    let workspace = workspace_of(host, args)?;
    Ok(ToolResult::read(json!({
        "workspace": workspace,
        "projects": host.projects(),
    })))
}

/// `list_files` and `search_files` both land here.
///
/// The query ran in the transport — `workspace::plan` turned the arguments
/// into it before this call existed — so there is nothing left to filter.
/// Doing it again here would be a second, differently-wrong implementation
/// of the same predicate.
fn list_files<W: Workspace>(host: &W) -> Result<ToolResult, ToolError> {
    let page = host.files();
    Ok(ToolResult::read(json!({
        "files": page.rows,
        "count": page.rows.len(),
        // **`total` is not decoration.** It is the only way a caller can tell
        // a complete answer from a truncated one, and a truncated answer that
        // looks complete is the trap `AGENTS.md` records (D-094).
        "total": page.total,
        "next": page.next,
    })))
}

// ---- writes ----------------------------------------------------------------

fn create_file<W: Workspace>(host: &mut W, args: &Value) -> Result<ToolResult, ToolError> {
    let workspace = workspace_of(host, args)?;
    let project = optional_project(host, args)?;
    let id = host.mint(Kind::File);
    // **The product names an unnamed file** (D-086), and the host is what
    // knows the naming. An empty string would be a file nobody can find.
    let name = match text(args, "name") {
        Some(name) if !name.trim().is_empty() => name,
        _ => String::new(),
    };

    host.stage(Command::CreateFile {
        id: id.clone(),
        workspace: workspace.clone(),
        name: name.clone(),
        project: project.clone(),
    })
    .map_err(refused)?;

    Ok(ToolResult::read(json!({
        "file": id,
        "workspace": workspace,
        "project": project,
        // Echoed only when the caller chose it. Reporting a name the product
        // is about to pick would be reporting a guess as a fact.
        "name": if name.is_empty() { Value::Null } else { Value::String(name) },
    })))
}

fn rename_file<W: Workspace>(host: &mut W, args: &Value) -> Result<ToolResult, ToolError> {
    let file = file_of(host, args)?;
    let name = required(args, "name")?;
    host.stage(Command::RenameFile {
        id: file.id.clone(),
        name: name.clone(),
    })
    .map_err(refused)?;
    Ok(ToolResult::read(
        json!({ "file": file.id, "name": name, "was": file.name }),
    ))
}

fn move_file<W: Workspace>(host: &mut W, args: &Value) -> Result<ToolResult, ToolError> {
    let file = file_of(host, args)?;
    // Required, and `null` is one of its values — "move it out of every
    // project" has to be expressible, and omitting the argument cannot mean
    // it, because omitting an argument is how a caller says nothing at all.
    if args.get("project").is_none() {
        return Err(ToolError::MissingParameter {
            parameter: "project",
        });
    }
    let project = optional_project(host, args)?;
    host.stage(Command::MoveFile {
        id: file.id.clone(),
        project: project.clone(),
    })
    .map_err(refused)?;
    Ok(ToolResult::read(
        json!({ "file": file.id, "project": project, "was": file.project }),
    ))
}

fn set_archived<W: Workspace>(
    host: &mut W,
    args: &Value,
    archived: bool,
) -> Result<ToolResult, ToolError> {
    let file = file_of(host, args)?;
    host.stage(Command::SetFileArchived {
        id: file.id.clone(),
        archived,
    })
    .map_err(refused)?;
    Ok(ToolResult::read(json!({
        "file": file.id,
        "archived": archived,
        // Said plainly, because "archive" reads as "delete" to anyone who has
        // not read the schema, and an agent that believes it destroyed
        // something behaves differently afterwards.
        "reversible": true,
    })))
}

fn create_project<W: Workspace>(host: &mut W, args: &Value) -> Result<ToolResult, ToolError> {
    let workspace = workspace_of(host, args)?;
    let name = required(args, "name")?;
    let id = host.mint(Kind::Project);
    host.stage(Command::CreateProject {
        id: id.clone(),
        workspace: workspace.clone(),
        name: name.clone(),
    })
    .map_err(refused)?;
    Ok(ToolResult::read(
        json!({ "project": id, "workspace": workspace, "name": name }),
    ))
}

fn rename_project<W: Workspace>(host: &mut W, args: &Value) -> Result<ToolResult, ToolError> {
    let id = required(args, "project")?;
    let project = project_by_id(host, &id)?;
    let name = required(args, "name")?;
    host.stage(Command::RenameProject {
        id: project.id.clone(),
        name: name.clone(),
    })
    .map_err(refused)?;
    Ok(ToolResult::read(
        json!({ "project": project.id, "name": name, "was": project.name }),
    ))
}

// ---- argument resolution ---------------------------------------------------

/// Which workspace this call means.
///
/// Named, or the host's current one. **Never the first row**: an agent
/// writing into the wrong workspace is the one mistake here that nobody
/// notices until much later.
fn workspace_of<W: Workspace>(host: &W, args: &Value) -> Result<String, ToolError> {
    match text(args, "workspace") {
        Some(named) => {
            if host.workspaces().iter().any(|w| w.id == named) {
                Ok(named)
            } else {
                Err(ToolError::NoSuchWorkspace { workspace: named })
            }
        }
        None => host
            .current()
            .map(ToOwned::to_owned)
            .ok_or(ToolError::NoWorkspace),
    }
}

pub(super) fn file_of<W: Workspace>(host: &W, args: &Value) -> Result<FileRow, ToolError> {
    let id = required(args, "file")?;
    host.files()
        .rows
        .iter()
        .find(|f| f.id == id)
        .cloned()
        .ok_or(ToolError::NoSuchFile { file: id })
}

fn project_by_id<W: Workspace>(host: &W, id: &str) -> Result<ProjectRow, ToolError> {
    host.projects()
        .iter()
        .find(|p| p.id == id)
        .cloned()
        .ok_or_else(|| ToolError::NoSuchProject {
            project: id.to_owned(),
        })
}

/// `project` as an argument that may be absent, null, or a real id.
fn optional_project<W: Workspace>(host: &W, args: &Value) -> Result<Option<String>, ToolError> {
    match args.get("project") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(id)) => project_by_id(host, id).map(|p| Some(p.id)),
        Some(other) => Err(ToolError::BadParameter {
            parameter: "project",
            expected: "a project id or null",
            got: other.to_string(),
        }),
    }
}

pub(super) fn text(args: &Value, key: &str) -> Option<String> {
    args.get(key).and_then(Value::as_str).map(ToOwned::to_owned)
}

pub(super) fn required(args: &Value, key: &'static str) -> Result<String, ToolError> {
    match args.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Ok(s.clone()),
        Some(Value::String(_)) => Err(ToolError::BadParameter {
            parameter: key,
            expected: "a non-empty string",
            got: "\"\"".to_owned(),
        }),
        Some(other) => Err(ToolError::BadParameter {
            parameter: key,
            expected: "a string",
            got: other.to_string(),
        }),
        None => Err(ToolError::MissingParameter { parameter: key }),
    }
}

pub(super) fn refused(e: crate::HostError) -> ToolError {
    ToolError::HostRefused { message: e.message }
}

/// The `workspace` argument, worded once.
///
/// A function rather than a constant because `json!` is not const, and one
/// definition rather than six because an agent that reads two different
/// explanations of one argument concludes there are two arguments.
fn ws_arg() -> Value {
    json!({
        "type": "string",
        "description": "Workspace id from list_workspaces. Omit to use the one you are in.",
    })
}

fn file_arg() -> Value {
    json!({ "type": "string", "description": "File id from list_files." })
}
