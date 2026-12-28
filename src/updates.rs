use crate::{Result, check, notify, server_dir};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

const STATUS: &str = "/var/lib/ark-steam/update-status";

#[derive(Clone, Debug, Default)]
pub struct Update {
    pub installed: Option<u64>,
    pub available: Option<u64>,
    pub checked: u64,
    pub error: String,
}

impl Update {
    pub fn pending(&self) -> bool {
        matches!((self.installed, self.available), (Some(a), Some(b)) if b > a)
    }
    pub fn summary(&self) -> String {
        let builds = match (self.installed, self.available) {
            (Some(a), Some(b)) if b > a => format!("UPDATE AVAILABLE: {a} → {b}"),
            (Some(a), Some(b)) if a == b => format!("Up to date: build {a}"),
            (Some(a), Some(b)) => format!("Installed {a}; public branch {b}"),
            _ => "Update availability unknown".into(),
        };
        let age = if self.checked == 0 {
            "never checked".into()
        } else {
            format!(
                "checked {} min ago",
                now().saturating_sub(self.checked) / 60
            )
        };
        if self.error.is_empty() {
            format!("{builds} · {age}")
        } else {
            format!("{builds} · {age} · check failed: {}", self.error)
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

pub fn load() -> Update {
    let text = fs::read_to_string(STATUS).unwrap_or_default();
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.strip_prefix(&format!("{key}=")))
            .unwrap_or("")
    };
    Update {
        installed: installed().ok().or_else(|| value("installed").parse().ok()),
        available: value("available").parse().ok(),
        checked: value("checked").parse().unwrap_or(0),
        error: value("error").into(),
    }
}

fn save(state: &Update) -> Result<()> {
    let temporary = format!("{STATUS}.new");
    fs::write(
        &temporary,
        format!(
            "installed={}\navailable={}\nchecked={}\nerror={}\n",
            state.installed.map(|n| n.to_string()).unwrap_or_default(),
            state.available.map(|n| n.to_string()).unwrap_or_default(),
            state.checked,
            state.error.replace(['\r', '\n'], " ")
        ),
    )?;
    fs::rename(temporary, STATUS)?;
    Ok(())
}

// Valve KeyValues has nested scopes: selecting the first buildid anywhere in
// app_info_print can accidentally select a beta branch. Parse scope explicitly.
#[derive(Debug)]
enum Value {
    Text(String),
    Object(BTreeMap<String, Value>),
}

impl Value {
    fn at(&self, path: &[&str]) -> Option<&str> {
        match (self, path.split_first()) {
            (Self::Text(value), None) => Some(value),
            (Self::Object(values), Some((key, rest))) => values.get(*key)?.at(rest),
            _ => None,
        }
    }
}

fn parse(input: &str) -> Result<Value> {
    fn tokens(input: &str) -> Result<Vec<String>> {
        let mut chars = input.chars().peekable();
        let mut tokens = Vec::new();
        while let Some(c) = chars.next() {
            match c {
                c if c.is_whitespace() => (),
                '/' if chars.peek() == Some(&'/') => {
                    for c in chars.by_ref() {
                        if c == '\n' {
                            break;
                        }
                    }
                }
                '{' | '}' => tokens.push(c.to_string()),
                '"' => {
                    let mut token = String::new();
                    let mut closed = false;
                    while let Some(c) = chars.next() {
                        if c == '"' {
                            closed = true;
                            break;
                        }
                        token.push(if c == '\\' {
                            chars.next().ok_or("incomplete KeyValues escape")?
                        } else {
                            c
                        });
                    }
                    if !closed {
                        return Err("unterminated KeyValues string".into());
                    }
                    tokens.push(token);
                }
                _ => return Err("unexpected KeyValues token".into()),
            }
        }
        Ok(tokens)
    }
    fn object(tokens: &[String], position: &mut usize, nested: bool) -> Result<Value> {
        let mut values = BTreeMap::new();
        while let Some(key) = tokens.get(*position) {
            *position += 1;
            if key == "}" {
                return if nested {
                    Ok(Value::Object(values))
                } else {
                    Err("unexpected KeyValues closing brace".into())
                };
            }
            if key == "{" {
                return Err("missing KeyValues key".into());
            }
            let value = tokens.get(*position).ok_or("missing KeyValues value")?;
            *position += 1;
            let value = if value == "{" {
                object(tokens, position, true)?
            } else if value == "}" {
                return Err("missing KeyValues value".into());
            } else {
                Value::Text(value.clone())
            };
            values.insert(key.clone(), value);
        }
        if nested {
            return Err("unclosed KeyValues object".into());
        }
        Ok(Value::Object(values))
    }
    object(&tokens(input)?, &mut 0, false)
}

fn installed() -> Result<u64> {
    let manifest = fs::read_to_string(server_dir().join("steamapps/appmanifest_2430930.acf"))?;
    Ok(parse(&manifest)?
        .at(&["AppState", "buildid"])
        .ok_or("installed buildid missing")?
        .parse()?)
}

fn public_build(output: &str) -> Result<u64> {
    let start = output
        .find("\"2430930\"")
        .ok_or("Steam did not return app 2430930 metadata")?;
    // SteamCMD surrounds the VDF with console output. Find this object's end
    // without treating braces inside quoted strings as structure.
    let text = &output[start..];
    let mut quoted = false;
    let mut escaped = false;
    let mut depth = 0usize;
    let mut end = None;
    for (index, c) in text.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if c == '\\' && quoted {
            escaped = true;
            continue;
        }
        if c == '"' {
            quoted = !quoted;
        }
        if !quoted {
            if c == '{' {
                depth += 1;
            }
            if c == '}' {
                depth = depth.checked_sub(1).ok_or("malformed app metadata")?;
                if depth == 0 {
                    end = Some(index + 1);
                    break;
                }
            }
        }
    }
    let root = parse(&text[..end.ok_or("incomplete app metadata")?])?;
    Ok(root
        .at(&["2430930", "depots", "branches", "public", "buildid"])
        .ok_or("public branch buildid missing")?
        .parse()?)
}

pub fn steam_lock() -> Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open("/var/lib/ark-steam/steamcmd.lock")?;
    file.lock()?;
    Ok(file)
}

pub fn check_updates() -> Result<()> {
    let _steam = steam_lock()?;
    let mut state = load();
    let result = (|| -> Result<()> {
        state.installed = Some(installed()?);
        let output = Command::new("timeout")
            .env("HOME", "/var/lib/ark-steam")
            .args([
                "180",
                "steamcmd",
                "+login",
                "anonymous",
                "+app_info_update",
                "1",
                "+app_info_print",
                "2430930",
                "+quit",
            ])
            .output()?;
        check(output.status, "Steam metadata check")?;
        state.available = Some(public_build(&String::from_utf8_lossy(&output.stdout))?);
        state.checked = now();
        state.error.clear();
        Ok(())
    })();
    if let Err(error) = &result {
        state.error = error.to_string();
    }
    save(&state)?;
    println!("{}", state.summary());
    result
}

fn systemctl(args: &[&str]) -> Result<()> {
    check(Command::new("systemctl").args(args).status()?, "systemctl")
}

pub fn start_sequential() -> Result<()> {
    let mut failures = Vec::new();
    for name in crate::MAPS.iter().copied() {
        notify(
            false,
            &format!("Starting {name}; waiting for advertising readiness"),
        );
        let unit = format!("ark-{name}.service");
        if let Err(error) = systemctl(&["start", &unit]) {
            eprintln!("{name}: {error}; attempting remaining maps");
            failures.push(name);
        }
    }
    if !failures.is_empty() {
        return Err(format!("maps failed startup: {}", failures.join(", ")).into());
    }
    notify(false, "All maps started");
    Ok(())
}

pub fn upgrade() -> Result<()> {
    let _lock = crate::snapshots::workflow_lock()?;
    crate::snapshots::any_maintenance()?;
    notify(false, "Stopping all maps concurrently and saving worlds");
    let mut units = vec![
        "stop".to_string(),
        "ark.target".into(),
        "ark-start.service".into(),
    ];
    units.extend(crate::MAPS.iter().map(|name| format!("ark-{name}.service")));
    systemctl(&units.iter().map(String::as_str).collect::<Vec<_>>())?;
    notify(false, "Updating dedicated server through SteamCMD");
    // On update failure, return immediately: do not start partially updated files.
    systemctl(&["restart", "ark-update.service"])?;
    notify(false, "Starting maps sequentially");
    systemctl(&["start", "ark.target"])?;
    notify(false, "Upgrade complete; maps started");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selects_public_branch_and_ignores_console_and_other_builds() {
        let data = "Connected\n\"2430930\" { \"depots\" { \"branches\" { \"beta\" { \"buildid\" \"999\" } \"public\" { \"buildid\" \"123\" \"description\" \"text } {\" } } } }\nUnloading Steam API";
        assert_eq!(public_build(data).unwrap(), 123);
        assert!(public_build("\"2430930\" { \"depots\" { }").is_err());
        assert!(public_build("Steam login failed").is_err());
    }
    #[test]
    fn parses_installed_build_and_rejects_missing_values() {
        let value = parse("\"AppState\" { // comment\n \"buildid\" \"456\" }").unwrap();
        assert_eq!(value.at(&["AppState", "buildid"]), Some("456"));
        assert!(parse("\"AppState\" { \"buildid\" }").is_err());
    }
    #[test]
    fn only_reports_available_with_known_newer_build() {
        let mut state = Update {
            installed: Some(3),
            available: Some(4),
            ..Default::default()
        };
        assert!(state.pending());
        state.available = None;
        assert!(!state.pending());
        assert!(state.summary().contains("unknown"));
    }
}
