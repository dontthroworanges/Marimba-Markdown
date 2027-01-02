//! Markdown → Pandoc's own form of a document, as JSON, for exporting to other formats.
//!
//! Pandoc never reads the Markdown itself: it is parsed as a page is, so there is one reading of
//! the SharePoint dialect. What Pandoc has no place for (HTML, say) is kept as it is written.
//! See <https://hackage.haskell.org/package/pandoc-types> for the form: every node is
//! `{"t": type, "c": content}`, and "attributes" are `[id, [classes], [[key, value]]]`.

use super::model::*;
use super::parse::{MEDIA_FENCE, options, parse, parse_media, plain_text, wrap_media_lines};
use comrak::nodes::{ListType, NodeValue, TableAlignment};
use comrak::{Anchorizer, Arena, Node, parse_document};
use serde_json::{Value, json};
use std::collections::HashMap;

/// The version of the form written here. Pandoc 3 reads it, also those whose own is newer (1.24
/// since Pandoc 3.15): `crate::pandoc` tries whether the one installed does.
const API_VERSION: [u64; 2] = [1, 23];

/// What a page can be exported as.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExportFormat {
    Word,
    /// OpenDocument Text (.odt), as LibreOffice and others write.
    OpenDocument,
    Html,
    Pdf,
}

/// What a page's properties say about it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct About {
    /// Its title property, or else its first Heading 1.
    pub title: Option<String>,
    /// The title is a property, and no Heading 1 shows one.
    pub show_title: bool,
    /// The language it is in, as HTML has it ("en-US"): its `lang` or `language` property.
    pub language: Option<String>,
    /// Its author, description and keywords, by name.
    pub details: Vec<(String, String)>,
}

pub fn about(source: &str) -> About {
    let heading = super::parse::headings(source)
        .into_iter()
        .find(|heading| heading.level == 1);
    let mut about = About::default();
    if let Properties::Entries(entries) = parse(source).properties {
        for Property { key, value } in entries {
            let (key, value) = (key.trim().to_ascii_lowercase(), unquoted(&value));
            match key.as_str() {
                _ if value.is_empty() => {}
                "title" => about.title = Some(value),
                "lang" if is_language_tag(&value) => about.language = Some(value),
                "language" if is_language_tag(&value) => {
                    about.language.get_or_insert(value);
                }
                "author" | "description" | "keywords" => about.details.push((key, value)),
                _ => {}
            }
        }
    }
    about.show_title = about.title.is_some() && heading.is_none();
    about.title = about.title.or(heading.map(|heading| heading.text));
    about
}

/// Whether this has the form of a language tag (BCP 47): "en", "pt-BR", "zh-Hans-CN". A name,
/// such as "English", is not one.
pub fn is_language_tag(text: &str) -> bool {
    let mut parts = text.split('-');
    let primary = parts.next().unwrap_or_default();
    matches!(primary.len(), 2 | 3)
        && primary.bytes().all(|byte| byte.is_ascii_alphabetic())
        && parts.all(|part| {
            matches!(part.len(), 1..=8) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}

/// A picture's file, and the size to show it at in pixels, if known.
#[derive(Clone, Debug, PartialEq)]
pub struct PictureFile {
    pub name: String,
    pub size: Option<(u32, u32)>,
}

/// A Mermaid diagram drawn as a picture: its file (or `data:` address), the size to show it at in
/// pixels, if it is to be given one, and what it shows, for those who cannot see it.
#[derive(Clone, Debug, PartialEq)]
pub struct DiagramFile {
    pub name: String,
    pub size: Option<(u32, u32)>,
    pub alt: String,
}

/// The addresses of the pictures on the page, each once, in order.
pub fn pictures(source: &str) -> Vec<String> {
    let mut writer = Writer::default();
    writer.document(source);
    writer.wanted
}

/// The sources of the Mermaid diagrams on the page (code blocks in `mermaid`), each once, in
/// order, as `to_pandoc` looks them up.
pub fn diagrams(source: &str) -> Vec<String> {
    let mut writer = Writer::default();
    writer.document(source);
    writer.wanted_diagrams
}

/// A code block's language says it is a Mermaid diagram, as the editor reads it.
fn is_mermaid(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|language| language.eq_ignore_ascii_case("mermaid"))
}

/// A heading, and where it is in an exported page.
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// 1 through 6.
    pub level: u8,
    pub text: String,
    /// What links to it name, without the `#`.
    pub id: String,
}

/// The headings of the page that have text, in order, with the IDs that `to_pandoc` gives them.
pub fn places(source: &str) -> Vec<Place> {
    let mut writer = Writer::default();
    writer.document(source);
    writer.places
}

/// The page as a Pandoc document. `files` has the file for each picture there is one for, by the
/// picture's address; the others become links. `diagrams` has the picture of each Mermaid diagram
/// that was drawn, by its source; the others stay code. The document names no other files.
pub fn to_pandoc(
    source: &str,
    format: ExportFormat,
    files: &HashMap<String, PictureFile>,
    diagrams: &HashMap<String, DiagramFile>,
) -> Value {
    let mut writer = Writer {
        word: format == ExportFormat::Word,
        pdf: format == ExportFormat::Pdf,
        files: files.clone(),
        diagrams: diagrams.clone(),
        ..Writer::default()
    };
    let blocks = writer.document(source);
    json!({
        "pandoc-api-version": API_VERSION,
        "meta": metadata(&parse(source).properties, writer.has_title),
        "blocks": blocks,
    })
}

/// The document's properties. Pandoc keeps those it does not know as custom properties.
fn metadata(properties: &Properties, has_title: bool) -> Value {
    /// What Pandoc would print on the page or take as a setting, and the app's own properties:
    /// the dictionary and the theme (also as they were named before).
    const NOT_PROPERTIES: [&str; 24] = [
        "abstract",
        "abstract-title",
        "author",
        "bibliography",
        "csl",
        "date",
        "dictionary",
        "dir",
        "header-includes",
        "include-after",
        "include-before",
        "kbarticlemanagerdictionary",
        "kbarticlemanagertheme",
        "lang",
        "link-citations",
        "lof",
        "lot",
        "marimbamarkdowndictionary",
        "marimbamarkdownproptemplate",
        "marimbamarkdowntheme",
        "nocite",
        "references",
        "subtitle",
        "toc",
    ];
    let mut meta = serde_json::Map::new();
    if let Properties::Entries(entries) = properties {
        for Property { key, value } in entries {
            let key = key.trim();
            let name = key.to_ascii_lowercase();
            let value = unquoted(value);
            // Pandoc prints the title at the top, where the page usually has its own.
            if key.is_empty()
                || value.is_empty()
                || NOT_PROPERTIES.contains(&name.as_str())
                || (name == "title" && has_title)
            {
                continue;
            }
            let key = if name == "title" { name } else { key.to_string() };
            meta.insert(key, node("MetaString", json!(value)));
        }
    }
    Value::Object(meta)
}

/// A YAML value without its quotes.
fn unquoted(value: &str) -> String {
    let value = value.trim();
    let inside = |quote: char| value.strip_prefix(quote)?.strip_suffix(quote);
    if let Some(text) = inside('"') {
        text.replace("\\\"", "\"").replace("\\\\", "\\")
    } else if let Some(text) = inside('\'') {
        text.replace("''", "'")
    } else {
        value.to_string()
    }
}

#[derive(Default)]
struct Writer {
    /// It is for a Word document.
    word: bool,
    /// It is for a PDF, which has no other files beside it to link to.
    pdf: bool,
    files: HashMap<String, PictureFile>,
    wanted: Vec<String>,
    diagrams: HashMap<String, DiagramFile>,
    wanted_diagrams: Vec<String>,
    anchors: Anchorizer,
    places: Vec<Place>,
    /// There is a Heading 1.
    has_title: bool,
}

impl Writer {
    fn document(&mut self, source: &str) -> Vec<Value> {
        let prepared = wrap_media_lines(&source.replace("\r\n", "\n"));
        let arena = Arena::new();
        let root = parse_document(&arena, &prepared, &options());
        self.blocks(root, false)
    }

    /// The blocks in a node. In a tight list, paragraphs have no space between them.
    fn blocks<'a>(&mut self, parent: Node<'a>, tight: bool) -> Vec<Value> {
        let mut blocks = Vec::new();
        for child in parent.children() {
            self.block(child, tight, &mut blocks);
        }
        blocks
    }

    fn block<'a>(&mut self, source: Node<'a>, tight: bool, out: &mut Vec<Value>) {
        let value = source.data().value.clone();
        match value {
            // Its properties are the document's.
            NodeValue::FrontMatter(_) => {}
            NodeValue::Paragraph => {
                let inlines = self.inlines(source);
                if !inlines.is_empty() {
                    out.push(node(if tight { "Plain" } else { "Para" }, json!(inlines)));
                }
            }
            NodeValue::Heading(heading) => {
                self.has_title |= heading.level == 1;
                let text = plain_text(source);
                let id = self.anchors.anchorize(&text);
                let inlines = self.inlines(source);
                let level = heading.level.clamp(1, 6);
                let text = text.trim().to_string();
                if !text.is_empty() {
                    self.places.push(Place { level, text, id: id.clone() });
                }
                out.push(node("Header", json!([level, [id, [], []], inlines])));
            }
            NodeValue::BlockQuote => {
                let blocks = self.blocks(source, false);
                out.push(node("BlockQuote", json!(blocks)));
            }
            NodeValue::List(list) => {
                let items: Vec<Vec<Value>> = source
                    .children()
                    .map(|item| {
                        let mut blocks = self.blocks(item, list.tight);
                        if let NodeValue::TaskItem(task) = &item.data().value {
                            let done = task.symbol.is_some_and(|symbol| symbol != ' ');
                            check_box(&mut blocks, done);
                        }
                        blocks
                    })
                    .collect();
                out.push(if list.list_type == ListType::Ordered {
                    let numbering = json!([list.start, { "t": "Decimal" }, { "t": "Period" }]);
                    node("OrderedList", json!([numbering, items]))
                } else {
                    node("BulletList", json!(items))
                });
            }
            NodeValue::CodeBlock(code) if code.info.trim() == MEDIA_FENCE => {
                let line = code.literal.trim();
                let inlines = match parse_media(line) {
                    Some(media) => self.media(media.source(), media.alt_text()),
                    None => words(line),
                };
                out.push(node("Para", json!(inlines)));
            }
            // Drawn, as SharePoint shows it, if it could be.
            NodeValue::CodeBlock(code) if is_mermaid(&code.info) => {
                if !self.wanted_diagrams.contains(&code.literal) {
                    self.wanted_diagrams.push(code.literal.clone());
                }
                match self.diagrams.get(&code.literal) {
                    Some(drawn) => {
                        let size = match drawn.size {
                            Some((width, height)) => json!([
                                ["width", format!("{width}px")],
                                ["height", format!("{height}px")],
                            ]),
                            None => json!([]),
                        };
                        let attributes = json!(["", ["diagram"], size]);
                        let image = json!([attributes, words(&drawn.alt), [drawn.name, ""]]);
                        out.push(node("Para", json!([node("Image", image)])));
                    }
                    None => out.push(code_block(&code.literal)),
                }
            }
            // Without its language, which Pandoc would color the code by.
            NodeValue::CodeBlock(code) => out.push(code_block(&code.literal)),
            NodeValue::MathBlock(math) => {
                out.push(node("Para", json!([display_math(&math.literal)])));
            }
            NodeValue::Table(table) => {
                // As in the editor: as wide as the page, in equal columns.
                let width = 1.0 / table.alignments.len().max(1) as f64;
                let columns: Vec<Value> = table
                    .alignments
                    .iter()
                    .map(|alignment| json!([align(*alignment), { "t": "ColWidth", "c": width }]))
                    .collect();
                let (mut head, mut body) = (Vec::new(), Vec::new());
                for row in source.children() {
                    let cells: Vec<Value> = row
                        .children()
                        .map(|cell| {
                            let inlines = self.inlines(cell);
                            let blocks = if inlines.is_empty() {
                                json!([])
                            } else {
                                json!([node("Plain", json!(inlines))])
                            };
                            json!([none(), { "t": "AlignDefault" }, 1, 1, blocks])
                        })
                        .collect();
                    let is_head = matches!(&row.data().value, NodeValue::TableRow(row) if row.header);
                    let rows = if is_head { &mut head } else { &mut body };
                    rows.push(json!([none(), cells]));
                }
                out.push(node(
                    "Table",
                    json!([
                        none(),
                        [null, []],
                        columns,
                        [none(), head],
                        [[none(), 0, [], body]],
                        [none(), []],
                    ]),
                ));
            }
            // Not Word's from Pandoc, which is a drawing. (A paragraph needs something in it.)
            NodeValue::ThematicBreak(_) if self.word => {
                let line = node("Para", json!([node("Str", json!(""))]));
                let style = json!(["", [], [["custom-style", "Divider"]]]);
                out.push(node("Div", json!([style, [line]])));
            }
            NodeValue::ThematicBreak(_) => out.push(json!({ "t": "HorizontalRule" })),
            NodeValue::HtmlBlock(html) => {
                if !is_comment(&html.literal) {
                    out.push(code_block(&html.literal));
                }
            }
            _ => out.extend(self.blocks(source, tight)),
        }
    }

    fn inlines<'a>(&mut self, parent: Node<'a>) -> Vec<Value> {
        let mut inlines = Vec::new();
        for child in parent.children() {
            self.inline(child, &mut inlines);
        }
        inlines
    }

    fn inline<'a>(&mut self, source: Node<'a>, out: &mut Vec<Value>) {
        let value = source.data().value.clone();
        match value {
            NodeValue::Text(text) => out.extend(words(&text)),
            NodeValue::SoftBreak => out.push(json!({ "t": "Space" })),
            NodeValue::LineBreak => out.push(json!({ "t": "LineBreak" })),
            NodeValue::Code(code) => out.push(node("Code", json!([none(), code.literal]))),
            NodeValue::Math(math) if math.display_math => out.push(display_math(&math.literal)),
            NodeValue::Math(math) => {
                out.push(node("Math", json!([{ "t": "InlineMath" }, math.literal])));
            }
            NodeValue::Emph(_) => out.push(node("Emph", json!(self.inlines(source)))),
            NodeValue::Strong(_) => out.push(node("Strong", json!(self.inlines(source)))),
            NodeValue::Strikethrough(_) => {
                out.push(node("Strikeout", json!(self.inlines(source))));
            }
            NodeValue::Highlight => {
                let inlines = self.inlines(source);
                out.push(node("Span", json!([["", ["mark"], []], inlines])));
            }
            NodeValue::Link(link) => {
                let inlines = self.inlines(source);
                if is_safe(&link.url) && !(self.pdf && is_beside(&link.url)) {
                    out.push(node("Link", json!([none(), inlines, [link.url, link.title]])));
                } else {
                    out.extend(inlines);
                }
            }
            // A page of the knowledge base, which has no address here.
            NodeValue::WikiLink(_) => out.extend(self.inlines(source)),
            NodeValue::Image(image) => out.extend(self.media(&image.url, &plain_text(source))),
            NodeValue::HtmlInline(html) => {
                let tag = html.to_ascii_lowercase();
                if ["<br>", "<br/>", "<br />"].contains(&tag.as_str()) {
                    out.push(json!({ "t": "LineBreak" }));
                } else if !is_comment(&html) {
                    out.extend(words(&html));
                }
            }
            _ => out.extend(self.inlines(source)),
        }
    }

    /// A picture, or a link to one that there is no file for. Videos are always links.
    fn media(&mut self, address: &str, alt: &str) -> Vec<Value> {
        let video = is_video(address);
        if !video && is_web(address) && !self.wanted.iter().any(|known| known == address) {
            self.wanted.push(address.to_string());
        }
        if let Some(file) = self.files.get(address).filter(|_| !video) {
            let attributes = match file.size {
                Some((width, height)) => json!([
                    "",
                    [],
                    [
                        ["width", format!("{width}px")],
                        ["height", format!("{height}px")],
                    ],
                ]),
                None => none(),
            };
            return vec![node("Image", json!([attributes, words(alt), [file.name, ""]]))];
        }
        let kind = if video { "Video" } else { "Picture" };
        let name = if alt.trim().is_empty() { address } else { alt };
        let label = words(&format!("{kind}: {name}"));
        if is_web(address) {
            vec![node("Link", json!([none(), label, [address, ""]]))]
        } else {
            label
        }
    }
}

/// No attributes.
fn none() -> Value {
    json!(["", [], []])
}

fn node(kind: &str, content: Value) -> Value {
    json!({ "t": kind, "c": content })
}

fn code_block(code: &str) -> Value {
    let code = code.strip_suffix('\n').unwrap_or(code);
    node("CodeBlock", json!([none(), code]))
}

fn display_math(tex: &str) -> Value {
    node("Math", json!([{ "t": "DisplayMath" }, tex.trim()]))
}

fn align(alignment: TableAlignment) -> Value {
    json!({ "t": match alignment {
        TableAlignment::None => "AlignDefault",
        TableAlignment::Left => "AlignLeft",
        TableAlignment::Center => "AlignCenter",
        TableAlignment::Right => "AlignRight",
    } })
}

/// Text as Pandoc has it: words, and the spaces between them.
fn words(text: &str) -> Vec<Value> {
    let mut out = Vec::new();
    for (index, word) in text.split([' ', '\n']).enumerate() {
        if index > 0 {
            out.push(json!({ "t": "Space" }));
        }
        if !word.is_empty() {
            out.push(node("Str", json!(word)));
        }
    }
    out
}

/// Puts a task's check box before its text, as Pandoc has them.
fn check_box(blocks: &mut Vec<Value>, done: bool) {
    let symbol = node("Str", json!(if done { "☒" } else { "☐" }));
    let text = blocks
        .first_mut()
        .filter(|block| block["t"] == "Plain" || block["t"] == "Para")
        .and_then(|block| block["c"].as_array_mut());
    match text {
        Some(text) => {
            text.insert(0, json!({ "t": "Space" }));
            text.insert(0, symbol);
        }
        None => blocks.insert(0, node("Plain", json!([symbol]))),
    }
}

fn is_comment(html: &str) -> bool {
    let html = html.trim();
    html.starts_with("<!--") && html.ends_with("-->")
}

fn is_web(address: &str) -> bool {
    let lower = address.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// Web and mail addresses, and places in the page or beside it, but not other kinds of address:
/// those could run something.
fn is_safe(address: &str) -> bool {
    let lower = address.trim().to_ascii_lowercase();
    is_web(&lower)
        || lower.starts_with("mailto:")
        || lower.starts_with('#')
        || !(lower.contains(':') || lower.starts_with('\\') || lower.starts_with("//"))
}

/// The address of something beside the page (or on its site), not in it or on the web.
fn is_beside(address: &str) -> bool {
    let lower = address.trim().to_ascii_lowercase();
    !(is_web(&lower) || lower.starts_with("mailto:") || lower.starts_with('#'))
}

/// As `VIDEO` in `web/editor.js`.
pub fn is_video(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    let path = lower.split(['?', '#']).next().unwrap_or_default();
    [".mp4", ".webm", ".mov", ".m4v", ".avi", ".wmv"]
        .iter()
        .any(|end| path.ends_with(end))
        || ["youtube.com/", "youtu.be/", "vimeo.com/", "microsoftstream.com/"]
            .iter()
            .any(|site| lower.contains(site))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn convert(source: &str) -> Value {
        to_pandoc(source, ExportFormat::Word, &HashMap::new(), &HashMap::new())["blocks"].take()
    }

    /// The words in a converted document, for checking what is in it.
    fn text(value: &Value) -> String {
        match value {
            Value::Object(map) if map["t"] == "Space" => " ".into(),
            Value::Object(map) if map["t"] == "Str" => {
                map["c"].as_str().unwrap_or_default().into()
            }
            Value::Object(map) => map.get("c").map(text).unwrap_or_default(),
            Value::Array(items) => items.iter().map(text).collect(),
            _ => String::new(),
        }
    }

    #[test]
    fn formatting_is_kept() {
        let blocks = convert("**a** *b* ~~c~~ ==d== `e` $f$");
        let kinds: Vec<&str> = blocks[0]["c"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|inline| inline["t"].as_str())
            .filter(|kind| *kind != "Space")
            .collect();
        assert_eq!(
            kinds,
            ["Strong", "Emph", "Strikeout", "Span", "Code", "Math"]
        );
        assert_eq!(blocks[0]["c"][6]["c"][0], json!(["", ["mark"], []]));
    }

    #[test]
    fn headings_are_listed_by_the_ids_they_are_given() {
        let source = "# A *b* `c`\n\n```\n# not\n```\n\n## Same\n\n> ## Same\n\n## ???\n\n##\n\n## \u{c9}t\u{e9}\n";
        let places = places(source);
        let list: Vec<_> = places
            .iter()
            .map(|place| (place.level, place.text.as_str(), place.id.as_str()))
            .collect();
        assert_eq!(
            list,
            [
                (1, "A b c", "a-b-c"),
                (2, "Same", "same"),
                (2, "Same", "same-1"),
                (2, "???", "-1"),
                (2, "\u{c9}t\u{e9}", "\u{e9}t\u{e9}"),
            ]
        );
        let json = convert(source).to_string();
        for place in places {
            assert!(json.contains(&format!("[\"{}\",[],[]]", place.id)), "{place:?}");
        }
    }

    #[test]
    fn lists_keep_their_start_nesting_and_tasks() {
        let blocks = convert("3. a\n   - [x] b\n   - [ ] c\n4. d\n");
        assert_eq!(blocks[0]["t"], "OrderedList");
        assert_eq!(blocks[0]["c"][0][0], 3);
        let nested = &blocks[0]["c"][1][0][1];
        assert_eq!(nested["t"], "BulletList");
        assert_eq!(text(nested), "☒ b☐ c");
    }

    #[test]
    fn items_with_several_paragraphs_stay_together() {
        // The visual editor keeps these as written.
        let blocks = convert("- a\n\n  b\n- c\n");
        assert_eq!(blocks[0]["t"], "BulletList");
        assert_eq!(blocks[0]["c"][0].as_array().unwrap().len(), 2);
    }

    #[test]
    fn tables_have_a_head_and_alignments() {
        let blocks = convert("| a | b |\n| :-: | --: |\n| c |  |\n");
        let table = &blocks[0]["c"];
        assert_eq!(table[2][0][0]["t"], "AlignCenter");
        assert_eq!(table[2][1][0]["t"], "AlignRight");
        assert_eq!(table[2][0][1]["c"], 0.5);
        assert_eq!(text(&table[3]), "ab");
        assert_eq!(text(&table[4]), "c");
    }

    #[test]
    fn pictures_need_a_file() {
        let source = ":::image type=\"content\" source=\"https://x/a_b_c.png\" alt-text=\"An A\":::";
        assert_eq!(pictures(source), ["https://x/a_b_c.png"]);
        let blocks = convert(source);
        assert_eq!(blocks[0]["c"][0]["t"], "Link");
        assert!(text(&blocks).starts_with("Picture: An A"));
        let file = PictureFile {
            name: "picture1.png".into(),
            size: Some((320, 160)),
        };
        let files = HashMap::from([("https://x/a_b_c.png".into(), file)]);
        let document = to_pandoc(source, ExportFormat::Word, &files, &HashMap::new());
        let image = &document["blocks"][0]["c"][0];
        assert_eq!(image["t"], "Image");
        assert_eq!(image["c"][2][0], "picture1.png");
        assert_eq!(text(&image["c"][1]), "An A");
        let size = json!([["width", "320px"], ["height", "160px"]]);
        assert_eq!(image["c"][0][2], size);
    }

    #[test]
    fn diagrams_are_drawn_if_they_could_be() {
        let flow = "flowchart LR\n  A --> B\n";
        let source = format!(
            "```mermaid\n{flow}```\n\n```Mermaid\n{flow}```\n\n```mermaid\nbroken\n```\n\n```rust\nfn a() {{}}\n```\n"
        );
        assert_eq!(diagrams(&source), [flow, "broken\n"]);
        // None drawn: all code.
        let kinds = |blocks: &Value| -> Vec<String> {
            let blocks = blocks.as_array().unwrap();
            blocks.iter().map(|block| block["t"].as_str().unwrap().to_string()).collect()
        };
        assert_eq!(kinds(&convert(&source)), ["CodeBlock"; 4]);
        let drawn = DiagramFile {
            name: "diagram1.png".into(),
            size: Some((600, 200)),
            alt: "Flowchart diagram".into(),
        };
        let diagrams = HashMap::from([(flow.to_string(), drawn)]);
        let document = to_pandoc(&source, ExportFormat::Word, &HashMap::new(), &diagrams);
        let blocks = &document["blocks"];
        assert_eq!(kinds(blocks), ["Para", "Para", "CodeBlock", "CodeBlock"]);
        let image = &blocks[0]["c"][0];
        assert_eq!(image["t"], "Image");
        assert_eq!(image["c"][0], json!(["", ["diagram"], [["width", "600px"], ["height", "200px"]]]));
        assert_eq!(text(&image["c"][1]), "Flowchart diagram");
        assert_eq!(image["c"][2][0], "diagram1.png");
        assert_eq!(blocks[2]["c"][1], "broken");
    }

    #[test]
    fn pandoc_is_given_no_other_files() {
        for address in ["C:/secret.png", "../secret.png", "file:///c:/secret.png", r"\\host\s.png"] {
            for source in [
                format!("![x](<{address}>)"),
                format!(":::image source=\"{address}\" alt-text=\"x\":::"),
            ] {
                assert!(pictures(&source).is_empty(), "{source}");
                let blocks = convert(&source).to_string();
                assert!(!blocks.contains("\"Image\""), "{blocks}");
            }
        }
    }

    #[test]
    fn videos_are_links() {
        let source = ":::image source=\"https://x/v.MP4?a=1\" alt-text=\"V\":::";
        assert!(pictures(source).is_empty());
        assert!(text(&convert(source)).starts_with("Video: V"));
    }

    #[test]
    fn links_that_could_run_something_are_text() {
        for address in ["javascript:alert(1)", "file:///c:/x.exe", r"\\\\host\x"] {
            let blocks = convert(&format!("[x](<{address}>)"));
            assert_eq!(blocks[0]["c"][0]["t"], "Str", "{address}");
        }
        for address in ["https://x", "mailto:a@b.c", "#part", "other.md"] {
            let blocks = convert(&format!("[x](<{address}>)"));
            assert_eq!(blocks[0]["c"][0]["t"], "Link", "{address}");
        }
        assert_eq!(text(&convert("See [[Benefits overview]].")), "See Benefits overview.");
    }

    #[test]
    fn html_is_kept_as_written() {
        assert_eq!(convert("<div>x</div>")[0]["c"][1], "<div>x</div>");
        assert_eq!(convert("<!-- note -->"), json!([]));
        assert_eq!(convert("a<br>b")[0]["c"][1]["t"], "LineBreak");
        assert_eq!(text(&convert("a <u>b</u>")), "a <u>b</u>");
    }

    #[test]
    fn dividers_are_the_formats_own() {
        let kind = |format| to_pandoc("a\n\n---\n", format, &HashMap::new(), &HashMap::new())["blocks"][1]["t"].take();
        assert_eq!(kind(ExportFormat::Word), "Div");
        assert_eq!(kind(ExportFormat::Html), "HorizontalRule");
    }

    #[test]
    fn a_pdf_has_no_links_to_files_beside_it() {
        let links = |format| {
            let source = "[a](b.md) [c](/d) [e](#f) [g](https://h/) [i](mailto:j@k.example)";
            let json = to_pandoc(source, format, &HashMap::new(), &HashMap::new()).to_string();
            json.matches("\"t\":\"Link\"").count()
        };
        assert_eq!(links(ExportFormat::Html), 5);
        assert_eq!(links(ExportFormat::Pdf), 3);
    }

    #[test]
    fn a_page_is_known_by_its_title_or_heading() {
        let titled = about("---\ntitle: \"T\"\nAuthor: Me\nowner: IT\n---\n\nText");
        assert_eq!(titled.title.as_deref(), Some("T"));
        assert!(titled.show_title);
        assert_eq!(titled.details, [("author".to_string(), "Me".to_string())]);
        let headed = about("## A\n\n# B *c*\n");
        assert_eq!(headed.title.as_deref(), Some("B c"));
        assert!(!headed.show_title);
        assert!(!about("---\ntitle: T\n---\n\n# B").show_title);
        assert_eq!(about("Text"), About::default());
    }

    #[test]
    fn a_page_can_say_its_language() {
        let language = |properties: &str| about(&format!("---\n{properties}\n---\n\nText")).language;
        assert_eq!(language("lang: fr-CA").as_deref(), Some("fr-CA"));
        assert_eq!(language("Language: \"zh-Hans-CN\"").as_deref(), Some("zh-Hans-CN"));
        assert_eq!(language("lang: de\nlanguage: en").as_deref(), Some("de"));
        assert_eq!(language("language: en\nlang: de").as_deref(), Some("de"));
        for other in ["lang: English", "lang: en_US", "lang: en-", "lang: '\"><b>'", "title: T"] {
            assert_eq!(language(other), None, "{other}");
        }
    }

    #[test]
    fn the_title_is_not_printed_twice() {
        let meta = |source: &str| {
            to_pandoc(source, ExportFormat::Word, &HashMap::new(), &HashMap::new())["meta"].take()
        };
        let front = "---\ntitle: 'It''s'\nowner: IT\nMarimbaMarkdownDictionary: Contoso\nMarimbaMarkdownTheme: Blue\nMarimbaMarkdownPropTemplate: KB\n---\n\n";
        let untitled = meta(&format!("{front}Text"));
        assert_eq!(untitled["title"]["c"], "It's");
        assert_eq!(untitled["owner"]["c"], "IT");
        assert!(untitled.get("MarimbaMarkdownDictionary").is_none());
        assert!(untitled.get("MarimbaMarkdownTheme").is_none());
        assert!(untitled.get("MarimbaMarkdownPropTemplate").is_none());
        assert!(meta(&format!("{front}# Page")).get("title").is_none());
    }
}
