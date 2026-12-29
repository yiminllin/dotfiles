use crate::progress::{icons::icon, Progress};
use std::{env, io::IsTerminal, process::ExitCode};

// Icon, activity, two gaps, schedule and timestamp.
const TABLE_WIDTH: usize = 3 + 27 + 2 + 19 + 2 + 19;

#[derive(Clone, Copy, PartialEq)]
pub enum Activity {
    Recent,
    /// Not recent, but the machine may only have been asleep.
    Late,
    Missed,
}

pub struct Report {
    lines: Vec<String>,
    passed: usize,
    failed: usize,
    warnings: usize,
    width: usize,
    colors: serde_json::Value,
    progress: Option<Progress>,
}

impl Report {
    pub fn new(title: &str, standalone: bool) -> Self {
        let terminal = std::io::stdout().is_terminal() && env::var("TERM").as_deref() != Ok("dumb");
        let width = rustix::termios::tcgetwinsize(std::io::stdout())
            .map(|s| s.ws_col)
            .unwrap_or(0);
        let colors = if terminal && env::var_os("NO_COLOR").is_none() {
            serde_json::from_str(include_str!(
                "../../../../stow/shared/paper/.config/paper/colors.json"
            ))
            .unwrap()
        } else {
            serde_json::Value::Null
        };
        let mut report = Self {
            lines: vec![],
            passed: 0,
            failed: 0,
            warnings: 0,
            width: if width == 0 {
                TABLE_WIDTH
            } else {
                usize::from(width).clamp(8, TABLE_WIDTH + 2) - 2
            },
            colors,
            progress: (standalone && crate::progress::interactive()).then(Progress::default),
        };
        report.section("workspace", "board", "Workspace health");
        let clock =
            crate::command::output(std::process::Command::new("date").arg("+%Y-%m-%d %H:%M:%S %Z"))
                .unwrap_or_default();
        report.row("", "muted", title, &clock);
        report
    }

    fn paint(&self, key: &str, text: &str) -> String {
        let Some(hex) = self.colors[key].as_str() else {
            return text.to_owned();
        };
        let rgb = u32::from_str_radix(&hex[1..], 16).unwrap();
        format!(
            "\x1b[38;2;{};{};{}m{text}\x1b[0m",
            rgb >> 16,
            rgb >> 8 & 255,
            rgb & 255
        )
    }

    fn separator(&mut self) {
        self.lines
            .push(self.paint("border_strong", &"─".repeat(self.width)));
    }

    pub fn section(&mut self, group: &str, glyph: &str, name: &str) {
        if let Some(progress) = &self.progress {
            progress.current(name);
        }
        if !self.lines.is_empty() {
            self.separator();
        }
        self.lines
            .push(self.paint("blue", &format!("{}  {name}", icon(group, glyph))));
    }

    pub fn detail(&mut self, text: &str) {
        let color = if text.starts_with('→') {
            "blue"
        } else {
            "muted"
        };
        self.lines.push(format!("   {}", self.paint(color, text)));
    }

    fn row(&mut self, glyph: &str, color: &str, label: &str, value: &str) {
        let left = if glyph.is_empty() {
            self.paint("muted", &format!("   {label}"))
        } else {
            format!("{}  {label}", self.paint(color, glyph))
        };
        let gap = self
            .width
            .saturating_sub(3 + label.chars().count() + value.chars().count());
        if value.is_empty() {
            self.lines.push(left);
            return;
        }
        let value = self.paint(if color == "teal" { "muted" } else { color }, value);
        if gap < 2 {
            self.lines.push(format!("{left}\n    {value}"));
        } else {
            self.lines.push(format!("{left}{}{value}", " ".repeat(gap)));
        }
    }

    pub fn info(&mut self, label: &str, value: &str) {
        self.row(icon("progress", "pending"), "muted", label, value);
    }

    pub fn check(&mut self, label: &str, ok: bool, value: &str) {
        if ok {
            self.passed += 1;
            self.row(icon("progress", "done"), "teal", label, value);
        } else {
            self.failed += 1;
            self.row(icon("status", "failed"), "red", label, value);
        }
    }

    pub fn activity_header(&mut self) {
        self.lines.push(String::new());
        if self.width >= TABLE_WIDTH {
            self.detail(&format!(
                "{:<29}{:<21}{:>19}",
                "Activity", "Schedule", "Last success"
            ));
        }
    }

    pub fn activity(&mut self, label: &str, schedule: &str, last: &str, activity: Activity) {
        let wide = self.width >= TABLE_WIDTH;
        let value = if wide {
            format!("{schedule:<21}{last:>19}")
        } else {
            String::new()
        };
        match activity {
            Activity::Late => self.warn(label, &value),
            _ => self.check(label, activity == Activity::Recent, &value),
        }
        if !wide {
            self.row("", "muted", schedule, last);
        }
    }

    pub fn warn(&mut self, label: &str, value: &str) {
        self.warnings += 1;
        self.row(icon("status", "blocked"), "amber", label, value);
    }

    pub fn group(&mut self, label: &str, total: usize, errors: Vec<String>, repair: &str) {
        let passed = total - errors.len();
        self.passed += passed;
        self.failed += errors.len();
        let value = format!("{passed}/{total}");
        if errors.is_empty() {
            self.row(icon("progress", "done"), "teal", label, &value);
        } else {
            self.row(icon("status", "failed"), "red", label, &value);
            for error in errors {
                self.detail(&error);
            }
            self.detail(repair);
        }
    }

    pub fn summary(mut self) -> ExitCode {
        if let Some(progress) = &self.progress {
            progress.clear();
        }
        self.separator();
        for line in &self.lines {
            println!(" {line}");
        }
        print!(
            " Health: {}/{} checks passed",
            self.passed,
            self.passed + self.failed
        );
        if self.failed > 0 {
            print!(
                " · {}",
                self.paint("red", &format!("{} failed", self.failed))
            );
        }
        if self.warnings > 0 {
            let suffix = if self.warnings == 1 { "" } else { "s" };
            print!(
                " · {}",
                self.paint("amber", &format!("{} warning{suffix}", self.warnings))
            );
        }
        println!();
        if self.failed == 0 {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}
