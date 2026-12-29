# Research and decisions

## Evidence from the current checkout

- `src/main.rs` contains Map, credentials, redaction, Status/inspect, runtime supervision and CLI dispatch. `src/tui.rs` privately owns its Snapshot/Action types, status collection, journal formatting and operation queue. A frontend cannot reuse those without extracting a shared boundary.
- TUI `queue` invokes fixed systemctl units with --no-block; this currently reports queue feedback, not a tracked API operation. Web completion needs concrete job/invocation identities.
- `snapshots::request_restore` validates current map snapshots and writes a create-new private request, then queues ark-restore-MAP. `restore` owns map/workflow locks, guards, source holds, safety snapshot, checksums and conditional restart. Reuse these functions and services; do not implement restore in HTTP handlers.
- `updates::upgrade` owns a workflow lock, stops all maps, updates once and starts sequentially; errors leave maps stopped. Frontend controls must preserve that behavior.
- Current Cargo dependencies are only ratatui/crossterm. Nix packages explicitly filter Cargo files and src; assets need their own derivation and packaging path.
- Current lifecycle and ZFS VM checks exercise the real module. Extend these fixtures to test the API boundary instead of treating mocked Rust unit tests as sufficient integration evidence.

## Chosen approach

1. **Elm static app + same-origin Rust HTTP service**: Elm's official guide supports Browser.document and compiled JavaScript with a small HTML entry point. No Node runtime or separate frontend origin is needed. Source: [Elm web app guide](https://guide.elm-lang.org/webapps/).
2. **Axum/Tokio for HTTP**: Axum provides typed routing, extractors, shared state and Tower integration on Tokio. Use a maintained release from the 0.8 line, lock exact versions during implementation. Source: [Axum documentation](https://docs.rs/axum/latest/axum/).
3. **Dedicated root Unix-socket broker**: current restore/ZFS/systemd entry points require root. Keep network parsing/static assets in an unprivileged process; broker validates a bounded typed action set. This is local service authorization, not operator login.
4. **Polling first**: cached five-second observations fit the current TUI and small host. No WebSocket/SSE complexity for v1. Game and restore work stays asynchronous under systemd.
5. **LAN trust with browser-origin validation**: no accounts or login tokens. Validate Origin and Host plus JSON/custom-header requirements. Fetch metadata is supplemental because LAN HTTP support cannot be assumed. Source: [MDN Sec-Fetch-Site reference](https://developer.mozilla.org/en-US/docs/Web/HTTP/Reference/Headers/Sec-Fetch-Site).
6. **Tracked bounded JSON job records**: no database for this single-host UI. Persist dispatch intent before side effects; reconcile with actual jobs/invocations and refuse to infer success from queue acceptance. Never retry interrupted work automatically.
7. **One crate, shared library**: extract required runtime seams; do not redesign the project as a multi-crate workspace.

## Initial implementation investigations (resolved below)

The implementation resolved these planning questions; the concrete choices are recorded below:

- Read the exact pinned nixpkgs Elm build/dependency helper and confirm a fully offline frontend derivation. Resolve exact package source via Nix rather than scanning /nix/store; use agentic-nix skill if external source discovery is necessary.
- Select/test a systemd job subscription/query adapter that captures very short-lived jobs and distinguishes current invocation from historical failures. Pin an established Rust D-Bus dependency if required rather than scraping display-oriented status text for completion.
- Verify broker sandbox permissions against actual ZFS/RCON/systemd operations in VMs, including guard writes and the real restore service.
- Define concrete per-probe deadlines, output caps and cache freshness thresholds in code/tests; proposed defaults are five-second refresh, status stale after 15 seconds, log tail 200 lines capped at 2000 characters each and request body cap 16 KiB.

At the documentation stage, no production check, benchmark, dependency build or new test had been run. Current implementation evidence is in verification.md.

## Resolved implementation details

- The pinned nixpkgs compiler is Elm 0.19.2. The manifest and cache directory match it. `elm2nix convert` generated fixed archive hashes in `frontend/elm-srcs.nix`; `elm2nix snapshot` generated a minimal `registry.dat`. The pinned `elmPackages.fetchElmDeps` helper prepopulates ELM_HOME for a successful offline sandbox compile/test.
- Job tracking uses named transient `ark-control-op-UUID.service` workers instead of a new D-Bus client dependency. Each worker runs independently of broker/browser lifetime, waits synchronously for each actual systemctl job, records its INVOCATION_ID and writes root-only atomic progress/results. Reconciliation uses only that unique worker unit and durable record. Missing results remain interrupted, never guessed successful or replayed. Service Result is checked after completion so ExecStop failure cannot become a clean-shutdown success.
- Restore has one shared request helper with blocking/asynchronous modes. The web worker makes a single blocking submission; the existing terminal path stays asynchronous. A second start after queueing would race very short oneshots, so it is deliberately avoided.
- CLI/TUI and web use the same `operations::Action` vocabulary, fixed unit mapping, status probes, redaction and existing snapshot/update executors. HTTP and broker dependencies are behind the `web` Cargo feature.
- HTTP is Axum 0.8.9; Cargo.lock pins Tokio 1.55.1, serde 1.0.230, serde_json 1.0.157, nix 0.30.1, time 0.3.55 and uuid 1.30.0. No extra systemd client crate or database is needed.
- Defaults implemented: five-second refresh, 15-second stale threshold, 30-second previews, eight concurrent map probes per observation pass, serialized preview/admission, 16 socket handlers, 16 KiB requests, 2 MiB response frames, 200 log lines/2000 chars per line, one MiB capped snapshot listing and 50/100-row default/maximum pages.
- VM acceptance proved the actual dedicated user/socket modes and broker hardening work for status and controls. Real-ZFS/API recovery and final full checks are recorded separately in verification.md.
