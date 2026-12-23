#![windows_subsystem = "windows"]

//! Marimba Markdown: a native, Word-style editor for SharePoint Knowledge Base
//! Markdown pages.

mod accessibility;
mod app;
mod bridge;
mod docx;
mod download;
mod fonts;
mod html;
mod language;
mod log;
mod markdown;
mod odt;
mod pandoc;
mod pdf_ua;
mod property_templates;
mod themes;
mod update;
mod webview;
mod winui;

fn main() {
    app::prepare();
    // A file passed on the command line (for example from "Open with") is opened at startup.
    let path = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    if let Err(error) = windows_reactor::App::run_component::<app::Editor>(path) {
        eprintln!("Marimba Markdown failed to start: {error}");
    }
}
