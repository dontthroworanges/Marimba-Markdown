//! The ribbon's commands, laid out on one line or as the Classic ribbon.
//!
//! Each tab is described once, as named groups of commands, and drawn in either layout, as in
//! Word for the web: the single-line ribbon puts every command in one row of small buttons; the
//! Classic ribbon shows the groups side by side, with larger buttons and each group's name
//! underneath. In both, commands that do not fit the window move to the "More" (…) menu.

use super::*;

/// The height of a Classic ribbon group above its name: two rows of small buttons.
const CLASSIC_HEIGHT: f64 = 72.0;
/// The chevron that switches the layout, with its margin.
pub(super) const CHEVRON_WIDTH: f64 = 48.0;

/// A command's icon: a Fluent icon font glyph, drawn at 20 pixels (see `icons`), kept as a
/// description so it can be drawn in either layout.
#[derive(Clone, Copy)]
enum Icon {
    Glyph(&'static str),
    /// Its work is under way.
    Busy,
}

impl Icon {
    /// The icon, for a button that is `enabled` or not: a greyed-out button's is all grey.
    fn view(self, enabled: bool) -> View {
        match self {
            Self::Glyph(glyph) => ribbon_icon(glyph, enabled),
            Self::Busy => ProgressRing::new()
                .is_indeterminate(true)
                .is_active(true)
                .width(20.0)
                .height(20.0)
                .into(),
        }
    }
}

/// A ribbon button.
struct Tool {
    icon: Icon,
    /// The name under a large button, beside a stacked one, and in the "More" menu.
    label: &'static str,
    tip: &'static str,
    active: bool,
    enabled: bool,
    command: Command,
    /// Whether the single-line ribbon shows the label beside the icon.
    labeled: bool,
}

impl Tool {
    fn new(icon: Icon, label: &'static str, tip: &'static str, command: Command) -> Self {
        Self {
            icon,
            label,
            tip,
            active: false,
            enabled: true,
            command,
            labeled: false,
        }
    }

    fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn labeled(mut self) -> Self {
        self.labeled = true;
        self
    }

    fn entry(&self) -> Entry {
        Entry::command(self.label, self.command, self.enabled, self.active)
    }
}

enum Control {
    Tool(Tool),
    /// A control drawn the same way in both layouts, such as a drop-down box.
    Custom(Item),
    /// A button drawn for the layout already, such as one with a menu.
    Button(Item),
}

/// How a group arranges its buttons in the Classic ribbon.
enum Shape {
    /// Large buttons, icon above name.
    Large,
    /// Small icon buttons in two rows.
    Rows,
    /// Small buttons with names, one under the other.
    Stack,
    /// The first control large, the others small with names, stacked beside it: WordPad's
    /// Clipboard.
    LargeAndStack,
}

struct Group {
    name: &'static str,
    shape: Shape,
    controls: Vec<Control>,
}

impl Group {
    fn new(name: &'static str, shape: Shape, controls: Vec<Control>) -> Self {
        Self {
            name,
            shape,
            controls,
        }
    }
}

fn tools(tools: impl IntoIterator<Item = Tool>) -> Vec<Control> {
    tools.into_iter().map(Control::Tool).collect()
}

impl Editor {
    /// The selected tab's commands, laid out for the chosen ribbon layout.
    pub(super) fn ribbon_items(&self, context: &mut ViewContext<Self>) -> Vec<Item> {
        let groups = match self.tab {
            Tab::File => self.file_groups(context),
            Tab::Home => self.home_groups(context),
            Tab::Insert => self.insert_groups(),
            Tab::Review => self.review_groups(),
            Tab::View => self.view_groups(context),
            Tab::Help => help_groups(),
            Tab::TableLayout => self.table_layout_groups(context),
            Tab::Link => self.link_groups(),
            Tab::Diagram => self.diagram_groups(context),
            Tab::Image => self.image_groups(context),
        };
        match self.ribbon_layout {
            RibbonLayout::SingleLine => single_line(context, groups),
            RibbonLayout::Classic => classic(context, groups),
        }
    }

    /// The chevron at the end of the ribbon and its menu: Classic or single-line ribbon.
    pub(super) fn layout_chevron(&self, context: &mut ViewContext<Self>) -> View {
        let check = |layout: RibbonLayout, name: &str| {
            if self.ribbon_layout == layout {
                format!("\u{2713}  {name}")
            } else {
                name.to_string()
            }
        };
        Button::new()
            .style(ButtonStyle::Subtle)
            // Room for the icon inside the button's own padding (11 pixels each side).
            .width(40.0)
            .height(32.0)
            .margin(Thickness::new(8.0, 0.0, 0.0, 0.0))
            .vertical_alignment(VerticalAlignment::Bottom)
            // Reactor crashes on a tooltip around a view with a menu, so the icon carries it.
            // A Viewbox draws the icon small; Reactor's FontIcon has no font size.
            .content(
                Viewbox::new()
                    .width(14.0)
                    .height(14.0)
                    // Up when the ribbon is expanded, as a hint that it can collapse.
                    .slot(
                        ViewboxSlot::Child,
                        glyph(match self.ribbon_layout {
                            RibbonLayout::Classic => icons::CHEVRON_UP,
                            RibbonLayout::SingleLine => icons::CHEVRON_DOWN,
                        }),
                    )
                    .tooltip("Ribbon layout"),
            )
            .menu(Menu::new(
                [
                    MenuItem::item("classic", check(RibbonLayout::Classic, RIBBON_LAYOUTS[0].0)),
                    MenuItem::item(
                        "single-line",
                        check(RibbonLayout::SingleLine, RIBBON_LAYOUTS[1].0),
                    ),
                ],
                context.callback(Msg::RibbonLayout),
            ))
    }

    /// The File tab: new, open and save, as Word for the web's File tab offers them.
    fn file_groups(&self, context: &mut ViewContext<Self>) -> Vec<Group> {
        let recent = self.recent_button(context);
        let export = self.export_button(context);
        let open = self.open_button(context);
        let online = self.online_button(context);
        vec![
            Group::new(
                "File",
                Shape::Large,
                vec![
                    Control::Tool(
                        Tool::new(
                            Icon::Glyph(icons::NEW_PAGE),
                            "New Document",
                            "Start a new document in its own window (Ctrl+N)",
                            Command::New,
                        )
                        .labeled(),
                    ),
                    Control::Button(open),
                    Control::Button(recent),
                    // Only a page saved to a file has a name to change, and not OneDrive's temporary
                    // copy of one: its name is SharePoint's to change.
                    Control::Tool(
                        Tool::new(
                            Icon::Glyph(icons::RENAME),
                            "Rename…",
                            "Rename the open file",
                            Command::Rename,
                        )
                        .enabled(self.can_rename())
                        .labeled(),
                    ),
                ],
            ),
            Group::new(
                "Save",
                Shape::Large,
                tools([
                    // Greyed out while the file on disk already matches the page.
                    Tool::new(Icon::Glyph(icons::SAVE), "Save", "Save (Ctrl+S)", Command::Save)
                        .enabled(self.dirty)
                        .labeled(),
                    Tool::new(
                        Icon::Glyph(icons::SAVE_AS),
                        "Save As…",
                        "Save to a new file (Ctrl+Shift+S)",
                        Command::SaveAs,
                    )
                    .labeled(),
                ]),
            ),
            Group::new(
                "Import & Export",
                Shape::Large,
                vec![
                    Control::Tool(
                        Tool::new(
                            Icon::Glyph(icons::IMPORT),
                            if self.importing.is_none() { "Import" } else { "Importing…" },
                            "Open a Word document (.docx) as a new page",
                            Command::Import,
                        )
                        .enabled(self.importing.is_none())
                        .labeled(),
                    ),
                    Control::Button(export),
                ],
            ),
            Group::new("Online", Shape::Large, vec![Control::Button(online)]),
            Group::new(
                "Properties",
                Shape::Large,
                tools([Tool::new(
                    Icon::Glyph(icons::PROPERTIES),
                    "Document Properties",
                    "The document's properties, its dictionary, and its file's details",
                    Command::Properties,
                )
                .labeled()]),
            ),
        ]
    }

    /// Open recent, beside Open: a list of the files opened or saved lately, as a menu looks.
    /// Each row shows an X at its right while the pointer is over it, to take that file off the
    /// list. A flyout rather than a menu: a menu's items cannot hold a button.
    fn recent_button(&self, context: &mut ViewContext<Self>) -> Item {
        let label = "Open Recent";
        // No tooltips in or on a flyout (Reactor refuses them there): the button's is set
        // natively (`RECENT_TIP`, see `hook_recent_button`).
        let (button, width) = self.dropdown_button(
            Button::new()
                .element_ref(&self.recent_button)
                .on_click(context.message(Msg::RecentOpened)),
            Icon::Glyph(icons::RECENT),
            label,
            None,
            true,
        );
        let button = button.flyout_with(
                Flyout::rich(self.recent_list(context))
                    .placement(FlyoutPlacement::BottomEdgeAlignedLeft),
            );
        // In the "More" menu: the files and Clear list, as a menu.
        let mut entries: Vec<Entry> = self
            .recent
            .iter()
            .enumerate()
            .map(|(index, path)| {
                Entry::command(
                    &recent::label(index, path),
                    Command::OpenRecent(index),
                    true,
                    false,
                )
            })
            .collect();
        entries.push(Entry::command(
            CLEAR_RECENT,
            Command::ClearRecent,
            !self.recent.is_empty(),
            false,
        ));
        Item::new(
            // In a container of its own, so switching tabs replaces it whole, with its list.
            Border::new().content(button),
            width,
            vec![Entry::Submenu {
                label: label.to_string(),
                entries,
            }],
        )
    }

    /// Open recent's list: a row for each file, then Clear list.
    fn recent_list(&self, context: &mut ViewContext<Self>) -> View {
        // As in SharePoint Search Explorer's recent queries: the row is one highlight, with a
        // small X at its right end (24 pixels square; its padding is taken off natively).
        const REMOVE_SIZE: f64 = 24.0;
        let mut rows: Vec<(String, View)> = Vec::new();
        for (index, path) in self.recent.iter().enumerate() {
            let name = TextBlock::new()
                .text(recent::label(index, path))
                .text_trimming(TextTrimming::CharacterEllipsis)
                .max_lines(1)
                .vertical_alignment(VerticalAlignment::Center)
                .grid_column(0);
            // The X: in every row, so it is mounted, and its padding gone, before it shows; seen
            // and clickable only while the pointer is over the row. A button in the row's
            // button: a click on it is its own, and opens nothing.
            let hovered = self.recent_hover == Some(index);
            let mut remove = Button::new().style(ButtonStyle::Subtle);
            if let Some((reference, _)) = self.recent_removes.get(index) {
                remove = remove.element_ref(reference);
            }
            let remove = remove
                .width(REMOVE_SIZE)
                .height(REMOVE_SIZE)
                .min_width(0.0)
                .min_height(0.0)
                .vertical_alignment(VerticalAlignment::Center)
                .opacity(if hovered { 1.0 } else { 0.0 })
                .is_enabled(hovered)
                .automation_name(format!("Remove {} from the list", recent::label(index, path)))
                .on_click(context.message(Msg::Command(Command::RemoveRecent(index))))
                .grid_column(1)
                .content(fluent_icon(icons::DISMISS, 12.0));
            let open = Button::new()
                .style(ButtonStyle::Subtle)
                .horizontal_alignment(HorizontalAlignment::Stretch)
                .horizontal_content_alignment(HorizontalAlignment::Stretch)
                .on_click(context.message(Msg::RecentChosen(Command::OpenRecent(index))))
                .content(
                    Grid::new()
                        .columns([GridLength::STAR, GridLength::Pixel(REMOVE_SIZE)])
                        .column_spacing(8.0)
                        .children((name, remove)),
                );
            let row = Border::new()
                // A fill, even a clear one, so the row has the pointer wherever it is in it.
                .background(Color {
                    a: 0,
                    r: 0,
                    g: 0,
                    b: 0,
                })
                .on_pointer_entered(context.callback(move |_| Msg::RecentHover(index)))
                .on_pointer_exited(context.callback(move |_| Msg::RecentLeft(index)))
                .content(open);
            rows.push((format!("{index}-{}", path.display()), row.into()));
        }
        if rows.is_empty() {
            // A row in the same panel, not a view of its own: an open flyout goes blank if its
            // whole content is replaced, as when the last file is taken off the list.
            rows.push((
                "none".to_string(),
                TextBlock::new()
                    .text("No recent files")
                    .foreground(MUTED)
                    .margin(Thickness::xy(8.0, 6.0))
                    .into(),
            ));
        } else {
            rows.push((
                "divider".to_string(),
                Border::new()
                    .background(DIVIDER)
                    .height(1.0)
                    .margin(Thickness::xy(4.0, 4.0))
                    .into(),
            ));
            rows.push((
                "clear".to_string(),
                Button::new()
                    .element_ref(&self.recent_list)
                    .style(ButtonStyle::Subtle)
                    .horizontal_alignment(HorizontalAlignment::Stretch)
                    .horizontal_content_alignment(HorizontalAlignment::Left)
                    // The list stays open, to show that it is empty.
                    .on_click(context.message(Msg::Command(Command::ClearRecent)))
                    .content(TextBlock::new().text(CLEAR_RECENT))
                    .into(),
            ));
        }
        StackPanel::new()
            .min_width(280.0)
            // As wide as long file names need, up to what its flyout is allowed (see
            // `hook_recent_list`); longer ones end in an ellipsis.
            .max_width(RECENT_LIST_MAX_WIDTH)
            .keyed_children(rows)
            .into()
    }

    /// Export As: a menu of the formats the page can be exported in.
    fn export_button(&self, context: &mut ViewContext<Self>) -> Item {
        let ready = self.exporting.is_none();
        let menu: Vec<MenuItem> = EXPORT_FORMATS
            .iter()
            .map(|&(label, _)| MenuItem::item(label, label))
            .collect();
        let entries = EXPORT_FORMATS
            .iter()
            .map(|&(label, format)| Entry::command(label, Command::Export(format), ready, false))
            .collect();
        self.menu_button(
            if ready { Icon::Glyph(icons::EXPORT) } else { Icon::Busy },
            if ready { "Export As" } else { "Exporting…" },
            "Save a copy of the page in another format",
            ready,
            Menu::new(menu, context.callback(Msg::Export)),
            entries,
        )
    }

    /// Open: a menu to open a file, or the folder of the open one once it is saved to a file.
    fn open_button(&self, context: &mut ViewContext<Self>) -> Item {
        let saved = self.path.is_some();
        let choices = OPEN_MENU.map(|(label, command)| {
            (label, command, command != Command::OpenParentFolder || saved)
        });
        let menu = choices.map(|(label, _, enabled)| {
            if enabled {
                MenuItem::item(label, label)
            } else {
                MenuItem::disabled(label, label)
            }
        });
        let entries = choices
            .iter()
            .map(|&(label, command, enabled)| Entry::command(label, command, enabled, false))
            .collect();
        self.menu_button(
            Icon::Glyph(icons::OPEN),
            "Open",
            "Open a Markdown file (Ctrl+O), or the folder this file is in",
            true,
            Menu::new(menu, context.callback(Msg::FileMenu)),
            entries,
        )
    }

    /// Online Options: OneDrive's own commands, for a file it syncs from OneDrive or SharePoint.
    fn online_button(&self, context: &mut ViewContext<Self>) -> Item {
        let menu = ONLINE_MENU.map(|(label, _)| MenuItem::item(label, label));
        let entries = ONLINE_MENU
            .iter()
            .map(|&(label, command)| Entry::command(label, command, self.synced, false))
            .collect();
        self.menu_button(
            Icon::Glyph(icons::ONLINE),
            "Online Options",
            "View the file in OneDrive or SharePoint, or see its earlier versions",
            self.synced,
            Menu::new(menu, context.callback(Msg::FileMenu)),
            entries,
        )
    }

    /// A button that opens a menu. In the "More" menu, `entries` are the same as a submenu.
    fn menu_button(
        &self,
        icon: Icon,
        label: &str,
        tip: &str,
        enabled: bool,
        menu: Menu,
        entries: Vec<Entry>,
    ) -> Item {
        let (button, width) = self.dropdown_button(Button::new(), icon, label, Some(tip), enabled);
        Item::new(
            // In a container of its own, so switching tabs replaces it whole, with its menu.
            Border::new().content(button.menu(menu)),
            width,
            vec![Entry::Submenu {
                label: label.to_string(),
                entries,
            }],
        )
    }

    /// Home › Font › Change Case: an icon and a chevron, as small as the buttons beside it in
    /// either layout, with Word's choices of case in its menu.
    fn case_button(&self, context: &mut ViewContext<Self>, enabled: bool) -> Item {
        const LABEL: &str = "Change Case";
        let menu = CASE_MENU.map(|(label, _)| MenuItem::item(label, label));
        let entries = CASE_MENU
            .iter()
            .map(|&(label, case)| Entry::command(label, Command::ChangeCase(case), enabled, false))
            .collect();
        let chevron = Viewbox::new()
            .width(10.0)
            .height(10.0)
            .slot(ViewboxSlot::Child, glyph(icons::CHEVRON_DOWN));
        let button = Button::new()
            .style(ButtonStyle::Subtle)
            .is_enabled(enabled)
            .height(match self.ribbon_layout {
                RibbonLayout::SingleLine => 34.0,
                RibbonLayout::Classic => 32.0,
            })
            .automation_name(LABEL)
            // Reactor crashes on a tooltip around a view with a menu, so the content carries it.
            .content(
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(4.0)
                    .children((Icon::Glyph(icons::CHANGE_CASE).view(enabled), chevron))
                    .tooltip("Change Case of the selected text"),
            )
            .menu(Menu::new(menu, context.callback(Msg::CaseMenu)));
        Item::new(
            // In a container of its own, so switching tabs replaces it whole, with its menu.
            Border::new().content(button),
            24.0 + 20.0 + 4.0 + 10.0,
            vec![Entry::Submenu {
                label: LABEL.to_string(),
                entries,
            }],
        )
    }

    /// `button` with a chevron under or beside its name, for a menu or a list to open below it,
    /// and its width.
    fn dropdown_button(
        &self,
        button: Button,
        icon: Icon,
        label: &str,
        tip: Option<&str>,
        enabled: bool,
    ) -> (View, f64) {
        let chevron = Viewbox::new()
            .width(10.0)
            .height(10.0)
            .slot(ViewboxSlot::Child, glyph(icons::CHEVRON_DOWN));
        let icon = icon.view(enabled);
        let button = button.style(ButtonStyle::Subtle).is_enabled(enabled);
        let (button, content, width) = match self.ribbon_layout {
            RibbonLayout::SingleLine => (
                button.height(34.0),
                StackPanel::new()
                    .orientation(Orientation::Horizontal)
                    .spacing(8.0)
                    .children((icon, TextBlock::new().text(label), chevron)),
                24.0 + 20.0 + 8.0 + text_width(label, 14.0) + 8.0 + 10.0,
            ),
            RibbonLayout::Classic => (
                // From the top, as every large button is: icons and names line up across the
                // ribbon, with room below for a second line or the chevron.
                button
                    .min_width(56.0)
                    .height(CLASSIC_HEIGHT)
                    .vertical_content_alignment(VerticalAlignment::Top),
                StackPanel::new()
                    .spacing(4.0)
                    .horizontal_alignment(HorizontalAlignment::Center)
                    .children((
                        icon,
                        TextBlock::new()
                            .text(label)
                            .font_size(12.0)
                            .horizontal_alignment(HorizontalAlignment::Center),
                        chevron,
                    )),
                f64::max(56.0, 24.0 + text_width(label, 12.0)),
            ),
        };
        // Reactor crashes on a tooltip around a view with a menu, so the content carries it.
        let content: View = match tip {
            Some(tip) => content.tooltip(tip),
            None => content.into(),
        };
        (button.content(content), width)
    }

    /// Home › Clipboard › Paste, split as WordPad's is: the top pastes, and the bottom (its name
    /// and a chevron) opens a menu that can paste the text alone. On one line, the Paste button
    /// with a chevron beside it for the menu.
    fn paste_button(&self, context: &mut ViewContext<Self>) -> Item {
        const LABEL: &str = "Paste";
        const MENU_TIP: &str = "Paste options";
        let paste = Tool::new(
            Icon::Glyph(icons::PASTE),
            LABEL,
            "Paste (Ctrl+V)",
            Command::Clipboard(ClipboardCommand::Paste),
        );
        let menu = Menu::new(
            PASTE_MENU
                .iter()
                .map(|&(label, _)| MenuItem::item(label, label))
                .collect::<Vec<_>>(),
            context.callback(Msg::PasteMenu),
        );
        let entries = PASTE_MENU
            .iter()
            .map(|&(label, command)| Entry::command(label, command, true, false))
            .collect();
        // A button's own padding (11 pixels either side, 5 above, 6 below) is fixed: these
        // buttons are small, and their content takes some of it back with negative margins.
        let chevron = |margin| {
            Viewbox::new()
                .width(10.0)
                .height(10.0)
                .margin(margin)
                .slot(ViewboxSlot::Child, glyph(icons::CHEVRON_DOWN))
        };
        let (view, width): (View, f64) = match self.ribbon_layout {
            RibbonLayout::SingleLine => {
                let button = icon_tool(context, paste, 34.0);
                let arrow = Button::new()
                    .style(ButtonStyle::Subtle)
                    .min_width(0.0)
                    .height(34.0)
                    // Reactor crashes on a tooltip around a view with a menu, so the content
                    // carries it.
                    .content(chevron(Thickness::xy(-6.0, 0.0)).tooltip(MENU_TIP))
                    .menu(menu);
                (
                    StackPanel::new()
                        .orientation(Orientation::Horizontal)
                        .children((button.view, Border::new().content(arrow)))
                        .into(),
                    button.width + 20.0 + ITEM_SPACING,
                )
            }
            RibbonLayout::Classic => {
                // The height of the icon's part of a large button: its name is in the bottom part.
                const TOP: f64 = 40.0;
                let width = f64::max(56.0, 24.0 + text_width(LABEL, 12.0));
                let top = tool_button(context, &paste)
                    .width(width)
                    .height(TOP)
                    .content(paste.icon.view(paste.enabled))
                    .tooltip(paste.tip);
                let bottom = Button::new()
                    .style(ButtonStyle::Subtle)
                    .width(width)
                    .height(CLASSIC_HEIGHT - TOP)
                    .vertical_content_alignment(VerticalAlignment::Top)
                    .content(
                        StackPanel::new()
                            .margin(Thickness::new(-6.0, -4.0, -6.0, -2.0))
                            .horizontal_alignment(HorizontalAlignment::Center)
                            .children((
                                TextBlock::new()
                                    .text(LABEL)
                                    .font_size(12.0)
                                    .horizontal_alignment(HorizontalAlignment::Center),
                                chevron(Thickness::new(0.0, 0.0, 0.0, 0.0)),
                            ))
                            .tooltip(MENU_TIP),
                    )
                    .menu(menu);
                // The menu's button in a container of its own, so switching tabs replaces it
                // whole, with its menu.
                (
                    StackPanel::new()
                        .children((top, Border::new().content(bottom)))
                        .into(),
                    width,
                )
            }
        };
        Item::new(view, width, entries)
    }

    /// Home › Theme: a menu of the text themes (Settings › Theme Manager), the one in use ticked,
    /// to switch between quickly, and Theme Manager last.
    fn theme_button(&self, context: &mut ViewContext<Self>) -> Item {
        let themes = self.themes.all();
        let active = self.themes.active_index();
        let mut menu: Vec<MenuItem> = themes
            .iter()
            .enumerate()
            .map(|(index, theme)| {
                let name = theme.display_name();
                let label = if index == active {
                    format!("{THEME_CHECK}{name}")
                } else {
                    name
                };
                MenuItem::item(format!("theme-{index}"), label)
            })
            .collect();
        menu.push(MenuItem::separator("theme-separator"));
        menu.push(MenuItem::item("theme-manager", THEME_MANAGER));
        let mut entries: Vec<Entry> = themes
            .iter()
            .enumerate()
            .map(|(index, theme)| {
                Entry::command(
                    &theme.display_name(),
                    Command::TextTheme(index),
                    true,
                    index == active,
                )
            })
            .collect();
        entries.push(Entry::command(THEME_MANAGER, Command::ThemeManager, true, false));
        self.menu_button(
            Icon::Glyph(icons::THEMES),
            "Theme",
            "Text theme: the fonts, colors and sizes of headings and paragraphs, or Theme Manager \
             to make, change, import and export them",
            true,
            Menu::new(menu, context.callback(Msg::ThemeMenu)),
            entries,
        )
    }

    fn home_groups(&self, context: &mut ViewContext<Self>) -> Vec<Group> {
        let state = self.selection;
        let on = self.mode == Mode::Visual;
        let shown = self.shown_style();
        let style_index = STYLES.iter().position(|(_, kind)| Some(*kind) == shown);
        // Headings selected in the Navigation pane can be changed in the Markdown view too.
        let styles_on = on || !self.selected_headings.is_empty();
        let task = matches!(state.list, Some(ListKind::Task { .. }));
        let done = matches!(state.list, Some(ListKind::Task { checked: true }));
        let styles = Item::new(
            ComboBox::new()
                .element_ref(&self.styles_box)
                .items_source(STYLES.iter().map(|(name, _)| *name))
                .selected_index(style_index)
                // A quote has no entry in the box; the Quote button shows it.
                .placeholder_text(if shown == Some(ParagraphKind::Quote) {
                    QUOTE_STYLE.0
                } else {
                    ""
                })
                .is_enabled(styles_on)
                .on_selection_changed(context.callback(Msg::StyleChosen))
                .width(150.0)
                .vertical_alignment(VerticalAlignment::Center)
                .tooltip("Headings: Ctrl+Alt+1–6. Paragraph: Ctrl+Shift+N"),
            150.0,
            vec![Entry::Submenu {
                label: "Styles".to_string(),
                entries: STYLES
                    .iter()
                    .map(|&(name, kind)| {
                        Entry::command(name, Command::Kind(kind), styles_on, Some(kind) == shown)
                    })
                    .collect(),
            }],
        );
        let theme_button = self.theme_button(context);
        let case_button = self.case_button(context, on && state.has_selection);
        let inline = |icon, label, tip, active, command| {
            Tool::new(icon, label, tip, Command::Inline(command))
                .active(active)
                .enabled(on)
        };
        vec![
            Group::new(
                "Undo",
                Shape::Stack,
                tools([
                    Tool::new(
                        Icon::Glyph(icons::UNDO),
                        "Undo",
                        "Undo (Ctrl+Z)",
                        Command::Undo,
                    )
                    .enabled(on),
                    Tool::new(
                        Icon::Glyph(icons::REDO),
                        "Redo",
                        "Redo (Ctrl+Y)",
                        Command::Redo,
                    )
                    .enabled(on),
                ]),
            ),
            Group::new(
                "Clipboard",
                Shape::LargeAndStack,
                vec![
                    Control::Button(self.paste_button(context)),
                    Control::Tool(
                        Tool::new(
                            Icon::Glyph(icons::CUT),
                            "Cut",
                            "Cut (Ctrl+X)",
                            Command::Clipboard(ClipboardCommand::Cut),
                        )
                        .enabled(state.has_selection),
                    ),
                    Control::Tool(
                        Tool::new(
                            Icon::Glyph(icons::COPY),
                            "Copy",
                            "Copy (Ctrl+C)",
                            Command::Clipboard(ClipboardCommand::Copy),
                        )
                        .enabled(state.has_selection),
                    ),
                ],
            ),
            Group::new(
                "Theme",
                Shape::Large,
                vec![Control::Button(theme_button)],
            ),
            Group::new(
                "Styles",
                Shape::Large,
                vec![Control::Custom(styles)],
            ),
            Group::new(
                "Font",
                Shape::Rows,
                tools([
                    inline(
                        Icon::Glyph(icons::BOLD),
                        "Bold",
                        "Bold (Ctrl+B)",
                        state.bold,
                        InlineCommand::Bold,
                    ),
                    inline(
                        Icon::Glyph(icons::ITALIC),
                        "Italic",
                        "Italic (Ctrl+I)",
                        state.italic,
                        InlineCommand::Italic,
                    ),
                    inline(
                        Icon::Glyph(icons::STRIKETHROUGH),
                        "Strikethrough",
                        "Strikethrough (Ctrl+Shift+X)",
                        state.strikethrough,
                        InlineCommand::Strikethrough,
                    ),
                    inline(
                        Icon::Glyph(icons::HIGHLIGHT),
                        "Highlight",
                        "Highlight (Ctrl+Shift+H)",
                        state.highlight,
                        InlineCommand::Highlight,
                    ),
                    inline(
                        Icon::Glyph(icons::INLINE_CODE),
                        "Inline code",
                        "Inline code (Ctrl+Alt+C)",
                        state.code,
                        InlineCommand::Code,
                    ),
                    inline(
                        Icon::Glyph(icons::MATH),
                        "Inline equation",
                        "Inline equation",
                        false,
                        InlineCommand::Math,
                    ),
                ])
                .into_iter()
                .chain([
                    Control::Tool(
                        Tool::new(
                            Icon::Glyph(icons::CLEAR_FORMATTING),
                            "Clear Formatting",
                            "Clear Formatting: make the selected text plain, and join lines split \
                             by returns, as in text pasted from a PDF",
                            Command::ClearFormatting,
                        )
                        .enabled(on && state.has_selection),
                    ),
                    Control::Button(case_button),
                ])
                .collect(),
            ),
            Group::new(
                "Paragraph",
                Shape::Rows,
                tools([
                    Tool::new(
                        Icon::Glyph(icons::BULLETS),
                        "Bulleted list",
                        "Bulleted list (Ctrl+Shift+L)",
                        Command::List(ListKind::Bullet),
                    )
                    .active(state.list == Some(ListKind::Bullet))
                    .enabled(on),
                    Tool::new(
                        Icon::Glyph(icons::NUMBERED),
                        "Numbered list",
                        "Numbered list",
                        Command::List(ListKind::Numbered),
                    )
                    .active(state.list == Some(ListKind::Numbered))
                    .enabled(on),
                    Tool::new(
                        Icon::Glyph(icons::TASKS),
                        "Task list",
                        "Task list",
                        Command::List(ListKind::Task { checked: false }),
                    )
                    .active(task)
                    .enabled(on),
                    Tool::new(
                        Icon::Glyph(icons::MARK_DONE),
                        "Mark task done",
                        "Mark task done / not done",
                        Command::ToggleDone,
                    )
                    .active(done)
                    .enabled(on && task),
                    Tool::new(
                        Icon::Glyph(icons::OUTDENT),
                        "Decrease list level",
                        "Decrease list level (Shift+Tab)",
                        Command::Outdent,
                    )
                    .enabled(on),
                    Tool::new(
                        Icon::Glyph(icons::INDENT),
                        "Increase list level",
                        "Increase list level (Tab)",
                        Command::Indent,
                    )
                    .enabled(on),
                    // A button of its own, as in the web editor: on in a quote, and back to a
                    // paragraph when pressed there.
                    Tool::new(
                        Icon::Glyph(icons::QUOTE),
                        "Quote",
                        "Quote",
                        Command::Kind(if state.kind == ParagraphKind::Quote {
                            ParagraphKind::Normal
                        } else {
                            ParagraphKind::Quote
                        }),
                    )
                    .active(state.kind == ParagraphKind::Quote)
                    .enabled(on),
                ]),
            ),
        ]
    }

    fn insert_groups(&self) -> Vec<Group> {
        let on = self.mode == Mode::Visual;
        let insert = |icon, label, tip, what| {
            Tool::new(icon, label, tip, Command::Insert(what))
                .enabled(on)
                .labeled()
        };
        vec![
            Group::new(
                "Tables",
                Shape::Large,
                tools([insert(
                    Icon::Glyph(icons::TABLE),
                    "Table",
                    "Insert a table",
                    Insert::Table,
                )]),
            ),
            Group::new(
                "Media",
                Shape::Large,
                tools([
                    insert(
                        Icon::Glyph(icons::PICTURE),
                        "Picture",
                        "Insert a picture",
                        Insert::Image,
                    ),
                    insert(
                        Icon::Glyph(icons::VIDEO),
                        "Video",
                        "Insert a video",
                        Insert::Video,
                    ),
                ]),
            ),
            Group::new(
                "Blocks",
                Shape::Large,
                tools([
                    insert(
                        Icon::Glyph(icons::CODE_BLOCK),
                        "Code block",
                        "Insert a code block",
                        Insert::Code,
                    ),
                    insert(
                        Icon::Glyph(icons::FLOWCHART),
                        "Diagram",
                        "Insert a Mermaid diagram",
                        Insert::Mermaid,
                    ),
                    insert(
                        Icon::Glyph(icons::MATH),
                        "Equation",
                        "Insert an equation",
                        Insert::Equation,
                    ),
                    insert(
                        Icon::Glyph(icons::DIVIDER),
                        "Divider",
                        "Insert a divider",
                        Insert::Divider,
                    ),
                ]),
            ),
            Group::new(
                "Links",
                Shape::Large,
                tools([
                    Tool::new(
                        Icon::Glyph(icons::LINK),
                        "Link",
                        "Link (Ctrl+K)",
                        Command::Link,
                    )
                    .enabled(on)
                    .labeled(),
                    Tool::new(
                        Icon::Glyph(icons::PAGE_LINK),
                        "Page link",
                        "Link to a page – [[Page name]]",
                        Command::PageLink,
                    )
                    .enabled(on)
                    .labeled(),
                ]),
            ),
        ]
    }

    /// Word's Table Layout tab, while the cursor is in a table: what a Markdown table can do.
    /// Word's Draw, Cell Size and cell merging have no place in Markdown (a table there has
    /// no drawn borders, sizes or merged cells), so they are left out; alignment is the
    /// column's, which Markdown keeps.
    fn table_layout_groups(&self, context: &mut ViewContext<Self>) -> Vec<Group> {
        let table = self.selection.table.filter(|_| self.mode == Mode::Visual);
        let on = table.is_some();
        let state = table.unwrap_or_default();
        let tool = |icon, label, tip, command| {
            Tool::new(Icon::Glyph(icon), label, tip, Command::Table(command))
                .enabled(on)
                .labeled()
        };
        // Pressing the alignment already on puts the column back to none, as Markdown has.
        let align = |icon, label, tip, alignment| {
            let active = on && state.align == alignment;
            Tool::new(
                Icon::Glyph(icon),
                label,
                tip,
                Command::Table(TableCommand::Align(if active {
                    Alignment::None
                } else {
                    alignment
                })),
            )
            .active(active)
            .enabled(on)
            .labeled()
        };
        let select = self.table_menu(
            context,
            icons::TABLE_SELECT,
            "Select",
            "Select the cell, column, row or whole table",
            on,
            &[
                TableCommand::SelectCell,
                TableCommand::SelectColumn,
                TableCommand::SelectRow,
                TableCommand::SelectTable,
            ],
        );
        let delete = self.table_menu(
            context,
            icons::TABLE_DELETE,
            "Delete",
            "Delete rows, columns or the table",
            on,
            &[
                TableCommand::DeleteColumn,
                TableCommand::DeleteRow,
                TableCommand::DeleteTable,
            ],
        );
        let sort = self.table_menu(
            context,
            icons::SORT,
            "Sort",
            "Sort the rows under the header row by this column",
            on && state.rows > 2,
            &[
                TableCommand::Sort { descending: false },
                TableCommand::Sort { descending: true },
            ],
        );
        let to_text = self.table_menu(
            context,
            icons::TO_TEXT,
            "Convert to Text",
            "Turn the table into paragraphs, a line for each row",
            on,
            &[
                TableCommand::ToText { commas: false },
                TableCommand::ToText { commas: true },
            ],
        );
        vec![
            Group::new("Table", Shape::Large, vec![Control::Button(select)]),
            Group::new(
                "Rows & Columns",
                Shape::Large,
                vec![
                    Control::Button(delete),
                    Control::Tool(tool(
                        icons::ROW_ABOVE,
                        "Insert Row Above",
                        "Add a row directly above the row the cursor is in. Above the header \
                         row, the new row becomes the header row",
                        TableCommand::RowAbove,
                    )),
                    Control::Tool(tool(
                        icons::ROW_BELOW,
                        "Insert Row Below",
                        "Add a row directly below the row the cursor is in",
                        TableCommand::RowBelow,
                    )),
                    Control::Tool(tool(
                        icons::COLUMN_LEFT,
                        "Insert Column Left",
                        "Add a column directly to the left of the column the cursor is in",
                        TableCommand::ColumnLeft,
                    )),
                    Control::Tool(tool(
                        icons::COLUMN_RIGHT,
                        "Insert Column Right",
                        "Add a column directly to the right of the column the cursor is in",
                        TableCommand::ColumnRight,
                    )),
                ],
            ),
            Group::new(
                "Split",
                Shape::Large,
                tools([tool(
                    icons::TABLE_SPLIT,
                    "Split Table",
                    "Split the table in two: this row becomes the header row of the second \
                     table. (Markdown tables cannot merge or split cells.)",
                    TableCommand::Split,
                )
                .enabled(on && state.row > 0)]),
            ),
            Group::new(
                "Alignment",
                Shape::Large,
                tools([
                    align(
                        icons::ALIGN_LEFT,
                        "Align Left",
                        "Align the column's text to the left",
                        Alignment::Left,
                    ),
                    align(
                        icons::ALIGN_CENTER,
                        "Center",
                        "Center the column's text",
                        Alignment::Center,
                    ),
                    align(
                        icons::ALIGN_RIGHT,
                        "Align Right",
                        "Align the column's text to the right",
                        Alignment::Right,
                    ),
                ]),
            ),
            Group::new(
                "Data",
                Shape::Large,
                vec![Control::Button(sort), Control::Button(to_text)],
            ),
        ]
    }

    /// The Link tab, while the cursor is in a link: the commands of Word's right-click menu
    /// for a hyperlink. A page link (`[[Page name]]`) has no address to open.
    fn link_groups(&self) -> Vec<Group> {
        let link = self.link.as_ref().filter(|_| self.mode == Mode::Visual);
        let on = link.is_some();
        let web = link.is_some_and(|link| !link.page);
        let tool = |icon, label, tip, command| {
            Tool::new(Icon::Glyph(icon), label, tip, Command::LinkAction(command))
                .enabled(on)
                .labeled()
        };
        vec![Group::new(
            "Link",
            Shape::Large,
            tools([
                tool(
                    icons::LINK_EDIT,
                    "Edit Link",
                    "Change the link's address or page, or its text (Ctrl+K)",
                    LinkCommand::Edit,
                ),
                tool(
                    icons::LINK_OPEN,
                    "Open Link",
                    "Open the link's address in your browser (or Ctrl+click the link)",
                    LinkCommand::Open,
                )
                .enabled(web),
                tool(
                    icons::LINK_COPY,
                    "Copy Link",
                    "Copy the link's address, or a page link's page name, to the clipboard",
                    LinkCommand::Copy,
                ),
                tool(
                    icons::LINK_REMOVE,
                    "Remove Link",
                    "Remove the link and keep its text",
                    LinkCommand::Remove,
                ),
            ]),
        )]
    }

    /// The Diagram tab, while a diagram is selected: like Word's Picture Format tab.
    fn diagram_groups(&self, context: &mut ViewContext<Self>) -> Vec<Group> {
        let on = self.selection.diagram && self.mode == Mode::Visual;
        let tool = |icon, label, tip, command| {
            Tool::new(Icon::Glyph(icon), label, tip, Command::Diagram(command))
                .enabled(on)
                .labeled()
        };
        vec![
            Group::new(
                "Diagram",
                Shape::Large,
                tools([
                    tool(
                        icons::FLOWCHART,
                        "Edit Diagram",
                        "Change the diagram's steps and connections in a form beside it (Enter, or double-click the diagram)",
                        DiagramCommand::Edit,
                    ),
                    tool(
                        icons::DELETE,
                        "Delete Diagram",
                        "Remove the diagram from the document",
                        DiagramCommand::Delete,
                    ),
                ]),
            ),
            Group::new(
                "Export",
                Shape::Large,
                vec![Control::Button(self.export_diagram_button(context, on))],
            ),
        ]
    }

    /// The Image tab, while a picture or video is selected: like Word's Picture Format tab.
    fn image_groups(&self, context: &mut ViewContext<Self>) -> Vec<Group> {
        let image = self.image.as_ref().filter(|_| self.mode == Mode::Visual);
        let on = image.is_some();
        let tool = |icon, label, tip, command| {
            Tool::new(Icon::Glyph(icon), label, tip, Command::Image(command))
                .enabled(on)
                .labeled()
        };
        // How the selected one is written is ticked.
        let current = image.map(|image| image.media.syntax);
        let menu = PICTURE_FORMATS.map(|(name, format)| {
            let label = if current == Some(format) {
                format!("{THEME_CHECK}{name}")
            } else {
                name.to_string()
            };
            MenuItem::item(name, label)
        });
        let entries = PICTURE_FORMATS
            .iter()
            .map(|&(name, format)| {
                let command = Command::Image(ImageCommand::Format(format));
                Entry::command(name, command, on, current == Some(format))
            })
            .collect();
        let format = self.menu_button(
            Icon::Glyph(icons::PICTURE_FORMAT),
            "Image Format",
            "How this image is written: for SharePoint Knowledge Base pages, or as standard \
             Markdown. To change every image in the document, use Document Properties",
            on,
            Menu::new(menu, context.callback(Msg::ImageFormat)),
            entries,
        );
        vec![
            Group::new(
                "Image",
                Shape::Large,
                tools([
                    tool(
                        icons::PICTURE_EDIT,
                        "Edit Image",
                        "Change the image's address or alt text (or double-click the image)",
                        ImageCommand::Edit,
                    ),
                    tool(
                        icons::DELETE,
                        "Remove Image",
                        "Remove the image from the document",
                        ImageCommand::Remove,
                    ),
                ]),
            ),
            Group::new("Format", Shape::Large, vec![Control::Button(format)]),
        ]
    }

    /// Export Diagram: a menu of the formats the selected diagram can be saved in alone, as
    /// Export As has the page's.
    fn export_diagram_button(&self, context: &mut ViewContext<Self>, on: bool) -> Item {
        let ready = on && self.exporting.is_none() && self.printing.is_none();
        let menu: Vec<MenuItem> = DIAGRAM_FORMATS
            .iter()
            .map(|&(label, _)| MenuItem::item(label, label))
            .collect();
        let entries = DIAGRAM_FORMATS
            .iter()
            .map(|&(label, format)| {
                Entry::command(label, Command::Diagram(DiagramCommand::Export(format)), ready, false)
            })
            .collect();
        self.menu_button(
            Icon::Glyph(icons::EXPORT),
            "Export Diagram",
            "Save the diagram alone as a picture (PNG or JPEG), a PDF, or an SVG drawing",
            ready,
            Menu::new(menu, context.callback(Msg::ExportDiagram)),
            entries,
        )
    }

    /// A Table Layout button with a menu of table commands, named as in `TABLE_MENUS`.
    fn table_menu(
        &self,
        context: &mut ViewContext<Self>,
        icon: &'static str,
        label: &str,
        tip: &str,
        enabled: bool,
        commands: &[TableCommand],
    ) -> Item {
        let choices: Vec<(&str, TableCommand)> = commands
            .iter()
            .filter_map(|&command| TABLE_MENUS.iter().copied().find(|&(_, c)| c == command))
            .collect();
        let menu: Vec<MenuItem> = choices
            .iter()
            .map(|&(name, _)| MenuItem::item(name, name))
            .collect();
        let entries = choices
            .iter()
            .map(|&(name, command)| Entry::command(name, Command::Table(command), enabled, false))
            .collect();
        self.menu_button(
            Icon::Glyph(icon),
            label,
            tip,
            enabled,
            Menu::new(menu, context.callback(Msg::TableMenu)),
            entries,
        )
    }

    /// The Review tab: the Document Editor's tools.
    fn review_groups(&self) -> Vec<Group> {
        // Each Document Editor tool has its own button, highlighted while it is showing.
        let explorer = |icon, label, tip, tab| {
            Tool::new(icon, label, tip, Command::Explorer(tab))
                .active(self.show_navigation && self.explorer_tab == tab)
                .labeled()
        };
        vec![
            Group::new(
                "Document Editor",
                Shape::Large,
                tools([
                    explorer(
                        Icon::Glyph(icons::NAVIGATION),
                        "Navigation",
                        "Headings: click one to go to it",
                        ExplorerTab::Headings,
                    ),
                    explorer(
                        Icon::Glyph(icons::FIND),
                        "Find",
                        "Find text on the page (Ctrl+F)",
                        ExplorerTab::Find,
                    ),
                    explorer(
                        Icon::Glyph(icons::REPLACE),
                        "Replace",
                        "Find and replace text (Ctrl+H)",
                        ExplorerTab::Replace,
                    ),
                    explorer(
                        Icon::Glyph(icons::PROOFING),
                        "Spelling",
                        "Every misspelling on the page, with suggestions",
                        ExplorerTab::Spelling,
                    ),
                ]),
            ),
            Group::new(
                "Accessibility",
                Shape::Large,
                tools([explorer(
                    Icon::Glyph(icons::ACCESSIBILITY),
                    "Check Accessibility",
                    "Find what makes the page hard to read with a screen reader or low vision, \
                     and how to fix it",
                    ExplorerTab::Accessibility,
                )]),
            ),
        ]
    }

    fn view_groups(&self, context: &mut ViewContext<Self>) -> Vec<Group> {
        let percent = (self.zoom * 100.0).round() as u16;
        // Page Width has its own button; while it is on, no percentage is picked, so choosing
        // one (even 100%) leaves it.
        let preset = if self.page_fit.is_some() {
            None
        } else {
            ZOOM_PRESETS.iter().position(|&p| p == percent)
        };
        let zoom_box = Item::new(
            ComboBox::new()
                .items_source(ZOOM_PRESETS.iter().map(|p| format!("{p}%")))
                .selected_index(preset)
                // A zoom between presets shows as the box's placeholder.
                .placeholder_text(format!("{percent}%"))
                .on_selection_changed(context.callback(Msg::ZoomPreset))
                .width(120.0)
                .vertical_alignment(VerticalAlignment::Center)
                .tooltip("Zoom"),
            120.0,
            vec![Entry::Submenu {
                label: format!("Zoom ({percent}%)"),
                entries: ZOOM_PRESETS
                    .iter()
                    .map(|&p| {
                        Entry::command(
                            &format!("{p}%"),
                            Command::Zoom(Zoom::To(p)),
                            true,
                            self.page_fit.is_none() && p == percent,
                        )
                    })
                    .collect(),
            }],
        );
        let theme_index = theme::THEMES
            .iter()
            .position(|&(_, choice)| choice == self.theme);
        let theme_box = Item::new(
            ComboBox::new()
                .items_source(theme::THEMES.iter().map(|&(name, _)| name))
                .selected_index(theme_index)
                .on_selection_changed(context.callback(Msg::ThemeChosen))
                .width(170.0)
                .vertical_alignment(VerticalAlignment::Center)
                .tooltip("Theme"),
            170.0,
            vec![Entry::Submenu {
                label: "Theme".to_string(),
                entries: theme::THEMES
                    .iter()
                    .map(|&(name, choice)| {
                        Entry::command(name, Command::Theme(choice), true, choice == self.theme)
                    })
                    .collect(),
            }],
        );
        vec![
            Group::new(
                "Views",
                Shape::Large,
                tools([
                    Tool::new(
                        Icon::Glyph(icons::VISUAL),
                        "Visual",
                        "Edit the page as it will look",
                        Command::Mode(Mode::Visual),
                    )
                    .active(self.mode == Mode::Visual)
                    .labeled(),
                    Tool::new(
                        Icon::Glyph(icons::SOURCE),
                        "Markdown",
                        "Edit the Markdown text",
                        Command::Mode(Mode::Source),
                    )
                    .active(self.mode == Mode::Source)
                    .labeled(),
                ]),
            ),
            Group::new(
                "Syntax",
                Shape::Large,
                tools([Tool::new(
                    Icon::Glyph(icons::MARKDOWN),
                    "Markdown Syntax",
                    "Show or hide the Markdown that SharePoint knowledge base pages support \
                     (in the Markdown view)",
                    Command::ToggleSyntax,
                )
                .enabled(self.mode == Mode::Source)
                .active(self.syntax_shown())
                .labeled()]),
            ),
            Group::new(
                "Zoom",
                Shape::Large,
                vec![
                    // Word's Page Width: the page as wide as the window leaves room for. Named
                    // only in the Classic ribbon, like the zoom buttons beside it.
                    Control::Tool(
                        Tool::new(
                            Icon::Glyph(icons::PAGE_WIDTH),
                            PAGE_WIDTH,
                            PAGE_WIDTH_TIP,
                            Command::Zoom(Zoom::PageWidth),
                        )
                        .active(self.page_fit.is_some()),
                    ),
                    Control::Tool(Tool::new(
                        Icon::Glyph(icons::ZOOM_OUT),
                        "Zoom out",
                        "Zoom out (Ctrl+-)",
                        Command::Zoom(Zoom::Out),
                    )),
                    Control::Tool(Tool::new(
                        Icon::Glyph(icons::ZOOM_IN),
                        "Zoom in",
                        "Zoom in (Ctrl++)",
                        Command::Zoom(Zoom::In),
                    )),
                    Control::Custom(zoom_box),
                ],
            ),
            Group::new(
                "Theme",
                Shape::Large,
                vec![
                    // Word's Switch Background: a dark page, for writing in a dark room. Named
                    // only in the Classic ribbon.
                    Control::Tool(
                        Tool::new(
                            Icon::Glyph(icons::DARK_THEME),
                            "Switch Background",
                            SWITCH_BACKGROUND_TIP,
                            Command::SwitchBackground,
                        )
                        .active(self.dark_page),
                    ),
                    Control::Custom(theme_box),
                ],
            ),
        ]
    }
}

/// The Help tab: Settings › About, Microsoft's guide to knowledge base articles, and the
/// project's issues.
fn help_groups() -> Vec<Group> {
    vec![
        Group::new(
            "About",
            Shape::Large,
            tools([Tool::new(
                Icon::Glyph(icons::INFO),
                "About",
                "The version, what the app is, and where the project lives (Settings › About)",
                Command::About,
            )
            .labeled()]),
        ),
        Group::new(
            "Help",
            Shape::Large,
            tools([Tool::new(
                Icon::Glyph(icons::HELP),
                "Microsoft Resources",
                "Microsoft Support: create and edit a knowledge base manually (opens in your browser)",
                Command::OpenUrl(KB_HELP_URL),
            )
            .labeled()]),
        ),
        Group::new(
            "Feedback",
            Shape::Large,
            tools([Tool::new(
                Icon::Glyph(icons::FEEDBACK),
                "Report an Issue",
                "Report a problem or suggest an improvement on GitHub (opens in your browser)",
                Command::ReportIssue,
            )
            .labeled()]),
        ),
    ]
}

/// The single-line ribbon: every command in one row, groups split by separators.
fn single_line(context: &mut ViewContext<Editor>, groups: Vec<Group>) -> Vec<Item> {
    let mut items = Vec::new();
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            items.push(separator());
        }
        let mut after_box = false;
        for (index, control) in group.controls.into_iter().enumerate() {
            let gap = index > 0 && (after_box || matches!(control, Control::Custom(_)));
            after_box = matches!(control, Control::Custom(_));
            let item = match control {
                Control::Tool(tool) if tool.labeled => inline_tool(context, tool),
                Control::Tool(tool) => icon_tool(context, tool, 34.0),
                Control::Custom(item) | Control::Button(item) => item,
            };
            items.push(if gap { gap_before(item) } else { item });
        }
    }
    items
}

/// The Classic ribbon: each group is one item, so a group moves to the "More" menu whole.
fn classic(context: &mut ViewContext<Editor>, groups: Vec<Group>) -> Vec<Item> {
    let mut items = Vec::new();
    for (index, group) in groups.into_iter().enumerate() {
        if index > 0 {
            items.push(group_separator());
        }
        items.push(classic_group(context, group));
    }
    items
}

fn classic_group(context: &mut ViewContext<Editor>, group: Group) -> Item {
    let mut menu = Vec::new();
    let mut views = Vec::new();
    let mut width = 0.0;
    match group.shape {
        Shape::Large => {
            let mut after_box = false;
            for (index, control) in group.controls.into_iter().enumerate() {
                let gap = index > 0 && (after_box || matches!(control, Control::Custom(_)));
                after_box = matches!(control, Control::Custom(_));
                let item = match control {
                    Control::Tool(tool) => large_tool(context, tool),
                    Control::Custom(item) | Control::Button(item) => item,
                };
                let item = if gap { gap_before(item) } else { item };
                width += item.width + ITEM_SPACING;
                menu.extend(item.menu);
                views.push(item.view);
            }
            // The full height, so a box alone in its group (Styles) is centered as one beside
            // large buttons is.
            views = vec![Grid::new()
                .height(CLASSIC_HEIGHT)
                .children((row_of(views),))
                .into()];
        }
        Shape::Rows => {
            let controls: Vec<Item> = group
                .controls
                .into_iter()
                .map(|control| match control {
                    Control::Tool(tool) => icon_tool(context, tool, 32.0),
                    Control::Custom(item) | Control::Button(item) => item,
                })
                .collect();
            let per_row = controls.len().div_ceil(2);
            let mut rows: Vec<Vec<View>> = vec![Vec::new(), Vec::new()];
            let mut row_widths = [0.0, 0.0];
            for (index, item) in controls.into_iter().enumerate() {
                let row = usize::from(index >= per_row);
                row_widths[row] += item.width + ITEM_SPACING;
                menu.extend(item.menu);
                rows[row].push(item.view);
            }
            width = f64::max(row_widths[0], row_widths[1]);
            views = rows.into_iter().map(row_of).collect();
        }
        Shape::Stack => {
            for control in group.controls {
                let item = match control {
                    Control::Tool(tool) => stacked_tool(context, tool),
                    Control::Custom(item) | Control::Button(item) => item,
                };
                width = f64::max(width, item.width);
                menu.extend(item.menu);
                views.push(item.view);
            }
        }
        Shape::LargeAndStack => {
            let mut row = Vec::new();
            let mut stack = Vec::new();
            let mut stack_width: f64 = 0.0;
            for (index, control) in group.controls.into_iter().enumerate() {
                let item = match control {
                    Control::Tool(tool) if index == 0 => large_tool(context, tool),
                    Control::Tool(tool) => stacked_tool(context, tool),
                    Control::Custom(item) | Control::Button(item) => item,
                };
                menu.extend(item.menu);
                if index == 0 {
                    width += item.width + ITEM_SPACING;
                    row.push(item.view);
                } else {
                    stack_width = stack_width.max(item.width);
                    stack.push(item.view);
                }
            }
            width += stack_width;
            row.push(
                StackPanel::new()
                    .spacing(2.0)
                    .keyed_children(
                        stack
                            .into_iter()
                            .enumerate()
                            .map(|(index, view)| (index as u64, view))
                            .collect::<Vec<_>>(),
                    )
                    .into(),
            );
            views = vec![row_of(row)];
        }
    }
    let width = f64::max(width, text_width(group.name, 11.0)) + 8.0;
    // Every group's controls start at the top, so they line up from group to group.
    let content = StackPanel::new()
        .spacing(2.0)
        .vertical_alignment(VerticalAlignment::Top)
        .keyed_children(
            views
                .into_iter()
                .enumerate()
                .map(|(index, view)| (index as u64, view))
                .collect::<Vec<_>>(),
        );
    let view = StackPanel::new()
        .spacing(2.0)
        .margin(Thickness::xy(4.0, 0.0))
        .children((
            Grid::new().height(CLASSIC_HEIGHT).children((content,)),
            TextBlock::new()
                .text(group.name)
                .font_size(11.0)
                .foreground(MUTED)
                .horizontal_alignment(HorizontalAlignment::Center),
        ));
    Item::new(view, width, menu)
}

fn row_of(views: Vec<View>) -> View {
    StackPanel::new()
        .orientation(Orientation::Horizontal)
        .spacing(ITEM_SPACING)
        .keyed_children(
            views
                .into_iter()
                .enumerate()
                .map(|(index, view)| (themed_key(index), view))
                .collect::<Vec<_>>(),
        )
}

/// A ribbon button, highlighted while its formatting is on at the caret.
fn tool_button(context: &mut ViewContext<Editor>, tool: &Tool) -> Button {
    let button = Button::new()
        .is_enabled(tool.enabled)
        .on_click(context.message(Msg::Command(tool.command)));
    if tool.active {
        button.resource_overrides(active_resources())
    } else {
        button.style(ButtonStyle::Subtle)
    }
}

/// A small icon-only button.
fn icon_tool(context: &mut ViewContext<Editor>, tool: Tool, height: f64) -> Item {
    let view = tool_button(context, &tool)
        .min_width(36.0)
        .height(height)
        .content(tool.icon.view(tool.enabled))
        .tooltip(tool.tip);
    Item::new(view, 44.0, vec![tool.entry()])
}

/// A small button with its icon and name side by side, for the single-line ribbon.
fn inline_tool(context: &mut ViewContext<Editor>, tool: Tool) -> Item {
    let width = 24.0 + 20.0 + 8.0 + text_width(tool.label, 14.0);
    let view = tool_button(context, &tool)
        .height(34.0)
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((tool.icon.view(tool.enabled), TextBlock::new().text(tool.label))),
        )
        .tooltip(tool.tip);
    Item::new(view, width, vec![tool.entry()])
}

/// A small button with icon and name, stacked under others in a Classic group.
fn stacked_tool(context: &mut ViewContext<Editor>, tool: Tool) -> Item {
    let width = 24.0 + 20.0 + 8.0 + text_width(tool.label, 13.0);
    let view = tool_button(context, &tool)
        .height(32.0)
        .horizontal_alignment(HorizontalAlignment::Stretch)
        .horizontal_content_alignment(HorizontalAlignment::Left)
        .content(
            StackPanel::new()
                .orientation(Orientation::Horizontal)
                .spacing(8.0)
                .children((
                    tool.icon.view(tool.enabled),
                    TextBlock::new().text(tool.label).font_size(13.0),
                )),
        )
        .tooltip(tool.tip);
    Item::new(view, width, vec![tool.entry()])
}

/// A large button, icon above name, as in the Classic ribbon. A long two-word name goes on two
/// lines, as Word does ("Markdown" over "source").
fn large_tool(context: &mut ViewContext<Editor>, tool: Tool) -> Item {
    let lines = large_label_lines(tool.label);
    let widest = lines
        .iter()
        .map(|line| text_width(line, 12.0))
        .fold(0.0, f64::max);
    let width = f64::max(56.0, 24.0 + widest);
    // Each line is its own centered TextBlock: Reactor's TextBlock has no text alignment, so
    // wrapped lines would sit to the left.
    let label = StackPanel::new()
        .horizontal_alignment(HorizontalAlignment::Center)
        .keyed_children(
            lines
                .into_iter()
                .enumerate()
                .map(|(index, line)| {
                    (
                        index as u64,
                        TextBlock::new()
                            .text(line)
                            .font_size(12.0)
                            .horizontal_alignment(HorizontalAlignment::Center),
                    )
                })
                .collect::<Vec<_>>(),
        );
    let view = tool_button(context, &tool)
        .min_width(56.0)
        .height(CLASSIC_HEIGHT)
        // From the top, not centered: icons and names line up across the ribbon whether a name
        // has one line or two.
        .vertical_content_alignment(VerticalAlignment::Top)
        .content(
            StackPanel::new()
                .spacing(4.0)
                .horizontal_alignment(HorizontalAlignment::Center)
                .children((tool.icon.view(tool.enabled), label)),
        )
        .tooltip(tool.tip);
    Item::new(view, width, vec![tool.entry()])
}

/// A large button's name, split onto two lines when one line would make the button wide.
fn large_label_lines(label: &str) -> Vec<&str> {
    const ONE_LINE: f64 = 80.0;
    match label.rsplit_once(' ') {
        Some((first, last)) if text_width(label, 12.0) > ONE_LINE => vec![first, last],
        _ => vec![label],
    }
}

/// The divider between Classic ribbon groups, the height of the groups.
/// Room before a box that follows a button in a Classic group: the separator's margin plus
/// the group's own padding, so the gaps either side of a highlighted button match.
const CUSTOM_GAP: f64 = 8.0;

/// A control beside a box in its group, with room before it, so a highlighted button does not
/// touch the box: as much room as the group's edge leaves on the button's other side. Every gap
/// next to a box gets it, whichever side of the box the button is on.
fn gap_before(item: Item) -> Item {
    Item {
        view: Border::new()
            .padding(Thickness::new(CUSTOM_GAP, 0.0, 0.0, 0.0))
            .content(item.view),
        width: item.width + CUSTOM_GAP,
        ..item
    }
}

fn group_separator() -> Item {
    Item {
        view: Border::new()
            .background(DIVIDER)
            .width(1.0)
            .height(CLASSIC_HEIGHT + 12.0)
            .margin(Thickness::xy(4.0, 0.0))
            .vertical_alignment(VerticalAlignment::Center)
            .into(),
        width: 9.0,
        separator: true,
        menu: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_large_button_names_take_two_lines() {
        assert_eq!(large_label_lines("Markdown source"), ["Markdown", "source"]);
        assert_eq!(large_label_lines("Mermaid diagram"), ["Mermaid", "diagram"]);
        assert_eq!(large_label_lines("Page link"), ["Page link"]);
        assert_eq!(large_label_lines("Table"), ["Table"]);
    }
}
