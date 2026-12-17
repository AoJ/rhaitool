//! The backend that touches nothing: every call is answered from a model of the world, recorded,
//! and optionally replaced by a generated fault.

use crate::connector::Model;
use crate::effect::{Backend, Call, Failure, Fault, Op, Output};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Deserialize)]
pub struct World {
    /// Seconds since the Unix epoch at the start of a run.
    #[serde(default)]
    pub clock: u64,
    /// Path to content. A value that is not a string is the file's JSON.
    #[serde(default)]
    pub files: BTreeMap<String, Value>,
    /// Each program's state under the program's name, in the shape its model reads.
    #[serde(flatten)]
    pub programs: BTreeMap<String, Value>,
}

impl World {
    /// Whether two worlds hold the same things. The clock is not a thing a script leaves behind.
    pub fn same_state(&self, other: &Self) -> bool {
        self.files == other.files && self.programs == other.programs
    }
}

/// A model's state as its own type: `Null` reads as the default, and the state is written back
/// only when the answer changed it, so a world that had none still has none after a read.
pub fn typed<T, R>(state: &mut Value, answer: impl FnOnce(&mut T) -> R) -> Result<R, String>
where
    T: Default + Clone + PartialEq + Serialize + DeserializeOwned,
{
    let before: T = match &*state {
        Value::Null => T::default(),
        held => serde_json::from_value(held.clone()).map_err(|e| e.to_string())?,
    };
    let mut after = before.clone();
    let result = answer(&mut after);
    if after != before {
        *state = serde_json::to_value(&after).map_err(|e| e.to_string())?;
    }
    Ok(result)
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
    models: BTreeMap<&'static str, Model>,
    inject: Option<(usize, Fault)>,
}

impl MemBackend {
    pub fn new(world: World, models: &[Model], inject: Option<(usize, Fault)>) -> Self {
        let models = models.iter().map(|model| (model.program, *model)).collect();
        Self { world, trace: Vec::new(), unsupported: Vec::new(), models, inject }
    }

    fn model(&mut self, call: &Call) -> Result<Output, Failure> {
        match &call.op {
            Op::Clock => Ok(Output::ok(self.world.clock.to_string())),
            Op::ReadFile { path } => match self.world.files.get(path) {
                None => Err(Failure::NotFound),
                Some(Value::String(text)) => Ok(Output::ok(text.clone())),
                Some(json) => Ok(Output::ok(json.to_string())),
            },
            Op::Exec { argv } => {
                let answer = self.exec(argv).unwrap_or(Ok(None));
                let problem = match answer {
                    Ok(Some(out)) => return Ok(out),
                    Ok(None) => format!("no model answers `{call}`"),
                    Err(why) => {
                        format!("`{call}`: the world's state is not one the model reads: {why}")
                    }
                };
                self.unsupported.push(problem.clone());
                Err(Failure::Other(problem))
            }
        }
    }

    fn exec(&mut self, argv: &[String]) -> Option<Result<Option<Output>, String>> {
        let (program, args) = argv.split_first()?;
        let model = self.models.get(program.as_str())?;
        let mut state = self.world.programs.remove(program).unwrap_or(Value::Null);
        let answer = (model.answer)(&mut state, args);
        if !state.is_null() {
            self.world.programs.insert(program.clone(), state);
        }
        Some(answer)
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
