{
  perSystem = {
    pkgs,
    config,
    ...
  }: {
    checks.browser =
      pkgs.runCommand "ark-browser-acceptance" {
        nativeBuildInputs = [pkgs.nodejs];
        PLAYWRIGHT_MODULE = "${pkgs.playwright-driver}";
        CHROMIUM_BIN = "${pkgs.playwright-driver.components.chromium}/chrome-linux64/chrome";
        ARK_WEB_BIN = "${config.packages.ark-web}/bin/ark-web";
        ARK_WEB_ASSETS = config.packages.ark-frontend;
        FONTCONFIG_FILE = pkgs.makeFontsConf {fontDirectories = [pkgs.dejavu_fonts];};
      } ''
        export HOME=$TMPDIR
        mkdir -p $out
        export ARTIFACTS=$out
        node ${../tests/browser/acceptance.cjs}
      '';
  };
}
