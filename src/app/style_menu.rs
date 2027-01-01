//! What the app adds to the page's right-click menu, which stays the browser's own (it has the
//! clipboard): corrections for the misspelled word clicked, and a Styles submenu.
//!
//! The browser has corrections too, but from its own spell checker, which checks text only when
//! it gets to it: often not yet when a word the app has underlined is clicked. So for those
//! words the app's take their place.
//!
//! Only the page knows what the cursor is in once the click has moved it, so the menu waits
//! while the page is asked, and opens when `answer` is given its reply.

use super::{ParagraphKind, QUOTE_STYLE, STYLES};
use crate::webview::*;
use serde_json::{Value, json};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use windows_core::{EventRevoker, Interface, Result};

/// A menu waiting for the page's reply to question `id`.
struct Waiting {
    id: u64,
    args: CoreWebView2ContextMenuRequestedEventArgs,
    deferral: Deferral,
}

/// A correction chosen in the menu: for `word`, at these places in the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Correction {
    pub from: i64,
    pub to: i64,
    pub word: String,
    pub text: String,
}

/// What the browser calls its own corrections.
const BROWSER_CORRECTION: &str = "spellCheck";

pub struct StyleMenu {
    environment: ICoreWebView2Environment9,
    on_correction: Rc<dyn Fn(Correction)>,
    /// Under the corrections, when the browser has nothing there.
    spelling_separator: CoreWebView2ContextMenuItem,
    /// The corrections' handlers, while their menu is the last one opened.
    corrections: RefCell<Vec<EventRevoker>>,
    submenu: CoreWebView2ContextMenuItem,
    separator: CoreWebView2ContextMenuItem,
    styles: Vec<(ParagraphKind, CoreWebView2ContextMenuItem)>,
    /// The style in use where the menu was last opened.
    current: Rc<Cell<Option<ParagraphKind>>>,
    waiting: Rc<RefCell<Option<Waiting>>>,
    _events: Vec<EventRevoker>,
}

impl StyleMenu {
    /// Adds to the page's menu; `on_style` and `on_correction` are told of a choice.
    pub fn new(
        core: &CoreWebView2,
        on_style: impl Fn(ParagraphKind) + Clone + 'static,
        on_correction: impl Fn(Correction) + 'static,
    ) -> Result<Self> {
        let environment: ICoreWebView2Environment9 =
            core.cast::<ICoreWebView2_2>()?.Environment()?.cast()?;
        let create = |label: &str, kind| {
            environment.CreateContextMenuItem(label, None::<&IRandomAccessStream>, kind)
        };
        // Made once and used in every menu, as WebView2 recommends.
        let submenu = create("Styles", CoreWebView2ContextMenuItemKind::Submenu)?;
        let separator = create("", CoreWebView2ContextMenuItemKind::Separator)?;
        let spelling_separator = create("", CoreWebView2ContextMenuItemKind::Separator)?;
        let children = submenu.Children()?;
        let mut styles = Vec::new();
        let mut events = Vec::new();
        let current = Rc::new(Cell::new(None));
        for (name, kind) in STYLES.into_iter().chain([QUOTE_STYLE]) {
            let item = create(name, CoreWebView2ContextMenuItemKind::Radio)?;
            let on_style = on_style.clone();
            let current = Rc::clone(&current);
            events.push(item.CustomItemSelected(move |_, _| {
                // Choosing Quote again would take the quote away.
                if current.get() != Some(kind) {
                    on_style(kind);
                }
            })?);
            children.Append(&item)?;
            styles.push((kind, item));
        }

        let waiting = Rc::new(RefCell::new(None::<Waiting>));
        let last_id = Cell::new(0);
        events.push(core.cast::<ICoreWebView2_11>()?.ContextMenuRequested({
            let waiting = Rc::clone(&waiting);
            move |core, args| {
                let (Some(core), Some(args)) = (core.as_ref(), args.as_ref()) else {
                    return;
                };
                // A menu still waiting (the page was busy) opens without the styles.
                let earlier = waiting.borrow_mut().take();
                if let Some(earlier) = earlier {
                    _ = earlier.deferral.Complete();
                }
                if !args
                    .ContextMenuTarget()
                    .and_then(|target| target.IsEditable())
                    .unwrap_or(false)
                {
                    return;
                }
                let Ok(deferral) = args.GetDeferral() else {
                    return;
                };
                let id = last_id.get() + 1;
                last_id.set(id);
                *waiting.borrow_mut() = Some(Waiting {
                    id,
                    args: args.clone(),
                    deferral,
                });
                let question = json!({ "type": "menu", "id": id }).to_string();
                if let Err(error) = core.PostWebMessageAsJson(&question) {
                    crate::log::log!("asking the page about its menu failed: {error:?}");
                    let failed = waiting.borrow_mut().take();
                    if let Some(failed) = failed {
                        _ = failed.deferral.Complete();
                    }
                }
            }
        })?);
        Ok(Self {
            environment,
            on_correction: Rc::new(on_correction),
            spelling_separator,
            corrections: RefCell::default(),
            submenu,
            separator,
            styles,
            current,
            waiting,
            _events: events,
        })
    }

    /// Opens the waiting menu, now that the page has said whether styles can be used there
    /// (`styles`) and which one is (`kind`, none if they differ), and what misspelled word is
    /// there (`misspelled`), to which the app has added its `suggestions`.
    pub fn answer(&self, message: &Value) {
        let waiting = {
            let mut waiting = self.waiting.borrow_mut();
            if waiting.as_ref().map(|menu| menu.id) != message["id"].as_u64() {
                return;
            }
            waiting.take()
        };
        let Some(menu) = waiting else { return };
        if let Err(error) = self.add_corrections(&menu.args, &message["misspelled"]) {
            crate::log::log!("adding corrections to the page's menu failed: {error:?}");
        }
        if message["styles"].as_bool() == Some(true)
            && let Err(error) = self.add(
                &menu.args,
                shown_kind(message),
                message["misspelled"]["suggestions"].is_array(),
            )
        {
            crate::log::log!("adding styles to the page's menu failed: {error:?}");
        }
        if let Err(error) = menu.deferral.Complete() {
            crate::log::log!("opening the page's menu failed: {error:?}");
        }
    }

    /// Puts the app's corrections for `misspelled` first in the menu, in place of the browser's.
    fn add_corrections(
        &self,
        args: &CoreWebView2ContextMenuRequestedEventArgs,
        misspelled: &Value,
    ) -> Result<()> {
        let Some(suggestions) = misspelled["suggestions"].as_array() else {
            return Ok(());
        };
        let (Some(from), Some(to), Some(word)) = (
            misspelled["from"].as_i64(),
            misspelled["to"].as_i64(),
            misspelled["word"].as_str(),
        ) else {
            return Ok(());
        };
        let items = args.MenuItems()?;
        let mut browser_has_spelling = false;
        for index in (0..items.Size()?).rev() {
            let name = items.GetAt(index)?.Name()?;
            browser_has_spelling |= name == BROWSER_CORRECTION || name == "addToDictionary";
            if name == BROWSER_CORRECTION {
                items.RemoveAt(index)?;
            }
        }
        let create = |label: &str| {
            self.environment.CreateContextMenuItem(
                // A single & would underline the letter after it.
                &label.replace('&', "&&"),
                None::<&IRandomAccessStream>,
                CoreWebView2ContextMenuItemKind::Command,
            )
        };
        let mut events = Vec::new();
        let mut at = 0;
        for text in suggestions.iter().filter_map(Value::as_str) {
            let item = create(text)?;
            let on_correction = Rc::clone(&self.on_correction);
            let correction = Correction {
                from,
                to,
                word: word.to_string(),
                text: text.to_string(),
            };
            events.push(item.CustomItemSelected(move |_, _| on_correction(correction.clone()))?);
            items.InsertAt(at, &item)?;
            at += 1;
        }
        if at == 0 {
            items.InsertAt(0, &create("(No spelling suggestions)")?)?;
            at = 1;
        }
        // The browser's own separator is still there, perhaps under its Add to dictionary.
        if !browser_has_spelling {
            items.InsertAt(at, &self.spelling_separator)?;
        }
        *self.corrections.borrow_mut() = events;
        Ok(())
    }

    fn add(
        &self,
        args: &CoreWebView2ContextMenuRequestedEventArgs,
        current: Option<ParagraphKind>,
        corrected: bool,
    ) -> Result<()> {
        self.current.set(current);
        for (kind, item) in &self.styles {
            item.SetIsChecked(current == Some(*kind))?;
        }
        let items = args.MenuItems()?;
        let mut names = Vec::new();
        for index in 0..items.Size()? {
            let item = items.GetAt(index)?;
            names.push((
                item.Name()?,
                item.Kind()? == CoreWebView2ContextMenuItemKind::Separator,
            ));
        }
        crate::log::log!("page menu: {names:?}, style {current:?}");
        let at = styles_place(&names, corrected) as u32;
        items.InsertAt(at, &self.submenu)?;
        items.InsertAt(at + 1, &self.separator)
    }
}

/// Where the styles go among the menu's items (each one's name, and whether it is a separator):
/// first, but below the spelling suggestions (the browser's, or if `corrected` the app's) and
/// their separator.
fn styles_place(items: &[(String, bool)], corrected: bool) -> usize {
    if !corrected && !items.first().is_some_and(|(name, _)| name == BROWSER_CORRECTION) {
        return 0;
    }
    items
        .iter()
        .position(|(_, separator)| *separator)
        .map_or(0, |separator| separator + 1)
}

fn shown_kind(message: &Value) -> Option<ParagraphKind> {
    match message["kind"].as_str()? {
        "normal" => Some(ParagraphKind::Normal),
        "quote" => Some(ParagraphKind::Quote),
        "heading" => Some(ParagraphKind::Heading(
            message["level"].as_u64()?.clamp(1, 6) as u8,
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(names: &[&str]) -> Vec<(String, bool)> {
        names
            .iter()
            .map(|name| (name.to_string(), *name == "separator"))
            .collect()
    }

    #[test]
    fn styles_come_first_but_below_the_spelling_suggestions() {
        assert_eq!(styles_place(&items(&["undo", "separator", "cut"]), false), 0);
        let misspelled = ["spellCheck", "spellCheck", "addToDictionary", "separator", "cut"];
        assert_eq!(styles_place(&items(&misspelled), false), 4);
        assert_eq!(styles_place(&items(&["spellCheck"]), false), 0);
        assert_eq!(styles_place(&[], false), 0);
        // The app's own have no name.
        assert_eq!(styles_place(&items(&["", "", "separator", "cut"]), true), 3);
    }

    #[test]
    fn the_style_shown_is_the_one_the_page_gives() {
        assert_eq!(
            shown_kind(&json!({ "kind": "heading", "level": 3 })),
            Some(ParagraphKind::Heading(3))
        );
        assert_eq!(
            shown_kind(&json!({ "kind": "quote" })),
            Some(ParagraphKind::Quote)
        );
        assert_eq!(shown_kind(&json!({ "kind": null })), None);
    }
}
