# rhaitool against a real zfs: the model's answers compared with zfs's own, and the example
# script run for real, twice, as root and as a user who may not change the pool.
{ pkgs, rhaitool }:
pkgs.testers.runNixOSTest {
  name = "rhaitool-zfs";

  nodes.machine = {
    boot.supportedFilesystems = [ "zfs" ];
    networking.hostId = "8425e349";
    virtualisation.emptyDiskImages = [ 1024 ];
    environment.systemPackages = [ rhaitool ];
    environment.etc."storage.json".text = builtins.toJSON {
      parent = "tank/volume";
      volumes = [
        {
          name = "photos";
          mountpoint = "/srv/photos";
          quota = "200G";
        }
        {
          name = "scratch";
          mountpoint = "/srv/scratch";
          quota = null;
        }
      ];
    };
    users.users.alice.isNormalUser = true;
  };

  testScript = ''
    script = "${../examples/volumes.rhai}"
    machine.wait_for_unit("multi-user.target")
    machine.succeed("zpool create tank /dev/vdb")

    with subtest("the model answers as zfs does"):
        status, table = machine.execute("rhaitool conformance zfs tank 2>&1")
        print(table)
        machine.succeed("zfs destroy -r tank/conformance")

    with subtest("what zfs says to a user who may not"):
        for command in [
            "zfs list -H -o name tank",
            "zfs list -H -o name tank/nothing",
            "zfs get -Hp -o value quota tank",
            "zfs create -o mountpoint=none tank/alice",
            "zfs set quota=1G tank",
        ]:
            status, out = machine.execute(f"su alice -c 'LC_ALL=C {command}' 2>&1")
            print(f"AS-USER | {command} | exit {status} | {out.strip()!r}")

    with subtest("a user who may not change the pool gets an error and changes nothing"):
        status, out = machine.execute(f"su alice -c 'rhaitool run -v {script}' 2>&1")
        print(out)
        assert status != 0, "the script reported success"
        assert ": denied: zfs create tank/volume" in out, out
        machine.fail("zfs list tank/volume")

    with subtest("the first run makes the volumes"):
        print(machine.succeed(f"rhaitool run -v {script} 2>&1"))
        state = machine.succeed("zfs get -Hp -o name,property,value mountpoint,quota,mounted -r tank")
        print(state)
        assert "tank/volume\tmountpoint\tnone" in state, state
        assert "tank/volume/photos\tmountpoint\t/srv/photos" in state, state
        assert "tank/volume/photos\tquota\t214748364800" in state, state
        assert "tank/volume/photos\tmounted\tyes" in state, state
        assert "tank/volume/scratch\tquota\t0" in state, state
        machine.fail("test -e /tank/volume")

    with subtest("the second run changes nothing"):
        run_log = machine.succeed(f"rhaitool run -v {script} 2>&1")
        print(run_log)
        assert "mutate" not in run_log, run_log

    with subtest("a volume in use keeps its mountpoint untouched"):
        machine.succeed("touch /srv/photos/held")
        machine.succeed("systemd-run --unit=holder --working-directory=/srv/photos sleep infinity")
        run_log = machine.succeed(f"rhaitool run -v {script} 2>&1")
        assert "mutate" not in run_log, run_log
        machine.succeed("test -e /srv/photos/held")

    with subtest("a pool that is gone is an error, not a dataset to create"):
        machine.succeed("systemctl stop holder; zpool export tank")
        status, out = machine.execute(f"rhaitool run -v {script} 2>&1")
        print(out)
        assert status != 0, "the script reported success"
        assert "not_found: zfs create tank/volume: its parent tank does not exist" in out, out
        assert "mutate" not in out, out

    assert "| DIFFERENT |" not in table and "| NO MODEL |" not in table, "the model differs from zfs"
  '';
}
