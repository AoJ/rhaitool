//! Rhai scripts over a closed effect boundary.
//!
//! A script reaches the world only through connector functions, and a connector reaches it only
//! through a [`effect::Backend`]. The real backend forks and reads files; the in-memory backend
//! answers from a model, which is what lets [`check`] replay a script under every generated
//! failure without forking anything.

pub mod backend;
pub mod check;
pub mod connector;
pub mod effect;
pub mod runtime;
