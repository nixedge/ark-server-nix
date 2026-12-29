{
  perSystem = {pkgs, ...}: let
    dependencies = pkgs.elmPackages.fetchElmDeps {
      elmVersion = "0.19.2";
      elmPackages = import ../frontend/elm-srcs.nix;
      registryDat = ../frontend/registry.dat;
    };
    frontend = pkgs.stdenvNoCC.mkDerivation {
      pname = "ark-frontend";
      version = "0.1.0";
      src = ../frontend;
      nativeBuildInputs = [pkgs.elmPackages.elm pkgs.elmPackages.elm-test pkgs.nodejs];
      configurePhase = dependencies;
      buildPhase = ''
        elm make src/Main.elm --optimize --output=main.js
      '';
      doCheck = true;
      checkPhase = ''
        elm-test --fuzz 100
      '';
      installPhase = ''
        mkdir -p $out
        cp index.html main.js bootstrap.js style.css $out/
      '';
    };
  in {
    packages.ark-frontend = frontend;
    checks.elm = frontend;
  };
}
