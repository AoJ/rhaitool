# rhaitool

A restrictive runtime for system orchestration, which generates evidence of what it verified
along the way. Scripts are written in Rhai and replace bash scripts that automate a system.

**An experiment.** The `dev` branch is where it happens, and nothing here is stable. Whether the
direction is right is decided by porting real scripts and by measuring the result against the
goals below, not by adding features.

## What it is, and what it is not

It does not make scripts correct, and a passing check does not mean a script has no bugs. It
removes kinds of low-level mistakes that keep coming back, and it puts the knowledge of each tool
in one place. It keeps down how much technical knowledge the author of a script has to apply
correctly all at once, and it makes the author's own decisions as visible as it can. The aim is not one more layer of verification on top of a script. The aim is to
split the correctness of a script into parts that can be got right independently, each by someone
who does not have to understand the others:

| layer | has to understand | does not have to understand |
|---|---|---|
| framework | execution, effects, verification, generating the tests | any tool, any business logic |
| connector | one tool: what its answers mean, its states, its failures, recovery | the scripts that use it and what they are for |
| script | the application's logic and the contracts of the connectors it calls | command lines, parsing, exit codes, recovery |
| caller | the environment it runs in: permissions, isolation | how a connector is implemented |

What this buys most is reuse. A connector is reviewed once and every script that calls it stands
on that review, and the framework's checks hold for every script and every connector. A review
holds for the revision it read: a changed connector or model is a new review.

```mermaid
flowchart TB
    caller["<b>Caller</b><br/>permissions, SELinux, cgroups, isolation"]
    script["<b>Script</b> · Rhai<br/>business logic: which operations, with which arguments<br/>domain tests and review"]
    connector["<b>Connector</b> · one per tool<br/>what the tool's answers mean, safe operations, recovery<br/>a model of the tool"]
    framework["<b>Framework</b><br/>execution, language limits, deadlines<br/>fault injection, checks, witness"]
    real[("real system")]
    mem[("in-memory world<br/>the connectors' models")]

    caller -->|"runs it, contained"| script
    script -->|"zfs::ensure_dataset(…)<br/>a promise"| connector
    connector -->|"a call: argv, read or change, deadline"| framework
    framework -->|run| real
    framework -->|check| mem
    mem -.-|"verify: the same answers?"| real
```

- **Framework:** the general mechanisms: execution, the limits of the language, fault injection,
  the generated checks and the witness. It knows no tool and no business logic.
- **Connector:** the semantics of one tool: how to read its answers, how to carry out the
  operations it offers safely, and how to recover when one fails. It knows no script.
- **Script and the application that calls it:** the business logic, the choice of operations and
  arguments, domain tests and review.
- **The environment:** permissions, SELinux, cgroups and isolation are the caller's.

Trust does not go away; it moves, and it costs more the lower it sits:

| | script | connector | framework |
|---|---|---|---|
| changes | often | sometimes | rarely |
| written by AI | routinely | under review | under close review |
| knows | what the application wants | one tool | general mechanisms |
| a mistake reaches | that script | every script that uses it | everything |

### Who answers what: an example

A script formats ZFS while a server is installed or reinstalled, and takes over the datasets it
finds. Destroying data is part of its job, and it runs with the permission to do it. Each question
it raises has one owner:

| question | who answers it |
|---|---|
| May I take over a dataset that is already there? | script |
| Which dataset do I change? | script |
| What quota does it get? | script |
| May I overwrite a filesystem I do not know? | script |
| Which disk may I format? | script |
| Does this output really mean a filesystem I do not know? | connector |
| Is this device really that disk? | connector |
| How is a quota compared? | connector |
| How do I know an operation succeeded? | connector |
| What do I do after a command whose outcome is not clear? | connector |
| Does the model answer as the tool does? | connector, compared by the framework |
| Was the deadline kept? | framework |
| Could the script have ignored an error by mistake? | framework |
| Was the connector tested under failure? | framework |
| May the process reach this device at all? | environment |
| May the machine go back into production? | deployment |
| Is what the script means to do the right thing? | its review; nothing here checks it |

Each question a script answers has a counterpart a connector answers. That is why a connector
never takes a script's decision: what may be destroyed, taken over or overwritten is an argument
the script names, never a default or a flag inside the connector. Otherwise the decision would be
neither visible in the script nor the connector's to make. The environment and the deployment are
outside rhaitool, the caller's.

The script is not trusted to keep the technical rules, and the checks hold it to them. It is not
a security sandbox against an attacker. Whether a script does what its application wants is the
application's responsibility; no separate specification of that intent is needed or expected.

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
- **The author has to know everything at once.** The business logic, bash itself, the helper
  functions and every command-line tool, all at a high level. Reviews take several rounds, and
  the same mistakes come back.

Bash scripts are all about trust, it is impossible to prove that a script works and has been tested
for all possible scenarios, the code often simply assumes that the commands have executed correctly.

## In place of bash

| in bash | here |
|---|---|
| `for x in $(cmd)` splits on spaces and expands globs | arrays and maps are values; a function answers with a list |
| parsing `ls`, `awk`, `cut` | a connector parses a tool's text once and answers with typed values |
| JSON through `jq` | `json::read` gives a map |
| a missing `timeout` | every call carries a deadline set by the host, not by the script |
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
| a test that feeds chosen output | each call of a test run is run again with each kind of failure that applies to it |
| a timeout tested with `sleep` | the clock is virtual |
| thousands of forks per test run | an in-memory backend; hundreds of runs in seconds |
| a conditional branch can never run by tests | every condition must be reached, and changed, by some test world |

## Principles

- **Closed effect boundary.** A script has no I/O of its own. It reaches the system only through
  connector functions, and a connector only through a backend.
- **Fault injection.** Each call of a run without faults is run again with each kind of failure
  that applies to it, and each call made while recovering from it with a second one.
- **Idempotence.** A second run makes no change.
- **Convergence.** The run after a failure ends in the same state as a run that never failed.
- **Fail closed.** Nothing is changed after a read fails, and a failure is reported as what it
  was: a timeout is a timeout.
- **Read back after a failed change.** A change that failed or timed out may have happened anyway.
  Success after a failure counts only when the same function call read again what the failed
  call was about. Reporting the failure needs no read back: the next run reads anyway.
- **A connector never takes a script's decision.** What may be destroyed, taken over or
  overwritten is an argument in the script.
- **Success says what it rests on.** A function that changes something says whether its success
  is the tool's word or a read of the result, and one that says it reads is held to it.
- **Every condition tested.** Each condition in a script is changed in turn, and some test world
  has to notice.
- **Models compared with the tool.** The in-memory model of each tool is compared with the real
  tool, answer for answer, in the steps its connector declares.
- **Restricted language.** What would hide a failure or a call from these checks does not compile.
- **A witness for everything.** Each script and each connector function comes with a report of
  what was tested and how it ended.

## What the checks prove, and what they do not

Each check is evidence within its scope, not a proof:

| the claim | what it holds to |
|---|---|
| a script has no I/O | no direct I/O; only the functions registered in its runtime |
| every call has a deadline | every call declares one; a process is killed at it, a file read does not enforce it yet |
| an answer is read whole | an answer over 16 MiB is `invalid_answer`, not cut short |
| a timed-out process is ended | its process group is killed; a descendant that left the group is the caller's to contain |
| every failure is tested | each defined kind of failure on each call of a run without faults, and a second on each call the same function call makes after the first, up to a budget whose excess is shown; not three in a row, not a failure that persists |
| success after a failed change rests on a read | a read with the same subject followed it in the same function call; a reported failure needs none; the connector names subjects, and the core does not know what they mean |
| every run was answered | a call no model answers is shown as such and fails the check, even when the connector reports another error over it; in a changed condition's runs, only when nothing else told the condition apart |
| the changes shown are what the script changed | they are what the models hold; what no model holds, and what a tool derives from the state, such as an inherited value, is not shown |
| a change succeeded | as the function says: the tool said so (acknowledged), or it was read back (observed) |
| the model is right | it gave the real tool's answers in the steps compared, not in every state |
| every condition is tested | some test world tells each changed operator apart; that shows the worlds are discriminating, not that the behaviour is the wanted one |
| a connector function keeps its promise | its examples hold, and the generated checks pass in the worlds given |

What is enforced by the runtime is listed under *What the engine refuses*; what the environment is
expected to provide is the caller's row above.

## Goals and how they are measured

The main goal: **how many kinds of mistake one change removes from every script at once, with no
script edited.** A deadline in the host removed the missing timeout. Strict variables removed the
typo that expands to nothing. A read-back in a connector made every script that calls it safe when
a change fails halfway. Each was made in one place, and each holds for scripts nobody has written
yet. Not the number of functions, and not a coverage percentage.

| metric | what it shows |
|---|---|
| kinds of mistake removed | whether the main goal is met |
| scripts using one connector | whether the cost of a connector pays off |
| low-level code removed from scripts | the quality of the abstraction |
| exceptions needed from the language limits | whether the restrictive model fits |
| mistakes found by the checks that nobody looked for | what the verification is worth |
| hand-written tests against generated ones | how far the testing is automated |
| a connector's size against the bash it replaces | the economics of the whole approach |
| scripts that cannot be ported | the natural limits of the project |

None of these is tracked yet. They start with the first script ported from a real system. The same
numbers say when the direction is wrong: when most scripts need a new connector with a model of its
own, when exceptions from the language limits keep growing, or when a connector costs more than the
bash it replaced.

**A smaller set of allowed operations is a valid fix.** When something goes wrong, the obvious
answer is more code: one more check in one more script. AI writes code this way by default. This
runtime is built so that the opposite answer is available and cheap. It can refuse a construct,
narrow what a connector accepts, or drop a function, and the generated checks show what that
breaks. As more code is written with AI, decisions of this kind matter more. The same holds for a
connector: its functions grow only as far as its model can follow them and be compared with the
tool.

## What gets added, and what does not

A hard rule, for anyone who extends rhaitool, AI sessions first. The aim is not a machine that
removes every mistake. The aim is an environment where mistakes are visible and not hidden inside
an implementation. Review stays a load-bearing part of correctness, so every layer has to stay
small enough to be read whole.

**Every new technical guarantee has to remove more complexity than it brings.** Complexity is
counted over the whole: the scripts, the connectors, the framework and what a reviewer has to keep
in mind. A deadline in the framework adds code in one place and removes a `timeout` from every
script, so it pays. A guard against an answer the tool never gives adds code and removes nothing.
A fix that adds complexity raises the chance of the next mistake with every later change, and
fixes of that kind do not lower the number of mistakes.

A proposal for one more check usually sounds reasonable, and that is not enough. Before a check,
a validation, a case or a model detail is added, the proposal answers four questions, in the
issue or the commit message:

1. **What real kind of mistake does it remove?** One that has happened, or a concrete way it
   happens, not one that can be imagined.
2. **Which existing layer already catches it?** Review, the generated checks, the comparison of a
   model with the real tool, the integration tests in a VM, the environment, the deployment.
3. **How much knowledge of a tool or a domain does it add**, to be kept up to date for good?
4. **How many scripts does it help**, existing or clearly coming?

If an existing layer catches it, or it helps no script, it is not added. It may be written down
as an open question; it is not turned into a task.

A review of rhaitool, by AI or not, gives each finding with:

- **reachability:** under what concrete circumstances it happens;
- **evidence:** documentation, source code, a reproduction, or a hypothesis marked as one;
- **impact:** what actually happens when it does;
- **existing coverage:** which layer already catches it;
- **cost of the fix:** the code, its upkeep, and the responsibility it takes on.

"Not worth fixing" is a full result of a review, not a failure of it. So is "a mistake that
could happen once": the instance is fixed, and no guard is added for the kind. A fix does not
have to come with a test. Tests hold contracts and keep them stable; they are never a record of
changes. A mistake that the witness, the changes or a review shows, such as a wrong command line
in a connector, a typo, a slip in logic or an unclear step, is fixed where it is, with no test of
its own. A test written for every fix grows long, slow and costly to keep, and buys nothing the
review did not already see.

What follows from it:

- **Incomplete models are tolerated; ambiguous contracts are not.** A model answers what its
  connector asks, and need not know what it is never asked. A contract says exactly when a
  function fails and when it goes on, and that is not traded for less code.
- **A connector does not reimplement its tool.** It relies on the tool's interface as the tool
  defines and validates it. It does not enumerate every value the tool can answer, and does not
  guard against answers the tool does not give. A tool that changes is caught by the comparison
  with the real tool, the VM tests and its changelog, not by defensive code written in advance.
  Where an answer the connector does not know leads is still plain in the code. zfs's `source`
  is compared with the two values that matter; any other value counts as not the dataset's own,
  and the value is set.
- **Size is a cost the reviewer pays.** A layer that cannot be read whole in one sitting has lost
  what it was for. Growth is justified by the four questions, never by completeness.
- **The other layers keep their jobs.** Integration tests, a controlled environment, an
  authoritative configuration and a deployment that does not let an unfinished system back into
  service exist. rhaitool does not take them over.

| added | why |
|---|---|
| a failure cannot be ignored | a mistake of every bash script, removed for all of them at once, at little cost |
| a deadline on every call | the same |
| a read back counts only within the same function call | a few lines that close a hole in a rule that exists |
| what each function changed, in the witness | review sees the effect, not only a function's name |

| not added | why |
|---|---|
| every value a tool can answer, enumerated | the tool validates it; a change is for the VM tests and the changelog |
| a model of what no connector calls (how zfs allocates space) | knowledge to keep up, used by nothing |
| generated answers that are valid and wrong | a question asked once per tool, which the connector's review answers |

## The witness: seeing through the abstraction

An abstraction usually costs visibility: the higher the API, the less a reader knows about what
actually runs. A script here calls `ensure_dataset`, not a command. Its witness still lists, for
every world and every run, the exact command lines the script issued. It also shows how each run
ended under each fault and which condition each test world tells apart. A review reads the
abstraction and the commands side by side.

It also shows what each connector function changed, as the models hold it: the state before and
after each call, compared, in the run without faults. A well-named function invites trust in more
than it does. `ensure_dataset` reads as if it handled every case, and the better the name, the
more a reader, AI included, takes for granted. The table shows what it did in this world:

| # | line | function | what | before | after |
|---|---|---|---|---|---|
| 3 | 8 | zfs::ensure_dataset | `zfs tank/volume/photos` | – | `{"mountpoint":"/srv/photos"}` |
| 4 | 10 | zfs::ensure_property | `zfs tank/volume/photos quota` | – | `"200G"` |
| 5 | 8 | zfs::ensure_dataset | `zfs tank/volume/scratch mountpoint` | `"/old/scratch"` | `"/srv/scratch"` |

No row changes the quota of `tank/volume/scratch`: the configuration gives none, so the script
leaves it as it was. The table says that it was not changed, which the script does not say at a
glance; what the quota is, 10G here, comes from the world, not from the table, which lists only
what changed.

The witness is not committed. It is made from the code each time (`rhaitool check`,
`nix build .#manual`, and every CI run's summary), so it cannot fall out of date.

## Verification without domain tests

When an implementation is wrong, its tests are often wrong the same way: they come from the same
reasoning, so they guard the code against drift, not against a mistaken idea. The checks here are
not written per script or per function. Fault injection, idempotence, convergence, fail closed,
changed conditions and coverage hold for any script, against any connector. The one part written
per tool is its model, and the model is compared with the real tool, which is an oracle the author
did not write. A connector and its model written with the same wrong assumption agree with each
other; only the comparison with the tool catches that. Domain tests are still written where
nothing independent says what the right behaviour is.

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
   after it; and for each call the same function call made after the fault, while finding out
   how the faulted call ended, the same with a second fault on it;
3. for each condition of the script, changed, a run without faults.

The faults: the call does not run, and the answer is permission denied, empty output, garbled
output, a timeout, an unexpected exit status, a failure, or an interruption. Or a change runs and
then fails or times out, or runs in part and fails, where the tool's model knows how.

A run with a fault has to end in an error with the code a fault calls for, or in success after
the same function call read back what the failed call was about, in the state wanted. It makes no
change after a failed read and no call after an interruption. A call no model answers, in any of
these runs, fails the check. The run after it has to end where the run without faults ended. A changed condition
has to call, print, fail or leave something differently in some world, by calls a model answers. Every part of the script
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
- **A model agrees with the real tool in the steps compared.** The zfs model gives the same exit
  code, stdout and stderr as a real zfs in a VM, in all 51 of 51 fixed steps, error replies
  included. That is evidence for those steps, not for every state.
- **The real tool found what the model could not.** zfs gives the same answer for a missing dataset
  and for a pool that is not imported. The connector now requires the parent to exist, and it
  stops at a read when the pool is gone.
- **A model that does not model something hides a connector's mistake there.** `ensure_property`
  compared the value a dataset has, inherited included, so the same script left a value inherited
  on a dataset that was there and set it on one it created. The model knew how a mountpoint is
  inherited, but not how readonly or a user property is, so for those the mistake did not show.
  Nothing generic caught it: it was found by reading the code. The connector now ensures a
  dataset's own value, and the model inherits as zfs does in the steps compared.
- **The example has 899 runs over two worlds**, faults while recovering included, and takes under
  a second in a release build.

Not done, or known to be weak:

- **Two faults at most, within one function call.** Three in a row, a failure that persists and a
  failure in the next function call are not generated.
- **A subject is only as right as the connector names it.** A connector that gives two things the
  same subject, or reads the wrong thing under the right one, is not caught.
- **A partial change is generated only where a model has one.**
- **No fault gives a valid but wrong answer**: a stale value, a success with no effect, a change
  that lands later.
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
