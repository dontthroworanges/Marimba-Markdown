//! What the app remembers between sessions: the window's place and size, and the choices made
//! in the View tab. Kept as `key=value` lines in
//! `%APPDATA%\Marimba Markdown\settings.txt`.

use std::path::PathBuf;

/// Where the window was and whether it was maximized, in the terms of Win32's
/// GetWindowPlacement: the restored (normal) rectangle, in workspace pixels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Placement {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub maximized: bool,
}

impl Placement {
    /// Left, top, right, bottom, and 1 when maximized, separated by commas.
    pub fn parse(text: &str) -> Option<Self> {
        let numbers: Vec<i32> = text.split(',').filter_map(|n| n.trim().parse().ok()).collect();
        match numbers[..] {
            [left, top, right, bottom, maximized] if right > left && bottom > top => Some(Self {
                left,
                top,
                right,
                bottom,
                maximized: maximized != 0,
            }),
            _ => None,
        }
    }

    pub fn to_text(self) -> String {
        format!(
            "{},{},{},{},{}",
            self.left,
            self.top,
            self.right,
            self.bottom,
            u8::from(self.maximized)
        )
    }

    /// A little down and right, for a new window that leaves this one in sight.
    pub fn cascaded(self) -> Self {
        const STEP: i32 = 40;
        Self {
            left: self.left + STEP,
            top: self.top + STEP,
            right: self.right + STEP,
            bottom: self.bottom + STEP,
            ..self
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Settings {
    pub placement: Option<Placement>,
    pub theme: Option<String>,
    /// Settings › Options: new pictures are written in standard Markdown, not SharePoint's form.
    pub standard_pictures: bool,
    /// Settings › App Appearance: the accent color, "#RRGGBB", if not Windows'.
    pub accent: Option<String>,
    pub ribbon: Option<String>,
    pub dark_page: bool,
    pub explorer_width: Option<f64>,
    /// Settings › Options: show each heading's style in the Navigation pane.
    pub heading_styles: bool,
    /// Settings › Options: open the Document Editor pane at every start.
    pub document_editor: bool,
    /// Settings › Options: Apply in Document Properties › Theme without asking first.
    pub no_document_theme_warning: bool,
    /// Settings › Options: blank room kept below the caret, in percent of the window.
    pub cursor_space: Option<u8>,
    /// Settings › Options: Normal text's size in the visual editor, in points.
    pub paragraph_size: Option<f32>,
    /// Settings › Options › Pandoc: where it is, if not where it is usually installed.
    pub pandoc: Option<String>,
    /// Settings › About: do not check GitHub for a newer version when the app starts.
    pub no_update_check: bool,
    /// Report an Issue: open GitHub without saying first that it needs an account.
    pub no_issue_message: bool,
}

impl Settings {
    pub fn load() -> Self {
        // Settings saved before the app was renamed are read until they are next saved.
        [path(), old_path()]
            .into_iter()
            .flatten()
            .find_map(|path| std::fs::read_to_string(path).ok())
            .map(|text| Self::parse(&text))
            .unwrap_or_default()
    }

    /// Saves what differs from `previous`. Every window has its own copy of the settings, so the
    /// rest is left as another window may have saved it since.
    pub fn save_changes(&self, previous: &Self) {
        self.onto(previous, Self::load()).save();
    }

    /// `current` with what differs between `previous` and this.
    fn onto(&self, previous: &Self, mut current: Self) -> Self {
        macro_rules! take {
            ($($field:ident),*) => {
                $(if self.$field != previous.$field {
                    current.$field = self.$field.clone();
                })*
            };
        }
        take!(
            placement,
            theme,
            accent,
            standard_pictures,
            ribbon,
            dark_page,
            explorer_width,
            heading_styles,
            document_editor,
            no_document_theme_warning,
            cursor_space,
            paragraph_size,
            pandoc,
            no_update_check,
            no_issue_message
        );
        current
    }

    fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(folder) = path.parent() {
            _ = std::fs::create_dir_all(folder);
        }
        if let Err(error) = std::fs::write(&path, self.to_text()) {
            crate::log::log!("could not save settings: {error}");
        }
    }

    fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            match key.trim() {
                "window" => settings.placement = Placement::parse(value),
                "theme" => settings.theme = Some(value.to_string()),
                "accent" => settings.accent = Some(value.to_string()),
                "standard_pictures" => settings.standard_pictures = value == "1",
                "ribbon" => settings.ribbon = Some(value.to_string()),
                "dark_page" => settings.dark_page = value == "1",
                "explorer_width" => settings.explorer_width = value.parse().ok(),
                "heading_styles" => settings.heading_styles = value == "1",
                "document_editor" => settings.document_editor = value == "1",
                "no_document_theme_warning" => settings.no_document_theme_warning = value == "1",
                "cursor_space" => settings.cursor_space = value.parse().ok(),
                "paragraph_size" => settings.paragraph_size = value.parse().ok(),
                "pandoc" => settings.pandoc = Some(value.to_string()),
                "no_update_check" => settings.no_update_check = value == "1",
                "no_issue_message" => settings.no_issue_message = value == "1",
                _ => {}
            }
        }
        settings
    }

    fn to_text(&self) -> String {
        let mut text = String::new();
        if let Some(p) = self.placement {
            text += &format!("window={}\n", p.to_text());
        }
        if let Some(theme) = &self.theme {
            text += &format!("theme={theme}\n");
        }
        if let Some(accent) = &self.accent {
            text += &format!("accent={accent}\n");
        }
        text += &format!("standard_pictures={}\n", u8::from(self.standard_pictures));
        if let Some(ribbon) = &self.ribbon {
            text += &format!("ribbon={ribbon}\n");
        }
        text += &format!("dark_page={}\n", u8::from(self.dark_page));
        if let Some(width) = self.explorer_width {
            text += &format!("explorer_width={width}\n");
        }
        text += &format!("heading_styles={}\n", u8::from(self.heading_styles));
        text += &format!("document_editor={}\n", u8::from(self.document_editor));
        text += &format!(
            "no_document_theme_warning={}\n",
            u8::from(self.no_document_theme_warning)
        );
        if let Some(space) = self.cursor_space {
            text += &format!("cursor_space={space}\n");
        }
        if let Some(size) = self.paragraph_size {
            text += &format!("paragraph_size={size}\n");
        }
        if let Some(path) = &self.pandoc {
            text += &format!("pandoc={path}\n");
        }
        text += &format!("no_update_check={}\n", u8::from(self.no_update_check));
        text += &format!("no_issue_message={}\n", u8::from(self.no_issue_message));
        text
    }
}

fn path() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(folder).join(super::APP_NAME).join("settings.txt"))
}

/// Where settings were kept when the app was called KB Page Editor.
fn old_path() -> Option<PathBuf> {
    let folder = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(folder).join("KB Page Editor").join("settings.txt"))
}

#[repr(C)]
#[derive(Default)]
struct WindowPlacement {
    length: u32,
    flags: u32,
    show: u32,
    min_position: [i32; 2],
    max_position: [i32; 2],
    normal: [i32; 4],
}

#[link(name = "user32")]
unsafe extern "system" {
    fn GetWindowPlacement(window: isize, placement: *mut WindowPlacement) -> i32;
    fn SetWindowPlacement(window: isize, placement: *const WindowPlacement) -> i32;
}

/// From winuser.h.
const SW_SHOWNORMAL: u32 = 1;
const SW_SHOWMAXIMIZED: u32 = 3;

/// Where `window` is now, or None if Windows cannot say.
pub fn placement(window: isize) -> Option<Placement> {
    let mut placement = WindowPlacement {
        length: size_of::<WindowPlacement>() as u32,
        ..Default::default()
    };
    // SAFETY: `placement` is a WINDOWPLACEMENT with its length set, as the call requires.
    if unsafe { GetWindowPlacement(window, &mut placement) } == 0 {
        return None;
    }
    let [left, top, right, bottom] = placement.normal;
    Some(Placement {
        left,
        top,
        right,
        bottom,
        maximized: placement.show == SW_SHOWMAXIMIZED,
    })
}

/// Moves `window` back to where it was. Windows moves it onto a screen if that screen is gone.
pub fn restore(window: isize, saved: Placement) {
    let placement = WindowPlacement {
        length: size_of::<WindowPlacement>() as u32,
        flags: 0,
        show: if saved.maximized {
            SW_SHOWMAXIMIZED
        } else {
            SW_SHOWNORMAL
        },
        min_position: [-1, -1],
        max_position: [-1, -1],
        normal: [saved.left, saved.top, saved.right, saved.bottom],
    };
    // SAFETY: as above; the window is the app's own.
    if unsafe { SetWindowPlacement(window, &placement) } == 0 {
        crate::log::log!("could not restore the window placement");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        let settings = Settings {
            placement: Some(Placement {
                left: -1800,
                top: 40,
                right: -200,
                bottom: 1000,
                maximized: true,
            }),
            theme: Some("Dark".into()),
            accent: Some("#DA3B01".into()),
            standard_pictures: true,
            ribbon: Some("Classic Ribbon".into()),
            dark_page: true,
            explorer_width: Some(360.0),
            heading_styles: true,
            document_editor: true,
            no_document_theme_warning: true,
            cursor_space: Some(25),
            paragraph_size: Some(11.25),
            pandoc: Some(r"C:\My Tools\pandoc=3\pandoc.exe".into()),
            no_update_check: true,
            no_issue_message: true,
        };
        assert_eq!(Settings::parse(&settings.to_text()), settings);
    }

    #[test]
    fn a_window_saves_only_what_it_changed() {
        let opened = Settings::default();
        let here = Settings {
            heading_styles: true,
            ..opened.clone()
        };
        // Another window has chosen a theme since this one opened.
        let saved = Settings {
            theme: Some("Dark".into()),
            ..opened.clone()
        };
        assert_eq!(
            here.onto(&opened, saved),
            Settings {
                theme: Some("Dark".into()),
                heading_styles: true,
                ..opened
            }
        );
    }

    #[test]
    fn a_damaged_file_gives_defaults() {
        let settings = Settings::parse("window=1,2\nnonsense\nexplorer_width=wide");
        assert_eq!(settings, Settings::default());
    }
}
