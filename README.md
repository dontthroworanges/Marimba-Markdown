# Marimba Markdown

> [!IMPORTANT]
> **Disclaimer:** This application is being built with AI-generated code. If you prefer not to use AI-generated software, please do not proceed.

Marimba Markdown is a "What You See is What You Get" (WYSIWYG) visual text editor for SharePoint specific Markdown files. The application offers a familiar, desktop based, Word-Like experience for creating and editing Markdown files specifically for the upcoming [SharePoint Knowledge Base](https://support.microsoft.com/en-us/sharepoint/knowledge-base/get-started-with-sharepoint-knowledge-base) document library feature. It is targeted at non-technical users such as content managers, human resources, marketing, business administration, etc. It does not require you to know or learn Markdown to write your KB articles. Just write documents how you are used to!

## Screenshot

![Image of Main Application Window](/assets/MarimbaMarkdownScreenshot.png)

## Install

Download `MarimbaMarkdown-<version>-win-x64.zip` from the [latest release](https://github.com/dontthroworanges/Marimba-Markdown/releases/latest). Unzip it to a folder of your choice, such as `%LOCALAPPDATA%\Programs`, and run `MarimbaMarkdown.exe` at the top of the `MarimbaMarkdown` folder. No installer is needed.

The app checks for updates when it starts. When a new version is ready, click "Restart and update" to install it, or install it later from Settings › About. You can turn off the automatic check on that page.

## Uninstall

1. Close the app and delete the `MarimbaMarkdown` folder you unzipped.
2. To remove your settings, recent files, themes and property templates too, delete `%APPDATA%\Marimba Markdown` and `%LOCALAPPDATA%\Marimba Markdown`. Export any themes or templates you want to keep first.
3. If you made it the default app for Markdown files, choose another app in Windows Settings › Apps › Default apps. Then run these commands in PowerShell to remove its registration:

   ```powershell
   Remove-Item -Recurse "HKCU:\Software\Classes\MarimbaMarkdown.Markdown", "HKCU:\Software\Marimba Markdown"
   Remove-ItemProperty "HKCU:\Software\RegisteredApplications" -Name "Marimba Markdown"
   Remove-ItemProperty "HKCU:\Software\Classes\.md\OpenWithProgids", "HKCU:\Software\Classes\.markdown\OpenWithProgids" -Name "MarimbaMarkdown.Markdown"
   ```

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

Signing is being set up, so releases are not signed yet.

- Committers and reviewers: [dontthroworanges](https://github.com/dontthroworanges)
- Approvers: [dontthroworanges](https://github.com/dontthroworanges)
- Privacy policy: [PRIVACY.md](PRIVACY.md)

## Current Features

- Visual and Markdown editors that follow the current published [SharePoint Markdown Syntax](https://support.microsoft.com/en-us/sharepoint/knowledge-base/create-edit-knowledge-base-manually)
- Document Navigation based on Heading tags
- Change the style of one or more headings from the Navigation pane
- Clipboard (Home tab), as in WordPad: Paste, Cut and Copy, with Paste as Plain Text under Paste, in the Visual and Markdown editors
- Change Case (Home tab › Font), as in Word: Sentence case, lowercase, UPPERCASE, Capitalize Each Word and tOGGLE cASE, for the selected text in the Visual editor. Formatting and links are kept
- Picture format: pictures and videos can be written in the SharePoint KB format (`:::image …:::`), for Knowledge Base pages, or as standard Markdown (`![alt text](address)`), for SharePoint's Markdown viewer and most other apps. Choose the format for pictures you insert or import in Settings › Options, and change every picture in a document in Document Properties › Picture format, in the Visual and Markdown editors. A picture inside a line of text, a link, a list or a table stays in standard Markdown, as the SharePoint KB format needs a line of its own
- Image tab: select a picture or video in the Visual editor to edit its address and alt text, remove it, or change its format
- Clear Formatting (Home tab › Font) makes the selected text plain in the Visual editor: bold, italic, strikethrough, highlight and inline code are removed, and headings and quotes become paragraphs. It also joins lines split by hard returns, as in text pasted from a PDF, and keeps separate paragraphs apart. Links, lists and tables are kept
- Find and Replace (One, All, Ignore One, Ignore All), with exact ("term") and wildcard (term\*) searches
- Export as Microsoft Word (.docx), OpenDocument Text (.odt), PDF or HTML, using [Pandoc](https://pandoc.org) (installed separately)
- Exported PDF documents are WCAG and PDF/UA compliant.
- Exported HTML and PDF documents say what language they are in, for screen readers: the document's `lang` (or `language`) property, such as `fr-CA`, or else your Windows language
- Import a Microsoft Word document (.docx) as a new page (File tab), also with Pandoc. Its pictures are saved to a folder beside it, ready to upload to SharePoint, and anything a page cannot hold (merged table cells, footnotes, underlining) is converted and listed after the import
- Theme Manager (Settings): text themes for your organization's branding, with the font, color, weight and size of Headings 1–6 and Paragraph, applied to the visual editor and to exports. SharePoint's look is the built-in theme, and themes can be shared as JSON files. Switch themes, or open Theme Manager, from the Theme button (Home tab)
- Windows native spell check in the Visual and Markdown editors, with ignored words kept in each document's own `MarimbaMarkdownDictionary` property
- Document properties (YAML front matter), dictionary and file properties on one page
- Appearance (Settings): use a light or dark theme or follow Windows, and use your Windows accent color or one of the 48 Windows colors for this app's buttons, switches, links and highlights. Documents and exports do not change
- Property Templates (Settings): keep the document properties many documents share as named templates, then apply one from Document Properties › Properties Template. Applying a template adds its properties and updates those the document already has; a property left empty in the template is only added, never cleared, and the document's other properties are kept. The name of the template applied is kept in the document's own `MarimbaMarkdownPropTemplate` property (like the dictionary, it is not shown with the other properties or exported), and Document Properties shows which template was applied. Start a template from scratch or from the open document's properties, edit its name and YAML and select Save to keep the changes (you are asked about unsaved changes before switching templates or closing), and share templates as JSON files
- Share, Copy Link and Manage Access (the Share button, right of Settings), and View Online and Version History (File tab › Online Options), for files in a folder OneDrive syncs from OneDrive or SharePoint. These open OneDrive's own dialogs, so the app needs no sign-in. Unsaved changes are saved first
- Files opened with SharePoint's Open in app. If the library is synced, OneDrive opens the file in your synced folder. If not, it opens a temporary copy that it deletes later, so Open Recent does not list the file: use Open in app again. Rename is greyed out for a temporary copy, and Save As and Export As start in a lasting folder; a file saved elsewhere does not update the one in SharePoint
- Open Parent Folder (File tab › Open): opens File Explorer at the open file, wherever it is stored
- Mermaid diagrams drawn in the Visual Editor, in the page's light or dark colors, without their source. Select a diagram to see the Diagram tab (Edit Diagram, Delete Diagram, and Export Diagram, which saves the diagram alone as a PNG, JPEG, SVG or a one-page PDF sized to it; the SVG has its colors written plainly, so Word and other programs show it as the page does); Edit Diagram, Enter or a double-click opens a panel beside the document (the page narrows to make room) with a form for flowcharts: a title and description for screen readers, the direction, and each step's text and shape with the steps it connects to ("Connect to…", "Add next step"). Each change is made in the document as you go, and the diagram on the page is redrawn as you type. The page can still be used while the panel is open; selecting another diagram brings it into the panel, and Done or Esc closes it. Other kinds of diagram are changed in the panel's Mermaid source, or in the Markdown view. Insert › Diagram starts a flowchart and opens the panel. A mistake in the source is shown by line, and the last good drawing stays until it is fixed. Exports (Word, OpenDocument, HTML and PDF) have them as pictures too, with their accTitle and accDescr as alt text; in a PDF each is a picture tagged as a figure placed as a block, with the bounding box PDF/UA checkers ask for
- Can be set as the default app for Markdown files (Settings)
- Built in Rust with Windows native WebUI3. Supports Light/Dark themes and Windows color
- Document canvas uses WebView2 for best speed and compatibility with SharePoint format (I tried to use all native WinUI controls and it was slow and glitchy. Just FYI).

## Planned Features

These planned features have yet to be explored so they may not be feasible to implement.

- [ ] Local Document management and quick linking
- [ ] Direct connection to SharePoint Document library

## Known limitations of this version

- Equations are edited as source text. There is no rendered preview yet.
- Mermaid diagrams are drawn with Mermaid 13, which may differ from the version SharePoint uses.
- The right-click menu is the page's own, with the paragraph styles added to it as plain names. They are not offered in tables or code.
- Table column alignment (`:---:`) is kept but not shown, and a column added on the page has none.
- In the Markdown view, a replacement across more than 200 lines can't be undone.
- The status bar has no messages besides the word count. Its buttons are Document Properties, Switch Background, Page Width and the Visual and Markdown views, with the zoom; problems (a file that could not be saved, for example) show in a bar above the page until closed.
- Pasting keeps only formatting Markdown supports; anything else is dropped as it is pasted.
- Dialogs follow the Windows theme, so they're dark in dark mode while the page stays light (unless View › Switch Background is on).
- Space before and after paragraphs can't be set: Markdown has no way to store it, and SharePoint applies its own spacing when it shows the page.
- There is no direct upload to SharePoint yet. Save the file, then use **New > Import** in the knowledge base.
