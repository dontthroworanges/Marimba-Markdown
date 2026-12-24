//! The two ways to write a picture (or video): SharePoint Knowledge Base's `:::image …:::`, on a
//! line of its own, and standard Markdown's `![alt text](address)`, which other viewers read,
//! SharePoint's own Markdown viewer among them. This changes a page from one to the other.

use super::model::*;
use super::parse::{media_lines, options, parse_media, plain_text};
use super::serialize::{escape_url, inlines_to_markdown, media_to_markdown};
use comrak::nodes::NodeValue;
use comrak::{Arena, parse_document};

/// What changing a page's pictures did.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Switched {
    /// Pictures now written the other way.
    pub changed: usize,
    /// Pictures left in standard Markdown: they stand in a line of text, a link, a list or a
    /// table, and SharePoint's form needs a line of its own.
    pub left: usize,
}

/// `![alt](url "title")`. The alt text is written as it is where that reads back the same, and
/// with its Markdown characters escaped where not.
pub(super) fn standard_image(alt: &str, url: &str, title: &str) -> String {
    let alt = alt.replace(['\r', '\n'], " ");
    let title = match title {
        "" => String::new(),
        title => format!(" \"{}\"", title.replace('\\', "\\\\").replace('"', "\\\"")),
    };
    let address = escape_url(url);
    let plain = format!("![{alt}]({address}{title})");
    if read_image(&plain).is_some_and(|media| media.alt_text() == alt && media.source() == url) {
        return plain;
    }
    let alt = inlines_to_markdown(&[Inline::plain(alt)], false);
    format!("![{alt}]({address}{title})")
}

/// A picture in standard Markdown, for the visual editor.
pub(super) fn standard_media(alt: &str, url: &str, title: &str) -> Media {
    let mut media = Media::new(url, alt, PictureSyntax::Standard);
    if !title.is_empty() {
        media.set("title", title);
    }
    media
}

/// The picture in `markdown`, if that is all it is.
fn read_image(markdown: &str) -> Option<Media> {
    let arena = Arena::new();
    let root = parse_document(&arena, markdown, &options());
    let paragraph = root.first_child()?;
    let image = paragraph.first_child()?;
    if paragraph.next_sibling().is_some() || image.next_sibling().is_some() {
        return None;
    }
    match &image.data().value {
        NodeValue::Image(found) => {
            Some(standard_media(&plain_text(image), &found.url, &found.title))
        }
        _ => None,
    }
}

/// `media` written in `syntax`: its address and alt text (and a title, in standard Markdown).
/// Neither form has a place for whatever else the other had.
pub fn switched(media: &Media, syntax: PictureSyntax) -> Media {
    match syntax {
        PictureSyntax::SharePoint => Media::new(media.source(), media.alt_text(), syntax),
        PictureSyntax::Standard => {
            standard_media(media.alt_text(), media.source(), media.get("title"))
        }
    }
}

/// Writes the pictures of `document` in `syntax`. Nothing else in it changes.
pub fn switch_pictures(document: &mut Document, syntax: PictureSyntax) -> Switched {
    let mut done = Switched::default();
    let mut blocks = Vec::with_capacity(document.blocks.len());
    for block in std::mem::take(&mut document.blocks) {
        match block {
            Block::Media(media) if media.syntax != syntax => {
                done.changed += 1;
                blocks.push(Block::Media(switched(&media, syntax)));
            }
            Block::Raw(text) => {
                let (text, inside) = switch_pictures_in_source(&text, syntax);
                done.changed += inside.changed;
                done.left += inside.left;
                blocks.push(Block::Raw(text));
            }
            Block::Paragraph(paragraph) if syntax == PictureSyntax::SharePoint => {
                if let Some(pictures) = only_pictures(&paragraph) {
                    done.changed += pictures.len();
                    let pictures = pictures.iter().map(|media| switched(media, syntax));
                    blocks.extend(pictures.map(Block::Media));
                } else {
                    done.left += count_pictures(&paragraph.inlines);
                    blocks.push(Block::Paragraph(paragraph));
                }
            }
            Block::Table(table) if syntax == PictureSyntax::SharePoint => {
                let cells = table.header.iter().chain(table.rows.iter().flatten());
                done.left += cells.map(|cell| count_pictures(cell)).sum::<usize>();
                blocks.push(Block::Table(table));
            }
            block => blocks.push(block),
        }
    }
    document.blocks = blocks;
    done
}

/// The pictures of a paragraph that has nothing else in it.
fn only_pictures(paragraph: &Paragraph) -> Option<Vec<Media>> {
    if paragraph.kind != ParagraphKind::Normal || paragraph.list.is_some() {
        return None;
    }
    let mut pictures = Vec::new();
    for inline in &paragraph.inlines {
        if inline.link.is_some() {
            return None;
        }
        if inline.style.raw {
            pictures.push(read_image(&inline.text)?);
        } else if !inline.text.trim().is_empty() {
            return None;
        }
    }
    (!pictures.is_empty()).then_some(pictures)
}

fn count_pictures(inlines: &[Inline]) -> usize {
    let raw = inlines.iter().filter(|inline| inline.style.raw);
    raw.filter(|inline| read_image(&inline.text).is_some()).count()
}

/// Writes the pictures of Markdown `source` in `syntax`, leaving the rest of the text alone.
pub fn switch_pictures_in_source(source: &str, syntax: PictureSyntax) -> (String, Switched) {
    match syntax {
        PictureSyntax::SharePoint => to_sharepoint(source),
        PictureSyntax::Standard => to_standard(source),
    }
}

fn to_standard(source: &str) -> (String, Switched) {
    let mut done = Switched::default();
    let mut out: Vec<String> = Vec::new();
    // A `:::image:::` line is a block. A standard picture is part of the text beside it, so it
    // needs blank lines to stay apart.
    let mut after_picture = false;
    for (line, is_picture) in media_lines(source) {
        let blank = line.trim().is_empty();
        let media = is_picture.then(|| parse_media(line)).flatten();
        let beside_text = out.last().is_some_and(|last| !last.trim().is_empty());
        if beside_text && !blank && (after_picture || media.is_some()) {
            out.push(String::new());
        }
        after_picture = media.is_some();
        match media {
            Some(media) => {
                let indent = &line[..line.len() - line.trim_start().len()];
                let picture = switched(&media, PictureSyntax::Standard);
                out.push(format!("{indent}{}", media_to_markdown(&picture)));
                done.changed += 1;
            }
            None => out.push(line.to_string()),
        }
    }
    (out.join("\n"), done)
}

fn to_sharepoint(source: &str) -> (String, Switched) {
    // Pictures already in SharePoint's form are blocks of their own, not text beside others.
    let masked: Vec<&str> = media_lines(source)
        .into_iter()
        .map(|(line, is_picture)| if is_picture { "" } else { line })
        .collect();
    let masked = masked.join("\n");
    let arena = Arena::new();
    let root = parse_document(&arena, &masked, &options());
    let mut lines: Vec<Option<String>> =
        source.split('\n').map(|line| Some(line.to_string())).collect();
    let mut done = Switched::default();
    let mut found = 0;
    for node in root.descendants() {
        match &node.data().value {
            NodeValue::Image(_) => found += 1,
            NodeValue::Paragraph => {}
            _ => continue,
        }
        if !matches!(node.data().value, NodeValue::Paragraph) {
            continue;
        }
        let mut pictures = Vec::new();
        let only = node.children().all(|child| match &child.data().value {
            NodeValue::Image(image) => {
                pictures.push(Media::new(
                    &image.url,
                    &plain_text(child),
                    PictureSyntax::SharePoint,
                ));
                true
            }
            NodeValue::SoftBreak | NodeValue::LineBreak => true,
            NodeValue::Text(text) => text.trim().is_empty(),
            _ => false,
        });
        let position = node.data().sourcepos;
        let (first, last) = (position.start.line - 1, position.end.line - 1);
        // Nothing before it on its line, such as a list's or a quote's mark.
        let indent = lines.get(first).and_then(Option::as_deref).and_then(|line| {
            let indent = &line[..line.len() - line.trim_start().len()];
            line[indent.len()..].starts_with("![").then(|| indent.to_string())
        });
        let (Some(indent), true, false) = (indent, only, pictures.is_empty()) else {
            continue;
        };
        if last >= lines.len() {
            continue;
        }
        done.changed += pictures.len();
        let written: Vec<String> = pictures
            .iter()
            .map(|picture| format!("{indent}{}", media_to_markdown(picture)))
            .collect();
        lines[first..=last].fill(None);
        lines[first] = Some(written.join("\n\n"));
    }
    done.left = found - done.changed;
    let lines: Vec<String> = lines.into_iter().flatten().collect();
    (lines.join("\n"), done)
}

#[cfg(test)]
mod tests {
    use super::super::{parse, serialize};
    use super::PictureSyntax::{SharePoint, Standard};
    use super::*;

    const KB: &str = ":::image type=\"content\" source=\"https://x/a_b.png\" alt-text=\"A dog\":::";
    const STANDARD: &str = "![A dog](https://x/a_b.png)";

    /// Both ways of changing a page (its text, and the visual editor's document) agree.
    fn switch(source: &str, syntax: PictureSyntax) -> (String, Switched) {
        let (text, in_source) = switch_pictures_in_source(source, syntax);
        let mut document = parse(source);
        let in_document = switch_pictures(&mut document, syntax);
        assert_eq!(in_document, in_source, "{source}");
        assert_eq!(serialize(&document), serialize(&parse(&text)), "{source}");
        (text, in_source)
    }

    #[test]
    fn a_standard_picture_on_its_own_is_a_picture() {
        let document = parse(&format!("Text\n\n{STANDARD}\n"));
        let Block::Media(media) = &document.blocks[1] else {
            panic!("{document:#?}")
        };
        assert_eq!((media.source(), media.alt_text()), ("https://x/a_b.png", "A dog"));
        assert_eq!(media.syntax, Standard);
        assert_eq!(serialize(&document), format!("Text\n\n{STANDARD}\n"));
        // In a line of text it stays there.
        let inline = format!("See {STANDARD} here\n");
        assert!(matches!(parse(&inline).blocks[0], Block::Paragraph(_)));
        assert_eq!(serialize(&parse(&inline)), inline);
    }

    #[test]
    fn standard_pictures_are_saved_as_they_were() {
        for picture in [
            "![](https://x/a.png)",
            "![A dog](<https://x/my dog (1).png>)",
            "![A dog](https://x/a.png \"Rex \\\"the\\\" dog\")",
            "![5 < 6 & 7, a_b, 10% *off](a.png)",
            "![Array \\[0\\] and \\*all\\*](a.png)",
            "![Clip](https://x/v.mp4)",
        ] {
            let page = format!("{picture}\n");
            assert_eq!(serialize(&parse(&page)), page);
            let inline = format!("See {picture} here\n");
            assert_eq!(serialize(&parse(&inline)), inline);
        }
    }

    #[test]
    fn pictures_change_and_change_back() {
        let page = |picture: &str| format!("# Title\n\n{picture}\n\nText\n\n{picture}\n");
        let two = Switched { changed: 2, left: 0 };
        assert_eq!(switch(&page(KB), Standard), (page(STANDARD), two));
        assert_eq!(switch(&page(STANDARD), SharePoint), (page(KB), two));
        // Already so.
        assert_eq!(switch(&page(KB), SharePoint), (page(KB), Switched::default()));
        assert_eq!(switch(&page(STANDARD), Standard), (page(STANDARD), Switched::default()));
    }

    #[test]
    fn alt_text_and_addresses_survive() {
        for (alt, source) in [
            ("A *diagram* [1] of a_b", "https://x/my file (2).png"),
            ("Back\\slash `code` $5 and $6", "../pictures/a.png"),
            ("", "https://x/?a=1&b=2"),
        ] {
            let kb = media_to_markdown(&Media::new(source, alt, SharePoint));
            let (standard, _) = switch(&kb, Standard);
            assert_eq!(switch(&standard, SharePoint).0, kb, "{standard}");
        }
    }

    #[test]
    fn pictures_beside_text_stay_apart_from_it() {
        let (text, done) = switch(&format!("Above\n{KB}\n{KB}\nBelow\n"), Standard);
        assert_eq!(text, format!("Above\n\n{STANDARD}\n\n{STANDARD}\n\nBelow\n"));
        assert_eq!(done.changed, 2);
        // Several on one line, or on lines together, each get a line in SharePoint's form.
        let (text, done) = switch(&format!("{STANDARD} {STANDARD}\n{STANDARD}\n"), SharePoint);
        assert_eq!(text, format!("{KB}\n\n{KB}\n\n{KB}\n"));
        assert_eq!(done.changed, 3);
        // Beside one that is so already.
        let (text, done) = switch(&format!("{KB}\n{STANDARD}\n"), SharePoint);
        assert_eq!(text, format!("{KB}\n{KB}\n"));
        assert_eq!(done, Switched { changed: 1, left: 0 });
    }

    #[test]
    fn pictures_in_text_lists_and_tables_are_left() {
        let page = format!(
            "See {STANDARD} here\n\n- {STANDARD}\n\n> {STANDARD}\n\n\
             | A |\n| --- |\n| {STANDARD} |\n\n[{STANDARD}](https://y)\n"
        );
        assert_eq!(switch(&page, SharePoint), (page.clone(), Switched { changed: 0, left: 5 }));
    }

    #[test]
    fn pictures_in_a_list_item_of_their_own_change() {
        let list = |picture: &str| format!("1. Open it\n\n   {picture}\n\n2. Close it\n");
        assert_eq!(switch(&list(KB), Standard).0, list(STANDARD));
        assert_eq!(switch(&list(STANDARD), SharePoint).0, list(KB));
    }

    #[test]
    fn code_and_front_matter_are_left() {
        let page = format!("---\ntitle: \"{STANDARD}\"\n---\n\n```\n{KB}\n\n{STANDARD}\n```\n");
        for syntax in [SharePoint, Standard] {
            assert_eq!(switch(&page, syntax), (page.clone(), Switched::default()));
        }
    }

    #[test]
    fn a_title_has_no_place_in_sharepoint() {
        let (text, _) = switch("![A dog](https://x/a_b.png \"Rex\")\n", SharePoint);
        assert_eq!(text, format!("{KB}\n"));
    }
}
