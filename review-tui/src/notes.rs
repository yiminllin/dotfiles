use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use serde::Deserialize;
use unicode_width::UnicodeWidthChar;

pub struct Styles {
    pub heading: Style,
    pub accent: Style,
    pub muted: Style,
    pub code: Style,
}

#[derive(Deserialize, PartialEq)]
pub struct Message {
    author: String,
    body: String,
    role: String,
}

pub struct Card {
    pub start: usize,
    pub end: usize,
    pub style: Style,
}

pub fn conversation(
    context: &str,
    messages: &[Message],
    styles: &Styles,
    width: u16,
    left: &mut usize,
) -> (Vec<Line<'static>>, usize, Vec<Card>) {
    let mut pan = *left;
    let (mut lines, mut overflow) = render(context, styles, usize::from(width), &mut pan);
    if messages.is_empty() {
        *left = pan;
        return (lines, overflow, Vec::new());
    }
    let height = |lines: &[Line<'static>]| {
        Paragraph::new(lines.to_vec())
            .wrap(Wrap { trim: false })
            .line_count(width)
    };
    let mut position = height(&lines);
    let mut cards = Vec::new();
    for message in messages {
        if !lines.is_empty() {
            lines.push(Line::default());
            position += 1;
        }
        let (icon, style) = match message.role.as_str() {
            "agent" => ("", styles.accent),
            "github" => ("", styles.muted),
            _ => ("", styles.heading),
        };
        let author = message
            .author
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let mut card = vec![Line::styled(format!("{icon} {author}"), style)];
        let mut pan = *left;
        let (body, limit) = render(&message.body, styles, usize::from(width), &mut pan);
        overflow = overflow.max(limit);
        card.extend(body);
        card.push(Line::default());
        let end = position + height(&card).saturating_sub(1);
        cards.push(Card {
            start: position,
            end,
            style,
        });
        lines.extend(card);
        position = end + 1;
    }
    *left = (*left).min(overflow);
    (lines, overflow, cards)
}

pub fn preview(markdown: &str) -> String {
    Parser::new(markdown)
        .filter_map(|event| match event {
            Event::Text(text) | Event::Code(text) | Event::InlineHtml(text) => Some(text),
            _ => None,
        })
        .fold(String::new(), |mut preview, text| {
            preview.push_str(&text);
            preview
        })
}

pub fn render(
    markdown: &str,
    styles: &Styles,
    width: usize,
    left: &mut usize,
) -> (Vec<Line<'static>>, usize) {
    let mut notes = Notes {
        styles,
        code_rows: Vec::new(),
        lines: Vec::new(),
        spans: Vec::new(),
        inline: vec![Style::default()],
        lists: Vec::new(),
        quote: 0,
        code: false,
    };
    for event in Parser::new_ext(
        markdown,
        Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH,
    ) {
        notes.event(event);
    }
    notes.flush();
    while notes.lines.last().is_some_and(|line| line.spans.is_empty()) {
        notes.lines.pop();
    }
    let overflow = notes
        .code_rows
        .iter()
        .map(|&row| notes.lines[row].width())
        .max()
        .unwrap_or(0)
        .saturating_sub(width);
    *left = (*left).min(overflow);
    // Do not pan past the end of a shorter code block just because another block is wider.
    for block in notes.code_rows.chunk_by(|a, b| *b == *a + 1) {
        let block_width = block
            .iter()
            .map(|&row| notes.lines[row].width())
            .max()
            .unwrap_or(0);
        let pan = (*left).min(block_width.saturating_sub(width));
        for &row in block {
            let line = &mut notes.lines[row];
            line.spans = vec![Span::raw(code_slice(&line.to_string(), pan, width))];
        }
    }
    (notes.lines, overflow)
}

fn code_slice(line: &str, left: usize, width: usize) -> String {
    let right = left + width;
    let mut result = String::new();
    let mut column = 0;
    for ch in line.chars() {
        let next = column + ch.width().unwrap_or(0);
        if column >= right {
            break;
        }
        if next > left {
            if column < left || next > right {
                result.push_str(&" ".repeat(next.min(right) - column.max(left)));
            } else {
                result.push(ch);
            }
        }
        column = next;
    }
    result.push_str(&" ".repeat(right.saturating_sub(column.max(left))));
    result
}

struct Notes<'a> {
    styles: &'a Styles,
    code_rows: Vec<usize>,
    lines: Vec<Line<'static>>,
    spans: Vec<Span<'static>>,
    inline: Vec<Style>,
    lists: Vec<Option<u64>>,
    quote: usize,
    code: bool,
}

impl Notes<'_> {
    fn flush(&mut self) {
        if self.spans.is_empty() && !self.code {
            return;
        }
        let mut spans = Vec::new();
        if !self.code && self.quote > 0 {
            spans.push(Span::styled("│ ".repeat(self.quote), self.styles.muted));
        }
        spans.append(&mut self.spans);
        let style = if self.code {
            self.styles.code
        } else {
            Style::default()
        };
        if self.code {
            self.code_rows.push(self.lines.len());
        }
        self.lines.push(Line::from(spans).style(style));
    }

    fn gap(&mut self) {
        self.flush();
        if self.lines.last().is_some_and(|line| !line.spans.is_empty()) {
            self.lines.push(Line::default());
        }
    }

    fn styled(&self, style: Style) -> Style {
        self.inline.last().copied().unwrap_or_default().patch(style)
    }

    fn push(&mut self, text: impl Into<String>, extra: Style) {
        self.spans
            .push(Span::styled(text.into(), self.styled(extra)));
    }

    fn event(&mut self, event: Event<'_>) {
        let bold = Style::new().add_modifier(Modifier::BOLD);
        match event {
            Event::Start(Tag::Heading { .. }) => {
                self.gap();
                self.inline
                    .push(self.styled(self.styles.heading.patch(bold)));
            }
            Event::Start(Tag::Strong) => self.inline.push(self.styled(bold)),
            Event::Start(Tag::Emphasis) => self
                .inline
                .push(self.styled(Style::new().add_modifier(Modifier::ITALIC))),
            Event::Start(Tag::Strikethrough) => self
                .inline
                .push(self.styled(Style::new().add_modifier(Modifier::CROSSED_OUT))),
            Event::Start(Tag::Link { .. }) => self
                .inline
                .push(self.styled(self.styles.accent.add_modifier(Modifier::UNDERLINED))),
            Event::End(
                TagEnd::Strong | TagEnd::Emphasis | TagEnd::Strikethrough | TagEnd::Link,
            ) => {
                self.inline.pop();
            }
            Event::End(TagEnd::Heading(_)) => {
                self.gap();
                self.inline.pop();
            }
            Event::Start(Tag::CodeBlock(_)) => {
                self.gap();
                self.code = true;
            }
            Event::End(TagEnd::CodeBlock) => {
                if !self.spans.is_empty() {
                    self.flush();
                }
                self.code = false;
                self.gap();
            }
            Event::Text(text) if self.code => {
                for line in text.split_inclusive('\n') {
                    let content = line.strip_suffix('\n').unwrap_or(line);
                    self.spans.push(Span::raw(content.to_owned()));
                    if line.ends_with('\n') {
                        self.flush();
                    }
                }
            }
            Event::Start(Tag::List(first)) => {
                if self.lists.is_empty() {
                    self.gap();
                } else {
                    self.flush();
                }
                self.lists.push(first);
            }
            Event::Start(Tag::Item) => {
                let indent = self.lists.len().saturating_sub(1);
                let bullet = match self.lists.last_mut() {
                    Some(Some(number)) => {
                        let marker = format!("{number}. ");
                        *number = number.saturating_add(1);
                        marker
                    }
                    _ => "• ".into(),
                };
                self.push(
                    format!("{}{bullet}", "  ".repeat(indent)),
                    self.styles.accent,
                );
            }
            Event::End(TagEnd::Item) => self.flush(),
            Event::End(TagEnd::List(_)) => {
                self.lists.pop();
                if self.lists.is_empty() {
                    self.gap();
                }
            }
            Event::Start(Tag::BlockQuote(_)) => {
                self.gap();
                self.quote += 1;
            }
            Event::End(TagEnd::BlockQuote(_)) => {
                self.gap();
                self.quote = self.quote.saturating_sub(1);
            }
            Event::End(TagEnd::Paragraph) if self.lists.is_empty() => self.gap(),
            Event::End(TagEnd::Paragraph) => self.flush(),
            Event::SoftBreak | Event::HardBreak => self.flush(),
            Event::Text(text) | Event::Html(text) | Event::InlineHtml(text) => {
                self.push(text.into_string(), Style::default())
            }
            Event::Code(text) => self.push(text.into_string(), self.styles.code),
            Event::TaskListMarker(checked) => {
                self.push(if checked { "✓ " } else { "○ " }, self.styles.accent)
            }
            Event::Rule => {
                self.gap();
                self.push("────────", self.styles.muted);
                self.gap();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::style::Color;

    #[test]
    fn message_anchors_follow_wrapped_bodies() {
        use ratatui::{buffer::Buffer, layout::Rect, widgets::Widget};
        let styles = Styles {
            heading: Style::new().fg(Color::Blue),
            accent: Style::new().fg(Color::Cyan),
            muted: Style::default(),
            code: Style::default(),
        };
        let messages = [
            Message {
                author: "You".into(),
                body: "A long prompt wraps across more than one row.".into(),
                role: "user".into(),
            },
            Message {
                author: "Pi".into(),
                body: "Answer".into(),
                role: "agent".into(),
            },
        ];
        let width = 18;
        let (lines, _, cards) = conversation("Review thread", &messages, &styles, width, &mut 0);
        let area = Rect::new(0, 0, width, 24);
        let mut buffer = Buffer::empty(area);
        Paragraph::new(lines)
            .wrap(Wrap { trim: false })
            .render(area, &mut buffer);
        for (card, icon, color) in [(&cards[0], "", Color::Blue), (&cards[1], "", Color::Cyan)]
        {
            let cell = &buffer[(0, card.start as u16)];
            assert_eq!(cell.symbol(), icon);
            assert_eq!(cell.fg, color);
        }
        assert!(cards[0].end > cards[0].start + 3);
        assert_eq!(cards[1].start, cards[0].end + 2);
    }

    #[test]
    fn pans_code_without_clipping_prose() {
        let styles = Styles {
            heading: Style::default(),
            accent: Style::default(),
            muted: Style::default(),
            code: Style::new().bg(Color::White),
        };
        let mut left = usize::MAX;
        let (lines, overflow) = render(
            "Prose stays wrapped.\n\n~~~\n012345界end\n~~~",
            &styles,
            4,
            &mut left,
        );
        assert_eq!(left, overflow);
        assert_eq!(lines[0].to_string(), "Prose stays wrapped.");
        assert_eq!(lines[2].to_string(), " end");
        assert_eq!(lines[2].style.bg, Some(Color::White));
    }

    #[test]
    fn pan_keeps_shorter_blocks_and_message_rows_visible() {
        let styles = Styles {
            heading: Style::default(),
            accent: Style::default(),
            muted: Style::default(),
            code: Style::default(),
        };
        let messages = [Message {
            author: "Pi".into(),
            role: "agent".into(),
            body: "```\nshort\n```\n\n```\n012345678901234567890123456789\n```".into(),
        }];
        let (first, _, before) = conversation("Details", &messages, &styles, 16, &mut 0);
        let mut pan = usize::MAX;
        let (panned, _, after) = conversation("Details", &messages, &styles, 16, &mut pan);
        assert_eq!(first.len(), panned.len());
        assert_eq!(
            (before[0].start, before[0].end),
            (after[0].start, after[0].end)
        );
        assert!(panned
            .iter()
            .any(|line| line.to_string().trim_end() == "short"));
    }

    #[test]
    fn styles_notes_without_flattening_code_or_showing_markup() {
        assert_eq!(preview("## Check `code`"), "Check code");
        let styles = Styles {
            heading: Style::new().fg(Color::Blue),
            accent: Style::new().fg(Color::Cyan),
            muted: Style::new().fg(Color::Gray),
            code: Style::new().fg(Color::LightRed).bg(Color::White),
        };
        let (notes, overflow) = render("## Check\n\n- **Keep** `x` near [source](https://example.invalid).\n  - Child\n\n> Explanation\n\n~~~rs\n  // *keep literal*\n  call();\n~~~", &styles, 28, &mut 0);
        assert_eq!(overflow, 0);
        let text = notes
            .iter()
            .map(|line| line.to_string().trim_end().to_owned())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(
            text.contains("Check\n\n• Keep x near source.\n  • Child"),
            "{text}"
        );
        assert!(text.contains("│ Explanation"));
        assert!(text.contains("  // *keep literal*\n  call();"));
        assert_eq!(notes[0].spans[0].style.fg, Some(Color::Blue));
        let spans = notes
            .iter()
            .flat_map(|line| &line.spans)
            .collect::<Vec<_>>();
        assert!(spans
            .iter()
            .any(|s| s.content == "Keep" && s.style.add_modifier.contains(Modifier::BOLD)));
        assert!(spans
            .iter()
            .any(|s| s.content == "source" && s.style.add_modifier.contains(Modifier::UNDERLINED)));
        let code: Vec<_> = notes
            .iter()
            .filter(|line| line.style.bg == Some(Color::White))
            .collect();
        assert_eq!(code.len(), 2);
        assert!(code.iter().all(|line| line.width() == 28));
        let area = ratatui::layout::Rect::new(0, 0, 28, notes.len() as u16);
        let mut buffer = ratatui::buffer::Buffer::empty(area);
        use ratatui::widgets::{Paragraph, Widget, Wrap};
        let code_start = notes
            .iter()
            .position(|line| line.style.bg == Some(Color::White))
            .unwrap() as u16;
        Paragraph::new(notes)
            .wrap(Wrap { trim: false })
            .render(area, &mut buffer);
        for y in code_start..code_start + 2 {
            for x in 0..area.width {
                assert_eq!(buffer[(x, y)].bg, Color::White, "code cell ({x}, {y})");
            }
        }
    }
}
