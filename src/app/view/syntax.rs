//! View › Markdown Syntax: a pane on the right of the Markdown view with the Markdown that
//! SharePoint knowledge base pages support, as Microsoft Support lists it under "Use Markdown in
//! the KB page Source editor" (see `KB_HELP_URL`).

use super::*;

/// The pane's width, unless the window is too narrow for it and the page.
const SYNTAX_WIDTH: f64 = 340.0;
/// The narrowest it gets.
const SYNTAX_MIN: f64 = 240.0;

/// One row of Microsoft's table: what to add, the Markdown for it (one example per line), and
/// a note on how to write it, if it needs one.
struct Syntax {
    name: &'static str,
    markdown: &'static str,
    note: Option<&'static str>,
}

const ROWS: [Syntax; 13] = [
    Syntax {
        name: "Heading",
        markdown: "# Heading\n## Heading\n###### Heading",
        note: Some("One to six # signs, for heading levels 1 to 6."),
    },
    Syntax {
        name: "Bold, italic, strikethrough, highlight",
        markdown: "**Important**\n*Emphasis*\n~~Old wording~~\n==Review this==",
        note: None,
    },
    Syntax {
        name: "Bulleted, numbered, or task list",
        markdown: "- First item\n1. First step\n- [ ] To do\n- [x] Completed",
        note: None,
    },
    Syntax {
        name: "Quote",
        markdown: "> Quoted text",
        note: None,
    },
    Syntax {
        name: "Inline code or code block",
        markdown: "`command`\n```\ncode\n```",
        note: Some("For a block, three backticks on their own lines before and after the code."),
    },
    Syntax {
        name: "Link",
        markdown: "[Microsoft Support](https://support.microsoft.com)",
        note: None,
    },
    Syntax {
        name: "Link to another KB page",
        markdown: "[[Page name]]",
        note: None,
    },
    Syntax {
        name: "Image or video",
        markdown: ":::image type=\"content\" source=\"image-url\" alt-text=\"Image description.\":::\n\
                   :::image type=\"content\" source=\"video-url\" alt-text=\"Video description.\":::",
        note: Some(
            "On a line of its own. For SharePoint's Markdown viewer and most other apps, use \
             ![Image description.](image-url) instead.",
        ),
    },
    Syntax {
        name: "Table",
        markdown: "| Item | When |\n|---|---|\n| Laptop | Day one |",
        note: Some(
            "A header row, a separator row, then the data rows, with vertical bars between the \
             cells.",
        ),
    },
    Syntax {
        name: "Horizontal rule",
        markdown: "---",
        note: Some("On a line of its own."),
    },
    Syntax {
        name: "Math",
        markdown: "$x^2$\n$$\nx^2 + y^2 = z^2\n$$",
        note: Some("Inline between single $ signs, or a block between $$ lines."),
    },
    Syntax {
        name: "Mermaid diagram",
        markdown: "```mermaid\nflowchart LR\n  A --> B\n```",
        note: Some("A code block with mermaid after the opening backticks."),
    },
    Syntax {
        name: "Property",
        markdown: "---\ntitle: Page title\n---",
        note: Some(
            "Key: value lines between --- lines. The opening --- must be the first line of the \
             file.",
        ),
    },
];

impl Editor {
    /// Whether the pane is showing: it is turned on, and the page is in the Markdown view.
    pub(super) fn syntax_shown(&self) -> bool {
        self.show_syntax && self.mode == Mode::Source
    }

    /// The pane's width, leaving the page its room beside the Document Editor.
    pub(super) fn syntax_width(&self) -> f64 {
        let navigation = if self.show_navigation {
            self.explorer_width()
        } else {
            0.0
        };
        (self.window_width - navigation - PAGE_MIN_ROOM).clamp(SYNTAX_MIN, SYNTAX_WIDTH)
    }

    /// The pane: a header like the Document Editor's, then Microsoft's table as cards.
    pub(super) fn syntax_pane(&self, context: &mut ViewContext<Self>) -> View {
        let header = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                TextBlock::new()
                    .text("Markdown Syntax")
                    .font_size(18.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(0),
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .on_click(context.message(Msg::Command(Command::ToggleSyntax)))
                    .content(glyph(icons::DISMISS))
                    .tooltip("Close Markdown Syntax")
                    .in_column(1),
            ));
        let intro = caption("What SharePoint knowledge base pages support. Select an example to copy it.");
        let source = Button::new()
            .style(ButtonStyle::TextLink)
            .on_click(context.message(Msg::Command(Command::OpenUrl(KB_HELP_URL))))
            .content("Microsoft Support: Use Markdown in KB pages")
            .tooltip(KB_HELP_URL);
        let list = ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(
                StackPanel::new()
                    .spacing(8.0)
                    // Room for the scroll bar, so it does not cover the cards.
                    .margin(Thickness::new(0.0, 0.0, 12.0, 0.0))
                    .keyed_children(
                        ROWS.iter()
                            .map(|row| (row.name, syntax_card(row)))
                            .chain([("source", source)])
                            .collect::<Vec<_>>(),
                    ),
            );
        Border::new()
            .border_brush(DIVIDER)
            .border_thickness(Thickness::new(1.0, 0.0, 0.0, 0.0))
            .padding(Thickness::new(PANE_PADDING, 12.0, 4.0, 12.0))
            .content(
                Grid::new()
                    .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
                    .row_spacing(10.0)
                    .children((header.in_row(0), intro.in_row(1), list.in_row(2))),
            )
    }
}

/// One row of the table: what to add, its Markdown in a box that can be selected and copied,
/// and its note.
fn syntax_card(row: &Syntax) -> View {
    let markdown = Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(DIVIDER)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(4.0))
        .padding(Thickness::xy(8.0, 6.0))
        .content(
            TextBlock::new()
                .text(row.markdown)
                .is_text_selection_enabled(true)
                .text_wrapping(TextWrapping::Wrap),
        );
    let note = match row.note {
        Some(note) => caption(note),
        None => View::empty(),
    };
    Border::new()
        .border_brush(DIVIDER)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .padding(Thickness::uniform(8.0))
        .content(StackPanel::new().spacing(6.0).children((
            TextBlock::new()
                .text(row.name)
                .font_weight(FontWeight::SEMI_BOLD)
                .text_wrapping(TextWrapping::Wrap),
            markdown,
            note,
        )))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_has_an_example() {
        let names: Vec<_> = ROWS.iter().map(|row| row.name).collect();
        assert!(ROWS.iter().all(|row| !row.markdown.trim().is_empty()));
        assert!(names.contains(&"Link to another KB page") && names.contains(&"Property"));
    }
}
