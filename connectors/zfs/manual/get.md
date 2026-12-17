# zfs::get

`zfs::get(dataset, property) -> text`

The property as `zfs get -p` gives it: sizes in bytes, everything else as set or inherited.

## a size is given in bytes

```rhai
print(zfs::get("tank/a", "quota"));
```

World:

```json
{ "zfs": { "tank": {}, "tank/a": { "quota": "1G" } } }
```

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| zfs | read | 1 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `zfs get -Hp -o value quota tank/a` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted |

## an inherited mountpoint

```rhai
print(zfs::get("tank/a", "mountpoint"));
```

World:

```json
{ "zfs": { "tank": { "mountpoint": "/srv" }, "tank/a": {} } }
```

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| zfs | read | 1 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `zfs get -Hp -o value mountpoint tank/a` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted |

## What a cell means

A code: with that fault in place of the call's answer, the script failed with that code, which is the code the fault calls for; it made no mutating call after a failed read; and the next run without faults succeeded and ended in the same state as a run that never saw the fault. `recovered`: the script succeeded in spite of the fault, after reading again what the call left behind, in the state a run without the fault ends in. `**BROKEN**`: one of these did not hold, see Violations. `–`: the fault does not apply to the call. A fault that applies to no call of a world has no column.

Faults: the call does not run and the answer is permission denied, empty output, garbled output, a timeout, an unexpected exit status, a failure, or the script being interrupted; or the call takes effect and then fails or times out; or it takes part of its effect and fails, where the program's model has a partial effect.

Conditions changed: each comparison, `&&`, `||`, `!` and boolean constant of the script is changed in turn, and the changed script is run without faults in every world. The world named is the first in which it called, printed, failed or left something differently. `**BROKEN**`: no world did, so nothing tests that condition.
