# rhaitool

A restrictive runtime for system orchestration that generates evidence of what it verified.
Scripts are written in Rhai and replace the bash scripts that automate a system. It is made for
automation that is mostly written by AI and read by people in review.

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

The script has no command lines, no parsing, no exit codes and no timeouts: those live in the
connectors (`json`, `zfs`) and in the runtime. `rhaitool check` runs it in the worlds it is given,
with each defined kind of failure on each operation it performs: 899 runs for this script. It
writes a witness: the command lines of the run without faults, how a run ended under each fault,
and what each connector function changed.

**An experiment.** The `dev` branch is where it happens, and nothing here is stable. Whether the
direction is right is decided by porting real scripts and measuring the result against the goals
below, not by adding features.

## Why

Bash is explicit and reads well, and that is why automation is written in it. It is also very hard
to write without mistakes, and how it is written is hard to enforce:

- **Failure testing is expensive and inconsistent.** Bash can be tested, including under real
  failures. Each script, however, has to arrange how those failures are produced, observed and
  checked. A new command or execution path can silently escape that coverage.
- **A style guide is only a recommendation.** shellcheck and linters catch some constructs. They
  do not make each command have a timeout, each answer be parsed safely, or an error in a subshell
  be seen. Rules written down get broken sooner or later.
- **The author has to know everything at once:** the business logic, bash itself, the helper
  functions and every tool it calls. Reviews take several rounds, and the same mistakes come back.
- **One script runs as many processes.** Resource limits, SELinux rules and tracing are hard to
  attach to it as one thing.

A passing test tells us little about the failure paths nobody thought to exercise.

**AI makes all of this sharper, and AI is what this project is for.** In the workflow rhaitool is
designed for, most automation is written by AI and reviewed by people. Three habits of AI shape the
design:

- **It fixes a problem by adding code.** One more check in one more script, until nobody can read
  the script whole. Here the opposite fix is available and cheap: refuse a construct, narrow what
  a connector accepts, drop a function, and let the generated checks show what that breaks.
- **It trusts a good name.** `ensure_dataset` reads as if it handled every case, and the better
  the name, the more is taken for granted. The witness shows what a function actually did.
- **It finds hypothetical mistakes, and guarding against each one adds complexity** in which the
  next mistakes grow. The rules for extending rhaitool below exist against this.

The answer is a runtime that removes kinds of mistake once, for the scripts that run on it, and
keeps what remains visible to review instead of hidden in an implementation. Review stays a part
of correctness the checks do not replace.

## The idea: correctness in parts

rhaitool does not make scripts correct, and a passing check does not mean a script has no bugs.
It keeps down how much technical knowledge the author of a script has to apply correctly all at
once, and it makes the author's own decisions as visible as it can. It does this by splitting the
correctness of a script into parts that can be got right, and reviewed, independently:

| layer | has to understand | does not have to understand |
|---|---|---|
| **framework** | execution, the language limits, deadlines, fault injection, the checks, the witness | any tool, any business logic |
| **connector**, one per tool | what the tool's answers mean, how to carry out its operations safely, how to recover when one fails; a model of the tool | the scripts that use it and what they are for |
| **script** | the application's logic and the contracts of the connectors it calls: which operations, with which arguments | command lines, parsing, exit codes, recovery |

Outside rhaitool, and the caller's: the **environment** (permissions, SELinux, cgroups, isolation)
and the **deployment** (whether a machine goes back into service).

```mermaid
flowchart TB
    env["<b>Environment</b><br/>permissions, SELinux, cgroups, isolation"]
    script["<b>Script</b> · Rhai<br/>which operations, with which arguments"]
    connector["<b>Connector</b> · one per tool<br/>what the answers mean, safe operations, recovery<br/>a model of the tool"]
    framework["<b>Framework</b><br/>execution, language limits, deadlines<br/>fault injection, checks, witness"]
    real[("real system")]
    mem[("in-memory world<br/>the connectors' models")]

    env -->|"runs it, contained"| script
    script -->|"zfs::ensure_dataset(…)<br/>a promise"| connector
    connector -->|"effects: argv, read or change, deadline"| framework
    framework -->|run| real
    framework -->|check| mem
    mem -.-|"verify: the same answers?"| real
```

Trust does not go away; it moves, and it costs more the lower it sits:

| | script | connector | framework |
|---|---|---|---|
| changes | often | sometimes | rarely |
| written by AI | routinely | under review | under close review |
| a mistake reaches | that script | every script that uses it | every script |

**What the split buys is one place for each fix.** A deadline in the framework means no script
can forget a `timeout` on a process. A read-back in a connector tells every script that calls it
what state a change that failed halfway left behind, and lets the connector attempt to recover
from there; whether it does is for the checks to show. A connector reviewed once is a review every
script that calls it stands on. Each of these also applies to scripts not written yet. A review
holds for the revision it read: a changed connector or model is a new review.

### Who answers what

For the script above, each question it raises has one owner:

| question | who answers it |
|---|---|
| Which datasets, with which mountpoint and quota? | script |
| Does "dataset does not exist" mean it is not there, or that the pool is gone? | connector |
| How is a quota compared (`200G` against bytes)? | connector |
| Is a value the dataset only inherits its own? | connector |
| How is it known that a change succeeded? | connector |
| What is done after a command whose outcome is not clear? | connector |
| Does the model answer as zfs does? | connector, compared by the framework |
| Was the deadline kept? | framework |
| Could the script have ignored an error? | framework |
| Was the connector tested under failure? | framework |
| May the process change the pool at all? | environment |
| May the machine go back into service? | deployment |
| Is what the script means to do the right thing? | its review and the application's tests; rhaitool does not check it |

A question a script answers is a decision, and a decision belongs where it can be seen. So **a
connector never takes a script's decision**: when a connector offers an operation that destroys,
takes over or overwrites, what may be destroyed is an argument the script names, never a default
or a flag inside the connector. The zfs connector here destroys and overwrites nothing. It does
take over: `ensure_dataset` on a dataset that exists sets the properties it is given, whoever
created the dataset, and that dataset is one the script names.

rhaitool is not a security sandbox against an attacker: the script is not trusted to keep the
technical rules, and the checks hold it to them. Whether a script does what its application wants
is the application's responsibility; no separate specification of that intent is needed.

## In place of bash

| in bash | here |
|---|---|
| `for x in $(cmd)` splits on spaces and expands globs | arrays and maps are values; a function answers with a list |
| parsing `ls`, `awk`, `cut` | a connector parses a tool's text once and answers with typed values |
| JSON through `jq` | `json::read` gives a map |
| a missing `timeout` | every effect declares a deadline, set by the connector, not by the script |
| `cmd \|\| true` | a failed function invocation stops the script; the language has no way to catch it |
| `local x="$(cmd)"` loses the exit status | `let x = f();` stops at `f` when `f` fails |
| an error inside a pipeline or a `$( )` | there is no shell, so there is no pipeline to hide it |
| `set -e` ignored inside `if f`, `f && …` | a failure stops the script in every position |
| `eval ssh`, `command ssh`, `xargs ssh`, `sh -c "$cmd"` | a process starts only through a connector, as an argv, with no shell |
| any command can touch anything | a script reaches the system only through registered functions |
| exit 124 or 255 read as "not there" | `not_found`, `timeout`, `denied` and `invalid_answer` are different codes |
| a typo `$mountpiont` expands to nothing | an unknown variable does not compile; an unknown map property is an error |
| `"$parent/$name"` with an empty `$name` | joining `()` into text is an error |
| constructs that hide what runs | they do not compile, and neither does a call to an unknown function, even in a branch never taken |
| a test that feeds chosen output | each effect of a test run is repeated with each defined kind of failure that applies to it |
| a timeout tested with `sleep` | the clock is virtual |
| a test suite that starts real processes | an in-memory backend: hundreds of runs in a second |
| a branch no test ever takes | every condition has to be reached, and changed, by some test world |

## How it works

### The boundary

A script has no I/O of its own. It reaches the system only through connector functions, and a
connector only through a backend: the real one, which starts processes with no shell and sends
SIGKILL to their process group at the deadline, or the in-memory one, which answers from each
tool's model.

Two words keep apart what "a call" could mean. A **function invocation** is one call from a script
into a connector. An **effect** is one operation the connector asks the backend to perform: a
process with its argv, or a file read. A single invocation may issue several effects, recovery
included. Every effect says whether it reads or changes, what it is about (its subject) and its
deadline. The witness's `call` column is an effect.

The engine refuses at compile time: an undefined variable, shadowing, `try`/`catch`, `eval`,
`import`, `loop`, `while`, `do`, `Fn`, `call`, `curry`, a call to a function that does not exist
with that number of arguments (also in a branch never taken), a discarded answer of a reading
function, string interpolation, and `sleep`, `timestamp` and `exit`, which are not there. At run
time: a map property that does not exist, `()` joined into text with `+`, more than a million
operations, and every failure a connector reports.

### What `check` runs

A world is a starting state: the clock, files, and each program's state under its name. For each
world:

1. a run without faults, and a second run from where it ended;
2. for each effect of that run and each fault that applies to it, a run with the fault and a run
   after it; and for each effect the same function invocation issued after the fault, while
   finding out how the faulted effect ended, the same with a second fault on it, up to a budget;
3. for each condition of the script, changed, a run without faults.

The faults: the effect does not run, and the answer is permission denied, empty output, garbled
output, a timeout, an unexpected exit status, a failure, or an interruption. Or a change runs and
then fails or times out, or runs in part and fails, where the tool's model knows how.

Every run is held to the same rules:

- **Idempotence.** The run without faults succeeds, and the second run changes nothing.
- **Failure reported as what it was.** A run with a fault ends in the code that fault calls for: a
  timeout is a timeout.
- **Success after a failure rests on a read.** A failed change may have happened anyway. A run
  with a fault may end in success only if the same function invocation read again what the
  failed effect was about, and only in the state a run without faults ends in. Reporting the
  failure needs no read back: the next run reads anyway.
- **Fail closed.** No change is issued after a read fails, and no effect after an interruption.
- **Convergence.** The run after a faulted one ends where the run without faults ended.
- **Success says what it rests on.** A function that changes something says in its doc comment
  `Success is acknowledged` (the tool said so) or `Success is observed` (read back in the same
  invocation, which is checked).
- **Every condition matters.** Each changed condition has to call, print, fail or leave something
  differently in some world, by effects a model answers. Every part of the script has to run in
  some world, and every function it calls has to have a promise.
- **A gap in a model is shown.** An effect no model answers fails the check, even when the
  connector reports another error over it.

### The witness

An abstraction usually costs visibility: the higher the API, the less a reader knows about what
actually runs. The witness gives much of it back. For each world it lists the effects of the run
without faults and of recovery, with their command lines; how a run ended under each fault on each
of them; which world told each changed condition apart; and what each connector function changed,
as the models hold it:

| # | line | function | what | before | after |
|---|---|---|---|---|---|
| 3 | 8 | zfs::ensure_dataset | `zfs tank/volume/photos` | – | `{"mountpoint":"/srv/photos"}` |
| 4 | 10 | zfs::ensure_property | `zfs tank/volume/photos quota` | – | `"200G"` |
| 5 | 8 | zfs::ensure_dataset | `zfs tank/volume/scratch mountpoint` | `"/old/scratch"` | `"/srv/scratch"` |

No row changes the quota of `tank/volume/scratch`: the configuration gives none, so the script
leaves it as it was. The table shows that it was not changed, which the script does not say at a
glance. What the quota is, 10G in this world, comes from the world; the table lists only changes.

A review, by a person or by AI, reads the script, the command lines and the changes side by side.
The witness is not committed. It is made from the code each time (`rhaitool check`,
`nix build .#manual`, every CI run's summary), so it describes the code it was made from.

### Models and the real tool

When an implementation is wrong, its tests are often wrong the same way: they come from the same
reasoning. The checks above are not written per script or per function; they hold for any script
against any connector. What is written per tool is its model, and the model is compared with the
real tool in a VM (`rhaitool verify`), answer for answer: exit code, stdout and stderr, in the
steps its connector declares. The tool is an oracle the author did not write. A connector and a
model written with the same wrong assumption agree with each other; the tool or a reader can
catch that. Domain tests are still written where nothing independent says what the right
behaviour is.

What is written per script is its worlds, and they are the weak point: see below.

## What a passing check means, and what it does not

Each check is evidence within its scope, not a proof:

| what it may seem to say | what it holds to |
|---|---|
| the script is correct | the rules above held in the worlds given. Nothing about what the script means to do, and nothing about a world nobody gave. The worlds are chosen by the author of the script, often the same AI; changed conditions force them to tell every condition apart, which narrows this, not closes it |
| every failure is tested | each defined kind of failure on each effect of a run without faults, and a second on each effect the same function invocation issues after the first, up to a budget whose excess is shown; not three in a row, not a failure that persists |
| success after a failed change rests on a read | a read with the same subject followed it in the same function invocation; the connector names subjects, and the core does not know what they mean |
| a change succeeded | as the function says: the tool said so (acknowledged), or it was read back (observed) |
| every run was answered | an effect no model answers fails the check; in a changed condition's runs, only when nothing else told the condition apart |
| the changes shown are what the script changed | they are what the models hold; what no model holds, and what a tool derives from the state, such as an inherited value, is not shown |
| the model is right | it gave the real tool's answers in the steps compared, not in every state |
| every condition is tested | some world tells each changed operator apart; that shows the worlds are discriminating, not that the behaviour is the wanted one |
| a connector function keeps its promise | its examples hold, and the checks pass in the worlds given |
| a script has no I/O | no direct I/O; only the functions registered in its runtime |
| every effect has a deadline | every effect declares one; a file read does not enforce it yet |
| a timed-out process is ended | its process group is sent SIGKILL and the child is waited for, which does not bound the return time; a descendant that left the group is the environment's to contain |
| an answer is read whole | an answer over 16 MiB is `invalid_answer`, not cut short |

## Extending rhaitool

These are hard rules for anyone who changes rhaitool, AI sessions first. The aim is not a machine
that removes every mistake. It is an environment where mistakes are visible and not hidden inside
an implementation, so every layer has to stay small enough to be read whole.

### The rule

**Every new technical guarantee has to remove more complexity than it brings.** Complexity is
counted over the whole: the scripts, the connectors, the framework, and what a reviewer has to
keep in mind. A deadline in the framework adds code in one place and removes the need for a
`timeout` from each script, so it pays. A guard against an answer the tool never gives adds code
and removes nothing. A fix that adds complexity raises the chance of the next mistake with each
later change, so fixes of that kind need not lower the number of mistakes.

What follows from it:

- **Incomplete models are tolerated; ambiguous contracts are not.** A model answers what its
  connector asks, and need not know what it is never asked. A contract says exactly when a
  function fails and when it goes on, and that is not traded for less code.
- **A connector does not reimplement its tool.** It relies on the tool's interface as the tool
  defines and validates it. It does not enumerate every value the tool can answer, and does not
  guard against answers the tool does not give. A change in the tool is for the comparison with
  the real tool, the VM tests and the changelog to catch, not for defensive code written in
  advance.
  Where an answer the connector does not know leads is still plain in the code: zfs's `source` is
  compared with the two values that matter, and any other value counts as not the dataset's own.
- **A connector goes only as far as its model.** A connector's functions grow with its model and
  its verify steps, not ahead of them.
- **A smaller set of allowed operations is a valid fix.** Refusing a construct, narrowing what a
  connector accepts or dropping a function is often a better answer than one more check.
- **Size is a cost the reviewer pays.** A layer that cannot be read whole in one sitting has lost
  what it was for. Growth is justified by the questions below, not by completeness.
- **The other layers keep their jobs.** Integration tests, a controlled environment, an
  authoritative configuration and a deployment that keeps an unfinished system out of service
  exist. rhaitool does not take them over.
- **Say no more than is done.** A doc comment, a README line, a witness or a message claims only
  what the code does. A step not built yet is named as such.

### Proposals and review findings

A proposal for one more check usually sounds reasonable, and that is not enough. A proposal, and
every finding of a review of rhaitool, by AI or not, states:

1. **Reachability:** under what concrete circumstances it happens. One that has happened, or a
   concrete way it happens, not one that can be imagined.
2. **Evidence:** documentation, source code, a reproduction, or a hypothesis marked as one.
3. **Impact:** what actually happens when it does.
4. **Existing coverage:** which layer already catches it: review, the generated checks, the
   comparison with the real tool, the VM tests, the environment, the deployment.
5. **Cost:** the code, its upkeep, the knowledge of a tool or a domain it adds for good, and the
   responsibility it takes on.
6. **Benefit:** how many scripts it helps, existing or clearly coming.

Existing coverage counts against adding another check. A new check is justified when it catches
the mistake substantially earlier, more reliably, across more scripts, or at a lower total cost.
Otherwise the existing layer keeps the responsibility, and the proposal may be written down as an
open question, not as a task. "Not worth fixing" is a full result of a review, not a failure of
it. So is "a mistake that could happen once": the instance is fixed, and no guard is added for the
kind.

### When a fix gets a test

A fix does not automatically require a new test. Add a test when it protects a contract, a
reusable property or a regression worth preventing. A typo, an isolated implementation slip or a
mistake already covered by an existing check can simply be fixed. The question is what future
change the test would catch and what it costs to keep.

### What review found beyond the generated checks

Two mistakes were found by review that none of the generated checks or existing verification
steps exposed.

- `ensure_property` compared the value a dataset has, inherited included. The same script left a
  value inherited on a dataset that was there, and set it on one it created: two end states for one
  script. No generated check compares the end states of two worlds. For readonly and user
  properties the model did not inherit at all, so the connector and the model were wrong together.
- Below a dataset mounted at `/`, the model answered `//b` where zfs answers `/b`. No verify step
  covered that state.

Both were fixed, and each got a verify step against the real zfs. The checks hold the code to a
model, and the verify steps hold the model to the tool in the states they cover; what the model
should be elsewhere is left to a reader. That is one reason the layers are kept small enough to
read.

### What was added, and what was not

| added | why |
|---|---|
| a failure cannot be ignored | a mistake common in bash, removed for every script here at once, at little cost |
| a deadline on every effect | the same |
| a read back counts only within the same function invocation | a few lines that close a hole in a rule that exists |
| what each function changed, in the witness | review sees the effect, not only a function's name |

| not added | why |
|---|---|
| every value a tool can answer, enumerated | the tool validates it; a change is for the VM tests and the changelog |
| a model of what no connector calls (how zfs allocates space) | knowledge to keep up, used by nothing |
| generated answers that are valid and wrong | a question asked once per tool, which the connector's review answers |

How the code itself is written is in [`RUST_BEST_PRACTICE.md`](RUST_BEST_PRACTICE.md).

## Goals and how they are measured

The main goal: **how many kinds of mistake one change removes from every script at once, with no
script edited.** It is the measure of the one-place-per-fix the split buys. Not the number of
functions, and not a coverage percentage.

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

None of these is tracked yet; they start with the first script ported from a real system. The same
numbers say when the direction is wrong: when most scripts need a new connector with a model of its
own, when exceptions from the language limits keep growing, or when a connector costs more than the
bash it replaced.

## Where it stands

Measured with Rhai 1.27.0, on the connectors and the example in this repository:

- **The checks found what was not looked for.** A connector that takes "could not find out" for
  "is not there" is caught with no test written for it. On their first use, the generated runs
  found two mistakes in this repository's own code: the clock counted as state a script leaves
  behind, and constants counted as nodes to execute.
- **Changed conditions find what coverage does not.** Worlds at noon, 23:00 and 3:00 run every
  part of `hour >= 22 || hour < 6`. Yet `>= 22` and `< 6` stay untested until worlds at 22:00 and
  6:00 are added.
- **The model agrees with the real tool in the steps compared.** The zfs model gives the same exit
  code, stdout and stderr as a real zfs in a VM in all 51 of 51 fixed steps, error replies
  included. That is evidence for those steps, not for every state.
- **The real tool found what the model could not.** zfs gives the same answer for a missing
  dataset and for a pool that is not imported. The connector now requires the parent to exist, and
  it stops at a read when the pool is gone.
- **Review found what neither did:** the two model mistakes above.
- **The example has 899 runs over two worlds**, faults while recovering included, and takes under
  a second in a release build.

Not done, or known to be weak:

- **The worlds are chosen by hand**, by the author of the script. A check says nothing about a
  world nobody gave.
- **Two faults at most, within one function invocation.** Three in a row, a failure that persists
  and a failure in the next function invocation are not generated.
- **A subject is only as right as the connector names it.** A connector that gives two things the
  same subject, or reads the wrong thing under the right one, is not caught.
- **A partial change is generated only where a model has one.**
- **No fault gives a valid but wrong answer**: a stale value, a success with no effect, a change
  that lands later.
- **Changed conditions are operators only.** Arithmetic, string comparisons by function and loop
  bounds are not changed.
- **A model is held to its tool by fixed steps.** Random sequences of commands, which the property
  tests already run against the model, are not run against the real tool.
- **The zfs connector creates and sets, nothing more.** It does not destroy or format. On a dataset
  that exists it sets the properties it is given, whoever created the dataset.
- **A timeout does not bound the return time.** The backend sends SIGKILL to the process group and
  waits for the child; a process that does not end on SIGKILL keeps rhaitool waiting.
- **A timeout reaches the process group, not further.** A descendant that moved to another
  session survives; only a cgroup holds those. The same goes for commands left running when
  rhaitool itself is killed.
- **A file read has no deadline.**
- **A command line in the witness is its argv joined with spaces.** An argument with a space, a
  quote or nothing in it is not shown unambiguously.
- **Every failure exits 1.** The code is in the message on stderr, not in the exit status.
- **Pipelines between processes** (`a | b` with pipefail semantics) have no primitive yet.
- A wrong argument *type* is still found only when the function invocation is reached.
- The discarded-answer check also refuses a reading function's answer used as the value of a block.
- Coverage stands on Rhai's debugger interface, which Rhai marks as volatile.
- `lib.buildScript` does not pin the programs a connector calls; they come from `PATH`.
- Budgets are constants in the connectors.

## Reference

### Use

```
rhaitool run [-v] <script>                       run it against the system
rhaitool check <script> --world <world.json>...  the generated tests; the witness on stdout
rhaitool man <function>                          a function's page: its promise and witness
rhaitool man --for <script>                      the pages of every function a script calls
rhaitool man --all                               every page
rhaitool verify <connector> <target>             a connector's model against the real tool
```

What each function promises is its doc comment, with examples that run as tests.
`lib.buildScript` turns a script into a program. Its build fails when `check` does, and the witness
and the pages of the functions it calls are installed beside it. `nix develop` is the shell,
`nix flake check` the gate.

### Errors

Every failure has one shape: a code and a message, with the script position where it surfaced.

```
zfs_volumes.rhai:3:6: not_found: zfs create tank/volume: its parent tank does not exist
```

| code | when |
|---|---|
| `compile` | the script does not pass the compile-time checks |
| `script` | the script itself failed: a `throw`, a missing property, a type, the operation limit |
| `invalid_argument` | a connector refused an argument before issuing any effect |
| `not_found` | something the operation needs is not there |
| `denied` | the system or the tool said the caller may not |
| `timeout` | the effect did not end within its deadline |
| `interrupted` | the effect was ended by a signal |
| `invalid_answer` | the effect ended and its answer is not one the connector can read |
| `refused` | the tool ran and said no |
| `failed` | the effect could not be made or completed for another reason |

A script cannot catch an error or branch on its code. The codes are for the checks, the witness
and whatever reads the log.

### Layout

| path | what it is |
|---|---|
| `core/` | the engine, the effect boundary, the in-memory backend, `check`, the witness, manual pages |
| `cli/` | the `rhaitool` binary: the real backend and the list of connectors it is built with |
| `connectors/<name>/` | one crate per tool: its documented functions, model, verify steps, Rust and VM tests |
| `examples/` | scripts that use several connectors, and their worlds |
