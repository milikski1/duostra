//! Desktop shell: runs the shared backend in-process, encrypts secrets with Windows DPAPI,
//! tray, always-on-top, launch-on-startup, remembered window bounds, global show/hide hotkey.
#![windows_subsystem = "windows"]
mod updater;

use duostra_server::{App, Options, migrate::migrate_legacy, secretbox::DpapiBox, start_server, store::read_json};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    env, fs, io,
    path::PathBuf,
    ptr,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};
use tao::{
    dpi::{LogicalPosition, LogicalSize},
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    platform::windows::{IconExtWindows, WindowBuilderExtWindows, WindowExtWindows},
    window::{Icon, ResizeDirection, Window, WindowBuilder},
};
use tray_icon::{
    MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use updater::Updates;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment;
use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HWND},
    System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    UI::{Shell::ShellExecuteW, WindowsAndMessaging::*},
};
use winreg::{RegKey, enums::*};
use wry::{
    NewWindowResponse, PageLoadEvent, PermissionKind, PermissionResponse, WebContext, WebView, WebViewBuilder, WebViewBuilderExtWindows, WebViewExtWindows,
    cookie::{Cookie, SameSite},
};

#[derive(Clone)]
enum Ui {
    Show,
    Loaded,
    Menu(String),
    HotKey(u32),
    Popout(String),
    Download(String),
    Update,
}
type Target = EventLoopWindowTarget<Ui>;
struct Pane {
    // The web view must go before the window it lives in.
    web: WebView,
    win: Window,
}
#[derive(Default)]
struct Children {
    popout: Option<Pane>,
    auth: Vec<Pane>,
}

// Same switches as before: the page keeps running at full speed while hidden, and may play alert sounds.
const BROWSER_ARGS: &str = "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection --autoplay-policy=no-user-gesture-required --disable-background-timer-throttling --disable-renderer-backgrounding --disable-backgrounding-occluded-windows";
const DARK: (u8, u8, u8, u8) = (0x0b, 0x0b, 0x0f, 255);
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_NAME: &str = "electron.app.Duostra"; // the name 1.0.x used, so the user's choice carries over

fn main() {
    if let Err(e) = run() {
        rfd::MessageDialog::new().set_level(rfd::MessageLevel::Error).set_title("Duostra").set_description(format!("{e:#}")).show();
        std::process::exit(1);
    }
}

fn run() -> anyhow::Result<()> {
    let event_loop = EventLoopBuilder::<Ui>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    // A second launch only brings the running window forward; it must not touch data or start a server.
    if !single_instance(proxy.clone()) {
        return Ok(());
    }

    // Data always lives in %APPDATA%\Duostra. Data from before the rename is copied in once (see migrate.rs).
    let (roaming, local) = (folder("APPDATA")?, folder("LOCALAPPDATA")?.join("Duostra"));
    let data_dir = match env::var_os("DUOSTRA_DATA") {
        Some(d) => PathBuf::from(d),
        None => {
            let d = roaming.join("Duostra");
            migrate_legacy(&roaming.join("StreamFusion"), &d)?;
            d
        }
    };
    let web_dir = env::var_os("DUOSTRA_DATA").map_or(local.join("WebView2"), |d| PathBuf::from(d).join("WebView2"));
    // Coming from 1.0.x: the old browser storage can't be read, but its user has already seen the welcome page.
    let upgraded = !web_dir.exists() && data_dir.join("secrets.bin").exists();

    let rt = tokio::runtime::Runtime::new()?;
    let updates = Updates::new(data_dir.clone(), local.join("updates"), rt.handle().clone(), {
        let p = proxy.clone();
        move || drop(p.send_event(Ui::Update))
    });
    fs::create_dir_all(&data_dir)?;
    let secret_box = DpapiBox::open(&data_dir)?;
    let server = rt
        .block_on(start_server(Options { data_dir: data_dir.clone(), secret_box: Some(Box::new(secret_box)), updater: Some(updates.clone()), ..Default::default() }))
        .map_err(|e| match e.kind() {
            io::ErrorKind::AddrInUse => anyhow::anyhow!("Port 4848 is already in use. Is Duostra already running?"),
            _ => e.into(),
        })?;
    let _ = updates.app.set(server.clone());

    let prefs = Rc::new(RefCell::new(Prefs::load(data_dir.join("window.json"))));
    let children = Rc::new(RefCell::new(Children::default()));
    let mut context = WebContext::new(Some(web_dir));
    let main = main_window(&event_loop, &mut context, &proxy, &server, &prefs, &children, upgraded)?;

    let tray = Tray::new(&prefs.borrow())?;
    let hotkeys = GlobalHotKeyManager::new()?;
    let keys = ["Ctrl+Shift+KeyF", "Ctrl+Shift+KeyC", "Ctrl+Shift+KeyX"].map(|k| k.parse::<HotKey>().expect("valid shortcut"));
    for k in keys {
        let _ = hotkeys.register(k); // another program may own it
    }
    let p = proxy.clone();
    GlobalHotKeyEvent::set_event_handler(Some(move |e: GlobalHotKeyEvent| {
        if e.state() == HotKeyState::Pressed {
            let _ = p.send_event(Ui::HotKey(e.id()));
        }
    }));
    let p = proxy.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| drop(p.send_event(Ui::Menu(e.id().0.clone()))))));
    let p = proxy.clone();
    TrayIconEvent::set_event_handler(Some(move |e| {
        if matches!(e, TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }) {
            let _ = p.send_event(Ui::Show);
        }
    }));
    updates.start();

    let mut click_through = false;
    let mut next_pin = Instant::now();
    let mut updating = false;
    event_loop.run(move |event, _, flow| {
        let _keep = (&hotkeys, &tray, &context, &rt);
        match event {
            Event::NewEvents(StartCause::Init) => {}
            Event::WindowEvent { window_id, event, .. } if window_id == main.win.id() => match event {
                WindowEvent::Resized(_) | WindowEvent::Moved(_) => prefs.borrow_mut().remember(&main.win),
                WindowEvent::CloseRequested if prefs.borrow().is("minimizeToTray") => main.win.set_visible(false),
                // Electron kept running in the tray after a real close; the window can't come back, so quit instead.
                WindowEvent::CloseRequested => *flow = ControlFlow::Exit,
                _ => {}
            },
            Event::WindowEvent { window_id, event, .. } => {
                let mut c = children.borrow_mut();
                if c.popout.as_ref().is_some_and(|p| p.win.id() == window_id) {
                    match event {
                        WindowEvent::Resized(_) | WindowEvent::Moved(_) => prefs.borrow_mut().remember_popout(&c.popout.as_ref().unwrap().win),
                        WindowEvent::CloseRequested => {
                            c.popout = None;
                            click_through = false;
                        }
                        _ => {}
                    }
                } else if matches!(event, WindowEvent::CloseRequested) {
                    c.auth.retain(|p: &Pane| p.win.id() != window_id);
                }
            }
            Event::UserEvent(e) => match e {
                Ui::Show => show(&main.win),
                Ui::Loaded => main.win.set_visible(true),
                Ui::Update => {
                    updating = true;
                    *flow = ControlFlow::Exit;
                }
                Ui::Download(url) => save_file(&url, &server),
                Ui::HotKey(id) if id == keys[0].id() => {
                    // SAFETY: plain query without arguments.
                    if main.win.is_visible() && unsafe { GetForegroundWindow() } == hwnd(&main.win) { main.win.set_visible(false) } else { show(&main.win) }
                }
                Ui::HotKey(id) if id == keys[1].id() => toggle_popout(&main, &children),
                // Click-through: mouse passes to the game underneath; press again to interact (mod buttons, composer).
                Ui::HotKey(_) => {
                    if let Some(p) = children.borrow().popout.as_ref().filter(|p| p.win.is_visible()) {
                        click_through = !click_through;
                        let _ = p.win.set_ignore_cursor_events(click_through);
                        p.win.set_focusable(!click_through); // never steal focus (which can minimize a fullscreen game) while in click-through
                        let _ = p.web.evaluate_script(&format!("document.documentElement.style.opacity={}", if click_through { "'.85'" } else { "''" }));
                    }
                }
                Ui::Popout(m) => {
                    let mut c = children.borrow_mut();
                    let args: Vec<&str> = m.split(' ').collect();
                    match (&c.popout, &args[..]) {
                        (Some(_), ["close"]) => {
                            c.popout = None;
                            click_through = false;
                        }
                        (Some(p), ["size", w, h]) => {
                            if let (Ok(w), Ok(h)) = (w.parse::<f64>(), h.parse::<f64>()) {
                                p.win.set_inner_size(LogicalSize::new(w, h));
                            }
                        }
                        (Some(p), ["edge", dir]) => {
                            if let Some(d) = edge(dir) {
                                let _ = p.win.drag_resize_window(d);
                            }
                        }
                        _ => {}
                    }
                }
                Ui::Menu(id) => match id.as_str() {
                    "show" => show(&main.win),
                    "popout" => toggle_popout(&main, &children),
                    "overlay" => open_external(&server.overlay_url()),
                    "top" => {
                        prefs.borrow_mut().set("alwaysOnTop", tray.top.is_checked().into());
                        main.win.set_always_on_top(tray.top.is_checked());
                    }
                    "tray" => prefs.borrow_mut().set("minimizeToTray", tray.close.is_checked().into()),
                    "login" => {
                        let _ = set_login(tray.login.is_checked());
                        tray.login.set_checked(login());
                    }
                    "update" => {
                        duostra_server::Updater::check(&*updates);
                        show(&main.win);
                    }
                    "quit" => *flow = ControlFlow::Exit,
                    _ => {}
                },
            },
            // Quitting normally also installs a downloaded update.
            Event::LoopDestroyed => updates.run_setup(updating),
            _ => {}
        }
        if *flow == ControlFlow::Exit {
            return;
        }
        // Games often grab top-most when they gain focus; re-assert it without stealing focus from the game.
        *flow = match &children.borrow().popout {
            None => ControlFlow::Wait,
            Some(p) => {
                if Instant::now() >= next_pin {
                    if p.win.is_visible() {
                        pin(&p.win);
                    }
                    next_pin = Instant::now() + Duration::from_millis(1500);
                }
                ControlFlow::WaitUntil(next_pin)
            }
        };
    })
}

fn folder(var: &str) -> anyhow::Result<PathBuf> {
    env::var_os(var).map(PathBuf::from).ok_or_else(|| anyhow::anyhow!("%{var}% is not set"))
}

/// False when Duostra already runs; that copy is told to show its window.
fn single_instance(proxy: EventLoopProxy<Ui>) -> bool {
    let name = wide("Local\\Duostra-show-window");
    // SAFETY: `name` is a valid wide string; the handle is kept for the life of the process.
    unsafe {
        let event = CreateEventW(ptr::null(), 0, 0, name.as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event);
            return false;
        }
        let event = event as usize;
        std::thread::spawn(move || {
            while WaitForSingleObject(event as _, INFINITE) == 0 {
                let _ = proxy.send_event(Ui::Show);
            }
        });
    }
    true
}

fn main_window(target: &Target, context: &mut WebContext, proxy: &EventLoopProxy<Ui>, server: &Arc<App>, prefs: &Rc<RefCell<Prefs>>, children: &Rc<RefCell<Children>>, upgraded: bool) -> anyhow::Result<Pane> {
    let base = server.url.clone();
    let win = {
        let p = prefs.borrow();
        let win = WindowBuilder::new()
            .with_title("Duostra")
            .with_window_icon(icon())
            .with_background_color(DARK)
            .with_always_on_top(p.is("alwaysOnTop"))
            .with_visible(false)
            .build(target)?;
        p.place(&win);
        win
    };
    let (loaded, nav, new, down) = (proxy.clone(), base.clone(), base.clone(), proxy.clone());
    let (target, proxy, prefs, children) = (target.clone(), proxy.clone(), prefs.clone(), children.clone());
    let owner = hwnd(&win);
    let mut script = "if (window.Notification?.permission === 'default') Notification.requestPermission();".to_string();
    if upgraded {
        script += &format!("if (location.origin === '{base}') localStorage.sf_welcomed ??= '1';");
    }
    let web = WebViewBuilder::new_with_web_context(context)
        .with_initialization_script(script)
        .with_background_color(DARK)
        .with_additional_browser_args(BROWSER_ARGS)
        .with_permission_handler(allow)
        .with_on_page_load_handler(move |e, _| {
            if matches!(e, PageLoadEvent::Finished) {
                let _ = loaded.send_event(Ui::Loaded);
            }
        })
        .with_navigation_handler(move |url| stay_home(&nav, &url))
        .with_download_started_handler(move |url, _| {
            let _ = down.send_event(Ui::Download(url));
            false // saved by save_file, which asks where to put it
        })
        // OAuth sign-in opens in a child window sharing the session; external links open in the default browser.
        .with_new_window_req_handler(move |url, f| {
            let env = f.opener.environment;
            let pane = if url == format!("{new}/#/popout") {
                if let Some(p) = &children.borrow().popout {
                    pin(&p.win);
                    return NewWindowResponse::Deny;
                }
                popout_window(&target, env, &proxy, &new, &prefs.borrow())
            } else if url.starts_with(&format!("{new}/auth/")) {
                auth_window(&target, env, owner)
            } else {
                open_external(&url);
                return NewWindowResponse::Deny;
            };
            let Ok(pane) = pane else { return NewWindowResponse::Deny };
            let webview = pane.web.webview();
            let mut c = children.borrow_mut();
            if url.ends_with("#/popout") { c.popout = Some(pane) } else { c.auth.push(pane) }
            NewWindowResponse::Create { webview }
        })
        .build(&win).map_err(|e| anyhow::anyhow!("Duostra needs the Microsoft Edge WebView2 Runtime, which could not start.\nGet it from https://developer.microsoft.com/microsoft-edge/webview2\n\n{e}"))?;
    // The desktop window is a trusted client: give it a session cookie directly (no pairing needed).
    let mut cookie = Cookie::build(("sf_session", server.auth.create_session("desktop"))).domain("localhost").path("/").http_only(true).same_site(SameSite::Strict).build();
    cookie.set_max_age(wry::cookie::time::Duration::days(365));
    web.set_cookie(&cookie)?;
    web.load_url(&base)?;
    Ok(Pane { web, win })
}

fn popout_window(target: &Target, env: ICoreWebView2Environment, proxy: &EventLoopProxy<Ui>, base: &str, prefs: &Prefs) -> anyhow::Result<Pane> {
    let b = &prefs.v["popout"];
    let w = WindowBuilder::new()
        .with_title("Duostra Chat")
        .with_window_icon(icon())
        .with_inner_size(LogicalSize::new(b["width"].as_f64().unwrap_or(380.0), b["height"].as_f64().unwrap_or(600.0)))
        .with_min_inner_size(LogicalSize::new(260.0, 300.0))
        .with_decorations(false)
        .with_transparent(true)
        .with_undecorated_shadow(false)
        .with_always_on_top(true)
        .with_skip_taskbar(true);
    let saved = (b["x"].as_f64(), b["y"].as_f64());
    let win = w.with_visible(false).build(target)?;
    match saved {
        (Some(x), Some(y)) if on_screen(target.available_monitors(), x, y) => win.set_outer_position(LogicalPosition::new(x, y)),
        _ => center(&win),
    }
    win.set_visible(true);
    let (p, nav) = (proxy.clone(), base.to_string());
    let web = WebViewBuilder::new()
        .with_environment(env)
        .with_transparent(true)
        .with_permission_handler(allow)
        .with_initialization_script(include_str!("popout.js"))
        .with_ipc_handler(move |m| drop(p.send_event(Ui::Popout(m.into_body()))))
        .with_navigation_handler(move |url| stay_home(&nav, &url))
        .with_new_window_req_handler(|url, _| {
            open_external(&url);
            NewWindowResponse::Deny
        })
        .build(&win)?;
    Ok(Pane { web, win })
}
fn auth_window(target: &Target, env: ICoreWebView2Environment, owner: HWND) -> anyhow::Result<Pane> {
    let win = WindowBuilder::new()
        .with_title("Duostra")
        .with_window_icon(icon())
        .with_background_color(DARK)
        .with_owner_window(owner as _)
        .with_visible(false)
        .build(target)?;
    win.set_inner_size(without_frame(&win, 520.0, 760.0));
    center(&win);
    win.set_visible(true);
    let web = WebViewBuilder::new().with_environment(env).with_background_color(DARK).build(&win)?;
    Ok(Pane { web, win })
}

fn allow(k: PermissionKind) -> PermissionResponse {
    if matches!(k, PermissionKind::Notifications | PermissionKind::ClipboardRead) { PermissionResponse::Allow } else { PermissionResponse::Default }
}
/// Our own pages load in the window; web links go to the default browser.
fn stay_home(base: &str, url: &str) -> bool {
    let ours = is_ours(base, url);
    if !ours {
        open_external(url);
    }
    ours
}
fn is_ours(base: &str, url: &str) -> bool {
    url == "about:blank" || url.strip_prefix(base).is_some_and(|r| r.is_empty() || r.starts_with('/'))
}
fn open_external(url: &str) {
    if url.starts_with("https://") || url.starts_with("http://localhost:") {
        let (verb, url) = (wide("open"), wide(url));
        // SAFETY: both strings are NUL-terminated and outlive the call.
        unsafe { ShellExecuteW(ptr::null_mut(), verb.as_ptr(), url.as_ptr(), ptr::null(), ptr::null(), SW_SHOWNORMAL) };
    }
}

/// The chat history export: ask where to save it, then write it.
fn save_file(url: &str, server: &Arc<App>) {
    let Ok(url) = reqwest::Url::parse(url) else { return };
    let Some(history) = server.hub.history.as_ref().filter(|_| url.path() == "/api/history/export.csv") else { return };
    let name = format!("duostra-chat-{}.csv", chrono::Utc::now().format("%Y-%m-%d"));
    let Some(file) = rfd::FileDialog::new().set_file_name(name).add_filter("CSV", &["csv"]).save_file() else { return };
    let filter = url.query_pairs().into_owned().collect();
    let r = history.csv(&filter).map_err(io::Error::other).and_then(|csv| fs::write(file, csv));
    if let Err(e) = r {
        server.hub.log("error", "history", format!("Export failed: {e}"));
    }
}
// ---- windows ----
fn show(w: &Window) {
    if w.is_minimized() {
        w.set_minimized(false);
    }
    w.set_visible(true);
    w.set_focus();
}
fn toggle_popout(main: &Pane, children: &Rc<RefCell<Children>>) {
    match &children.borrow().popout {
        // SAFETY: the window is alive while borrowed.
        Some(p) if p.win.is_visible() => unsafe {
            ShowWindow(hwnd(&p.win), SW_HIDE);
        },
        Some(p) => pin(&p.win),
        None => drop(main.web.evaluate_script("window.open('/#/popout','sf-popout')")),
    }
}
/// Show above everything without taking focus.
fn pin(w: &Window) {
    // SAFETY: the window is alive while borrowed.
    unsafe { SetWindowPos(hwnd(w), HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW) };
}
fn hwnd(w: &Window) -> HWND {
    w.hwnd() as _
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn icon() -> Option<Icon> {
    Icon::from_resource(1, None).ok()
}
fn edge(d: &str) -> Option<ResizeDirection> {
    use ResizeDirection::*;
    Some(match d {
        "n" => North,
        "s" => South,
        "w" => West,
        "e" => East,
        "nw" => NorthWest,
        "ne" => NorthEast,
        "sw" => SouthWest,
        "se" => SouthEast,
        _ => return None,
    })
}
fn on_screen(monitors: impl Iterator<Item = tao::monitor::MonitorHandle>, x: f64, y: f64) -> bool {
    monitors.into_iter().any(|m| {
        let (p, s) = (m.position().to_logical::<f64>(m.scale_factor()), m.size().to_logical::<f64>(m.scale_factor()));
        x + 100.0 > p.x && x < p.x + s.width - 50.0 && y + 20.0 > p.y && y < p.y + s.height - 50.0
    })
}

// ---- window.json ----
struct Prefs {
    file: PathBuf,
    v: Value,
}
impl Prefs {
    fn load(file: PathBuf) -> Prefs {
        let mut v = json!({ "width": 1440, "height": 900, "alwaysOnTop": false, "minimizeToTray": true });
        for (k, x) in read_json(&file).as_object().into_iter().flatten() {
            v[k] = x.clone();
        }
        Prefs { file, v }
    }
    fn is(&self, k: &str) -> bool {
        self.v[k] == true
    }
    fn set(&mut self, k: &str, x: Value) {
        if self.v[k] != x {
            self.v[k] = x;
            let _ = fs::write(&self.file, self.v.to_string());
        }
    }
    /// Sizes in the file include the frame.
    fn place(&self, w: &Window) {
        let n = |k: &str| self.v[k].as_f64();
        if let (Some(x), Some(y)) = (n("x"), n("y"))
            && on_screen(w.available_monitors(), x, y)
        {
            w.set_outer_position(LogicalPosition::new(x, y));
            w.set_inner_size(without_frame(w, n("width").unwrap_or(1440.0), n("height").unwrap_or(900.0)));
        } else {
            w.set_inner_size(without_frame(w, n("width").unwrap_or(1440.0), n("height").unwrap_or(900.0)));
            center(w);
        }
        w.set_min_inner_size(Some(without_frame(w, 380.0, 420.0)));
        if self.is("maximized") {
            w.set_maximized(true);
        }
    }
    fn remember(&mut self, w: &Window) {
        if !w.is_visible() || w.is_minimized() {
            return;
        }
        if !w.is_maximized() {
            for (k, x) in bounds(w) {
                self.set(k, x.into());
            }
        }
        self.set("maximized", w.is_maximized().into());
    }
    fn remember_popout(&mut self, w: &Window) {
        self.set("popout", bounds(w).into_iter().map(|(k, x)| (k.to_string(), x.into())).collect::<serde_json::Map<_, _>>().into());
    }
}
fn without_frame(w: &Window, width: f64, height: f64) -> LogicalSize<f64> {
    let k = w.scale_factor();
    let (o, i) = (w.outer_size().to_logical::<f64>(k), w.inner_size().to_logical::<f64>(k));
    LogicalSize::new(width - (o.width - i.width), height - (o.height - i.height))
}
fn center(w: &Window) {
    if let Some(m) = w.current_monitor().or_else(|| w.primary_monitor()) {
        let (p, s, o) = (m.position(), m.size(), w.outer_size());
        let gap = |a: u32, b: u32| (a as i32 - b as i32).max(0) / 2;
        w.set_outer_position(tao::dpi::PhysicalPosition::new(p.x + gap(s.width, o.width), p.y + gap(s.height, o.height)));
    }
}
fn bounds(w: &Window) -> [(&'static str, i64); 4] {
    let k = w.scale_factor();
    let (p, s) = (w.outer_position().unwrap_or_default().to_logical::<f64>(k), w.outer_size().to_logical::<f64>(k));
    [("x", p.x), ("y", p.y), ("width", s.width), ("height", s.height)].map(|(n, v)| (n, v.round() as i64))
}

// ---- tray ----
struct Tray {
    _icon: TrayIcon,
    top: CheckMenuItem,
    close: CheckMenuItem,
    login: CheckMenuItem,
}
impl Tray {
    fn new(p: &Prefs) -> anyhow::Result<Tray> {
        let item = |id: &str, text: &str, on: bool| MenuItem::with_id(id, text, on, None);
        let check = |id: &str, text: &str, on: bool| CheckMenuItem::with_id(id, text, true, on, None);
        let (top, close, start) = (
            check("top", "Always on top", p.is("alwaysOnTop")),
            check("tray", "Minimize to tray on close", p.is("minimizeToTray")),
            check("login", "Launch on Windows startup", login()),
        );
        let menu = Menu::with_items(&[
            &item("show", "Show Duostra", true),
            &item("popout", "Pop-out chat (Ctrl+Shift+C)", true),
            &item("", "Pop-out click-through: Ctrl+Shift+X", false),
            &item("overlay", "Open OBS overlay URL in browser", true),
            &PredefinedMenuItem::separator(),
            &top,
            &close,
            &start,
            &PredefinedMenuItem::separator(),
            &item("update", "Check for updates", updater::installed()),
            &item("quit", "Quit Duostra", true),
        ])?;
        let icon = tray_icon::Icon::from_resource(1, Some((16, 16)))?;
        let _icon = TrayIconBuilder::new().with_tooltip("Duostra").with_icon(icon).with_menu(Box::new(menu)).with_menu_on_left_click(false).build()?;
        Ok(Tray { _icon, top, close, login: start })
    }
}

fn login() -> bool {
    let exe = env::current_exe().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let run = RegKey::predef(HKEY_CURRENT_USER).open_subkey(RUN_KEY).and_then(|k| k.get_value::<String, _>(RUN_NAME));
    run.is_ok_and(|v| v.to_lowercase().contains(&exe))
}
fn set_login(on: bool) -> io::Result<()> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE)?;
    if on { key.set_value(RUN_NAME, &format!("\"{}\"", env::current_exe()?.display())) } else { key.delete_value(RUN_NAME) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_pages_stay_in_the_window() {
        let base = "http://localhost:4848";
        assert!(is_ours(base, base) && is_ours(base, "http://localhost:4848/#/chat"));
        assert!(!is_ours(base, "http://localhost:48480/") && !is_ours(base, "http://evil.test/"));
    }
}
