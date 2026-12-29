{self, ...}: {
  perSystem = {
    pkgs,
    system,
    ...
  }: {
    checks = {
      ark-web-control = import ../nix/tests/web-control.nix {
        inherit pkgs;
        arkModule = self.nixosModules.default;
      };
      web-module-contract = let
        host = enabled:
          self.inputs.nixpkgs.lib.nixosSystem {
            inherit system;
            modules = [
              self.nixosModules.default
              {
                system.stateVersion = "26.05";
                services.ark = {
                  enable = true;
                  datasetRoot = "tank/ark";
                  web.enable = enabled;
                };
              }
            ];
          };
        base = (host false).config;
        web = (host true).config;
      in
        assert web.systemd.services.ark-web.serviceConfig.User == "ark-web";
        assert web.networking.firewall.allowedTCPPorts == base.networking.firewall.allowedTCPPorts;
        assert web.systemd.services.ark-astraeos.serviceConfig == base.systemd.services.ark-astraeos.serviceConfig;
        assert !(builtins.elem "ark-web.service" web.systemd.services.ark-astraeos.requires);
          pkgs.runCommand "ark-web-module-contract" {} "touch $out";
      ark-lifecycle = import ../nix/tests/lifecycle.nix {
        inherit pkgs;
        arkModule = self.nixosModules.default;
      };
      ark-snapshots = import ../nix/tests/snapshots.nix {
        inherit pkgs;
        arkModule = self.nixosModules.default;
      };
      module-disabled = let
        host = self.inputs.nixpkgs.lib.nixosSystem {
          inherit system;
          modules = [self.nixosModules.default {system.stateVersion = "26.05";}];
        };
      in
        assert !(host.config.systemd.services ? ark-start);
        assert !(host.config.users.users ? ark);
        assert !(host.config.systemd.services ? ark-web);
        assert !(host.config.systemd.services ? ark-control);
          pkgs.runCommand "ark-module-disabled" {} "touch $out";
    };
  };
}
