//! `zfs::` against the in-memory zfs: what it refuses, what it reports, and that the generated
//! runs catch the mistake it exists to prevent.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use rhai::{EvalAltResult, ImmutableString, Map, Module, NativeCallContext};
use rhaitool_core::check::{Report, check};
use rhaitool_core::connector::{Connector, Cx, runtime};
use rhaitool_core::effect::{Fault, Kind, Op, Shared};
use rhaitool_core::error::Error;
use rhaitool_core::mem::{MemBackend, World};
use rhaitool_core::report::witness;
use rhaitool_core::runtime::Runtime;
use rhaitool_zfs::CONNECTOR;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

const DATASETS: &str = include_str!("datasets.rhai");

fn world(json: &str) -> World {
    serde_json::from_str(json).expect("world")
}

fn checked(script: &str, worlds: &[(&str, &str)], connector: Connector) -> Report {
    let worlds: Vec<(String, World)> =
        worlds.iter().map(|(name, json)| (name.to_string(), world(json))).collect();
    check(script, &worlds, &[connector]).expect("compiles")
}

fn violations(script: &str, world_json: &str) -> Vec<String> {
    checked(script, &[("w", world_json)], CONNECTOR).violations()
}

fn run(script: &str, world_json: &str) -> Result<(), Error> {
    let models = [CONNECTOR.model.expect("zfs has a model")];
    let backend: Shared = Rc::new(RefCell::new(MemBackend::new(world(world_json), &models, &[])));
    let rt = runtime(&[CONNECTOR], &backend);
    rt.compile(script).and_then(|script| rt.run(&script))
}

/// The world a run without faults ends in.
fn end(script: &str, world_json: &str) -> World {
    let models = [CONNECTOR.model.expect("zfs has a model")];
    let mem = Rc::new(RefCell::new(MemBackend::new(world(world_json), &models, &[])));
    let backend: Shared = mem.clone();
    let rt = runtime(&[CONNECTOR], &backend);
    rt.compile(script).and_then(|script| rt.run(&script)).expect("the run succeeds");
    drop(rt);
    mem.borrow().world.clone()
}

#[test]
fn a_value_only_inherited_is_set_on_the_dataset_itself() {
    let script = r#"
        zfs::ensure_dataset("tank/a", #{ mountpoint: "/srv/a", readonly: "on", "managed:by": "me" });
    "#;
    let parent = r#""tank": { "mountpoint": "/srv", "readonly": "on", "managed:by": "me" }"#;
    let fresh = end(script, &format!(r#"{{ "zfs": {{ {parent} }} }}"#));
    let there = end(script, &format!(r#"{{ "zfs": {{ {parent}, "tank/a": {{}} }} }}"#));
    assert_eq!(fresh, there);
    let own = there.programs.get("zfs").and_then(|zfs| zfs.get("tank/a")).expect("tank/a");
    assert_eq!(own["mountpoint"], "/srv/a", "{own}");
    assert_eq!(own["readonly"], "on", "{own}");
    assert_eq!(own["managed:by"], "me", "{own}");

    let script = r#"zfs::ensure_property("tank/a", "quota", "none");"#;
    let unchanged = r#"{ "zfs": { "tank": { "quota": "1G" }, "tank/a": {} } }"#;
    assert_eq!(end(script, unchanged), world(unchanged), "a quota is not inherited");
}

#[test]
fn the_vm_script_holds_under_every_generated_fault() {
    let worlds = [
        ("empty pool", r#"{ "zfs": { "tank": {} } }"#),
        (
            "made",
            r#"{ "zfs": { "tank": {}, "tank/volume": { "mountpoint": "none" },
              "tank/volume/photos": { "mountpoint": "/srv/photos", "quota": "200G" },
              "tank/volume/scratch": { "mountpoint": "/srv/scratch" } } }"#,
        ),
    ];
    let report = checked(DATASETS, &worlds, CONNECTOR);
    assert!(report.passed(), "{:#?} {:#?}", report.violations(), report.uncovered);
}

#[test]
fn names_and_values_zfs_could_misread_are_refused() {
    for source in [
        "zfs::ensure_dataset(\"-r\", #{});",
        "zfs::ensure_dataset(\"tank//a\", #{});",
        "zfs::ensure_dataset(\"tank/a b\", #{});",
        "zfs::ensure_dataset(\"tank/a\", #{ quota: \"1.5G\" });",
        "zfs::ensure_dataset(\"tank/a\", #{ quota: 5 });",
        "let v = zfs::get(\"tank\", \"-o\");",
        "zfs::ensure_property(\"tank\", \"quota\", \"\");",
        "zfs::ensure_property(\"tank\", \"quota\", \"1GB\");",
    ] {
        let error = run(source, r#"{ "zfs": { "tank": {} } }"#).unwrap_err();
        assert_eq!(error.code.as_str(), "invalid_argument", "{source}: {error}");
        assert!(error.message.contains("is not"), "{source}: {error}");
    }
}

#[test]
fn a_missing_parent_is_an_error_not_something_made_in_passing() {
    let error = run(
        "let a = 1;\n\n  zfs::ensure_dataset(\"tank/a/b\", #{});",
        r#"{ "zfs": { "tank": {} } }"#,
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "3:8: not_found: zfs create tank/a/b: its parent tank/a does not exist"
    );
}

#[test]
fn a_pool_that_is_not_there_is_an_error() {
    let error = run("zfs::ensure_dataset(\"tank/a\", #{});", "{}").unwrap_err();
    assert_eq!(error.code.as_str(), "not_found", "{error}");
    assert!(error.message.contains("its parent tank does not exist"), "{error}");
}

#[test]
fn a_property_the_connector_does_not_handle_is_refused_before_any_call() {
    for prop in ["compression", "volsize", "type"] {
        let script = format!(r#"zfs::ensure_property("tank", "{prop}", "1");"#);
        let error = run(&script, r#"{ "zfs": { "tank": {} } }"#).expect_err(prop);
        assert_eq!(error.code.as_str(), "invalid_argument", "{error}");
        assert!(error.message.contains("not a property this connector handles"), "{error}");
    }
    let found = violations(
        r#"zfs::ensure_property("tank", "managed:volume", "photos");"#,
        r#"{ "zfs": { "tank": {} } }"#,
    );
    assert!(found.is_empty(), "a user property is handled: {found:#?}");
}

#[test]
fn a_volume_is_not_taken_for_the_filesystem_asked_about() {
    let world = r#"{ "zfs": { "tank": {}, "tank/vol": { "type": "volume" } } }"#;
    for script in [
        r#"zfs::ensure_dataset("tank/vol", #{ quota: "1G" });"#,
        r#"zfs::ensure_property("tank/vol", "quota", "1G");"#,
        r#"let q = zfs::get("tank/vol", "quota");"#,
        r#"let e = zfs::exists("tank/vol");"#,
    ] {
        let error = run(script, world).expect_err(script);
        assert_eq!(error.code.as_str(), "refused", "{script}: {error}");
        assert!(error.message.contains("tank/vol is a volume, not a filesystem"), "{error}");
    }
}

#[test]
fn a_world_the_model_cannot_read_fails_the_check() {
    let found = violations(r#"let e = zfs::exists("tank");"#, r#"{ "zfs": ["tank"] }"#);
    assert!(found.iter().any(|v| v.contains("not one the model reads")), "{found:#?}");
    let found = violations(r#"let e = zfs::exists("tank");"#, r#"{ "zsf": { "tank": {} } }"#);
    assert!(found.iter().any(|v| v.contains("no model owns `zsf`")), "{found:#?}");
}

/// The mistake from the bash this replaces: every reply but success means "not there".
fn naive_register(rt: &mut Runtime) {
    let mut module = Module::new();
    module.set_native_fn(
        "ensure_dataset",
        move |ctx: NativeCallContext,
              ds: ImmutableString,
              _: Map|
              -> Result<(), Box<EvalAltResult>> {
            let cx = Cx::of(&ctx, "zfs")?;
            let zfs = |kind, args: &[&str]| {
                let argv = std::iter::once("zfs").chain(args.iter().copied());
                let op = Op::Exec { argv: argv.map(str::to_string).collect() };
                cx.call(kind, &ds, op, Duration::from_secs(60), false)
            };
            let listed = zfs(Kind::Read, &["list", "-H", "-o", "name,type", &ds]);
            if !matches!(listed, Ok(out) if out.status == 0) {
                let _ = zfs(Kind::Mutate, &["create", &ds]);
            }
            Ok(())
        },
    );
    rt.engine.register_static_module("zfs", module.into());
}

#[test]
fn could_not_find_out_taken_for_absent_is_caught() {
    let naive = Connector { register: naive_register, ..CONNECTOR };
    let script = r#"zfs::ensure_dataset("tank/volume", #{});"#;
    let report =
        checked(script, &[("made", r#"{ "zfs": { "tank": {}, "tank/volume": {} } }"#)], naive);
    let found = report.violations();
    let caught =
        |fault: &str, what: &str| found.iter().any(|v| v.contains(fault) && v.contains(what));
    assert!(
        caught("timeout", "went on to `zfs create tank/volume` after the read failed"),
        "{found:#?}"
    );
    assert!(caught("permission denied", "went on to `zfs create tank/volume`"), "{found:#?}");
    assert!(caught("timeout", "the script reported success"), "{found:#?}");
    assert!(witness("naive.rhai", &report).contains("**BROKEN**"));
}

#[test]
fn a_command_that_took_effect_and_then_failed_is_read_back_and_finished() {
    let report = checked(DATASETS, &[("empty pool", r#"{ "zfs": { "tank": {} } }"#)], CONNECTOR);
    let mut mutations = 0;
    for call in report.worlds.iter().flat_map(|world| &world.calls) {
        for (fault, outcome) in &call.faults {
            if fault.applies_the_call() {
                mutations += 1;
                assert!(
                    outcome.code.is_none() && outcome.problems.is_empty(),
                    "{}: {fault:?}: {outcome:?}",
                    call.call
                );
            }
        }
    }
    assert_eq!(
        mutations, 8,
        "four mutating calls, each applied then failed and applied then timed out"
    );
}

#[test]
fn a_command_that_did_not_take_effect_keeps_its_code() {
    let report = checked(
        r#"zfs::ensure_property("tank", "quota", "1G");"#,
        &[("tank", r#"{ "zfs": { "tank": {} } }"#)],
        CONNECTOR,
    );
    let set = report
        .worlds
        .iter()
        .flat_map(|w| &w.calls)
        .find(|c| c.call.kind == Kind::Mutate)
        .expect("a set");
    let code = |wanted: Fault| {
        set.faults.iter().find(|(fault, _)| *fault == wanted).and_then(|(_, outcome)| outcome.code)
    };
    assert_eq!(code(Fault::Timeout).map(|c| c.as_str()), Some("timeout"));
    assert_eq!(code(Fault::UnexpectedStatus).map(|c| c.as_str()), Some("refused"));
    assert_eq!(code(Fault::AppliedThenTimeout), None, "recovered");
    assert!(report.passed(), "{:#?}", report.violations());
}

mod any_world {
    use super::*;
    use proptest::prelude::*;
    use serde_json::{Map as Json, Value, json};

    const NAMES: [&str; 6] = ["tank/a", "tank/b", "tank/a/x", "tank/a/y", "tank/b/x", "tank/a/x/z"];

    fn properties() -> impl Strategy<Value = Json<String, Value>> {
        let mountpoint = prop::option::of(prop::sample::select(vec!["none", "/srv/p", "/srv/q"]));
        let quota = prop::option::of(prop::sample::select(vec!["none", "1G", "2G"]));
        (mountpoint, quota).prop_map(|(m, q)| {
            let mut props = Json::new();
            props.extend(m.map(|m| ("mountpoint".to_string(), json!(m))));
            props.extend(q.map(|q| ("quota".to_string(), json!(q))));
            props
        })
    }

    /// A pool and some of the datasets below it, each with its parent.
    fn world() -> impl Strategy<Value = Value> {
        prop::collection::vec((prop::bool::ANY, properties()), NAMES.len()).prop_map(|picked| {
            let mut zfs = Json::new();
            zfs.insert("tank".into(), json!({}));
            for (name, (there, props)) in NAMES.iter().zip(picked) {
                let parent = name.rsplit_once('/').map_or("", |(parent, _)| parent);
                if there && zfs.contains_key(parent) {
                    zfs.insert(name.to_string(), Value::Object(props));
                }
            }
            json!({ "zfs": zfs })
        })
    }

    fn literal(props: &Json<String, Value>) -> String {
        let pairs: Vec<String> = props
            .iter()
            .map(|(k, v)| format!("{k}: \"{}\"", v.as_str().unwrap_or_default()))
            .collect();
        format!("#{{ {} }}", pairs.join(", "))
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

        #[test]
        fn ensure_dataset_holds_in_any_world(
            world in world(),
            target in prop::sample::select(NAMES.to_vec()),
            wanted in properties(),
        ) {
            let script = format!("zfs::ensure_dataset(\"{target}\", {});", literal(&wanted));
            let parent = target.rsplit_once('/').map_or("", |(parent, _)| parent);
            let parent_there = world.get("zfs").and_then(|zfs| zfs.get(parent)).is_some();
            let world: World = serde_json::from_value(world).expect("world");
            let report = check(&script, &[("w".to_string(), world)], &[CONNECTOR]).expect("compiles");
            let violations = report.violations();
            if parent_there {
                prop_assert!(violations.is_empty(), "{script}: {violations:#?}");
            } else {
                prop_assert!(
                    violations.len() == 1 && violations.iter().all(|v| v.contains("not_found")),
                    "{script}: {violations:#?}"
                );
            }
        }
    }
}
