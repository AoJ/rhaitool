//! The backend that touches nothing: every call is answered from a model of the world, recorded,
//! and optionally replaced by a generated fault.

use crate::connector::zfs;
use crate::effect::{Backend, Call, Failure, Fault, Op, Output};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::time::Duration;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    /// Path to content. A value that is not a string is the file's JSON.
    #[serde(default)]
    pub files: BTreeMap<String, serde_json::Value>,
    /// Dataset to its locally set properties. A pool is a dataset without a `/`.
    #[serde(default)]
    pub zfs: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub call: Call,
    pub fault: Option<Fault>,
}

pub struct MemBackend {
    pub world: World,
    pub trace: Vec<Entry>,
    /// Calls no model could answer. A check that leaves any is not a check.
    pub unsupported: Vec<String>,
    pub clock: Duration,
    inject: Option<(usize, Fault)>,
}

impl MemBackend {
    pub fn new(world: World, inject: Option<(usize, Fault)>) -> Self {
        Self { world, trace: Vec::new(), unsupported: Vec::new(), clock: Duration::ZERO, inject }
    }

    fn model(&mut self, call: &Call) -> Result<Output, Failure> {
        match &call.op {
            Op::ReadFile { path } => match self.world.files.get(path) {
                None => Err(Failure::NotFound),
                Some(serde_json::Value::String(text)) => Ok(Output::ok(text.clone())),
                Some(json) => Ok(Output::ok(json.to_string())),
            },
            Op::Exec { argv } => {
                let known = match argv.first().map(String::as_str) {
                    Some("zfs") => zfs::model(&mut self.world.zfs, &argv[1..]),
                    _ => None,
                };
                known.ok_or_else(|| {
                    self.unsupported.push(call.to_string());
                    Failure::Other(format!("no model answers `{call}`"))
                })
            }
        }
    }
}

impl Backend for MemBackend {
    fn call(&mut self, call: &Call) -> Result<Output, Failure> {
        let index = self.trace.len();
        let fault = match self.inject {
            Some((at, fault)) if at == index => Some(fault),
            _ => None,
        };
        self.trace.push(Entry { call: call.clone(), fault });
        match fault {
            Some(Fault::Timeout) => {
                self.clock += call.deadline;
                Err(Failure::Timeout)
            }
            Some(fault) => fault.answer(call),
            None => self.model(call),
        }
    }
}
