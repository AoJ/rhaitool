//! The part of rhaitool that touches the machine, and the connectors it is built with.

pub mod real;

use rhaitool_core::connector::Connector;

/// Every connector a script run by this binary may use.
pub const CONNECTORS: [Connector; 3] =
    [rhaitool_clock::CONNECTOR, rhaitool_json::CONNECTOR, rhaitool_zfs::CONNECTOR];
