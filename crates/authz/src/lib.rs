//! Who may do what, for the capabilities `apps/api` enforces.
//!
//! **One definition per capability, split by enforcer** (D-057). This crate
//! covers `file` and `comment`. `workspace`, `member` and `billing` are
//! `apps/auth`'s, defined once in its own matrix and never duplicated here —
//! two sources of truth for one permission question drift, and permission
//! drift fails *open*. A `cargo xtask` guardrail fails the build if the halves
//! start to overlap.
//!
//! No dependencies, on purpose: this is a decision table in the auth path, and
//! it compiles to every target `apps/api` does.

#![forbid(unsafe_code)]
#![no_std]

/// The four roles (D-043).
///
/// The stored names are better-auth's, because it owns the `member` table.
/// The *product* names — Owner, Can edit, Can comment, Can view — are
/// interface vocabulary (D-048) and belong to whatever renders them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// Owner. Everything, including billing and deleting the workspace.
    Owner,
    /// "Can edit", stored as `admin`.
    Editor,
    /// "Can comment", stored as `member`.
    Commenter,
    /// "Can view", stored as `viewer`.
    Viewer,
}

impl Role {
    /// Parse a stored role. Unknown roles are **not** a default — they are a
    /// refusal, because a typo that silently became `Viewer` would be a
    /// permission bug that looks like a data bug.
    #[must_use]
    pub fn from_stored(s: &str) -> Option<Self> {
        match s {
            "owner" => Some(Self::Owner),
            "admin" => Some(Self::Editor),
            "member" => Some(Self::Commenter),
            "viewer" => Some(Self::Viewer),
            _ => None,
        }
    }

    /// The name as stored in `member.role`.
    #[must_use]
    pub const fn as_stored(self) -> &'static str {
        match self {
            Self::Owner => "owner",
            Self::Editor => "admin",
            Self::Commenter => "member",
            Self::Viewer => "viewer",
        }
    }

    /// Whether this role is a paid seat (D-047). Here so that `apps/api` can
    /// answer "would inviting this person cost money" without a second table.
    #[must_use]
    pub const fn is_seat(self) -> bool {
        matches!(self, Self::Owner | Self::Editor)
    }

    /// Every role, for exhaustive tests.
    pub const ALL: [Self; 4] = [Self::Owner, Self::Editor, Self::Commenter, Self::Viewer];
}

/// What a caller wants to do. Only what `apps/api` enforces (D-057).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Capability {
    FileRead,
    /// Never refused — not by role, and not by plan state either (D-050,
    /// D-040). "Your work is not locked in" needs both halves to hold.
    FileExport,
    FileCreate,
    FileUpdate,
    FileDelete,
    CommentRead,
    CommentCreate,
    CommentResolve,
}

impl Capability {
    /// Whether this capability writes. Used by the plan gate, which stops
    /// writes and never stops reads.
    #[must_use]
    pub const fn is_write(self) -> bool {
        matches!(
            self,
            Self::FileCreate
                | Self::FileUpdate
                | Self::FileDelete
                | Self::CommentCreate
                | Self::CommentResolve
        )
    }

    pub const ALL: [Self; 8] = [
        Self::FileRead,
        Self::FileExport,
        Self::FileCreate,
        Self::FileUpdate,
        Self::FileDelete,
        Self::CommentRead,
        Self::CommentCreate,
        Self::CommentResolve,
    ];
}

/// The matrix, as a table rather than a chain of conditionals.
///
/// Written so the whole answer is readable at once: a reviewer should be able
/// to see what a viewer may do without following any control flow.
#[must_use]
pub const fn allows(role: Role, capability: Capability) -> bool {
    use Capability as C;
    use Role as R;
    match (role, capability) {
        // Everyone reads, and everyone exports.
        (_, C::FileRead | C::FileExport | C::CommentRead) => true,

        // Commenting is where "can comment" stops being a viewer.
        (R::Owner | R::Editor | R::Commenter, C::CommentCreate | C::CommentResolve) => true,
        (R::Viewer, C::CommentCreate | C::CommentResolve) => false,

        // Changing files is the seat boundary, and not by coincidence: the
        // roles that may edit are exactly the ones that cost money (D-047).
        (R::Owner | R::Editor, C::FileCreate | C::FileUpdate | C::FileDelete) => true,
        (R::Commenter | R::Viewer, C::FileCreate | C::FileUpdate | C::FileDelete) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::{Capability as C, Role as R, allows};

    #[test]
    fn every_role_may_read_and_export() {
        for role in R::ALL {
            assert!(allows(role, C::FileRead), "{role:?} must read");
            // D-040's promise, in code. If this fails, "your work is not
            // locked in" has quietly stopped being true.
            assert!(allows(role, C::FileExport), "{role:?} must export");
            assert!(allows(role, C::CommentRead), "{role:?} must read comments");
        }
    }

    #[test]
    fn only_seats_may_change_a_file() {
        for role in R::ALL {
            for cap in [C::FileCreate, C::FileUpdate, C::FileDelete] {
                assert_eq!(
                    allows(role, cap),
                    role.is_seat(),
                    "{role:?} vs {cap:?}: editing and paying are the same boundary",
                );
            }
        }
    }

    #[test]
    fn a_viewer_cannot_comment_but_a_commenter_can() {
        assert!(!allows(R::Viewer, C::CommentCreate));
        assert!(!allows(R::Viewer, C::CommentResolve));
        assert!(allows(R::Commenter, C::CommentCreate));
        assert!(allows(R::Commenter, C::CommentResolve));
    }

    #[test]
    fn an_unknown_role_is_refused_rather_than_defaulted() {
        // A typo silently becoming Viewer would be a permission bug wearing a
        // data bug's clothes.
        assert_eq!(R::from_stored("admin"), Some(R::Editor));
        assert_eq!(R::from_stored("ADMIN"), None);
        assert_eq!(R::from_stored("superuser"), None);
        assert_eq!(R::from_stored(""), None);
    }

    #[test]
    fn stored_names_round_trip() {
        for role in R::ALL {
            assert_eq!(R::from_stored(role.as_stored()), Some(role));
        }
    }

    #[test]
    fn reads_are_never_writes() {
        for cap in [C::FileRead, C::FileExport, C::CommentRead] {
            assert!(!cap.is_write(), "{cap:?} must not be gated by the plan");
        }
    }
}
