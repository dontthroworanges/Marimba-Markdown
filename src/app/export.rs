//! File › Export As, and Settings › Options › Pandoc, which it needs (see `crate::pandoc`).
//!
//! An export goes: a copy of the page from the page, a look for Pandoc, the file to write, then
//! the conversion (a PDF is also printed: see `pdf`). Pandoc and downloads are waited for in the background.

use super::*;
use crate::pandoc::{self, Diagrams, Drawing, Missing, Notes, Pandoc};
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

    /// The page's content came for an export: the page draws its diagrams for it first, if it
    /// has any (see `diagrams` in web/editor.js), in light colors, and as PNG pictures too for a
    /// Word or OpenDocument document.
    pub(super) fn draw_diagrams(
        &mut self,
        format: ExportFormat,
        markdown: String,
        target: Option<PathBuf>,
        context: &ComponentContext<Self>,
    ) {
        let sources = crate::markdown::diagrams(&markdown);
        if sources.is_empty() {
            return self.find_pandoc_for_export(format, markdown, Diagrams::default(), target, context);
        }
        let id = self.next_request;
        self.next_request += 1;
        self.requests.insert(id, Purpose::Diagrams(format, markdown, target));
        self.page.post(json!({
            "type": "diagrams",
            "id": id,
            "sources": sources,
            "png": png_scale(format),
        }));
    }

    /// The page drew the diagrams that `draw_diagrams` asked for.
    pub(super) fn diagrams_drawn(
        &mut self,
        format: ExportFormat,
        markdown: String,
        target: Option<PathBuf>,
        reply: &Value,
        context: &ComponentContext<Self>,
    ) {
        let sources = crate::markdown::diagrams(&markdown);
        let diagrams = drawings(&sources, &reply["diagrams"], wants_png(format));
        crate::log::log!(
            "{} of {} diagrams drawn for the export",
            diagrams.drawn.len(),
            sources.len()
        );
        self.find_pandoc_for_export(format, markdown, diagrams, target, context);
    }

    /// Looks for Pandoc, to export the page with.
    pub(super) fn find_pandoc_for_export(
        &mut self,
        format: ExportFormat,
        markdown: String,
        diagrams: Diagrams,
        target: Option<PathBuf>,
        context: &ComponentContext<Self>,
    ) {
        if self.exporting.is_some() {
            return;
        }
        let chosen = self.pandoc_path.clone();
        self.exporting = Some(context.spawn_background(move |_| {
            let found = pandoc::find(chosen.as_deref());
            Msg::ExportReady(format, markdown, diagrams, target, found)
        }));
    }

    /// Pandoc was looked for: asks for the file to write, and exports the page to it.
    pub(super) fn export_with(
        &mut self,
        format: ExportFormat,
        markdown: String,
        diagrams: Diagrams,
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
            return self.export_pdf(pandoc, markdown, diagrams, target, context);
        }
        let theme = self.themes.active();
        self.exporting = Some(context.spawn_background(move |_| {
            let result = pandoc::export(&pandoc, format, &markdown, &diagrams, &theme, &target);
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
        let folder = self.lasting_folder();
        if let Some(folder) = folder.as_deref().or(self.path.as_deref().and_then(Path::parent)) {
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

    /// Diagram › Export Diagram: asks the page to draw the selected diagram, in light colors as
    /// on paper (see `diagram` in web/editor.js). The export goes on when it comes (see
    /// `diagram_drawn`).
    pub(super) fn export_diagram(&mut self, format: DiagramFormat) {
        if self.exporting.is_some() || self.printing.is_some() {
            return;
        }
        let id = self.next_request;
        self.next_request += 1;
        self.requests.insert(id, Purpose::Diagram(format));
        let (png, jpeg) = picture_scales(format);
        // An SVG file is drawn for programs other than browsers, such as Word, which ignore its
        // style sheet and HTML labels: see `withStylesWritten` in web/editor.js.
        let portable = format == DiagramFormat::Svg;
        self.page.post(json!({
            "type": "diagram",
            "id": id,
            "png": png,
            "jpeg": jpeg,
            "portable": portable,
        }));
    }

    /// The page drew the diagram that `export_diagram` asked for: asks for the file to write,
    /// and writes it. A PDF is printed: the picture alone, on paper its own size.
    pub(super) fn diagram_drawn(
        &mut self,
        format: DiagramFormat,
        reply: &Value,
        context: &ComponentContext<Self>,
    ) {
        let drawing = match diagram_file(format, &reply["diagram"]) {
            Ok(drawing) => drawing,
            Err(problem) => {
                return self.report(format!("The diagram could not be exported: {problem}."));
            }
        };
        let Some(target) = self.pick_diagram_file(format) else {
            self.focus_page();
            return;
        };
        match drawing {
            DiagramFile::Bytes(bytes) => {
                let result = pandoc::write_file(&target, &bytes).map(|()| Notes::new());
                self.exported(target, result);
            }
            DiagramFile::Print { png, size, alt } => {
                let prepared = pandoc::picture_html(&png, size, &alt)
                    .map(|folder| (std::sync::Arc::new(folder), Notes::new(), alt));
                self.print_prepared(target, prepared, Some(paper_for(size)), context);
            }
        }
    }

    fn pick_diagram_file(&self, format: DiagramFormat) -> Option<PathBuf> {
        let (title, kind, extension) = match format {
            DiagramFormat::Png => ("Export Diagram to PNG", "PNG Picture", "png"),
            DiagramFormat::Pdf => ("Export Diagram to PDF", "PDF Document", "pdf"),
            DiagramFormat::Jpeg => ("Export Diagram to JPEG", "JPEG Picture", "jpg"),
            DiagramFormat::Svg => ("Export Diagram to SVG", "SVG Drawing", "svg"),
        };
        let document = match &self.path {
            Some(path) => file_name(path),
            None => suggested_name(&self.headings),
        };
        let stem = Path::new(&document)
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = format!("{stem} diagram.{extension}");
        let mut dialog = file_dialog()
            .set_title(title)
            .set_file_name(name.trim_start())
            .add_filter(kind, &[extension]);
        let folder = self.lasting_folder();
        if let Some(folder) = folder.as_deref().or(self.path.as_deref().and_then(Path::parent)) {
            dialog = dialog.set_directory(folder);
        }
        let mut path = dialog.save_file()?;
        if path.extension().is_none() {
            path.set_extension(extension);
        }
        Some(path)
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

/// A Word or OpenDocument document has its diagrams as PNG pictures, which every version of Word
/// shows, and so does a PDF: printed from SVG, a diagram's labels would be text inside its
/// Figure, which PDF/UA checkers (PAC) reject. HTML has them as SVG.
fn wants_png(format: ExportFormat) -> bool {
    matches!(
        format,
        ExportFormat::Word | ExportFormat::OpenDocument | ExportFormat::Pdf
    )
}

/// How many times its size the page draws a diagram's PNG: twice for a document, three times
/// for print (about 300 dots an inch), or none.
fn png_scale(format: ExportFormat) -> Value {
    match format {
        ExportFormat::Pdf => json!(3),
        format if wants_png(format) => json!(2),
        _ => json!(false),
    }
}

/// How many times its size the page draws the diagram as a PNG and as a JPEG, to export it alone
/// (false: not drawn so). Twice for a picture, as for a document; three times for a PDF, which is
/// printed (about 300 dots an inch).
fn picture_scales(format: DiagramFormat) -> (Value, Value) {
    match format {
        DiagramFormat::Png => (json!(2), json!(false)),
        DiagramFormat::Jpeg => (json!(false), json!(2)),
        DiagramFormat::Pdf => (json!(3), json!(false)),
        DiagramFormat::Svg => (json!(false), json!(false)),
    }
}

/// What a diagram exported alone is made of.
#[derive(Debug, PartialEq)]
enum DiagramFile {
    /// The file itself: a picture, or the SVG.
    Bytes(Vec<u8>),
    /// A PNG to print, `size` in CSS pixels, with its alternative text.
    Print {
        png: Vec<u8>,
        size: (u32, u32),
        alt: String,
    },
}

/// The page's drawing of a diagram to export alone (`svg`, `width`, `height`, `alt`, and `png` or
/// `jpeg` in base64, or else the `problem` it has), as what is written for `format`.
fn diagram_file(format: DiagramFormat, reply: &Value) -> Result<DiagramFile, String> {
    if let Some(problem) = reply["problem"].as_str() {
        return Err(problem.trim_end_matches('.').to_string());
    }
    let picture = |key: &str| {
        reply[key]
            .as_str()
            .and_then(super::pdf::from_base64)
            .filter(|bytes| !bytes.is_empty())
            .ok_or_else(|| "it could not be made a picture".to_string())
    };
    match format {
        DiagramFormat::Png => picture("png").map(DiagramFile::Bytes),
        DiagramFormat::Jpeg => picture("jpeg").map(DiagramFile::Bytes),
        DiagramFormat::Svg => {
            let svg = reply["svg"].as_str().ok_or("it was not drawn")?;
            Ok(DiagramFile::Bytes(
                format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{svg}\n").into_bytes(),
            ))
        }
        DiagramFormat::Pdf => {
            let size = |key: &str| reply[key].as_f64().filter(|length| *length >= 1.0);
            let (Some(width), Some(height)) = (size("width"), size("height")) else {
                return Err("the drawing has no size".into());
            };
            let alt = reply["alt"].as_str().map(str::trim).filter(|alt| !alt.is_empty());
            Ok(DiagramFile::Print {
                png: picture("png")?,
                size: (width.round() as u32, height.round() as u32),
                alt: alt.unwrap_or("A diagram").to_string(),
            })
        }
    }
}

/// The paper, in inches, for a picture printed alone, `size` in CSS pixels (96 an inch), with
/// its margin (see `crate::html::picture_page`).
fn paper_for((width, height): (u32, u32)) -> (f64, f64) {
    let inches = |length: u32| f64::from(length + 2 * crate::html::PICTURE_MARGIN) / 96.0;
    (inches(width), inches(height))
}

/// The page's drawings of the diagrams with these sources, in their order: for each, `svg`,
/// `width`, `height`, `alt` and (if `png`) `png` in base64, or else the `problem` it has. Those
/// not drawn stay code, and the notes say why.
fn drawings(sources: &[String], replies: &Value, png: bool) -> Diagrams {
    let mut diagrams = Diagrams::default();
    for (index, source) in sources.iter().enumerate() {
        let reply = &replies[index];
        let size = |key: &str| reply[key].as_f64().filter(|length| *length >= 1.0);
        let drawn = match (reply["svg"].as_str(), size("width"), size("height")) {
            (Some(svg), Some(width), Some(height)) => {
                let picture = reply["png"].as_str().and_then(super::pdf::from_base64);
                match picture {
                    None if png => Err("it could not be made a picture".to_string()),
                    picture => Ok(Drawing {
                        svg: svg.to_string(),
                        png: picture.filter(|_| png),
                        size: (width.round() as u32, height.round() as u32),
                        alt: reply["alt"]
                            .as_str()
                            .map(str::trim)
                            .filter(|alt| !alt.is_empty())
                            .unwrap_or("A diagram")
                            .to_string(),
                    }),
                }
            }
            _ => Err(reply["problem"]
                .as_str()
                .unwrap_or("it was not drawn")
                .to_string()),
        };
        match drawn {
            Ok(drawing) => {
                diagrams.drawn.insert(source.clone(), drawing);
            }
            Err(problem) => diagrams.notes.push(format!(
                "Diagram {} is its source instead of a drawing: {problem}",
                index + 1
            )),
        }
    }
    diagrams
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diagram_alone_is_read() {
        let reply = json!({
            "svg": "<svg/>", "width": 300.4, "height": 100, "alt": " Org chart ",
            "png": "iVBORw==", "jpeg": "/9j/",
        });
        assert_eq!(diagram_file(DiagramFormat::Png, &reply), Ok(DiagramFile::Bytes(b"\x89PNG".to_vec())));
        assert_eq!(diagram_file(DiagramFormat::Jpeg, &reply), Ok(DiagramFile::Bytes(vec![0xff, 0xd8, 0xff])));
        assert_eq!(
            diagram_file(DiagramFormat::Svg, &reply),
            Ok(DiagramFile::Bytes(b"<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg/>\n".to_vec()))
        );
        assert_eq!(
            diagram_file(DiagramFormat::Pdf, &reply),
            Ok(DiagramFile::Print { png: b"\x89PNG".to_vec(), size: (300, 100), alt: "Org chart".into() })
        );
        // What the page could not do.
        let problem = json!({ "problem": "No diagram is selected." });
        assert_eq!(diagram_file(DiagramFormat::Png, &problem), Err("No diagram is selected".into()));
        let no_picture = json!({ "svg": "<svg/>", "width": 10, "height": 10 });
        assert!(diagram_file(DiagramFormat::Png, &no_picture).is_err());
        assert!(diagram_file(DiagramFormat::Pdf, &json!({ "png": "iVBORw==" })).is_err());
        // An inch of paper is 96 pixels, with the margin on both sides.
        assert_eq!(paper_for((48, 144)), (1.0, 2.0));
    }

    #[test]
    fn the_pages_drawings_are_read() {
        let sources = ["a\n", "b\n", "c\n", "d\n"].map(String::from);
        let replies = json!([
            { "svg": "<svg/>", "width": 300.4, "height": 100, "alt": " Flowchart diagram ", "png": "iVBORw==" },
            { "problem": "Line 2: Expected a node id" },
            { "svg": "<svg/>", "width": 0, "height": 100 },
            { "svg": "<svg/>", "width": 10, "height": 10, "alt": "" },
        ]);
        let drawn = drawings(&sources, &replies, false);
        assert_eq!(drawn.drawn.len(), 2);
        let first = &drawn.drawn["a\n"];
        assert_eq!((first.size, first.alt.as_str(), first.png.as_ref()), ((300, 100), "Flowchart diagram", None));
        assert_eq!(drawn.drawn["d\n"].alt, "A diagram");
        assert_eq!(
            drawn.notes,
            [
                "Diagram 2 is its source instead of a drawing: Line 2: Expected a node id",
                "Diagram 3 is its source instead of a drawing: it was not drawn",
            ]
        );
        // For Word, each needs its PNG.
        let drawn = drawings(&sources, &replies, true);
        assert_eq!(drawn.drawn["a\n"].png.as_deref(), Some(&b"\x89PNG"[..]));
        assert!(!drawn.drawn.contains_key("d\n"));
        assert_eq!(drawn.notes.len(), 3);
        // A page that said nothing: all stay code.
        assert_eq!(drawings(&sources, &Value::Null, false).notes.len(), 4);
    }
}
