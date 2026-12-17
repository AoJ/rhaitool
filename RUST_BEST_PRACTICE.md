# Rust in rhaitool

Adapted from the playbook of another project (lore). What applies here is kept and stated as a
rule of this repository; what does not is listed at the end with the reason. Each section says
whether the rule is **in force** (something fails when it is broken) or **open**.

The one gate is `nix flake check`. It builds both crates, runs their tests, checks formatting and
clippy, builds the example through `lib.buildScript` and runs the VM test against a real zfs.

## 1. Structure and enforced boundaries — in force

Two crates, and the split is the architecture:

| crate | may | may not |
|---|---|---|
| `rhaitool-core` | engine, effect boundary, connectors and their models, in-memory world, checks, report | fork, open a file, read the clock or the environment, sleep |
| `rhaitool` | the real backend, the command line, conformance against real tools | hold logic a check should cover |

`crates/rhaitool-core/clippy.toml` lists `std::process::Command`, `std::fs`, `SystemTime::now`,
`Instant::now`, `std::env::var` and `thread::sleep` as disallowed, so reaching outside from the
core fails the lint. `unsafe_code = "forbid"` holds for the whole workspace.

Version, edition and licence are set once in `[workspace.package]`; dependencies shared by both
crates once in `[workspace.dependencies]`.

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
| unit | `#[cfg(test)]` in the core | pure helpers, with a pair at every edge (`15E` fits, `16E` does not) |
| engine | `crates/rhaitool-core/tests/runtime.rs` | everything the engine refuses, one test per refusal |
| checks | `crates/rhaitool-core/tests/check.rs` | the generated runs on the example, and one test per property that shows the property *failing* |
| witness | `examples/volumes.witness.md` | the report of the example, compared byte for byte |
| real backend | `crates/rhaitool/tests/real.rs` | real processes: deadline, process group, held-open output, locale |
| conformance | `nix/zfs-vm.nix` | the model's answers against the real tool's, and the example run for real |

Rules:

- **A check that cannot fail is not a check.** Every property `check` holds a script to has a test
  with a script or a connector that breaks it.
- **A connector is not done without conformance.** Its model is compared with the real tool in a
  VM, reply for reply, including the error replies its logic depends on.
- **The witness is regenerated, never edited.** `rhaitool check … > examples/volumes.witness.md`,
  and the diff is reviewed.

Open, in the order they look worth it:

- `proptest` for the three parsers: `single_line`, `bytes`, `name_and_arity`.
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

These are the rules a connector is reviewed against. `connector/zfs.rs` is the reference.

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
[ ] a new refusal of the engine has a test in tests/runtime.rs
[ ] a new property of check has a test that breaks it
[ ] a new or changed connector function: validated arguments, declared calls, a code for every
    failure, model beside it,
    steps added to conformance, VM test green
[ ] the witness was regenerated and its diff read
[ ] no new #[allow] without a reason; no new dependency without one in the commit message
[ ] README and this file still describe what the code does
```
