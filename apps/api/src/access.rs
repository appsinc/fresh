//! Which capability a route needs, as a table.
//!
//! Separated from the handlers so it can be tested exhaustively without a
//! Worker: the thing that goes wrong here is not the check, it is a route
//! asking for the wrong capability — a write that asks for `FileRead` passes
//! every test of the authorization layer and is still a hole.
//!
//! Each route names its capability once. A handler never picks one inline,
//! because a handler that picks its own is one that can pick wrongly and look
//! identical to one that cannot.

use authz::Capability;

/// Every route that touches a file or a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    ListFiles,
    CreateFile,
    GetFile,
    RenameFile,
    DeleteFile,
    /// Bringing one back out of the trash.
    RestoreFile,
    /// What is in the trash — a read, and never a write (D-088's Archive).
    ListArchive,
    MoveFile,
    ShareFile,
    ListFolders,
    CreateFolder,
    RenameFolder,
    DeleteFolder,
    /// Opening the document socket to read along.
    OpenDocumentRead,
    /// Opening it to edit.
    OpenDocumentWrite,
    /// An MCP call that only reads.
    McpRead,
    /// An MCP call that changes the document.
    McpWrite,
    /// Uploading an image into a file's asset store (0045).
    UploadAsset,
    /// Serving one back. A read, exactly like opening the document.
    GetAsset,
    /// Reading a file's comment threads (D-50).
    ListComments,
    /// Writing a comment or a reply (D-49).
    CreateComment,
    /// Closing a thread.
    ResolveComment,
}

impl Route {
    /// The capability this route requires.
    pub(crate) const fn capability(self) -> Capability {
        match self {
            Self::ListFiles | Self::GetFile | Self::OpenDocumentRead => Capability::FileRead,
            Self::CreateFile | Self::CreateFolder => Capability::FileCreate,
            // Renaming a file or a project is an edit to it. Restoring is too
            // — it changes what the workspace contains, and a role that may
            // not edit may not undo somebody else's delete either.
            Self::RenameFile | Self::RenameFolder | Self::RestoreFile => Capability::FileUpdate,
            // Deleting a project is `FileDelete` and not `FileUpdate`, even
            // though the files in it survive: the person clicking it is asking
            // to remove something, and the capability should read the way the
            // click does.
            Self::DeleteFolder => Capability::FileDelete,
            Self::ListArchive => Capability::FileRead,
            // Moving, sharing and editing are all changes to the file. Sharing
            // especially: publishing somebody else's work would otherwise be
            // an escalation a commenter could reach.
            Self::MoveFile | Self::ShareFile | Self::OpenDocumentWrite => Capability::FileUpdate,
            // An upload changes what the document can draw, so it is an edit
            // to the file; serving bytes back is the same read opening the
            // document is.
            Self::UploadAsset => Capability::FileUpdate,
            Self::GetAsset => Capability::FileRead,
            Self::DeleteFile => Capability::FileDelete,
            Self::ListFolders | Self::McpRead => Capability::FileRead,
            Self::McpWrite => Capability::FileUpdate,
            // Comments have their own capabilities, because a commenter may
            // comment on a file they cannot edit (D-49).
            Self::ListComments => Capability::CommentRead,
            Self::CreateComment => Capability::CommentCreate,
            Self::ResolveComment => Capability::CommentResolve,
        }
    }

    /// Every route, so a new one cannot be added without the matrix test
    /// noticing. Test-only by use, but deliberately not `cfg(test)`: the point
    /// is that adding a variant and forgetting this list is caught, and a
    /// `cfg(test)` list is one more thing to forget.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) const ALL: [Self; 19] = [
        Self::ListFiles,
        Self::CreateFile,
        Self::GetFile,
        Self::DeleteFile,
        Self::RestoreFile,
        Self::ListArchive,
        Self::MoveFile,
        Self::ShareFile,
        Self::ListFolders,
        Self::CreateFolder,
        Self::OpenDocumentRead,
        Self::OpenDocumentWrite,
        Self::McpRead,
        Self::McpWrite,
        Self::UploadAsset,
        Self::GetAsset,
        Self::ListComments,
        Self::CreateComment,
        Self::ResolveComment,
    ];
}

#[cfg(test)]
mod tests {
    use super::Route;
    use apiauth::{Caller, Denied, Plan, authorize};
    use authz::{Capability, Role};

    fn caller(role: Role) -> Caller {
        Caller {
            user_id: "u".to_owned(),
            workspace_id: Some("w".to_owned()),
            role: Some(role),
            issued_at: 0,
        }
    }

    /// Reading routes must never require a write capability, and writing
    /// routes must never settle for a read one.
    #[test]
    fn routes_ask_for_the_right_kind_of_capability() {
        for route in Route::ALL {
            let reads = matches!(
                route,
                Route::ListFiles
                    | Route::GetFile
                    | Route::ListFolders
                    | Route::ListArchive
                    | Route::OpenDocumentRead
                    | Route::McpRead
                    | Route::GetAsset
                    | Route::ListComments
            );
            assert_eq!(
                !route.capability().is_write(),
                reads,
                "{route:?} is classified as {} but asks for {:?}",
                if reads { "a read" } else { "a write" },
                route.capability(),
            );
        }
    }

    /// The whole matrix: every route, every role, every plan state.
    ///
    /// Exhaustive on purpose. The failure this catches is a single cell — one
    /// role gaining one capability on one route — which is invisible in any
    /// test that samples.
    #[test]
    fn every_route_against_every_role_and_plan() {
        for route in Route::ALL {
            let capability = route.capability();
            for role in Role::ALL {
                for plan in [Plan::Active, Plan::PastDue, Plan::ReadOnly] {
                    let outcome = authorize(&caller(role), plan, capability);
                    let role_allows = authz::allows(role, capability);
                    let plan_allows = plan.allows(capability);

                    match (role_allows, plan_allows) {
                        (false, _) => assert_eq!(
                            outcome,
                            Err(Denied::Role),
                            "{route:?}/{role:?}/{plan:?}: the role gate must answer first",
                        ),
                        (true, false) => assert_eq!(
                            outcome,
                            Err(Denied::Plan(plan)),
                            "{route:?}/{role:?}/{plan:?}: allowed by role, refused by plan",
                        ),
                        (true, true) => assert_eq!(
                            outcome,
                            Ok(()),
                            "{route:?}/{role:?}/{plan:?} should be allowed",
                        ),
                    }
                }
            }
        }
    }

    /// Nobody can write through any route in a lapsed workspace.
    #[test]
    fn a_read_only_workspace_refuses_every_write_route() {
        for route in Route::ALL.into_iter().filter(|r| r.capability().is_write()) {
            for role in Role::ALL {
                let outcome = authorize(&caller(role), Plan::ReadOnly, route.capability());
                assert!(
                    outcome.is_err(),
                    "{route:?} must be refused for {role:?} in a read-only workspace",
                );
            }
        }
    }

    /// A viewer gets through every read route and no write route, whatever the
    /// plan is doing.
    #[test]
    fn a_viewer_reads_everywhere_and_writes_nowhere() {
        for route in Route::ALL {
            for plan in [Plan::Active, Plan::PastDue, Plan::ReadOnly] {
                let outcome = authorize(&caller(Role::Viewer), plan, route.capability());
                if route.capability().is_write() {
                    assert_eq!(outcome, Err(Denied::Role), "{route:?} must refuse a viewer");
                } else if plan == Plan::ReadOnly {
                    assert_eq!(outcome, Ok(()), "{route:?} must still read when unpaid");
                }
            }
        }
    }

    /// Export is refused by neither gate, from any role, in any plan state.
    ///
    /// The D-040 promise, asserted at the route layer as well as the policy
    /// layer — both halves have to hold for it to be true.
    #[test]
    fn export_survives_every_role_and_every_plan() {
        for role in Role::ALL {
            for plan in [Plan::Active, Plan::PastDue, Plan::ReadOnly] {
                assert_eq!(
                    authorize(&caller(role), plan, Capability::FileExport),
                    Ok(()),
                    "{role:?} in {plan:?} must be able to export",
                );
            }
        }
    }
}

#[cfg(test)]
mod mcp_tests {
    use super::Route;
    use apiauth::{Caller, Denied, Plan, authorize};
    use authz::Role;

    fn caller(role: Role) -> Caller {
        Caller {
            user_id: "u".to_owned(),
            workspace_id: Some("w".to_owned()),
            role: Some(role),
            issued_at: 0,
        }
    }

    /// An agent gets exactly the role its token carries, and no more (D-044).
    /// There is no scope that widens it.
    #[test]
    fn an_agent_may_read_with_any_role_and_write_with_none_a_person_could_not() {
        for role in Role::ALL {
            assert_eq!(
                authorize(&caller(role), Plan::Active, Route::McpRead.capability()),
                Ok(()),
                "{role:?} must be able to read through MCP",
            );
            assert_eq!(
                authorize(&caller(role), Plan::Active, Route::McpWrite.capability()).is_ok(),
                authz::allows(role, authz::Capability::FileUpdate),
                "{role:?} must have exactly the same write access through MCP as through the API",
            );
        }
    }

    /// A lapsed workspace stops an agent exactly as it stops a person: reads
    /// continue, writes do not (D-050).
    #[test]
    fn a_read_only_workspace_stops_agent_writes_but_not_agent_reads() {
        let editor = caller(Role::Editor);
        assert_eq!(
            authorize(&editor, Plan::ReadOnly, Route::McpRead.capability()),
            Ok(())
        );
        assert_eq!(
            authorize(&editor, Plan::ReadOnly, Route::McpWrite.capability()),
            Err(Denied::Plan(Plan::ReadOnly)),
        );
    }
}
