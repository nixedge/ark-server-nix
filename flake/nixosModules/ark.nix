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
      services.ark.web.package = lib.mkDefault self.packages.${pkgs.stdenv.hostPlatform.system}.ark-web;
      services.ark.web.assets = lib.mkDefault self.packages.${pkgs.stdenv.hostPlatform.system}.ark-frontend;
    };
  };
}
