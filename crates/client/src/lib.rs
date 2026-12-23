//! The application: state, commands, selection, history, screens.
//!
//! `apps/desktop` and `apps/web` are thin shells around this and must not fork
//! it. Behaviour that exists in one shell and not the other is a prop, never a
//! second copy.
//!
//! No platform code — paths, environment and network go through `platform`.
//! This is what makes Windows and Linux a rollout step rather than a port (D-026).
//!
//! Local-first: sign-in is a capability unlock, not a door. The desktop editor
//! works fully signed out (D-01 offers *Work offline*, D-05 *Local only*). The
//! browser editor is the one surface where sign-in is mandatory, because there is
//! no local file story in a tab at v1.

#![forbid(unsafe_code)]
