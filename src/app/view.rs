//! The window layout: a Word-style ribbon, the page, the Document Editor, and the status bar.

use super::*;
use crate::accessibility::{self, Severity};

mod icon_layers;
pub(super) mod icons;
mod properties_page;
mod release_notes;
mod ribbon;
mod settings_page;
mod syntax;

// The window around the page follows the light or dark theme through WinUI's theme brushes.
// Mica (the window backdrop) shows through the ribbon, panes and status bar; the area around
// the page is a layer over it, as WinUI apps lay content on Mica.
const CANVAS: ThemeBrush = ThemeBrush::Layer;
/// Where the app's name starts: in line with the File tab's label below it.
const TITLE_INSET: f64 = 20.0;
/// Where the app's name starts while the title bar shows its back button.
const BACK_BUTTON_INSET: f64 = 52.0;
/// Room either side of the centered document name: enough for the app's name and version on
/// the left, and more than the window buttons on the right.
const CENTERED_TITLE_MARGIN: f64 = 240.0;
const DIVIDER: ThemeBrush = ThemeBrush::Divider;
const MUTED: ThemeBrush = ThemeBrush::SecondaryText;
/// Room either side of the status bar's dividers.
const STATUS_SPACING: f64 = 10.0;
/// The Document Editor's width limits; the user sets the width by dragging its edge.
const NAVIGATION_MIN: f64 = 200.0;
const NAVIGATION_MAX: f64 = 640.0;
/// Room the page keeps beside a wide Document Editor.
const PAGE_MIN_ROOM: f64 = 420.0;

impl Editor {
    pub(super) fn render(&self, context: &mut ViewContext<Self>) -> View {
        theme::set_current(self.palette());
        context.window_title(self.title());
        let visuals = WindowVisuals::new()
            .theme(self.window_theme())
            .backdrop(WindowBackdrop::Mica)
            .client_size(1280.0, 860.0);
        // Without the file (no APPDATA, or it cannot be written) the window keeps WinUI's icon.
        context.window_visuals(match window_icon_path() {
            Some(path) => visuals.icon(path),
            None => visuals,
        });
        context.on_window_size(context.callback(Msg::WindowSize));
        context.on_color_scheme(context.callback(Msg::ColorScheme));
        // The page starts once its WebView2 is on screen.
        let sender = context.sender();
        context.use_effect("page", (), move || {
            sender.send(Msg::PageInit);
            None
        });
        // The Styles box is (re)built when the ribbon is: style its list as soon as it exists,
        // not at the first edit.
        let (styles_box, hooked) = (self.styles_box.clone(), Rc::clone(&self.styles_box_hooked));
        context.use_effect(
            "styles-box",
            (
                self.tab,
                self.ribbon_layout,
                self.mode,
                theme::current().key(),
                self.window_width.round() as i64,
            ),
            move || {
                hook_styles_box(&styles_box, &hooked);
                None
            },
        );
        // Navigation pane | page, as in Word, and in the Markdown view the syntax pane.
        let syntax = self.syntax_shown();
        let body = Grid::new()
            .columns([
                GridLength::Pixel(if self.show_navigation {
                    self.explorer_width()
                } else {
                    0.0
                }),
                GridLength::STAR,
                GridLength::Pixel(if syntax { self.syntax_width() } else { 0.0 }),
            ])
            .children((
                if self.show_navigation {
                    self.resizable_navigation(context).in_column(0)
                } else {
                    View::empty()
                },
                self.page().in_column(1),
                if syntax {
                    self.syntax_pane(context).in_column(2)
                } else {
                    View::empty()
                },
            ));

        let (title, tabs) = self.title_band(context);
        // Settings covers everything below the title bar, as in Notepad. The page stays under
        // it, so its editors keep their content and undo history.
        let settings = match self.settings {
            Some(category) => Border::new()
                .grid_row(1)
                .grid_row_span(5)
                .background(ThemeBrush::SolidBackground)
                // Back from Windows Settings, say: the default app may have changed.
                .on_pointer_entered(context.callback(|_| Msg::CheckDefaultApp))
                .content(self.settings_page(category, context)),
            None => View::empty(),
        };
        Grid::new()
            .element_ref(&self.root)
            .rows([
                GridLength::Auto,
                GridLength::Auto,
                GridLength::Auto,
                GridLength::Auto,
                GridLength::STAR,
                GridLength::Auto,
            ])
            .children((
                title.in_row(0),
                tabs.in_row(1),
                self.ribbon(context).in_row(2),
                // Problems show here, above the page, until closed. Always there, opened and
                // closed, so the layout below does not change shape.
                StackPanel::new().grid_row(3).children((
                    InfoBar::new()
                        .severity(InfoBarSeverity::Warning)
                        .message(self.problem.clone().unwrap_or_default())
                        .is_open(self.problem.is_some())
                        .is_closable(true)
                        .on_closed(context.message(Msg::DismissProblem)),
                    self.github_bar(context),
                )),
                body.in_row(4),
                self.status_bar(context).in_row(5),
                settings,
                self.dialog(context),
            ))
    }

    /// The window title, with the File menu and the ribbon tabs below it, on the Mica backdrop
    /// like the rest of the window. The selected tab is underlined in the accent color.
    fn title_band(&self, context: &mut ViewContext<Self>) -> (View, View) {
        let palette = theme::current();
        // The app's name and version sit at the left, lined up with the File tab below; the
        // document's name is centered. Both are laid over the whole width, not put in the
        // title bar's content area, which stops at the window buttons: centered there, the
        // name would sit left of center. Equal margins keep the centered name clear of the
        // app's name on the left and the window buttons on the right.
        let app = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            // Right of the back button while Settings shows.
            .margin(Thickness::new(
                if self.settings.is_some() {
                    BACK_BUTTON_INSET
                } else {
                    TITLE_INSET
                },
                0.0,
                0.0,
                0.0,
            ))
            .horizontal_alignment(HorizontalAlignment::Left)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                Image::new()
                    .source_data(EncodedImage::from_static(APP_ICON_SMALL))
                    .width(16.0)
                    .height(16.0)
                    .margin(Thickness::new(0.0, 0.0, 4.0, 0.0)),
                TextBlock::new()
                    .text(APP_NAME)
                    .foreground(palette.on_band)
                    .font_size(12.0),
                TextBlock::new()
                    .text(APP_VERSION)
                    .foreground(MUTED)
                    .font_size(12.0),
            ));
        let title = Grid::new().background(palette.band_fill).children((
            // Settings has a back button at the top left, as in Notepad.
            TitleBar::new()
                .is_back_button_visible(self.settings.is_some())
                .on_back_requested(context.message(Msg::CloseSettings)),
            app,
            // The badge (or the "Saved" tag) keeps its width; a long name is cut short beside it.
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto])
                .margin(Thickness::xy(CENTERED_TITLE_MARGIN, 0.0))
                .horizontal_alignment(HorizontalAlignment::Center)
                .vertical_alignment(VerticalAlignment::Center)
                .children((
                    TextBlock::new()
                        .text(self.document_name())
                        .foreground(palette.on_band)
                        .font_size(12.0)
                        .text_trimming(TextTrimming::CharacterEllipsis)
                        .max_lines(1)
                        .vertical_alignment(VerticalAlignment::Center)
                        .grid_column(0),
                    if self.dirty {
                        unsaved_badge().in_column(1)
                    } else if self.saved_tag.is_some() {
                        saved_tag().in_column(1)
                    } else {
                        View::empty()
                    },
                )),
        ));
        // The selected tab's underline slides in from the side of the tab selected before it, as
        // WinUI's ContentThemeTransition moves content in.
        let slide = if self.tab >= self.tab_from {
            -UNDERLINE_SLIDE
        } else {
            UNDERLINE_SLIDE
        };
        let tabs = [
            ("File", Tab::File),
            ("Home", Tab::Home),
            ("Insert", Tab::Insert),
            ("Review", Tab::Review),
            ("View", Tab::View),
            ("Help", Tab::Help),
        ]
        .into_iter()
        // Word's contextual tabs: there only while the cursor is in a table or a link, or a
        // diagram or a picture is selected.
        .chain(
            self.selection
                .table
                .map(|_| (TABLE_LAYOUT, Tab::TableLayout)),
        )
        .chain(self.link.as_ref().map(|_| (LINK_TAB, Tab::Link)))
        .chain(self.selection.diagram.then_some((DIAGRAM_TAB, Tab::Diagram)))
        .chain(self.image.as_ref().map(|_| (IMAGE_TAB, Tab::Image)))
        .map(|(label, tab)| {
            let selected = self.tab == tab;
            // A contextual tab's name is in the accent color, as in Word, until it is selected.
            let contextual = tab.is_contextual() && !selected;
            let button = Button::new()
                .on_click(context.message(Msg::Tab(Some(label.to_string()))))
                .resource_overrides(if selected {
                    band_resources(Some(palette.selected_tab), false)
                } else {
                    band_resources(None, true)
                })
                .content(tab_label(label, contextual));
            // The underline is drawn over the button, in a holder that stays as the selection
            // moves, so its transition plays when the line is put in it.
            let underline = Border::new()
                .height(UNDERLINE_HEIGHT)
                .margin(underline_margin())
                .vertical_alignment(VerticalAlignment::Bottom)
                .content_transition(slide)
                .content(if selected {
                    Border::new()
                        .corner_radius(CornerRadius::uniform(UNDERLINE_HEIGHT / 2.0))
                        .background(Brush::Theme(ThemeBrush::Accent))
                        .into()
                } else {
                    View::empty()
                });
            let tab_view = Grid::new().keyed_children([
                // Keyed by selection: a tab that becomes selected gets a fresh button, since a
                // button keeps the pressed look it had when its colors change under the pointer.
                (format!("button-{selected}"), View::from(button)),
                ("underline".to_string(), underline.into()),
            ]);
            (
                format!("{label}-{}", theme::current().key()),
                tab_view.into(),
                selected,
            )
        })
        .collect::<Vec<_>>();
        // Each cell paints the band's fill (none at present, so Mica shows), except the
        // selected tab's, which is always left clear.
        let cell = |column: usize, content: View, clear: bool| -> View {
            let cell = Border::new()
                .grid_column(column as i32)
                // Even on both sides, so a selected tab's label sits in the middle of the tab.
                .padding(Thickness::new(1.0, 2.0, 1.0, 0.0));
            let cell = if clear {
                cell
            } else {
                cell.background(palette.band_fill)
            };
            cell.content(content)
        };
        let mut cells = vec![
            ("start".to_string(), cell(0, View::empty(), false)),
        ];
        for (index, (key, button, selected)) in tabs.into_iter().enumerate() {
            cells.push((key, cell(index + 1, button, selected)));
        }
        let rest = cells.len();
        cells.push(("rest".to_string(), cell(rest, View::empty(), false)));
        // The Settings gear, held at the right edge of the window above the ribbon's layout
        // chevron and centered over it. It is wider than the chevron (and nearer the edge), as its
        // larger icon would be cut off inside the padding of a button as narrow.
        let gear = Button::new()
            .resource_overrides(band_resources(None, true))
            .on_click(context.message(Msg::OpenSettings))
            .width(44.0)
            .min_width(0.0)
            .horizontal_alignment(HorizontalAlignment::Right)
            .vertical_alignment(VerticalAlignment::Stretch)
            .content(fluent_icon(icons::SETTINGS, 18.0))
            .tooltip("Settings");
        cells.push((
            format!("gear-{}", theme::current().key()),
            cell(rest + 1, gear.into(), false),
        ));
        // Share, right of the gear where Word has it. Its right edge lines up with the close
        // button's X, not the button (see `share_button`'s margin): its cell has none of the
        // other cells' padding there.
        cells.push((
            format!("share-{}-{}", self.synced, theme::current().key()),
            Border::new()
                .grid_column((rest + 2) as i32)
                .padding(Thickness::new(1.0, 2.0, 0.0, 0.0))
                .background(palette.band_fill)
                .content(self.share_button(context))
                .into(),
        ));
        let row = Grid::new()
            .columns(
                std::iter::once(GridLength::Pixel(8.0))
                    .chain(std::iter::repeat_n(GridLength::Auto, rest - 1))
                    .chain([GridLength::STAR, GridLength::Auto, GridLength::Auto]),
            )
            .keyed_children(cells);
        (title.into(), row.into())
    }

    /// Share, at the right of the tab row as in Word: OneDrive's Share, Copy Link and Manage
    /// Access for the open file. Greyed out unless OneDrive syncs the file (see `cloud`).
    fn share_button(&self, context: &mut ViewContext<Self>) -> View {
        // With Word's icons for the same commands.
        let menu: Vec<MenuItem> = cloud::SHARE_MENU
            .iter()
            .map(|&(key, label, action)| {
                MenuItem::item(key, label).with_icon(match action {
                    cloud::Action::CopyLink => icons::LINK,
                    cloud::Action::ManageAccess => icons::SETTINGS,
                    _ => icons::SHARE,
                })
            })
            .collect();
        let tip = "Share this file with others from OneDrive or SharePoint";
        // Filled with the accent color, as Word's Share button is; while greyed out, a subtle
        // grey (the band's hover color, which suits light and dark), so it still reads as a button.
        let resources = if self.synced {
            let accent = theme::current().accent_button();
            ResourceOverrides::new()
                .set("ButtonBackground", accent.fill)
                .set("ButtonBackgroundPointerOver", accent.hover)
                .set("ButtonBackgroundPressed", accent.pressed)
                // No border: one in the fill's own color is drawn over the fill's edge, and the
                // two smoothed edges together look jagged at the rounded corners.
                .set("ButtonBorderBrush", Color::transparent())
                .set("ButtonBorderBrushPointerOver", Color::transparent())
                .set("ButtonBorderBrushPressed", Color::transparent())
                .set("ButtonForeground", accent.text)
                .set("ButtonForegroundPointerOver", accent.text)
                .set("ButtonForegroundPressed", accent.text)
        } else {
            band_resources(None, true)
                .set("ButtonBackgroundDisabled", theme::current().band_hover)
                .set("ButtonBorderBrushDisabled", Color::transparent())
        };
        // Each drawing sits off the middle of its box in the icon font, so is moved to line up
        // with the middle of the button, with the same room at both ends and between the three.
        // (WinUI's DropDownButton draws its own chevron, a pixel high, which can't be moved.)
        let chevron = Viewbox::new()
            .width(10.0)
            .height(10.0)
            .vertical_alignment(VerticalAlignment::Center)
            .margin(moved(0.0, 1.0))
            .slot(ViewboxSlot::Child, glyph(icons::CHEVRON_DOWN));
        let icon = Border::new()
            .margin(moved(0.0, 2.0))
            .content(fluent_icon(icons::SHARE, 20.0));
        let button = Button::new()
            .resource_overrides(resources)
            .is_enabled(self.synced)
            .automation_name("Share")
            .min_width(0.0)
            // A little in from the top and bottom, so the fill does not touch the ribbon.
            // On the right, as far in as the right side of the close button's X (18 pixels
            // from the window's edge: the X is 10 wide, in the middle of a 46-pixel button).
            .margin(Thickness::new(2.0, 2.0, 18.0, 3.0))
            .vertical_alignment(VerticalAlignment::Stretch)
            // Reactor crashes on a tooltip around a view with a menu, so the content carries it.
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    // The size of the single-line ribbon's buttons (see `menu_button`).
                    .spacing(8.0)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        icon,
                        TextBlock::new()
                            .text("Share")
                            .margin(moved(1.0, 0.0))
                            .vertical_alignment(VerticalAlignment::Center),
                        chevron,
                    ))
                    .tooltip(tip),
            )
            .menu(Menu::new(menu, context.callback(Msg::ShareMenu)));
        // A greyed-out control gets no pointer events, so shows no tooltip. While the button is
        // greyed out, a clear cover over it carries the tooltip that says why. (The cover holds
        // no menu, so it may come and go; a tooltip around the button itself crashes Reactor.)
        let cover = if self.synced {
            View::empty()
        } else {
            Border::new()
                .background(Color::transparent())
                .margin(Thickness::new(2.0, 2.0, 18.0, 3.0))
                .tooltip(SHARE_UNAVAILABLE)
        };
        // In a container of its own, so it is replaced whole, with its menu.
        Grid::new().children((button, cover))
    }

    fn ribbon(&self, context: &mut ViewContext<Self>) -> View {
        let items = self.ribbon_items(context);
        // Commands that do not fit the window move to a "More" menu at the end of the row.
        let (shown, hidden) = fit(items, self.window_width - 16.0 - ribbon::CHEVRON_WIDTH);
        // The button is always there, shrunk to nothing when every command fits: Reactor cannot
        // add or remove a view that carries a menu.
        let overflowing = !hidden.is_empty();
        let (entries, commands) = overflow_menu(hidden);
        // The menu reports a click by label; the update looks the command up here.
        *self.overflow_commands.borrow_mut() = commands;
        let more = Button::new()
            .style(ButtonStyle::Subtle)
            .is_enabled(overflowing)
            .min_width(0.0)
            .width(if overflowing { 44.0 } else { 0.0 })
            .height(34.0)
            .margin(Thickness::new(
                if overflowing { 8.0 } else { 0.0 },
                0.0,
                0.0,
                0.0,
            ))
            // Reactor crashes on a tooltip around a view with a menu, so the icon carries it.
            .content(fluent_icon(icons::MORE, 20.0).tooltip("More commands"))
            .menu(Menu::new(entries, context.callback(Msg::MoreMenu)));
        let commands = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
            .children((
                row(shown).in_column(0),
                more.in_column(1),
                self.layout_chevron(context).in_column(2),
            ));
        Border::new()
            .border_brush(DIVIDER)
            .border_thickness(Thickness::new(0.0, 0.0, 0.0, 1.0))
            .padding(Thickness::new(8.0, 6.0, 8.0, 6.0))
            .content(commands)
    }

    /// The page: the editor in a WebView2 (see `page`), on the canvas around it. The page
    /// lays itself out, zoomed, and scrolls itself; its background is clear, so the canvas
    /// shows around it.
    fn page(&self) -> View {
        Border::new()
            .background(CANVAS)
            .content(WebView2::new().element_ref(&self.web))
    }

    /// Above the page: that the document has GitHub Markdown, and the button that changes it;
    /// then what that did.
    fn github_bar(&self, context: &mut ViewContext<Self>) -> View {
        let Some(note) = &self.github else {
            return View::empty();
        };
        let change: View = if note.offer {
            Button::new()
                .on_click(context.message(Msg::Command(Command::GitHubToSharePoint)))
                .content("Change to SharePoint KB")
        } else {
            View::empty()
        };
        Border::new()
            .background(ThemeBrush::LayerBackground)
            .border_brush(DIVIDER)
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 1.0))
            .padding(Thickness::xy(16.0, 8.0))
            .content(
                Grid::new()
                    .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
                    .column_spacing(8.0)
                    .children((
                        TextBlock::new()
                            .text(note.text.clone())
                            .text_wrapping(TextWrapping::Wrap)
                            .vertical_alignment(VerticalAlignment::Center)
                            .grid_column(0),
                        change.in_column(1),
                        Button::new()
                            .on_click(context.message(Msg::DismissGitHub))
                            .grid_column(2)
                            .content(if note.offer { "Keep as is" } else { "Close" }),
                    )),
            )
    }

    fn dialog(&self, context: &mut ViewContext<Self>) -> View {
        let Some(dialog) = &self.dialog else {
            return View::empty();
        };
        let field = |context: &mut ViewContext<Self>,
                     index: usize,
                     header: &str,
                     placeholder: &str|
         -> View {
            TextBox::new()
                .text(dialog.fields.get(index).cloned().unwrap_or_default())
                .placeholder_text(placeholder)
                .on_text_changed(context.callback(move |text| Msg::DialogField(index, text)))
                .slot(TextBoxSlot::Header, header)
        };
        let folder = self
            .path
            .as_ref()
            .and_then(|path| path.parent())
            .map(|folder| folder.display().to_string())
            .unwrap_or_default();
        if dialog.kind == DialogKind::Dictionary {
            leave_spelling_alone(context, "dictionary-box", &self.dictionary_box);
        }
        // The link or page link dialog over a link of its kind edits that link.
        let editing_link = |page: bool| self.link.as_ref().is_some_and(|link| link.page == page);
        let (title, primary, content): (&str, &str, View) = match &dialog.kind {
            DialogKind::Rename => (
                "Rename file",
                "Rename",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    field(context, 0, "File name", "New name"),
                    TextBlock::new()
                        .text(format!(
                            "The file stays in {folder}. Without an extension, it keeps its own."
                        ))
                        .foreground(MUTED)
                        .font_size(12.0)
                        .text_wrapping(TextWrapping::Wrap),
                )),
            ),
            // Over a link of its kind, the dialog edits it (see `LinkCommand::Edit`).
            DialogKind::Link if editing_link(false) => (
                "Edit link",
                "OK",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    field(context, 0, "Address", "https://…"),
                    field(context, 1, "Text to display", "Keeps the link's text when empty"),
                )),
            ),
            DialogKind::PageLink if editing_link(true) => (
                "Edit page link",
                "OK",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    field(
                        context,
                        0,
                        "Page name",
                        "Exact name of the Knowledge Base page",
                    ),
                    field(context, 1, "Text to display", "Keeps the link's text when empty"),
                )),
            ),
            DialogKind::Link => (
                "Insert link",
                "Insert",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    field(context, 0, "Address", "https://…"),
                    field(
                        context,
                        1,
                        "Text to display",
                        "Uses the selected text when empty",
                    ),
                )),
            ),
            DialogKind::PageLink => (
                "Link to a page",
                "Insert",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    field(
                        context,
                        0,
                        "Page name",
                        "Exact name of the Knowledge Base page",
                    ),
                    field(context, 1, "Text to display (optional)", ""),
                )),
            ),
            DialogKind::Image | DialogKind::Video | DialogKind::EditMedia(_) => (
                match dialog.kind {
                    DialogKind::Image => "Insert picture",
                    DialogKind::Video => "Insert video",
                    _ => "Picture or video",
                },
                if matches!(dialog.kind, DialogKind::EditMedia(_)) {
                    "Save"
                } else {
                    "Insert"
                },
                StackPanel::new().spacing(12.0).width(420.0).children((
                    field(context, 0, "Address", "https://contoso.sharepoint.com/…"),
                    field(
                        context,
                        1,
                        "Alt text",
                        "Describe it for people who can't see it",
                    ),
                    caption(
                        "SharePoint does not copy local files – use an address readers can open.",
                    ),
                )),
            ),
            DialogKind::Dictionary => (
                "Edit dictionary",
                "OK",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    TextBox::new()
                        .element_ref(&self.dictionary_box)
                        .text(dialog.fields.first().cloned().unwrap_or_default())
                        .placeholder_text("No words yet")
                        .accepts_return(true)
                        .text_wrapping(TextWrapping::Wrap)
                        .min_height(200.0)
                        .max_height(320.0)
                        .on_text_changed(context.callback(|text| Msg::DialogField(0, text)))
                        .slot(TextBoxSlot::Header, "Words to ignore, one on each line"),
                    TextBlock::new()
                        .text(
                            "A word in small letters is also ignored with capitals. The \
                             dictionary is saved with the document, in its \
                             MarimbaMarkdownDictionary property.",
                        )
                        .foreground(MUTED)
                        .font_size(12.0)
                        .text_wrapping(TextWrapping::Wrap),
                )),
            ),
            DialogKind::MoveSection { heading, places } => (
                "Move section",
                "Move",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    TextBlock::new()
                        .text(format!(
                            "“{}” moves with its text and the headings under it. Heading styles \
                             do not change.",
                            heading_label(&heading.1)
                        ))
                        .text_wrapping(TextWrapping::Wrap),
                    TextBlock::new().text("Move it before"),
                    ComboBox::new()
                        .items_source(places.iter().map(|place| match place {
                            // Set in by its level, as in the Navigation pane.
                            Some((index, text)) => {
                                let level = self.headings.get(*index).map_or(1, |h| h.level);
                                let indent = "\u{2003}".repeat(usize::from(level.max(1)) - 1);
                                format!("{indent}{}", heading_label(text))
                            }
                            None => "(End of the document)".to_string(),
                        }))
                        .selected_index(
                            dialog.fields.first().and_then(|at| at.parse::<usize>().ok()),
                        )
                        .on_selection_changed(context.callback(|at: Option<usize>| {
                            let at = at.map(|at| at.to_string()).unwrap_or_default();
                            Msg::DialogField(0, at)
                        }))
                        .automation_name("Move it before")
                        .width(420.0),
                )),
            ),
            DialogKind::PandocMissing(reason) => (
                if reason.is_some() {
                    "This Pandoc can't be used"
                } else {
                    "Import and export need Pandoc"
                },
                "Get Pandoc",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    TextBlock::new()
                        .text(reason.clone().unwrap_or_else(|| {
                            "Pandoc is not installed on this computer, or not where it is \
                             usually found."
                                .to_string()
                        }))
                        .text_wrapping(TextWrapping::Wrap),
                    TextBlock::new()
                        .text(
                            "The app imports and exports with Pandoc, a free program. It can be \
                             installed for just your account. Get it from its web page, or go to \
                             Settings for a command that installs it or to choose where it is. \
                             Then try again.",
                        )
                        .foreground(MUTED)
                        .font_size(12.0)
                        .text_wrapping(TextWrapping::Wrap),
                )),
            ),
            DialogKind::Imported(source) => (
                "Import complete",
                "",
                ScrollViewer::new()
                    .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
                    .max_height(320.0)
                    .content(
                        TextBlock::new()
                            .text(imported_text(source, &dialog.fields))
                            .text_wrapping(TextWrapping::Wrap)
                            .width(420.0),
                    ),
            ),
            DialogKind::Exported(path) => (
                "Export complete",
                "Open",
                ScrollViewer::new()
                    .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
                    .max_height(320.0)
                    .content(
                        TextBlock::new()
                            .text(exported_text(path, &dialog.fields))
                            .text_wrapping(TextWrapping::Wrap)
                            .width(420.0),
                    ),
            ),
            DialogKind::Update(update) => (
                // The title has the version in it: set below.
                "",
                "Restart and update",
                update_dialog_content(update),
            ),
            DialogKind::Discard(_) => (
                "Save changes?",
                "Save",
                TextBlock::new()
                    .text("This page has changes that are not saved.")
                    .into(),
            ),
            DialogKind::DeleteTheme(name) => (
                "Delete theme?",
                "Delete",
                TextBlock::new()
                    .text(format!(
                        "{name} will be deleted, and the page goes back to the SharePoint \
                         (Default) theme. To keep a copy, cancel and choose Export first."
                    ))
                    .text_wrapping(TextWrapping::Wrap)
                    .width(420.0)
                    .into(),
            ),
            DialogKind::DeletePropertyTemplate(name) => (
                "Delete property template?",
                "Delete",
                TextBlock::new()
                    .text(format!(
                        "{name} will be deleted. Documents it was applied to keep their \
                         properties. To keep a copy, cancel and choose Export first."
                    ))
                    .text_wrapping(TextWrapping::Wrap)
                    .width(420.0)
                    .into(),
            ),
            DialogKind::UnsavedPropertyTemplate(_) => (
                "Save changes to the property template?",
                "Save",
                TextBlock::new()
                    .text(format!(
                        "{} has changes that are not saved.",
                        self.property_templates
                            .active()
                            .map_or("The property template", |template| template.name.as_str())
                    ))
                    .text_wrapping(TextWrapping::Wrap)
                    .width(420.0)
                    .into(),
            ),
            DialogKind::ReportIssue => (
                "Report an issue on GitHub?",
                "Continue to GitHub",
                StackPanel::new().spacing(12.0).width(420.0).children((
                    TextBlock::new()
                        .text(
                            "Your browser will open the Marimba Markdown project's issues page on \
                             GitHub. You need a GitHub account to submit an issue.",
                        )
                        .text_wrapping(TextWrapping::Wrap),
                    dont_show_again(&dialog.fields, context),
                )),
            ),
            DialogKind::ApplyDocumentTheme(name) => {
                let what = match name {
                    Some(name) => format!(
                        "Applying the theme {name} saves this document straight away, with the \
                         theme's name in its MarimbaMarkdownTheme property."
                    ),
                    None => "Removing the theme saves this document straight away, without its \
                             MarimbaMarkdownTheme property."
                        .to_string(),
                };
                let where_to = if self.path.is_none() {
                    " As it has not been saved yet, you'll be asked where to save it."
                } else {
                    ""
                };
                (
                    "Apply theme and save?",
                    "Apply and save",
                    StackPanel::new().spacing(12.0).width(420.0).children((
                        TextBlock::new()
                            .text(format!("{what}{where_to}"))
                            .text_wrapping(TextWrapping::Wrap),
                        dont_show_again(&dialog.fields, context),
                    )),
                )
            }
        };
        let title = match &dialog.kind {
            DialogKind::Update(update) => format!("Update to version {}?", update.version),
            _ => title.to_string(),
        };
        let mut view = ContentDialog::new()
            .is_open(true)
            .title(title)
            .primary_button_text(primary)
            .close_button_text(match dialog.kind {
                DialogKind::Exported(_) => "Close",
                DialogKind::Imported(_) => "OK",
                DialogKind::Update(_) => "Later",
                _ => "Cancel",
            })
            .on_closed(context.callback(Msg::DialogClosed));
        if matches!(
            dialog.kind,
            DialogKind::Discard(_) | DialogKind::UnsavedPropertyTemplate(_)
        ) {
            view = view.secondary_button_text("Don't save");
        }
        if let DialogKind::Update(update) = &dialog.kind {
            view = view.secondary_button_text(if crate::update::is_scheduled(update.version) {
                "Don't update on close"
            } else {
                "Update when I close"
            });
        }
        if matches!(dialog.kind, DialogKind::PandocMissing(_)) {
            view = view.secondary_button_text("Open Settings");
        }
        if matches!(dialog.kind, DialogKind::Exported(_)) {
            view = view.secondary_button_text("Open folder");
        }
        view.content(content)
    }

    fn status_bar(&self, context: &mut ViewContext<Self>) -> View {
        Border::new()
            .border_brush(DIVIDER)
            .border_thickness(Thickness::new(0.0, 1.0, 0.0, 0.0))
            .padding(Thickness::xy(12.0, 4.0))
            .content(
                Grid::new()
                    .columns([
                        GridLength::STAR,
                        GridLength::Auto,
                        GridLength::Auto,
                        GridLength::Auto,
                    ])
                    .column_spacing(STATUS_SPACING)
                    .vertical_alignment(VerticalAlignment::Center)
                    .children((
                        // Word's word count. No status messages, as in the web editor.
                        TextBlock::new()
                            .text(self.words.map(words_label).unwrap_or_default())
                            .font_size(12.0)
                            .foreground(MUTED)
                            .vertical_alignment(VerticalAlignment::Center)
                            .grid_column(0),
                        self.view_switch(context).in_column(1),
                        status_divider().grid_column(2),
                        self.zoom_slider(context).in_column(3),
                    )),
            )
    }

    /// Word's view buttons beside the zoom: Document Properties (as on the File tab), then
    /// Switch Background (as on the View tab) and Page Width, then the visual page or the
    /// Markdown source, with what is on highlighted (but not Document Properties or Switch
    /// Background).
    fn view_switch(&self, context: &mut ViewContext<Self>) -> View {
        let button = |context: &mut ViewContext<Self>,
                      selected: bool,
                      icon: &'static str,
                      tip: &str,
                      command: Command| {
            // Just room for a 20-pixel icon inside the button's own padding (11 pixels a side,
            // 5 above and 6 below), which clips what is larger.
            let button = Button::new()
                .min_width(0.0)
                .min_height(0.0)
                .width(44.0)
                .height(32.0)
                .on_click(context.message(Msg::Command(command)));
            let button = if selected {
                button.resource_overrides(active_resources())
            } else {
                button.style(ButtonStyle::Subtle)
            };
            // Keyed by selection and theme: a live button keeps its first colors.
            (
                format!("{command:?}-{selected}-{}", theme::current().key()),
                View::from(button.content(fluent_icon(icon, 20.0).tooltip(tip))),
            )
        };
        let buttons = vec![
            // Document Properties, as on the File tab, set apart from the view buttons.
            button(
                context,
                false,
                icons::PROPERTIES,
                PROPERTIES_TIP,
                Command::Properties,
            ),
            (
                "properties-divider".to_string(),
                status_divider()
                    .margin(Thickness::xy(STATUS_SPACING - 2.0, 0.0))
                    .into(),
            ),
            // Never highlighted here: the page itself shows which background is on.
            button(
                context,
                false,
                icons::DARK_THEME,
                SWITCH_BACKGROUND_TIP,
                Command::SwitchBackground,
            ),
            button(
                context,
                self.page_fit.is_some(),
                icons::PAGE_WIDTH,
                PAGE_WIDTH_TIP,
                Command::Zoom(Zoom::PageWidth),
            ),
            (
                "divider".to_string(),
                status_divider()
                    .margin(Thickness::xy(STATUS_SPACING - 2.0, 0.0))
                    .into(),
            ),
            button(
                context,
                self.mode == Mode::Visual,
                icons::VISUAL,
                "Visual",
                Command::Mode(Mode::Visual),
            ),
            button(
                context,
                self.mode == Mode::Source,
                icons::SOURCE,
                "Markdown",
                Command::Mode(Mode::Source),
            ),
        ];
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(2.0)
            .vertical_alignment(VerticalAlignment::Center)
            .keyed_children(buttons)
    }

    /// Word's status bar zoom: −, a slider with 100% in the middle, +, and the percentage
    /// (click it to return to 100%).
    fn zoom_slider(&self, context: &mut ViewContext<Self>) -> View {
        let small = |context: &mut ViewContext<Self>, text: &str, tip: &str, command: Command| {
            Button::new()
                .style(ButtonStyle::Subtle)
                .on_click(context.message(Msg::Command(command)))
                .content(TextBlock::new().text(text).foreground(MUTED))
                .tooltip(tip)
        };
        let percent = (self.zoom * 100.0).round() as u16;
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(2.0)
            .vertical_alignment(VerticalAlignment::Center)
            .children((
                small(
                    context,
                    "\u{2212}",
                    "Zoom out (Ctrl+-)",
                    Command::Zoom(Zoom::Out),
                ),
                Slider::new()
                    .minimum(0.0)
                    .maximum(100.0)
                    .step_frequency(0.5)
                    .value(zoom_to_slider(self.zoom))
                    .on_value_changed(context.callback(Msg::ZoomSlider))
                    .width(140.0)
                    .vertical_alignment(VerticalAlignment::Center),
                small(context, "+", "Zoom in (Ctrl++)", Command::Zoom(Zoom::In)),
                small(
                    context,
                    &format!("{percent}%"),
                    "Zoom to 100% (Ctrl+0)",
                    Command::Zoom(Zoom::To(100)),
                ),
            ))
    }
}

/// A ribbon command with the width it takes, so the ribbon can tell what fits, and how it
/// reads as an entry in the "More" menu when it does not.
pub(super) struct Item {
    view: View,
    width: f64,
    /// A group separator: hidden at the edges of a row, and a separator in the overflow menu.
    separator: bool,
    menu: Vec<Entry>,
}

/// One line of the "More" menu.
enum Entry {
    Command {
        label: String,
        command: Command,
        enabled: bool,
        active: bool,
    },
    Submenu {
        label: String,
        entries: Vec<Entry>,
    },
}

impl Entry {
    fn command(label: &str, command: Command, enabled: bool, active: bool) -> Self {
        Self::Command {
            label: label.to_string(),
            command,
            enabled,
            active,
        }
    }
}

impl Item {
    fn new(view: impl Into<View>, width: f64, menu: Vec<Entry>) -> Self {
        Self {
            view: view.into(),
            width,
            separator: false,
            menu,
        }
    }
}

/// Space between ribbon items.
const ITEM_SPACING: f64 = 2.0;
/// The ribbon's "More" button, with its margin.
const MORE_WIDTH: f64 = 52.0;

/// Splits a tab's commands into those that fit in `available` pixels and those that go in the
/// overflow menu, the way Word's simplified ribbon does as the window narrows.
pub(super) fn fit(items: Vec<Item>, available: f64) -> (Vec<Item>, Vec<Item>) {
    let total: f64 = items.iter().map(|item| item.width + ITEM_SPACING).sum();
    if total <= available {
        return (items, Vec::new());
    }
    let room = available - MORE_WIDTH;
    let mut used = 0.0;
    let mut shown = Vec::new();
    let mut rest = items.into_iter().peekable();
    while let Some(item) = rest.next_if(|item| used + item.width + ITEM_SPACING <= room) {
        used += item.width + ITEM_SPACING;
        shown.push(item);
    }
    while shown.last().is_some_and(|item| item.separator) {
        shown.pop();
    }
    let hidden = rest.skip_while(|item| item.separator).collect();
    (shown, hidden)
}

/// `width` for the Document Editor, within its limits and leaving the page room in a window
/// `window` wide.
pub(super) fn navigation_width(width: f64, window: f64) -> f64 {
    let max = (window - PAGE_MIN_ROOM).clamp(NAVIGATION_MIN, NAVIGATION_MAX);
    width.clamp(NAVIGATION_MIN, max)
}

/// Gives `element` the left-right resize cursor.
fn resize_cursor(element: &windows_core::IUnknown) -> windows_core::Result<()> {
    use crate::winui as native;
    use windows_core::Interface;
    let cursor = native::InputSystemCursor::Create(native::InputSystemCursorShape::SizeWestEast)?;
    element
        .cast::<native::IUIElementProtected>()?
        .SetProtectedCursor(&cursor)
}

/// A list key that changes with the theme. Buttons colored through resource overrides keep
/// their old colors when the overrides change with the theme, so they are rebuilt instead.
fn themed_key(index: usize) -> u64 {
    // Below bit 25, the palette (see `Palette::key`).
    (index as u64) << 25 | theme::current().key()
}

fn row(items: Vec<Item>) -> View {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(ITEM_SPACING)
        .keyed_children(
            items
                .into_iter()
                .enumerate()
                .map(|(index, item)| (themed_key(index), item.view))
                .collect::<Vec<_>>(),
        )
}

/// The "More" menu for the commands that do not fit, and the command behind each label.
/// Active commands are ticked, as the ribbon highlights them.
fn overflow_menu(items: Vec<Item>) -> (Vec<MenuItem>, Vec<(String, Command)>) {
    fn convert(
        entries: Vec<Entry>,
        menu: &mut Vec<MenuItem>,
        commands: &mut Vec<(String, Command)>,
    ) {
        for entry in entries {
            match entry {
                Entry::Command {
                    label,
                    command,
                    enabled,
                    active,
                } => {
                    let label = if active {
                        format!("\u{2713}  {label}")
                    } else {
                        label
                    };
                    let key = format!("more-{}", commands.len());
                    menu.push(if enabled {
                        MenuItem::item(key, label.clone())
                    } else {
                        MenuItem::disabled(key, label.clone())
                    });
                    commands.push((label, command));
                }
                Entry::Submenu { label, entries } => {
                    let mut items = Vec::new();
                    convert(entries, &mut items, commands);
                    menu.push(MenuItem::submenu(format!("more-{label}"), label, items));
                }
            }
        }
    }
    let mut menu = Vec::new();
    let mut commands = Vec::new();
    for (index, item) in items.into_iter().enumerate() {
        if item.separator {
            menu.push(MenuItem::separator(format!("more-separator-{index}")));
        } else {
            convert(item.menu, &mut menu, &mut commands);
        }
    }
    (menu, commands)
}

/// A divider between the groups of the status bar's buttons.
fn status_divider() -> Border {
    Border::new()
        .background(DIVIDER)
        .width(1.0)
        .height(20.0)
        .vertical_alignment(VerticalAlignment::Center)
}

fn separator() -> Item {
    Item {
        view: Border::new()
            .background(DIVIDER)
            .width(1.0)
            .height(24.0)
            .margin(Thickness::xy(6.0, 0.0))
            .vertical_alignment(VerticalAlignment::Center)
            .into(),
        width: 13.0,
        separator: true,
        menu: Vec::new(),
    }
}

/// An approximate rendered width of `text` in Segoe UI at `size` pixels.
fn text_width(text: &str, size: f64) -> f64 {
    text.chars().count() as f64 * size * 0.55
}

/// A Fluent icon (one of `icons`) at its own size, 20 pixels.
fn glyph(glyph: &str) -> View {
    FontIcon::new().glyph(glyph).into()
}

/// The Fluent icon font, beside the exe (`build.rs` puts it there), by its family name.
const ICON_FONT: &str = "ms-appx:///FluentSystemIcons-Regular.ttf#FluentSystemIcons-Regular";

/// Gives each `FontIcon` the Fluent icon font, as Reactor makes it (see
/// `windows_reactor::set_font_icon_setup`): `icons` are its glyphs.
pub fn icon_font(icon: &windows_core::IInspectable) {
    thread_local! {
        // One family for every icon on the window's thread.
        static FAMILY: Option<crate::winui::FontFamily> =
            crate::winui::FontFamily::CreateInstanceWithName(ICON_FONT)
                .inspect_err(|error| crate::log::log!("icon font: {error}"))
                .ok();
    }
    FAMILY.with(|family| {
        if let Some(family) = family
            && let Err(error) = windows_core::Interface::cast::<crate::winui::FontIcon>(icon)
                .and_then(|icon| icon.SetFontFamily(family))
        {
            crate::log::log!("icon font: {error}");
        }
    });
}

/// Turns off spell checking in a text box, and the correcting of what is typed that comes with
/// it. Reactor has no property for it, so the native box is reached.
fn leave_spelling_alone(
    context: &mut ViewContext<Editor>,
    key: &'static str,
    text_box: &ElementRef<TextBox>,
) {
    let text_box = text_box.clone();
    // Each time, as the box may be a new one.
    context.use_effect(key, std::time::Instant::now(), move || {
        _ = text_box.request_native_object(|result| {
            let done = result
                .map_err(|error| format!("{error:?}"))
                .and_then(|object| {
                    windows_core::Interface::cast::<crate::winui::ITextBox>(&object)
                        .and_then(|text_box| text_box.SetIsSpellCheckEnabled(false))
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = done {
                crate::log::log!("could not turn off spell checking: {error}");
            }
        });
        None
    });
}

fn caption(text: &str) -> View {
    TextBlock::new()
        .text(text)
        .foreground(MUTED)
        .text_wrapping(TextWrapping::Wrap)
        .vertical_alignment(VerticalAlignment::Center)
        .into()
}

fn active_resources() -> ResourceOverrides {
    let palette = theme::current();
    ResourceOverrides::new()
        .set("ButtonBackground", palette.active)
        .set("ButtonBackgroundPointerOver", palette.active)
        .set("ButtonBorderBrush", palette.active_border)
        .set("ButtonBorderBrushPointerOver", palette.active_border)
}

/// A button that sits on the title band: transparent, with the band's text color, and a lighter
/// or darker band color under the pointer. `foreground` overrides the text color.
fn band_resources(foreground: Option<Color>, hover: bool) -> ResourceOverrides {
    let palette = theme::current();
    let text = foreground.unwrap_or(palette.on_band);
    let (over, pressed) = if hover {
        (palette.band_hover, palette.band_pressed)
    } else {
        (Color::transparent(), Color::transparent())
    };
    ResourceOverrides::new()
        .set("ButtonBackground", Color::transparent())
        .set("ButtonBackgroundPointerOver", over)
        .set("ButtonBackgroundPressed", pressed)
        .set("ButtonBorderBrush", Color::transparent())
        .set("ButtonBorderBrushPointerOver", Color::transparent())
        .set("ButtonBorderBrushPressed", Color::transparent())
        .set("ButtonForeground", text)
        .set("ButtonForegroundPointerOver", text)
        .set("ButtonForegroundPressed", text)
}

/// Grid placement for finished views, which Reactor only offers on concrete controls.
trait Place {
    fn in_column(self, column: i32) -> View;
    fn in_row(self, row: i32) -> View;
}

impl Place for View {
    fn in_column(self, column: i32) -> View {
        Border::new().grid_column(column).content(self)
    }

    fn in_row(self, row: i32) -> View {
        Border::new().grid_row(row).content(self)
    }
}

/// A Fluent icon (one of `icons`), at a fixed size so it centers over a wider label instead
/// of stretching to it and drawing from the left.
fn fluent_icon(glyph: &str, size: f64) -> View {
    // The glyph is drawn at 20 pixels, a FontIcon's size; a Viewbox scales it to others.
    let icon = FontIcon::new().glyph(glyph).width(20.0).height(20.0);
    if size == 20.0 {
        return icon.into();
    }
    Viewbox::new()
        .width(size)
        .height(size)
        .slot(ViewboxSlot::Child, icon)
}

/// A ribbon icon at 20 pixels, part of it in the accent color if it has layers (`icon_layers`):
/// two glyphs of the icon font, one over the other. Greyed out, or in a contrast theme, whose
/// few colors have meanings of their own, both take the button's text color.
fn ribbon_icon(glyph: &str, enabled: bool) -> View {
    let Some((base, accent)) = icon_layers::layers(glyph) else {
        return fluent_icon(glyph, 20.0);
    };
    let color = (enabled && !theme::high_contrast()).then(|| theme::current().icon_accent());
    Grid::new()
        .width(20.0)
        .height(20.0)
        .children((
            FontIcon::new().glyph(base).width(20.0).height(20.0),
            FontIcon::new()
                .glyph(accent)
                .foreground_optional(color)
                .width(20.0)
                .height(20.0),
        ))
        .into()
}

impl Editor {
    /// The Document Editor's width, kept within its limits for the window's width.
    fn explorer_width(&self) -> f64 {
        navigation_width(self.navigation_width, self.window_width)
    }

    /// The Document Editor with a drag handle on its right edge, as in Word, to set its
    /// width.
    fn resizable_navigation(&self, context: &mut ViewContext<Self>) -> View {
        let dragging = self.resizing.is_some();
        let handle = Border::new()
            // A drawn background, even a clear one, is what makes the handle take the pointer.
            .background(if dragging {
                theme::current().band
            } else {
                Color::transparent()
            })
            .capture_pointer_on_press(true)
            .on_pointer_pressed(context.callback(Msg::SplitterPressed))
            .on_pointer_moved(context.callback(Msg::SplitterMoved))
            .on_pointer_released(context.callback(|_| Msg::SplitterReleased))
            .on_pointer_capture_lost(context.message(Msg::SplitterReleased));
        let handle = Grid::new()
            .element_ref(&self.splitter)
            .width(6.0)
            .horizontal_alignment(HorizontalAlignment::Right)
            .children((handle,));
        // The left-right arrows show over the handle. Reactor has no cursor property, so the
        // native element's (protected) cursor is set.
        let splitter = self.splitter.clone();
        context.use_effect("splitter-cursor", self.show_navigation, move || {
            _ = splitter.request_native_object(|result| {
                if let Err(error) = result
                    .map_err(|error| format!("{error:?}"))
                    .and_then(|object| resize_cursor(&object).map_err(|e| e.to_string()))
                {
                    crate::log::log!("could not set the resize cursor: {error}");
                }
            });
            None
        });
        Grid::new().children((self.navigation_pane(context), handle))
    }

    /// The Document Editor: Word's Navigation pane, with Headings, Find and Replace tabs.
    fn navigation_pane(&self, context: &mut ViewContext<Self>) -> View {
        let header = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                TextBlock::new()
                    .text("Document Editor")
                    .font_size(18.0)
                    .font_weight(FontWeight::SEMI_BOLD)
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(0),
                Button::new()
                    .style(ButtonStyle::Subtle)
                    .on_click(context.message(Msg::Command(Command::ToggleNavigation)))
                    .content(glyph(icons::DISMISS))
                    .tooltip("Close the Document Editor")
                    .in_column(1),
            ));
        // The tools as text tabs. The selected one is underlined across its whole label (the
        // SelectorBar's indicator is a short fixed-width pill). Tabs that do not fit the pane
        // move into a "More" menu at the end of the row, as the ribbon's commands do.
        const TABS: [(&str, ExplorerTab); 5] = [
            ("Navigation", ExplorerTab::Headings),
            ("Find", ExplorerTab::Find),
            ("Replace", ExplorerTab::Replace),
            ("Spelling", ExplorerTab::Spelling),
            ("Accessibility", ExplorerTab::Accessibility),
        ];
        let shown = tabs_that_fit(
            &TABS.map(|(label, _)| label),
            self.explorer_width() - 2.0 * PANE_PADDING,
        );
        let underline = |selected: bool| {
            Border::new()
                .height(3.0)
                .corner_radius(CornerRadius::uniform(1.5))
                .background(if selected {
                    Brush::Theme(ThemeBrush::Accent)
                } else {
                    Brush::from(Color::transparent())
                })
        };
        let row = StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(TAB_SPACING)
            .keyed_children(
                TABS[..shown]
                    .iter()
                    .map(|&(label, tab)| {
                        let selected = self.explorer_tab == tab;
                        let button = Button::new()
                            .style(ButtonStyle::Subtle)
                            .on_click(
                                context.message(Msg::ExplorerTab(Some(label.to_string()))),
                            )
                            .content(StackPanel::new().spacing(5.0).children((
                                TextBlock::new().text(label).font_size(14.0).foreground(
                                    if selected { ThemeBrush::PrimaryText } else { MUTED },
                                ),
                                underline(selected),
                            )));
                        (label, button)
                    })
                    .collect::<Vec<_>>(),
            );
        let hidden = &TABS[shown..];
        let overflowing = !hidden.is_empty();
        let selected_hidden = hidden.iter().any(|&(_, tab)| tab == self.explorer_tab);
        // Always there, shrunk to nothing when every tab fits: Reactor cannot add or remove a
        // view that carries a menu.
        let more = Button::new()
            .style(ButtonStyle::Subtle)
            .is_enabled(overflowing)
            .min_width(0.0)
            .width(if overflowing { MORE_TABS_WIDTH } else { 0.0 })
            .margin(Thickness::new(
                if overflowing { TAB_SPACING } else { 0.0 },
                0.0,
                0.0,
                0.0,
            ))
            // Reactor crashes on a tooltip around a view with a menu, so the content carries it.
            .content(
                StackPanel::new()
                    .spacing(5.0)
                    .children((fluent_icon(icons::MORE, 20.0), underline(selected_hidden)))
                    .tooltip("More tools"),
            )
            .menu(Menu::new(
                hidden.iter().map(|&(label, tab)| {
                    MenuItem::item(
                        label,
                        if tab == self.explorer_tab {
                            format!("\u{2713}  {label}")
                        } else {
                            label.to_string()
                        },
                    )
                }),
                context.callback(|label: String| {
                    Msg::ExplorerTab(Some(label.trim_start_matches(['\u{2713}', ' ']).to_string()))
                }),
            ));
        let tabs = Grid::new()
            .columns([GridLength::Auto, GridLength::Auto])
            .children((row.in_column(0), more.in_column(1)));
        // The search box serves Navigation, Find and Replace; the checks have nothing to type.
        let search: View = if matches!(
            self.explorer_tab,
            ExplorerTab::Spelling | ExplorerTab::Accessibility
        ) {
            View::empty()
        } else {
            TextBox::new()
                .element_ref(&self.search_box)
                .text(self.query.clone())
                .placeholder_text("Search in document")
                .on_text_changed(context.callback(Msg::Query))
                .into()
        };

        let body = match self.explorer_tab {
            ExplorerTab::Headings => self.headings_tab(context),
            ExplorerTab::Find => self.results(context),
            ExplorerTab::Replace => self.replace_tab(context),
            ExplorerTab::Spelling => self.spelling_tab(context),
            ExplorerTab::Accessibility => self.accessibility_tab(context),
        };

        let search_box = self.search_box.clone();
        context.use_effect("focus-search", self.focus_search, move || {
            _ = search_box.request_focus();
            None
        });

        Border::new()
            .border_brush(DIVIDER)
            .border_thickness(Thickness::new(0.0, 0.0, 1.0, 0.0))
            .padding(Thickness::xy(PANE_PADDING, 12.0))
            .content(
                Grid::new()
                    .rows([
                        GridLength::Auto,
                        GridLength::Auto,
                        GridLength::Auto,
                        GridLength::STAR,
                    ])
                    .row_spacing(10.0)
                    .children((
                        header.in_row(0),
                        tabs.in_row(1),
                        search.in_row(2),
                        body.in_row(3),
                    )),
            )
    }

    /// The Spelling tool: every misspelling in the page, each with its suggestions and what to
    /// do about it, like the spelling part of Word's Editor pane.
    fn spelling_tab(&self, context: &mut ViewContext<Self>) -> View {
        let count = self.spelling.len();
        let checking = self.spell_check.is_some();
        if checking && self.spelling_afresh {
            return StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .vertical_alignment(VerticalAlignment::Top)
                .children((
                    ProgressRing::new()
                        .is_indeterminate(true)
                        .is_active(true)
                        .width(24.0)
                        .height(24.0),
                    TextBlock::new()
                        .text("Checking spelling…")
                        .vertical_alignment(VerticalAlignment::Center),
                ));
        }
        if count == 0 {
            return notice(context, "No spelling issues found on this page.", None);
        }
        // Apply all waits for all the suggestions.
        let pending = self.spelling.iter().any(|issue| issue.pending);
        let fixable = !pending && self.spelling.iter().any(|i| !i.suggestions.is_empty());
        let summary = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
            .children((
                caption(&if count == 1 {
                    "1 spelling issue".to_string()
                } else {
                    format!("{count} spelling issues")
                })
                .in_column(0),
                // Always there, so that nothing moves when a check starts and ends.
                ProgressRing::new()
                    .is_indeterminate(true)
                    .is_active(checking)
                    .width(16.0)
                    .height(16.0)
                    .margin(Thickness::new(0.0, 0.0, 10.0, 0.0))
                    .vertical_alignment(VerticalAlignment::Center)
                    .grid_column(1),
                Button::new()
                    .style(ButtonStyle::Accent)
                    .is_enabled(fixable)
                    .on_click(context.message(Msg::SpellApplyAll))
                    .content("Apply all")
                    .tooltip("Change every misspelling to its chosen suggestion")
                    .in_column(2),
            ));
        // Only the rows on screen are built: a long page can have hundreds of misspellings.
        let mut same: HashMap<String, usize> = HashMap::new();
        for issue in self.spelling.iter() {
            *same.entry(issue.word.clone()).or_default() += 1;
        }
        let issues = Rc::clone(&self.spelling);
        let choices = self.spelling_choice.clone();
        // Less the pane's own border.
        let width = self.explorer_width() - 2.0 * PANE_PADDING - 2.0;
        let sender = context.sender();
        let list = ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(ItemsRepeater::new().virtual_source(VirtualSource::new(
                // The keys change with the theme and the number of rows.
                (count as u64) << 25 | theme::current().key(),
                count,
                themed_key,
                move |index| {
                    let issue = &issues[index];
                    let chosen = choices.get(&issue.start).copied().unwrap_or(0);
                    let same = same.get(&issue.word).copied().unwrap_or(1);
                    spelling_row(&sender, index, issue, chosen, same, width)
                },
            )));
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .row_spacing(10.0)
            .children((summary.in_row(0), list.in_row(1)))
    }

    /// The Accessibility tool: what in the page is hard to read with assistive technology, most
    /// serious first, like Word's Accessibility pane.
    fn accessibility_tab(&self, context: &mut ViewContext<Self>) -> View {
        let Some(issues) = &self.accessibility else {
            return StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(12.0)
                .vertical_alignment(VerticalAlignment::Top)
                .children((
                    ProgressRing::new()
                        .is_indeterminate(true)
                        .is_active(true)
                        .width(24.0)
                        .height(24.0),
                    TextBlock::new()
                        .text("Checking accessibility…")
                        .vertical_alignment(VerticalAlignment::Center),
                ));
        };
        if issues.is_empty() {
            return notice(
                context,
                "No accessibility issues found on this page. The check covers alt text, \
                 headings, links, tables, the title, and the text theme's colors.",
                None,
            );
        }
        let count = |severity| {
            issues
                .iter()
                .filter(|issue| issue.rule.severity() == severity)
                .count()
        };
        let summary: Vec<String> = [
            (Severity::Error, "error", "errors"),
            (Severity::Warning, "warning", "warnings"),
            (Severity::Tip, "tip", "tips"),
        ]
        .into_iter()
        .filter_map(|(severity, one, many)| match count(severity) {
            0 => None,
            1 => Some(format!("1 {one}")),
            n => Some(format!("{n} {many}")),
        })
        .collect();
        let header = Grid::new()
            .columns([GridLength::STAR, GridLength::Auto])
            .children((
                caption(&summary.join(", ")).in_column(0),
                Button::new()
                    .on_click(context.message(Msg::AccessibilityCheck))
                    .content("Check again")
                    .tooltip("Check the page again")
                    .in_column(1),
            ));
        let sender = context.sender();
        let rows: Vec<_> = issues
            .iter()
            .enumerate()
            .map(|(index, issue)| {
                let fixable = !matches!(issue.fix, Some(Fix::EditPicture(..)))
                    || self.mode == Mode::Visual;
                (themed_key(index), accessibility_row(&sender, index, issue, fixable))
            })
            .collect();
        let list = ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(StackPanel::new().spacing(8.0).keyed_children(rows));
        Grid::new()
            .rows([GridLength::Auto, GridLength::STAR])
            .row_spacing(10.0)
            .children((header.in_row(0), list.in_row(1)))
    }

    fn headings_tab(&self, context: &mut ViewContext<Self>) -> View {
        let entries = self.outline();
        if entries.is_empty() && self.mode == Mode::Source {
            return notice(
                context,
                "This page doesn't have any headings. To add one, start a line with # \
                 (## for Heading 2, and so on).",
                None,
            );
        }
        if entries.is_empty() {
            return notice(
                context,
                "This page doesn't have any headings. To add headings for creating an \
                 interactive outline, go to Home > Styles.",
                Some(("Show me how", Msg::ShowMeHow)),
            );
        }
        // The list's menu. An element that is already watched is left alone.
        let (list, hook) = (self.headings_list.clone(), Rc::clone(&self.headings_hook));
        let sender = context.sender();
        context.use_effect("headings-menu", std::time::Instant::now(), move || {
            _ = list.request_native_object(move |result| {
                let Ok(object) = result else { return };
                let mut hook = hook.borrow_mut();
                if hook.as_ref().is_some_and(|hook| hook.is_for(&object)) {
                    return;
                }
                match heading_menu::Hook::new(object, sender.clone()) {
                    Ok(watched) => *hook = Some(watched),
                    Err(error) => {
                        crate::log::log!("the headings' menu is unavailable: {error:?}");
                    }
                }
            });
            None
        });
        let selecting = !self.selected_headings.is_empty();
        ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(
                // Reactor has references to grids, not stack panels.
                Grid::new().element_ref(&self.headings_list).children((StackPanel::new()
                    .spacing(1.0)
                    .keyed_children(
                        self.visible_entries(&entries)
                            .into_iter()
                            .map(|(index, entry)| {
                                // While headings are selected, only they stand out.
                                let highlighted = if selecting {
                                    self.selected_headings.contains(index)
                                } else {
                                    entry.current
                                };
                                (
                                    themed_key(index),
                                    outline_row(
                                        context,
                                        index,
                                        entry,
                                        highlighted,
                                        self.collapsed.contains(&entry.key),
                                        self.options.heading_styles,
                                        self.explorer_width(),
                                    ),
                                )
                            })
                            .collect::<Vec<_>>(),
                    ),)),
            )
    }

    fn replace_tab(&self, context: &mut ViewContext<Self>) -> View {
        let has_matches = !self.matches.is_empty();
        Grid::new()
            .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
            .row_spacing(10.0)
            .children((
                TextBox::new()
                    .text(self.replacement.clone())
                    .placeholder_text("Replace with")
                    .on_text_changed(context.callback(Msg::Replacement))
                    .grid_row(0),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((
                        Button::new()
                            .is_enabled(has_matches)
                            .on_click(context.message(Msg::ReplaceOne))
                            .content("Replace"),
                        Button::new()
                            .style(ButtonStyle::Accent)
                            .is_enabled(has_matches)
                            .on_click(context.message(Msg::ReplaceAll))
                            .content("Replace all"),
                    ))
                    .in_row(1),
                self.results(context).in_row(2),
            ))
    }

    /// Search options, the result count with previous/next, and the list of results.
    fn results(&self, context: &mut ViewContext<Self>) -> View {
        // Side by side when they fit the pane, one above the other when it is narrow.
        let side_by_side = self.explorer_width() - 2.0 * PANE_PADDING >= 290.0;
        let options = StackPanel::new()
            .orientation(if side_by_side {
                Orientation::Horizontal
            } else {
                Orientation::Vertical
            })
            .spacing(16.0)
            .children((
                CheckBox::new()
                    .is_checked(self.match_case)
                    .on_is_checked_changed(context.callback(Msg::MatchCase))
                    .content("Match case"),
                CheckBox::new()
                    .is_checked(self.whole_words)
                    .on_is_checked_changed(context.callback(Msg::WholeWords))
                    .content("Whole words"),
            ));
        let count = self.matches.len();
        let summary: View = if self.query.is_empty() {
            caption(
                "Type in the box above to search this page. Put text in \"quotes\" to find exactly \
                 that, or end it with * to find words that start with it.",
            )
        } else if count == 0 {
            caption("No results")
        } else {
            let label = match self.current_match {
                Some(index) => format!("Result {} of {count}", index + 1),
                None if count == 1 => "1 result".to_string(),
                None => format!("{count} results"),
            };
            Grid::new()
                .columns([GridLength::STAR, GridLength::Auto, GridLength::Auto])
                .children((
                    caption(&label).in_column(0),
                    Button::new()
                        .style(ButtonStyle::Subtle)
                        .on_click(context.message(Msg::PreviousMatch))
                        .content(glyph(icons::CHEVRON_UP))
                        .tooltip("Previous result")
                        .in_column(1),
                    Button::new()
                        .style(ButtonStyle::Subtle)
                        .on_click(context.message(Msg::NextMatch))
                        .content(glyph(icons::CHEVRON_DOWN))
                        .tooltip("Next result")
                        .in_column(2),
                ))
        };
        // Only the rows on screen are built: a long page can have thousands of results.
        let matches = Rc::clone(&self.matches);
        let current = self.current_match;
        // Less the pane's own border.
        let width = self.explorer_width() - 2.0 * PANE_PADDING - 2.0;
        let sender = context.sender();
        let list = ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .content(ItemsRepeater::new().virtual_source(VirtualSource::new(
                // The keys change with the theme and the number of rows.
                (count as u64) << 25 | theme::current().key(),
                count,
                themed_key,
                move |index| {
                    result_row(&sender, index, &matches[index], current == Some(index), width)
                },
            )));
        Grid::new()
            .rows([GridLength::Auto, GridLength::Auto, GridLength::STAR])
            .row_spacing(8.0)
            .children((options.in_row(0), summary.in_row(1), list.in_row(2)))
    }

    /// The entries not hidden under a collapsed heading, with their index in the outline.
    pub(super) fn visible_entries<'a>(&self, entries: &'a [OutlineEntry]) -> Vec<(usize, &'a OutlineEntry)> {
        let mut visible = Vec::new();
        let mut hidden_below: Option<u8> = None;
        for (index, entry) in entries.iter().enumerate() {
            if let Some(level) = hidden_below {
                if entry.heading.level > level {
                    continue;
                }
                hidden_below = None;
            }
            if entry.has_children && self.collapsed.contains(&entry.key) {
                hidden_below = Some(entry.heading.level);
            }
            visible.push((index, entry));
        }
        visible
    }
}

/// One misspelling: the word in context (click to go to it), its suggestions (click to
/// pick one), and Change, Change all, Ignore and Ignore all.
/// An accessibility issue: how serious, what is wrong, where (a click goes there), why it
/// matters and how to fix it, and a command that fixes it when there is one. `fixable`: its
/// command can be used in the current view.
fn accessibility_row(
    sender: &LocalSender<Msg>,
    index: usize,
    issue: &accessibility::Issue,
    fixable: bool,
) -> View {
    let dark = theme::current().dark;
    let severity = issue.rule.severity();
    // Windows' status colors, which read on the pane in either theme. The word says it too.
    let color = match (severity, dark) {
        (Severity::Error, false) => Color::rgb(0xC4, 0x2B, 0x1C),
        (Severity::Error, true) => Color::rgb(0xFF, 0x99, 0xA4),
        (Severity::Warning, false) => Color::rgb(0x9D, 0x5D, 0x00),
        (Severity::Warning, true) => Color::rgb(0xFC, 0xE1, 0x00),
        (Severity::Tip, false) => Color::rgb(0x00, 0x5F, 0xB8),
        (Severity::Tip, true) => Color::rgb(0x99, 0xEB, 0xFF),
    };
    let title = StackPanel::new().spacing(2.0).children((
        TextBlock::new()
            .text(severity.name())
            .font_size(12.0)
            .font_weight(FontWeight::SEMI_BOLD)
            .foreground(Brush::from(color)),
        TextBlock::new()
            .text(issue.rule.title())
            .font_weight(FontWeight::SEMI_BOLD)
            .text_wrapping(TextWrapping::Wrap),
    ));
    let detail = TextBlock::new()
        .text(issue.detail.clone())
        .text_wrapping(TextWrapping::Wrap);
    let detail: View = if issue.place.is_some() {
        Button::new()
            .style(ButtonStyle::Subtle)
            .on_click(sender.message(Msg::AccessibilityGoTo(index)))
            .horizontal_alignment(HorizontalAlignment::Stretch)
            .horizontal_content_alignment(HorizontalAlignment::Left)
            .content(detail)
            .tooltip("Go to it in the page")
    } else {
        detail.into()
    };
    let fix: View = match &issue.fix {
        Some(fix) if fixable => Button::new()
            .style(ButtonStyle::TextLink)
            .on_click(sender.message(Msg::AccessibilityFix(index)))
            .content(fix.label()),
        _ => View::empty(),
    };
    Border::new()
        .border_brush(DIVIDER)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .padding(Thickness::uniform(8.0))
        .content(StackPanel::new().spacing(6.0).children((
            title,
            detail,
            caption(issue.rule.advice()),
            fix,
        )))
}

fn spelling_row(
    sender: &LocalSender<Msg>,
    index: usize,
    issue: &spelling::Issue,
    chosen: usize,
    same: usize,
    width: f64,
) -> View {
    let snippet = RichText::single_paragraph([
        RichTextInline::Run(RichTextRun::plain(issue.before.clone())),
        RichTextInline::Run(RichTextRun {
            text: issue.word.clone(),
            is_bold: true,
            is_italic: false,
        }),
        RichTextInline::Run(RichTextRun::plain(issue.after.clone())),
    ]);
    let context_button = Button::new()
        .style(ButtonStyle::Subtle)
        .on_click(sender.message(Msg::SpellGoTo(index)))
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Left)
        .content(
            RichTextBlock::new()
                .paragraphs(snippet)
                // Selectable text would take the click from the button.
                .is_text_selection_enabled(false)
                .text_wrapping(TextWrapping::Wrap),
        )
        .tooltip("Go to this word");
    let suggestions: View = if issue.pending {
        caption("Finding suggestions…")
    } else if issue.suggestions.is_empty() {
        caption("No suggestions")
    } else {
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .keyed_children(
                issue
                    .suggestions
                    .iter()
                    .enumerate()
                    .map(|(choice, suggestion)| {
                        let picked = choice == chosen;
                        let button = Button::new()
                            .on_click(sender.message(Msg::SpellChoose(index, choice)));
                        let button = if picked {
                            button.resource_overrides(active_resources())
                        } else {
                            button
                        };
                        // Keyed by whether it is picked: a button keeps its old colors
                        // when its resource overrides change.
                        (
                            (choice as u64) << 1 | u64::from(picked),
                            button.content(suggestion.clone()),
                        )
                    })
                    .collect::<Vec<_>>(),
            )
    };
    let fixable = !issue.pending && !issue.suggestions.is_empty();
    let link = |text: String, message: Msg, enabled: bool| {
        Button::new()
            .style(ButtonStyle::TextLink)
            .is_enabled(enabled)
            .on_click(sender.message(message))
            .content(text)
    };
    let actions = StackPanel::new().spacing(2.0).children((
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .children((
                link("Change".into(), Msg::SpellChange(index), fixable),
                link(
                    format!("Change all ({same})"),
                    Msg::SpellChangeAll(index),
                    fixable && same > 1,
                ),
            )),
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(4.0)
            .children((
                link("Ignore".into(), Msg::SpellIgnore(index), true),
                link(
                    "Ignore all".into(),
                    Msg::SpellIgnoreAll(index),
                    true,
                ),
            )),
    ));
    // The rows are in an ItemsRepeater, which neither stretches them nor puts room between them.
    Border::new()
        .width(width)
        .margin(Thickness::new(0.0, 0.0, 0.0, 8.0))
        .border_brush(DIVIDER)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .padding(Thickness::uniform(8.0))
        .content(StackPanel::new().spacing(8.0).children((
            context_button,
            suggestions,
            actions,
        )))
}

/// One heading in the Navigation pane: an expand/collapse chevron when it has subheadings, and
/// the heading text, indented by level.
fn outline_row(
    context: &mut ViewContext<Editor>,
    index: usize,
    entry: &OutlineEntry,
    highlighted: bool,
    collapsed: bool,
    show_style: bool,
    pane_width: f64,
) -> View {
    const INDENT: f64 = 14.0;
    let indent = f64::from(entry.heading.level.saturating_sub(1)) * INDENT;
    let chevron: View = if entry.has_children {
        // A button's padding is wider than this column, so the triangle is a clickable Border.
        let key = entry.key.clone();
        Border::new()
            .background(Color::transparent())
            .on_pointer_pressed(context.callback(move |_| Msg::ToggleOutline(key.clone())))
            .content(
                TextBlock::new()
                    .text(if collapsed { "\u{25B8}" } else { "\u{25BE}" })
                    .font_size(14.0)
                    .foreground(MUTED)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .vertical_alignment(VerticalAlignment::Center),
            )
            .tooltip(if collapsed { "Expand" } else { "Collapse" })
    } else {
        View::empty()
    };
    let text = if entry.heading.text.is_empty() {
        "(Empty heading)".to_string()
    } else {
        entry.heading.text.clone()
    };
    let label = TextBlock::new()
        .text(text.clone())
        .text_trimming(TextTrimming::CharacterEllipsis)
        .max_lines(1);
    let label = if entry.current {
        label.font_weight(FontWeight::SEMI_BOLD)
    } else {
        label
    };
    // Settings › Options: the heading's style after its name, such as (H2), in grey. The name
    // is capped so the style stays in view right after it when the name is cut short.
    let label: View = if show_style {
        let style = format!("({})", heading_abbreviation(entry.heading.level));
        // The pane's padding, the indent and chevron columns, and the button's own padding.
        let room = pane_width - 2.0 * PANE_PADDING - indent - 24.0 - 24.0;
        let name_room = (room - text_width(&style, 14.0) - 6.0).max(24.0);
        StackPanel::new()
            .orientation(Orientation::Horizontal)
            .spacing(6.0)
            .children((
                label.max_width(name_room),
                TextBlock::new().text(style).foreground(MUTED).max_lines(1),
            ))
    } else {
        label.into()
    };
    let button = Button::new()
        .on_click(context.message(Msg::HeadingClicked(index)))
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Left);
    let button = if highlighted {
        button.resource_overrides(active_resources())
    } else {
        button.style(ButtonStyle::Subtle)
    };
    Grid::new()
        .columns([
            GridLength::Pixel(indent),
            GridLength::Pixel(24.0),
            GridLength::STAR,
        ])
        .children((
            chevron.in_column(1),
            button.content(label).tooltip(&text).in_column(2),
        ))
}

/// A search result: the match in bold with the text around it, like Word's results list.
fn result_row(
    sender: &LocalSender<Msg>,
    index: usize,
    found: &SearchMatch,
    current: bool,
    width: f64,
) -> View {
    let snippet = RichText::single_paragraph([
        RichTextInline::Run(RichTextRun::plain(found.before.clone())),
        RichTextInline::Run(RichTextRun {
            text: found.text.clone(),
            is_bold: true,
            is_italic: false,
        }),
        RichTextInline::Run(RichTextRun::plain(found.after.clone())),
    ]);
    let button = Button::new()
        .style(ButtonStyle::Subtle)
        .on_click(sender.message(Msg::GoToMatch(index)))
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Left)
        .content(
            RichTextBlock::new()
                .paragraphs(snippet)
                // Selectable text would take the click from the result button.
                .is_text_selection_enabled(false)
                .text_wrapping(TextWrapping::Wrap),
        );
    let palette = theme::current();
    let (fill, stroke) = if current {
        (palette.active, palette.active_border)
    } else {
        (Color::transparent(), Color::transparent())
    };
    // The current result's color is on a border behind its button: a button keeps the colors it
    // was made with, so every move to another result would rebuild two rows. The rows are in an
    // ItemsRepeater, which neither stretches them nor puts room between them.
    Border::new()
        .width(width)
        .margin(Thickness::new(0.0, 0.0, 0.0, 2.0))
        .background(fill)
        .border_brush(stroke)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(4.0))
        .content(button)
}

/// The title bar's badge for unsaved changes, as SharePoint's column formatting draws a yellow
/// pill, with round ends (here 18 pixels high, to suit the title bar), dark gold on pale gold (its GoldFont and BgGold), in
/// light and dark themes alike.
fn unsaved_badge() -> View {
    title_pill(
        "Unsaved",
        Color::rgb(0x8F, 0x62, 0x00),
        Color::rgb(0xFF, 0xEB, 0xC0),
    )
}

/// The title bar's tag just after a save: the unsaved badge's pill, dark green on pale green.
fn saved_tag() -> View {
    title_pill(
        "Saved",
        Color::rgb(0x0B, 0x6A, 0x0B),
        Color::rgb(0xCA, 0xF0, 0xCC),
    )
}

/// A pill after the document's name in the title bar.
fn title_pill(text: &'static str, color: Color, fill: Color) -> View {
    Border::new()
        .height(18.0)
        .margin(Thickness::new(8.0, 0.0, 0.0, 0.0))
        .padding(Thickness::xy(8.0, 0.0))
        .corner_radius(CornerRadius::uniform(9.0))
        .background(fill)
        .content(
            TextBlock::new()
                .text(text)
                .foreground(color)
                .font_size(12.0)
                .vertical_alignment(VerticalAlignment::Center),
        )
}

/// A heading's text, for a list or a sentence.
fn heading_label(text: &str) -> &str {
    if text.trim().is_empty() { "(No text)" } else { text }
}

/// A bordered message card, like Word's "This document doesn't have any headings" card.
fn notice(context: &mut ViewContext<Editor>, text: &str, action: Option<(&str, Msg)>) -> View {
    let link = match action {
        Some((label, message)) => Button::new()
            .style(ButtonStyle::TextLink)
            .on_click(context.message(message))
            .content(label.to_string()),
        None => View::empty(),
    };
    Border::new()
        .border_brush(DIVIDER)
        .border_thickness(Thickness::uniform(1.0))
        .corner_radius(CornerRadius::uniform(6.0))
        .padding(Thickness::uniform(12.0))
        .vertical_alignment(VerticalAlignment::Top)
        .content(
            StackPanel::new()
                .spacing(6.0)
                .children((caption(text), link)),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(width: f64) -> Item {
        Item::new(View::empty(), width, Vec::new())
    }

    #[test]
    fn commands_that_do_not_fit_move_to_the_more_menu() {
        let items = || vec![tool(100.0), separator(), tool(100.0), tool(100.0)];
        let (shown, hidden) = fit(items(), 1000.0);
        assert_eq!((shown.len(), hidden.len()), (4, 0));

        // Room for one command beside the More button: the separator after it is dropped,
        // and the overflow does not start with one either.
        let (shown, hidden) = fit(items(), 100.0 + ITEM_SPACING + MORE_WIDTH + 20.0);
        assert_eq!(shown.len(), 1);
        assert_eq!(hidden.len(), 2);
        assert!(hidden.iter().all(|item| !item.separator));
    }
}

#[cfg(test)]
mod navigation_tests {
    use super::*;

    #[test]
    fn the_document_explorer_stays_within_its_limits() {
        assert_eq!(navigation_width(100.0, 1600.0), NAVIGATION_MIN);
        assert_eq!(navigation_width(350.0, 1600.0), 350.0);
        assert_eq!(navigation_width(2000.0, 1600.0), NAVIGATION_MAX);
        // A narrow window keeps room for the page.
        assert_eq!(navigation_width(600.0, 800.0), 800.0 - PAGE_MIN_ROOM);
    }
}

/// Room around the Document Editor's contents, the same on both sides.
const PANE_PADDING: f64 = 16.0;
const TAB_SPACING: f64 = 2.0;
const MORE_TABS_WIDTH: f64 = 44.0;

/// How many of the Document Editor's tabs fit in `room` pixels, keeping room for the "More"
/// button when some do not. Widths are estimated from the labels (14px Segoe UI, plus the
/// button's padding), as the pane cannot measure them before laying them out.
fn tabs_that_fit(labels: &[&str], room: f64) -> usize {
    let width = |label: &str| label.chars().count() as f64 * 6.6 + 22.0 + TAB_SPACING;
    if labels.iter().map(|label| width(label)).sum::<f64>() <= room {
        return labels.len();
    }
    let mut used = MORE_TABS_WIDTH + TAB_SPACING;
    labels
        .iter()
        .take_while(|label| {
            used += width(label);
            used <= room
        })
        .count()
}

#[cfg(test)]
mod pane_tests {
    use super::*;

    #[test]
    fn tabs_move_into_the_more_menu_when_the_pane_narrows() {
        let labels = ["Navigation", "Find", "Replace", "Spelling"];
        assert_eq!(tabs_that_fit(&labels, 400.0), 4);
        assert_eq!(tabs_that_fit(&labels, 260.0), 3);
        assert_eq!(tabs_that_fit(&labels, 120.0), 0);
    }
}

/// A heading style's short name for the Navigation pane: Heading 2 is "H2".
fn heading_abbreviation(level: u8) -> String {
    format!("H{level}")
}

/// A margin that moves a view right and down without changing the room it takes.
fn moved(right: f64, down: f64) -> Thickness {
    Thickness::new(right, down, -right, -down)
}

/// The Share button's tooltip while it is greyed out.
const SHARE_UNAVAILABLE: &str = "Share is only available for files stored in SharePoint or \
                                 OneDrive. Save this file in a folder that OneDrive syncs to share \
                                 it.";

/// The selected tab's accent underline: its height.
const UNDERLINE_HEIGHT: f64 = 3.0;
/// How far the underline slides in from the side (see `ContentThemeTransition`).
const UNDERLINE_SLIDE: f64 = 24.0;

/// Where the underline sits over its tab's button: under the label, inside the button's
/// padding (11 at the sides, 6 below) and its 1-pixel border.
fn underline_margin() -> Thickness {
    Thickness::new(12.0, 0.0, 12.0, 7.0)
}

/// A title band tab's name, at the button's default (WinUI) size, with room under it for the
/// underline, which is drawn over the button so it can slide between tabs.
/// A tab's name; a contextual tab's (Table Layout) in the accent color.
fn tab_label(text: &str, contextual: bool) -> View {
    let name = TextBlock::new().text(text);
    StackPanel::new()
        .spacing(3.0)
        .children((
            if contextual {
                name.foreground(Brush::Theme(ThemeBrush::AccentText))
            } else {
                name
            },
            Border::new().height(UNDERLINE_HEIGHT),
        ))
}

/// What an export made, and what to know about it.
/// What to know about a Word document just imported: that its page is not saved yet, and the
/// notes.
fn imported_text(source: &std::path::Path, notes: &[String]) -> String {
    let name = source.file_name().unwrap_or_default().to_string_lossy();
    let mut text = format!("{name} is a new page now, not saved yet.");
    for note in notes {
        text += "

• ";
        text += note;
    }
    text
}

/// A dialog's check box not to show it again: its first field, "1" if so.
fn dont_show_again(fields: &[String], context: &mut ViewContext<Editor>) -> View {
    CheckBox::new()
        .is_checked(fields.first().is_some_and(|field| field == "1"))
        .on_is_checked_changed(
            context.callback(|on: bool| Msg::DialogField(0, if on { "1" } else { "" }.into())),
        )
        .content("Don't show this message again")
}

/// The update dialog: what happens, what the release says about itself, and a link to it.
fn update_dialog_content(update: &crate::update::Update) -> View {
    let what = TextBlock::new()
        .text(format!(
            "Version {} has been downloaded (you have {APP_VERSION}). {}",
            update.version,
            if crate::update::is_scheduled(update.version) {
                "It will be installed when you close the app. You can also restart now: if this \
                 window has unsaved changes, you are asked about them first."
            } else {
                "Restart now to update, or keep working and the app can update itself when you \
                 close it. If this window has unsaved changes, you are asked about them first."
            }
        ))
        .text_wrapping(TextWrapping::Wrap);
    let notes = match &update.notes {
        Some(notes) => ScrollViewer::new()
            .vertical_scroll_bar_visibility(ScrollBarVisibility::Auto)
            .max_height(280.0)
            // Room for the scroll bar, which would be over the text.
            .content(Border::new().padding(Thickness::new(0.0, 0.0, 16.0, 0.0)).content(
                release_notes::view(notes),
            )),
        None => View::empty(),
    };
    let link = match HyperlinkButton::new().navigate_uri(update.page.as_str()) {
        // Lined up with the text above.
        Ok(button) => button
            .margin(Thickness::new(-11.0, 0.0, 0.0, 0.0))
            .content("View the release on GitHub")
            .into(),
        Err(_) => View::empty(),
    };
    StackPanel::new()
        .spacing(12.0)
        .width(420.0)
        .children((what, notes, link))
        .into()
}

fn exported_text(path: &std::path::Path, notes: &[String]) -> String {
    let mut text = path.display().to_string();
    for note in notes {
        text += "\n\n• ";
        text += note;
    }
    text
}
