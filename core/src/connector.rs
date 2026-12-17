//! What a connector is to the rest of rhaitool. Each connector is its own crate under
//! `connectors/`, the single place that knows how its tool is called and what its answers mean,
//! and hands out one [`Connector`].

use crate::effect::{Call, Kind, Op, Output, Shared, Site};
use crate::error::{Code, Error};
use crate::runtime::{Runtime, site_of};
use rhai::{Dynamic, EvalAltResult, NativeCallContext};
use serde_json::Value;
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
pub struct Connector {
    /// The script namespace, `zfs` in `zfs::exists`.
    pub name: &'static str,
    /// Puts the connector's functions into a runtime, every effect through the backend.
    pub register: fn(&mut Runtime, &Shared),
    /// The in-memory program the generated runs talk to; `None` for a connector that runs none.
    pub model: Option<Model>,
    /// The commands that hold the model to the real program, for a target such as a pool.
    pub verify: Option<fn(&str) -> Verification>,
    /// One page per script function; a function without one fails the connector's tests.
    pub manual: &'static [Function],
}

/// A function's manual page: what it promises, and the witness of the cases that show it.
#[derive(Clone, Copy, Debug)]
pub struct Function {
    /// `zfs::ensure_dataset`
    pub name: &'static str,
    /// `zfs::ensure_dataset(dataset, #{ property: value })`
    pub usage: &'static str,
    /// What holds when it returns, and what it does when it cannot make it hold.
    pub promise: &'static str,
    pub cases: &'static [Case],
    /// The page as generated from the above; a test keeps it current.
    pub page: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct Case {
    pub title: &'static str,
    pub script: &'static str,
    pub world: &'static str,
    /// `None`: the script succeeds, and is checked under every generated fault. A code: it fails
    /// with that code, and the page shows the run.
    pub fails_with: Option<Code>,
}

/// A runtime with these connectors, all talking to the one backend.
pub fn runtime(connectors: &[Connector], backend: &Shared) -> Runtime {
    let mut rt = Runtime::new();
    for connector in connectors {
        (connector.register)(&mut rt, backend);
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

    pub fn of(ctx: &NativeCallContext, backend: &'a Shared, connector: &'static str) -> Self {
        Self::new(backend, connector, site_of(ctx.call_position()).unwrap_or_default())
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
