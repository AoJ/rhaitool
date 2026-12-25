//! The backend that touches nothing: every call is answered from a model of the world, recorded,
//! and optionally replaced by a generated fault.

use crate::connector::{Answer, Model};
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
    /// Whether the model has a partial effect for this call in the state it met.
    pub can_be_partial: bool,
}

#[derive(Debug)]
pub struct MemBackend {
    pub world: World,
    pub trace: Vec<Entry>,
    /// Calls no model could answer. A check that leaves any is not a check.
    pub unsupported: Vec<String>,
    /// The first call of each connector function invocation, with the world it met; `None`
    /// unless [`MemBackend::recording_changes`] asked for them.
    pub starts: Option<Vec<(Call, World)>>,
    models: BTreeMap<&'static str, Model>,
    inject: Vec<(usize, Fault)>,
}

impl MemBackend {
    /// `inject`: the faults to give in place of answers, each at the index of a call in the run.
    pub fn new(world: World, models: &[Model], inject: &[(usize, Fault)]) -> Self {
        let models = models.iter().map(|model| (model.program, *model)).collect();
        let inject = inject.to_vec();
        let (trace, unsupported, starts) = (Vec::new(), Vec::new(), None);
        Self { world, trace, unsupported, starts, models, inject }
    }

    /// Keeps the world each connector function invocation met, for what each one changed.
    pub fn recording_changes(mut self) -> Self {
        self.starts = Some(Vec::new());
        self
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
        self.with_model(argv, |model| model.answer)
    }

    fn with_model(
        &mut self,
        argv: &[String],
        pick: impl FnOnce(&Model) -> Answer,
    ) -> Option<Result<Option<Output>, String>> {
        let (program, args) = argv.split_first()?;
        let answer = pick(self.models.get(program.as_str())?);
        let mut state = self.world.programs.remove(program).unwrap_or(Value::Null);
        let answer = answer(&mut state, args);
        if !state.is_null() {
            self.world.programs.insert(program.clone(), state);
        }
        Some(answer)
    }
}

impl MemBackend {
    fn argv(call: &Call) -> Option<&[String]> {
        match &call.op {
            Op::Exec { argv } => Some(argv),
            _ => None,
        }
    }

    fn can_be_partial(&self, call: &Call) -> bool {
        let Some((program, args)) = Self::argv(call).and_then(<[String]>::split_first) else {
            return false;
        };
        let Some(partial) = self.models.get(program.as_str()).and_then(|model| model.partial)
        else {
            return false;
        };
        let mut state = self.world.programs.get(program).cloned().unwrap_or(Value::Null);
        matches!(partial(&mut state, args), Ok(Some(_)))
    }

    fn partly(&mut self, call: &Call) {
        let Some(argv) = Self::argv(call).map(<[String]>::to_vec) else {
            return;
        };
        let applied = self.with_model(&argv, |model| model.partial.unwrap_or(model.answer));
        if !matches!(applied, Some(Ok(Some(_)))) {
            self.unsupported.push(format!("no partial effect for `{call}`"));
        }
    }
}

impl Backend for MemBackend {
    fn call(&mut self, call: &Call) -> Result<Output, Failure> {
        let index = self.trace.len();
        let fault = self.inject.iter().find(|(at, _)| *at == index).map(|(_, fault)| *fault);
        let can_be_partial = fault.is_none() && self.can_be_partial(call);
        let last = self.trace.last().map(|entry| entry.call.invocation);
        if let (Some(starts), true) = (&mut self.starts, last != Some(call.invocation)) {
            starts.push((call.clone(), self.world.clone()));
        }
        self.trace.push(Entry { call: call.clone(), fault, can_be_partial });
        let Some(fault) = fault else {
            return self.model(call);
        };
        match fault {
            Fault::PartlyApplied => self.partly(call),
            applied if applied.applies_the_call() => {
                let _answer_replaced_by_the_fault = self.model(call);
            }
            _ => {}
        }
        if matches!(fault, Fault::Timeout | Fault::AppliedThenTimeout) {
            self.world.clock += call.deadline.as_secs();
        }
        fault.answer(call)
    }
}
