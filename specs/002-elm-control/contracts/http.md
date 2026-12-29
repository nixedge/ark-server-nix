# HTTP and local-control contract

Planned `/api/v1` contract; implementation and contract fixtures are pending. API and static assets share an origin. JSON uses camelCase and the enums in [data-model.md](../data-model.md). Browser routes are a single document; no SPA fallback for unknown API routes.

| Method and path | Input | Success |
| --- | --- | --- |
| GET /api/v1/status | none | 200 Installation, including active/recent operations |
| GET /api/v1/maps/{map}/logs | no arbitrary unit, file or command parameters | 200 JournalPage, maximum 200 bounded lines |
| GET /api/v1/maps/{map}/snapshots | optional opaque cursor, limit 1–100, default 50 | 200 SnapshotPage ordered newest first |
| POST /api/v1/previews | `{ "action": Action }` for stop/restart/upgrade/restore | 200 Preview; no side effects on ARK |
| POST /api/v1/operations | OperationRequest | 202 Operation and Location header pointing to operation; idempotent existing job returns 200 |
| GET /api/v1/operations/{id} | operation ID | 200 Operation |
| GET /api/v1/requests/{requestId} | original request ID | 200 Operation, or 404 if no retained accepted record |

Example one-map restart submission after explicit confirmation:

```json
{
  "requestId": "opaque-client-intent-id",
  "action": { "kind": "restart", "target": "island" },
  "previewId": "opaque-server-preview-id",
  "confirmUnknownPlayers": false
}
```

Restore uses `{ "kind": "restore", "target": "island", "snapshotName": "exact-selected-name" }`. All-map operations use target `all`; check_updates/upgrade use `installation`. Reject extra fields and invalid combinations. Snapshot identity comes from a current list, not a caller-specified dataset/path. Operator-visible affected-map expansion is bound at preview time and validated on submission.

## Response and failure rules

- 400 invalid schema/action/map syntax; 403 disallowed origin/Host or local peer; 404 unknown configured map, operation or snapshot; 409 conflicting job, reused intent with changed payload, consumed/changed preview or guard; 410 expired preview; 413 oversized body; 415 non-JSON mutation; 429 bounded capacity exhausted; 503 broker unavailable or no sufficiently fresh observation for mutation admission. Responses use Error with stable codes.
- A replay of the identical accepted request returns its original job even if its preview is now consumed; no new side effect. A changed payload under an existing requestId is always rejected.
- Missing player observations are represented in preview and require confirmUnknownPlayers=true. Submission rechecks affected player/guard/readiness/source state, rejects material changes and asks the UI to prepare a new preview. Never silently change targets or re-confirm on the client's behalf.
- HTTP reads and preview preparation never change game/service/data state. No mutation is represented as GET.
- Request body maximum 16 KiB; snapshot pages at most 100 rows; text and subprocess output capped before transport. Snapshot enumeration itself must also be bounded/streamed, not merely truncated after unbounded capture.
- All API responses use Cache-Control: no-store. API errors never fall back to HTML. Log text is displayed as text, never markup. Return no passwords, raw launches, environment dumps or arbitrary journal entries.

## Trusted LAN browser boundary

The configured allowedOrigins list contains exact scheme/host/port origins; derive allowed Host authorities from it, with strict parsing including IPv6. Validate Host on all HTTP requests. Mutations require a matching non-null Origin, application/json and `X-Ark-Control: 1`. No CORS allow-origin headers; reject browser preflights and cross-site mutations. Reject contradictory Sec-Fetch-Site when supplied, but do not require it on insecure LAN HTTP. Do not trust X-Forwarded-* values. Request/confirmation IDs provide correctness and deduplication, not user authentication. All network clients in the allowed LAN can intentionally issue valid requests.

## Unix-socket protocol

Network process sends version-1, length-prefixed JSON messages over the root-owned socket. Enforce a 16 KiB request cap before allocation, bounded response frames and read/write deadlines. Verify SO_PEERCRED against root and the configured dedicated web UID. Both services share Rust request/response enums; reject unknown versions, fields and actions. Supported requests mirror only the HTTP operations above and bounded observation reads; never transport executable names, paths, arbitrary unit names or free-form RCON. Redaction, preview validation, idempotency and admission live in the broker, not solely in HTTP.
