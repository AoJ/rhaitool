# zfs::ensure_dataset

`zfs::ensure_dataset(dataset, #{ property: value, ... })`

When it returns, the dataset exists with these properties. A missing dataset is created with them in one command, never with defaults first; an existing one has a property set only where it differs. The parent has to exist: nothing is created in passing, and a pool that is gone is `not_found`, not a dataset to create. When the create fails or times out, the dataset is read again and finished if it is there.

## a dataset that is not there

```rhai
zfs::ensure_dataset("tank/a", #{ mountpoint: "/srv/a", quota: "1G" });
```

World:

```json
{ "zfs": { "tank": {} } }
```

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| zfs | read | 2 |
| zfs | mutate | 1 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted | applied, then failed | applied, then timed out |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `zfs list -H -o name tank/a` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 2 | 1 | read | `zfs list -H -o name tank` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 3 | 1 | mutate | `zfs create -o mountpoint=/srv/a -o quota=1G tank/a` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |

## a dataset that is there, with one property different

```rhai
zfs::ensure_dataset("tank/a", #{ mountpoint: "/srv/a", quota: "1G" });
```

World:

```json
{ "zfs": { "tank": {}, "tank/a": { "mountpoint": "/srv/a", "quota": "2G" } } }
```

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| zfs | read | 3 |
| zfs | mutate | 1 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted | applied, then failed | applied, then timed out |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `zfs list -H -o name tank/a` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 2 | 1 | read | `zfs get -Hp -o value mountpoint tank/a` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 3 | 1 | read | `zfs get -Hp -o value quota tank/a` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 4 | 1 | mutate | `zfs set quota=1G tank/a` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |

## a parent that is not there

```rhai
zfs::ensure_dataset("tank/a/b", #{});
```

World:

```json
{ "zfs": { "tank": {} } }
```

It fails with `1:6: not_found: zfs create tank/a/b: its parent tank/a does not exist`, after:

| # | kind | call |
|---|---|---|
| 1 | read | `zfs list -H -o name tank/a/b` |
| 2 | read | `zfs list -H -o name tank/a` |

## a pool that is gone

```rhai
zfs::ensure_dataset("tank/a", #{});
```

World:

```json
{}
```

It fails with `1:6: not_found: zfs create tank/a: its parent tank does not exist`, after:

| # | kind | call |
|---|---|---|
| 1 | read | `zfs list -H -o name tank/a` |
| 2 | read | `zfs list -H -o name tank` |

## What a cell means

A code: with that fault in place of the call's answer, the script failed with that code, which is the code the fault calls for; it made no mutating call after a failed read; and the next run without faults succeeded and ended in the same state as a run that never saw the fault. `recovered`: the script succeeded in spite of the fault, after reading again what the call left behind, in the state a run without the fault ends in. `**BROKEN**`: one of these did not hold, see Violations. `–`: the fault does not apply to the call. A fault that applies to no call of a world has no column.

Faults: the call does not run and the answer is permission denied, empty output, garbled output, a timeout, an unexpected exit status, a failure, or the script being interrupted; or the call takes effect and then fails or times out; or it takes part of its effect and fails, where the program's model has a partial effect.

Conditions changed: each comparison, `&&`, `||`, `!` and boolean constant of the script is changed in turn, and the changed script is run without faults in every world. The world named is the first in which it called, printed, failed or left something differently. `**BROKEN**`: no world did, so nothing tests that condition.
