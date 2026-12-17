# json::read

`json::read(path) -> map`

The JSON object in the file, as a map. A file that is not there is `not_found`; one that is not UTF-8 or not a JSON object is `invalid_answer`.

## a file with a JSON object

```rhai
let config = json::read("/etc/x.json"); print(config.name);
```

World:

```json
{ "files": { "/etc/x.json": { "name": "x" } } }
```

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| json | read | 1 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | failure | interrupted |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `read /etc/x.json` | denied | invalid_answer | invalid_answer | timeout | failed | interrupted |

## a file that is not there

```rhai
let config = json::read("/etc/x.json"); print(config.name);
```

World:

```json
{}
```

It fails with `1:20: not_found: read /etc/x.json: not found`, after:

| # | kind | call |
|---|---|---|
| 1 | read | `read /etc/x.json` |

## a file that is not JSON

```rhai
let config = json::read("/etc/x.json"); print(config.name);
```

World:

```json
{ "files": { "/etc/x.json": "name = x" } }
```

It fails with `1:20: invalid_answer: /etc/x.json: not a JSON object: Syntax error: Undefined variable: name (line 1, position 1)`, after:

| # | kind | call |
|---|---|---|
| 1 | read | `read /etc/x.json` |

## What a cell means

A code: with that fault in place of the call's answer, the script failed with that code, which is the code the fault calls for; it made no mutating call after a failed read; and the next run without faults succeeded and ended in the same state as a run that never saw the fault. `recovered`: the script succeeded in spite of the fault, after reading again what the call left behind, in the state a run without the fault ends in. `**BROKEN**`: one of these did not hold, see Violations. `–`: the fault does not apply to the call. A fault that applies to no call of a world has no column.

Faults: the call does not run and the answer is permission denied, empty output, garbled output, a timeout, an unexpected exit status, a failure, or the script being interrupted; or the call takes effect and then fails or times out; or it takes part of its effect and fails, where the program's model has a partial effect.

Conditions changed: each comparison, `&&`, `||`, `!` and boolean constant of the script is changed in turn, and the changed script is run without faults in every world. The world named is the first in which it called, printed, failed or left something differently. `**BROKEN**`: no world did, so nothing tests that condition.
