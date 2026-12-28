{
  pkgs,
  arkModule,
  ...
}:
pkgs.testers.runNixOSTest {
  name = "ark-lifecycle";
  nodes.machine = {lib, ...}: let
    event = kind: name: ''
      echo "${kind} ${name}" >> /run/ark-test/events
    '';
    fakeMap = name: {
      serviceConfig = {
        User = lib.mkForce "root";
        Group = lib.mkForce "root";
        WorkingDirectory = lib.mkForce "/tmp";
        ExecStart = lib.mkForce (pkgs.writeShellScript "fake-ark-${name}" ''
          ${event "START" name}
          sleep 1
          ${event "READY" name}
          ${pkgs.systemd}/bin/systemd-notify --ready --status="Live: test map"
          exec sleep infinity
        '');
        ExecStop = lib.mkForce (pkgs.writeShellScript "stop-fake-ark-${name}" ''
          ${event "STOP" name}
          sleep 2
          ${event "STOPPED" name}
        '');
      };
    };
  in {
    imports = [arkModule];
    services.ark = {
      enable = true;
      datasetRoot = "tank/ark";
    };
    system.stateVersion = "26.05";
    virtualisation.memorySize = 1024;
    systemd.tmpfiles.rules = ["d /run/ark-test 0755 root root -"];
    systemd.services = {
      ark-storage.serviceConfig.ExecStart = lib.mkForce "${pkgs.coreutils}/bin/true";
      ark-astraeos = fakeMap "astraeos";
      ark-valguero = fakeMap "valguero";
      ark-island = fakeMap "island";
      ark-update.serviceConfig = {
        User = lib.mkForce "root";
        Group = lib.mkForce "root";
        ExecStart = lib.mkForce (pkgs.writeShellScript "fake-ark-update" ''
          ${event "UPDATE" "server"}
          test ! -f /run/ark-test/fail-update
        '');
      };
    };
    systemd.timers.ark-update-check.wantedBy = lib.mkForce [];
  };
  testScript = ''
    start_all()
    machine.wait_for_unit("ark.target")
    for name in ["astraeos", "valguero", "island"]:
        machine.wait_for_unit(f"ark-{name}.service")
    events = machine.succeed("cat /run/ark-test/events").splitlines()
    assert events.index("READY astraeos") < events.index("START island")
    assert events.index("READY island") < events.index("START valguero")

    with subtest("upgrade stops concurrently and starts sequentially"):
        machine.succeed(": > /run/ark-test/events; systemctl start ark-upgrade.service")
        events = machine.succeed("cat /run/ark-test/events").splitlines()
        stops = [events.index(f"STOP {name}") for name in ["astraeos", "valguero", "island"]]
        stopped = [events.index(f"STOPPED {name}") for name in ["astraeos", "valguero", "island"]]
        assert max(stops) < min(stopped), events
        assert events.index("UPDATE server") > max(stopped), events
        assert events.index("READY astraeos") < events.index("START island"), events
        assert events.index("READY island") < events.index("START valguero"), events

    with subtest("stopping one map preserves the others"):
        machine.succeed("systemctl stop ark-valguero.service")
        machine.succeed("systemctl is-active --quiet ark-astraeos.service ark-island.service")
        machine.succeed("systemctl start ark-valguero.service")

    with subtest("failed update leaves all maps stopped"):
        machine.succeed(": > /run/ark-test/events; touch /run/ark-test/fail-update")
        machine.fail("systemctl start ark-upgrade.service")
        events = machine.succeed("cat /run/ark-test/events").splitlines()
        assert "UPDATE server" in events, events
        assert not any(line.startswith("START ") for line in events), events
        for name in ["astraeos", "valguero", "island"]:
            machine.fail(f"systemctl is-active --quiet ark-{name}.service")
  '';
}
