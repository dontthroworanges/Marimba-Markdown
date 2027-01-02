//! A page exported as HTML: one file, with its styles and pictures in it, that needs nothing else.
//! Pandoc makes what is in the page; this puts it in a document that looks as the editor does.

use crate::markdown::{About, Place};
use crate::themes::Theme;

/// The language of a page when neither it nor Windows says.
const DEFAULT_LANGUAGE: &str = "en-US";
const STYLES: &str = include_str!("../assets/export.css");
/// What the document may do: show pictures and its own styles. It runs no scripts.
const POLICY: &str = "default-src 'none'; img-src data: https: http:; style-src 'unsafe-inline'";
/// The fewest headings worth a list of contents.
const FEWEST_PLACES: usize = 3;

/// The HTML document around `body`. `places` are the headings to list as its contents, `name` is
/// its title if the page has none, and `theme` gives its text its fonts, colors and sizes.
/// The document says what language it is in, which screen readers choose their voice by (WCAG 3.1.1).
pub fn document(body: &str, about: &About, places: &[Place], name: &str, theme: &Theme) -> String {
    let mut head = format!(
        "<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{}</title>\n",
        escaped(about.title.as_deref().unwrap_or(name))
    );
    for (key, value) in &about.details {
        head += &format!("<meta name=\"{}\" content=\"{}\">\n", escaped(key), escaped(value));
    }
    let title = about.title.as_ref().filter(|_| about.show_title);
    let heading = match title {
        // The page has no heading of its own for a title.
        Some(title) => format!("<h1>{}</h1>\n", escaped(title)),
        None => String::new(),
    };
    // The check boxes say how things are; they are not for ticking.
    let body = body.replace("<input type=\"checkbox\"", "<input type=\"checkbox\" disabled");
    let contents = contents(title, places);
    // The theme's values for the variables the styles use. (Font names are kept clean of
    // anything that would end the style: see `themes::clean_font`.)
    let variables: String = theme
        .css_variables()
        .iter()
        .map(|(name, value)| format!(" {name}: {value};"))
        .collect();
    let language = escaped(about.language.as_deref().unwrap_or(DEFAULT_LANGUAGE));
    format!(
        "<!DOCTYPE html>\n<html lang=\"{language}\">\n<head>\n{head}<style>\n{STYLES}\
         :root {{{variables} }}\n</style>\n</head>\n\
         <body>\n{contents}<main>\n{heading}{body}</main>\n</body>\n</html>\n"
    )
}

/// The document with a button that shows it in dark colors: for one to read, not to print. It
/// needs no scripts: it is a check box, and the styles look whether it is on. The page opens light,
/// as its theme was made.
pub fn with_dark_mode(document: &str) -> String {
    // Only the document's own tag: `<` is escaped in text.
    document.replacen(
        "<body>\n",
        "<body>\n<input type=\"checkbox\" role=\"switch\" class=\"dark-mode\" \
         aria-label=\"Dark mode\" title=\"Dark mode\">\n",
        1,
    )
}

/// The list of headings beside the page, which needs no scripts: links, and check boxes that hide
/// what is under a heading. `title` is a heading that the page itself does not have. Nothing, if
/// there is too little to list.
fn contents(title: Option<&String>, places: &[Place]) -> String {
    // Without an ID, a link is to the top of the page.
    let title = title.map(|text| Place { level: 1, text: text.clone(), id: String::new() });
    let places: Vec<Place> = title.into_iter().chain(places.iter().cloned()).collect();
    if places.len() < FEWEST_PLACES {
        return String::new();
    }
    let mut list = String::new();
    list_places(&places, &mut list);
    format!(
        "<nav class=\"contents\" aria-label=\"Contents\">\n<details open>\n\
         <summary>Contents</summary>\n{list}</details>\n</nav>\n"
    )
}

/// Each heading, with those of lower levels that follow it in a list of their own.
fn list_places(places: &[Place], out: &mut String) {
    *out += "<ul>\n";
    let mut rest = places;
    while let Some((place, after)) = rest.split_first() {
        let count = after.iter().take_while(|next| next.level > place.level).count();
        let (under, next) = after.split_at(count);
        let text = escaped(&place.text);
        *out += "<li>";
        if !under.is_empty() {
            *out += &format!(
                "<input type=\"checkbox\" checked aria-label=\"Show headings under {text}\">"
            );
        }
        *out += &format!("<a href=\"#{}\">{text}</a>", escaped(&place.id));
        if !under.is_empty() {
            *out += "\n";
            list_places(under, out);
        }
        *out += "</li>\n";
        rest = next;
    }
    *out += "</ul>\n";
}

/// An address that is the picture itself, if it is of a kind browsers show.
pub fn picture_address(bytes: &[u8]) -> Option<String> {
    let kind = match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => "png",
        [0xff, 0xd8, 0xff, ..] => "jpeg",
        [b'G', b'I', b'F', b'8', b'7' | b'9', b'a', ..] => "gif",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "webp",
        _ => return None,
    };
    Some(format!("data:image/{kind};base64,{}", base64(bytes)))
}

/// An SVG document as an address that holds it, to put in the document.
pub fn svg_address(svg: &str) -> String {
    format!("data:image/svg+xml;base64,{}", base64(svg.as_bytes()))
}

/// The white space around a picture printed alone (`picture_page`), in CSS pixels.
pub const PICTURE_MARGIN: u32 = 24;

/// A page that is only a picture, `size` in CSS pixels with `PICTURE_MARGIN` around it, and its
/// alternative text, also its title: to print a diagram alone, on paper of that size.
pub fn picture_page(address: &str, (width, height): (u32, u32), alt: &str) -> String {
    let alt = escaped(alt);
    format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<title>{alt}</title>\n\
         <style>\n@page {{ margin: 0; }}\nhtml, body {{ margin: 0; background: #fff; }}\n\
         body {{ padding: {PICTURE_MARGIN}px; }}\n\
         img {{ display: block; width: {width}px; height: {height}px; }}\n</style>\n</head>\n\
         <body>\n<img src=\"{address}\" alt=\"{alt}\" width=\"{width}\" height=\"{height}\">\n\
         </body>\n</html>\n"
    )
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for part in bytes.chunks(3) {
        let byte = |index: usize| u32::from(part.get(index).copied().unwrap_or(0));
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for digit in 0..4 {
            out.push(if digit <= part.len() {
                char::from(DIGITS[(bits >> (18 - 6 * digit) & 63) as usize])
            } else {
                '='
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_padded() {
        for (text, code) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v")] {
            assert_eq!(base64(text.as_bytes()), code);
        }
        assert_eq!(base64(&[0xff, 0xfe, 0xfd]), "//79");
    }

    #[test]
    fn only_pictures_browsers_show_are_put_in() {
        let gif = picture_address(b"GIF89a").unwrap();
        assert!(gif.starts_with("data:image/gif;base64,"));
        assert!(picture_address(b"RIFF\0\0\0\0WEBPVP8 ").is_some());
        assert!(picture_address(b"RIFF\0\0\0\0WAVEfmt ").is_none());
        assert!(picture_address(b"<!doctype html>").is_none());
    }

    #[test]
    fn titles_and_properties_are_text() {
        let about = About {
            title: Some("A <b> & \"c\"".into()),
            show_title: true,
            language: None,
            details: vec![("author".into(), "\"><script>".into())],
        };
        let mut theme = Theme::sharepoint();
        theme.styles[crate::themes::PARAGRAPH].size = 16.0;
        let html = document("<p>x</p>\n", &about, &[], "file", &theme);
        assert!(html.contains("<title>A &lt;b&gt; &amp; &quot;c&quot;</title>"));
        assert!(html.contains("<h1>A &lt;b&gt; &amp; &quot;c&quot;</h1>"));
        assert!(!html.contains("<script"));
        assert!(html.contains("--body-size: 1rem;"));
        let untitled = document("<p>x</p>\n", &About::default(), &[], "file", &sharepoint());
        assert!(untitled.contains("<title>file</title>") && !untitled.contains("<h1>"));
        assert!(untitled.contains("--body-size: 0.875rem;"));
    }

    #[test]
    fn dark_mode_is_a_check_box_that_can_be_ticked() {
        let places = [place(1, "a", "a"), place(2, "b", "b"), place(2, "c", "c")];
        let body = "<ul><li><label><input type=\"checkbox\" />x</label></li></ul>\n";
        let html = document(body, &About::default(), &places, "file", &sharepoint());
        assert!(!html.contains("role=\"switch\""));
        let html = with_dark_mode(&html);
        let (_, page) = html.split_once("</head>").unwrap();
        // Right in the body, where the styles look for it, and not disabled as the page's are.
        assert!(page.starts_with("\n<body>\n<input type=\"checkbox\" role=\"switch\" class=\"dark-mode\""));
        assert_eq!(page.matches("role=\"switch\"").count(), 1);
        assert_eq!(page.matches(" disabled").count(), 1);
        assert!(STYLES.contains(":root:has(> body > .dark-mode:checked)"));
        assert!(!html.contains("<script"));
    }

    #[test]
    fn the_page_says_its_language() {
        let about = About { language: Some("fr-CA".into()), ..About::default() };
        let html = document("", &about, &[], "file", &sharepoint());
        assert!(html.starts_with("<!DOCTYPE html>\n<html lang=\"fr-CA\">\n"));
        let unsaid = document("", &About::default(), &[], "file", &sharepoint());
        assert!(unsaid.contains("<html lang=\"en-US\">"));
    }

    fn sharepoint() -> Theme {
        Theme::sharepoint()
    }

    #[test]
    fn the_theme_styles_the_page() {
        let mut theme = Theme::sharepoint();
        theme.styles[0].font = "Georgia".into();
        theme.styles[0].color = [0, 0x33, 0x66];
        theme.styles[crate::themes::PARAGRAPH].weight = 300;
        let html = document("<h1>x</h1>\n", &About::default(), &[], "file", &theme);
        let style = &html[html.find("<style>").unwrap()..html.find("</style>").unwrap()];
        assert!(style.contains("--h1-font: \"Georgia\", \"Segoe UI\""));
        assert!(style.contains("--h1-color: #003366;"));
        assert!(style.contains("--p-weight: 300;"));
        // The styles use them; quotes are not themed.
        assert!(style.contains("font-family: var(--h1-font)"));
        assert!(style.contains("font-weight: var(--p-weight)"));
        assert!(!style.contains("--quote-"));
    }

    fn place(level: u8, text: &str, id: &str) -> Place {
        Place { level, text: text.into(), id: id.into() }
    }

    #[test]
    fn contents_are_nested_by_level() {
        // Levels are left out, and the first is not the highest.
        let places = [
            place(3, "a", "a"),
            place(1, "b", "b"),
            place(4, "c", "c"),
            place(2, "d", "d"),
            place(1, "e", "e"),
        ];
        let html = contents(None, &places);
        let (_, list) = html.split_once("</summary>").unwrap();
        let list: String = list
            .split('<')
            .filter_map(|tag| match tag.split([' ', '>']).next()? {
                "ul" => Some("("),
                "/ul" => Some(")"),
                "input" => Some("+"),
                "a" => tag.split_once('>').map(|(_, text)| text),
                _ => None,
            })
            .collect();
        assert_eq!(list, "(a+b(cd)e)");
        assert!(html.contains("<a href=\"#c\">c</a>"));
        assert_eq!(html.matches("<li>").count(), html.matches("</li>").count());
    }

    #[test]
    fn contents_have_the_title_and_are_text() {
        let about = About {
            title: Some("T".into()),
            show_title: true,
            ..About::default()
        };
        let places = [place(2, "A <b> & \"c\"", "a-b--c"), place(2, "d", "d")];
        let html = document("", &about, &places, "file", &sharepoint());
        assert!(html.contains("<a href=\"#\">T</a>"));
        assert!(html.contains("under T\"") && html.contains(">A &lt;b&gt; &amp; &quot;c&quot;</a>"));
        // Unlike those of the page, these check boxes are for ticking.
        assert!(!html.contains(" disabled") && !html.contains("<script"));
    }

    #[test]
    fn a_short_page_has_no_contents() {
        let places = [place(1, "a", "a"), place(2, "b", "b")];
        assert!(!document("", &About::default(), &places, "file", &sharepoint()).contains("<nav"));
    }
}
