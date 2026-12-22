//! Export As PDF: the page as HTML (see `crate::pandoc`), printed to a file by a second WebView2
//! that is never shown.
//!
//! Each step is asked for here, on the window's thread, and waited for in the background, which
//! also limits its time: the HTML, the WebView2, loading the HTML in it, and printing that.

use super::*;
use crate::pandoc::{self, Folder, Notes, Pandoc};
use crate::webview::*;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;
use windows_core::{EventRevoker, Interface};

/// The HTML is served from its folder under this name, which never collides with a real site.
const HOST: &str = "kb-export.example";
/// How long each step may take.
const STEP_TIME: Duration = Duration::from_secs(60);
/// A parent for windows that are never shown (HWND_MESSAGE).
const MESSAGE_ONLY: u64 = -3i64 as u64;

/// The page's HTML, to be printed, what was left out of it, and its title.
pub type Prepared = (Arc<Folder>, Notes, String);

/// A PDF being made.
pub struct Printing {
    target: PathBuf,
    notes: Notes,
    /// For its metadata: the title of the HTML, which Chromium gives the PDF too.
    title: String,
    /// Where the HTML is; it goes when the PDF is done.
    folder: Arc<Folder>,
    /// The paper, in inches, with no margins: for a diagram alone (see `export_diagram`). None:
    /// Letter, with the margins of an exported document.
    paper: Option<(f64, f64)>,
    view: Option<CoreWebView2Controller>,
    _events: Vec<EventRevoker>,
}

impl Drop for Printing {
    fn drop(&mut self) {
        if let Some(view) = &self.view {
            _ = view.Close();
        }
    }
}

impl Editor {
    /// Makes the page's HTML.
    pub(super) fn export_pdf(
        &mut self,
        pandoc: Pandoc,
        markdown: String,
        diagrams: pandoc::Diagrams,
        target: PathBuf,
        context: &ComponentContext<Self>,
    ) {
        let theme = self.themes.active();
        self.exporting = Some(context.spawn_background(move |_| {
            // As crate::html::document has it.
            let title = crate::markdown::about(&markdown).title.unwrap_or_else(|| {
                target.file_stem().unwrap_or_default().to_string_lossy().into_owned()
            });
            let prepared = pandoc::print_html(&pandoc, &markdown, &diagrams, &theme, &target)
                .map(|(folder, notes)| (Arc::new(folder), notes, title));
            Msg::PdfPrepared(target, prepared)
        }));
    }

    /// The HTML is made: asks for a WebView2 to print it.
    pub(super) fn pdf_prepared(
        &mut self,
        target: PathBuf,
        prepared: Result<Prepared, String>,
        context: &ComponentContext<Self>,
    ) {
        self.print_prepared(target, prepared, None, context);
    }

    /// Prints HTML that is made, on `paper` (see `Printing::paper`).
    pub(super) fn print_prepared(
        &mut self,
        target: PathBuf,
        prepared: Result<Prepared, String>,
        paper: Option<(f64, f64)>,
        context: &ComponentContext<Self>,
    ) {
        let (folder, notes, title) = match prepared {
            Ok(prepared) => prepared,
            Err(error) => return self.exported(target, Err(error)),
        };
        self.printing = Some(Printing {
            target,
            notes,
            title,
            folder,
            paper,
            view: None,
            _events: Vec::new(),
        });
        let (sender, receiver) = channel();
        if let Err(error) = self.open_print_view(sender) {
            return self.pdf_failed(format!("it could not be printed: {error}"));
        }
        self.exporting = Some(context.spawn_background(move |_| Msg::PdfView(wait(&receiver))));
    }

    fn open_print_view(
        &self,
        sender: Sender<Result<CoreWebView2Controller, String>>,
    ) -> windows_core::Result<()> {
        let parent = CoreWebView2ControllerWindowReference::CreateFromWindowHandle(MESSAGE_ONLY)?;
        self.page
            .environment()?
            .CreateCoreWebView2ControllerAsync(&parent)?
            .when(move |view| {
                let view = view.map_err(|error| error.to_string());
                // It came too late to be waited for.
                if let Err(unwanted) = sender.send(view)
                    && let Ok(view) = unwanted.0
                {
                    _ = view.Close();
                }
            })
    }

    /// The WebView2 is there: loads the HTML in it.
    pub(super) fn pdf_view(
        &mut self,
        view: Result<CoreWebView2Controller, String>,
        context: &ComponentContext<Self>,
    ) {
        let Some(printing) = &mut self.printing else {
            return;
        };
        let (sender, receiver) = channel();
        let loading = view.and_then(|view| {
            printing
                .load(view, sender)
                .map_err(|error| error.to_string())
        });
        if let Err(error) = loading {
            return self.pdf_failed(format!("it could not be printed: {error}"));
        }
        self.exporting = Some(context.spawn_background(move |_| Msg::PdfLoaded(wait(&receiver))));
    }

    /// The HTML is loaded: prints it to the file.
    pub(super) fn pdf_loaded(
        &mut self,
        loaded: Result<(), String>,
        context: &ComponentContext<Self>,
    ) {
        let Some(printing) = &self.printing else {
            return;
        };
        let (sender, receiver) = channel();
        let started = loaded.and_then(|()| {
            printing
                .print(sender)
                .map_err(|error| error.to_string())
        });
        if let Err(error) = started {
            return self.pdf_failed(format!("it could not be printed: {error}"));
        }
        let (target, mut notes) = (printing.target.clone(), printing.notes.clone());
        let title = printing.title.clone();
        let folder = printing.folder.clone();
        self.exporting = Some(context.spawn_background(move |_| {
            let result = wait(&receiver)
                .and_then(|reply| read_pdf(&reply))
                .and_then(|pdf| {
                    // The text of each link, to describe it in the PDF.
                    let html = std::fs::read_to_string(folder.path().join(pandoc::PRINT_FILE));
                    let links = crate::pdf_ua::link_texts(&html.unwrap_or_default());
                    // A PDF that falls short is still the page: it is kept, and the user told.
                    notes.extend(crate::pdf_ua::problems(&pdf));
                    let finished = crate::pdf_ua::finish(&pdf, &title, &links);
                    let pdf = finished.unwrap_or_else(|reason| {
                        notes.push(format!(
                            "The PDF is tagged, but not marked as PDF/UA, because {reason}."
                        ));
                        pdf
                    });
                    pandoc::write_file(&target, &pdf)
                })
                .map(|()| notes);
            Msg::Exported(target, result)
        }));
    }

    fn pdf_failed(&mut self, error: String) {
        if let Some(printing) = &self.printing {
            let target = printing.target.clone();
            self.exported(target, Err(error));
        }
    }
}

impl Printing {
    /// Loads the HTML in `view`; `sender` is told when that is done.
    fn load(
        &mut self,
        view: CoreWebView2Controller,
        sender: Sender<Result<(), String>>,
    ) -> windows_core::Result<()> {
        // Kept first, so it is closed if the rest fails.
        self.view = Some(view.clone());
        view.SetIsVisible(false)?;
        let core = view.CoreWebView2()?;
        let settings = core.Settings()?;
        settings.SetIsScriptEnabled(false)?;
        core.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(
            HOST,
            &self.folder.path().to_string_lossy(),
            CoreWebView2HostResourceAccessKind::Deny,
        )?;
        let page = format!("https://{HOST}/{}", pandoc::PRINT_FILE);
        // Nothing but the page is loaded.
        self._events.push(core.NavigationStarting({
            let page = page.clone();
            move |_, args| {
                if let Some(args) = args.as_ref()
                    && args.Uri().is_ok_and(|uri| uri != page)
                {
                    _ = args.SetCancel(true);
                }
            }
        })?);
        self._events.push(core.NewWindowRequested(|_, args| {
            if let Some(args) = args.as_ref() {
                _ = args.SetHandled(true);
            }
        })?);
        self._events.push(core.NavigationCompleted({
            let sender = sender.clone();
            move |_, args| {
                let loaded = args
                    .as_ref()
                    .is_some_and(|args| args.IsSuccess().unwrap_or(false));
                _ = sender.send(if loaded {
                    Ok(())
                } else {
                    Err("the page did not load".to_string())
                });
            }
        })?);
        self._events.push(core.ProcessFailed(move |_, _| {
            _ = sender.send(Err("WebView2 stopped working".to_string()));
        })?);
        core.Navigate(&page)
    }

    /// Prints the loaded page; `sender` is given the reply, which has the PDF in it.
    fn print(&self, sender: Sender<Result<String, String>>) -> windows_core::Result<()> {
        let view = self.view.as_ref().ok_or_else(windows_core::Error::empty)?;
        // The paper and margins of exported Word documents (see tools/word-reference.ps1), in
        // inches. The browser's own header and footer would have the page's address.
        let mut options = json!({
            "paperWidth": 8.5,
            "paperHeight": 11,
            "marginTop": 0.5,
            "marginBottom": 0.5,
            "marginLeft": 960.0 / 1440.0,
            "marginRight": 960.0 / 1440.0,
            "printBackground": true,
            // For screen readers, and bookmarks of the headings. WebView2's own PrintToPdf has
            // no such choices.
            "generateTaggedPDF": true,
            "generateDocumentOutline": true,
        });
        // A diagram alone: the paper is its own size (the page has its margin), and one page.
        if let Some((width, height)) = self.paper {
            for side in ["marginTop", "marginBottom", "marginLeft", "marginRight"] {
                options[side] = json!(0);
            }
            options["paperWidth"] = json!(width);
            options["paperHeight"] = json!(height);
            options["pageRanges"] = json!("1");
        }
        view.CoreWebView2()?
            .CallDevToolsProtocolMethodAsync("Page.printToPDF", &options.to_string())?
            .when(move |reply| {
                _ = sender.send(
                    reply
                        .map(|reply| reply.to_string_lossy())
                        .map_err(|error| error.to_string()),
                );
            })
    }
}

/// Waits for a step's result.
fn wait<T>(receiver: &Receiver<Result<T, String>>) -> Result<T, String> {
    receiver
        .recv_timeout(STEP_TIME)
        .unwrap_or_else(|_| Err("printing took too long".to_string()))
}

/// The PDF in the reply to `Page.printToPDF`.
fn read_pdf(reply: &str) -> Result<Vec<u8>, String> {
    serde_json::from_str::<Value>(reply)
        .ok()
        .and_then(|reply| from_base64(reply["data"].as_str()?))
        .filter(|pdf| pdf.starts_with(b"%PDF-"))
        .ok_or_else(|| "WebView2 did not return a PDF".to_string())
}

pub(super) fn from_base64(text: &str) -> Option<Vec<u8>> {
    let text = text.trim_end_matches('=');
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let (mut bits, mut count) = (0u32, 0);
    for digit in text.bytes() {
        let value = match digit {
            b'A'..=b'Z' => digit - b'A',
            b'a'..=b'z' => digit - b'a' + 26,
            b'0'..=b'9' => digit - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_read() {
        for (text, code) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v")] {
            assert_eq!(from_base64(code).unwrap(), text.as_bytes());
        }
        assert_eq!(from_base64("//79").unwrap(), [0xff, 0xfe, 0xfd]);
        assert_eq!(from_base64("a b"), None);
    }

    #[test]
    fn only_a_pdf_is_taken() {
        assert_eq!(read_pdf(r#"{"data":"JVBERi0x"}"#).unwrap(), b"%PDF-1");
        assert!(read_pdf(r#"{"data":"Zm9v"}"#).is_err());
        assert!(read_pdf("{}").is_err());
        assert!(read_pdf("").is_err());
    }
}
