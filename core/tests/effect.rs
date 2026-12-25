//! How a call is shown.

use rhaitool_core::effect::{Call, Kind, Op, Site};
use std::time::Duration;

fn shown(argv: &[&str]) -> String {
    Call {
        connector: "test",
        function: String::new(),
        invocation: 0,
        subject: String::new(),
        site: Site::default(),
        kind: Kind::Read,
        op: Op::Exec { argv: argv.iter().map(|arg| arg.to_string()).collect() },
        deadline: Duration::from_secs(1),
        parses_output: true,
    }
    .to_string()
}

#[test]
fn an_argument_that_could_be_misread_is_quoted() {
    assert_eq!(shown(&["zfs", "set", "quota=200G", "tank/a"]), "zfs set quota=200G tank/a");
    assert_eq!(
        shown(&["zfs", "set", "user:note=a b", "", "it\"s", "a\nb"]),
        r#"zfs set "user:note=a b" "" "it\"s" "a\nb""#
    );
}
