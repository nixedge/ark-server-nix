# Data model

All outward values are redacted, bounded DTOs. Times are UTC RFC3339 strings, counters are JSON integers within Elm-safe ranges, build IDs are decimal strings and absence is null rather than an invented value. IDs are opaque strings except configured map IDs and snapshot names. Internal filesystem/dataset details and credentials are excluded.

| Entity | Fields and invariants |
| --- | --- |
| Installation | revision, observedAt, staleAfterSeconds, maps[], update, activeOperations[], recentOperations[], componentErrors[]; revision monotonically increases within a broker instance and includes an instance ID |
| MapStatus | id, title, sessionName, serviceState, readiness, statusText, players, observedAt, guarded, guardReason; serviceState = inactive/activating/active/deactivating/failed/unknown, readiness = starting/ready/unavailable; players.count is nullable with error/observedAt |
| UpdateStatus | installedBuild, availableBuild, checkedAt, checking, error; builds and timestamps nullable when unobserved |
| JournalPage | mapId, observedAt, lines[], truncated; fixed-size tail with sanitized text |
| SnapshotPage | mapId, observedAt, policy, entries[], nextCursor, error; bounded pagination, not an unbounded ZFS listing response |
| Snapshot | name, createdAt, classification; classification = frequent/hourly/daily/monthly/manual/safety/migration/other, unknown classification is other |
| Action | kind = start/stop/restart/save/check_updates/upgrade/restore; target = one configured map/all/installation; restore requires one map and snapshotName; check_updates/upgrade require installation |
| Preview | id, action, affectedMaps[], snapshotName?, playerObservations[], unknownPlayers, observedAt, expiresAt, stateFingerprint; confirmation bound server-side to this exact data |
| OperationRequest | requestId, action, previewId?, confirmUnknownPlayers?; requestId generated once per intent and reused only to recover that exact intent |
| Operation | id, requestId, action, affectedMaps[], snapshotName?, state, stage, acceptedAt, startedAt?, finishedAt?, perMapResults[], error?; public states queued/running/succeeded/failed/interrupted |
| Error | code, message, retryable; stable code, bounded sanitized message, never raw command output |

## Internal state

Broker stores peer-checked local messages, cached observations, unconsumed previews and job records. Preview IDs are unpredictable references to server state, not user authentication. Expiry is 30 seconds; consumption and admission are atomic. Relevant state fingerprint includes target map membership, readiness/guard state, player count/unknown status and restore-source identity, excluding continuously changing observation timestamps.

Each accepted job persists intent before dispatch and records systemd job paths and invocation IDs as soon as available. Multi-map work tracks child jobs and partial outcomes. Dispatch gap after restart becomes interrupted if it cannot be reconciled without guessing. Active/uncertain reservations cannot expire merely because a browser went away. An uncertain reservation is reconciled from systemd state; unresolved cases need documented operator inspection, with no automatic replay or new guard-clearing API.

Recent terminal job history is capped at 100. Active and uncertain work is retained until resolved. Duplicate requestId with identical intent returns the existing job; reuse for a different intent is conflict. Once a record has been pruned, the idempotency window has ended; browser code must never silently retry old mutations. Service restarts do not replay stored intent.

## State transitions

```text
preview prepared -> cancelled / expired / invalidated / consumed by accepted job
job queued -> running -> succeeded / failed
job queued or running -> interrupted when restart/reconciliation cannot prove outcome
job interrupted -> terminal outcome only when later authoritative reconciliation proves it
```

Queued is successful admission, not successful work. For multi-map operations, any child failure makes the aggregate failed and all child results remain visible. Restores retain the existing separate durable maintenance guard and safety snapshots; an Operation is never the source of truth for clearing them.
