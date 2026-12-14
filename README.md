# SharePoint Article Manager

> [!IMPORTANT]
> **Disclaimer:** This application is being built with AI-generated code. If you prefer not to use AI-generated software, please do not proceed.

SharePoint Article Manager is a "What You See is What You Get" (WYSIWYG) visual text editor for SharePoint specific Markdown files. The application offers a familiar, desktop based, Word-Like experience for creating and editing Markdown files specifically for the upcoming [SharePoint Knowledge Base](https://support.microsoft.com/en-us/sharepoint/knowledge-base/get-started-with-sharepoint-knowledge-base) document library feature. It is targeted at non-technical users such as content managers, human resources, marketing, business administration, etc. It does not require you to know or learn Markdown to write your KB articles. Just write documents how you are used to!

## Screenshot

![Image of Main Application Window](/assets/ArticleManagerScreenshot.png)

## Install

Download `SharePointKBArticleManager-<version>-win-x64.zip` from the [latest release](https://github.com/dontthroworanges/SharePointKBArticleManager/releases/latest). Unzip it to a folder of your choice, such as `%LOCALAPPDATA%\Programs`, and run `SharePointArticleManager.exe` at the top of the `SharePointKBArticleManager` folder. No installer is needed.

The app checks for updates when it starts. When a new version is ready, click "Restart and update" to install it, or install it later from Settings › About. You can turn off the automatic check on that page.

## Current Features

- Visual and Markdown editors that follow the current published [SharePoint Markdown Syntax](https://support.microsoft.com/en-us/sharepoint/knowledge-base/create-edit-knowledge-base-manually)
- Document Navigation based on Heading tags
- Change the style of one or more headings from the Navigation pane
- Find and Replace (One, All, Ignore One, Ignore All), with exact ("term") and wildcard (term\*) searches
- Export as Microsoft Word (.docx), OpenDocument Text (.odt), PDF or HTML, using [Pandoc](https://pandoc.org) (installed separately)
- Exported PDF documents are WCAG and PDF/UA compliant.
- Import a Microsoft Word document (.docx) as a new page (File tab), also with Pandoc. Its pictures are saved to a folder beside it, ready to upload to SharePoint, and anything a page cannot hold (merged table cells, footnotes, underlining) is converted and listed after the import
- Theme Manager (Settings): text themes for your organization's branding, with the font, color, weight and size of Headings 1–6 and Paragraph, applied to the visual editor and to exports. SharePoint's look is the built-in theme, and themes can be shared as JSON files
- Windows native spell check in the Visual and Markdown editors, with ignored words kept in each document's own `KBArticleManagerDictionary` property
- Document properties (YAML front matter), dictionary and file properties on one page
- Share, Copy Link and Manage Access (the Share button, right of Settings), and View Online and Version History (File tab), for files in a folder OneDrive syncs from OneDrive or SharePoint. These open OneDrive's own dialogs, so the app needs no sign-in. Unsaved changes are saved first
- Can be set as the default app for Markdown files (Settings)
- Built in Rust with Windows native WebUI3. Supports Light/Dark themes and Windows color
- Document canvas uses WebView2 for best speed and compatibility with SharePoint format (I tried to use all native WinUI controls and it was slow and glitchy. Just FYI).

## Planned Features

These planned features have yet to be explored so they may not be feasible to implement.

- [ ] Local Document management and quick linking
- [ ] Direct connection to SharePoint Document library
- [ ] Mermaid diagram rendering within the Visual Editor

## Known limitations of this version

- Mermaid diagrams and equations are edited as source text. There is no rendered preview yet.
- The right-click menu is the page's own, with the paragraph styles added to it as plain names. They are not offered in tables or code.
- Table column alignment (`:---:`) is kept but not shown, and a column added on the page has none.
- In the Markdown view, a replacement across more than 200 lines can't be undone.
- The status bar has no messages besides the word count; problems (a file that could not be saved, for example) show in a bar above the page until closed.
- Pasting keeps only formatting Markdown supports; anything else is dropped as it is pasted.
- Dialogs follow the Windows theme, so they're dark in dark mode while the page stays light (unless View › Switch Background is on).
- Space before and after paragraphs can't be set: Markdown has no way to store it, and SharePoint applies its own spacing when it shows the page.
- There is no direct upload to SharePoint yet. Save the file, then use **New > Import** in the knowledge base.
