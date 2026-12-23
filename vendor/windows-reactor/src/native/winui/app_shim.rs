use super::*;
use windows_core::*;

implement_decl! {
    impl ReactorApplicationOverrides as pub ReactorApplicationOverrides_Impl:
        [IApplicationOverrides, IXamlMetadataProvider]
}

pub struct ReactorApplicationOverrides {
    controls_provider: RefCell<Option<XamlControlsXamlMetaDataProvider>>,
    on_launched: RefCell<Option<Box<dyn FnOnce() -> Result<()>>>>,
}

impl ReactorApplicationOverrides {
    fn new(on_launched: Box<dyn FnOnce() -> Result<()>>) -> Self {
        Self {
            controls_provider: RefCell::new(None),
            on_launched: RefCell::new(Some(on_launched)),
        }
    }

    fn provider(&self) -> Result<XamlControlsXamlMetaDataProvider> {
        if let Some(provider) = self.controls_provider.borrow().as_ref() {
            return Ok(provider.clone());
        }
        let provider = XamlControlsXamlMetaDataProvider::new()?;
        *self.controls_provider.borrow_mut() = Some(provider.clone());
        Ok(provider)
    }
}

impl IApplicationOverrides_Impl for ReactorApplicationOverrides_Impl {
    fn OnLaunched(&self, _args: Ref<LaunchActivatedEventArgs>) -> Result<()> {
        if let Some(on_launched) = self.on_launched.borrow_mut().take() {
            on_launched()?;
        }
        Ok(())
    }
}

impl IXamlMetadataProvider_Impl for ReactorApplicationOverrides_Impl {
    fn GetXamlType(&self, r#type: &TypeName) -> Result<IXamlType> {
        self.provider()?.GetXamlType(r#type)
    }

    fn GetXamlTypeByFullName(&self, full_name: &HSTRING) -> Result<IXamlType> {
        self.provider()?
            .GetXamlTypeByFullName(&full_name.to_string_lossy())
    }

    fn GetXmlnsDefinitions(&self) -> Result<Array<XmlnsDefinition>> {
        self.provider()?.GetXmlnsDefinitions()
    }
}

pub fn create_application(on_launched: Box<dyn FnOnce() -> Result<()>>) -> Result<Application> {
    Application::compose(ReactorApplicationOverrides::new(on_launched))
}

pub fn install_xaml_controls_resources(application: &Application) -> Result<()> {
    let controls = XamlControlsResources::new()?;
    let resources: ResourceDictionary = controls.cast()?;
    application
        .Resources()?
        .MergedDictionaries()?
        .Append(&resources)?;
    apply_app_colors(Some(application))?;
    app_resources_ready();
    Ok(())
}

/// kb-editor patch: puts the app's colors (see `crate::set_app_colors`) in the application's
/// resources, where they win over WinUI's.
pub(crate) fn apply_app_colors(application: Option<&Application>) -> Result<()> {
    let application = match application {
        Some(application) => application.clone(),
        None => Application::Current()?,
    };
    let map = application
        .Resources()?
        .cast::<windows_collections::IMap<IInspectable, IInspectable>>()?;
    let colors = app_colors();
    if colors.is_empty() {
        return Ok(());
    }
    // Made by XAML: it takes a color boxed here for no color at all.
    let entries: String = colors
        .iter()
        .map(|(key, color)| {
            let (a, r, g, b) = (color.a, color.r, color.g, color.b);
            format!("<Color x:Key=\"{key}\">#{a:02X}{r:02X}{g:02X}{b:02X}</Color>")
        })
        .collect();
    let made = XamlReader::Load(&format!(
        "<ResourceDictionary xmlns=\"http://schemas.microsoft.com/winfx/2006/xaml/presentation\" \
         xmlns:x=\"http://schemas.microsoft.com/winfx/2006/xaml\">{entries}</ResourceDictionary>"
    ))?
    .cast::<windows_collections::IMap<IInspectable, IInspectable>>()?;
    for (key, _) in &colors {
        let key = windows_reference::IReference::from(key.as_str());
        map.Insert(&key, &made.Lookup(&key)?)?;
    }
    Ok(())
}
