# ARK Server Nix

Run ARK Survival Ascended's Windows dedicated server headlessly on Linux with Wine, systemd, Rust CLI/TUI, an optional Elm LAN dashboard and per-map ZFS snapshots.

## NixOS

Add this flake as an input and import `inputs.ark-server-nix.nixosModules.default`. For an unpublished local checkout, use `path:/absolute/path/to/ark-server-nix/master`. The flake exports `packages.x86_64-linux.arkctl` (also default), `apps.x86_64-linux.default`, a development shell and checks. It currently supports x86_64 Linux and requires systemd and an existing ZFS pool. Importing the module alone enables nothing.

```nix
{
  imports = [ inputs.ark-server-nix.nixosModules.default ];
  services.ark = {
    enable = true;
    maps = [ "astraeos" "island" "valguero" ];
    datasetRoot = "tank/ark";
  };
}
```

A fresh deployment creates the `ark` account, storage/mounts and private random password files, installs Windows Steam app **2430930** with anonymous SteamCMD, initializes one headless Wine prefix per map and starts maps after advertising readiness. It does not need a personal account, Steam GUI or custom launch script. Provision the ZFS pool first. Fresh credentials are in `/var/lib/ark/{admin-password,server-password}`, mode0600; obtain them privately on the host and back them up. Do not put literal passwords into Nix configuration or this repository.

The ordered map list controls startup, datasets, TUI entries and UDP firewall rules. Catalog entries: astraeos, island, valguero, scorched-earth, center, aberration, extinction. Default ports use zero-based index: game7787+10×index (also game+1), query27016+index UDP, RCON27026+index TCP. RCON is never opened externally. Reordering/removing an earlier map changes later defaults; use `overrides` to retain ports. Router/NAT forwarding is the operator's responsibility.

```nix
services.ark = {
  maps = [ "island" "scorched-earth" ];
  overrides.island = { gamePort = 7797; queryPort = 27017; rconPort = 27027; };
  catalog.custom-map = { title = "Custom"; level = "Custom_WP"; session = "Custom"; };
  # Generic defaults:
  serverDir = "/var/lib/ark/server";
  saveBase = "ArkServer";
  sessionPrefix = "ARK - ";
  maxPlayers = 70;
  extraArgs = [ "-ServerPlatform=ALL" ];
  autoStart = true;
};
```

The fixed `ark` service account and `/var/lib/ark*`, `/var/log/ark-*`, `/run/ark-*` state interfaces are currently part of the module's contract. Configuration is generated under `/etc/arkctl`; arbitrary catalogs do not require Rust changes. The package option permits a compatible custom build. ZFS currently remains required for storage bootstrap; disabling snapshot timers does not provide a non-ZFS bootstrap backend.

## Terminal control

Run `arkctl watch` for read-only monitoring, or `sudo arkctl watch` for administrative controls and authenticated player counts. Cached sudo credentials do not make the ordinary-user view writable. Monitoring includes readiness, player counts, memory/swap, journal output, update status and operation feedback. Resize to at least65×22.

- Up/down selects a map; `q` quits.
- `s` starts, `x` stops, `R` restarts the selected map.
- `w` requests SaveWorld; `b` browses its snapshots. Enter opens a restore confirmation.
- `c` checks Steam updates; `u` offers a stop-all/update/sequential-start operation.

Disruptive actions ask for confirmation, name affected resources and count connected players. Unknown counts remain explicit. An update stops all maps concurrently, waits for shutdown, updates once and starts them in order after readiness. Failed update leaves maps stopped. CLI equivalents include `arkctl status`, `arkctl logs MAP`, `sudo arkctl start|stop|restart MAP|all` and `sudo arkctl snapshots list|save|cycle MAP`. Root is required for mutations.

## LAN dashboard

An optional Elm frontend provides world status, player counts, recent redacted logs, per-map/all-map start/stop/restart/save, update checks/upgrades, snapshot browsing and restore. It assumes a trusted LAN and has no logins. Disruptive controls still require explicit player-aware confirmation; long operations remain visible across page refreshes.

```nix
services.ark.web = {
  enable = true;
  listenAddress = "192.168.1.20";
  port = 8080;
  allowedOrigins = [ "http://192.168.1.20:8080" ];
  openFirewall = true;
  firewallInterfaces = [ "enp1s0" ]; # use this host's LAN interface
};
```

The default is loopback with no firewall opening. Any client reaching the configured LAN listener can operate the controls. The HTTP service is unprivileged and uses a peer-checked local broker for the existing root operations; credentials and RCON stay private. Assets are built with pinned Elm dependencies and served locally. See [operations](docs/operations.md#lan-browser-controls) for origins, jobs, interrupted work and recovery limits. Packages `ark-web` and `ark-frontend` are separately available from the flake.

## Saves and recovery

Default retention is one snapshot every **10minutes**,60frequent,48hourly,30daily and12monthly points. Configure `services.arkSnapshots.intervalMinutes` and `retention.{frequent,hourly,daily,monthly}`. Sanoid thins by age with minimum counts; older points can remain after downtime. No missed snapshots are backfilled. A running map receives SaveWorld first; the file must change, remain nonempty/stable and sync before snapshot creation. Failure skips creation and pruning for that cycle. UTC names are displayed.

Each map's filesystem is `${datasetRoot}/${map}` at `ShooterGame/Saved/${saveBase}/${saveName}` below serverDir. The installation is `${datasetRoot}/server`. Shared Saved/Config and Saved/clusters are outside map restore; they are not transactional with world snapshots. Snapshots use the same pool and do not replace independent backups. Manual, migration and pre-restore snapshots are not automatically pruned.

The TUI restore confirmation queues a selected-map systemd job. It stops only that map, takes a safety snapshot, holds the requested point, restores and checksum-verifies files, preserves newer snapshots, and restarts only if previously running and successful. It never uses destructive recursive ZFS rollback. Failed recovery leaves the map stopped and guarded. See [operations](docs/operations.md) before migration or recovery. ARK's own autosaves/backup copies remain enabled.

## Development

Created from `github:disassembler/nix-templates/0593952dbaa081e37682ed2eb137290babc58d14#rust` using `nix flake init`. Uses flake-parts, crane, fenix and treefmt; Nixpkgs tracks `nixos-26.11`, pinned in flake.lock. The runtime wrapper provides SteamCMD (unfree), Wine/Xvfb, systemd, ZFS/Sanoid and file tools. Fetching/building the package requires network access to its declared inputs/dependencies; game downloads happen only during service bootstrap/update.

```sh
nix develop
cargo test
cargo clippy --all-targets -- --deny warnings
cargo test --features web
cargo clippy --features web --all-targets -- --deny warnings
nix fmt
nix build
nix flake check -L
```

Checks include Rust/Elm formatting and tests, strict Clippy, browser interaction, disabled-module evaluation, HTTP/socket controls, lifecycle sequencing/isolation/update failure, real-ZFS migration/retention/API restore/failure guards/reboot and fresh-account/catalog-map bootstrap. VMs use fake game processes; no game installation or credentials ship in CI. See [extraction verification](specs/001-extract-ark/verification.md) and [Elm feature verification](specs/002-elm-control/verification.md) for observed results and limits.

Known issue: first Wine-prefix initialization can fail once; systemd retries can overlap subsequent map startup, bypassing the intended sequential order on that failure path. Normal sequencing is VM-tested; retry hardening is deferred. Real game acceptance differs from VM checks. The new supervisor's requested-shutdown handling, production restore and post-extraction production reboot need separately approved acceptance checks. Concurrent startup during deployment is accepted; this frontend does not change it.

License: Apache-2.0, following the Rust template. ARK, Steam and Wine retain their respective licenses; proprietary game files are not included.
