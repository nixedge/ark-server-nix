# Operations, migration and recovery

## Files and services

The fixed system account/group is ark, home /var/lib/ark. Installation defaults to /var/lib/ark/server; credentials /var/lib/ark/admin-password and server-password are private0600. Steam state is /var/lib/ark-steam. Each map has ark-MAP.service, private Wine prefix /var/lib/ark-MAP/wine, runtime /run/ark-MAP and raw log /var/log/ark-MAP/server.log. Journals redact password assignments. Do not publish raw logs or launch commands: process arguments and raw game logs can contain secrets.

ark-storage initializes/mounts storage and credentials, ark-update installs the Windows app, ark-start coordinates readiness, ark.target enables startup. ark-upgrade stops/saves all maps together, updates once, starts in order. ark-update-check.timer performs hourly metadata checks. Per-map ark-mount/save/snapshot/restore units implement recovery; snapshot timers use UTC retention policy and run every ten minutes by default. Check logs with journalctl -u UNIT and status with sudo arkctl watch.

Root monitoring can read local RCON credentials. Ordinary-user watch cannot mutate services, even with cached sudo. Confirmation includes connected players, or explicitly says unknown. These confirmations do not make an unattended operator/agent session authorized to stop live games.

## Existing installation

Schedule and approve maintenance first. Make independent backups of worlds, profiles, settings, clusters and credentials. Preserve original scripts privately; never add them to Nix sources. Record map order, explicit ports, save base, session prefix, flags and existing dataset/mount identity. Set services.ark.legacyInstallation when a legacy path should block accidental first bootstrap.

Stop every game, including manually started Wine processes, with SaveWorld then clean exit. `sudo arkctl migrate-install /absolute/source --confirm-stopped` copies the complete installation, checksum-verifies, imports supported literal script passwords privately, sets ark ownership and snapshots the result. The source remains untouched. This compatibility adapter recognizes a literal wine invocation in start.sh; inspect unsupported scripts privately instead of executing them or guessing their settings. Native services do not run start.sh.

`sudo arkctl snapshots migrate MAP --confirm-stop` converts an ordinary map directory to its configured dataset. It guards maintenance, stops only that map if necessary, copies/verifies, keeps the original as .pre-zfs, mounts and verifies again, and restarts only if previously running. It refuses existing targets rather than overwriting an ambiguous interrupted migration. Existing data at a mountpoint must be explicitly migrated; bootstrap never hides it with an empty mount.

Review the complete system changes and data identity before deploying. Deployment can stop changed services; an extraction build alone is not approval to activate. To move hosts, first provision the pool and configuration, keep games stopped while restoring maps, Saved/Config, Saved/clusters and private credential files, then verify exact mounts and start in order. Fresh bootstrap generates new credentials when old files are absent. Game binaries are reinstallable, Wine prefixes disposable; neither replaces a save-data backup.

## Restore

Choose the map and dated snapshot in the TUI browser (`b`, arrows, Enter), read the player-count confirmation and confirm explicitly. CLI: `sudo arkctl snapshots restore MAP SNAPSHOT --confirm-stop`. This queues a root systemd job; follow journalctl -u ark-restore-MAP. A real restore disconnects players and affects that map's world/profile data. Shared configuration/cluster files may be newer and are outside the recovery boundary.

The backend validates dataset/mount/snapshot identity, records a maintenance guard, stops the selected map, holds the source, takes a pre-restore snapshot, copies/verifies files and restarts only on success if originally running. Newer snapshots are retained. Do not replace this with zfs rollback -r. Manual/safety snapshots consume space and are outside automatic pruning.

After failure, inspect /var/lib/ark-snapshot-guards/MAP/maintenance and the private operation state /var/lib/ark-snapshots/MAP. Games and upgrades refuse to proceed while guarded. Inspect originals, staging data, dataset identity, mountpoint contents and checksums before clearing a guard. An interrupted restore can leave an arkctl-restore ZFS hold; release it only after confirming no operation uses the source. Never destroy data merely to clear an error or roll back an unrelated parent dataset.

## Validation limits and deferred work

The inherited implementation passed isolated real-ZFS restore/reboot and fake-game lifecycle tests. Real ASA SaveWorld, advertising/RCON, copied data and snapshot cycles were verified before extraction. Production restore, a reboot of the extracted deployment and a further real shutdown using the new marker handling have not been tested. Wine can return exit1 after a requested SaveWorld/DoExit; the supervisor accepts it only with its explicit shutdown marker.

Known first-start issue: an initial Wine-prefix initialization can fail and systemd retries can overlap later map startup. Normal readiness-gated sequencing works; retry-aware sequencing needs a future focused fix and test. Keep ARK's built-in backup/autosave and retained originals until actual recovery acceptance. No automatic public web/API, Elm frontend, router firewall daemon, non-ZFS bootstrap backend or Rust library split is implemented by extraction.
