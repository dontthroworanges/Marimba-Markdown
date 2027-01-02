//! Settings › Document Properties: the open document's own properties (front matter) and its
//! dictionary on the left, and what Windows knows about its file on the right. The Document
//! Properties button on the File tab opens it.

use super::settings_page::{card_border, category_page, section};
use super::*;

/// The room between the two columns.
const COLUMN_SPACING: f64 = 16.0;
/// Narrower windows show the columns one under the other.
const TWO_COLUMNS_WINDOW: f64 = 860.0;
/// More than there is above the first section: with this much over it, the page is at its top.
const TOP_ROOM: f64 = 200.0;
/// The widest the text behind an info icon is.
const INFO_WIDTH: f64 = 360.0;

impl Editor {
    pub(super) fn properties_page(&self, context: &mut ViewContext<Self>) -> View {
        let custom = StackPanel::new().spacing(4.0).children((
            self.property_section(0),
            self.custom_properties(context),
            self.property_section(1),
            self.dictionary_card(context),
            self.property_section(2),
            self.theme_card(context),
            self.property_section(3),
            self.markdown_format_card(context),
        ));
        let file = StackPanel::new()
            .spacing(4.0)
            .children((self.property_section(4), self.file_properties()));
        // Two thirds and one third of the page.
        let (columns, row, column) = if self.window_width >= TWO_COLUMNS_WINDOW {
            ([GridLength::Star(2.0), GridLength::Star(1.0)], 0, 1)
        } else {
            ([GridLength::STAR, GridLength::Pixel(0.0)], 1, 0)
        };
        category_page(
            self.window_width,
            "Document Properties",
            vec![
                Grid::new()
                    .columns(columns)
                    .rows([GridLength::Auto, GridLength::Auto])
                    .column_spacing(if column == 1 { COLUMN_SPACING } else { 0.0 })
                    .children((
                        custom.in_row(0),
                        Border::new().grid_row(row).grid_column(column).content(file),
                    )),
            ],
        )
    }

    /// The heading of a section in `PROPERTY_SECTIONS`, which the categories link to.
    fn property_section(&self, index: usize) -> View {
        Grid::new()
            .element_ref(&self.property_sections[index])
            .children((section(PROPERTY_SECTIONS[index].1),))
    }

    /// Scrolls to the section with this tag in the categories, or to the top of the page for
    /// Document Properties itself.
    pub(in crate::app) fn scroll_to_property_section(&self, tag: &str) {
        let (index, below) = if tag == PROPERTIES_TAG {
            (0, TOP_ROOM)
        } else if let Some(index) = PROPERTY_SECTIONS.iter().position(|&(name, _)| name == tag) {
            (index, 0.0)
        } else {
            return;
        };
        // A screen reader choosing a link reports it, Document Properties, and it again; a scroll
        // that has started can lose the next.
        let latest = Rc::clone(&self.property_link);
        let link = latest.get() + 1;
        latest.set(link);
        _ = self.property_sections[index].request_native_object(move |result| {
            if latest.get() == link
                && let Ok(section) = result
                && let Err(error) = settings_nav::scroll_to(&section, below)
            {
                crate::log::log!("scrolling to a section: {error:?}");
            }
        });
    }

    /// The document's front matter, without its dictionary, and under it the templates that add to
    /// it.
    fn custom_properties(&self, context: &mut ViewContext<Self>) -> View {
        let note = if self.mode == Mode::Source {
            "In the Markdown view, edit properties in the front matter between the --- lines at \
             the top. Switch back to Visual to edit them here."
        } else if self.path.is_none() {
            "No saved document is open yet. Open a document to see its properties here, or add \
             some now and they will be included when you save this one."
        } else {
            "Saved with the document, as YAML front matter at the top of the file."
        };
        if matches!(self.properties, Properties::Raw(_)) && self.mode == Mode::Visual {
            leave_spelling_alone(context, "yaml-box", &self.yaml_box);
        }
        let (body, can_add): (View, bool) = match &self.properties {
            _ if self.mode == Mode::Source => (View::empty(), false),
            Properties::Raw(yaml) => (
                TextBox::new()
                    .element_ref(&self.yaml_box)
                    // As the text box ends its lines.
                    .text(document_theme::shown(yaml).replace('\n', "\r"))
                    .accepts_return(true)
                    .text_wrapping(TextWrapping::Wrap)
                    .min_height(160.0)
                    .on_text_changed(context.callback(Msg::RawProperties))
                    .slot(TextBoxSlot::Header, "YAML"),
                false,
            ),
            Properties::Entries(entries)
                if entries.iter().any(|entry| !document_theme::is_hidden_key(&entry.key)) =>
            {
                let rows = entries
                    .iter()
                    .enumerate()
                    .filter(|(_, entry)| !document_theme::is_hidden_key(&entry.key))
                    .map(|(index, entry)| (index as u64, property_row(context, index, entry)))
                    .collect::<Vec<_>>();
                (StackPanel::new().spacing(6.0).keyed_children(rows), true)
            }
            _ => (caption("No custom properties have been added."), true),
        };
        let add: View = if can_add {
            Button::new()
                .on_click(context.message(Msg::AddProperty))
                .content("Add property")
        } else {
            View::empty()
        };
        card_border().content(
            StackPanel::new()
                .spacing(12.0)
                .children((
                    description(note),
                    body,
                    add,
                    Border::new()
                        .background(DIVIDER)
                        .height(1.0)
                        .margin(Thickness::xy(0.0, 4.0)),
                    self.property_template(context),
                )),
        )
    }

    /// Writes what the document has in two forms one way or the other, in either view: for
    /// SharePoint Knowledge Base pages, or for other apps.
    fn markdown_format_card(&self, context: &mut ViewContext<Self>) -> View {
        // What was last done; before that, the GitHub Markdown found in the document.
        let note = self
            .picture_note
            .as_ref()
            .or(self.github.as_ref().map(|note| &note.text));
        let note: View = match note {
            Some(note) => TextBlock::new()
                .text(note.clone())
                .text_wrapping(TextWrapping::Wrap)
                .into(),
            None => View::empty(),
        };
        card_border().content(
            StackPanel::new().spacing(12.0).children((
                description(
                    "The SharePoint KB format is for Knowledge Base pages. Changes pictures and \
                     videos on a line of their own to :::image, <img> ones too (without their \
                     size), and GitHub's math to SharePoint's. Alerts, such as [!NOTE], and \
                     footnotes have no SharePoint form and stay as they are written.",
                ),
                description(
                    "Standard Markdown is for SharePoint's Markdown viewer and most other apps, \
                     which show pictures but may not play videos. Changes pictures and videos to \
                     ![alt text](address). Math stays as it is.",
                ),
                description(
                    "Addresses and alt text are kept. Titles and other settings that the new \
                     format has no place for are removed. Save the document to keep the change, \
                     or go back to the page and undo it.",
                ),
                // One under the other: side by side they do not fit a narrow window.
                StackPanel::new().spacing(8.0).children((
                    Button::new()
                        .on_click(context.message(Msg::Command(Command::GitHubToSharePoint)))
                        .content("Change to SharePoint KB format"),
                    Button::new()
                        .on_click(context.message(Msg::Command(Command::PicturesToStandard)))
                        .content("Change to Standard Markdown"),
                )),
                note,
            )),
        )
    }

    /// How the dictionary works, and the button that opens it.
    fn dictionary_card(&self, context: &mut ViewContext<Self>) -> View {
        let count = match self.ignored_words.len() {
            0 => "No words yet.".to_string(),
            1 => "1 word.".to_string(),
            count => format!("{count} words."),
        };
        card_border().content(
            StackPanel::new().spacing(12.0).children((
                description(
                    "Words in this document's dictionary are not marked as misspelled. Choosing \
                     Ignore all in the Spelling pane adds a word, and so does Ignore once every \
                     instance of it is ignored.",
                ),
                description(
                    "The dictionary is unique to Marimba Markdown; other apps do \
                     not use it to check spelling. The ignored words are stored in the document \
                     itself, in a custom property named \"MarimbaMarkdownDictionary\", \
                     separated by semicolons. They stay with the document and do not affect others.",
                ),
                caption(&count),
                Button::new()
                    .on_click(context.message(Msg::EditDictionary))
                    .content(
                        StackPanel::new()
                            .orientation(Orientation::Horizontal)
                            .spacing(8.0)
                            .children((
                                fluent_icon(icons::DICTIONARY, 20.0),
                                TextBlock::new()
                                    .text("Edit Dictionary")
                                    .vertical_alignment(VerticalAlignment::Center),
                            )),
                    ),
            )),
        )
    }

    /// The theme the document asks for, chosen from the user's themes.
    fn theme_card(&self, context: &mut ViewContext<Self>) -> View {
        let source = self.mode == Mode::Source;
        let (choices, current) = self.document_theme_choices();
        let missing = current > self.themes.all().len();
        let index = self
            .document_theme_choice
            .filter(|&index| index < choices.len())
            .unwrap_or(current);
        let note: View = if source {
            description(
                "In the Markdown view, set the theme in the front matter, as \
                 MarimbaMarkdownTheme: followed by the theme's name. Switch back to Visual to \
                 choose it here.",
            )
        } else if missing {
            description(
                "You have no theme of this name, so the theme in use stays as it is. Import \
                 the theme in Settings › Theme Manager to use it with this document.",
            )
        } else {
            View::empty()
        };
        card_border().content(
            StackPanel::new().spacing(12.0).children((
                description(
                    "Choose a theme and select Apply to use it now and save the document with \
                     it. When the document is opened, that theme is used for it in the editor, \
                     and in what is exported from it, if you have a theme of that name. Apply \
                     None to leave the theme as it is.",
                ),
                description(
                    "The theme's name is stored in the document itself, in a custom property \
                     named \"MarimbaMarkdownTheme\". The theme's fonts and colors are not; \
                     share the theme from the Theme Manager for others to see it.",
                ),
                StackPanel::new().spacing(4.0).children((
                    TextBlock::new().text("Document theme"),
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .spacing(8.0)
                        .children((
                            ComboBox::new()
                                .items_source(choices)
                                .selected_index(Some(index))
                                .is_enabled(!source)
                                .on_selection_changed(context.callback(Msg::DocumentTheme))
                                .width(260.0),
                            Button::new()
                                .is_enabled(!source && self.can_apply_document_theme())
                                .on_click(context.message(Msg::ApplyDocumentTheme))
                                .content("Apply"),
                        )),
                )),
                note,
            )),
        )
    }

    /// A property template to apply, chosen from the user's templates, and the one last applied.
    fn property_template(&self, context: &mut ViewContext<Self>) -> View {
        let source = self.mode == Mode::Source;
        let names: Vec<String> = self
            .property_templates
            .templates
            .iter()
            .map(|template| template.name.clone())
            .collect();
        let chosen = self.document_template();
        let note: View = if source {
            description(
                "In the Markdown view, MarimbaMarkdownPropTemplate: in the front matter names the \
                 template applied. Switch back to Visual to apply a template here.",
            )
        } else if names.is_empty() {
            description("You have no property templates yet. Make one in Property Templates.")
        } else if self.template_draft_changed()
            && chosen.as_ref().is_some_and(|(template, _)| {
                self.property_templates.active().map(|t| &t.name) == Some(&template.name)
            })
        {
            description(
                "This template has changes in Property Templates that are not saved yet. Apply \
                 uses the template as last saved.",
            )
        } else {
            match &chosen {
                Some((_, Some(problem))) => description(&format!(
                    "This template can't be applied: {problem} Fix it in Property Templates."
                )),
                Some((template, None)) => {
                    let keys = template.keys();
                    description(&if keys.is_empty() {
                        "This template has no properties yet.".to_string()
                    } else {
                        format!("Sets {}.", keys.join(", "))
                    })
                }
                None => View::empty(),
            }
        };
        let can_apply = !source
            && chosen.is_some_and(|(template, problem)| {
                problem.is_none() && !template.keys().is_empty()
            });
        let chooser: View = if names.is_empty() {
            ComboBox::new()
                .items_source(["No templates".to_string()])
                .selected_index(Some(0))
                .is_enabled(false)
                .width(260.0)
                .into()
        } else {
            ComboBox::new()
                .items_source(names)
                .selected_index(self.document_template_index())
                .placeholder_text("Select a template…")
                .is_enabled(!source)
                .on_selection_changed(context.callback(Msg::DocumentTemplate))
                .width(260.0)
                .into()
        };
        // Which template was applied, if any: in the visual editor, where it is up to date.
        let applied: View = if source {
            View::empty()
        } else {
            let text = match self.applied_template() {
                Some((name, true)) => format!("Applied to this document: {name}"),
                Some((name, false)) => {
                    format!("Applied to this document: {name} (no longer in your templates)")
                }
                None => "No template has been applied to this document.".to_string(),
            };
            TextBlock::new().text(text).text_wrapping(TextWrapping::Wrap).into()
        };
        StackPanel::new().spacing(12.0).children((
            StackPanel::new().spacing(4.0).children((
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .children((
                        TextBlock::new()
                            .text("Property template")
                            .vertical_alignment(VerticalAlignment::Center),
                        info_button(
                            "About property templates",
                            &[
                                "Choose a template and select Apply to add its properties to this \
                                 document. Properties the document already has take the \
                                 template's values, unless the template leaves a value empty. The \
                                 document's other properties stay as they are. Save the document \
                                 to keep the changes.",
                                "The name of the template applied is stored in the document \
                                 itself, in a custom property named \
                                 \"MarimbaMarkdownPropTemplate\". It is not shown with the other \
                                 properties, and is not included in exports.",
                            ],
                        ),
                    )),
                description(
                    "Adds the template's properties to this document. Values it sets replace the \
                     document's own.",
                ),
            )),
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    chooser,
                    Button::new()
                        .is_enabled(can_apply)
                        .on_click(context.message(Msg::ApplyDocumentTemplate))
                        .content("Apply"),
                )),
            applied,
            note,
            HyperlinkButton::new()
                .on_click(context.message(Msg::SettingsCategory(Some(TEMPLATES_TAG.into()))))
                // Line the link's text up with the text above.
                .margin(Thickness::new(-11.0, -4.0, 0.0, 0.0))
                .content("Manage templates in Property Templates"),
        ))
    }

    /// What Windows knows about the file.
    fn file_properties(&self) -> View {
        let mut rows: Vec<(&str, String)> = Vec::new();
        if let Some(path) = &self.path {
            rows.push(("Name", file_name(path)));
            if let Some(folder) = path.parent() {
                rows.push(("Location", folder.display().to_string()));
            }
        }
        if let Some(info) = &self.file_info {
            rows.push(("Size", info.size.clone()));
            rows.extend(info.created.clone().map(|time| ("Date created", time)));
            rows.extend(info.modified.clone().map(|time| ("Date modified", time)));
            rows.push(("Read-only", if info.read_only { "Yes" } else { "No" }.into()));
        }
        if self.path.is_some()
            && let Some(words) = self.words
        {
            rows.push(("Words", file_info::grouped(words)));
        }
        let note: View = match (&self.path, &self.file_info) {
            (None, _) => description(
                "No file yet. Once a document is opened or saved, its name, location, size and \
                 dates show here.",
            ),
            (Some(_), None) => description("The file's details could not be read."),
            _ => View::empty(),
        };
        card_border().content(
            StackPanel::new().children((
                note,
                StackPanel::new().spacing(12.0).keyed_children(
                    rows.into_iter()
                        .map(|(label, value)| {
                            (
                                label,
                                StackPanel::new().spacing(2.0).children((
                                    description(label),
                                    TextBlock::new()
                                        .text(value)
                                        .text_wrapping(TextWrapping::Wrap),
                                )),
                            )
                        })
                        .collect::<Vec<_>>(),
                ),
            )),
        )
    }
}

/// A property's name and value, and a button to remove it.
fn property_row(context: &mut ViewContext<Editor>, index: usize, entry: &Property) -> View {
    Grid::new()
        .columns([GridLength::STAR, GridLength::Star(2.0), GridLength::Auto])
        .column_spacing(8.0)
        .children((
            TextBox::new()
                .text(entry.key.clone())
                .placeholder_text("Name")
                .on_text_changed(context.callback(move |text| Msg::PropertyKey(index, text)))
                .grid_column(0),
            TextBox::new()
                .text(entry.value.clone())
                .placeholder_text("Value")
                .on_text_changed(context.callback(move |text| Msg::PropertyValue(index, text)))
                .grid_column(1),
            Button::new()
                .style(ButtonStyle::Subtle)
                .on_click(context.message(Msg::RemoveProperty(index)))
                .content(glyph(icons::DELETE))
                .tooltip("Remove property")
                .in_column(2),
        ))
}

/// An info icon that opens `paragraphs` beside it: a button, so that the keyboard and a screen
/// reader, which knows it as `name`, can open them too.
fn info_button(name: &str, paragraphs: &[&str]) -> View {
    let text = paragraphs
        .iter()
        .enumerate()
        .map(|(index, text)| {
            (index as u64, TextBlock::new().text(*text).text_wrapping(TextWrapping::Wrap))
        })
        .collect::<Vec<_>>();
    Button::new()
        .style(ButtonStyle::Subtle)
        .automation_name(name)
        .content(fluent_icon(icons::INFO, 16.0))
        .flyout_with(
            Flyout::rich(
                StackPanel::new()
                    .spacing(8.0)
                    .max_width(INFO_WIDTH)
                    .keyed_children(text),
            )
            .placement(FlyoutPlacement::BottomEdgeAlignedLeft),
        )
        .into()
}

/// Small, muted text, as a setting's description.
fn description(text: &str) -> View {
    TextBlock::new()
        .text(text)
        .font_size(12.0)
        .foreground(MUTED)
        .text_wrapping(TextWrapping::Wrap)
        .into()
}
