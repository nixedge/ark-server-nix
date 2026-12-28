# Extraction requirements checklist

- [x] Bare-plus-master layout verified at the requested absolute host path.
- [x] Initial spec, constitution, plan and tasks created before extraction.
- [x] disassembler/nix-templates Rust template initialized; current nixos-26.11 pinned.
- [x] Only source/lock/modules/tests copied; no private history, game files or credentials.
- [x] Private defaults moved to consumer; runtime interfaces and data boundaries documented.
- [x] Independent checks and consuming-system build completed and recorded.
- [x] Duplicate implementation removed only after successful replacement checks.
- [x] No live activation or disruptive acceptance test authorized or performed.
