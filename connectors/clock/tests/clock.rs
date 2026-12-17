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
    assert!(report.violations().is_empty(), "{:#?}", report.violations());
    report.uncovered.iter().map(|(site, _)| site.line).collect()
}

#[test]
fn a_branch_on_the_clock_needs_a_world_at_that_time() {
    assert!(uncovered(&[at(12)]).contains(&4), "the night branch");
    assert_eq!(uncovered(&[at(12), at(23), at(3)]), Vec::<usize>::new());

    let late = uncovered(&[at(23)]);
    assert!(late.contains(&3), "the right-hand side of ||, never evaluated at 23:00: {late:?}");
    assert!(late.contains(&6), "the day branch: {late:?}");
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
