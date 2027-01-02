//! Light and dark themes, the accent color (Windows' or one chosen in Settings › App Appearance), and
//! the colors the app picks itself.
//!
//! Most of the window follows the theme through WinUI theme brushes (`Brush::Theme`), which XAML
//! resolves for each element. A few colors have to be picked here instead: the title and tab
//! text and the window buttons (over Mica), and the ribbon's highlight colors, which are set as
//! theme resource overrides and so must be fixed colors.

use crate::winui as native;
use std::cell::Cell;
use windows_core::{Interface, Result};
use windows_reactor::Color;

/// The theme the user picked in View › Theme.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ThemeChoice {
    /// Follow the Windows app mode (Settings › Personalization › Colors).
    #[default]
    System,
    Light,
    Dark,
}

pub const THEMES: [(&str, ThemeChoice); 3] = [
    ("Use system setting", ThemeChoice::System),
    ("Light", ThemeChoice::Light),
    ("Dark", ThemeChoice::Dark),
];

/// Settings › App Appearance › Accent color: Windows', or one of `ACCENTS`.
pub const ACCENT_CHOICES: [&str; 2] = ["Use Windows accent color", "Custom"];

/// The 48 "Windows colors", in the order Windows Settings shows them.
#[rustfmt::skip]
pub const ACCENTS: [(&str, Color); 48] = [
    ("Yellow gold", Color::rgb(0xFF, 0xB9, 0x00)),
    ("Gold", Color::rgb(0xFF, 0x8C, 0x00)),
    ("Orange bright", Color::rgb(0xF7, 0x63, 0x0C)),
    ("Orange dark", Color::rgb(0xCA, 0x50, 0x10)),
    ("Rust", Color::rgb(0xDA, 0x3B, 0x01)),
    ("Pale rust", Color::rgb(0xEF, 0x69, 0x50)),
    ("Brick red", Color::rgb(0xD1, 0x34, 0x38)),
    ("Mod red", Color::rgb(0xFF, 0x43, 0x43)),
    ("Pale red", Color::rgb(0xE7, 0x48, 0x56)),
    ("Red", Color::rgb(0xE8, 0x11, 0x23)),
    ("Rose bright", Color::rgb(0xEA, 0x00, 0x5E)),
    ("Rose", Color::rgb(0xC3, 0x00, 0x52)),
    ("Plum light", Color::rgb(0xE3, 0x00, 0x8C)),
    ("Plum", Color::rgb(0xBF, 0x00, 0x77)),
    ("Orchid light", Color::rgb(0xC2, 0x39, 0xB3)),
    ("Orchid", Color::rgb(0x9A, 0x00, 0x89)),
    ("Navy blue", Color::rgb(0x00, 0x78, 0xD4)),
    ("Navy blue dark", Color::rgb(0x00, 0x63, 0xB1)),
    ("Purple shadow", Color::rgb(0x8E, 0x8C, 0xD8)),
    ("Purple shadow dark", Color::rgb(0x6B, 0x69, 0xD6)),
    ("Iris pastel", Color::rgb(0x87, 0x64, 0xB8)),
    ("Iris spring", Color::rgb(0x74, 0x4D, 0xA9)),
    ("Violet red light", Color::rgb(0xB1, 0x46, 0xC2)),
    ("Violet red", Color::rgb(0x88, 0x17, 0x98)),
    ("Cool blue bright", Color::rgb(0x00, 0x99, 0xBC)),
    ("Cool blue", Color::rgb(0x2D, 0x7D, 0x9A)),
    ("Seafoam", Color::rgb(0x00, 0xB7, 0xC3)),
    ("Seafoam teal", Color::rgb(0x03, 0x83, 0x87)),
    ("Mint light", Color::rgb(0x00, 0xB2, 0x94)),
    ("Mint dark", Color::rgb(0x01, 0x85, 0x74)),
    ("Turf green", Color::rgb(0x00, 0xCC, 0x6A)),
    ("Sport green", Color::rgb(0x10, 0x89, 0x3E)),
    ("Gray", Color::rgb(0x7A, 0x75, 0x74)),
    ("Gray brown", Color::rgb(0x5D, 0x5A, 0x58)),
    ("Steel blue", Color::rgb(0x68, 0x76, 0x8A)),
    ("Metal blue", Color::rgb(0x51, 0x5C, 0x6B)),
    ("Pale moss", Color::rgb(0x56, 0x7C, 0x73)),
    ("Moss", Color::rgb(0x48, 0x68, 0x60)),
    ("Meadow green", Color::rgb(0x49, 0x82, 0x05)),
    ("Green", Color::rgb(0x10, 0x7C, 0x10)),
    ("Overcast", Color::rgb(0x76, 0x76, 0x76)),
    ("Storm", Color::rgb(0x4C, 0x4A, 0x48)),
    ("Blue gray", Color::rgb(0x69, 0x79, 0x7E)),
    ("Gray dark", Color::rgb(0x4A, 0x54, 0x59)),
    ("Liddy green", Color::rgb(0x64, 0x7C, 0x64)),
    ("Sage", Color::rgb(0x52, 0x5E, 0x54)),
    ("Camouflage desert", Color::rgb(0x84, 0x75, 0x45)),
    ("Camouflage", Color::rgb(0x7E, 0x73, 0x5F)),
];

/// WinUI's accent colors, which its accent brushes are made from (buttons, switches, links,
/// selection marks): each one's resource key, how far a chosen color is blended towards white
/// (above 0) or black (below 0) for it, and Windows' own shade.
const SHADES: [(&str, f64, native::UIColorType); 7] = [
    ("SystemAccentColor", 0.0, native::UIColorType::Accent),
    ("SystemAccentColorLight1", 0.25, native::UIColorType::AccentLight1),
    ("SystemAccentColorLight2", 0.5, native::UIColorType::AccentLight2),
    ("SystemAccentColorLight3", 0.7, native::UIColorType::AccentLight3),
    ("SystemAccentColorDark1", -0.2, native::UIColorType::AccentDark1),
    ("SystemAccentColorDark2", -0.4, native::UIColorType::AccentDark2),
    ("SystemAccentColorDark3", -0.6, native::UIColorType::AccentDark3),
];

/// Windows' default accent blue, used if the accent color cannot be read.
const DEFAULT_ACCENT: Color = Color::rgb(0x00, 0x78, 0xD4);
/// The Mica backdrop's base tone in each theme (before the wallpaper tints it), for the
/// window buttons' faded (inactive) color.
const LIGHT_MICA: Color = Color::rgb(0xF3, 0xF3, 0xF3);
const DARK_MICA: Color = Color::rgb(0x20, 0x20, 0x20);
/// WinUI's text colors and the tertiary background the ribbon uses (SolidBackgroundFillColor
/// Tertiary), for the colors below that must contrast with them.
const LIGHT_TEXT: Color = Color::rgb(0x1B, 0x1B, 0x1B);
const DARK_TEXT: Color = Color::rgb(0xFF, 0xFF, 0xFF);
const LIGHT_RIBBON: Color = Color::rgb(0xF9, 0xF9, 0xF9);
const DARK_RIBBON: Color = Color::rgb(0x28, 0x28, 0x28);

/// The colors the app chooses itself for the current theme and accent.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// The accent color.
    pub band: Color,
    /// What the title and tabs sit on: the Mica backdrop's tone.
    pub band_seen: Color,
    /// The fill behind the title and tabs: none, so Mica shows through.
    pub band_fill: Color,
    /// Text and icons in the title and tabs: the theme's text color.
    pub on_band: Color,
    pub band_hover: Color,
    pub band_pressed: Color,
    /// The selected tab's label, on the ribbon-colored tab.
    pub selected_tab: Color,
    /// A ribbon button whose formatting is on at the caret.
    pub active: Color,
    pub active_border: Color,
}

impl Palette {
    pub fn new(dark: bool, accent: Color) -> Self {
        let (ribbon, text) = if dark {
            (DARK_RIBBON, DARK_TEXT)
        } else {
            (LIGHT_RIBBON, LIGHT_TEXT)
        };
        // The accent reads on the ribbon when it is dark on a light ribbon or light on a dark one.
        let selected_tab = if is_light(accent) == dark {
            accent
        } else {
            text
        };
        Self {
            dark,
            band: accent,
            // No color of its own: Mica shows through the title and tabs, as it does the
            // rest of the window, and they take the theme's text color.
            band_seen: if dark { DARK_MICA } else { LIGHT_MICA },
            band_fill: Color::transparent(),
            on_band: text,
            // Washes of the text color, laid over the Mica.
            band_hover: with_alpha(text, 0x14),
            band_pressed: with_alpha(text, 0x22),
            selected_tab,
            active: mix(accent, ribbon, if dark { 0.65 } else { 0.8 }),
            active_border: mix(accent, ribbon, if dark { 0.35 } else { 0.55 }),
        }
    }
}

impl Palette {
    /// The colored part of the ribbon's two-color icons: the accent's hue, more vivid than the
    /// accent, and neither so pale nor so dark that it passes for the rest of the icon, which is
    /// in the text color. (WinUI's own accent text color is meant for reading, and is close to
    /// white or black.) It still stands out from the ribbon, and from a button that is on.
    pub fn icon_accent(&self) -> Color {
        let (hue, saturation, lightness) = to_hsl(self.band);
        // A gray accent stays gray; any other gets more color.
        let saturation = if saturation < 0.15 {
            saturation
        } else {
            saturation + (1.0 - saturation) * 0.5
        };
        let (ribbon, enough) = if self.dark {
            (DARK_RIBBON, 4.5)
        } else {
            (LIGHT_RIBBON, 3.5)
        };
        let stands_out = |color: Color| {
            contrast(color, ribbon) >= enough && contrast(color, self.active) >= 2.5
        };
        // From near the middle, where colors are most vivid, towards the text color until it
        // stands out. In the dark theme a light accent starts from its own lightness, up to a limit.
        let mut percent = if self.dark {
            (lightness * 100.0).clamp(45.0, 70.0)
        } else {
            58.0
        };
        loop {
            let color = from_hsl(hue, saturation, percent / 100.0);
            if stands_out(color) || !(1.0..=99.0).contains(&percent) {
                return color;
            }
            percent += if self.dark { 1.0 } else { -1.0 };
        }
    }

    /// Tells palettes apart, for view keys: a button keeps the colors it was made with, so a
    /// button that uses them is keyed by this and made again when the theme or accent changes.
    pub fn key(self) -> u64 {
        let accent = self.band;
        (u64::from(accent.r) << 17 | u64::from(accent.g) << 9 | u64::from(accent.b) << 1)
            | u64::from(self.dark)
    }
}

impl Default for Palette {
    fn default() -> Self {
        Self::new(false, DEFAULT_ACCENT)
    }
}

thread_local! {
    static CURRENT: Cell<Palette> = Cell::new(Palette::default());
    static HIGH_CONTRAST: Cell<bool> = const { Cell::new(false) };
}

/// Makes `palette` the one the view's helper functions draw with. Set at the start of a render.
pub fn set_current(palette: Palette) {
    CURRENT.with(|current| current.set(palette));
    HIGH_CONTRAST.with(|on| on.set(read_high_contrast()));
}

/// Whether a Windows contrast theme is in use (Settings › Accessibility), as of this render.
pub fn high_contrast() -> bool {
    HIGH_CONTRAST.with(Cell::get)
}

fn read_high_contrast() -> bool {
    /// HIGHCONTRASTW.
    #[repr(C)]
    struct HighContrast {
        size: u32,
        flags: u32,
        scheme: *mut u16,
    }
    #[link(name = "user32")]
    unsafe extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, data: *mut HighContrast, ini: u32)
        -> i32;
    }
    const SPI_GETHIGHCONTRAST: u32 = 0x42;
    const HCF_HIGHCONTRASTON: u32 = 1;
    let size = size_of::<HighContrast>() as u32;
    let mut state = HighContrast {
        size,
        flags: 0,
        scheme: std::ptr::null_mut(),
    };
    // SAFETY: `state` is a HIGHCONTRASTW of the size it says, which Windows fills in.
    let read = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, size, &mut state, 0) };
    read != 0 && state.flags & HCF_HIGHCONTRASTON != 0
}

pub fn current() -> Palette {
    CURRENT.with(Cell::get)
}

thread_local! {
    /// What to do when Windows' colors change; called on the UI thread (see `watch_colors`).
    static ON_COLORS: std::cell::RefCell<Option<Box<dyn Fn()>>> =
        const { std::cell::RefCell::new(None) };
}

/// Calls `changed` whenever Windows' colors change (the accent, in Settings › Personalization
/// › Colors). Call once, on the UI thread. Windows raises the event on a background thread, so
/// it only queues the call for the UI thread, whose callback reads `ON_COLORS` there.
pub fn watch_colors(changed: impl Fn() + 'static) -> Result<()> {
    ON_COLORS.with(|on| *on.borrow_mut() = Some(Box::new(changed)));
    let queue = native::DispatcherQueue::GetForCurrentThread()?.cast::<native::IDispatcherQueue>()?;
    let settings: native::UISettings =
        windows_core::factory::<native::UISettings, windows_core::imp::IGenericFactory>()?
            .ActivateInstance()?;
    let revoker = settings
        .cast::<native::IUISettings3>()?
        .ColorValuesChanged(move |_, _| {
            let handler = native::DispatcherQueueHandler::new(|| {
                ON_COLORS.with(|on| {
                    if let Some(changed) = on.borrow().as_ref() {
                        changed();
                    }
                });
            });
            _ = queue.TryEnqueueWithPriority(native::DispatcherQueuePriority::Normal, &handler);
        })?;
    // Both live as long as the app: the event stops if the settings object goes.
    std::mem::forget(revoker);
    std::mem::forget(settings);
    Ok(())
}

/// One of Windows' own colors (Settings › Personalization › Colors).
fn system_color(kind: native::UIColorType) -> Result<Color> {
    let settings: native::UISettings =
        windows_core::factory::<native::UISettings, windows_core::imp::IGenericFactory>()?
            .ActivateInstance()?;
    let color = settings.cast::<native::IUISettings3>()?.GetColorValue(kind)?;
    Ok(Color::rgb(color.r, color.g, color.b))
}

/// The user's Windows accent color (Settings › Personalization › Colors).
pub fn system_accent() -> Color {
    system_color(native::UIColorType::Accent).unwrap_or_else(|error| {
        crate::log::log!("could not read the accent color: {error:?}");
        DEFAULT_ACCENT
    })
}

/// Gives WinUI's controls the accent color `chosen`, or Windows'. Done before the window opens,
/// that is all; later, the window's theme has to change and change back for the controls to look
/// their colors up again (see `Editor::update_accent`).
pub fn apply_accent(chosen: Option<Color>) {
    let colors: Vec<(&str, Color)> = SHADES
        .iter()
        .filter_map(|&(key, amount, kind)| {
            let color = match chosen {
                Some(color) => shade(color, amount),
                None => system_color(kind).ok()?,
            };
            Some((key, color))
        })
        .collect();
    if let Err(error) = windows_reactor::set_app_colors(&colors) {
        crate::log::log!("could not set the accent color: {error}");
    }
}

/// The color "Custom" starts from: Windows' accent if it is one of `ACCENTS`, as in Windows
/// Settings, or Windows' default blue.
pub fn first_custom_accent(system: Color) -> Color {
    if ACCENTS.iter().any(|&(_, color)| color == system) {
        system
    } else {
        DEFAULT_ACCENT
    }
}

/// "#RRGGBB", as the settings file has the accent color.
pub fn color_text(color: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", color.r, color.g, color.b)
}

pub fn parse_color(text: &str) -> Option<Color> {
    crate::themes::parse_color(text).map(|[r, g, b]| Color::rgb(r, g, b))
}

/// Colors the window's minimize, maximize and close buttons to sit on the band. `element` is any
/// element in the window.
pub fn color_caption_buttons(element: &windows_core::IUnknown, palette: Palette) -> Result<()> {
    // XamlRoot is null until the element is in the window, so callers retry until this succeeds.
    let id = element
        .cast::<native::IUIElement>()?
        .XamlRoot()?
        .cast::<native::IXamlRoot2>()?
        .ContentIslandEnvironment()?
        .AppWindowId()?;
    let bar = native::AppWindow::GetFromWindowId(id)?.TitleBar()?;
    let color = |color: Color| {
        Some(native::Color {
            a: color.a,
            r: color.r,
            g: color.g,
            b: color.b,
        })
    };
    let clear = color(Color::transparent());
    let faded = mix(palette.band_seen, palette.on_band, 0.6);
    bar.SetButtonBackgroundColor(clear)?;
    bar.SetButtonInactiveBackgroundColor(clear)?;
    bar.SetButtonForegroundColor(color(palette.on_band))?;
    bar.SetButtonInactiveForegroundColor(color(faded))?;
    bar.SetButtonHoverBackgroundColor(color(palette.band_hover))?;
    bar.SetButtonHoverForegroundColor(color(palette.on_band))?;
    bar.SetButtonPressedBackgroundColor(color(palette.band_pressed))?;
    bar.SetButtonPressedForegroundColor(color(palette.on_band))
}

/// The window (HWND) that `element` is in. Its AppWindow id is the HWND's value.
pub fn window_handle(element: &windows_core::IUnknown) -> Result<isize> {
    let id = element
        .cast::<native::IUIElement>()?
        .XamlRoot()?
        .cast::<native::IXamlRoot2>()?
        .ContentIslandEnvironment()?
        .AppWindowId()?;
    Ok(id.value as isize)
}

/// A button filled with the accent color, as Word's Share button is: its fill, under the
/// pointer, pressed, and its text, black or white, whichever reads on the accent.
pub struct AccentButton {
    pub fill: Color,
    pub hover: Color,
    pub pressed: Color,
    pub text: Color,
}

impl Palette {
    pub fn accent_button(&self) -> AccentButton {
        let accent = self.band;
        let text = if is_light(accent) {
            Color::rgb(0, 0, 0)
        } else {
            Color::rgb(255, 255, 255)
        };
        AccentButton {
            fill: accent,
            hover: mix(accent, text, 0.12),
            pressed: mix(accent, text, 0.24),
            text,
        }
    }
}

/// Whether dark text reads better than white on `color` (the YIQ brightness test).
fn is_light(color: Color) -> bool {
    let brightness = u32::from(color.r) * 299 + u32::from(color.g) * 587 + u32::from(color.b) * 114;
    brightness / 1000 > 150
}

/// The WCAG contrast ratio of two colors.
fn contrast(one: Color, other: Color) -> f64 {
    crate::accessibility::contrast([one.r, one.g, one.b], [other.r, other.g, other.b])
}

/// `color`'s hue (0–6, from red through green and blue), saturation and lightness (0–1).
fn to_hsl(color: Color) -> (f64, f64, f64) {
    let [r, g, b] = [color.r, color.g, color.b].map(|channel| f64::from(channel) / 255.0);
    let (high, low) = (r.max(g).max(b), r.min(g).min(b));
    let (lightness, range) = ((high + low) / 2.0, high - low);
    if range == 0.0 {
        return (0.0, 0.0, lightness);
    }
    let hue = if high == r {
        ((g - b) / range).rem_euclid(6.0)
    } else if high == g {
        (b - r) / range + 2.0
    } else {
        (r - g) / range + 4.0
    };
    (hue, range / (1.0 - (2.0 * lightness - 1.0).abs()), lightness)
}

/// The color `to_hsl` gives these values for.
fn from_hsl(hue: f64, saturation: f64, lightness: f64) -> Color {
    let reach = saturation * lightness.min(1.0 - lightness);
    let channel = |offset: f64| {
        let place = (offset + hue * 2.0) % 12.0;
        let value = lightness - reach * (place - 3.0).min(9.0 - place).clamp(-1.0, 1.0);
        (value * 255.0).round() as u8
    };
    Color::rgb(channel(0.0), channel(8.0), channel(4.0))
}

/// `color` with the given opacity (0 clear, 255 solid).
const fn with_alpha(color: Color, alpha: u8) -> Color {
    Color::argb(alpha, color.r, color.g, color.b)
}

/// `color` blended towards white (`amount` above 0) or black (below 0).
fn shade(color: Color, amount: f64) -> Color {
    let target = if amount > 0.0 { 255 } else { 0 };
    mix(color, Color::rgb(target, target, target), amount.abs())
}

/// `from` moved `amount` (0–1) of the way towards `to`.
fn mix(from: Color, to: Color, amount: f64) -> Color {
    let channel =
        |a: u8, b: u8| (f64::from(a) + (f64::from(b) - f64::from(a)) * amount).round() as u8;
    Color::rgb(
        channel(from.r, to.r),
        channel(from.g, to.g),
        channel(from.b, to.b),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_title_band_is_uncolored_with_the_theme_text_color() {
        let light = Palette::new(false, DEFAULT_ACCENT);
        assert_eq!(light.band_fill, Color::transparent());
        assert_eq!(light.on_band, LIGHT_TEXT);
        assert_eq!(Palette::new(true, DEFAULT_ACCENT).on_band, DARK_TEXT);
    }

    #[test]
    fn an_accent_is_shaded_towards_white_and_black() {
        let blue = Color::rgb(0x00, 0x78, 0xD4);
        assert_eq!(shade(blue, 0.0), blue);
        assert_eq!(shade(blue, 0.5), Color::rgb(0x80, 0xBC, 0xEA));
        assert_eq!(shade(blue, -0.5), Color::rgb(0x00, 0x3C, 0x6A));
    }

    #[test]
    fn a_color_comes_back_from_its_hue_saturation_and_lightness() {
        for (name, color) in ACCENTS {
            let (hue, saturation, lightness) = to_hsl(color);
            assert_eq!(from_hsl(hue, saturation, lightness), color, "{name}");
        }
    }

    #[test]
    fn the_colored_part_of_an_icon_stands_out_with_every_accent() {
        for (name, accent) in ACCENTS {
            for dark in [false, true] {
                let palette = Palette::new(dark, accent);
                let (ribbon, text) = if dark {
                    (DARK_RIBBON, DARK_TEXT)
                } else {
                    (LIGHT_RIBBON, LIGHT_TEXT)
                };
                let color = palette.icon_accent();
                let on = |other| contrast(color, other);
                let case = format!("{name}, dark: {dark}, {}", color_text(color));
                // From the ribbon, from a button that is on, and from the rest of the icon.
                assert!(on(ribbon) >= 3.5, "{case}: {} on the ribbon", on(ribbon));
                assert!(on(palette.active) >= 2.5, "{case}: {} when on", on(palette.active));
                assert!(on(text) >= 1.5, "{case}: {} from the text", on(text));
                // No less colorful than the accent.
                assert!(to_hsl(color).1 > to_hsl(accent).1 - 0.02, "{case}");
            }
        }
    }

    #[test]
    fn every_accent_survives_the_settings_file() {
        for (name, color) in ACCENTS {
            assert_eq!(parse_color(&color_text(color)), Some(color), "{name}");
        }
        assert_eq!(parse_color("blue"), None);
    }

    #[test]
    fn a_custom_accent_starts_from_windows_when_it_can() {
        let rust = Color::rgb(0xDA, 0x3B, 0x01);
        assert_eq!(first_custom_accent(rust), rust);
        assert_eq!(first_custom_accent(Color::rgb(1, 2, 3)), DEFAULT_ACCENT);
    }

    #[test]
    fn the_selected_tab_uses_the_accent_only_where_it_reads() {
        // Default blue on a light ribbon reads; on a dark ribbon it is too dark.
        assert_eq!(
            Palette::new(false, DEFAULT_ACCENT).selected_tab,
            DEFAULT_ACCENT
        );
        assert_eq!(Palette::new(true, DEFAULT_ACCENT).selected_tab, DARK_TEXT);
    }
}
