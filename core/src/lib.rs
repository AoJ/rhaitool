//! The pure part of rhaitool.
//!
//! A script reaches the world only through connector functions, and a connector reaches it only
//! through an [`effect::Backend`]. Nothing in this crate forks, opens a file or reads a clock; the
//! backend that does lives in the `rhaitool` crate, and the connectors in `connectors/`. [`mem::MemBackend`] answers from a model of
//! the world instead, which is what lets [`check`] replay a script under every generated failure.

pub mod changes;
pub mod check;
pub mod connector;
pub mod effect;
pub mod error;
pub mod manual;
pub mod mem;
pub mod mutate;
pub mod report;
pub mod runtime;
pub mod verify;
