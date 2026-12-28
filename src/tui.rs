use crate::{MAPS, Result, Status, inspect, map, memory_text, redact, snapshots, updates};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    Frame,
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState, Wrap},
};
use std::{
    fs,
    io::{self, IsTerminal},
    os::unix::fs::MetadataExt,
    process::Command,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};

#[derive(Default)]
struct Snapshot {
    maps: Vec<Status>,
    logs: Vec<Vec<String>>,
    update: updates::Update,
    workflow: String,
    checking: bool,
    saves: Vec<Vec<snapshots::Entry>>,
    save_errors: Vec<String>,
    policies: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    Start,
    Stop,
    Restart,
    Check,
    Upgrade,
    Save,
    Restore,
}

impl Action {
    fn description(self) -> &'static str {
        match self {
            Self::Start => "start",
            Self::Stop => "stop and save",
            Self::Restart => "restart",
            Self::Check => "check for updates",
            Self::Upgrade => "stop ALL maps, update ARK, then start each map sequentially",
            Self::Save => "save world",
            Self::Restore => {
                "stop this map, restore selected snapshot, then start if previously running"
            }
        }
    }
}

struct App {
    admin: bool,
    snapshot: Snapshot,
    selected: usize,
    scroll: usize,
    confirmation: Option<Action>,
    message: String,
    received: Option<Instant>,
    message_deadline: Option<Instant>,
    refresh_pending: bool,
    check_pending: Option<u64>,
    check_observed: bool,
    browsing: bool,
    save_selected: usize,
    restore_target: Option<String>,
}

impl Default for App {
    fn default() -> Self {
        Self {
            admin: false,
            snapshot: Snapshot::default(),
            selected: 0,
            scroll: 0,
            confirmation: None,
            message: "Connecting to systemd; polling in background…".into(),
            received: None,
            message_deadline: None,
            refresh_pending: false,
            check_pending: None,
            check_observed: false,
            browsing: false,
            save_selected: 0,
            restore_target: None,
        }
    }
}

enum Intent {
    None,
    Quit,
    Refresh,
    Control(Action),
}

impl App {
    fn notice(&mut self, message: impl Into<String>, seconds: Option<u64>) {
        self.message = message.into();
        self.message_deadline =
            seconds.map(|seconds| Instant::now() + Duration::from_secs(seconds));
    }

    fn snapshot(&mut self, snapshot: Snapshot) {
        let selected = self
            .snapshot
            .saves
            .get(self.selected)
            .and_then(|rows| rows.get(self.save_selected))
            .map(|row| row.name.clone());
        if let Some(name) = selected {
            self.save_selected = snapshot
                .saves
                .get(self.selected)
                .and_then(|rows| rows.iter().position(|row| row.name == name))
                .unwrap_or(0);
        }
        let first = self.received.is_none();
        let check_complete = self.check_pending.is_some_and(|before| {
            snapshot.update.checked != before || (self.check_observed && !snapshot.checking)
        });
        self.snapshot = snapshot;
        self.received = Some(Instant::now());
        if check_complete {
            self.check_pending = None;
            self.check_observed = false;
            self.notice(
                format!("Update check complete: {}", self.snapshot.update.summary()),
                Some(6),
            );
        } else if self.check_pending.is_some() && self.snapshot.checking {
            self.check_observed = true;
            self.notice("Checking Steam for updates…", None);
        } else if self.refresh_pending {
            self.notice("Status refreshed", Some(3));
        } else if first {
            self.notice("Connected", Some(3));
        }
        self.refresh_pending = false;
    }

    fn feedback(&mut self, feedback: Feedback) {
        match feedback.result {
            Ok(()) => {
                if feedback.action != Action::Check || self.check_pending.is_some() {
                    self.notice(format!("Queued {}", feedback.action.description()), Some(4));
                }
            }
            Err(error) => {
                if feedback.action == Action::Check {
                    self.check_pending = None;
                    self.check_observed = false;
                }
                self.notice(error, Some(10));
            }
        }
    }

    fn tick(&mut self) {
        if self
            .message_deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            self.message.clear();
            self.message_deadline = None;
        }
    }

    fn confirmation_summary(&self, action: Action) -> (String, bool) {
        let indices: Vec<_> = if action == Action::Upgrade {
            (0..MAPS.len()).collect()
        } else {
            vec![self.selected]
        };
        let mut players = 0;
        let mut unknown = false;
        for index in indices {
            match self.snapshot.maps.get(index) {
                Some(status) if status.active == "inactive" || status.active == "failed" => (),
                Some(status) => match status.players {
                    Some(count) => players += count,
                    None => unknown = true,
                },
                None => unknown = true,
            }
        }
        let text = if unknown {
            format!("{players} known players are connected; some counts are unknown. Are you sure?")
        } else {
            format!("{players} players are connected. Are you sure?")
        };
        (text, players > 0)
    }

    fn key(&mut self, key: KeyEvent) -> Intent {
        if key.kind != KeyEventKind::Press {
            return Intent::None;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Intent::Quit;
        }
        if !self.admin
            && matches!(
                key.code,
                KeyCode::Char('s' | 'x' | 'R' | 'c' | 'u' | 'w') | KeyCode::Enter
            )
        {
            self.notice(
                "Read-only mode: start sudo /run/arkctl-package/bin/arkctl watch for controls",
                Some(5),
            );
            return Intent::None;
        }
        if let Some(action) = self.confirmation {
            match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.confirmation = None;
                    return Intent::Control(action);
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.confirmation = None;
                }
                _ => (),
            }
            return Intent::None;
        }
        if self.browsing {
            let count = self
                .snapshot
                .saves
                .get(self.selected)
                .map(Vec::len)
                .unwrap_or(0);
            match key.code {
                KeyCode::Esc | KeyCode::Char('b') => {
                    self.browsing = false;
                    return Intent::None;
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    self.save_selected = (self.save_selected + 1).min(count.saturating_sub(1));
                    return Intent::None;
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.save_selected = self.save_selected.saturating_sub(1);
                    return Intent::None;
                }
                KeyCode::Enter if self.snapshot.workflow.is_empty() => {
                    if let Some(row) = self
                        .snapshot
                        .saves
                        .get(self.selected)
                        .and_then(|rows| rows.get(self.save_selected))
                    {
                        self.restore_target = Some(row.name.clone());
                        self.confirmation = Some(Action::Restore);
                    }
                    return Intent::None;
                }
                _ => (),
            }
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => Intent::Quit,
            KeyCode::Down | KeyCode::Char('j') => {
                self.selected = (self.selected + 1) % MAPS.len();
                self.scroll = 0;
                Intent::None
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.selected = (self.selected + MAPS.len() - 1) % MAPS.len();
                self.scroll = 0;
                Intent::None
            }
            KeyCode::PageUp => {
                self.scroll = self.scroll.saturating_add(5).min(200);
                Intent::None
            }
            KeyCode::PageDown => {
                self.scroll = self.scroll.saturating_sub(5);
                Intent::None
            }
            KeyCode::End => {
                self.scroll = 0;
                Intent::None
            }
            KeyCode::Char('r') => Intent::Refresh,
            KeyCode::Char('b') => {
                self.browsing = true;
                self.save_selected = 0;
                Intent::None
            }
            KeyCode::Char('w') if self.snapshot.workflow.is_empty() => {
                Intent::Control(Action::Save)
            }
            KeyCode::Char('c') => Intent::Control(Action::Check),
            KeyCode::Char('s') if self.snapshot.workflow.is_empty() => {
                Intent::Control(Action::Start)
            }
            KeyCode::Char('x') if self.snapshot.workflow.is_empty() => {
                self.confirmation = Some(Action::Stop);
                Intent::None
            }
            KeyCode::Char('R') if self.snapshot.workflow.is_empty() => {
                self.confirmation = Some(Action::Restart);
                Intent::None
            }
            KeyCode::Char('u') if self.snapshot.workflow.is_empty() => {
                self.confirmation = Some(Action::Upgrade);
                Intent::None
            }
            _ => Intent::None,
        }
    }

    fn draw(&self, frame: &mut Frame) {
        let area = frame.area();
        if area.width < 65 || area.height < 22 {
            frame.render_widget(
                Paragraph::new("ARK control\nResize terminal to at least 65 × 22.\nq: quit")
                    .block(Block::bordered()),
                area,
            );
            return;
        }
        let sections = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Length(3),
                Constraint::Length(7),
                Constraint::Length(3),
                Constraint::Min(3),
                Constraint::Length(3),
            ])
            .split(area);
        let age = self
            .received
            .map(|t| format!("{}s ago", t.elapsed().as_secs()))
            .unwrap_or_else(|| "waiting".into());
        let title = Line::from(vec![
            Span::styled(
                " ARK CONTROL ",
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(
                "ARK Server · {} · status {age} · q quit",
                if self.admin { "ADMIN" } else { "READ ONLY" }
            )),
        ]);
        frame.render_widget(Paragraph::new(title).block(Block::bordered()), sections[0]);
        let update_style = if !self.snapshot.update.error.is_empty() {
            Style::default().fg(Color::Red)
        } else if self.snapshot.update.pending() {
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD)
        } else if self.snapshot.update.available.is_some() {
            Style::default().fg(Color::Green)
        } else {
            Style::default().fg(Color::Gray)
        };
        let update_text = if !self.snapshot.workflow.is_empty() {
            format!("UPDATE WORKFLOW: {}", self.snapshot.workflow)
        } else if self.snapshot.checking {
            format!("Checking Steam… · {}", self.snapshot.update.summary())
        } else {
            self.snapshot.update.summary()
        };
        frame.render_widget(
            Paragraph::new(update_text)
                .style(update_style)
                .block(Block::bordered().title(" Updates · c check now · u install ")),
            sections[1],
        );

        let rows = MAPS.iter().enumerate().map(|(index, name)| {
            let Some(status) = self.snapshot.maps.get(index) else {
                return Row::new(vec![
                    name.to_string(),
                    "waiting".into(),
                    "-".into(),
                    "-".into(),
                    "-".into(),
                    "Loading status…".into(),
                ]);
            };
            let color = if status.active == "failed" {
                Color::Red
            } else if status.readiness.starts_with("Live:") && status.active == "active" {
                Color::Green
            } else if status.active == "activating" || status.active == "deactivating" {
                Color::Yellow
            } else {
                Color::Gray
            };
            let players = status.players.map(|n| n.to_string()).unwrap_or_else(|| {
                if status.active == "active" {
                    "?".into()
                } else {
                    "-".into()
                }
            });
            Row::new(vec![
                Cell::from(status.map.name),
                Cell::from(status.active.clone()).style(Style::default().fg(color)),
                Cell::from(players),
                Cell::from(memory_text(status.memory)),
                Cell::from(memory_text(status.swap)),
                Cell::from(status.readiness.clone()),
            ])
        });
        let table = Table::new(
            rows,
            [
                Constraint::Length(8),
                Constraint::Length(12),
                Constraint::Length(7),
                Constraint::Length(9),
                Constraint::Length(9),
                Constraint::Min(10),
            ],
        )
        .header(
            Row::new(["MAP", "STATE", "PLAYERS", "MEMORY", "SWAP", "READINESS"])
                .style(Style::default().fg(Color::Cyan))
                .bottom_margin(1),
        )
        .block(Block::bordered().title(" Maps · ↑/↓ select "))
        .row_highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .add_modifier(Modifier::BOLD),
        );
        frame.render_stateful_widget(
            table,
            sections[2],
            &mut TableState::default().with_selected(Some(self.selected)),
        );
        let selected = self.snapshot.maps.get(self.selected);
        let mut detail = selected
            .map(|status| {
                format!(
                    "{} · {} / {} · {}",
                    status.map.title,
                    status.active,
                    status.substate,
                    status.rcon_error.as_deref().unwrap_or_else(|| {
                        if status.players.is_some() {
                            "RCON connected"
                        } else if status.active == "active" {
                            "RCON replied; player count unknown"
                        } else {
                            "RCON waiting for server"
                        }
                    })
                )
            })
            .unwrap_or_else(|| {
                "Waiting for first status snapshot; UI remains responsive during queries.".into()
            });
        if let Some(error) = self
            .snapshot
            .save_errors
            .get(self.selected)
            .filter(|s| !s.is_empty())
        {
            detail.push_str(&format!(" · {error}"));
        } else if self.browsing {
            detail = self
                .snapshot
                .policies
                .get(self.selected)
                .cloned()
                .unwrap_or(detail);
        }
        frame.render_widget(
            Paragraph::new(detail).block(Block::bordered().title(" Selected map ")),
            sections[3],
        );
        let logs = self
            .snapshot
            .logs
            .get(self.selected)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let height = sections[4].height.saturating_sub(2) as usize;
        let end = logs.len().saturating_sub(self.scroll);
        let start = end.saturating_sub(height);
        let text: Vec<Line> = logs[start..end].iter().cloned().map(Line::from).collect();
        let log_title = format!(
            " {} journal · PgUp/PgDn scroll · End tail ",
            MAPS[self.selected]
        );
        frame.render_widget(
            Paragraph::new(text).block(Block::bordered().title(log_title)),
            sections[4],
        );
        if self.browsing {
            let rows = self
                .snapshot
                .saves
                .get(self.selected)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            let table = Table::new(
                rows.iter().map(|row| {
                    Row::new([
                        format!("{} min ago", now.saturating_sub(row.created) / 60),
                        row.name.clone(),
                        memory_text(Some(row.used)),
                    ])
                }),
                [
                    Constraint::Length(15),
                    Constraint::Min(20),
                    Constraint::Length(12),
                ],
            )
            .header(
                Row::new(["AGE", "SNAPSHOT (UTC)", "USED"]).style(Style::default().fg(Color::Cyan)),
            )
            .block(
                Block::bordered().title(" Snapshots · ↑/↓ select · Enter restore · b/Esc journal "),
            )
            .row_highlight_style(Style::default().bg(Color::DarkGray));
            frame.render_widget(Clear, sections[4]);
            if rows.is_empty() {
                let error = self
                    .snapshot
                    .save_errors
                    .get(self.selected)
                    .map(String::as_str)
                    .filter(|s| !s.is_empty())
                    .unwrap_or("No snapshots yet; migration may be pending.");
                frame.render_widget(
                    Paragraph::new(error)
                        .wrap(Wrap { trim: true })
                        .block(Block::bordered().title(" Snapshots ")),
                    sections[4],
                );
            } else {
                frame.render_stateful_widget(
                    table,
                    sections[4],
                    &mut TableState::default().with_selected(Some(self.save_selected)),
                );
            }
        }
        let keys = if self.admin {
            "s start · x stop · R restart · w save · b snapshots · r refresh · q quit"
        } else {
            "READ ONLY · r refresh · ↑/↓ select · q quit · sudo enables controls"
        };
        let footer = format!("{keys}\n{}", self.message);
        frame.render_widget(
            Paragraph::new(footer).block(Block::default().borders(Borders::TOP)),
            sections[5],
        );
        if let Some(action) = self.confirmation {
            let width = area.width.saturating_sub(8).min(85);
            let popup = Rect::new(
                (area.width - width) / 2,
                area.height.saturating_sub(10) / 2,
                width,
                10,
            );
            frame.render_widget(Clear, popup);
            let subject = if action == Action::Upgrade {
                "all maps"
            } else {
                MAPS[self.selected]
            };
            let (players, connected) = self.confirmation_summary(action);
            let text = format!(
                "{players}\n\n{subject}: {}{}\n\ny confirm · n / Esc cancel",
                action.description(),
                if action == Action::Restore {
                    format!(
                        "\n{} (newer snapshots retained)",
                        self.restore_target.as_deref().unwrap_or("missing snapshot")
                    )
                } else {
                    String::new()
                }
            );
            frame.render_widget(
                Paragraph::new(text)
                    .wrap(Wrap { trim: true })
                    .style(Style::default().fg(if connected { Color::Red } else { Color::Yellow }))
                    .block(Block::bordered().title(" Confirm action ")),
                popup,
            );
        }
    }
}

fn clean(line: &str) -> String {
    redact(line)
        .chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .take(2000)
        .collect()
}

fn journal(name: &str) -> Vec<String> {
    Command::new("journalctl")
        .args([
            "-u",
            &format!("ark-{name}.service"),
            "-n",
            "200",
            "--no-pager",
            "-o",
            "cat",
        ])
        .env("SYSTEMD_COLORS", "0")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .map(clean)
                .collect()
        })
        .unwrap_or_else(|| {
            vec!["Journal unavailable; run as Sam or a journal-authorized user.".into()]
        })
}

fn service_status(name: &str) -> (bool, String) {
    let output = Command::new("systemctl")
        .args(["show", name, "-p", "ActiveState", "-p", "StatusText"])
        .output();
    let text = output
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        .unwrap_or_default();
    let active = text
        .lines()
        .any(|l| l == "ActiveState=activating" || l == "ActiveState=active");
    let status = text
        .lines()
        .find_map(|l| l.strip_prefix("StatusText="))
        .filter(|s| !s.is_empty())
        .unwrap_or("starting");
    (active, clean(status))
}

fn spawn_poll() -> (Receiver<Snapshot>, SyncSender<()>) {
    let (sender, receiver) = mpsc::sync_channel(1);
    let (refresh, wake) = mpsc::sync_channel(1);
    thread::spawn(move || {
        loop {
            let started = Instant::now();
            let workers: Vec<_> = MAPS
                .iter()
                .map(|name| {
                    let map = map(name).unwrap();
                    thread::spawn(move || (inspect(map), journal(map.name)))
                })
                .collect();
            let mut snapshot = Snapshot::default();
            for worker in workers {
                let Ok((status, logs)) = worker.join() else {
                    return;
                };
                snapshot.maps.push(status);
                snapshot.logs.push(logs);
            }
            snapshot.update = updates::load();
            let (active, status) = service_status("ark-upgrade.service");
            if active {
                snapshot.workflow = status;
            } else if Command::new("systemctl")
                .args(["is-failed", "--quiet", "ark-upgrade.service"])
                .status()
                .is_ok_and(|s| s.success())
            {
                snapshot.update.error =
                    "Upgrade failed: see journalctl -u ark-upgrade.service".into();
            }
            snapshot.checking = service_status("ark-update-check.service").0;
            for name in MAPS.iter().copied() {
                snapshot
                    .policies
                    .push(snapshots::policy(map(name).unwrap()));
                match snapshots::list(map(name).unwrap()) {
                    Ok(rows) => {
                        snapshot.saves.push(rows);
                        snapshot.save_errors.push(String::new());
                    }
                    Err(error) => {
                        snapshot.saves.push(Vec::new());
                        snapshot.save_errors.push(clean(&error.to_string()));
                    }
                }
                let (active, status) = service_status(&format!("ark-restore-{name}.service"));
                if active {
                    snapshot.workflow = format!("Restoring {name}: {status}");
                }
                let (saving, _) = service_status(&format!("ark-save-{name}.service"));
                if saving {
                    snapshot.workflow = format!("Saving {name} through RCON…");
                }
                if Command::new("systemctl")
                    .args([
                        "is-failed",
                        "--quiet",
                        &format!("ark-snapshot-{name}.service"),
                    ])
                    .status()
                    .is_ok_and(|s| s.success())
                {
                    snapshot.save_errors[map_index(name)] =
                        format!("Scheduled snapshot failed: journalctl -u ark-snapshot-{name}");
                }
                for operation in ["restore", "save"] {
                    if Command::new("systemctl")
                        .args([
                            "is-failed",
                            "--quiet",
                            &format!("ark-{operation}-{name}.service"),
                        ])
                        .status()
                        .is_ok_and(|s| s.success())
                    {
                        snapshot.save_errors[map_index(name)] =
                            format!("{operation} failed: journalctl -u ark-{operation}-{name}");
                    }
                }
            }
            if sender.send(snapshot).is_err() {
                break;
            }
            match wake.recv_timeout(Duration::from_secs(5).saturating_sub(started.elapsed())) {
                Ok(()) | Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
    });
    (receiver, refresh)
}

struct Feedback {
    action: Action,
    result: std::result::Result<(), String>,
}

fn map_index(name: &str) -> usize {
    MAPS.iter().position(|value| *value == name).unwrap()
}

fn queue(
    action: Action,
    selected: usize,
    restore_target: Option<String>,
    sender: mpsc::Sender<Feedback>,
    refresh: SyncSender<()>,
) {
    thread::spawn(move || {
        let unit = match action {
            Action::Check => "ark-update-check.service".into(),
            Action::Upgrade => "ark-upgrade.service".into(),
            Action::Save => format!("ark-save-{}.service", MAPS[selected]),
            _ => format!("ark-{}.service", MAPS[selected]),
        };
        let verb = match action {
            Action::Stop => "stop",
            Action::Restart => "restart",
            _ => "start",
        };
        let root = fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0);
        if !root {
            let _ = sender.send(Feedback {
                action,
                result: Err("Read-only mode: launch the TUI with sudo for controls".into()),
            });
            return;
        }
        if action == Action::Restore {
            let result = restore_target
                .ok_or("Missing restore target".to_string())
                .and_then(|name| {
                    snapshots::request_restore(map(MAPS[selected]).unwrap(), &name)
                        .map_err(|e| clean(&e.to_string()))
                });
            let _ = sender.send(Feedback { action, result });
            let _ = refresh.try_send(());
            return;
        }
        let result = Command::new("systemctl")
            .args(["--no-ask-password", "--no-block", verb, &unit])
            .output();
        let result = match result {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) => Err(format!(
                "Action failed: {}",
                clean(&String::from_utf8_lossy(&output.stderr))
            )),
            Err(error) => Err(format!("Action failed: {error}")),
        };
        let _ = sender.send(Feedback { action, result });
        let _ = refresh.try_send(());
    });
}

struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        ratatui::restore();
    }
}

pub fn run() -> Result<()> {
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("watch needs an interactive terminal; use arkctl status for plain text".into());
    }
    let _restore = Restore;
    let mut terminal = ratatui::try_init()?;
    let (snapshots, refresh) = spawn_poll();
    let (messages, incoming) = mpsc::channel();
    let mut app = App {
        admin: fs::metadata("/proc/self").is_ok_and(|m| m.uid() == 0),
        ..App::default()
    };
    loop {
        while let Ok(snapshot) = snapshots.try_recv() {
            app.snapshot(snapshot);
        }
        while let Ok(message) = incoming.try_recv() {
            app.feedback(message);
        }
        app.tick();
        terminal.draw(|frame| app.draw(frame))?;
        if event::poll(Duration::from_millis(150))?
            && let Event::Key(key) = event::read()?
        {
            match app.key(key) {
                Intent::Quit => break,
                Intent::Refresh => {
                    let _ = refresh.try_send(());
                    app.refresh_pending = true;
                    app.notice("Refreshing in background…", None);
                }
                Intent::Control(action) => {
                    if action == Action::Check {
                        app.check_pending = Some(app.snapshot.update.checked);
                        app.check_observed = false;
                    }
                    queue(
                        action,
                        app.selected,
                        app.restore_target.clone(),
                        messages.clone(),
                        refresh.clone(),
                    );
                    app.notice(format!("Queuing {}…", action.description()), Some(4));
                }
                Intent::None => (),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refresh_and_check_messages_complete_and_expire() {
        let mut app = App {
            refresh_pending: true,
            ..App::default()
        };
        app.notice("Refreshing in background…", None);
        app.snapshot(Snapshot::default());
        assert_eq!(app.message, "Status refreshed");
        app.message_deadline = Some(Instant::now());
        app.tick();
        assert!(app.message.is_empty());
        app.check_pending = Some(0);
        app.snapshot(Snapshot {
            checking: true,
            ..Snapshot::default()
        });
        assert!(app.message.starts_with("Checking Steam"));
        app.snapshot(Snapshot {
            update: updates::Update {
                checked: 123,
                ..Default::default()
            },
            ..Snapshot::default()
        });
        assert!(app.message.starts_with("Update check complete"));
        assert!(app.check_pending.is_none());
        assert!(app.message_deadline.is_some());
        app.feedback(Feedback {
            action: Action::Check,
            result: Ok(()),
        });
        assert!(app.message.starts_with("Update check complete"));
    }
    #[test]
    fn destructive_actions_require_explicit_confirmation() {
        let mut app = App {
            admin: true,
            ..App::default()
        };
        assert!(matches!(app.key(KeyCode::Char('x').into()), Intent::None));
        assert_eq!(app.confirmation, Some(Action::Stop));
        assert!(matches!(app.key(KeyCode::Char('n').into()), Intent::None));
        assert!(app.confirmation.is_none());
        app.key(KeyCode::Char('u').into());
        assert!(matches!(
            app.key(KeyCode::Char('y').into()),
            Intent::Control(Action::Upgrade)
        ));
    }
    #[test]
    fn non_root_watch_never_queues_controls_or_opens_confirmations() {
        let mut app = App::default();
        for key in ['s', 'x', 'R', 'u', 'c', 'y', 'w'] {
            assert!(matches!(app.key(KeyCode::Char(key).into()), Intent::None));
            assert!(app.confirmation.is_none());
        }
        assert!(app.message.contains("Read-only"));
        assert!(matches!(
            app.key(KeyCode::Char('r').into()),
            Intent::Refresh
        ));
    }
    #[test]
    fn confirmation_counts_selected_or_all_maps_and_flags_unknown() {
        let mut app = App::default();
        app.snapshot.maps = MAPS
            .iter()
            .zip([Some(2), Some(3), None])
            .map(|(name, players)| Status {
                map: map(name).unwrap(),
                active: "active".into(),
                substate: "running".into(),
                players,
                memory: None,
                swap: None,
                readiness: "Live".into(),
                rcon_error: None,
            })
            .collect();
        assert_eq!(
            app.confirmation_summary(Action::Restart),
            ("2 players are connected. Are you sure?".into(), true)
        );
        let (summary, connected) = app.confirmation_summary(Action::Upgrade);
        assert!(summary.starts_with("5 known players"));
        assert!(summary.contains("unknown"));
        assert!(connected);
    }
    #[test]
    fn snapshot_selection_is_stable_and_restore_requires_confirmation() {
        fn rows(names: &[&str]) -> Snapshot {
            Snapshot {
                saves: vec![
                    names
                        .iter()
                        .map(|name| snapshots::Entry {
                            name: name.to_string(),
                            created: 1,
                            used: 0,
                        })
                        .collect(),
                ],
                ..Default::default()
            }
        }
        let mut app = App {
            admin: true,
            ..Default::default()
        };
        app.snapshot(rows(&["new", "old"]));
        app.key(KeyCode::Char('b').into());
        app.key(KeyCode::Down.into());
        app.snapshot(rows(&["newer", "new", "old"]));
        assert_eq!(app.save_selected, 2);
        assert!(matches!(app.key(KeyCode::Enter.into()), Intent::None));
        assert_eq!(app.confirmation, Some(Action::Restore));
        assert_eq!(app.restore_target.as_deref(), Some("old"));
        app.snapshot(rows(&["latest", "newer", "new", "old"]));
        assert_eq!(app.restore_target.as_deref(), Some("old"));
        app.key(KeyCode::Esc.into());
        assert!(app.confirmation.is_none());
        app.admin = false;
        assert!(matches!(app.key(KeyCode::Enter.into()), Intent::None));
        assert!(app.confirmation.is_none());
        assert!(app.message.contains("Read-only"));
    }
    #[test]
    fn renders_pending_and_small_terminals_without_polling() {
        for (width, height) in [(100, 30), (40, 10)] {
            let backend = ratatui::backend::TestBackend::new(width, height);
            let mut terminal = ratatui::Terminal::new(backend).unwrap();
            terminal.draw(|frame| App::default().draw(frame)).unwrap();
            let content: String = terminal
                .backend()
                .buffer()
                .content
                .iter()
                .map(|cell| cell.symbol())
                .collect();
            assert!(content.contains("ARK"));
            assert!(!content.contains("\x1b[2J"));
        }
    }
    #[test]
    fn log_text_cannot_inject_terminal_escape_sequences() {
        assert_eq!(
            clean("\x1b[2JServerPassword=secret"),
            "[2JServerPassword=[redacted]"
        );
    }
}
