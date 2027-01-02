//! Settings: shown over the whole window below the title bar (the gear at the right of the
//! tabs opens it; the title bar's back button closes it), like Notepad's settings. Categories
//! run down the left, as in Windows 11 Settings; each setting sits on its own card with its
//! name, a description and its control.

use super::*;
use crate::app::export::PandocState;
use crate::pandoc::Missing;
use crate::themes::{self, Theme};

/// The width of the categories pane.
const PANE_LENGTH: f64 = 280.0;
/// The room for the line below the document's category, besides the gap between items.
const DIVIDER_ROOM: f64 = 9.0;
/// WinUI's categories pane: where the icons start, an item's height, the gap between two items,
/// and where the first one ends.
const ICON_INSET: f64 = 18.0;
const ITEM_HEIGHT: f64 = 36.0;
const ITEM_GAP: f64 = 4.0;
const FIRST_ITEM_END: f64 = 42.0;
/// The title bar above Settings.
const TITLE_BAR_HEIGHT: f64 = 48.0;
/// How far in from its usual place a link to a section starts, to line up with the names.
const LINK_INDENT: f64 = 32.0;
/// The room either side of a category's page.
const PAGE_MARGIN: f64 = 40.0;
/// The widest a category's page grows; past this it is centered in the space beside the
/// categories, as in Windows 11 Settings.
const PAGE_MAX_WIDTH: f64 = 1000.0;
/// In a very narrow window, the page is cut off rather than squeezed further.
const PAGE_MIN_WIDTH: f64 = 200.0;

impl Editor {
    pub(in crate::app) fn settings_page(
        &self,
        category: SettingsCategory,
        context: &mut ViewContext<Self>,
    ) -> View {
        let items = SETTINGS_CATEGORIES.iter().flat_map(|&(tag, name, item)| {
            let icon = match item {
                SettingsCategory::Options => icons::OPTIONS,
                SettingsCategory::Properties => icons::PROPERTIES,
                SettingsCategory::Appearance => icons::APPEARANCE,
                SettingsCategory::Themes => icons::THEMES,
                SettingsCategory::Templates => icons::TEMPLATES,
                SettingsCategory::About => icons::INFO,
            };
            // Room for the line between the document's category and the app's.
            let above = if item == SettingsCategory::Options {
                DIVIDER_ROOM
            } else {
                0.0
            };
            let category_item = (
                tag,
                NavigationViewItem::new()
                    .margin(Thickness::new(0.0, above, 0.0, 0.0))
                    .tag(tag)
                    .is_selected(item == category)
                    .automation_name(name)
                    .slots([
                        SlotView::new(NavigationViewItemSlot::Icon, fluent_icon(icon, 20.0)),
                        SlotView::new(NavigationViewItemSlot::Content, TextBlock::new().text(name)),
                    ]),
            );
            // Under the document's category while it shows: links to its sections.
            let links: &[_] = if item == category && item == SettingsCategory::Properties {
                &PROPERTY_SECTIONS
            } else {
                &[]
            };
            std::iter::once(category_item).chain(links.iter().map(|&(tag, name)| {
                (
                    tag,
                    NavigationViewItem::new()
                        .tag(tag)
                        .is_selected(false)
                        // Document Properties stays the one selected (see `settings_nav`).
                        .selects_on_invoked(false)
                        .automation_name(name)
                        .slots([SlotView::new(
                            NavigationViewItemSlot::Content,
                            TextBlock::new()
                                .text(name)
                                .margin(Thickness::new(LINK_INDENT, 0.0, 0.0, 0.0)),
                        )]),
                )
            }))
        });
        let page = match category {
            SettingsCategory::Options => self.options_page(context),
            SettingsCategory::Properties => self.properties_page(context),
            SettingsCategory::Appearance => self.appearance_page(context),
            SettingsCategory::Themes => self.themes_page(context),
            SettingsCategory::Templates => self.templates_page(context),
            SettingsCategory::About => self.about_page(context),
        };
        let categories = NavigationView::new()
            .pane_display_mode(NavigationViewPaneDisplayMode::Left)
            .is_pane_open(true)
            .is_pane_toggle_button_visible(false)
            // The title bar has the back button.
            .is_back_button_visible(NavigationViewBackButtonVisible::Collapsed)
            .is_settings_visible(false)
            .open_pane_length(PANE_LENGTH)
            .on_selected_tag_changed(context.callback(Msg::SettingsCategory))
            .slots([
                SlotView::collection(NavigationViewSlot::MenuItems, items),
                SlotView::new(NavigationViewSlot::Content, page),
            ]);
        // The links. Settings already watched are left alone.
        let (grid, hook) = (self.settings_grid.clone(), Rc::clone(&self.settings_hook));
        let sender = context.sender();
        context.use_effect("settings-links", std::time::Instant::now(), move || {
            _ = grid.request_native_object(move |result| {
                let Ok(object) = result else { return };
                let mut hook = hook.borrow_mut();
                if hook.as_ref().is_some_and(|hook| hook.is_for(&object)) {
                    return;
                }
                match settings_nav::Hook::new(object, sender.clone()) {
                    Ok(watched) => *hook = Some(watched),
                    Err(error) => {
                        crate::log::log!("the links to sections are unavailable: {error:?}");
                    }
                }
            });
            None
        });
        // Reactor has no NavigationViewItemSeparator, so the line is drawn over the pane, in
        // the middle of the room left for it: from where the icons start, and as far from the
        // pane's other side. It cannot scroll with the categories, so a window too short for
        // them all goes without.
        let links = if category == SettingsCategory::Properties {
            PROPERTY_SECTIONS.len()
        } else {
            0
        };
        let item = ITEM_HEIGHT + ITEM_GAP;
        let above = FIRST_ITEM_END + links as f64 * item;
        let below = DIVIDER_ROOM + (SETTINGS_CATEGORIES.len() - 1) as f64 * item + ITEM_GAP;
        let divider: View = if self.window_height >= TITLE_BAR_HEIGHT + above + below {
            Border::new()
                .background(DIVIDER)
                .width(PANE_LENGTH - 2.0 * ICON_INSET)
                .height(1.0)
                .margin(Thickness::new(
                    ICON_INSET,
                    above + (ITEM_GAP + DIVIDER_ROOM) / 2.0,
                    0.0,
                    0.0,
                ))
                .horizontal_alignment(HorizontalAlignment::Left)
                .vertical_alignment(VerticalAlignment::Top)
                .into()
        } else {
            View::empty()
        };
        // WinUI rounds the corner of the page where it meets the title bar and the categories.
        let grid = self.settings_grid.clone();
        context.use_effect("settings-corner", (), move || {
            _ = grid.request_native_object(|result| {
                if let Ok(settings) = result
                    && let Err(error) = settings_nav::square_corner(&settings)
                {
                    crate::log::log!("the page's corner stays round: {error:?}");
                }
            });
            None
        });
        Grid::new()
            .element_ref(&self.settings_grid)
            .children((categories, divider))
    }

    fn options_page(&self, context: &mut ViewContext<Self>) -> View {
        let space = CURSOR_SPACES
            .iter()
            .position(|&(_, space)| space == self.options.cursor_space);
        category_page(
            self.window_width,
            "Options",
            vec![
                section("Files"),
                card(
                    "Default app for Markdown files",
                    if self.is_default_app {
                        "Markdown files (.md and .markdown) open in Marimba Markdown. \
                         You can change this in Windows Settings."
                    } else {
                        "Opens Markdown files (.md and .markdown) in Marimba Markdown \
                         from File Explorer. Windows asks you to confirm: on the page that opens, \
                         choose this app for each file type."
                    },
                    Button::new()
                        .on_click(context.message(Msg::ChooseDefaultApp))
                        .content(TextBlock::new().text(if self.is_default_app {
                            "Change default…"
                        } else {
                            "Set as default…"
                        })),
                ),
                section("Document Editor Pane"),
                card(
                    "Always show the Document Editor",
                    "Opens the Document Editor pane (Navigation, Find, Replace and Spelling) \
                     every time the app starts. You can still close it while you work.",
                    toggle(self.options.document_editor, context.callback(Msg::DocumentEditor)),
                ),
                card(
                    "Show heading styles in Navigation",
                    "Adds each heading's style after its name, such as (H2), so new content \
                     can be styled to match what is already there.",
                    toggle(self.options.heading_styles, context.callback(Msg::HeadingStyles)),
                ),
                section("Typing"),
                card(
                    "Space below the cursor",
                    "Keeps blank page below the line you are typing on, so you are not always \
                     writing at the bottom of the window.",
                    ComboBox::new()
                        .items_source(CURSOR_SPACES.iter().map(|&(name, _)| name))
                        .selected_index(space)
                        .on_selection_changed(context.callback(Msg::CursorSpace))
                        .width(220.0)
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .into(),
                ),
                section("Themes"),
                self.default_theme_card(context),
                card(
                    "Ask before applying a document theme",
                    "Applying a theme in Document Properties saves the document. Shows a \
                     message saying so first.",
                    toggle(
                        self.options.ask_document_theme,
                        context.callback(Msg::AskDocumentTheme),
                    ),
                ),
                section("Pictures"),
                card(
                    "Picture format",
                    "How pictures and videos you insert or import are written. The SharePoint KB \
                     format (:::image) is for Knowledge Base pages. Standard Markdown, \
                     ![alt text](address), is for SharePoint's Markdown viewer and most other \
                     apps. Pictures already in a document stay as they are.",
                    ComboBox::new()
                        .items_source(PICTURE_FORMATS.map(|(name, _)| name))
                        .selected_index(
                            PICTURE_FORMATS
                                .iter()
                                .position(|&(_, format)| format == self.options.picture_format),
                        )
                        .on_selection_changed(context.callback(Msg::DefaultPictureFormat))
                        .automation_name("Picture format")
                        .width(220.0)
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .into(),
                ),
                section("Export"),
                self.pandoc_card(context),
                self.get_pandoc_card(context),
            ],
        )
    }
}

impl Editor {
    /// The Pandoc that export uses, or why there is none.
    fn pandoc_card(&self, context: &mut ViewContext<Self>) -> View {
        let description = match &self.pandoc {
            PandocState::Unknown | PandocState::Checking => "Looking for it…".to_string(),
            PandocState::Found(pandoc) => {
                format!("Version {} at {}", pandoc.version, pandoc.path.display())
            }
            PandocState::Missing(Missing::NotInstalled) => {
                "Not found. The app exports with Pandoc, a free program that you install."
                    .to_string()
            }
            PandocState::Missing(Missing::Unusable(reason)) => reason.clone(),
        };
        let button = |label: &str, click: Callback<()>| {
            Button::new()
                .on_click(click)
                .content(TextBlock::new().text(label))
        };
        let again = button("Check again", context.message(Msg::CheckPandoc));
        let choose = button("Choose location…", context.message(Msg::ChoosePandoc));
        let forget = if self.pandoc_path.is_some() {
            button("Find it for me", context.message(Msg::ForgetPandoc))
        } else {
            View::empty()
        };
        let buttons = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((again, choose, forget));
        card("Pandoc", &description, buttons)
    }

    /// How to get Pandoc, while there is none.
    fn get_pandoc_card(&self, context: &mut ViewContext<Self>) -> View {
        if !matches!(self.pandoc, PandocState::Missing(_)) {
            return View::empty();
        }
        let copy = Button::new()
            .on_click(context.message(Msg::CopyPandocCommand))
            .content(TextBlock::new().text(if self.pandoc_copied {
                "Copied"
            } else {
                "Copy install command"
            }));
        let get = Button::new()
            .on_click(context.message(Msg::GetPandoc))
            .content(TextBlock::new().text("Get Pandoc"));
        let buttons = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((get, copy));
        card(
            "Install Pandoc",
            "Its installer and its ZIP file can be used for just your account. Or paste the \
             command into Windows Terminal. Then choose Check again.",
            buttons,
        )
    }
}

impl Editor {
    /// Settings › App Appearance: light or dark, and the accent color, for the app's own window.
    fn appearance_page(&self, context: &mut ViewContext<Self>) -> View {
        let theme_index = theme::THEMES
            .iter()
            .position(|&(_, choice)| choice == self.theme);
        let mut rows = vec![
            section("Theme"),
            card(
                "App theme",
                "Choose light or dark, or follow your Windows setting. Also on the View tab.",
                ComboBox::new()
                    .items_source(theme::THEMES.iter().map(|&(name, _)| name))
                    .selected_index(theme_index)
                    .on_selection_changed(context.callback(Msg::ThemeChosen))
                    .automation_name("App theme")
                    .width(THEME_CONTROL_WIDTH)
                    .into(),
            ),
            card(
                "Accent color",
                "Use your Windows accent color, or choose one of the Windows colors for this \
                 app. Your documents do not change.",
                ComboBox::new()
                    .items_source(theme::ACCENT_CHOICES)
                    .selected_index(Some(usize::from(self.accent_choice.is_some())))
                    .on_selection_changed(context.callback(Msg::AccentChoice))
                    .automation_name("Accent color")
                    .width(THEME_CONTROL_WIDTH)
                    .into(),
            ),
        ];
        if let Some(chosen) = self.accent_choice {
            rows.push(accent_colors(chosen, context));
        }
        category_page(self.window_width, "App Appearance", rows)
    }
}

/// The Windows colors to choose an accent from, eight to a row, with a ring on the one in use.
fn accent_colors(chosen: Color, context: &mut ViewContext<Editor>) -> View {
    let mut rows: Vec<(u64, View)> = Vec::new();
    for (index, colors) in theme::ACCENTS.chunks(8).enumerate() {
        let mut swatches: Vec<(u64, View)> = Vec::new();
        for (index, &(name, color)) in colors.iter().enumerate() {
            let selected = color == chosen;
            let swatch = Button::new()
                .width(40.0)
                .height(40.0)
                .automation_name(if selected {
                    format!("{name}, selected")
                } else {
                    name.to_string()
                })
                .on_click(context.message(Msg::AccentColor(color)))
                .content(
                    Border::new()
                        .background(color)
                        .corner_radius(CornerRadius::uniform(4.0))
                        .border_thickness(Thickness::uniform(if selected { 3.0 } else { 0.0 }))
                        .border_brush(ThemeBrush::PrimaryText)
                        .width(32.0)
                        .height(32.0)
                        // Over the button's own padding, which Reactor cannot take off.
                        .margin(Thickness::xy(-8.0, -4.0)),
                )
                .tooltip(name);
            swatches.push((index as u64, swatch.into()));
        }
        let row = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .keyed_children(swatches);
        rows.push((index as u64, row));
    }
    card_border()
        .content(StackPanel::new().spacing(8.0).children((
            TextBlock::new().text("Windows colors"),
            StackPanel::new().spacing(4.0).keyed_children(rows),
        )))
        .into()
}

/// The width of the Theme Manager's controls.
const THEME_CONTROL_WIDTH: f64 = 260.0;

impl Editor {
    /// Settings › Options › Default theme, with a link to the Theme Manager, where themes are
    /// made and changed.
    fn default_theme_card(&self, context: &mut ViewContext<Self>) -> View {
        let (choices, index) = self.default_theme_choices();
        let chooser = ComboBox::new()
            .items_source(choices)
            .selected_index(Some(index))
            .on_selection_changed(context.callback(Msg::DefaultTextTheme))
            .width(THEME_CONTROL_WIDTH)
            .into();
        let link = HyperlinkButton::new()
            .on_click(context.message(Msg::Command(Command::ThemeManager)))
            .content("Edit themes in Theme Manager")
            .into();
        StackPanel::new()
            .spacing(4.0)
            .children((
                card(
                    "Default theme",
                    "The theme used when the app opens without a document. A document that \
                     names its own theme in Document Properties uses that one instead. This is \
                     not saved in any document.",
                    chooser,
                ),
                card(
                    "Theme Manager",
                    "Make, change, import and export the themes to choose from.",
                    link,
                ),
            ))
            .into()
    }

    /// Settings › Theme Manager: the theme in use, the themes to choose from and what can be
    /// done with them, then a section for each style the theme has.
    fn themes_page(&self, context: &mut ViewContext<Self>) -> View {
        let all = self.themes.all();
        let active = self.themes.active();
        let built_in = active.is_built_in();
        let names = all.iter().map(Theme::display_name);
        let chooser = ComboBox::new()
            .items_source(names)
            .selected_index(Some(self.themes.active_index()))
            .on_selection_changed(context.callback(Msg::TextTheme))
            .width(THEME_CONTROL_WIDTH)
            .into();
        let button = |label: &str, message: Msg, enabled: bool| {
            Button::new()
                .is_enabled(enabled)
                .on_click(context.message(message))
                .content(TextBlock::new().text(label))
        };
        let buttons = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                button("New theme", Msg::NewTextTheme, true),
                button("Import…", Msg::ImportTextTheme, true),
                button("Export…", Msg::ExportTextTheme, true),
                button("Delete", Msg::DeleteTextTheme, !built_in),
            ));
        let mut rows = vec![
            // Where themes apply, right under the title, as it is easy to miss below.
            InfoBar::new()
                .severity(InfoBarSeverity::Informational)
                .message(
                    "Themes are only applied to Visual Editor (with light page background) and \
                     Word, PDF, and HTML exports",
                )
                .is_open(true)
                .is_closable(false)
                .margin(Thickness::new(0.0, 0.0, 0.0, 8.0))
                .into(),
            TextBlock::new()
                .text(
                    "Match your organization's branding: choose the font, color, weight and \
                     size of headings and paragraphs. The theme in use styles the \
                     visual editor and every export (Word, PDF and web page). The Markdown \
                     that is saved does not change, and SharePoint shows the article in its \
                     site's own theme.",
                )
                .foreground(MUTED)
                .text_wrapping(TextWrapping::Wrap)
                .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
                .into(),
            section("Theme"),
            card(
                "Theme in use",
                if built_in {
                    "SharePoint (Default) is the look of a SharePoint modern page, and can't be \
                     changed. Choose New theme to make a copy you can change."
                } else {
                    "Changes are saved as you make them, and show on the page straight away."
                },
                chooser,
            ),
        ];
        if !built_in {
            let description = self
                .theme_name_problem()
                .unwrap_or("The name the theme is listed and exported under.");
            rows.push(card(
                "Name",
                description,
                TextBox::new()
                    .text(self.theme_name.clone())
                    .placeholder_text("Theme name")
                    .on_text_changed(context.callback(Msg::TextThemeName))
                    .width(THEME_CONTROL_WIDTH)
                    .into(),
            ));
        }
        rows.push(card(
            "Themes",
            "Share a theme with your team as a JSON file, or use one they share. New theme \
             starts from a copy of the theme in use.",
            buttons,
        ));
        rows.push(section("Styles"));
        // Keyed by theme, so that choosing another theme gives each style new controls rather
        // than handing it those of the last, with what they were about to report.
        let theme_key = active
            .name
            .bytes()
            .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            });
        let styles = themes::PARTS.iter().enumerate().map(|(index, _)| {
            (
                theme_key.wrapping_add(index as u64),
                self.theme_style(&active, index, context),
            )
        });
        rows.push(StackPanel::new().spacing(4.0).keyed_children(styles.collect::<Vec<_>>()));
        category_page(self.window_width, "Theme Manager", rows)
    }

    /// One style of the theme: its name and look as a header, and its controls under it.
    fn theme_style(&self, theme: &Theme, index: usize, context: &mut ViewContext<Self>) -> View {
        let (_, label, _) = themes::PARTS[index];
        let style = &theme.styles[index];
        let editable = !theme.is_built_in();
        let swatch = Border::new()
            .background(Color::rgb(style.color[0], style.color[1], style.color[2]))
            // Seen around a dark color in the dark theme, and a light one in the light.
            .border_brush(MUTED)
            .border_thickness(Thickness::uniform(1.0))
            .corner_radius(CornerRadius::uniform(4.0))
            .width(20.0)
            .height(20.0)
            .vertical_alignment(VerticalAlignment::Center);
        let summary = format!(
            "{}, {} px, {}, {}",
            style.font,
            style.size,
            style.weight_name(),
            style.color_text()
        );
        let header = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(12.0)
            .margin(Thickness::xy(0.0, 10.0))
            .children((
                swatch,
                StackPanel::new()
                    .spacing(2.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        TextBlock::new()
                            .text(label)
                            .font_weight(FontWeight::new(style.weight)),
                        TextBlock::new()
                            .text(summary)
                            .font_size(12.0)
                            .foreground(MUTED),
                    )),
            ));
        let content: View = if self.theme_style_open == Some(index) {
            self.theme_style_controls(style, index, editable, context)
        } else {
            // Built when open only: the font list and color picker are large.
            View::empty()
        };
        Expander::new()
            .is_expanded(self.theme_style_open == Some(index))
            .on_is_expanded_changed(context.callback(move |open| Msg::ThemeStyleOpen(index, open)))
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .slots([
                SlotView::new(ExpanderSlot::Header, header),
                SlotView::new(ExpanderSlot::Content, content),
            ])
    }

    fn theme_style_controls(
        &self,
        style: &themes::TextStyle,
        index: usize,
        editable: bool,
        context: &mut ViewContext<Self>,
    ) -> View {
        let (fonts, font) = self.font_choices(&style.font);
        let weight = themes::WEIGHTS.iter().position(|&(w, _)| w == style.weight);
        let row = |label: &str, control: View| -> View {
            Grid::new()
                .columns([GridLength::Pixel(120.0), GridLength::STAR])
                .column_spacing(16.0)
                .children((
                    TextBlock::new()
                        .text(label)
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_column(0),
                    Border::new()
                        .horizontal_alignment(HorizontalAlignment::Left)
                        .grid_column(1)
                        .content(control),
                ))
        };
        let font = ComboBox::new()
            .items_source(fonts)
            .selected_index(font)
            .is_enabled(editable)
            .on_selection_changed(context.callback(move |font| Msg::ThemeFont(index, font)))
            .width(THEME_CONTROL_WIDTH)
            .into();
        let weight = ComboBox::new()
            .items_source(themes::WEIGHTS.iter().map(|(w, name)| format!("{name} ({w})")))
            .selected_index(weight)
            .is_enabled(editable)
            .on_selection_changed(context.callback(move |weight| Msg::ThemeWeight(index, weight)))
            .width(THEME_CONTROL_WIDTH)
            .into();
        let size = NumberBox::new()
            .minimum(f64::from(themes::MIN_SIZE))
            .maximum(f64::from(themes::MAX_SIZE))
            .value(f64::from(style.size))
            .is_enabled(editable)
            .on_value_changed(context.callback(move |size| Msg::ThemeSize(index, size)))
            .width(THEME_CONTROL_WIDTH)
            .into();
        let color = ColorPicker::new()
            .color(Color::rgb(style.color[0], style.color[1], style.color[2]))
            .is_alpha_enabled(false)
            .is_hex_input_visible(true)
            .is_color_slider_visible(true)
            .is_color_channel_text_input_visible(false)
            .is_enabled(editable)
            .on_color_changed(context.callback(move |color| Msg::ThemeColor(index, color)))
            .into();
        let reset = Button::new()
            .is_enabled(editable)
            .on_click(context.message(Msg::ResetThemeStyle(index)))
            .content(TextBlock::new().text("Reset to SharePoint"));
        // The Expander centers what is in it, at the width it asks for: as wide as the card
        // inside its padding (16px each side) and border, so the controls start at the left.
        const EXPANDER_INSET: f64 = 2.0 * 16.0 + 2.0;
        StackPanel::new()
            .spacing(12.0)
            .width((page_width(self.window_width) - EXPANDER_INSET).max(0.0))
            .children((
                row("Font", font),
                row("Weight", weight),
                row("Size (px)", size),
                row("Color", color),
                row("", reset),
            ))
    }
}

impl Editor {
    /// Settings › Property Templates: the template shown, the templates to choose from and what
    /// can be done with them, then the template's properties, as YAML.
    fn templates_page(&self, context: &mut ViewContext<Self>) -> View {
        let library = &self.property_templates;
        let active = library.active();
        let has_one = active.is_some();
        let button = |label: &str, message: Msg, enabled: bool| {
            Button::new()
                .is_enabled(enabled)
                .on_click(context.message(message))
                .content(TextBlock::new().text(label))
        };
        let buttons = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                button("New template", Msg::NewPropertyTemplate, true),
                button(
                    "New from document",
                    Msg::NewPropertyTemplateFromDocument,
                    self.can_make_template_from_document(),
                ),
                button("Import…", Msg::ImportPropertyTemplate, true),
                button("Export…", Msg::ExportPropertyTemplate, has_one),
                button("Delete", Msg::DeletePropertyTemplate, has_one),
            ));
        let mut rows = vec![
            TextBlock::new()
                .text(
                    "Keep the document properties that many documents share as a template, \
                     then apply it from Document Properties › Custom properties. Applying a \
                     template adds its properties to the document and gives those the document \
                     already has the template's values. A property left empty in the template \
                     is only added, so it never clears a value. The document's other properties \
                     stay as they are. Changes to a template are kept once you select Save.",
                )
                .foreground(MUTED)
                .text_wrapping(TextWrapping::Wrap)
                .margin(Thickness::new(0.0, 0.0, 0.0, 4.0))
                .into(),
            section("Template"),
        ];
        if has_one {
            // Rebuilt when a choice in it is undone (see `template_chooser_key`), as it would
            // otherwise keep showing the choice.
            let chooser = StackPanel::new()
                .keyed_children(vec![(
                    self.template_chooser_key,
                    ComboBox::new()
                        .items_source(library.templates.iter().map(|t| t.name.clone()))
                        .selected_index(library.active_index())
                        .on_selection_changed(context.callback(Msg::PropertyTemplate))
                        .width(THEME_CONTROL_WIDTH),
                )])
                .into();
            rows.push(card(
                "Template",
                "Changes to the name and properties are kept once you select Save.",
                chooser,
            ));
            let description = self
                .template_name_problem()
                .unwrap_or("The name the template is listed and exported under.");
            rows.push(card(
                "Name",
                description,
                TextBox::new()
                    .text(self.property_template_name.clone())
                    .placeholder_text("Template name")
                    .on_text_changed(context.callback(Msg::PropertyTemplateName))
                    .width(THEME_CONTROL_WIDTH)
                    .into(),
            ));
        }
        rows.push(card(
            "Templates",
            if has_one {
                "Share a template with your team as a JSON file, or use one they share. New \
                 from document starts from the properties of the open document."
            } else {
                "You have no property templates yet. Make one, start from the properties of \
                 the open document, or import one your team shares."
            },
            buttons,
        ));
        if let Some(template) = active {
            rows.push(section("Properties"));
            let note: View = match crate::property_templates::yaml_problem(
                &self.property_template_yaml,
            ) {
                Some(problem) => InfoBar::new()
                    .severity(InfoBarSeverity::Warning)
                    .message(problem)
                    .is_open(true)
                    .is_closable(false)
                    .into(),
                None => View::empty(),
            };
            leave_spelling_alone(context, "template-box", &self.template_box);
            // Keyed by template, so that choosing another one gives a new box rather than
            // handing it the text the last was about to report.
            let key = template
                .name
                .bytes()
                .fold(0xcbf2_9ce4_8422_2325u64, |hash, byte| {
                    (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
                });
            let text_box = TextBox::new()
                .element_ref(&self.template_box)
                // As the text box ends its lines.
                .text(self.property_template_yaml.replace('\n', "\r"))
                .placeholder_text("audience: Staff\ndepartment: IT\ntags:\n  - Knowledge base")
                .accepts_return(true)
                .text_wrapping(TextWrapping::Wrap)
                .min_height(200.0)
                .on_text_changed(context.callback(Msg::PropertyTemplateYaml))
                .slot(TextBoxSlot::Header, "YAML");
            rows.push(
                card_border()
                    .content(
                        StackPanel::new().spacing(12.0).children((
                            TextBlock::new()
                                .text(
                                    "One property on each line, as name: value, as in a \
                                     document's front matter. Indent lists and longer values \
                                     under their property. Leave a value empty to add the \
                                     property without changing a value the document has.",
                                )
                                .font_size(12.0)
                                .foreground(MUTED)
                                .text_wrapping(TextWrapping::Wrap),
                            StackPanel::new().keyed_children(vec![(key, text_box)]),
                            note,
                            self.template_save_bar(context),
                        )),
                    )
                    .into(),
            );
        }
        category_page(self.window_width, "Property Templates", rows)
    }

    /// Save and Discard changes, on while the name or properties typed are not saved, and
    /// whether they are.
    fn template_save_bar(&self, context: &mut ViewContext<Self>) -> View {
        let changed = self.template_draft_changed();
        let state = if !changed {
            "All changes saved."
        } else if self.template_name_problem().is_some() {
            "Unsaved changes. Fix the name to save them."
        } else {
            "Unsaved changes."
        };
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(8.0)
            .children((
                Button::new()
                    .style(ButtonStyle::Accent)
                    .is_enabled(self.can_save_property_template())
                    .on_click(context.message(Msg::SavePropertyTemplate))
                    .content(TextBlock::new().text("Save")),
                Button::new()
                    .is_enabled(changed)
                    .on_click(context.message(Msg::DiscardPropertyTemplateChanges))
                    .content(TextBlock::new().text("Discard changes")),
                TextBlock::new()
                    .text(state)
                    .font_size(12.0)
                    .foreground(MUTED)
                    .margin(Thickness::new(4.0, 0.0, 0.0, 0.0))
                    .vertical_alignment(VerticalAlignment::Center),
            ))
            .into()
    }
}

impl Editor {
    /// Settings › About: what was the About box (Help › About opens it), and updates.
    fn about_page(&self, context: &mut ViewContext<Self>) -> View {
        category_page(
            self.window_width,
            "About",
            vec![
                app_card(),
                TextBlock::new()
                    .text(
                        "A native Windows editor for SharePoint Knowledge Base articles. It works \
                         like Word, has a Markdown source view, and saves the Markdown files a \
                         knowledge base imports.",
                    )
                    .text_wrapping(TextWrapping::Wrap)
                    .margin(Thickness::new(0.0, 16.0, 0.0, 4.0))
                    .into(),
                HyperlinkButton::new()
                    // A fixed, valid address, so this cannot fail.
                    .navigate_uri(PROJECT_URL)
                    .unwrap_or_default()
                    // Line the link's text up with the text above.
                    .margin(Thickness::new(-11.0, 0.0, 0.0, 0.0))
                    .content("View the project on GitHub")
                    .into(),
                section("Updates"),
                self.update_card(context),
                card(
                    "Check for updates automatically",
                    "When the app starts, checks GitHub for a newer version and downloads it in \
                     the background. You are asked before it is installed.",
                    toggle(
                        self.options.check_updates,
                        context.callback(Msg::CheckUpdatesAtStart),
                    ),
                ),
                section("Feedback"),
                card(
                    "Report an Issue",
                    "Report a problem or suggest an improvement on the project's GitHub page. \
                     You need a GitHub account.",
                    Button::new()
                        .on_click(context.message(Msg::Command(Command::ReportIssue)))
                        .content(TextBlock::new().text("Report an Issue"))
                        .into(),
                ),
            ],
        )
    }

    /// Check for updates: how the check is going, whether it started here or at startup, and
    /// the button that checks, or installs what was downloaded.
    fn update_card(&self, context: &mut ViewContext<Self>) -> View {
        use super::updates::UpdateState;
        let scheduled = crate::update::scheduled();
        let description = match &self.update {
            UpdateState::Ready(update) if scheduled == Some(update.version) => format!(
                "Version {} is downloaded, and will be installed when you close the app. You \
                 have {APP_VERSION}.",
                update.version
            ),
            UpdateState::Idle if let Some(version) = scheduled => format!(
                "Version {version} will be installed when you close the app. You have \
                 {APP_VERSION}."
            ),
            UpdateState::Idle => format!("You have version {APP_VERSION}."),
            UpdateState::Checking => "Checking GitHub for a newer version…".to_string(),
            UpdateState::Downloading(percent) => {
                format!("Downloading the new version… {percent}%")
            }
            UpdateState::UpToDate => format!("You're up to date (version {APP_VERSION})."),
            UpdateState::Ready(update) => format!(
                "Version {} is downloaded and ready to install. You have {APP_VERSION}.",
                update.version
            ),
            UpdateState::Failed(error) => error.clone(),
        };
        let working = matches!(
            self.update,
            UpdateState::Checking | UpdateState::Downloading(_)
        );
        let label = if matches!(self.update, UpdateState::Ready(_)) {
            "Install update\u{2026}"
        } else {
            "Check for updates"
        };
        let ring = if working {
            ProgressRing::new()
                .is_active(true)
                .width(20.0)
                .height(20.0)
                .vertical_alignment(VerticalAlignment::Center)
                .into()
        } else {
            View::empty()
        };
        card(
            "Check for updates",
            &description,
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .children((
                    ring,
                    Button::new()
                        .is_enabled(!working)
                        .on_click(context.message(Msg::CheckForUpdates))
                        .content(TextBlock::new().text(label)),
                ))
                .into(),
        )
    }
}

/// The app's icon, name and version, on a card like a setting's.
fn app_card() -> View {
    card_border()
        .min_height(68.0)
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(16.0)
                .children((
                    Image::new()
                        .source_data(EncodedImage::from_static(APP_ICON_LARGE))
                        .width(48.0)
                        .height(48.0)
                        .vertical_alignment(VerticalAlignment::Center),
                    StackPanel::new()
                        .spacing(2.0)
                        .vertical_alignment(VerticalAlignment::Center)
                        .children((
                            TextBlock::new().text(APP_NAME),
                            TextBlock::new()
                                .text(format!("Version {APP_VERSION}"))
                                .font_size(12.0)
                                .foreground(MUTED),
                        )),
                )),
        )
        .into()
}

/// A category: its name as a large header, then its sections and cards, all left-aligned in
/// one column. As in Windows 11 Settings, the column fills the space beside the categories up
/// to a limit, then stays centered in it. Its width is worked out here: WinUI puts a stretched
/// element that has a maximum width off center, by an amount that depends on what is in it, so
/// each category would be in a different place.
pub(super) fn category_page(window_width: f64, title: &str, children: Vec<View>) -> View {
    let width = page_width(window_width);
    let header = TextBlock::new()
        .text(title)
        .font_size(28.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .margin(Thickness::new(0.0, 0.0, 0.0, 12.0));
    let rows = std::iter::once(header.into())
        .chain(children)
        .enumerate()
        .map(|(index, view)| (index as u64, view))
        .collect::<Vec<_>>();
    ScrollViewer::new()
        .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
        .content(
            // Padding, not a margin on the rows: WinUI can go on cutting off as much as the margin
            // at the top once the page is scrolled.
            Border::new()
                .padding(Thickness::new(page_left(window_width), 32.0, PAGE_MARGIN, 32.0))
                .content(
                    StackPanel::new()
                        .spacing(4.0)
                        .width(width)
                        .horizontal_alignment(HorizontalAlignment::Left)
                        .keyed_children(rows),
                ),
        )
}

/// The width of a category's column of cards.
fn page_width(window_width: f64) -> f64 {
    let room = window_width - PANE_LENGTH - 2.0 * PAGE_MARGIN;
    room.clamp(PAGE_MIN_WIDTH, PAGE_MAX_WIDTH)
}

/// The room left of a category's column, which centers it. In whole pixels: WinUI centers what is
/// in a ScrollViewer without rounding, and half a pixel off, text in lists that drop down from it
/// is blurred and cut off at its right.
fn page_left(window_width: f64) -> f64 {
    let room = window_width - PANE_LENGTH - page_width(window_width);
    (room / 2.0).floor().max(PAGE_MARGIN)
}

/// A heading over a group of cards.
pub(super) fn section(title: &str) -> View {
    TextBlock::new()
        .text(title)
        .font_size(14.0)
        .font_weight(FontWeight::SEMI_BOLD)
        .margin(Thickness::new(0.0, 16.0, 0.0, 4.0))
        .into()
}

/// An on/off switch for a card, as in Windows 11 Settings: "On" or "Off" to the left of the
/// switch, and the switch against the card's right edge. The switch's own label sits to its
/// right and reserves room (a minimum width), which would leave a gap there, so the switch is
/// cut to its track and labelled here instead.
fn toggle(on: bool, toggled: Callback<bool>) -> View {
    // The track of WinUI's ToggleSwitch.
    const TRACK_WIDTH: f64 = 40.0;
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(12.0)
        .children((
            TextBlock::new()
                .text(if on { "On" } else { "Off" })
                .vertical_alignment(VerticalAlignment::Center),
            ToggleSwitch::new()
                .is_on(on)
                .on_toggled(toggled)
                .min_width(0.0)
                .width(TRACK_WIDTH)
                .vertical_alignment(VerticalAlignment::Center),
        ))
        .into()
}

/// A card, without anything on it.
pub(super) fn card_border() -> Border {
    Border::new()
        .background(ThemeBrush::CardBackground)
        .border_brush(ThemeBrush::CardStroke)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .padding(Thickness::new(16.0, 12.0, 16.0, 12.0))
}

/// One setting: its name and description on the left, its control on the right.
fn card(title: &str, description: &str, control: View) -> View {
    let text = StackPanel::new()
        .spacing(2.0)
        .vertical_alignment(VerticalAlignment::Center)
        .grid_column(0)
        .children((
            TextBlock::new().text(title),
            TextBlock::new()
                .text(description)
                .font_size(12.0)
                .foreground(MUTED)
                .text_wrapping(TextWrapping::Wrap),
        ));
    card_border()
        .min_height(68.0)
        .content(
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .column_spacing(24.0)
                .children((
                    text,
                    // Every control ends at the card's right edge (less its padding).
                    Border::new()
                        .vertical_alignment(VerticalAlignment::Center)
                        .horizontal_alignment(HorizontalAlignment::Right)
                        .grid_column(1)
                        .content(control),
                )),
        )
        .into()
}
