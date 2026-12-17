# Witness: zfs_volumes.rhai

**PASS**

| | |
|---|---|
| worlds | 2 |
| runs | 283 |
| faults injected | 138 |
| violations | 0 |
| script nodes executed | 35 of 35 |
| conditions changed and told apart | 1 of 1 |

## What the script calls

| connector | function | at line |
|---|---|---|
| json | read | 1 |
| zfs | ensure_dataset | 3, 8 |
| zfs | ensure_property | 10 |

## zfs_volumes.world.json

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| json | read | 1 |
| zfs | read | 7 |
| zfs | mutate | 3 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted | applied, then failed | applied, then timed out |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `read /etc/storage.json` | denied | invalid_answer | invalid_answer | timeout | – | failed | interrupted | – | – |
| 2 | 3 | read | `zfs list -H -o name tank/volume` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 3 | 3 | read | `zfs get -Hp -o value mountpoint tank/volume` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 4 | 8 | read | `zfs list -H -o name tank/volume/photos` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 5 | 8 | read | `zfs list -H -o name tank/volume` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 6 | 8 | mutate | `zfs create -o mountpoint=/srv/photos tank/volume/photos` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |
| 7 | 10 | read | `zfs get -Hp -o value quota tank/volume/photos` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 8 | 10 | mutate | `zfs set quota=200G tank/volume/photos` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |
| 9 | 8 | read | `zfs list -H -o name tank/volume/scratch` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 10 | 8 | read | `zfs get -Hp -o value mountpoint tank/volume/scratch` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 11 | 8 | mutate | `zfs set mountpoint=/srv/scratch tank/volume/scratch` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |

## zfs_volumes.fresh.world.json

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| json | read | 1 |
| zfs | read | 5 |
| zfs | mutate | 3 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted | applied, then failed | applied, then timed out |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `read /etc/storage.json` | denied | invalid_answer | invalid_answer | timeout | – | failed | interrupted | – | – |
| 2 | 3 | read | `zfs list -H -o name tank/volume` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 3 | 3 | read | `zfs list -H -o name tank` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 4 | 3 | mutate | `zfs create -o mountpoint=none tank/volume` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |
| 5 | 8 | read | `zfs list -H -o name tank/volume/photos` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 6 | 8 | read | `zfs list -H -o name tank/volume` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 7 | 8 | mutate | `zfs create -o mountpoint=/srv/photos tank/volume/photos` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |
| 8 | 10 | read | `zfs get -Hp -o value quota tank/volume/photos` | denied | invalid_answer | invalid_answer | timeout | refused | refused | interrupted | – | – |
| 9 | 10 | mutate | `zfs set quota=200G tank/volume/photos` | denied | – | – | timeout | refused | refused | interrupted | recovered | recovered |

## Conditions changed

| line:column | source | change | told apart by |
|---|---|---|---|
| 9:21 | `if volume.quota != () {` | `!=` → `==` | zfs_volumes.world.json |

## What a cell means

A code: with that fault in place of the call's answer, the script failed with that code, which is the code the fault calls for; it made no mutating call after a failed read; and the next run without faults succeeded and ended in the same state as a run that never saw the fault. `recovered`: the script succeeded in spite of the fault, after reading again what the call left behind, in the state a run without the fault ends in. `**BROKEN**`: one of these did not hold, see Violations. `–`: the fault does not apply to the call. A fault that applies to no call of a world has no column.

Faults: the call does not run and the answer is permission denied, empty output, garbled output, a timeout, an unexpected exit status, a failure, or the script being interrupted; or the call takes effect and then fails or times out; or it takes part of its effect and fails, where the program's model has a partial effect.

Conditions changed: each comparison, `&&`, `||`, `!` and boolean constant of the script is changed in turn, and the changed script is run without faults in every world. The world named is the first in which it called, printed, failed or left something differently. `**BROKEN**`: no world did, so nothing tests that condition.
