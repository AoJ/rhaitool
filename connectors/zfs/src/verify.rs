//! The commands that hold the model to zfs, run on a scratch pool that has no `verify`
//! dataset yet. They leave `<pool>/verify` behind.

use rhaitool_core::connector::Verification;
use serde_json::json;

pub fn steps(pool: &str) -> Verification {
    let a = format!("{pool}/verify");
    let b = format!("{a}/child");
    let root = format!("{a}/root");
    let below_root = format!("{root}/b");
    let orphan = format!("{pool}/verify-missing/child");
    let c = format!("{pool}/verify-bogus");
    let elsewhere = "rhaitool-no-such-pool/x".to_string();
    fn get<'a>(prop: &'a str, ds: &'a str) -> Vec<&'a str> {
        vec!["get", "-Hp", "-o", "value,source", prop, ds]
    }
    fn list(ds: &str) -> Vec<&str> {
        vec!["list", "-H", "-o", "name,type", ds]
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
        get("managed:volume", &b),
        get("recordsize", &b),
        get("readonly", &b),
        vec!["set", "readonly=on", &a],
        get("readonly", &b),
        vec!["set", "readonly=on", &b],
        get("readonly", &b),
        vec!["set", "readonly=off", &a],
        vec!["set", "readonly=off", &b],
        get("quota", &b),
        vec!["set", "quota=none", &b],
        get("quota", &b),
        vec!["set", "mountpoint=/mnt/rhaitool-verify", &a],
        get("mountpoint", &a),
        get("mountpoint", &b),
        vec!["set", "mountpoint=/mnt/rhaitool-verify", &a],
        vec!["create", "-o", "canmount=noauto", "-o", "mountpoint=/", &root],
        vec!["create", "-o", "canmount=noauto", &below_root],
        get("mountpoint", &below_root),
        vec!["set", "quota=bogus", &a],
        vec!["create", "-o", "quota=bogus", &c],
        list(&c),
        list("rhaitool-no-such-pool"),
        vec!["create", "-o", "mountpoint=none", &elsewhere],
        list(&elsewhere),
        get("quota", &elsewhere),
        vec!["set", "quota=1G", &elsewhere],
    ];
    Verification {
        state: json!({ pool: {} }),
        steps: steps
            .into_iter()
            .map(|step| step.into_iter().map(str::to_string).collect())
            .collect(),
    }
}
