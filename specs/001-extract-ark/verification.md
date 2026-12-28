# Verification — 2026-12-28

## Repository and source

Created /home/sam/work/nixedge/ark-server-nix with .bare, the parent .git pointer, worktreeConfig split and master linked worktree; immediately verified absolute worktree/common-directory paths. Initial implementation used unborn master and intent-to-add files for Nix source filtering. The owner subsequently requested the initial commit ready to push, authorizing that local commit after validation. No remote creation or push was performed. The existing network repository layout/branch and unrelated dirty changes were preserved.

Initialized disassembler/nix-templates revision0593952dbaa081e37682ed2eb137290babc58d14#rust using nix flake init. Retained flake-parts/crane/fenix/treefmt architecture and Apache-2.0 metadata; adopted Rust2024 from the existing crate. Nixpkgs nixos-26.11 was resolved to current revision c0e0185d28c3e3e945c9a937dc59cc1f7ea5c684 (2026-12-28), verified against live flake metadata. The new input retains its independent pin instead of following the consuming network's older Nixpkgs. No unrelated network inputs were updated by this work.

Copied only Cargo.toml/lock, six Rust source files, two production Nix modules and two integration-test definitions. No private Git history, game binaries, worlds, original start.sh, SSH material or credentials were copied. Bootstrap starter/specification and template scaffolding were created separately. Historical private deployment specs remain in the network repository as an audit trail, with pointers to this extraction.

## Changes and compatibility

The module exposes enable/package options; disabled import creates no ARK services/account. Generic defaults replace private save/session/cluster settings, which are now explicit in Valaam. The former hardcoded legacy source guard is an optional runtime configuration value. Fixed ark account/state/credential paths remain compatible. CLI/TUI titles are generic. Clippy's nested-if warnings were fixed without changing operation ordering; the snapshot test module moved to the file end. Rust toolchain is fenix stable1.101.0.

An evaluated JSON comparison before/after extraction matched the existing services.ark settings, generated arkctl configuration, full services.arkSnapshots policy/map boundaries and UDP firewall list. New enable/package/legacyInstallation options and the equivalent optional legacy-installation configuration file were excluded from comparison; all pre-existing values matched byte-for-byte. No services or live datasets were touched by these local checks.

## Checks passed

`nix flake check --print-build-logs` completed with all checks passed. Package build ran19Rust tests successfully. Checks: cargoFmt, strict Clippy all-targets deny-warnings, treefmt, disabled-module assertion, lifecycle VM and real-ZFS/fresh-bootstrap VM.

- arkctl: /nix/store/yz04dkclxj6f2yzrsy8pxgxy8zdqd8bn-arkctl-0.1.0
- Lifecycle VM: /nix/store/k0jz27yhkswhg1brzg3ip5j0mjvx7841-vm-test-run-ark-lifecycle
- ZFS/fresh-bootstrap VM: /nix/store/f6fwcksv02w4v2x53gw3z6cz35iv24cw-vm-test-run-ark-zfs-snapshots
- Clippy: /nix/store/49x7r1i1vw66d97c4pcl6s3cjbv6qar6-arkctl-clippy-0.1.0
- Rust fmt: /nix/store/6j42bsam3gzbkifa7m60dgdg14blqpkk-arkctl-fmt-0.1.0
- Disabled module: /nix/store/y21i1bqqibxf12gc045cy9r51jj3b9x5-ark-module-disabled
- Consuming Valaam system: /nix/store/cfarzqdn99prd924w2b7b0i5rpqkpqj0-nixos-system-valaam-26.11pre-git

The lifecycle VM passed in28.68s, covering parallel stops, readiness sequencing, per-map isolation and failed updates leaving maps stopped. ZFS VM passed in113s, covering migration/ownership/original preservation, tier retention/pruning, restore preserving newer points, failed SaveWorld/missing-snapshot/mount guards, reboot remount and fresh dedicated-account/catalog-map bootstrap. Deliberately failing fake units and the initial nonexistent test pool's import timeout are expected fixture behavior, not hidden production failures.

The first strict Clippy run found five inherited warnings (items after a test module and collapsible conditionals). These were fixed within the selected implementation. The Nix template's original 25.11 input was deliberately changed to the owner's requested latest26.11. Initial template fetch used a corrected repository name supplied by the owner. Missing local cmp was provided by nix develop. Two trailing blank lines in the portable Spec Kit Bash starter were trimmed for diff-check; no helper behavior changed.

After successful independent and consuming builds, the duplicate network Rust/package/module/test files were removed. Network package/check aliases and Valaam now consume the local flake input. Final flake check passed again (cached runtime/VM checks plus current treefmt check); formatting reported zero changes and git diff --check passed. The local input lock was refreshed after documentation completion before the final consuming build.

## Operation boundary

No deployment, daemon reload, game stop/restart, SaveWorld, snapshot creation or production recovery was performed by this extraction. Previous maintenance is closed; obtain fresh approval before live disruption. The running host remains on its previously deployed generation until a separately approved activation. New package/toolchain/runtime closures differ, so a future activation can restart map services even when settings match.

The known first-Wine-prefix initialization retry sequencing issue remains intentionally unfixed. New marker-aware real shutdown, production restore and a reboot after extraction remain separate acceptance work. ARK's own backup copies and retained originals stay intact. Elm/API/library restructuring, router automation and optional non-ZFS bootstrap remain deferred.
