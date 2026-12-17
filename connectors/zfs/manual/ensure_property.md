# zfs::ensure_property

`zfs::ensure_property(dataset, property, value)`

When it returns, the property has the value, compared as zfs gives it back (`200G` is `214748364800`). `zfs set` runs only on a difference; when it fails or times out, the property is read again and the value it has decides. A size zfs would round (`1.5G`, `1GB`) is refused before any call.

## a property that differs

```rhai
zfs::ensure_property("tank/a", "quota", "200G");
```

World:

```json
{ "zfs": { "tank": {}, "tank/a": {} } }
```

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| zfs | read | 1 |
| zfs | mutate | 1 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted | applied, then failed | applied, then timed out |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `zfs get -Hp -o value quota tank/a` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 2 | 1 | mutate | `zfs set quota=200G tank/a` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |

## a property that has the value, written another way

```rhai
zfs::ensure_property("tank/a", "quota", "200G");
```

World:

```json
{ "zfs": { "tank": {}, "tank/a": { "quota": "214748364800" } } }
```

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| zfs | read | 1 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `zfs get -Hp -o value quota tank/a` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted |

## a size zfs would round

```rhai
zfs::ensure_property("tank/a", "quota", "1.5G");
```

World:

```json
{ "zfs": { "tank": {}, "tank/a": {} } }
```

It fails with `1:6: invalid_argument: "1.5G" is not a size for quota: digits and one of K M G T P E, or none`, after:

| # | kind | call |
|---|---|---|

## What a cell means

A code: with that fault in place of the call's answer, the script failed with that code, which is the code the fault calls for; it made no mutating call after a failed read; and the next run without faults succeeded and ended in the same state as a run that never saw the fault. `recovered`: the script succeeded in spite of the fault, after reading again what the call left behind, in the state a run without the fault ends in. `**BROKEN**`: one of these did not hold, see Violations. `–`: the fault does not apply to the call. A fault that applies to no call of a world has no column.

Faults: the call does not run and the answer is permission denied, empty output, garbled output, a timeout, an unexpected exit status, a failure, or the script being interrupted; or the call takes effect and then fails or times out; or it takes part of its effect and fails, where the program's model has a partial effect.

Conditions changed: each comparison, `&&`, `||`, `!` and boolean constant of the script is changed in turn, and the changed script is run without faults in every world. The world named is the first in which it called, printed, failed or left something differently. `**BROKEN**`: no world did, so nothing tests that condition.
