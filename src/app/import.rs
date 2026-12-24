//! File › Import: a Word document as a new, unsaved page, read by Pandoc (see
//! `crate::pandoc::import`).
//!
//! An import goes: the page's changes saved or let go (see `confirm_discard`), the Word document
//! to read, then a look for Pandoc and the reading, in the background. The page it makes
//! replaces the one there, as Open does.

use super::*;
use crate::pandoc::{self, Import, Missing, Pandoc};
use std::path::Path;

impl Editor {
    /// Asks for the Word document to import, and starts reading it.
    pub(super) fn pick_import_file(&mut self) {
        let picked = file_dialog()
            .set_title("Import a Word document")
            .add_filter("Word Document", &["docx"])
            .pick_file();
        if let Some(source) = picked {
            self.import_request = Some(source);
        }
    }

    /// Reads the Word document asked for, if any, off the UI thread. One at a time.
    pub(super) fn start_import(&mut self, context: &ComponentContext<Self>) {
        if self.importing.is_some() {
            return;
        }
        let Some(source) = self.import_request.take() else {
            return;
        };
        self.status = format!("Importing {}…", file_name(&source));
        let chosen = self.pandoc_path.clone();
        self.importing = Some(context.spawn_background(move |_| {
            let found = pandoc::find(chosen.as_deref());
            let result = found
                .as_ref()
                .ok()
                .map(|pandoc| pandoc::import(pandoc, &source));
            Msg::Imported(source, found, result)
        }));
    }

    /// The Word document was read (or Pandoc was not there to read it): its page replaces the one
    /// there, unsaved, and what to know about it is shown.
    pub(super) fn imported(
        &mut self,
        source: PathBuf,
        found: Result<Pandoc, Missing>,
        result: Option<Result<Import, String>>,
    ) {
        self.importing = None;
        self.pandoc = found.clone().into();
        crate::log::log!("imported {}: {:?}", source.display(), result.as_ref().map(|r| r.as_ref().map(|i| &i.notes)));
        let import = match (found, result) {
            (Err(missing), _) => {
                self.status.clear();
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog {
                        kind: DialogKind::PandocMissing(match missing {
                            Missing::NotInstalled => None,
                            Missing::Unusable(reason) => Some(reason),
                        }),
                        fields: Vec::new(),
                    });
                }
                return;
            }
            (Ok(_), Some(Ok(import))) => import,
            (Ok(_), Some(Err(error))) => {
                return self.report(format!(
                    "{} could not be imported: {error}",
                    file_name(&source)
                ));
            }
            (Ok(_), None) => return,
        };
        let mut document = import.document;
        switch_pictures(&mut document, self.options.picture_format);
        self.load(document);
        // A new page, not yet saved anywhere: Save asks where, beside the Word document at first,
        // where its pictures are.
        self.path = None;
        self.read_file_info();
        self.import_folder = source.parent().map(Path::to_path_buf);
        self.keep_change();
        self.problem = None;
        self.status = format!("Imported {}", file_name(&source));
        if !import.notes.is_empty() && self.dialog.is_none() {
            self.dialog = Some(Dialog {
                kind: DialogKind::Imported(source),
                fields: import.notes,
            });
        }
    }
}
