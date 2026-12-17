# rhaitool

A restrictive runtime for system orchestration, which generates evidence of what it verified
along the way. Scripts are written in Rhai and replace bash scripts that automate a system. An
experiment: the `dev` branch is where it happens, and nothing here is stable.

## Why

Bash is explicit and reads well, and that is why automation is written in it. It is also very hard
to write without mistakes, and nothing can enforce how it is written:

- **It cannot be tested reliably.** A test feeds a command the output someone chose. It does not
  feed the failures the command can really produce: an `ssh` exiting 255, empty output from `jq`,
  a timeout, a partial write.
- **A style guide is only a recommendation.** shellcheck and linters catch some constructs. Nothing
  makes every call have a timeout, every answer be parsed safely, or an error in a subshell be
  seen. Rules written down get broken sooner or later.
- **One script runs as many processes.** Resource limits, SELinux rules and tracing are hard to
  attach to it as one thing.

The case that started this was a script in its second generation. It had been rewritten twice,
reviewed many times and covered by tests, and its header stated its guarantees correctly. Its code
broke them in three places, all with the same mistake: it treated "could not find out" as "is not
there". A probe that timed out reported a device as blank, and the next command formatted it. No
test that feeds chosen output can reach that, and shellcheck does not see it.

Running bash in another interpreter was tried first, so that the same scripts could run under a
test harness. One interpreter was wrong without saying so. The other could find a swallowed error
but not prevent one from being written. What remains is to stop using a language whose mistakes
cannot be prevented. That language is replaced, and the script's job stays the same. The
measurements and the path to this point are in
[AoJ/niximilate#20](https://github.com/AoJ/niximilate/issues/20).

## In place of bash

| in bash | here |
|---|---|
| `for x in $(cmd)` splits on spaces and expands globs | arrays and maps are values; a function answers with a list |
| parsing `ls`, `awk`, `cut` | a connector parses a tool's text once and answers with typed values |
| JSON through `jq` | `json::read` gives a map |
| a missing `timeout` | every call has a deadline set by the host; a script cannot make a call without one |
| `cmd \|\| true` | a failed call stops the script, and nothing can catch it |
| `local x="$(cmd)"` loses the exit status | `let x = f();` stops at `f` when `f` fails |
| an error inside a pipeline or a `$( )` | there is no shell, so there is no pipeline to hide it |
| `set -e` ignored inside `if f`, `f && …` | a failure stops the script in every position |
| `eval ssh`, `command ssh`, `xargs ssh`, `sh -c "$cmd"` | a process starts only through a connector, as an argv, with no shell |
| any command can touch anything | a script reaches the system only through registered functions |
| exit 124 or 255 read as "not there" | `not_found`, `timeout`, `denied` and `invalid_answer` are different codes |
| a typo `$mountpiont` expands to nothing | an unknown variable does not compile; an unknown map property is an error |
| `"$parent/$name"` with an empty `$name` | joining `()` into text is an error |
| a construct the author did not expect | it does not compile; neither does a call to an unknown function, even in a branch never taken |
| a test that feeds chosen output | every call is run with every failure it can meet |
| a timeout tested with `sleep` | the clock is virtual |
| thousands of forks per test run | an in-memory backend; hundreds of runs in seconds |
| a branch for 22:00 never run by tests at noon | every condition must be reached, and changed, by some test world |

Bash stays where this runtime cannot be: kexec, init stages, installation from an ISO.
Elsewhere, scripts move over one at a time.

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

## What counts as progress

Not the number of functions, and not a coverage percentage. The measure is **how many kinds of
mistake one change removes from every script at once, with no script edited**. A deadline in the
host removed the missing timeout. Strict variables removed the typo that expands to nothing. A
read-back in a connector made every script that calls it safe when a change fails halfway. Each was
made in one place, and each holds for scripts nobody has written yet.

**A smaller set of allowed operations is a valid fix.** When something goes wrong, the obvious
answer is more code: one more check in one more script. AI writes code this way by default. This
runtime is built so that the opposite answer is available and cheap. It can refuse a construct,
narrow what a connector accepts, or drop a function, and the generated checks show what that
breaks. As more code is written with AI, decisions of this kind matter more.

## The witness: seeing through the abstraction

An abstraction usually costs visibility: the higher the API, the less a reader knows about what
actually runs. A script here calls `ensure_dataset`, not a command. Its witness still lists, for
every world and every run, the exact command lines the script issued. It also shows how each run
ended under each fault and which condition each test world tells apart. A review reads the
abstraction and the commands side by side.

The witness is not committed. It is made from the code each time (`rhaitool check`,
`nix build .#manual`, and every CI run's summary), so it cannot fall out of date.

## Verification without domain tests

When an implementation is wrong, its tests are often wrong the same way: they come from the same
reasoning, so they guard the code against drift, not against a mistaken idea. The checks here are
not written per script or per function. Fault injection, idempotence, convergence, fail closed,
changed conditions and coverage hold for any script, against any connector. The one part written
per tool is its model, and the model is compared with the real tool. Domain tests are still
written, as an addition to these checks.

## A script

The connectors here are examples of the pattern: `json`, `clock`, and `zfs` as the first real tool.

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

What each function promises is the function's doc comment, with examples that run as tests.
`rhaitool man --for <script>` shows the pages of every function a script calls.

## Use

```
rhaitool run [-v] <script>                       run it against the system
rhaitool check <script> --world <world.json>...  the generated tests; the witness on stdout
rhaitool man <function>                          a function's page: its promise and witness
rhaitool man --for <script>                      the pages of every function a script calls
rhaitool man --all                               every page
rhaitool verify <connector> <target>             a connector's model against the real tool
```

`lib.buildScript` turns a script into a program. Its build fails when `check` does, and the
witness and the pages of the functions it calls are installed beside it. `nix develop` is the
shell, `nix flake check` the gate.

## What `check` runs

A world is a starting state: the clock, files, and each program's state under its name. For each
world:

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
has to run in some world, and every function it calls has to have a promise.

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

Measured with Rhai 1.27.0, on the connectors and the example in this repository:

- **The checks found what was not looked for.** A connector that takes "could not find out" for
  "is not there" is caught with no test written for it. On their first use, the generated runs
  found two mistakes in this repository's own code: the clock counted as state a script leaves
  behind, and constants counted as nodes to execute.
- **Changed conditions find what coverage does not.** Worlds at noon, 23:00 and 3:00 run every
  part of `hour >= 22 || hour < 6`. Yet `>= 22` and `< 6` stay untested until worlds at 22:00 and
  6:00 are added.
- **A model holds against the real tool.** The zfs model gives the same exit code, stdout and
  stderr as a real zfs in a VM, in all 36 of 36 steps, error replies included.
- **The real tool found what the model could not.** zfs gives the same answer for a missing dataset
  and for a pool that is not imported. The connector now requires the parent to exist, and it
  stops at a read when the pool is gone.
- **The example has 283 runs over two worlds** and takes about three seconds, unoptimised.

Not done, or known to be weak:

- **A partial change is generated only where a model has one.**
- **Changed conditions are operators only.** Arithmetic, string comparisons by function and loop
  bounds are not changed.
- **A model is held to its tool by fixed steps.** Random sequences of commands, which the property
  tests already run against the model, are not run against the real tool.
- **A timeout reaches the process group, not further.** A descendant that moved to another
  session survives; only a cgroup holds those. The same goes for commands left running when
  rhaitool itself is killed.
- **A file read has no deadline.**
- **Every failure exits 1.** The code is in the message on stderr, not in the exit status.
- **Pipelines between processes** (`a | b` with pipefail semantics) have no primitive yet.
- A wrong argument *type* is still found only when the call is reached.
- The discarded-answer check also refuses a reading call used as the value of a block.
- Coverage stands on Rhai's debugger interface, which Rhai marks as volatile.
- `lib.buildScript` does not pin the programs a connector calls; they come from `PATH`.
- Budgets are constants in the connectors.

How code is written here is in [`RUST_BEST_PRACTICE.md`](RUST_BEST_PRACTICE.md).
