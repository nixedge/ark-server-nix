{
  perSystem = {config, ...}: {
    apps.default = {
      type = "app";
      program = "${config.packages.arkctl}/bin/arkctl";
      meta.description = "ARK server CLI and terminal interface";
    };
  };
}
