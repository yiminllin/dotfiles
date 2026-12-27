//! Numbered install steps and transient status lines.
use std::{
    cell::Cell,
    io::IsTerminal,
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};

#[path = "../../../stow/shared/paper/icons.rs"]
pub(crate) mod icons;

pub fn interactive() -> bool {
    std::io::stderr().is_terminal() && std::env::var("TERM").as_deref() != Ok("dumb")
}

struct Plan {
    stages: Vec<&'static str>,
    index: usize,
    started: Instant,
    since: Instant,
    detail: String,
    count: Option<(usize, usize)>,
    cached: bool,
    warnings: usize,
    notes: Vec<&'static str>,
    rows: usize,
}

#[derive(Default)]
pub struct Progress {
    plan: Arc<Mutex<Option<Plan>>>,
    transient: Cell<bool>,
}

fn color() -> bool {
    interactive() && std::env::var_os("NO_COLOR").is_none()
}

fn duration(seconds: u64) -> String {
    if seconds < 60 {
        format!("{seconds}s")
    } else {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    }
}

impl Plan {
    fn erase(&mut self) {
        if self.rows != 0 {
            eprint!("\r\x1b[{}A\x1b[J", self.rows);
            self.rows = 0;
        }
    }

    fn label(&self) -> String {
        format!("{:02}  {}", self.index + 1, self.stages[self.index])
    }

    fn draw(&mut self) {
        if !interactive() {
            return;
        }
        let (width, height) = rustix::termios::tcgetwinsize(std::io::stderr())
            .map(|size| (usize::from(size.ws_col), usize::from(size.ws_row)))
            .unwrap_or_default();
        let width = if width == 0 { 48 } else { (width - 1).min(50) };
        let height = if height == 0 {
            20
        } else {
            height.saturating_sub(2)
        };
        self.erase();
        if width < 18 || height < 2 {
            return;
        }

        let mut lines = Vec::new();
        let left = width - 10;
        let time = self.since.elapsed().as_secs();
        lines.push(format!("   {:<left$.left$}{time:>6}s", self.label()));
        if !self.detail.is_empty() && height >= 4 {
            if let Some((done, total)) = self.count {
                let count = format!("{}/{total}", done + 1);
                let space = width.saturating_sub(9 + count.len());
                lines.push(format!("       {:<space$.space$}  {count}", self.detail));
                let len = width - 7;
                let fill = len * done / total;
                lines.push(format!(
                    "       {}{}",
                    "━".repeat(fill),
                    "─".repeat(len - fill)
                ));
            } else {
                lines.push(format!("       {:.prec$}", self.detail, prec = width - 7));
            }
        }
        let remaining = height.saturating_sub(lines.len() + 1);
        for (i, name) in self
            .stages
            .iter()
            .enumerate()
            .skip(self.index + 1)
            .take(remaining)
        {
            lines.push(format!("   {:02}  {name:.prec$}", i + 1, prec = width - 7));
        }
        let elapsed = duration(self.started.elapsed().as_secs());
        let done = format!("{}/{} completed", self.index, self.stages.len());
        let space = width.saturating_sub(elapsed.len() + 1);
        lines.push(format!("{done:<space$.space$} {elapsed}"));
        self.rows = lines.len();
        let mut frame = String::new();
        for (i, line) in lines.iter().enumerate() {
            if !color() {
                frame.push_str(line);
            } else if i == 0 {
                frame.push_str(&format!(
                    "\x1b[1;34m{}  {}\x1b[0m",
                    icons::icon("progress", "current"),
                    &line[3..]
                ));
            } else {
                frame.push_str(&format!("\x1b[2m{line}\x1b[0m"));
            }
            frame.push('\n');
        }
        eprint!("{frame}");
    }

    fn complete(&mut self) {
        self.erase();
        let suffix = if self.cached { " cached" } else { "" };
        let width = rustix::termios::tcgetwinsize(std::io::stderr())
            .map(|s| usize::from(s.ws_col))
            .unwrap_or_default();
        let width = if width == 0 { 48 } else { (width - 1).min(50) };
        let left = width.saturating_sub(10 + suffix.len());
        eprintln!(
            "   {:<left$}{suffix}{:>6}s",
            self.label(),
            self.since.elapsed().as_secs()
        );
        self.index += 1;
        self.since = Instant::now();
        self.detail.clear();
        self.count = None;
        self.cached = false;
    }
}

pub fn error(text: impl std::fmt::Display) {
    if color() {
        eprint!("\x1b[31m{}\x1b[0m  ", icons::icon("status", "failed"));
    }
    eprintln!("Error: {text}");
}

impl Drop for Progress {
    fn drop(&mut self) {
        self.clear();
    }
}

impl Progress {
    pub fn begin(&self, host: &str, stages: Vec<&'static str>) {
        eprintln!("\n  Dotfiles  ·  {host}  ·  {}\n", std::env::consts::OS);
        let mut plan = Plan {
            stages,
            index: 0,
            started: Instant::now(),
            since: Instant::now(),
            detail: String::new(),
            count: None,
            warnings: 0,
            notes: Vec::new(),
            cached: false,
            rows: 0,
        };
        plan.draw();
        *self.plan.lock().unwrap() = Some(plan);
        if interactive() {
            let active = Arc::downgrade(&self.plan);
            thread::spawn(move || loop {
                thread::sleep(Duration::from_secs(1));
                let Some(active) = active.upgrade() else {
                    break;
                };
                let mut state = active.lock().unwrap();
                let Some(plan) = state.as_mut() else { break };
                plan.draw();
            });
        }
    }

    pub fn tool(&self, name: &str, index: usize, total: usize) {
        self.item(&format!("Installing {name}"), Some((index, total)));
    }

    pub fn item(&self, label: &str, count: Option<(usize, usize)>) {
        if let Some(plan) = self.plan.lock().unwrap().as_mut() {
            plan.detail = label.to_owned();
            plan.count = count;
            plan.draw();
        }
    }

    pub fn cached(&self) {
        if let Some(plan) = self.plan.lock().unwrap().as_mut() {
            plan.cached = true;
        }
    }

    pub fn record(&self, message: &'static str) {
        if let Some(plan) = self.plan.lock().unwrap().as_mut() {
            plan.notes.push(message);
        }
    }

    pub fn end_stage(&self, success: bool) {
        let mut state = self.plan.lock().unwrap();
        let mut plan = state.take().expect("begin before end_stage");
        if success {
            plan.complete();
            if plan.index < plan.stages.len() {
                plan.draw();
                *state = Some(plan);
                return;
            }
        } else {
            plan.erase();
            let label = plan.label();
            eprintln!(
                "Stopped at {label}  {}  ({}s)",
                plan.detail,
                plan.since.elapsed().as_secs()
            );
        }
        eprintln!(
            "\n  {}/{} completed · {} warning{} · {}",
            plan.index,
            plan.stages.len(),
            plan.warnings,
            if plan.warnings == 1 { "" } else { "s" },
            duration(plan.started.elapsed().as_secs())
        );
        if success {
            for note in plan.notes {
                eprintln!("  {note}");
            }
        } else if plan.stages.len() > 2 {
            eprintln!("Retry: ./bootstrap");
        }
    }

    pub fn clear(&self) {
        if self.transient.replace(false) {
            eprint!("\r\x1b[2K");
        }
    }

    pub fn syncing(&self, label: impl std::fmt::Display) {
        if interactive() {
            self.current(label);
        }
    }

    pub fn done(&self, label: &str, detail: &str) {
        self.clear();
        let mark = icons::icon("progress", "done");
        if color() {
            eprint!(" \x1b[32m{mark}\x1b[0m  {label}");
        } else {
            eprint!(" {mark}  {label}");
        }
        if !detail.is_empty() {
            let columns = rustix::termios::tcgetwinsize(std::io::stderr())
                .map(|s| usize::from(s.ws_col))
                .unwrap_or(40);
            let width = columns.min(40).saturating_sub(label.len() + 5);
            let value = format!("{detail:>width$}");
            if color() {
                eprint!(" \x1b[90m{value}\x1b[0m");
            } else {
                eprint!(" {value}");
            }
        }
        eprintln!();
    }

    pub fn current(&self, label: impl std::fmt::Display) {
        self.clear();
        if !interactive() {
            eprintln!("{label}");
            return;
        }
        if color() {
            eprint!("\x1b[34m{}\x1b[0m  ", icons::icon("progress", "current"));
        }
        eprint!("{label}");
        self.transient.set(true);
    }

    // Never redraw over a password, device code or browser prompt.
    pub fn prompt<T>(&self, action: impl FnOnce() -> T) -> T {
        self.clear();
        let mut state = self.plan.lock().unwrap();
        if let Some(plan) = state.as_mut() {
            plan.erase();
        }
        let result = action();
        if let Some(plan) = state.as_mut() {
            plan.draw();
        }
        result
    }

    pub fn warning(&self, text: impl std::fmt::Display) {
        if let Some(plan) = self.plan.lock().unwrap().as_mut() {
            plan.warnings += 1;
        }
        self.prompt(|| {
            if color() {
                eprintln!("\x1b[33m{text}\x1b[0m");
            } else {
                eprintln!("{text}");
            }
        });
    }
}
