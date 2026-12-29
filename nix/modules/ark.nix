{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.ark;
  arkctl = cfg.package;
  catalog =
    {
      astraeos = {
        title = "Astraeos";
        level = "Astraeos_WP";
        session = "Astraeos";
      };
      island = {
        title = "The Island";
        level = "TheIsland_WP";
        session = "TheIsland";
      };
      valguero = {
        title = "Valguero";
        level = "Valguero_WP";
        session = "Valguero";
      };
      scorched-earth = {
        title = "Scorched Earth";
        level = "ScorchedEarth_WP";
        session = "ScorchedEarth";
      };
      center = {
        title = "The Center";
        level = "TheCenter_WP";
        session = "TheCenter";
      };
      aberration = {
        title = "Aberration";
        level = "Aberration_WP";
        session = "Aberration";
      };
      extinction = {
        title = "Extinction";
        level = "Extinction_WP";
        session = "Extinction";
      };
    }
    // cfg.catalog;
  maps = lib.imap0 (index: name: let
    entry = catalog.${name};
  in
    {
      inherit name;
      inherit (entry) title level;
      saveName = entry.level;
      session = "${cfg.sessionPrefix}${entry.session}";
      gamePort = cfg.gamePortBase + index * 10;
      queryPort = cfg.queryPortBase + index;
      rconPort = cfg.rconPortBase + index;
    }
    // (cfg.overrides.${name} or {}))
  cfg.maps;
  unit = name: {
    description = "ARK Survival Ascended — ${name}";
    wants = ["network-online.target"];
    requires = ["ark-update.service"];
    after = ["network-online.target" "ark-update.service"];
    partOf = ["ark.target"];
    unitConfig = {
      RequiresMountsFor = ["/var"];
      StartLimitIntervalSec = 3600;
      StartLimitBurst = 3;
    };
    environment = {
      HOME = "/var/lib/ark";
      ARK_SERVER_DIR = cfg.serverDir;
      ARK_MAP = name;
      XDG_RUNTIME_DIR = "/run/ark-${name}";
      WINEDEBUG = "fixme-all";
      WINEDLLOVERRIDES = "mscoree,mshtml=;winemenubuilder.exe=d";
    };
    serviceConfig = {
      User = "ark";
      Group = "ark";
      Type = "notify";
      NotifyAccess = "all";
      ExecStart = "${arkctl}/bin/arkctl supervise ${name}";
      ExecStop = "${arkctl}/bin/arkctl shutdown ${name}";
      WorkingDirectory = cfg.serverDir;
      StateDirectory = "ark-${name}";
      LogsDirectory = "ark-${name}";
      RuntimeDirectory = "ark-${name}";
      RuntimeDirectoryMode = "0700";
      UMask = "0077";
      PrivateTmp = true;
      KillMode = "control-group";
      KillSignal = "SIGINT";
      TimeoutStartSec = "20min";
      TimeoutStopSec = "12min";
      Restart = "always";
      RestartSec = 60;
      LimitNOFILE = 65535;
      StandardOutput = "journal";
      StandardError = "journal";
      SyslogIdentifier = "ark-${name}";
    };
  };
  text = name: value: lib.nameValuePair "arkctl/${name}" {text = value;};
in {
  imports = [./ark-snapshots.nix ./ark-web.nix];
  options.services.ark = {
    enable = lib.mkEnableOption "headless ARK Survival Ascended servers";
    package = lib.mkOption {
      type = lib.types.package;
      description = "The arkctl package supplied by this flake.";
    };
    maps = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = ["astraeos" "island" "valguero"];
      description = "Ordered maps; position determines default ports and startup order.";
    };
    catalog = lib.mkOption {
      type = lib.types.attrsOf (lib.types.attrsOf lib.types.str);
      default = {};
      description = "Additional map definitions (title, level and session).";
    };
    overrides = lib.mkOption {
      type = lib.types.attrsOf lib.types.attrs;
      default = {};
      description = "Per-map overrides for ports, saveName or session.";
    };
    gamePortBase = lib.mkOption {
      type = lib.types.port;
      default = 7787;
    };
    queryPortBase = lib.mkOption {
      type = lib.types.port;
      default = 27016;
    };
    rconPortBase = lib.mkOption {
      type = lib.types.port;
      default = 27026;
    };
    serverDir = lib.mkOption {
      type = lib.types.str;
      default = "/var/lib/ark/server";
    };
    legacyInstallation = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      description = "Optional old installation path that requires explicit migration before first bootstrap.";
    };
    datasetRoot = lib.mkOption {
      type = lib.types.str;
      description = "ZFS dataset root on an existing pool, for example tank/ark.";
    };
    saveBase = lib.mkOption {
      type = lib.types.str;
      default = "ArkServer";
    };
    sessionPrefix = lib.mkOption {
      type = lib.types.str;
      default = "ARK - ";
    };
    maxPlayers = lib.mkOption {
      type = lib.types.ints.positive;
      default = 70;
    };
    extraArgs = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = ["-ServerPlatform=ALL"];
    };
    autoStart = lib.mkOption {
      type = lib.types.bool;
      default = true;
    };
    openUDPPorts = lib.mkOption {
      type = lib.types.listOf lib.types.port;
      readOnly = true;
      default = lib.concatMap (m: [m.gamePort (m.gamePort + 1) m.queryPort]) maps;
    };
  };
  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = cfg.maps != [] && lib.length (lib.unique cfg.maps) == lib.length cfg.maps;
        message = "ARK needs unique map names.";
      }
      {
        assertion = lib.all (name: builtins.hasAttr name catalog && builtins.match "[a-z0-9-]+" name != null) cfg.maps;
        message = "ARK maps must exist in the catalog and use safe full names.";
      }
    ];
    users.groups.ark = {};
    users.users.ark = {
      isSystemUser = true;
      group = "ark";
      home = "/var/lib/ark";
      createHome = true;
      homeMode = "0750";
    };
    environment.systemPackages = [arkctl];
    environment.etc = builtins.listToAttrs ([
        (text "maps" (lib.concatMapStringsSep "\n" (m: lib.concatStringsSep "\t" [m.name m.title (toString m.rconPort) m.level m.saveName (toString m.gamePort) (toString m.queryPort) m.session]) maps + "\n"))
        (text "server-dir" cfg.serverDir)
        (text "dataset-root" cfg.datasetRoot)
        (text "save-base" cfg.saveBase)
        (text "max-players" (toString cfg.maxPlayers))
        (text "extra-args" (lib.concatStringsSep "\n" cfg.extraArgs))
      ]
      ++ lib.optional (cfg.legacyInstallation != null) (text "legacy-installation" cfg.legacyInstallation));
    networking.firewall.allowedUDPPorts = cfg.openUDPPorts;
    services.arkSnapshots = {
      enable = lib.mkDefault true;
      maps = builtins.listToAttrs (map (m:
        lib.nameValuePair m.name {
          dataset = lib.mkDefault "${cfg.datasetRoot}/${m.name}";
          path = lib.mkDefault "${cfg.serverDir}/ShooterGame/Saved/${cfg.saveBase}/${m.saveName}";
          world = lib.mkDefault "${m.saveName}.ark";
        })
      maps);
    };
    systemd.services =
      lib.genAttrs (map (m: "ark-${m.name}") maps) (name: unit (lib.removePrefix "ark-" name))
      // {
        ark-storage = {
          description = "Initialize and mount ARK storage and private credentials";
          after = ["zfs-import.target"];
          unitConfig.RequiresMountsFor = ["/var"];
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
            ExecStart = "${arkctl}/bin/arkctl storage-init";
            UMask = "0077";
            TimeoutStartSec = "15min";
          };
        };
        ark-start = {
          description = "Start ARK maps sequentially after readiness";
          requires = ["ark-update.service"];
          after = ["ark-update.service"];
          partOf = ["ark.target"];
          serviceConfig = {
            Type = "oneshot";
            RemainAfterExit = true;
            NotifyAccess = "all";
            ExecStart = "${arkctl}/bin/arkctl start-sequential";
            TimeoutStartSec = "${toString (lib.length maps * 20 + 5)}min";
          };
        };
        ark-upgrade = {
          description = "Save and stop ARK maps, update, then start sequentially";
          environment.ARK_SERVICE_ROLE = "upgrade";
          serviceConfig = {
            Type = "oneshot";
            NotifyAccess = "all";
            ExecStart = "${arkctl}/bin/arkctl upgrade-service";
            TimeoutStartSec = "3h";
            UMask = "0077";
          };
        };
        ark-update-check = {
          description = "Check Steam for an ARK update";
          wants = ["network-online.target"];
          after = ["network-online.target"];
          environment = {
            HOME = "/var/lib/ark-steam";
            ARK_SERVER_DIR = cfg.serverDir;
          };
          serviceConfig = {
            User = "ark";
            Group = "ark";
            Type = "oneshot";
            StateDirectory = "ark-steam";
            WorkingDirectory = "/var/lib/ark-steam";
            ExecStart = "${arkctl}/bin/arkctl check-updates";
            TimeoutStartSec = "5min";
            UMask = "0077";
          };
        };
        ark-update = {
          description = "Install/update ARK Windows dedicated server anonymously";
          requires = ["ark-storage.service"];
          wants = ["network-online.target"];
          after = ["ark-storage.service" "network-online.target"];
          environment = {
            HOME = "/var/lib/ark-steam";
            ARK_SERVER_DIR = cfg.serverDir;
          };
          serviceConfig = {
            User = "ark";
            Group = "ark";
            Type = "oneshot";
            RemainAfterExit = true;
            StateDirectory = "ark-steam";
            WorkingDirectory = "/var/lib/ark-steam";
            ExecStart = "${arkctl}/bin/arkctl update-files";
            TimeoutStartSec = "90min";
            UMask = "0077";
          };
        };
      };
    systemd.targets.ark = {
      description = "ARK Survival Ascended maps";
      wantedBy = lib.optional cfg.autoStart "multi-user.target";
      wants = ["ark-start.service"];
    };
    systemd.timers.ark-update-check = {
      wantedBy = ["timers.target"];
      timerConfig = {
        OnBootSec = "5min";
        OnUnitActiveSec = "1h";
        RandomizedDelaySec = "2min";
      };
    };
  };
}
