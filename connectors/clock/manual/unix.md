# clock::unix

`clock::unix() -> int`

The backend's time in seconds since the Unix epoch. In a check it is the world's `clock`, so a script that branches on it is checked with worlds at the times that matter.

## the world's clock

```rhai
print(clock::unix());
```

World:

```json
{ "clock": 1800000000 }
```

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| clock | read | 1 |

| # | line | kind | call |  |
|---|---|---|---|
| 1 | 1 | read | `clock` |  |

## What a cell means

A code: with that fault in place of the call's answer, the script failed with that code, which is the code the fault calls for; it made no mutating call after a failed read; and the next run without faults succeeded and ended in the same state as a run that never saw the fault. `recovered`: the script succeeded in spite of the fault, after reading again what the call left behind, in the state a run without the fault ends in. `**BROKEN**`: one of these did not hold, see Violations. `–`: the fault does not apply to the call. A fault that applies to no call of a world has no column.

Faults: the call does not run and the answer is permission denied, empty output, garbled output, a timeout, an unexpected exit status, a failure, or the script being interrupted; or the call takes effect and then fails or times out; or it takes part of its effect and fails, where the program's model has a partial effect.

Conditions changed: each comparison, `&&`, `||`, `!` and boolean constant of the script is changed in turn, and the changed script is run without faults in every world. The world named is the first in which it called, printed, failed or left something differently. `**BROKEN**`: no world did, so nothing tests that condition.
