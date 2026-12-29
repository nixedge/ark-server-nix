{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.ark.web;
  address =
    if lib.hasInfix ":" cfg.listenAddress
    then "[${cfg.listenAddress}]"
    else cfg.listenAddress;
  listener = "${address}:${toString cfg.port}";
  socket = "/run/ark-control/control.sock";
  origins = lib.concatStringsSep " " cfg.allowedOrigins;
in {
  options.services.ark.web = {
    enable = lib.mkEnableOption "trusted-LAN Elm ARK controls without operator logins";
    package = lib.mkOption {
      type = lib.types.package;
      description = "Package containing ark-web and ark-control.";
    };
    assets = lib.mkOption {
      type = lib.types.path;
      description = "Compiled Elm frontend assets.";
    };
    listenAddress = lib.mkOption {
      type = lib.types.str;
      default = "127.0.0.1";
      description = "Bind address; choose an explicit LAN address to allow remote operators.";
    };
    port = lib.mkOption {
      type = lib.types.port;
      default = 8080;
    };
    allowedOrigins = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = ["http://${listener}"];
      description = "Exact browser origins (scheme, host and optional port); all clients reaching this listener can control ARK.";
    };
    openFirewall = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Open the web port on only firewallInterfaces.";
    };
    firewallInterfaces = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [];
      description = "Explicit LAN interfaces on which to allow web access.";
    };
  };
  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = config.services.ark.enable;
        message = "ARK web controls require services.ark.enable.";
      }
      {
        assertion = cfg.allowedOrigins != [] && !(builtins.elem cfg.listenAddress ["0.0.0.0" "::"] && builtins.elem "http://${listener}" cfg.allowedOrigins);
        message = "Specify reachable allowedOrigins when binding all addresses.";
      }
      {
        assertion = !cfg.openFirewall || cfg.firewallInterfaces != [];
        message = "ARK web openFirewall requires explicit LAN firewallInterfaces.";
      }
    ];
    users.groups.ark-web = {};
    users.users.ark-web = {
      isSystemUser = true;
      group = "ark-web";
    };
    networking.firewall.interfaces = lib.mkIf cfg.openFirewall (lib.genAttrs cfg.firewallInterfaces (_: {allowedTCPPorts = [cfg.port];}));
    systemd.services.ark-control = {
      description = "Local privileged ARK control broker";
      wantedBy = ["multi-user.target"];
      after = ["dbus.service"];
      path = [pkgs.coreutils pkgs.systemd pkgs.util-linux pkgs.zfs];
      environment.ARK_CONTROL_SOCKET = socket;
      script = ''
        export ARK_WEB_UID=$(id -u ark-web)
        exec ${cfg.package}/bin/ark-control
      '';
      serviceConfig = {
        User = "root";
        Group = "ark-web";
        RuntimeDirectory = "ark-control";
        RuntimeDirectoryMode = "0750";
        StateDirectory = "ark-control";
        StateDirectoryMode = "0700";
        UMask = "0077";
        Restart = "on-failure";
        RestartSec = 2;
        PrivateTmp = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        ReadWritePaths = ["/var/lib/ark-control" "/run/ark-control"];
        NoNewPrivileges = true;
      };
    };
    systemd.services.ark-web = {
      description = "Elm ARK LAN control frontend";
      wantedBy = ["multi-user.target"];
      wants = ["ark-control.service"];
      after = ["ark-control.service" "network.target"];
      environment = {
        ARK_WEB_LISTEN = listener;
        ARK_WEB_ORIGINS = origins;
        ARK_CONTROL_SOCKET = socket;
        ARK_WEB_ASSETS = toString cfg.assets;
      };
      serviceConfig = {
        User = "ark-web";
        Group = "ark-web";
        ExecStart = "${cfg.package}/bin/ark-web";
        Restart = "on-failure";
        RestartSec = 2;
        PrivateTmp = true;
        ProtectHome = true;
        ProtectSystem = "strict";
        NoNewPrivileges = true;
        PrivateDevices = true;
        ProtectKernelTunables = true;
        ProtectControlGroups = true;
        RestrictSUIDSGID = true;
        RestrictAddressFamilies = ["AF_UNIX" "AF_INET" "AF_INET6"];
        CapabilityBoundingSet = "";
        UMask = "0077";
      };
    };
  };
}
