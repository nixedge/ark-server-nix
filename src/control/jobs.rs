use super::*;
use std::{fs::OpenOptions, process::Command};

pub(super) fn conflicts(op: &Operation, action: &Action, targets: &[String]) -> bool {
    if !op.reserving() {
        return false;
    }
    if op.action.kind == Kind::Upgrade || action.kind == Kind::Upgrade {
        return true;
    }
    if op.action.kind == Kind::CheckUpdates || action.kind == Kind::CheckUpdates {
        return op.action.kind == action.kind;
    }
    op.affected_maps.iter().any(|n| targets.contains(n))
}
pub(super) fn classification(name: &str) -> &'static str {
    if name.starts_with("arkctl_before_") {
        "safety"
    } else if name.starts_with("arkctl_migration_") {
        "migration"
    } else if name.starts_with("manual") {
        "manual"
    } else if name.starts_with("autosnap_") {
        if name.ends_with("_frequently") {
            "frequent"
        } else if name.ends_with("_hourly") {
            "hourly"
        } else if name.ends_with("_daily") {
            "daily"
        } else if name.ends_with("_monthly") {
            "monthly"
        } else {
            "other"
        }
    } else {
        "other"
    }
}
fn unit(id: &str) -> String {
    format!("ark-control-op-{id}.service")
}
pub(super) fn dispatch(dir: &Path, op: &Operation) -> Result<()> {
    let exe = std::env::current_exe()?;
    bounded(
        "systemd-run",
        &[
            "--quiet",
            "--no-block",
            &format!("--unit={}", unit(&op.id)),
            "--property=Type=oneshot",
            "--property=RemainAfterExit=yes",
            "--property=TimeoutStartSec=90min",
            "--property=UMask=0077",
            &format!("--setenv=PATH={}", std::env::var("PATH")?),
            &format!("--setenv=ARK_CONTROL_STATE={}", dir.display()),
            exe.to_str().ok_or("invalid executable path")?,
            "work",
            &op.id,
        ],
        5,
        16384,
    )?;
    Ok(())
}
pub(super) fn reconcile(dir: &Path, ops: &mut Vec<Operation>) {
    for op in ops.iter_mut().filter(|o| o.reserving()) {
        if let Ok(bytes) = fs::read(dir.join(format!("result-{}.json", op.id))) {
            if let Ok(result) = serde_json::from_slice::<Operation>(&bytes)
                && result.id == op.id
            {
                *op = result;
            }
            continue;
        }
        if let Ok(bytes) = fs::read(dir.join(format!("progress-{}.json", op.id)))
            && let Ok(progress) = serde_json::from_slice::<Operation>(&bytes)
            && progress.id == op.id
        {
            *op = progress;
        }
        let text = bounded(
            "systemctl",
            &[
                "show",
                &unit(&op.id),
                "-p",
                "ActiveState,InvocationID,Result,LoadState",
            ],
            2,
            16384,
        )
        .unwrap_or_default();
        let prop = |key: &str| {
            text.lines()
                .find_map(|l| l.strip_prefix(&format!("{key}=")))
                .unwrap_or("")
        };
        if !prop("InvocationID").is_empty() {
            op.invocation_id = Some(prop("InvocationID").into());
        }
        if matches!(prop("ActiveState"), "activating" | "active") {
            // An active/exited worker without its durable result is uncertain, not successful.
            if prop("ActiveState") == "activating" {
                op.state = "running".into();
            } else {
                op.state = "interrupted".into();
                op.stage = "Worker exited without a durable result; inspect its journal".into();
            }
        } else {
            op.state = "interrupted".into();
            op.stage =
                "Worker missing or failed without a result; inspect before further controls".into();
        }
    }
    let mut terminal = ops.iter().filter(|o| !o.reserving()).count();
    ops.retain(|o| {
        if !o.reserving() && terminal > 100 {
            terminal -= 1;
            for prefix in ["intent", "progress", "result"] {
                let _ = fs::remove_file(dir.join(format!("{prefix}-{}.json", o.id)));
            }
            let _ = fs::remove_file(dir.join(format!("worker-{}.lock", o.id)));
            // Release only this exact completed transient worker; never target game units here.
            let _ = bounded("systemctl", &["stop", &unit(&o.id)], 2, 16384);
            let _ = bounded("systemctl", &["reset-failed", &unit(&o.id)], 2, 16384);
            false
        } else {
            true
        }
    });
}
fn service(verb: &str, name: &str) -> Result<()> {
    // systemctl waits for this job's completion, including very short-lived oneshots.
    // No --no-block: its exit status is the actual job result.
    let status = Command::new("systemctl")
        .args(["--no-ask-password", verb, name])
        .status()?;
    crate::check(status, "systemd operation")?;
    // A stop job can finish even when ExecStop failed. Never describe that as
    // a clean save/shutdown merely because the systemctl job itself returned 0.
    let properties = bounded(
        "systemctl",
        &["show", name, "-p", "Result,ActiveState,StatusText"],
        2,
        16384,
    )?;
    let property = |key: &str| {
        properties
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .unwrap_or("")
    };
    if property("Result") != "success" {
        return Err("Service did not complete successfully; inspect its journal".into());
    }
    if verb == "stop" && property("ActiveState") != "inactive" {
        return Err("Service did not become inactive".into());
    }
    Ok(())
}
fn shared_workflow() -> Result<fs::File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open("/run/ark-upgrade.lock")?;
    file.try_lock_shared()
        .map_err(|_| "an update, migration or restore is running")?;
    Ok(file)
}
fn execute(dir: &Path, op: &mut Operation) -> Result<()> {
    if op.action.kind == Kind::Upgrade {
        op.stage = "Stopping all maps, updating once, then starting sequentially".into();
        atomic_json(&dir.join(format!("progress-{}.json", op.id)), op)?;
        return service("start", "ark-upgrade.service");
    }
    if op.action.kind == Kind::CheckUpdates {
        return service("start", "ark-update-check.service");
    }
    if op.action.kind == Kind::Restore {
        let m = configured(&op.action.target).map_err(|e| e.message)?;
        op.stage = format!(
            "Restoring {}; shared config and clusters are outside this restore",
            m.name
        );
        atomic_json(&dir.join(format!("progress-{}.json", op.id)), op)?;
        return crate::snapshots::request_restore_wait(
            m,
            op.action
                .snapshot_name
                .as_deref()
                .ok_or("missing snapshot")?,
        );
    }
    let _workflow = shared_workflow()?;
    let mut failed = false;
    for name in op.affected_maps.clone() {
        op.stage = format!("{:?}: {name}", op.action.kind);
        atomic_json(&dir.join(format!("progress-{}.json", op.id)), op)?;
        let m = configured(&name).map_err(|e| e.message)?;
        let result = (|| -> Result<()> {
            let _map_lock = crate::snapshots::control_lock(m)?;
            crate::snapshots::guard(m)?;
            let (verb, unit) = op.action.kind.service(&name);
            service(verb, &unit)
        })();
        if result.is_err() {
            failed = true;
        }
        op.per_map_results.push(json!({"mapId":name,"state":if result.is_ok(){"succeeded"}else{"failed"},"error":result.err().map(|e|clean(&e.to_string()))}));
    }
    if failed {
        Err("One or more map operations failed; inspect individual results".into())
    } else {
        Ok(())
    }
}
pub(super) fn work(dir: &Path, id: &str) -> Result<()> {
    if !nix::unistd::Uid::effective().is_root() || !valid_id(id) {
        return Err("invalid worker invocation".into());
    }
    let mut op: Operation =
        serde_json::from_slice(&fs::read(dir.join(format!("intent-{id}.json")))?)?;
    if op.id != id {
        return Err("operation identity mismatch".into());
    }
    op.action.targets().map_err(|e| e.message)?;
    // Lock a per-intent file for the full operation; a manually duplicated worker cannot replay it.
    let lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(dir.join(format!("worker-{id}.lock")))?;
    lock.try_lock()
        .map_err(|_| "operation worker already running")?;
    if dir.join(format!("result-{id}.json")).exists() {
        return Err("operation already completed".into());
    }
    op.state = "running".into();
    op.stage = "Running".into();
    op.invocation_id = std::env::var("INVOCATION_ID").ok();
    atomic_json(&dir.join(format!("progress-{id}.json")), &op)?;
    let result = execute(dir, &mut op);
    op.state = if result.is_ok() {
        "succeeded"
    } else {
        "failed"
    }
    .into();
    op.stage = if result.is_ok() {
        "Complete"
    } else {
        "Failed; inspect operation and service journals"
    }
    .into();
    op.finished_at = Some(timestamp(seconds()));
    op.error = result.as_ref().err().map(|e| clean(&e.to_string()));
    atomic_json(&dir.join(format!("result-{id}.json")), &op)?;
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    fn op(kind: Kind) -> Operation {
        Operation {
            id: "one".into(),
            request_id: "r".into(),
            action: Action {
                kind,
                target: "island".into(),
                snapshot_name: None,
            },
            affected_maps: vec!["island".into()],
            state: "running".into(),
            stage: String::new(),
            accepted_at: String::new(),
            finished_at: None,
            error: None,
            per_map_results: vec![],
            invocation_id: None,
            submission: None,
        }
    }
    #[test]
    fn conflicts_reserve_uncertain_work_and_allow_independent_maps() {
        let mut o = op(Kind::Restore);
        assert!(!conflicts(
            &o,
            &Action {
                kind: Kind::Start,
                target: "valguero".into(),
                snapshot_name: None
            },
            &["valguero".into()]
        ));
        assert!(conflicts(&o, &o.action, &["island".into()]));
        o.state = "interrupted".into();
        assert!(conflicts(&o, &o.action, &["island".into()]));
        o.state = "failed".into();
        assert!(!conflicts(&o, &o.action, &["island".into()]));
    }
}
