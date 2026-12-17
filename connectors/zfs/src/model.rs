//! The in-memory `zfs`. Its state in a world is `"zfs": { dataset: { property: value } }`, a pool
//! being a dataset without a `/`.

use crate::{ABSENT, Datasets, Properties, SIZES, bytes, canonical};
use rhaitool_core::effect::Output;
use rhaitool_core::mem::typed;
use serde_json::Value;

/// The properties, besides sizes and user properties, the in-memory zfs answers for.
const MODELLED: [&str; 3] = ["mountpoint", "canmount", "readonly"];

pub fn answer(state: &mut Value, args: &[String]) -> Result<Option<Output>, String> {
    typed(state, |datasets: &mut Datasets| model(datasets, args))
}

/// The in-memory `zfs`, for exactly the commands this connector issues. `None` for anything else,
/// so a command the model does not know cannot pass a check unnoticed.
fn model(datasets: &mut Datasets, args: &[String]) -> Option<Output> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let absent = |ds: &str| Output::failed(1, format!("cannot open '{ds}': {ABSENT}\n"));
    match args.as_slice() {
        ["list", "-H", "-o", "name", ds] => Some(match datasets.contains_key(*ds) {
            true => Output::ok(format!("{ds}\n")),
            false => absent(ds),
        }),
        ["get", "-Hp", "-o", "value", prop, ds] => match datasets.contains_key(*ds) {
            false => Some(absent(ds)),
            true => value_of(datasets, ds, prop).map(|value| Output::ok(format!("{value}\n"))),
        },
        ["create", options @ .., ds] => {
            let mut props = Properties::new();
            for pair in options.chunks(2) {
                let ["-o", assignment] = pair else { return None };
                let (prop, value) = assignment.split_once('=')?;
                props.insert(prop.to_string(), value.to_string());
            }
            for (prop, value) in &props {
                if let Some(why) = bad_value(prop, value)? {
                    return Some(Output::failed(1, format!("cannot create '{ds}': {why}\n")));
                }
            }
            let refused =
                |why: &str| Some(Output::failed(1, format!("cannot create '{ds}': {why}\n")));
            let Some((parent, _)) = ds.rsplit_once('/') else {
                return refused("missing dataset name");
            };
            let pool = parent.split('/').next().unwrap_or(parent);
            if !datasets.contains_key(pool) {
                return refused(&format!("no such pool '{pool}'"));
            }
            if !datasets.contains_key(parent) {
                return refused("parent does not exist");
            }
            if datasets.contains_key(*ds) {
                return refused("dataset already exists");
            }
            datasets.insert(ds.to_string(), props);
            Some(Output::ok(""))
        }
        ["set", assignment, ds] => {
            let (prop, value) = assignment.split_once('=')?;
            let bad = bad_value(prop, value)?;
            Some(match (datasets.get_mut(*ds), bad) {
                (None, _) => absent(ds),
                (Some(_), Some(why)) => {
                    Output::failed(255, format!("cannot set property for '{ds}': {why}\n"))
                }
                (Some(props), None) => {
                    props.insert(prop.to_string(), value.to_string());
                    Output::ok("")
                }
            })
        }
        _ => None,
    }
}

/// Why zfs would refuse the value, if it would. The outer `None` is a property this model does
/// not know, which is not the same as one zfs does not know.
fn bad_value(prop: &str, value: &str) -> Option<Option<String>> {
    let modelled = SIZES.contains(&prop) || MODELLED.contains(&prop) || prop.contains(':');
    let bad = SIZES.contains(&prop) && bytes(value).is_none();
    modelled.then(|| bad.then(|| format!("bad numeric value '{value}'")))
}

/// What `zfs get -p` shows: the local value, else what the property inherits or defaults to.
/// `None` for a property this model has no default for.
fn value_of(datasets: &Datasets, ds: &str, prop: &str) -> Option<String> {
    if let Some(local) = datasets.get(ds).and_then(|props| props.get(prop)) {
        return canonical(prop, local).ok();
    }
    match prop {
        "mountpoint" => Some(match ds.rsplit_once('/') {
            None => format!("/{ds}"),
            Some((parent, name)) => match value_of(datasets, parent, prop)?.as_str() {
                fixed @ ("none" | "legacy") => fixed.to_string(),
                path => format!("{path}/{name}"),
            },
        }),
        "canmount" => Some("on".into()),
        "readonly" => Some("off".into()),
        size if SIZES.contains(&size) && size != "recordsize" && size != "volsize" => {
            Some("0".into())
        }
        user if user.contains(':') => Some("-".into()),
        _ => None,
    }
}
