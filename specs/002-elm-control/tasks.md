# Tasks: Elm LAN control interface

**Input**: spec.md, plan.md, research.md, data-model.md, contracts/http.md, quickstart.md.
**Status**: Implementation complete; final local verification and consuming-system build status are recorded in verification.md. Dependencies are explicit below; no task marker authorizes subagents or production changes.

## Foundation

- [x] T001 Extract shared Map/config/runtime entry points into `src/lib.rs`, preserving `src/main.rs` commands, service arguments and fixed interfaces; add CLI regression coverage in `tests/cli.rs`.
- [x] T002 Extract observations, redaction and bounded journal/probe collection from `src/main.rs`/`src/tui.rs` into `src/status.rs`; preserve non-root read-only behavior and actual advertising readiness.
- [x] T003 Extract allowlisted actions and existing workflow dispatch into `src/control.rs`; make `src/tui.rs` use shared code while retaining its current confirmations and no-sudo behavior. Depends on T001–T002.
- [x] T004 Resolve the pinned nixpkgs Elm build helper API and systemd job/invocation tracking adapter; record exact decisions in `research.md`, pin dependencies in `Cargo.toml`/`Cargo.lock`, and keep Nix sandbox builds offline. Depends on foundation source inspection.
- [x] T005 Define serde DTOs/strict request validation and length-bounded versioned socket messages in `src/control/protocol.rs`; create contract fixtures in `tests/fixtures/` matching `contracts/http.md`. Depends on T003–T004.
- [x] T006 Implement `src/bin/ark-control.rs` Unix listener with socket/peer permissions, deadlines, frame caps and broker-owned shared observation workers; test ordinary-user rejection and malformed inputs in `tests/http.rs` and `nix/tests/web-control.nix`. Depends on T005.

## US1 — Dashboard and observations

- [x] T007 Implement read-only status, bounded logs, guard/update observations and per-component error/freshness DTOs in `src/status.rs`/broker; test unavailable RCON and never-zero unknown counts. Depends on T006.
- [x] T008 Add unprivileged `src/bin/ark-web.rs` and `src/web.rs` with static assets, read routes, exact Host/origin handling, no-store and redacted bounded errors. Depends on T007.
- [x] T009 Add `frontend/elm.json`, static HTML/bootstrap/CSS and `frontend/src/{Main,Api,Types}.elm`; implement five-second non-overlapping polling, stale/reconnect states, map selection, update summary, log view and accessible phone/desktop layout. Depends on T008.
- [x] T010 Add `frontend/tests/` decoder/freshness tests and `tests/http.rs` read-route/redaction/Host tests; include unknown map, failed probe and unavailable broker cases. Depends on T009.

**Checkpoint**: Read-only dashboard works against fixtures without changing ARK state.

## US2 — Lifecycle, saves and updates

- [x] T011 Implement `src/control/jobs.rs` durable bounded records, request deduplication, action conflict reservations, target expansion, concrete systemd job/invocation completion and restart reconciliation. Cover fast units, dispatch-gap interruption and partial multi-map failure in `src/control/jobs.rs` and the HTTP VM. Depends on T004–T006.
- [x] T012 Add one-use 30-second previews, player/guard/readiness fingerprints, explicit unknown acknowledgment and atomic validate/admit/consume behavior in `src/control.rs`; reject changed/expired/consumed previews in `src/control.rs` and the HTTP VM. Depends on T011.
- [x] T013 Add per-map/all-map start/stop/restart/save plus installation check_updates/upgrade dispatch through existing workflows; preserve external locks without parent/child deadlock and test CLI/TUI/timer overlap in `src/control.rs` and the HTTP VM. Depends on T012.
- [x] T014 Add POST preview/operation and GET job/request lookup routes in `src/web/routes.rs`; enforce Origin, JSON, custom header, size limits and no mutation GET/CORS; test duplicate/lost-response recovery and rejected cross-site requests in `tests/http.rs`. Depends on T013 and T008.
- [x] T015 Add `frontend/src/Main.elm` and control views, original-intent IDs, uncertain-submission recovery, explicit preview renewal and terminal progress. Never auto-retry mutations; preserve IDs across reload where needed through minimal `frontend/bootstrap.js` ports. Depends on T014 and T009.
- [x] T016 Extend Elm/API tests for cancel with zero effects, expired/changed preview, unknown players, two clients, reconnect/reload, fast job completion and failed upgrade leaving maps stopped. Depends on T015.

**Checkpoint**: Lifecycle/save/update operations report actual results against isolated fake maps; browser refresh cannot duplicate work.

## US3 — Snapshots and restore

- [x] T017 Add bounded/paginated snapshot DTO reads with stable identity, time/classification/policy and explicit errors through `src/snapshots.rs`, shared protocol and HTTP routes; preserve existing CLI/TUI output behavior. Depends on T010.
- [x] T018 Add restore preview/admission/job tracking through existing `snapshots::request_restore` and restore service; revalidate snapshot membership, preserve guards/safety/checksums/conditional restart and refuse arbitrary paths/datasets. Depends on T013–T014 and T017.
- [x] T019 Add `frontend/src/Main.elm` with stable selection, dated list, policy, pagination, restore-boundary text and explicit player-aware confirmation; integrate operation/guard results. Depends on T015 and T018.
- [x] T020 Add Rust/Elm tests for pruned selections, changed targets, restore conflicts/failures and no guard clearing or automatic retry. Depends on T019.

**Checkpoint**: Snapshot browsing and restore use exactly the existing recovery executor through a validated API.

## Nix integration and acceptance

- [x] T021 Add fixed-dependency frontend derivation/output/checks in `perSystem/frontend.nix`; extend `perSystem/{packages,devShells,formatter}.nix` for separate binary outputs, assets and Elm tools. Verify frontend-only changes do not change arkctl output. Depends on T004 and T009.
- [x] T022 Add `nix/modules/ark-web.nix` and import it through the exported module; declare listener/origins/interface-scoped firewall options, dedicated user, private socket/state and compatible hardening. Extend module-disabled evaluation checks in `perSystem/checks.nix`; ensure web service changes do not add map restart dependencies. Depends on T006, T008, T021.
- [x] T023 Add `nix/tests/web-control.nix` using production modules with fake game/RCON fixtures; cover all lifecycle/update/save routes, simultaneous clients, broker restart, origin/peer denial, redaction and actual completion identity. Register `ark-web-control` in `perSystem/checks.nix`. Depends on T016 and T022.
- [x] T024 Extend `nix/tests/snapshots.nix` with web restore success/failure, safety/newer snapshot retention, other-map isolation, prior-running behavior and persistent guard evidence. Depends on T020 and T022.
- [x] T025 Add Nix-provided browser acceptance harness in `tests/browser/` against isolated fixture services; exercise all three stories, keyboard focus/cancel, phone viewport, stale states and reload after uncertain submission. Wire it into `perSystem/checks.nix`. Depends on T019 and T023–T024.
- [x] T026 Update `docs/operations.md` and README with LAN/no-login setup, origin/firewall settings, job/history limitations, confirmation semantics and recovery boundaries; add `specs/002-elm-control/verification.md` with actual evidence. Depends on T022–T025.
- [x] T027 Run `nix develop --command cargo test`, `nix develop --command cargo clippy --all-targets -- --deny warnings`, `nix fmt`, `nix build` and `nix flake check -L`, including frontend/browser/lifecycle/real-ZFS checks; record results in `verification.md`. Explain failures and ask before implementing a different approach. Depends on T026.
- [ ] T028 Build the consuming Valaam candidate with proposed web settings/local feature input without changing the deployed input/config or activating; compare existing map interfaces and record build evidence and any required maintenance. Depends on T027.

Delivery order: foundation → US1 read dashboard → US2 controls → US3 recovery → full integration/acceptance. Nix packaging can progress once its dependencies exist, but no story is production-ready until its integration checks pass. Real production restore/reboot acceptance and deployment remain separate explicit maintenance decisions.
