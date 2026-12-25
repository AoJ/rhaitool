//! The in-memory `zfs`. Its state in a world is `"zfs": { dataset: { property: value } }`, a pool
//! being a dataset without a `/`. A dataset is a filesystem unless its `type` says otherwise.

use crate::{ABSENT, Datasets, INHERITED, OTHERS, Properties, SIZES, bytes, canonical};
use rhaitool_core::effect::Output;
use rhaitool_core::mem::typed;
use serde_json::Value;

pub fn answer(state: &mut Value, args: &[String]) -> Result<Option<Output>, String> {
    typed(state, |datasets: &mut Datasets| model(datasets, args))
}

/// The in-memory `zfs`, for exactly the commands this connector issues. `None` for anything else,
/// so a command the model does not know cannot pass a check unnoticed.
fn model(datasets: &mut Datasets, args: &[String]) -> Option<Output> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let absent = |ds: &str| Output::failed(1, format!("cannot open '{ds}': {ABSENT}\n"));
    match args.as_slice() {
        ["list", "-H", "-o", "name,type", ds] => Some(match datasets.get(*ds) {
            Some(props) => {
                let kind = props.get("type").map_or("filesystem", String::as_str);
                Output::ok(format!("{ds}\t{kind}\n"))
            }
            None => absent(ds),
        }),
        ["get", "-Hp", "-o", "value,source", prop, ds] => match datasets.contains_key(*ds) {
            false => Some(absent(ds)),
            true => value_of(datasets, ds, prop)
                .map(|(value, source)| Output::ok(format!("{value}\t{source}\n"))),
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
    let modelled = SIZES.contains(&prop) || OTHERS.contains(&prop) || prop.contains(':');
    let bad = SIZES.contains(&prop) && bytes(value).is_none();
    modelled.then(|| bad.then(|| format!("bad numeric value '{value}'")))
}

/// What `zfs get -p -o value,source` shows: the local value, else what the property inherits
/// from the nearest dataset above that has it set, else its default. `None` for a property this
/// model has no default for.
fn value_of(datasets: &Datasets, ds: &str, prop: &str) -> Option<(String, String)> {
    if let Some(local) = datasets.get(ds).and_then(|props| props.get(prop)) {
        return Some((canonical(prop, local).ok()?, "local".into()));
    }
    let inherited = INHERITED.contains(&prop) || prop.contains(':');
    if let (true, Some((parent, name))) = (inherited, ds.rsplit_once('/')) {
        let (value, source) = value_of(datasets, parent, prop)?;
        let from = match source.as_str() {
            "local" => Some(parent),
            source => source.strip_prefix("inherited from "),
        };
        if let Some(from) = from {
            let value = match (prop, value.as_str()) {
                ("mountpoint", path) if !matches!(path, "none" | "legacy") => {
                    format!("{}/{name}", path.trim_end_matches('/'))
                }
                _ => value,
            };
            return Some((value, format!("inherited from {from}")));
        }
    }
    let default = |value: &str| Some((value.to_string(), "default".to_string()));
    match prop {
        "mountpoint" => default(&format!("/{ds}")),
        "canmount" => default("on"),
        "readonly" => default("off"),
        "recordsize" => default("131072"),
        size if SIZES.contains(&size) => default("0"),
        user if user.contains(':') => Some(("-".into(), "-".into())),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::expect_used)]
mod tests {
    use super::model;
    use crate::{Datasets, canonical};
    use proptest::prelude::*;

    fn name() -> impl Strategy<Value = String> {
        prop::collection::vec(prop::sample::select(vec!["a", "b"]), 0..3)
            .prop_map(|parts| std::iter::once("tank").chain(parts).collect::<Vec<_>>().join("/"))
    }

    fn command() -> impl Strategy<Value = Vec<String>> {
        let value = prop::sample::select(vec!["none", "1G", "2048M", "bogus"]);
        let mountpoint = prop::sample::select(vec!["none", "/srv/x", "legacy"]);
        prop_oneof![
            name().prop_map(|ds| vec![
                "list".into(),
                "-H".into(),
                "-o".into(),
                "name,type".into(),
                ds
            ]),
            (name(), mountpoint).prop_map(|(ds, m)| vec![
                "create".into(),
                "-o".into(),
                format!("mountpoint={m}"),
                ds
            ]),
            (name(), value.clone()).prop_map(|(ds, v)| vec![
                "set".into(),
                format!("quota={v}"),
                ds
            ]),
            name().prop_map(|ds| ["get", "-Hp", "-o", "value,source", "quota"]
                .iter()
                .map(|s| s.to_string())
                .chain([ds])
                .collect()),
        ]
    }

    #[test]
    fn a_mountpoint_below_the_root_has_one_slash() {
        let mut datasets = Datasets::from([
            ("tank".to_string(), [("mountpoint".to_string(), "/".to_string())].into()),
            ("tank/b".to_string(), Default::default()),
        ]);
        let get = ["get", "-Hp", "-o", "value,source", "mountpoint", "tank/b"].map(str::to_string);
        let out = model(&mut datasets, &get).expect("get");
        assert_eq!(String::from_utf8_lossy(&out.stdout), "/b\tinherited from tank\n");
    }

    proptest! {
        #[test]
        fn the_model_keeps_its_invariants(commands in prop::collection::vec(command(), 1..20)) {
            let mut datasets = Datasets::from([("tank".to_string(), Default::default())]);
            for args in &commands {
                let before = datasets.clone();
                let out = model(&mut datasets, args).expect("the model knows every command here");
                if out.status != 0 {
                    prop_assert_eq!(&datasets, &before, "a refused command changed nothing: {:?}", args);
                }
                for ds in datasets.keys() {
                    if let Some((parent, _)) = ds.rsplit_once('/') {
                        prop_assert!(datasets.contains_key(parent), "{} without {}", ds, parent);
                    }
                }
                let words: Vec<&str> = args.iter().map(String::as_str).collect();
                if let (["set", assignment, ds], 0) = (words.as_slice(), out.status) {
                    let (prop, value) = assignment.split_once('=').unwrap_or_default();
                    let get = ["get", "-Hp", "-o", "value,source", prop, ds].map(str::to_string);
                    let read = model(&mut datasets, &get).expect("get");
                    let wanted = format!("{}\tlocal", canonical(prop, value).unwrap_or_default());
                    let got = String::from_utf8_lossy(&read.stdout).trim().to_string();
                    prop_assert_eq!(got, wanted);
                }
            }
        }
    }
}
