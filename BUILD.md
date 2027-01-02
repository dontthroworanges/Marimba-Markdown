## Build and run

Requirements:
- Windows 10 or 11
- Rust 1.95 or later (`winget install Rustlang.Rustup`)
- Visual Studio 2022 Build Tools with the C++ workload
- The Microsoft Edge WebView2 Runtime, which the page runs in (part of Windows 11; on Windows 10 it comes with Edge, or from Microsoft's WebView2 download page)

```powershell
cargo run --release                       # empty page
cargo run --release -- samples\all-features.md
cargo test                                # Markdown and page round-trip tests
```

The first build downloads the Windows App SDK runtime (2.4.0) and copies it next to the executable. The app runs self-contained, so it needs no installer or MSIX package.

Set `KB_EDITOR_LOG=<file>` to write a log of editor events for debugging (it includes the page's script errors, and enables the page's developer tools: right-click › Inspect).

The page's files are in `web/`. A debug build serves them straight from there, so a change to `editor.js` or `editor.css` shows on the next start without a rebuild; a release build carries them inside the exe. `web/vendor/tiptap.js` is built from `web/package.json` (`npm ci`, then `npm run build`, in `web/`) and checked in, so building the app does not need Node.js. `web/vendor/mermaid.js`, which draws Mermaid diagrams, is Mermaid's own standalone build, downloaded at a fixed version and checked against its npm hash by `pwsh tools/mermaid.ps1`; the page loads it only when it has a diagram.

## CI and releases

GitHub Actions (`.github/workflows/`) builds and tests every push to `main` and every pull request on Windows, and checks that `web/vendor/tiptap.js` matches its sources. To release: bump `version` in `Cargo.toml` (and `Cargo.lock`), commit, then tag and push, e.g. `git tag v0.5.0 && git push origin v0.5.0`. The release workflow checks the tag against `Cargo.toml`, runs the tests, and publishes a GitHub release with the zip that `build/publish.ps1 -Zip` makes (run it yourself to see it; it writes to `publish/`). A tag with `beta`, `rc` or `alpha` in it makes a pre-release.

**Release layout.** The zip holds one folder, `MarimbaMarkdown`. The launcher sits at its top: it is in `launcher/`, built as `MarimbaMarkdownLauncher.exe` and renamed `MarimbaMarkdown.exe`. The app and its runtime files are in `app\`. People run the top exe, which starts `app\MarimbaMarkdown.exe` with the same arguments.

**Updates.** The app checks GitHub's latest release at startup and skips pre-releases. Turning off Settings › About › "Check for updates automatically" stops the startup check; the button on that page still checks (`src/update.rs`, `src/app/updates.rs`). When there is a newer release, the app:

1. downloads its `MarimbaMarkdown-<version>-win-x64.zip` to `%LOCALAPPDATA%\Marimba Markdown\Updates`;
2. checks it against the SHA-256 digest GitHub gives for it;
3. unpacks it and offers it, with the release's notes drawn from their Markdown (`src/app/view/release_notes.rs`): restart now, update when the app closes, or later.

"Update when I close" writes the version to `install-on-close` in that `Updates` folder, so it is kept after a restart and every window knows it. The last window to close then runs the launcher as below, with `--no-start`, so that the app stays closed. It is tried once: if it fails, the next start offers the update again.

Restarting runs the new launcher with `--apply-update --target <install folder> --wait <app's process id>`. Once the app has quit, the launcher:

1. copies the new `app\` beside the old one;
2. swaps them, keeping `app.old` to roll back to until the swap is done;
3. copies the top-level files;
4. starts the new version, unless it was given `--no-start`.

If the folder needs administrator rights, it asks for them. Only a copy running from this layout can update itself, so keep the asset's name and layout when changing the workflow.

Releases up to 0.8.0 were named for the app's old name, SharePoint Article Manager (`SharePointKBArticleManager-<version>-win-x64.zip`, holding `SharePointArticleManager.exe`). Those copies look only for assets with that name and layout, so they do not find 0.8.1 and later: their users download Marimba Markdown once by hand, and it updates itself from then on.

## What it supports

Every element from Microsoft's [Create and edit a SharePoint Knowledge Base manually](https://support.microsoft.com/en-us/sharepoint/knowledge-base/create-edit-knowledge-base-manually) page:

| Feature | Where in the app |
| --- | --- |
| Headings 1–6, Paragraph, Quote | Home › Styles box (each style shown in its own look, as in the SharePoint web editor), right-click › Styles, Quote button, Ctrl+Alt+1–6, Ctrl+Shift+N |
| Bold, italic, strikethrough, `==highlight==` | Home, Ctrl+B / Ctrl+I / Ctrl+Shift+X / Ctrl+Shift+H |
| Change Case: Sentence case, lowercase, UPPERCASE, Capitalize Each Word, tOGGLE cASE | Home › Font, for the selected text |
| Clear Formatting, which also joins the lines of text pasted from a PDF (`runningOn` in `web/editor.js` says which lines run on) | Home › Font, for the selected text |
| Inline code, inline math `$…$` | Home, Ctrl+Alt+C |
| Bulleted, numbered and task lists, nesting. Enter starts the next item of the same kind (Enter on an empty item ends the list); wrapped lines line up with the item's text | Home, Ctrl+Shift+L, Tab / Shift+Tab |
| Links and `[[Page name]]` links | Home or Insert, Ctrl+K. Hovering a link shows its address at the bottom of the page; Ctrl+click opens it in the browser |
| Images and videos (`:::image …:::`, or `![alt text](address)` on its own) | Insert › Picture / Video. On the page, Edit… (or a double-click) changes the address and alt text, and the card says which format it is in. While one is selected, the Image tab has Edit Image, Remove Image and Image Format, for that one |
| Picture format: every picture in the SharePoint KB format or standard Markdown (`src/markdown/images.rs`) | Document Properties › Markdown format, in either view, as one edit to undo; to the SharePoint KB format, GitHub Markdown changes with them (below). Settings › Options › Picture format is for new and imported pictures. Pictures inside a line of text, a link, a list or a table stay in standard Markdown |
| Tables | Insert › Table. Cells hold formatted text; while the cursor is in a table, a bar above it adds and removes rows and columns, or removes the table. Tab moves to the next cell |
| Code blocks, Mermaid diagrams | Insert › Code block / Diagram |
| Display math `$$ … $$` | Insert › Equation |
| Horizontal rule | Insert › Divider |
| Document properties: custom properties (YAML front matter), the document's dictionary of ignored spellings (Edit Dictionary), and the file's size and dates | File › Document Properties, which opens Settings › Document Properties |
| Markdown source | View › Markdown, or the Visual / Markdown buttons beside the zoom in the status bar |
| Web pages (.html) | File › Export As › Web Page (.html): one file with its styles and pictures in it, looking as the visual editor does, with check boxes and equations (MathML) and no scripts. A moon button in the corner shows the page in dark colors, and a sun changes it back: a check box that the styles look at (`.dark-mode` in `assets/export.css`), with the editor's dark page's colors in place of the theme's. The page opens light and prints light. A page with three or more headings has them listed beside it (above it in a narrow window) as contents: links to the headings, with chevrons that hide those under one; they are not printed. Pictures that cannot be downloaded are shown from their addresses. Needs Pandoc, as below |
| PDFs (.pdf) | File › Export As › PDF (.pdf): the web page above, printed on Letter paper with the margins of exported Word documents, with bookmarks of its headings and tags for screen readers. Diagrams are PNG pictures at three times their size, so that their labels are not text inside their figure tags, and each figure tag is given its bounding box (BBox), which PDF/UA checkers such as PAC ask for, and is placed as a block (Placement Block) unless it stands in a line of text. Pictures that cannot be downloaded become links, and links to files beside the page become text. Needs Pandoc, as below |
| Word documents (.docx) | File › Export As › Microsoft Word (.docx). Needs [Pandoc](https://pandoc.org) 3.1.11 or later (tested up to 3.15; a newer one is used if it gives back a trial page unchanged), which you install yourself: for just your account with its installer or `winget install --source winget --exact --id JohnMacFarlane.Pandoc`, or from its ZIP file. The app finds it in its usual folders or on PATH, or where Settings › Options › Pandoc says. Web pictures are downloaded into the document; videos, and pictures that cannot be downloaded, become links. `[[Page name]]` links become text. Mermaid diagrams are drawn as pictures (PNG in Word and OpenDocument documents, SVG in HTML and PDF), in light colors, with their accTitle and accDescr as alt text; one with a mistake stays its source, and the export says so |
| Word count | Left of the status bar: the words on the page, updated as you type. Equations, pictures and properties are not counted |
| Zoom 10–500% | Status bar slider, View › Zoom, Ctrl++ / Ctrl+- / Ctrl+0, Ctrl+mouse wheel over the page |
| Page Width | View › Page Width (its own button beside the zoom box), or its button in the status bar: the page as wide as the window leaves room for, at 100%. Clicking it again goes back to the zoom from before |
| Ribbon layouts | Chevron at the end of the ribbon: Single Line Ribbon (one row of small buttons) or Classic Ribbon (groups with large buttons and group names), as in Word for the web |
| Narrow windows | Ribbon commands (whole groups in the Classic ribbon) that do not fit move into a “More” (…) menu on every tab |
| Light and dark themes, Mica | View › Theme: follow Windows, Light or Dark. The window uses the Mica backdrop; the page stays white in every theme (unless View › Switch Background is on). The title and tabs sit on Mica too, with no color of their own; the selected tab is underlined in the accent color (see Appearance) |
| SharePoint look | The page uses SharePoint's modern-page type: Segoe UI, 14px body text, 28/24/20/18px semibold headings with a rule under Heading 1 and 2, #323130 text and #0078D4 links. This is the built-in SharePoint text theme (see Theme Manager) |
| Theme Manager (text themes) | Settings › Theme Manager, or Home › Styles › Theme Manager: the font, color, weight (100–900) and size (8–96px) of Headings 1–6 and Paragraph, to match an organization's branding (quotes are not themed: they follow Paragraph, in SharePoint's muted grey). The built-in theme, shown as SharePoint (Default), can't be changed; New theme copies the theme in use, which can then be renamed, changed and deleted (after a confirmation). Home › Styles has a box to switch between themes quickly (in the "More" menu as Text theme when the window is narrow). Import… and Export… read and write a theme as JSON (`"format": "marimba-markdown-theme"`; parts and values left out are SharePoint's). The theme in use styles the visual page, the Styles box, and Word, PDF and HTML exports; the saved Markdown is unchanged. In Word, a weight uses a face of its own where Windows has one (such as Segoe UI Semibold or Light), and bold otherwise. On the dark page (Switch Background) the theme's fonts and sizes stay but its colors give way to the dark page's. Themes are kept in `%APPDATA%\Marimba Markdown\themes.json`; a Paragraph font size chosen in an earlier version becomes a theme of its own |
| Dark page | View › Switch Background, as in Word: the page goes dark. The saved file is unchanged |
| App Appearance | Settings › App Appearance, as in SharePoint Term Store Manager: App theme (the same choice as View › Theme) and Accent color, Windows' or one of the 48 Windows colors, for the app's buttons, switches, links, selected tab and ribbon highlights, and outlines on the page. Its lighter and darker shades are worked out from it (`SHADES` in `src/app/theme.rs`). On a change the window goes to its other theme for a moment and back, as WinUI's controls only look their colors up again then (`update_accent` in `src/app/mod.rs`) |
| Remembered between sessions | Window position and size (and whether it was maximized), theme, accent color, ribbon layout, Switch Background, the Document Editor's width and the choices in Settings (including Always show the Document Editor), in `%APPDATA%\Marimba Markdown\settings.txt` (settings saved under the app's earlier names are picked up: SharePoint Article Manager's folders in %APPDATA% and %LOCALAPPDATA% are moved to Marimba Markdown's at its first start, and KB Page Editor's settings are read) |
| Title bar | The app's name and version at the left; the open document's name centered, followed by a yellow "Unsaved" badge, like a SharePoint column pill, when it has changes ("(Unsaved)" in the window's title, which the taskbar shows). For two seconds after a save, a green "Saved" tag follows the name (less if the page is changed or another document is opened first). File › Save is greyed out while the file is up to date. File is a ribbon tab (New Document, Open, Rename, Save, Save As) like Home, Insert, Review, View and Properties. File › New Document (Ctrl+N) opens a new window and leaves the current document open. File › Rename renames the open file in its folder, in a dialog; without an extension the name keeps the file's own (.md). It is greyed out for the temporary copy that SharePoint's Open in app makes (`src/app/open_in_app.rs`) |
| Right-click menu | The page's own menu: for an underlined word, up to three corrections from the Windows spell checker (the one that underlines it, not the browser's, which checks text only when it gets to it); Cut, Copy, Paste and Select All, with a Styles submenu added (not in tables or code) that marks the style in use |
| Help | Help › About: opens Settings › About (version, description and a link to the project on GitHub). Help › Microsoft Resources: opens Microsoft's guide to creating and editing knowledge base articles in the browser. Help › Report an Issue (also in Settings › About): opens the project's issues on GitHub in the browser, after a message that they need a GitHub account, which can be turned off in the message itself |
| Settings | The gear at the right end of the tabs shows Settings over the whole window below the title bar, as in Notepad; the back arrow at the top left of the title bar returns to the page. Categories run down the left, as in Windows 11 Settings: Document Properties, Options, App Appearance, Theme Manager, Property Templates and About. While Document Properties shows, links to its sections are listed under it (`PROPERTY_SECTIONS` in `src/app/mod.rs`); each scrolls to its section, and Document Properties itself to the top. Options › Always show the Document Editor opens the Document Editor pane at every start (it can still be closed while working). Options › Show heading styles in Navigation adds each heading's style, such as (H2), in grey after its name in the Navigation pane. Options › Space below the cursor keeps blank page below the line being typed (none, a quarter, a third or half the window; a third by default) |
| Document Editor: Navigation (heading outline: click to jump, collapse), Find (click a result to go to it), Replace, Spelling. Searching for "text" in quotes finds exactly that: same case, not inside a longer word. text* finds the words that start with it, to their ends; drag its right edge to resize (tools that no longer fit move into a "…" menu) | Review › Navigation / Find / Replace / Spelling (each opens its tool; click again to close), Ctrl+F, Ctrl+H |
| Change heading styles in Navigation | Ctrl+click or Shift+click headings in the Document Editor's Navigation pane to select several, then right-click one of them and choose Heading 1–6 or Paragraph, or choose it in Home › Styles. A click or typing in the page ends the selection. Right-clicking a heading that is not selected changes that one. Works in the visual and Markdown views; one Undo takes it back |
| Spell check | Windows spell checker: misspellings are underlined in red in the visual and Markdown views (the word being typed once you move on); right-click in the visual view for suggestions and Add to dictionary. Document Editor › Spelling lists every misspelling (not in code or math) with suggestions (the words are listed at once, with a progress ring while suggestions are still being found): Change, Change all (that word only), Ignore, Ignore all, Apply all. Ignored words are kept in the document's own `Dictionary` property (`Dictionary: Contoso; Fabrikam`). Ignore skips one instance until the document is closed; once every instance is ignored, the word goes in the dictionary |
| GitHub Markdown | Alerts (`> [!NOTE]`) and footnotes have no SharePoint form: they are kept exactly as written, on cards that name them. When a file with GitHub Markdown is opened, a bar above the page offers to change what has a SharePoint form: pictures on their own (`![alt text](address)` and `<img>`), and math (`` $`x`$ `` and ` ```math `), as one edit to undo. Also in Document Properties › Markdown format, in either view (`src/markdown/github.rs`) |
| Move a section in Navigation | Right-click a heading in the Navigation pane › Move section…, and choose the heading to put it before, or the end of the document. Its text and the headings under it go with it, at the same levels. Works in the visual and Markdown views; one Undo takes it back (`src/markdown/sections.rs`, `moveSection` in `web/editor.js`) |

### Standard editing keys

| Action | Keys |
| --- | --- |
| Undo / redo | Ctrl+Z / Ctrl+Y or Ctrl+Shift+Z |
| Cut, copy, paste, select all | Ctrl+X, Ctrl+C, Ctrl+V, Ctrl+A (also Shift+Del, Ctrl+Ins, Shift+Ins) |
| Delete or move by word, start/end of line or page | Ctrl+Backspace / Ctrl+Del, Ctrl+←/→, Home/End, Ctrl+Home/End |
| New, open, save, save as | Ctrl+N, Ctrl+O or Ctrl+F12, Ctrl+S or Shift+F12, Ctrl+Shift+S or F12 |
| Find, replace, next / previous result | Ctrl+F, Ctrl+H, F3 / Shift+F3 |
| Line break within a paragraph | Shift+Enter |

Keys that would apply formatting Markdown can't store do nothing, such as underline (Ctrl+U). Ctrl+= is zoom rather than subscript.

If a file contains Markdown the editor doesn't model (HTML, footnotes, list items with several paragraphs), the editor keeps it exactly as written and shows it in a "kept as written" card. The aim is that opening and saving a file without edits leaves it unchanged; this is verified for every file in `samples/` by the tests in `src/bridge.rs` and `src/markdown/tests.rs`, and through the running app by `KB_SELF_TEST` (below).

## How it is built

```
src/
  main.rs            entry point; opens the file passed on the command line
  markdown/          Markdown ↔ document model (comrak), with round-trip tests
  bridge.rs          document model ↔ the page's document (ProseMirror JSON), with round-trip tests
  app/mod.rs         editor state, commands, files, dialogs (windows-reactor component)
  app/export.rs, app/pdf.rs   File › Export As; printing the PDF
  app/page.rs        the page's WebView2: its settings, files and message channel
  app/keys.rs        window-wide shortcuts while focus is in the ribbon or the panes
  app/view.rs        ribbon, page, Document Editor, status bar
  app/view/ribbon.rs each tab's commands as named groups, drawn as the single-line or Classic ribbon
  app/heading_selection.rs, app/heading_menu.rs   the Navigation pane's selection and right-click menu
  app/spelling.rs    the Windows spell checker, for the underlines and the Spelling pane
  app/dictionary.rs  the document's ignored words, in its front matter
  app/view/properties_page.rs  Settings › Document Properties
  app/file_info.rs   the file's size and dates, for Document Properties
  app/open_in_app.rs files opened with SharePoint's Open in app: OneDrive's temporary copies, and the synced originals
  app/settings.rs    what is remembered between sessions (window placement, View choices)
  app/settings_nav.rs the links to sections in Settings' categories
  app/view/settings_page.rs Settings: Options, App Appearance, Theme Manager and About (gear at the right of the tabs)
  app/style_menu.rs  the styles in the page's right-click menu
  app/styles_box.rs  the Styles box list, each style in its own look
  app/view/icons.rs  Fluent UI icons as glyphs of the Fluent icon font (assets/FluentSystemIcons-Regular.ttf), generated by tools/fluent-icons.ps1
  app/view/icon_layers.rs  which glyphs draw each two-color ribbon icon, generated by tools/icon-accents.py
  app/theme.rs       light and dark themes, accent colors
  winui/bindings.rs  generated WinUI bindings (a few Microsoft.UI.Xaml types, the spell checker)
  webview/bindings.rs generated WebView2 bindings
  lab/main.rs        Diagram Lab (DiagramLab.exe): the diagram form on its own, not shipped
web/
  index.html, editor.css, editor.js   the page: Tiptap set up for the SharePoint dialect
  bundle-entry.js, package.json       what goes into vendor/tiptap.js (npm run build)
  vendor/mermaid.js                   Mermaid, for drawing diagrams (tools/mermaid.ps1; MIT, vendor/LICENSE-mermaid)
  diagram/                            the diagram form: flowchart.js reads and writes flowcharts, form.js and
                                      form.css are the form (in the editor's diagram panel and in Diagram Lab),
                                      index.html and lab.js are Diagram Lab's page, tests.html their tests
assets/              the app icon (marimba-markdown*),
                     as SVG, the exe/window .ico (embedded by build.rs) and PNGs for the title bar and About;
                     and the Fluent icon font for the ribbon and menus, FluentSystemIcons-Regular.ttf (MIT,
                     same license), copied beside the exe by build.rs
design/app-icon/     the icon's purple sources, colour options, explorations and the script that rebuilds
                     the assets/ icon files in any colour (see its README)
tools/bindgen/       regenerates src/winui/bindings.rs (see filter.txt)
tools/webview-bindgen/ regenerates src/webview/bindings.rs (see filter.txt)
vendor/windows-reactor/  windows-reactor 0.100 with the patches listed below
```

**The page.** The page is one [Tiptap](https://tiptap.dev) editor (built on ProseMirror) in a WebView2, laid out as SharePoint shows the article. The app never hands it Markdown: it parses the file with its own parser (`src/markdown`), sends the page a document tree (`src/bridge.rs`), and turns the tree it gets back into Markdown with its own serializer, so the file keeps the SharePoint dialect exactly. Front matter stays on the app's side. Parts of the dialect with no editor of their own travel as blocks that keep their source: equations and Markdown kept as written are edited as text on a card; pictures and videos keep every attribute of their `:::image:::` line, or stay in standard Markdown if they were.

The app and the page talk in JSON messages, listed at the top of `web/editor.js`. The app sends commands (from the ribbon, the dialogs and the panes), documents and view settings (zoom, page width, text size, dark page, space below the cursor); the page reports edits, the formatting at the cursor, its headings, search results and its prose for the spell checker. Keys typed in the page stay in the page (WebView2 keeps them), so it passes the app's shortcuts (files, Find, zoom, Ctrl+K) on.

The Markdown view is a plain text box on the same page. Switching to it sends the page's Markdown; switching back rebuilds the visual page only if the Markdown changed.

**Checking it.** `KB_SELF_TEST=<out.md>` opens the file given on the command line, switches to the Markdown view and back, checks spelling and saves to `out.md`, then quits; with `KB_EDITOR_LOG` set, each step is logged. `KB_SELF_TEST_QUERY=<text>` also searches for the text and makes the first result bold (`KB_SELF_TEST_UNDO=1` undoes that again, which should leave no unsaved changes: the log says); `KB_SELF_TEST_CASE=<sentence, lower, upper, title or toggle>` changes its case instead of making it bold; `KB_SELF_TEST_CLEAR=1` then runs Clear Formatting on it; `KB_SELF_TEST_TABLE=<commands>` instead puts the cursor at that result, in a table, and runs Table Layout's commands by the page's names, an argument after a colon (`columnLeft,align:right,sort:desc,split,toText:comma`); `KB_SELF_TEST_LINK=<commands>` instead puts the cursor in that result, in a link, and runs the Link tab's page commands (`remove`, `edit:<address>`, `editPage:<page>`); `KB_SELF_TEST_REPLACE=<text>` replaces every result of that search; `KB_SELF_TEST_FIX=1` applies every spelling suggestion before saving; `KB_SELF_TEST_LEVEL=<1-6>` gives every heading that level, and 0 makes them paragraphs; `KB_SELF_TEST_MOVE=<heading>[><heading>]` moves the first heading's section before the second, or to the end; `KB_SELF_TEST_GITHUB=1` changes GitHub Markdown to SharePoint's form; `KB_SELF_TEST_EXPORT=<out.docx>` (or `.html`, `.pdf`) also exports. `cargo test -- --ignored` exports the samples with the installed Pandoc (or the one in `KB_PANDOC`), into `KB_EXPORT_FOLDER` if that is set.

**Export.** The page's Markdown is parsed as always and turned into Pandoc's JSON form of a document (`src/markdown/pandoc.rs`), so Pandoc never reads the dialect itself. `src/pandoc.rs` finds Pandoc and runs it by its full path, in its sandbox and with a time limit; pictures are downloaded with WinHTTP (`src/download.rs`) and handed to it. The Word styles are in `assets/word-reference.docx`, made by `tools/word-reference.ps1` from the values in `web/editor.css`: a change to one needs the other. `src/docx.rs` then changes what styles cannot say, such as list indents. For HTML, `src/html.rs` puts what Pandoc makes into a document with the styles in `assets/export.css`, also from `web/editor.css`, and lists the headings as contents, which are links and check boxes styled as chevrons. A PDF is that HTML without the contents, loaded without scripts in a second WebView2 that is never shown and printed by its `Page.printToPDF` (`src/app/pdf.rs`).

**Diagram Lab.** A form for making Mermaid flowcharts without writing Mermaid, tried out on its own before it joins the editor. `cargo run --bin DiagramLab [-- file.mmd]` opens it; it opens and saves `.mmd` files, and its DevTools are always on (right-click › Inspect). The form has the diagram's title and description (`accTitle` and `accDescr`, the alt text in exports), its direction, and a list of steps (text and shape), each with its connections (where to, label, line and ends), beside the drawing and the Mermaid source, which can be edited too. It uses only ordinary controls, so it works with the keyboard and a screen reader. The form itself (`web/diagram/form.js`) is the same one the editor shows in its diagram panel (`diagramPanel` in `web/editor.js`), without the drawing (the diagram on the page is redrawn instead), where it edits a diagram in the document: Diagram Lab is for trying it out and testing it alone.

`web/diagram/flowchart.js` reads the text into the form's lists and makes each change as an edit to the text: only the statements a change touches are written again, so comments, groups (`subgraph`), styles, classes, front matter, line endings and lines the form does not understand stay as written, and `linkStyle` numbers follow removed connections. A debug build serves the page from `web/`; `DIAGRAM_LAB_WEB_DIR` serves it from elsewhere. `cargo test --bin DiagramLab -- --ignored` runs `web/diagram/tests.html` in headless Edge (it can also be opened in a browser). `DIAGRAM_LAB_SELF_TEST=<out.mmd>` saves the page's text there once it is ready and quits, after running the JavaScript in `DIAGRAM_LAB_SELF_TEST_SCRIPT` if that is set (`lab.state` and `lab.change` are there for it).

### Patches to windows-reactor

`windows-reactor` 0.100 is a preview. A patched copy lives in `vendor/windows-reactor` and is wired in through `[patch.crates-io]`. Each change is marked `kb-editor patch`:

1. **`ElementRef::request_native_object`**: returns the native WinUI element. The app uses it for the window, the Styles box and focusing the page.
2. **`ElementRef::request_resource_overrides`**: applies theme resources to any element. Only `Button` has these upstream.
3. **Uncontrolled `RichEditBox`**: without `text` or `on_text_changed`, Reactor no longer watches the document and resets it to empty. (Used by the RichEdit version of the editor, kept on the `archive/richedit-editor` branch.)
4. **`set_window_close_guard`**: lets the app cancel a window close so it can ask "Save changes?".
5. **Menu placement**: menus attached to a button open below it, like a menu bar, instead of above it (the WinUI default).
6. **More theme brushes**: `ThemeBrush` gains `SecondaryText`, `LayerBackground`, `Divider` and `Layer`, so the window chrome can follow light and dark themes on Mica.
7. **`set_font_icon_setup`**: the app is called with each native `FontIcon` Reactor makes, which has no font family of its own, and gives it the Fluent icon font. `MenuItem::with_icon` takes a glyph of that font too, drawn as a `FontIcon`. (The icon font, `assets/FluentSystemIcons-Regular.ttf`, is copied beside the exe by `build.rs`.)
8. **`set_app_colors`**: puts colors in the application's resources. The app sets `SystemAccentColor` and its shades there, for Settings › App Appearance › Accent color.
9. **`FontIcon::foreground`**: draws a font icon in a color of its own, a theme brush or any color, as `TextBlock::foreground` does. The ribbon's two-color icons are two glyphs, one over the other, the top one in a vivid form of the accent color (`Palette::icon_accent`). `tools/icon-accents.py` adds these glyphs to the icon font.

These patches are candidates to upstream to [microsoft/windows-rs](https://github.com/microsoft/windows-rs).
