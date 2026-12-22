//! Settings › Theme Manager: choosing, making, renaming, deleting, importing and exporting text
//! themes, and changing the styles of the one in use (see `crate::themes`). What changes is
//! saved by `remember_choices`, and reaches the page with the other view settings.

use super::*;
use crate::themes::{self, Library, Theme};

impl Editor {
    /// The fonts to choose from for a style: those installed, and the style's own if it is not
    /// (as from a theme made on another computer), marked so. With the index of the style's.
    pub(super) fn font_choices(&self, font: &str) -> (Vec<String>, Option<usize>) {
        let mut fonts: Vec<String> = crate::fonts::installed().to_vec();
        let index = match fonts.iter().position(|f| f.eq_ignore_ascii_case(font)) {
            Some(index) => index,
            None => {
                fonts.insert(0, format!("{font} (not installed)"));
                0
            }
        };
        (fonts, Some(index))
    }

    /// The themes as saved, perhaps by another window since this one read them.
    pub(super) fn reload_text_themes(&mut self) {
        let themes = Library::load(None);
        *self.themes_saved.borrow_mut() = themes.clone();
        self.themes = themes;
        self.theme_name = self.themes.active().name;
    }

    fn use_text_theme(&mut self, name: String) {
        self.themes.active = name;
        self.theme_name = self.themes.active().name;
    }

    pub(super) fn choose_text_theme(&mut self, index: Option<usize>) {
        if let Some(theme) = index.and_then(|index| self.themes.all().into_iter().nth(index)) {
            self.use_text_theme(theme.name);
        }
    }

    /// The theme the document names, if the user has one of that name (in any case).
    fn document_theme(&self) -> Option<Theme> {
        let name = super::document_theme::name(&self.properties)?;
        self.themes
            .all()
            .into_iter()
            .find(|theme| theme.name.eq_ignore_ascii_case(&name))
    }

    /// Uses the theme the document names, as if chosen in Home › Styles, if the user has it.
    pub(super) fn apply_document_theme(&mut self) {
        if super::document_theme::name(&self.properties).is_none() {
            return;
        }
        if self.document_theme().is_none() {
            // Perhaps made or imported in another window since this one read the themes.
            self.reload_text_themes();
        }
        if let Some(theme) = self.document_theme() {
            if theme.name != self.themes.active().name {
                self.status = format!("Using the theme {}, as this document asks", theme.name);
            }
            self.use_text_theme(theme.name);
        }
    }

    /// The choices on the Document Properties page: None, every theme, and the theme the
    /// document names if the user has none of that name, marked so. With the index of the
    /// document's.
    pub(super) fn document_theme_choices(&self) -> (Vec<String>, usize) {
        let mut choices = vec!["None".to_string()];
        choices.extend(self.themes.all().iter().map(Theme::display_name));
        let index = match super::document_theme::name(&self.properties) {
            None => 0,
            Some(name) => match self
                .themes
                .all()
                .iter()
                .position(|theme| theme.name.eq_ignore_ascii_case(&name))
            {
                Some(index) => index + 1,
                None => {
                    choices.push(format!("{name} (not installed)"));
                    choices.len() - 1
                }
            },
        };
        (choices, index)
    }

    /// Whether Document Properties › Theme › Apply would change anything: put another theme in
    /// the document, or use the one it names, which is not in use.
    pub(super) fn can_apply_document_theme(&self) -> bool {
        let (choices, current) = self.document_theme_choices();
        let index = self.document_theme_choice.unwrap_or(current);
        let installed = index <= self.themes.all().len();
        if index >= choices.len() || !installed {
            return false;
        }
        index != current
            || self
                .document_theme()
                .is_some_and(|theme| theme.name != self.themes.active().name)
    }

    /// The theme chosen in Document Properties › Theme (Some(None) for None); None if what is
    /// chosen is the theme the document names, which the user does not have.
    fn chosen_document_theme(&self) -> Option<Option<String>> {
        let index = self
            .document_theme_choice
            .unwrap_or_else(|| self.document_theme_choices().1);
        match index {
            0 => Some(None),
            index => Some(Some(self.themes.all().get(index - 1)?.name.clone())),
        }
    }

    /// Document Properties › Theme › Apply. Naming another theme in the document saves it, so
    /// that is said first, unless the user chose not to be told.
    pub(super) fn apply_document_theme_choice(&mut self) {
        let Some(name) = self.chosen_document_theme() else {
            return;
        };
        let changes = super::document_theme::name(&self.properties).as_deref() != name.as_deref();
        if changes && self.options.ask_document_theme {
            if self.dialog.is_none() {
                self.dialog = Some(Dialog {
                    kind: DialogKind::ApplyDocumentTheme(name),
                    fields: vec![String::new()],
                });
            }
        } else {
            self.set_document_theme(name);
        }
    }

    /// Names the theme in the document (None: no theme), uses it, and saves the document if
    /// that changed it.
    pub(super) fn set_document_theme(&mut self, name: Option<String>) {
        self.document_theme_choice = None;
        let before = super::document_theme::name(&self.properties);
        let changed = before.as_deref() != name.as_deref();
        if changed {
            super::document_theme::set(&mut self.properties, name.as_deref());
            self.keep_change();
        }
        if let Some(name) = &name {
            self.status = format!("Applied the theme {name} to this document");
            self.use_text_theme(name.clone());
        } else if before.is_some() {
            self.status = "This document no longer names a theme".into();
        }
        if changed {
            self.save(false, None);
        }
    }

    /// Settings › Theme Manager › Default theme: the choices, "Last used" first, and the index
    /// of the one chosen.
    pub(super) fn default_theme_choices(&self) -> (Vec<String>, usize) {
        let all = self.themes.all();
        let mut choices = vec!["Last used theme".to_string()];
        choices.extend(all.iter().map(Theme::display_name));
        let index = self
            .themes
            .default
            .as_ref()
            .and_then(|name| all.iter().position(|theme| &theme.name == name))
            .map_or(0, |index| index + 1);
        (choices, index)
    }

    pub(super) fn choose_default_text_theme(&mut self, index: Option<usize>) {
        match index {
            Some(0) => self.themes.default = None,
            Some(index) => {
                if let Some(theme) = self.themes.all().into_iter().nth(index - 1) {
                    self.themes.default = Some(theme.name);
                }
            }
            None => {}
        }
    }

    /// A copy of the theme in use, to change.
    pub(super) fn new_text_theme(&mut self) {
        let mut theme = self.themes.active();
        theme.name = if theme.is_built_in() {
            "My theme".into()
        } else {
            format!("{} copy", theme.name)
        };
        self.themes.add(theme);
        self.theme_name = self.themes.active().name;
    }

    /// The name typed for the theme in use. It is used once it is one no other theme has.
    pub(super) fn rename_text_theme(&mut self, name: String) {
        if self.themes.active().is_built_in() {
            return;
        }
        self.themes.rename_active(&name);
        self.theme_name = name;
    }

    /// Why the name typed cannot be used, if it cannot.
    pub(super) fn theme_name_problem(&self) -> Option<&'static str> {
        let name = themes::clean_name(&self.theme_name);
        let active = self.themes.active();
        if active.is_built_in() || name == active.name {
            None
        } else if name.is_empty() {
            Some("A theme needs a name.")
        } else {
            Some("Another theme has this name.")
        }
    }

    pub(super) fn ask_to_delete_text_theme(&mut self) {
        let theme = self.themes.active();
        if !theme.is_built_in() && self.dialog.is_none() {
            self.dialog = Some(Dialog {
                kind: DialogKind::DeleteTheme(theme.name),
                fields: Vec::new(),
            });
        }
    }

    /// Deletes the theme of this name, if it is still the one in use.
    pub(super) fn delete_text_theme(&mut self, name: &str) {
        if self.themes.active == name {
            self.themes.remove_active();
            self.theme_name = self.themes.active().name;
            self.theme_style_open = None;
        }
    }

    pub(super) fn import_text_theme(&mut self) {
        let Some(path) = file_dialog()
            .set_title("Import theme")
            .add_filter("Theme", &["json"])
            .pick_file()
        else {
            return;
        };
        match themes::read_file(&path) {
            Ok(theme) => {
                // An imported copy of the built-in theme is a theme of the user's.
                self.themes.add(theme);
                self.theme_name = self.themes.active().name;
                self.theme_style_open = None;
                self.status = format!("Imported the theme {}", self.theme_name);
            }
            Err(error) => self.report(format!(
                "{} could not be imported. {error}",
                file_name(&path)
            )),
        }
    }

    pub(super) fn export_text_theme(&mut self) {
        let theme = self.themes.active();
        let Some(mut path) = file_dialog()
            .set_title("Export theme")
            .set_file_name(format!("{}.json", file_safe(&theme.name)))
            .add_filter("Theme", &["json"])
            .save_file()
        else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("json");
        }
        match themes::write_file(&theme, &path) {
            Ok(()) => self.status = format!("Exported the theme to {}", file_name(&path)),
            Err(error) => self.report(format!(
                "The theme could not be exported to {}. {error}",
                file_name(&path)
            )),
        }
    }

    /// Changes a style of the user's theme in use. (The built-in theme's controls are off.)
    fn change_style(&mut self, index: usize, change: impl FnOnce(&mut themes::TextStyle)) {
        if let Some(style) = self
            .themes
            .active_mut()
            .and_then(|theme| theme.styles.get_mut(index))
        {
            change(style);
        }
    }

    pub(super) fn set_theme_font(&mut self, index: usize, choice: Option<usize>) {
        let Some(current) = self
            .themes
            .active()
            .styles
            .get(index)
            .map(|s| s.font.clone())
        else {
            return;
        };
        let (fonts, _) = self.font_choices(&current);
        // The first choice may be the style's own font, which is not installed: no change.
        let Some(font) = choice
            .and_then(|choice| fonts.get(choice))
            .filter(|font| crate::fonts::is_installed(font))
        else {
            return;
        };
        let font = themes::clean_font(font);
        self.change_style(index, |style| style.font = font);
    }

    pub(super) fn set_theme_weight(&mut self, index: usize, choice: Option<usize>) {
        if let Some(&(weight, _)) = choice.and_then(|choice| themes::WEIGHTS.get(choice)) {
            self.change_style(index, |style| style.weight = weight);
        }
    }

    pub(super) fn set_theme_size(&mut self, index: usize, size: Option<f64>) {
        // An empty or unreadable box changes nothing.
        if let Some(size) = size.filter(|size| size.is_finite()) {
            let size = themes::round_size(size as f32);
            self.change_style(index, |style| style.size = size);
        }
    }

    pub(super) fn set_theme_color(&mut self, index: usize, color: Color) {
        self.change_style(index, |style| style.color = [color.r, color.g, color.b]);
    }

    pub(super) fn reset_theme_style(&mut self, index: usize) {
        if let Some(sharepoint) = Theme::sharepoint().styles.get(index).cloned() {
            self.change_style(index, |style| *style = sharepoint);
        }
    }
}

/// A theme's name as a file name: without the characters Windows does not allow in one.
pub(super) fn file_safe(name: &str) -> String {
    let safe: String = name
        .chars()
        .map(|c| if "<>:\"/\\|?*".contains(c) { '-' } else { c })
        .collect();
    let safe = safe.trim().trim_end_matches('.').to_string();
    if safe.is_empty() {
        "Theme".into()
    } else {
        safe
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn theme_names_become_file_names() {
        assert_eq!(super::file_safe("Contoso: Blue/Gray"), "Contoso- Blue-Gray");
        assert_eq!(super::file_safe(" ... "), "Theme");
    }
}
