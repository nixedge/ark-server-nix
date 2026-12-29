{
  pkgs,
  arkModule,
  ...
}:
pkgs.testers.runNixOSTest {
  name = "ark-zfs-snapshots";
  nodes.machine = {lib, ...}: let
    fake = name: {
      serviceConfig = {
        User = lib.mkForce "root";
        Group = lib.mkForce "root";
        Type = lib.mkForce "simple";
        WorkingDirectory = lib.mkForce "/tmp";
        ExecStart = lib.mkForce (pkgs.writeShellScript "fake-${name}" ''
          # Exercise the same preflight as the real supervisor.
          test ! -e /var/lib/ark-snapshot-guards/${name}/maintenance
          exec sleep infinity
        '');
        ExecStop = lib.mkForce "${pkgs.coreutils}/bin/true";
      };
    };
  in {
    imports = [arkModule];
    services.ark = {
      enable = true;
      datasetRoot = "tank/ark";
      web.enable = true;
    };
    system.stateVersion = "26.05";
    environment.systemPackages = [pkgs.nodejs pkgs.curl];
    virtualisation.memorySize = 2048;
    virtualisation.emptyDiskImages = [2048];
    boot.supportedFilesystems = ["zfs"];
    boot.zfs.forceImportRoot = false;
    boot.zfs.extraPools = ["tank"];
    boot.zfs.devNodes = "/dev";
    networking.hostId = "a8c04217";
    users.users.operator = {
      isNormalUser = true;
      uid = 10016;
    };
    services.arkSnapshots.maps = lib.genAttrs ["astraeos" "valguero" "island"] (name: {
      dataset = lib.mkForce "tank/ark/${name}";
      path = lib.mkForce "/srv/ark/${name}";
      world = lib.mkForce "world.ark";
    });
    systemd.targets.ark.wantedBy = lib.mkForce [];
    systemd.timers = lib.genAttrs ["ark-update-check" "ark-snapshot-astraeos" "ark-snapshot-valguero" "ark-snapshot-island"] (_: {wantedBy = lib.mkForce [];});
    systemd.services = {
      ark-storage.serviceConfig.ExecStart = lib.mkForce "${pkgs.coreutils}/bin/true";
      ark-astraeos = fake "astraeos";
      ark-valguero = fake "valguero";
      ark-island = fake "island";
      ark-update.serviceConfig = {
        User = lib.mkForce "root";
        Group = lib.mkForce "root";
        ExecStart = lib.mkForce "${pkgs.coreutils}/bin/true";
      };
    };
  };
  nodes.bootstrap = {lib, ...}: {
    imports = [arkModule];
    system.stateVersion = "26.05";
    virtualisation.memorySize = 1536;
    virtualisation.emptyDiskImages = [2048];
    boot.supportedFilesystems = ["zfs"];
    boot.zfs.forceImportRoot = false;
    networking.hostId = "a8c04218";
    services.ark = {
      enable = true;
      maps = ["scorched-earth"];
      serverDir = "/srv/fresh/server";
      datasetRoot = "fresh/ark";
      autoStart = false;
    };
    systemd.timers = lib.genAttrs ["ark-update-check" "ark-snapshot-scorched-earth"] (_: {wantedBy = lib.mkForce [];});
    systemd.services.ark-update.serviceConfig.ExecStart = lib.mkForce (pkgs.writeShellScript "fake-fresh-download" ''
      mkdir -p /srv/fresh/server/ShooterGame/Binaries/Win64
      touch /srv/fresh/server/ShooterGame/Binaries/Win64/ArkAscendedServer.exe
    '');
    systemd.services.ark-scorched-earth.serviceConfig = {
      ExecStart = lib.mkForce (pkgs.writeShellScript "fake-fresh-map" ''
        echo world > /srv/fresh/server/ShooterGame/Saved/ArkServer/ScorchedEarth_WP/ScorchedEarth_WP.ark
        ${pkgs.systemd}/bin/systemd-notify --ready --status="Live: test map"
        exec sleep infinity
      '');
      ExecStop = lib.mkForce "${pkgs.coreutils}/bin/true";
    };
  };
  testScript = ''
    machine.start(allow_reboot=True)
    machine.wait_for_unit("multi-user.target")
    machine.succeed("zpool create -m none tank /dev/vdb")
    machine.succeed("mkdir -p /srv/ark/{astraeos,valguero,island}; echo original > /srv/ark/astraeos/world.ark; echo profile > /srv/ark/astraeos/player.arkprofile; chmod 640 /srv/ark/astraeos/player.arkprofile; chown -R operator:users /srv/ark")
    machine.succeed("echo valguero > /srv/ark/valguero/world.ark; echo island > /srv/ark/island/world.ark")
    machine.succeed("systemctl start ark-valguero ark-island")

    with subtest("migrate preserves originals and ownership, isolates maps"):
        machine.succeed("arkctl snapshots migrate astraeos --confirm-stop")
        machine.succeed("findmnt -rn -M /srv/ark/astraeos -o SOURCE | grep -x tank/ark/astraeos")
        machine.succeed("cmp /srv/ark/astraeos/world.ark /srv/ark/astraeos.pre-zfs/world.ark; test $(stat -c %u /srv/ark/astraeos/player.arkprofile) = 10016; test $(stat -c %a /srv/ark/astraeos/player.arkprofile) = 640")
        machine.succeed("systemctl is-active --quiet ark-valguero ark-island")
        machine.fail("arkctl snapshots migrate astraeos --confirm-stop")

    with subtest("scheduled snapshots, pruning only owned tiers"):
        machine.succeed("zfs snapshot tank/ark/astraeos@manual_keep")
        machine.succeed("systemctl start ark-snapshot-astraeos")
        names = machine.succeed("arkctl snapshots list astraeos")
        assert "_frequently" in names and "_hourly" in names and "_daily" in names and "_monthly" in names, names
        assert "manual_keep" in names and "arkctl_migration_" in names, names
        before = names
        machine.succeed("systemctl start ark-snapshot-astraeos")
        assert machine.succeed("arkctl snapshots list astraeos") == before
        machine.succeed("for n in $(seq -w 0 59); do zfs snapshot tank/ark/astraeos@autosnap_2000-01-01_00:$n:00_frequently; done; date -s '+11 hours'")
        machine.succeed("systemctl start ark-snapshot-astraeos")
        names = machine.succeed("arkctl snapshots list astraeos")
        assert names.count("_frequently") == 60, names
        assert "manual_keep" in names and "arkctl_migration_" in names, names

    with subtest("restore retains newer snapshots and creates a safety point"):
        machine.succeed("zfs snapshot tank/ark/astraeos@old_world; echo changed > /srv/ark/astraeos/world.ark; echo extra > /srv/ark/astraeos/extra; zfs snapshot tank/ark/astraeos@new_world")
        machine.wait_for_unit("ark-web.service")
        machine.wait_until_succeeds("curl -sf http://127.0.0.1:8080/api/v1/status >/dev/null")
        machine.succeed("node ${../../tests/fixtures/web-control.mjs} zfs")
        machine.succeed("grep -x original /srv/ark/astraeos/world.ark; test ! -e /srv/ark/astraeos/extra; test ! -e /var/lib/ark-snapshot-guards/astraeos/maintenance")
        names = machine.succeed("arkctl snapshots list astraeos")
        assert "old_world" in names and "new_world" in names and "arkctl_before_restore_" in names
        machine.succeed("systemctl is-active --quiet ark-valguero ark-island")
        machine.fail("systemctl is-active --quiet ark-astraeos")

    with subtest("failed SaveWorld prevents a due snapshot"):
        machine.succeed("zfs list -Ht snapshot -o name -d 1 tank/ark/astraeos | grep _frequently | xargs -n1 zfs destroy; systemctl start ark-astraeos")
        machine.fail("systemctl start ark-snapshot-astraeos")
        assert "_frequently" not in machine.succeed("arkctl snapshots list astraeos")
        machine.succeed("systemctl stop ark-astraeos")

    with subtest("invalid or incomplete restore never starts the map"):
        machine.succeed("echo ../bad > /var/lib/ark-snapshots/astraeos/restore-request")
        machine.fail("systemctl start ark-restore-astraeos")
        machine.succeed("zfs snapshot tank/ark/astraeos@missing_world; zfs destroy tank/ark/astraeos@missing_world")
        machine.succeed("echo missing_world > /var/lib/ark-snapshots/astraeos/restore-request")
        machine.fail("systemctl start ark-restore-astraeos")
        machine.fail("systemctl is-active --quiet ark-astraeos")
        machine.succeed("systemctl is-active --quiet ark-valguero ark-island")

    with subtest("mount check refuses to hide files after reboot"):
        machine.succeed("umount /srv/ark/astraeos; echo refuse > /srv/ark/astraeos/underlying")
        machine.fail("arkctl snapshots mount astraeos")
        assert "expected tank/ark/astraeos mounted" in machine.fail("arkctl supervise astraeos 2>&1")
        machine.succeed("unlink /srv/ark/astraeos/underlying; arkctl snapshots mount astraeos")
        machine.succeed("grep -x original /srv/ark/astraeos/world.ark")

    with subtest("persistent mount works after reboot"):
        machine.reboot()
        machine.wait_for_unit("multi-user.target")
        machine.succeed("systemctl start ark-mount-astraeos; findmnt -rn -M /srv/ark/astraeos -o SOURCE | grep -x tank/ark/astraeos")
        machine.succeed("grep -x original /srv/ark/astraeos/world.ark")

    with subtest("failed restore leaves maintenance guard visible to operator"):
        machine.succeed("mv /srv/ark/astraeos/world.ark /srv/ark/astraeos/world.tmp; zfs snapshot tank/ark/astraeos@broken; mv /srv/ark/astraeos/world.tmp /srv/ark/astraeos/world.ark")
        machine.wait_for_unit("ark-web.service")
        machine.wait_until_succeeds("curl -sf http://127.0.0.1:8080/api/v1/status >/dev/null")
        machine.succeed("node ${../../tests/fixtures/web-control.mjs} zfs-failure")
        machine.succeed("test -e /var/lib/ark-snapshot-guards/astraeos/maintenance")
        assert "map is in snapshot maintenance" in machine.fail("su -s /bin/sh operator -c 'arkctl supervise astraeos' 2>&1")
        machine.fail("systemctl start ark-upgrade")

    with subtest("fresh deployment bootstraps another catalog map without a custom script"):
        bootstrap.start()
        bootstrap.wait_for_unit("multi-user.target")
        bootstrap.succeed("zpool create -m none fresh /dev/vdb; systemctl start ark.target")
        bootstrap.wait_for_unit("ark-scorched-earth.service")
        bootstrap.succeed("test $(systemctl show ark-scorched-earth -p User --value) = ark; test $(stat -c %a /var/lib/ark/admin-password) = 600")
        bootstrap.succeed("test ! -e /srv/fresh/server/start.sh; grep -x world /srv/fresh/server/ShooterGame/Saved/ArkServer/ScorchedEarth_WP/ScorchedEarth_WP.ark")
        bootstrap.succeed("findmnt -rn -M /srv/fresh/server -o SOURCE | grep -x fresh/ark/server; findmnt -rn -M /srv/fresh/server/ShooterGame/Saved/ArkServer/ScorchedEarth_WP -o SOURCE | grep -x fresh/ark/scorched-earth")
        bootstrap.succeed("cp /var/lib/ark/admin-password /tmp/admin-before; systemctl stop ark.target; systemctl restart ark-storage; cmp /tmp/admin-before /var/lib/ark/admin-password")
  '';
}
