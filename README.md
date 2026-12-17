# rhaitool

Rhai scripts over a closed effect boundary, with generated failure tests. An experiment: the
`dev` branch is where it happens, and nothing here is stable.

A script has no I/O of its own. It reaches the world only through connector functions, and a
connector reaches it only through a backend. The real backend forks and reads files. The in-memory
backend answers from a model, which lets `rhaitool check` replay a script under every failure each
of its calls can meet, without forking anything.

```rust
let config = json::read("/etc/storage.json");

for volume in config.volumes {
    zfs::ensure_dataset(volume.dataset);
    zfs::ensure_property(volume.dataset, "mountpoint", volume.mountpoint);
    if volume.quota != () {
        zfs::ensure_property(volume.dataset, "quota", volume.quota);
    }
}
```

## Use

```
rhaitool run [-v] <script>
rhaitool check <script> --world <world.json>...
```

`nix develop` gives cargo, clippy and rustfmt. `nix flake check` builds the runner, runs its tests
and builds the example through `lib.mkRhaiTool`, which fails the build when `check` fails and
produces the script as a program.

## Layout

| path | what it is |
|---|---|
| `src/effect.rs` | the boundary: a call (read or mutate, with a deadline), its answer, the generated faults |
| `src/runtime.rs` | the engine a script runs in, and the compile-time checks Rhai does not make |
| `src/backend/real.rs` | forks with a deadline, reads files |
| `src/backend/mem.rs` | answers from a world, records every call, injects one fault |
| `src/connector/` | one module per external tool: its script functions and its in-memory model |
| `src/check.rs` | the generated runs and the properties they are held to |

## What `check` does

For each world: one run without faults, one more on the state it left, and for every call of the
first run and every fault that applies to it, a faulted run followed by a run without faults.

Faults: permission denied, empty output, garbled output, timeout, unexpected exit status, failure,
interrupted.

Properties:

- the run without faults succeeds, and a second run is a no-op;
- a faulted run never reports success;
- after a *read* fails, no *mutating* call is made;
- the run after a faulted run succeeds and ends in the same state as the run without faults;
- every node of the script is executed by at least one run.

## What the engine refuses

At compile time: an undefined variable, shadowing, `try`/`catch`, `eval`, `import`, `loop`, `while`,
`do`, `Fn`, `call`, `curry`, a call to a function that does not exist with that number of
arguments (also in a branch never taken), a discarded answer of a reading function, string
interpolation, and `sleep`, `timestamp` and `exit`, which are not there.

At run time: a map property that does not exist, `()` joined into text with `+`, more than a
million operations, and every failure a connector reports.

## Experiment 1: the runtime, a `zfs` connector, generated faults

Rhai 1.27.0. 19 tests. The example makes 10 calls, and `check` turns them into 124 runs in about
two seconds unoptimised.

- A connector that takes "could not find out" for "is not there" is caught with no test written
  for it. `tests/check.rs` registers such a `zfs::ensure_dataset`; `check` reports that it went on
  to `zfs create` after `zfs list` timed out, and that the script reported success.
- A branch no world reaches is reported by line and column, and a second world clears it.
- Three things Rhai's own options did not close were closed in `src/runtime.rs`: the call check
  walks the AST against the registered functions; `()` joined with `+` is an error once fast
  operators are off; interpolation is refused because an interpolated `()` cannot be made one.
- The runner is a 6.5 MiB binary with a 53 MiB closure (glibc and libgcc).

Not done, or known to be wrong:

- The model's `zfs` replies (exit codes, `dataset does not exist`) are written from memory and
  have not been compared with a real `zfs`.
- A fault on a mutating call is modelled as "nothing happened". A mutation that took effect and
  then reported failure is not generated.
- The clock is the backend's, and only a timeout moves it. A script has no way to read it yet.
- A wrong argument *type* is still found only when the call is reached. Coverage is what finds it.
- The discarded-answer check also refuses a reading call used as the value of a block.
- Coverage stands on Rhai's debugger interface, which Rhai marks as volatile.
- The real backend kills the child it started, not the child's descendants.
- `zfs::ensure_dataset` creates with default properties and the mountpoint is set afterwards,
  which mounts the dataset at its default path first. Creation-time properties are missing.
- `mkRhaiTool` does not pin the programs a connector calls; they come from `PATH`.
- Budgets are constants in the connectors.
