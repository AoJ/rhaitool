# rhaitool

Rhai scripts that change a system, and the evidence that they do it safely. An experiment: the
`dev` branch is where it happens, and nothing here is stable.

## Principles

- **Closed effect boundary.** A script has no I/O of its own. It reaches the system only through
  connector functions, and a connector only through a backend.
- **Fault injection.** Every call a script makes is replayed with every failure it can meet.
- **Idempotence.** A second run makes no change.
- **Convergence.** The run after a failure ends in the same state as a run that never failed.
- **Fail closed.** Nothing is changed after a read fails, and a failure is reported as what it
  was: a timeout is a timeout.
- **Read back after a failed change.** A change that failed or timed out may have happened anyway.
  The connector reads again before it reports, and success after a failure counts only then.
- **Every condition tested.** Each condition in a script is changed in turn, and some test world
  has to notice.
- **Verified models.** The in-memory model of each tool is compared with the real tool, answer for
  answer.
- **Restricted language.** What would hide a failure or a call from these checks does not compile.
- **A witness for everything.** Each script and each connector function comes with a report of
  what was tested and how it ended.

## A script

```rust
let config = json::read("/etc/storage.json");

zfs::ensure_dataset(config.parent, #{ mountpoint: "none" });

for volume in config.volumes {
    let dataset = config.parent + "/" + volume.name;

    zfs::ensure_dataset(dataset, #{ mountpoint: volume.mountpoint });
    if volume.quota != () {
        zfs::ensure_property(dataset, "quota", volume.quota);
    }
}
```

What each function it calls promises is the function's doc comment, in
[`connectors/zfs/src/lib.rs`](connectors/zfs/src/lib.rs) and
[`connectors/json/src/lib.rs`](connectors/json/src/lib.rs), with examples that run as tests.
`nix build .#manual` makes the pages and this script's witness; every CI run shows them in its
summary. None of it is committed, so none of it can be out of date.

## Use

```
rhaitool run [-v] <script>                       run it against the system
rhaitool check <script> --world <world.json>...  the generated tests; the witness on stdout
rhaitool man <function>                          a function's page: its promise and witness
rhaitool man --for <script>                      the pages of every function a script calls
rhaitool man --all                               every page
rhaitool verify <connector> <target>             a model against the real tool, e.g. zfs on a pool
```

`lib.buildScript` turns a script into a program. Its build fails when `check` does, and the
witness and the pages of the functions it calls are installed beside it. `nix develop` is the
shell, `nix flake check` the gate.

## What `check` runs

A world is a starting state: the clock, files, and each program's state under its name
(`"zfs": { "tank": {} }`). For each world:

1. a run without faults, which has to succeed, and a second run, which has to change nothing;
2. for each call of that run and each fault that applies to it, a run with the fault and a run
   after it;
3. for each condition of the script, changed, a run without faults.

The faults: the call does not run, and the answer is permission denied, empty output, garbled
output, a timeout, an unexpected exit status, a failure, or an interruption. Or a change runs and
then fails or times out, or runs in part and fails, where the tool's model knows how.

A run with a fault has to end in an error with the code the fault calls for, or in success after
reading back, in the state wanted. It makes no change after a failed read and no call after an
interruption. The run after it has to end where the run without faults ended. A changed condition
has to call, print, fail or leave something differently in some world. Every part of the script
has to run in some world.

## Errors

Every failure has one shape: a code and a message, with the script position where it surfaced.

```
zfs_volumes.rhai:3:6: not_found: zfs create tank/volume: its parent tank does not exist
```

| code | when |
|---|---|
| `compile` | the script does not pass the compile-time checks |
| `script` | the script itself failed: a `throw`, a missing property, a type, the operation limit |
| `invalid_argument` | a connector refused an argument before making any call |
| `not_found` | something the operation needs is not there |
| `denied` | the system or the tool said the caller may not |
| `timeout` | the call did not end within its deadline |
| `interrupted` | the call was ended by a signal |
| `invalid_answer` | the call ended and its answer is not one the connector can read |
| `refused` | the tool ran and said no |
| `failed` | the call could not be made or completed for another reason |

A script cannot catch an error or branch on its code. The codes are for the checks, the witness
and whatever reads the log.

## What the engine refuses

At compile time: an undefined variable, shadowing, `try`/`catch`, `eval`, `import`, `loop`, `while`,
`do`, `Fn`, `call`, `curry`, a call to a function that does not exist with that number of
arguments (also in a branch never taken), a discarded answer of a reading function, string
interpolation, and `sleep`, `timestamp` and `exit`, which are not there.

At run time: a map property that does not exist, `()` joined into text with `+`, more than a
million operations, and every failure a connector reports.

## Layout

| path | what it is |
|---|---|
| `core/` | the engine, the effect boundary, the in-memory backend, `check`, the witness, manual pages |
| `cli/` | the `rhaitool` binary: the real backend and the list of connectors it is built with |
| `connectors/<name>/` | one crate per tool: its documented functions, model, verify steps, Rust and VM tests |
| `examples/` | scripts that use several connectors, and their worlds |

## Where it stands

Measured, Rhai 1.27.0, OpenZFS as in nixpkgs of `flake.lock`:

- **The model against a real zfs: 36 of 36 steps the same**, exit code, stdout and stderr, error
  replies included.
- **The example against a real zfs**: the first run creates, the second makes no mutating call,
  a mounted volume in use is left alone, a user who may not change the pool gets an error and
  nothing is created.
- **The VM found what the model could not.** zfs answers `dataset does not exist` both for a
  missing dataset and for a pool that is not imported. `ensure_dataset` now requires the parent to
  exist before it creates, and with the pool exported it stops at a read.
- **The generated runs found two mistakes in this repository's own code** on their first use: the
  clock counted as state a script leaves behind, and constants counted as nodes to execute.
- A connector that takes "could not find out" for "is not there" is caught with no test written
  for it (`connectors/zfs/tests/zfs.rs`).
- The example: 283 runs over two worlds, about three seconds unoptimised.
- **Changed conditions find what coverage did not.** Worlds at noon, 23:00 and 3:00 run every part
  of `hour >= 22 || hour < 6`, yet `>= 22` and `< 6` are untested until worlds at 22:00 and 6:00
  are added (`connectors/clock/tests/clock.rs`).
- `ensure_dataset` holds under every fault for 48 random dataset trees and targets (proptest).
- Every zfs change that ran and then failed or timed out is read back and finished.

Not done, or known to be weak:

- **A partial change is generated only where a model has one**, and the zfs model has none: the
  partial failures of real zfs (created, then not mounted) are about mounting, which it does not
  model.
- **Changed conditions are operators only.** Arithmetic, string comparisons by function and loop
  bounds are not changed.
- **The model is held to zfs by 36 fixed steps.** Random command sequences against the real zfs,
  as the property tests already run them against the model, are not there.
- **A timeout reaches the process group, not further.** A descendant that moved to another
  session survives; only a cgroup holds those. The same goes for commands left running when
  rhaitool itself is killed.
- **A file read has no deadline.**
- **The model covers what the connector issues.** Encryption, `canmount`, snapshots, zvols and
  mounting are not there, and neither is `zfs set` failing because a dataset is busy.
- **Every failure exits 1.** The code is in the message on stderr, not in the exit status.
- A wrong argument *type* is still found only when the call is reached.
- The discarded-answer check also refuses a reading call used as the value of a block.
- Coverage stands on Rhai's debugger interface, which Rhai marks as volatile.
- `lib.buildScript` does not pin the programs a connector calls; they come from `PATH`.
- Budgets are constants in the connectors.

How code is written here is in [`RUST_BEST_PRACTICE.md`](RUST_BEST_PRACTICE.md).
