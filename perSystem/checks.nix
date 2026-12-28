{self, ...}: {
  perSystem = {
    pkgs,
    system,
    ...
  }: {
    checks = {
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
          pkgs.runCommand "ark-module-disabled" {} "touch $out";
    };
  };
}
