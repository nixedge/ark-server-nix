mod config;
mod rcon;
mod snapshots;
mod tui;
mod updates;

use std::{
    env,
    fs::{self, File, OpenOptions},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
const SERVER_DIR: &str = "/var/lib/ark/server";
static MAPS: std::sync::LazyLock<Vec<&'static str>> =
    std::sync::LazyLock::new(|| config::MAP_CONFIG.iter().map(|m| m.name).collect());
const ADVERTISING: &str = "Server has completed startup and is now advertising for join";

#[derive(Clone, Copy, Debug)]
struct Map {
    name: &'static str,
    title: &'static str,
    rcon: u16,
    level: &'static str,
    save_name: &'static str,
    game: u16,
    query: u16,
    session: &'static str,
}

fn map(name: &str) -> Result<Map> {
    let name = match name {
        "ast" => "astraeos",
        "val" => "valguero",
        other => other,
    };
    config::MAP_CONFIG
        .iter()
        .find(|m| m.name == name)
        .copied()
        .ok_or_else(|| "choose a configured map name".into())
}

fn server_dir() -> PathBuf {
    env::var_os("ARK_SERVER_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| config::value("server-dir", SERVER_DIR).into())
}

fn log_path(map: Map) -> PathBuf {
    PathBuf::from(format!("/var/log/ark-{}/server.log", map.name))
}
fn shutdown_marker(map: Map) -> PathBuf {
    PathBuf::from(format!("/run/ark-{}/shutdown-requested", map.name))
}

// Read the literal used by the existing launch command, without executing it.
fn admin_password(script: &str) -> Result<String> {
    script_password(script, "serveradminpassword=", false)
}
fn script_password(script: &str, key: &str, allow_empty: bool) -> Result<String> {
    let invocation = script
        .lines()
        .find(|line| {
            let line = line.trim_start();
            line.starts_with("wine ") || line.starts_with("exec wine ")
        })
        .ok_or("start.sh has no supported wine invocation")?;
    let lower = invocation.to_ascii_lowercase();
    let start = lower
        .find(key)
        .ok_or("start.sh has no administrator password")?
        + key.len();
    let value = &invocation[start..];
    let value = if let Some(value) = value.strip_prefix('"') {
        value.split('"').next().unwrap_or("")
    } else if let Some(value) = value.strip_prefix('\'') {
        value.split('\'').next().unwrap_or("")
    } else {
        value
            .split(|c: char| c == '?' || c.is_whitespace())
            .next()
            .unwrap_or("")
    };
    if (!allow_empty && value.is_empty()) || value.contains(['$', '`', '\\']) {
        return Err("administrator password must be a nonempty literal in start.sh".into());
    }
    Ok(value.into())
}

fn password() -> Result<String> {
    Ok(fs::read_to_string("/var/lib/ark/admin-password")?
        .trim()
        .to_owned())
}
fn launch_args(map: Map) -> Result<Vec<String>> {
    let admin = password()?;
    let join = fs::read_to_string("/var/lib/ark/server-password").unwrap_or_default();
    let base = config::value("save-base", "ArkServer");
    let players = config::value("max-players", "70");
    let travel = format!(
        "{}?ServerPassword={}?Sessionname={}?AltSaveDirectoryName={}?MaxPlayers={}?ServerAdminPassword={}",
        map.level,
        join.trim(),
        map.session,
        base,
        players,
        admin
    );
    let mut args = vec![
        "./ArkAscendedServer.exe".into(),
        travel,
        "-server".into(),
        "-log".into(),
        format!("-QueryPort={}", map.query),
        format!("-Port={}", map.game),
    ];
    let extras = config::value("extra-args", "-ServerPlatform=ALL");
    args.extend(extras.lines().filter(|s| !s.is_empty()).map(str::to_owned));
    wine_args(map, &args, &log_path(map))
}

fn redact(line: &str) -> String {
    let mut output = line.to_owned();
    for key in ["serveradminpassword=", "serverpassword=", "rconpassword="] {
        let mut offset = 0;
        loop {
            let lower = output.to_ascii_lowercase();
            let Some(found) = lower[offset..].find(key) else {
                break;
            };
            let start = offset + found + key.len();
            let rest = &output[start..];
            let end = if rest.starts_with(['"', '\'']) {
                let quote = rest.chars().next().unwrap();
                rest[1..]
                    .find(quote)
                    .map(|end| end + 2)
                    .unwrap_or(rest.len())
            } else {
                rest.find(|c: char| c == '?' || c.is_whitespace() || c == '"' || c == '\'')
                    .unwrap_or(rest.len())
            };
            output.replace_range(start..start + end, "[redacted]");
            offset = start + "[redacted]".len();
        }
    }
    output
}

fn notify(ready: bool, status: &str) {
    let mut command = Command::new("systemd-notify");
    if ready {
        command.arg("--ready");
    }
    let _ = command.arg(format!("--status={status}")).status();
}

fn check(status: process::ExitStatus, operation: &str) -> Result<()> {
    if status.success() {
        Ok(())
    } else {
        Err(format!("{operation} failed ({status})").into())
    }
}

fn forward(reader: impl Read + Send + 'static, prefix: &'static str) {
    thread::spawn(move || {
        for line in BufReader::new(reader).split(b'\n') {
            match line {
                Ok(line) => println!("[{prefix}] {}", redact(&String::from_utf8_lossy(&line))),
                Err(error) => {
                    eprintln!("{prefix} output: {error}");
                    break;
                }
            }
        }
    });
}

fn supervise(map: Map) -> Result<()> {
    snapshots::guard(map)?;
    let base = server_dir();
    if !base
        .join("ShooterGame/Binaries/Win64/ArkAscendedServer.exe")
        .is_file()
    {
        return Err("ARK installation is missing; inspect ark-update.service".into());
    }
    // Validate RCON credentials without printing or copying them into the store.
    let _ = password()?;
    let _update_guard = update_lock(false)?;
    snapshots::guard(map)?;
    match fs::remove_file(shutdown_marker(map)) {
        Ok(()) => (),
        Err(error) if error.kind() == io::ErrorKind::NotFound => (),
        Err(error) => return Err(error.into()),
    }
    let state = PathBuf::from(env::var("STATE_DIRECTORY")?);
    let prefix = state.join("wine");
    if !prefix.join("system.reg").is_file() {
        notify(false, "Preparing private Wine prefix");
        fs::create_dir_all(&prefix)?;
        check(
            Command::new("xvfb-run")
                .args(["-a", "sh", "-ec", "wineboot --init; wineserver -w"])
                .env("WINEPREFIX", &prefix)
                .env_remove("NOTIFY_SOCKET")
                .status()?,
            "Wine prefix initialization",
        )?;
    }
    let path = log_path(map);
    if path.exists() {
        fs::rename(&path, path.with_extension("previous.log"))?;
    }
    File::create(&path)?;
    let mut game_log = BufReader::new(File::open(&path)?);
    let args = launch_args(map)?;
    let mut child = Command::new("xvfb-run")
        .args(["-a", "-s", "-screen 0 640x480x24 -nolisten tcp"])
        .arg(env::var("ARK_WINE")?)
        .args(&args)
        .current_dir(base.join("ShooterGame/Binaries/Win64"))
        // Only the supervisor may report game readiness. Xvfb/Wine children
        // must not notify systemd that their own initialization means ARK is live.
        .env_remove("NOTIFY_SOCKET")
        .env("WINEPREFIX", &prefix)
        .env("ARK_MAP", map.name)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    forward(child.stdout.take().unwrap(), "wine");
    forward(child.stderr.take().unwrap(), "wine");
    notify(false, &format!("Loading {} ({})", map.title, map.save_name));
    let mut ready = false;
    loop {
        let mut line = String::new();
        while game_log.read_line(&mut line)? != 0 {
            let clean = redact(line.trim_end());
            println!("{clean}");
            if !ready && line.contains(ADVERTISING) {
                ready = true;
                notify(true, "Live: advertising for join");
            } else if !ready && line.contains("Full Startup:") {
                notify(false, "Map loaded; waiting for advertising");
            }
            line.clear();
        }
        if let Some(status) = child.try_wait()? {
            println!("{} server process exited ({status})", map.title);
            if status.code() == Some(1) && shutdown_marker(map).exists() {
                println!("Intentional DoExit completed after acknowledged SaveWorld");
                return Ok(());
            }
            return check(status, "ARK server");
        }
        thread::sleep(Duration::from_millis(400));
    }
}

fn update_lock(exclusive: bool) -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open("/var/lib/ark-steam/update.lock")?;
    if exclusive {
        file.try_lock()
            .map_err(|_| "ARK servers are running; stop ark.target before updating")?;
    } else {
        file.lock_shared()?;
    }
    Ok(file)
}

fn update_files() -> Result<()> {
    snapshots::any_maintenance()?;
    let _guard = update_lock(true)?;
    let _steam = updates::steam_lock()?;
    // Also refuse to update beneath a server started manually outside our units.
    for process in fs::read_dir("/proc")?.flatten() {
        if let Ok(comm) = fs::read_to_string(process.path().join("comm"))
            && comm.starts_with("ArkAscendedServ")
        {
            return Err("a manually started ARK server is still running".into());
        }
    }
    let mut child = Command::new("steamcmd")
        .arg("+@sSteamCmdForcePlatformType")
        .arg("windows")
        .arg("+force_install_dir")
        .arg(server_dir())
        .args(["+login", "anonymous", "+app_update", "2430930", "+quit"])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut confirmed = false;
    for line in BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line?;
        confirmed |= line.contains("Success! App '2430930'");
        println!("{line}");
    }
    check(child.wait()?, "SteamCMD update")?;
    if !confirmed {
        return Err("SteamCMD did not confirm a successful app 2430930 update".into());
    }
    Ok(())
}

fn wine_args(map: Map, args: &[String], path: &Path) -> Result<Vec<String>> {
    if args.len() < 2 || !args[0].ends_with("ArkAscendedServer.exe") {
        return Err("Wine shim only accepts the ARK server invocation".into());
    }
    let mut args = args.to_vec();
    args[1].push_str(&format!("?RCONEnabled=True?RCONPort={}", map.rcon));
    args.push(format!(
        "-abslog=Z:{}",
        path.to_string_lossy().replace('/', "\\")
    ));
    Ok(args)
}

fn wine(map: Map, args: &[String]) -> Result<()> {
    let args = wine_args(map, args, &log_path(map))?;
    Err(Command::new(env::var("ARK_WINE")?).args(args).exec().into())
}

fn query(map: Map, command: &str) -> Result<String> {
    rcon::command(map.rcon, &password()?, command)
}

fn player_count(reply: &str) -> Option<usize> {
    if reply.to_ascii_lowercase().contains("no players connected") {
        return Some(0);
    }
    let count = reply
        .lines()
        .filter(|line| {
            line.trim_start()
                .split_once('.')
                .map(|(number, _)| number.parse::<usize>().is_ok())
                .unwrap_or(false)
        })
        .count();
    (count > 0).then_some(count)
}

fn shutdown(map: Map) -> Result<()> {
    println!("Requesting SaveWorld for {}", map.title);
    query(map, "SaveWorld")?;
    println!("SaveWorld acknowledged; requesting DoExit");
    fs::write(
        shutdown_marker(map),
        "SaveWorld acknowledged; DoExit requested\n",
    )?;
    if let Err(error) = rcon::exit(map.rcon, &password()?) {
        fs::remove_file(shutdown_marker(map))?;
        return Err(error);
    }
    if let Ok(pid) = env::var("MAINPID") {
        let pid: u32 = pid.parse()?;
        let started = Instant::now();
        while Path::new(&format!("/proc/{pid}")).exists() {
            if started.elapsed() > Duration::from_secs(600) {
                return Err("server did not exit within ten minutes".into());
            }
            thread::sleep(Duration::from_secs(1));
        }
    }
    Ok(())
}

#[derive(Clone, Debug)]
struct Status {
    map: Map,
    active: String,
    substate: String,
    players: Option<usize>,
    memory: Option<u64>,
    swap: Option<u64>,
    readiness: String,
    rcon_error: Option<String>,
}

fn inspect(map: Map) -> Status {
    let output = Command::new("systemctl")
        .args([
            "show",
            &format!("ark-{}.service", map.name),
            "--property=ActiveState,SubState,MemoryCurrent,MemorySwapCurrent,StatusText",
        ])
        .output();
    let output = match output {
        Ok(output) if output.status.success() => output,
        _ => {
            return Status {
                map,
                active: "unknown".into(),
                substate: String::new(),
                players: None,
                memory: None,
                swap: None,
                readiness: "Service status unavailable".into(),
                rcon_error: None,
            };
        }
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let property = |name: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("{name}=")))
            .unwrap_or("")
    };
    let active = property("ActiveState");
    let (players, rcon_error) = if active == "active" {
        match query(map, "ListPlayers") {
            Ok(reply) => (player_count(&reply), None),
            Err(error) => (None, Some(format!("RCON: {error}"))),
        }
    } else {
        (None, None)
    };
    let bytes = |name| {
        property(name)
            .parse::<u64>()
            .ok()
            .filter(|n| *n != u64::MAX)
    };
    Status {
        map,
        active: active.into(),
        substate: property("SubState").into(),
        players,
        memory: bytes("MemoryCurrent"),
        swap: bytes("MemorySwapCurrent"),
        readiness: property("StatusText").into(),
        rcon_error,
    }
}

fn memory_text(bytes: Option<u64>) -> String {
    bytes
        .map(|n| format!("{:.1} GiB", n as f64 / 1073741824.0))
        .unwrap_or_else(|| "-".into())
}

fn status(map: Map) -> String {
    let status = inspect(map);
    let players = status.players.map(|n| n.to_string()).unwrap_or_else(|| {
        if status.active == "active" {
            "?".into()
        } else {
            "-".into()
        }
    });
    format!(
        "{:<10} {:<12} {:<8} {:<10} {}",
        map.name,
        status.active,
        players,
        memory_text(status.memory),
        status.readiness
    )
}

fn dashboard() -> Result<()> {
    let workers: Vec<_> = MAPS
        .iter()
        .map(|name| {
            let map = map(name).unwrap();
            thread::spawn(move || status(map))
        })
        .collect();
    println!(
        "ARK Server\n\n{:<10} {:<12} {:<8} {:<10} READINESS",
        "MAP", "SERVICE", "PLAYERS", "MEMORY"
    );
    for worker in workers {
        println!("{}", worker.join().map_err(|_| "status worker failed")?);
    }
    println!(
        "\n? = RCON unavailable/unknown; live = server advertised readiness.\narkctl logs MAP | sudo arkctl start/stop/restart MAP|all"
    );
    io::stdout().flush()?;
    Ok(())
}

fn run() -> Result<()> {
    let args: Vec<String> = env::args().skip(1).collect();
    let action = args.first().map(String::as_str).unwrap_or("status");
    match action {
        "status" => dashboard(),
        "watch" | "tui" => tui::run(),
        "snapshots" => snapshots::dispatch(&args[1..]),
        "storage-init" => snapshots::initialize_storage(),
        "migrate-install" if args.get(2).map(String::as_str) == Some("--confirm-stopped") => {
            snapshots::migrate_install(Path::new(args.get(1).ok_or("missing source")?))
        }
        "update-files" => update_files(),
        "check-updates" => updates::check_updates(),
        "start-sequential" => updates::start_sequential(),
        "upgrade-service" => {
            if env::var("ARK_SERVICE_ROLE").as_deref() != Ok("upgrade") {
                return Err("use the TUI's confirmed update action; upgrade-service is an internal systemd entry point".into());
            }
            updates::upgrade()
        }
        "supervise" | "wine" | "shutdown" => {
            let map = map(args.get(1).ok_or("missing map")?)?;
            match action {
                "supervise" => supervise(map),
                "wine" => wine(map, &args[2..]),
                _ => shutdown(map),
            }
        }
        "logs" => {
            let map = map(args.get(1).ok_or("missing map")?)?;
            Err(Command::new("journalctl")
                .args(["-fu", &format!("ark-{}.service", map.name)])
                .exec()
                .into())
        }
        "start" | "stop" | "restart" => {
            let selected = args.get(1).ok_or("missing map or all")?;
            let unit = if selected == "all" {
                "ark.target".into()
            } else {
                format!("ark-{}.service", map(selected)?.name)
            };
            Err(Command::new("systemctl")
                .args([action, &unit])
                .exec()
                .into())
        }
        _ => Err("usage: arkctl [status|watch|logs MAP|start/stop/restart MAP|all]".into()),
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("arkctl: {error}");
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_runtime_password_without_executing_shell() {
        assert_eq!(
            admin_password("wine app.exe Map?ServerAdminPassword=\"example value\" -log").unwrap(),
            "example value"
        );
        assert_eq!(
            admin_password("wine app.exe Map?ServerAdminPassword=sample?Port=7777").unwrap(),
            "sample"
        );
        assert!(admin_password("wine app.exe Map?ServerAdminPassword=\"$SECRET\"").is_err());
    }

    #[test]
    fn redacts_quoted_unquoted_and_mixed_case_credentials() {
        assert_eq!(
            redact("Map?ServerPassword=join?ServerAdminPassword=\"admin pass\" -log"),
            "Map?ServerPassword=[redacted]?ServerAdminPassword=[redacted] -log"
        );
        assert_eq!(
            redact("rconpassword='secret' other"),
            "rconpassword=[redacted] other"
        );
        assert_eq!(redact("ordinary log line"), "ordinary log line");
    }

    #[test]
    fn preserves_launch_arguments_and_adds_unique_rcon_and_log() {
        let args = vec![
            "./ArkAscendedServer.exe".into(),
            "Astraeos_WP?AltSaveDirectoryName=ArkServer?ServerPassword=example".into(),
            "-clusterID=example-cluster".into(),
        ];
        let result = wine_args(
            map("ast").unwrap(),
            &args,
            Path::new("/var/log/ark-ast/server.log"),
        )
        .unwrap();
        assert_eq!(
            result[1],
            format!("{}?RCONEnabled=True?RCONPort=27026", args[1])
        );
        assert_eq!(result[2], args[2]);
        assert_eq!(result[3], "-abslog=Z:\\var\\log\\ark-ast\\server.log");
        assert!(map("other").is_err());
    }

    #[test]
    fn counts_real_responses_without_inventing_empty_counts() {
        assert_eq!(player_count("No Players Connected"), Some(0));
        assert_eq!(player_count("0. Alice, id1\n1. Bob, id2\n"), Some(2));
        assert_eq!(player_count("unknown command"), None);
        assert_eq!(player_count(""), None);
    }
}
