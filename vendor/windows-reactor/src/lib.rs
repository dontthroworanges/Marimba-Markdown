#![doc = include_str!("../readme.md")]

mod app;
mod core;

/// kb-editor patch: timing lines appended to the file named by `KB_EDITOR_LOG` (the app's
/// development log), so the pump's work per keystroke can be measured in a release build.
pub(crate) fn perf_enabled() -> bool {
    perf_path().is_some()
}

fn perf_path() -> Option<&'static str> {
    static PATH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| std::env::var("KB_EDITOR_LOG").ok()).as_deref()
}

pub(crate) fn perf_log(line: std::fmt::Arguments) {
    use std::io::Write;
    let Some(path) = perf_path() else { return };
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        _ = writeln!(file, "        [reactor] {line}");
    }
}
/// kb-editor patch: what the application does to each native `FontIcon` Reactor makes, for
/// `FontIcon` views and `MenuItem::with_icon` alike, such as giving it an icon font of its own
/// (Reactor's `FontIcon` has no font family). Set once, before the first window.
static FONT_ICON_SETUP: std::sync::OnceLock<fn(&windows_core::IInspectable)> =
    std::sync::OnceLock::new();

/// kb-editor patch: sets what is done to each native `FontIcon` as it is made (see
/// `FONT_ICON_SETUP`). Only the first call counts.
pub fn set_font_icon_setup(setup: fn(&windows_core::IInspectable)) {
    _ = FONT_ICON_SETUP.set(setup);
}

/// kb-editor patch: a native `FontIcon` was just made.
pub(crate) fn font_icon_created(icon: &impl windows_core::Interface) {
    if let Some(setup) = FONT_ICON_SETUP.get()
        && let Ok(icon) = icon.cast::<windows_core::IInspectable>()
    {
        setup(&icon);
    }
}

/// kb-editor patch: colors put in the application's resources, such as "SystemAccentColor" and
/// its shades, which every WinUI accent brush is made from.
static APP_COLORS: std::sync::Mutex<Vec<(String, Color)>> = std::sync::Mutex::new(Vec::new());
static APP_RESOURCES_READY: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// kb-editor patch: sets app-wide colors, by resource key. Theme resources only follow entries
/// that were there from the start, so set every key before the first window. Later, on the UI
/// thread, they change at once, and brushes already made take them up the next time the theme
/// changes (switch the window's theme and back to refresh them).
pub fn set_app_colors(colors: &[(&str, Color)]) -> windows_core::Result<()> {
    {
        let mut all = APP_COLORS.lock().unwrap_or_else(|error| error.into_inner());
        for (key, color) in colors {
            match all.iter_mut().find(|(name, _)| name == key) {
                Some(entry) => entry.1 = *color,
                None => all.push((key.to_string(), *color)),
            }
        }
    }
    if APP_RESOURCES_READY.load(std::sync::atomic::Ordering::SeqCst) {
        native::apply_app_colors(None)?;
    }
    Ok(())
}

pub(crate) fn app_colors() -> Vec<(String, Color)> {
    APP_COLORS.lock().unwrap_or_else(|error| error.into_inner()).clone()
}

/// kb-editor patch: the application's resources are made, so colors can go straight in them.
pub(crate) fn app_resources_ready() {
    APP_RESOURCES_READY.store(true, std::sync::atomic::Ordering::SeqCst);
}

mod element;
mod generated;
mod native;
mod reference;
#[cfg(any(test, feature = "test"))]
pub mod test;

use generated::*;
#[cfg(test)]
pub(crate) use test::*;

pub use app::*;
pub use core::public::*;
pub use element::*;
pub use generated::public::*;
pub use reference::{
    set_window_close_guard, CompositionHostError, CompositionHostEvent, ElementObservation, ElementRef, FocusControl,
    FocusError, ImageSourceError, IntegrationError, ReferenceControl, SwapChainPanelError,
    SwapChainPanelEvent, WebView2Error, WindowRef,
};
pub use windows_time::{DateTime, TimeSpan};
