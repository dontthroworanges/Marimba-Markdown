//! File › Export As, and Settings › Options › Pandoc, which it needs (see `crate::pandoc`).
//!
//! An export goes: a copy of the page from the page, a look for Pandoc, the file to write, then
//! the conversion (a PDF is also printed: see `pdf`). Pandoc and downloads are waited for in the background.

use super::*;
use crate::pandoc::{self, Missing, Notes, Pandoc};
use std::path::Path;

/// What is known about Pandoc.
#[derive(Clone, Debug, Default)]
pub enum PandocState {
    #[default]
    Unknown,
    Checking,
    Found(Pandoc),
    Missing(Missing),
}

impl From<Result<Pandoc, Missing>> for PandocState {
    fn from(result: Result<Pandoc, Missing>) -> Self {
        match result {
            Ok(pandoc) => Self::Found(pandoc),
            Err(missing) => Self::Missing(missing),
        }
    }
}

impl Editor {
    /// Starts an export, to `target` if it is known already. The page's content is asked for
    /// and the export goes on when it comes (see `reply`).
    pub(super) fn export(&mut self, format: ExportFormat, target: Option<PathBuf>) {
        if self.exporting.is_none() {
            let what = if self.mode == Mode::Source { "markdown" } else { "doc" };
            self.request(Purpose::Export(format, target), what);
        }
    }

    /// Looks for Pandoc, to export the page with.
    pub(super) fn find_pandoc_for_export(
        &mut self,
        format: ExportFormat,
        markdown: String,
        target: Option<PathBuf>,
        context: &ComponentContext<Self>,
    ) {
        if self.exporting.is_some() {
            return;
        }
        let chosen = self.pandoc_path.clone();
        self.exporting = Some(context.spawn_background(move |_| {
            Msg::ExportReady(format, markdown, target, pandoc::find(chosen.as_deref()))
        }));
    }

    /// Pandoc was looked for: asks for the file to write, and exports the page to it.
    pub(super) fn export_with(
        &mut self,
        format: ExportFormat,
        markdown: String,
        target: Option<PathBuf>,
        found: Result<Pandoc, Missing>,
        context: &ComponentContext<Self>,
    ) {
        self.exporting = None;
        self.pandoc = found.clone().into();
        let pandoc = match found {
            Ok(pandoc) => pandoc,
            Err(missing) => {
                crate::log::log!("no Pandoc to export with: {missing:?}");
                // Not over a dialog that was opened in the meantime.
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog {
                        kind: DialogKind::PandocMissing(match missing {
                            Missing::NotInstalled => None,
                            Missing::Unusable(reason) => Some(reason),
                        }),
                        fields: Vec::new(),
                    });
                }
                self.finish_self_test();
                return;
            }
        };
        let Some(target) = target.or_else(|| self.pick_export_file(format)) else {
            return;
        };
        if format == ExportFormat::Pdf {
            return self.export_pdf(pandoc, markdown, target, context);
        }
        let theme = self.themes.active();
        self.exporting = Some(context.spawn_background(move |_| {
            let result = pandoc::export(&pandoc, format, &markdown, &theme, &target);
            Msg::Exported(target, result)
        }));
    }

    fn pick_export_file(&self, format: ExportFormat) -> Option<PathBuf> {
        let (title, kind, extension) = match format {
            ExportFormat::Word => ("Export to Word", "Word Document", "docx"),
            ExportFormat::OpenDocument => ("Export to OpenDocument", "OpenDocument Text", "odt"),
            ExportFormat::Html => ("Export to HTML", "Web Page", "html"),
            ExportFormat::Pdf => ("Export to PDF", "PDF Document", "pdf"),
        };
        let name = match &self.path {
            Some(path) => PathBuf::from(file_name(path)),
            None => PathBuf::from(suggested_name(&self.headings)),
        };
        let mut dialog = file_dialog()
            .set_title(title)
            .set_file_name(name.with_extension(extension).to_string_lossy())
            .add_filter(kind, &[extension]);
        if let Some(folder) = self.path.as_deref().and_then(Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        let mut path = dialog.save_file()?;
        if path.extension().is_none() {
            path.set_extension(extension);
        }
        Some(path)
    }

    pub(super) fn exported(&mut self, target: PathBuf, result: Result<Notes, String>) {
        self.exporting = None;
        self.printing = None;
        crate::log::log!("exported {}: {result:?}", target.display());
        match result {
            Ok(notes) if self.dialog.is_none() => {
                self.dialog = Some(Dialog {
                    kind: DialogKind::Exported(target),
                    fields: notes,
                });
            }
            Ok(_) => {}
            Err(error) => self.report(format!(
                "{} could not be exported: {error}",
                file_name(&target)
            )),
        }
        self.finish_self_test();
    }

    /// Looks for Pandoc, to show in Settings.
    pub(super) fn check_pandoc(&mut self, context: &ComponentContext<Self>) {
        self.pandoc = PandocState::Checking;
        self.pandoc_copied = false;
        self.pandoc_checks += 1;
        let (check, chosen) = (self.pandoc_checks, self.pandoc_path.clone());
        self.pandoc_task = Some(context.spawn_background(move |_| {
            Msg::PandocChecked(check, pandoc::find(chosen.as_deref()))
        }));
    }

    /// Takes the results of a check, if no other was started since.
    pub(super) fn pandoc_checked(&mut self, check: u32, found: Result<Pandoc, Missing>) {
        if check == self.pandoc_checks {
            self.pandoc = found.into();
        }
    }

    /// Settings › Options › Pandoc › Choose location.
    pub(super) fn choose_pandoc(&mut self, context: &ComponentContext<Self>) {
        let picked = file_dialog()
            .set_title("Choose pandoc.exe")
            .add_filter("Pandoc", &["exe"])
            .pick_file();
        let Some(path) = picked else { return };
        if pandoc::is_program(&path) {
            self.pandoc_path = Some(path);
            self.check_pandoc(context);
        } else {
            self.pandoc_checks += 1;
            self.pandoc = PandocState::Missing(Missing::Unusable(format!(
                "{} is not pandoc.exe.",
                file_name(&path)
            )));
        }
    }

    /// Goes back to looking for Pandoc where it is usually installed.
    pub(super) fn forget_pandoc(&mut self, context: &ComponentContext<Self>) {
        self.pandoc_path = None;
        self.check_pandoc(context);
    }

    pub(super) fn copy_pandoc_command(&mut self) {
        self.pandoc_copied = copy_text(pandoc::INSTALL_COMMAND);
    }
}

/// Puts text on the clipboard; whether that worked.
pub(super) fn copy_text(text: &str) -> bool {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn OpenClipboard(window: isize) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, memory: *mut core::ffi::c_void)
        -> *mut core::ffi::c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut core::ffi::c_void;
        fn GlobalLock(memory: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
        fn GlobalUnlock(memory: *mut core::ffi::c_void) -> i32;
        fn GlobalFree(memory: *mut core::ffi::c_void) -> *mut core::ffi::c_void;
    }
    const GMEM_MOVEABLE: u32 = 2;
    const CF_UNICODETEXT: u32 = 13;
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    // The clipboard needs an owner to be emptied.
    let Some(Owner(window)) = Owner::active() else {
        return false;
    };
    // SAFETY: the memory is as large as the text copied to it, and is the clipboard's once
    // SetClipboardData has taken it; until then it is freed on failure.
    unsafe {
        let memory = GlobalAlloc(GMEM_MOVEABLE, size_of_val(wide.as_slice()));
        if memory.is_null() {
            return false;
        }
        let place = GlobalLock(memory);
        if place.is_null() || OpenClipboard(window.get()) == 0 {
            GlobalFree(memory);
            return false;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), place.cast(), wide.len());
        GlobalUnlock(memory);
        EmptyClipboard();
        let copied = !SetClipboardData(CF_UNICODETEXT, memory).is_null();
        CloseClipboard();
        if !copied {
            GlobalFree(memory);
        }
        copied
    }
}
