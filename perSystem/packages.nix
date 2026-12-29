{inputs, ...}: {
  perSystem = {
    inputs',
    system,
    config,
    lib,
    pkgs,
    ...
  }: let
    runtimePkgs = import inputs.nixpkgs {
      inherit system;
      config.allowUnfree = true;
    };
    toolchain = with inputs'.fenix.packages;
      combine [
        stable.rustc
        stable.cargo
        stable.clippy
        stable.rustfmt
      ];

    craneLib = (inputs.crane.mkLib pkgs).overrideToolchain toolchain;

    src = lib.fileset.toSource {
      root = ./..;
      fileset = lib.fileset.unions [
        ../Cargo.lock
        ../Cargo.toml
        ../src
        ../tests
      ];
    };

    # Extract pname and version from Cargo.toml
    crateInfo = craneLib.crateNameFromCargoToml {cargoToml = ../Cargo.toml;};

    commonArgs = {
      inherit src;
      inherit (crateInfo) pname version;
      strictDeps = true;

      nativeBuildInputs = with pkgs; [
        pkg-config
      ];

      meta = {
        mainProgram = crateInfo.pname;
        maintainers = with lib.maintainers; [
          disassembler
        ];
        license = with lib.licenses; [
          asl20
        ];
      };
    };

    # Build dependencies separately for better caching
    cargoArtifacts = craneLib.buildDepsOnly commonArgs;
  in {
    checks = {
      clippy = craneLib.cargoClippy (commonArgs
        // {
          inherit cargoArtifacts;
          cargoClippyExtraArgs = "--all-targets -- --deny warnings";
        });

      fmt = craneLib.cargoFmt {inherit src;};
      web-clippy = craneLib.cargoClippy (commonArgs
        // {
          inherit cargoArtifacts;
          cargoClippyExtraArgs = "--features web --all-targets -- --deny warnings";
        });
    };

    packages = {
      default = config.packages.${crateInfo.pname};

      ark-web = craneLib.buildPackage (commonArgs
        // {
          inherit cargoArtifacts;
          pname = "ark-web";
          meta = commonArgs.meta // {mainProgram = "ark-web";};
          cargoExtraArgs = "--features web";
          doCheck = true;
          nativeBuildInputs = commonArgs.nativeBuildInputs ++ [pkgs.makeWrapper];
          postInstall = ''
            rm -f $out/bin/arkctl
            for binary in ark-web ark-control; do
              wrapProgram $out/bin/$binary \
                --prefix PATH : ${lib.makeBinPath (with runtimePkgs; [coreutils systemd util-linux zfs])}
            done
          '';
        });

      ${crateInfo.pname} = craneLib.buildPackage (commonArgs
        // {
          inherit cargoArtifacts;
          doCheck = true;
          nativeBuildInputs = commonArgs.nativeBuildInputs ++ [pkgs.makeWrapper];
          postInstall = ''
            wrapProgram $out/bin/arkctl \
              --set-default ARK_WINE ${runtimePkgs.wineWow64Packages.waylandFull}/bin/wine \
              --prefix PATH : ${lib.makeBinPath (with runtimePkgs; [coreutils bash systemd xvfb-run xauth wineWow64Packages.waylandFull steamcmd rsync zfs sanoid util-linux])}
          '';
        });
    };
  };
}
