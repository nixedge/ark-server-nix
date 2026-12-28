# ARK Server Nix constitution

1. Preserve worlds, player profiles, cluster state and runtime credentials. Extraction never copies private game data or credentials into this repository. Destructive operations require explicit, player-aware confirmation and safe recovery points.
2. Provide reusable Rust tooling and declarative NixOS services. Use the owner's Rust flake template and Nix for development. Runtime data stays outside the Nix store; credentials remain private and journal output redacted.
3. Normal-user monitoring is read-only. Privileged operations coordinate updates, saves and recovery; never mark a map ready before actual game advertising.
4. Specify, plan and task features before implementation. Require Rust checks, applicable lifecycle/ZFS VM tests and a consuming-system build for integration changes. Distinguish simulated tests from real game acceptance.
5. Keep host-specific settings in consumers. Preserve existing service/data/port interfaces during extraction. No live map disruption, publication or remote creation is implied by local repository setup.
6. Use master for the default worktree in the bare-plus-worktrees layout. Preserve unrelated changes. Do not scan /nix/store. Explain failed checks and ask before adopting a different approach.

Version 1.0.0; ratified 2026-12-28.
