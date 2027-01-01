---
MarimbaMarkdownDictionary: WinUI; odt
---

# Marimba Markdown

> [!IMPORTANT]
> **Disclaimer:** This application is being built with AI-generated code. If you prefer not to use AI-generated software, please do not proceed.

Marimba Markdown is a "What You See is What You Get" (WYSIWYG) visual text editor for SharePoint specific Markdown files. The application offers a familiar, desktop based, Word-Like experience for creating and editing Markdown files specifically for the upcoming [SharePoint Knowledge Base](https://support.microsoft.com/en-us/sharepoint/knowledge-base/get-started-with-sharepoint-knowledge-base) document library feature. It is targeted at non-technical users such as content managers, human resources, marketing, business administration, etc. It does not require you to know or learn Markdown to write your KB articles. Just write documents how you are used to!

## Screenshot

![Image of Main Application Window](/assets/MarimbaMarkdownScreenshot.png)

## Planned Features

These planned features have yet to be explored so they may not be feasible to implement.

- [ ] Local Document management and quick linking
- [ ] Direct connection to SharePoint Document library

## Highlighted Features

- Easy to use visual markdown editor that Microsoft WordPad/Word users will find familiar and comfortable.
- Assignment of heading styles which creates an easy to follow navigation structure.
- Easy visual mermaid chart creator and exporter.
- Spell check with custom dictionary, find and replace text, WCAG & PDF/UA accessibility checker.
- Supports both SharePoint Knowledge Base and Standard Markdown image syntax.
- Keeps GitHub alerts and footnotes as written, and can change GitHub pictures and equations to the SharePoint Knowledge Base format.
- Move a heading and everything under it from the Navigation pane.
- Import from Microsoft Word (.docx).
- Export markdown files to WCAG 2.2 and PDF/UA compliant .pdf files.
- Also exports to .docx, .odt, and .html with custom business styles (fonts and colors).
- Close integration with Microsoft OneDrive and SharePoint.
- Built in fast, modern, and memory safe Rust language with native Microsoft WinUI 3 interface.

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

## Privacy

See the privacy policy: [PRIVACY.md](PRIVACY.md)

## Known limitations of this version

- Equations are edited as source text. There is no rendered preview yet.
- The right-click menu is the page's own, with the paragraph styles added to it as plain names. They are not offered in tables or code.
- Table column alignment (`:---:`) is kept but not shown, and a column added on the page has none.
- In the Markdown view, a replacement across more than 200 lines can't be undone.
- The status bar has no messages besides the word count. Its buttons are Document Properties, Switch Background, Page Width and the Visual and Markdown views, with the zoom; problems (a file that could not be saved, for example) show in a bar above the page until closed.
- Pasting keeps only formatting Markdown supports; anything else is dropped as it is pasted.
- Dialogs follow the Windows theme, so they're dark in dark mode while the page stays light (unless View › Switch Background is on).
- Space before and after paragraphs can't be set: Markdown has no way to store it, and SharePoint applies its own spacing when it shows the page.
- There is no direct upload to SharePoint yet. Save the file, then use **New > Import** in the knowledge base.
