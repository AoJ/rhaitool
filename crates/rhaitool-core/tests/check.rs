//! The generated runs: what they accept, and that they catch the mistakes they are for.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rhai::{EvalAltResult, ImmutableString, Map, Module, NativeCallContext};
use rhaitool_core::check::{Report, check};
use rhaitool_core::connector::{Cx, clock, json, register_all};
use rhaitool_core::effect::{Kind, Op, Shared, Site};
use rhaitool_core::error::{Code, Error};
use rhaitool_core::mem::World;
use rhaitool_core::report::witness;
use rhaitool_core::runtime::Runtime;
use std::time::Duration;

const VOLUMES: &str = include_str!("../../../examples/volumes.rhai");
const EXISTING: &str = include_str!("../../../examples/volumes.world.json");
const FRESH: &str = include_str!("../../../examples/volumes.fresh.world.json");
const WITNESS: &str = include_str!("../../../examples/volumes.witness.md");

fn worlds(named: &[(&str, &str)]) -> Vec<(String, World)> {
    let parse = |json: &str| serde_json::from_str(json).expect("world");
    named.iter().map(|(name, json)| (name.to_string(), parse(json))).collect()
}

fn example() -> Report {
    let both = [("volumes.world.json", EXISTING), ("volumes.fresh.world.json", FRESH)];
    check(VOLUMES, &worlds(&both), &register_all).expect("compiles")
}

#[test]
fn the_example_holds_under_every_generated_fault() {
    let report = example();
    assert!(report.passed(), "{:#?}", report.violations());
    assert!(report.runs > 150, "{}", report.runs);
}

/// Run with `UPDATE_WITNESS=1` to see the report this expects on stderr.
#[test]
fn the_witness_of_the_example_is_the_committed_one() {
    let produced = witness("volumes.rhai", &example());
    assert!(
        produced == WITNESS,
        "examples/volumes.witness.md is stale; the report now is:\n{produced}"
    );
}

#[test]
fn a_branch_no_world_reaches_is_reported() {
    let no_quota = r#"{
        "files": { "/etc/storage.json": { "parent": "tank", "volumes": [
            { "name": "a", "mountpoint": "/a", "quota": null } ] } },
        "zfs": { "tank": {} }
    }"#;
    let report = check(VOLUMES, &worlds(&[("no quota", no_quota)]), &register_all).unwrap();
    assert!(report.violations().is_empty(), "{:#?}", report.violations());
    assert!(report.uncovered.iter().any(|(site, _)| site.line == 10), "{:#?}", report.uncovered);
    assert!(witness("volumes.rhai", &report).contains("## Not executed by any run"));
}

const NIGHT: &str = r#"
let hour = clock::hour_utc();
if hour >= 22 || hour < 6 {
    zfs::ensure_property("tank", "readonly", "off");
} else {
    zfs::ensure_property("tank", "readonly", "on");
}
"#;

fn at(hour: u64) -> String {
    format!(
        r#"{{ "clock": {}, "zfs": {{ "tank": {{}} }} }}"#,
        1_800_000_000 / 86_400 * 86_400 + hour * 3600
    )
}

#[test]
fn a_branch_on_the_clock_needs_a_world_at_that_time() {
    let noon = at(12);
    let report = check(NIGHT, &worlds(&[("noon", &noon)]), &register_all).unwrap();
    let lines: Vec<usize> = report.uncovered.iter().map(|(site, _)| site.line).collect();
    assert!(lines.contains(&4), "the night branch: {lines:?}");

    let (late, early) = (at(23), at(3));
    let all = [("noon", noon.as_str()), ("late", &late), ("early", &early)];
    let report = check(NIGHT, &worlds(&all), &register_all).unwrap();
    assert!(report.passed(), "{:#?} {:#?}", report.violations(), report.uncovered);

    let report = check(NIGHT, &worlds(&[("late", &late)]), &register_all).unwrap();
    let lines: Vec<usize> = report.uncovered.iter().map(|(site, _)| site.line).collect();
    assert!(lines.contains(&3), "the right-hand side of ||, never evaluated at 23:00: {lines:?}");
    assert!(lines.contains(&6), "the day branch: {lines:?}");
}

#[test]
fn a_world_the_script_cannot_handle_is_a_violation() {
    let no_pool = r#"{
        "files": { "/etc/storage.json": { "parent": "tank/volume", "volumes": [] } }
    }"#;
    let report = check(VOLUMES, &worlds(&[("no pool", no_pool)]), &register_all).unwrap();
    let violations = report.violations();
    assert!(
        violations.iter().any(|v| v.contains("its parent tank does not exist")),
        "{violations:#?}"
    );
}

#[test]
fn a_missing_parent_is_an_error_not_something_made_in_passing() {
    let no_parent = r#"{
        "files": { "/etc/storage.json": { "parent": "tank/a/b", "volumes": [] } },
        "zfs": { "tank": {} }
    }"#;
    let report = check(VOLUMES, &worlds(&[("no parent", no_parent)]), &register_all).unwrap();
    let violations = report.violations();
    assert!(
        violations.iter().any(|v| v.contains("its parent tank/a does not exist")),
        "{violations:#?}"
    );
}

/// The mistake from the bash this replaces: every reply but success means "not there".
fn naive_zfs(rt: &mut Runtime, backend: &Shared) {
    json::register(rt, backend.clone());
    clock::register(rt, backend.clone());
    let mut module = Module::new();
    let b = backend.clone();
    module.set_native_fn(
        "ensure_dataset",
        move |ctx: NativeCallContext, ds: ImmutableString, _: Map| -> Result<(), Box<EvalAltResult>> {
            let line = ctx.call_position().line().unwrap_or(0);
            let cx = Cx::new(&b, "zfs", Site { line, column: 0 });
            let zfs = |kind, args: &[&str]| {
                let argv = std::iter::once("zfs").chain(args.iter().copied());
                let op = Op::Exec { argv: argv.map(str::to_string).collect() };
                cx.call(kind, op, Duration::from_secs(60), false)
            };
            let there = matches!(zfs(Kind::Read, &["list", "-H", "-o", "name", &ds]), Ok(out) if out.status == 0);
            if !there {
                let _ = zfs(Kind::Mutate, &["create", &ds]);
            }
            Ok(())
        },
    );
    module.set_native_fn(
        "ensure_property",
        |_: ImmutableString, _: ImmutableString, _: ImmutableString| Ok(()),
    );
    rt.engine.register_static_module("zfs", module.into());
}

#[test]
fn could_not_find_out_taken_for_absent_is_caught() {
    let report = check(VOLUMES, &worlds(&[("existing", EXISTING)]), &naive_zfs).unwrap();
    let violations = report.violations();
    let caught =
        |fault: &str, what: &str| violations.iter().any(|v| v.contains(fault) && v.contains(what));
    assert!(
        caught("timeout", "went on to `zfs create tank/volume` after the read failed"),
        "{violations:#?}"
    );
    assert!(caught("permission denied", "went on to `zfs create tank/volume`"), "{violations:#?}");
    assert!(caught("timeout", "the script reported success"), "{violations:#?}");
    assert!(witness("volumes.rhai", &report).contains("**BROKEN**"));
}

#[test]
fn a_property_the_model_does_not_know_fails_the_check() {
    let script = r#"zfs::ensure_property("tank", "compression", "zstd");"#;
    let report =
        check(script, &worlds(&[("tank", r#"{ "zfs": { "tank": {} } }"#)]), &register_all).unwrap();
    let violations = report.violations();
    assert!(
        violations
            .iter()
            .any(|v| v.contains("no model answers `zfs get -Hp -o value compression tank`")),
        "{violations:#?}"
    );
}

/// A connector that reports every failure of a read as the same thing.
fn vague_json(rt: &mut Runtime, backend: &Shared) {
    let mut module = Module::new();
    let b = backend.clone();
    module.set_native_fn("read", move |ctx: NativeCallContext, path: ImmutableString| {
        let vague = || {
            let error = rhai::Dynamic::from(Error::new(Code::Failed, "could not read"));
            Box::new(EvalAltResult::ErrorRuntime(error, ctx.call_position()))
        };
        let text = json::read(&Cx::new(&b, "json", Site::default()), &path).map_err(|_| vague())?;
        ctx.engine().parse_json(&text, true).map_err(|_| vague())
    });
    rt.engine.register_static_module("json", module.into());
}

#[test]
fn a_failure_reported_as_something_it_is_not_is_caught() {
    let script = r#"let c = json::read("/etc/x.json"); print(c.a);"#;
    let world = r#"{ "files": { "/etc/x.json": { "a": 1 } } }"#;
    let report = check(script, &worlds(&[("x", world)]), &vague_json).unwrap();
    let violations = report.violations();
    assert!(
        violations.iter().any(|v| v.contains("reported as failed, which a timeout is not")),
        "{violations:#?}"
    );
    assert!(
        violations
            .iter()
            .any(|v| v.contains("reported as failed, which a permission denied is not")),
        "{violations:#?}"
    );
    assert!(
        !violations.iter().any(|v| v.contains("x, call 1 `read /etc/x.json`, failure")),
        "a failure is `failed`: {violations:#?}"
    );
}
