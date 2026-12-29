{
  perSystem = {
    config,
    pkgs,
    inputs',
    ...
  }: let
    toolchain = with inputs'.fenix.packages;
      combine [
        stable.rustc
        stable.cargo
        stable.clippy
        stable.rustfmt
        stable.rust-analyzer
      ];
  in {
    devShells.default = with pkgs;
      mkShell {
        packages = [
          toolchain
          cmake
          pkg-config
          openssl
          zlib
          elmPackages.elm
          elmPackages.elm-format
          elmPackages.elm-test
          elm2nix
          nodejs
          playwright-driver
          config.treefmt.build.wrapper
        ];
      };
  };
}
