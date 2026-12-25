//! Compose a WinUI 3 Application with the built-in controls metadata provider.
use naui_winui3::{
    ApartmentType, ChildClass, Compose, CreateInstanceFn,
    Microsoft::UI::Xaml::{
        Controls::XamlControlsResources, Markup::*, XamlTypeInfo::XamlControlsXamlMetaDataProvider,
        *,
    },
    bootstrap::*,
    init_apartment,
};
use windows::{Win32::UI::HiDpi::*, core::*};

#[implement(IApplicationOverrides, IXamlMetadataProvider)]
struct App {
    provider: XamlControlsXamlMetaDataProvider,
}

impl IApplicationOverrides_Impl for App_Impl {
    fn OnLaunched(&self, _: Ref<'_, LaunchActivatedEventArgs>) -> Result<()> {
        let result = (|| -> Result<()> {
            let controls = XamlControlsResources::new()?.cast::<ResourceDictionary>()?;
            Application::Current()?
                .Resources()?
                .MergedDictionaries()?
                .Append(&controls)?;
            crate::ui::show()
        })();
        #[cfg(test)]
        {
            let _ = TEST_RESULT.set(result.map_err(|e| format!("{e:?}")));
            Application::Current()?.Exit()?;
        }
        #[cfg(not(test))]
        if let Err(e) = result {
            crate::report(&e);
            Application::Current()?.Exit()?;
        }
        Ok(())
    }
}
#[cfg(test)]
static TEST_RESULT: std::sync::OnceLock<std::result::Result<(), String>> =
    std::sync::OnceLock::new();
#[test]
#[ignore = "requires Windows App Runtime and an interactive Windows session"]
fn native_panel() {
    run().unwrap();
    assert_eq!(TEST_RESULT.get(), Some(&Ok(())));
}
impl IXamlMetadataProvider_Impl for App_Impl {
    fn GetXamlType(
        &self,
        t: &naui_winui3::Windows::UI::Xaml::Interop::TypeName,
    ) -> Result<IXamlType> {
        self.provider.GetXamlType(t)
    }
    fn GetXamlTypeByFullName(&self, name: &HSTRING) -> Result<IXamlType> {
        self.provider.GetXamlTypeByFullName(name)
    }
    fn GetXmlnsDefinitions(&self) -> Result<Array<XmlnsDefinition>> {
        self.provider.GetXmlnsDefinitions()
    }
}
impl ChildClass for App {
    type BaseType = Application;
    type FactoryInterface = IApplicationFactory;
    fn create_interface_fn(v: &<Self::FactoryInterface as Interface>::Vtable) -> CreateInstanceFn {
        v.CreateInstance
    }
    fn identity_vtable(v: &mut Self::Outer) -> &mut &'static IInspectable_Vtbl {
        &mut v.identity
    }
    fn ref_count(v: &Self::Outer) -> &windows_core::imp::WeakRefCount {
        &v.count
    }
    fn into_outer(self) -> Self::Outer {
        App::into_outer(self)
    }
}
pub fn run() -> Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let _runtime = PackageDependency::initialize(Version::V1_8)
        .or_else(|_| PackageDependency::initialize(Version::V2))
        .map_err(|e| Error::new(e.code(), "请安装 Windows App Runtime 1.8 或 2.0 (x64)"))?;
    init_apartment(ApartmentType::SingleThreaded)?;
    Application::Start(&ApplicationInitializationCallback::new(|_| {
        XamlControlsXamlMetaDataProvider::Initialize()?;
        let provider = XamlControlsXamlMetaDataProvider::new()?;
        let app = Compose::compose(App { provider })?;
        std::mem::forget(app);
        Ok(())
    }))
}
