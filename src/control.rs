//! Narrow local control broker. Network clients never receive root-only inputs.
mod jobs;
pub mod protocol;
use crate::{
    Result,
    status::{bounded, clean},
};
use protocol::{Action, Envelope, Kind, Reply, Request, Submission};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    fs,
    io::Write,
    os::unix::{
        fs::{OpenOptionsExt, PermissionsExt},
        net::{UnixListener, UnixStream},
    },
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub type ApiResult<T> = std::result::Result<T, ApiError>;
#[derive(Debug)]
pub struct ApiError {
    pub status: u16,
    pub code: &'static str,
    pub message: String,
}
impl ApiError {
    pub fn new(status: u16, code: &'static str, message: impl AsRef<str>) -> Self {
        Self {
            status,
            code,
            message: clean(message.as_ref()),
        }
    }
    pub fn bad(message: &str) -> Self {
        Self::new(400, "invalid_request", message)
    }
    pub fn conflict(message: &str) -> Self {
        Self::new(409, "conflict", message)
    }
    pub fn reply(self) -> Reply {
        Reply {
            status: self.status,
            data: json!({"code": self.code, "message": self.message, "retryable": self.status == 503}),
        }
    }
}
impl From<Box<dyn std::error::Error + Send + Sync>> for ApiError {
    fn from(e: Box<dyn std::error::Error + Send + Sync>) -> Self {
        Self::new(503, "unavailable", e.to_string())
    }
}
pub fn seconds() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn timestamp(epoch: u64) -> String {
    time::OffsetDateTime::from_unix_timestamp(epoch as i64)
        .unwrap_or(time::OffsetDateTime::UNIX_EPOCH)
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap_or_default()
}
pub fn id() -> String {
    uuid::Uuid::new_v4().to_string()
}
fn valid_id(s: &str) -> bool {
    (1..=80).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
fn configured(name: &str) -> ApiResult<crate::Map> {
    if !crate::MAPS.contains(&name) {
        return Err(ApiError::new(404, "unknown_map", "Unknown configured map"));
    }
    crate::map(name).map_err(Into::into)
}
fn map_observation(name: &str) -> Value {
    let map = crate::map(name).expect("configured map");
    let s = crate::status::inspect(map);
    let guard = crate::snapshots::guard(map)
        .err()
        .map(|e| clean(&e.to_string()));
    let ready = s.active == "active" && s.readiness.starts_with("Live:");
    let observed = timestamp(seconds());
    json!({"id": name, "title": clean(map.title), "sessionName": clean(map.session), "serviceState": s.active,
        "readiness": if ready {"ready"} else if s.active == "activating" {"starting"} else {"unavailable"},
        "statusText": s.readiness, "players": {"count": s.players, "error": s.rcon_error, "observedAt": observed},
        "observedAt": observed, "guarded": guard.is_some(), "guardReason": guard})
}
fn observations(names: &[String]) -> Vec<Value> {
    // At most eight probes at once; no per-browser worker fanout.
    let mut rows = Vec::new();
    for batch in names.chunks(8) {
        let handles: Vec<_> = batch
            .iter()
            .map(|n| {
                let n = n.clone();
                thread::spawn(move || map_observation(&n))
            })
            .collect();
        for h in handles {
            if let Ok(row) = h.join() {
                rows.push(row);
            }
        }
    }
    rows
}
fn fingerprint(rows: &[Value]) -> Value {
    json!(
        rows.iter()
            .map(|r| json!([
                r["id"],
                r["serviceState"],
                r["readiness"],
                r["players"]["count"],
                r["guarded"]
            ]))
            .collect::<Vec<_>>()
    )
}
#[derive(Clone)]
struct Preview {
    data: Value,
    action: Action,
    fingerprint: Value,
    expires: u64,
}
impl Preview {
    fn validate(&self, submission: &Submission, rows: &[Value], now: u64) -> ApiResult<()> {
        if self.expires <= now {
            return Err(ApiError::new(
                410,
                "preview_expired",
                "Confirmation expired; prepare a new preview",
            ));
        }
        if self.action != submission.action || self.fingerprint != fingerprint(rows) {
            return Err(ApiError::conflict(
                "Affected state changed; review a new confirmation",
            ));
        }
        if self.data["unknownPlayers"] == true && !submission.confirm_unknown_players {
            return Err(ApiError::bad(
                "Acknowledge unknown player counts explicitly",
            ));
        }
        Ok(())
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Operation {
    pub id: String,
    pub request_id: String,
    pub action: Action,
    pub affected_maps: Vec<String>,
    pub state: String,
    pub stage: String,
    pub accepted_at: String,
    pub finished_at: Option<String>,
    pub error: Option<String>,
    pub per_map_results: Vec<Value>,
    pub invocation_id: Option<String>,
    #[serde(default)]
    pub submission: Option<Submission>,
}
impl Operation {
    fn reserving(&self) -> bool {
        matches!(self.state.as_str(), "queued" | "running" | "interrupted")
    }
}
struct State {
    previews: HashMap<String, Preview>,
    operations: Vec<Operation>,
}
pub struct Broker {
    state: Mutex<State>,
    cache: Mutex<Value>,
    state_dir: PathBuf,
    admission: Mutex<()>,
    instance_id: String,
}
fn atomic_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let tmp = path.with_extension("new");
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&tmp)?;
    serde_json::to_writer(&mut file, value)?;
    file.write_all(b"\n")?;
    file.sync_all()?;
    fs::rename(tmp, path)?;
    fs::File::open(path.parent().ok_or("missing parent")?)?.sync_all()?;
    Ok(())
}
impl Broker {
    pub fn open(dir: PathBuf) -> Result<Arc<Self>> {
        fs::create_dir_all(&dir)?;
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700))?;
        let operations = match fs::read(dir.join("operations.json")) {
            Ok(b) => serde_json::from_slice(&b)?,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => return Err(e.into()),
        };
        Ok(Arc::new(Self {
            state: Mutex::new(State {
                previews: HashMap::new(),
                operations,
            }),
            cache: Mutex::new(Value::Null),
            state_dir: dir,
            admission: Mutex::new(()),
            instance_id: id(),
        }))
    }
    fn persist(&self, state: &State) -> ApiResult<()> {
        atomic_json(&self.state_dir.join("operations.json"), &state.operations).map_err(Into::into)
    }
    pub fn refresh(&self) {
        let names = crate::MAPS
            .iter()
            .map(|s| s.to_string())
            .collect::<Vec<_>>();
        let maps = observations(&names);
        let u = crate::updates::load();
        let old_revision = self.cache.lock().unwrap()["revision"].as_u64().unwrap_or(0);
        let value = json!({"instanceId":self.instance_id,"revision":old_revision + 1, "observedAt":timestamp(seconds()), "observedEpoch":seconds(), "staleAfterSeconds":15,
            "maps":maps, "update":{"installedBuild":u.installed.map(|v|v.to_string()), "availableBuild":u.available.map(|v|v.to_string()), "checkedAt":if u.checked == 0 {None} else {Some(timestamp(u.checked))}, "error":clean(&u.error)},
            "componentErrors":[]});
        *self.cache.lock().unwrap() = value;
        let mut state = self.state.lock().unwrap();
        jobs::reconcile(&self.state_dir, &mut state.operations);
        let _ = self.persist(&state);
    }
    fn fresh(&self) -> ApiResult<()> {
        let cache = self.cache.lock().unwrap();
        if cache.is_null()
            || seconds().saturating_sub(cache["observedEpoch"].as_u64().unwrap_or(0)) > 15
        {
            return Err(ApiError::new(
                503,
                "stale_status",
                "Waiting for fresh installation observations",
            ));
        }
        Ok(())
    }
    fn validate_source(&self, action: &Action) -> ApiResult<()> {
        if action.kind == Kind::Restore {
            let rows = crate::snapshots::list_bounded(configured(&action.target)?)?;
            if !rows
                .iter()
                .any(|r| Some(&r.name) == action.snapshot_name.as_ref())
            {
                return Err(ApiError::new(
                    404,
                    "unknown_snapshot",
                    "Snapshot no longer exists on this map",
                ));
            }
        }
        Ok(())
    }
    fn preview(&self, action: Action) -> ApiResult<Value> {
        let _admission = self
            .admission
            .try_lock()
            .map_err(|_| ApiError::conflict("Another action or confirmation is being checked"))?;
        self.fresh()?;
        if !action.disruptive() {
            return Err(ApiError::bad("This action does not need a preview"));
        }
        let names = action.targets()?;
        self.validate_source(&action)?;
        let rows = observations(&names);
        if rows.iter().any(|r| r["serviceState"] == "unknown") {
            return Err(ApiError::new(
                503,
                "unknown_state",
                "Cannot confirm unavailable map state",
            ));
        }
        let unknown = rows.iter().any(|r| r["players"]["count"].is_null());
        let preview_id = id();
        let expires = seconds() + 30;
        let data = json!({"id":preview_id,"action":action,"affectedMaps":names,"playerObservations":rows,"unknownPlayers":unknown,"observedAt":timestamp(seconds()),"expiresAt":timestamp(expires)});
        let mut state = self.state.lock().unwrap();
        state.previews.retain(|_, p| p.expires > seconds());
        if state.previews.len() >= 128 {
            return Err(ApiError::new(
                429,
                "capacity",
                "Too many open confirmations",
            ));
        }
        state.previews.insert(
            preview_id,
            Preview {
                data: data.clone(),
                action,
                fingerprint: fingerprint(&rows),
                expires,
            },
        );
        Ok(data)
    }
    fn submit(&self, submission: Submission) -> ApiResult<(u16, Value)> {
        let _admission = self.admission.try_lock().map_err(|_| {
            ApiError::conflict("Another action is being admitted; retry explicitly")
        })?;
        if !valid_id(&submission.request_id) {
            return Err(ApiError::bad("Invalid request ID"));
        }
        let targets = submission.action.targets()?;
        {
            let mut state = self.state.lock().unwrap();
            jobs::reconcile(&self.state_dir, &mut state.operations);
            if let Some(op) = state
                .operations
                .iter()
                .find(|o| o.request_id == submission.request_id)
            {
                if op.submission.as_ref() != Some(&submission) {
                    return Err(ApiError::conflict(
                        "Request ID already belongs to a different intent",
                    ));
                }
                return Ok((200, public_operation(op)));
            }
            if state
                .operations
                .iter()
                .any(|op| jobs::conflicts(op, &submission.action, &targets))
            {
                return Err(ApiError::conflict(
                    "An overlapping operation is still active or requires inspection",
                ));
            }
        }
        self.fresh()?;
        self.validate_source(&submission.action)?;
        let rows = observations(&targets);
        if rows
            .iter()
            .any(|r| r["guarded"] == true || r["serviceState"] == "unknown")
        {
            return Err(ApiError::conflict(
                "Map is guarded or service state is unavailable",
            ));
        }
        let mut state = self.state.lock().unwrap();
        if submission.action.disruptive() {
            let key = submission
                .preview_id
                .as_ref()
                .ok_or_else(|| ApiError::bad("Confirmation preview required"))?;
            let p = state.previews.get(key).ok_or_else(|| {
                ApiError::conflict("Confirmation missing or consumed; prepare a new preview")
            })?;
            p.validate(&submission, &rows, seconds())?;
        } else if submission.preview_id.is_some() {
            return Err(ApiError::bad("Unexpected confirmation reference"));
        }
        if state.operations.iter().filter(|o| o.reserving()).count() >= 64 {
            return Err(ApiError::new(429, "capacity", "Operation capacity reached"));
        }
        let op = Operation {
            id: id(),
            request_id: submission.request_id.clone(),
            action: submission.action.clone(),
            affected_maps: targets,
            state: "queued".into(),
            stage: "Queued for systemd".into(),
            accepted_at: timestamp(seconds()),
            finished_at: None,
            error: None,
            per_map_results: Vec::new(),
            invocation_id: None,
            submission: Some(submission.clone()),
        };
        // Durable intent first; a crash in the dispatch gap is reconciled, never replayed.
        atomic_json(&self.state_dir.join(format!("intent-{}.json", op.id)), &op)?;
        state.operations.push(op.clone());
        self.persist(&state)?;
        if let Some(key) = &submission.preview_id {
            state.previews.remove(key);
        }
        if let Err(e) = jobs::dispatch(&self.state_dir, &op) {
            let entry = state.operations.last_mut().unwrap();
            // A timeout could mean systemd accepted the worker. Keep its reservation.
            entry.state = "interrupted".into();
            entry.stage = "Dispatch outcome uncertain; inspect operation worker".into();
            entry.error = Some(clean(&e.to_string()));
        }
        self.persist(&state)?;
        Ok((202, public_operation(state.operations.last().unwrap())))
    }
    pub fn handle(&self, request: Request) -> Reply {
        let lookup_by_request = matches!(&request, Request::Lookup { .. });
        let result: ApiResult<(u16, Value)> = (|| match request {
            Request::Status => {
                let mut value = self.cache.lock().unwrap().clone();
                if value.is_null() {
                    return Err(ApiError::new(
                        503,
                        "initializing",
                        "Collecting initial observations",
                    ));
                }
                let state = self.state.lock().unwrap();
                value["activeOperations"] = json!(
                    state
                        .operations
                        .iter()
                        .filter(|o| o.reserving())
                        .map(public_operation)
                        .collect::<Vec<_>>()
                );
                value["recentOperations"] = json!(
                    state
                        .operations
                        .iter()
                        .rev()
                        .filter(|o| !o.reserving())
                        .take(100)
                        .map(public_operation)
                        .collect::<Vec<_>>()
                );
                Ok((200, value))
            }
            Request::Logs { map } => {
                configured(&map)?;
                Ok((
                    200,
                    json!({"mapId":map,"observedAt":timestamp(seconds()),"lines":crate::status::journal(&map),"truncated":true}),
                ))
            }
            Request::Snapshots { map, cursor, limit } => {
                let m = configured(&map)?;
                if !(1..=100).contains(&limit) {
                    return Err(ApiError::bad("Snapshot limit must be 1 to 100"));
                }
                let rows = crate::snapshots::list_bounded(m)?;
                let start = match cursor {
                    Some(c) => rows
                        .iter()
                        .position(|r| r.name == c)
                        .map(|n| n + 1)
                        .ok_or_else(|| {
                            ApiError::conflict("Snapshot cursor disappeared; refresh the list")
                        })?,
                    None => 0,
                };
                let entries = rows.iter().skip(start).take(limit).map(|r|json!({"name":r.name,"createdAt":timestamp(r.created),"classification":jobs::classification(&r.name)})).collect::<Vec<_>>();
                let next = if start + limit < rows.len() {
                    entries.last().map(|r| r["name"].clone())
                } else {
                    None
                };
                Ok((
                    200,
                    json!({"mapId":map,"observedAt":timestamp(seconds()),"policy":clean(&crate::snapshots::policy(m)),"entries":entries,"nextCursor":next,"error":null}),
                ))
            }
            Request::Preview { action } => self.preview(action).map(|v| (200, v)),
            Request::Submit { submission } => self.submit(submission),
            Request::Operation { id } | Request::Lookup { id } => {
                let state = self.state.lock().unwrap();
                state
                    .operations
                    .iter()
                    .find(|o| {
                        if lookup_by_request {
                            o.request_id == id
                        } else {
                            o.id == id
                        }
                    })
                    .map(|o| (200, public_operation(o)))
                    .ok_or_else(|| {
                        ApiError::new(
                            404,
                            "unknown_operation",
                            "No retained operation matches this ID",
                        )
                    })
            }
        })();
        match result {
            Ok((status, data)) => Reply { status, data },
            Err(e) => e.reply(),
        }
    }
}
fn public_operation(op: &Operation) -> Value {
    let mut v = serde_json::to_value(op).unwrap_or(Value::Null);
    if let Some(obj) = v.as_object_mut() {
        obj.remove("submission");
    }
    v
}

pub fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let dir = std::env::var_os("ARK_CONTROL_STATE")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/var/lib/ark-control".into());
    if args.first().map(String::as_str) == Some("work") {
        return jobs::work(&dir, args.get(1).ok_or("missing operation ID")?);
    }
    if !nix::unistd::Uid::effective().is_root() {
        return Err("broker requires root".into());
    }
    let uid: u32 = std::env::var("ARK_WEB_UID")?.parse()?;
    let socket = std::env::var("ARK_CONTROL_SOCKET")
        .unwrap_or_else(|_| "/run/ark-control/control.sock".into());
    let broker = Broker::open(dir)?;
    let polling = broker.clone();
    thread::spawn(move || {
        loop {
            polling.refresh();
            thread::sleep(Duration::from_secs(5));
        }
    });
    if Path::new(&socket).exists() {
        fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket)?;
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o660))?;
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let mut stream = stream?;
        let creds =
            nix::sys::socket::getsockopt(&stream, nix::sys::socket::sockopt::PeerCredentials)?;
        if creds.uid() != 0 && creds.uid() != uid {
            continue;
        }
        if active.fetch_add(1, Ordering::SeqCst) >= 16 {
            active.fetch_sub(1, Ordering::SeqCst);
            continue;
        }
        let broker = broker.clone();
        let active = active.clone();
        thread::spawn(move || {
            let _ = connection(&mut stream, &broker);
            active.fetch_sub(1, Ordering::SeqCst);
        });
    }
    Ok(())
}
fn connection(stream: &mut UnixStream, broker: &Broker) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    stream.set_write_timeout(Some(Duration::from_secs(10)))?;
    let request: Envelope = protocol::read_frame(stream, protocol::REQUEST_LIMIT)?;
    let reply = if request.version == 1 {
        broker.handle(request.request)
    } else {
        ApiError::bad("Unsupported protocol version").reply()
    };
    protocol::write_frame(stream, &reply, protocol::RESPONSE_LIMIT)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn confirmation_binds_target_players_snapshot_and_expiry() {
        let action = Action {
            kind: Kind::Restore,
            target: "island".into(),
            snapshot_name: Some("old_world".into()),
        };
        let rows = vec![
            json!({"id":"island","serviceState":"active","readiness":"ready","players":{"count":null},"guarded":false}),
        ];
        let preview = Preview {
            data: json!({"unknownPlayers":true}),
            action: action.clone(),
            fingerprint: fingerprint(&rows),
            expires: 100,
        };
        let mut submission = Submission {
            request_id: "example".into(),
            action,
            preview_id: Some("preview".into()),
            confirm_unknown_players: false,
        };
        assert_eq!(
            preview.validate(&submission, &rows, 99).unwrap_err().status,
            400
        );
        submission.confirm_unknown_players = true;
        assert!(preview.validate(&submission, &rows, 99).is_ok());
        assert_eq!(
            preview
                .validate(&submission, &rows, 100)
                .unwrap_err()
                .status,
            410
        );
        submission.action.snapshot_name = Some("different".into());
        assert_eq!(
            preview.validate(&submission, &rows, 99).unwrap_err().status,
            409
        );
        submission.action = preview.action.clone();
        let mut changed = rows.clone();
        changed[0]["players"]["count"] = json!(1);
        assert_eq!(
            preview
                .validate(&submission, &changed, 99)
                .unwrap_err()
                .status,
            409
        );
        changed = rows.clone();
        changed[0]["guarded"] = json!(true);
        assert_eq!(
            preview
                .validate(&submission, &changed, 99)
                .unwrap_err()
                .status,
            409
        );
        submission.action.target = "valguero".into();
        assert_eq!(
            preview.validate(&submission, &rows, 99).unwrap_err().status,
            409
        );
    }
    #[test]
    fn private_submission_details_never_escape_operation_view() {
        let op = Operation {
            id: "one".into(),
            request_id: "intent".into(),
            action: Action {
                kind: Kind::Start,
                target: "island".into(),
                snapshot_name: None,
            },
            affected_maps: vec!["island".into()],
            state: "queued".into(),
            stage: "Queued".into(),
            accepted_at: String::new(),
            finished_at: None,
            error: None,
            per_map_results: vec![],
            invocation_id: None,
            submission: None,
        };
        assert!(public_operation(&op).get("submission").is_none());
        let broker = Broker {
            state: Mutex::new(State {
                previews: HashMap::new(),
                operations: vec![op],
            }),
            cache: Mutex::new(Value::Null),
            state_dir: PathBuf::new(),
            admission: Mutex::new(()),
            instance_id: "test".into(),
        };
        assert_eq!(
            broker
                .handle(Request::Operation { id: "one".into() })
                .status,
            200
        );
        assert_eq!(
            broker
                .handle(Request::Lookup {
                    id: "intent".into()
                })
                .status,
            200
        );
        assert_eq!(
            broker
                .handle(Request::Operation {
                    id: "intent".into()
                })
                .status,
            404
        );
        assert_eq!(
            broker.handle(Request::Lookup { id: "one".into() }).status,
            404
        );
    }
}
