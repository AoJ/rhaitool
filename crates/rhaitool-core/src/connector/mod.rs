//! Connectors: one module per external tool, the single place that knows how the tool is called
//! and what its answers mean.

pub mod clock;
pub mod json;
pub mod zfs;

use crate::effect::{Call, Kind, Op, Output, Shared, Site};
use crate::error::{Code, Error};
use crate::runtime::Runtime;
use rhai::{Dynamic, EvalAltResult, NativeCallContext};
use std::time::Duration;

pub fn register_all(rt: &mut Runtime, backend: &Shared) {
    clock::register(rt, backend.clone());
    json::register(rt, backend.clone());
    zfs::register(rt, backend.clone());
}

/// One script call's way to the backend: every effect it causes carries the script position.
#[derive(Clone, Copy)]
pub struct Cx<'a> {
    backend: &'a Shared,
    connector: &'static str,
    site: Site,
}

impl std::fmt::Debug for Cx<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cx({} at {}:{})", self.connector, self.site.line, self.site.column)
    }
}

impl<'a> Cx<'a> {
    pub fn new(backend: &'a Shared, connector: &'static str, site: Site) -> Self {
        Self { backend, connector, site }
    }

    pub(crate) fn of(
        ctx: &NativeCallContext,
        backend: &'a Shared,
        connector: &'static str,
    ) -> Self {
        let pos = ctx.call_position();
        let site = Site { line: pos.line().unwrap_or(0), column: pos.position().unwrap_or(0) };
        Self::new(backend, connector, site)
    }

    /// The answer of a call that ran to its end; a call that did not is an error naming it.
    pub fn call(
        &self,
        kind: Kind,
        op: Op,
        deadline: Duration,
        parses_output: bool,
    ) -> Result<Output, Error> {
        let call =
            Call { connector: self.connector, site: self.site, kind, op, deadline, parses_output };
        let answer = self.backend.borrow_mut().call(&call);
        answer.map_err(|failure| Error::new(Code::from(&failure), format!("{call}: {failure}")))
    }
}

/// A connector's failure as the script's failure: the script stops, and the error it stops with
/// carries the code and the position of the call.
pub(crate) fn lift<T>(
    ctx: &NativeCallContext,
    r: Result<T, Error>,
) -> Result<T, Box<EvalAltResult>> {
    r.map_err(|error| {
        let pos = ctx.call_position();
        let site = Site { line: pos.line().unwrap_or(0), column: pos.position().unwrap_or(0) };
        Box::new(EvalAltResult::ErrorRuntime(Dynamic::from(error.at(site)), pos))
    })
}
