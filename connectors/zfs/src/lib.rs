//! `zfs::` — datasets and their properties.
//!
//! The rule this connector exists for: *could not find out* is never *is not there*. `exists`
//! answers `false` only for the one reply that means the dataset is absent; every other reply is
//! an error, and an error stops the script before it can act on a guess.

#![deny(missing_docs)]

mod model;
mod verify;

use rhai::Map;
use rhai::plugin::*;
use rhaitool_core::connector::{Connector, Cx, Model, lift};
use rhaitool_core::effect::{Kind, Op, Output};
use rhaitool_core::error::{Code, Error};
use rhaitool_core::runtime::Runtime;
use std::collections::BTreeMap;
use std::time::Duration;

const NAME: &str = "zfs";
const DEADLINE: Duration = Duration::from_secs(60);
const ABSENT: &str = "dataset does not exist";

/// Properties `zfs get -p` answers in bytes whatever unit they were set in.
const SIZES: [&str; 5] = ["quota", "refquota", "reservation", "refreservation", "recordsize"];

/// The other properties this connector handles. Each one it handles, the model answers for, so a
/// property is added here together with its model.
const OTHERS: [&str; 3] = ["mountpoint", "canmount", "readonly"];

/// The properties a dataset inherits from its parent, user properties aside.
const INHERITED: [&str; 3] = ["mountpoint", "readonly", "recordsize"];

type Properties = BTreeMap<String, String>;
type Datasets = BTreeMap<String, Properties>;

/// The `zfs::` functions, their models of `zfs` and the steps that hold it to the real one.
pub const CONNECTOR: Connector = Connector {
    name: NAME,
    register,
    model: Some(Model { program: NAME, answer: model::answer, partial: None }),
    verify: Some(verify::steps),
};

fn register(rt: &mut Runtime) {
    rt.engine.register_static_module(NAME, exported_module!(functions).into());
}

/// The functions a script calls.
#[export_module]
pub mod functions {
    use rhai::Map;

    /// `true` when the filesystem is there, `false` only when zfs answers that nothing by that
    /// name exists. Any other answer stops the script with an error: not being able to find out
    /// is never taken for absent, and a volume by that name is not the filesystem asked about.
    /// zfs gives the same answer for a pool that is not imported, which is why `ensure_dataset`
    /// asks about the parent before it creates.
    ///
    /// A dataset that is there:
    /// ```rhai
    /// // world: { "zfs": { "tank": {}, "tank/a": {} } }
    /// print(zfs::exists("tank/a"));
    /// ```
    ///
    /// A dataset that is not:
    /// ```rhai
    /// // world: { "zfs": { "tank": {} } }
    /// print(zfs::exists("tank/a"));
    /// ```
    #[rhai_fn(return_raw)]
    pub fn exists(ctx: NativeCallContext, dataset: &str) -> Result<bool, Box<EvalAltResult>> {
        lift(&ctx, super::exists(&Cx::of(&ctx, NAME)?, dataset))
    }

    /// The property of a filesystem as `zfs get -p` gives it: sizes in bytes, everything else as
    /// set or inherited. A filesystem that is not there is `not_found`.
    ///
    /// A size, in bytes:
    /// ```rhai
    /// // world: { "zfs": { "tank": {}, "tank/a": { "quota": "1G" } } }
    /// print(zfs::get("tank/a", "quota"));
    /// ```
    ///
    /// An inherited mountpoint:
    /// ```rhai
    /// // world: { "zfs": { "tank": { "mountpoint": "/srv" }, "tank/a": {} } }
    /// print(zfs::get("tank/a", "mountpoint"));
    /// ```
    #[rhai_fn(return_raw)]
    pub fn get(
        ctx: NativeCallContext,
        dataset: &str,
        property: &str,
    ) -> Result<String, Box<EvalAltResult>> {
        lift(&ctx, super::get(&Cx::of(&ctx, NAME)?, dataset, property))
    }

    /// When it returns, the dataset exists with these properties as its own, as
    /// `ensure_property` says. A missing dataset is created with them in one command, never with
    /// defaults first; an existing one has a property set only where it is not its own already. The parent has to exist: nothing is created in passing, and a
    /// pool that is gone is `not_found`, not a dataset to create. A volume by that name is
    /// `refused`. Success is acknowledged: zfs answers a change only after making it, so its
    /// exit status is taken at its word. When the create fails or times out, the dataset is read
    /// again and finished if it is there.
    ///
    /// A dataset that is not there:
    /// ```rhai
    /// // world: { "zfs": { "tank": {} } }
    /// zfs::ensure_dataset("tank/a", #{ mountpoint: "/srv/a", quota: "1G" });
    /// ```
    ///
    /// A dataset that is there, with one property different:
    /// ```rhai
    /// // world: { "zfs": { "tank": {}, "tank/a": { "mountpoint": "/srv/a", "quota": "2G" } } }
    /// zfs::ensure_dataset("tank/a", #{ mountpoint: "/srv/a", quota: "1G" });
    /// ```
    ///
    /// A parent that is not there:
    /// ```rhai
    /// // world: { "zfs": { "tank": {} } }
    /// // fails: not_found
    /// zfs::ensure_dataset("tank/a/b", #{});
    /// ```
    #[rhai_fn(return_raw)]
    pub fn ensure_dataset(
        ctx: NativeCallContext,
        dataset: &str,
        properties: Map,
    ) -> Result<(), Box<EvalAltResult>> {
        let properties = lift(&ctx, super::properties(properties))?;
        lift(&ctx, super::ensure_dataset(&Cx::of(&ctx, NAME)?, dataset, &properties))
    }

    /// When it returns, the filesystem has the value as its own: set on it, compared as zfs gives
    /// it back (`200G` is `214748364800`). A value it only inherits is set on it, so that what
    /// its parent has no longer decides it; a property that cannot be inherited may also have
    /// the value by default. Datasets below that inherit the property get the value too.
    /// `zfs set` runs only when the value is not its own already. Success is acknowledged:
    /// zfs answers a change only after making it, so its exit status is taken at its word. When
    /// it fails or times out, the property is read again and the value it has decides. A size zfs
    /// would round (`1.5G`, `1GB`), or a property this connector does not handle, is refused
    /// before any call.
    ///
    /// A property that differs:
    /// ```rhai
    /// // world: { "zfs": { "tank": {}, "tank/a": {} } }
    /// zfs::ensure_property("tank/a", "quota", "200G");
    /// ```
    ///
    /// A property that has the value, written another way:
    /// ```rhai
    /// // world: { "zfs": { "tank": {}, "tank/a": { "quota": "214748364800" } } }
    /// zfs::ensure_property("tank/a", "quota", "200G");
    /// ```
    ///
    /// A value it only inherits:
    /// ```rhai
    /// // world: { "zfs": { "tank": { "readonly": "on" }, "tank/a": {} } }
    /// zfs::ensure_property("tank/a", "readonly", "on");
    /// ```
    ///
    /// A size zfs would round:
    /// ```rhai
    /// // world: { "zfs": { "tank": {}, "tank/a": {} } }
    /// // fails: invalid_argument
    /// zfs::ensure_property("tank/a", "quota", "1.5G");
    /// ```
    #[rhai_fn(return_raw)]
    pub fn ensure_property(
        ctx: NativeCallContext,
        dataset: &str,
        property: &str,
        value: &str,
    ) -> Result<(), Box<EvalAltResult>> {
        lift(&ctx, super::ensure_property(&Cx::of(&ctx, NAME)?, dataset, property, value))
    }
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

fn exists(cx: &Cx, ds: &str) -> Result<bool, Error> {
    dataset_name(ds)?;
    let what = format!("zfs list {ds}");
    let out = zfs(cx, Kind::Read, ds, true, &["list", "-H", "-o", "name,type", ds])?;
    match out.status {
        0 => match two_fields(&out.stdout) {
            Some((name, kind)) if name == ds && kind == "filesystem" => Ok(true),
            Some((name, kind)) if name == ds => Err(Error::new(
                Code::Refused,
                format!("{what}: {ds} is a {kind}, not a filesystem"),
            )),
            _ => Err(unreadable(&what, "exit 0 without the dataset's name and type")),
        },
        1 if String::from_utf8_lossy(&out.stderr).contains(ABSENT) => Ok(false),
        _ => Err(refused(&what, &out)),
    }
}

/// The filesystem is there; one that is not is `not_found` for `what`.
fn filesystem(cx: &Cx, ds: &str, what: &str) -> Result<(), Error> {
    match exists(cx, ds)? {
        true => Ok(()),
        false => Err(missing(what, &format!("{ds} does not exist"))),
    }
}

fn get(cx: &Cx, ds: &str, prop: &str) -> Result<String, Error> {
    dataset_name(ds)?;
    property_name(prop)?;
    filesystem(cx, ds, &format!("zfs get {prop} {ds}"))?;
    value(cx, ds, prop).map(|(value, _)| value)
}

/// The property as `zfs get -p` gives it, sizes in bytes, and where its value comes from:
/// `local`, `default`, `inherited from <dataset>`.
fn value(cx: &Cx, ds: &str, prop: &str) -> Result<(String, String), Error> {
    let what = format!("zfs get {prop} {ds}");
    let subject = format!("{ds} {prop}");
    let args = ["get", "-Hp", "-o", "value,source", prop, ds];
    let out = zfs(cx, Kind::Read, &subject, true, &args)?;
    if out.status != 0 {
        return Err(refused(&what, &out));
    }
    let (value, source) = two_fields(&out.stdout)
        .ok_or_else(|| unreadable(&what, "the answer is not a value and its source"))?;
    Ok((value.to_string(), source.to_string()))
}

/// Whether the dataset has the value as its own: set on it, or by default where no parent could
/// decide it.
fn own(prop: &str, want: &str, (value, source): &(String, String)) -> Result<bool, Error> {
    let inherited = INHERITED.contains(&prop) || prop.contains(':');
    let from_itself = source == "local" || (source == "default" && !inherited);
    Ok(from_itself && canonical(prop, want)? == *value)
}

/// The dataset exists and has these properties. A dataset that is missing is created *with*
/// them, so it never exists, mounted, at a default it was not meant to have. Its parent is not
/// created: a parent made in passing would get defaults nobody chose.
///
/// zfs gives the same reply for a dataset that is absent and for one whose pool is not imported,
/// so "absent" alone is not grounds to create. The parent has to be there first.
fn ensure_dataset(cx: &Cx, ds: &str, props: &Properties) -> Result<(), Error> {
    for (prop, want) in props {
        property_name(prop)?;
        property_value(prop, want)?;
    }
    if exists(cx, ds)? {
        return props.iter().try_for_each(|(prop, want)| set_property(cx, ds, prop, want));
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
    let finish = || match exists(cx, ds)? {
        true => props.iter().try_for_each(|(prop, want)| set_property(cx, ds, prop, want)),
        false => Err(missing(&what, "the dataset is not there")),
    };
    mutate(cx, ds, &what, &args, finish)
}

fn ensure_property(cx: &Cx, ds: &str, prop: &str, want: &str) -> Result<(), Error> {
    dataset_name(ds)?;
    property_name(prop)?;
    property_value(prop, want)?;
    filesystem(cx, ds, &format!("zfs set {prop}={want} {ds}"))?;
    set_property(cx, ds, prop, want)
}

/// The property of a filesystem that is there has this value as its own; `zfs set` runs only
/// when it does not. Setting a mountpoint to the value it has still remounts, and fails on a
/// dataset in use.
fn set_property(cx: &Cx, ds: &str, prop: &str, want: &str) -> Result<(), Error> {
    property_value(prop, want)?;
    if own(prop, want, &value(cx, ds, prop)?)? {
        return Ok(());
    }
    let assignment = format!("{prop}={want}");
    let what = format!("zfs set {assignment} {ds}");
    let finish = || {
        let now = value(cx, ds, prop)?;
        match own(prop, want, &now)? {
            true => Ok(()),
            false => Err(Error::new(Code::Refused, format!("{prop} is {}, {}", now.0, now.1))),
        }
    };
    mutate(cx, &format!("{ds} {prop}"), &what, &["set", &assignment, ds], finish)
}

/// A mutating command whose success is taken at its word. When it does not succeed, it may still
/// have done all or part of its work (zfs creates a dataset and then fails to mount it), so
/// `finish` reads what it left and completes it or fails. Its failure is reported with the
/// command's own, whose code stands: a timeout stays a timeout. An interrupted run stops at once.
fn mutate(
    cx: &Cx,
    subject: &str,
    what: &str,
    args: &[&str],
    finish: impl FnOnce() -> Result<(), Error>,
) -> Result<(), Error> {
    let failed = match zfs(cx, Kind::Mutate, subject, false, args) {
        Ok(out) if out.status == 0 => return Ok(()),
        Ok(out) => refused(what, &out),
        Err(error) if error.code == Code::Interrupted => return Err(error),
        Err(error) => error,
    };
    finish().map_err(|after| {
        let message = format!("{}; read again: {}", failed.message, after.message);
        Error::new(failed.code, message)
    })
}

fn zfs(
    cx: &Cx,
    kind: Kind,
    subject: &str,
    parses_output: bool,
    args: &[&str],
) -> Result<Output, Error> {
    let argv = std::iter::once(NAME).chain(args.iter().copied()).map(str::to_string).collect();
    cx.call(kind, subject, Op::Exec { argv }, DEADLINE, parses_output)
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

/// Two tab-separated fields on one line, as `zfs list -H -o name,type` gives one dataset and
/// `zfs get -H -o value,source` one property.
fn two_fields(bytes: &[u8]) -> Option<(&str, &str)> {
    let line = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
    let (first, second) = line.split_once('\t')?;
    let clean = |field: &str| !field.is_empty() && !field.chars().any(char::is_control);
    (clean(first) && clean(second)).then_some((first, second))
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

/// One of the properties this connector handles, or a user property (`module:name`).
fn property_name(prop: &str) -> Result<(), Error> {
    let starts_ok = prop.chars().next().is_some_and(|c| c.is_ascii_lowercase());
    let chars_ok =
        prop.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || "_.:-".contains(c));
    if !(starts_ok && chars_ok) {
        return Err(invalid(format!("{prop:?} is not a property name")));
    }
    if !(SIZES.contains(&prop) || OTHERS.contains(&prop) || prop.contains(':')) {
        let handled = SIZES.iter().chain(&OTHERS).copied().collect::<Vec<_>>().join(", ");
        return Err(invalid(format!(
            "{prop} is not a property this connector handles: {handled}, or a user property"
        )));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::{bytes, canonical, dataset_name, property_name, property_value};
    use proptest::prelude::*;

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

    const UNITS: [(&str, u32); 7] =
        [("", 0), ("K", 10), ("M", 20), ("G", 30), ("T", 40), ("P", 50), ("E", 60)];

    proptest! {
        #[test]
        fn a_size_is_its_number_times_its_unit(n in 0_u64..1 << 20, unit in 0_usize..7) {
            let (suffix, shift) = UNITS.get(unit).copied().unwrap_or_default();
            let expected = n.checked_mul(1 << shift);
            prop_assert_eq!(bytes(&format!("{n}{suffix}")), expected);
        }

        #[test]
        fn canonical_is_what_it_gives_back(value in "[0-9]{1,6}[KMGT]?|none") {
            let once = canonical("quota", &value).unwrap_or_default();
            prop_assert_eq!(canonical("quota", &once).ok(), Some(once.clone()));
        }

        #[test]
        fn an_accepted_name_cannot_be_read_as_an_option(name in "\\PC{0,12}") {
            if dataset_name(&name).is_ok() {
                prop_assert!(!name.starts_with('-'));
                prop_assert!(!name.chars().any(|c| c.is_whitespace() || c.is_control()));
                prop_assert!(!name.contains("//") && !name.ends_with('/'));
            }
            if property_name(&name).is_ok() {
                prop_assert!(!name.starts_with('-') && !name.contains('='));
            }
        }

        #[test]
        fn an_accepted_value_is_one_line(value in "\\PC{0,12}|.{0,3}\n.{0,3}") {
            if property_value("mountpoint", &value).is_ok() {
                prop_assert!(!value.is_empty() && !value.chars().any(char::is_control));
            }
        }
    }
}
