# ARK Server Nix

Use the installed `speckit` skill for features; follow [.specify/memory/constitution.md](.specify/memory/constitution.md). Use Nix for tools. Enter `nix develop`, run `cargo test`, `cargo clippy --all-targets -- --deny warnings`, `nix fmt`, `nix build` and `nix flake check -L` as appropriate.

Repository family is .bare plus master and sibling worktrees. Default branch is master. The initial extraction was implemented in master during bootstrap; subsequent numbered features use sibling worktrees from an established base. Inspect branches/worktrees/specs before allocating numbers.

Rust code is src/, production modules nix/modules/, checks nix/tests/ and perSystem/. Preserve fixed runtime interfaces and player-aware confirmation/credential redaction. Read specs/001-extract-ark and docs/operations.md before changes affecting migration/recovery. Never copy private game files or credentials here. Never scan /nix/store. Explain failed checks and ask before implementing a different approach.

The consuming network repo has live maps. Local builds do not authorize deployment or any stop/restart/restore. Ask the owner before disruption. The owner authorized preparing the initial local commit; GitHub repository creation, publication and pushing remain separate actions requiring instructions.
