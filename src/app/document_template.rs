//! The property template last applied to the document: its name, kept with the document in the
//! `MarimbaMarkdownPropTemplate` property of its front matter, as the dictionary and the theme
//! are:
//!
//! ```yaml
//! MarimbaMarkdownPropTemplate: Contoso KB
//! ```
//!
//! Document Properties › Properties Template › Apply sets it, and says which template it names.
//! It is not shown with the other properties, and is not exported.

use super::document_theme::{read_name, write_name};
use crate::markdown::Properties;

/// The property's name. Any case is read.
pub const KEY: &str = "MarimbaMarkdownPropTemplate";

pub fn is_key(key: &str) -> bool {
    key.trim().eq_ignore_ascii_case(KEY)
}

/// The name of the template last applied to the document, if one was.
pub fn name(properties: &Properties) -> Option<String> {
    read_name(properties, is_key)
}

/// Names the template applied to the document. Without one, the property goes.
pub fn set(properties: &mut Properties, name: Option<&str>) {
    write_name(properties, KEY, is_key, name);
}

/// YAML without the property, as for a template made from the document's properties.
pub fn without(yaml: &str) -> String {
    super::dictionary::without_key(yaml, is_key)
}

/// `edited`, which came from [`without`], with the property of `yaml` put back.
pub fn put_back(edited: &str, yaml: &str) -> String {
    super::dictionary::put_back_key(edited, yaml, is_key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::markdown::{parse, serialize};

    #[test]
    fn the_template_is_saved_and_read_back() {
        let mut page = parse("---\ntitle: Page\n---\n\nText\n");
        assert_eq!(name(&page.properties), None);
        set(&mut page.properties, Some("Contoso: KB"));
        let saved = serialize(&page);
        assert_eq!(
            saved,
            "---\ntitle: Page\nMarimbaMarkdownPropTemplate: \"Contoso: KB\"\n---\n\nText\n"
        );
        assert_eq!(name(&parse(&saved).properties).as_deref(), Some("Contoso: KB"));
        set(&mut page.properties, Some("Policies"));
        assert_eq!(
            serialize(&page),
            "---\ntitle: Page\nMarimbaMarkdownPropTemplate: Policies\n---\n\nText\n"
        );
    }

    #[test]
    fn complex_yaml_keeps_everything_else() {
        let mut properties = Properties::Raw("tags:\n  - a\nmarimbamarkdownproptemplate: Old".into());
        assert_eq!(name(&properties).as_deref(), Some("Old"));
        set(&mut properties, Some("New"));
        assert_eq!(
            properties,
            Properties::Raw("tags:\n  - a\nMarimbaMarkdownPropTemplate: New".into())
        );
    }
}
