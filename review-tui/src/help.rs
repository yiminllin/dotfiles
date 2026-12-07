use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

fn keycap(key: &str, accent: Style) -> Span<'static> {
    Span::styled(format!("[{key}]"), accent.add_modifier(Modifier::BOLD))
}

pub fn hints(items: &[(&str, &str)], width: u16, accent: Style) -> Line<'static> {
    let mut remaining = usize::from(width).saturating_sub(3);
    let mut spans = Vec::new();
    for &(key, label) in items {
        let badge = keycap(key, accent);
        let label = Span::raw(format!(" {label}  "));
        let need = badge.width() + label.width();
        if need > remaining {
            break;
        }
        remaining -= need;
        spans.extend([badge, label]);
    }
    spans.push(keycap("?", accent));
    Line::from(spans)
}

pub fn shortcuts(guide: bool, vertical: bool, accent: Style, heading: Style) -> Vec<Line<'static>> {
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
            (
                if vertical { "Ctrl-k/j" } else { "Ctrl-h/l" },
                "Focus list / details",
            ),
            ("]r/[r", "Next or previous section; focus Guide"),
            ("z", "Expand Guide details or show Overview files"),
            ("←/→ · 0/$", "Pan wide diagrams or code"),
            (
                "Enter",
                if guide {
                    "Scroll diff from Overview, or jump to selected code"
                } else {
                    "Jump to pinned code"
                },
            ),
        ],
    );
    if guide {
        group(
            "Guide",
            &[
                ("j/k", "Preview code without leaving Guide"),
                ("Space", "Fold or unfold a section or group"),
                ("]c/[c", "Next or previous hunk"),
                ("r / gu", "Update the guide / refine with feedback"),
                ("z on Overview", "Show or hide the Scrollview file tree"),
                (
                    "Enter on a file or folder",
                    "Jump to the file or toggle the folder",
                ),
                ("n on a file", "Add a private file note"),
            ],
        );
    } else {
        group(
            "Threads",
            &[
                (
                    "C",
                    "Open conversation or return to Threads; mark Unread as Pending",
                ),
                ("j/k", "Move between threads, skipping folder headings"),
                ("]t/[t", "Next or previous unread thread"),
                ("]c/[c", "Open Guide at the next or previous hunk"),
                ("Space / S", "Mark read / cycle state"),
                ("r", "Reply; Esc then :wq saves, :q! discards"),
                ("dd / dw", "Delete a line or word in reply Normal mode"),
                ("gm", "Review thread actions"),
                ("h/l", "Pan a zoomed conversation"),
                ("a", "Answer the waiting Pi question"),
                ("Ctrl-j", "Focus the tmux pane below the conversation"),
                ("Ctrl-u/d", "Scroll the conversation"),
            ],
        );
    }
    group(
        "Window",
        &[
            ("Ctrl-h", "Focus Before from the list or stacked dock"),
            ("Ctrl-l", "Focus After from the stacked dock"),
            ("Z", "Toggle full screen"),
        ],
    );
    if guide {
        group(
            "Guide icons",
            &[
                ("● / ○", "Viewed / not viewed"),
                ("│", "Open diff location"),
                ("› / ⌄", "Folded / open"),
            ],
        );
    } else {
        group(
            "Thread icons",
            &[
                ("󰌾 / ", "Private note / GitHub thread"),
                ("!", "Finding"),
                ("…", "Needs a check: missing test or evidence"),
                ("?", "Question, curiosity, or Ask Pi"),
                ("i / ~", "Guide note / nit"),
            ],
        );
        group(
            "Severity",
            &[
                ("Red", "High, critical, or blocker"),
                ("Orange", "Medium"),
                ("Yellow", "Low"),
                ("Slate gray", "Info or nit"),
            ],
        );
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_hints_keep_help_and_hide_whole_actions() {
        let items = [("Enter", "Code"), ("v/V", "Viewed")];
        assert_eq!(
            hints(&items, 32, Style::default()).to_string(),
            "[Enter] Code  [v/V] Viewed  [?]"
        );
        assert_eq!(
            hints(&items, 18, Style::default()).to_string(),
            "[Enter] Code  [?]"
        );
    }
}
