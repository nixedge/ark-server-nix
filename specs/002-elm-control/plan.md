# Implementation Plan: Elm LAN control interface

**Branch**: `002-elm-control` | **Date**: 2026-12-28 | **Spec**: [spec.md](spec.md)

## Summary

Extract the existing Rust status/control logic into a library used by the CLI/TUI and a local privileged control broker. Add an unprivileged HTTP service serving an Elm app and forwarding a small typed protocol over a root-owned Unix socket. Keep systemd, RCON and snapshot executors authoritative. No login system, separate database, Node production server or custom recovery implementation.

## Technical context

- Rust 2024, existing fenix stable toolchain; add Axum 0.8 line, Tokio, serde/serde_json and only necessary supporting dependencies. Pin exact resolved versions in Cargo.lock during implementation.
- Elm 0.19.2 using Browser.document, elm/http, elm/json and elm/time. Plain CSS and minimal static bootstrap; no JavaScript framework or client-side route dependency required.
- Small single-host deployment on NixOS/Linux/systemd/ZFS; one bounded shared observation cache rather than probes per browser request.
- Persist bounded recent job records as root-owned atomic JSON under `/var/lib/ark-control`, no database. Retain the last 100 terminal jobs, never prune active/uncertain work; idempotency lasts for retained records and is documented.
- Target five-second polling, ten-second healthy observation delay, bounded worker pool and explicit subprocess/RCON deadlines. API calls return cached data or queued IDs promptly rather than waiting for game startup or restore.
- Development tools, Elm dependencies and test/browser tooling come through Nix. Frontend dependencies must be prefetched/hash-pinned for sandboxed offline builds.

## Constitution check

1. Worlds, cluster data and credentials: preserve executors and guards, add confirmation tests, no private fixtures. Pass by design.
2. Reusable Rust and declarative Nix: shared library and opt-in modules; credentials stay runtime-only. Pass by design.
3. Normal-user monitoring stays read-only: dedicated web identity has explicit local broker access; ordinary CLI/TUI identities do not. Network process is unprivileged, broker privileged. Pass by design.
4. Specification, plan and tasks precede implementation. Required regression, lifecycle/ZFS and consumer build tasks are explicit. Pass for planning; execution checks pending.
5. Host settings remain in consumer, preserve interfaces, no production activation. Pass by design.
6. Branch 002 allocated after checking branches/worktrees/spec001 and shared memory; no abandoned number in this repository was recorded. Correct sibling path verified. No store scans. Pass.

Post-design review: no constitution amendments or exceptions required. Adding an intentionally privileged web-control identity does not grant ordinary local monitors mutation rights.

## Project structure

```text
src/lib.rs                      shared runtime entry points; CLI compatibility
src/main.rs                     CLI dispatch
src/status.rs                   observations, bounded collection, sanitization
src/control.rs                  allowlisted actions and existing workflow dispatch
src/control/{protocol,jobs}.rs  versioned socket messages, admission/tracking
src/bin/ark-control.rs          privileged Unix-socket broker
src/bin/ark-web.rs              unprivileged HTTP/static server
src/web.rs                     HTTP mapping and browser-origin checks
frontend/{elm.json,index.html,bootstrap.js,style.css}
frontend/src/{Main,Api,Types}.elm
frontend/tests/                 decoding and state-transition tests
tests/                         Rust API/broker contract and fixture tests
nix/modules/ark-web.nix         opt-in web and broker services/options
nix/tests/web-control.nix       fake-game HTTP/lifecycle integration
nix/tests/snapshots.nix         existing real-ZFS test plus API restore coverage
perSystem/{packages,devShells,checks,formatter}.nix
perSystem/frontend.nix          fixed-dependency Elm build/checks
docs/operations.md              LAN setup, controls, jobs, recovery limits
```

Keep one Cargo package with a library and three binaries. Move only shared behavior required by this feature; retain existing modules/entry points where practical. No unrelated crate/workspace redesign.

## Design

### Shared runtime

Move Map/config/runtime helpers out of main.rs without changing fixed paths or CLI dispatch. Extract Status/inspect and TUI polling/control helpers into shared status/control modules. The TUI keeps its existing five-second background refresh, read-only behavior and confirmation UX. Shared allowlisted Action values map to existing fixed units/functions, never raw command strings. Reuse existing redaction plus bounded control-character sanitization on every outward string.

### Privilege boundary

`ark-web.service` runs as a dedicated `ark-web` system identity, serving assets and forwarding typed requests to `/run/ark-control/control.sock`. `ark-control.service` runs as root, owns the socket (root:ark-web, 0660), checks peer identity and validates every request independently. No TCP listener in the broker; no sudo, shell snippets or generic systemctl endpoint. Socket directory and service ordering allow the web user to connect without giving it write access to broker state. Apply systemd hardening compatible with real systemd/ZFS/RCON operations; prove it in VMs rather than assuming broad filesystem isolation works.

The unprivileged service cannot read credentials, raw game logs, broker state or game save directories directly. It receives only redacted DTOs and allowlisted results. Anyone who can access its configured LAN socket can operate the allowed controls, as requested.

### Observations and jobs

Broker owns one bounded observation worker pool. HTTP handlers read cached observations and request refreshes; expensive systemd/journal/RCON/ZFS probes have deadlines and output caps. Readiness uses actual current invocation advertising/systemd readiness, preserving supervisor semantics. Return per-component errors instead of making one failed probe blank the installation.

Persist intent with a generated operation ID before dispatch. Carry idempotency key, exact targets and any preview binding. Record systemd job path and invocation identity, then reconcile to actual completion: start/restart requires ready; stop requires inactive; saves require completed validated save unit; update check/upgrade/restore require that invocation's terminal result and expected guard/service outcome. A successful queue command is never terminal success. Handle a unit that starts and finishes between polls using recorded invocation/job events, not only current ActiveState. Use systemd's job interface where needed for reliable identity. On broker restart reconcile known work; if dispatch outcome cannot be proven, mark interrupted/unknown, reserve conflicting targets until resolved, and do not replay it.

Admission serializes conflicting web operations: global upgrade conflicts with map mutations, restores and other global work; same-map mutations conflict; independent maps may proceed. Update checks may coexist with map work but not duplicate checks or upgrades; underlying SteamCMD lock remains authoritative. All-map actions aggregate per-map results and show partial failure honestly. Existing executors retain cross-process locks and maintenance guards against CLI/TUI/timers. Do not hold a parent lock that an existing systemd child needs. Test these races explicitly.

### Confirmations and HTTP

Use JSON under `/api/v1`. Mutations are POST only; require explicit configured Host and Origin allowlists, application/json and a custom request header, with no permissive CORS. Reject null/missing Origin for network mutations; direct diagnostic clients can send the configured origin. Reject cross-site fetch metadata when present; Origin/Host checks remain primary on LAN HTTP where metadata may be absent. Ignore forwarded headers in v1. Same-origin browser checks introduce no operator account or secret login token.

Prepare previews server-side for disruptive actions, gathering player counts with bounded probes. Preview is one-use, expires after 30 seconds and binds action/maps/snapshot plus relevant readiness/guard/player observations. Submit rechecks relevant state; changed/expired previews return conflict and a new preview is required. Unknown counts can be acknowledged explicitly. Keep snapshot identity stable, revalidate at admission and retain the executor's own revalidation.

### Elm UI

Use explicit RemoteData-style states and typed operation/confirmation models. Poll cached status at five seconds with one request in flight; ignore out-of-order responses using observation revision. Jobs survive page refresh through backend records; never automatically retry mutation requests. Request identities can be retained in browser storage through minimal ports if needed for uncertain-submission recovery; only generate a new identity for a new operator intent. Dashboard cards/table show map states and player counts, update summary, workflow progress and bounded log panel. A map snapshot view lists date/name/classification/policy. Confirmation dialog handles focus, keyboard cancel and refresh/expiry. UI state is not used as evidence of backend success.

### Nix packaging and module

Add `services.ark.web.{enable,listenAddress,port,allowedOrigins,openFirewall,firewallInterfaces}`; require ARK enabled, default loopback and port 8080, derive a loopback origin unless LAN origins are explicit. Validate origin/listener settings at evaluation/startup. Opening a LAN firewall port is explicit and interface-scoped; no router changes. The module supplies the dedicated identity, private socket and state directory. Enabling web does not add dependencies/restart triggers from map services to web services. Build Elm assets as a separate immutable output; pass the asset path to ark-web so frontend-only changes need not change the existing arkctl executable package. Separate binary outputs/source filters also avoid frontend sources invalidating arkctl builds. Shared Rust changes may change existing unit executable paths and require a maintenance window on eventual activation.

Use the pinned nixpkgs Elm dependency helper after checking its exact API; capture package metadata and hashes, compile optimized assets without build-time network access. Expose frontend package and checks; extend tool shell/formatting with Elm tools. No deployment is performed during implementation validation.

## Validation and delivery

Follow [tasks.md](tasks.md). Contract/negative tests cover allowlists, origin checks, idempotency, preview binding, unknown players, output redaction and completion identity. Elm tests cover decoding, stale states, preserved selection and confirmation transitions. Browser integration exercises keyboard cancellation, all requested controls and reconnect/reload. VM tests use production modules and fake game/RCON services; real ZFS tests call the HTTP path for restore success/failure. Run cargo test, strict Clippy, nix fmt, nix build and nix flake check -L through Nix. Build a consuming Valaam candidate without activating or changing the deployed input. Record simulated versus actual-game evidence distinctly. Failed checks are reported before adopting a different implementation approach.

## Complexity tracking

No constitution violations. The local broker is the minimum deliberate extra service for an unprivileged network listener with root-only existing systemd/ZFS workflows; its protocol reuses the same action/status DTOs rather than introducing a general remote-execution API.
