//! A Pandoc document (as JSON, from a Word document) → [`Document`], the page's own model, so
//! what is imported is written as any page is (see `serialize`).
//!
//! What a page cannot hold is changed into what it can, and said in the notes: underlining and
//! the like are dropped, merged table cells are split, footnotes go to a list at the end. See
//! <https://hackage.haskell.org/package/pandoc-types> for the form.

use super::model::*;
use super::parse::merge_inlines;
use serde_json::Value;

/// A page made from a Pandoc document, and what to know about how it was made.
#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub document: Document,
    pub notes: Vec<String>,
}

/// The page in `document`. `picture` gives the page's address for a picture Pandoc saved, by the
/// address Pandoc gave it.
pub fn from_pandoc(document: &Value, picture: &mut dyn FnMut(&str) -> String) -> Imported {
    let mut reader = Reader {
        picture,
        notes: Vec::new(),
        footnotes: Vec::new(),
        shift: 0,
    };
    let meta = &document["meta"];
    let body = document["blocks"].as_array().map(Vec::as_slice).unwrap_or_default();

    // The title (Word's Title style, or its Title property) is the page's Heading 1; any other
    // Heading 1 moves down a level, so that there is only the one.
    let title = meta_text(&meta["title"]);
    let first_is_title = body.first().is_some_and(|block| {
        block["t"] == "Header" && block["c"][0] == 1 && plain_text(&block["c"][2]) == title
    });
    let mut blocks = Vec::new();
    if !title.is_empty() && !first_is_title {
        if body.iter().any(|block| block["t"] == "Header" && block["c"][0] == 1) {
            reader.shift = 1;
            reader.note("Headings moved down a level, so that the title is the only Heading 1.");
        }
        blocks.push(paragraph(ParagraphKind::Heading(1), None, vec![Inline::plain(&title)]));
    }
    let subtitle = meta_text(&meta["subtitle"]);
    if !subtitle.is_empty() {
        blocks.push(paragraph(ParagraphKind::Normal, None, vec![Inline::plain(subtitle)]));
    }
    if let Some(abstract_blocks) = meta["abstract"]["c"].as_array()
        && meta["abstract"]["t"] == "MetaBlocks"
    {
        reader.blocks(abstract_blocks, Context::default(), &mut blocks);
    }
    reader.blocks(body, Context::default(), &mut blocks);

    // Footnotes: a numbered list at the end, which the numbers in the text point to.
    if !reader.footnotes.is_empty() {
        blocks.push(paragraph(
            ParagraphKind::Heading(2),
            None,
            vec![Inline::plain("Notes")],
        ));
        let item = ListItem {
            kind: ListKind::Numbered,
            level: 0,
        };
        for note in std::mem::take(&mut reader.footnotes) {
            blocks.push(paragraph(ParagraphKind::Normal, Some(item), note));
        }
        reader.note("Footnotes are in a numbered list at the end, under Notes.");
    }

    let mut properties = Vec::new();
    for (key, value) in [
        ("author", meta_text(&meta["author"])),
        ("description", meta_text(&meta["description"])),
        ("keywords", meta_text(&meta["keywords"])),
    ] {
        if !value.is_empty() {
            properties.push(Property {
                key: key.into(),
                value: quoted(&value),
            });
        }
    }
    Imported {
        document: Document {
            properties: if properties.is_empty() {
                Properties::None
            } else {
                Properties::Entries(properties)
            },
            blocks,
        },
        notes: reader.notes,
    }
}

/// A value as a YAML string, in double quotes.
fn quoted(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{}\"", escaped.split_whitespace().collect::<Vec<_>>().join(" "))
}

fn paragraph(kind: ParagraphKind, list: Option<ListItem>, inlines: Vec<Inline>) -> Block {
    Block::Paragraph(Paragraph {
        kind,
        list,
        inlines: trimmed(merge_inlines(inlines)),
    })
}

/// Without space at the start and end.
fn trimmed(mut inlines: Vec<Inline>) -> Vec<Inline> {
    while inlines.first().is_some_and(|inline| inline.text.trim().is_empty() && !inline.style.code) {
        inlines.remove(0);
    }
    while inlines.last().is_some_and(|inline| inline.text.trim().is_empty() && !inline.style.code) {
        inlines.pop();
    }
    if let Some(first) = inlines.first_mut()
        && !first.style.code
    {
        first.text = first.text.trim_start().to_string();
    }
    if let Some(last) = inlines.last_mut()
        && !last.style.code
    {
        last.text = last.text.trim_end().to_string();
    }
    inlines
}

/// Where a block is: in a quote, in a list (at this depth).
#[derive(Clone, Copy, Default)]
struct Context {
    quote: bool,
    level: Option<u8>,
}

struct Reader<'a> {
    picture: &'a mut dyn FnMut(&str) -> String,
    notes: Vec<String>,
    footnotes: Vec<Vec<Inline>>,
    /// How many levels headings move down.
    shift: u8,
}

impl Reader<'_> {
    fn note(&mut self, note: &str) {
        if !self.notes.iter().any(|known| known == note) {
            self.notes.push(note.to_string());
        }
    }

    fn blocks(&mut self, blocks: &[Value], context: Context, out: &mut Vec<Block>) {
        for block in blocks {
            self.block(block, context, out);
        }
    }

    fn block(&mut self, block: &Value, context: Context, out: &mut Vec<Block>) {
        let content = &block["c"];
        let normal = if context.quote {
            ParagraphKind::Quote
        } else {
            ParagraphKind::Normal
        };
        match block["t"].as_str().unwrap_or_default() {
            "Header" => {
                let level = content[0].as_u64().unwrap_or(1).clamp(1, 6) as u8;
                let level = (level + self.shift).min(6);
                let mut media = Vec::new();
                let inlines = self.inlines(&content[2], &mut media);
                out.push(paragraph(ParagraphKind::Heading(level), None, inlines));
                out.extend(media);
            }
            "Para" | "Plain" => self.para(content, context, out),
            "LineBlock" => {
                let mut media = Vec::new();
                let mut inlines = Vec::new();
                for (index, line) in content.as_array().into_iter().flatten().enumerate() {
                    if index > 0 {
                        inlines.push(Inline::plain("\n"));
                    }
                    inlines.extend(self.inlines(line, &mut media));
                }
                out.push(paragraph(normal, None, inlines));
                out.extend(media);
            }
            "CodeBlock" => {
                let language = content[0][1][0].as_str().unwrap_or_default();
                out.push(Block::Code {
                    language: language.to_string(),
                    code: content[1].as_str().unwrap_or_default().trim_end().to_string(),
                });
            }
            "RawBlock" => self.note("Some content that Word keeps in its own form was left out."),
            "BlockQuote" => {
                let inner = Context {
                    quote: true,
                    ..context
                };
                self.blocks(content.as_array().map(Vec::as_slice).unwrap_or_default(), inner, out);
            }
            "BulletList" => self.list(content, ListKind::Bullet, context, out),
            "OrderedList" => self.list(&content[1], ListKind::Numbered, context, out),
            "DefinitionList" => {
                for item in content.as_array().into_iter().flatten() {
                    let mut media = Vec::new();
                    let mut term = self.inlines(&item[0], &mut media);
                    for inline in &mut term {
                        inline.style.bold = true;
                    }
                    out.push(paragraph(normal, None, term));
                    out.extend(media);
                    for definition in item[1].as_array().into_iter().flatten() {
                        let blocks = definition.as_array().map(Vec::as_slice).unwrap_or_default();
                        self.blocks(blocks, context, out);
                    }
                }
            }
            "HorizontalRule" => out.push(Block::Rule),
            "Table" => self.table(content, out),
            "Figure" => {
                let start = out.len();
                let blocks = content[2].as_array().map(Vec::as_slice).unwrap_or_default();
                self.blocks(blocks, context, out);
                // The caption describes the picture, if it says nothing else.
                let caption = plain_text_of_blocks(&content[1][1]);
                if !caption.is_empty() {
                    let mut used = false;
                    for block in &mut out[start..] {
                        if let Block::Media(media) = block
                            && media.alt_text().is_empty()
                        {
                            media.set("alt-text", &caption);
                            used = true;
                        }
                    }
                    if !used {
                        out.push(paragraph(normal, None, vec![Inline::plain(caption)]));
                    }
                }
            }
            "Div" => {
                let blocks = content[1].as_array().map(Vec::as_slice).unwrap_or_default();
                self.blocks(blocks, context, out);
            }
            _ => {}
        }
    }

    /// A paragraph: an equation or pictures on their own become blocks of their own.
    fn para(&mut self, inlines: &Value, context: Context, out: &mut Vec<Block>) {
        let items: Vec<&Value> = inlines
            .as_array()
            .into_iter()
            .flatten()
            .filter(|inline| !matches!(inline["t"].as_str(), Some("Space" | "SoftBreak" | "LineBreak")))
            .collect();
        let in_flow = context.quote || context.level.is_some();
        if let [only] = items.as_slice()
            && only["t"] == "Math"
            && only["c"][0]["t"] == "DisplayMath"
            && !in_flow
        {
            out.push(Block::Math(only["c"][1].as_str().unwrap_or_default().trim().to_string()));
            return;
        }
        let mut media = Vec::new();
        let converted = self.inlines(inlines, &mut media);
        let kind = if context.quote {
            ParagraphKind::Quote
        } else {
            ParagraphKind::Normal
        };
        let list = context.level.map(|level| ListItem {
            kind: ListKind::Bullet,
            level,
        });
        if !converted.iter().all(|inline| inline.text.trim().is_empty()) {
            out.push(paragraph(kind, list, converted));
        }
        out.extend(media);
    }

    /// The items of a list. An item's first paragraph has its marker; more paragraphs in it are
    /// lines of that paragraph.
    fn list(&mut self, items: &Value, kind: ListKind, context: Context, out: &mut Vec<Block>) {
        let level = context.level.map_or(0, |level| level.saturating_add(1)).min(8);
        let inner = Context {
            level: Some(level),
            ..context
        };
        for item in items.as_array().into_iter().flatten() {
            let mut blocks = Vec::new();
            self.blocks(item.as_array().map(Vec::as_slice).unwrap_or_default(), inner, &mut blocks);
            let mut first: Option<usize> = None;
            for block in blocks {
                match (block, first) {
                    // The item's own paragraph.
                    (Block::Paragraph(mut paragraph), None)
                        if paragraph.list.is_some_and(|item| item.level == level) =>
                    {
                        paragraph.list = Some(ListItem {
                            kind: task(&mut paragraph.inlines).unwrap_or(kind),
                            level,
                        });
                        first = Some(out.len());
                        out.push(Block::Paragraph(paragraph));
                    }
                    // Another paragraph of the same item.
                    (Block::Paragraph(more), Some(index))
                        if more.list.is_some_and(|item| item.level == level) =>
                    {
                        if let Block::Paragraph(paragraph) = &mut out[index] {
                            paragraph.inlines.push(Inline::plain("\n"));
                            paragraph.inlines.extend(more.inlines);
                            paragraph.inlines = merge_inlines(std::mem::take(&mut paragraph.inlines));
                        }
                    }
                    (block, _) => out.push(block),
                }
            }
        }
    }

    fn table(&mut self, content: &Value, out: &mut Vec<Block>) {
        let columns = content[2].as_array().map_or(0, Vec::len);
        if columns == 0 {
            return;
        }
        let alignments = content[2]
            .as_array()
            .into_iter()
            .flatten()
            .map(|spec| match spec[0]["t"].as_str() {
                Some("AlignLeft") => Alignment::Left,
                Some("AlignCenter") => Alignment::Center,
                Some("AlignRight") => Alignment::Right,
                _ => Alignment::None,
            })
            .collect();
        // All the rows: the head's, each body's (its own head rows, then the rest), the foot's.
        let mut rows: Vec<&Value> = Vec::new();
        let head_rows = content[3][1].as_array().map_or(0, Vec::len);
        rows.extend(content[3][1].as_array().into_iter().flatten());
        for body in content[4].as_array().into_iter().flatten() {
            rows.extend(body[2].as_array().into_iter().flatten());
            rows.extend(body[3].as_array().into_iter().flatten());
        }
        rows.extend(content[5][1].as_array().into_iter().flatten());

        let mut media = Vec::new();
        let mut grid: Vec<Vec<Vec<Inline>>> = Vec::new();
        // How many more rows each column is taken by a cell above.
        let mut taken = vec![0u64; columns];
        let mut merged = false;
        for row in rows {
            let mut cells: Vec<Option<Vec<Inline>>> = vec![None; columns];
            for (column, rows_left) in taken.iter_mut().enumerate() {
                if *rows_left > 0 {
                    *rows_left -= 1;
                    cells[column] = Some(Vec::new());
                }
            }
            let mut column = 0;
            for cell in row[1].as_array().into_iter().flatten() {
                while column < columns && cells[column].is_some() {
                    column += 1;
                }
                if column >= columns {
                    break;
                }
                let row_span = cell[2].as_u64().unwrap_or(1).max(1);
                let column_span = (cell[3].as_u64().unwrap_or(1).max(1) as usize).min(columns - column);
                merged |= row_span > 1 || column_span > 1;
                let blocks = cell[4].as_array().map(Vec::as_slice).unwrap_or_default();
                cells[column] = Some(self.cell(blocks, &mut media));
                for spanned in column..column + column_span {
                    if spanned > column {
                        cells[spanned] = Some(Vec::new());
                    }
                    taken[spanned] = row_span - 1;
                }
                column += column_span;
            }
            grid.push(cells.into_iter().map(Option::unwrap_or_default).collect());
        }
        if merged {
            self.note("Merged table cells were split: a page's tables have none. Their text is in the first of them.");
        }
        if grid.is_empty() {
            return;
        }
        if head_rows == 0 {
            self.note("A table without a header row has its first row as its header.");
        }
        let header = grid.remove(0);
        let caption = plain_text_of_blocks(&content[1][1]);
        if !caption.is_empty() {
            out.push(paragraph(ParagraphKind::Normal, None, vec![Inline::plain(caption)]));
        }
        out.push(Block::Table(Table {
            alignments,
            header,
            rows: grid,
        }));
        if !media.is_empty() {
            self.note("Pictures in tables are after their table.");
            out.extend(media);
        }
    }

    /// What is in a table cell, as text: its paragraphs on lines of their own.
    fn cell(&mut self, blocks: &[Value], media: &mut Vec<Block>) -> Vec<Inline> {
        let mut parts: Vec<Block> = Vec::new();
        self.blocks(blocks, Context::default(), &mut parts);
        let mut inlines = Vec::new();
        for part in parts {
            let text = match part {
                Block::Paragraph(paragraph) => paragraph.inlines,
                Block::Code { code, .. } => vec![Inline::styled(
                    code,
                    Style {
                        code: true,
                        ..Style::default()
                    },
                )],
                Block::Math(tex) => vec![Inline::styled(
                    tex,
                    Style {
                        math: true,
                        ..Style::default()
                    },
                )],
                Block::Media(_) => {
                    media.push(part);
                    continue;
                }
                Block::Table(_) => {
                    self.note("A table in a table was left out.");
                    continue;
                }
                Block::Rule | Block::Raw(_) => continue,
            };
            if !inlines.is_empty() {
                inlines.push(Inline::plain("\n"));
            }
            inlines.extend(text);
        }
        trimmed(merge_inlines(inlines))
    }

    /// Inlines as runs of text. Pictures among them go to `media`, to come after the paragraph.
    fn inlines(&mut self, inlines: &Value, media: &mut Vec<Block>) -> Vec<Inline> {
        let mut out = Vec::new();
        self.collect(inlines, Style::default(), None, media, &mut out);
        out
    }

    fn collect(
        &mut self,
        inlines: &Value,
        style: Style,
        link: Option<&Link>,
        media: &mut Vec<Block>,
        out: &mut Vec<Inline>,
    ) {
        let push = |out: &mut Vec<Inline>, text: &str, style: Style| {
            out.push(Inline {
                text: text.to_string(),
                style,
                link: link.cloned(),
            });
        };
        for inline in inlines.as_array().into_iter().flatten() {
            let content = &inline["c"];
            let mut inner = |reader: &mut Self, value: &Value, style: Style, out: &mut Vec<Inline>| {
                reader.collect(value, style, link, media, out);
            };
            match inline["t"].as_str().unwrap_or_default() {
                "Str" => push(out, content.as_str().unwrap_or_default(), style),
                "Space" | "SoftBreak" => push(out, " ", style),
                "LineBreak" => push(out, "\n", style),
                "Emph" => inner(self, content, Style { italic: true, ..style }, out),
                "Strong" => inner(self, content, Style { bold: true, ..style }, out),
                "Strikeout" => inner(self, content, Style { strikethrough: true, ..style }, out),
                "Underline" => {
                    self.note("Underlining was left out: a page's text has none.");
                    inner(self, content, style, out);
                }
                "Superscript" | "Subscript" | "SmallCaps" => {
                    self.note("Superscript, subscript and small capitals are normal text.");
                    inner(self, content, style, out);
                }
                "Quoted" => {
                    let (open, close) = if content[0]["t"] == "SingleQuote" {
                        ("\u{2018}", "\u{2019}")
                    } else {
                        ("\u{201c}", "\u{201d}")
                    };
                    push(out, open, style);
                    inner(self, &content[1], style, out);
                    push(out, close, style);
                }
                "Cite" => inner(self, &content[1], style, out),
                "Code" => push(out, content[1].as_str().unwrap_or_default(), Style { code: true, ..style }),
                "Math" => push(
                    out,
                    content[1].as_str().unwrap_or_default().trim(),
                    Style { math: true, ..style },
                ),
                "Link" => {
                    let url = content[2][0].as_str().unwrap_or_default();
                    let target = (!url.is_empty()).then(|| Link::Url(url.to_string()));
                    match target {
                        // A link in a link is the outer one.
                        Some(target) if link.is_none() => {
                            self.collect(&content[1], style, Some(&target), media, out);
                        }
                        _ => inner(self, &content[1], style, out),
                    }
                }
                "Image" => {
                    let target = content[2][0].as_str().unwrap_or_default();
                    let address = (self.picture)(target);
                    media.push(Block::Media(Media::new(
                        &address,
                        &plain_text(&content[1]),
                        PictureSyntax::SharePoint,
                    )));
                }
                "Note" => {
                    self.footnotes.push(Vec::new());
                    let number = self.footnotes.len();
                    push(out, &format!("[{number}]"), style);
                    let blocks = content.as_array().map(Vec::as_slice).unwrap_or_default();
                    let mut pictures = Vec::new();
                    let text = self.cell(blocks, &mut pictures);
                    if !pictures.is_empty() {
                        self.note("Pictures in footnotes were left out.");
                    }
                    self.footnotes[number - 1] = text;
                }
                "Span" => {
                    let highlight = content[0][1]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .any(|class| class == "mark");
                    let style = Style {
                        highlight: style.highlight || highlight,
                        ..style
                    };
                    inner(self, &content[1], style, out);
                }
                _ => {}
            }
        }
    }
}

/// A task list's item starts with a box, ticked or not: it goes, and says which.
fn task(inlines: &mut Vec<Inline>) -> Option<ListKind> {
    let first = inlines.first_mut()?;
    let mut characters = first.text.chars();
    let checked = match characters.next()? {
        '\u{2610}' => false,
        '\u{2611}' | '\u{2612}' => true,
        _ => return None,
    };
    first.text = characters.as_str().trim_start().to_string();
    if first.text.is_empty() {
        inlines.remove(0);
        if let Some(next) = inlines.first_mut() {
            next.text = next.text.trim_start().to_string();
        }
    }
    Some(ListKind::Task { checked })
}

/// The text of Pandoc inlines.
fn plain_text(inlines: &Value) -> String {
    let mut text = String::new();
    for inline in inlines.as_array().into_iter().flatten() {
        let content = &inline["c"];
        match inline["t"].as_str().unwrap_or_default() {
            "Str" => text += content.as_str().unwrap_or_default(),
            "Space" | "SoftBreak" | "LineBreak" => text.push(' '),
            "Code" | "Math" => text += content[1].as_str().unwrap_or_default(),
            "Quoted" | "Cite" | "Link" | "Span" => text += &plain_text(&content[1]),
            "Image" => {}
            "Note" => {}
            _ => text += &plain_text(content),
        }
    }
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn plain_text_of_blocks(blocks: &Value) -> String {
    let texts: Vec<String> = blocks
        .as_array()
        .into_iter()
        .flatten()
        .map(|block| match block["t"].as_str() {
            Some("Para" | "Plain") => plain_text(&block["c"]),
            _ => String::new(),
        })
        .filter(|text| !text.is_empty())
        .collect();
    texts.join(" ")
}

/// The text of a metadata value: several (authors, say) separated by commas.
fn meta_text(value: &Value) -> String {
    match value["t"].as_str() {
        Some("MetaString") => value["c"].as_str().unwrap_or_default().trim().to_string(),
        Some("MetaInlines") => plain_text(&value["c"]),
        Some("MetaBlocks") => plain_text_of_blocks(&value["c"]),
        Some("MetaList") => value["c"]
            .as_array()
            .into_iter()
            .flatten()
            .map(meta_text)
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::serialize;
    use serde_json::json;

    fn str_(text: &str) -> Value {
        json!({ "t": "Str", "c": text })
    }

    fn words(text: &str) -> Value {
        let mut out = Vec::new();
        for (index, word) in text.split(' ').enumerate() {
            if index > 0 {
                out.push(json!({ "t": "Space" }));
            }
            out.push(str_(word));
        }
        Value::Array(out)
    }

    fn page(meta: Value, blocks: Value) -> (String, Vec<String>) {
        let document = json!({ "pandoc-api-version": [1, 23], "meta": meta, "blocks": blocks });
        let imported = from_pandoc(&document, &mut |target| format!("pictures/{target}"));
        (serialize(&imported.document), imported.notes)
    }

    fn cell(text: &str, rows: u64, columns: u64) -> Value {
        json!([["", [], []], { "t": "AlignDefault" }, rows, columns, [{ "t": "Plain", "c": words(text) }]])
    }

    fn row(cells: Vec<Value>) -> Value {
        json!([["", [], []], cells])
    }

    #[test]
    fn text_keeps_what_a_page_can_show() {
        let mut inlines = words("Read the").as_array().unwrap().clone();
        inlines.extend([
            json!({ "t": "Space" }),
            json!({ "t": "Strong", "c": words("whole") }),
            json!({ "t": "Space" }),
            json!({ "t": "Link", "c": [["", [], []], words("policy"), ["https://x/p", ""]] }),
            json!({ "t": "Space" }),
            json!({ "t": "Span", "c": [["", ["mark"], []], words("today")] }),
            json!({ "t": "Space" }),
            json!({ "t": "Underline", "c": words("now") }),
            json!({ "t": "Space" }),
            json!({ "t": "Code", "c": [["", [], []], "Get-Help"] }),
            json!({ "t": "Note", "c": [{ "t": "Para", "c": words("A note.") }] }),
        ]);
        let (markdown, notes) = page(
            json!({ "title": { "t": "MetaInlines", "c": words("Expense Policy") },
                    "author": { "t": "MetaList", "c": [{ "t": "MetaInlines", "c": words("Finance \"Team\"") }] } }),
            json!([
                { "t": "Header", "c": [1, ["", [], []], words("Overview")] },
                { "t": "Para", "c": inlines },
                { "t": "Para", "c": [{ "t": "Math", "c": [{ "t": "DisplayMath" }, "E = mc^2"] }] },
                { "t": "CodeBlock", "c": [["", ["python"], []], "print(1)\n"] },
                { "t": "BlockQuote", "c": [{ "t": "Para", "c": words("Ask first.") }] },
                { "t": "HorizontalRule" },
            ]),
        );
        assert_eq!(
            markdown,
            "---\nauthor: \"Finance \\\"Team\\\"\"\n---\n\n# Expense Policy\n\n## Overview\n\n\
             Read the **whole** [policy](https://x/p) ==today== now `Get-Help`\\[1\\]\n\n\
             $$\nE = mc^2\n$$\n\n```python\nprint(1)\n```\n\n> Ask first.\n\n---\n\n\
             ## Notes\n\n1. A note.\n"
        );
        assert_eq!(notes.len(), 3, "{notes:?}");
    }

    #[test]
    fn lists_nest_and_keep_their_boxes() {
        let item = |text: &str| json!([{ "t": "Plain", "c": words(text) }]);
        let nested = json!([
            { "t": "Plain", "c": words("Travel") },
            { "t": "Para", "c": words("By train.") },
            { "t": "OrderedList", "c": [[1, { "t": "Decimal" }, { "t": "Period" }], [item("Book"), item("Go")]] },
        ]);
        let (markdown, _) = page(
            json!({}),
            json!([
                { "t": "BulletList", "c": [nested, item("\u{2612} Done"), item("\u{2610} To do")] },
            ]),
        );
        assert_eq!(
            markdown,
            "- Travel\\\n  By train.\n  1. Book\n  2. Go\n\n- [x] Done\n- [ ] To do\n"
        );
    }

    #[test]
    fn merged_cells_are_split_and_pictures_have_addresses() {
        let table = json!({ "t": "Table", "c": [
            ["", [], []], [null, []],
            [[{ "t": "AlignDefault" }, { "t": "ColWidthDefault" }], [{ "t": "AlignRight" }, { "t": "ColWidthDefault" }], [{ "t": "AlignDefault" }, { "t": "ColWidthDefault" }]],
            [["", [], []], []],
            [[["", [], []], 0, [], [
                row(vec![cell("Item", 1, 1), cell("Limit", 1, 1), cell("Notes", 1, 1)]),
                row(vec![cell("Hotel", 1, 1), cell("150", 1, 1), cell("Per night", 2, 1)]),
                row(vec![cell("Meals", 1, 1), cell("40", 1, 1)]),
                row(vec![cell("Taxi", 1, 2), cell("At night", 1, 1)]),
            ]]],
            [["", [], []], []],
        ]});
        let picture = json!({ "t": "Para", "c": [
            { "t": "Image", "c": [["", [], []], words("Our logo"), ["pictures/media/image1.png", ""]] },
        ]});
        let (markdown, notes) = page(json!({}), json!([table, picture]));
        assert_eq!(
            markdown,
            "| Item | Limit | Notes |\n| --- | ---: | --- |\n| Hotel | 150 | Per night |\n\
             | Meals | 40 |  |\n| Taxi |  | At night |\n\n\
             :::image type=\"content\" source=\"pictures/pictures/media/image1.png\" alt-text=\"Our logo\":::\n"
        );
        assert!(notes.iter().any(|note| note.starts_with("Merged table cells")), "{notes:?}");
    }

    #[test]
    fn a_title_leaves_one_heading_1() {
        let (markdown, notes) = page(
            json!({ "title": { "t": "MetaInlines", "c": words("Guide") } }),
            json!([{ "t": "Header", "c": [1, ["", [], []], words("Guide")] }, { "t": "Header", "c": [2, ["", [], []], words("Part")] }]),
        );
        assert_eq!(markdown, "# Guide\n\n## Part\n");
        assert!(notes.is_empty());
    }
}
