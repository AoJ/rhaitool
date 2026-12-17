# Witness: volumes.rhai

**PASS**

| | |
|---|---|
| worlds | 2 |
| runs | 256 |
| faults injected | 126 |
| violations | 0 |
| script nodes executed | 35 of 35 |

## What the script calls

| connector | function | at line |
|---|---|---|
| json | read | 1 |
| zfs | ensure_dataset | 3, 8 |
| zfs | ensure_property | 10 |

## volumes.world.json

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| json | read | 1 |
| zfs | read | 7 |
| zfs | mutate | 3 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `read /etc/storage.json` | held | held | held | held | – | held | held |
| 2 | 3 | read | `zfs list -H -o name tank/volume` | held | held | held | held | held | held | held |
| 3 | 3 | read | `zfs get -Hp -o value mountpoint tank/volume` | held | held | held | held | held | held | held |
| 4 | 8 | read | `zfs list -H -o name tank/volume/photos` | held | held | held | held | held | held | held |
| 5 | 8 | read | `zfs list -H -o name tank/volume` | held | held | held | held | held | held | held |
| 6 | 8 | mutate | `zfs create -o mountpoint=/srv/photos tank/volume/photos` | held | – | – | held | held | held | held |
| 7 | 10 | read | `zfs get -Hp -o value quota tank/volume/photos` | held | held | held | held | held | held | held |
| 8 | 10 | mutate | `zfs set quota=200G tank/volume/photos` | held | – | – | held | held | held | held |
| 9 | 8 | read | `zfs list -H -o name tank/volume/scratch` | held | held | held | held | held | held | held |
| 10 | 8 | read | `zfs get -Hp -o value mountpoint tank/volume/scratch` | held | held | held | held | held | held | held |
| 11 | 8 | mutate | `zfs set mountpoint=/srv/scratch tank/volume/scratch` | held | – | – | held | held | held | held |

## volumes.fresh.world.json

The run without faults succeeded, and a second run changed nothing.

| connector | kind | calls |
|---|---|---|
| json | read | 1 |
| zfs | read | 5 |
| zfs | mutate | 3 |

| # | line | kind | call | permission denied | empty output | garbled output | timeout | unexpected status | failure | interrupted |
|---|---|---|---|---|---|---|---|---|---|---|
| 1 | 1 | read | `read /etc/storage.json` | held | held | held | held | – | held | held |
| 2 | 3 | read | `zfs list -H -o name tank/volume` | held | held | held | held | held | held | held |
| 3 | 3 | read | `zfs list -H -o name tank` | held | held | held | held | held | held | held |
| 4 | 3 | mutate | `zfs create -o mountpoint=none tank/volume` | held | – | – | held | held | held | held |
| 5 | 8 | read | `zfs list -H -o name tank/volume/photos` | held | held | held | held | held | held | held |
| 6 | 8 | read | `zfs list -H -o name tank/volume` | held | held | held | held | held | held | held |
| 7 | 8 | mutate | `zfs create -o mountpoint=/srv/photos tank/volume/photos` | held | – | – | held | held | held | held |
| 8 | 10 | read | `zfs get -Hp -o value quota tank/volume/photos` | held | held | held | held | held | held | held |
| 9 | 10 | mutate | `zfs set quota=200G tank/volume/photos` | held | – | – | held | held | held | held |

## What a cell means

`held`: with that fault in place of the call's answer, the script failed, made no mutating call after a failed read, and the next run without faults succeeded and ended in the same state as a run that never saw the fault. `–`: the fault does not apply to the call.
