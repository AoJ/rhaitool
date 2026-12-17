//! `zfs::` — datasets and their properties.
//!
//! The rule this connector exists for: *could not find out* is never *is not there*. `exists`
//! answers `false` only for the one reply that means the dataset is absent; every other reply is
//! an error, and an error stops the script before it can act on a guess.

use super::lift;
use crate::effect::{Call, Kind, Op, Output, Shared};
use crate::runtime::Runtime;
use rhai::{ImmutableString, Module, NativeCallContext};
use std::collections::BTreeMap;
use std::time::Duration;

const DEADLINE: Duration = Duration::from_secs(60);
const ABSENT: &str = "dataset does not exist";

pub fn register(rt: &mut Runtime, backend: Shared) {
    let mut module = Module::new();

    let b = backend.clone();
    module.set_native_fn("exists", move |ctx: NativeCallContext, ds: ImmutableString| {
        lift(&ctx, exists(&b, &ds))
    });

    let b = backend.clone();
    module.set_native_fn(
        "get",
        move |ctx: NativeCallContext, ds: ImmutableString, prop: ImmutableString| {
            lift(&ctx, get(&b, &ds, &prop).map(ImmutableString::from))
        },
    );

    let b = backend.clone();
    module.set_native_fn("ensure_dataset", move |ctx: NativeCallContext, ds: ImmutableString| {
        lift(&ctx, ensure_dataset(&b, &ds))
    });

    let b = backend;
    module.set_native_fn(
        "ensure_property",
        move |ctx: NativeCallContext,
              ds: ImmutableString,
              prop: ImmutableString,
              want: ImmutableString| { lift(&ctx, ensure_property(&b, &ds, &prop, &want)) },
    );

    rt.engine.register_static_module("zfs", module.into());
    rt.must_use("zfs::exists");
    rt.must_use("zfs::get");
}

pub fn exists(backend: &Shared, ds: &str) -> Result<bool, String> {
    dataset_name(ds)?;
    let out = zfs(backend, Kind::Read, true, &["list", "-H", "-o", "name", ds])?;
    match out.status {
        0 if single_line(&out.stdout).as_deref() == Ok(ds) => Ok(true),
        0 => Err(format!("zfs list {ds}: exit 0 with an answer that is not the dataset's name")),
        1 if String::from_utf8_lossy(&out.stderr).contains(ABSENT) => Ok(false),
        _ => Err(describe(&format!("zfs list {ds}"), &out)),
    }
}

pub fn get(backend: &Shared, ds: &str, prop: &str) -> Result<String, String> {
    dataset_name(ds)?;
    property_name(prop)?;
    let out = zfs(backend, Kind::Read, true, &["get", "-H", "-o", "value", prop, ds])?;
    if out.status != 0 {
        return Err(describe(&format!("zfs get {prop} {ds}"), &out));
    }
    single_line(&out.stdout).map_err(|why| format!("zfs get {prop} {ds}: {why}"))
}

pub fn ensure_dataset(backend: &Shared, ds: &str) -> Result<(), String> {
    if exists(backend, ds)? {
        return Ok(());
    }
    mutate(backend, &format!("zfs create {ds}"), &["create", "-p", ds])
}

pub fn ensure_property(backend: &Shared, ds: &str, prop: &str, want: &str) -> Result<(), String> {
    if want.is_empty() || want.chars().any(char::is_control) {
        return Err(format!("zfs set {prop} on {ds}: {want:?} is not a property value"));
    }
    if get(backend, ds, prop)? == want {
        return Ok(());
    }
    mutate(backend, &format!("zfs set {prop}={want} {ds}"), &["set", &format!("{prop}={want}"), ds])
}

fn mutate(backend: &Shared, what: &str, args: &[&str]) -> Result<(), String> {
    let out = zfs(backend, Kind::Mutate, false, args)?;
    match out.status {
        0 => Ok(()),
        _ => Err(describe(what, &out)),
    }
}

fn zfs(backend: &Shared, kind: Kind, parses_output: bool, args: &[&str]) -> Result<Output, String> {
    let mut argv = vec!["zfs".to_string()];
    argv.extend(args.iter().map(|a| a.to_string()));
    let call = Call { kind, op: Op::Exec { argv }, deadline: DEADLINE, parses_output };
    let answer = backend.borrow_mut().call(&call);
    answer.map_err(|failure| format!("{call}: {failure}"))
}

fn describe(what: &str, out: &Output) -> String {
    let stderr = String::from_utf8_lossy(&out.stderr);
    format!("{what}: exit {}: {}", out.status, stderr.trim())
}

fn single_line(bytes: &[u8]) -> Result<String, String> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the answer is not UTF-8".to_string())?;
    let line = text.strip_suffix('\n').unwrap_or(text);
    if line.is_empty() || line.chars().any(char::is_control) {
        return Err("the answer is not one line of text".into());
    }
    Ok(line.to_string())
}

fn dataset_name(ds: &str) -> Result<(), String> {
    let starts_ok = ds.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    let chars_ok = ds.chars().all(|c| c.is_ascii_alphanumeric() || "_.:-/".contains(c));
    let parts_ok = ds.split('/').all(|part| !part.is_empty());
    if starts_ok && chars_ok && parts_ok {
        Ok(())
    } else {
        Err(format!("{ds:?} is not a dataset name"))
    }
}

fn property_name(prop: &str) -> Result<(), String> {
    let starts_ok = prop.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    let chars_ok =
        prop.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_.:-".contains(c));
    if starts_ok && chars_ok {
        Ok(())
    } else {
        Err(format!("{prop:?} is not a property name"))
    }
}

/// The in-memory `zfs`, for exactly the commands this connector issues. `None` for anything else,
/// so a command the model does not know cannot pass a check unnoticed.
pub fn model(
    datasets: &mut BTreeMap<String, BTreeMap<String, String>>,
    args: &[String],
) -> Option<Output> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let absent = |ds: &str| Output::failed(1, format!("cannot open '{ds}': {ABSENT}\n"));
    match args.as_slice() {
        ["list", "-H", "-o", "name", ds] => Some(match datasets.contains_key(*ds) {
            true => Output::ok(format!("{ds}\n")),
            false => absent(ds),
        }),
        ["get", "-H", "-o", "value", prop, ds] => Some(match datasets.get(*ds) {
            None => absent(ds),
            Some(props) => {
                let value = props.get(*prop).cloned().unwrap_or_else(|| default_of(prop, ds));
                Output::ok(format!("{value}\n"))
            }
        }),
        ["create", "-p", ds] => {
            let pool = ds.split('/').next().unwrap_or_default();
            if !datasets.contains_key(pool) {
                let why = format!("cannot create '{ds}': no such pool '{pool}'\n");
                return Some(Output::failed(1, why));
            }
            let mut prefix = String::new();
            for part in ds.split('/') {
                if !prefix.is_empty() {
                    prefix.push('/');
                }
                prefix.push_str(part);
                datasets.entry(prefix.clone()).or_default();
            }
            Some(Output::ok(""))
        }
        ["set", assignment, ds] => {
            let (prop, value) = assignment.split_once('=')?;
            Some(match datasets.get_mut(*ds) {
                None => absent(ds),
                Some(props) => {
                    props.insert(prop.to_string(), value.to_string());
                    Output::ok("")
                }
            })
        }
        _ => None,
    }
}

fn default_of(prop: &str, ds: &str) -> String {
    match prop {
        "mountpoint" => format!("/{ds}"),
        "quota" => "none".into(),
        _ => "-".into(),
    }
}
