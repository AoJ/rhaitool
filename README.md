# rhaitool

Rhai scripts over a closed effect boundary, with generated failure tests. An experiment: the
`dev` branch is where it happens, and nothing here is stable.

A script has no I/O of its own. It reaches the world only through connector functions, and a
connector reaches it only through a backend. The real backend forks, reads files and reads the
clock. The in-memory backend answers from a model, which lets `rhaitool check` replay a script
under every failure each of its calls can meet, without forking anything.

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

What `check` did with that script is in [`examples/volumes.witness.md`](examples/volumes.witness.md).
How code is written here is in [`RUST_BEST_PRACTICE.md`](RUST_BEST_PRACTICE.md).

## Use

```
rhaitool run [-v] <script>
rhaitool check <script> --world <world.json>...     the witness on stdout
rhaitool conformance <connector> <target>           a model against the real tool, e.g. zfs on a pool
```

`nix develop` is the shell, `nix flake check` the gate. `lib.buildScript` turns a script into a
program whose build fails when `check` does, with the witness beside it.

## Layout

| path | what it is |
|---|---|
| `crates/rhaitool-core/src/effect.rs` | the boundary: a call (read or mutate, with a deadline), its answer, the generated faults |
| `crates/rhaitool-core/src/runtime.rs` | the engine a script runs in, and the compile-time checks Rhai does not make |
| `crates/rhaitool-core/src/connector.rs` | what a connector hands the rest: its functions, its model, its conformance steps |
| `crates/rhaitool-core/src/mem.rs` | the world: answers from models, records every call, injects one fault |
| `crates/rhaitool-core/src/check.rs` | the generated runs and the properties they are held to |
| `crates/rhaitool-core/src/conformance.rs` | a model compared with the real tool, step by step |
| `crates/rhaitool-core/src/report.rs` | the witness |
| `crates/rhaitool/src/real.rs` | the backend that touches the machine |
| `crates/rhaitool/src/lib.rs` | the connectors the binary is built with |
| `connectors/<name>/` | one crate per tool, with its model, conformance steps, Rust tests and VM test |
| `examples/` | scripts that use several connectors, their worlds and witnesses |

## What `check` does

For each world: one run without faults, one more on the state it left, and for every call of the
first run and every fault that applies to it, a faulted run followed by a run without faults.

Faults: permission denied, empty output, garbled output, timeout, unexpected exit status, failure,
interrupted.

Properties:

- the run without faults succeeds, and a second run is a no-op;
- a faulted run never reports success, and fails with the code the fault calls for;
- after a *read* fails, no *mutating* call is made;
- the run after a faulted run succeeds and ends in the same state as the run without faults;
- every node of the script that is not a constant is executed by at least one run.

A world sets the clock, the files, and each program's state under the program's name
(`"zfs": { "tank": {} }`) in the shape its model reads. A key no model owns, or a state its model
cannot read, fails the check. A branch that depends on any of them needs a world that reaches it,
or the build fails naming the line.

## Errors

Every failure has one shape: a code and a message, with the script position where it surfaced.

```
volumes.rhai:3:6: not_found: zfs create tank/volume: its parent tank does not exist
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
- The example: 256 runs over two worlds, about three seconds unoptimised.

Not done, or known to be weak:

- **Coverage is by node, not by outcome.** `hour >= 22 || hour < 6` counts as covered once both
  sides were *evaluated*; nothing requires `hour < 6` to have been true. Mutating the script's
  conditions and expecting a check to fail is what would.
- **A fault on a mutating call means "nothing happened".** A mutation that took effect and then
  reported failure is not generated.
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
