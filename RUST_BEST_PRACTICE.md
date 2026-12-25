# Rust in rhaitool

Adapted from the playbook of another project (lore). What applies here is kept and stated as a
rule of this repository; what does not is listed at the end with the reason. Each section says
whether the rule is **in force** (something fails when it is broken) or **open**.

The one gate is `nix flake check`. It builds both crates, runs their tests, checks formatting and
clippy, builds the example through `lib.buildScript` and runs the VM test against a real zfs.

## 1. Structure and enforced boundaries — in force

The crate split is the architecture:

| crate | may | may not |
|---|---|---|
| `core` | engine, effect boundary, what a connector is, in-memory world, checks, condition mutants, model verification, witness, manual pages | know any tool; fork, open a file, read the clock or the environment, sleep |
| `connectors/<name>` (`rhaitool-<name>`) | one tool: its script functions, its model, its verify steps, its tests | use another connector; fork, open a file, read the clock or the environment, sleep |
| `cli` | the real backend, the command line, the list of connectors it is built with | hold logic a check should cover |

A connector is a crate, not a module, because the compiler then holds the boundary: it sees only
the core's public API, never another connector's insides, and it declares its own dependencies.
`cargo test -p rhaitool-zfs` tests one connector, and at a hundred of them they build in parallel
and only the changed one rebuilds. The cost is a ten-line `Cargo.toml` and one line in
`cli/src/lib.rs`.

The root `clippy.toml` lists `std::process::Command`, `std::fs`, `SystemTime::now`,
`Instant::now`, `std::env::var` and `thread::sleep` as disallowed. Clippy takes the nearest
`clippy.toml` above a crate, so every crate, a new connector included, is pure by default; only
`cli` has its own, empty one. `unsafe_code = "forbid"` holds for the whole workspace.

Version, edition and licence are set once in `[workspace.package]`; dependencies, the crates of
this workspace among them, once in `[workspace.dependencies]`.

## 2. Toolchain — in force

The flake is the toolchain: `flake.lock` pins nixpkgs, and nixpkgs pins rustc, cargo, clippy and
rustfmt. There is no `rust-toolchain.toml` and no Makefile; `nix develop` is the shell and
`nix flake check` is the gate, so local and build-machine results come from the same compiler.

## 3. Formatting — in force

`rustfmt.toml`: edition 2024, `max_width = 100`, `use_small_heuristics = "Max"`. `Max` instead of
the playbook's `Default`: a call that fits in 100 columns stays on one line.

## 4. Lints — in force

Policy lives in `[workspace.lints]` in the root `Cargo.toml`, and each crate inherits it. Denied:
`unwrap_used`, `expect_used`, `panic`, `indexing_slicing`, `dbg_macro`, `todo`, `print_stdout`,
`print_stderr`. Clippy runs with `-D warnings` over all targets.

- A test file opts out of `unwrap_used` (and `panic`/`expect_used` where it needs them) with one
  `#![allow(...)]` at its top.
- Any other `#[allow]` carries its reason on the same line.
- `print_*` is allowed in `main.rs` only. The real backend reports through a callback.

Open: `clippy::pedantic` has not been tried on this code.

## 5. Dependencies — partly open

In force: few dependencies, each one named in the commit that adds it with what it is for
(`rhai`, `serde`, `serde_json`, `rustix` for killing a process group without `unsafe`).

Open: `cargo-deny` (licence allow-list, sources, advisories) is not wired into the flake. The
advisory database needs the network, which a Nix build does not have, so it needs a decision on
where it runs.

## 6. Tests — in force unless marked

| layer | where | what it is for |
|---|---|---|
| unit | `#[cfg(test)]` beside the code | pure helpers, with a pair at every edge (`15E` fits, `16E` does not) |
| property | `proptest!` beside the code or in a connector's tests | parsers on any input, a model's invariants under random command sequences, an `ensure_*` in random worlds under every fault |
| check | `core/tests/check.rs` | each property of `check`, shown failing on a connector that breaks it |
| engine | `core/tests/runtime.rs` | everything the engine refuses, one test per refusal, with a connector that has no effects |
| connector | `connectors/<name>/tests/<name>.rs` | what it refuses and reports, its script under the generated runs, and a broken variant of it that a property catches |
| examples | `cli/tests/examples.rs` | every example under the generated runs, against the connectors the binary is built with |
| manual | `cli/tests/manual.rs` | every function of every connector: a promise, examples, and each example holding |
| real backend | `cli/tests/real.rs` | real processes: deadline, process group, held-open output, locale |
| model against the tool | `connectors/<name>/tests/vm.nix` | the model's answers against the real tool's, and the connector's script run for real |

Rules:

- **A fix does not automatically require a new test.** A test is added when it protects a
  contract (a property of `check`, what a connector refuses, a model against its tool), a reusable
  property or a regression worth preventing. A typo, an isolated slip or a mistake an existing
  check covers can simply be fixed. The question is what future change the test would catch and
  what it costs to keep.
- **A check that cannot fail is not a check.** Every property `check` holds a script to has a test
  with a script or a connector that breaks it.
- **A connector is not done until its model is verified.** `rhaitool verify` compares the model
  with the real tool in a VM, reply for reply, including the error replies its logic depends on.
- **Nothing generated is committed.** A witness or a page made from code is made again at build
  time (`nix build .#manual`, `lib.buildScript`) and shown in the CI run's summary, so it cannot
  disagree with the code it describes.

Whether a check is added at all is decided by the README, under *Extending rhaitool*. Of the
checks that pass it, one is generated where review does not do the job: for a mistake that recurs
in code written often (scripts), or one a reader practically cannot see (combinations of faults
on a recovery path). A question that is asked once per tool is the review's.

Open, in the order they look worth it:

- Random command sequences against the real tool in the VM, as the property tests already run
  them against the model, from a deterministic generator with reproducible seeds. Planned; the
  generator is not chosen.
- More than two faults: three in a row, a fault that persists, faults across function calls.
  Two are generated, the second only on calls the same function call makes after the first.
- Answers that are valid and wrong: a stale value, a success with no effect, a change that lands
  later. Not planned. Whether a tool gives them is knowledge of that tool, settled once in the
  review of its connector, which the witness supports: the commands, each function's promise,
  what its success rests on, and what it changed. Taken up again with the first connector to an
  asynchronous tool (systemd, udev, an API), or when a review is shown to have missed a mistake
  of this kind.
- `proptest` for `name_and_arity` in the core.
- `cargo-mutants` on `rhaitool-core`. It measures whether the tests above assert anything.
- Example files for a function that needs more than three examples: `examples/<function>/*.rhai`
  in the connector, found by name. Not built; no function needs it yet.

## 7. Design rules

In force:

- **Say no more than is done.** A doc comment, a README line, a witness or a message claims only
  what code or a check holds, and where a guarantee is partial it says how far. A promise stronger
  than what holds it is a defect, like a wrong result: it is how a reviewed script ends up with a
  header its code does not keep.
- **No panics in library code.** A failure is a value. The lints in §4 hold this.
- **Strict input.** `#[serde(deny_unknown_fields)]` on `World`: a typo in a world file is an error.
- **Determinism.** A run depends on the script and the world and nothing else. `check` reports
  "the run is not deterministic" when a replay takes a different path.
- **One place per fact.** A tool's exit codes and messages are known in its connector and nowhere
  else; its model sits in the same file.
- **One error shape.** Every failure, from a connector to the command line, is an
  `error::Error`: a `Code` from a small fixed set and a message. The code is for whatever sorts
  and counts failures (the checks, the witness, a log); the message is for whoever reads them. A
  script cannot branch on either, since `try` is disabled. A new code is added only when a
  reader would act differently on it.
- **Comments say why, or are not written.** A doc comment states what a caller cannot see from the
  signature. Nothing narrates the code or its history.

Open:

- **Newtypes for units.** Deadlines are `Duration`. Sizes are bare `u64` bytes.
- **`#[non_exhaustive]`** on `Fault`, `Failure`, `Op`: wanted once anything outside this
  repository matches on them.

## 8. Connectors — in force

These are the rules a connector is reviewed against. `connectors/zfs` is the reference.

A connector is a directory, and everything about it is in it:

```text
connectors/<name>/
  Cargo.toml          rhaitool-<name>; added to [workspace.dependencies] and cli
  src/lib.rs          pub const CONNECTOR, the #[export_module] of script functions,
                      argument validation; #![deny(missing_docs)]
  src/model.rs        the in-memory tool; its state is the world's "<program>" key
  src/verify.rs       the commands that hold the model to the real tool
  tests/<name>.rs     the Rust tests
  tests/<script>.rhai the script the VM test runs, also checked by the Rust tests
  tests/vm.nix        the NixOS test against the real tool; the flake finds it by this name
```

A connector that runs no program (`clock`, `json`) has no model, no verify steps and no VM test:
its effects are ones the core's own backends answer.

A script function's doc comment is its manual page. It says first what the function promises,
then shows it in at most three examples, each a ```` ```rhai ```` block under a one-line title;
the example's leading comments give its world (`// world: {…}`) and, for one that fails, its
code (`// fails: not_found`). Every outcome the promise names has an example. Three things hold
this:

- `#![deny(missing_docs)]` in the connector: a function without a doc comment does not compile;
- `cli/tests/manual.rs`: a function without a promise or an example, or with an example that does
  not end as it says, fails `nix flake check`;
- `check`: a script that calls a function without a promise has a violation, so it does not
  build with `lib.buildScript`.

Whether the promise and the titles say what the examples show is for review.

1. **"Could not find out" is never "is not there".** Only the one reply that means absence is
   absence. Every other reply is an error. Where the tool gives the same reply for two situations
   (zfs: a missing dataset and a pool that is not imported), the connector asks a second question
   before it acts.
2. **Every call declares itself**: read or mutate, its subject, a deadline, and whether its output
   is parsed. The subject names what the call reads or changes (`tank/a`, `tank/a quota`), so that
   a read of the same thing has the same subject. The checks and the witness are built from these
   declarations; the core compares subjects and does not know what they mean.
3. **Arguments are validated before the first call.** A name or a value that the tool could read
   as an option, or that it would round or reinterpret, is refused.
4. **`ensure_*` reads, compares, and mutates only on a difference.** The comparison is on the
   tool's canonical form (`zfs get -p`: bytes), not on the text the script gave. What is ensured
   is the object's own state, not what it gets from elsewhere: a value only inherited from a
   parent is set, so that the same script ends in the same state whether the object was there
   before or not, and the parent no longer decides it. The promise says so, and says what else
   the change reaches (datasets below that inherit it).
5. **Nothing is made in passing.** No `-p`, no implicit parent, no default that nobody chose. A
   thing that is created is created with the properties it is meant to have.
6. **The model answers only what it knows.** For any other command it answers nothing, and a
   check that meets that is a failed check: in the run without faults, the second run, the
   faulted ones and the run after them, even when the connector reports another error over it. A
   changed condition told apart only by such a call counts as not told apart. A model gap is never taken for a tool's failure.
7. **A function that answers something is `must_use`**, which the runtime derives from its return
   type: calling it for nothing does not compile.
8. **A failure is reported as what it was.** `check` compares the code a script failed with
   against the fault that was injected; a timeout reported as `refused` is a violation. Where the
   tool has no exit code for a case (zfs and "permission denied"), the connector classifies by the
   message, and `rhaitool verify` pins the message.
9. **The tool runs in the C locale**, and a reply's text is matched only where its exit code does
   not tell the cases apart. `rhaitool verify` pins that text.
10. **A change that did not succeed is read back.** A failed or timed-out mutating call may have
    taken effect in whole or in part. The connector reads what it left and finishes the work or
    fails with the call's own code. Only a read of the failed call's subject, in the same function
    call, counts as reading back; a read the script makes later does not. Reporting the failure
    needs no read back. An interrupted call is not followed by any other.
11. **Success says what it rests on.** A function that changes something says in its doc comment
    `Success is acknowledged` (the tool said the change was made, and that is taken at its word)
    or `Success is observed` (the change is read back in the same call, which `check` holds it
    to). Which one is the connector's decision for its tool: zfs answers a change only after
    making it; an asynchronous API does not. `check` refuses a script calling a function that
    changes something and says neither.
12. **The API goes only as far as the model.** A property, an option or a kind of object that the
    model does not answer for is refused before any call. zfs handles only the properties its
    model answers for, and a volume is not taken for the filesystem asked about. What the
    connector handles grows with its model and its verify steps, not ahead of them.
13. **A connector never takes a script's decision.** Whether something may be destroyed, taken
    over or overwritten, and which thing, is an argument the script names. Never a default,
    never a `-f` inside the connector. The connector answers what the tool's answers mean; the
    script answers what to do about it. The README's table of who answers what is the reference.

## 9. Left out of the playbook

| section | why not here |
|---|---|
| persistent state, migrations | rhaitool keeps no store |
| hot-path anchors, benchmarking | nothing here is throughput-critical; a check of 899 runs takes under a second |
| WASM, browser end-to-end, feature flags per target | one binary, one target family |
| GitHub Actions, scheduled dependency PRs | the gate is `nix flake check`; where it runs is not decided |
| `kani` | the pure functions here are string parsers, the case the playbook itself reports as stalling |
| architecture linter (`sentrux`) | the crate split and `clippy.toml` carry the one boundary there is |

## Checklist for a change

```text
[ ] nix flake check passes
[ ] a new check, validation, case or model detail states, in the commit message, the six points
    of the README's *Proposals and review findings*
[ ] a new refusal of the engine has a test in core/tests/runtime.rs
[ ] a new property of check has a test that breaks it
[ ] a new or changed connector function: validated arguments, declared calls and subjects, a
    code for every failure, read-back after a failed change, what its success rests on, nothing
    handled that the model does not answer, no decision of the script's taken for it, the model
    changed with it, verify steps added, VM
    test green, its doc comment: promise and an example for each outcome
[ ] a new connector: the directory as in section 8, listed in cli/src/lib.rs
[ ] the pages and witnesses in the CI summary read as intended
[ ] no new #[allow] without a reason; no new dependency without one in the commit message
[ ] README and this file still describe what the code does
```
