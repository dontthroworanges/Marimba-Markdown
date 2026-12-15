//! Text themes (Settings › Theme Manager): the font, color, weight and size of headings 1–6 and
//! paragraphs, so pages look like an organization's own. The active theme styles the
//! visual editor and every export; the Markdown that is saved is the same whatever the theme.
//!
//! The built-in SharePoint theme is the look of a SharePoint modern page, and cannot be changed.
//! The user's own themes are kept in `%APPDATA%\Marimba Markdown\themes.json`, and each
//! can be exported to, or imported from, a JSON file of its own (see `Theme::to_json`).

use serde_json::{Map, Value, json};
use std::path::PathBuf;

/// The name of the built-in theme.
pub const SHAREPOINT: &str = "SharePoint";
/// What a theme file says it is, so other JSON is not taken for one.
pub const FORMAT: &str = "marimba-markdown-theme";
/// What theme files said when the app was called SharePoint Article Manager: still read.
const OLD_FORMAT: &str = "sharepoint-article-manager-theme";
/// The version of the theme file's layout.
pub const VERSION: u64 = 1;

/// The parts of a page a theme styles, in the order of `Theme::styles`: key in a theme file,
/// name in Settings, and prefix of its CSS variables.
pub const PARTS: [(&str, &str, &str); 7] = [
    ("heading1", "Heading 1", "h1"),
    ("heading2", "Heading 2", "h2"),
    ("heading3", "Heading 3", "h3"),
    ("heading4", "Heading 4", "h4"),
    ("heading5", "Heading 5", "h5"),
    ("heading6", "Heading 6", "h6"),
    ("paragraph", "Paragraph", "p"),
];
/// Where paragraphs are in `Theme::styles`. (Quotes are not styled by themes: they follow the
/// paragraph text, in SharePoint's muted grey.)
pub const PARAGRAPH: usize = 6;

/// Font weights, as CSS has them, with their usual names.
pub const WEIGHTS: [(u16, &str); 9] = [
    (100, "Thin"),
    (200, "Extra Light"),
    (300, "Light"),
    (400, "Regular"),
    (500, "Medium"),
    (600, "Semibold"),
    (700, "Bold"),
    (800, "Extra Bold"),
    (900, "Black"),
];

/// The smallest and largest text a theme may have, in pixels.
pub const MIN_SIZE: f32 = 8.0;
pub const MAX_SIZE: f32 = 96.0;
/// The longest font name kept.
const MAX_FONT_NAME: usize = 64;
/// The longest theme name kept.
pub const MAX_NAME: usize = 60;
/// SharePoint's font, which every font falls back to.
pub const DEFAULT_FONT: &str = "Segoe UI";

/// The look of one part of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct TextStyle {
    /// A font family's name, as Windows lists it.
    pub font: String,
    /// Red, green and blue.
    pub color: [u8; 3],
    /// 100 to 900, in steps of 100.
    pub weight: u16,
    /// In CSS pixels (3/4 of a point).
    pub size: f32,
}

impl TextStyle {
    fn new(weight: u16, size: f32, color: [u8; 3]) -> Self {
        Self {
            font: DEFAULT_FONT.to_string(),
            color,
            weight,
            size,
        }
    }

    /// The color as CSS and theme files write it: `#rrggbb`.
    pub fn color_text(&self) -> String {
        let [r, g, b] = self.color;
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// The name of its weight, as in `WEIGHTS`.
    pub fn weight_name(&self) -> &'static str {
        WEIGHTS
            .iter()
            .find(|(weight, _)| *weight == self.weight)
            .map_or("Regular", |(_, name)| name)
    }

    /// Its size in points, as Word has sizes.
    pub fn points(&self) -> f32 {
        self.size * 0.75
    }
}

/// A named set of styles for headings 1–6 and paragraphs (in `PARTS` order).
#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    pub styles: [TextStyle; 7],
}

/// SharePoint's text color (as in web/editor.css).
const TEXT: [u8; 3] = [0x32, 0x31, 0x30];

impl Theme {
    /// The look of a SharePoint modern page: Segoe UI; 28, 24, 20 and 18px semibold headings,
    /// and 5 and 6 at the 14px of body text.
    pub fn sharepoint() -> Self {
        let heading = |size| TextStyle::new(600, size, TEXT);
        Self {
            name: SHAREPOINT.to_string(),
            styles: [
                heading(28.0),
                heading(24.0),
                heading(20.0),
                heading(18.0),
                heading(14.0),
                heading(14.0),
                TextStyle::new(400, 14.0, TEXT),
            ],
        }
    }

    pub fn is_built_in(&self) -> bool {
        self.name == SHAREPOINT
    }

    /// The name shown in the ribbon and Settings: the built-in theme is marked as the default.
    /// (Its saved name stays `SHAREPOINT`.)
    pub fn display_name(&self) -> String {
        if self.is_built_in() {
            format!("{SHAREPOINT} (Default)")
        } else {
            self.name.clone()
        }
    }

    pub fn paragraph(&self) -> &TextStyle {
        &self.styles[PARAGRAPH]
    }

    /// The theme as a file to share: its name, then each part's font, color, weight and size
    /// (in pixels).
    pub fn to_json(&self) -> Value {
        let mut styles = Map::new();
        for ((key, _, _), style) in PARTS.iter().zip(&self.styles) {
            styles.insert(
                key.to_string(),
                json!({
                    "font": style.font,
                    "color": style.color_text(),
                    "weight": style.weight,
                    "size": style.size,
                }),
            );
        }
        json!({
            "format": FORMAT,
            "version": VERSION,
            "name": self.name,
            "styles": styles,
        })
    }

    /// A theme from a file, or what is wrong with it. A part or a value that is not there is
    /// SharePoint's; one that is there must make sense. Parts the app no longer styles (such as
    /// `quote`, in files from 0.7.0) are left alone.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let object = value.as_object().ok_or("It is not a theme file.")?;
        match object.get("format") {
            Some(Value::String(format)) if format == FORMAT || format == OLD_FORMAT => {}
            None => {}
            _ => return Err("It is not a theme file.".into()),
        }
        if let Some(version) = object.get("version").and_then(Value::as_u64)
            && version > VERSION
        {
            return Err(
                "It was made by a newer version of the app. Update the app to import it.".into(),
            );
        }
        let mut theme = Self::sharepoint();
        theme.name = object
            .get("name")
            .and_then(Value::as_str)
            .map(clean_name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Imported theme".into());
        let styles = match object.get("styles") {
            Some(Value::Object(styles)) => styles,
            None => return Err("It has no styles.".into()),
            Some(_) => return Err("Its styles are not a list of parts.".into()),
        };
        for ((key, label, _), style) in PARTS.iter().zip(&mut theme.styles) {
            let Some(part) = styles.get(*key) else {
                continue;
            };
            let part = part
                .as_object()
                .ok_or_else(|| format!("{label} is not a style."))?;
            if let Some(font) = part.get("font") {
                let font = font
                    .as_str()
                    .map(clean_font)
                    .filter(|font| !font.is_empty())
                    .ok_or_else(|| format!("{label}'s font is not a font name."))?;
                style.font = font;
            }
            if let Some(color) = part.get("color") {
                style.color = color.as_str().and_then(parse_color).ok_or_else(|| {
                    format!("{label}'s color is not a color such as \"#323130\".")
                })?;
            }
            if let Some(weight) = part.get("weight") {
                style.weight = weight
                    .as_f64()
                    .filter(|weight| (1.0..=1000.0).contains(weight))
                    .map(nearest_weight)
                    .ok_or_else(|| format!("{label}'s weight is not between 100 and 900."))?;
            }
            if let Some(size) = part.get("size") {
                style.size = size
                    .as_f64()
                    .map(|size| size as f32)
                    .filter(|size| (MIN_SIZE..=MAX_SIZE).contains(size))
                    .map(round_size)
                    .ok_or_else(|| {
                        format!("{label}'s size is not between {MIN_SIZE} and {MAX_SIZE} pixels.")
                    })?;
            }
        }
        Ok(theme)
    }

    /// The CSS variables that give the page this theme: for each part (by its prefix, as `h1`),
    /// `--h1-font`, `--h1-color`, `--h1-weight` and `--h1-size`; and `--body-size`, which other
    /// sizes on the page follow. Sizes are in rem: 16px at 100%, so the page's zoom scales them.
    pub fn css_variables(&self) -> Vec<(String, String)> {
        let mut variables = Vec::new();
        for ((_, _, prefix), style) in PARTS.iter().zip(&self.styles) {
            variables.push((format!("--{prefix}-font"), font_stack(&style.font)));
            variables.push((format!("--{prefix}-color"), style.color_text()));
            variables.push((format!("--{prefix}-weight"), style.weight.to_string()));
            variables.push((format!("--{prefix}-size"), rem(style.size)));
        }
        variables.push(("--body-size".into(), rem(self.paragraph().size)));
        variables
    }
}

/// A size in rem, for pixels.
fn rem(pixels: f32) -> String {
    format!("{}rem", pixels / 16.0)
}

/// The CSS font list for a font: it, then SharePoint's font for readers who do not have it.
pub fn font_stack(font: &str) -> String {
    let font = clean_font(font);
    let mut stack = format!("\"{font}\"");
    if font != DEFAULT_FONT {
        stack += &format!(", \"{DEFAULT_FONT}\"");
    }
    stack + ", \"Segoe UI Web (West European)\", system-ui, sans-serif"
}

/// A font name that is safe in CSS and Word's XML: without quotes, brackets or the like.
pub fn clean_font(font: &str) -> String {
    let kept: String = font
        .chars()
        .filter(|c| !c.is_control() && !"\"'\\;{}<>&`".contains(*c))
        .collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    words.join(" ").chars().take(MAX_FONT_NAME).collect()
}

/// A theme name without control characters or extra spaces, and not too long.
pub fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !c.is_control()).collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    words.join(" ").chars().take(MAX_NAME).collect()
}

/// `#rrggbb` or `#rgb`, with or without the `#`.
pub fn parse_color(text: &str) -> Option<[u8; 3]> {
    let hex = text.trim().trim_start_matches('#');
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let digit = |index: usize| u8::from_str_radix(&hex[index..=index], 16).ok();
    match hex.len() {
        6 => {
            let pair = |index: usize| u8::from_str_radix(&hex[index..index + 2], 16).ok();
            Some([pair(0)?, pair(2)?, pair(4)?])
        }
        3 => Some([digit(0)? * 17, digit(1)? * 17, digit(2)? * 17]),
        _ => None,
    }
}

/// The weight in `WEIGHTS` nearest to `weight`.
fn nearest_weight(weight: f64) -> u16 {
    ((weight / 100.0).round().clamp(1.0, 9.0) * 100.0) as u16
}

/// Sizes are kept to a quarter of a pixel.
pub fn round_size(size: f32) -> f32 {
    (size.clamp(MIN_SIZE, MAX_SIZE) * 4.0).round() / 4.0
}

/// The built-in theme and the user's own, and which is in use.
#[derive(Clone, Debug, PartialEq)]
pub struct Library {
    /// The user's themes; the built-in one is not among them.
    pub themes: Vec<Theme>,
    /// The name of the theme in use.
    pub active: String,
    /// Settings › Theme Manager › Default theme: the theme to use when the app opens without a
    /// document. None: the theme last used.
    pub default: Option<String>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            themes: Vec::new(),
            active: SHAREPOINT.to_string(),
            default: None,
        }
    }
}

impl Library {
    /// Every theme: the built-in one first.
    pub fn all(&self) -> Vec<Theme> {
        std::iter::once(Theme::sharepoint())
            .chain(self.themes.iter().cloned())
            .collect()
    }

    /// The theme in use (SharePoint's, if that one is gone).
    pub fn active(&self) -> Theme {
        self.themes
            .iter()
            .find(|theme| theme.name == self.active)
            .cloned()
            .unwrap_or_else(Theme::sharepoint)
    }

    /// Where the theme in use is in `all`.
    pub fn active_index(&self) -> usize {
        self.themes
            .iter()
            .position(|theme| theme.name == self.active)
            .map_or(0, |index| index + 1)
    }

    /// The user's theme in use, to change; None for the built-in one.
    pub fn active_mut(&mut self) -> Option<&mut Theme> {
        let active = &self.active;
        self.themes.iter_mut().find(|theme| &theme.name == active)
    }

    /// Whether a theme has this name, in any case.
    pub fn has(&self, name: &str) -> bool {
        name.eq_ignore_ascii_case(SHAREPOINT)
            || self
                .themes
                .iter()
                .any(|t| t.name.eq_ignore_ascii_case(name))
    }

    /// `name`, or with a number after it if a theme has that name already.
    pub fn unique_name(&self, name: &str) -> String {
        let name = clean_name(name);
        let name = if name.is_empty() {
            "Theme".to_string()
        } else {
            name
        };
        if !self.has(&name) {
            return name;
        }
        (2..)
            .map(|number| format!("{name} ({number})"))
            .find(|candidate| !self.has(candidate))
            .unwrap_or(name)
    }

    /// Adds a theme, under a name of its own, and uses it.
    pub fn add(&mut self, mut theme: Theme) {
        theme.name = self.unique_name(&theme.name);
        self.active = theme.name.clone();
        self.themes.push(theme);
    }

    /// Uses the default theme, if there is one: for a window opened without a document.
    pub fn use_default(&mut self) {
        if let Some(default) = self.default.clone() {
            self.active = default;
        }
    }

    /// Removes the user's theme in use, and goes back to SharePoint's.
    pub fn remove_active(&mut self) {
        if self.default.as_deref() == Some(self.active.as_str()) {
            self.default = None;
        }
        self.themes.retain(|theme| theme.name != self.active);
        self.active = SHAREPOINT.to_string();
    }

    /// Renames the theme in use, if it is the user's and `name` is free; whether it did.
    pub fn rename_active(&mut self, name: &str) -> bool {
        let name = clean_name(name);
        let taken = self
            .themes
            .iter()
            .any(|theme| theme.name != self.active && theme.name.eq_ignore_ascii_case(&name));
        if name.is_empty() || taken || name.eq_ignore_ascii_case(SHAREPOINT) {
            return false;
        }
        let Some(theme) = self.active_mut() else {
            return false;
        };
        theme.name = name.clone();
        if self.default.as_deref() == Some(self.active.as_str()) {
            self.default = Some(name.clone());
        }
        self.active = name;
        true
    }

    /// The themes from the user's file. Without one, `paragraph_points` is the size of normal
    /// text from Settings › Options as it was before themes: other than SharePoint's, it
    /// becomes a theme of its own, so the page looks as it did.
    pub fn load(paragraph_points: Option<f32>) -> Self {
        let Some(path) = path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(_) => {
                let library = Self::from_paragraph_size(paragraph_points);
                // Once only: kept from now on, as the user's own theme.
                if library != Self::default() {
                    library.save();
                }
                library
            }
        }
    }

    fn from_paragraph_size(points: Option<f32>) -> Self {
        let mut library = Self::default();
        let Some(points) = points.filter(|points| (*points - 10.5).abs() > 0.01) else {
            return library;
        };
        let mut theme = Theme::sharepoint();
        let size = round_size(points * 4.0 / 3.0);
        theme.name = format!("SharePoint ({size} px text)");
        // Paragraphs and the headings that were the size of normal text.
        for index in [4, 5, PARAGRAPH] {
            theme.styles[index].size = size;
        }
        library.add(theme);
        library
    }

    fn parse(text: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let mut library = Self::default();
        let themes = value.get("themes").and_then(Value::as_array);
        for theme in themes.into_iter().flatten() {
            match Theme::from_json(theme) {
                Ok(theme) if !library.has(&theme.name) => library.themes.push(theme),
                Ok(_) => {}
                Err(error) => crate::log::log!("a saved theme could not be read: {error}"),
            }
        }
        if let Some(active) = value.get("active").and_then(Value::as_str)
            && library.themes.iter().any(|theme| theme.name == active)
        {
            library.active = active.to_string();
        }
        if let Some(default) = value.get("default").and_then(Value::as_str) {
            library.default = library
                .all()
                .into_iter()
                .map(|theme| theme.name)
                .find(|name| name.eq_ignore_ascii_case(default));
        }
        library
    }

    fn to_text(&self) -> String {
        let themes: Vec<Value> = self.themes.iter().map(Theme::to_json).collect();
        let mut value = json!({ "active": self.active, "themes": themes });
        if let Some(default) = &self.default {
            value["default"] = json!(default);
        }
        serde_json::to_string_pretty(&value).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(folder) = path.parent() {
            _ = std::fs::create_dir_all(folder);
        }
        if let Err(error) = std::fs::write(&path, self.to_text()) {
            crate::log::log!("could not save themes: {error}");
        }
    }
}

fn path() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(folder)
            .join(crate::app::APP_NAME)
            .join("themes.json"),
    )
}

/// A theme file, for import.
pub fn read_file(path: &std::path::Path) -> Result<Theme, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("It could not be read: {error}"))?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "It is not a theme file: its JSON is not valid.".to_string())?;
    Theme::from_json(&value)
}

/// Writes a theme to a file, for export.
pub fn write_file(theme: &Theme, path: &std::path::Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&theme.to_json()).unwrap_or_default() + "\n";
    std::fs::write(path, text).map_err(|error| format!("It could not be written: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_theme_is_kept_and_follows_its_theme() {
        let mut library = Library::default();
        let mut theme = Theme::sharepoint();
        theme.name = "Contoso".into();
        library.add(theme);
        library.default = Some("Contoso".into());
        library.active = SHAREPOINT.into();
        let read = Library::parse(&library.to_text());
        assert_eq!(read.default.as_deref(), Some("Contoso"));
        let mut read = read;
        read.use_default();
        assert_eq!(read.active, "Contoso");
        assert!(read.rename_active("Fabrikam"));
        assert_eq!(read.default.as_deref(), Some("Fabrikam"));
        read.remove_active();
        assert_eq!(read.default, None);
        // Without a default, the theme last used stays.
        let mut last = Library::parse(&library.to_text().replace("\"default\"", "\"x\""));
        last.use_default();
        assert_eq!(last.active, SHAREPOINT);
    }

    #[test]
    fn a_theme_survives_a_round_trip() {
        let mut theme = Theme::sharepoint();
        theme.name = "Contoso".into();
        theme.styles[0] = TextStyle {
            font: "Georgia".into(),
            color: [0x00, 0x33, 0x66],
            weight: 700,
            size: 32.5,
        };
        theme.styles[PARAGRAPH].weight = 300;
        let back = Theme::from_json(&theme.to_json()).unwrap();
        assert_eq!(back, theme);
    }

    #[test]
    fn missing_parts_are_sharepoints() {
        let value = json!({
            "name": "Partial",
            "styles": { "heading2": { "color": "#abc" } },
        });
        let theme = Theme::from_json(&value).unwrap();
        let sharepoint = Theme::sharepoint();
        assert_eq!(theme.styles[1].color, [0xaa, 0xbb, 0xcc]);
        assert_eq!(theme.styles[1].size, sharepoint.styles[1].size);
        assert_eq!(theme.styles[0], sharepoint.styles[0]);
    }

    #[test]
    fn a_quote_style_from_an_older_file_is_left_alone() {
        let value = json!({
            "name": "Older",
            "styles": { "quote": { "color": "not a color" }, "heading1": { "weight": 700 } },
        });
        let theme = Theme::from_json(&value).unwrap();
        assert_eq!(theme.styles[0].weight, 700);
        assert!(!theme.to_json()["styles"].as_object().unwrap().contains_key("quote"));
    }

    #[test]
    fn a_file_from_before_the_rename_is_read() {
        let value = json!({
            "format": "sharepoint-article-manager-theme",
            "name": "Older",
            "styles": { "heading1": { "weight": 700 } },
        });
        let theme = Theme::from_json(&value).unwrap();
        assert_eq!(theme.styles[0].weight, 700);
        assert_eq!(theme.to_json()["format"], FORMAT);
    }

    #[test]
    fn nonsense_is_refused() {
        for (value, part) in [
            (json!([1, 2]), "not a theme"),
            (json!({ "format": "other", "styles": {} }), "not a theme"),
            (json!({ "name": "x" }), "no styles"),
            (
                json!({ "styles": { "heading4": { "color": "blue" } } }),
                "Heading 4's color",
            ),
            (
                json!({ "styles": { "paragraph": { "size": 500 } } }),
                "Paragraph's size",
            ),
            (
                json!({ "styles": { "heading1": { "weight": "bold" } } }),
                "Heading 1's weight",
            ),
            (
                json!({ "styles": { "heading1": { "font": "" } } }),
                "Heading 1's font",
            ),
            (json!({ "version": 99, "styles": {} }), "newer version"),
        ] {
            let error = Theme::from_json(&value).unwrap_err();
            assert!(error.contains(part), "{error}");
        }
    }

    #[test]
    fn weights_and_sizes_are_rounded() {
        let value = json!({ "styles": { "paragraph": { "weight": 549, "size": 15.1 } } });
        let theme = Theme::from_json(&value).unwrap();
        assert_eq!(theme.paragraph().weight, 500);
        assert_eq!(theme.paragraph().size, 15.0);
    }

    #[test]
    fn font_names_cannot_break_out_of_css_or_xml() {
        assert_eq!(
            clean_font("  Brand\"; }</style> Sans "),
            "Brand /style Sans"
        );
        assert_eq!(
            font_stack("Georgia"),
            "\"Georgia\", \"Segoe UI\", \"Segoe UI Web (West European)\", system-ui, sans-serif"
        );
        let value = json!({ "name": "a\u{7}b", "styles": { "heading6": { "font": "x<y" } } });
        let theme = Theme::from_json(&value).unwrap();
        assert_eq!(
            (theme.name.as_str(), theme.styles[5].font.as_str()),
            ("ab", "xy")
        );
    }

    #[test]
    fn css_variables_are_in_rem() {
        let variables = Theme::sharepoint().css_variables();
        let get = |name: &str| variables.iter().find(|(n, _)| n == name).unwrap().1.clone();
        assert_eq!(get("--h1-size"), "1.75rem");
        assert_eq!(get("--body-size"), "0.875rem");
        assert!(!variables.iter().any(|(name, _)| name.starts_with("--quote")));
        assert_eq!(get("--h3-weight"), "600");
    }

    #[test]
    fn the_built_in_theme_shows_as_the_default() {
        let sharepoint = Theme::sharepoint();
        assert_eq!(sharepoint.display_name(), "SharePoint (Default)");
        // Saved and exported under its own name, so files from before still match it.
        assert_eq!(sharepoint.to_json()["name"], "SharePoint");
        let mut theme = Theme::sharepoint();
        theme.name = "Contoso".into();
        assert_eq!(theme.display_name(), "Contoso");
    }

    #[test]
    fn names_stay_unique() {
        let mut library = Library::default();
        let mut theme = Theme::sharepoint();
        library.add(theme.clone());
        assert_eq!(library.active, "SharePoint (2)");
        theme.name = "Contoso".into();
        library.add(theme.clone());
        library.add(theme);
        assert_eq!(library.active, "Contoso (2)");
        assert!(!library.rename_active("contoso"));
        assert!(!library.rename_active("sharepoint"));
        assert!(!library.rename_active("  "));
        assert!(library.rename_active("Fabrikam"));
        assert_eq!(library.active().name, "Fabrikam");
        library.remove_active();
        assert_eq!(library.active, SHAREPOINT);
        assert_eq!(library.themes.len(), 2);
    }

    #[test]
    fn a_library_survives_a_round_trip() {
        let mut library = Library::default();
        let mut theme = Theme::sharepoint();
        theme.name = "Contoso".into();
        theme.styles[PARAGRAPH].font = "Arial".into();
        library.add(theme);
        assert_eq!(Library::parse(&library.to_text()), library);
        assert_eq!(Library::parse("not json"), Library::default());
    }

    #[test]
    fn a_theme_file_survives_export_and_import() {
        let folder = std::env::temp_dir().join(format!("kb-theme-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut theme = Theme::sharepoint();
        theme.name = "Contoso".into();
        theme.styles[3].color = [1, 2, 3];
        let path = folder.join("Contoso.json");
        write_file(&theme, &path).unwrap();
        assert_eq!(read_file(&path).unwrap(), theme);
        // As Notepad may save it, with a byte order mark.
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::write(&path, format!("\u{feff}{text}")).unwrap();
        assert_eq!(read_file(&path).unwrap(), theme);
        std::fs::write(&path, "{ not json").unwrap();
        assert!(read_file(&path).unwrap_err().contains("not valid"));
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_old_paragraph_size_becomes_a_theme() {
        assert_eq!(Library::from_paragraph_size(None), Library::default());
        assert_eq!(Library::from_paragraph_size(Some(10.5)), Library::default());
        let library = Library::from_paragraph_size(Some(12.0));
        let theme = library.active();
        assert_eq!(theme.name, "SharePoint (16 px text)");
        assert_eq!(theme.paragraph().size, 16.0);
        assert_eq!(theme.styles[0].size, 28.0);
    }
}
