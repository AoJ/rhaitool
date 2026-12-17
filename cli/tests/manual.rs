//! Every function of every connector this binary is built with says what it promises and shows
//! it in examples that hold.

use rhaitool::CONNECTORS;
use rhaitool_core::manual;

#[test]
fn every_function_has_a_promise_and_examples_that_hold() {
    let problems = manual::problems(&CONNECTORS);
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn every_connector_has_functions() {
    let functions = manual::of(&CONNECTORS);
    for connector in CONNECTORS {
        let prefix = format!("{}::", connector.name);
        assert!(functions.iter().any(|f| f.name.starts_with(&prefix)), "{}", connector.name);
    }
}
