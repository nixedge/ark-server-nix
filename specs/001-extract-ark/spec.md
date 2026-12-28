# Extract ARK Server Nix

## User stories

### US1 — reusable flake
As an operator, I can consume one pinned flake providing arkctl, a NixOS module and checks, without the private network repository.
Given a NixOS host with a configured ZFS pool, when ARK is enabled with an ordered map list and dataset root, then storage, credentials, SteamCMD, Wine, systemd, journald and snapshot timers bootstrap declaratively.
Given the module is imported but disabled, then no ARK services, users or firewall rules are enabled.

### US2 — preserve the current installation
As the current operator, I can switch the network flake to this local input while retaining every map name, service identifier, save path, password location, session, launch flag, port and snapshot policy.
Given existing live games, extraction and build validation must not stop, restart or activate them. No game files or private repository history are imported.

### US3 — maintainable project
As a contributor, I have the owner's Rust template, a master worktree, development/format/check commands, generic examples and operation/migration documentation.
Given a clean source checkout, the flake package and its isolated lifecycle/ZFS/fresh-bootstrap checks build independently.

## Requirements
- FR001 Expose packages.arkctl/default, an app, dev shell, formatter, NixOS module and lifecycle/ZFS checks using the Rust template.
- FR002 Move Rust source, Cargo lock, Nix integration and tests by an explicit source allowlist. Remove duplicate implementation from the network repo after replacement builds succeed.
- FR003 Keep application defaults reusable; move private host settings to Valaam configuration, with no changed runtime values.
- FR004 Preserve confirmations, RCON protocol behavior, journald redaction, update locks, SaveWorld validation and ZFS guards/retention/restore semantics.
- FR005 Keep originals/data untouched; never deploy or test disruptive production actions as part of extraction.
- FR006 Record known first-Wine-initialization retry sequencing issue, real restore/reboot verification limits and deferred web/API work; do not fold those refactors into extraction.
- FR007 Use ~/work/nixedge/ark-server-nix/{.bare,master}; no worktrees in the network repository. No remote publication or commits without authorization.

## Scope and success
Extraction and reusable module boundaries are in scope. New daemon/API/Elm UI, optional non-ZFS storage, new startup retry algorithms and live recovery tests are deferred. Acceptance: independent checks and consuming Valaam build pass; consumer references the extracted implementation; documented operational settings remain equivalent; live maps untouched.
