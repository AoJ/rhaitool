//! `clock::`: a branch on the time is checked only by worlds set to that time.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use rhaitool_core::check::check;
use rhaitool_core::mem::World;

const NIGHT: &str = r#"
let hour = clock::hour_utc();
if hour >= 22 || hour < 6 {
    print("night");
} else {
    print("day");
}
"#;

fn at(hour: u64) -> (String, World) {
    let world = World { clock: 1_800_000_000 / 86_400 * 86_400 + hour * 3600, ..World::default() };
    (format!("{hour}:00"), world)
}

fn uncovered(worlds: &[(String, World)]) -> Vec<usize> {
    let report = check(NIGHT, worlds, &[rhaitool_clock::CONNECTOR]).unwrap();
    report.uncovered.iter().map(|(site, _)| site.line).collect()
}

fn surviving(worlds: &[(String, World)]) -> Vec<String> {
    let report = check(NIGHT, worlds, &[rhaitool_clock::CONNECTOR]).unwrap();
    let survivors = report.mutants.iter().filter(|mutant| mutant.killed_by.is_none());
    survivors.map(|mutant| format!("{} {}", mutant.from, mutant.to)).collect()
}

#[test]
fn a_branch_on_the_clock_needs_a_world_at_that_time() {
    assert!(uncovered(&[at(12)]).contains(&4), "the night branch");

    let late = uncovered(&[at(23)]);
    assert!(late.contains(&3), "the right-hand side of ||, never evaluated at 23:00: {late:?}");
    assert!(late.contains(&6), "the day branch: {late:?}");
}

#[test]
fn a_boundary_needs_a_world_on_it() {
    let around = [at(12), at(23), at(3)];
    assert_eq!(uncovered(&around), Vec::<usize>::new(), "every node runs");
    assert_eq!(surviving(&around), [">= >", "< <="], "yet no world is on a boundary");

    let on = [at(12), at(22), at(6)];
    assert_eq!(surviving(&on), Vec::<String>::new());
    let report = check(NIGHT, &on, &[rhaitool_clock::CONNECTOR]).unwrap();
    assert!(report.passed(), "{:#?} {:#?}", report.violations(), report.uncovered);
}

#[test]
fn the_hour_is_the_backends() {
    let script = "let h = clock::hour_utc(); if h != 3 { throw \"hour \" + h; }";
    let violations =
        |hour| check(script, &[at(hour)], &[rhaitool_clock::CONNECTOR]).unwrap().violations();
    assert_eq!(violations(3), Vec::<String>::new());
    let late = violations(4);
    assert!(late.iter().any(|v| v.contains("hour 4")), "{late:#?}");
}

#[test]
fn the_manual_holds_and_is_the_committed_one() {
    let problems = rhaitool_core::manual::problems(&rhaitool_clock::CONNECTOR);
    assert!(problems.is_empty(), "{}", problems.join("\n\n"));
}
