# Feature Specification: Elm LAN control interface

**Feature Branch**: `002-elm-control`
**Created**: 2026-12-28
**Status**: Implemented locally; see verification.md for acceptance evidence and consuming-build limitation
**Input**: An Elm frontend to control ARK on a trusted LAN without logins. The owner selected status, players, start/stop/restart, saves, updates, snapshot browsing and restore. All production maps are owner-confirmed live; concurrent startup during deployment is accepted.

## User Scenarios & Testing

### US1 — Monitor the installation (Priority: P1)

As a LAN operator, I open a browser and see every configured map, its service/readiness state, connected-player count, recent redacted logs, installed/available build and ongoing operations without signing in.

**Independent test**: With fake map services and RCON responses, open the dashboard and change backend states; the page updates and clearly distinguishes stopped, starting, ready, failed, unavailable and stale observations.

1. Given an arbitrary configured map list, when the dashboard loads, then its names and ordering follow configuration without frontend source edits.
2. Given an unavailable player probe, when status refreshes, then the count is unknown, never an invented zero.
3. Given a game process that has not advertised, when it is running, then the UI still shows starting rather than ready.
4. Given a disconnected backend, when polls fail, then previous observations are marked stale and mutation controls are disabled until refreshed.
5. Given a journal message containing a credential assignment, when displayed or returned by the API, then the credential is redacted.

### US2 — Control maps and updates (Priority: P1)

As an operator, I start, stop, restart or save one map, operate on all maps where supported, check for updates and upgrade the installation while following progress through completion or failure.

**Independent test**: Through the browser against isolated services, execute each supported operation and compare the affected map set, service events and displayed outcome.

1. Given stop, restart or upgrade, when I request it, then I see a confirmation naming the operation, affected maps and fresh player counts, with unknown counts explicit; cancel changes nothing.
2. Given a confirmed upgrade, when accepted, then all configured maps are affected and existing stop/update/start and failure semantics are preserved.
3. Given a queued action, when systemd accepts it, then the UI shows queued/running and only reports success after its actual completion condition.
4. Given a repeated submission or a second browser submitting an overlapping operation, when admission is attempted, then the backend returns the original job or a clear conflict rather than creating duplicate work.
5. Given a long operation, when the page reloads or the web process restarts, then the operator can find its current or interrupted state without resubmitting it.

### US3 — Browse and restore snapshots (Priority: P2, included in v1)

As an operator, I browse one map's snapshots with dates and retention information, select a stable snapshot identity and explicitly confirm a restore with visible player impact and recovery limits.

**Independent test**: Use isolated real-ZFS map data; restore from the browser/API and verify selected data, retained newer snapshots, a safety snapshot, unchanged other maps and failure guards.

1. Given a selected snapshot, when the list refreshes, then selection remains tied to its identity rather than row position; a disappeared selection cannot be submitted.
2. Given restore confirmation, when presented, then it identifies the map and dated snapshot, shows players/unknown, explains that world/profile state changes and shared config/cluster data is outside the restore boundary, and requires explicit confirmation.
3. Given a successful restore, when complete, then existing checksum verification, safety snapshot, newer-snapshot preservation and restart-only-if-previously-running behavior remain intact.
4. Given a failed or interrupted restore, when observed, then the UI shows the failure/maintenance guard and does not clear it or restart the map automatically.

### Edge cases

- Player counts or readiness change during confirmation: refresh the preview before submission when expired or its relevant state changes; never execute an action that differs from the confirmed action/map/snapshot.
- A browser times out after submitting: recover by request identity; never automatically repeat the mutation.
- CLI, TUI, timers and the web UI overlap: existing cross-process workflow/game/SteamCMD/map locks and maintenance guards remain authoritative.
- Backend restart during work: reconcile persisted job identity against the specific systemd job/invocation; uncertain outcomes are explicitly interrupted/unknown, never assumed successful or replayed.
- Snapshot pruning removes a selected restore source: validate it again before queuing and retain the existing executor's validation.
- A map is guarded, RCON is down, Steam fails or logs are inaccessible: return bounded, redacted errors and preserve unaffected data/services.
- A LAN browser visits another website: that site's requests cannot trigger control operations against this installation.

## Requirements

- **FR-001**: Provide an Elm dashboard and JSON API on one origin, without user accounts, logins or roles. Any client allowed to reach the configured LAN listener can control ARK.
- **FR-002**: Serve compiled assets locally; production requires neither an Elm development server nor an external CDN.
- **FR-003**: Return configured maps, lifecycle/readiness, nullable player counts, observation times, bounded redacted journal excerpts, update status and active/recent operations. Player names/identifiers are not required for v1.
- **FR-004**: Support per-map and all-map start/stop/restart/save; update checks and installation-wide upgrade. “All” is expanded to an explicit map list at admission. Saves use existing acknowledged/stable-world validation.
- **FR-005**: Require server-bound, expiring previews and explicit confirmations for stop, restart, upgrade and restore; identify affected maps, current player observations and restore target. Unknown players require acknowledgment, not an assumed empty server.
- **FR-006**: Expose asynchronous operation IDs and queued/running/succeeded/failed/interrupted states with redacted progress and errors. Distinguish dispatch acceptance from completion. No browser disconnect may cancel or replay an accepted operation.
- **FR-007**: Deduplicate retried submissions and reject incompatible overlapping work before dispatch; retain existing executor locks and guards for operations initiated outside the web API.
- **FR-008**: Browse snapshots by immutable map/name identity with creation time and retention policy; restore only a current snapshot of that map through the existing recovery workflow.
- **FR-009**: Never expose runtime passwords, raw launch arguments, arbitrary filesystem reads, arbitrary shell/RCON commands, arbitrary unit names, migration or guard-clearing endpoints.
- **FR-010**: Run network-facing code without root privileges; privileged control uses a local, allowlisted interface unavailable to ordinary local users. Existing non-root CLI/TUI monitoring remains read-only.
- **FR-011**: Make reads non-mutating; require same-origin JSON mutations with Host/Origin validation, reject cross-origin access and bound request/output sizes. These are browser request checks, not a login system.
- **FR-012**: Add opt-in declarative NixOS configuration for web service enablement, listener, allowed browser origins and optional interface-scoped firewall opening. Default to loopback, open no web port implicitly and leave RCON private.
- **FR-013**: Preserve current map services, storage paths, credentials, snapshot semantics and boot/upgrade sequencing. Forced deployment sequencing is outside scope.
- **FR-014**: Provide keyboard-accessible confirmations with clear cancel/focus behavior, usable layouts on phone and desktop, and visible pending/error/stale states.
- **FR-015**: Validate contracts, lifecycle integration, browser interactions, packaging and real-ZFS recovery in isolation; build the consuming system before considering deployment. Production changes remain a separate owner-approved step.

## Key Entities

- **Installation observation**: configured maps, updates, collected time, freshness and workflows.
- **Map observation**: stable configured ID, title, state/readiness, player count or unavailable reason, timestamps and guard status.
- **Action preview**: exact action, expanded affected-map set, optional snapshot identity, player observations, expiry and one-use confirmation reference.
- **Operation**: request identity, action/targets, accepted time, progress, state, concrete systemd job/invocation identities and terminal error/result.
- **Snapshot**: map ID, snapshot name, creation time and retention classification, with policy presented alongside the list.

## Success Criteria

- **SC-001**: On healthy three-map test fixtures, status polling every five seconds displays changed state within ten seconds; unavailable probes do not block unrelated map observations indefinitely.
- **SC-002**: All requested controls can be completed from the browser without a terminal or login; every disruptive action has a cancel path with zero service/data changes.
- **SC-003**: In integration tests, repeated requests and two concurrent browsers create at most one conflicting operation; completion is never inferred from dispatch acceptance alone.
- **SC-004**: Browser-driven ZFS restore tests preserve data/recovery guarantees and isolate the selected map on both success and failure.
- **SC-005**: Credential fixtures never occur in responses, displayed logs or service journals; cross-origin mutation tests produce no operations.
- **SC-006**: Required Rust, Elm, browser, Nix, lifecycle and ZFS checks pass and a consuming Valaam configuration builds, without activating production or changing map data.

## Assumptions and scope

Trusted LAN access is the authorization boundary. Plain HTTP is acceptable within that boundary; optional external TLS termination is not required for v1. Consumer configuration selects a reachable LAN address/interface and explicit browser origins. No public exposure, router automation, user management, map configuration editor, raw console, mod manager, manual snapshot creation/pruning, automatic guard repair, non-ZFS backend or deploy-concurrency change is included. Status and controls are for one ARK host, not a fleet. The requested “players” view means connected counts as in the current TUI.
