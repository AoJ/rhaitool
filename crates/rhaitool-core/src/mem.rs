//! The backend that touches nothing: every call is answered from a model of the world, recorded,
//! and optionally replaced by a generated fault.

use crate::connector::zfs;
use crate::effect::{Backend, Call, Failure, Fault, Op, Output};
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct World {
    /// Seconds since the Unix epoch at the start of a run.
    #[serde(default)]
    pub clock: u64,
    /// Path to content. A value that is not a string is the file's JSON.
    #[serde(default)]
    pub files: BTreeMap<String, serde_json::Value>,
    /// Dataset to its locally set properties. A pool is a dataset without a `/`.
    #[serde(default)]
    pub zfs: zfs::Datasets,
}

impl World {
    /// Whether two worlds hold the same things. The clock is not a thing a script leaves behind.
    pub fn same_state(&self, other: &Self) -> bool {
        self.files == other.files && self.zfs == other.zfs
    }
}

#[derive(Clone, Debug)]
pub struct Entry {
    pub call: Call,
    pub fault: Option<Fault>,
}

#[derive(Debug)]
pub struct MemBackend {
    pub world: World,
    pub trace: Vec<Entry>,
    /// Calls no model could answer. A check that leaves any is not a check.
    pub unsupported: Vec<String>,
    inject: Option<(usize, Fault)>,
}

impl MemBackend {
    pub fn new(world: World, inject: Option<(usize, Fault)>) -> Self {
        Self { world, trace: Vec::new(), unsupported: Vec::new(), inject }
    }

    fn model(&mut self, call: &Call) -> Result<Output, Failure> {
        match &call.op {
            Op::Clock => Ok(Output::ok(self.world.clock.to_string())),
            Op::ReadFile { path } => match self.world.files.get(path) {
                None => Err(Failure::NotFound),
                Some(serde_json::Value::String(text)) => Ok(Output::ok(text.clone())),
                Some(json) => Ok(Output::ok(json.to_string())),
            },
            Op::Exec { argv } => {
                let known = match argv.split_first() {
                    Some((program, args)) if program == "zfs" => {
                        zfs::model(&mut self.world.zfs, args)
                    }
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
        let fault = self.inject.filter(|(at, _)| *at == index).map(|(_, fault)| fault);
        self.trace.push(Entry { call: call.clone(), fault });
        match fault {
            Some(Fault::Timeout) => {
                self.world.clock += call.deadline.as_secs();
                Err(Failure::Timeout)
            }
            Some(fault) => fault.answer(call),
            None => self.model(call),
        }
    }
}
