{
  pkgs,
  arkModule,
  ...
}:
pkgs.testers.runNixOSTest {
  name = "ark-web-control";
  nodes.machine = {lib, ...}: let
    fake = name: port: {
      unitConfig.StartLimitBurst = lib.mkForce 50;
      serviceConfig = {
        User = lib.mkForce "root";
        Group = lib.mkForce "root";
        WorkingDirectory = lib.mkForce "/tmp";
        ExecStart = lib.mkForce (pkgs.writeShellScript "fake-${name}" ''
          sleep 2
          echo 'ServerAdminPassword=fixture-secret'
          ${pkgs.systemd}/bin/systemd-notify --ready --status="Live: fixture advertising"
          exec ${pkgs.nodejs}/bin/node ${../../tests/fixtures/rcon.mjs} ${toString port}
        '');
        ExecStop = lib.mkForce (pkgs.writeShellScript "stop-${name}" ''
          sleep 2
          test ! -f /run/ark-test/fail-stop
        '');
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
    virtualisation.memorySize = 1536;
    environment.systemPackages = [pkgs.nodejs pkgs.curl];
    users.users.operator = {isNormalUser = true;};
    systemd.tmpfiles.rules = ["d /run/ark-test 0755 root root -" "f /var/lib/ark/admin-password 0600 root root - fixture"];
    systemd.timers = lib.genAttrs ["ark-update-check" "ark-snapshot-astraeos" "ark-snapshot-island" "ark-snapshot-valguero"] (_: {wantedBy = lib.mkForce [];});
    systemd.services = lib.mkMerge [
      {
        ark-storage.serviceConfig.ExecStart = lib.mkForce "${pkgs.coreutils}/bin/true";
        ark-update.serviceConfig.ExecStart = lib.mkForce (pkgs.writeShellScript "fake-update" "test ! -f /run/ark-test/fail-update");
        ark-update-check.serviceConfig.ExecStart = lib.mkForce (pkgs.writeShellScript "fake-check" "sleep 1");
        ark-astraeos = fake "astraeos" 27026;
        ark-island = fake "island" 27027;
        ark-valguero = fake "valguero" 27028;
      }
      (lib.genAttrs ["ark-mount-astraeos" "ark-mount-island" "ark-mount-valguero"] (_: {serviceConfig.ExecStart = lib.mkForce "${pkgs.coreutils}/bin/true";}))
      (lib.genAttrs ["ark-save-astraeos" "ark-save-island" "ark-save-valguero"] (_: {serviceConfig.ExecStart = lib.mkForce (pkgs.writeShellScript "fake-save" "sleep 1");}))
    ];
  };
  testScript = ''
    start_all()
    machine.wait_for_unit("ark.target")
    machine.wait_for_unit("ark-web.service")
    machine.wait_until_succeeds("curl -sf http://127.0.0.1:8080/api/v1/status | ${pkgs.jq}/bin/jq -e 'all(.maps[]; .readiness == \"ready\" and .players.count == 0)'")
    with subtest("dedicated HTTP identity and private local broker"):
        assert machine.succeed("systemctl show ark-web -p User --value").strip() == "ark-web"
        machine.succeed("test $(stat -c %a /run/ark-control/control.sock) = 660; test $(stat -c %a /var/lib/ark-control) = 700")
        machine.fail("su -s /bin/sh operator -c 'curl --unix-socket /run/ark-control/control.sock http://local/'")
        machine.fail("su -s /bin/sh ark-web -c 'cat /var/lib/ark/admin-password'")
    with subtest("HTTP operations, confirmations, idempotency, failures and restart recovery"):
        machine.succeed("node ${../../tests/fixtures/web-control.mjs}")
    with subtest("all frontend assets are locally served"):
        for asset in ["", "main.js", "bootstrap.js", "style.css"]:
            machine.succeed(f"curl -sf http://127.0.0.1:8080/{asset} >/dev/null")
  '';
}
