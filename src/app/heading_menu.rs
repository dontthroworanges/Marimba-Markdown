//! The Navigation pane's right-click menu. Reactor only has menus on buttons, and cannot add or
//! remove a view that carries one, as the headings come and go; so the list's native element
//! reports where a menu is asked for, and a native menu opens there.

use super::{Msg, ParagraphKind, STYLES};
use crate::winui::*;
use windows_core::{EventRevoker, IUnknown, Interface, Result};
use windows_reactor::LocalSender;

/// Where a menu was asked for: on which row of the list, and the place in it.
#[derive(Clone, Debug)]
pub struct Place {
    pub row: usize,
    element: UIElement,
    x: f32,
    y: f32,
}

/// The list whose menu requests are watched.
pub struct Hook {
    list: IUnknown,
    _revoker: EventRevoker,
}

impl Hook {
    /// Whether this already watches `list`.
    pub fn is_for(&self, list: &IUnknown) -> bool {
        self.list == *list
    }

    /// Sends the app a message when a menu is asked for on a row of `list` (a grid around the
    /// panel with the rows): with the right button, a long press, or the keyboard's menu key or
    /// Shift+F10.
    pub fn new(list: IUnknown, sender: LocalSender<Msg>) -> Result<Self> {
        let element: IUIElement = list.cast()?;
        let revoker = element.ContextRequested(move |list, args| {
            let (Some(list), Some(args)) = (list.as_ref(), args.as_ref()) else {
                return;
            };
            if let Ok(place) = place(list, args) {
                _ = args.SetHandled(true);
                sender.send(Msg::HeadingMenu(place));
            }
        })?;
        Ok(Self {
            list,
            _revoker: revoker,
        })
    }
}

fn place(list: &UIElement, args: &ContextRequestedEventArgs) -> Result<Place> {
    let list = VisualTreeHelper::GetChild(&list.cast::<DependencyObject>()?, 0)?;
    let identity: IUnknown = list.cast()?;
    let mut row: DependencyObject = args.cast::<IRoutedEventArgs>()?.OriginalSource()?.cast()?;
    // Up to the row; an error at the top of the tree if it was not on one.
    loop {
        let parent = VisualTreeHelper::GetParent(&row)?;
        if parent.cast::<IUnknown>()? == identity {
            break;
        }
        row = parent;
    }
    let row_identity: IUnknown = row.cast()?;
    let mut index = None;
    for child in 0..VisualTreeHelper::GetChildrenCount(&list)? {
        if VisualTreeHelper::GetChild(&list, child)?.cast::<IUnknown>()? == row_identity {
            index = Some(child as usize);
            break;
        }
    }
    let element: UIElement = row.cast()?;
    let mut point = Point::default();
    // The keyboard has no position: the menu opens under the heading's name.
    if !args.TryGetPosition(&element, &mut point)? {
        point = Point { x: 48.0, y: 30.0 };
    }
    Ok(Place {
        row: index.ok_or_else(windows_core::Error::empty)?,
        element,
        x: point.x,
        y: point.y,
    })
}

/// An open menu, kept for its handlers.
pub struct HeadingMenu {
    _flyout: MenuFlyout,
    _revokers: Vec<EventRevoker>,
}

/// Opens the menu of heading styles, and Paragraph, at `place`, with a check mark at `current`,
/// the style all the selected headings have. Under them is Move section, for the heading at
/// `movable` if there is one.
pub fn open(
    place: &Place,
    current: Option<u8>,
    movable: Option<usize>,
    sender: &LocalSender<Msg>,
) -> Result<HeadingMenu> {
    let flyout = MenuFlyout::new()?;
    let items = flyout.Items()?;
    let mut revokers = Vec::new();
    for (name, kind) in STYLES {
        let level = match kind {
            ParagraphKind::Heading(level) => Some(level),
            ParagraphKind::Normal => None,
            ParagraphKind::Quote => continue,
        };
        let item = MenuFlyoutItem::new()?;
        if level.is_some() && current == level {
            item.SetText(&format!("\u{2713}  {name}"))?;
        } else {
            item.SetText(name)?;
        }
        let sender = sender.clone();
        revokers.push(item.Click(move |_, _| {
            sender.send(Msg::HeadingLevel(level));
        })?);
        items.Append(&item.cast::<MenuFlyoutItemBase>()?)?;
    }
    if let Some(index) = movable {
        // A divider under the styles. (The bindings have no class for it.)
        let divider = XamlReader::Load(
            "<MenuFlyoutSeparator \
             xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\"/>",
        )?;
        items.Append(&divider.cast::<MenuFlyoutItemBase>()?)?;
        let item = MenuFlyoutItem::new()?;
        item.SetText("Move section…")?;
        let sender = sender.clone();
        revokers.push(item.Click(move |_, _| {
            sender.send(Msg::MoveSection(index));
        })?);
        items.Append(&item.cast::<MenuFlyoutItemBase>()?)?;
    }
    flyout.ShowAt(
        &place.element,
        Point {
            x: place.x,
            y: place.y,
        },
    )?;
    Ok(HeadingMenu {
        _flyout: flyout,
        _revokers: revokers,
    })
}
