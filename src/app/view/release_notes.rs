//! What a release says about itself, which GitHub has as Markdown, as text for the update dialog:
//! headings, lists, bold, italic and links. What there is no such text for (a picture, a table's
//! lines) shows its words.

use super::*;
use comrak::nodes::{ListType, NodeValue};
use comrak::{Arena, Node, Options, parse_document};

/// How far a list is set in from what it is in, which is also the room for its bullets.
const INDENT: f64 = 20.0;

/// A heading, a paragraph, or the first or another paragraph of a list item.
#[derive(Debug, Default, PartialEq)]
struct Line {
    /// 1 through 6, or 0: not a heading.
    heading: u8,
    /// How many lists it is in.
    depth: usize,
    /// The bullet or number before it.
    marker: Option<String>,
    text: Vec<RichTextInline>,
}

pub(super) fn view(markdown: &str) -> View {
    let rows: Vec<(u64, View)> = lines(markdown)
        .into_iter()
        .enumerate()
        .map(|(index, line)| (index as u64, row(line, index == 0)))
        .collect();
    StackPanel::new().spacing(6.0).keyed_children(rows)
}

fn row(line: Line, first: bool) -> View {
    let size = match line.heading {
        0 => 13.0,
        1 => 17.0,
        2 => 15.0,
        _ => 14.0,
    };
    let text = RichTextBlock::new()
        .paragraphs(RichText::single_paragraph(line.text))
        .font_size(size)
        .text_wrapping(TextWrapping::Wrap);
    if line.depth == 0 {
        let above = if line.heading > 0 && !first { 8.0 } else { 0.0 };
        return text.margin(Thickness::new(0.0, above, 0.0, 0.0)).into();
    }
    Grid::new()
        .columns([GridLength::Pixel(INDENT), GridLength::STAR])
        .margin(Thickness::new(INDENT * (line.depth - 1) as f64, 0.0, 0.0, 0.0))
        .children((
            TextBlock::new()
                .text(line.marker.unwrap_or_default())
                .font_size(size)
                .grid_column(0),
            text.grid_column(1),
        ))
}

fn lines(markdown: &str) -> Vec<Line> {
    let mut options = Options::default();
    options.extension.strikethrough = true;
    options.extension.table = true;
    options.extension.tasklist = true;
    options.extension.autolink = true;
    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &options);
    let mut lines = Vec::new();
    blocks(root, 0, &mut None, &mut lines);
    lines
}

/// The lines of the blocks in `parent`. The first of them takes the `marker`.
fn blocks<'a>(parent: Node<'a>, depth: usize, marker: &mut Option<String>, out: &mut Vec<Line>) {
    for child in parent.children() {
        let value = child.data().value.clone();
        let mut push = |heading: u8, text: Vec<RichTextInline>| {
            if !text.is_empty() {
                out.push(Line { heading, depth, marker: marker.take(), text });
            }
        };
        match value {
            NodeValue::Heading(heading) => push(heading.level, inlines(child, true, false)),
            NodeValue::Paragraph => push(0, inlines(child, false, false)),
            NodeValue::CodeBlock(code) => {
                let mut text = Vec::new();
                for (index, line) in code.literal.trim_end().lines().enumerate() {
                    if index > 0 {
                        text.push(RichTextInline::LineBreak);
                    }
                    text.push(RichTextInline::Run(RichTextRun::plain(line)));
                }
                push(0, text);
            }
            NodeValue::List(list) => {
                for (index, item) in child.children().enumerate() {
                    let mut marker = Some(match &item.data().value {
                        NodeValue::TaskItem(task) if task.symbol.is_some() => "\u{2611}".into(),
                        NodeValue::TaskItem(_) => "\u{2610}".into(),
                        _ if list.list_type == ListType::Ordered => {
                            format!("{}.", list.start + index)
                        }
                        _ => "\u{2022}".into(),
                    });
                    blocks(item, depth + 1, &mut marker, out);
                }
            }
            NodeValue::Table(_) => {
                for (index, row) in child.children().enumerate() {
                    let mut text = Vec::new();
                    for cell in row.children() {
                        if !text.is_empty() {
                            text.push(RichTextInline::Run(RichTextRun::plain("  |  ")));
                        }
                        text.extend(inlines(cell, index == 0, false));
                    }
                    push(0, text);
                }
            }
            // Comments, mostly.
            NodeValue::HtmlBlock(_) | NodeValue::ThematicBreak(_) => {}
            _ => blocks(child, depth, marker, out),
        }
    }
}

fn inlines<'a>(parent: Node<'a>, is_bold: bool, is_italic: bool) -> Vec<RichTextInline> {
    let run = |text: String| RichTextInline::Run(RichTextRun { text, is_bold, is_italic });
    let mut out = Vec::new();
    for child in parent.children() {
        let value = child.data().value.clone();
        match value {
            NodeValue::Text(text) => out.push(run(text.to_string())),
            NodeValue::Code(code) => out.push(run(code.literal)),
            // GitHub starts a new line in a release's notes where their Markdown does.
            NodeValue::SoftBreak | NodeValue::LineBreak => out.push(RichTextInline::LineBreak),
            NodeValue::HtmlInline(_) => {}
            NodeValue::Strong(_) => out.extend(inlines(child, true, is_italic)),
            NodeValue::Emph(_) => out.extend(inlines(child, is_bold, true)),
            NodeValue::Link(link) if is_web(&link.url) => {
                let text = words(&inlines(child, false, false));
                if !text.is_empty() {
                    out.push(RichTextInline::Hyperlink(RichTextHyperlink { text, uri: link.url }));
                }
            }
            _ => out.extend(inlines(child, is_bold, is_italic)),
        }
    }
    out
}

fn words(inlines: &[RichTextInline]) -> String {
    inlines
        .iter()
        .map(|inline| match inline {
            RichTextInline::Run(run) => run.text.as_str(),
            RichTextInline::Hyperlink(link) => link.text.as_str(),
            RichTextInline::LineBreak => " ",
        })
        .collect()
}

/// A web address that Windows surely takes: one that it does not would be an error in the
/// window. Others, and addresses on GitHub's own site ("/a/b"), are their text only.
fn is_web(address: &str) -> bool {
    let Some(rest) = address.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    host.starts_with(|c: char| c.is_ascii_alphanumeric())
        && host.ends_with(|c: char| c.is_ascii_alphanumeric())
        && !host.contains("..")
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        && !rest.contains(|c: char| c.is_whitespace() || c.is_control())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold(text: &str) -> RichTextInline {
        RichTextInline::Run(RichTextRun { text: text.into(), is_bold: true, is_italic: false })
    }

    fn plain(text: &str) -> RichTextInline {
        RichTextInline::Run(RichTextRun::plain(text))
    }

    #[test]
    fn notes_have_headings_lists_and_links_without_their_marks() {
        let notes = "**Full Changelog**: https://github.com/o/r/compare/v1...v2\r\n\r\n# New\r\n\r\n\
            - **One.** Run `a.exe`, *now*.\r\n  - Inner\r\n\r\n3. Three\r\n4. [Four](https://x.org/4)\r\n";
        let lines = lines(notes);
        let link = |text: &str, uri: &str| {
            RichTextInline::Hyperlink(RichTextHyperlink { text: text.into(), uri: uri.into() })
        };
        let address = "https://github.com/o/r/compare/v1...v2";
        assert_eq!(lines[0].text, [bold("Full Changelog"), plain(": "), link(address, address)]);
        assert_eq!((lines[1].heading, lines[1].text.as_slice()), (1, [bold("New")].as_slice()));
        assert_eq!((lines[2].depth, lines[2].marker.as_deref()), (1, Some("\u{2022}")));
        assert_eq!(lines[2].text[0], bold("One."));
        assert_eq!(words(&lines[2].text), "One. Run a.exe, now.");
        assert_eq!((lines[3].depth, words(&lines[3].text).as_str()), (2, "Inner"));
        assert_eq!(lines[4].marker.as_deref(), Some("3."));
        assert_eq!(lines[5].marker.as_deref(), Some("4."));
        assert_eq!(lines[5].text, [link("Four", "https://x.org/4")]);
        assert_eq!(lines.len(), 6);
    }

    #[test]
    fn a_marker_is_only_before_an_items_first_paragraph() {
        let lines = lines("- a\n\n  b\n- [x] c\n");
        let markers: Vec<_> = lines.iter().map(|line| line.marker.as_deref()).collect();
        assert_eq!(markers, [Some("\u{2022}"), None, Some("\u{2611}")]);
        assert!(lines.iter().all(|line| line.depth == 1));
    }

    #[test]
    fn only_web_addresses_are_links() {
        for address in ["https://github.com", "https://a-b.org/c?d=e#f"] {
            assert!(is_web(address), "{address}");
        }
        for address in [
            "javascript:alert(1)", "file:///c:/x.exe", "http://x.org", "https://", "https:///x",
            "https://a b/", "https://a..b/", "https://x.org@evil/", "/o/r",
        ] {
            assert!(!is_web(address), "{address}");
        }
        assert_eq!(lines("[x](file:///c:/x.exe)")[0].text, [plain("x")]);
    }

    #[test]
    fn what_has_no_text_of_its_own_shows_its_words() {
        let lines = lines("<!-- a -->\n\n![Logo](https://x/y.png)\n\n| a | b |\n| - | - |\n| c | d |\n\n> e\n");
        let all: Vec<String> = lines.iter().map(|line| words(&line.text)).collect();
        assert_eq!(all, ["Logo", "a  |  b", "c  |  d", "e"]);
    }
}
