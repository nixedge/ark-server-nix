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

## LAN browser controls

Enable `services.ark.web.enable` to run the Elm dashboard and HTTP API. The default listener is `127.0.0.1:8080`; it opens no firewall port. For LAN use, configure an explicit bind address, exact browser origins (including the port), and, if desired, `openFirewall = true` with the LAN's `firewallInterfaces`. Use the same hostname/IP and port in the browser as in `allowedOrigins`. No router forwarding is needed. A wildcard bind address requires explicit reachable origins.

There are no operator accounts or logins: any client allowed to reach this listener can issue the offered controls. The same-origin browser checks prevent other websites from driving controls through a visitor's browser. They are not client authentication. Reverse-proxy forwarded headers are not trusted; preserve the configured Host/Origin if adding an external proxy. Assets are served locally with a restrictive content policy. RCON and game credentials remain private.

The dashboard shows configured worlds, actual advertising readiness, nullable player counts, bounded redacted journals, builds, snapshots and active/recent jobs. It polls every five seconds and marks observations stale after 15 seconds or a failed request. Starts, stops, restarts and validated SaveWorld can target one or all maps. Upgrades always affect the installation and preserve the existing stop-all/update/sequential-start workflow; deployment startup concurrency is unchanged.

Stop, restart, upgrade and restore need an explicit confirmation with the exact affected map set and current player observations. Unknown counts require acknowledgment. Confirmations expire after 30 seconds; changed players, readiness, guards or restore source invalidate them. A snapshot selection follows the snapshot's name, not its row position. Restores retain the same world/profile boundary, safety snapshots, source holds, checksum verification, newer snapshots and maintenance guards as terminal controls. Shared settings and cluster state remain outside per-map restore.

`ark-web.service` runs as the dedicated unprivileged `ark-web` user. A root broker, `ark-control.service`, owns `/run/ark-control/control.sock` (root:ark-web, 0660). It checks Unix peer credentials, validates a fixed typed action vocabulary and sends only redacted observations. Ordinary local users cannot use the control socket. Existing non-root terminal monitoring remains read-only.

Each accepted operation has a durable request and operation ID under root-only `/var/lib/ark-control`. A named transient `ark-control-op-ID.service` executes the workflow independently of the browser, web service and broker. Workers wait for actual systemd completion and write atomic results; queue acceptance alone is never success. Refreshing the page recovers history. A request whose response was lost can be looked up by its original ID without resubmission. The UI stores that pending ID locally when storage is available and never automatically retries a mutation.

The last 100 terminal operations are retained; active/interrupted reservations are not expired or replayed. Request deduplication lasts as long as its retained record. A broker restart reconciles worker results and invocation identities. If a worker dies before writing its result, the operation stays interrupted and conflicting controls are refused. Inspect `journalctl -u ark-control-op-ID`, `systemctl show ark-control-op-ID`, and root-only intent/progress/result records before resolving it manually. Never remove a snapshot guard or rerun a restore merely to clear web feedback. Treat the existing recovery inspection procedure above as authoritative. No guard-clearing or arbitrary shell/RCON API is provided.

Use `journalctl -u ark-web -u ark-control` for service failures. Backend status/operation endpoints live under `/api/v1`; their versioned contract is in `specs/002-elm-control/contracts/http.md`. The API requires exact configured Origin/Host, JSON and `X-Ark-Control: 1` for POST, even for deliberate diagnostic clients. HTTP GET never changes ARK state.

Build and validate candidate configurations before activation. Shared Rust code changes can change map unit executable paths and cause map restarts on eventual deployment; adding the web service does not itself add restart dependencies to map units. Production maintenance still requires separate approval.
