//! `zfs::` — datasets and their properties.
//!
//! The rule this connector exists for: *could not find out* is never *is not there*. `exists`
//! answers `false` only for the one reply that means the dataset is absent; every other reply is
//! an error, and an error stops the script before it can act on a guess.

use super::{Cx, lift};
use crate::effect::{Kind, Op, Output, Shared};
use crate::error::{Code, Error};
use crate::runtime::Runtime;
use rhai::{ImmutableString, Map, Module, NativeCallContext};
use std::collections::BTreeMap;
use std::time::Duration;

const NAME: &str = "zfs";
const DEADLINE: Duration = Duration::from_secs(60);
const ABSENT: &str = "dataset does not exist";

/// Properties `zfs get -p` answers in bytes whatever unit they were set in.
const SIZES: [&str; 6] =
    ["quota", "refquota", "reservation", "refreservation", "recordsize", "volsize"];

/// The properties, besides sizes and user properties, the in-memory zfs answers for.
const MODELLED: [&str; 3] = ["mountpoint", "canmount", "readonly"];

pub type Properties = BTreeMap<String, String>;
pub type Datasets = BTreeMap<String, Properties>;

pub fn register(rt: &mut Runtime, backend: Shared) {
    let mut module = Module::new();

    let b = backend.clone();
    module.set_native_fn("exists", move |ctx: NativeCallContext, ds: ImmutableString| {
        lift(&ctx, exists(&Cx::of(&ctx, &b, NAME), &ds))
    });

    let b = backend.clone();
    module.set_native_fn(
        "get",
        move |ctx: NativeCallContext, ds: ImmutableString, prop: ImmutableString| {
            lift(&ctx, get(&Cx::of(&ctx, &b, NAME), &ds, &prop).map(ImmutableString::from))
        },
    );

    let b = backend.clone();
    module.set_native_fn(
        "ensure_dataset",
        move |ctx: NativeCallContext, ds: ImmutableString, props: Map| {
            let props = lift(&ctx, properties(props))?;
            lift(&ctx, ensure_dataset(&Cx::of(&ctx, &b, NAME), &ds, &props))
        },
    );

    let b = backend;
    module.set_native_fn(
        "ensure_property",
        move |ctx: NativeCallContext,
              ds: ImmutableString,
              prop: ImmutableString,
              want: ImmutableString| {
            lift(&ctx, ensure_property(&Cx::of(&ctx, &b, NAME), &ds, &prop, &want))
        },
    );

    rt.engine.register_static_module(NAME, module.into());
    rt.must_use("zfs::exists");
    rt.must_use("zfs::get");
}

fn properties(map: Map) -> Result<Properties, Error> {
    let mut props = Properties::new();
    for (name, value) in map {
        let text = value.into_immutable_string();
        let text =
            text.map_err(|kind| invalid(format!("property {name}: a {kind} is not text")))?;
        props.insert(name.to_string(), text.to_string());
    }
    Ok(props)
}

pub fn exists(cx: &Cx, ds: &str) -> Result<bool, Error> {
    dataset_name(ds)?;
    let out = zfs(cx, Kind::Read, true, &["list", "-H", "-o", "name", ds])?;
    match out.status {
        0 if single_line(&out.stdout).as_deref() == Ok(ds) => Ok(true),
        0 => Err(unreadable(&format!("zfs list {ds}"), "exit 0 without the dataset's name")),
        1 if String::from_utf8_lossy(&out.stderr).contains(ABSENT) => Ok(false),
        _ => Err(refused(&format!("zfs list {ds}"), &out)),
    }
}

/// The property as `zfs get -p` gives it: sizes in bytes, everything else as set.
pub fn get(cx: &Cx, ds: &str, prop: &str) -> Result<String, Error> {
    dataset_name(ds)?;
    property_name(prop)?;
    let what = format!("zfs get {prop} {ds}");
    let out = zfs(cx, Kind::Read, true, &["get", "-Hp", "-o", "value", prop, ds])?;
    if out.status != 0 {
        return Err(refused(&what, &out));
    }
    single_line(&out.stdout).map_err(|why| unreadable(&what, why))
}

/// The dataset exists and has these properties. A dataset that is missing is created *with*
/// them, so it never exists, mounted, at a default it was not meant to have. Its parent is not
/// created: a parent made in passing would get defaults nobody chose.
///
/// zfs gives the same reply for a dataset that is absent and for one whose pool is not imported,
/// so "absent" alone is not grounds to create. The parent has to be there first.
pub fn ensure_dataset(cx: &Cx, ds: &str, props: &Properties) -> Result<(), Error> {
    for (prop, want) in props {
        property_name(prop)?;
        property_value(prop, want)?;
    }
    if exists(cx, ds)? {
        return props.iter().try_for_each(|(prop, want)| ensure_property(cx, ds, prop, want));
    }
    let what = format!("zfs create {ds}");
    let Some((parent, _)) = ds.rsplit_once('/') else {
        return Err(missing(
            &what,
            &format!("the pool {ds} is not there, and a pool is not created"),
        ));
    };
    if !exists(cx, parent)? {
        return Err(missing(&what, &format!("its parent {parent} does not exist")));
    }
    let assignments: Vec<String> =
        props.iter().map(|(prop, want)| format!("{prop}={want}")).collect();
    let mut args = vec!["create"];
    for assignment in &assignments {
        args.extend(["-o", assignment.as_str()]);
    }
    args.push(ds);
    mutate(cx, &what, &args)
}

/// The property has this value; `zfs set` runs only when it does not. Setting a mountpoint to the
/// value it has still remounts, and fails on a dataset in use.
pub fn ensure_property(cx: &Cx, ds: &str, prop: &str, want: &str) -> Result<(), Error> {
    property_value(prop, want)?;
    let have = get(cx, ds, prop)?;
    if canonical(prop, want)? == have {
        return Ok(());
    }
    let assignment = format!("{prop}={want}");
    mutate(cx, &format!("zfs set {assignment} {ds}"), &["set", &assignment, ds])
}

fn mutate(cx: &Cx, what: &str, args: &[&str]) -> Result<(), Error> {
    let out = zfs(cx, Kind::Mutate, false, args)?;
    match out.status {
        0 => Ok(()),
        _ => Err(refused(what, &out)),
    }
}

fn zfs(cx: &Cx, kind: Kind, parses_output: bool, args: &[&str]) -> Result<Output, Error> {
    let argv = std::iter::once(NAME).chain(args.iter().copied()).map(str::to_string).collect();
    cx.call(kind, Op::Exec { argv }, DEADLINE, parses_output)
}

/// The tool ran and said no. zfs has no exit code for "you may not"; its message is what tells.
fn refused(what: &str, out: &Output) -> Error {
    let stderr = String::from_utf8_lossy(&out.stderr);
    let code = match stderr.contains("permission denied") {
        true => Code::Denied,
        false => Code::Refused,
    };
    Error::new(code, format!("{what}: exit {}: {}", out.status, stderr.trim()))
}

fn unreadable(what: &str, why: &str) -> Error {
    Error::new(Code::InvalidAnswer, format!("{what}: {why}"))
}

fn missing(what: &str, why: &str) -> Error {
    Error::new(Code::NotFound, format!("{what}: {why}"))
}

fn invalid(why: String) -> Error {
    Error::new(Code::InvalidArgument, why)
}

fn single_line(bytes: &[u8]) -> Result<String, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "the answer is not UTF-8")?;
    let line = text.strip_suffix('\n').unwrap_or(text);
    if line.is_empty() || line.chars().any(char::is_control) {
        return Err("the answer is not one line of text");
    }
    Ok(line.to_string())
}

fn dataset_name(ds: &str) -> Result<(), Error> {
    let starts_ok = ds.chars().next().is_some_and(|c| c.is_ascii_alphanumeric());
    let chars_ok = ds.chars().all(|c| c.is_ascii_alphanumeric() || "_.:-/".contains(c));
    let parts_ok = ds.split('/').all(|part| !part.is_empty());
    match starts_ok && chars_ok && parts_ok {
        true => Ok(()),
        false => Err(invalid(format!("{ds:?} is not a dataset name"))),
    }
}

fn property_name(prop: &str) -> Result<(), Error> {
    let starts_ok = prop.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    let chars_ok =
        prop.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_.:-".contains(c));
    match starts_ok && chars_ok {
        true => Ok(()),
        false => Err(invalid(format!("{prop:?} is not a property name"))),
    }
}

fn property_value(prop: &str, value: &str) -> Result<(), Error> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(invalid(format!("{value:?} is not a value for {prop}")));
    }
    canonical(prop, value).map(drop)
}

/// The value as `zfs get -p` would give it back.
fn canonical(prop: &str, value: &str) -> Result<String, Error> {
    if !SIZES.contains(&prop) {
        return Ok(value.to_string());
    }
    let not_a_size = || {
        let accepted = "digits and one of K M G T P E, or none";
        invalid(format!("{value:?} is not a size for {prop}: {accepted}"))
    };
    bytes(value).map(|n| n.to_string()).ok_or_else(not_a_size)
}

/// `none`, `0`, `1048576`, `200G`. Fractions and two-letter units are not taken: zfs rounds them,
/// and what it rounds to is not what was asked for.
fn bytes(value: &str) -> Option<u64> {
    if value == "none" {
        return Some(0);
    }
    let split = value.find(|c: char| !c.is_ascii_digit()).unwrap_or(value.len());
    let (digits, unit) = value.split_at(split);
    let shift = match unit {
        "" => 0,
        "K" => 10,
        "M" => 20,
        "G" => 30,
        "T" => 40,
        "P" => 50,
        "E" => 60,
        _ => return None,
    };
    digits.parse::<u64>().ok()?.checked_mul(1 << shift)
}

/// The in-memory `zfs`, for exactly the commands this connector issues. `None` for anything else,
/// so a command the model does not know cannot pass a check unnoticed.
pub fn model(datasets: &mut Datasets, args: &[String]) -> Option<Output> {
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

#[cfg(test)]
mod tests {
    use super::bytes;

    #[test]
    fn sizes_are_exact_or_refused() {
        assert_eq!(bytes("none"), Some(0));
        assert_eq!(bytes("0"), Some(0));
        assert_eq!(bytes("1K"), Some(1024));
        assert_eq!(bytes("200G"), Some(200 << 30));
        assert_eq!(bytes("15E"), Some(15 << 60));
        assert_eq!(bytes("16E"), None);
        assert_eq!(bytes("1.5G"), None);
        assert_eq!(bytes("1GB"), None);
        assert_eq!(bytes("G"), None);
        assert_eq!(bytes(""), None);
    }
}
