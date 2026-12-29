//! Per-map filesystem snapshots. All destructive entry points require root and an
//! explicit request; timers never stop a map. No credentials are persisted here.
use crate::{Map, Result, check, map, query};
use std::{
    env,
    fs::{self, File, OpenOptions},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

fn state(map: Map) -> PathBuf {
    PathBuf::from(format!("/var/lib/ark-snapshots/{}", map.name))
}
fn config_dir(map: Map) -> PathBuf {
    env::var_os("ARK_SNAPSHOT_CONFIG")
        .map(PathBuf::from)
        .unwrap_or_else(|| "/etc/ark-snapshots".into())
        .join(map.name)
}
fn root() -> Result<()> {
    if fs::metadata("/proc/self")?.uid() != 0 {
        return Err("snapshot controls require root".into());
    }
    Ok(())
}
#[derive(Clone)]
struct Config {
    dataset: String,
    path: PathBuf,
    world: String,
}
impl Config {
    fn load(map: Map) -> Result<Self> {
        let dir = config_dir(map);
        let dataset = fs::read_to_string(dir.join("dataset"))?.trim().to_string();
        let path = PathBuf::from(fs::read_to_string(dir.join("path"))?.trim());
        let world = fs::read_to_string(dir.join("world"))?.trim().to_string();
        if !dataset.contains('/')
            || dataset.starts_with('-')
            || !dataset
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"/_-.".contains(&b))
            || !path.is_absolute()
            || !valid_name(&world)
        {
            return Err("invalid snapshot configuration".into());
        }
        Ok(Self {
            dataset,
            path,
            world,
        })
    }
}
pub(crate) fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() < 240
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.:".contains(&b))
}
fn zfs() -> Command {
    // Match the booted kernel module when available; wrapper supplies fallback.
    let live = Path::new("/run/booted-system/sw/bin/zfs");
    Command::new(if live.is_file() {
        live.as_os_str()
    } else {
        std::ffi::OsStr::new("zfs")
    })
}
fn output(command: &mut Command) -> Result<String> {
    let output = command.output()?;
    if !output.status.success() {
        return Err(format!(
            "{}: {}",
            command.get_program().to_string_lossy(),
            String::from_utf8_lossy(&output.stderr).trim()
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?.trim().to_string())
}
fn run(command: &mut Command) -> Result<()> {
    check(command.status()?, "snapshot operation")
}
pub(crate) fn control_lock(map: Map) -> Result<File> {
    root()?;
    fs::create_dir_all(state(map))?;
    fs::set_permissions(state(map), fs::Permissions::from_mode(0o700))?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .mode(0o600)
        .open(state(map).join("operation.lock"))?;
    file.try_lock()
        .map_err(|_| "another snapshot/migration/restore operation is running")?;
    Ok(file)
}
fn active(map: Map) -> Result<bool> {
    let value = output(Command::new("systemctl").args([
        "show",
        &format!("ark-{}.service", map.name),
        "-p",
        "ActiveState",
        "--value",
    ]))?;
    match value.as_str() {
        "active" => Ok(true),
        "inactive" | "failed" => Ok(false),
        _ => Err(format!("{} is {value}; retry when stable", map.name).into()),
    }
}
pub fn workflow_lock() -> Result<File> {
    root()?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open("/run/ark-upgrade.lock")?;
    file.try_lock()
        .map_err(|_| "an ARK update, migration or restore is running")?;
    Ok(file)
}
fn mounted(cfg: &Config) -> Result<()> {
    let source = output(
        Command::new("findmnt")
            .args(["-rn", "-M"])
            .arg(&cfg.path)
            .args(["-o", "SOURCE"]),
    )
    .map_err(|error| {
        format!(
            "expected {} mounted at {}: {error}",
            cfg.dataset,
            cfg.path.display()
        )
    })?;
    if source != cfg.dataset {
        return Err(format!(
            "refusing access: expected {} mounted at {}",
            cfg.dataset,
            cfg.path.display()
        )
        .into());
    }
    let children = output(zfs().args([
        "list",
        "-Hr",
        "-t",
        "filesystem,volume",
        "-o",
        "name",
        &cfg.dataset,
    ]))?;
    if children.lines().count() != 1 {
        return Err("nested datasets are not supported for per-map recovery".into());
    }
    Ok(())
}
/// Called by the unprivileged game supervisor before accessing saves.
pub fn guard(map: Map) -> Result<()> {
    // Existence is visible through the root-owned parent; contents stay private.
    let base = PathBuf::from(format!("/var/lib/ark-snapshot-guards/{}", map.name));
    if base.join("maintenance").try_exists()? {
        return Err(
            "map is in snapshot maintenance; inspect its journal before clearing the guard".into(),
        );
    }
    if base.join("migrated").try_exists()? {
        mounted(&Config::load(map)?)?;
    }
    Ok(())
}
fn guard_dir(map: Map) -> Result<PathBuf> {
    let path = PathBuf::from(format!("/var/lib/ark-snapshot-guards/{}", map.name));
    fs::create_dir_all(&path)?;
    fs::set_permissions(path.parent().unwrap(), fs::Permissions::from_mode(0o755))?;
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755))?;
    Ok(path)
}
pub fn any_maintenance() -> Result<()> {
    for name in crate::MAPS.iter().copied() {
        guard(map(name)?)?;
    }
    Ok(())
}
pub fn mount(map: Map) -> Result<()> {
    root()?;
    let base = guard_dir(map)?;
    if !base.join("migrated").exists() {
        return Ok(());
    }
    let cfg = Config::load(map)?;
    if mounted(&cfg).is_ok() {
        return Ok(());
    }
    // Underlying directory must remain empty; never hide real saves.
    if fs::read_dir(&cfg.path)?.next().is_some() {
        return Err("mount target is not empty; refusing to hide files".into());
    }
    run(Command::new("mount")
        .args(["-t", "zfs"])
        .arg(&cfg.dataset)
        .arg(&cfg.path))?;
    mounted(&cfg)
}
fn fingerprint(path: &Path) -> Result<(SystemTime, u64)> {
    let meta = fs::metadata(path)?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("world save is missing or empty".into());
    }
    Ok((meta.modified()?, meta.len()))
}
pub fn save(map: Map) -> Result<()> {
    root()?;
    guard(map)?;
    if !active(map)? {
        return Err("map is stopped; no SaveWorld request was sent".into());
    }
    let cfg = Config::load(map)?;
    let world = cfg.path.join(&cfg.world);
    let before = fingerprint(&world)?;
    let _reply = query(map, "SaveWorld")?;
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let after = fingerprint(&world)?;
        if after != before {
            thread::sleep(Duration::from_secs(2));
            if fingerprint(&world)? == after {
                run(Command::new("sync").arg("-f").arg(&world))?;
                println!(
                    "{}: SaveWorld acknowledged; world file updated and stable",
                    map.name
                );
                return Ok(());
            }
        }
        if Instant::now() >= deadline {
            return Err("SaveWorld replied but a completed world-file change was not observed; snapshot skipped".into());
        }
        thread::sleep(Duration::from_secs(1));
    }
}
pub fn save_hook(map: Map) -> Result<()> {
    root()?;
    // Persist a failure sentinel first: a timeout/signal must not be mistaken
    // for a successful save by Sanoid (which can return zero after a hook fails).
    let error_file = state(map).join("save-error");
    fs::write(
        &error_file,
        "SaveWorld hook did not finish; snapshot skipped",
    )?;
    let cfg = Config::load(map)?;
    let result = mounted(&cfg).and_then(|_| {
        if active(map)? {
            save(map)
        } else {
            println!(
                "{}: stopped map; snapshot contains existing disk saves",
                map.name
            );
            Ok(())
        }
    });
    if let Err(ref error) = result {
        fs::write(&error_file, error.to_string())?;
    } else {
        fs::remove_file(&error_file)?;
    }
    result
}
pub fn cycle(map: Map) -> Result<()> {
    let _lock = control_lock(map)?;
    guard(map)?;
    if !guard_dir(map)?.join("migrated").exists() {
        println!("{}: not migrated; skipping snapshots", map.name);
        return Ok(());
    }
    mounted(&Config::load(map)?)?;
    let error = state(map).join("save-error");
    if error.exists() {
        fs::remove_file(&error)?;
    }
    let cache = state(map).join("cache");
    fs::create_dir_all(&cache)?;
    for phase in ["--take-snapshots", "--prune-snapshots"] {
        run(Command::new("sanoid")
            .arg(phase)
            .arg("--verbose")
            .arg("--force-update")
            .arg("--configdir")
            .arg(config_dir(map))
            .arg("--cache-dir")
            .arg(&cache)
            .arg("--run-dir")
            .arg(state(map))
            .env("TZ", "UTC"))?;
        if error.exists() {
            return Err(fs::read_to_string(&error)?.into());
        }
    }
    Ok(())
}
#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub created: u64,
    pub used: u64,
}
pub fn policy(map: Map) -> String {
    fs::read_to_string(config_dir(map).join("policy"))
        .unwrap_or_else(|_| "Snapshot policy not configured".into())
}
pub fn list(map: Map) -> Result<Vec<Entry>> {
    let cfg = Config::load(map)?;
    let text = output(zfs().args([
        "list",
        "-Hpt",
        "snapshot",
        "-o",
        "name,creation,used",
        "-s",
        "creation",
        "-d",
        "1",
        &cfg.dataset,
    ]))?;
    let prefix = format!("{}@", cfg.dataset);
    let mut rows = Vec::new();
    for line in text.lines() {
        let parts: Vec<_> = line.split('\t').collect();
        if parts.len() == 3
            && let Some(name) = parts[0].strip_prefix(&prefix)
            && valid_name(name)
        {
            rows.push(Entry {
                name: name.into(),
                created: parts[1].parse()?,
                used: parts[2].parse()?,
            });
        }
    }
    rows.reverse();
    Ok(rows)
}
fn safety(cfg: &Config, purpose: &str) -> Result<String> {
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let name = format!("{}@arkctl_{purpose}_{stamp}", cfg.dataset);
    run(zfs().args(["snapshot", &name]))?;
    Ok(name)
}
fn maintenance(map: Map, was_running: bool) -> Result<()> {
    // Block new starts and upgrade requests before stopping the selected map.
    let guard = guard_dir(map)?.join("maintenance");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o644)
        .open(guard)?;
    run(Command::new("systemctl").args(["stop", &format!("ark-{}.service", map.name)]))?;
    if active(map)? {
        return Err("map did not stop".into());
    }
    if was_running {
        let result = output(Command::new("systemctl").args([
            "show",
            &format!("ark-{}.service", map.name),
            "-p",
            "Result",
            "--value",
        ]))?;
        if result != "success" {
            return Err(format!(
                "map shutdown was not clean ({result}); inspect its journal before recovery"
            )
            .into());
        }
    }
    Ok(())
}
fn finish(map: Map, restart: bool) -> Result<()> {
    fs::remove_file(guard_dir(map)?.join("maintenance"))?;
    if restart {
        run(Command::new("systemctl").args(["start", &format!("ark-{}.service", map.name)]))?;
    }
    Ok(())
}
fn copy(source: &Path, target: &Path, verify: bool) -> Result<()> {
    let mut command = Command::new("rsync");
    command.args(["-aHAX", "--delete", "--exclude=/.zfs/"]);
    if verify {
        command.args(["--checksum", "--dry-run", "--itemize-changes"]);
    }
    command
        .arg(format!("{}/", source.display()))
        .arg(format!("{}/", target.display()));
    let changes = output(&mut command)?;
    if verify && !changes.is_empty() {
        return Err(format!(
            "copy verification failed: {} differing entries",
            changes.lines().count()
        )
        .into());
    }
    Ok(())
}
pub fn migrate(map: Map) -> Result<()> {
    let _lock = control_lock(map)?;
    let _workflow = workflow_lock()?;
    let cfg = Config::load(map)?;
    let guards = guard_dir(map)?;
    if guards.join("migrated").exists() {
        return Err("map is already migrated".into());
    }
    if output(zfs().args(["list", "-H", "-o", "name", &cfg.dataset])).is_ok() {
        return Err(
            "target dataset already exists; inspect previous migration before proceeding".into(),
        );
    }
    fingerprint(&cfg.path.join(&cfg.world))?;
    if fs::symlink_metadata(&cfg.path)?.file_type().is_symlink() {
        return Err("save directory must not be a symlink".into());
    }
    let parent = cfg
        .dataset
        .rsplit_once('/')
        .ok_or("dataset must have a parent")?
        .0;
    if output(zfs().args(["list", "-H", "-o", "name", parent])).is_err() {
        run(zfs().args(["create", "-o", "mountpoint=none", parent]))?;
    }
    let restart = active(map)?;
    maintenance(map, restart)?;
    let _update = crate::update_lock(false)?;
    let staging = state(map).join("staging");
    fs::create_dir_all(&staging)?;
    run(zfs().args([
        "create",
        "-o",
        "mountpoint=legacy",
        "-o",
        "compression=zstd",
        "-o",
        "snapdir=hidden",
        &cfg.dataset,
    ]))?;
    run(Command::new("mount")
        .args(["-t", "zfs"])
        .arg(&cfg.dataset)
        .arg(&staging))?;
    copy(&cfg.path, &staging, false)?;
    copy(&cfg.path, &staging, true)?;
    run(Command::new("umount").arg(&staging))?;
    let original = cfg.path.with_file_name(format!(
        "{}.pre-zfs",
        cfg.path
            .file_name()
            .ok_or("invalid save directory")?
            .to_string_lossy()
    ));
    if original.exists() {
        return Err("retained original already exists; refusing to overwrite".into());
    }
    fs::rename(&cfg.path, &original)?;
    fs::create_dir(&cfg.path)?;
    // Marker before mount: subsequent startup must fail safely if interrupted.
    fs::write(
        guards.join("migrated"),
        format!("{}\n{}\n", cfg.dataset, original.display()),
    )?;
    mount(map)?;
    mounted(&cfg)?;
    copy(&original, &cfg.path, true)?;
    safety(&cfg, "migration")?;
    println!(
        "{}: migrated, verified; original retained at {}",
        map.name,
        original.display()
    );
    finish(map, restart)
}
pub fn request_restore(map: Map, name: &str) -> Result<()> {
    request_restore_mode(map, name, false)
}
#[cfg(feature = "web")]
pub(crate) fn request_restore_wait(map: Map, name: &str) -> Result<()> {
    request_restore_mode(map, name, true)
}
fn request_restore_mode(map: Map, name: &str, wait: bool) -> Result<()> {
    root()?;
    let request_lock = control_lock(map)?;
    guard(map)?;
    if !valid_name(name) || !list(map)?.iter().any(|row| row.name == name) {
        return Err("snapshot is not present on this map".into());
    }
    fs::create_dir_all(state(map))?;
    fs::set_permissions(state(map), fs::Permissions::from_mode(0o700))?;
    let path = state(map).join("restore-request");
    // Never overwrite an in-flight request; systemd consumes it once.
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&path)?;
    use std::io::Write;
    writeln!(file, "{name}")?;
    file.sync_all()?;
    drop(file);
    drop(request_lock);
    let mut command = Command::new("systemctl");
    if !wait {
        command.arg("--no-block");
    }
    let result = run(command.args(["start", &format!("ark-restore-{}.service", map.name)]));
    if result.is_err() && path.exists() {
        fs::remove_file(path)?;
    }
    result
}
pub fn restore(map: Map) -> Result<()> {
    let _lock = control_lock(map)?;
    let _workflow = workflow_lock()?;
    let path = state(map).join("restore-request");
    let name = fs::read_to_string(&path)?.trim().to_string();
    fs::remove_file(path)?;
    if !valid_name(&name) || !list(map)?.iter().any(|row| row.name == name) {
        return Err("requested snapshot no longer exists".into());
    }
    let cfg = Config::load(map)?;
    mounted(&cfg)?;
    let restart = active(map)?;
    maintenance(map, restart)?;
    let _update = crate::update_lock(false)?;
    let target = format!("{}@{name}", cfg.dataset);
    run(zfs().args(["hold", "arkctl-restore", &target]))?;
    let result: Result<()> = (|| {
        let before = safety(&cfg, "before_restore")?;
        let source = cfg.path.join(".zfs/snapshot").join(&name);
        fingerprint(&source.join(&cfg.world))?;
        copy(&source, &cfg.path, false)?;
        copy(&source, &cfg.path, true)?;
        println!(
            "{}: restored {name}; safety snapshot {before}; newer snapshots retained",
            map.name
        );
        Ok(())
    })();
    let release = run(zfs().args(["release", "arkctl-restore", &target]));
    result?;
    release?;
    finish(map, restart)
}
pub fn dispatch(args: &[String]) -> Result<()> {
    let action = args.first().ok_or("missing snapshot action")?;
    let map = map(args.get(1).ok_or("missing map")?)?;
    match action.as_str() {
        "list" => { for row in list(map)? { println!("{}\t{}\t{}", row.name, row.created, row.used); } Ok(()) },
        "save" => { let _lock = control_lock(map)?; save(map) },
        "save-hook" => save_hook(map),
        "cycle" => cycle(map),
        "mount" => mount(map),
        "restore-service" => restore(map),
        "restore" if args.get(3).map(String::as_str) == Some("--confirm-stop") => request_restore(map, args.get(2).ok_or("missing snapshot")?),
        "migrate" if args.get(2).map(String::as_str) == Some("--confirm-stop") => migrate(map),
        _ => Err("usage: arkctl snapshots list|save|cycle MAP; migrate MAP --confirm-stop is an explicit maintenance operation".into())
    }
}
fn server_config() -> Config {
    Config {
        dataset: format!("{}/server", crate::config::value("dataset-root", "")),
        path: crate::server_dir(),
        world: "unused".into(),
    }
}
fn ensure_parent(dataset: &str) -> Result<()> {
    let parent = dataset.rsplit_once('/').ok_or("dataset needs a parent")?.0;
    if output(zfs().args(["list", "-H", "-o", "name", parent])).is_err() {
        run(zfs().args(["create", "-o", "mountpoint=none", parent]))?;
    }
    Ok(())
}
fn ensure_dataset(cfg: &Config) -> Result<()> {
    if mounted(cfg).is_ok() {
        return Ok(());
    }
    prepare_path(&cfg.path)?;
    if fs::read_dir(&cfg.path)?.next().is_some() {
        return Err(format!(
            "{} contains existing files; explicit migration required",
            cfg.path.display()
        )
        .into());
    }
    ensure_parent(&cfg.dataset)?;
    if output(zfs().args(["list", "-H", "-o", "name", &cfg.dataset])).is_err() {
        run(zfs().args([
            "create",
            "-o",
            "mountpoint=legacy",
            "-o",
            "compression=zstd",
            &cfg.dataset,
        ]))?;
    }
    run(Command::new("mount")
        .args(["-t", "zfs"])
        .arg(&cfg.dataset)
        .arg(&cfg.path))?;
    mounted(cfg)
}
fn prepare_path(path: &Path) -> Result<()> {
    let mut parent = PathBuf::new();
    for component in path.components() {
        parent.push(component);
        if !parent.exists() {
            fs::create_dir(&parent)?;
            fs::set_permissions(&parent, fs::Permissions::from_mode(0o750))?;
            run(Command::new("chown").arg("ark:ark").arg(&parent))?;
        }
    }
    Ok(())
}
fn credential(path: &Path, value: Option<String>) -> Result<()> {
    use std::io::{Read, Write};
    if !path.exists() {
        let value = match value {
            Some(value) => value,
            None => {
                let mut bytes = [0u8; 32];
                File::open("/dev/urandom")?.read_exact(&mut bytes)?;
                bytes.iter().map(|b| format!("{b:02x}")).collect()
            }
        };
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?;
        writeln!(file, "{value}")?;
        file.sync_all()?;
    }
    fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    run(Command::new("chown").arg("ark:ark").arg(path))
}
fn credentials() -> Result<()> {
    let script = fs::read_to_string(crate::server_dir().join("start.sh")).ok();
    let admin = script.as_deref().map(crate::admin_password).transpose()?;
    let join = script
        .as_deref()
        .map(|s| crate::script_password(s, "serverpassword=", true))
        .transpose()?;
    credential(Path::new("/var/lib/ark/admin-password"), admin)?;
    credential(Path::new("/var/lib/ark/server-password"), join)
}
fn ownership(path: &Path) -> Result<()> {
    let uid: u32 = output(Command::new("id").args(["-u", "ark"]))?.parse()?;
    if fs::metadata(path)?.uid() != uid {
        run(Command::new("chown").args(["-hR", "ark:ark"]).arg(path))?;
    }
    Ok(())
}
pub fn initialize_storage() -> Result<()> {
    root()?;
    if crate::config::value("dataset-root", "").is_empty() {
        return Err("configure services.ark.datasetRoot before initializing storage".into());
    }
    let _lock = workflow_lock()?;
    let server = server_config();
    let legacy = crate::config::value("legacy-installation", "");
    if !legacy.is_empty()
        && Path::new(&legacy).exists()
        && output(zfs().args(["list", "-H", "-o", "name", &server.dataset])).is_err()
    {
        return Err("legacy ARK installation exists; complete the approved explicit migration before startup".into());
    }
    fs::create_dir_all("/var/lib/ark")?;
    ensure_dataset(&server)?;
    ownership(&server.path)?;
    credentials()?;
    for name in crate::MAPS.iter().copied() {
        let map = map(name)?;
        let cfg = Config::load(map)?;
        if guard_dir(map)?.join("maintenance").exists() {
            return Err(format!("{name} has an unfinished maintenance operation").into());
        }
        ensure_dataset(&cfg)?;
        ownership(&cfg.path)?;
        if !guard_dir(map)?.join("migrated").exists() {
            fs::write(
                guard_dir(map)?.join("migrated"),
                format!("{}\n", cfg.dataset),
            )?;
        }
    }
    println!("ARK storage, mounts and private credentials ready");
    Ok(())
}
pub fn migrate_install(source: &Path) -> Result<()> {
    root()?;
    let _lock = workflow_lock()?;
    // Refuse even manually launched Windows servers, not just configured units.
    for process in fs::read_dir("/proc")?.flatten() {
        if fs::read_to_string(process.path().join("comm"))
            .is_ok_and(|s| s.starts_with("ArkAscendedServ"))
        {
            return Err("stop every ARK process before installation migration".into());
        }
    }
    if !source.join("start.sh").is_file()
        || !source
            .join("ShooterGame/Binaries/Win64/ArkAscendedServer.exe")
            .is_file()
    {
        return Err("source is not the existing ARK installation".into());
    }
    let cfg = server_config();
    fs::create_dir_all("/var/lib/ark")?;
    ensure_dataset(&cfg)?;
    if fs::read_dir(&cfg.path)?.next().is_some() {
        return Err(
            "destination is populated; inspect it before resuming installation migration".into(),
        );
    }
    copy(source, &cfg.path, false)?;
    copy(source, &cfg.path, true)?;
    credentials()?;
    ownership(&cfg.path)?;
    safety(&cfg, "installation_migration")?;
    println!(
        "Complete installation copied and verified; source remains untouched at {}",
        source.display()
    );
    Ok(())
}

#[cfg(feature = "web")]
pub(crate) fn list_bounded(map: Map) -> Result<Vec<Entry>> {
    let cfg = Config::load(map)?;
    let program = zfs().get_program().to_string_lossy().into_owned();
    let text = crate::status::bounded(
        &program,
        &[
            "list",
            "-Hpt",
            "snapshot",
            "-o",
            "name,creation,used",
            "-s",
            "creation",
            "-d",
            "1",
            &cfg.dataset,
        ],
        4,
        1024 * 1024,
    )?;
    let prefix = format!("{}@", cfg.dataset);
    let mut rows = Vec::new();
    for line in text.lines() {
        let cols = line.split('\t').collect::<Vec<_>>();
        if cols.len() == 3
            && let Some(name) = cols[0].strip_prefix(&prefix)
            && valid_name(name)
        {
            rows.push(Entry {
                name: name.into(),
                created: cols[1].parse()?,
                used: cols[2].parse()?,
            });
        }
    }
    rows.reverse();
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_snapshot_path_traversal_and_zfs_selectors() {
        for name in ["", ".", "..", "../world", "a@b", "a%b", "a,b", "a\n"] {
            assert!(!valid_name(name), "{name:?}");
        }
        assert!(valid_name("autosnap_2026-12-28_21:00:00_hourly"));
        assert!(valid_name("arkctl_before_restore_123"));
    }
}
