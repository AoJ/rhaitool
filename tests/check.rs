//! The generated runs: what they accept, and that they catch the mistake they are for.

use rhai::{EvalAltResult, ImmutableString, Module};
use rhaitool::backend::mem::World;
use rhaitool::check::check;
use rhaitool::connector::{json, register_all, zfs};
use rhaitool::effect::{Call, Kind, Op, Shared};
use rhaitool::runtime::Runtime;
use std::time::Duration;

const VOLUMES: &str = include_str!("../examples/volumes.rhai");
const WORLD: &str = include_str!("../examples/volumes.world.json");

fn world(json: &str) -> World {
    serde_json::from_str(json).expect("world")
}

#[test]
fn the_example_holds_under_every_generated_fault() {
    let report = check(VOLUMES, &[world(WORLD)], &register_all).expect("compiles");
    assert!(report.passed(), "{report:#?}");
    assert_eq!(report.calls, 10);
    assert!(report.runs > 100, "{report:#?}");
}

#[test]
fn a_branch_no_world_reaches_is_reported() {
    let every_volume_unbounded = r#"{
        "files": { "/etc/storage.json": { "volumes": [
            { "dataset": "tank/a", "mountpoint": "/a", "quota": null } ] } },
        "zfs": { "tank": {} }
    }"#;
    let report = check(VOLUMES, &[world(every_volume_unbounded)], &register_all).expect("compiles");
    assert!(report.violations.is_empty(), "{report:#?}");
    assert!(report.uncovered.iter().any(|node| node.starts_with("7:")), "{report:#?}");

    let both = [world(every_volume_unbounded), world(WORLD)];
    let report = check(VOLUMES, &both, &register_all).expect("compiles");
    assert!(report.passed(), "{report:#?}");
}

#[test]
fn a_world_the_script_cannot_handle_is_a_violation() {
    let no_pool = r#"{
        "files": { "/etc/storage.json": { "volumes": [
            { "dataset": "tank/a", "mountpoint": "/a", "quota": "1G" } ] } }
    }"#;
    let report = check(VOLUMES, &[world(no_pool)], &register_all).expect("compiles");
    assert!(report.violations[0].contains("no such pool 'tank'"), "{report:#?}");
}

/// The mistake from the bash this replaces: every reply but success means "not there".
fn naive_zfs(rt: &mut Runtime, backend: &Shared) {
    json::register(rt, backend.clone());
    let mut module = Module::new();
    let b = backend.clone();
    module.set_native_fn("ensure_dataset", move |ds: ImmutableString| -> Result<(), Box<EvalAltResult>> {
        let exec = |kind, args: &[&str]| {
            let mut argv = vec!["zfs".to_string()];
            argv.extend(args.iter().map(|a| a.to_string()));
            let call = Call {
                kind,
                op: Op::Exec { argv },
                deadline: Duration::from_secs(60),
                parses_output: false,
            };
            b.borrow_mut().call(&call)
        };
        let there = matches!(exec(Kind::Read, &["list", "-H", "-o", "name", &ds]), Ok(out) if out.status == 0);
        if !there {
            let _ = exec(Kind::Mutate, &["create", "-p", &ds]);
        }
        Ok(())
    });
    let b = backend.clone();
    module.set_native_fn(
        "ensure_property",
        move |ds: ImmutableString, prop: ImmutableString, want: ImmutableString| {
            zfs::ensure_property(&b, &ds, &prop, &want).map_err(Into::<Box<EvalAltResult>>::into)
        },
    );
    rt.engine.register_static_module("zfs", module.into());
}

#[test]
fn could_not_find_out_taken_for_absent_is_caught() {
    let report = check(VOLUMES, &[world(WORLD)], &naive_zfs).expect("compiles");
    let caught = |fault: &str, what: &str| {
        report.violations.iter().any(|v| v.contains(fault) && v.contains(what))
    };
    assert!(
        caught("Timeout", "went on to `zfs create -p tank/volume/photos` after the read failed"),
        "{report:#?}"
    );
    assert!(
        caught("PermissionDenied", "went on to `zfs create -p tank/volume/photos`"),
        "{report:#?}"
    );
    assert!(caught("Timeout", "the script reported success"), "{report:#?}");
}
