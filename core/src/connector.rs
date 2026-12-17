//! What a connector is to the rest of rhaitool. Each connector is its own crate under
//! `connectors/`, the single place that knows how its tool is called and what its answers mean,
//! and hands out one [`Connector`].
//!
//! Its script functions are an `#[export_module]`, each with a doc comment: what the function
//! promises, then examples in ```` ```rhai ```` blocks. [`crate::manual`] reads them from the
//! engine's metadata, so a function's page is never kept apart from the function.

use crate::effect::{Call, Kind, Op, Output, Shared, Site};
use crate::error::{Code, Error};
use crate::manual;
use crate::runtime::{Runtime, site_of};
use rhai::{Dynamic, EvalAltResult, NativeCallContext};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct Connector {
    /// The script namespace, `zfs` in `zfs::exists`.
    pub name: &'static str,
    /// Puts the connector's module into a runtime.
    pub register: fn(&mut Runtime),
    /// The in-memory program the generated runs talk to; `None` for a connector that runs none.
    pub model: Option<Model>,
    /// The commands that hold the model to the real program, for a target such as a pool.
    pub verify: Option<fn(&str) -> Verification>,
}

/// A runtime with these connectors, all talking to the one backend. A connector function that
/// answers something is `must_use`: calling it for nothing is refused.
pub fn runtime(connectors: &[Connector], backend: &Shared) -> Runtime {
    let mut rt = Runtime::new();
    rt.engine.set_default_tag(Dynamic::from(backend.clone()));
    for connector in connectors {
        (connector.register)(&mut rt);
    }
    for function in manual::functions(&rt) {
        if function.answers {
            rt.must_use(&function.name);
        }
    }
    rt
}

/// An in-memory program, answering commands from its part of the world.
#[derive(Clone, Copy, Debug)]
pub struct Model {
    /// `argv[0]` of the commands it answers, and the key of its state in a world.
    pub program: &'static str,
    pub answer: Answer,
    /// The effect of a mutating command that stopped part way, where the program has one: what
    /// is left behind when it fails after doing some of what it was asked. `Ok(None)` for a
    /// command that is all or nothing.
    pub partial: Option<Answer>,
}

/// The answer to `program args…` from the program's state, which `Null` is when the world has
/// none. `Ok(None)` for a command the model does not know; `Err` for a state it cannot read.
pub type Answer = fn(&mut Value, &[String]) -> Result<Option<Output>, String>;

#[derive(Clone, Debug)]
pub struct Verification {
    /// The model's state that matches the real program before the first step.
    pub state: Value,
    /// Arguments after the program's name, in order.
    pub steps: Vec<Vec<String>>,
}

/// One script call's way to the backend: every effect it causes carries the script position.
#[derive(Clone)]
pub struct Cx {
    backend: Shared,
    connector: &'static str,
    site: Site,
}

impl std::fmt::Debug for Cx {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cx({} at {}:{})", self.connector, self.site.line, self.site.column)
    }
}

impl Cx {
    pub fn new(backend: &Shared, connector: &'static str, site: Site) -> Self {
        Self { backend: backend.clone(), connector, site }
    }

    /// The way to the backend of the runtime the script function was called in.
    pub fn of(
        ctx: &NativeCallContext,
        connector: &'static str,
    ) -> Result<Self, Box<EvalAltResult>> {
        let backend = ctx.tag().and_then(|tag| tag.clone().try_cast::<Shared>());
        let backend = backend.ok_or("the runtime was built without a backend")?;
        let site = site_of(ctx.call_position()).unwrap_or_default();
        Ok(Self { backend, connector, site })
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
pub fn lift<T>(ctx: &NativeCallContext, r: Result<T, Error>) -> Result<T, Box<EvalAltResult>> {
    r.map_err(|error| {
        let pos = ctx.call_position();
        let error = error.at(site_of(pos).unwrap_or_default());
        Box::new(EvalAltResult::ErrorRuntime(Dynamic::from(error), pos))
    })
}
