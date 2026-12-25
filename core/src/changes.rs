//! What a run changed, as the models hold it: the world before and after each connector function
//! the script called, compared. A change no model holds is not here.

use crate::effect::Site;
use crate::mem::World;
use serde_json::Value;

/// One connector function invocation and what it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// `zfs::ensure_dataset`
    pub function: String,
    pub site: Site,
    pub changes: Vec<Change>,
}

/// A value that differs: `None` where there was none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// The keys leading to it, the program's or `files` first.
    pub path: Vec<String>,
    pub before: Option<Value>,
    pub after: Option<Value>,
}

/// Every value that differs between the two worlds. The clock is not compared.
pub fn between(before: &World, after: &World) -> Vec<Change> {
    let mut changes = Vec::new();
    let held = |world: &World| {
        let mut all = serde_json::Map::new();
        if !world.files.is_empty() {
            let files = world.files.iter().map(|(path, content)| (path.clone(), content.clone()));
            all.insert("files".to_string(), Value::Object(files.collect()));
        }
        all.extend(world.programs.iter().map(|(name, state)| (name.clone(), state.clone())));
        Value::Object(all)
    };
    compare(&mut Vec::new(), Some(&held(before)), Some(&held(after)), &mut changes);
    changes
}

fn compare(
    path: &mut Vec<String>,
    before: Option<&Value>,
    after: Option<&Value>,
    changes: &mut Vec<Change>,
) {
    if before == after {
        return;
    }
    if let (Some(Value::Object(before)), Some(Value::Object(after))) = (before, after) {
        let mut keys: Vec<&String> = before.keys().chain(after.keys()).collect();
        keys.sort();
        keys.dedup();
        for key in keys {
            path.push(key.clone());
            compare(path, before.get(key), after.get(key), changes);
            path.pop();
        }
        return;
    }
    let absent = |value: Option<&Value>| value.filter(|value| !value.is_null()).cloned();
    changes.push(Change { path: path.clone(), before: absent(before), after: absent(after) });
}

/// The steps of a run: `starts` as [`crate::mem::MemBackend`] records them, and the world the run
/// ended in.
pub fn steps(starts: &[(crate::effect::Call, World)], end: &World) -> Vec<Step> {
    let afters = starts.iter().skip(1).map(|(_, world)| world).chain([end]);
    starts
        .iter()
        .zip(afters)
        .map(|((call, before), after)| Step {
            function: format!("{}::{}", call.connector, call.function),
            site: call.site,
            changes: between(before, after),
        })
        .collect()
}
