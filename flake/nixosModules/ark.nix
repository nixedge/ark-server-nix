{self, ...}: {
  flake.nixosModules = {
    default = self.nixosModules.ark;
    ark = {
      lib,
      pkgs,
      ...
    }: {
      imports = [../../nix/modules/ark.nix];
      services.ark.package = lib.mkDefault self.packages.${pkgs.stdenv.hostPlatform.system}.arkctl;
    };
  };
}
