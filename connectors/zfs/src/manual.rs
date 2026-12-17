use rhaitool_core::connector::{Case, Function};
use rhaitool_core::error::Code;

const POOL: &str = r#"{ "zfs": { "tank": {} } }"#;

pub const MANUAL: &[Function] = &[
    Function {
        name: "zfs::exists",
        usage: "zfs::exists(dataset) -> bool",
        promise: "`true` when the dataset is there, `false` only when zfs answers that it does \
                  not exist. Any other answer stops the script with an error: not being able to \
                  find out is never taken for absent.",
        cases: &[
            Case {
                title: "a dataset that is there",
                script: r#"print(zfs::exists("tank/a"));"#,
                world: r#"{ "zfs": { "tank": {}, "tank/a": {} } }"#,
                fails_with: None,
            },
            Case {
                title: "a dataset that is not",
                script: r#"print(zfs::exists("tank/a"));"#,
                world: POOL,
                fails_with: None,
            },
        ],
        page: include_str!("../manual/exists.md"),
    },
    Function {
        name: "zfs::get",
        usage: "zfs::get(dataset, property) -> text",
        promise: "The property as `zfs get -p` gives it: sizes in bytes, everything else as set \
                  or inherited.",
        cases: &[
            Case {
                title: "a size is given in bytes",
                script: r#"print(zfs::get("tank/a", "quota"));"#,
                world: r#"{ "zfs": { "tank": {}, "tank/a": { "quota": "1G" } } }"#,
                fails_with: None,
            },
            Case {
                title: "an inherited mountpoint",
                script: r#"print(zfs::get("tank/a", "mountpoint"));"#,
                world: r#"{ "zfs": { "tank": { "mountpoint": "/srv" }, "tank/a": {} } }"#,
                fails_with: None,
            },
        ],
        page: include_str!("../manual/get.md"),
    },
    Function {
        name: "zfs::ensure_dataset",
        usage: "zfs::ensure_dataset(dataset, #{ property: value, ... })",
        promise: "When it returns, the dataset exists with these properties. A missing dataset \
                  is created with them in one command, never with defaults first; an existing \
                  one has a property set only where it differs. The parent has to exist: \
                  nothing is created in passing, and a pool that is gone is `not_found`, not a \
                  dataset to create. When the create fails or times out, the dataset is read \
                  again and finished if it is there.",
        cases: &[
            Case {
                title: "a dataset that is not there",
                script: r#"zfs::ensure_dataset("tank/a", #{ mountpoint: "/srv/a", quota: "1G" });"#,
                world: POOL,
                fails_with: None,
            },
            Case {
                title: "a dataset that is there, with one property different",
                script: r#"zfs::ensure_dataset("tank/a", #{ mountpoint: "/srv/a", quota: "1G" });"#,
                world: r#"{ "zfs": { "tank": {}, "tank/a": { "mountpoint": "/srv/a", "quota": "2G" } } }"#,
                fails_with: None,
            },
            Case {
                title: "a parent that is not there",
                script: r#"zfs::ensure_dataset("tank/a/b", #{});"#,
                world: POOL,
                fails_with: Some(Code::NotFound),
            },
            Case {
                title: "a pool that is gone",
                script: r#"zfs::ensure_dataset("tank/a", #{});"#,
                world: "{}",
                fails_with: Some(Code::NotFound),
            },
        ],
        page: include_str!("../manual/ensure_dataset.md"),
    },
    Function {
        name: "zfs::ensure_property",
        usage: "zfs::ensure_property(dataset, property, value)",
        promise: "When it returns, the property has the value, compared as zfs gives it back \
                  (`200G` is `214748364800`). `zfs set` runs only on a difference; when it fails \
                  or times out, the property is read again and the value it has decides. A size \
                  zfs would round (`1.5G`, `1GB`) is refused before any call.",
        cases: &[
            Case {
                title: "a property that differs",
                script: r#"zfs::ensure_property("tank/a", "quota", "200G");"#,
                world: r#"{ "zfs": { "tank": {}, "tank/a": {} } }"#,
                fails_with: None,
            },
            Case {
                title: "a property that has the value, written another way",
                script: r#"zfs::ensure_property("tank/a", "quota", "200G");"#,
                world: r#"{ "zfs": { "tank": {}, "tank/a": { "quota": "214748364800" } } }"#,
                fails_with: None,
            },
            Case {
                title: "a size zfs would round",
                script: r#"zfs::ensure_property("tank/a", "quota", "1.5G");"#,
                world: r#"{ "zfs": { "tank": {}, "tank/a": {} } }"#,
                fails_with: Some(Code::InvalidArgument),
            },
        ],
        page: include_str!("../manual/ensure_property.md"),
    },
];
