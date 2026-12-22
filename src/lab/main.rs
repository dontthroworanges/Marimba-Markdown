#![windows_subsystem = "windows"]

//! Diagram Lab: the diagram form (`web/diagram/`) on its own, for trying it out before it joins
//! the editor. It opens and saves Mermaid files (.mmd); everything else is the page's.
//!
//! The page and the window exchange JSON messages, listed at the top of `web/diagram/lab.js`.
//! Run `DiagramLab.exe [file.mmd]`. A debug build serves the page from the source tree, so a
//! change to it shows on reload (in DevTools, which are always on here: right-click › Inspect).

#[path = "../log.rs"]
#[allow(dead_code)]
mod log;
#[path = "../webview/mod.rs"]
mod webview;
#[path = "../winui/mod.rs"]
mod winui;

use serde_json::{Value, json};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use webview::*;
use windows_core::Interface;
use windows_reactor::*;

/// The page is served under this name, a reserved test domain that never collides with a site.
const HOST: &str = "diagram-lab.example";
const START: &str = "https://diagram-lab.example/diagram/index.html";
/// Where it keeps its WebView2 data and its copy of the page, under %LOCALAPPDATA%.
const FOLDER: &str = "Marimba Markdown\\Diagram Lab";

/// The page's files, built into the exe.
const FILES: [(&str, &[u8]); 7] = [
    ("diagram/index.html", include_bytes!("../../web/diagram/index.html")),
    ("diagram/form.css", include_bytes!("../../web/diagram/form.css")),
    ("diagram/form.js", include_bytes!("../../web/diagram/form.js")),
    ("diagram/lab.css", include_bytes!("../../web/diagram/lab.css")),
    ("diagram/lab.js", include_bytes!("../../web/diagram/lab.js")),
    ("diagram/flowchart.js", include_bytes!("../../web/diagram/flowchart.js")),
    ("vendor/mermaid.js", include_bytes!("../../web/vendor/mermaid.js")),
];

fn main() {
    let data = local_folder().join("WebView2");
    // SAFETY: set before any other thread starts (the window and WebView2 come later).
    unsafe {
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", data);
    }
    let path = std::env::args_os().nth(1).map(PathBuf::from);
    if let Err(error) = App::run_component::<Lab>(path) {
        eprintln!("Diagram Lab failed to start: {error}");
    }
}

fn local_folder() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(FOLDER)
}

/// Where the page is served from: `DIAGRAM_LAB_WEB_DIR` if set, the source tree's `web/` in a
/// debug build, or else a copy of the built-in files, written when they differ.
fn web_folder() -> PathBuf {
    if let Some(folder) = std::env::var_os("DIAGRAM_LAB_WEB_DIR") {
        return PathBuf::from(folder);
    }
    let tree = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/web"));
    if cfg!(debug_assertions) && tree.join("diagram/index.html").exists() {
        return tree;
    }
    let folder = local_folder().join("web");
    for (name, contents) in FILES {
        let path = folder.join(name);
        if std::fs::read(&path).ok().as_deref() != Some(contents) {
            if let Some(parent) = path.parent() {
                _ = std::fs::create_dir_all(parent);
            }
            if let Err(error) = std::fs::write(&path, contents) {
                log::log!("could not write {}: {error}", path.display());
            }
        }
    }
    folder
}

pub enum Msg {
    /// The WebView2 is on screen: ask for its core.
    Start,
    Core(CoreWebView2),
    Page(String),
    Failed(String),
    CloseRequested,
}

/// Whether the window may close: not with changes that are not saved, unless the person says so.
#[derive(Default)]
struct CloseGuard {
    dirty: Cell<bool>,
    allow: Cell<bool>,
}

pub struct Lab {
    web: ElementRef<WebView2>,
    window: WindowRef,
    core: Option<CoreWebView2>,
    requested: bool,
    ready: bool,
    outbox: Vec<Value>,
    /// The file being edited, once it has one.
    path: Option<PathBuf>,
    /// A file given on the command line, opened when the page is ready.
    pending: Option<PathBuf>,
    dirty: bool,
    guard: Rc<CloseGuard>,
    _events: Vec<windows_core::EventRevoker>,
}

impl Component for Lab {
    type Input = Option<PathBuf>;
    type Message = Msg;

    fn create(path: &Option<PathBuf>, context: &ComponentContext<Self>) -> Self {
        let guard = Rc::new(CloseGuard::default());
        let closing = Rc::clone(&guard);
        let sender = context.sender();
        set_window_close_guard(move |args| {
            if !closing.dirty.get() || closing.allow.get() {
                return false;
            }
            // Kept open (Handled), until the person says whether to close.
            let handled = args
                .cast::<winui::IWindowEventArgs>()
                .and_then(|args| args.SetHandled(true));
            if handled.is_err() {
                return false;
            }
            sender.send(Msg::CloseRequested);
            true
        });
        Self {
            web: ElementRef::new(),
            window: context.window(),
            core: None,
            requested: false,
            ready: false,
            outbox: Vec::new(),
            path: None,
            pending: path.clone(),
            dirty: false,
            guard,
            _events: Vec::new(),
        }
    }

    fn update(&mut self, message: Msg, context: &ComponentContext<Self>) {
        match message {
            Msg::Start => self.start(context),
            Msg::Core(core) => {
                if let Err(error) = self.attach(core, context) {
                    self.alert(&format!("The page could not be set up: {error}"));
                }
            }
            Msg::Page(json) => self.from_page(&json),
            Msg::Failed(error) => self.alert(&error),
            Msg::CloseRequested => self.close_requested(),
        }
    }

    fn view(&self, _: &Option<PathBuf>, context: &mut ViewContext<Self>) -> View {
        context.window_title(self.title());
        context.window_visuals(WindowVisuals::new().client_size(1280.0, 820.0));
        let sender = context.sender();
        context.use_effect("page", (), move || {
            sender.send(Msg::Start);
            None
        });
        Border::new().content(WebView2::new().element_ref(&self.web))
    }
}

impl Lab {
    fn title(&self) -> String {
        let name = self
            .path
            .as_deref()
            .and_then(Path::file_name)
            .map_or("Untitled".into(), |name| name.to_string_lossy().into_owned());
        format!("{name}{} - Diagram Lab", if self.dirty { " •" } else { "" })
    }

    fn start(&mut self, context: &ComponentContext<Self>) {
        if self.requested {
            return;
        }
        let sender = context.sender();
        self.requested = self.web.request_core_web_view2(move |result| {
            sender.send(match result {
                Ok(object) => match object.cast() {
                    Ok(core) => Msg::Core(core),
                    Err(error) => Msg::Failed(format!("The page could not start: {error}")),
                },
                Err(error) => Msg::Failed(format!(
                    "The page could not start. Is the Microsoft Edge WebView2 Runtime installed? ({error:?})"
                )),
            });
        });
    }

    fn attach(
        &mut self,
        core: CoreWebView2,
        context: &ComponentContext<Self>,
    ) -> windows_core::Result<()> {
        let settings = core.Settings()?;
        settings.SetAreDefaultContextMenusEnabled(true)?;
        // A test tool: DevTools are always there (right-click › Inspect).
        settings.SetAreDevToolsEnabled(true)?;
        // The page's own keys (Ctrl+S, Ctrl+O, Ctrl+N), not the browser's.
        if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
            settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
        }
        let folder = web_folder();
        log::log!("page served from {}", folder.display());
        core.cast::<ICoreWebView2_3>()?.SetVirtualHostNameToFolderMapping(
            HOST,
            &folder.to_string_lossy(),
            CoreWebView2HostResourceAccessKind::Allow,
        )?;
        let sender = context.sender();
        self._events.push(core.WebMessageReceived(move |_, args| {
            if let Some(args) = args.as_ref()
                && let Ok(json) = args.WebMessageAsJson()
            {
                sender.send(Msg::Page(json));
            }
        })?);
        // The page never leaves: a link opens nowhere.
        self._events.push(core.NavigationStarting(|_, args| {
            let Some(args) = args.as_ref() else { return };
            let Ok(uri) = args.Uri() else { return };
            if !uri.starts_with(&format!("https://{HOST}/")) {
                _ = args.SetCancel(true);
            }
        })?);
        self._events.push(core.NewWindowRequested(|_, args| {
            if let Some(args) = args.as_ref() {
                _ = args.SetHandled(true);
            }
        })?);
        core.Navigate(START)?;
        self.core = Some(core);
        Ok(())
    }

    fn post(&mut self, message: Value) {
        match (&self.core, self.ready) {
            (Some(core), true) => {
                if let Err(error) = core.PostWebMessageAsJson(&message.to_string()) {
                    log::log!("posting to the page failed: {error:?}");
                }
            }
            _ => self.outbox.push(message),
        }
    }

    fn from_page(&mut self, json: &str) {
        let Ok(message) = serde_json::from_str::<Value>(json) else {
            return;
        };
        log::log!("page: {}", message["type"]);
        match message["type"].as_str() {
            Some("ready") => {
                self.ready = true;
                for waiting in std::mem::take(&mut self.outbox) {
                    self.post(waiting);
                }
                if let Some(path) = self.pending.take() {
                    self.open(path);
                }
                // For tests: `DIAGRAM_LAB_SELF_TEST=<file>` saves the page's text there and quits.
                if let Some(target) = std::env::var_os("DIAGRAM_LAB_SELF_TEST") {
                    self.self_test(PathBuf::from(target));
                }
            }
            Some("state") => {
                self.dirty = message["dirty"].as_bool().unwrap_or(false);
                self.guard.dirty.set(self.dirty);
            }
            Some("save") => {
                let text = message["text"].as_str().unwrap_or_default().to_owned();
                let save_as = message["as"].as_bool().unwrap_or(false);
                self.save(&text, save_as);
            }
            Some("open") => {
                if let Some(path) = file_dialog()
                    .set_title("Open diagram")
                    .add_filter("Mermaid diagram", &["mmd", "mermaid"])
                    .add_filter("All files", &["*"])
                    .pick_file()
                {
                    self.open(path);
                }
            }
            Some("new") => self.path = None,
            Some("selfTest") => {
                if let Some(target) = std::env::var_os("DIAGRAM_LAB_SELF_TEST") {
                    let text = message["text"].as_str().unwrap_or_default();
                    if let Err(error) = std::fs::write(&target, text) {
                        log::log!("self test: could not write: {error}");
                    }
                    self.guard.allow.set(true);
                    _ = self.window.request_close();
                }
            }
            _ => {}
        }
    }

    fn open(&mut self, path: PathBuf) {
        match std::fs::read(&path) {
            Ok(bytes) => {
                let text = String::from_utf8_lossy(&bytes).into_owned();
                let name = file_name(&path);
                self.path = Some(path);
                self.post(json!({ "type": "load", "text": text, "name": name }));
            }
            Err(error) => {
                self.alert(&format!("{} could not be opened: {error}", path.display()));
            }
        }
    }

    fn save(&mut self, text: &str, save_as: bool) {
        let path = match (&self.path, save_as) {
            (Some(path), false) => Some(path.clone()),
            _ => file_dialog()
                .set_title("Save diagram")
                .add_filter("Mermaid diagram", &["mmd"])
                .set_file_name(
                    self.path
                        .as_deref()
                        .map_or("diagram.mmd".into(), file_name),
                )
                .save_file(),
        };
        let Some(path) = path else { return };
        match std::fs::write(&path, text) {
            Ok(()) => {
                let name = file_name(&path);
                self.path = Some(path);
                self.post(json!({ "type": "saved", "name": name }));
            }
            Err(error) => {
                let message = format!("{} could not be saved: {error}", path.display());
                self.post(json!({ "type": "failed", "message": message }));
            }
        }
    }

    /// Runs `DIAGRAM_LAB_SELF_TEST_SCRIPT` (a file of JavaScript) in the page, which ends by
    /// posting `selfTest {text}`; without a script, the page's text as it is.
    fn self_test(&mut self, _target: PathBuf) {
        let script = std::env::var_os("DIAGRAM_LAB_SELF_TEST_SCRIPT")
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default();
        let code = format!(
            "(async () => {{ {script}\n chrome.webview.postMessage({{ type: 'selfTest', text: lab.state.text }}); }})()"
        );
        let call = json!({ "expression": code, "awaitPromise": true });
        if let Some(core) = &self.core
            && let Err(error) = core.CallDevToolsProtocolMethodAsync("Runtime.evaluate", &call.to_string())
        {
            log::log!("self test: the script could not run: {error:?}");
        }
    }

    fn close_requested(&mut self) {
        let answer = rfd::MessageDialog::new()
            .set_title("Diagram Lab")
            .set_description("Close without saving the changes?")
            .set_buttons(rfd::MessageButtons::YesNo)
            .set_level(rfd::MessageLevel::Warning)
            .show();
        if answer == rfd::MessageDialogResult::Yes {
            self.guard.allow.set(true);
            _ = self.window.request_close();
        }
    }

    fn alert(&self, text: &str) {
        log::log!("{text}");
        rfd::MessageDialog::new()
            .set_title("Diagram Lab")
            .set_description(text)
            .set_level(rfd::MessageLevel::Error)
            .show();
    }
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// A file dialog owned by the window, so it is modal.
fn file_dialog() -> rfd::FileDialog {
    let dialog = rfd::FileDialog::new();
    match Owner::active() {
        Some(owner) => dialog.set_parent(&owner),
        None => dialog,
    }
}

/// The active window, as a parent for dialogs.
struct Owner(std::num::NonZeroIsize);

impl Owner {
    fn active() -> Option<Self> {
        #[link(name = "user32")]
        unsafe extern "system" {
            fn GetActiveWindow() -> isize;
        }
        // SAFETY: GetActiveWindow has no preconditions; it returns 0 when there is none.
        std::num::NonZeroIsize::new(unsafe { GetActiveWindow() }).map(Self)
    }
}

impl raw_window_handle::HasWindowHandle for Owner {
    fn window_handle(
        &self,
    ) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let handle = raw_window_handle::Win32WindowHandle::new(self.0);
        // SAFETY: the window is the app's own and outlives the modal dialog that borrows it.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(handle.into()) })
    }
}

impl raw_window_handle::HasDisplayHandle for Owner {
    fn display_handle(
        &self,
    ) -> Result<raw_window_handle::DisplayHandle<'_>, raw_window_handle::HandleError> {
        Ok(raw_window_handle::DisplayHandle::windows())
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    /// The page's tests (web/diagram/tests.html), in headless Edge.
    #[test]
    #[ignore = "needs Microsoft Edge"]
    fn flowchart_tests() {
        let edge = ["ProgramFiles(x86)", "ProgramFiles"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|folder| PathBuf::from(folder).join("Microsoft/Edge/Application/msedge.exe"))
            .find(|path| path.exists())
            .expect("Microsoft Edge is not installed");
        let page = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/web/diagram/tests.html"));
        let profile = std::env::temp_dir().join(format!("diagram-lab-tests-{}", std::process::id()));
        let output = std::process::Command::new(edge)
            .args(["--headless", "--disable-gpu", "--no-first-run", "--dump-dom"])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg(format!("file:///{}", page.display().to_string().replace('\\', "/")))
            .output()
            .expect("Edge did not run");
        _ = std::fs::remove_dir_all(&profile);
        let dom = String::from_utf8_lossy(&output.stdout);
        let result = dom
            .split("<pre id=\"result\">")
            .nth(1)
            .and_then(|rest| rest.split("</pre>").next())
            .unwrap_or("no result");
        assert!(result.starts_with("PASSED"), "{result}\n{dom}");
    }

    #[test]
    fn the_page_is_built_in() {
        for (name, contents) in super::FILES {
            assert!(!contents.is_empty(), "{name} is empty");
        }
    }
}
