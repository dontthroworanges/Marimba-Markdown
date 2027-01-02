//! The links to a page's sections in Settings' categories. Reactor only reports which category is
//! selected, and a link must work again when it is chosen twice; so the native categories pane
//! reports each item chosen, and the native sections are scrolled to.

use super::Msg;
use crate::winui::*;
use windows_core::{EventRevoker, HSTRING, IUnknown, Interface, Result};
use windows_reactor::LocalSender;
use windows_reference::IReference;

/// Settings' categories, watched for the item chosen.
pub struct Hook {
    settings: IUnknown,
    _revoker: EventRevoker,
}

impl Hook {
    /// Whether this already watches `settings`.
    pub fn is_for(&self, settings: &IUnknown) -> bool {
        self.settings == *settings
    }

    /// Sends the app the tag of each item chosen in the categories pane, the first thing in the
    /// grid `settings`, whether or not that changes the selection.
    pub fn new(settings: IUnknown, sender: LocalSender<Msg>) -> Result<Self> {
        let categories: INavigationView =
            VisualTreeHelper::GetChild(&settings.cast::<DependencyObject>()?, 0)?.cast()?;
        let revoker = categories.ItemInvoked(move |_, args| {
            if let Some(args) = args.as_ref()
                && let Ok(tag) = invoked_tag(args)
            {
                sender.send(Msg::SettingsLink(tag));
            }
        })?;
        Ok(Self {
            settings,
            _revoker: revoker,
        })
    }
}

/// Makes the corner of the page in the grid `settings`, where it meets the title bar and the
/// categories, a square one: for a NavigationView whose template is still to be applied. (As XAML,
/// since WinUI does not take a CornerRadius that Reactor boxes.)
pub fn square_corner(settings: &IUnknown) -> Result<()> {
    let resources = XamlReader::Load(
        "<ResourceDictionary \
         xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" \
         xmlns:x=\"http://schemas.microsoft.com/winfx/2006/xaml\">\
         <CornerRadius x:Key=\"NavigationViewContentGridCornerRadius\">0</CornerRadius>\
         </ResourceDictionary>",
    )?;
    settings
        .cast::<IFrameworkElement>()?
        .SetResources(&resources.cast::<ResourceDictionary>()?)
}

fn invoked_tag(args: &NavigationViewItemInvokedEventArgs) -> Result<String> {
    let item: IFrameworkElement = args
        .cast::<INavigationViewItemInvokedEventArgs2>()?
        .InvokedItemContainer()?
        .cast()?;
    let tag: IReference<HSTRING> = item.Tag()?.cast()?;
    Ok(tag.Value()?.to_string_lossy())
}

/// The bindings have no constructor for it.
fn new_options() -> Result<BringIntoViewOptions> {
    static FACTORY: windows_core::imp::FactoryCache<
        BringIntoViewOptions,
        windows_core::imp::IGenericFactory,
    > = windows_core::imp::FactoryCache::new();
    FACTORY.call(|factory| factory.ActivateInstance())
}

/// Scrolls the page so that `section` is `below` pixels from its top, or as near as the page's
/// ends allow.
pub fn scroll_to(section: &IUnknown, below: f64) -> Result<()> {
    let options = new_options()?;
    options.SetAnimationDesired(true)?;
    options.SetVerticalAlignmentRatio(0.0)?;
    options.SetVerticalOffset(below)?;
    section
        .cast::<IUIElement>()?
        .StartBringIntoViewWithOptions(&options)
}
