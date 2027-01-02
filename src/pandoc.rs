//! Pandoc, which the user installs: finding it, checking its version, and having it turn a page
//! into a Word or OpenDocument document or HTML, and a Word document into a page.
//!
//! Pandoc is run by its full path, without a shell or a console window, with a time limit, and in
//! its sandbox, where it reads only the files it is told of. The page goes to it as JSON (see
//! `markdown::to_pandoc`) and what it makes of it comes back, both through pipes.

use crate::markdown::{
    DiagramFile, ExportFormat, PictureFile, Place, about, pictures, places, to_pandoc,
};
use crate::themes::Theme;
use serde_json::Value;
use std::collections::HashMap;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Where to get Pandoc, and how to install it for just this user (it needs no administrator).
pub const DOWNLOAD_URL: &str = "https://pandoc.org/installing.html";
pub const INSTALL_COMMAND: &str = "winget install --source winget --exact --id JohnMacFarlane.Pandoc";

/// The oldest version export was tested with.
const OLDEST: [u64; 3] = [3, 1, 11];
/// The newest version export was tested with. Newer ones are used too, if they pass `check`.
const NEWEST_TESTED: &str = "3.15";
const PROGRAM: &str = "pandoc.exe";
/// The styles of exported documents; see tools/word-reference.ps1.
const REFERENCE: &[u8] = include_bytes!("../assets/word-reference.docx");
const CHECK_TIME: Duration = Duration::from_secs(20);
const EXPORT_TIME: Duration = Duration::from_secs(120);

/// A Pandoc that can be used.
#[derive(Clone, Debug, PartialEq)]
pub struct Pandoc {
    pub path: PathBuf,
    pub version: String,
}

/// Why there is no Pandoc to use.
#[derive(Clone, Debug, PartialEq)]
pub enum Missing {
    NotInstalled,
    /// There is one, but not one that can be used, for this reason.
    Unusable(String),
}

/// Finds Pandoc: the one chosen in Settings, or else the first one installed. This starts it.
pub fn find(chosen: Option<&Path>) -> Result<Pandoc, Missing> {
    let path = match chosen {
        Some(path) if path.is_file() => path.to_path_buf(),
        Some(path) => {
            return Err(Missing::Unusable(format!(
                "It is no longer at {}.",
                path.display()
            )));
        }
        None => candidates(|name| std::env::var_os(name))
            .into_iter()
            .find(|path| path.is_file())
            .ok_or(Missing::NotInstalled)?,
    };
    check(path).map_err(Missing::Unusable)
}

/// Whether a file picked as Pandoc has its name; anything else is not run.
pub fn is_program(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case(PROGRAM))
}

/// Where Pandoc may be, best first. Its installer's folders come before PATH, which an app that
/// is already running has from before the installation.
fn candidates(variable: impl Fn(&str) -> Option<OsString>) -> Vec<PathBuf> {
    let installed = ["LOCALAPPDATA", "ProgramFiles"]
        .into_iter()
        .filter_map(&variable)
        .map(|folder| PathBuf::from(folder).join("Pandoc"));
    let path = variable("PATH").unwrap_or_default();
    installed
        .chain(std::env::split_paths(&path))
        // Not in whatever folder happens to be the current one.
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(PROGRAM))
        .collect()
}

/// Asks the Pandoc at `path` for its version, and whether it reads documents as they are written
/// here.
fn check(path: PathBuf) -> Result<Pandoc, String> {
    let folder = std::env::temp_dir();
    let output = run(&path, &["--version"], &folder, &[], CHECK_TIME)?;
    let text = String::from_utf8_lossy(&output.bytes);
    let version = text
        .lines()
        .next()
        .and_then(read_version)
        .ok_or("It did not say what version it is.")?;
    if !is_at_least(&version, &OLDEST) {
        let oldest = OLDEST.map(|number| number.to_string()).join(".");
        return Err(format!(
            "Version {version} is too old: {oldest} or later is needed."
        ));
    }
    // Tried, not told by its version or its form's: those change when nothing the app uses does.
    let page = trial_page();
    let arguments = ["--from=json", "--to=json", "--sandbox"];
    let output = run(&path, &arguments, &folder, page.to_string().as_bytes(), CHECK_TIME);
    if let Err(problem) = output.and_then(|output| same_page(&page, &output.bytes)) {
        crate::log::log!("Pandoc {version} failed the trial: {problem}");
        return Err(format!(
            "Version {version} does not work with this version of the app. Look for an update to \
             the app, or install Pandoc {NEWEST_TESTED}, which works, from \
             github.com/jgm/pandoc/releases/tag/{NEWEST_TESTED}."
        ));
    }
    Ok(Pandoc { path, version })
}

/// A page with every kind of thing an export has in it.
fn trial_page() -> Value {
    const PAGE: &str = "---\nowner: IT\n---\n\n# A\n\n**b** *c* ~~d~~ ==e== `f` $g$ [h](https://h/)<br>i\n\n\
        ![j](https://j/)\n\n> k\n\n- l\n- [x] m\n\n3. n\n\n   o\n\n```\np\n```\n\n$$\nq\n$$\n\n\
        | r | s | t | u |\n| --- | :-- | :-: | --: |\n| v |  |  |  |\n\n---\n";
    let file = PictureFile { name: "j.png".into(), size: Some((2, 1)) };
    let files = HashMap::from([("https://j/".to_string(), file)]);
    let mut page = to_pandoc(PAGE, ExportFormat::Word, &files, &HashMap::new());
    // Dividers are not the same in the other formats.
    let mut other = to_pandoc(PAGE, ExportFormat::Html, &files, &HashMap::new());
    if let (Some(blocks), Some(others)) =
        (page["blocks"].as_array_mut(), other["blocks"].as_array_mut())
    {
        blocks.append(others);
    }
    page
}

/// Whether Pandoc gave back the page it was given.
fn same_page(page: &Value, returned: &[u8]) -> Result<(), String> {
    let returned: Value = serde_json::from_slice(returned).map_err(|error| error.to_string())?;
    if ["meta", "blocks"].iter().all(|part| returned[part] == page[part]) {
        Ok(())
    } else {
        Err("it did not return the page as it was".into())
    }
}

/// The version in the first line of `pandoc --version`, as in "pandoc.exe 3.14".
fn read_version(line: &str) -> Option<String> {
    let (name, version) = line.trim().split_once(' ')?;
    let version = version.trim();
    let numbers = version.split('.').all(|part| part.parse::<u64>().is_ok());
    (name.to_ascii_lowercase().starts_with("pandoc") && numbers).then(|| version.to_string())
}

fn is_at_least(version: &str, oldest: &[u64]) -> bool {
    let numbers: Vec<u64> = version.split('.').filter_map(|n| n.parse().ok()).collect();
    numbers.as_slice() >= oldest
}

/// What an export left out, for the user.
pub type Notes = Vec<String>;

/// A Mermaid diagram as the page drew it for an export, in light colors (see `diagrams` in
/// web/editor.js).
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    /// An SVG document as wide and high as `size`.
    pub svg: String,
    /// The same as a PNG, at twice the size for a Word or OpenDocument document, or three times
    /// for a PDF.
    pub png: Option<Vec<u8>>,
    /// Its width and height in pixels.
    pub size: (u32, u32),
    /// What it shows, for those who cannot see it.
    pub alt: String,
}

/// The page's diagrams that were drawn, by their sources, and why the others were not.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Diagrams {
    pub drawn: HashMap<String, Drawing>,
    pub notes: Notes,
}

/// The file that `print_html` writes.
pub const PRINT_FILE: &str = "page.html";

/// Writes the page as HTML to be printed to `target`, in a folder of its own.
pub fn print_html(
    pandoc: &Pandoc,
    markdown: &str,
    diagrams: &Diagrams,
    theme: &Theme,
    target: &Path,
) -> Result<(Folder, Notes), String> {
    let (body, notes) =
        convert_html(pandoc, ExportFormat::Pdf, markdown, diagrams, crate::download::get)?;
    // No contents: a PDF has bookmarks.
    let document = with_heading_rules(&html_document(&body, markdown, &[], theme, target));
    let folder = Folder::new().map_err(|error| format!("No room to work in: {error}"))?;
    std::fs::write(folder.0.join(PRINT_FILE), document)
        .map_err(|error| format!("A temporary file could not be written: {error}"))?;
    Ok((folder, notes))
}

/// Writes a page that is only this picture (PNG), `size` in CSS pixels, to be printed to a PDF of
/// its own (Diagram › Export Diagram), in a folder of its own. See `crate::html::picture_page`.
pub fn picture_html(png: &[u8], size: (u32, u32), alt: &str) -> Result<Folder, String> {
    let address = crate::html::picture_address(png)
        .ok_or_else(|| "the drawing is not a picture".to_string())?;
    let folder = Folder::new().map_err(|error| format!("No room to work in: {error}"))?;
    std::fs::write(folder.0.join(PRINT_FILE), crate::html::picture_page(&address, size, alt))
        .map_err(|error| format!("A temporary file could not be written: {error}"))?;
    Ok(folder)
}

/// The rule under each H1 and H2 as a rule (`<hr>`) after it, for a PDF: a heading's own border
/// would be tagged as part of the heading (see assets/export.css). An empty `<div>` would not do:
/// Chromium leaves it out of the tags, and untagged content fails PDF/UA. Text never has `</h1>`
/// in it, as `<` is escaped there.
fn with_heading_rules(document: &str) -> String {
    const RULE: &str = "<hr class=\"heading-rule\">";
    document
        .replace("</h1>", &format!("</h1>{RULE}"))
        .replace("</h2>", &format!("</h2>{RULE}"))
}

fn html_document(
    body: &str,
    markdown: &str,
    contents: &[Place],
    theme: &Theme,
    target: &Path,
) -> String {
    let name = target.file_stem().unwrap_or_default().to_string_lossy();
    let mut about = about(markdown);
    // Unless the page says, it is taken to be in the user's language, as its spelling is.
    about.language = about.language.or_else(crate::language::user_tag);
    crate::html::document(body, &about, contents, &name, theme)
}

/// Writes the page in a format, in a text theme. Its pictures are
/// downloaded, and its diagrams are as `diagrams` has them drawn. (A PDF is printed: see
/// `print_html`.)
pub fn export(
    pandoc: &Pandoc,
    format: ExportFormat,
    markdown: &str,
    diagrams: &Diagrams,
    theme: &Theme,
    target: &Path,
) -> Result<Notes, String> {
    let download = crate::download::get;
    let (document, notes) = match format {
        ExportFormat::Word => {
            let (document, notes) = convert(pandoc, format, markdown, diagrams, download)?;
            let document = crate::docx::finish(&document, theme, &crate::fonts::is_installed)
                .map_err(|error| format!("Pandoc's document could not be read: {error}"))?;
            (document, notes)
        }
        ExportFormat::OpenDocument => {
            let (document, notes) = convert(pandoc, format, markdown, diagrams, download)?;
            let document = crate::odt::finish(&document, theme)
                .map_err(|error| format!("Pandoc's document could not be read: {error}"))?;
            (document, notes)
        }
        ExportFormat::Html => {
            let (body, notes) = convert_html(pandoc, format, markdown, diagrams, download)?;
            let contents = places(markdown);
            let document = html_document(&body, markdown, &contents, theme, target);
            (crate::html::with_dark_mode(&document).into_bytes(), notes)
        }
        ExportFormat::Pdf => return Err("A PDF is printed, not converted.".into()),
    };
    write_file(target, &document)?;
    Ok(notes)
}

/// A Word document read as a page, and what to know about how it was read.
#[derive(Clone, Debug)]
pub struct Import {
    pub document: crate::markdown::Document,
    pub notes: Notes,
}

/// Reads the Word document at `source` as a page. Its pictures are saved in a folder of their
/// own beside it (see `pictures_folder`), and the page's pictures point there.
pub fn import(pandoc: &Pandoc, source: &Path) -> Result<Import, String> {
    let folder = Folder::new().map_err(|error| format!("No room to work in: {error}"))?;
    // Pandoc reads only files named to it, in the folder it works in.
    std::fs::copy(source, folder.0.join(IMPORT_FILE)).map_err(|error| {
        const SHARING_VIOLATION: i32 = 32;
        if error.raw_os_error() == Some(SHARING_VIOLATION) {
            "The file is open in another program. Close it there and import again.".to_string()
        } else {
            format!("The file could not be read: {error}")
        }
    })?;
    let arguments = [
        "--from=docx",
        "--to=json",
        "--sandbox",
        &format!("--extract-media={EXTRACTED}"),
        IMPORT_FILE,
    ];
    let output = run(&pandoc.path, &arguments, &folder.0, &[], EXPORT_TIME)?;
    let json: Value = serde_json::from_slice(&output.bytes)
        .map_err(|_| "Pandoc did not return a document.".to_string())?;

    let mut saved = Pictures::new(source);
    let imported = crate::markdown::from_pandoc(&json, &mut |target| saved.save(&folder.0, target));
    // Written and read as a page is, so that what is shown is what will be saved.
    let markdown = crate::markdown::serialize(&imported.document);
    let document = crate::markdown::parse(&markdown);

    let mut notes = saved.notes();
    let unnamed = document
        .blocks
        .iter()
        .filter(|block| {
            matches!(block, crate::markdown::Block::Media(media) if media.alt_text().is_empty())
        })
        .count();
    if unnamed > 0 {
        notes.push(match unnamed {
            1 => "A picture has no alt text: add it before you publish.".to_string(),
            _ => format!("{unnamed} pictures have no alt text: add it before you publish."),
        });
    }
    notes.extend(imported.notes);
    notes.extend(warnings(&output.errors));
    Ok(Import { document, notes })
}

/// The name a document to import has where Pandoc reads it, and the folder its pictures go to.
const IMPORT_FILE: &str = "document.docx";
const EXTRACTED: &str = "pictures";

/// The pictures of a document being imported, saved beside it.
struct Pictures {
    source: PathBuf,
    /// The folder they are saved in, once there is one, and its name.
    folder: Option<(PathBuf, String)>,
    saved: usize,
    problems: Notes,
}

impl Pictures {
    fn new(source: &Path) -> Self {
        Self {
            source: source.to_path_buf(),
            folder: None,
            saved: 0,
            problems: Notes::new(),
        }
    }

    /// Saves the picture Pandoc saved at `target`, and gives its address on the page: its place
    /// beside the document.
    fn save(&mut self, work: &Path, target: &str) -> String {
        let name = Path::new(target)
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let inside = target
            .strip_prefix(&format!("{EXTRACTED}/"))
            .is_some_and(|rest| {
                !rest
                    .split(['/', '\\'])
                    .any(|part| part == ".." || part.is_empty())
            });
        if !inside || name.is_empty() {
            self.problems.push(format!("A picture could not be found in the document ({target})."));
            return String::new();
        }
        let (folder, folder_name) = match &self.folder {
            Some(folder) => folder.clone(),
            None => match pictures_folder(&self.source) {
                Ok(folder) => {
                    self.folder = Some(folder.clone());
                    folder
                }
                Err(error) => {
                    self.problems
                        .push(format!("The pictures could not be saved: {error}"));
                    return String::new();
                }
            },
        };
        if let Err(error) = std::fs::copy(work.join(target), folder.join(&name)) {
            self.problems.push(format!("{name} could not be saved: {error}"));
            return String::new();
        }
        self.saved += 1;
        let extension = Path::new(&name)
            .extension()
            .map(|end| end.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(extension.as_str(), "emf" | "wmf" | "tif" | "tiff") {
            self.problems.push(format!(
                "{name} is a kind of picture web pages cannot show ({}): save it as a PNG \
                 before you upload it.",
                extension.to_ascii_uppercase()
            ));
        }
        format!("{folder_name}/{name}")
    }

    fn notes(self) -> Notes {
        let mut notes = Notes::new();
        if let Some((folder, _)) = &self.folder
            && self.saved > 0
        {
            let what = match self.saved {
                1 => "Its picture was".to_string(),
                count => format!("Its {count} pictures were"),
            };
            notes.push(format!(
                "{what} saved to {}. SharePoint shows only pictures it can reach: upload them, \
                 then edit each picture on the page to give it its uploaded address.",
                folder.display()
            ));
        }
        notes.extend(self.problems);
        notes
    }
}

/// A new folder beside `source` for its pictures, named after it ("Policy pictures", or with a
/// number if there is one by that name already), and its name.
fn pictures_folder(source: &Path) -> Result<(PathBuf, String), String> {
    let parent = source.parent().ok_or("the document is in no folder")?;
    let stem = source.file_stem().unwrap_or_default().to_string_lossy();
    for number in 1..1000 {
        let name = match number {
            1 => format!("{stem} pictures"),
            _ => format!("{stem} pictures ({number})"),
        };
        let folder = parent.join(&name);
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok((folder, name)),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    Err("there are too many folders of that name".into())
}

/// Writes an exported file.
pub fn write_file(target: &Path, document: &[u8]) -> Result<(), String> {
    std::fs::write(target, document).map_err(|error| {
        const SHARING_VIOLATION: i32 = 32;
        if error.raw_os_error() == Some(SHARING_VIOLATION) {
            "The file is open in another program. Close it there and export again.".to_string()
        } else {
            format!("The file could not be written: {error}")
        }
    })
}

/// The page as a Word or OpenDocument document, with its pictures got by `download`, and its
/// diagrams as PNG pictures.
fn convert(
    pandoc: &Pandoc,
    format: ExportFormat,
    markdown: &str,
    diagrams: &Diagrams,
    download: impl Fn(&str) -> Result<Vec<u8>, String>,
) -> Result<(Vec<u8>, Notes), String> {
    let folder = Folder::new().map_err(|error| format!("No room to work in: {error}"))?;
    let write = |name: &str, bytes: &[u8]| {
        std::fs::write(folder.0.join(name), bytes)
            .map_err(|error| format!("A temporary file could not be written: {error}"))
    };
    let word = format == ExportFormat::Word;
    if word {
        write("reference.docx", REFERENCE)?;
    }

    let mut notes = Notes::new();
    let mut files = HashMap::new();
    for address in pictures(markdown) {
        let picture = download(&address).and_then(|bytes| match picture_kind(&bytes) {
            Some(kind) => Ok((bytes, kind)),
            None => Err("it is not a picture a document can show".to_string()),
        });
        match picture {
            Ok((bytes, kind)) => {
                let name = format!("picture{}.{kind}", files.len() + 1);
                write(&name, &bytes)?;
                let size = picture_size(&bytes).map(shown_size);
                files.insert(address, PictureFile { name, size });
            }
            Err(reason) => notes.push(format!("{address} is a link instead: {reason}.")),
        }
    }
    notes.extend(diagrams.notes.iter().cloned());
    let mut drawn = HashMap::new();
    for (source, drawing) in &diagrams.drawn {
        let Some(png) = &drawing.png else { continue };
        let name = format!("diagram{}.png", drawn.len() + 1);
        write(&name, png)?;
        let file = DiagramFile {
            name,
            size: Some(fit(drawing.size, DIAGRAM_HEIGHT)),
            alt: drawing.alt.clone(),
        };
        drawn.insert(source.clone(), file);
    }

    let mut arguments: Vec<String> = ["--from=json", "--sandbox", "--output=-"]
        .map(String::from)
        .to_vec();
    if word {
        arguments.extend(["--to=docx", "--reference-doc=reference.docx"].map(String::from));
    } else {
        // Pandoc's own styles, which `odt::finish` gives the theme's text.
        arguments.push("--to=odt".into());
    }
    // The sandbox holds only the files named in options. Fonts for an e-book, which a Word or
    // OpenDocument document takes no notice of, are the option for any number of them.
    let names = files.values().map(|file| &file.name);
    let names = names.chain(drawn.values().map(|file| &file.name));
    arguments.extend(names.map(|name| format!("--epub-embed-font={name}")));
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    let json = to_pandoc(markdown, format, &files, &drawn).to_string();
    let output = run(
        &pandoc.path,
        &arguments,
        &folder.0,
        json.as_bytes(),
        EXPORT_TIME,
    )?;
    notes.extend(warnings(&output.errors));
    // Both are ZIP files.
    if !output.bytes.starts_with(b"PK") {
        return Err("Pandoc did not return a document.".into());
    }
    Ok((output.bytes, notes))
}

/// What is in the page as HTML, with its pictures, got by `download`, in it. Those that cannot be
/// are loaded from their addresses when the page is read, or are links in a PDF. Its diagrams are
/// in it as SVG, at their own size or as wide as the page (as PNG in a PDF: see `convert_html`).
fn convert_html(
    pandoc: &Pandoc,
    format: ExportFormat,
    markdown: &str,
    diagrams: &Diagrams,
    download: impl Fn(&str) -> Result<Vec<u8>, String>,
) -> Result<(String, Notes), String> {
    let mut notes = Notes::new();
    let mut files = HashMap::new();
    for address in pictures(markdown) {
        let picture = download(&address).and_then(|bytes| {
            crate::html::picture_address(&bytes)
                .ok_or_else(|| "it is not a picture that can be kept in the page".to_string())
        });
        let name = match picture {
            Ok(name) => name,
            Err(reason) if format == ExportFormat::Pdf => {
                notes.push(format!("{address} is a link instead: {reason}."));
                continue;
            }
            Err(reason) => {
                notes.push(format!(
                    "{address} is not in the file, but shown from the web: {reason}."
                ));
                address.clone()
            }
        };
        files.insert(address, PictureFile { name, size: None });
    }
    notes.extend(diagrams.notes.iter().cloned());
    let drawn: HashMap<String, DiagramFile> = diagrams
        .drawn
        .iter()
        .map(|(source, drawing)| {
            // A PDF has the PNG, shown at the size the SVG would be: from SVG, the diagram's
            // labels would be printed as text inside its Figure, which PDF/UA checkers reject.
            let png = drawing
                .png
                .as_deref()
                .filter(|_| format == ExportFormat::Pdf)
                .and_then(crate::html::picture_address);
            let file = match png {
                Some(name) => DiagramFile {
                    name,
                    size: Some(fit(drawing.size, DIAGRAM_HEIGHT)),
                    alt: drawing.alt.clone(),
                },
                None => DiagramFile {
                    name: crate::html::svg_address(&drawing.svg),
                    size: None,
                    alt: drawing.alt.clone(),
                },
            };
            (source.clone(), file)
        })
        .collect();
    // The first version known to have the newer name; it warns about the older one.
    let math = if is_at_least(&pandoc.version, &[3, 14]) {
        "--math-method=mathml"
    } else {
        "--mathml"
    };
    let arguments = [
        "--from=json",
        "--to=html5+task_lists",
        "--sandbox",
        math,
        "--wrap=none",
        "--email-obfuscation=none",
        "--output=-",
    ];
    let json = to_pandoc(markdown, format, &files, &drawn).to_string();
    let output = run(
        &pandoc.path,
        &arguments,
        &std::env::temp_dir(),
        json.as_bytes(),
        EXPORT_TIME,
    )?;
    notes.extend(warnings(&output.errors));
    let body = String::from_utf8(output.bytes)
        .map_err(|_| "Pandoc did not return HTML.".to_string())?;
    Ok((body.replace("\r\n", "\n"), notes))
}

/// What Pandoc warns of.
fn warnings(errors: &str) -> impl Iterator<Item = String> {
    errors
        .lines()
        .filter_map(|line| line.strip_prefix("[WARNING] "))
        .map(str::to_string)
}

/// The kind of picture, of those Word and Pandoc both know, by how its file starts.
fn picture_kind(bytes: &[u8]) -> Option<&'static str> {
    const KINDS: [(&[u8], &str); 6] = [
        (b"\x89PNG\r\n\x1a\n", "png"),
        (b"\xff\xd8\xff", "jpg"),
        (b"GIF87a", "gif"),
        (b"GIF89a", "gif"),
        (b"II*\0", "tiff"),
        (b"MM\0*", "tiff"),
    ];
    KINDS
        .iter()
        .find(|(start, _)| bytes.starts_with(start))
        .map(|&(_, kind)| kind)
}

/// A picture's width and height in pixels: of a PNG, GIF or JPEG.
fn picture_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let number = |at: usize, length: usize, big_end: bool| {
        let part = bytes.get(at..at + length)?;
        let add = |sum: u32, byte: &u8| sum << 8 | u32::from(*byte);
        Some(if big_end {
            part.iter().fold(0, add)
        } else {
            part.iter().rev().fold(0, add)
        })
    };
    let size = match picture_kind(bytes)? {
        "png" => (number(16, 4, true)?, number(20, 4, true)?),
        "gif" => (number(6, 2, false)?, number(8, 2, false)?),
        "jpg" => {
            // Segments, each with a marker and a length, up to the one for the frame.
            let mut at = 2;
            loop {
                if number(at, 1, true)? != 0xff {
                    return None;
                }
                match number(at + 1, 1, true)? {
                    // Padding.
                    0xff => at += 1,
                    0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => {
                        break (number(at + 7, 2, true)?, number(at + 5, 2, true)?);
                    }
                    _ => at += 2 + number(at + 2, 2, true)? as usize,
                }
            }
        }
        _ => return None,
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// The size to show a picture at: as in the editor, its own, if it fits the width of the page
/// and is no higher than 320px.
fn shown_size(size: (u32, u32)) -> (u32, u32) {
    fit(size, 320)
}

/// The highest a diagram is shown: letter paper less the margins.
const DIAGRAM_HEIGHT: u32 = 880;

/// A size made smaller, if need be, to fit the width of the page and `max_height`.
fn fit((width, height): (u32, u32), max_height: u32) -> (u32, u32) {
    /// Letter paper less the margins.
    const MAX_WIDTH: f64 = 688.0;
    let (width, height) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let scale = (MAX_WIDTH / width).min(f64::from(max_height) / height).min(1.0);
    let scaled = |length: f64| (length * scale).round().max(1.0) as u32;
    (scaled(width), scaled(height))
}

/// A folder of its own for one export, deleted after it.
#[derive(Debug)]
pub struct Folder(PathBuf);

impl Folder {
    pub fn path(&self) -> &Path {
        &self.0
    }

    fn new() -> std::io::Result<Self> {
        static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("marimba-markdown-{}-{time}-{count}", std::process::id());
        let path = std::env::temp_dir().join(name);
        // Fails if there is one already.
        std::fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Debug)]
struct Output {
    bytes: Vec<u8>,
    errors: String,
}

/// Runs a program in `folder`, with `input`, and waits for it.
fn run(
    program: &Path,
    arguments: &[&str],
    folder: &Path,
    input: &[u8],
    time: Duration,
) -> Result<Output, String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut child = Command::new(program)
        .args(arguments)
        .current_dir(folder)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .map_err(|error| format!("Pandoc could not be started: {error}"))?;
    let (stdin, stdout, stderr) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    // All three at once, so that neither side waits for the other with a full pipe.
    let (status, bytes, errors) = std::thread::scope(|scope| {
        scope.spawn(move || {
            if let Some(mut stdin) = stdin {
                // Pandoc says what is wrong if it stops reading.
                _ = stdin.write_all(input);
            }
        });
        let bytes = scope.spawn(move || read_all(stdout));
        let errors = scope.spawn(move || read_all(stderr));
        let end = Instant::now() + time;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break Ok(status),
                Ok(None) if Instant::now() < end => {
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => {
                    _ = child.kill();
                    _ = child.wait();
                    break Err("Pandoc took too long, and was stopped.".to_string());
                }
                Err(error) => {
                    _ = child.kill();
                    break Err(format!("Pandoc was lost: {error}"));
                }
            }
        };
        (
            status,
            bytes.join().unwrap_or_default(),
            errors.join().unwrap_or_default(),
        )
    });
    let errors = String::from_utf8_lossy(&errors).into_owned();
    let status = status?;
    if status.success() {
        Ok(Output { bytes, errors })
    } else {
        let reason = errors.lines().next().unwrap_or("it gave no reason").trim();
        Err(format!("Pandoc failed: {reason}"))
    }
}

fn read_all(pipe: Option<impl Read>) -> Vec<u8> {
    let mut bytes = Vec::new();
    if let Some(mut pipe) = pipe {
        _ = pipe.read_to_end(&mut bytes);
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_exported_page_always_says_its_language() {
        let html = |markdown: &str| {
            html_document("<p>x</p>\n", markdown, &[], &Theme::sharepoint(), Path::new("page.html"))
        };
        assert!(html("---\nlang: fr-CA\n---\n\nx").contains("<html lang=\"fr-CA\">"));
        // Else the Windows language, whatever it is here.
        let page = html("x");
        let (_, rest) = page.split_once("<html lang=\"").unwrap();
        assert!(crate::markdown::is_language_tag(rest.split_once('"').unwrap().0));
    }

    #[test]
    fn versions_are_read_and_compared() {
        assert_eq!(read_version("pandoc.exe 3.14").as_deref(), Some("3.14"));
        assert_eq!(read_version("pandoc 3.1.11\r").as_deref(), Some("3.1.11"));
        assert_eq!(read_version("Something else 1.0"), None);
        assert_eq!(read_version(""), None);
        for version in ["3.1.11", "3.1.11.1", "3.2", "3.14", "4.0"] {
            assert!(is_at_least(version, &OLDEST), "{version}");
        }
        for version in ["2.19.2", "3.0", "3.1", "3.1.10"] {
            assert!(!is_at_least(version, &OLDEST), "{version}");
        }
    }

    #[test]
    fn a_pandoc_is_judged_by_what_it_returns_not_its_number() {
        let page = trial_page();
        let text = page.to_string();
        for kind in [
            "Header", "Para", "Plain", "BlockQuote", "BulletList", "OrderedList", "CodeBlock",
            "Table", "Div", "HorizontalRule", "Str", "Space", "LineBreak", "Strong", "Emph",
            "Strikeout", "Span", "Code", "InlineMath", "DisplayMath", "Link", "Image", "MetaString",
        ] {
            assert!(text.contains(&format!("\"t\":\"{kind}\"")), "{kind}: {text}");
        }
        let mut returned = page.clone();
        returned["pandoc-api-version"] = serde_json::json!([9, 9, 1]);
        assert_eq!(same_page(&page, returned.to_string().as_bytes()), Ok(()));
        returned["blocks"][0]["t"] = "Heading".into();
        assert!(same_page(&page, returned.to_string().as_bytes()).is_err());
        assert!(same_page(&page, b"").is_err());
    }

    #[test]
    fn installed_folders_come_before_path_and_relative_ones_are_left_out() {
        let found = candidates(|name| {
            Some(match name {
                "LOCALAPPDATA" => r"C:\Users\a\AppData\Local".into(),
                "ProgramFiles" => r"C:\Program Files".into(),
                _ => r".;tools;;D:\tools".into(),
            })
        });
        let expected = [
            r"C:\Users\a\AppData\Local\Pandoc\pandoc.exe",
            r"C:\Program Files\Pandoc\pandoc.exe",
            r"D:\tools\pandoc.exe",
        ];
        assert_eq!(found, expected.map(PathBuf::from));
        assert!(candidates(|_| None).is_empty());
    }

    #[test]
    fn a_chosen_pandoc_that_is_gone_is_reported() {
        let path = Path::new(r"C:\nowhere\pandoc.exe");
        assert!(matches!(find(Some(path)), Err(Missing::Unusable(_))));
        assert!(is_program(path));
        assert!(!is_program(Path::new(r"C:\nowhere\other.exe")));
    }

    #[test]
    fn a_program_that_takes_too_long_is_stopped() {
        let system = std::env::var("SystemRoot").unwrap();
        let ping = Path::new(&system).join(r"System32\ping.exe");
        let started = Instant::now();
        let result = run(
            &ping,
            &["-n", "30", "127.0.0.1"],
            Path::new(&system),
            &[],
            Duration::from_millis(300),
        );
        assert!(result.unwrap_err().contains("too long"));
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn pictures_are_known_by_how_they_start() {
        assert_eq!(picture_kind(b"\x89PNG\r\n\x1a\nrest"), Some("png"));
        assert_eq!(picture_kind(b"<!doctype html>"), None);
    }

    #[test]
    fn pictures_are_shown_at_the_size_the_editor_has() {
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x01\x90\0\0\0\xc8";
        assert_eq!(picture_size(png), Some((400, 200)));
        assert_eq!(picture_size(b"GIF89a\x90\x01\xc8\0"), Some((400, 200)));
        let jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xc0\0\x11\x08\0\xc8\x01\x90";
        assert_eq!(picture_size(jpeg), Some((400, 200)));
        for cut in 0..jpeg.len() {
            assert_eq!(picture_size(&jpeg[..cut]), None);
        }
        assert_eq!(shown_size((400, 200)), (400, 200));
        assert_eq!(shown_size((400, 400)), (320, 320));
        assert_eq!(shown_size((1376, 100)), (688, 50));
    }

    /// Each sample, exported to Word and imported again, has the same headings, and its picture
    /// saved beside the Word document. `KB_IMPORT` names another Word document to import, and
    /// `KB_EXPORT_FOLDER` a folder for what is imported, to look at. Needs Pandoc, as below.
    #[test]
    #[ignore = "needs Pandoc"]
    fn word_documents_are_imported() {
        let chosen = std::env::var_os("KB_PANDOC").map(PathBuf::from);
        let pandoc = find(chosen.as_deref()).expect("Pandoc");
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\
            \0\0\0\rIDATx\x9cc\xf8\xcf\xc0\xf0\x1f\0\x05\0\x01\xff\x89\x99=\x1d\0\0\0\0IEND\xaeB`\x82";
        let work = Folder::new().unwrap();
        // An empty heading (in the accessibility sample) is a paragraph with nothing in it.
        let headings = |markdown: &str| -> Vec<(u8, String)> {
            crate::markdown::headings(markdown)
                .into_iter()
                .filter(|heading| !heading.text.is_empty())
                .map(|heading| (heading.level, heading.text))
                .collect()
        };
        let keep = |name: &str, markdown: &str| {
            if let Some(folder) = std::env::var_os("KB_EXPORT_FOLDER") {
                std::fs::write(Path::new(&folder).join(name), markdown).unwrap();
            }
        };
        for sample in std::fs::read_dir("samples").unwrap() {
            let path = sample.unwrap().path();
            let markdown = std::fs::read_to_string(&path).unwrap();
            let (document, _) =
                convert(&pandoc, ExportFormat::Word, &markdown, &Diagrams::default(), |_| Ok(png.to_vec())).expect("export");
            let source = work.0.join(path.with_extension("docx").file_name().unwrap());
            std::fs::write(&source, document).unwrap();
            let import = import(&pandoc, &source).expect("import");
            let back = crate::markdown::serialize(&import.document);
            assert_eq!(headings(&back), headings(&markdown), "{}:\n{back}", path.display());
            let stem = source.file_stem().unwrap().to_string_lossy().into_owned();
            for address in crate::markdown::pictures(&back) {
                assert!(address.starts_with(&format!("{stem} pictures/")), "{address}");
                assert!(work.0.join(&address).is_file(), "{address}");
            }
            keep(&format!("{stem}.imported.md"), &back);
            // Saved and read again, it is the same page.
            assert_eq!(crate::markdown::serialize(&crate::markdown::parse(&back)), back);
        }
        if let Some(other) = std::env::var_os("KB_IMPORT").map(PathBuf::from) {
            let import = import(&pandoc, &other).expect("import");
            let back = crate::markdown::serialize(&import.document);
            println!("{back}\n{:#?}", import.notes);
            keep("imported.md", &back);
        }
    }

    /// Needs Pandoc, which the machines that build the app do not have: run it with
    /// `cargo test -- --ignored`. `KB_PANDOC` is the one to test, if not the installed one.
    #[test]
    #[ignore = "needs Pandoc"]
    fn samples_are_exported() {
        let chosen = std::env::var_os("KB_PANDOC").map(PathBuf::from);
        let pandoc = find(chosen.as_deref()).expect("Pandoc");
        // The smallest PNG.
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\
            \0\0\0\rIDATx\x9cc\xf8\xcf\xc0\xf0\x1f\0\x05\0\x01\xff\x89\x99=\x1d\0\0\0\0IEND\xaeB`\x82";
        for sample in std::fs::read_dir("samples").unwrap() {
            let path = sample.unwrap().path();
            let markdown = std::fs::read_to_string(&path).unwrap();
            let (document, notes) =
                convert(&pandoc, ExportFormat::Word, &markdown, &Diagrams::default(), |_| Ok(png.to_vec())).expect("export");
            assert!(notes.is_empty(), "{}: {notes:?}", path.display());
            let (odt, notes) = convert(&pandoc, ExportFormat::OpenDocument, &markdown, &Diagrams::default(), |_| {
                Ok(png.to_vec())
            })
            .expect("OpenDocument");
            assert!(notes.is_empty(), "{}: {notes:?}", path.display());
            let odt = crate::odt::finish(&odt, &Theme::sharepoint()).expect("finished");
            if let Some(folder) = std::env::var_os("KB_EXPORT_FOLDER") {
                let name = path.with_extension("docx");
                let target = Path::new(&folder).join(name.file_name().unwrap());
                let document = crate::docx::finish(&document, &Theme::sharepoint(), &crate::fonts::is_installed).unwrap();
                std::fs::write(&target, document).unwrap();
                std::fs::write(target.with_extension("odt"), &odt).unwrap();
                let html =
                    convert_html(&pandoc, ExportFormat::Html, &markdown, &Diagrams::default(), |_| Ok(png.to_vec())).expect("HTML");
                assert!(html.1.is_empty(), "{:?}", html.1);
                let contents = places(&markdown);
                for place in &contents {
                    assert!(html.0.contains(&format!(" id=\"{}\"", place.id)), "{place:?}");
                }
                let html =
                    crate::html::document(&html.0, &about(&markdown), &contents, "page", &Theme::sharepoint());
                let html = crate::html::with_dark_mode(&html);
                std::fs::write(target.with_extension("html"), html).unwrap();
            }
        }
        // A picture that cannot be had is a link, and the rest is exported.
        let source = "![a](https://x/a.png)\n\nText";
        let (_, notes) =
            convert(&pandoc, ExportFormat::Word, source, &Diagrams::default(), |_| Err("gone".into())).expect("export");
        assert_eq!(notes, ["https://x/a.png is a link instead: gone."]);
        let (html, notes) =
            convert_html(&pandoc, ExportFormat::Pdf, source, &Diagrams::default(), |_| Err("gone".into())).expect("HTML");
        assert!(!html.contains("<img") && html.contains("href=\"https://x/a.png\""), "{html}");
        assert_eq!(notes, ["https://x/a.png is a link instead: gone."]);
        let (html, notes) =
            convert_html(&pandoc, ExportFormat::Html, source, &Diagrams::default(), |_| Err("gone".into())).expect("HTML");
        assert!(html.contains("<img src=\"https://x/a.png\" alt=\"a\""), "{html}");
        assert_eq!(notes.len(), 1);
        // What is in the page stays text, and all that can be told apart is.
        let source = "# T\n\n- [x] <script>a</script>\n\n==h== $x^2$\n\n<div onclick=\"a\">b</div>\n";
        let (html, notes) =
            convert_html(&pandoc, ExportFormat::Html, source, &Diagrams::default(), |_| Err(String::new())).expect("HTML");
        assert!(notes.is_empty(), "{notes:?}");
        assert!(!html.contains("<script") && !html.contains("<div"), "{html}");
        for part in ["<h1 id=\"t\">", "type=\"checkbox\" checked", "<mark>h</mark>", "<math "] {
            assert!(html.contains(part), "{part}: {html}");
        }
    }

    /// A drawn diagram is a picture: a PNG in a Word document or a PDF, SVG in HTML. One that was not drawn
    /// stays code, with its note. Needs Pandoc, as above.
    #[test]
    #[ignore = "needs Pandoc"]
    fn diagrams_are_pictures() {
        let chosen = std::env::var_os("KB_PANDOC").map(PathBuf::from);
        let pandoc = find(chosen.as_deref()).expect("Pandoc");
        let png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\
            \0\0\0\rIDATx\x9cc\xf8\xcf\xc0\xf0\x1f\0\x05\0\x01\xff\x89\x99=\x1d\0\0\0\0IEND\xaeB`\x82";
        let source = "```mermaid\nflowchart LR\n  A --> B\n```\n\n```mermaid\nbroken\n```\n";
        let drawing = Drawing {
            svg: "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1376\" height=\"100\"/>".into(),
            png: Some(png.to_vec()),
            size: (1376, 100),
            alt: "Flowchart diagram".into(),
        };
        let diagrams = Diagrams {
            drawn: HashMap::from([("flowchart LR\n  A --> B\n".into(), drawing)]),
            notes: vec!["Diagram 2 is its source instead of a drawing: no.".into()],
        };
        let (docx, notes) =
            convert(&pandoc, ExportFormat::Word, source, &diagrams, |_| Err(String::new())).expect("export");
        assert_eq!(notes, diagrams.notes);
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
        let mut document = String::new();
        zip.by_name("word/document.xml").unwrap().read_to_string(&mut document).unwrap();
        assert!(document.contains("descr=\"Flowchart diagram\""), "{document}");
        // As wide as the page (Pandoc fits it to the reference document's), and as high for that.
        let length = |key: &str| -> f64 {
            let at = document.find(&format!("{key}=\"")).unwrap() + key.len() + 2;
            document[at..].split('"').next().unwrap().parse().unwrap()
        };
        assert!((length("cx") / length("cy") - 13.76).abs() < 0.01, "{document}");
        assert!(document.contains(">broken<"), "{document}");
        assert!(zip.file_names().any(|name| name.is_ok_and(|name| name.ends_with(".png"))));
        let (html, _) =
            convert_html(&pandoc, ExportFormat::Html, source, &diagrams, |_| Err(String::new())).expect("HTML");
        assert!(html.contains("src=\"data:image/svg+xml;base64,"), "{html}");
        assert!(html.contains("class=\"diagram\"") && html.contains("alt=\"Flowchart diagram\""), "{html}");
        assert!(html.contains("<code>broken</code>"), "{html}");
        // For a PDF, the PNG, at the SVG's size fitted to the page.
        let (html, _) =
            convert_html(&pandoc, ExportFormat::Pdf, source, &diagrams, |_| Err(String::new())).expect("PDF");
        assert!(html.contains("src=\"data:image/png;base64,") && !html.contains("image/svg+xml"), "{html}");
        assert!(html.contains("width=\"688\" height=\"50\""), "{html}");
    }
}
