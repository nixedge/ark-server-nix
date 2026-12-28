{
  config,
  lib,
  pkgs,
  ...
}: let
  cfg = config.services.arkSnapshots;
  arkctl = config.services.ark.package;
  mapNames = builtins.attrNames cfg.maps;
  configFiles = name: let
    map = cfg.maps.${name};
    hook = pkgs.writeShellScript "ark-save-${name}" ''
      exec ${arkctl}/bin/arkctl snapshots save-hook ${name}
    '';
  in
    lib.nameValuePair "ark-snapshots/${name}" {
      source = pkgs.linkFarm "ark-snapshots-${name}" [
        {
          name = "dataset";
          path = pkgs.writeText "dataset" map.dataset;
        }
        {
          name = "path";
          path = pkgs.writeText "path" map.path;
        }
        {
          name = "world";
          path = pkgs.writeText "world" map.world;
        }
        {
          name = "policy";
          path = pkgs.writeText "policy" "Every ${toString cfg.intervalMinutes}m; keep ${toString cfg.retention.frequent} frequent / ${toString cfg.retention.hourly} hourly / ${toString cfg.retention.daily} daily / ${toString cfg.retention.monthly} monthly (UTC)";
        }
        {
          name = "sanoid.defaults.conf";
          path = "${pkgs.sanoid}/etc/sanoid/sanoid.defaults.conf";
        }
        {
          name = "sanoid.conf";
          path = pkgs.writeText "sanoid.conf" ''
            [${map.dataset}]
            recursive = no
            autosnap = yes
            autoprune = yes
            frequently = ${toString cfg.retention.frequent}
            frequent_period = ${toString cfg.intervalMinutes}
            hourly = ${toString cfg.retention.hourly}
            daily = ${toString cfg.retention.daily}
            weekly = 0
            monthly = ${toString cfg.retention.monthly}
            yearly = 0
            daily_hour = 0
            daily_min = 0
            pre_snapshot_script = ${hook}
            no_inconsistent_snapshot = yes
            script_timeout = 180
          '';
        }
      ];
    };
  unit = name: action: {
    description = "ARK ${name} snapshot ${action}";
    unitConfig.RequiresMountsFor = ["/home" "/var"];
    serviceConfig = {
      Type = "oneshot";
      ExecStart = "${arkctl}/bin/arkctl snapshots ${action} ${name}";
      TimeoutStartSec =
        if action == "restore-service"
        then "45min"
        else "10min";
      UMask = "0077";
    };
  };
in {
  options.services.arkSnapshots = {
    enable = lib.mkEnableOption "per-map ARK ZFS snapshots and restores";
    intervalMinutes = lib.mkOption {
      type = lib.types.ints.between 1 59;
      default = 10;
      description = "Snapshot interval in minutes; must divide 60.";
    };
    retention = lib.genAttrs ["frequent" "hourly" "daily" "monthly"] (name:
      lib.mkOption {
        type = lib.types.ints.unsigned;
        default =
          {
            frequent = 60;
            hourly = 48;
            daily = 30;
            monthly = 12;
          }.${
            name
          };
        description = "Retain this many ${name} periods; zero disables the tier.";
      });
    maps = lib.mkOption {
      default = {};
      type = lib.types.attrsOf (lib.types.submodule {
        options = {
          dataset = lib.mkOption {type = lib.types.str;};
          path = lib.mkOption {type = lib.types.str;};
          world = lib.mkOption {type = lib.types.str;};
        };
      });
    };
  };
  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = lib.mod 60 cfg.intervalMinutes == 0;
        message = "ARK snapshot interval must divide 60 minutes.";
      }
      {
        assertion = lib.all (name: builtins.match "[a-z0-9-]+" name != null) mapNames;
        message = "ARK snapshot map names must be safe identifiers.";
      }
    ];
    environment.etc = builtins.listToAttrs (map configFiles mapNames);
    systemd.tmpfiles.rules =
      ["d /var/lib/ark-snapshot-guards 0755 root root -"]
      ++ map (name: "d /var/lib/ark-snapshot-guards/${name} 0755 root root -") mapNames;
    systemd.services = lib.mkMerge (map (name: {
        "ark-mount-${name}" =
          (unit name "mount")
          // {
            requires = ["ark-storage.service"];
            after = ["zfs-import.target" "ark-storage.service"];
            before = ["ark-${name}.service"];
            serviceConfig = (unit name "mount").serviceConfig // {RemainAfterExit = true;};
          };
        "ark-${name}" = {
          requires = ["ark-mount-${name}.service"];
          after = ["ark-mount-${name}.service"];
        };
        "ark-save-${name}" = unit name "save";
        "ark-snapshot-${name}" = unit name "cycle";
        "ark-restore-${name}" = unit name "restore-service";
      })
      mapNames);
    systemd.timers = builtins.listToAttrs (map (name:
      lib.nameValuePair "ark-snapshot-${name}" {
        wantedBy = ["timers.target"];
        timerConfig = {
          OnCalendar = "*-*-* *:0/${toString cfg.intervalMinutes}:00";
          Persistent = true;
          AccuracySec = "1s";
        };
      })
    mapNames);
  };
}
