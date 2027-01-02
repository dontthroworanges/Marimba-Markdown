//! The editor window: document state, commands, and file handling.
//!
//! The page itself (the text, and everything typed into it) lives in `web/` and runs in a
//! WebView2 (see `page`). The app keeps the document's front matter, files, the ribbon and the
//! panes, and talks to the page in messages: it sends commands and documents, and the page
//! reports edits, the selection's formatting, headings and search results.

mod cloud;
mod default_app;
mod dictionary;
mod document_template;
mod document_theme;
mod export;
mod file_info;
mod heading_menu;
mod import;
mod heading_selection;
mod keys;
mod open_in_app;
mod page;
mod pdf;
mod property_templates;
mod recent;
mod settings;
mod settings_nav;
mod spelling;
mod style_menu;
mod styles_box;
mod text_themes;
mod theme;
mod updates;
mod view;

use crate::accessibility::Fix;
use crate::bridge;
use crate::markdown::*;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use windows_reactor::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Mode {
    Visual,
    Source,
}

/// The ribbon layouts of Word for the web, chosen with the chevron at the end of the ribbon.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum RibbonLayout {
    /// Groups of larger buttons, with group names: the expanded ribbon.
    Classic,
    /// One row of small buttons.
    #[default]
    SingleLine,
}

/// The names in the chevron menu.
pub const RIBBON_LAYOUTS: [(&str, RibbonLayout); 2] = [
    ("Classic Ribbon", RibbonLayout::Classic),
    ("Single Line Ribbon", RibbonLayout::SingleLine),
];

/// How long the window shows its other theme when the accent color changes (see
/// `Editor::update_accent`), and the longest to wait for it to be shown.
const ACCENT_FLIP_TIME: std::time::Duration = std::time::Duration::from_millis(50);
const ACCENT_FLIP_LIMIT: std::time::Duration = std::time::Duration::from_secs(1);
/// How long the "Saved" tag shows after a save.
const SAVED_TAG_TIME: std::time::Duration = std::time::Duration::from_secs(2);

/// The ribbon's tabs, in their order left to right.
#[derive(Clone, Copy, Debug, Eq, PartialEq, PartialOrd, Ord)]
pub enum Tab {
    /// New, open and save, as a ribbon tab.
    File,
    Home,
    Insert,
    /// The Document Editor's tools.
    Review,
    View,
    /// Help: the About box and links to help pages.
    Help,
    /// Word's Table Layout: shown only while the cursor is in a table, after the other tabs.
    TableLayout,
    /// The commands of Word's right-click menu for a hyperlink, as a tab: shown only while the
    /// cursor is in a link.
    Link,
    /// Like Word's Picture Format tab: shown only while a diagram is selected.
    Diagram,
    /// Like it, for a picture or video on its own.
    Image,
}

impl Tab {
    /// Word's contextual tabs: there only while the cursor is in what they are for, after the
    /// other tabs, their names in the accent color.
    pub fn is_contextual(self) -> bool {
        matches!(self, Self::TableLayout | Self::Link | Self::Diagram | Self::Image)
    }
}

/// Keyboard shortcuts the app handles, from the page or from the app's own controls. The
/// page handles its editing keys itself.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Shortcut {
    Save,
    SaveAs,
    Open,
    New,
    Link,
    Find,
    Replace,
    /// F3 and Shift+F3: the next or previous search result.
    FindNext,
    FindPrevious,
    ZoomIn,
    ZoomOut,
    ZoomReset,
}

impl Shortcut {
    fn command(self) -> Command {
        match self {
            Self::Save => Command::Save,
            Self::SaveAs => Command::SaveAs,
            Self::Open => Command::Open,
            Self::New => Command::New,
            Self::Link => Command::Link,
            // Without a search to step through, F3 opens Find, as in Word.
            Self::Find | Self::FindNext | Self::FindPrevious => Command::Search(ExplorerTab::Find),
            Self::Replace => Command::Search(ExplorerTab::Replace),
            Self::ZoomIn => Command::Zoom(Zoom::In),
            Self::ZoomOut => Command::Zoom(Zoom::Out),
            Self::ZoomReset => Command::Zoom(Zoom::To(100)),
        }
    }
}

/// Character formatting the ribbon toggles.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum InlineCommand {
    Bold,
    Italic,
    Strikethrough,
    Highlight,
    Code,
    Math,
}

impl InlineCommand {
    /// The page's name for it (see `run` in `web/editor.js`).
    fn mark(self) -> &'static str {
        match self {
            Self::Bold => "bold",
            Self::Italic => "italic",
            Self::Strikethrough => "strike",
            Self::Highlight => "highlight",
            Self::Code => "code",
            Self::Math => "math",
        }
    }
}

/// Home › Font › Change Case: Word's choices, for the selected text or the word at the cursor.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextCase {
    Sentence,
    Lower,
    Upper,
    /// Capitalize Each Word.
    Title,
    Toggle,
}

impl TextCase {
    /// The page's name for it (see `inCase` in `web/editor.js`).
    fn name(self) -> &'static str {
        match self {
            Self::Sentence => "sentence",
            Self::Lower => "lower",
            Self::Upper => "upper",
            Self::Title => "title",
            Self::Toggle => "toggle",
        }
    }
}

/// The choices in Home › Font › Change Case's menu, each written in its own case as in Word.
pub const CASE_MENU: [(&str, TextCase); 5] = [
    ("Sentence case.", TextCase::Sentence),
    ("lowercase", TextCase::Lower),
    ("UPPERCASE", TextCase::Upper),
    ("Capitalize Each Word", TextCase::Title),
    ("tOGGLE cASE", TextCase::Toggle),
];

/// How pictures can be written, for Settings › Options › Picture format and Image › Image
/// Format's menu.
pub const PICTURE_FORMATS: [(&str, PictureSyntax); 2] = [
    ("SharePoint KB format", PictureSyntax::SharePoint),
    ("Standard Markdown", PictureSyntax::Standard),
];

/// The formatting where the cursor is, as the page reports it, for the ribbon.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SelectionState {
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
    pub highlight: bool,
    pub code: bool,
    pub kind: ParagraphKind,
    pub list: Option<ListKind>,
    pub has_selection: bool,
    /// The table the cursor is in, if any: the Table Layout tab shows while there is one.
    pub table: Option<TableState>,
    /// A diagram is selected: the Diagram tab shows while one is.
    pub diagram: bool,
}

/// Where the cursor is in a table, as the page reports it, for the Table Layout tab.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableState {
    /// The cursor's row (0 is the header row) and column.
    pub row: usize,
    pub column: usize,
    /// How many rows, the header row with them, and columns the table has.
    pub rows: usize,
    pub columns: usize,
    /// The cursor's column's alignment.
    pub align: Alignment,
}

/// Table Layout's commands, run by the page (see `tableCommand` in `web/editor.js`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TableCommand {
    SelectCell,
    SelectRow,
    SelectColumn,
    SelectTable,
    RowAbove,
    RowBelow,
    ColumnLeft,
    ColumnRight,
    DeleteRow,
    DeleteColumn,
    DeleteTable,
    /// Split Table: the cursor's row and those below it become a new table.
    Split,
    /// The alignment of the selected columns, which Markdown keeps (`:--`, `:-:`, `--:`).
    Align(Alignment),
    /// The rows under the header, by the cursor's column.
    Sort { descending: bool },
    /// Convert to Text: a paragraph per row, its cells separated by tabs or commas.
    ToText { commas: bool },
}

impl TableCommand {
    /// The message that asks the page to run it.
    fn message(self) -> Value {
        let action = |action: &str| json!({ "name": "table", "action": action });
        match self {
            Self::SelectCell => action("selectCell"),
            Self::SelectRow => action("selectRow"),
            Self::SelectColumn => action("selectColumn"),
            Self::SelectTable => action("selectTable"),
            Self::RowAbove => action("rowAbove"),
            Self::RowBelow => action("rowBelow"),
            Self::ColumnLeft => action("columnLeft"),
            Self::ColumnRight => action("columnRight"),
            Self::DeleteRow => action("deleteRow"),
            Self::DeleteColumn => action("deleteColumn"),
            Self::DeleteTable => action("deleteTable"),
            Self::Split => action("split"),
            Self::Align(alignment) => json!({
                "name": "table",
                "action": "align",
                "align": match alignment {
                    Alignment::None => "none",
                    Alignment::Left => "left",
                    Alignment::Center => "center",
                    Alignment::Right => "right",
                },
            }),
            Self::Sort { descending } => {
                json!({ "name": "table", "action": "sort", "descending": descending })
            }
            Self::ToText { commas } => json!({
                "name": "table",
                "action": "toText",
                "separator": if commas { "comma" } else { "tab" },
            }),
        }
    }
}

/// The page's report of the table at the cursor (see `tableState` in `web/editor.js`).
fn read_table_state(table: &Value) -> Option<TableState> {
    let number = |name: &str| table[name].as_u64().map(|n| n as usize);
    Some(TableState {
        row: number("row")?,
        column: number("column")?,
        rows: number("rows")?,
        columns: number("columns")?,
        align: match table["align"].as_str() {
            Some("left") => Alignment::Left,
            Some("center") => Alignment::Center,
            Some("right") => Alignment::Right,
            _ => Alignment::None,
        },
    })
}

/// The Table Layout tab's name.
pub const TABLE_LAYOUT: &str = "Table Layout";

/// The Link tab's name.
pub const LINK_TAB: &str = "Link";

/// The Diagram tab's name.
pub const DIAGRAM_TAB: &str = "Diagram";

/// The Diagram tab's commands, for the selected diagram (see `diagramCommand` in `web/editor.js`).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagramCommand {
    /// The diagram panel: the diagram's form, beside the page.
    Edit,
    Delete,
    /// Export Diagram: the diagram alone, as a file of its own (see `export_diagram`).
    Export(DiagramFormat),
}

impl DiagramCommand {
    /// The message that asks the page to run it (Export is not the page's: see `run`).
    fn message(self) -> Value {
        let action = match self {
            Self::Edit => "edit",
            Self::Delete => "remove",
            Self::Export(_) => "export",
        };
        json!({ "name": "diagram", "action": action })
    }
}

/// What Diagram › Export Diagram writes the diagram as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DiagramFormat {
    Png,
    Pdf,
    Jpeg,
    Svg,
}

/// The formats in Diagram › Export Diagram: label and format.
pub const DIAGRAM_FORMATS: [(&str, DiagramFormat); 4] = [
    ("PNG Picture (.png)", DiagramFormat::Png),
    ("PDF (.pdf)", DiagramFormat::Pdf),
    ("JPEG Picture (.jpg)", DiagramFormat::Jpeg),
    ("SVG Drawing (.svg)", DiagramFormat::Svg),
];

/// The link at the cursor, as the page reports it (see `linkState` in `web/editor.js`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkState {
    /// A `[[Page name]]` link to another Knowledge Base page, not a web address.
    pub page: bool,
    /// The web address, or the page's name.
    pub href: String,
    /// The link's text.
    pub text: String,
}

fn read_link_state(link: &Value) -> Option<LinkState> {
    Some(LinkState {
        page: link["kind"].as_str()? == "page",
        href: link["href"].as_str()?.to_string(),
        text: link["text"].as_str().unwrap_or_default().to_string(),
    })
}

/// The Image tab's name.
pub const IMAGE_TAB: &str = "Image";

/// The picture or video selected in the page, for the Image tab.
#[derive(Clone, Debug, PartialEq)]
pub struct ImageState {
    /// Where it is in the page.
    pub pos: i32,
    pub media: Media,
}

fn read_image_state(image: &Value) -> Option<ImageState> {
    Some(ImageState {
        pos: i32::try_from(image["pos"].as_i64()?).ok()?,
        media: Media {
            attributes: read_attributes(&image["attributes"]),
            syntax: if image["standard"].as_bool() == Some(true) {
                PictureSyntax::Standard
            } else {
                PictureSyntax::SharePoint
            },
        },
    })
}

/// A picture's attributes, as the page has them: pairs of name and value.
fn read_attributes(attributes: &Value) -> Vec<(String, String)> {
    attributes
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|pair| Some((pair[0].as_str()?.to_string(), pair[1].as_str()?.to_string())))
        .collect()
}

/// The Image tab's commands, for the selected picture or video.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ImageCommand {
    /// The dialog for its address and alt text.
    Edit,
    Remove,
    /// Write it this way.
    Format(PictureSyntax),
}

/// The Link tab's commands: Word's right-click menu for a hyperlink.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LinkCommand {
    /// The link dialog, filled in with the link's address and text.
    Edit,
    /// A web address, in the default browser.
    Open,
    /// The address, or the page's name, on the clipboard.
    Copy,
    /// Takes the link away and keeps its text.
    Remove,
}

/// Home › Clipboard: WordPad's, in either view of the page.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ClipboardCommand {
    Cut,
    Copy,
    Paste,
    /// The text alone, without its formatting (Ctrl+Shift+V).
    PastePlain,
}

impl ClipboardCommand {
    /// The browser's editing command that does it, as its keyboard shortcut does.
    pub fn name(self) -> &'static str {
        match self {
            Self::Cut => "cut",
            Self::Copy => "copy",
            Self::Paste => "paste",
            Self::PastePlain => "pasteAndMatchStyle",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        [Self::Cut, Self::Copy, Self::Paste, Self::PastePlain]
            .into_iter()
            .find(|command| command.name() == name)
    }
}

/// The choices in Home › Clipboard › Paste's menu: label and command.
pub const PASTE_MENU: [(&str, Command); 2] = [
    ("Paste", Command::Clipboard(ClipboardCommand::Paste)),
    ("Paste as Plain Text", Command::Clipboard(ClipboardCommand::PastePlain)),
];

/// Home › Theme's menu: before the text theme in use, and its last choice.
pub const THEME_CHECK: &str = "\u{2713}  ";
pub const THEME_MANAGER: &str = "Theme Manager…";

/// The choices in Table Layout's menus (Select, Delete, Sort, Convert to Text), by label.
pub const TABLE_MENUS: [(&str, TableCommand); 11] = [
    ("Select Cell", TableCommand::SelectCell),
    ("Select Column", TableCommand::SelectColumn),
    ("Select Row", TableCommand::SelectRow),
    ("Select Table", TableCommand::SelectTable),
    ("Delete Columns", TableCommand::DeleteColumn),
    ("Delete Rows", TableCommand::DeleteRow),
    ("Delete Table", TableCommand::DeleteTable),
    ("Sort Ascending (A to Z)", TableCommand::Sort { descending: false }),
    ("Sort Descending (Z to A)", TableCommand::Sort { descending: true }),
    ("Separate Text with Tabs", TableCommand::ToText { commas: false }),
    ("Separate Text with Commas", TableCommand::ToText { commas: true }),
];

/// A heading in the page: its level, text, and the position to put the cursor at.
#[derive(Clone, Debug, PartialEq)]
pub struct HeadingInfo {
    pub level: u8,
    pub text: String,
    pub position: i32,
    /// Whether it is on the page itself, not in a list or a quote: it has a section to move.
    pub top: bool,
}

/// A heading as it was when the app last read the page: by index, with its text.
type KnownHeading = (usize, String);

/// What is said about the open document's GitHub Markdown.
#[derive(Clone, Debug, PartialEq)]
pub struct GitHubNote {
    pub text: String,
    /// With the button that changes it to SharePoint's form.
    pub offer: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Command {
    New,
    Open,
    /// File › Open recent, by index in the list.
    OpenRecent(usize),
    /// File › Open recent › Remove from list: take the file at this index off the list.
    RemoveRecent(usize),
    /// File › Open recent › Clear list.
    ClearRecent,
    Save,
    SaveAs,
    /// File › Import: a Word document as a new page.
    Import,
    /// File › Export As: a copy of the page in another format.
    Export(ExportFormat),
    /// File › Rename: rename the open file where it is.
    Rename,
    /// Share, and File › Online Options › View Online and Version History: OneDrive's own
    /// commands for a file it syncs (see `cloud`).
    Cloud(cloud::Action),
    /// File › Open › Open Parent Folder: the open file's folder in File Explorer.
    OpenParentFolder,
    /// Help › About: Settings › About (the version, what the app is, where it lives).
    About,
    /// Help › Report an Issue, and Settings › About: the project's issues on GitHub, after
    /// saying so.
    ReportIssue,
    /// Open a web page in the default browser.
    OpenUrl(&'static str),
    Undo,
    Redo,
    /// Home › Clipboard: cut, copy or paste in the page.
    Clipboard(ClipboardCommand),
    Inline(InlineCommand),
    /// Home › Font › Change Case.
    ChangeCase(TextCase),
    /// Home › Font › Clear Formatting: the selected text as plain paragraphs, with the lines of
    /// text pasted from a PDF joined.
    ClearFormatting,
    /// The Image tab: a command for the selected picture or video.
    Image(ImageCommand),
    /// Document Properties › Markdown format: write every picture on the page as standard Markdown.
    PicturesToStandard,
    /// Write the document's GitHub pictures and equations as SharePoint does.
    GitHubToSharePoint,
    Kind(ParagraphKind),
    List(ListKind),
    ToggleDone,
    Indent,
    Outdent,
    Link,
    PageLink,
    Insert(Insert),
    /// Table Layout: a command for the table the cursor is in.
    Table(TableCommand),
    /// The Link tab: a command for the link the cursor is in.
    LinkAction(LinkCommand),
    /// The Diagram tab: a command for the selected diagram.
    Diagram(DiagramCommand),
    /// File › Document Properties: Settings › Document Properties.
    Properties,
    ToggleNavigation,
    /// View › Markdown Syntax: show or hide the syntax pane, in the Markdown view only.
    ToggleSyntax,
    /// Open the Document Editor on its Find or Replace tab (Ctrl+F, Ctrl+H).
    Search(ExplorerTab),
    Zoom(Zoom),
    /// View › Theme.
    Theme(theme::ThemeChoice),
    /// View › Switch Background: a dark page, or white again.
    SwitchBackground,
    /// Home › Styles: use a text theme, by index in `themes::Library::all`.
    TextTheme(usize),
    /// Home › Styles › Theme Manager: Settings › Theme Manager.
    ThemeManager,
    /// Open the Document Editor on one of its tools, or close it if that tool is showing.
    Explorer(ExplorerTab),
    Mode(Mode),
}

/// The formats in File › Export As: label and format.
pub const EXPORT_FORMATS: [(&str, ExportFormat); 4] = [
    ("Microsoft Word (.docx)", ExportFormat::Word),
    ("OpenDocument Text (.odt)", ExportFormat::OpenDocument),
    ("PDF (.pdf)", ExportFormat::Pdf),
    ("Web Page (.html)", ExportFormat::Html),
];

/// The choices in File › Open: label and command.
pub const OPEN_MENU: [(&str, Command); 2] = [
    ("Open Document", Command::Open),
    ("Open Parent Folder", Command::OpenParentFolder),
];

/// The choices in File › Online Options: label and command.
pub const ONLINE_MENU: [(&str, Command); 2] = [
    ("View Online", Command::Cloud(cloud::Action::ViewOnline)),
    ("Version History", Command::Cloud(cloud::Action::VersionHistory)),
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Insert {
    Table,
    Image,
    Video,
    Code,
    Mermaid,
    Equation,
    Divider,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DialogKind {
    Link,
    PageLink,
    Image,
    Video,
    /// A picture or video's address and alt text, for the one at this page position.
    EditMedia(i32),
    Discard(Pending),
    /// File › Rename: the new file name.
    Rename,
    /// Document Properties › Edit Dictionary: the words, one on each line.
    Dictionary,
    /// Navigation › Move section: this heading, before one of these or (None) to the end. The
    /// field is the index of the place chosen.
    MoveSection {
        heading: KnownHeading,
        places: Vec<Option<KnownHeading>>,
    },
    /// Export needs Pandoc, and there is none, or (for this reason) not one that can be used.
    PandocMissing(Option<String>),
    /// The page was exported to this file; the fields are what to know about it.
    Exported(PathBuf),
    /// This Word document was imported; the fields are what to know about it.
    Imported(PathBuf),
    /// Settings › Theme Manager › Delete: the theme of this name, after asking.
    DeleteTheme(String),
    /// Document Properties › Theme › Apply: name this theme in the document (None: no theme)
    /// and save it, after saying so. The field is "1" once "Don't show this again" is checked.
    ApplyDocumentTheme(Option<String>),
    /// Settings › Property Templates › Delete: the template of this name, after asking.
    DeletePropertyTemplate(String),
    /// The property template shown has changes that are not saved: save them, or not, then do
    /// this.
    UnsavedPropertyTemplate(property_templates::TemplateAction),
    /// Report an Issue: the browser opens the project's issues, which need a GitHub account.
    ReportIssue,
    /// This newer version is downloaded: install it now (which restarts the app), when the app
    /// closes, or later?
    Update(crate::update::Update),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Pending {
    Open,
    /// Open this file (File › Open recent).
    OpenFile(PathBuf),
    /// File › Import: choose a Word document and import it.
    Import,
    Close,
    /// Run one of OneDrive's commands on the file, once it is saved.
    Cloud(cloud::Action),
    /// Install this update, which closes the app.
    Update(crate::update::Update),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Dialog {
    pub kind: DialogKind,
    pub fields: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum Msg {
    /// The page's WebView2 is on screen: start it.
    PageInit,
    /// The WebView2 has its core.
    PageCore(crate::webview::CoreWebView2),
    /// A message from the page, as JSON.
    Page(String),
    /// The page's reply about its right-click menu, with the corrections for the word in it.
    MenuReady(Value),
    /// A correction chosen in that menu.
    MenuCorrection(style_menu::Correction),
    Failed(String),
    /// A window-wide shortcut, from wherever focus is.
    AppShortcut(Shortcut),
    Command(Command),
    /// A click in the ribbon's "More" menu, by label.
    MoreMenu(String),
    StyleChosen(Option<usize>),
    /// A style chosen in the page's right-click menu.
    MenuStyle(ParagraphKind),
    Tab(Option<String>),
    PropertyKey(usize, String),
    PropertyValue(usize, String),
    AddProperty,
    RemoveProperty(usize),
    /// Document Properties › Edit Dictionary.
    EditDictionary,
    /// Document Properties › Theme: by index in its list, where None comes first, then the
    /// themes of `themes::Library::all`.
    DocumentTheme(Option<usize>),
    /// Document Properties › Theme › Apply: put the theme chosen in the document, and use it.
    ApplyDocumentTheme,
    /// Document Properties › Custom properties: by index in `property_templates::Library::templates`.
    DocumentTemplate(Option<usize>),
    /// Document Properties › Custom properties › Apply: put the template's properties in the document.
    ApplyDocumentTemplate,
    RawProperties(String),
    DialogField(usize, String),
    DialogClosed(ContentDialogResult),
    CloseRequested,
    /// The problem bar above the page was closed.
    DismissProblem,
    WindowSize(WindowSize),
    /// The window's theme changed (Windows' app mode, or View › Theme).
    ColorScheme(ColorScheme),
    /// Windows' colors changed (the accent, in Settings › Personalization › Colors).
    ColorsChanged,
    /// Dragging the Document Editor's edge: pressed, moved, released.
    SplitterPressed(PointerEventInfo),
    SplitterMoved(PointerEventInfo),
    SplitterReleased,
    /// A choice in the ribbon chevron menu, by label (it may carry a check mark).
    RibbonLayout(String),
    /// File › Open recent was pressed: its list opens, with no X showing yet.
    RecentOpened,
    /// The pointer moved onto this row of File › Open recent's list (its X shows), or off it.
    RecentHover(usize),
    RecentLeft(usize),
    /// A file chosen in File › Open recent's list: the list closes, then it opens.
    RecentChosen(Command),
    /// A choice in File › Export As, by label.
    Export(String),
    /// A choice in Diagram › Export Diagram, by label (see `DIAGRAM_FORMATS`).
    ExportDiagram(String),
    /// A choice in File › Open or File › Online Options, by label (see `OPEN_MENU` and
    /// `ONLINE_MENU`).
    FileMenu(String),
    /// A choice in Home › Clipboard › Paste's menu, by label (see `PASTE_MENU`).
    PasteMenu(String),
    /// A choice in Home › Theme's menu, by label: a text theme, or Theme Manager.
    ThemeMenu(String),
    /// A choice in Home › Font › Change Case's menu, by label (see `CASE_MENU`).
    CaseMenu(String),
    /// A choice in Image › Image Format's menu, by label (see `PICTURE_FORMATS`; it may carry a
    /// check mark).
    ImageFormat(String),
    /// A choice in one of Table Layout's menus, by label (see `TABLE_MENUS`).
    TableMenu(String),
    /// A choice in the Share button's menu, by label (see `cloud::SHARE_MENU`).
    ShareMenu(String),
    /// OneDrive's command ran, or why it could not.
    CloudDone(cloud::Action, Result<(), String>),
    /// The file that OneDrive's temporary copy (the first path) is of was looked for.
    OriginalFound(PathBuf, Option<PathBuf>),
    /// A choice in View › Theme, or Settings › App Appearance › App theme.
    ThemeChosen(Option<usize>),
    /// Settings › App Appearance › Accent color: by index in `theme::ACCENT_CHOICES`, and one of the
    /// Windows colors under it.
    AccentChoice(Option<usize>),
    AccentColor(Color),
    /// The window has shown its other theme for long enough (see `Editor::update_accent`).
    AccentShown,
    /// The status bar zoom slider moved (its position, 0 to 100).
    ZoomSlider(f64),
    /// A percentage picked in the View tab's zoom box.
    ZoomPreset(Option<usize>),
    /// A click on a heading in the Navigation pane, by index: go to it, or with Ctrl or Shift,
    /// select it.
    HeadingClicked(usize),
    /// The Navigation pane's menu was asked for on a heading.
    HeadingMenu(heading_menu::Place),
    /// A choice in that menu: the selected headings' new level, or `None` to make them
    /// paragraphs.
    HeadingLevel(Option<u8>),
    /// Move section in that menu, for the heading at this index: asks where to.
    MoveSection(usize),
    /// The bar about the document's GitHub Markdown was closed.
    DismissGitHub,
    ExplorerTab(Option<String>),
    Query(String),
    Replacement(String),
    MatchCase(bool),
    WholeWords(bool),
    GoToMatch(usize),
    /// The Spelling pane, by issue: go to it, pick a suggestion, change it, change every
    /// instance of the same misspelling, ignore it here, ignore the word everywhere.
    SpellGoTo(usize),
    /// The misspellings in the page's prose, from the background check with this number (`Err`:
    /// why there is none).
    Spelled(u64, std::sync::Arc<Value>, Result<spelling::Found, String>),
    SpellChoose(usize, usize),
    SpellChange(usize),
    SpellChangeAll(usize),
    SpellIgnore(usize),
    SpellIgnoreAll(usize),
    /// Apply the chosen (or first) suggestion to every misspelling that has one.
    SpellApplyAll,
    /// The Accessibility pane: check the page again, go to an issue, or fix it.
    AccessibilityCheck,
    AccessibilityGoTo(usize),
    AccessibilityFix(usize),
    NextMatch,
    PreviousMatch,
    ReplaceOne,
    ReplaceAll,
    /// The empty Headings tab's "Show me how": point to the Styles box.
    ShowMeHow,
    ToggleOutline(OutlineKey),
    /// The gear at the right of the tabs: show the Settings page over the window.
    OpenSettings,
    /// The title bar's back button: leave Settings for the page again.
    CloseSettings,
    /// A category picked down the left of Settings, by tag.
    SettingsCategory(Option<String>),
    /// An item in Settings' categories was chosen, by its tag, even if it was already selected.
    SettingsLink(String),
    /// Settings › Options › Show heading styles in Navigation.
    HeadingStyles(bool),
    /// Settings › Options › Always show the Document Editor.
    DocumentEditor(bool),
    /// Settings › Options › Ask before applying a document theme.
    AskDocumentTheme(bool),
    /// Settings › Theme Manager › Default theme: by index in its list, where "Last used" comes
    /// first, then the themes of `themes::Library::all`.
    DefaultTextTheme(Option<usize>),
    /// Settings › Options › Picture format, by index in `PICTURE_FORMATS`.
    DefaultPictureFormat(Option<usize>),
    /// The "Saved" tag has shown for long enough.
    HideSavedTag,
    /// Settings › Options › Space below the cursor, by index in `CURSOR_SPACES`.
    CursorSpace(Option<usize>),
    /// Settings › Theme Manager: use a theme (by index in `Library::all`); copy the one in use
    /// into a new theme; rename it; ask to delete it, which `DialogKind::DeleteTheme` confirms;
    /// import a theme file; export the theme in use to one.
    TextTheme(Option<usize>),
    NewTextTheme,
    TextThemeName(String),
    DeleteTextTheme,
    ImportTextTheme,
    ExportTextTheme,
    /// A style of the theme in use (by index in `themes::PARTS`): show or hide its controls,
    /// and change its font (by index in the list of fonts), weight (by index in
    /// `themes::WEIGHTS`), size in pixels or color; or make it SharePoint's again.
    ThemeStyleOpen(usize, bool),
    ThemeFont(usize, Option<usize>),
    ThemeWeight(usize, Option<usize>),
    ThemeSize(usize, Option<f64>),
    ThemeColor(usize, Color),
    ResetThemeStyle(usize),
    /// Settings › Property Templates: show a template (by index in `Library::templates`); make
    /// an empty one, or one from the document's properties; rename the one shown; change its
    /// YAML; ask to delete it, which `DialogKind::DeletePropertyTemplate` confirms; import a
    /// template file; export the one shown to one.
    PropertyTemplate(Option<usize>),
    NewPropertyTemplate,
    NewPropertyTemplateFromDocument,
    PropertyTemplateName(String),
    PropertyTemplateYaml(String),
    /// Settings › Property Templates › Save and Discard changes: the name and YAML typed.
    SavePropertyTemplate,
    DiscardPropertyTemplateChanges,
    DeletePropertyTemplate,
    ImportPropertyTemplate,
    ExportPropertyTemplate,
    /// Settings › Options › Default app for Markdown files: choose it in Windows Settings.
    ChooseDefaultApp,
    /// The pointer came to the Settings page, perhaps back from Windows Settings.
    CheckDefaultApp,
    /// Settings › About › Check for updates (or, once one is downloaded, Install and restart).
    CheckForUpdates,
    /// Settings › About › Check for updates automatically.
    CheckUpdatesAtStart(bool),
    /// Time to show how far the check or download has got (see `updates`).
    UpdateTick,
    /// A check for updates finished; whether the user asked for it, and what it found.
    UpdateChecked(bool, Result<crate::update::Found, String>),
    /// Pandoc was looked for, to export this Markdown with, and its diagrams as drawn (to this
    /// file, if known).
    ExportReady(
        ExportFormat,
        String,
        crate::pandoc::Diagrams,
        Option<PathBuf>,
        Result<crate::pandoc::Pandoc, crate::pandoc::Missing>,
    ),
    /// The steps of a PDF (see `pdf`): its HTML was made, there is a WebView2 to print it, the
    /// HTML is loaded there.
    PdfPrepared(PathBuf, Result<pdf::Prepared, String>),
    PdfView(Result<crate::webview::CoreWebView2Controller, String>),
    PdfLoaded(Result<(), String>),
    /// The page was exported to this file, or why it was not.
    Exported(PathBuf, Result<crate::pandoc::Notes, String>),
    /// This Word document was read, with the Pandoc found to read it, or why it was not.
    Imported(
        PathBuf,
        Result<crate::pandoc::Pandoc, crate::pandoc::Missing>,
        Option<Result<crate::pandoc::Import, String>>,
    ),
    /// Settings › Options › Pandoc: look for it, the results of that (by number), choose where
    /// it is, find it again without that, copy the command that installs it, get it.
    CheckPandoc,
    PandocChecked(
        u32,
        Result<crate::pandoc::Pandoc, crate::pandoc::Missing>,
    ),
    ChoosePandoc,
    ForgetPandoc,
    CopyPandocCommand,
    GetPandoc,
}

/// What a copy of the page's content was asked for.
#[derive(Debug)]
enum Purpose {
    /// Write it to this file, then carry on with what was waiting for the save.
    Save {
        path: PathBuf,
        then: Option<Pending>,
    },
    /// Export it in a format, to this file if it is known already.
    Export(ExportFormat, Option<PathBuf>),
    /// The diagrams in this Markdown, drawn for its export (see `Editor::draw_diagrams`).
    Diagrams(ExportFormat, String, Option<PathBuf>),
    /// The selected diagram, drawn to export it alone (see `Editor::export_diagram`).
    Diagram(DiagramFormat),
    /// Show it as Markdown.
    ToSource,
    /// Show the Markdown typed in the source view as the visual page.
    ToVisual,
    /// Check its prose for spelling.
    Spelling,
    /// Check its parts for accessibility.
    Accessibility,
    /// Add this word to the dictionary in the Markdown view's front matter.
    AddToDictionary(String),
    /// Show the dictionary in the Markdown view's front matter in its dialog.
    EditDictionary,
    /// Make these words the dictionary in the Markdown view's front matter.
    SetDictionary(Vec<String>),
    /// Write its pictures this way.
    PicturesToStandard,
    /// Give these headings of the Markdown view (by index, with their text) a new level, or
    /// make them paragraphs.
    HeadingLevel {
        headings: Vec<(usize, String)>,
        level: Option<u8>,
    },
    /// Move this heading of the Markdown view, and what is under it, before another or to the
    /// end.
    MoveSection {
        heading: KnownHeading,
        before: Option<KnownHeading>,
    },
    /// Write its GitHub pictures and equations as SharePoint does.
    GitHubToSharePoint,
}

/// Said when Navigation › Move section could not be done.
const NOT_MOVED: &str =
    "That section could not be moved there. Cut and paste it in the page instead.";

/// The app's name, in the title bar and Settings › About.
pub const APP_NAME: &str = "Marimba Markdown";
/// The last entry in File › Open recent.
pub const CLEAR_RECENT: &str = "Clear list";
/// File › Open recent's tooltip.
pub const RECENT_TIP: &str = "Open a file you opened or saved lately";
/// The tooltip on the X that takes a file off Open recent's list.
const RECENT_REMOVE_TIP: &str = "Remove from list";

/// Sets a tooltip, and with `bare` no padding, on a button's native control: what Reactor will
/// not set. Once for each control; `hooked` holds the last one's address.
fn hook_button(
    button: &ElementRef<Button>,
    hooked: &Rc<std::cell::Cell<usize>>,
    tip: &'static str,
    bare: bool,
) {
    let hooked = Rc::clone(hooked);
    _ = button.request_native_object(move |result| {
        let Ok(object) = result else { return };
        let address = windows_core::Interface::as_raw(&object) as usize;
        if hooked.get() == address {
            return;
        }
        let set = (|| {
            if bare {
                let control: crate::winui::IControl = windows_core::Interface::cast(&object)?;
                control.SetPadding(crate::winui::Thickness::default())?;
            }
            let text = windows_reference::IReference::<windows_core::HSTRING>::from(tip);
            let text: windows_core::IInspectable = windows_core::Interface::cast(&text)?;
            let target: crate::winui::DependencyObject = windows_core::Interface::cast(&object)?;
            crate::winui::ToolTipService::SetToolTip(&target, &text)
        })();
        match set {
            Ok(()) => hooked.set(address),
            Err(error) => crate::log::log!("Button tooltip ({tip}): {error}"),
        }
    });
}
/// How wide File › Open recent's list may be, and its flyout around it (the list, its padding
/// and border).
pub const RECENT_LIST_MAX_WIDTH: f64 = 680.0;
const RECENT_FLYOUT_MAX_WIDTH: f64 = RECENT_LIST_MAX_WIDTH + 40.0;

/// Lets File › Open recent's flyout be as wide as its list. WinUI keeps a flyout to 456 pixels
/// (`FlyoutThemeMaxWidth`), less than a list of long file names needs, which it then scrolls
/// sideways, cutting off each row's X. Reactor has no way to style the flyout, so once the list
/// is laid out in it (before it is drawn) the flyout around it is given more room. The list is
/// built with the button, before it opens, so this has it in time. `list` is its Clear list
/// button (Reactor refers to no panel), from which the presenter is found the same way.
fn hook_recent_list(list: &ElementRef<Button>, hooked: &Rc<std::cell::Cell<usize>>) {
    use crate::winui::{DependencyObject, IFrameworkElement, VisualTreeHelper};
    use windows_core::Interface;
    let hooked = Rc::clone(hooked);
    _ = list.request_native_object(move |result| {
        let Ok(object) = result else { return };
        let address = Interface::as_raw(&object) as usize;
        if hooked.get() == address {
            return;
        }
        let hook = (|| {
            let element: IFrameworkElement = object.cast()?;
            let start: DependencyObject = object.cast()?;
            let revoker = element.SizeChanged(move |_, _| {
                // Up from the list to the flyout's presenter, which has the limit.
                let mut node = start.clone();
                for _ in 0..32 {
                    let Ok(parent) = VisualTreeHelper::GetParent(&node) else {
                        return;
                    };
                    let class = parent
                        .cast::<windows_core::IInspectable>()
                        .and_then(|parent| parent.GetRuntimeClassName())
                        .map(|name| name.to_string_lossy())
                        .unwrap_or_default();
                    if class == "Microsoft.UI.Xaml.Controls.FlyoutPresenter" {
                        if let Ok(presenter) = parent.cast::<IFrameworkElement>()
                            && presenter.MaxWidth().is_ok_and(|w| w < RECENT_FLYOUT_MAX_WIDTH)
                        {
                            _ = presenter.SetMaxWidth(RECENT_FLYOUT_MAX_WIDTH);
                        }
                        return;
                    }
                    node = parent;
                }
            })?;
            // The handler lives as long as the list does.
            std::mem::forget(revoker);
            windows_core::Result::Ok(())
        })();
        match hook {
            Ok(()) => hooked.set(address),
            Err(error) => crate::log::log!("Open recent's list could not be widened: {error}"),
        }
    });
}

/// The version, from Cargo.toml.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
/// The app's icon, rendered from assets/marimba-markdown-16.svg and marimba-markdown.svg.
/// The 16px design for the title bar, at up to 300% scale.
pub const APP_ICON_SMALL: &[u8] = include_bytes!("../../assets/marimba-markdown-titlebar.png");
/// The full design, large, for Settings › About.
pub const APP_ICON_LARGE: &[u8] = include_bytes!("../../assets/marimba-markdown-about.png");
/// The same icon as build.rs embeds in the exe for Explorer.
const APP_ICON_ICO: &[u8] = include_bytes!("../../assets/marimba-markdown.ico");

/// The window's icon file, for the taskbar and Alt+Tab. WinUI's AppWindow takes only a path to
/// an .ico, so the copy built into the exe is written beside the settings (when it differs).
pub fn window_icon_path() -> Option<&'static str> {
    static PATH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        let folder = PathBuf::from(std::env::var_os("APPDATA")?).join(APP_NAME);
        let path = folder.join("app.ico");
        if std::fs::read(&path).ok().as_deref() != Some(APP_ICON_ICO) {
            std::fs::create_dir_all(&folder).ok()?;
            std::fs::write(&path, APP_ICON_ICO).ok()?;
        }
        path.into_os_string().into_string().ok()
    })
    .as_deref()
}

/// The app's name before it was Marimba Markdown: its folders under %APPDATA% and %LOCALAPPDATA%
/// had that name.
const OLD_APP_NAME: &str = "SharePoint Article Manager";

/// The first time the app runs as Marimba Markdown, gives the folders it kept its settings,
/// recent files, themes and WebView2 data in under its old name the new name.
fn move_old_folders() {
    for variable in ["APPDATA", "LOCALAPPDATA"] {
        let Some(base) = std::env::var_os(variable).map(PathBuf::from) else {
            continue;
        };
        let (old, new) = (base.join(OLD_APP_NAME), base.join(APP_NAME));
        if new.exists() || !old.is_dir() {
            continue;
        }
        let Err(error) = std::fs::rename(&old, &new) else {
            crate::log::log!("moved {} to {}", old.display(), new.display());
            continue;
        };
        crate::log::log!("could not move {}: {error}", old.display());
        // A copy of the app under its old name may still be open: the settings, recent files and
        // themes are copied instead.
        if variable == "APPDATA" && std::fs::create_dir_all(&new).is_ok() {
            for entry in std::fs::read_dir(&old).into_iter().flatten().flatten() {
                if entry.path().is_file() {
                    _ = std::fs::copy(entry.path(), new.join(entry.file_name()));
                }
            }
        }
    }
}

/// Sets up what the page needs before the window opens (see `page::prepare_environment`).
pub fn prepare() {
    move_old_folders();
    page::prepare_environment();
    // The ribbon's and menus' icons are glyphs of the Fluent icon font.
    windows_reactor::set_font_icon_setup(view::icon_font);
}

/// Where the project lives, linked from Settings › About.
pub const PROJECT_URL: &str = "https://github.com/dontthroworanges/SharePointKBArticleManager";
/// Where to report a problem with the app.
pub const ISSUES_URL: &str = "https://github.com/dontthroworanges/Marimba-Markdown/issues";
/// The categories down the left of Settings.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SettingsCategory {
    /// The open document's properties; the rest is about the app.
    Properties,
    Options,
    /// The app's own look: light or dark, and its accent color.
    Appearance,
    /// The text themes: fonts, colors, weights and sizes of headings and paragraphs.
    Themes,
    /// Sets of document properties to apply to documents.
    Templates,
    About,
}

/// Settings › Property Templates' tag, which Document Properties › Custom properties links to.
pub const TEMPLATES_TAG: &str = "templates";

/// Settings' categories: tag, name and category.
pub const SETTINGS_CATEGORIES: [(&str, &str, SettingsCategory); 6] = [
    (PROPERTIES_TAG, "Document Properties", SettingsCategory::Properties),
    ("options", "Options", SettingsCategory::Options),
    ("appearance", "App Appearance", SettingsCategory::Appearance),
    ("themes", "Theme Manager", SettingsCategory::Themes),
    (TEMPLATES_TAG, "Property Templates", SettingsCategory::Templates),
    ("about", "About", SettingsCategory::About),
];

/// Document Properties' tag in Settings' categories.
pub const PROPERTIES_TAG: &str = "properties";

/// The sections of Settings › Document Properties, linked to under it in the categories: tag and
/// name.
pub const PROPERTY_SECTIONS: [(&str, &str); 5] = [
    ("properties-custom", "Custom properties"),
    ("properties-dictionary", "Dictionary"),
    ("properties-theme", "Theme"),
    ("properties-markdown", "Markdown format"),
    ("properties-file", "File properties"),
];

/// The choices made in Settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// Show each heading's style, such as (H2), after its name in the Navigation pane.
    pub heading_styles: bool,
    /// Open the Document Editor pane at every start.
    pub document_editor: bool,
    /// Ask, before Document Properties › Theme › Apply, as it saves the document.
    pub ask_document_theme: bool,
    /// Say, before Report an Issue, that it opens GitHub and needs an account there.
    pub explain_issues: bool,
    /// Check GitHub for a newer version when the app starts (Settings › About).
    pub check_updates: bool,
    /// Blank page kept below the caret while typing, in percent of the window's height.
    pub cursor_space: u8,
    /// How pictures added to a page are written.
    pub picture_format: PictureSyntax,
}

/// The choices for Settings › Options › Space below the cursor: label and percent of the window.
pub const CURSOR_SPACES: [(&str, u8); 4] = [
    ("None", 0),
    ("A quarter of the window", 25),
    ("A third of the window", 33),
    ("Half the window", 50),
];
pub const DEFAULT_CURSOR_SPACE: u8 = 33;

/// Microsoft's guide to creating and editing knowledge base articles, linked from Help.
pub const KB_HELP_URL: &str =
    "https://support.microsoft.com/en-us/sharepoint/knowledge-base/create-edit-knowledge-base-manually";

/// The paragraph styles offered in the Styles box, in the order and with the names of the
/// SharePoint web editor's.
pub const STYLES: [(&str, ParagraphKind); 7] = [
    ("Heading 1", ParagraphKind::Heading(1)),
    ("Heading 2", ParagraphKind::Heading(2)),
    ("Heading 3", ParagraphKind::Heading(3)),
    ("Heading 4", ParagraphKind::Heading(4)),
    ("Heading 5", ParagraphKind::Heading(5)),
    ("Heading 6", ParagraphKind::Heading(6)),
    ("Paragraph", ParagraphKind::Normal),
];

/// Quotes have their own button, as in the web editor.
pub const QUOTE_STYLE: (&str, ParagraphKind) = ("Quote", ParagraphKind::Quote);

pub struct Editor {
    path: Option<PathBuf>,
    /// The files opened or saved lately, newest first.
    recent: Vec<PathBuf>,
    /// Markdown files open in this app, as last checked.
    is_default_app: bool,
    /// Where Pandoc is, if chosen in Settings; what was last found; and the number and task of
    /// the last check.
    pub(super) pandoc_path: Option<PathBuf>,
    pub(super) pandoc: export::PandocState,
    pandoc_checks: u32,
    pandoc_task: Option<ComponentTask>,
    /// The command that installs Pandoc was copied.
    pub(super) pandoc_copied: bool,
    /// The export under way.
    pub(super) exporting: Option<ComponentTask>,
    /// The PDF it is making.
    printing: Option<pdf::Printing>,
    /// File › Import: the Word document to read once the message is handled, the reading under
    /// way, and the folder of the last one read (where Save looks first for a page never saved).
    import_request: Option<PathBuf>,
    pub(super) importing: Option<ComponentTask>,
    import_folder: Option<PathBuf>,
    /// Settings › Theme Manager: the text themes and the one in use; as last saved; the name
    /// being typed for the theme in use (kept even while it cannot be used); and the style
    /// whose controls are open.
    pub(super) themes: crate::themes::Library,
    themes_saved: std::cell::RefCell<crate::themes::Library>,
    pub(super) theme_name: String,
    pub(super) theme_style_open: Option<usize>,
    /// Document Properties › Theme: the choice in the list (see `Msg::DocumentTheme`), until
    /// Apply puts it in the document.
    pub(super) document_theme_choice: Option<usize>,
    /// Settings › Property Templates: the templates and the one shown; as last saved; and the
    /// name and YAML typed for the one shown, until Save (the name is kept even while it cannot
    /// be used); and a number that rebuilds the list of templates when a choice in it is undone.
    pub(super) property_templates: crate::property_templates::Library,
    property_templates_saved: std::cell::RefCell<crate::property_templates::Library>,
    pub(super) property_template_name: String,
    pub(super) property_template_yaml: String,
    pub(super) template_chooser_key: u64,
    /// Document Properties › Custom properties: the choice in the list, until Apply.
    pub(super) document_template_choice: Option<usize>,
    properties: Properties,
    /// The WebView2 the page runs in, and the channel to it.
    pub(super) web: ElementRef<WebView2>,
    page: page::Page,
    /// Copies of the page's content asked for and not yet received, by request number.
    requests: HashMap<u64, Purpose>,
    next_request: u64,
    /// The view settings last sent to the page, so they go only when they change.
    sent_settings: Option<Value>,
    selection: SelectionState,
    /// The selected text, for Find and the link dialog.
    selected_text: String,
    mode: Mode,
    /// The Markdown the source view was given: back in the visual view, the page is rebuilt
    /// only if the Markdown no longer matches it.
    source_snapshot: Option<String>,
    tab: Tab,
    /// The tab selected before this one, so its underline slides in from that side.
    tab_from: Tab,
    /// The tab to go back to when the cursor leaves the table or link with its contextual tab
    /// (Table Layout, Link) selected: the one selected before it.
    tab_before_contextual: Tab,
    /// The link at the cursor, as the page reports it: the Link tab shows while there is one.
    link: Option<LinkState>,
    /// The picture or video selected in the page: the Image tab shows while one is.
    image: Option<ImageState>,
    /// Whether anything is unsaved: `page_changed` or `kept_changes`.
    dirty: bool,
    /// The page differs from the saved file, as it last said: undoing back to it clears this.
    page_changed: bool,
    /// Changes the app made outside the page (see `keep_change`), which only a save clears.
    kept_changes: bool,
    /// The page was saved by the message being handled: show the "Saved" tag.
    just_saved: bool,
    /// While the "Saved" tag shows: what takes it away again.
    saved_tag: Option<ComponentTask>,
    /// What Windows knows about the open file, for the Document Properties page.
    file_info: Option<file_info::FileInfo>,
    /// OneDrive syncs the open file, from SharePoint or OneDrive: Share and its kin can be used.
    pub(super) synced: bool,
    /// OneDrive's command to start once the message is handled, and the one under way.
    cloud_request: Option<cloud::Action>,
    cloud_task: Option<ComponentTask>,
    /// The temporary copy OneDrive made to open a SharePoint file (see `open_in_app`) that was
    /// opened last, and the same file in a synced folder, once that is found.
    original: Option<(PathBuf, Option<PathBuf>)>,
    /// The temporary copy to look for the original of, once the message is handled.
    original_request: Option<PathBuf>,
    /// Where the check for a newer version is (see `updates`), and the work doing it.
    update: updates::UpdateState,
    update_task: Option<ComponentTask>,
    /// While it runs: the percent downloaded, which the work sets and `update_tick` reads.
    update_progress: std::sync::Arc<std::sync::atomic::AtomicU8>,
    update_tick: Option<ComponentTask>,
    dialog: Option<Dialog>,
    /// What changing the open document's pictures to standard Markdown did, said in Document
    /// Properties.
    picture_note: Option<String>,
    /// The open document's GitHub Markdown: the offer to change it, or what that did.
    github: Option<GitHubNote>,
    /// The picture or video being edited in the dialog, with all its attributes.
    pending_media: Option<Media>,
    status: String,
    window: WindowRef,
    close_guard: Rc<CloseGuard>,
    window_width: f64,
    window_height: f64,
    /// The choices made in Settings.
    pub(super) options: Options,
    /// The Settings page, when it is showing over the window, and its category.
    pub(super) settings: Option<SettingsCategory>,
    /// Settings' grid, and what watches its categories for the item chosen.
    pub(super) settings_grid: ElementRef<Grid>,
    settings_hook: Rc<std::cell::RefCell<Option<settings_nav::Hook>>>,
    /// The headings of Document Properties' sections, as in `PROPERTY_SECTIONS`.
    pub(super) property_sections: [ElementRef<Grid>; PROPERTY_SECTIONS.len()],
    /// Counts the links chosen, so that only the last of several at once scrolls.
    pub(super) property_link: Rc<std::cell::Cell<u64>>,
    show_navigation: bool,
    /// View › Markdown Syntax: the pane on the right, which shows only in the Markdown view.
    show_syntax: bool,
    /// The Document Editor's width, set by dragging its right edge.
    navigation_width: f64,
    /// While the edge is dragged: where the drag started (window x) and the width then.
    resizing: Option<(f64, f64)>,
    /// The drag handle, to give it the resize cursor.
    pub(super) splitter: ElementRef<Grid>,
    /// The page's headings, for the Navigation pane.
    headings: Vec<HeadingInfo>,
    /// The words on the page, once it has counted them.
    words: Option<u64>,
    /// Headings collapsed in the Navigation pane.
    collapsed: HashSet<OutlineKey>,
    /// Headings selected in the Navigation pane, to change their style.
    selected_headings: heading_selection::HeadingSelection,
    /// The Navigation pane's list, what watches it for menu requests, and the menu last opened.
    pub(super) headings_list: ElementRef<Grid>,
    headings_hook: Rc<std::cell::RefCell<Option<heading_menu::Hook>>>,
    heading_menu: Option<heading_menu::HeadingMenu>,
    /// The page was asked to say when it is used (see `sync_page`).
    page_watched: bool,
    /// Where the cursor is, for highlighting the current heading.
    caret: Option<i32>,
    /// Which heading the cursor is under, by index, as the visual page says with the cursor;
    /// `None` before the first heading, and in the Markdown view.
    caret_heading: Option<Option<usize>>,
    /// In the Markdown view, how much longer the text is than when `headings` were found:
    /// those after the cursor have moved that far, as the cursor comes before they do.
    caret_shift: i32,
    /// The length of the Markdown text `headings` were found in, if they were.
    headings_length: Option<i32>,
    explorer_tab: ExplorerTab,
    /// What the last accessibility check found; `None` until the first one is done.
    pub(super) accessibility: Option<Rc<Vec<crate::accessibility::Issue>>>,
    /// The request for the page's parts that the next accessibility result comes from.
    last_accessibility_check: u64,
    query: String,
    replacement: String,
    match_case: bool,
    whole_words: bool,
    matches: Rc<Vec<SearchMatch>>,
    current_match: Option<usize>,
    /// A result was replaced: go to the next one when the new results come.
    advance_after_replace: bool,
    /// The Windows spell checker, created when the Spelling pane first opens.
    speller: spelling::Speller,
    /// For the page's right-click menu, which cannot wait for a check of the whole page.
    menu_speller: spelling::Speller,
    menu_task: Option<ComponentTask>,
    /// The check under way: its number, and its task once the page has sent its prose.
    spell_check: Option<(u64, Option<ComponentTask>)>,
    last_spell_check: u64,
    /// The Spelling tab was just opened: no results yet, and nothing is taken as known.
    spelling_afresh: bool,
    /// Check every paragraph again at the next check: the page's own menu, which can add a word
    /// to the Windows dictionary, was open.
    spelling_recheck: bool,
    /// The check `spelling_all` is from.
    shown_spell_check: u64,
    /// The Spelling pane was showing after the last message.
    spelling_was_shown: bool,
    /// Every misspelling in the page, and those underlined and shown in the Spelling pane
    /// (without what the user ignored), in page order.
    spelling_all: Vec<spelling::Issue>,
    spelling: Rc<Vec<spelling::Issue>>,
    /// The suggestion picked for a misspelling, by its position.
    spelling_choice: HashMap<i32, usize>,
    /// The words in the document's dictionary (see `dictionary`), and single misspellings ignored
    /// where they are (by word and which occurrence of that word it is).
    ignored_words: HashSet<String>,
    ignored_once: HashSet<(String, usize)>,
    pub(super) search_box: ElementRef<TextBox>,
    /// The text boxes for the dictionary and the YAML, whose text is not to be corrected.
    pub(super) dictionary_box: ElementRef<TextBox>,
    pub(super) yaml_box: ElementRef<TextBox>,
    /// Settings › Property Templates' YAML box.
    pub(super) template_box: ElementRef<TextBox>,
    /// Bumped to move focus to the search box once it is on screen.
    focus_search: u64,
    pub(super) root: ElementRef<Grid>,
    root_hooked: Rc<std::cell::Cell<bool>>,
    /// The commands in the ribbon's "More" menu by label, as last rendered.
    pub(super) overflow_commands: std::cell::RefCell<Vec<(String, Command)>>,
    /// Page zoom, 1.0 for 100%.
    zoom: f64,
    /// View › Page Width: the page's width follows the window's, with no upper limit
    /// (the zoom stays at 100%). Holds the zoom to go back to when it is turned off.
    page_fit: Option<f64>,
    /// Wheel movement with Ctrl held not yet turned into a zoom step (a touchpad sends a notch
    /// in pieces).
    wheel_zoom: i32,
    /// The theme picked in View › Theme.
    theme: theme::ThemeChoice,
    /// Single-line or Classic ribbon.
    ribbon_layout: RibbonLayout,
    /// The theme the window shows (Windows' app mode when following the system).
    scheme: ColorScheme,
    /// Whether the window has reported its theme yet: the first report is the theme it
    /// opened in, which leaves the page's background as it was saved.
    scheme_known: bool,
    /// The accent color in use, for the title band: Windows', or the one chosen.
    accent: Color,
    /// Settings › App Appearance: an accent color of the app's own.
    accent_choice: Option<Color>,
    /// While the window shows its other theme for a moment, so that its controls take up a new
    /// accent color (see `update_accent`): the wait for it to end.
    accent_flip: Option<ComponentTask>,
    /// The palette the caption buttons were last colored for, once that has succeeded.
    captions: Rc<std::cell::Cell<Option<theme::Palette>>>,
    /// View › Switch Background: the page is dark.
    dark_page: bool,
    /// The Styles box, and the native box last given its styled list (by address), so each
    /// new box is hooked once.
    /// The row of File › Open recent's list the pointer is over, which shows its X.
    pub(super) recent_hover: Option<usize>,
    /// File › Open recent's button, to close its list when a file is chosen.
    pub(super) recent_button: ElementRef<Button>,
    recent_button_hooked: Rc<std::cell::Cell<usize>>,
    /// The Clear list button at the foot of File › Open recent's list, and the address of the
    /// one last hooked (see `hook_recent_list`).
    pub(super) recent_list: ElementRef<Button>,
    recent_list_hooked: Rc<std::cell::Cell<usize>>,
    /// The X on each Open recent row, by index, with the address of the control last hooked.
    pub(super) recent_removes: Vec<(ElementRef<Button>, Rc<std::cell::Cell<usize>>)>,
    pub(super) styles_box: ElementRef<ComboBox>,
    styles_box_hooked: Rc<std::cell::Cell<usize>>,
    /// Something that went wrong, shown above the page until it is closed. Routine messages
    /// (saved, opened) are not shown, as in the web editor.
    problem: Option<String>,
    /// `KB_SELF_TEST`: open, round-trip through the Markdown view, save, and quit.
    self_test: Option<SelfTest>,
}

/// The environment variable that tells a window opened by New Document where to go.
const NEW_WINDOW: &str = "KB_NEW_WINDOW";

/// Identifies a heading in the Navigation pane across edits: its level, text, and which
/// occurrence of that heading it is.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct OutlineKey {
    pub level: u8,
    pub text: String,
    pub occurrence: usize,
}

/// A change of page zoom, in Word's steps of 10%.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Zoom {
    In,
    Out,
    /// A percentage.
    To(u16),
    /// Word's Page Width, on or off: the page as wide as the window leaves room for, at 100%.
    /// Turning it off goes back to the zoom from before it was turned on.
    PageWidth,
}

impl Zoom {
    /// The zoom and [`Editor::page_fit`] after this change.
    fn apply(self, zoom: f64, page_fit: Option<f64>) -> (f64, Option<f64>) {
        // Word steps to the next multiple of 10%.
        let percent = (zoom * 100.0).round();
        let target = match self {
            Self::In => ((percent / 10.0).floor() + 1.0) * 10.0,
            Self::Out => ((percent / 10.0).ceil() - 1.0) * 10.0,
            Self::To(percent) => f64::from(percent),
            Self::PageWidth => {
                return match page_fit {
                    Some(before) => (before, None),
                    None => (1.0, Some(zoom)),
                };
            }
        };
        // Any other zoom leaves Page Width, and the page goes back to its usual width.
        ((target / 100.0).clamp(MIN_ZOOM, MAX_ZOOM), None)
    }
}

/// The wheel movement of one notch of a mouse wheel; a touchpad sends smaller amounts.
const WHEEL_NOTCH: i32 = 120;

pub const MIN_ZOOM: f64 = 0.1;
pub const MAX_ZOOM: f64 = 5.0;
/// The presets in the View tab's zoom box, as percentages.
pub const ZOOM_PRESETS: [u16; 8] = [50, 75, 100, 125, 150, 200, 300, 500];
/// The View tab's Page Width button, beside the zoom box: see [`Zoom::PageWidth`].
pub const PAGE_WIDTH: &str = "Page Width";
pub const PAGE_WIDTH_TIP: &str = "Page Width: the page as wide as the window, at 100%";
/// The File tab's Document Properties button, also in the status bar beside Switch Background.
pub const PROPERTIES_TIP: &str =
    "Document Properties: the document's properties, its dictionary, and its file's details";
/// The View tab's Switch Background button, also in the status bar beside Page Width.
pub const SWITCH_BACKGROUND_TIP: &str =
    "Switch Background: show the page dark, or white again. The saved page is not changed";

/// The tabs of the Document Editor pane, as in Word's Navigation pane.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExplorerTab {
    Headings,
    Find,
    Replace,
    /// Every misspelling in the page, with suggestions.
    Spelling,
    /// What in the page is hard to read with assistive technology (see `crate::accessibility`).
    Accessibility,
}

/// One search result, at page positions (in the Markdown view, offsets in its text).
#[derive(Clone, Debug, PartialEq)]
pub struct SearchMatch {
    pub start: i32,
    pub end: i32,
    pub before: String,
    pub text: String,
    pub after: String,
}

/// One row of the Navigation pane.
#[derive(Clone, Debug)]
pub struct OutlineEntry {
    pub heading: HeadingInfo,
    pub key: OutlineKey,
    pub has_children: bool,
    pub current: bool,
}

/// Shared with the window close guard, which runs outside the component.
#[derive(Default)]
struct CloseGuard {
    dirty: std::cell::Cell<bool>,
    allow: std::cell::Cell<bool>,
    /// The window (HWND), once found, so its place can be remembered when it closes.
    window: std::cell::Cell<isize>,
    settings: std::cell::RefCell<settings::Settings>,
}

impl CloseGuard {
    /// Saves where the window is, for the next session.
    fn remember_window(&self) {
        let window = self.window.get();
        if window == 0 {
            return;
        }
        if let Some(placement) = settings::placement(window) {
            let mut settings = self.settings.borrow_mut();
            let next = settings::Settings {
                placement: Some(placement),
                ..settings.clone()
            };
            next.save_changes(&settings);
            *settings = next;
        }
    }
}

/// The steps of `KB_SELF_TEST`.
#[derive(Clone, Debug)]
struct SelfTest {
    output: PathBuf,
    step: u8,
}

impl Component for Editor {
    type Input = Option<PathBuf>;
    type Message = Msg;

    fn create(path: &Option<PathBuf>, context: &ComponentContext<Self>) -> Self {
        let saved = settings::Settings::load();
        // Before themes, Settings › Options had the size of normal text.
        let mut themes = crate::themes::Library::load(saved.paragraph_size);
        let property_templates = crate::property_templates::Library::load();
        // Without a document to open, the default theme (a document may name its own).
        if path.is_none() {
            themes.use_default();
        }
        // Before the window opens, as its controls look their colors up then.
        let accent_choice = saved.accent.as_deref().and_then(theme::parse_color);
        theme::apply_accent(accent_choice);
        let close_guard = Rc::new(CloseGuard {
            settings: std::cell::RefCell::new(saved.clone()),
            ..CloseGuard::default()
        });
        let guard = Rc::clone(&close_guard);
        let sender = context.sender();
        windows_reactor::set_window_close_guard(move |args| {
            if !guard.dirty.get() || guard.allow.get() {
                guard.remember_window();
                crate::update::install_on_close();
                return false;
            }
            let Ok(args) = windows_core::Interface::cast::<crate::winui::IWindowEventArgs>(args)
            else {
                return false;
            };
            if args.SetHandled(true).is_err() {
                return false;
            }
            sender.send(Msg::CloseRequested);
            true
        });
        let mut editor = Self {
            path: None,
            recent: recent::load(),
            is_default_app: false,
            pandoc_path: saved.pandoc.as_ref().map(PathBuf::from),
            pandoc: Default::default(),
            pandoc_checks: 0,
            pandoc_task: None,
            pandoc_copied: false,
            exporting: None,
            printing: None,
            import_request: None,
            importing: None,
            import_folder: None,
            theme_name: themes.active().name,
            document_theme_choice: None,
            themes_saved: std::cell::RefCell::new(themes.clone()),
            themes,
            theme_style_open: None,
            property_template_name: property_templates.active.clone().unwrap_or_default(),
            property_template_yaml: property_templates
                .active()
                .map(|template| template.yaml.clone())
                .unwrap_or_default(),
            template_chooser_key: 0,
            document_template_choice: None,
            property_templates_saved: std::cell::RefCell::new(property_templates.clone()),
            property_templates,
            properties: Properties::None,
            web: ElementRef::new(),
            page: page::Page::default(),
            requests: HashMap::new(),
            next_request: 1,
            sent_settings: None,
            selection: SelectionState::default(),
            selected_text: String::new(),
            mode: Mode::Visual,
            source_snapshot: None,
            tab: Tab::Home,
            tab_from: Tab::Home,
            tab_before_contextual: Tab::Home,
            link: None,
            image: None,
            dirty: false,
            page_changed: false,
            kept_changes: false,
            just_saved: false,
            saved_tag: None,
            file_info: None,
            synced: false,
            cloud_request: None,
            cloud_task: None,
            original: None,
            original_request: None,
            update: updates::UpdateState::Idle,
            update_task: None,
            update_progress: std::sync::Arc::default(),
            update_tick: None,
            dialog: None,
            picture_note: None,
            github: None,
            pending_media: None,
            status: "Ready".into(),
            window: context.window(),
            close_guard,
            window_width: 1280.0,
            window_height: 860.0,
            options: Options {
                heading_styles: saved.heading_styles,
                document_editor: saved.document_editor,
                ask_document_theme: !saved.no_document_theme_warning,
                explain_issues: !saved.no_issue_message,
                check_updates: !saved.no_update_check,
                cursor_space: saved
                    .cursor_space
                    .filter(|space| CURSOR_SPACES.iter().any(|&(_, s)| s == *space))
                    .unwrap_or(DEFAULT_CURSOR_SPACE),
                picture_format: if saved.standard_pictures {
                    PictureSyntax::Standard
                } else {
                    PictureSyntax::SharePoint
                },
            },
            settings: None,
            // Settings › Options › Always show the Document Editor.
            show_navigation: saved.document_editor,
            show_syntax: false,
            navigation_width: saved.explorer_width.unwrap_or(340.0),
            resizing: None,
            splitter: ElementRef::new(),
            headings: Vec::new(),
            words: None,
            collapsed: HashSet::new(),
            selected_headings: Default::default(),
            headings_list: ElementRef::new(),
            settings_grid: ElementRef::new(),
            settings_hook: Rc::default(),
            property_sections: std::array::from_fn(|_| ElementRef::new()),
            property_link: Rc::default(),
            headings_hook: Rc::default(),
            heading_menu: None,
            page_watched: false,
            caret: None,
            caret_heading: None,
            caret_shift: 0,
            headings_length: None,
            explorer_tab: ExplorerTab::Headings,
            accessibility: None,
            last_accessibility_check: 0,
            query: String::new(),
            replacement: String::new(),
            match_case: false,
            whole_words: false,
            matches: Rc::default(),
            current_match: None,
            advance_after_replace: false,
            speller: Default::default(),
            menu_speller: spelling::Speller::default(),
            menu_task: None,
            spell_check: None,
            last_spell_check: 0,
            spelling_afresh: true,
            spelling_recheck: false,
            shown_spell_check: 0,
            spelling_was_shown: false,
            spelling_all: Vec::new(),
            spelling: Rc::default(),
            spelling_choice: HashMap::new(),
            ignored_words: HashSet::new(),
            ignored_once: HashSet::new(),
            search_box: ElementRef::new(),
            dictionary_box: ElementRef::new(),
            yaml_box: ElementRef::new(),
            template_box: ElementRef::new(),
            focus_search: 0,
            root: ElementRef::new(),
            root_hooked: Rc::default(),
            overflow_commands: Default::default(),
            zoom: 1.0,
            page_fit: None,
            wheel_zoom: 0,
            theme: theme::THEMES
                .iter()
                .find(|(name, _)| saved.theme.as_deref() == Some(*name))
                .map_or_else(theme::ThemeChoice::default, |&(_, choice)| choice),
            ribbon_layout: RIBBON_LAYOUTS
                .iter()
                .find(|(name, _)| saved.ribbon.as_deref() == Some(*name))
                .map_or_else(RibbonLayout::default, |&(_, layout)| layout),
            dark_page: saved.dark_page,
            recent_hover: None,
            recent_button: ElementRef::new(),
            recent_button_hooked: Rc::default(),
            recent_list: ElementRef::new(),
            recent_list_hooked: Rc::default(),
            recent_removes: (0..recent::MAX)
                .map(|_| (ElementRef::new(), Rc::default()))
                .collect(),
            styles_box: ElementRef::new(),
            styles_box_hooked: Rc::default(),
            problem: None,
            scheme: ColorScheme::Light,
            scheme_known: false,
            accent: accent_choice.unwrap_or_else(theme::system_accent),
            accent_choice,
            accent_flip: None,
            captions: Rc::default(),
            self_test: std::env::var_os("KB_SELF_TEST").map(|output| SelfTest {
                output: PathBuf::from(output),
                step: 0,
            }),
        };
        match path {
            Some(path) => editor.open_path(path.clone()),
            None => editor.load(Document::default()),
        }
        // Without a file (or if it could not be opened), opening one is the likely next step.
        if editor.path.is_none() {
            editor.tab = Tab::File;
        }
        // Where this copy was made the default app before Markdown files had an icon of their
        // own, they get it now.
        std::thread::spawn(default_app::update_registration);
        editor.start_updates(context);
        // The accent can change while the app runs; the title band and highlights follow it.
        let sender = context.sender();
        if let Err(error) = theme::watch_colors(move || {
            sender.send(Msg::ColorsChanged);
        }) {
            crate::log::log!("cannot follow accent color changes: {error:?}");
        }
        editor.sync_page();
        editor
    }

    fn update(&mut self, message: Msg, context: &ComponentContext<Self>) {
        crate::log::log!("{message:?}");
        let started = std::time::Instant::now();
        self.update_inner(message, context);
        crate::log::log!(
            "  update took {:.2} ms",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }

    fn view(&self, _: &Option<PathBuf>, context: &mut ViewContext<Self>) -> View {
        self.render(context)
    }
}

impl Editor {
    fn update_inner(&mut self, message: Msg, context: &ComponentContext<Self>) {
        self.hook_keys(context);
        self.find_window();
        self.hook_styles_box();
        self.hook_recent_button();
        self.hook_recent_removes();
        hook_recent_list(&self.recent_list, &self.recent_list_hooked);
        match message {
            Msg::PageInit => self.init_page(context),
            Msg::PageCore(core) => {
                let sender = context.sender();
                let styles = context.sender();
                let corrections = context.sender();
                if let Err(error) = self.page.attach(
                    core,
                    move |json| {
                        sender.send(Msg::Page(json));
                    },
                    move |kind| {
                        styles.send(Msg::MenuStyle(kind));
                    },
                    move |correction| {
                        corrections.send(Msg::MenuCorrection(correction));
                    },
                ) {
                    self.report(format!("The page could not be set up: {error}"));
                }
            }
            Msg::Page(json) => self.from_page(&json, context),
            Msg::MenuReady(reply) => self.page.menu_reply(&reply),
            // Left alone by the page if the word is no longer there.
            Msg::MenuCorrection(style_menu::Correction { from, to, word, text }) => {
                self.page
                    .post(json!({ "type": "replace", "changes": [[from, to, text, word]] }));
                self.focus_page();
            }
            Msg::Failed(error) => {
                crate::log::log!("failed: {error}");
                self.report(error);
            }
            Msg::AppShortcut(shortcut @ (Shortcut::FindNext | Shortcut::FindPrevious))
                if !self.matches.is_empty() =>
            {
                self.step_match(shortcut == Shortcut::FindNext);
            }
            Msg::AppShortcut(shortcut) => self.run(shortcut.command()),
            Msg::Command(command) => self.run(command),
            Msg::MoreMenu(label) => {
                let command = self
                    .overflow_commands
                    .borrow()
                    .iter()
                    .find(|(name, _)| *name == label)
                    .map(|&(_, command)| command);
                if let Some(command) = command {
                    self.run(command);
                }
            }
            // Reactor reports a menu click by the item's label.
            Msg::StyleChosen(Some(index)) => {
                if let Some(&(_, kind)) = STYLES.get(index)
                    && Some(kind) != self.shown_style()
                {
                    self.run(Command::Kind(kind));
                }
            }
            Msg::StyleChosen(None) => {}
            Msg::MenuStyle(kind) => {
                // For the text in the page, not headings selected in the Navigation pane.
                self.selected_headings.clear();
                self.run(Command::Kind(kind));
            }
            Msg::Tab(Some(text)) => {
                self.tab_from = self.tab;
                self.tab = match text.as_str() {
                    "File" => {
                        // Other windows add to the list too.
                        self.recent = recent::load();
                        Tab::File
                    }
                    "Insert" => Tab::Insert,
                    "Review" => Tab::Review,
                    "View" => Tab::View,
                    "Help" => Tab::Help,
                    TABLE_LAYOUT if self.selection.table.is_some() => Tab::TableLayout,
                    LINK_TAB if self.link.is_some() => Tab::Link,
                    DIAGRAM_TAB if self.selection.diagram => Tab::Diagram,
                    IMAGE_TAB if self.image.is_some() => Tab::Image,
                    _ => Tab::Home,
                };
                if self.tab.is_contextual() && !self.tab_from.is_contextual() {
                    self.tab_before_contextual = self.tab_from;
                }
            }
            Msg::Tab(None) => {}
            Msg::PropertyKey(index, key) => {
                if let Properties::Entries(entries) = &mut self.properties
                    && let Some(entry) = entries.get_mut(index).filter(|entry| entry.key != key)
                {
                    entry.key = key;
                    self.keep_change();
                }
            }
            Msg::PropertyValue(index, value) => {
                if let Properties::Entries(entries) = &mut self.properties
                    && let Some(entry) = entries.get_mut(index).filter(|entry| entry.value != value)
                {
                    entry.value = value;
                    self.keep_change();
                }
            }
            Msg::AddProperty => {
                match &mut self.properties {
                    Properties::Entries(entries) => entries.push(Property::default()),
                    Properties::None => {
                        self.properties = Properties::Entries(vec![Property::default()]);
                    }
                    Properties::Raw(_) => {}
                }
            }
            Msg::EditDictionary => match self.mode {
                Mode::Visual => self.open_dictionary(&dictionary::terms(&self.properties)),
                Mode::Source => self.request(Purpose::EditDictionary, "markdown"),
            },
            Msg::RemoveProperty(index) => {
                if let Properties::Entries(entries) = &mut self.properties {
                    if index < entries.len() {
                        entries.remove(index);
                        // As `keep_change` does (`entries` is still borrowed).
                        self.kept_changes = true;
                        self.dirty = true;
                    }
                    if entries.is_empty() {
                        self.properties = Properties::None;
                    }
                }
            }
            Msg::RawProperties(text) => {
                // The dictionary and the theme are not in the text box, whose lines end in
                // carriage returns.
                let text = text.replace("\r\n", "\n").replace('\r', "\n");
                if let Properties::Raw(yaml) = &mut self.properties
                    && text != document_theme::shown(yaml)
                {
                    *yaml = document_theme::restore(&text, yaml);
                    self.keep_change();
                }
            }
            Msg::DocumentTheme(index) => {
                if index.is_some() {
                    self.document_theme_choice = index;
                }
            }
            Msg::ApplyDocumentTheme => self.apply_document_theme_choice(),
            Msg::DocumentTemplate(index) => {
                if index.is_some() {
                    self.document_template_choice = index;
                }
            }
            Msg::ApplyDocumentTemplate => self.apply_document_template(),
            Msg::DialogField(index, text) => {
                if let Some(field) = self.dialog.as_mut().and_then(|d| d.fields.get_mut(index)) {
                    *field = text;
                }
            }
            Msg::DialogClosed(result) => self.close_dialog(result),
            Msg::CloseRequested => {
                if self.template_draft_changed() {
                    self.after_template_changes(property_templates::TemplateAction::Close);
                } else {
                    self.confirm_discard(Pending::Close);
                }
            }
            Msg::DismissProblem => self.problem = None,
            Msg::DismissGitHub => self.github = None,
            Msg::WindowSize(size) => {
                self.window_width = size.width;
                self.window_height = size.height;
            }
            Msg::OpenSettings => {
                self.is_default_app = default_app::is_default();
                self.check_pandoc(context);
                self.settings = Some(SettingsCategory::Options);
            }
            Msg::CheckDefaultApp => self.is_default_app = default_app::is_default(),
            Msg::CheckForUpdates => self.check_for_updates(true, context),
            Msg::CheckUpdatesAtStart(on) => self.options.check_updates = on,
            Msg::UpdateTick => self.update_tick(context),
            Msg::UpdateChecked(asked, found) => self.update_checked(asked, found),
            Msg::Export(label) => {
                if let Some(&(_, format)) =
                    EXPORT_FORMATS.iter().find(|(name, _)| *name == label)
                {
                    self.run(Command::Export(format));
                }
            }
            Msg::ExportDiagram(label) => {
                if let Some(&(_, format)) =
                    DIAGRAM_FORMATS.iter().find(|(name, _)| *name == label)
                {
                    self.run(Command::Diagram(DiagramCommand::Export(format)));
                }
            }
            Msg::FileMenu(label) => {
                if let Some(&(_, command)) = OPEN_MENU
                    .iter()
                    .chain(&ONLINE_MENU)
                    .find(|(name, _)| *name == label)
                {
                    self.run(command);
                }
            }
            Msg::PasteMenu(label) => {
                if let Some(&(_, command)) = PASTE_MENU.iter().find(|(name, _)| *name == label) {
                    self.run(command);
                }
            }
            Msg::ThemeMenu(label) => {
                let name = label.strip_prefix(THEME_CHECK).unwrap_or(&label);
                let themes = self.themes.all();
                if let Some(index) = themes.iter().position(|theme| theme.display_name() == name) {
                    self.run(Command::TextTheme(index));
                } else if label == THEME_MANAGER {
                    self.run(Command::ThemeManager);
                }
            }
            Msg::ShareMenu(label) => {
                if let Some(&(_, _, action)) =
                    cloud::SHARE_MENU.iter().find(|(_, name, _)| *name == label)
                {
                    self.run(Command::Cloud(action));
                }
            }
            Msg::CloudDone(action, result) => {
                self.cloud_task = None;
                match result {
                    Ok(()) => crate::log::log!("OneDrive ran {}", action.name()),
                    Err(error) => self.report(format!("{} did not open: {error}", action.name())),
                }
            }
            Msg::OriginalFound(copy, original) => {
                if let Some(original) = &original {
                    self.recent = recent::add(original);
                    self.rehook_recent_removes();
                }
                if self.original.as_ref().is_some_and(|(open, _)| *open == copy) {
                    self.original = Some((copy, original));
                }
            }
            Msg::ExportReady(format, markdown, diagrams, target, found) => {
                self.export_with(format, markdown, diagrams, target, found, context);
            }
            Msg::PdfPrepared(target, prepared) => self.pdf_prepared(target, prepared, context),
            Msg::PdfView(view) => self.pdf_view(view, context),
            Msg::PdfLoaded(loaded) => self.pdf_loaded(loaded, context),
            Msg::Exported(target, result) => self.exported(target, result),
            Msg::Imported(source, found, result) => self.imported(source, found, result),
            Msg::CheckPandoc => self.check_pandoc(context),
            Msg::PandocChecked(check, found) => self.pandoc_checked(check, found),
            Msg::ChoosePandoc => self.choose_pandoc(context),
            Msg::ForgetPandoc => self.forget_pandoc(context),
            Msg::CopyPandocCommand => self.copy_pandoc_command(),
            Msg::GetPandoc => open_url(crate::pandoc::DOWNLOAD_URL),
            Msg::ChooseDefaultApp => {
                if let Err(error) = default_app::choose() {
                    self.report(format!("The default app could not be set: {error}"));
                }
            }
            Msg::CloseSettings => {
                self.settings = None;
                self.focus_page();
            }
            Msg::SettingsCategory(tag) => {
                // Another program may have changed the file.
                self.read_file_info();
                if let Some(&(_, _, category)) = SETTINGS_CATEGORIES
                    .iter()
                    .find(|(name, ..)| Some(*name) == tag.as_deref())
                {
                    self.is_default_app = default_app::is_default();
                    if category == SettingsCategory::Options && self.settings != Some(category) {
                        self.check_pandoc(context);
                    }
                    if category == SettingsCategory::Themes && self.settings != Some(category) {
                        self.reload_text_themes();
                    }
                    if category == SettingsCategory::Templates && self.settings != Some(category)
                    {
                        self.reload_property_templates();
                    }
                    self.settings = Some(category);
                }
            }
            Msg::SettingsLink(tag) => self.scroll_to_property_section(&tag),
            Msg::HeadingStyles(on) => self.options.heading_styles = on,
            Msg::DocumentEditor(on) => {
                self.options.document_editor = on;
                // Shown straight away, so the pane is there on returning to the page.
                if on && !self.show_navigation {
                    self.run(Command::ToggleNavigation);
                }
            }
            Msg::AskDocumentTheme(on) => self.options.ask_document_theme = on,
            Msg::DefaultTextTheme(index) => self.choose_default_text_theme(index),
            Msg::DefaultPictureFormat(index) => {
                if let Some(&(_, format)) = index.and_then(|index| PICTURE_FORMATS.get(index)) {
                    self.options.picture_format = format;
                }
            }
            Msg::HideSavedTag => self.saved_tag = None,
            Msg::CursorSpace(index) => {
                if let Some(&(_, space)) = index.and_then(|index| CURSOR_SPACES.get(index)) {
                    self.options.cursor_space = space;
                }
            }
            Msg::TextTheme(index) => self.choose_text_theme(index),
            Msg::NewTextTheme => self.new_text_theme(),
            Msg::TextThemeName(name) => self.rename_text_theme(name),
            Msg::DeleteTextTheme => self.ask_to_delete_text_theme(),
            Msg::ImportTextTheme => self.import_text_theme(),
            Msg::ExportTextTheme => self.export_text_theme(),
            Msg::PropertyTemplate(index) => self.choose_property_template(index),
            Msg::NewPropertyTemplate => {
                self.after_template_changes(property_templates::TemplateAction::New(false));
            }
            Msg::NewPropertyTemplateFromDocument => {
                self.after_template_changes(property_templates::TemplateAction::New(true));
            }
            Msg::SavePropertyTemplate => _ = self.save_property_template(),
            Msg::DiscardPropertyTemplateChanges => self.discard_template_changes(),
            Msg::PropertyTemplateName(name) => self.rename_property_template(name),
            Msg::PropertyTemplateYaml(yaml) => self.set_property_template_yaml(&yaml),
            Msg::DeletePropertyTemplate => self.ask_to_delete_property_template(),
            Msg::ImportPropertyTemplate => {
                self.after_template_changes(property_templates::TemplateAction::Import);
            }
            Msg::ExportPropertyTemplate => self.export_property_template(),
            Msg::ThemeStyleOpen(index, open) => {
                if open {
                    self.theme_style_open = Some(index);
                } else if self.theme_style_open == Some(index) {
                    self.theme_style_open = None;
                }
            }
            Msg::ThemeFont(index, font) => self.set_theme_font(index, font),
            Msg::ThemeWeight(index, weight) => self.set_theme_weight(index, weight),
            Msg::ThemeSize(index, size) => self.set_theme_size(index, size),
            Msg::ThemeColor(index, color) => self.set_theme_color(index, color),
            Msg::ResetThemeStyle(index) => self.reset_theme_style(index),
            Msg::ColorsChanged => self.follow_system_accent(context),
            // Only for a moment (see `update_accent`): not a theme for the page to follow.
            Msg::ColorScheme(scheme) if self.accent_flip.is_some() && scheme != self.scheme => {
                self.end_accent_flip(ACCENT_FLIP_TIME, context);
            }
            Msg::ColorScheme(scheme) => {
                // When the window's theme changes (View › Theme, or Windows' app mode while
                // following it), the page's background follows it: dark in the dark theme,
                // white in the light one. Switch Background still changes it afterwards.
                crate::log::log!("window theme: {scheme:?} (known before: {})", self.scheme_known);
                if self.scheme_known && scheme != self.scheme {
                    self.dark_page = scheme == ColorScheme::Dark;
                }
                self.scheme_known = true;
                self.scheme = scheme;
                // The accent may have changed with the theme in Settings; read it again.
                self.follow_system_accent(context);
            }
            Msg::AccentChoice(Some(index)) => {
                let choice = match (index, self.accent_choice) {
                    (0, _) => None,
                    (_, None) => Some(theme::first_custom_accent(self.accent)),
                    (_, chosen) => chosen,
                };
                self.choose_accent(choice, context);
            }
            Msg::AccentChoice(None) => {}
            Msg::AccentColor(color) => self.choose_accent(Some(color), context),
            Msg::AccentShown => self.accent_flip = None,
            Msg::ThemeChosen(Some(index)) => {
                if let Some(&(_, choice)) = theme::THEMES.get(index) {
                    self.run(Command::Theme(choice));
                }
            }
            Msg::ThemeChosen(None) => {}
            Msg::SplitterPressed(pointer) => {
                self.resizing = Some((pointer.window_x, self.navigation_width));
            }
            Msg::SplitterMoved(pointer) => {
                if let Some((start, width)) = self.resizing {
                    self.navigation_width =
                        view::navigation_width(width + pointer.window_x - start, self.window_width);
                }
            }
            Msg::SplitterReleased => self.resizing = None,
            Msg::RibbonLayout(label) => {
                if let Some(&(_, layout)) = RIBBON_LAYOUTS
                    .iter()
                    .find(|(name, _)| label.ends_with(name))
                {
                    self.ribbon_layout = layout;
                }
            }
            Msg::CaseMenu(label) => {
                if let Some(&(_, case)) = CASE_MENU.iter().find(|(name, _)| *name == label) {
                    self.run(Command::ChangeCase(case));
                }
            }
            Msg::ImageFormat(label) => {
                if let Some(&(_, format)) =
                    PICTURE_FORMATS.iter().find(|(name, _)| label.ends_with(name))
                {
                    self.run(Command::Image(ImageCommand::Format(format)));
                }
            }
            Msg::TableMenu(label) => {
                if let Some(&(_, command)) = TABLE_MENUS.iter().find(|(name, _)| *name == label) {
                    self.run(Command::Table(command));
                }
            }
            Msg::RecentOpened => {
                self.recent_hover = None;
                // Other windows add to the list too.
                self.recent = recent::load();
                self.rehook_recent_removes();
            }
            Msg::RecentHover(index) => self.recent_hover = Some(index),
            // Only the row it left: the next row's enter may have come first.
            Msg::RecentLeft(index) => {
                if self.recent_hover == Some(index) {
                    self.recent_hover = None;
                }
            }
            Msg::RecentChosen(command) => {
                self.recent_hover = None;
                // A flyout stays open when a button in it is clicked: close it, as a menu would.
                _ = self.recent_button.request_native_object(|result| {
                    let closed = result
                        .map_err(|error| format!("{error:?}"))
                        .and_then(|object| {
                            windows_core::Interface::cast::<crate::winui::Button>(&object)
                                .and_then(|button| button.Flyout())
                                .and_then(|flyout| flyout.Hide())
                                .map_err(|error| error.to_string())
                        });
                    if let Err(error) = closed {
                        crate::log::log!("could not close Open recent: {error}");
                    }
                });
                self.run(command);
            }
            Msg::ZoomSlider(position) => {
                let zoom = slider_to_zoom(position);
                // Ignore the slider echoing a zoom set elsewhere.
                if (zoom - self.zoom).abs() > 0.005 {
                    self.zoom = zoom;
                    self.page_fit = None;
                }
            }
            Msg::ZoomPreset(Some(index)) => {
                if let Some(&percent) = ZOOM_PRESETS.get(index) {
                    self.run(Command::Zoom(Zoom::To(percent)));
                }
            }
            Msg::ZoomPreset(None) => {}
            Msg::HeadingClicked(index) => self.click_heading(index),
            Msg::HeadingMenu(place) => self.open_heading_menu(&place, context),
            Msg::HeadingLevel(level) => self.set_heading_level(level),
            Msg::MoveSection(index) => self.ask_where_to_move(index),
            Msg::ExplorerTab(Some(text)) => {
                self.explorer_tab = match text.as_str() {
                    "Find" => ExplorerTab::Find,
                    "Replace" => ExplorerTab::Replace,
                    "Spelling" => ExplorerTab::Spelling,
                    "Accessibility" => ExplorerTab::Accessibility,
                    _ => ExplorerTab::Headings,
                };
                match self.explorer_tab {
                    ExplorerTab::Find | ExplorerTab::Replace => self.focus_search += 1,
                    ExplorerTab::Spelling => self.open_spelling(),
                    ExplorerTab::Accessibility => self.open_accessibility(),
                    ExplorerTab::Headings => {}
                }
            }
            Msg::ExplorerTab(None) => {}
            Msg::Spelled(check, blocks, result) => self.spelled(check, blocks, result, context),
            Msg::Query(text) => {
                if text != self.query {
                    self.query = text;
                    if !self.query.is_empty() && self.explorer_tab == ExplorerTab::Headings {
                        self.explorer_tab = ExplorerTab::Find;
                    }
                    self.current_match = None;
                    self.run_search();
                }
            }
            Msg::Replacement(text) => self.replacement = text,
            Msg::MatchCase(on) => {
                self.match_case = on;
                self.run_search();
            }
            Msg::WholeWords(on) => {
                self.whole_words = on;
                self.run_search();
            }
            Msg::AccessibilityCheck => self.check_accessibility(),
            Msg::AccessibilityGoTo(index) => {
                let issue = self.accessibility.as_ref().and_then(|issues| issues.get(index));
                if let Some((from, to)) = issue.and_then(|issue| issue.place) {
                    self.select(from, to, 0.33);
                }
            }
            Msg::AccessibilityFix(index) => {
                let issue = self.accessibility.as_ref().and_then(|issues| issues.get(index));
                match issue.and_then(|issue| issue.fix.clone()) {
                    // Positions in the visual page: the Markdown view has none to edit.
                    Some(Fix::EditPicture(pos, attributes)) if self.mode == Mode::Visual => {
                        self.edit_media(pos, attributes);
                    }
                    Some(Fix::EditPicture(..)) | None => {}
                    Some(Fix::ThemeManager) => self.run(Command::ThemeManager),
                    Some(Fix::Properties) => self.run(Command::Properties),
                }
            }
            Msg::SpellGoTo(index) => {
                if let Some(issue) = self.spelling.get(index).cloned() {
                    self.select(issue.start, issue.end, 0.33);
                }
            }
            Msg::SpellChoose(index, choice) => {
                if let Some(issue) = self.spelling.get(index) {
                    self.spelling_choice.insert(issue.start, choice);
                }
            }
            Msg::SpellChange(index) => {
                let changes: Vec<_> = self.spelling.get(index).into_iter().cloned().collect();
                self.correct(&changes);
            }
            Msg::SpellChangeAll(index) => {
                // Every instance of this misspelling, and no other, takes the same correction.
                if let Some(issue) = self.spelling.get(index).cloned()
                    && let Some(replacement) = self.chosen_suggestion(&issue)
                {
                    let matching: Vec<_> = self
                        .spelling
                        .iter()
                        .filter(|other| other.word == issue.word)
                        .map(|other| spelling::Issue {
                            suggestions: vec![replacement.clone()],
                            ..other.clone()
                        })
                        .collect();
                    self.spelling_choice.clear();
                    self.correct(&matching);
                }
            }
            Msg::SpellIgnore(index) => {
                if let Some(key) = self.occurrence_key(index) {
                    let word = key.0.clone();
                    self.ignored_once.insert(key);
                    self.filter_spelling();
                    // Every instance is ignored now, so the word is.
                    if !self.spelling.iter().any(|issue| issue.word == word) {
                        self.ignore_word(word);
                    }
                }
            }
            Msg::SpellIgnoreAll(index) => {
                if let Some(word) = self.spelling.get(index).map(|issue| issue.word.clone()) {
                    self.ignore_word(word);
                }
            }
            Msg::SpellApplyAll => {
                let all = Rc::clone(&self.spelling);
                self.correct(&all);
            }
            Msg::GoToMatch(index) => {
                self.current_match = Some(index);
                self.go_to_match();
            }
            Msg::NextMatch => self.step_match(true),
            Msg::PreviousMatch => self.step_match(false),
            Msg::ReplaceOne => self.replace_current(),
            Msg::ReplaceAll => self.replace_all(),
            Msg::ShowMeHow => {
                self.tab = Tab::Home;
                self.status =
                    "Click in a line, then choose a heading in the Styles box on the Home tab."
                        .into();
            }
            Msg::ToggleOutline(key) => {
                if !self.collapsed.remove(&key) {
                    self.collapsed.insert(key);
                }
                let visible = self.visible_headings();
                self.selected_headings.keep_visible(&visible);
            }
        }
        // The Markdown view has its properties in its text (see `from_page`).
        if self.mode == Mode::Visual {
            self.set_dictionary(dictionary::terms(&self.properties));
        }
        let spelling_shown = self.spelling_shown();
        if spelling_shown && !self.spelling_was_shown && self.spell_check.is_none() {
            // For the suggestions, which are only looked up for the pane.
            self.check_spelling();
        }
        self.spelling_was_shown = spelling_shown;
        // After the message, which may have changed the theme.
        self.color_caption_buttons();
        self.update_saved_tag(context);
        self.start_cloud(context);
        self.find_original(context);
        self.start_import(context);
        self.sync_page();
        // Unsaved changes to a property template are asked about on closing too.
        self.close_guard.dirty.set(self.dirty || self.template_draft_changed());
        self.remember_choices();
    }

    /// Starts the page, once its WebView2 is on screen.
    fn init_page(&mut self, context: &ComponentContext<Self>) {
        if self.page.requested {
            return;
        }
        // The control paints white behind the page unless told otherwise; clear, the canvas
        // behind it (which follows the theme) shows around the page.
        _ = self.web.request_native_object(|result| {
            let cleared = result
                .map_err(|error| format!("{error:?}"))
                .and_then(|object| {
                    windows_core::Interface::cast::<crate::winui::IWebView2>(&object)
                        .and_then(|web| {
                            web.SetDefaultBackgroundColor(crate::winui::Color {
                                a: 0,
                                r: 0,
                                g: 0,
                                b: 0,
                            })
                        })
                        .map_err(|error| error.to_string())
                });
            if let Err(error) = cleared {
                crate::log::log!("could not clear the page's background: {error}");
            }
        });
        let sender = context.sender();
        self.page.requested = self.web.request_core_web_view2(move |result| {
            sender.send(match result {
                Ok(object) => match windows_core::Interface::cast(&object) {
                    Ok(core) => Msg::PageCore(core),
                    Err(error) => Msg::Failed(format!("The page could not start: {error}")),
                },
                Err(error) => Msg::Failed(format!(
                    "The page could not start. Is the Microsoft Edge WebView2 Runtime installed? ({error:?})"
                )),
            });
        });
    }

    /// Sends the page the view settings when they change: zoom, page width, colors, the text
    /// theme and the room kept below the cursor.
    fn sync_page(&mut self) {
        let theme = self.themes.active();
        // The Styles box shows each style as the theme has it.
        styles_box::set_looks(&theme);
        let variables: serde_json::Map<String, Value> = theme
            .css_variables()
            .into_iter()
            .map(|(name, value)| (name, Value::String(value)))
            .collect();
        let settings = json!({
            "type": "settings",
            "zoom": self.zoom,
            "fit": self.page_fit.is_some(),
            "darkPage": self.dark_page,
            // The text theme, as CSS variables.
            "theme": variables,
            "cursorSpace": self.options.cursor_space,
            // The app's theme, which may differ from Windows': the page's scroll bars and
            // controls follow it.
            "windowDark": self.scheme == ColorScheme::Dark,
            // The accent color, for outlines on the page.
            "accent": format!("#{:02x}{:02x}{:02x}", self.accent.r, self.accent.g, self.accent.b),
        });
        if self.sent_settings.as_ref() != Some(&settings) {
            self.sent_settings = Some(settings.clone());
            self.page.post(settings);
        }
        // Headings are not left selected where that cannot be seen.
        if !self.show_navigation || self.explorer_tab != ExplorerTab::Headings {
            self.selected_headings.clear();
        }
        let selecting = !self.selected_headings.is_empty();
        if selecting != self.page_watched {
            self.page_watched = selecting;
            self.page
                .post(json!({ "type": "watchUse", "on": selecting }));
        }
    }

    /// Gives the page keyboard focus, and the cursor in the page focus there.
    fn focus_page(&mut self) {
        self.focus_web();
        self.page.post(json!({ "type": "focus" }));
    }

    /// Gives the page keyboard focus, without scrolling to the cursor.
    fn focus_web(&self) {
        _ = self.web.request_native_object(|result| {
            if let Ok(object) = result
                && let Ok(element) = windows_core::Interface::cast::<crate::winui::IUIElement>(&object)
            {
                _ = element.Focus(crate::winui::FocusState::Programmatic);
            }
        });
    }

    /// Asks the page for a copy of its content: its document (`doc`), the Markdown typed in
    /// the source view (`markdown`), or what there is of these to check for spelling
    /// (`spelling`: the visual page's prose as `blocks`, or else the Markdown).
    fn request(&mut self, purpose: Purpose, what: &str) {
        let id = self.next_request;
        self.next_request += 1;
        self.requests.insert(id, purpose);
        self.page
            .post(json!({ "type": "get", "id": id, "what": what }));
    }

    /// Sends the page an editing command (see `run` in `web/editor.js`).
    fn edit(&mut self, mut command: Value) {
        command["type"] = json!("command");
        self.page.post(command);
        self.focus_page();
    }

    /// Selects a range in the page and scrolls it `ratio` of the way down the window.
    fn select(&mut self, from: i32, to: i32, ratio: f64) {
        self.page
            .post(json!({ "type": "select", "from": from, "to": to, "ratio": ratio }));
        self.focus_page();
    }

    /// Handles a message from the page.
    fn from_page(&mut self, json: &str, context: &ComponentContext<Self>) {
        let Ok(message) = serde_json::from_str::<Value>(json) else {
            crate::log::log!("unreadable message from the page: {json}");
            return;
        };
        match message["type"].as_str().unwrap_or_default() {
            "ready" => {
                self.page.set_ready();
                // The cursor in the page, ready to type, as Word opens: a new page, or the
                // start of the file opened with the window.
                self.focus_page();
                if self.self_test.is_some() {
                    self.advance_self_test();
                }
            }
            // The page differs from the saved file, or is back to it (edits undone).
            "changed" => {
                self.page_changed = true;
                self.dirty = true;
            }
            "unchanged" => {
                self.page_changed = false;
                self.dirty = self.kept_changes;
            }
            // A click or typing in the page: styles are for the cursor again.
            "used" => self.selected_headings.clear(),
            "state" => self.read_state(&message),
            "menu" => self.open_page_menu(message, context),
            // The page has its cursor back after Home › Clipboard: the command can run there.
            "clipboard" => {
                if let Some(command) = message["name"].as_str().and_then(ClipboardCommand::from_name) {
                    self.page.editing_command(command.name());
                }
            }
            "idle" => {
                self.words = message["words"].as_u64();
                if let Some(outline) = message["outline"].as_array() {
                    let headings = outline
                        .iter()
                        .filter_map(|heading| {
                            Some(HeadingInfo {
                                level: heading["level"].as_u64()? as u8,
                                text: heading["text"].as_str()?.to_string(),
                                // The cursor goes at the start of the heading's text.
                                position: heading["pos"].as_i64()? as i32 + 1,
                                top: heading["top"].as_bool().unwrap_or(false),
                            })
                        })
                        .collect();
                    self.set_headings(headings);
                    self.headings_length = None;
                } else if let Some(text) = message["source"].as_str() {
                    self.set_headings(source_headings(text));
                    self.headings_length = Some(text.encode_utf16().count() as i32);
                    self.caret_shift = 0;
                    if self.mode == Mode::Source {
                        self.set_dictionary(dictionary::source_terms(text));
                    }
                }
                self.check_spelling();
                // The list follows the page while it is on screen.
                if self.accessibility_shown() {
                    self.check_accessibility();
                }
            }
            // The page's menu was open: "Add to dictionary" may have been chosen.
            "respell" => {
                self.spelling_recheck = true;
                self.check_spelling();
            }
            "matches" => self.read_matches(&message),
            "reply" => self.reply(message, context),
            "shortcut" => {
                if let Some(shortcut) = message["name"].as_str().and_then(keys::page_shortcut) {
                    self.update_inner(Msg::AppShortcut(shortcut), context);
                }
            }
            "wheel" => self.wheel(message["delta"].as_f64().unwrap_or_default() as i32),
            "openUrl" => {
                if let Some(href) = message["href"].as_str() {
                    open_url(href);
                }
            }
            "editMedia" => {
                if let Some(pos) = message["pos"].as_i64() {
                    self.edit_media(pos as i32, read_attributes(&message["attributes"]));
                }
            }
            "log" => crate::log::log!("page: {}", message["text"].as_str().unwrap_or_default()),
            other => crate::log::log!("unknown message from the page: {other}"),
        }
    }

    /// The formatting where the cursor is, for the ribbon.
    fn read_state(&mut self, message: &Value) {
        let flag = |name: &str| message[name].as_bool().unwrap_or(false);
        let kind = match message["kind"].as_str() {
            Some("heading") => {
                ParagraphKind::Heading(message["level"].as_u64().unwrap_or(1).clamp(1, 6) as u8)
            }
            Some("quote") => ParagraphKind::Quote,
            _ => ParagraphKind::Normal,
        };
        let list = match message["list"].as_str() {
            Some("bullet") => Some(ListKind::Bullet),
            Some("numbered") => Some(ListKind::Numbered),
            Some("task") => Some(ListKind::Task {
                checked: flag("checked"),
            }),
            _ => None,
        };
        self.selection = SelectionState {
            bold: flag("bold"),
            italic: flag("italic"),
            strikethrough: flag("strike"),
            highlight: flag("highlight"),
            code: flag("code"),
            kind,
            list,
            has_selection: flag("hasSelection"),
            table: read_table_state(&message["table"]),
            diagram: flag("diagram"),
        };
        self.link = read_link_state(&message["link"]);
        self.image = read_image_state(&message["image"]);
        // Table Layout goes when the cursor leaves the table, and Link when it leaves the link,
        // as in Word: back to the tab selected before it.
        let gone = match self.tab {
            Tab::TableLayout => self.selection.table.is_none(),
            Tab::Link => self.link.is_none(),
            Tab::Diagram => !self.selection.diagram,
            Tab::Image => self.image.is_none(),
            _ => false,
        };
        if gone {
            self.tab_from = self.tab;
            self.tab = self.tab_before_contextual;
        }
        self.selected_text = message["selectedText"].as_str().unwrap_or_default().to_string();
        self.caret = message["caret"].as_i64().map(|caret| caret as i32);
        self.caret_heading = message["heading"]
            .as_i64()
            .map(|index| usize::try_from(index).ok());
        self.caret_shift = message["length"]
            .as_i64()
            .zip(self.headings_length)
            .map_or(0, |(length, found)| length as i32 - found);
    }

    /// A copy of the page's content, asked for with `request`.
    fn reply(&mut self, mut message: Value, context: &ComponentContext<Self>) {
        let Some(id) = message["id"].as_u64() else {
            return;
        };
        let Some(purpose) = self.requests.remove(&id) else {
            return;
        };
        match purpose {
            Purpose::Save { path, then } => {
                let markdown = match message["markdown"].as_str() {
                    Some(markdown) => markdown.to_string(),
                    None => self.markdown_of(&message["doc"]),
                };
                if self.write(&path, &markdown, id)
                    && let Some(pending) = then
                {
                    self.continue_pending(pending);
                }
            }
            Purpose::Export(format, target) => {
                let markdown = match message["markdown"].as_str() {
                    Some(markdown) => markdown.to_string(),
                    None => self.markdown_of(&message["doc"]),
                };
                self.draw_diagrams(format, markdown, target, context);
            }
            Purpose::Diagrams(format, markdown, target) => {
                self.diagrams_drawn(format, markdown, target, &message, context);
            }
            Purpose::Diagram(format) => self.diagram_drawn(format, &message, context),
            Purpose::ToSource => {
                let markdown = self.markdown_of(&message["doc"]);
                self.set_headings(source_headings(&markdown));
                self.source_snapshot = Some(markdown.clone());
                self.mode = Mode::Source;
                self.forget_spelling();
                self.selection = SelectionState::default();
                self.page
                    .post(json!({ "type": "source", "markdown": markdown }));
                self.focus_page();
                self.advance_self_test();
            }
            Purpose::ToVisual => {
                let markdown = message["markdown"].as_str().unwrap_or_default().to_string();
                let unchanged = self
                    .source_snapshot
                    .as_deref()
                    .is_some_and(|snapshot| same_markdown(snapshot, &markdown));
                self.mode = Mode::Visual;
                self.forget_spelling();
                self.source_snapshot = None;
                if unchanged {
                    // The visual page is still as it was: show it again, cursor, undo and all.
                    self.page.post(json!({ "type": "visual" }));
                } else {
                    let document = parse(&markdown);
                    // A theme named in the front matter while in the Markdown view.
                    let before = document_theme::name(&self.properties);
                    self.properties = document.properties.clone();
                    if document_theme::name(&self.properties) != before {
                        self.document_theme_choice = None;
                        self.apply_document_theme();
                    }
                    self.page.post(json!({
                        "type": "load",
                        "doc": bridge::to_pm(&document),
                        // The Markdown view's changes: not saved yet, and not undone in it.
                        "changed": self.page_changed,
                    }));
                }
                self.focus_page();
                self.run_search();
                self.advance_self_test();
            }
            Purpose::HeadingLevel { headings, level } => {
                let markdown = message["markdown"].as_str().unwrap_or_default();
                self.set_source_level(markdown, &headings, level);
            }
            Purpose::MoveSection { heading, before } => {
                let markdown = message["markdown"].as_str().unwrap_or_default();
                self.move_source_section(markdown, &heading, before.as_ref());
            }
            Purpose::Spelling => {
                // If another request was sent since, its reply is the one to check.
                if id == self.last_spell_check {
                    let blocks = match message["markdown"].as_str() {
                        Some(markdown) => spelling::source_blocks(markdown),
                        None => message["blocks"].take(),
                    };
                    let recheck = std::mem::take(&mut self.spelling_recheck);
                    let afresh = self.spelling_afresh || recheck;
                    self.spell_round(std::sync::Arc::new(blocks), afresh, context);
                }
            }
            Purpose::Accessibility => {
                // If another request was sent since, its reply is the one to show.
                if id == self.last_accessibility_check {
                    let theme = self.themes.active();
                    let (parts, has_title) = match message["markdown"].as_str() {
                        Some(markdown) => (
                            crate::markdown::structure(markdown),
                            crate::markdown::about(markdown).title.is_some(),
                        ),
                        None => (
                            crate::accessibility::page_parts(&message["parts"]),
                            crate::accessibility::has_title(&self.properties),
                        ),
                    };
                    let issues = crate::accessibility::check(&parts, has_title, &theme);
                    crate::log::log!("accessibility: {} parts, {} issues", parts.len(), issues.len());
                    self.accessibility = Some(Rc::new(issues));
                }
            }
            Purpose::AddToDictionary(word) => match self.mode {
                Mode::Source => {
                    let markdown = message["markdown"].as_str().unwrap_or_default();
                    // With any other word that is still on its way into the text.
                    let words = self.ignored_words.iter().map(String::as_str);
                    let mut words: Vec<&str> = words.filter(|known| *known != word).collect();
                    words.sort_unstable();
                    words.push(&word);
                    let markdown = dictionary::add_to_source(markdown, words);
                    self.page
                        .post(json!({ "type": "setSource", "markdown": markdown }));
                    self.focus_web();
                }
                // The visual view came back in the meantime.
                Mode::Visual => self.ignore_word(word),
            },
            Purpose::EditDictionary => {
                let markdown = message["markdown"].as_str().unwrap_or_default();
                self.open_dictionary(&dictionary::source_terms(markdown));
            }
            Purpose::SetDictionary(words) => match self.mode {
                Mode::Source => {
                    let markdown = message["markdown"].as_str().unwrap_or_default();
                    let markdown = dictionary::set_in_source(markdown, &words);
                    self.page
                        .post(json!({ "type": "setSource", "markdown": markdown }));
                }
                Mode::Visual => self.change_dictionary(words),
            },
            Purpose::PicturesToStandard => self.pictures_read(id, &message),
            Purpose::GitHubToSharePoint => self.github_read(id, &message),
        }
    }

    /// The page's content, `message`, asked for to write its GitHub Markdown as SharePoint does:
    /// sends it back so, as one edit to undo, and says what was done.
    fn github_read(&mut self, id: u64, message: &Value) {
        let (document, done) = match message["markdown"].as_str() {
            Some(markdown) => {
                let (changed, done) = github_to_sharepoint_in_source(markdown);
                if done.any() {
                    self.page
                        .post(json!({ "type": "setSource", "markdown": changed }));
                }
                (parse(&changed), done)
            }
            None => {
                let mut document = Document {
                    properties: Properties::None,
                    blocks: bridge::from_pm(&message["doc"]),
                };
                let done = github_to_sharepoint(&mut document);
                if done.any() {
                    self.page.post(json!({
                        "type": "update",
                        "id": id,
                        "doc": bridge::to_pm(&document),
                    }));
                }
                (document, done)
            }
        };
        crate::log::log!("GitHub Markdown changed: {done:?}");
        self.picture_note = None;
        self.github = Some(GitHubNote {
            text: github_done_note(done, github_markdown(&document)),
            offer: false,
        });
        if self.self_test.is_some() {
            self.finish_self_test();
        }
    }

    /// The page's content, `message`, asked for to write its pictures as standard Markdown: sends
    /// it back so, as one edit to undo, and says what was done.
    fn pictures_read(&mut self, id: u64, message: &Value) {
        let format = PictureSyntax::Standard;
        let (document, done) = match message["markdown"].as_str() {
            Some(markdown) => {
                let (changed, done) = switch_pictures_in_source(markdown, format);
                if done.changed > 0 {
                    self.page
                        .post(json!({ "type": "setSource", "markdown": changed }));
                }
                (parse(&changed), done)
            }
            None => {
                let mut document = Document {
                    properties: Properties::None,
                    blocks: bridge::from_pm(&message["doc"]),
                };
                let done = switch_pictures(&mut document, format);
                if done.changed > 0 {
                    self.page.post(json!({
                        "type": "update",
                        "id": id,
                        "doc": bridge::to_pm(&document),
                    }));
                }
                (document, done)
            }
        };
        crate::log::log!("pictures to standard Markdown: {done:?}");
        self.picture_note = Some(standard_pictures_note(done.changed));
        // The bar above the page: an offer counts what there is now, and what an earlier change
        // did no longer holds.
        self.github = self
            .github
            .as_ref()
            .filter(|note| note.offer || done.changed == 0)
            .and_then(|note| {
                if note.offer {
                    github_offer(github_markdown(&document))
                        .map(|text| GitHubNote { text, offer: true })
                } else {
                    Some(note.clone())
                }
            });
    }

    /// The Markdown for a document from the page, with the page's properties.
    fn markdown_of(&self, doc: &Value) -> String {
        serialize(&Document {
            properties: self.properties.clone(),
            blocks: bridge::from_pm(doc),
        })
    }

    /// The colors for the current theme and accent.
    pub(super) fn palette(&self) -> theme::Palette {
        theme::Palette::new(self.scheme == ColorScheme::Dark, self.accent)
    }

    /// Settings › App Appearance › Accent color: a color of the app's own, or Windows' (None).
    fn choose_accent(&mut self, choice: Option<Color>, context: &ComponentContext<Self>) {
        if choice != self.accent_choice {
            self.accent_choice = choice;
            self.update_accent(context);
        }
    }

    /// Windows' colors may have changed: follows its accent, unless the app has one of its own.
    fn follow_system_accent(&mut self, context: &ComponentContext<Self>) {
        if self.accent_choice.is_none() && theme::system_accent() != self.accent {
            self.update_accent(context);
        }
    }

    /// Shows a new accent color. WinUI's controls only look their colors up again when the
    /// theme changes, so the window goes to its other theme for a moment and back. The first has
    /// to be drawn before the second, or WinUI takes the two for no change at all.
    fn update_accent(&mut self, context: &ComponentContext<Self>) {
        self.accent = self.accent_choice.unwrap_or_else(theme::system_accent);
        theme::apply_accent(self.accent_choice);
        // Already in its other theme, for a color chosen a moment ago: going back shows this one.
        if self.accent_flip.is_none() {
            // The wait starts once the window says it has changed; this is in case it never does.
            self.end_accent_flip(ACCENT_FLIP_LIMIT, context);
        }
    }

    fn end_accent_flip(&mut self, after: std::time::Duration, context: &ComponentContext<Self>) {
        let wait = context.spawn_background(move |_| {
            std::thread::sleep(after);
            Msg::AccentShown
        });
        if let Some(last) = self.accent_flip.replace(wait) {
            last.cancel();
        }
    }

    /// The theme for the window: the one chosen, or its opposite while it shows that for a
    /// moment (see `update_accent`).
    pub(super) fn window_theme(&self) -> WindowTheme {
        match (self.accent_flip.is_some(), self.scheme, self.theme) {
            (true, ColorScheme::Dark, _) => WindowTheme::Light,
            (true, _, _) => WindowTheme::Dark,
            (_, _, theme::ThemeChoice::System) => WindowTheme::System,
            (_, _, theme::ThemeChoice::Light) => WindowTheme::Light,
            (_, _, theme::ThemeChoice::Dark) => WindowTheme::Dark,
        }
    }

    /// Saves the View tab's choices when they change, for the next session.
    fn remember_choices(&self) {
        // Not on every step of dragging the Document Editor's edge.
        if self.resizing.is_some() {
            return;
        }
        let theme = theme::THEMES
            .iter()
            .find(|(_, choice)| *choice == self.theme)
            .map(|(name, _)| name.to_string());
        let ribbon = RIBBON_LAYOUTS
            .iter()
            .find(|(_, layout)| *layout == self.ribbon_layout)
            .map(|(name, _)| name.to_string());
        let mut settings = self.close_guard.settings.borrow_mut();
        let next = settings::Settings {
            placement: settings.placement,
            theme,
            standard_pictures: self.options.picture_format == PictureSyntax::Standard,
            accent: self.accent_choice.map(theme::color_text),
            ribbon,
            dark_page: self.dark_page,
            explorer_width: Some(self.navigation_width),
            heading_styles: self.options.heading_styles,
            document_editor: self.options.document_editor,
            no_document_theme_warning: !self.options.ask_document_theme,
            cursor_space: Some(self.options.cursor_space),
            // No longer chosen here (the text theme has it), but kept as it was for builds of
            // the app from before themes.
            paragraph_size: settings.paragraph_size,
            pandoc: self
                .pandoc_path
                .as_ref()
                .map(|path| path.to_string_lossy().into_owned()),
            no_update_check: !self.options.check_updates,
            no_issue_message: !self.options.explain_issues,
        };
        if *settings != next {
            next.save_changes(&settings);
            *settings = next;
        }
        // The text themes, in a file of their own.
        let mut themes = self.themes_saved.borrow_mut();
        if *themes != self.themes {
            self.themes.save();
            *themes = self.themes.clone();
        }
        // The property templates, in a file of their own.
        let mut templates = self.property_templates_saved.borrow_mut();
        if *templates != self.property_templates {
            self.property_templates.save();
            *templates = self.property_templates.clone();
        }
    }

    /// Gives the Styles box its styled list (see the free function of the same name).
    fn hook_styles_box(&self) {
        hook_styles_box(&self.styles_box, &self.styles_box_hooked);
    }

    /// File › Open recent's tooltip, set on the native button: Reactor allows no tooltip on a
    /// view with a flyout. Once for each button (a new one comes with each visit to the File tab).
    fn hook_recent_button(&self) {
        hook_button(&self.recent_button, &self.recent_button_hooked, RECENT_TIP, false);
    }

    /// The Xs on Open recent's rows: a tooltip each, which Reactor allows nowhere in a flyout,
    /// and no padding, so the icon fits at 24 pixels square. Each X is mounted (though unseen)
    /// from when the list opens, so this has it before the pointer comes to its row.
    fn hook_recent_removes(&self) {
        for (button, hooked) in &self.recent_removes {
            hook_button(button, hooked, RECENT_REMOVE_TIP, true);
        }
    }

    /// Hooks the Xs again whatever their addresses: new ones may be where old ones were freed.
    fn rehook_recent_removes(&self) {
        for (_, hooked) in &self.recent_removes {
            hooked.set(0);
        }
    }

    /// Finds the window once it is on screen, and moves it back to where it was last session.
    fn find_window(&self) {
        if self.close_guard.window.get() != 0 {
            return;
        }
        let guard = Rc::clone(&self.close_guard);
        _ = self.root.request_native_object(move |result| {
            if guard.window.get() != 0 {
                return;
            }
            if let Ok(object) = result
                && let Ok(window) = theme::window_handle(&object)
                && window != 0
            {
                guard.window.set(window);
                // Opened by New Document in another window: beside that one.
                let place = std::env::var(NEW_WINDOW)
                    .ok()
                    .and_then(|text| settings::Placement::parse(&text))
                    .or(guard.settings.borrow().placement);
                if let Some(placement) = place {
                    settings::restore(window, placement);
                }
            }
        });
    }

    /// Hooks the window's keys, once its elements are in the window.
    fn hook_keys(&self, context: &ComponentContext<Self>) {
        if self.root_hooked.get() {
            return;
        }
        let done = Rc::clone(&self.root_hooked);
        let sender = context.sender();
        _ = self.root.request_native_object(move |result| {
            if done.get() {
                return;
            }
            let Ok(object) = result else { return };
            match keys::hook_root(object, sender.clone()) {
                Ok(hooked) => done.set(hooked),
                Err(error) => crate::log::log!("window shortcuts are unavailable: {error}"),
            }
        });
    }

    /// Colors the system's minimize, maximize and close buttons for the title band. This runs after
    /// every message until it works (the window has no XAML root at first), and again when the
    /// theme or accent changes.
    fn color_caption_buttons(&self) {
        let palette = self.palette();
        if self.captions.get() == Some(palette) {
            return;
        }
        let done = Rc::clone(&self.captions);
        _ = self.root.request_native_object(move |result| {
            if let Ok(object) = result
                && theme::color_caption_buttons(&object, palette).is_ok()
            {
                done.set(Some(palette));
            }
        });
    }

    /// Replaces the page with `document`.
    fn load(&mut self, document: Document) {
        self.properties = document.properties.clone();
        self.document_theme_choice = None;
        self.document_template_choice = None;
        self.picture_note = None;
        self.github = None;
        self.apply_document_theme();
        self.mode = Mode::Visual;
        self.source_snapshot = None;
        self.selection = SelectionState::default();
        self.selected_text.clear();
        self.caret = None;
        self.caret_heading = None;
        self.caret_shift = 0;
        self.headings.clear();
        self.selected_headings.clear();
        self.matches = Rc::default();
        self.current_match = None;
        self.words = None;
        self.forget_spelling();
        self.ignored_once.clear();
        self.mark_clean();
        // Another document: the tag was for the one before.
        self.hide_saved_tag();
        self.page.post(json!({
            "type": "load",
            "doc": bridge::to_pm(&document),
        }));
        self.run_search();
    }

    fn run(&mut self, command: Command) {
        match command {
            Command::New => self.new_window(),
            Command::Open => self.confirm_discard(Pending::Open),
            Command::Import => self.confirm_discard(Pending::Import),
            Command::OpenRecent(index) => {
                if let Some(path) = self.recent.get(index).cloned() {
                    self.confirm_discard(Pending::OpenFile(path));
                }
            }
            Command::RemoveRecent(index) => {
                if let Some(path) = self.recent.get(index).cloned() {
                    self.recent = recent::remove(&path);
                    // The rows below it are new, with new Xs.
                    self.rehook_recent_removes();
                }
            }
            Command::ClearRecent => {
                self.recent = recent::clear();
                self.recent_hover = None;
            }
            Command::Save => self.save(false, None),
            Command::About => self.settings = Some(SettingsCategory::About),
            Command::TextTheme(index) => self.choose_text_theme(Some(index)),
            Command::ThemeManager => {
                // Another window may have changed the themes.
                if self.settings != Some(SettingsCategory::Themes) {
                    self.reload_text_themes();
                }
                self.settings = Some(SettingsCategory::Themes);
            }
            Command::ReportIssue => self.report_issue(),
            Command::OpenUrl(url) => open_url(url),
            Command::SaveAs => self.save(true, None),
            Command::Export(format) => self.export(format, None),
            Command::Diagram(DiagramCommand::Export(format)) => {
                if self.mode == Mode::Visual {
                    self.export_diagram(format);
                }
            }
            Command::Cloud(action) => {
                // OneDrive shares the file as saved, so the page's changes are saved first.
                if self.dirty {
                    self.save(false, Some(Pending::Cloud(action)));
                } else {
                    self.continue_pending(Pending::Cloud(action));
                }
            }
            Command::OpenParentFolder => {
                if let Some(path) = &self.path {
                    // Explorer opens another folder when the file is no longer there.
                    if !path.exists() || !show_in_folder(path) {
                        self.report(format!(
                            "The folder of {} could not be opened.",
                            file_name(path)
                        ));
                    }
                }
            }
            Command::Rename => {
                if self.can_rename()
                    && let Some(path) = &self.path
                {
                    let name = path
                        .file_stem()
                        .map(|stem| stem.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.dialog = Some(Dialog {
                        kind: DialogKind::Rename,
                        fields: vec![name],
                    });
                }
            }
            Command::Mode(mode) => self.set_mode(mode),
            Command::Theme(choice) => self.theme = choice,
            Command::SwitchBackground => self.dark_page = !self.dark_page,
            // In either view: the page's content comes as a reply (see `pictures_read`).
            Command::PicturesToStandard => {
                let what = if self.mode == Mode::Source { "markdown" } else { "doc" };
                self.request(Purpose::PicturesToStandard, what);
            }
            Command::GitHubToSharePoint => {
                let what = if self.mode == Mode::Source { "markdown" } else { "doc" };
                self.request(Purpose::GitHubToSharePoint, what);
            }
            Command::Properties => {
                self.picture_note = None;
                // Another program may have changed the file.
                self.read_file_info();
                self.settings = Some(SettingsCategory::Properties);
            }
            Command::Zoom(change) => {
                (self.zoom, self.page_fit) = change.apply(self.zoom, self.page_fit);
            }
            Command::Search(tab) => {
                if !self.show_navigation {
                    self.run(Command::ToggleNavigation);
                }
                self.explorer_tab = tab;
                // Like Word, search for the selected text.
                let selected = self.selected_text.clone();
                if !selected.is_empty() && !selected.contains(['\r', '\n']) {
                    self.query = literal_query(selected);
                    self.current_match = None;
                }
                self.run_search();
                self.focus_search += 1;
            }
            Command::Explorer(tab) => {
                if self.show_navigation && self.explorer_tab == tab {
                    self.show_navigation = false;
                } else {
                    if !self.show_navigation {
                        self.run(Command::ToggleNavigation);
                    }
                    self.explorer_tab = tab;
                    match tab {
                        ExplorerTab::Find | ExplorerTab::Replace => self.focus_search += 1,
                        ExplorerTab::Spelling => self.open_spelling(),
                        ExplorerTab::Accessibility => self.open_accessibility(),
                        ExplorerTab::Headings => {}
                    }
                }
            }
            Command::ToggleNavigation => self.show_navigation = !self.show_navigation,
            Command::ToggleSyntax => {
                if self.mode == Mode::Source {
                    self.show_syntax = !self.show_syntax;
                }
            }
            // In a link of its kind, Insert › Link and Ctrl+K edit it, as in Word.
            Command::Link if self.link.as_ref().is_some_and(|link| !link.page) => {
                self.run(Command::LinkAction(LinkCommand::Edit));
            }
            Command::PageLink if self.link.as_ref().is_some_and(|link| link.page) => {
                self.run(Command::LinkAction(LinkCommand::Edit));
            }
            Command::Link => self.open_dialog(DialogKind::Link),
            Command::PageLink => self.open_dialog(DialogKind::PageLink),
            Command::LinkAction(command) => self.link_command(command),
            Command::Image(command) => self.image_command(command),
            // In either view. The page first takes its cursor back from the ribbon, then says
            // so, and the command runs there (see `Page::editing_command`).
            Command::Clipboard(command) => {
                self.page
                    .post(json!({ "type": "clipboard", "name": command.name() }));
                self.focus_web();
            }
            Command::Insert(Insert::Image) => self.open_dialog(DialogKind::Image),
            Command::Insert(Insert::Video) => self.open_dialog(DialogKind::Video),
            Command::Insert(insert) => {
                let block = match insert {
                    Insert::Table => Block::Table(Table::new(3, 2)),
                    Insert::Code => Block::Code {
                        language: String::new(),
                        code: String::new(),
                    },
                    Insert::Mermaid => Block::Code {
                        language: "mermaid".into(),
                        // As `Flowchart.starter` in web/diagram/flowchart.js: the page then
                        // opens it in the diagram panel.
                        code: "flowchart TD\n    accTitle: A new flowchart\n    A([Start]) --> B[First step]\n    B --> C([End])".into(),
                    },
                    Insert::Equation => Block::Math("x^2 + y^2 = z^2".into()),
                    _ => Block::Rule,
                };
                self.insert_block(block);
            }
            // The Styles box is for the headings selected in the Navigation pane, if any.
            Command::Kind(ParagraphKind::Heading(level)) if !self.selected_headings.is_empty() => {
                self.set_heading_level(Some(level));
            }
            Command::Kind(ParagraphKind::Normal) if !self.selected_headings.is_empty() => {
                self.set_heading_level(None);
            }
            // Editing commands, for the visual page.
            command => {
                if self.mode != Mode::Visual {
                    return;
                }
                let message = match command {
                    Command::Undo => json!({ "name": "undo" }),
                    Command::Redo => json!({ "name": "redo" }),
                    Command::Inline(inline) => json!({ "name": "inline", "mark": inline.mark() }),
                    Command::ClearFormatting => json!({ "name": "clearFormatting" }),
                    Command::ChangeCase(case) => {
                        json!({ "name": "changeCase", "to": case.name() })
                    }
                    Command::Kind(kind) => match kind {
                        ParagraphKind::Normal => json!({ "name": "kind", "kind": "normal" }),
                        ParagraphKind::Heading(level) => {
                            json!({ "name": "kind", "kind": "heading", "level": level })
                        }
                        ParagraphKind::Quote => json!({ "name": "kind", "kind": "quote" }),
                    },
                    Command::List(kind) => json!({
                        "name": "list",
                        "list": match kind {
                            ListKind::Bullet => "bullet",
                            ListKind::Numbered => "numbered",
                            ListKind::Task { .. } => "task",
                        },
                    }),
                    Command::ToggleDone => json!({ "name": "toggleDone" }),
                    Command::Indent => json!({ "name": "indent" }),
                    Command::Outdent => json!({ "name": "outdent" }),
                    Command::Table(table) => table.message(),
                    Command::Diagram(diagram) => diagram.message(),
                    _ => return,
                };
                self.edit(message);
            }
        }
    }

    fn set_mode(&mut self, mode: Mode) {
        if mode == self.mode {
            return;
        }
        match mode {
            Mode::Source => self.request(Purpose::ToSource, "doc"),
            Mode::Visual => self.request(Purpose::ToVisual, "markdown"),
        }
    }

    /// Inserts `block` at the cursor in the visual page.
    fn insert_block(&mut self, block: Block) {
        if self.mode != Mode::Visual {
            return;
        }
        let doc = bridge::to_pm(&Document {
            properties: Properties::None,
            blocks: vec![block],
        });
        let node = doc["content"][0].clone();
        self.edit(json!({ "name": "insert", "node": node }));
    }

    /// The picture dialog, for the picture or video at `pos` in the page, which keeps how it is
    /// written.
    fn edit_media(&mut self, pos: i32, attributes: Vec<(String, String)>) {
        let media = Media {
            attributes,
            ..Media::default()
        };
        self.dialog = Some(Dialog {
            kind: DialogKind::EditMedia(pos),
            fields: vec![media.source().to_string(), media.alt_text().to_string()],
        });
        self.pending_media = Some(media);
    }

    /// The Image tab's commands, for the selected picture or video.
    fn image_command(&mut self, command: ImageCommand) {
        let Some(image) = self.image.clone().filter(|_| self.mode == Mode::Visual) else {
            return;
        };
        match command {
            ImageCommand::Edit => self.edit_media(image.pos, image.media.attributes),
            ImageCommand::Remove => self.edit(json!({ "name": "removeImage" })),
            ImageCommand::Format(format) if format == image.media.syntax => self.focus_page(),
            ImageCommand::Format(format) => {
                let media = switched(&image.media, format);
                self.edit(json!({
                    "name": "setAttrs",
                    "pos": image.pos,
                    "attrs": {
                        "attributes": media.attributes,
                        "standard": format == PictureSyntax::Standard,
                    },
                }));
            }
        }
    }

    /// The Link tab's commands, for the link at the cursor.
    fn link_command(&mut self, command: LinkCommand) {
        let Some(link) = self.link.clone().filter(|_| self.mode == Mode::Visual) else {
            return;
        };
        match command {
            // The whole link is selected first, so what the dialog gives replaces it.
            LinkCommand::Edit => {
                self.edit(json!({ "name": "linkAction", "action": "select" }));
                let kind = if link.page {
                    DialogKind::PageLink
                } else {
                    DialogKind::Link
                };
                self.dialog = Some(Dialog {
                    kind,
                    fields: vec![link.href, link.text],
                });
            }
            LinkCommand::Open if !link.page => open_url(&link.href),
            LinkCommand::Open => {}
            LinkCommand::Copy => {
                if !export::copy_text(&link.href) {
                    self.report("The link could not be copied to the clipboard.".to_string());
                }
            }
            LinkCommand::Remove => {
                self.edit(json!({ "name": "linkAction", "action": "remove" }));
            }
        }
    }

    fn open_dialog(&mut self, kind: DialogKind) {
        if self.mode != Mode::Visual {
            return;
        }
        let selected = self.selected_text.clone();
        let fields = match kind {
            DialogKind::Link => vec![String::new(), selected],
            DialogKind::PageLink => vec![selected.clone(), String::new()],
            DialogKind::Image | DialogKind::Video => vec![String::new(), String::new()],
            DialogKind::EditMedia(_)
            | DialogKind::Discard(_)
            | DialogKind::Rename
            | DialogKind::Dictionary
            | DialogKind::MoveSection { .. }
            | DialogKind::PandocMissing(_)
            | DialogKind::Exported(_)
            | DialogKind::Imported(_)
            | DialogKind::DeleteTheme(_)
            | DialogKind::ApplyDocumentTheme(_)
            | DialogKind::DeletePropertyTemplate(_)
            | DialogKind::UnsavedPropertyTemplate(_)
            | DialogKind::ReportIssue
            | DialogKind::Update(_) => Vec::new(),
        };
        self.dialog = Some(Dialog { kind, fields });
    }

    /// Opens the project's issues in the browser, after saying what is needed there, unless the
    /// user has chosen not to be told again.
    fn report_issue(&mut self) {
        if self.options.explain_issues {
            self.dialog = Some(Dialog {
                kind: DialogKind::ReportIssue,
                fields: vec![String::new()],
            });
        } else {
            open_url(ISSUES_URL);
        }
    }

    fn close_dialog(&mut self, result: ContentDialogResult) {
        let Some(dialog) = self.dialog.take() else {
            return;
        };
        let field = |index: usize| {
            dialog
                .fields
                .get(index)
                .map(|f| f.trim().to_string())
                .unwrap_or_default()
        };
        match dialog.kind {
            DialogKind::Discard(pending) => match result {
                ContentDialogResult::Primary => self.save(false, Some(pending)),
                ContentDialogResult::Secondary => self.continue_pending(pending),
                _ => {}
            },
            // Over Settings, like the dictionary.
            DialogKind::DeleteTheme(name) => {
                if result == ContentDialogResult::Primary {
                    self.delete_text_theme(&name);
                }
            }
            DialogKind::DeletePropertyTemplate(name) => {
                if result == ContentDialogResult::Primary {
                    self.delete_property_template(&name);
                }
            }
            DialogKind::UnsavedPropertyTemplate(action) => {
                self.resolve_unsaved_template(result, action);
            }
            DialogKind::ApplyDocumentTheme(name) => {
                if result == ContentDialogResult::Primary {
                    if field(0) == "1" {
                        self.options.ask_document_theme = false;
                    }
                    self.set_document_theme(name);
                }
            }
            DialogKind::ReportIssue => {
                if result == ContentDialogResult::Primary {
                    if field(0) == "1" {
                        self.options.explain_issues = false;
                    }
                    open_url(ISSUES_URL);
                } else if self.settings.is_none() {
                    self.focus_page();
                }
            }
            // Over Settings: the page is not there to take the focus.
            DialogKind::Dictionary => {
                if result == ContentDialogResult::Primary {
                    self.change_dictionary(dictionary::typed(&field(0)));
                }
            }
            DialogKind::PandocMissing(_) if result == ContentDialogResult::Secondary => {
                self.settings = Some(SettingsCategory::Options);
            }
            DialogKind::Update(update) => match result {
                ContentDialogResult::Primary => self.install_update(update),
                ContentDialogResult::Secondary => {
                    self.toggle_update_on_close(&update);
                    self.focus_page();
                }
                _ => {
                    self.update_later(&update);
                    self.focus_page();
                }
            },
            DialogKind::Exported(path) if result == ContentDialogResult::Secondary => {
                if !show_in_folder(&path) {
                    self.report(format!(
                        "The folder of {} could not be opened.",
                        file_name(&path)
                    ));
                }
            }
            _ if result != ContentDialogResult::Primary => self.focus_page(),
            DialogKind::PandocMissing(_) => open_url(crate::pandoc::DOWNLOAD_URL),
            DialogKind::Exported(path) => {
                if !shell_open(&path.to_string_lossy()) {
                    self.report(format!("{} could not be opened.", file_name(&path)));
                }
            }
            DialogKind::Link => {
                if !field(0).is_empty() {
                    self.edit(json!({ "name": "link", "href": field(0), "text": field(1) }));
                } else {
                    self.focus_page();
                }
            }
            DialogKind::PageLink => {
                if !field(0).is_empty() {
                    self.edit(json!({ "name": "pageLink", "page": field(0), "text": field(1) }));
                } else {
                    self.focus_page();
                }
            }
            DialogKind::Image | DialogKind::Video => {
                if !field(0).is_empty() {
                    self.insert_block(Block::Media(Media::new(
                        &field(0),
                        &field(1),
                        self.options.picture_format,
                    )));
                }
            }
            DialogKind::EditMedia(pos) => {
                let mut media = self.pending_media.take().unwrap_or_default();
                media.set("source", &field(0));
                media.set("alt-text", &field(1));
                let attributes: Vec<Value> = media
                    .attributes
                    .iter()
                    .map(|(key, value)| json!([key, value]))
                    .collect();
                self.edit(json!({
                    "name": "setAttrs",
                    "pos": pos,
                    "attrs": { "attributes": attributes },
                }));
            }
            DialogKind::Imported(_) => self.focus_page(),
            DialogKind::MoveSection { heading, places } => {
                let place = field(0).parse().ok().and_then(|at: usize| places.get(at));
                if let Some(before) = place {
                    self.move_section(heading, before.clone());
                }
            }
            DialogKind::Rename => {
                self.rename(&field(0));
                self.focus_page();
            }
        }
    }

    /// Renames the open file in its folder. Without an extension, the name keeps the file's own.
    fn rename(&mut self, name: &str) {
        let Some(path) = self.path.clone() else {
            return;
        };
        let target = match renamed_path(&path, name) {
            Ok(Some(target)) => target,
            Ok(None) => return,
            Err(problem) => {
                self.report(problem);
                return;
            }
        };
        // Windows names ignore case, so a change of case alone is the same file.
        let same_file =
            target.to_string_lossy().to_lowercase() == path.to_string_lossy().to_lowercase();
        if target.exists() && !same_file {
            self.report(format!(
                "There is already a file called {} in this folder.",
                file_name(&target)
            ));
            return;
        }
        match std::fs::rename(&path, &target) {
            Ok(()) => {
                self.status = format!("Renamed to {}", file_name(&target));
                recent::remove(&path);
                self.remember_file(&target);
                self.path = Some(target);
                self.read_file_info();
            }
            Err(error) => self.report(format!("The file could not be renamed: {error}")),
        }
    }

    /// Opens a new document in a window of its own, a little down and right of this one, which
    /// stays as it is.
    fn new_window(&mut self) {
        let started = std::env::current_exe().and_then(|exe| {
            let mut command = std::process::Command::new(exe);
            command.env_remove("KB_SELF_TEST");
            match settings::placement(self.close_guard.window.get()) {
                Some(place) => command.env(NEW_WINDOW, place.cascaded().to_text()),
                None => command.env_remove(NEW_WINDOW),
            };
            command.spawn()
        });
        if let Err(error) = started {
            self.report(format!("A new window could not be opened: {error}"));
        }
    }

    fn confirm_discard(&mut self, pending: Pending) {
        if self.dirty {
            self.dialog = Some(Dialog {
                kind: DialogKind::Discard(pending),
                fields: Vec::new(),
            });
        } else {
            self.continue_pending(pending);
        }
    }

    fn continue_pending(&mut self, pending: Pending) {
        match pending {
            Pending::Close => {
                self.close_guard.allow.set(true);
                _ = self.window.request_close();
            }
            Pending::Open => {
                let picked = file_dialog()
                    .set_title("Open Knowledge Base page")
                    .add_filter("Markdown", &["md", "markdown"])
                    .add_filter("All files", &["*"])
                    .pick_file();
                if let Some(path) = picked {
                    self.open_path(path);
                }
            }
            Pending::OpenFile(path) => self.open_path(path),
            Pending::Import => self.pick_import_file(),
            Pending::Cloud(action) => {
                if self.synced {
                    self.cloud_request = Some(action);
                }
            }
            Pending::Update(update) => self.start_installing(&update),
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        match std::fs::read_to_string(&path) {
            Ok(text) => {
                let text = text.strip_prefix('\u{feff}').unwrap_or(&text);
                // Saved with the properties' new names.
                let text = document_theme::renamed_old_keys(text);
                let document = parse(&text);
                let found = github_markdown(&document);
                self.load(document);
                self.github = github_offer(found).map(|text| GitHubNote { text, offer: true });
                self.status = format!("Opened {}", file_name(&path));
                self.problem = None;
                self.remember_file(&path);
                self.path = Some(path);
                self.read_file_info();
            }
            Err(error) => {
                // Moved or deleted: no use in the list. (One on a drive that is away stays.)
                if error.kind() == std::io::ErrorKind::NotFound
                    && path.parent().is_some_and(|folder| folder.exists())
                {
                    self.recent = recent::remove(&path);
                }
                self.report(format!("Could not open {}: {error}", path.display()));
            }
        }
    }

    /// Reads what Windows knows about the open file, for the Document Properties page.
    fn read_file_info(&mut self) {
        self.file_info = self.path.as_deref().and_then(file_info::FileInfo::read);
        self.synced = self.path.as_deref().is_some_and(cloud::is_synced);
    }

    /// Runs the OneDrive command asked for (see `cloud`), off the UI thread: OneDrive opens its
    /// own window for it. One at a time.
    fn start_cloud(&mut self, context: &ComponentContext<Self>) {
        let Some(action) = self.cloud_request.take() else {
            return;
        };
        let Some(path) = self.path.clone() else {
            return;
        };
        if self.cloud_task.is_some() {
            return;
        }
        let window = self.close_guard.window.get();
        self.cloud_task = Some(context.spawn_background(move |_| {
            Msg::CloudDone(action, cloud::run(action, &path, window))
        }));
    }

    /// Puts a file opened or saved at the top of File › Open recent (not in `KB_SELF_TEST`).
    ///
    /// OneDrive's temporary copy of a SharePoint file is not listed, as OneDrive deletes it. The
    /// same file in a synced folder is, where there is one: it is looked for the first time, in
    /// the background.
    fn remember_file(&mut self, path: &std::path::Path) {
        if self.self_test.is_some() {
            return;
        }
        if open_in_app::is_temporary(path) {
            match &self.original {
                Some((copy, original)) if copy == path => {
                    if let Some(original) = original {
                        self.recent = recent::add(original);
                    }
                }
                _ => {
                    self.original = Some((path.to_path_buf(), None));
                    self.original_request = Some(path.to_path_buf());
                }
            }
            return;
        }
        self.recent = recent::add(path);
    }

    /// Looks for the original of the temporary copy just opened, off the UI thread.
    fn find_original(&mut self, context: &ComponentContext<Self>) {
        if let Some(copy) = self.original_request.take() {
            context.spawn_background(move |_| {
                let original = open_in_app::synced_original(&copy).unwrap_or_else(|error| {
                    crate::log::log!("no synced original of {}: {error}", copy.display());
                    None
                });
                Msg::OriginalFound(copy, original)
            });
        }
    }

    /// Whether the open page is a file whose name can be changed here. Not OneDrive's temporary
    /// copy of a SharePoint file.
    fn can_rename(&self) -> bool {
        self.path.as_deref().is_some_and(|path| !open_in_app::is_temporary(path))
    }

    /// Where dialogs to save a file start while OneDrive's temporary copy is open, as OneDrive
    /// deletes what is in its folder: the original's folder, or else Documents.
    fn lasting_folder(&self) -> Option<PathBuf> {
        let path = self.path.as_deref().filter(|path| open_in_app::is_temporary(path))?;
        match &self.original {
            Some((copy, Some(original))) if copy == path => {
                original.parent().map(std::path::Path::to_path_buf)
            }
            _ => open_in_app::documents_folder(),
        }
    }

    /// Saves the page, choosing a file first for Save As or a page never saved. The page's
    /// content is asked for and written when it comes (see `reply`); `then` runs after that.
    fn save(&mut self, choose_path: bool, then: Option<Pending>) {
        let path = match (&self.path, choose_path) {
            (Some(path), false) => path.clone(),
            _ => {
                let name = self.path.as_ref().and_then(|p| p.file_name()).map_or_else(
                    || suggested_name(&self.headings),
                    |n| n.to_string_lossy().into_owned(),
                );
                let mut dialog = file_dialog()
                    .set_title("Save Knowledge Base page")
                    .set_file_name(name)
                    .add_filter("Markdown", &["md"]);
                // An imported page goes beside its Word document at first, where its pictures are.
                if self.path.is_none()
                    && let Some(folder) = &self.import_folder
                {
                    dialog = dialog.set_directory(folder);
                }
                if let Some(folder) = self.lasting_folder() {
                    dialog = dialog.set_directory(folder);
                }
                let picked = dialog.save_file();
                match picked {
                    Some(path) => path,
                    None => return,
                }
            }
        };
        let what = if self.mode == Mode::Source { "markdown" } else { "doc" };
        self.request(Purpose::Save { path, then }, what);
    }

    /// Writes the page's Markdown, from the page's reply `id`, to `path`; whether that worked.
    fn write(&mut self, path: &std::path::Path, markdown: &str, id: u64) -> bool {
        match std::fs::write(path, markdown) {
            Ok(()) => {
                self.mark_clean();
                self.just_saved = true;
                self.status = format!("Saved {} at {}", file_name(path), now());
                self.problem = None;
                self.remember_file(path);
                self.path = Some(path.to_path_buf());
                self.read_file_info();
                // The page compares what that reply sent with what it has now: it says if it
                // changed while the file was being written.
                self.page.post(json!({ "type": "saved", "id": id }));
                if self.self_test.is_some() {
                    crate::log::log!("self-test: saved {}", path.display());
                    std::process::exit(0);
                }
                true
            }
            Err(error) => {
                self.report(format!("Could not save {}: {error}", path.display()));
                false
            }
        }
    }

    /// Shows the "Saved" tag for a while after a save (a new save starts the time over), and
    /// takes it away early when the page changes again.
    fn update_saved_tag(&mut self, context: &ComponentContext<Self>) {
        let just_saved = std::mem::take(&mut self.just_saved);
        if just_saved || self.dirty {
            self.hide_saved_tag();
        }
        if just_saved && !self.dirty {
            self.saved_tag = Some(context.spawn_background(|_| {
                std::thread::sleep(SAVED_TAG_TIME);
                Msg::HideSavedTag
            }));
        }
    }

    /// Takes the "Saved" tag away, if it is showing.
    fn hide_saved_tag(&mut self) {
        self.just_saved = false;
        if let Some(task) = self.saved_tag.take() {
            task.cancel();
        }
    }

    /// `KB_SELF_TEST`: once the page is ready, switch to the Markdown view and back, search for
    /// `KB_SELF_TEST_QUERY` (if set) and make the first result bold, check spelling, then save
    /// to the test's file (which quits). Each step logs what it found.
    fn advance_self_test(&mut self) {
        let Some(test) = self.self_test.as_mut() else {
            return;
        };
        test.step += 1;
        let step = test.step;
        crate::log::log!("self-test: step {step}");
        let query = std::env::var("KB_SELF_TEST_QUERY").unwrap_or_default();
        match step {
            1 => self.set_mode(Mode::Source),
            2 => self.set_mode(Mode::Visual),
            // The results come as a `matches` message, which moves the test on.
            3 if !query.is_empty() => {
                self.query = query;
                self.run_search();
            }
            3 | 4 => {
                if step == 4
                    && let Some(found) = self.matches.first().cloned()
                {
                    crate::log::log!(
                        "self-test: {} results; first {:?} at {}–{}",
                        self.matches.len(),
                        found.text,
                        found.start,
                        found.end
                    );
                    match (
                        std::env::var("KB_SELF_TEST_LINK"),
                        std::env::var("KB_SELF_TEST_TABLE"),
                    ) {
                        // KB_SELF_TEST_LINK: the cursor in the first result (in a link), then the
                        // Link tab's page commands: "remove", or "edit:<address>" and
                        // "editPage:<page>" (select the link, then give the dialog's address or
                        // page and an empty text, as Edit Link does).
                        (Ok(commands), _) => {
                            self.select(found.start + 1, found.start + 1, 0.33);
                            for command in commands.split(',').map(str::trim) {
                                crate::log::log!("self-test: link {command}");
                                let select = json!({ "name": "linkAction", "action": "select" });
                                match command.split_once(':') {
                                    Some(("edit", href)) => {
                                        self.edit(select);
                                        self.edit(json!({ "name": "link", "href": href }));
                                    }
                                    Some(("editPage", page)) => {
                                        self.edit(select);
                                        self.edit(json!({ "name": "pageLink", "page": page }));
                                    }
                                    _ => self.edit(json!({ "name": "linkAction", "action": command })),
                                }
                            }
                        }
                        // KB_SELF_TEST_TABLE: the cursor at the first result (in a table), then
                        // Table Layout's commands, by the page's names, with any argument after
                        // a colon: "columnLeft,align:right,sort:desc,toText:comma".
                        (_, Ok(commands)) => {
                            self.select(found.start, found.start, 0.33);
                            for command in commands.split(',').map(str::trim) {
                                let (action, argument) =
                                    command.split_once(':').unwrap_or((command, ""));
                                crate::log::log!("self-test: table {action} {argument}");
                                self.edit(json!({
                                    "name": "table",
                                    "action": action,
                                    "align": argument,
                                    "descending": argument == "desc",
                                    "separator": argument,
                                }));
                            }
                        }
                        (_, Err(_)) => {
                            self.select(found.start, found.end, 0.33);
                            // KB_SELF_TEST_CASE: Change Case instead of bold, by the page's
                            // names: "sentence", "lower", "upper", "title" or "toggle".
                            self.edit(match std::env::var("KB_SELF_TEST_CASE") {
                                Ok(case) => json!({ "name": "changeCase", "to": case }),
                                Err(_) => json!({ "name": "inline", "mark": "bold" }),
                            });
                            // KB_SELF_TEST_CLEAR: then Clear Formatting.
                            if std::env::var_os("KB_SELF_TEST_CLEAR").is_some() {
                                self.run(Command::ClearFormatting);
                            }
                            // KB_SELF_TEST_UNDO: undo it again, which leaves nothing unsaved.
                            if std::env::var_os("KB_SELF_TEST_UNDO").is_some() {
                                self.edit(json!({ "name": "undo" }));
                            }
                        }
                    }
                }
                if let Some(test) = self.self_test.as_mut() {
                    test.step = 4;
                }
                // The issues come as a reply, which moves the test on.
                self.check_spelling();
            }
            _ => {
                crate::log::log!("self-test: unsaved changes: {}", self.dirty);
                crate::log::log!("self-test: {} spelling issues", self.spelling.len());
                for issue in self.spelling.iter().take(5) {
                    crate::log::log!(
                        "self-test: misspelled {:?} at {}–{}, suggestions {:?}",
                        issue.word,
                        issue.start,
                        issue.end,
                        issue.suggestions
                    );
                }
                // KB_SELF_TEST_FIX: apply every first suggestion before saving.
                if std::env::var_os("KB_SELF_TEST_FIX").is_some() {
                    let all = Rc::clone(&self.spelling);
                    self.correct(&all);
                }
                // KB_SELF_TEST_REPLACE: replace every result of the search with this.
                if let Ok(replacement) = std::env::var("KB_SELF_TEST_REPLACE") {
                    self.replacement = replacement;
                    self.replace_all();
                }
                // KB_SELF_TEST_LEVEL: give every heading this level (0: make it a paragraph), as
                // the Navigation pane's menu does.
                if let Some(level) = std::env::var("KB_SELF_TEST_LEVEL")
                    .ok()
                    .and_then(|level| level.parse::<u8>().ok())
                {
                    for index in 0..self.headings.len() {
                        self.selected_headings.click(index, true, false, None, &[]);
                    }
                    self.set_heading_level((level > 0).then_some(level));
                }
                // KB_SELF_TEST_MOVE: move the section of the heading with this text, before the
                // one after a ">" or else to the end, as the Navigation pane's menu does.
                if let Ok(wanted) = std::env::var("KB_SELF_TEST_MOVE") {
                    let (heading, before) = wanted.split_once('>').unwrap_or((&wanted, ""));
                    let known = |text: &str| {
                        let at = self.headings.iter().position(|found| found.text == text)?;
                        Some((at, text.to_string()))
                    };
                    let before = known(before);
                    if let Some(heading) = known(heading) {
                        self.move_section(heading, before);
                    }
                }
                // KB_SELF_TEST_GITHUB: write GitHub Markdown as SharePoint does.
                if std::env::var_os("KB_SELF_TEST_GITHUB").is_some() {
                    crate::log::log!("self-test: {:?}", self.github);
                    // The page's reply ends the test (see `github_read`).
                    return self.run(Command::GitHubToSharePoint);
                }
                // KB_SELF_TEST_EXPORT: export to this .docx, .odt, .html or .pdf file before saving.
                match std::env::var_os("KB_SELF_TEST_EXPORT").map(PathBuf::from) {
                    Some(target) => {
                        let format = match target.extension().and_then(|end| end.to_str()) {
                            Some("odt") => ExportFormat::OpenDocument,
                            Some("html") => ExportFormat::Html,
                            Some("pdf") => ExportFormat::Pdf,
                            _ => ExportFormat::Word,
                        };
                        self.export(format, Some(target));
                    }
                    None => self.finish_self_test(),
                }
            }
        }
    }

    /// `KB_SELF_TEST`: saves to the test's file, which quits.
    fn finish_self_test(&mut self) {
        if let Some(test) = &self.self_test {
            let path = test.output.clone();
            let what = if self.mode == Mode::Source { "markdown" } else { "doc" };
            self.request(Purpose::Save { path, then: None }, what);
        }
    }

    /// A change the app made itself (Document Properties, the dictionary, the document's
    /// theme, an import): unsaved until a save, whatever is undone in the page.
    fn keep_change(&mut self) {
        self.kept_changes = true;
        self.dirty = true;
    }

    /// The page matches the file: just opened or saved.
    fn mark_clean(&mut self) {
        self.page_changed = false;
        self.kept_changes = false;
        self.dirty = false;
    }

    /// Shows `message` above the page, for something that went wrong or needs the user.
    fn report(&mut self, message: String) {
        self.status = message.clone();
        self.problem = Some(message);
    }

    /// The window's title, as the taskbar shows it: the document, then the app.
    pub fn title(&self) -> String {
        format!("{} - {APP_NAME}", self.document_title())
    }

    /// The open document's name.
    pub fn document_name(&self) -> String {
        self.path
            .as_deref()
            .map_or_else(|| "Untitled".to_string(), file_name)
    }

    /// The open document's name, marked when it has unsaved changes.
    pub fn document_title(&self) -> String {
        let name = self.document_name();
        format!("{name}{}", if self.dirty { " (Unsaved)" } else { "" })
    }

    /// Ctrl+wheel over the page: a zoom step for each whole notch.
    fn wheel(&mut self, delta: i32) {
        // A reversed direction drops what was gathered.
        if delta.signum() != self.wheel_zoom.signum() {
            self.wheel_zoom = 0;
        }
        self.wheel_zoom += delta;
        while self.wheel_zoom.abs() >= WHEEL_NOTCH {
            let up = self.wheel_zoom > 0;
            self.wheel_zoom -= WHEEL_NOTCH * self.wheel_zoom.signum();
            self.run(Command::Zoom(if up { Zoom::In } else { Zoom::Out }));
        }
    }
}

/// What writing the document's pictures as standard Markdown did, for the user.
fn standard_pictures_note(changed: usize) -> String {
    match changed {
        0 => "There were no pictures to change to standard Markdown.".to_string(),
        1 => "1 picture was changed to standard Markdown. Undo changes it back.".to_string(),
        _ => format!(
            "{changed} pictures were changed to standard Markdown. Undo changes them back."
        ),
    }
}

/// How many pictures changing a page to SharePoint's form left, and why, in a sentence of its own.
fn pictures_left_note(left: usize) -> String {
    let pictures = match left {
        0 => return String::new(),
        1 => "1 picture was".to_string(),
        _ => format!("{left} pictures were"),
    };
    format!(
        " {pictures} left in standard Markdown, inside a line of text, a link, a list, a table, an \
         alert or a footnote: the SharePoint KB format needs a line of its own."
    )
}

/// "1 alert", "2 alerts", joined with "and"; empty if there are none of any.
fn counted(things: &[(usize, &str)]) -> String {
    let some: Vec<String> = things
        .iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, name)| format!("{count} {name}{}", if *count == 1 { "" } else { "s" }))
        .collect();
    some.join(" and ")
}

/// What of a page's GitHub Markdown SharePoint has no form for, in a sentence of its own.
fn github_kept(found: GitHubMarkdown) -> String {
    let kept = counted(&[(found.alerts, "alert"), (found.footnotes, "footnote")]);
    if kept.is_empty() {
        return kept;
    }
    let (have, stay) = if found.alerts + found.footnotes == 1 {
        ("has", "stays")
    } else {
        ("have", "stay")
    };
    format!(" {kept} {have} no SharePoint form and {stay} as written.")
}

/// The offer to change a page just opened to SharePoint's form, if it has GitHub Markdown that
/// can be.
fn github_offer(found: GitHubMarkdown) -> Option<String> {
    let changes = found.convertible;
    (found.is_github() && changes.any()).then(|| {
        format!(
            "This document has GitHub Markdown. {} can be changed to the SharePoint KB format.{}",
            counted(&[(changes.pictures, "picture"), (changes.equations, "equation")]),
            github_kept(found)
        )
    })
}

/// What changing a page's GitHub Markdown did, for the user; `left` is what it still has.
fn github_done_note(done: Converted, left: GitHubMarkdown) -> String {
    let changed = counted(&[(done.pictures, "picture"), (done.equations, "equation")]);
    let note = if !done.any() {
        "There was nothing to change to the SharePoint KB format.".to_string()
    } else if done.pictures + done.equations == 1 {
        format!("{changed} was changed to the SharePoint KB format. Undo changes it back.")
    } else {
        format!("{changed} were changed to the SharePoint KB format. Undo changes them back.")
    };
    note + &pictures_left_note(done.left) + &github_kept(left)
}

/// A file name from the page's first heading, as SharePoint page names usually match it.
fn suggested_name(headings: &[HeadingInfo]) -> String {
    let name: String = headings
        .first()
        .map_or("Untitled", |heading| heading.text.as_str())
        .chars()
        .filter(|c| !r#"\/:*?"<>|"#.contains(*c))
        .collect();
    let name = name.trim();
    format!("{}.md", if name.is_empty() { "Untitled" } else { name })
}

fn file_name(path: &std::path::Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// The local time as HH:MM, for the status bar.
fn now() -> String {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetLocalTime(time: *mut SystemTime);
    }
    let mut time = std::mem::MaybeUninit::<SystemTime>::uninit();
    // SAFETY: GetLocalTime fully initializes the structure it is given.
    let time = unsafe {
        GetLocalTime(time.as_mut_ptr());
        time.assume_init()
    };
    format!("{:02}:{:02}", time.hour, time.minute)
}

/// The path a file would have under the name typed in the Rename dialog, in the same folder.
/// None when the name is empty or unchanged; an error for a name Windows does not allow.
fn renamed_path(path: &std::path::Path, name: &str) -> Result<Option<PathBuf>, String> {
    let name = name.trim();
    if name.is_empty() {
        return Ok(None);
    }
    if let Some(bad) = name.chars().find(|c| r#"<>:"/\|?*"#.contains(*c) || c.is_control()) {
        return Err(format!("A file name can't contain {bad}."));
    }
    if name.ends_with('.') {
        return Err("A file name can't end with a full stop.".into());
    }
    // Without an extension, the file keeps its own (.md).
    let mut file = PathBuf::from(name);
    if file.extension().is_none()
        && let Some(extension) = path.extension()
    {
        file.set_extension(extension);
    }
    let target = path.with_file_name(file);
    Ok((target != path).then_some(target))
}

/// Whether two Markdown texts are the same page, ignoring how lines end and blank lines at the
/// end.
fn same_markdown(a: &str, b: &str) -> bool {
    let normal = |text: &str| text.replace("\r\n", "\n").replace('\r', "\n");
    normal(a).trim_end_matches('\n') == normal(b).trim_end_matches('\n')
}

/// The headings of the Markdown view's text, each at the offset (in UTF-16 units, as the page
/// counts) its line starts at.
/// Which of `headings` the cursor at `caret` is under: the last one starting at or before it.
/// The visual page says which, by index (`caret_heading`, clamped to the headings there are).
/// Otherwise the heading positions are from when typing last paused, and the cursor would seem
/// to pass the next heading while typing before it, so the cursor is taken back by how far the
/// text has grown since (`shift`), which is where an edit just before it moved the headings.
fn current_heading(
    headings: &[HeadingInfo],
    caret: Option<i32>,
    caret_heading: Option<Option<usize>>,
    shift: i32,
) -> Option<usize> {
    if headings.is_empty() {
        return None;
    }
    match caret_heading {
        Some(index) => index.map(|index| index.min(headings.len() - 1)),
        None => {
            let caret = caret? - shift;
            headings
                .iter()
                .rposition(|heading| heading.position <= caret)
        }
    }
}

fn source_headings(text: &str) -> Vec<HeadingInfo> {
    let mut starts = vec![0];
    let mut position = 0;
    for character in text.chars() {
        position += character.len_utf16() as i32;
        if character == '\n' {
            starts.push(position);
        }
    }
    crate::markdown::headings(text)
        .into_iter()
        .filter_map(|heading| {
            Some(HeadingInfo {
                level: heading.level,
                text: heading.text,
                position: *starts.get(heading.line)?,
                top: heading.top,
            })
        })
        .collect()
}

/// Opens a web address in the default browser. Only web and mail addresses: a page could
/// otherwise run a program.
pub(crate) fn open_url(url: &str) {
    let lower = url.to_ascii_lowercase();
    if !["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
    {
        crate::log::log!("not opening {url}: not a web address");
        return;
    }
    shell_open(url);
}

/// Opens File Explorer at the folder of `path`, with the file selected; whether that worked.
fn show_in_folder(path: &std::path::Path) -> bool {
    use std::os::windows::process::CommandExt;
    // Explorer reads `/select,` and the quoted path itself, so the argument is passed as is.
    // Its exit code means nothing (it is 1 even when the folder opens), so only starting counts.
    let started = std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{}\"", path.display()))
        .spawn();
    if let Err(error) = &started {
        crate::log::log!("could not show {}: {error}", path.display());
    }
    started.is_ok()
}

/// Has Windows open `target` in the program for it; whether that worked.
fn shell_open(target: &str) -> bool {
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(
            hwnd: *mut core::ffi::c_void,
            operation: *const u16,
            file: *const u16,
            parameters: *const u16,
            directory: *const u16,
            show: i32,
        ) -> *mut core::ffi::c_void;
    }
    const SW_SHOWNORMAL: i32 = 1;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (operation, file) = (wide("open"), wide(target));
    // SAFETY: both strings are null-terminated and outlive the call; the rest may be null.
    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            file.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    // ShellExecute returns a value above 32 on success.
    let opened = result as usize > 32;
    if !opened {
        crate::log::log!("could not open {target}: ShellExecute returned {}", result as usize);
    }
    opened
}

impl Editor {
    /// The document's headings in page order, for the Navigation pane.
    pub fn outline(&self) -> Vec<OutlineEntry> {
        let mut occurrences: HashMap<(u8, String), usize> = HashMap::new();
        let mut entries: Vec<OutlineEntry> = Vec::new();
        for heading in &self.headings {
            let count = occurrences
                .entry((heading.level, heading.text.clone()))
                .or_default();
            let key = OutlineKey {
                level: heading.level,
                text: heading.text.clone(),
                occurrence: *count,
            };
            *count += 1;
            entries.push(OutlineEntry {
                heading: heading.clone(),
                key,
                has_children: false,
                current: false,
            });
        }
        for index in 0..entries.len() {
            let level = entries[index].heading.level;
            entries[index].has_children = entries
                .get(index + 1)
                .is_some_and(|next| next.heading.level > level);
        }
        if let Some(current) = current_heading(
            &self.headings,
            self.caret,
            self.caret_heading,
            self.caret_shift,
        ) {
            entries[current].current = true;
        }
        entries
    }

    /// The headings the Navigation pane shows, by index: those not under a collapsed one.
    fn visible_headings(&self) -> Vec<usize> {
        self.visible_entries(&self.outline())
            .into_iter()
            .map(|(index, _)| index)
            .collect()
    }

    /// Takes the page's headings. While they are the same ones, perhaps at other levels, they
    /// stay selected and collapsed; otherwise the selection ends.
    fn set_headings(&mut self, headings: Vec<HeadingInfo>) {
        let same = headings.len() == self.headings.len()
            && headings
                .iter()
                .zip(&self.headings)
                .all(|(new, old)| new.text == old.text);
        if !same {
            self.headings = headings;
            self.selected_headings.clear();
            return;
        }
        let releveled = headings
            .iter()
            .zip(&self.headings)
            .any(|(new, old)| new.level != old.level);
        let before = self.outline();
        self.headings = headings;
        if !releveled {
            return;
        }
        let after = self.outline();
        let collapsed: Vec<usize> = before
            .iter()
            .enumerate()
            .filter(|(_, entry)| self.collapsed.remove(&entry.key))
            .map(|(index, _)| index)
            .collect();
        self.collapsed
            .extend(collapsed.into_iter().map(|index| after[index].key.clone()));
        // A selected heading does not vanish under one that is collapsed.
        for index in self.selected_headings.iter() {
            let mut level = after[index].heading.level;
            for above in after[..index].iter().rev() {
                if above.heading.level < level {
                    level = above.heading.level;
                    self.collapsed.remove(&above.key);
                }
            }
        }
    }

    /// A click on a heading in the Navigation pane.
    fn click_heading(&mut self, index: usize) {
        let Some(position) = self.headings.get(index).map(|heading| heading.position) else {
            return;
        };
        let current = self.outline().iter().position(|entry| entry.current);
        let visible = self.visible_headings();
        let (ctrl, shift) = keys::selection_keys();
        if self
            .selected_headings
            .click(index, ctrl, shift, current, &visible)
        {
            // A heading goes to the top of the window, as in Word, whatever is below it.
            self.select(position, position, 0.0);
        }
    }

    /// The level all the headings selected in the Navigation pane have, if it is the same.
    fn selected_level(&self) -> Option<u8> {
        let mut levels = self
            .selected_headings
            .iter()
            .filter_map(|index| self.headings.get(index))
            .map(|heading| heading.level);
        let first = levels.next()?;
        levels.all(|level| level == first).then_some(first)
    }

    /// The style the Styles box shows: that of the headings selected in the Navigation pane
    /// (`None` if they differ), or else the one at the cursor.
    fn shown_style(&self) -> Option<ParagraphKind> {
        if self.selected_headings.is_empty() {
            Some(self.selection.kind)
        } else {
            self.selected_level().map(ParagraphKind::Heading)
        }
    }

    /// Opens the Navigation pane's menu on the heading it was asked for.
    fn open_heading_menu(
        &mut self,
        place: &heading_menu::Place,
        context: &ComponentContext<Self>,
    ) {
        // Reactor may use the list's element again for another tab.
        if self.explorer_tab != ExplorerTab::Headings {
            return;
        }
        let Some(&index) = self.visible_headings().get(place.row) else {
            return;
        };
        self.selected_headings.menu(index);
        // One section at a time.
        let movable = (self.selected_headings.iter().count() == 1
            && !self.section_places(index).is_empty())
        .then_some(index);
        match heading_menu::open(place, self.selected_level(), movable, &context.sender()) {
            Ok(menu) => self.heading_menu = Some(menu),
            Err(error) => crate::log::log!("could not open the headings' menu: {error:?}"),
        }
    }

    /// Gives the headings selected in the Navigation pane `level`, or makes them paragraphs, as
    /// one edit.
    fn set_heading_level(&mut self, level: Option<u8>) {
        let chosen: Vec<(usize, HeadingInfo)> = self
            .selected_headings
            .iter()
            .filter_map(|index| Some((index, self.headings.get(index)?.clone())))
            .filter(|(_, heading)| level != Some(heading.level))
            .collect();
        if chosen.is_empty() {
            return;
        }
        if self.mode == Mode::Source {
            let headings = chosen
                .into_iter()
                .map(|(index, heading)| (index, heading.text))
                .collect();
            self.request(Purpose::HeadingLevel { headings, level }, "markdown");
            return;
        }
        let headings: Vec<Value> = chosen
            .iter()
            // The page counts from the heading itself, not the start of its text.
            .map(|(_, heading)| json!({ "pos": heading.position - 1, "text": heading.text }))
            .collect();
        self.page.post(json!({
            "type": "command",
            "name": "headingLevel",
            "level": level,
            "headings": headings,
        }));
        // So that Ctrl+Z undoes it.
        self.focus_web();
    }

    /// Where the section of the heading at `index` can be moved (see `section_places`).
    fn section_places(&self, index: usize) -> Vec<Option<usize>> {
        let levels: Vec<Option<u8>> = self
            .headings
            .iter()
            .map(|heading| heading.top.then_some(heading.level))
            .collect();
        section_places(&levels, index)
    }

    /// Navigation › Move section: asks where to move the heading at `index`.
    fn ask_where_to_move(&mut self, index: usize) {
        let known = |index: usize| {
            let heading = self.headings.get(index)?;
            Some((index, heading.text.clone()))
        };
        let Some(heading) = known(index) else {
            return;
        };
        let places: Vec<_> = self
            .section_places(index)
            .into_iter()
            .map(|place| place.and_then(known))
            .collect();
        if places.is_empty() {
            return;
        }
        self.dialog = Some(Dialog {
            kind: DialogKind::MoveSection { heading, places },
            fields: vec!["0".into()],
        });
    }

    /// Moves a heading and everything under it before another heading, or to the end, as one
    /// edit.
    fn move_section(&mut self, heading: KnownHeading, before: Option<KnownHeading>) {
        if self.mode == Mode::Source {
            self.request(Purpose::MoveSection { heading, before }, "markdown");
            return;
        }
        let place = |(index, text): &KnownHeading| {
            let heading = self.headings.get(*index).filter(|now| now.text == *text)?;
            // The page counts from the heading itself, not the start of its text.
            Some(json!({ "pos": heading.position - 1, "text": text }))
        };
        let from = place(&heading);
        let to = before.as_ref().map(place);
        let (Some(from), None | Some(Some(_))) = (from, &to) else {
            return self.report(NOT_MOVED.into());
        };
        self.edit(json!({ "name": "moveSection", "heading": from, "before": to.flatten() }));
    }

    /// The same in the Markdown view, whose text is `markdown`.
    fn move_source_section(
        &mut self,
        markdown: &str,
        heading: &KnownHeading,
        before: Option<&KnownHeading>,
    ) {
        if self.mode != Mode::Source {
            return;
        }
        // The text may have changed since the headings were last read.
        let now = source_headings(markdown);
        let unchanged = std::iter::once(heading)
            .chain(before)
            .all(|(index, text)| now.get(*index).is_some_and(|heading| heading.text == *text));
        let moved = unchanged
            .then(|| move_section(markdown, heading.0, before.map(|(index, _)| *index)))
            .flatten();
        let Some((markdown, index)) = moved else {
            return self.report(NOT_MOVED.into());
        };
        let position = source_headings(&markdown).get(index).map(|heading| heading.position);
        self.page
            .post(json!({ "type": "setSource", "markdown": markdown }));
        if let Some(position) = position {
            self.select(position, position, 0.0);
        }
    }

    /// Gives headings of the Markdown view, whose text is `markdown`, `level`, or makes them
    /// paragraphs.
    fn set_source_level(
        &mut self,
        markdown: &str,
        chosen: &[(usize, String)],
        level: Option<u8>,
    ) {
        if self.mode != Mode::Source {
            return;
        }
        // The text may have changed since the headings were last read.
        let now = source_headings(markdown);
        let unchanged = chosen
            .iter()
            .all(|(index, text)| now.get(*index).is_some_and(|heading| heading.text == *text));
        let indexes: Vec<usize> = chosen.iter().map(|(index, _)| *index).collect();
        let changed = unchanged
            .then(|| restyle_headings(markdown, &indexes, level))
            .flatten();
        match changed {
            Some(markdown) => {
                self.page
                    .post(json!({ "type": "setSource", "markdown": markdown }));
                self.focus_web();
            }
            None => self.report(
                "Those headings could not be changed. Change them in the Markdown text instead."
                    .into(),
            ),
        }
    }
}

impl Editor {
    /// Whether the Spelling pane is on screen.
    fn spelling_shown(&self) -> bool {
        self.show_navigation && self.explorer_tab == ExplorerTab::Spelling
    }

    /// Drops what is known about the page's spelling: it is another page now, or another view
    /// of it.
    fn forget_spelling(&mut self) {
        self.stop_spelling();
        self.spelling_afresh = true;
        self.spelling_all.clear();
        self.spelling = Rc::default();
        self.spelling_choice.clear();
    }

    /// Adds a word to the document's dictionary.
    fn ignore_word(&mut self, word: String) {
        self.ignored_words.insert(word.clone());
        self.filter_spelling();
        if self.mode == Mode::Source {
            self.request(Purpose::AddToDictionary(word), "markdown");
        } else if dictionary::add(&mut self.properties, &word) {
            self.keep_change();
        }
    }

    /// Opens the Edit Dictionary dialog.
    fn open_dictionary(&mut self, words: &[String]) {
        self.dialog = Some(Dialog {
            kind: DialogKind::Dictionary,
            // As the text box ends its lines.
            fields: vec![words.join("\r")],
        });
    }

    /// Makes `words` the document's dictionary, from its dialog.
    fn change_dictionary(&mut self, words: Vec<String>) {
        // A word taken out is checked again, also where it was ignored.
        self.ignored_once
            .retain(|(word, _)| !self.ignored_words.contains(word) || words.contains(word));
        if self.mode == Mode::Source {
            self.set_dictionary(words.clone());
            self.request(Purpose::SetDictionary(words), "markdown");
        } else if words != dictionary::terms(&self.properties) {
            dictionary::set(&mut self.properties, &words);
            self.keep_change();
        }
    }

    /// The words in the document's dictionary, as they are now.
    fn set_dictionary(&mut self, words: Vec<String>) {
        let words: HashSet<String> = words.into_iter().collect();
        if words != self.ignored_words {
            self.ignored_words = words;
            self.filter_spelling();
        }
    }

    /// The Spelling tab was opened: checks the whole page, with no results until then.
    /// The Accessibility tab was opened: checks the page, with no results until then.
    fn open_accessibility(&mut self) {
        self.accessibility = None;
        self.check_accessibility();
    }

    /// Asks the page for its parts, to check them for accessibility.
    fn check_accessibility(&mut self) {
        self.last_accessibility_check = self.next_request;
        self.request(Purpose::Accessibility, "accessibility");
    }

    /// Whether the Accessibility pane is on screen.
    fn accessibility_shown(&self) -> bool {
        self.show_navigation && self.explorer_tab == ExplorerTab::Accessibility
    }

    fn open_spelling(&mut self) {
        self.spelling_afresh = true;
        self.spelling_all.clear();
        self.spelling = Rc::default();
        self.check_spelling();
    }

    /// Drops the check under way, if any.
    fn stop_spelling(&mut self) {
        if let Some((_, Some(task))) = self.spell_check.take() {
            task.cancel();
        }
    }

    /// The page's reply about its right-click menu: opens it, first finding the corrections for
    /// the misspelled word it was asked for on, if any, in the background.
    fn open_page_menu(&mut self, mut reply: Value, context: &ComponentContext<Self>) {
        // (A word with Markdown inside it is left to the user, as in the Spelling pane.)
        let word = reply["misspelled"]["word"]
            .as_str()
            .filter(|word| word.chars().all(|c| !"*_~=`[]()<>\\".contains(c)))
            .map(str::to_string);
        let Some(word) = word else {
            return self.page.menu_reply(&reply);
        };
        let speller = self.menu_speller.clone();
        self.menu_task = Some(context.spawn_background(move |_| {
            match speller.suggestions(&word) {
                Ok(suggestions) => reply["misspelled"]["suggestions"] = json!(suggestions),
                // The browser's own may be there.
                Err(error) => crate::log::log!("no suggestions for the menu: {error}"),
            }
            Msg::MenuReady(reply)
        }));
    }

    fn wants_suggestions(&self) -> bool {
        self.spelling_shown() || self.self_test.is_some()
    }

    /// Checks `blocks`, the page's prose, in the background.
    fn spell_round(
        &mut self,
        blocks: std::sync::Arc<Value>,
        afresh: bool,
        context: &ComponentContext<Self>,
    ) {
        let suggest = self.wants_suggestions();
        let Some((check, task)) = &mut self.spell_check else {
            return;
        };
        let (check, speller) = (*check, self.speller.clone());
        // Underlining needs no suggestions, which take long.
        let round = if suggest { spelling::ROUND } else { std::time::Duration::ZERO };
        *task = Some(context.spawn_background(move |token| {
            let started = std::time::Instant::now();
            let result = speller.check(&blocks, afresh, round, || token.is_cancelled());
            crate::log::log!("spelling checked in {:?}", started.elapsed());
            let result = match result {
                Some(result) => result.map_err(|error| error.to_string()),
                // Cancelled: this message is not delivered.
                None => Err("cancelled".into()),
            };
            Msg::Spelled(check, blocks, result)
        }));
    }

    /// Takes the results of a round of a background check, and starts the next one if there
    /// are more suggestions to come.
    fn spelled(
        &mut self,
        check: u64,
        blocks: std::sync::Arc<Value>,
        result: Result<spelling::Found, String>,
        context: &ComponentContext<Self>,
    ) {
        if self.spell_check.as_ref().is_none_or(|(current, _)| *current != check) {
            return;
        }
        self.spelling_afresh = false;
        self.shown_spell_check = check;
        let mut more = false;
        match result {
            Ok(found) => {
                more = found.more;
                self.spelling_all = found.issues;
            }
            Err(error) => {
                crate::log::log!("checking spelling failed: {error}");
                // Not at every pause in typing.
                if self.spelling_shown() {
                    self.report("Windows spell checking is not available.".into());
                }
                self.spelling_all.clear();
            }
        }
        self.filter_spelling();
        if more && self.wants_suggestions() {
            self.spell_round(blocks, false, context);
            return;
        }
        self.spell_check = None;
        if self.self_test.as_ref().is_some_and(|test| test.step == 4) {
            self.advance_self_test();
        }
    }

    /// Asks the page for its prose, to underline every misspelling in it and list them in the
    /// Spelling pane, leaving out what the user ignored.
    fn check_spelling(&mut self) {
        self.stop_spelling();
        // Numbered as the request for the page's prose is.
        self.last_spell_check = self.next_request;
        self.spell_check = Some((self.last_spell_check, None));
        self.request(Purpose::Spelling, "spelling");
    }

    /// The misspellings to show: all of them, less what the user ignored. A word in the
    /// dictionary in lower case is also known with capitals.
    fn filter_spelling(&mut self) {
        let mut seen: HashMap<String, usize> = HashMap::new();
        let ignored_once = &self.ignored_once;
        let ignored_words = &self.ignored_words;
        let shown = self
            .spelling_all
            .iter()
            .filter(|issue| {
                let count = seen.entry(issue.word.clone()).or_default();
                let key = (issue.word.clone(), *count);
                *count += 1;
                !ignored_words.contains(&issue.word)
                    && !ignored_words.contains(&issue.word.to_lowercase())
                    && !ignored_once.contains(&key)
            })
            .cloned()
            .collect();
        self.spelling = Rc::new(shown);
        let starts: HashSet<i32> = self.spelling.iter().map(|issue| issue.start).collect();
        self.spelling_choice.retain(|start, _| starts.contains(start));
        self.underline_spelling();
    }

    /// Has the page underline the misspellings shown. It leaves its underlines alone if it has
    /// changed since the check: it will be checked again.
    fn underline_spelling(&mut self) {
        let words: Vec<Value> = self
            .spelling
            .iter()
            .map(|issue| json!([issue.start, issue.end, issue.word]))
            .collect();
        self.page.post(json!({
            "type": "spelling",
            "check": self.shown_spell_check,
            "words": words,
        }));
    }

    /// Identifies a misspelling across edits: its word, and which occurrence of that word in
    /// the page it is (counting ignored ones too).
    fn occurrence_key(&self, index: usize) -> Option<(String, usize)> {
        let issue = self.spelling.get(index)?;
        let ordinal = self
            .spelling_all
            .iter()
            .take_while(|other| other.start != issue.start)
            .filter(|other| other.word == issue.word)
            .count();
        Some((issue.word.clone(), ordinal))
    }

    /// The suggestion picked for a misspelling, or its first one.
    fn chosen_suggestion(&self, issue: &spelling::Issue) -> Option<String> {
        let choice = self.spelling_choice.get(&issue.start).copied().unwrap_or(0);
        issue.suggestions.get(choice).cloned()
    }

    /// Replaces each misspelling with its chosen suggestion (one undo step). Misspellings
    /// without a suggestion are left alone. The pane shows the result at once; the page reports
    /// the edit, and is then checked again.
    fn correct(&mut self, issues: &[spelling::Issue]) {
        let mut changes: Vec<(i32, i32, String)> = Vec::new();
        // The page leaves alone a word that has changed since it was checked.
        let mut messages: Vec<Value> = Vec::new();
        for issue in issues {
            if let Some(replacement) = self.chosen_suggestion(issue) {
                messages.push(json!([issue.start, issue.end, replacement, issue.word]));
                changes.push((issue.start, issue.end, replacement));
            }
        }
        let changed = changes.len();
        if changed == 0 {
            return;
        }
        self.page
            .post(json!({ "type": "replace", "changes": messages }));
        self.stop_spelling();
        let moved = |start: i32| -> i32 {
            let by: i32 = changes
                .iter()
                .filter(|(at, ..)| *at < start)
                .map(|(at, end, text)| text.encode_utf16().count() as i32 - (end - at))
                .sum();
            start + by
        };
        self.spelling_choice = self
            .spelling_choice
            .iter()
            .filter(|(start, _)| !changes.iter().any(|(at, ..)| at == *start))
            .map(|(start, choice)| (moved(*start), *choice))
            .collect();
        self.spelling_all = spelling::after_changes(&self.spelling_all, &changes);
        self.filter_spelling();
        self.status = if changed == 1 {
            "Corrected 1 misspelling.".into()
        } else {
            format!("Corrected {changed} misspellings.")
        };
    }

    /// Searches the page for the query; the results come back as a `matches` message.
    fn run_search(&mut self) {
        if self.query.is_empty() {
            self.matches = Rc::default();
            self.current_match = None;
        }
        self.page.post(json!({
            "type": "find",
            "query": self.query,
            "matchCase": self.match_case,
            "wholeWords": self.whole_words,
        }));
    }

    /// New search results, after a search or an edit. Keeps the current result where it was
    /// when possible: the first result at or after it.
    fn read_matches(&mut self, message: &Value) {
        if message["query"].as_str() != Some(self.query.as_str()) {
            return;
        }
        let previous = self
            .current_match
            .and_then(|index| self.matches.get(index))
            .map(|found| found.start);
        let matches = message["matches"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|found| {
                Some(SearchMatch {
                    start: found["from"].as_i64()? as i32,
                    end: found["to"].as_i64()? as i32,
                    before: found["before"].as_str()?.to_string(),
                    text: found["text"].as_str()?.to_string(),
                    after: found["after"].as_str()?.to_string(),
                })
            })
            .collect();
        self.matches = Rc::new(matches);
        self.current_match =
            previous.and_then(|start| self.matches.iter().position(|found| found.start >= start));
        if std::mem::take(&mut self.advance_after_replace) && !self.matches.is_empty() {
            self.current_match = Some(self.current_match.unwrap_or(0));
            self.go_to_match();
        }
        if !self.query.is_empty() && self.self_test.as_ref().is_some_and(|test| test.step == 3) {
            self.advance_self_test();
        }
    }

    fn step_match(&mut self, forward: bool) {
        let count = self.matches.len();
        if count == 0 {
            return;
        }
        self.current_match = Some(match self.current_match {
            None if forward => 0,
            None => count - 1,
            Some(index) if forward => (index + 1) % count,
            Some(index) => (index + count - 1) % count,
        });
        self.go_to_match();
    }

    /// Selects the current result in the page and scrolls it a third of the way down.
    fn go_to_match(&mut self) {
        let Some(found) = self
            .current_match
            .and_then(|index| self.matches.get(index).cloned())
        else {
            return;
        };
        self.select(found.start, found.end, 0.33);
    }

    /// Replaces the current result (or goes to the first one), then moves to the next, as
    /// Word's Replace button does.
    fn replace_current(&mut self) {
        let Some(found) = self
            .current_match
            .and_then(|index| self.matches.get(index).cloned())
        else {
            self.step_match(true);
            return;
        };
        self.page.post(json!({
            "type": "replace",
            // Left alone if the page has changed since it was searched.
            "changes": [[found.start, found.end, self.replacement, found.text]],
        }));
        self.advance_after_replace = true;
    }

    fn replace_all(&mut self) {
        // The page has the results: it replaces what it finds now.
        let replaced = self.matches.len();
        if replaced > 0 {
            self.page
                .post(json!({ "type": "replaceAll", "text": self.replacement }));
        }
        self.current_match = None;
        self.status = match replaced {
            0 => "No results to replace.".into(),
            1 => "Replaced 1 result.".into(),
            count => format!("Replaced {count} results."),
        };
    }
}

/// A file dialog owned by the editor window, so it is modal like Word's Open and Save As.
fn file_dialog() -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new();
    match Owner::active() {
        Some(owner) => dialog.set_parent(&owner),
        None => dialog,
    }
}

/// The app's active window, as a parent for file dialogs.
struct Owner(std::num::NonZeroIsize);

impl Owner {
    fn active() -> Option<Self> {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetActiveWindow() -> isize;
        }
        // SAFETY: GetActiveWindow has no preconditions; it returns 0 when there is none.
        std::num::NonZeroIsize::new(unsafe { GetActiveWindow() }).map(Self)
    }
}

impl raw_window_handle::HasWindowHandle for Owner {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let handle = raw_window_handle::Win32WindowHandle::new(self.0);
        // SAFETY: the window is the app's own and outlives the modal dialog that borrows it.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(handle.into()) })
    }
}

impl raw_window_handle::HasDisplayHandle for Owner {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

/// A search for `text` as it is: in quotes when it would read as a search for something else (see
/// `searchPattern` in `web/editor.js`).
fn literal_query(text: String) -> String {
    let quoted = text.len() > 2 && text.starts_with('"') && text.ends_with('"');
    if quoted || text.ends_with('*') {
        format!("\"{text}\"")
    } else {
        text
    }
}

/// The word count in the status bar, such as "1,204 words".
fn words_label(words: u64) -> String {
    file_info::grouped(words) + if words == 1 { " word" } else { " words" }
}

/// The zoom slider is not linear, as in Word: its middle is 100%, the left half covers
/// 10–100% and the right half 100–500%.
pub fn slider_to_zoom(position: f64) -> f64 {
    let position = position.clamp(0.0, 100.0);
    let zoom = if position <= 50.0 {
        MIN_ZOOM + (1.0 - MIN_ZOOM) * position / 50.0
    } else {
        1.0 + (MAX_ZOOM - 1.0) * (position - 50.0) / 50.0
    };
    (zoom * 100.0).round() / 100.0
}

pub fn zoom_to_slider(zoom: f64) -> f64 {
    let zoom = zoom.clamp(MIN_ZOOM, MAX_ZOOM);
    if zoom <= 1.0 {
        (zoom - MIN_ZOOM) / (1.0 - MIN_ZOOM) * 50.0
    } else {
        50.0 + (zoom - 1.0) / (MAX_ZOOM - 1.0) * 50.0
    }
}

/// Gives the Styles box its styled list, once per native box (the ribbon rebuilds the box when
/// its layout changes). Runs after each render and each message, as the box may only now exist.
fn hook_styles_box(styles_box: &ElementRef<ComboBox>, hooked: &Rc<std::cell::Cell<usize>>) {
    let hooked = Rc::clone(hooked);
    _ = styles_box.request_native_object(move |result| {
        let Ok(object) = result else { return };
        let address = windows_core::Interface::as_raw(&object) as usize;
        if hooked.get() != address && styles_box::hook(&object).is_ok() {
            hooked.set(address);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clipboard_commands_come_back_from_the_page_by_name() {
        for (_, command) in PASTE_MENU {
            let Command::Clipboard(command) = command else { panic!("{command:?}") };
            assert_eq!(ClipboardCommand::from_name(command.name()), Some(command));
        }
        for command in [ClipboardCommand::Cut, ClipboardCommand::Copy] {
            assert_eq!(ClipboardCommand::from_name(command.name()), Some(command));
        }
        // Only these: the page names the command the app runs.
        assert_eq!(ClipboardCommand::from_name("selectAll"), None);
    }

    #[test]
    fn a_renamed_file_keeps_its_folder_and_extension() {
        let path = std::path::Path::new(r"C:\KB\old name.md");
        let renamed = |name| renamed_path(path, name);
        assert_eq!(
            renamed("New name"),
            Ok(Some(PathBuf::from(r"C:\KB\New name.md")))
        );
        assert_eq!(
            renamed("notes.txt"),
            Ok(Some(PathBuf::from(r"C:\KB\notes.txt")))
        );
        assert_eq!(renamed("  "), Ok(None));
        assert_eq!(renamed("old name"), Ok(None));
        assert!(renamed("a/b").is_err());
        assert!(renamed("what?").is_err());
        assert!(renamed("trailing.").is_err());
    }

    #[test]
    fn markdown_read_back_from_the_editor_matches_what_it_was_given() {
        assert!(same_markdown("# A\n\nText\n", "# A\r\rText"));
        assert!(same_markdown("a\r\nb", "a\nb\n\n"));
        assert!(!same_markdown("# A\n\nText", "# A\n\nText!"));
    }

    #[test]
    fn slider_has_100_percent_in_the_middle() {
        assert_eq!(slider_to_zoom(0.0), MIN_ZOOM);
        assert_eq!(slider_to_zoom(50.0), 1.0);
        assert_eq!(slider_to_zoom(100.0), MAX_ZOOM);
        for percent in [10, 25, 50, 100, 120, 300, 500] {
            let zoom = f64::from(percent) / 100.0;
            assert!(
                (slider_to_zoom(zoom_to_slider(zoom)) - zoom).abs() < 0.011,
                "{percent}%"
            );
        }
    }

    #[test]
    fn page_width_off_goes_back_to_the_zoom_before() {
        for zoom in [0.5, 1.0, 1.37, 3.0] {
            let (during, fit) = Zoom::PageWidth.apply(zoom, None);
            assert_eq!((during, fit), (1.0, Some(zoom)));
            assert_eq!(Zoom::PageWidth.apply(during, fit), (zoom, None));
        }
    }

    #[test]
    fn another_zoom_leaves_page_width() {
        assert_eq!(Zoom::To(100).apply(1.0, Some(2.0)), (1.0, None));
        assert_eq!(Zoom::In.apply(1.0, Some(2.0)), (1.1, None));
        assert_eq!(Zoom::Out.apply(1.0, Some(2.0)), (0.9, None));
    }

    #[test]
    fn source_headings_are_at_their_lines() {
        let headings = source_headings("# One\n\ntext\n\n## Two\n");
        assert_eq!(headings.len(), 2);
        assert_eq!((headings[0].level, headings[0].position), (1, 0));
        assert_eq!((headings[1].level, headings[1].position), (2, 13));
    }

    #[test]
    fn the_current_heading_stays_while_typing_before_the_next() {
        // "# One\n\ntext\n\n## Two\n": Two starts at 13.
        let headings = source_headings("# One\n\ntext\n\n## Two\n");
        // The Markdown view: five characters typed at the end of "text" put the cursor at 16,
        // past where Two was, but Two has moved on by five too.
        assert_eq!(current_heading(&headings, Some(16), None, 5), Some(0));
        assert_eq!(current_heading(&headings, Some(18), None, 5), Some(1));
        assert_eq!(current_heading(&headings, Some(16), None, 0), Some(1));
        // Deleting moves the cursor back, and the headings with it.
        assert_eq!(current_heading(&headings, Some(10), None, -2), Some(0));
        assert_eq!(current_heading(&headings, None, None, 0), None);
        // The visual page says which heading, whatever the positions.
        assert_eq!(current_heading(&headings, Some(16), Some(Some(0)), 0), Some(0));
        assert_eq!(current_heading(&headings, Some(1), Some(None), 0), None);
        // Before the headings have caught up with a new one.
        assert_eq!(current_heading(&headings, Some(40), Some(Some(2)), 0), Some(1));
        assert_eq!(current_heading(&[], Some(1), Some(Some(0)), 0), None);
    }

    #[test]
    fn selected_text_is_searched_for_as_it_is() {
        let query = |text: &str| literal_query(text.into());
        assert_eq!(query("reset"), "reset");
        assert_eq!(query("reset*"), "\"reset*\"");
        assert_eq!(query("\"reset\""), "\"\"reset\"\"");
        assert_eq!(query("\""), "\"");
    }

    #[test]
    fn word_counts_have_thousands_separators() {
        assert_eq!(words_label(0), "0 words");
        assert_eq!(words_label(1), "1 word");
        assert_eq!(words_label(999), "999 words");
        assert_eq!(words_label(1204), "1,204 words");
        assert_eq!(words_label(1234567), "1,234,567 words");
    }

    #[test]
    fn pictures_that_stay_are_mentioned() {
        let (page, done) = github_to_sharepoint_in_source(
            "![A](a.png)\n\nSee ![B](b.png) here\n\n> [!NOTE]\n> C\n",
        );
        let note = github_done_note(done, github_markdown(&parse(&page)));
        assert!(note.starts_with("1 picture was changed to the SharePoint KB format."), "{note}");
        assert!(note.contains(" 1 picture was left in standard Markdown, inside a line"), "{note}");
        assert!(note.contains("1 alert has no SharePoint form"), "{note}");
        // Nothing left: nothing said.
        let (_, done) = github_to_sharepoint_in_source("![A](a.png)\n");
        assert!(!github_done_note(done, GitHubMarkdown::default()).contains("left"));
    }

    #[test]
    fn github_markdown_is_offered_to_be_changed() {
        let offer = |page: &str| github_offer(github_markdown(&parse(page)));
        assert_eq!(
            offer("> [!NOTE]\n> A\n\n![A](a.png)\n\n![B](b.png)\n\n```math\nx\n```\n").as_deref(),
            Some(
                "This document has GitHub Markdown. 2 pictures and 1 equation can be changed to \
                 the SharePoint KB format. 1 alert has no SharePoint form and stays as written."
            )
        );
        // Nothing to change, or nothing of GitHub's.
        assert_eq!(offer("> [!NOTE]\n> A\n"), None);
        assert_eq!(offer("![A](a.png)\n"), None);
    }

    #[test]
    fn a_new_page_is_named_after_its_first_heading() {
        let heading = |text: &str| HeadingInfo {
            level: 1,
            text: text.into(),
            position: 1,
            top: true,
        };
        assert_eq!(suggested_name(&[heading("Reset: a password?")]), "Reset a password.md");
        assert_eq!(suggested_name(&[]), "Untitled.md");
        assert_eq!(suggested_name(&[heading("  ")]), "Untitled.md");
    }
}
