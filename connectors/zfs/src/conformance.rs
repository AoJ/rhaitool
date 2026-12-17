//! The commands that hold the model to zfs, run on a scratch pool that has no `conformance`
//! dataset yet. They leave `<pool>/conformance` behind.

use rhaitool_core::connector::Conformance;
use serde_json::json;

pub fn steps(pool: &str) -> Conformance {
    let a = format!("{pool}/conformance");
    let b = format!("{a}/child");
    let orphan = format!("{pool}/conformance-missing/child");
    let c = format!("{pool}/conformance-bogus");
    let elsewhere = "rhaitool-no-such-pool/x".to_string();
    fn get<'a>(prop: &'a str, ds: &'a str) -> Vec<&'a str> {
        vec!["get", "-Hp", "-o", "value", prop, ds]
    }
    fn list(ds: &str) -> Vec<&str> {
        vec!["list", "-H", "-o", "name", ds]
    }
    let steps: Vec<Vec<&str>> = vec![
        list(pool),
        list(&a),
        get("mountpoint", &a),
        get("mountpoint", pool),
        vec!["create", "-o", "mountpoint=none", &orphan],
        vec!["create", "-o", "mountpoint=none", "-o", "quota=1G", &a],
        vec!["create", "-o", "mountpoint=none", &a],
        list(&a),
        get("mountpoint", &a),
        get("quota", &a),
        get("refquota", &a),
        get("reservation", &a),
        get("refreservation", &a),
        get("canmount", &a),
        get("readonly", &a),
        get("managed:volume", &a),
        vec!["set", "quota=2G", &a],
        get("quota", &a),
        vec!["set", "quota=none", &a],
        get("quota", &a),
        vec!["set", "managed:volume=photos", &a],
        get("managed:volume", &a),
        vec!["create", &b],
        get("mountpoint", &b),
        vec!["set", "mountpoint=/mnt/rhaitool-conformance", &a],
        get("mountpoint", &a),
        get("mountpoint", &b),
        vec!["set", "mountpoint=/mnt/rhaitool-conformance", &a],
        vec!["set", "quota=bogus", &a],
        vec!["create", "-o", "quota=bogus", &c],
        list(&c),
        list("rhaitool-no-such-pool"),
        vec!["create", "-o", "mountpoint=none", &elsewhere],
        list(&elsewhere),
        get("quota", &elsewhere),
        vec!["set", "quota=1G", &elsewhere],
    ];
    Conformance {
        state: json!({ pool: {} }),
        steps: steps
            .into_iter()
            .map(|step| step.into_iter().map(str::to_string).collect())
            .collect(),
    }
}
