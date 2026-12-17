use rhaitool_core::connector::{Case, Function};

pub const MANUAL: &[Function] = &[
    Function {
        name: "clock::unix",
        usage: "clock::unix() -> int",
        promise: "The backend's time in seconds since the Unix epoch. In a check it is the \
                  world's `clock`, so a script that branches on it is checked with worlds at \
                  the times that matter.",
        cases: &[Case {
            title: "the world's clock",
            script: "print(clock::unix());",
            world: r#"{ "clock": 1800000000 }"#,
            fails_with: None,
        }],
        page: include_str!("../manual/unix.md"),
    },
    Function {
        name: "clock::hour_utc",
        usage: "clock::hour_utc() -> int",
        promise: "The hour of the backend's time in UTC, 0 to 23.",
        cases: &[Case {
            title: "the world's clock at 08:00 UTC",
            script: "print(clock::hour_utc());",
            world: r#"{ "clock": 1800000000 }"#,
            fails_with: None,
        }],
        page: include_str!("../manual/hour_utc.md"),
    },
];
