//! What `changes` shows of two worlds.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rhaitool_core::changes::between;
use rhaitool_core::mem::World;
use serde_json::Value;

fn world(json: &str) -> World {
    serde_json::from_str(json).unwrap()
}

#[test]
fn a_new_entry_is_one_change_and_a_changed_value_another() {
    let before = world(r#"{ "zfs": { "tank": {}, "tank/a": { "quota": "1" } } }"#);
    let after =
        world(r#"{ "clock": 9, "zfs": { "tank": {}, "tank/a": { "quota": "2" }, "tank/b": {} } }"#);
    let changes = between(&before, &after);
    let shown: Vec<(String, Option<String>, Option<String>)> = changes
        .iter()
        .map(|c| {
            let text = |v: &Option<Value>| v.as_ref().map(Value::to_string);
            (c.path.join(" "), text(&c.before), text(&c.after))
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("zfs tank/a quota".to_string(), Some("\"1\"".into()), Some("\"2\"".into())),
            ("zfs tank/b".to_string(), None, Some("{}".into())),
        ]
    );
}

#[test]
fn a_null_is_not_an_absent_value() {
    let before = world(r#"{ "service": { "enabled": null } }"#);
    let after = world(r#"{ "service": {} }"#);
    let changes = between(&before, &after);
    let change = changes.first().expect("a change");
    assert_eq!(change.path, ["service", "enabled"]);
    assert_eq!(change.before, Some(Value::Null));
    assert_eq!(change.after, None);
}

#[test]
fn the_same_world_has_no_change() {
    let one = world(r#"{ "files": { "/a": "x" }, "zfs": { "tank": {} } }"#);
    assert!(between(&one, &one.clone()).is_empty());
}
