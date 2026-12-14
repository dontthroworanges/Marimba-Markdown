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
/// WinUI's categories pane: where the icons start, the gap between two items, and where the first
/// one ends.
const ICON_INSET: f64 = 18.0;
const ITEM_GAP: f64 = 4.0;
const FIRST_ITEM_END: f64 = 42.0;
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
        let items = SETTINGS_CATEGORIES.iter().map(|&(tag, name, item)| {
            let icon = match item {
                SettingsCategory::Options => icons::OPTIONS,
                SettingsCategory::Properties => icons::PROPERTIES,
                SettingsCategory::Themes => icons::THEMES,
                SettingsCategory::About => icons::INFO,
            };
            // Room for the line between the document's category and the app's.
            let above = if item == SettingsCategory::Options {
                DIVIDER_ROOM
            } else {
                0.0
            };
            (
                tag,
                NavigationViewItem::new()
                    .margin(Thickness::new(0.0, above, 0.0, 0.0))
                    .tag(tag)
                    .is_selected(item == category)
                    .slots([
                        SlotView::new(NavigationViewItemSlot::Icon, fluent_icon(icon, 20.0)),
                        SlotView::new(NavigationViewItemSlot::Content, TextBlock::new().text(name)),
                    ]),
            )
        });
        let page = match category {
            SettingsCategory::Options => self.options_page(context),
            SettingsCategory::Properties => self.properties_page(context),
            SettingsCategory::Themes => self.themes_page(context),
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
        // Reactor has no NavigationViewItemSeparator, so the line is drawn over the pane, in
        // the middle of the room left for it: from where the icons start, and as far from the
        // pane's other side.
        let divider = Border::new()
            .background(DIVIDER)
            .width(PANE_LENGTH - 2.0 * ICON_INSET)
            .height(1.0)
            .margin(Thickness::new(
                ICON_INSET,
                FIRST_ITEM_END + (ITEM_GAP + DIVIDER_ROOM) / 2.0,
                0.0,
                0.0,
            ))
            .horizontal_alignment(HorizontalAlignment::Left)
            .vertical_alignment(VerticalAlignment::Top);
        Grid::new().children((categories, divider))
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
                        "Markdown files (.md and .markdown) open in SharePoint Article Manager. \
                         You can change this in Windows Settings."
                    } else {
                        "Opens Markdown files (.md and .markdown) in SharePoint Article Manager \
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
                card(
                    "Unsaved badge",
                    "Shows a yellow badge after the file name while there are changes to save, \
                     in place of \"(Unsaved)\".",
                    toggle(self.options.unsaved_badge, context.callback(Msg::UnsavedBadge)),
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
                section("Export"),
                self.pandoc_card(context),
                self.get_pandoc_card(context),
                section("Document Editor"),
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
            ],
        )
    }

    /// Check for updates: how the check is going, whether it started here or at startup, and
    /// the button that checks, or installs what was downloaded.
    fn update_card(&self, context: &mut ViewContext<Self>) -> View {
        use super::updates::UpdateState;
        let description = match &self.update {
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
            "Install and restart"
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
            StackPanel::new()
                .spacing(4.0)
                .margin(Thickness::new(PAGE_MARGIN, 32.0, PAGE_MARGIN, 32.0))
                .width(width)
                .horizontal_alignment(HorizontalAlignment::Center)
                .keyed_children(rows),
        )
}

/// The width of a category's column of cards.
fn page_width(window_width: f64) -> f64 {
    let room = window_width - PANE_LENGTH - 2.0 * PAGE_MARGIN;
    room.clamp(PAGE_MIN_WIDTH, PAGE_MAX_WIDTH)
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
