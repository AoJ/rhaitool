//! The examples under every generated fault, and the witness each of them commits.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rhaitool::CONNECTORS;
use rhaitool_core::check::{Report, check};
use rhaitool_core::mem::World;
use rhaitool_core::report::witness;

const VOLUMES: &str = include_str!("../../examples/zfs_volumes.rhai");
const EXISTING: &str = include_str!("../../examples/zfs_volumes.world.json");
const FRESH: &str = include_str!("../../examples/zfs_volumes.fresh.world.json");
const WITNESS: &str = include_str!("../../examples/zfs_volumes.witness.md");

fn worlds(named: &[(&str, &str)]) -> Vec<(String, World)> {
    let parse = |json: &str| serde_json::from_str(json).expect("world");
    named.iter().map(|(name, json)| (name.to_string(), parse(json))).collect()
}

fn example() -> Report {
    let both = [("zfs_volumes.world.json", EXISTING), ("zfs_volumes.fresh.world.json", FRESH)];
    check(VOLUMES, &worlds(&both), &CONNECTORS).expect("compiles")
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
    let produced = witness("zfs_volumes.rhai", &example());
    assert!(
        produced == WITNESS,
        "examples/zfs_volumes.witness.md is stale; the report now is:\n{produced}"
    );
}

#[test]
fn a_branch_no_world_reaches_is_reported() {
    let no_quota = r#"{
        "files": { "/etc/storage.json": { "parent": "tank", "volumes": [
            { "name": "a", "mountpoint": "/a", "quota": null } ] } },
        "zfs": { "tank": {} }
    }"#;
    let report = check(VOLUMES, &worlds(&[("no quota", no_quota)]), &CONNECTORS).unwrap();
    assert!(report.violations().is_empty(), "{:#?}", report.violations());
    assert!(report.uncovered.iter().any(|(site, _)| site.line == 10), "{:#?}", report.uncovered);
    assert!(witness("zfs_volumes.rhai", &report).contains("## Not executed by any run"));
}

#[test]
fn a_world_the_script_cannot_handle_is_a_violation() {
    let no_pool = r#"{
        "files": { "/etc/storage.json": { "parent": "tank/volume", "volumes": [] } }
    }"#;
    let report = check(VOLUMES, &worlds(&[("no pool", no_pool)]), &CONNECTORS).unwrap();
    let violations = report.violations();
    assert!(
        violations.iter().any(|v| v.contains("its parent tank does not exist")),
        "{violations:#?}"
    );
}
