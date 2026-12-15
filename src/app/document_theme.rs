//! The document's own text theme: the name of the theme to use for it, kept with the document
//! in the `MarimbaMarkdownTheme` property of its front matter:
//!
//! ```yaml
//! MarimbaMarkdownTheme: Contoso
//! ```
//!
//! When the document is opened, and the user has a theme of that name, the editor uses it.

use super::dictionary::{lines, locate_key, read_scalar, separator, write_scalar};
use crate::markdown::{Properties, Property};

/// The property's name. Any case is read.
pub const KEY: &str = "MarimbaMarkdownTheme";
/// Its name when the app was called SharePoint Article Manager: still read, and renamed to
/// [`KEY`] when the document is opened (see [`renamed_old_keys`]).
pub const OLD_KEY: &str = "KBArticleManagerTheme";

pub fn is_key(key: &str) -> bool {
    let key = key.trim();
    key.eq_ignore_ascii_case(KEY) || key.eq_ignore_ascii_case(OLD_KEY)
}

/// A page's Markdown, as it is opened, with the dictionary and the theme under the names they
/// had when the app was called SharePoint Article Manager renamed: they are saved with the
/// new names.
pub fn renamed_old_keys(markdown: &str) -> String {
    use super::dictionary;
    dictionary::renamed_old_keys(
        markdown,
        &[(dictionary::OLD_KEY, dictionary::KEY), (OLD_KEY, KEY)],
    )
}

/// The name of the document's theme, if it has one.
pub fn name(properties: &Properties) -> Option<String> {
    let name = match properties {
        Properties::None => return None,
        Properties::Entries(entries) => read_scalar(
            &entries
                .iter()
                .find(|entry| is_key(&entry.key))?
                .value,
        ),
        Properties::Raw(yaml) => {
            let all = lines(yaml);
            let range = locate_key(&all, is_key)?;
            all[range.start]
                .split_once(':')
                .map_or_else(String::new, |(_, value)| read_scalar(value))
        }
    };
    (!name.is_empty()).then_some(name)
}

/// Makes `name` the document's theme. Without one, the property goes.
pub fn set(properties: &mut Properties, name: Option<&str>) {
    let name = name.map(str::trim).filter(|name| !name.is_empty());
    match properties {
        Properties::None => {
            if let Some(name) = name {
                *properties = Properties::Entries(vec![Property {
                    key: KEY.into(),
                    value: write_scalar(name),
                }]);
            }
        }
        Properties::Entries(entries) => {
            let first = entries.iter().position(|entry| is_key(&entry.key));
            match (first, name) {
                (Some(first), Some(name)) => {
                    if entries[first].key.trim().eq_ignore_ascii_case(OLD_KEY) {
                        entries[first].key = KEY.into();
                    }
                    entries[first].value = write_scalar(name);
                    // Only the one, should there be several.
                    let mut index = 0;
                    entries.retain(|entry| {
                        index += 1;
                        !is_key(&entry.key) || index - 1 == first
                    });
                }
                (None, Some(name)) => entries.push(Property {
                    key: KEY.into(),
                    value: write_scalar(name),
                }),
                (_, None) => {
                    entries.retain(|entry| !is_key(&entry.key));
                    if entries.is_empty() {
                        *properties = Properties::None;
                    }
                }
            }
        }
        Properties::Raw(yaml) => *yaml = with_name(yaml, name),
    }
}

/// `yaml` with its theme `name`, or without one.
fn with_name(yaml: &str, name: Option<&str>) -> String {
    let line = name.map(|name| format!("{KEY}: {}", write_scalar(name)));
    let mut all = lines(yaml);
    match (locate_key(&all, is_key), &line) {
        (Some(range), Some(line)) => {
            all.splice(range, [line.as_str()]);
        }
        (Some(range), None) => {
            all.drain(range);
        }
        (None, Some(line)) => {
            while all.last().is_some_and(|last| last.trim().is_empty()) {
                all.pop();
            }
            all.push(line);
        }
        (None, None) => {}
    }
    all.join(separator(yaml))
}

/// YAML without its theme, for the Document Properties page, where that is on its own.
pub fn without(yaml: &str) -> String {
    super::dictionary::without_key(yaml, is_key)
}

/// `edited`, which came from [`without`], with the theme of `yaml` put back.
pub fn put_back(edited: &str, yaml: &str) -> String {
    super::dictionary::put_back_key(edited, yaml, is_key)
}

/// Whether a property is one the Document Properties page shows in a section of its own.
pub fn is_hidden_key(key: &str) -> bool {
    is_key(key) || super::dictionary::is_key(key)
}

/// YAML as the Document Properties page shows it: without the dictionary and the theme.
pub fn shown(yaml: &str) -> String {
    without(&super::dictionary::without(yaml))
}

/// `edited`, which came from [`shown`], with the dictionary and the theme of `yaml` put back.
pub fn restore(edited: &str, yaml: &str) -> String {
    let no_dictionary = super::dictionary::without(yaml);
    super::dictionary::put_back(&put_back(edited, &no_dictionary), yaml)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{parse, serialize};

    #[test]
    fn the_theme_is_saved_and_read_back() {
        let mut page = parse("---\ntitle: Page\n---\n\nText\n");
        assert_eq!(name(&page.properties), None);
        set(&mut page.properties, Some("Contoso Blue"));
        let saved = serialize(&page);
        assert_eq!(
            saved,
            "---\ntitle: Page\nMarimbaMarkdownTheme: Contoso Blue\n---\n\nText\n"
        );
        assert_eq!(name(&parse(&saved).properties).as_deref(), Some("Contoso Blue"));
        set(&mut page.properties, None);
        assert_eq!(serialize(&page), "---\ntitle: Page\n---\n\nText\n");
    }

    #[test]
    fn names_yaml_would_misread_are_quoted() {
        let mut properties = Properties::None;
        set(&mut properties, Some("2026: Brand"));
        assert_eq!(name(&properties).as_deref(), Some("2026: Brand"));
        set(&mut properties, None);
        assert_eq!(properties, Properties::None);
    }

    #[test]
    fn complex_yaml_keeps_everything_else() {
        let yaml = "tags:\n  - a\nmarimbamarkdowntheme: 'Old'\nlast: 1";
        let mut properties = Properties::Raw(yaml.into());
        assert_eq!(name(&properties).as_deref(), Some("Old"));
        set(&mut properties, Some("New"));
        assert_eq!(
            properties,
            Properties::Raw("tags:\n  - a\nMarimbaMarkdownTheme: New\nlast: 1".into())
        );
        set(&mut properties, None);
        assert_eq!(properties, Properties::Raw("tags:\n  - a\nlast: 1".into()));
    }

    #[test]
    fn the_old_names_are_read_and_renamed() {
        let mut page = parse("---\nKBArticleManagerTheme: Blue\n---\n\nText\n");
        assert_eq!(name(&page.properties).as_deref(), Some("Blue"));
        set(&mut page.properties, Some("Green"));
        assert_eq!(serialize(&page), "---\nMarimbaMarkdownTheme: Green\n---\n\nText\n");
        assert_eq!(
            shown("title: A\nKBArticleManagerDictionary: Contoso\nKBArticleManagerTheme: Blue"),
            "title: A"
        );
        assert_eq!(
            renamed_old_keys(
                "---\nKBArticleManagerDictionary: Contoso\nKBArticleManagerTheme: 'Blue'\n---\nText"
            ),
            "---\nMarimbaMarkdownDictionary: Contoso\nMarimbaMarkdownTheme: 'Blue'\n---\nText"
        );
    }

    #[test]
    fn hidden_properties_survive_edits_to_the_rest() {
        let yaml = "tags:\n  - a\nMarimbaMarkdownDictionary: Contoso\nMarimbaMarkdownTheme: Blue\nlast: 1";
        let edited = shown(yaml);
        assert_eq!(edited, "tags:\n  - a\nlast: 1");
        assert_eq!(restore(&edited, yaml), yaml);
        assert_eq!(
            restore("tags:\n  - a\nlast: 2", yaml),
            "tags:\n  - a\nMarimbaMarkdownDictionary: Contoso\nMarimbaMarkdownTheme: Blue\nlast: 2"
        );
    }
}
