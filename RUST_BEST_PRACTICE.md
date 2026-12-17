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
| `crates/rhaitool-core` | engine, effect boundary, what a connector is, in-memory world, checks, conformance comparison, report | know any tool; fork, open a file, read the clock or the environment, sleep |
| `connectors/<name>` (`rhaitool-<name>`) | one tool: its script functions, its model, its conformance steps, its tests | use another connector; fork, open a file, read the clock or the environment, sleep |
| `crates/rhaitool` | the real backend, the command line, the list of connectors it is built with | hold logic a check should cover |

A connector is a crate, not a module, because the compiler then holds the boundary: it sees only
the core's public API, never another connector's insides, and it declares its own dependencies.
`cargo test -p rhaitool-zfs` tests one connector, and at a hundred of them they build in parallel
and only the changed one rebuilds. The cost is a ten-line `Cargo.toml` and one line in
`crates/rhaitool/src/lib.rs`.

The root `clippy.toml` lists `std::process::Command`, `std::fs`, `SystemTime::now`,
`Instant::now`, `std::env::var` and `thread::sleep` as disallowed. Clippy takes the nearest
`clippy.toml` above a crate, so every crate, a new connector included, is pure by default; only
`crates/rhaitool` has its own, empty one. `unsafe_code = "forbid"` holds for the whole workspace.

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
| engine | `crates/rhaitool-core/tests/runtime.rs` | everything the engine refuses, one test per refusal, with a connector that has no effects |
| connector | `connectors/<name>/tests/<name>.rs` | what it refuses and reports, its script under the generated runs, and a broken variant of it that a property catches |
| examples | `crates/rhaitool/tests/examples.rs` | every example under the generated runs, against the connectors the binary is built with |
| witness | `examples/*.witness.md` | the report of each example, compared byte for byte |
| real backend | `crates/rhaitool/tests/real.rs` | real processes: deadline, process group, held-open output, locale |
| conformance | `connectors/<name>/tests/vm.nix` | the model's answers against the real tool's, and the connector's script run for real |

Rules:

- **A check that cannot fail is not a check.** Every property `check` holds a script to has a test
  with a script or a connector that breaks it.
- **A connector is not done without conformance.** Its model is compared with the real tool in a
  VM, reply for reply, including the error replies its logic depends on.
- **The witness is regenerated, never edited.** `rhaitool check … > examples/volumes.witness.md`,
  and the diff is reviewed.

Open, in the order they look worth it:

- `proptest` for the three parsers: `single_line` and `bytes` in zfs, `name_and_arity` in the core.
- `cargo-mutants` on `rhaitool-core`. It measures whether the tests above assert anything.
- The witness test prints the whole report on a mismatch; `insta` would show a diff. Not worth a
  dependency yet.

## 7. Design rules

In force:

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
  Cargo.toml          rhaitool-<name>; added to [workspace.dependencies] and crates/rhaitool
  src/lib.rs          pub const CONNECTOR, the script functions, argument validation
  src/model.rs        the in-memory tool; its state is the world's "<program>" key
  src/conformance.rs  the commands that hold the model to the real tool
  tests/<name>.rs     the Rust tests
  tests/<script>.rhai the script the VM test runs, also checked by the Rust tests
  tests/vm.nix        the NixOS test against the real tool; the flake finds it by this name
```

A connector that runs no program (`clock`, `json`) has no model, no conformance and no VM test:
its effects are ones the core's own backends answer.

1. **"Could not find out" is never "is not there".** Only the one reply that means absence is
   absence. Every other reply is an error. Where the tool gives the same reply for two situations
   (zfs: a missing dataset and a pool that is not imported), the connector asks a second question
   before it acts.
2. **Every call declares itself**: read or mutate, a deadline, and whether its output is parsed.
   The checks and the witness are built from these declarations.
3. **Arguments are validated before the first call.** A name or a value that the tool could read
   as an option, or that it would round or reinterpret, is refused.
4. **`ensure_*` reads, compares, and mutates only on a difference.** The comparison is on the
   tool's canonical form (`zfs get -p`: bytes), not on the text the script gave.
5. **Nothing is made in passing.** No `-p`, no implicit parent, no default that nobody chose. A
   thing that is created is created with the properties it is meant to have.
6. **The model answers only what it knows.** For any other command it answers nothing, and a
   check that meets that is a failed check.
7. **A function whose only purpose is its answer is registered `must_use`.**
8. **A failure is reported as what it was.** `check` compares the code a script failed with
   against the fault that was injected; a timeout reported as `refused` is a violation. Where the
   tool has no exit code for a case (zfs and "permission denied"), the connector classifies by the
   message, and conformance pins the message.
9. **The tool runs in the C locale**, and a reply's text is matched only where its exit code does
   not tell the cases apart. Conformance pins that text.

## 9. Left out of the playbook

| section | why not here |
|---|---|
| persistent state, migrations | rhaitool keeps no store |
| hot-path anchors, benchmarking | nothing here is throughput-critical; a check of 256 runs takes seconds |
| WASM, browser end-to-end, feature flags per target | one binary, one target family |
| GitHub Actions, scheduled dependency PRs | the gate is `nix flake check`; where it runs is not decided |
| `kani` | the pure functions here are string parsers, the case the playbook itself reports as stalling |
| architecture linter (`sentrux`) | the crate split and `clippy.toml` carry the one boundary there is |

## Checklist for a change

```text
[ ] nix flake check passes
[ ] a new refusal of the engine has a test in crates/rhaitool-core/tests/runtime.rs
[ ] a new property of check has a test that breaks it
[ ] a new or changed connector function: validated arguments, declared calls, a code for every
    failure, the model changed with it, steps added to conformance, VM test green
[ ] a new connector: the directory as in section 8, listed in crates/rhaitool/src/lib.rs
[ ] the witness was regenerated and its diff read
[ ] no new #[allow] without a reason; no new dependency without one in the commit message
[ ] README and this file still describe what the code does
```
