//! Property templates (Settings › Property Templates): named sets of document properties (YAML
//! front matter) that many documents share, applied to a document from Document Properties ›
//! Template. Applying one puts each of its properties in the document: one the document has
//! already takes the template's value, unless the template leaves that value empty, and the
//! document's other properties stay as they are.
//!
//! The user's templates are kept in `%APPDATA%\Marimba Markdown\property-templates.json`, and
//! each can be exported to, or imported from, a JSON file of its own (see `Template::to_json`).

use serde_json::{Value, json};
use std::path::PathBuf;

/// What a template file says it is, so other JSON is not taken for one.
pub const FORMAT: &str = "marimba-markdown-property-template";
/// The version of the template file's layout.
pub const VERSION: u64 = 1;
/// The longest template name kept.
pub const MAX_NAME: usize = 60;
/// The most text a template's YAML may have.
const MAX_YAML: usize = 64 * 1024;

/// A named set of properties, as the YAML between a document's `---` lines.
#[derive(Clone, Debug, PartialEq)]
pub struct Template {
    pub name: String,
    /// Lines end in `\n`.
    pub yaml: String,
}

impl Template {
    /// The template as a file to share.
    pub fn to_json(&self) -> Value {
        json!({
            "format": FORMAT,
            "version": VERSION,
            "name": self.name,
            "yaml": self.yaml,
        })
    }

    /// A template from a file, or what is wrong with it.
    pub fn from_json(value: &Value) -> Result<Self, String> {
        let object = value.as_object().ok_or("It is not a property template file.")?;
        match object.get("format") {
            Some(Value::String(format)) if format == FORMAT => {}
            None => {}
            _ => return Err("It is not a property template file.".into()),
        }
        if let Some(version) = object.get("version").and_then(Value::as_u64)
            && version > VERSION
        {
            return Err(
                "It was made by a newer version of the app. Update the app to import it.".into(),
            );
        }
        let name = object
            .get("name")
            .and_then(Value::as_str)
            .map(clean_name)
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Imported template".into());
        let yaml = match object.get("yaml") {
            Some(Value::String(yaml)) => clean_yaml(yaml),
            None => return Err("It has no properties.".into()),
            Some(_) => return Err("Its properties are not YAML text.".into()),
        };
        if let Some(problem) = yaml_problem(&yaml) {
            return Err(problem);
        }
        Ok(Self { name, yaml })
    }

    /// The names of its properties, in order.
    pub fn keys(&self) -> Vec<String> {
        blocks(&self.yaml).into_iter().map(|block| block.key).collect()
    }
}

/// A template name without control characters or extra spaces, and not too long.
pub fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !c.is_control()).collect();
    let words: Vec<&str> = kept.split_whitespace().collect();
    words.join(" ").chars().take(MAX_NAME).collect()
}

/// YAML as a template keeps it: lines ending in `\n`, without `---` lines, tabs or a BOM, and
/// without blank lines at either end.
pub fn clean_yaml(yaml: &str) -> String {
    let yaml = yaml
        .trim_start_matches('\u{feff}')
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    let lines: Vec<&str> = yaml
        .split('\n')
        .map(str::trim_end)
        .filter(|line| *line != "---" && *line != "...")
        .collect();
    let text = lines.join("\n");
    let text = text.trim_matches('\n').to_string();
    text.chars().take(MAX_YAML).collect()
}

/// One property of some YAML: its name, and its lines (the first, and those indented under it).
#[derive(Clone, Debug, PartialEq)]
struct Block {
    key: String,
    lines: Vec<String>,
    /// Whether it has no value: nothing after the colon, and nothing under it.
    empty: bool,
}

/// The name of the property a line starts, if it starts one.
fn key_of(line: &str) -> Option<&str> {
    if line.starts_with([' ', '\t', '#', '-']) {
        return None;
    }
    let (key, value) = line.split_once(':')?;
    let key = key.trim();
    (!key.is_empty() && (value.is_empty() || value.starts_with([' ', '\t']))).then_some(key)
}

/// Whether a line belongs to the property above it (or is blank, or a comment).
fn continues(line: &str) -> bool {
    line.trim().is_empty()
        || line.starts_with([' ', '\t'])
        || line.starts_with("- ")
        || line == "-"
        || line.starts_with('#')
}

/// The properties of some YAML, each with its lines. Lines before the first property (such as
/// comments) are left out.
fn blocks(yaml: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for line in yaml.lines() {
        match key_of(line) {
            Some(key) => blocks.push(Block {
                key: key.to_string(),
                lines: vec![line.to_string()],
                empty: line.split_once(':').is_some_and(|(_, value)| {
                    let value = value.trim();
                    value.is_empty() || value.starts_with('#')
                }),
            }),
            None => {
                if let Some(block) = blocks.last_mut() {
                    if !line.trim().is_empty() && !line.starts_with('#') {
                        block.empty = false;
                    }
                    block.lines.push(line.to_string());
                }
            }
        }
    }
    // Blank lines and comments at the end of a property are not part of its value.
    for block in &mut blocks {
        while block.lines.len() > 1
            && block
                .lines
                .last()
                .is_some_and(|line| line.trim().is_empty() || line.starts_with('#'))
        {
            block.lines.pop();
        }
    }
    blocks
}

/// What is wrong with YAML for a template, if anything: a line that is neither a property
/// (`name: value`), a line under one, nor a comment.
pub fn yaml_problem(yaml: &str) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut in_property = false;
    for (index, line) in yaml.lines().enumerate() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(key) = key_of(line) {
            if seen.iter().any(|known| known.eq_ignore_ascii_case(key)) {
                return Some(format!("Line {}: {key} is there more than once.", index + 1));
            }
            seen.push(key.to_string());
            in_property = true;
        } else if !(in_property && continues(line)) {
            return Some(format!(
                "Line {} is not a property. Write each as name: value, with lists and longer \
                 values indented under it.",
                index + 1
            ));
        }
    }
    None
}

/// What applying a template did.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Applied {
    /// The YAML of the document with the template's properties.
    pub yaml: String,
    /// The properties the document did not have.
    pub added: usize,
    /// The properties whose value the template changed.
    pub changed: usize,
}

/// `document` (a document's front-matter YAML) with the properties of `template`: each the
/// document has (in any case) takes the template's value, where it stays; the rest go at the
/// end. A property the template leaves empty is only added, so it never clears a value.
pub fn apply(document: &str, template: &str) -> Applied {
    let document = document.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = document.lines().map(str::to_string).collect();
    while lines.last().is_some_and(|line| line.trim().is_empty()) {
        lines.pop();
    }
    let mut applied = Applied::default();
    for block in blocks(template) {
        match locate(&lines, &block.key) {
            Some(range) => {
                if block.empty {
                    continue;
                }
                let before: Vec<&str> = lines[range.clone()].iter().map(String::as_str).collect();
                // Under the document's own spelling of the name.
                let mut new = block.lines.clone();
                if let Some(own) = lines[range.start].split_once(':').map(|(key, _)| key.trim())
                    && let Some((_, value)) = new[0].split_once(':')
                {
                    new[0] = format!("{own}:{value}");
                }
                if before != new.iter().map(String::as_str).collect::<Vec<_>>() {
                    applied.changed += 1;
                    lines.splice(range, new);
                }
            }
            None => {
                applied.added += 1;
                lines.extend(block.lines);
            }
        }
    }
    applied.yaml = lines.join("\n");
    applied
}

/// The lines property `key` takes up in `lines`, in any case.
fn locate(lines: &[String], key: &str) -> Option<std::ops::Range<usize>> {
    let start = lines
        .iter()
        .position(|line| key_of(line).is_some_and(|own| own.eq_ignore_ascii_case(key)))?;
    let mut end = start + 1;
    while end < lines.len() && key_of(&lines[end]).is_none() && continues(&lines[end]) {
        end += 1;
    }
    // Not the blank lines and comments before the next property.
    while end > start + 1 && (lines[end - 1].trim().is_empty() || lines[end - 1].starts_with('#'))
    {
        end -= 1;
    }
    Some(start..end)
}

/// The user's templates, and the one Settings › Property Templates shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub templates: Vec<Template>,
    /// The name of the template shown in Settings; None while there are none.
    pub active: Option<String>,
}

impl Library {
    /// The template shown in Settings.
    pub fn active(&self) -> Option<&Template> {
        let active = self.active.as_deref()?;
        self.templates.iter().find(|template| template.name == active)
    }

    pub fn active_mut(&mut self) -> Option<&mut Template> {
        let active = self.active.clone()?;
        self.templates.iter_mut().find(|template| template.name == active)
    }

    /// Where the template shown is in `templates`.
    pub fn active_index(&self) -> Option<usize> {
        let active = self.active.as_deref()?;
        self.templates.iter().position(|template| template.name == active)
    }

    /// Shows the template at `index`.
    pub fn choose(&mut self, index: usize) {
        if let Some(template) = self.templates.get(index) {
            self.active = Some(template.name.clone());
        }
    }

    /// Whether a template has this name, in any case.
    pub fn has(&self, name: &str) -> bool {
        self.templates
            .iter()
            .any(|template| template.name.eq_ignore_ascii_case(name))
    }

    /// `name`, or with a number after it if a template has that name already.
    pub fn unique_name(&self, name: &str) -> String {
        let name = clean_name(name);
        let name = if name.is_empty() {
            "Template".to_string()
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

    /// Adds a template, under a name of its own, and shows it.
    pub fn add(&mut self, mut template: Template) {
        template.name = self.unique_name(&template.name);
        self.active = Some(template.name.clone());
        self.templates.push(template);
    }

    /// Removes the template shown, and shows the one before it (or the first).
    pub fn remove_active(&mut self) {
        let Some(index) = self.active_index() else {
            return;
        };
        self.templates.remove(index);
        self.active = self
            .templates
            .get(index.saturating_sub(1))
            .map(|template| template.name.clone());
    }

    /// Renames the template shown, if `name` is free; whether it did.
    pub fn rename_active(&mut self, name: &str) -> bool {
        let name = clean_name(name);
        let active = self.active.clone();
        let taken = self.templates.iter().any(|template| {
            Some(&template.name) != active.as_ref() && template.name.eq_ignore_ascii_case(&name)
        });
        if name.is_empty() || taken {
            return false;
        }
        let Some(template) = self.active_mut() else {
            return false;
        };
        template.name = name.clone();
        self.active = Some(name);
        true
    }

    /// The templates from the user's file.
    pub fn load() -> Self {
        let Some(path) = path() else {
            return Self::default();
        };
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    fn parse(text: &str) -> Self {
        let Ok(value) = serde_json::from_str::<Value>(text) else {
            return Self::default();
        };
        let mut library = Self::default();
        let templates = value.get("templates").and_then(Value::as_array);
        for template in templates.into_iter().flatten() {
            match Template::from_json(template) {
                Ok(template) if !library.has(&template.name) => library.templates.push(template),
                Ok(_) => {}
                Err(error) => crate::log::log!("a saved property template could not be read: {error}"),
            }
        }
        library.active = value
            .get("active")
            .and_then(Value::as_str)
            .filter(|active| library.templates.iter().any(|t| t.name == *active))
            .map(str::to_string)
            .or_else(|| library.templates.first().map(|t| t.name.clone()));
        library
    }

    fn to_text(&self) -> String {
        let templates: Vec<Value> = self.templates.iter().map(Template::to_json).collect();
        let value = json!({ "active": self.active, "templates": templates });
        serde_json::to_string_pretty(&value).unwrap_or_default()
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(folder) = path.parent() {
            _ = std::fs::create_dir_all(folder);
        }
        if let Err(error) = std::fs::write(&path, self.to_text()) {
            crate::log::log!("could not save property templates: {error}");
        }
    }
}

fn path() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(
        PathBuf::from(folder)
            .join(crate::app::APP_NAME)
            .join("property-templates.json"),
    )
}

/// A template file, for import.
pub fn read_file(path: &std::path::Path) -> Result<Template, String> {
    let text =
        std::fs::read_to_string(path).map_err(|error| format!("It could not be read: {error}"))?;
    let value: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "It is not a property template file: its JSON is not valid.".to_string())?;
    Template::from_json(&value)
}

/// Writes a template to a file, for export.
pub fn write_file(template: &Template, path: &std::path::Path) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&template.to_json()).unwrap_or_default() + "\n";
    std::fs::write(path, text).map_err(|error| format!("It could not be written: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn template(name: &str, yaml: &str) -> Template {
        Template {
            name: name.into(),
            yaml: yaml.into(),
        }
    }

    #[test]
    fn templates_add_change_and_keep_properties() {
        let document = "title: Page\nauthor: Ann\nstatus: draft";
        let applied = apply(document, "status: published\ndepartment: IT\ntitle:");
        assert_eq!(
            applied.yaml,
            "title: Page\nauthor: Ann\nstatus: published\ndepartment: IT"
        );
        assert_eq!((applied.added, applied.changed), (1, 1));
    }

    #[test]
    fn empty_values_are_added_but_never_clear_one() {
        let applied = apply("Title: Page", "title:\nauthor:");
        assert_eq!(applied.yaml, "Title: Page\nauthor:");
        assert_eq!((applied.added, applied.changed), (1, 0));
    }

    #[test]
    fn lists_replace_lists_and_keep_the_documents_spelling() {
        let document = "Tags:\n  - old\n  - older\n\nlast: 1";
        let applied = apply(document, "tags:\n  - new\n# a comment\n");
        assert_eq!(applied.yaml, "Tags:\n  - new\n\nlast: 1");
        assert_eq!(applied.changed, 1);
        // Applying it again changes nothing.
        let again = apply(&applied.yaml, "tags:\n  - new");
        assert_eq!(again.yaml, applied.yaml);
        assert_eq!((again.added, again.changed), (0, 0));
    }

    #[test]
    fn an_empty_document_takes_the_whole_template() {
        let applied = apply("", "a: 1\nb:\n  - x");
        assert_eq!(applied.yaml, "a: 1\nb:\n  - x");
        assert_eq!(applied.added, 2);
    }

    #[test]
    fn yaml_problems_are_found() {
        assert_eq!(yaml_problem("a: 1\nb:\n  - x\n# note\n\nc: 'd'"), None);
        assert!(yaml_problem("  indented: first").is_some());
        assert!(yaml_problem("just text").is_some());
        assert!(yaml_problem("a: 1\nA: 2").unwrap().contains("more than once"));
    }

    #[test]
    fn yaml_is_cleaned() {
        assert_eq!(clean_yaml("\u{feff}---\r\na: 1  \r\n---\r\n\r\n"), "a: 1");
    }

    #[test]
    fn templates_survive_files() {
        let original = template("Contoso: KB", "audience: staff\ntags:\n  - kb");
        let read = Template::from_json(&original.to_json()).unwrap();
        assert_eq!(read, original);
        assert_eq!(read.keys(), ["audience", "tags"]);
        assert!(Template::from_json(&json!({ "format": "other", "yaml": "" })).is_err());
        assert!(Template::from_json(&json!({ "version": 99, "yaml": "" })).is_err());
        assert!(Template::from_json(&json!({ "yaml": "not a property" })).is_err());
    }

    #[test]
    fn the_library_keeps_names_unique() {
        let mut library = Library::default();
        library.add(template("KB", "a: 1"));
        library.add(template("kb", "b: 2"));
        assert_eq!(library.active.as_deref(), Some("kb (2)"));
        assert!(!library.rename_active("KB"));
        assert!(library.rename_active("Policies"));
        assert_eq!(library.active.as_deref(), Some("Policies"));
        library.remove_active();
        assert_eq!(library.active.as_deref(), Some("KB"));
        library.remove_active();
        assert_eq!(library.active, None);
        let text = {
            let mut library = Library::default();
            library.add(template("One", "a: 1"));
            library.add(template("Two", "b: 2"));
            library.choose(0);
            library.to_text()
        };
        let read = Library::parse(&text);
        assert_eq!(read.templates.len(), 2);
        assert_eq!(read.active.as_deref(), Some("One"));
    }
}
