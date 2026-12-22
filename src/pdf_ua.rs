//! Makes a PDF printed by WebView2 meet PDF/UA-1, as far as the printer leaves it short.
//!
//! Chromium tags the PDF (see `app::pdf`), but with some structure types of PDF 2.0, such as
//! Strong and Em, in a file that says it is PDF 1.4. PDF/UA-1 is built on PDF 1.7, where those
//! types are not standard, so each must be mapped to one that is (a role map). The file also has
//! no XMP metadata, which PDF/UA-1 asks for, with the document's title and a PDF/UA identifier,
//! its links have no description (Contents) for assistive technology, and its figures have no
//! bounding box.
//!
//! The changes are an incremental update: new versions of the catalog, the structure tree's
//! root and the links, and the metadata, are added to the end of the file, and the rest is left
//! as it was.

use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The standard structure types of PDF 1.7 (ISO 32000-1, 14.8.4).
const STANDARD: &[&str] = &[
    "Document", "Part", "Art", "Sect", "Div", "BlockQuote", "Caption", "TOC", "TOCI", "Index",
    "NonStruct", "Private", "P", "H", "H1", "H2", "H3", "H4", "H5", "H6", "L", "LI", "Lbl",
    "LBody", "Table", "TR", "TH", "TD", "THead", "TBody", "TFoot", "Span", "Quote", "Note",
    "Reference", "BibEntry", "Code", "Link", "Annot", "Ruby", "RB", "RT", "RP", "Warichu", "WT",
    "WP", "Figure", "Formula", "Form",
];

/// The standard type that stands for a type PDF 1.7 does not have.
fn standard_for(kind: &str) -> &'static str {
    match kind {
        "Title" => "P",
        "Aside" | "DocumentFragment" => "Div",
        "FENote" => "Note",
        // Strong, Em, Sub and any other.
        _ => "Span",
    }
}

/// `pdf` with what PDF/UA-1 asks for added; `title` is the document's title, and `links` the
/// text of its links by address (see `link_texts`). A PDF that is not tagged, or already has all
/// of it, is given back as it was.
pub fn finish(pdf: &[u8], title: &str, links: &HashMap<String, String>) -> Result<Vec<u8>, String> {
    let file = File::read(pdf)?;
    // Then the latest table might not have the objects that are changed.
    if contains(&file.trailer, b"/Prev") || contains(&file.trailer, b"/XRefStm") {
        return Err("it has been updated since it was printed".into());
    }
    let catalog = file.object(file.root)?;
    let Some(tree) = reference(catalog, b"/StructTreeRoot") else {
        return Ok(pdf.to_vec());
    };
    let root = file.object(tree)?;
    let role_map = role_map(&structure_types(pdf));
    let add_roles = !contains(root, b"/RoleMap") && !role_map.is_empty();
    let add_metadata = !contains(catalog, b"/Metadata");

    // Each link is described, as PDF/UA-1 asks (Contents).
    let mut changed = BTreeMap::new();
    for &number in file.offsets.keys() {
        let Ok(annotation) = file.object(number) else {
            continue;
        };
        if name_after(annotation, b"/Subtype").as_deref() != Some("Link")
            || find_key(annotation, b"/Contents").is_some()
        {
            continue;
        }
        let description = match literal_after(annotation, b"/URI") {
            // Chromium may add a slash to an address.
            Some(address) => links
                .get(&address)
                .or_else(|| links.get(address.strip_suffix('/')?))
                .cloned()
                .unwrap_or(address),
            None => "A link to another part of this document".to_string(),
        };
        let entry = format!("\n/Contents {}", text_string(&description));
        changed.insert(number, with_entries(annotation, &entry)?);
    }

    let metadata = file.size;
    let (bodies, size) = list_bodies(&file, file.size + u32::from(add_metadata));
    changed.extend(bodies);
    let boxes = figure_boxes(&file, &changed);
    changed.extend(boxes);

    if !add_roles && !add_metadata && changed.is_empty() {
        return Ok(pdf.to_vec());
    }
    if add_roles {
        let entries: String = role_map
            .iter()
            .map(|(kind, standard)| format!("/{kind} /{standard}\n"))
            .collect();
        changed.insert(tree, with_entries(root, &format!("\n/RoleMap <<\n{entries}>>"))?);
    }
    if add_metadata {
        let mut entries = format!("\n/Metadata {metadata} 0 R");
        // PDF/UA-1 is built on PDF 1.7; the header says 1.4, and an update cannot change it.
        if !contains(catalog, b"/Version") {
            entries += "\n/Version /1.7";
        }
        changed.insert(file.root, with_entries(catalog, &entries)?);
        let xmp = xmp(title);
        let mut stream = format!(
            "<</Type /Metadata\n/Subtype /XML\n/Length {}>>\nstream\n",
            xmp.len()
        )
        .into_bytes();
        stream.extend_from_slice(xmp.as_bytes());
        stream.extend_from_slice(b"\nendstream");
        changed.insert(metadata, stream);
    }

    let mut out = pdf.to_vec();
    if !out.ends_with(b"\n") {
        out.push(b'\n');
    }
    let mut offsets = Vec::new();
    for (number, body) in &changed {
        offsets.push((*number, out.len()));
        out.extend_from_slice(format!("{number} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(b"xref\n");
    for (number, offset) in offsets {
        out.extend_from_slice(format!("{number} 1\n{offset:010} 00000 n \n").as_bytes());
    }
    let mut trailer = format!("trailer\n<</Size {size}\n/Root {} 0 R\n", file.root);
    if let Some(info) = reference(&file.trailer, b"/Info") {
        trailer += &format!("/Info {info} 0 R\n");
    }
    if let Some(id) = array(&file.trailer, b"/ID") {
        trailer += &format!("/ID {}\n", String::from_utf8_lossy(id));
    }
    trailer += &format!("/Prev {}>>\nstartxref\n{xref}\n%%EOF\n", file.xref);
    out.extend_from_slice(trailer.as_bytes());
    Ok(out)
}

/// A list item's content, besides its label, belongs in exactly one LBody (PAC's quality check
/// "formal correctness of LI elements"), but Chromium puts it in the LI itself: `LI [Lbl P]`.
/// Each such LI is given an LBody, numbered from `next`, that holds its other kids: `LI [Lbl
/// LBody [P]]`. Only an LI whose kids are all elements is changed, since content of its own would
/// mean changing the parent tree too. Gives the objects changed and added, and the number after
/// the last one added.
fn list_bodies(file: &File, mut next: u32) -> (BTreeMap<u32, Vec<u8>>, u32) {
    let mut changed = BTreeMap::new();
    let mut numbers: Vec<u32> = file.offsets.keys().copied().collect();
    numbers.sort_unstable();
    let kind = |number: u32| {
        file.object(number)
            .ok()
            .filter(|element| contains(element, b"/Type /StructElem"))
            .and_then(|element| name_after(element, b"/S"))
    };
    for item in numbers {
        if kind(item).as_deref() != Some("LI") {
            continue;
        }
        let Ok(element) = file.object(item) else { continue };
        let Some(kids) = kid_references(element) else { continue };
        let kinds: Vec<Option<String>> = kids.iter().map(|&kid| kind(kid)).collect();
        // Already right, or not elements this can read.
        if kinds.iter().any(|kind| kind.as_deref() == Some("LBody") || kind.is_none()) {
            continue;
        }
        let (labels, content): (Vec<(u32, &Option<String>)>, Vec<_>) = kids
            .iter()
            .copied()
            .zip(&kinds)
            .partition(|(_, kind)| kind.as_deref() == Some("Lbl"));
        if content.is_empty() {
            continue;
        }
        let body = next;
        let moved: Option<Vec<(u32, Vec<u8>)>> = content
            .iter()
            .map(|&(kid, _)| Some((kid, with_reference(file.object(kid).ok()?, b"/P", body)?)))
            .collect();
        let refs = |list: &[(u32, &Option<String>)]| {
            list.iter().map(|(kid, _)| format!("{kid} 0 R")).collect::<Vec<_>>().join(" ")
        };
        let item_kids = format!("[{}]", (refs(&labels) + &format!(" {body} 0 R")).trim_start());
        let (Some(moved), Some(new_item)) = (moved, with_kids(element, &item_kids)) else {
            continue;
        };
        changed.extend(moved);
        changed.insert(item, new_item);
        changed.insert(
            body,
            format!(
                "<</Type /StructElem\n/S /LBody\n/P {item} 0 R\n/K [{}]>>",
                refs(&content)
            )
            .into_bytes(),
        );
        next += 1;
    }
    (changed, next)
}

/// Each Figure is given its bounding box, which PDF/UA-1 asks for (PAC: "Figure element on a
/// single page with no bounding box"), and Chromium does not write: a Layout attribute, BBox,
/// around where its content is drawn on its page. `changed` has the objects changed already,
/// which are changed from. Only a Figure on one page (`/Pg`) whose content is marked-content
/// numbers there, with no attributes yet, is given one, and its Placement (`stands_in_text`).
/// Gives the objects changed.
fn figure_boxes(file: &File, changed: &BTreeMap<u32, Vec<u8>>) -> BTreeMap<u32, Vec<u8>> {
    let mut boxes = BTreeMap::new();
    let mut contents: HashMap<u32, Option<Vec<u8>>> = HashMap::new();
    let mut numbers: Vec<u32> = file.offsets.keys().copied().collect();
    numbers.sort_unstable();
    for number in numbers {
        let element = match changed.get(&number) {
            Some(element) => element.as_slice(),
            None => match file.object(number) {
                Ok(element) => element,
                Err(_) => continue,
            },
        };
        if !contains(element, b"/Type /StructElem")
            || name_after(element, b"/S").as_deref() != Some("Figure")
            || find_key(element, b"/A").is_some()
        {
            continue;
        }
        let (Some(page), Some(marks)) = (reference(element, b"/Pg"), marked_ids(element)) else {
            continue;
        };
        let content = contents.entry(page).or_insert_with(|| page_content(file, page));
        let Some(content) = content.as_deref() else { continue };
        let Some([left, bottom, right, top]) = content_box(file, page, content, &marks) else {
            continue;
        };
        let placement = if stands_in_text(file, changed, element) { "" } else { "\n/Placement /Block" };
        let entry = format!(
            "\n/A <</O /Layout{placement}\n/BBox [{} {} {} {}]>>",
            decimal(left),
            decimal(bottom),
            decimal(right),
            decimal(top)
        );
        if let Ok(element) = with_entries(element, &entry) {
            boxes.insert(number, element);
        }
    }
    boxes
}

/// Whether `element`'s parent is text it stands in: a paragraph, a heading, a label or an inline
/// element. A Figure is placed Inline unless its Layout attribute says otherwise, and PAC flags an
/// inline Figure among blocks ("Possibly inappropriate use of a Figure structure element"), so one
/// that is not in text is given the Placement Block.
fn stands_in_text(file: &File, changed: &BTreeMap<u32, Vec<u8>>, element: &[u8]) -> bool {
    const IN_TEXT: &[&str] = &[
        "P", "H", "H1", "H2", "H3", "H4", "H5", "H6", "Lbl", "Span", "Quote", "Note", "Reference",
        "BibEntry", "Code", "Link", "Annot", "Ruby", "RB", "RT", "RP", "Warichu", "WT", "WP",
    ];
    let Some(parent) = reference(element, b"/P") else { return false };
    let parent = match changed.get(&parent) {
        Some(parent) => parent.as_slice(),
        None => match file.object(parent) {
            Ok(parent) => parent,
            Err(_) => return false,
        },
    };
    let Some(kind) = name_after(parent, b"/S") else { return false };
    let kind = if STANDARD.contains(&kind.as_str()) { kind.as_str() } else { standard_for(&kind) };
    IN_TEXT.contains(&kind)
}

/// A number as a PDF writes it: two places at most, and no trailing zeros.
fn decimal(value: f64) -> String {
    let text = format!("{value:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

/// The marked-content numbers a structure element's `/K` names, when it names nothing else (a
/// number, or an array of them).
fn marked_ids(element: &[u8]) -> Option<BTreeSet<u64>> {
    let at = find_key(element, b"/K")?;
    let value = trim_start(&element[at + 2..]);
    let list = match value.strip_prefix(b"[") {
        Some(inside) => &inside[..find(inside, b"]")?],
        None => &value[..value.iter().position(|&b| is_delimiter(b)).unwrap_or(value.len())],
    };
    let mut marks = BTreeSet::new();
    for word in list.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty()) {
        marks.insert(std::str::from_utf8(word).ok()?.parse().ok()?);
    }
    (!marks.is_empty()).then_some(marks)
}

/// A page's content: its content streams, decoded, one after another.
fn page_content(file: &File, page: u32) -> Option<Vec<u8>> {
    let dictionary = file.object(page).ok()?;
    let streams = match reference(dictionary, b"/Contents") {
        Some(stream) => vec![stream],
        None => {
            let list = array(dictionary, b"/Contents")?;
            let mut streams = Vec::new();
            let mut rest = &list[1..list.len() - 1];
            while !trim_start(rest).is_empty() {
                let length = reference_length(trim_start(rest))?;
                streams.push(u32::try_from(number(rest)?.0).ok()?);
                rest = &trim_start(rest)[length..];
            }
            streams
        }
    };
    let mut content = Vec::new();
    for stream in streams {
        content.extend(file.decoded(stream)?);
        content.push(b'\n');
    }
    Some(content)
}

/// The box, `[left bottom right top]` on the page, around what the marked content numbered in
/// `marks` draws: its paths, and its pictures and forms (XObjects, by the page's resources).
/// None if it draws nothing that has a place.
fn content_box(file: &File, page: u32, content: &[u8], marks: &BTreeSet<u64>) -> Option<[f64; 4]> {
    const IDENTITY: [f64; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut bounds: Option<[f64; 4]> = None;
    let mut matrix = IDENTITY;
    let mut saved = Vec::new();
    // For each marked-content sequence open, whether it is one of `marks` or inside one.
    let mut open: Vec<bool> = Vec::new();
    let mut operands: Vec<Option<f64>> = Vec::new();
    let mut names: Vec<Vec<u8>> = Vec::new();
    let mut mark: Option<u64> = None;
    let add = |bounds: &mut Option<[f64; 4]>, matrix: &[f64; 6], x: f64, y: f64| {
        let (x, y) = (
            matrix[0] * x + matrix[2] * y + matrix[4],
            matrix[1] * x + matrix[3] * y + matrix[5],
        );
        *bounds = Some(match *bounds {
            None => [x, y, x, y],
            Some([l, b, r, t]) => [l.min(x), b.min(y), r.max(x), t.max(y)],
        });
    };
    let mut tokens = Tokens { text: content };
    while let Some(token) = tokens.next() {
        let inside = open.last().copied().unwrap_or(false);
        let last = |count: usize| -> Option<Vec<f64>> {
            let start = operands.len().checked_sub(count)?;
            operands[start..].iter().copied().collect()
        };
        match token {
            Token::Number(value) => {
                operands.push(Some(value));
                continue;
            }
            Token::Name(name) => {
                names.push(name.to_vec());
                operands.push(None);
                continue;
            }
            Token::Dictionary(dictionary) => {
                mark = number_after(dictionary, b"/MCID");
                operands.push(None);
                continue;
            }
            Token::Other => {
                operands.push(None);
                continue;
            }
            Token::Operator(operator) => match operator {
                b"q" => saved.push(matrix),
                b"Q" => matrix = saved.pop().unwrap_or(IDENTITY),
                b"cm" => {
                    if let Some(m) = last(6) {
                        matrix = [
                            m[0] * matrix[0] + m[1] * matrix[2],
                            m[0] * matrix[1] + m[1] * matrix[3],
                            m[2] * matrix[0] + m[3] * matrix[2],
                            m[2] * matrix[1] + m[3] * matrix[3],
                            m[4] * matrix[0] + m[5] * matrix[2] + matrix[4],
                            m[4] * matrix[1] + m[5] * matrix[3] + matrix[5],
                        ];
                    }
                }
                b"BDC" => open.push(inside || mark.is_some_and(|mark| marks.contains(&mark))),
                b"BMC" => open.push(inside),
                b"EMC" => {
                    open.pop();
                }
                b"m" | b"l" if inside => {
                    if let Some(p) = last(2) {
                        add(&mut bounds, &matrix, p[0], p[1]);
                    }
                }
                b"c" if inside => {
                    if let Some(p) = last(6) {
                        for point in p.chunks(2) {
                            add(&mut bounds, &matrix, point[0], point[1]);
                        }
                    }
                }
                b"v" | b"y" if inside => {
                    if let Some(p) = last(4) {
                        for point in p.chunks(2) {
                            add(&mut bounds, &matrix, point[0], point[1]);
                        }
                    }
                }
                b"re" if inside => {
                    if let Some(p) = last(4) {
                        for (x, y) in [(0.0, 0.0), (p[2], 0.0), (0.0, p[3]), (p[2], p[3])] {
                            add(&mut bounds, &matrix, p[0] + x, p[1] + y);
                        }
                    }
                }
                b"Do" if inside => {
                    if let Some([l, b, r, t]) =
                        names.last().and_then(|name| xobject_box(file, page, name))
                    {
                        for (x, y) in [(l, b), (r, b), (l, t), (r, t)] {
                            add(&mut bounds, &matrix, x, y);
                        }
                    }
                }
                b"BI" => tokens.skip_inline_image(),
                _ => {}
            },
        }
        operands.clear();
        names.clear();
        mark = None;
    }
    bounds.filter(|[l, b, r, t]| r > l && t > b)
}

/// Where an XObject draws in its own space: a picture is the unit square; a form, its BBox
/// through its Matrix.
fn xobject_box(file: &File, page: u32, name: &[u8]) -> Option<[f64; 4]> {
    let dictionary = file.object(page).ok()?;
    let resources = match reference(dictionary, b"/Resources") {
        Some(resources) => file.object(resources).ok()?,
        None => dictionary,
    };
    let key = [b"/".as_slice(), name].concat();
    let object = reference(resources, &key)?;
    let (xobject, _) = file.stream(object)?;
    if name_after(xobject, b"/Subtype").as_deref() == Some("Image") {
        return Some([0.0, 0.0, 1.0, 1.0]);
    }
    let bbox = numbers(array(xobject, b"/BBox")?);
    let [l, b, r, t] = <[f64; 4]>::try_from(bbox).ok()?;
    let m = match array(xobject, b"/Matrix").map(numbers) {
        Some(m) if m.len() == 6 => m,
        _ => return Some([l, b, r, t]),
    };
    let corners = [(l, b), (r, b), (l, t), (r, t)]
        .map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]));
    let xs = corners.map(|(x, _)| x);
    let ys = corners.map(|(_, y)| y);
    let min = |values: [f64; 4]| values.into_iter().fold(f64::INFINITY, f64::min);
    let max = |values: [f64; 4]| values.into_iter().fold(f64::NEG_INFINITY, f64::max);
    Some([min(xs), min(ys), max(xs), max(ys)])
}

/// The numbers in an array, `[` to `]`.
fn numbers(list: &[u8]) -> Vec<f64> {
    list.strip_prefix(b"[")
        .and_then(|inside| inside.strip_suffix(b"]"))
        .unwrap_or(list)
        .split(u8::is_ascii_whitespace)
        .filter_map(|word| std::str::from_utf8(word).ok()?.parse().ok())
        .collect()
}

/// A token of a content stream.
enum Token<'a> {
    Number(f64),
    Name(&'a [u8]),
    /// A dictionary, `<<` to `>>`, as written.
    Dictionary(&'a [u8]),
    Operator(&'a [u8]),
    /// A string or an array's brackets.
    Other,
}

/// The tokens of a content stream, in order.
struct Tokens<'a> {
    text: &'a [u8],
}

impl<'a> Tokens<'a> {
    fn next(&mut self) -> Option<Token<'a>> {
        loop {
            self.text = trim_start(self.text);
            // A comment, to the end of its line.
            if self.text.first() == Some(&b'%') {
                let end = self.text.iter().position(|&b| b == b'\n' || b == b'\r');
                self.text = &self.text[end.unwrap_or(self.text.len())..];
                continue;
            }
            break;
        }
        let text = self.text;
        let first = *text.first()?;
        let (token, length) = match first {
            b'/' => {
                let end = 1 + text[1..].iter().position(|&b| is_delimiter(b)).unwrap_or(text.len() - 1);
                (Token::Name(&text[1..end]), end)
            }
            b'(' => {
                let (mut depth, mut at) = (0usize, 1);
                while at < text.len() {
                    match text[at] {
                        b'\\' => at += 1,
                        b'(' => depth += 1,
                        b')' if depth == 0 => break,
                        b')' => depth -= 1,
                        _ => {}
                    }
                    at += 1;
                }
                (Token::Other, (at + 1).min(text.len()))
            }
            b'<' if text.get(1) == Some(&b'<') => {
                let (mut depth, mut at) = (0usize, 0);
                let mut end = text.len();
                while at + 1 < text.len() {
                    if &text[at..at + 2] == b"<<" {
                        depth += 1;
                        at += 2;
                    } else if &text[at..at + 2] == b">>" {
                        depth -= 1;
                        at += 2;
                        if depth == 0 {
                            end = at;
                            break;
                        }
                    } else {
                        at += 1;
                    }
                }
                (Token::Dictionary(&text[..end]), end)
            }
            b'<' => {
                let end = find(text, b">").map_or(text.len(), |end| end + 1);
                (Token::Other, end)
            }
            b'[' | b']' | b'{' | b'}' | b'>' | b')' => (Token::Other, 1),
            _ => {
                let end = text.iter().position(|&b| is_delimiter(b)).unwrap_or(text.len()).max(1);
                let word = &text[..end];
                let token = match std::str::from_utf8(word).ok().and_then(|word| word.parse().ok()) {
                    Some(value) if !word.iter().any(u8::is_ascii_alphabetic) => Token::Number(value),
                    _ => Token::Operator(word),
                };
                (token, end)
            }
        };
        self.text = &text[length..];
        Some(token)
    }

    /// Past an inline image's data, after `BI`: its `ID`, the data, and `EI`.
    fn skip_inline_image(&mut self) {
        let Some(data) = find(self.text, b"ID") else {
            self.text = &[];
            return;
        };
        let mut at = data + 2;
        while let Some(found) = find(&self.text[at..], b"EI") {
            let end = at + found;
            let before = self.text[end - 1];
            let after = self.text.get(end + 2).copied();
            if before.is_ascii_whitespace() && after.is_none_or(is_delimiter) {
                self.text = &self.text[end + 2..];
                return;
            }
            at = end + 2;
        }
        self.text = &[];
    }
}

/// The elements a structure element's `/K` names, when it names only elements (`n 0 R`, alone
/// or in an array).
fn kid_references(element: &[u8]) -> Option<Vec<u32>> {
    let at = find_key(element, b"/K")?;
    let value = trim_start(&element[at + 2..]);
    let mut rest = match value.strip_prefix(b"[") {
        Some(inside) => &inside[..find(inside, b"]")?],
        None => &value[..reference_length(value)?],
    };
    let mut kids = Vec::new();
    while !trim_start(rest).is_empty() {
        let length = reference_length(trim_start(rest))?;
        let (kid, _) = number(rest)?;
        kids.push(u32::try_from(kid).ok()?);
        rest = &trim_start(rest)[length..];
    }
    Some(kids)
}

/// The length of the reference, `n g R`, that `text` starts with.
fn reference_length(text: &[u8]) -> Option<usize> {
    let (_, after) = number(text)?;
    let (_, after) = number(after)?;
    let after = trim_start(after);
    if !after.starts_with(b"R") || after.get(1).is_some_and(|&b| !is_delimiter(b)) {
        return None;
    }
    Some(text.len() - after.len() + 1)
}

/// The dictionary with the reference that follows the key `key` changed to object `object`. A
/// key's name can be a value too, as in `/S /P`: the one followed by a reference is the key.
fn with_reference(dictionary: &[u8], key: &[u8], object: u32) -> Option<Vec<u8>> {
    let mut from = 0;
    loop {
        let at = from + find_key(&dictionary[from..], key)?;
        from = at + key.len();
        if let Some(length) = reference_length(&dictionary[from..]) {
            let mut out = dictionary[..from].to_vec();
            out.extend_from_slice(format!(" {object} 0 R").as_bytes());
            out.extend_from_slice(&dictionary[from + length..]);
            return Some(out);
        }
    }
}

/// The structure element with its `/K` changed to `kids`.
fn with_kids(element: &[u8], kids: &str) -> Option<Vec<u8>> {
    let from = find_key(element, b"/K")? + 2;
    let value = trim_start(&element[from..]);
    let length = match value.strip_prefix(b"[") {
        Some(inside) => find(inside, b"]")? + 2,
        None => reference_length(value)?,
    };
    let end = element.len() - value.len() + length;
    let mut out = element[..from].to_vec();
    out.extend_from_slice(format!(" {kids}").as_bytes());
    out.extend_from_slice(&element[end..]);
    Some(out)
}

/// What in a tagged PDF's structure PDF/UA checkers would reject and `finish` cannot mend, for
/// the user: a table, row group or row with content of its own besides its rows or cells, such
/// as lines the table draws (see the table rules in `assets/export.css`).
pub fn problems(pdf: &[u8]) -> Vec<String> {
    let mut tables = 0;
    let mut rest = pdf;
    while let Some(at) = find(rest, b"/Type /StructElem") {
        rest = &rest[at + 17..];
        let object = &rest[..find(rest, b"endobj").unwrap_or(rest.len())];
        let kind = name_after(object, b"/S").unwrap_or_default();
        if ["Table", "THead", "TBody", "TFoot", "TR"].contains(&kind.as_str())
            && has_own_content(object)
        {
            tables += 1;
        }
    }
    if tables == 0 {
        return Vec::new();
    }
    vec![format!(
        "Its tables may not pass PDF/UA and WCAG checks: content outside the cells was found in \
         {tables} {}.",
        if tables == 1 { "place" } else { "places" }
    )]
}

/// Whether a structure element's kids (`/K`) include content of its own, a marked-content
/// number or reference, rather than only other elements.
fn has_own_content(element: &[u8]) -> bool {
    let Some(at) = find_key(element, b"/K") else {
        return false;
    };
    let kids = trim_start(&element[at + 2..]);
    let kids = match kids.strip_prefix(b"[") {
        Some(inside) => &inside[..find(inside, b"]").unwrap_or(inside.len())],
        None => kids,
    };
    if contains(kids, b"/MCR") {
        return true;
    }
    // Numbers: `n g R` is another element, a number on its own is content.
    let mut rest = kids;
    while let Some((_, after)) = number(rest) {
        if let Some((_, after_generation)) = number(after)
            && trim_start(after_generation).starts_with(b"R")
        {
            rest = &trim_start(after_generation)[1..];
            continue;
        }
        return true;
    }
    false
}

/// What is needed of a PDF's cross-reference table and trailer.
struct File<'a> {
    pdf: &'a [u8],
    /// Where its table is.
    xref: usize,
    trailer: Vec<u8>,
    root: u32,
    size: u32,
    offsets: HashMap<u32, usize>,
}

impl<'a> File<'a> {
    fn read(pdf: &'a [u8]) -> Result<Self, String> {
        let unreadable = |what: &str| format!("its {what} could not be read");
        let start = rfind(pdf, b"startxref").ok_or_else(|| unreadable("end"))?;
        let xref = number(&pdf[start + 9..])
            .and_then(|(xref, _)| usize::try_from(xref).ok())
            .filter(|&xref| xref < start)
            .ok_or_else(|| unreadable("end"))?;
        // Only a table, as Chromium writes it: not a cross-reference stream.
        let mut rest = pdf[xref..]
            .strip_prefix(b"xref")
            .ok_or_else(|| unreadable("cross-reference table"))?;
        let mut offsets = HashMap::new();
        loop {
            rest = trim_start(rest);
            if rest.starts_with(b"trailer") {
                break;
            }
            let table = || unreadable("cross-reference table");
            let (first, after) = number(rest).ok_or_else(table)?;
            let (count, after) = number(after).ok_or_else(table)?;
            rest = trim_start(after);
            for index in 0..count {
                let entry = rest.get(..20).ok_or_else(table)?;
                let (offset, _) = number(entry).ok_or_else(table)?;
                if entry[17] == b'n' {
                    let offset = usize::try_from(offset).map_err(|_| table())?;
                    offsets.insert(u32::try_from(first + index).map_err(|_| table())?, offset);
                }
                rest = &rest[20..];
            }
        }
        let trailer = pdf
            .get(pdf.len() - rest.len() + 7..start)
            .ok_or_else(|| unreadable("trailer"))?
            .to_vec();
        let root = reference(&trailer, b"/Root").ok_or_else(|| unreadable("catalog"))?;
        let size = number_after(&trailer, b"/Size")
            .and_then(|size| u32::try_from(size).ok())
            .ok_or_else(|| unreadable("trailer"))?;
        Ok(File {
            pdf,
            xref,
            trailer,
            root,
            size,
            offsets,
        })
    }

    /// The text of an object that is a dictionary, from `<<` to `>>`.
    fn object(&self, number: u32) -> Result<&'a [u8], String> {
        let missing = || format!("object {number} could not be read");
        let start = *self.offsets.get(&number).ok_or_else(missing)?;
        let text = self.pdf.get(start..).ok_or_else(missing)?;
        let header = format!("{number} 0 obj");
        let body = trim_start(text.strip_prefix(header.as_bytes()).ok_or_else(missing)?);
        let end = find(body, b"endobj").ok_or_else(missing)?;
        let body = trim_end(&body[..end]);
        // A stream ends with endstream instead.
        if body.starts_with(b"<<") && body.ends_with(b">>") {
            Ok(body)
        } else {
            Err(missing())
        }
    }

    /// A stream object: its dictionary, and its data as written.
    fn stream(&self, number: u32) -> Option<(&'a [u8], &'a [u8])> {
        let start = *self.offsets.get(&number)?;
        let text = self.pdf.get(start..)?;
        let header = format!("{number} 0 obj");
        let body = trim_start(text.strip_prefix(header.as_bytes())?);
        let at = find(body, b"stream")?;
        let dictionary = trim_end(&body[..at]);
        if !(dictionary.starts_with(b"<<") && dictionary.ends_with(b">>")) {
            return None;
        }
        let rest = &body[at + 6..];
        let rest = rest.strip_prefix(b"\r\n").or_else(|| rest.strip_prefix(b"\n"))?;
        // Its length, unless that is another object; else up to endstream.
        let length = match reference(dictionary, b"/Length") {
            None => number_after(dictionary, b"/Length").and_then(|n| usize::try_from(n).ok()),
            Some(_) => None,
        };
        let data = match length.filter(|&length| length <= rest.len()) {
            Some(length) => &rest[..length],
            None => {
                let end = find(rest, b"endstream")?;
                let data = &rest[..end];
                let data = data.strip_suffix(b"\n").unwrap_or(data);
                data.strip_suffix(b"\r").unwrap_or(data)
            }
        };
        Some((dictionary, data))
    }

    /// A stream's data, decoded: as written, or inflated (FlateDecode). None for any other
    /// filter.
    fn decoded(&self, number: u32) -> Option<Vec<u8>> {
        use std::io::Read;
        let (dictionary, data) = self.stream(number)?;
        if find_key(dictionary, b"/DecodeParms").is_some() {
            return None;
        }
        match name_after(dictionary, b"/Filter").as_deref() {
            None if find_key(dictionary, b"/Filter").is_some() => None,
            None => Some(data.to_vec()),
            Some("FlateDecode") => {
                let mut out = Vec::new();
                flate2::read::ZlibDecoder::new(data).read_to_end(&mut out).ok()?;
                Some(out)
            }
            Some(_) => None,
        }
    }
}

/// The types of the structure elements in `pdf`.
fn structure_types(pdf: &[u8]) -> BTreeSet<String> {
    let mut kinds = BTreeSet::new();
    let mut rest = pdf;
    while let Some(at) = find(rest, b"/Type /StructElem") {
        rest = &rest[at + 17..];
        let object = &rest[..find(rest, b"endobj").unwrap_or(rest.len())];
        if let Some(kind) = name_after(object, b"/S") {
            kinds.insert(kind);
        }
    }
    kinds
}

/// What each type that PDF 1.7 does not have is to be read as.
fn role_map(kinds: &BTreeSet<String>) -> BTreeMap<String, &'static str> {
    kinds
        .iter()
        .filter(|kind| !STANDARD.contains(&kind.as_str()))
        .map(|kind| (kind.clone(), standard_for(kind)))
        .collect()
}

/// The dictionary `dictionary` with `entries` added at its end.
fn with_entries(dictionary: &[u8], entries: &str) -> Result<Vec<u8>, String> {
    let end = rfind(dictionary, b">>").ok_or("a dictionary could not be read")?;
    let mut out = dictionary[..end].to_vec();
    out.extend_from_slice(entries.as_bytes());
    out.extend_from_slice(&dictionary[end..]);
    Ok(out)
}

/// XMP metadata with the title and the PDF/UA-1 identifier.
fn xmp(title: &str) -> String {
    let title: String = title
        .chars()
        .map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            c => c.to_string(),
        })
        .collect();
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n\
         <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n\
         <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n\
         <rdf:Description rdf:about=\"\"\n \
         xmlns:dc=\"http://purl.org/dc/elements/1.1/\"\n \
         xmlns:pdfuaid=\"http://www.aiim.org/pdfua/ns/id/\">\n\
         <dc:format>application/pdf</dc:format>\n\
         <dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{title}</rdf:li></rdf:Alt></dc:title>\n\
         <pdfuaid:part>1</pdfuaid:part>\n\
         </rdf:Description>\n\
         </rdf:RDF>\n\
         </x:xmpmeta>\n\
         <?xpacket end=\"w\"?>"
    )
}

fn find(text: &[u8], part: &[u8]) -> Option<usize> {
    text.windows(part.len()).position(|window| window == part)
}

fn rfind(text: &[u8], part: &[u8]) -> Option<usize> {
    text.windows(part.len()).rposition(|window| window == part)
}

fn contains(text: &[u8], part: &[u8]) -> bool {
    find(text, part).is_some()
}

fn trim_start(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|b| !b.is_ascii_whitespace());
    &text[start.unwrap_or(text.len())..]
}

fn trim_end(text: &[u8]) -> &[u8] {
    let end = text.iter().rposition(|b| !b.is_ascii_whitespace());
    &text[..end.map_or(0, |end| end + 1)]
}

/// The whole number at the start of `text`, after any white space, and what follows it.
fn number(text: &[u8]) -> Option<(u64, &[u8])> {
    let text = trim_start(text);
    let digits = text.iter().take_while(|b| b.is_ascii_digit()).count();
    let value = std::str::from_utf8(&text[..digits]).ok()?.parse().ok()?;
    Some((value, &text[digits..]))
}

/// The number that follows the key `key` in a dictionary.
fn number_after(dictionary: &[u8], key: &[u8]) -> Option<u64> {
    let at = find_key(dictionary, key)?;
    number(&dictionary[at + key.len()..]).map(|(value, _)| value)
}

/// The object number of a reference, `n 0 R`, that follows the key `key` in a dictionary.
fn reference(dictionary: &[u8], key: &[u8]) -> Option<u32> {
    let at = find_key(dictionary, key)?;
    let (object, rest) = number(&dictionary[at + key.len()..])?;
    let (generation, rest) = number(rest)?;
    (generation == 0 && trim_start(rest).starts_with(b"R")).then_some(u32::try_from(object).ok()?)
}

/// The name, without its slash, that follows the key `key` in a dictionary.
fn name_after(dictionary: &[u8], key: &[u8]) -> Option<String> {
    let at = find_key(dictionary, key)?;
    let rest = trim_start(&dictionary[at + key.len()..]).strip_prefix(b"/")?;
    let end = rest.iter().position(|&b| is_delimiter(b)).unwrap_or(rest.len());
    (end > 0).then(|| String::from_utf8_lossy(&rest[..end]).into_owned())
}

/// The array, `[` to `]`, that follows the key `key` in a dictionary.
fn array<'t>(dictionary: &'t [u8], key: &[u8]) -> Option<&'t [u8]> {
    let at = find_key(dictionary, key)?;
    let rest = trim_start(&dictionary[at + key.len()..]);
    let end = find(rest, b"]")?;
    rest.starts_with(b"[").then(|| &rest[..=end])
}

/// The literal string, `(` to `)`, that follows the key `key` in a dictionary, as bytes read as
/// Latin-1, which is enough for an address.
fn literal_after(dictionary: &[u8], key: &[u8]) -> Option<String> {
    // The key's name can be a value too, as in /S /URI.
    let mut from = 0;
    let rest = loop {
        let at = from + find_key(&dictionary[from..], key)?;
        from = at + key.len();
        if let Some(rest) = trim_start(&dictionary[from..]).strip_prefix(b"(") {
            break rest;
        }
    };
    let (mut out, mut depth, mut bytes) = (Vec::new(), 0, rest.iter().copied());
    while let Some(byte) = bytes.next() {
        match byte {
            b'\\' => match bytes.next()? {
                b'n' => out.push(b'\n'),
                b'r' => out.push(b'\r'),
                b't' => out.push(b'\t'),
                b'b' => out.push(8),
                b'f' => out.push(12),
                digit @ b'0'..=b'7' => {
                    // Up to three octal digits.
                    let mut value = u32::from(digit - b'0');
                    let mut more = bytes.clone();
                    for _ in 0..2 {
                        match more.next() {
                            Some(digit @ b'0'..=b'7') => {
                                value = value * 8 + u32::from(digit - b'0');
                                bytes.next();
                            }
                            _ => break,
                        }
                    }
                    out.push(value as u8);
                }
                b'\n' | b'\r' => {}
                other => out.push(other),
            },
            b'(' => {
                depth += 1;
                out.push(byte);
            }
            b')' if depth == 0 => return Some(out.iter().map(|&b| char::from(b)).collect()),
            b')' => {
                depth -= 1;
                out.push(byte);
            }
            _ => out.push(byte),
        }
    }
    None
}

/// `text` as a PDF text string: a literal string if it is ASCII, else UTF-16 with a byte-order
/// mark.
fn text_string(text: &str) -> String {
    if text.is_ascii() {
        let mut out = String::from("(");
        for c in text.chars() {
            match c {
                '(' | ')' | '\\' => {
                    out.push('\\');
                    out.push(c);
                }
                '\n' => out += "\\n",
                '\r' => out += "\\r",
                c if c.is_ascii_control() => out += " ",
                c => out.push(c),
            }
        }
        out + ")"
    } else {
        let mut out = String::from("<FEFF");
        for unit in text.encode_utf16() {
            out += &format!("{unit:04X}");
        }
        out + ">"
    }
}

/// The text of each link in `html`, by its address, as the reader sees it: the first link to an
/// address, and one with text, is the one.
pub fn link_texts(html: &str) -> HashMap<String, String> {
    let mut links = HashMap::new();
    let mut rest = html;
    while let Some(at) = rest.find("<a ") {
        rest = &rest[at + 3..];
        let Some(tag_end) = rest.find('>') else { break };
        let tag = &rest[..tag_end];
        let Some(end) = rest.find("</a>") else { break };
        let inner = &rest[tag_end + 1..end.max(tag_end + 1)];
        rest = &rest[tag_end + 1..];
        let Some(href) = attribute(tag, "href") else {
            continue;
        };
        let text = collapse(&unescape(&strip_tags(inner)));
        if !text.is_empty() {
            links.entry(unescape(href)).or_insert(text);
        }
    }
    links
}

/// The value of an attribute in an HTML tag, as Pandoc writes them: in double quotes.
fn attribute<'t>(tag: &'t str, name: &str) -> Option<&'t str> {
    let mut from = 0;
    while let Some(at) = tag[from..].find(&format!("{name}=\"")) {
        let at = from + at;
        let before = tag[..at].chars().next_back();
        let start = at + name.len() + 2;
        if before.is_none_or(char::is_whitespace) {
            return Some(&tag[start..start + tag[start..].find('"')?]);
        }
        from = start;
    }
    None
}

fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            c if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out += &rest[..at];
        rest = &rest[at..];
        let entity = rest.find(';').filter(|&end| end <= 10).map(|end| &rest[1..end]);
        let c = entity.and_then(|entity| match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => {
                let number = entity.strip_prefix('#')?;
                let code = match number.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => number.parse().ok()?,
                };
                char::from_u32(code)
            }
        });
        match (c, entity) {
            (Some(c), Some(entity)) => {
                out.push(c);
                rest = &rest[entity.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where the key `key` is in a dictionary: the name itself, not one it begins.
fn find_key(dictionary: &[u8], key: &[u8]) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = find(&dictionary[from..], key) {
        let at = from + at;
        if dictionary.get(at + key.len()).is_none_or(|&b| is_delimiter(b)) {
            return Some(at);
        }
        from = at + 1;
    }
    None
}

fn is_delimiter(byte: u8) -> bool {
    byte.is_ascii_whitespace() || b"()<>[]{}/%".contains(&byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tagged PDF laid out as Chromium writes one.
    fn printed() -> Vec<u8> {
        let objects = [
            "<</Title (Notes)\n/Producer (Skia/PDF m158)>>",
            "<</Type /Pages\n/Count 0\n/Kids []>>",
            "<</Type /StructTreeRoot\n/K 4 0 R\n/ParentTreeNextKey 0>>",
            "<</Type /StructElem\n/S /Document\n/P 3 0 R\n/K [5 0 R 6 0 R]>>",
            "<</Type /StructElem\n/S /Strong\n/P 4 0 R>>",
            "<</Type /StructElem\n/S /Em\n/P 4 0 R>>",
            "<</Type /Catalog\n/Pages 2 0 R\n/MarkInfo <</Type /MarkInfo\n/Marked true>>\n\
             /StructTreeRoot 3 0 R\n/Lang (en-US)>>",
            "<</Type /Annot\n/Subtype /Link\n/A <</Type /Action\n/S /URI\n\
             /URI (https://example.com/a\\(1\\)/)>>\n/StructParent 1>>",
            "<</Type /Annot\n/Subtype /Link\n/Dest [2 0 R /XYZ 0 0 0]>>",
        ];
        build(&objects, 7)
    }

    /// A PDF of `objects`, numbered from 1, with object `root` as its catalog.
    fn build<T: AsRef<[u8]>>(objects: &[T], root: usize) -> Vec<u8> {
        let mut pdf = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets = Vec::new();
        for (index, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.extend_from_slice(format!("{} 0 obj\n", index + 1).as_bytes());
            pdf.extend_from_slice(object.as_ref());
            pdf.extend_from_slice(b"\nendobj\n");
        }
        let xref = pdf.len();
        pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
        for offset in offsets {
            pdf.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!(
                "trailer\n<</Size {}\n/Root {root} 0 R\n/Info 1 0 R>>\nstartxref\n{xref}\n%%EOF",
                objects.len() + 1
            )
            .as_bytes(),
        );
        pdf
    }

    /// As `link_texts` reads them from the page; Chromium adds a slash.
    fn links() -> HashMap<String, String> {
        link_texts(r#"<p><a href="https://example.com/a(1)" class="x">Café <em>menu</em></a></p>"#)
    }

    fn text(pdf: &[u8]) -> String {
        String::from_utf8_lossy(pdf).into_owned()
    }

    #[test]
    fn types_of_pdf_2_are_mapped_and_metadata_added() {
        let pdf = printed();
        let done = finish(&pdf, "A & <B>", &links()).unwrap();
        assert!(done.starts_with(&pdf), "the update is added to the end");
        let file = File::read(&done).unwrap();
        assert_eq!((file.root, file.size), (7, 11));
        let root = text(file.object(3).unwrap());
        assert!(root.contains("/RoleMap <<\n/Em /Span\n/Strong /Span\n>>"), "{root}");
        let catalog = text(file.object(7).unwrap());
        assert!(catalog.contains("/Metadata 10 0 R\n/Version /1.7>>"), "{catalog}");
        assert!(catalog.contains("/StructTreeRoot 3 0 R"));
        let xmp = text(&done[file.offsets[&10]..]);
        assert!(xmp.starts_with("10 0 obj\n<</Type /Metadata\n/Subtype /XML"));
        assert!(xmp.contains("<pdfuaid:part>1</pdfuaid:part>"));
        assert!(xmp.contains(">A &amp; &lt;B&gt;</rdf:li>"));
        let trailer = text(&file.trailer);
        assert!(trailer.contains("/Info 1 0 R") && trailer.contains(&format!("/Prev {}", File::read(&pdf).unwrap().xref)));
    }

    #[test]
    fn the_length_of_the_metadata_is_its_bytes() {
        let done = finish(&printed(), "Café", &links()).unwrap();
        let file = File::read(&done).unwrap();
        let object = &done[file.offsets[&10]..];
        let length = number_after(object, b"/Length").unwrap() as usize;
        let start = find(object, b"stream\n").unwrap() + 7;
        assert_eq!(&object[start + length..start + length + 10], b"\nendstream");
    }

    #[test]
    fn only_a_tagged_pdf_as_printed_is_changed() {
        // Updated already: its table is not the whole story.
        let done = finish(&printed(), "Notes", &links()).unwrap();
        assert!(finish(&done, "Notes", &links()).is_err());
        // The same length, so that the table stays right.
        let mut untagged = printed();
        let at = rfind(&untagged, b"/StructTreeRoot 3").unwrap();
        untagged[at + 14] = b'X';
        assert_eq!(finish(&untagged, "Notes", &links()).unwrap(), untagged);
    }

    #[test]
    fn standard_types_are_not_mapped() {
        let kinds = ["P", "H1", "Strong", "Title", "LI"].map(String::from).into();
        let map = role_map(&kinds);
        assert_eq!(map.into_iter().collect::<Vec<_>>(), [("Strong".into(), "Span"), ("Title".into(), "P")]);
    }

    #[test]
    fn links_are_described() {
        let done = finish(&printed(), "Notes", &links()).unwrap();
        let file = File::read(&done).unwrap();
        // "Café menu" in UTF-16.
        let link = text(file.object(8).unwrap());
        assert!(link.contains("/StructParent 1\n/Contents <FEFF00430061006600E90020006D0065006E0075>>"), "{link}");
        let inside = text(file.object(9).unwrap());
        assert!(inside.ends_with("/Contents (A link to another part of this document)>>"), "{inside}");
        // With no text for it, the address.
        let done = finish(&printed(), "Notes", &HashMap::new()).unwrap();
        let link = text(File::read(&done).unwrap().object(8).unwrap());
        assert!(link.contains("/Contents (https://example.com/a\\(1\\)/)>>"), "{link}");
    }

    #[test]
    fn link_texts_are_read_from_html() {
        let html = "<a href=\"#top\">Top</a> <a id=\"x\" href=\"https://a.example/?b=1&amp;c=2\">\n\
                    A &amp; B</a> <a href=\"https://a.example/?b=1&amp;c=2\">Again</a> \
                    <a href=\"https://p.example/\"><img src=\"p.png\" alt=\"\"></a> <a data-href=\"no\">x</a>";
        let links = link_texts(html);
        assert_eq!(links["#top"], "Top");
        assert_eq!(links["https://a.example/?b=1&c=2"], "A & B");
        assert!(!links.contains_key("https://p.example/") && links.len() == 2);
    }

    #[test]
    fn literal_strings_are_read_and_written() {
        assert_eq!(literal_after(b"<</URI (a\\(b\\) (c) \\101\\\\)>>", b"/URI"), Some("a(b) (c) A\\".into()));
        assert_eq!(text_string("a(b)\\"), "(a\\(b\\)\\\\)");
        assert_eq!(text_string("é"), "<FEFF00E9>");
    }

    #[test]
    fn content_among_a_tables_rows_is_found() {
        let element = |kind: &str, kids: &str| {
            format!("1 0 obj\n<</Type /StructElem\n/S /{kind}\n/P 2 0 R\n/K {kids}>>\nendobj\n")
        };
        // As Chromium tags a table whose borders collapse: the lines among the rows.
        let collapsed = element("Table", "[20 0 R 4 25 0 R]") + &element("TR", "[21 0 R 22 0 R]");
        assert_eq!(problems(collapsed.as_bytes()).len(), 1);
        assert!(problems(collapsed.as_bytes())[0].ends_with("was found in 1 place."));
        let on_another_page = element("TR", "[21 0 R <</Type /MCR\n/MCID 3>>]");
        assert_eq!(problems(on_another_page.as_bytes()).len(), 1);
        // Cells have content of their own; tables and rows with only elements are right.
        let separate = element("Table", "[20 0 R 25 0 R]")
            + &element("TR", "21 0 R")
            + &element("TH", "[3 103 0 R]")
            + &element("TD", "7");
        assert_eq!(problems(separate.as_bytes()), Vec::<String>::new());
    }

    #[test]
    fn list_items_get_one_body() {
        let objects = [
            "<</Title (List)>>",
            "<</Type /Pages\n/Count 0\n/Kids []>>",
            "<</Type /StructTreeRoot\n/K 4 0 R>>",
            "<</Type /StructElem\n/S /L\n/P 3 0 R\n/K [5 0 R 8 0 R 10 0 R 13 0 R]>>",
            // As Chromium tags an item: its label, then its text.
            "<</Type /StructElem\n/S /LI\n/P 4 0 R\n/K [6 0 R 7 0 R]>>",
            "<</Type /StructElem\n/S /Lbl\n/P 5 0 R\n/Pg 2 0 R\n/K 0>>",
            "<</Type /StructElem\n/S /P\n/P 5 0 R\n/Pg 2 0 R\n/K 1>>",
            // A task, with no label.
            "<</Type /StructElem\n/S /LI\n/P 4 0 R\n/K 9 0 R>>",
            "<</Type /StructElem\n/S /NonStruct\n/P 8 0 R\n/K 2>>",
            // Right already.
            "<</Type /StructElem\n/S /LI\n/P 4 0 R\n/K [11 0 R 12 0 R]>>",
            "<</Type /StructElem\n/S /Lbl\n/P 10 0 R\n/K 3>>",
            "<</Type /StructElem\n/S /LBody\n/P 10 0 R\n/K 4>>",
            // Content of its own: left alone.
            "<</Type /StructElem\n/S /LI\n/P 4 0 R\n/K [6 0 R 5]>>",
            "<</Type /Catalog\n/Pages 2 0 R\n/StructTreeRoot 3 0 R\n/Metadata 1 0 R>>",
        ];
        let pdf = build(&objects, 14);
        let done = finish(&pdf, "List", &HashMap::new()).unwrap();
        let file = File::read(&done).unwrap();
        assert_eq!(file.size, 17);
        let object = |number| text(file.object(number).unwrap());
        assert_eq!(object(5), "<</Type /StructElem\n/S /LI\n/P 4 0 R\n/K [6 0 R 15 0 R]>>");
        assert_eq!(object(15), "<</Type /StructElem\n/S /LBody\n/P 5 0 R\n/K [7 0 R]>>");
        assert_eq!(object(7), "<</Type /StructElem\n/S /P\n/P 15 0 R\n/Pg 2 0 R\n/K 1>>");
        assert_eq!(object(8), "<</Type /StructElem\n/S /LI\n/P 4 0 R\n/K [16 0 R]>>");
        assert_eq!(object(16), "<</Type /StructElem\n/S /LBody\n/P 8 0 R\n/K [9 0 R]>>");
        assert_eq!(object(9), "<</Type /StructElem\n/S /NonStruct\n/P 16 0 R\n/K 2>>");
        // Only the update's own objects are in its table: the label, the item that is right
        // already and the one with content of its own are not changed.
        let mut updated: Vec<u32> = file.offsets.keys().copied().collect();
        updated.sort_unstable();
        assert_eq!(updated, [5, 7, 8, 9, 15, 16]);
    }

    /// A page with a picture and a figure drawn with lines, as Chromium prints them: upside
    /// down (its first `cm`), the figures' content marked, with text around them.
    fn with_figures(content: Vec<u8>, filter: &str) -> Vec<u8> {
        let mut stream = format!("<</Length {}{filter}>>\nstream\n", content.len()).into_bytes();
        stream.extend_from_slice(&content);
        stream.extend_from_slice(b"\nendstream");
        let objects: Vec<Vec<u8>> = [
            "<</Title (Figures)>>",
            "<</Type /Pages\n/Count 1\n/Kids [7 0 R]>>",
            "<</Type /StructTreeRoot\n/K 4 0 R>>",
            "<</Type /StructElem\n/S /Document\n/P 3 0 R\n/K [5 0 R 6 0 R 11 0 R 12 0 R]>>",
            "<</Type /StructElem\n/S /Figure\n/Alt (A picture)\n/P 4 0 R\n/Pg 7 0 R\n/K 1>>",
            "<</Type /StructElem\n/S /Figure\n/Alt (Lines)\n/P 13 0 R\n/Pg 7 0 R\n/K [2]>>",
            "<</Type /Page\n/Parent 2 0 R\n/MediaBox [0 0 612 792]\n/Resources <</XObject <</X9 9 0 R>>>>\n/Contents 8 0 R>>",
        ]
        .into_iter()
        .map(|object| object.as_bytes().to_vec())
        .chain([
            stream,
            b"<</Type /XObject\n/Subtype /Image\n/Width 1\n/Height 1\n/Length 1>>\nstream\nx\nendstream".to_vec(),
            b"<</Type /Catalog\n/Pages 2 0 R\n/StructTreeRoot 3 0 R\n/Metadata 1 0 R>>".to_vec(),
            // A figure with attributes already, and one with no content.
            b"<</Type /StructElem\n/S /Figure\n/A <</O /Layout>>\n/P 4 0 R\n/Pg 7 0 R\n/K 1>>".to_vec(),
            b"<</Type /StructElem\n/S /Figure\n/P 4 0 R\n/Pg 7 0 R\n/K 5>>".to_vec(),
            // The paragraph the lines stand in.
            b"<</Type /StructElem\n/S /P\n/P 4 0 R\n/K [6 0 R]>>".to_vec(),
        ])
        .collect();
        build(&objects, 10)
    }

    const FIGURES: &[u8] = b"1 0 0 -1 0 792 cm\n\
        /P <</MCID 0 >>BDC\nBT\n/F1 12 Tf\n1 0 0 -1 72 72 Tm\n(Text \\) here) Tj\nET\nEMC\n\
        /Figure <</MCID 1 >>BDC\nq\n300 0 0 150 100 200 cm\n/X9 Do\nQ\nEMC\n\
        /Figure <</MCID 2 >>BDC\nq\n0.5 0 0 0.5 50 400 cm\n/Artifact BMC\n0 0 m\n200 100.5 l\nS\nEMC\n\
        10 10 40 20 re\nf\nQ\nEMC\n\
        /P <</MCID 3 >>BDC\n0 0 m\n612 792 l\nS\nEMC\n";

    #[test]
    fn figures_get_their_bounding_box() {
        let pdf = with_figures(FIGURES.to_vec(), "");
        let done = finish(&pdf, "Figures", &HashMap::new()).unwrap();
        let file = File::read(&done).unwrap();
        // The picture: the unit square through both transforms, from the page's bottom.
        let picture = text(file.object(5).unwrap());
        // It is among blocks, so it is placed as one.
        let block = "/K 1\n/A <</O /Layout\n/Placement /Block\n/BBox [100 442 400 592]>>>>";
        assert!(picture.ends_with(block), "{picture}");
        // The lines, inside content of its own, and the rectangle: x 50 to 150, y (from the
        // top) 400 to 450.25.
        let lines = text(file.object(6).unwrap());
        // In a paragraph it stays inline.
        assert!(lines.ends_with("/A <</O /Layout\n/BBox [50 341.75 150 392]>>>>"), "{lines}");
        // Not changed: the one with attributes, and the one that draws nothing.
        let updated: BTreeSet<u32> = file.offsets.keys().copied().collect();
        assert!(!updated.contains(&11) && !updated.contains(&12), "{updated:?}");
    }

    #[test]
    fn compressed_content_is_read() {
        use std::io::Write;
        let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(FIGURES).unwrap();
        let pdf = with_figures(encoder.finish().unwrap(), "\n/Filter /FlateDecode");
        let done = finish(&pdf, "Figures", &HashMap::new()).unwrap();
        let picture = text(File::read(&done).unwrap().object(5).unwrap());
        assert!(picture.ends_with("/BBox [100 442 400 592]>>>>"), "{picture}");
        // Another filter is not read.
        let pdf = with_figures(FIGURES.to_vec(), "\n/Filter /LZWDecode");
        let done = finish(&pdf, "Figures", &HashMap::new()).unwrap();
        assert!(!text(File::read(&done).unwrap().object(5).unwrap()).contains("/BBox"));
    }

    /// A real print: the tagged PDF at `KB_PDF` (as Chromium prints it), finished, to
    /// `KB_PDF_OUT`, to look at or check with PAC.
    #[test]
    #[ignore = "needs a printed PDF"]
    fn a_printed_pdf_is_finished() {
        let pdf = std::fs::read(std::env::var_os("KB_PDF").expect("KB_PDF")).unwrap();
        let done = finish(&pdf, "Printed", &HashMap::new()).unwrap();
        let file = File::read(&done).unwrap();
        let figures = file
            .offsets
            .keys()
            .filter_map(|&number| file.object(number).ok())
            .filter(|element| name_after(element, b"/S").as_deref() == Some("Figure"))
            .map(text)
            .collect::<Vec<_>>();
        assert!(!figures.is_empty() && figures.iter().all(|figure| figure.contains("/BBox [")), "{figures:?}");
        println!("{}", figures.join("\n"));
        std::fs::write(std::env::var_os("KB_PDF_OUT").expect("KB_PDF_OUT"), done).unwrap();
    }

    #[test]
    fn numbers_are_written_short() {
        assert_eq!([decimal(100.0), decimal(341.754), decimal(-0.001), decimal(0.5)], ["100", "341.75", "0", "0.5"]);
    }

    #[test]
    fn keys_are_whole_names() {
        assert_eq!(reference(b"<</RootX 4 0 R\n/Root 7 0 R>>", b"/Root"), Some(7));
        assert_eq!(name_after(b"<</Size 3 /S /Strong>>", b"/S"), Some("Strong".into()));
        assert_eq!(array(b"<</ID [<01> <02>]>>", b"/ID"), Some(&b"[<01> <02>]"[..]));
    }
}
