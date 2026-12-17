use rhaitool_core::connector::{Case, Function};
use rhaitool_core::error::Code;

const SCRIPT: &str = r#"let config = json::read("/etc/x.json"); print(config.name);"#;

pub const MANUAL: &[Function] = &[Function {
    name: "json::read",
    usage: "json::read(path) -> map",
    promise: "The JSON object in the file, as a map. A file that is not there is `not_found`; \
              one that is not UTF-8 or not a JSON object is `invalid_answer`.",
    cases: &[
        Case {
            title: "a file with a JSON object",
            script: SCRIPT,
            world: r#"{ "files": { "/etc/x.json": { "name": "x" } } }"#,
            fails_with: None,
        },
        Case {
            title: "a file that is not there",
            script: SCRIPT,
            world: "{}",
            fails_with: Some(Code::NotFound),
        },
        Case {
            title: "a file that is not JSON",
            script: SCRIPT,
            world: r#"{ "files": { "/etc/x.json": "name = x" } }"#,
            fails_with: Some(Code::InvalidAnswer),
        },
    ],
    page: include_str!("../manual/read.md"),
}];
