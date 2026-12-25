use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

fn keycap(key: &str, accent: Style) -> Span<'static> {
    Span::styled(format!("[{key}]"), accent.add_modifier(Modifier::BOLD))
}

pub fn shortcuts(
    guide: bool,
    scrollview: bool,
    vertical: bool,
    accent: Style,
    heading: Style,
) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut group = |title: &'static str, entries: &[(&str, &str)]| {
        if !lines.is_empty() {
            lines.push(Line::default());
        }
        lines.push(Line::styled(title, heading));
        for &(key, action) in entries {
            lines.push(Line::from(vec![
                keycap(key, accent),
                Span::raw(format!(" {action}")),
            ]));
        }
    };
    group(
        "Navigation",
        &[
            ("Tab", "Switch Guide and Threads"),
            ("j/k · gg/G", "Move, or go to the start/end"),
            ("Ctrl-d/u", "Scroll half a page"),
            ("]r/[r", "Next or previous section; focus Guide"),
        ],
    );
    if guide && scrollview {
        group(
            "Scrollview Guide",
            &[
                ("j/k", "Preview without leaving Guide"),
                ("C / Esc", "Read details / return to index"),
                ("Esc in index", "Restore the original code position"),
                ("Enter", "Jump to code or toggle folder"),
                ("Shift-Tab", "Cycle All / Unviewed / Viewed"),
                ("/", "Search sections, paths and explanations"),
                ("z", "Switch between changes and the file tree"),
                ("n on a file", "Add a private file note"),
                ("←/→ · 0/$", "Pan wide diagrams or code"),
                ("]c/[c", "Next or previous hunk"),
                ("r / gu", "Update the guide / refine with feedback"),
            ],
        );
    } else if guide {
        group(
            "Guide",
            &[
                (
                    if vertical { "Ctrl-k/j" } else { "Ctrl-h/l" },
                    "Focus list / details",
                ),
                ("z", "Expand details"),
                ("←/→ · 0/$", "Pan wide diagrams or code"),
                (
                    "Enter",
                    "Scroll diff from Overview, or jump to selected code",
                ),
                ("j/k", "Preview code without leaving Guide"),
                ("Space", "Fold or unfold a section or group"),
                ("]c/[c", "Next or previous hunk"),
                ("r / gu", "Update the guide / refine with feedback"),
            ],
        );
    } else {
        group(
            "Threads",
            &[
                ("j/k", "Preview the selected range in code"),
                ("Enter / C", "Jump to code / open inline conversation"),
                ("Shift-Tab", "Cycle Open / Unread / Done / All"),
                (
                    "/",
                    "Search file paths and summaries; Enter applies, Esc cancels",
                ),
                ("Esc", "Restore the original code position"),
                ("]t/[t", "Next or previous open thread"),
                ("]T/[T", "All threads, including Done"),
                ("]u/[u", "Unread threads only"),
                ("]c/[c", "Open Guide at the next or previous hunk"),
                ("s", "Cycle Unread / Pending / Done"),
                ("d", "Mark Done or reopen"),
                ("r", "Reply inline"),
                ("gm", "Review thread actions"),
                ("A", "Answer the waiting Pi question"),
            ],
        );
    }
    group(
        "Window",
        &[
            ("Ctrl-h", "Focus Before from the list or stacked dock"),
            ("Ctrl-l", "Focus After from the stacked dock"),
            ("Ctrl-j", "Switch to Pi from the bottom of the dock"),
            ("Z", "Toggle full screen"),
        ],
    );
    if guide {
        group(
            "Guide icons",
            &[
                if scrollview {
                    ("", "Viewed")
                } else {
                    (" / ○", "Viewed / not viewed")
                },
                ("●", "Current unviewed location"),
                ("› / ⌄", "Folded / open"),
            ],
        );
    } else {
        group(
            "Thread icons",
            &[
                ("● / ", "Unread / Done"),
                (" / … / ?", "Replying / queued / needs input"),
                ("−L / +L", "Before / After source line or range"),
                ("", "Messages in a conversation"),
            ],
        );
    }
    lines
}
