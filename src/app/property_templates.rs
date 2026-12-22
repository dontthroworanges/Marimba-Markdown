//! Settings › Property Templates: making, renaming, deleting, importing and exporting sets of
//! document properties (see `crate::property_templates`), and Document Properties › Properties
//! Template, which applies one to the open document. The name and YAML of the template shown
//! are a draft until Save; the rest is saved by `remember_choices` as it changes.

use super::*;
use crate::property_templates::{self as templates, Library, Template};

/// What to do once the shown template's unsaved changes are saved or dropped.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum TemplateAction {
    /// Show the template at this index.
    Choose(usize),
    /// Make a new template (true: from the document's properties).
    New(bool),
    Import,
    /// Close the window.
    Close,
}

impl Editor {
    /// The templates as saved, perhaps by another window since this one read them. Not while
    /// the template shown has unsaved changes, which would be lost.
    pub(super) fn reload_property_templates(&mut self) {
        if self.template_draft_changed() {
            return;
        }
        let library = Library::load();
        *self.property_templates_saved.borrow_mut() = library.clone();
        self.property_templates = library;
        self.reset_template_draft();
        self.document_template_choice = None;
    }

    /// The name and YAML boxes show the template as saved.
    fn reset_template_draft(&mut self) {
        let active = self.property_templates.active().cloned();
        self.property_template_name = active.as_ref().map(|t| t.name.clone()).unwrap_or_default();
        self.property_template_yaml = active.map(|t| t.yaml).unwrap_or_default();
    }

    /// Whether the name or YAML typed differ from the template shown, as saved.
    pub(super) fn template_draft_changed(&self) -> bool {
        self.property_templates.active().is_some_and(|active| {
            templates::clean_name(&self.property_template_name) != active.name
                || self.property_template_yaml != active.yaml
        })
    }

    /// Whether Save would save: there are changes, and the name can be used.
    pub(super) fn can_save_property_template(&self) -> bool {
        self.template_draft_changed() && self.template_name_problem().is_none()
    }

    /// Settings › Property Templates › Save: the name and YAML typed become the template's,
    /// and are written to the file straight away. Whether it saved.
    pub(super) fn save_property_template(&mut self) -> bool {
        if !self.can_save_property_template() {
            return false;
        }
        let name = templates::clean_name(&self.property_template_name);
        self.property_templates.rename_active(&name);
        let yaml = self.property_template_yaml.clone();
        if let Some(template) = self.property_templates.active_mut() {
            template.yaml = yaml;
        }
        self.property_templates.save();
        *self.property_templates_saved.borrow_mut() = self.property_templates.clone();
        self.reset_template_draft();
        self.status = format!("Saved the property template {name}");
        true
    }

    /// Settings › Property Templates › Discard changes.
    pub(super) fn discard_template_changes(&mut self) {
        self.reset_template_draft();
    }

    /// Does `action`, after asking about the shown template's unsaved changes, if it has any.
    pub(super) fn after_template_changes(&mut self, action: TemplateAction) {
        if !self.template_draft_changed() {
            self.run_template_action(action);
        } else if self.dialog.is_none() {
            self.dialog = Some(Dialog {
                kind: DialogKind::UnsavedPropertyTemplate(action),
                fields: Vec::new(),
            });
        }
    }

    /// The answer to `DialogKind::UnsavedPropertyTemplate`.
    pub(super) fn resolve_unsaved_template(
        &mut self,
        result: ContentDialogResult,
        action: TemplateAction,
    ) {
        match result {
            ContentDialogResult::Primary => {
                if !self.save_property_template() {
                    // The name cannot be used: show it, rather than go on and lose the changes.
                    self.settings = Some(SettingsCategory::Templates);
                    self.report(
                        "The property template could not be saved: its name is empty or another \
                         template has it. Change the name, then select Save."
                            .into(),
                    );
                    self.template_chooser_key += 1;
                    return;
                }
                self.run_template_action(action);
            }
            ContentDialogResult::Secondary => {
                self.reset_template_draft();
                self.run_template_action(action);
            }
            // Cancelled: the template list goes back to the template shown.
            _ => self.template_chooser_key += 1,
        }
    }

    fn run_template_action(&mut self, action: TemplateAction) {
        match action {
            TemplateAction::Choose(index) => {
                self.property_templates.choose(index);
                self.reset_template_draft();
            }
            TemplateAction::New(from_document) => self.new_property_template(from_document),
            TemplateAction::Import => self.import_property_template(),
            TemplateAction::Close => self.confirm_discard(Pending::Close),
        }
    }

    pub(super) fn choose_property_template(&mut self, index: Option<usize>) {
        if let Some(index) = index
            && Some(index) != self.property_templates.active_index()
        {
            self.after_template_changes(TemplateAction::Choose(index));
        }
    }

    /// The document's properties as YAML, without its dictionary (its words are its own) or
    /// the template applied to it.
    fn properties_yaml(&self) -> String {
        let yaml = dictionary::without(&self.all_properties_yaml());
        templates::clean_yaml(&document_template::without(&yaml))
    }

    /// The document's properties as YAML, as they are saved, with lines ending in `\n`.
    fn all_properties_yaml(&self) -> String {
        match &self.properties {
            Properties::None => String::new(),
            Properties::Entries(entries) => entries
                .iter()
                .filter(|entry| !entry.key.trim().is_empty())
                .map(|entry| {
                    if entry.value.is_empty() {
                        format!("{}:", entry.key.trim())
                    } else {
                        format!("{}: {}", entry.key.trim(), entry.value)
                    }
                })
                .collect::<Vec<_>>()
                .join("\n"),
            Properties::Raw(yaml) => yaml.replace("\r\n", "\n").replace('\r', "\n"),
        }
    }

    /// Whether the document has properties to make a template from (in the visual editor,
    /// where they are up to date).
    pub(super) fn can_make_template_from_document(&self) -> bool {
        self.mode == Mode::Visual && !self.properties_yaml().is_empty()
    }

    /// A new template: empty, or with the document's properties. Saved straight away.
    fn new_property_template(&mut self, from_document: bool) {
        let yaml = if from_document {
            if !self.can_make_template_from_document() {
                return;
            }
            self.properties_yaml()
        } else {
            String::new()
        };
        let name = match (&self.path, from_document) {
            (Some(path), true) => format!(
                "{} properties",
                path.file_stem().map_or_else(String::new, |stem| stem.to_string_lossy().into())
            ),
            _ => "My template".to_string(),
        };
        self.property_templates.add(Template { name, yaml });
        self.reset_template_draft();
    }

    /// The name typed for the template shown, until Save.
    pub(super) fn rename_property_template(&mut self, name: String) {
        self.property_template_name = name;
    }

    /// Why the name typed cannot be used, if it cannot.
    pub(super) fn template_name_problem(&self) -> Option<&'static str> {
        let name = templates::clean_name(&self.property_template_name);
        let active = self.property_templates.active()?;
        if name.is_empty() {
            Some("A template needs a name.")
        } else if self.property_templates.templates.iter().any(|template| {
            template.name != active.name && template.name.eq_ignore_ascii_case(&name)
        }) {
            Some("Another template has this name.")
        } else {
            None
        }
    }

    /// The YAML typed for the template shown (whose lines end in carriage returns), until Save.
    pub(super) fn set_property_template_yaml(&mut self, text: &str) {
        let yaml = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.property_templates.active().is_some() {
            self.property_template_yaml = yaml;
        }
    }

    pub(super) fn ask_to_delete_property_template(&mut self) {
        if let Some(template) = self.property_templates.active()
            && self.dialog.is_none()
        {
            self.dialog = Some(Dialog {
                kind: DialogKind::DeletePropertyTemplate(template.name.clone()),
                fields: Vec::new(),
            });
        }
    }

    /// Deletes the template of this name, if it is still the one shown, with its changes.
    pub(super) fn delete_property_template(&mut self, name: &str) {
        if self.property_templates.active.as_deref() == Some(name) {
            self.property_templates.remove_active();
            self.reset_template_draft();
            self.document_template_choice = None;
        }
    }

    fn import_property_template(&mut self) {
        let Some(path) = file_dialog()
            .set_title("Import property template")
            .add_filter("Property template", &["json"])
            .pick_file()
        else {
            return;
        };
        match templates::read_file(&path) {
            Ok(template) => {
                self.property_templates.add(template);
                self.reset_template_draft();
                self.status = format!("Imported the property template {}", self.property_template_name);
            }
            Err(error) => self.report(format!(
                "{} could not be imported. {error}",
                file_name(&path)
            )),
        }
    }

    /// Exports the template as it shows, unsaved changes and all (its saved name, if the name
    /// typed cannot be used).
    pub(super) fn export_property_template(&mut self) {
        let Some(mut template) = self.property_templates.active().cloned() else {
            return;
        };
        if self.template_name_problem().is_none() {
            template.name = templates::clean_name(&self.property_template_name);
        }
        template.yaml = templates::clean_yaml(&self.property_template_yaml);
        let Some(mut path) = file_dialog()
            .set_title("Export property template")
            .set_file_name(format!("{}.json", super::text_themes::file_safe(&template.name)))
            .add_filter("Property template", &["json"])
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("json");
        }
        match templates::write_file(&template, &path) {
            Ok(()) => {
                self.status = format!("Exported the property template to {}", file_name(&path));
            }
            Err(error) => self.report(format!(
                "The property template could not be exported to {}. {error}",
                file_name(&path)
            )),
        }
    }

    /// Document Properties › Properties Template: the template chosen, by index in the list.
    /// None until one is chosen: the list then says to select one, so a template showing in it
    /// is never taken for one already applied (that is said under it).
    pub(super) fn document_template_index(&self) -> Option<usize> {
        let count = self.property_templates.templates.len();
        self.document_template_choice.filter(|&index| index < count)
    }

    /// The template Document Properties › Properties Template › Apply would apply, and what is
    /// wrong with its YAML, if anything.
    pub(super) fn document_template(&self) -> Option<(&Template, Option<String>)> {
        let template = self
            .property_templates
            .templates
            .get(self.document_template_index()?)?;
        Some((template, templates::yaml_problem(&template.yaml)))
    }

    /// The template last applied to the document, and whether the user still has it.
    pub(super) fn applied_template(&self) -> Option<(String, bool)> {
        let name = document_template::name(&self.properties)?;
        let have = self.property_templates.has(&name);
        Some((name, have))
    }

    /// Document Properties › Properties Template › Apply: the template's properties in the
    /// document, and its name in the document's `MarimbaMarkdownPropTemplate` property. As with
    /// other changes to its properties, it is saved with the document.
    pub(super) fn apply_document_template(&mut self) {
        if self.mode != Mode::Visual {
            return;
        }
        let Some((template, problem)) = self.document_template() else {
            return;
        };
        let name = template.name.clone();
        if let Some(problem) = problem {
            self.report(format!(
                "The property template {name} could not be applied. {problem} Fix it in \
                 Settings › Property Templates."
            ));
            return;
        }
        // The template's own record of a template, should it have one, is not the document's.
        let yaml = document_template::without(&template.yaml);
        let before = self.all_properties_yaml();
        let applied = templates::apply(&before, &yaml);
        let renamed = document_template::name(&self.properties).as_deref() != Some(name.as_str());
        // The list says to select a template again; what was applied is said under it.
        self.document_template_choice = None;
        if applied.added == 0 && applied.changed == 0 && !renamed {
            self.status = format!("This document already has the properties of {name}");
            return;
        }
        let theme_before = document_theme::name(&self.properties);
        self.properties = parse(&format!("---\n{}\n---\n", applied.yaml)).properties;
        document_template::set(&mut self.properties, Some(&name));
        self.keep_change();
        if document_theme::name(&self.properties) != theme_before {
            self.document_theme_choice = None;
            self.apply_document_theme();
        }
        let count = |number: usize, what: &str| match number {
            0 => None,
            1 => Some(format!("1 property {what}")),
            number => Some(format!("{number} properties {what}")),
        };
        let what: Vec<String> = [count(applied.added, "added"), count(applied.changed, "changed")]
            .into_iter()
            .flatten()
            .collect();
        self.status = if what.is_empty() {
            format!("Applied the template {name}: its properties were already here")
        } else {
            format!("Applied the template {name}: {}", what.join(", "))
        };
    }
}
