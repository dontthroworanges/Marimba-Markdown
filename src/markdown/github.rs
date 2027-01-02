//! Markdown that GitHub has and SharePoint Knowledge Base pages do not. What there is a SharePoint
//! form for can be changed to it: pictures (`![alt](address)` or `<img>`) and equations
//! (` ```math ` and `` $`x`$ ``). Alerts (`> [!NOTE]`) and footnotes have none: `parse` keeps
//! them exactly as written, and nothing here changes them.

use super::images::{standard_image, standard_media, switch_pictures, switch_pictures_in_source};
use super::model::*;
use super::parse::{media_lines, page_options};
use super::serialize::media_to_markdown;
use comrak::nodes::NodeValue;
use comrak::{Arena, Node, parse_document};

/// The GitHub Markdown in a page.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GitHubMarkdown {
    /// What can be changed to SharePoint's form.
    pub convertible: Converted,
    /// What has no SharePoint form.
    pub alerts: usize,
    pub footnotes: usize,
}

impl GitHubMarkdown {
    /// Whether the page was written for GitHub. Standard pictures alone do not say so: other
    /// programs write them too.
    pub fn is_github(&self) -> bool {
        self.alerts + self.footnotes + self.convertible.html_pictures + self.convertible.equations
            > 0
    }
}

/// What changing a page to SharePoint's form did.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Converted {
    /// Pictures, those in HTML among them.
    pub pictures: usize,
    pub html_pictures: usize,
    pub equations: usize,
    /// Pictures left in standard Markdown (see `Switched::left`).
    pub left: usize,
}

impl Converted {
    pub fn any(&self) -> bool {
        self.pictures + self.equations > 0
    }
}

/// The GitHub Markdown in `document`.
pub fn github_markdown(document: &Document) -> GitHubMarkdown {
    let mut found = GitHubMarkdown {
        convertible: github_to_sharepoint(&mut document.clone()),
        ..GitHubMarkdown::default()
    };
    for block in &document.blocks {
        let Block::Raw(text) = block else { continue };
        let arena = Arena::new();
        for node in parse_document(&arena, text, &page_options()).descendants() {
            match &node.data().value {
                NodeValue::Alert(_) => found.alerts += 1,
                NodeValue::FootnoteDefinition(_) => found.footnotes += 1,
                _ => {}
            }
        }
    }
    found
}

/// Changes the pictures and equations of `document` to SharePoint's form. Nothing else changes.
pub fn github_to_sharepoint(document: &mut Document) -> Converted {
    let mut done = Converted::default();
    let mut blocks = Vec::with_capacity(document.blocks.len());
    for block in std::mem::take(&mut document.blocks) {
        match block {
            Block::Code { language, code } if is_math(&language, &code) => {
                done.equations += 1;
                blocks.push(Block::Math(code.trim().into()));
            }
            Block::Raw(text) => match html_pictures(&text) {
                Some(pictures) => {
                    done.html_pictures += pictures.len();
                    blocks.extend(pictures.into_iter().map(Block::Media));
                }
                None => blocks.push(Block::Raw(rewrite(&text, &mut done))),
            },
            Block::Paragraph(mut paragraph) => {
                if paragraph.kind == ParagraphKind::Normal && paragraph.list.is_none() {
                    picture_line(&mut paragraph.inlines, &mut done);
                }
                plain_math(&mut paragraph.inlines, &mut done);
                blocks.push(Block::Paragraph(paragraph));
            }
            Block::Table(mut table) => {
                for cell in table.header.iter_mut().chain(table.rows.iter_mut().flatten()) {
                    plain_math(cell, &mut done);
                }
                blocks.push(Block::Table(table));
            }
            block => blocks.push(block),
        }
    }
    document.blocks = blocks;
    // All the pictures that can be are standard ones now.
    let pictures = switch_pictures(document, PictureSyntax::SharePoint);
    (done.pictures, done.left) = (pictures.changed, pictures.left);
    done
}

/// The same for Markdown `source`, leaving the rest of the text alone.
pub fn github_to_sharepoint_in_source(source: &str) -> (String, Converted) {
    let mut done = Converted::default();
    let text = rewrite(source, &mut done);
    let (text, pictures) = switch_pictures_in_source(&text, PictureSyntax::SharePoint);
    (done.pictures, done.left) = (pictures.changed, pictures.left);
    (text, done)
}

fn is_math(language: &str, code: &str) -> bool {
    language.eq_ignore_ascii_case("math") && !code.trim().is_empty() && !code.contains("$$")
}

/// The LaTeX of `` $`x`$ ``, from what is between the dollars, if `$x$` is the same equation.
/// (A dollar with a digit after it, `next`, would not end one.)
fn code_math(literal: &str, next: Option<char>) -> Option<&str> {
    let latex = literal.strip_prefix('`')?.strip_suffix('`')?.trim();
    let same = !latex.is_empty()
        && !latex.contains(['`', '$', '\n'])
        && !next.is_some_and(|next| next.is_ascii_digit());
    same.then_some(latex)
}

fn plain_math(inlines: &mut [Inline], done: &mut Converted) {
    for index in 0..inlines.len() {
        let next = inlines.get(index + 1).and_then(|next| next.text.chars().next());
        let inline = &mut inlines[index];
        if inline.style.math
            && let Some(latex) = code_math(&inline.text, next).map(str::to_string)
        {
            inline.text = latex;
            done.equations += 1;
        }
    }
}

/// Writes the `<img>`s of a paragraph that only has pictures as standard ones.
fn picture_line(inlines: &mut [Inline], done: &mut Converted) {
    let only = inlines.iter().all(|inline| {
        inline.link.is_none()
            && if inline.style.raw {
                inline.text.starts_with("![") || html_pictures(&inline.text).is_some()
            } else {
                inline.text.trim().is_empty()
            }
    });
    if !only {
        return;
    }
    for inline in inlines.iter_mut().filter(|inline| inline.style.raw) {
        if let Some(pictures) = html_pictures(&inline.text) {
            done.html_pictures += pictures.len();
            inline.text = pictures.iter().map(media_to_markdown).collect::<Vec<_>>().join(" ");
        }
    }
}

/// Writes the `<img>`s in `source` that stand alone as standard pictures, and its equations as
/// SharePoint does. The pictures are counted only as HTML.
fn rewrite(source: &str, done: &mut Converted) -> String {
    // SharePoint's own pictures are blocks that the parser does not know.
    let masked: Vec<&str> = media_lines(source)
        .into_iter()
        .map(|(line, is_picture)| if is_picture { "" } else { line })
        .collect();
    let arena = Arena::new();
    let masked = masked.join("\n");
    let root = parse_document(&arena, &masked, &page_options());
    let mut lines: Vec<String> = source.split('\n').map(str::to_string).collect();
    // Lines (first and last) to replace with others, and parts of a line with other text.
    let mut blocks: Vec<(usize, usize, Vec<String>)> = Vec::new();
    let mut spans: Vec<(usize, usize, usize, String)> = Vec::new();
    for node in root.descendants().filter(|node| !is_kept(node)) {
        let data = node.data();
        let (start, end) = (data.sourcepos.start, data.sourcepos.end);
        let (first, last) = (start.line.saturating_sub(1), end.line.saturating_sub(1));
        // What is before it on its line, if that is only space (not a list's or quote's mark).
        let indent = lines.get(first).and_then(|line| {
            let before = line.get(..start.column.saturating_sub(1))?;
            before.trim().is_empty().then(|| {
                line[..line.len() - line.trim_start().len()].to_string()
            })
        });
        match &data.value {
            NodeValue::CodeBlock(code)
                if code.fenced
                    && code.closed
                    && is_math(code.info.split_whitespace().next().unwrap_or_default(), &code.literal) =>
            {
                if let Some(indent) = indent
                    && last < lines.len()
                {
                    let mut written = vec![format!("{indent}$$")];
                    written.extend_from_slice(&lines[first + 1..last]);
                    written.push(format!("{indent}$$"));
                    blocks.push((first, last, written));
                    done.equations += 1;
                }
            }
            NodeValue::HtmlBlock(html) => {
                if let (Some(indent), Some(pictures)) = (indent, html_pictures(&html.literal)) {
                    let last = first + html.literal.trim_end().lines().count().saturating_sub(1);
                    done.html_pictures += pictures.len();
                    blocks.push((first, last, picture_lines(&indent, &pictures)));
                }
            }
            NodeValue::Paragraph => {
                let mut html = 0;
                let mut pictures = Vec::new();
                let only = node.children().all(|child| match &child.data().value {
                    NodeValue::HtmlInline(tag) => html_pictures(tag).is_some_and(|found| {
                        html += found.len();
                        pictures.extend(found);
                        true
                    }),
                    NodeValue::Image(image) => {
                        let alt = super::parse::plain_text(child);
                        pictures.push(standard_media(&alt, &image.url, &image.title));
                        true
                    }
                    NodeValue::SoftBreak | NodeValue::LineBreak => true,
                    NodeValue::Text(text) => text.trim().is_empty(),
                    _ => false,
                });
                if let Some(indent) = indent
                    && only
                    && html > 0
                {
                    done.html_pictures += html;
                    blocks.push((first, last, picture_lines(&indent, &pictures)));
                }
            }
            NodeValue::Math(math) if !math.display_math && first == last => {
                let Some(line) = lines.get(first) else { continue };
                let (from, to) = (start.column.saturating_sub(1), end.column);
                let next = line.get(to..).and_then(|rest| rest.chars().next());
                if line.get(from..to) == Some(&format!("${}$", math.literal))
                    && let Some(latex) = code_math(&math.literal, next)
                {
                    spans.push((first, from, to, format!("${latex}$")));
                    done.equations += 1;
                }
            }
            _ => {}
        }
    }
    // From the end, so that what is still to change stays where it was found.
    spans.sort_by_key(|(line, from, _, _)| std::cmp::Reverse((*line, *from)));
    for (line, from, to, text) in spans {
        lines[line].replace_range(from..to, &text);
    }
    blocks.sort_by_key(|(first, _, _)| std::cmp::Reverse(*first));
    for (first, last, mut written) in blocks {
        // Apart from the text around it, which it may have been close to.
        if lines.get(last + 1).is_some_and(|line| !line.trim().is_empty()) {
            written.push(String::new());
        }
        if first > 0 && !lines[first - 1].trim().is_empty() {
            written.insert(0, String::new());
        }
        lines.splice(first..=last.min(lines.len() - 1), written);
    }
    lines.join("\n")
}

/// Whether `node` is in an alert or a footnote, which stay as written.
fn is_kept<'a>(node: &Node<'a>) -> bool {
    node.ancestors().any(|above| {
        matches!(
            above.data().value,
            NodeValue::Alert(_) | NodeValue::FootnoteDefinition(_)
        )
    })
}

fn picture_lines(indent: &str, pictures: &[Media]) -> Vec<String> {
    let write = |picture: &Media| {
        let (alt, source) = (picture.alt_text(), picture.source());
        format!("{indent}{}", standard_image(alt, source, picture.get("title")))
    };
    pictures.iter().map(write).collect()
}

/// The pictures in `html`, if it is only `<img>` tags.
fn html_pictures(html: &str) -> Option<Vec<Media>> {
    let mut pictures = Vec::new();
    let mut rest = html.trim();
    while !rest.is_empty() {
        let name = rest.get(..4)?;
        rest = &rest[4..];
        if !name.eq_ignore_ascii_case("<img") || !rest.starts_with([' ', '\t', '\n', '/', '>']) {
            return None;
        }
        let (mut source, mut alt, mut title) = (String::new(), String::new(), String::new());
        loop {
            rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == '/');
            if let Some(after) = rest.strip_prefix('>') {
                rest = after.trim_start();
                break;
            }
            let end = rest.find(|c: char| c.is_whitespace() || "=/>".contains(c))?;
            if end == 0 {
                return None;
            }
            let name = rest[..end].to_ascii_lowercase();
            rest = rest[end..].trim_start();
            let mut value = "";
            if let Some(after) = rest.strip_prefix('=') {
                let after = after.trim_start();
                let quote = after.chars().next().filter(|c| matches!(c, '"' | '\''));
                if let Some(quote) = quote {
                    let (inside, after) = after[1..].split_once(quote)?;
                    (value, rest) = (inside, after);
                } else {
                    let end = after.find(|c: char| c.is_whitespace() || c == '>')?;
                    (value, rest) = after.split_at(end);
                }
            }
            let value = unescaped(value);
            match name.as_str() {
                "src" => source = value,
                "alt" => alt = value,
                "title" => title = value,
                _ => {}
            }
        }
        if source.is_empty() {
            return None;
        }
        pictures.push(standard_media(&alt, &source, &title));
    }
    (!pictures.is_empty()).then_some(pictures)
}

/// An attribute's value, with the characters HTML has to escape as they are.
fn unescaped(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
mod tests {
    use super::super::{parse, serialize};
    use super::*;

    const KB: &str = ":::image type=\"content\" source=\"a.png\" alt-text=\"A dog\":::";

    /// Both ways of changing a page (its text, and the visual editor's document) agree.
    fn convert(source: &str) -> (String, Converted) {
        let (text, in_source) = github_to_sharepoint_in_source(source);
        let mut document = parse(source);
        let in_document = github_to_sharepoint(&mut document);
        assert_eq!(in_document, in_source, "{source}");
        assert_eq!(serialize(&document), serialize(&parse(&text)), "{source}");
        (text, in_source)
    }

    #[test]
    fn alerts_and_footnotes_stay_as_written() {
        for page in [
            "> [!IMPORTANT]\n> **Disclaimer:** Made with AI.\n",
            "> [!note]\n>\n> One\n>\n> - Two\n\nAfter\n",
            "> [!WARNING]\n> Long\nlazy line\n",
            "> [!TIP]\n> ![A](a.png) $`x`$\n>\n> ```math\n> x\n> ```\n",
            "- Item\n\n  > [!CAUTION]\n  > Hot\n",
            "Text[^1] and[^long-name].\n\n[^1]: One\n[^long-name]: Two\n    more\n\n    Another paragraph.\n\nAfter\n",
            "Text[^1]\n\n[^1]: ![A](a.png) $`x`$\n\n[^unused]: Nobody points here\n",
        ] {
            assert_eq!(serialize(&parse(page)), page);
            // A picture in one is counted as left.
            let (text, done) = convert(page);
            assert_eq!(text, page);
            assert_eq!(done, Converted { left: page.matches("![A]").count(), ..Converted::default() });
        }
    }

    #[test]
    fn text_that_only_looks_like_github_stays_text() {
        for page in ["> \\[!NOTE\\] text\n", "No such note \\[^1\\]\n"] {
            let document = parse(page);
            assert!(matches!(document.blocks[0], Block::Paragraph(_)));
            assert_eq!(serialize(&document), page);
            assert!(!github_markdown(&document).is_github());
        }
    }

    #[test]
    fn what_a_page_has_is_found() {
        let page = "> [!NOTE]\n> A\n\n> [!TIP]\n> B\n\nT[^1] $`x`$\n\n[^1]: N\n\n![A](a.png)\n\n<img src=\"b.png\">\n";
        let found = github_markdown(&parse(page));
        assert_eq!(
            found,
            GitHubMarkdown {
                convertible: Converted { pictures: 2, html_pictures: 1, equations: 1, left: 0 },
                alerts: 2,
                footnotes: 1,
            }
        );
        assert!(found.is_github());
        // Any program writes these.
        assert!(!github_markdown(&parse("# A\n\n![A](a.png)\n\n$x$\n")).is_github());
    }

    #[test]
    fn html_pictures_change() {
        let one = Converted { pictures: 1, html_pictures: 1, equations: 0, left: 0 };
        for html in [
            "<img src=\"a.png\" alt=\"A dog\">",
            "<IMG width=300 alt='A dog' src=a.png />",
            "<img\n  src=\"a.png\"\n  alt=\"A dog\">",
        ] {
            assert_eq!(convert(&format!("# T\n\n{html}\n\nText\n")), (format!("# T\n\n{KB}\n\nText\n"), one));
        }
        let (text, done) = convert("<img src=\"a.png\" alt=\"A dog\"> <img src=\"a.png\" alt=\"A dog\">\n");
        assert_eq!(text, format!("{KB}\n\n{KB}\n"));
        assert_eq!(done.html_pictures, 2);
        let (text, _) = convert("<img src=\"a?x=1&amp;y=2\" alt=\"5 &lt; 6\">\n");
        assert_eq!(text, ":::image type=\"content\" source=\"a?x=1&y=2\" alt-text=\"5 < 6\":::\n");
    }

    #[test]
    fn other_html_is_left() {
        for page in [
            "<p align=\"center\">\n  <img src=\"a.png\">\n</p>\n",
            "See <img src=\"a.png\"> here\n",
            "<img alt=\"no address\">\n",
            "<image src=\"a.png\">\n",
            "```html\n<img src=\"a.png\">\n```\n",
            "<details>\n<summary>More</summary>\n\nText\n\n</details>\n",
        ] {
            assert_eq!(convert(page), (page.to_string(), Converted::default()));
        }
    }

    #[test]
    fn equations_change() {
        let (text, done) = convert("Say $`a_1 + b`$ and $`c`$, é $`d`$.\n\n```math\nx^2\n\ny\n```\n");
        assert_eq!(text, "Say $a_1 + b$ and $c$, é $d$.\n\n$$\nx^2\n\ny\n$$\n");
        assert_eq!(done.equations, 4);
        let (text, _) = convert("Above\n```math\nx\n```\nBelow\n");
        assert_eq!(text, "Above\n\n$$\nx\n$$\n\nBelow\n");
        // In a list kept as written.
        let (text, _) = convert("- Item\n\n  ```math\n  x\n  ```\n");
        assert_eq!(text, "- Item\n\n  $$\n  x\n  $$\n");
        // `$x$5` would not be an equation.
        assert_eq!(convert("A $`x`$5\n").1.equations, 0);
    }
}
