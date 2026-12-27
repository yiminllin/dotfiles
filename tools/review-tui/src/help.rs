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
    if guide {
        group(
            "Review changes",
            &[
                ("]n/[n", "Next or previous recent hunk"),
                ("R", "Toggle recent changes only"),
                ("u", "Retry or regenerate the Guide"),
            ],
        );
    }
    if guide && scrollview {
        group(
            "Scrollview Guide",
            &[
                ("j/k", "Preview without leaving Guide"),
                ("C", "Open conversations over the Guide"),
                ("Space", "Toggle a folder in the file browser"),
                ("Esc", "Return to list or restore code position"),
                ("Enter", "Jump to code or toggle folder"),
                ("Shift-Tab", "Cycle All / Unviewed / Viewed"),
                ("/", "Search sections, paths and explanations"),
                (
                    "a",
                    "Start a conversation; ask from Overview to update the whole guide",
                ),
                ("←/→ · 0/$", "Pan wide diagrams or code"),
                ("]c/[c", "Next or previous hunk"),
            ],
        );
    } else if guide {
        group(
            "Guide",
            &[
                ("Esc", "Return from details to the list"),
                (
                    if vertical { "Ctrl-k/j" } else { "Ctrl-h/l" },
                    "Focus list / details",
                ),
                ("←/→ · 0/$", "Pan wide diagrams or code"),
                (
                    "Enter",
                    "Scroll diff from Overview, or jump to selected code",
                ),
                ("j/k", "Preview code without leaving Guide"),
                ("C", "Open conversations over the Guide"),
                (
                    "a",
                    "Start a conversation; ask from Overview to update the whole guide",
                ),
                ("]c/[c", "Next or previous hunk"),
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
                ("d", "Toggle Open / Done"),
                ("r", "Reply inline"),
            ],
        );
    }
    group(
        "Window",
        &[
            ("Ctrl-h", "Focus Before from the list or stacked dock"),
            ("Ctrl-l", "Focus After from the stacked dock"),
            ("Ctrl-j", "Switch to Pi from the bottom of the dock"),
            ("Z", "Toggle full screen; in Guide, focus details on zoom"),
        ],
    );
    if guide {
        let viewed = crate::icon("progress", "viewed");
        let view_states = format!("{viewed} / {}", crate::icon("progress", "unviewed"));
        let folder_states = format!(
            "{} / {}",
            crate::icon("navigation", "folded"),
            crate::icon("navigation", "expanded")
        );
        let mut icons = vec![
            (crate::icon("progress", "recent"), "Recent change"),
            if scrollview {
                (viewed, "Viewed")
            } else {
                (view_states.as_str(), "Viewed / not viewed")
            },
            (
                crate::icon("progress", "current"),
                "Current unviewed location",
            ),
        ];
        if scrollview {
            icons.push((&folder_states, "Folded / open folder"));
        }
        group("Guide icons", &icons);
    } else {
        group(
            "Thread icons",
            &[
                (
                    &format!(
                        "{} / {}",
                        crate::icon("progress", "unread"),
                        crate::icon("progress", "done")
                    ),
                    "Unread / Done",
                ),
                (
                    &format!(
                        "{} / {} / {}",
                        crate::icon("activity", "running"),
                        crate::icon("activity", "queued"),
                        crate::icon("status", "needs_input")
                    ),
                    "Replying / queued / needs input",
                ),
                (
                    &format!(
                        "{}L / {}L",
                        crate::icon("review", "before"),
                        crate::icon("review", "after")
                    ),
                    "Before / After source line or range",
                ),
                (
                    crate::icon("links", "conversation"),
                    "Messages in a conversation",
                ),
            ],
        );
    }
    group(
        "Header",
        &[
            (crate::icon("activity", "running"), "Review updating"),
            (crate::icon("progress", "done"), "Review updated"),
        ],
    );
    lines
}
