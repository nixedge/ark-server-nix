use crate::{Map, player_count, query, redact};
use std::{
    io::Read,
    process::{Command, Stdio},
    thread,
};

#[derive(Clone, Debug)]
pub(crate) struct Status {
    pub map: Map,
    pub active: String,
    pub substate: String,
    pub players: Option<usize>,
    pub memory: Option<u64>,
    pub swap: Option<u64>,
    pub readiness: String,
    pub rcon_error: Option<String>,
}

pub fn clean(line: &str) -> String {
    redact(line)
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .take(2000)
        .collect()
}

/// Read fixed, finite command output with both an output ceiling and a deadline.
/// The timeout process also bounds descendants that retain the output pipe.
pub(crate) fn bounded(
    program: &str,
    args: &[&str],
    seconds: u64,
    cap: usize,
) -> crate::Result<String> {
    let mut child = Command::new("timeout")
        .args(["--kill-after=1", &seconds.to_string(), program])
        .args(args)
        .env("SYSTEMD_COLORS", "0")
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut pipe = child.stdout.take().ok_or("missing output pipe")?;
    let reader = thread::spawn(move || {
        let mut data = Vec::new();
        let result = (&mut pipe).take(cap as u64 + 1).read_to_end(&mut data);
        (result, data)
    });
    let (result, data) = reader.join().map_err(|_| "output reader failed")?;
    if data.len() > cap {
        let _ = child.kill();
    }
    let status = child.wait()?;
    result?;
    if data.len() > cap {
        return Err("command output limit exceeded".into());
    }
    if !status.success() {
        return Err("probe or operation failed/timed out; inspect the service journal".into());
    }
    Ok(String::from_utf8(data)?)
}

pub(crate) fn inspect(map: Map) -> Status {
    let text = bounded(
        "systemctl",
        &[
            "show",
            &format!("ark-{}.service", map.name),
            "--property=ActiveState,SubState,MemoryCurrent,MemorySwapCurrent,StatusText",
        ],
        2,
        16384,
    );
    let text = text.unwrap_or_default();
    let property = |name: &str| {
        text.lines()
            .find_map(|l| l.strip_prefix(&format!("{name}=")))
            .unwrap_or("")
    };
    let active = match property("ActiveState") {
        "" => "unknown",
        s => s,
    };
    let (players, rcon_error) = if active == "active" {
        match query(map, "ListPlayers") {
            Ok(reply) => (player_count(&reply), None),
            Err(e) => (None, Some(clean(&format!("RCON: {e}")))),
        }
    } else {
        (None, None)
    };
    let bytes = |name| {
        property(name)
            .parse::<u64>()
            .ok()
            .filter(|v| *v != u64::MAX)
    };
    Status {
        map,
        active: active.into(),
        substate: property("SubState").into(),
        players,
        memory: bytes("MemoryCurrent"),
        swap: bytes("MemorySwapCurrent"),
        readiness: clean(property("StatusText")),
        rcon_error,
    }
}

pub(crate) fn journal(name: &str) -> Vec<String> {
    bounded(
        "journalctl",
        &[
            "-u",
            &format!("ark-{name}.service"),
            "-n",
            "200",
            "--no-pager",
            "-o",
            "cat",
        ],
        2,
        512_000,
    )
    .map(|t| t.lines().map(clean).collect())
    .unwrap_or_else(|_| vec!["Journal unavailable".into()])
}
