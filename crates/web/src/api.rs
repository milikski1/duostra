//! Client state: one WebSocket to the local backend + REST helpers. No secrets ever reach this code.
use leptos::{
    prelude::*,
    wasm_bindgen::{JsCast, JsValue, closure::Closure},
};
use serde::{Deserialize, Deserializer, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    cell::{Cell, OnceCell, RefCell},
    collections::BTreeMap,
    rc::Rc,
    sync::Arc,
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Twitch,
    Youtube,
}
pub use Platform::{Twitch, Youtube};
impl Platform {
    pub const ALL: [Platform; 2] = [Twitch, Youtube];
    pub fn id(self) -> &'static str {
        if self == Twitch { "twitch" } else { "youtube" }
    }
    pub fn name(self) -> &'static str {
        if self == Twitch { "Twitch" } else { "YouTube" }
    }
    pub fn from_id(s: &str) -> Option<Platform> {
        Self::ALL.into_iter().find(|p| p.id() == s)
    }
}

/// null and missing both mean the default.
fn or_default<'de, D: Deserializer<'de>, T: Deserialize<'de> + Default>(d: D) -> Result<T, D::Error> {
    Ok(Option::deserialize(d)?.unwrap_or_default())
}

macro_rules! data {
    ($($name:ident { $($(#[$m:meta])* $f:ident: $t:ty),* $(,)? })*) => {$(
        #[derive(Clone, Default, PartialEq, Debug, Deserialize)]
        #[serde(rename_all = "camelCase", default)]
        pub struct $name { $($(#[$m])* #[serde(deserialize_with = "or_default")] pub $f: $t),* }
    )*};
}
data! {
    Badge { id: String, title: String, url: Option<String> }
    User { id: Option<String>, name: String, color: Option<String>, badges: Vec<Badge> }
    Part { t: String, v: String, url: String, alt: String }
    Reply { user: String, text: String }
    Paid { amount: String }
    PlatStats { live: bool, viewers: Option<u64>, title: Option<String>, category: Option<String>, started_at: Option<String>, status: Option<String> }
    Counts { twitch: u64, youtube: u64 }
    Sample { m: f64, twitch: u64, youtube: u64 }
    Stats { twitch: PlatStats, youtube: PlatStats, combined_viewers: u64, counts: Counts, total: u64, mpm: Counts, stream_start: Option<f64>, minutes: Vec<Sample>, trend: Vec<Sample> }
    PlatStatus { state: String, error: Option<String>, note: Option<String>, unavailable: Vec<String> }
    Statuses { twitch: PlatStatus, youtube: PlatStatus }
    Account { connected: bool, user: Option<String>, configured: bool, capabilities: BTreeMap<String, bool> }
    Accounts { twitch: Account, youtube: Account }
    ObsOutput { name: String, kind: String, active: bool }
    ObsStats { dropped_frames: u64, total_frames: u64, duration_ms: f64, reconnecting: bool, fps: f64, cpu: f64, render_skipped: u64 }
    Obs { connected: bool, streaming: bool, recording: bool, scene: Option<String>, scenes: Vec<String>, outputs: Vec<ObsOutput>, stats: Option<ObsStats>, bitrate_kbps: u64, error: Option<String> }
    Security { tokens_encrypted: bool, obs_password_set: bool }
    HistoryInfo { available: bool, count: u64 }
    UpdateInfo { state: String, current: String, version: Option<String>, percent: f64, deadline: Option<f64>, error: Option<String> }
}

#[derive(Clone, PartialEq, Debug, Deserialize)]
pub struct Msg {
    pub id: String,
    pub platform: Platform,
    #[serde(default)]
    pub ts: f64,
    pub user: User,
    #[serde(default, deserialize_with = "or_default")]
    pub text: String,
    pub parts: Vec<Part>,
    #[serde(default)]
    pub reply: Option<Reply>,
    #[serde(default)]
    pub paid: Option<Paid>,
    #[serde(default, deserialize_with = "or_default")]
    pub highlighted: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub deleted: bool,
    #[serde(default, deserialize_with = "or_default")]
    pub hl: Vec<String>,
    #[serde(default)]
    pub sus: Option<String>,
}
#[derive(Clone, PartialEq, Debug, Deserialize)]
pub struct Ev {
    pub id: String,
    pub platform: Platform,
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, deserialize_with = "or_default")]
    pub user: String,
    #[serde(default, deserialize_with = "or_default")]
    pub details: String,
    #[serde(default, deserialize_with = "or_default")]
    pub ts: f64,
    #[serde(default, deserialize_with = "or_default")]
    pub simulated: bool,
}

macro_rules! by_platform { ($($s:ty => $t:ty),*) => {$(
    impl $s { pub fn of(&self, p: Platform) -> &$t { if p == Twitch { &self.twitch } else { &self.youtube } } }
)*}; }
by_platform!(Stats => PlatStats, Counts => u64, Statuses => PlatStatus, Accounts => Account);

pub fn parse<T: DeserializeOwned + Default>(v: &Value) -> T {
    T::deserialize(v).unwrap_or_default()
}
/// Skips entries that don't parse instead of losing the whole list.
pub fn parse_list<T: DeserializeOwned>(v: &Value) -> Vec<T> {
    v.as_array().into_iter().flatten().filter_map(|x| T::deserialize(x).ok()).collect()
}

#[derive(Clone)]
pub struct Confirm {
    pub title: String,
    pub body: String,
    pub danger: &'static str,
    pub yes: Callback<()>,
}
#[derive(Clone, PartialEq)]
pub struct Toast {
    pub id: u32,
    pub text: String,
    pub ok: bool,
}
#[derive(Clone)]
pub struct ModEntry {
    pub ts: f64,
    pub platform: Platform,
    pub action: String,
    pub user: String,
}

#[derive(Clone, Copy)]
pub struct State {
    pub ready: RwSignal<bool>,
    pub online: RwSignal<bool>,
    pub locked: RwSignal<bool>,
    pub messages: RwSignal<Vec<Arc<Msg>>>,
    pub events: RwSignal<Vec<Ev>>,
    pub status: RwSignal<Statuses>,
    pub stats: RwSignal<Stats>,
    pub obs: RwSignal<Obs>,
    pub settings: RwSignal<Value>,
    pub accounts: RwSignal<Accounts>,
    pub security: RwSignal<Security>,
    pub history: RwSignal<HistoryInfo>,
    pub overlay_url: RwSignal<String>,
    pub limits: RwSignal<Counts>,
    pub update: RwSignal<Option<UpdateInfo>>,
    pub now: RwSignal<f64>,
    pub confirm: RwSignal<Option<Confirm>>,
    pub toasts: RwSignal<Vec<Toast>>,
    pub mod_log: RwSignal<Vec<ModEntry>>,
}
type Listener = Rc<dyn Fn(&str, &Value)>;
thread_local! {
    static STATE: OnceCell<State> = const { OnceCell::new() };
    static LISTENER: RefCell<Option<Listener>> = const { RefCell::new(None) };
    static ATTEMPT: Cell<u32> = const { Cell::new(0) };
}
/// The app-wide state. `init` must run first, under the root owner.
pub fn st() -> State {
    STATE.with(|s| *s.get().expect("state not initialised"))
}
pub fn init() {
    macro_rules! new { ($($f:ident),*) => { State { $($f: Default::default()),* } }; }
    let s = new!(ready, online, locked, messages, events, status, stats, obs, settings, accounts, security, history, overlay_url, limits, update, now, confirm, toasts, mod_log);
    s.now.set(now());
    s.limits.set(Counts { twitch: 500, youtube: 200 });
    STATE.with(|c| c.set(s).ok());
    set_interval(move || s.now.set(now()), Duration::from_secs(1));
    connect();
}
/// Called for every server push while mounted.
pub fn on_server(f: impl Fn(&str, &Value) + 'static) {
    LISTENER.with(|l| *l.borrow_mut() = Some(Rc::new(f)));
    on_cleanup(|| LISTENER.with(|l| *l.borrow_mut() = None));
}

// ---------- settings ----------
pub fn setting(ptr: &str) -> Value {
    st().settings.with(|s| s.pointer(ptr).cloned().unwrap_or_default())
}
pub fn s_bool(ptr: &str) -> bool {
    setting(ptr) == true
}
pub fn s_num(ptr: &str) -> f64 {
    setting(ptr).as_f64().unwrap_or(0.0)
}
pub fn s_str(ptr: &str) -> String {
    setting(ptr).as_str().unwrap_or("").into()
}
pub fn s_list(ptr: &str) -> Vec<String> {
    parse_list(&setting(ptr))
}
/// "/a/b" + v = {"a":{"b":v}}
pub fn save(ptr: &str, v: impl Into<Value>) {
    save_patch(ptr.rsplit('/').filter(|k| !k.is_empty()).fold(v.into(), |v, k| json!({ k: v })));
}
pub fn save_patch(patch: Value) {
    leptos::task::spawn_local(async move {
        match api("PUT", "/api/settings", Some(patch)).await {
            Ok(s) => st().settings.set(s),
            Err(e) => toast(e, false),
        }
    });
}

// ---------- server ----------
pub async fn api(method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
    let method = method.parse().map_err(|_| "bad method".to_string())?;
    let b = gloo_net::http::RequestBuilder::new(path).method(method);
    let req = match body {
        Some(v) => b.json(&v),
        None => b.build(),
    }
    .map_err(|e| e.to_string())?;
    let r = req.send().await.map_err(|e| e.to_string())?;
    if r.status() == 401 {
        st().locked.set(true);
    }
    let j: Value = r.json().await.unwrap_or_default();
    if r.ok() { Ok(j) } else { Err(j["error"].as_str().map_or_else(|| format!("Request failed ({})", r.status()), str::to_string)) }
}
/// Fire a request; errors become a toast, `then` runs on success.
pub fn call(method: &'static str, path: impl Into<String>, body: Option<Value>, then: impl FnOnce(Value) + 'static) {
    let path = path.into();
    leptos::task::spawn_local(async move {
        match api(method, &path, body).await {
            Ok(v) => then(v),
            Err(e) => toast(e, false),
        }
    });
}
pub fn refresh() {
    leptos::task::spawn_local(async {
        let Ok(d) = api("GET", "/api/state", None).await else { return };
        let s = st();
        s.settings.set(d["settings"].clone());
        s.accounts.set(parse(&d["accounts"]));
        s.obs.set(parse(&d["obs"]));
        s.security.set(parse(&d["security"]));
        s.history.set(parse(&d["history"]));
        s.overlay_url.set(parse(&d["overlayUrl"]));
        s.limits.set(parse(&d["limits"]));
        s.update.set(parse(&d["update"]));
        load(&d);
        s.ready.set(true);
    });
}
fn load(d: &Value) {
    let s = st();
    s.messages.set(parse_list(&d["messages"]).into_iter().map(Arc::new).collect());
    s.events.set(parse_list(&d["events"]));
    s.status.set(parse(&d["status"]));
    s.stats.set(parse(&d["stats"]));
}

/// Opens a socket whose handlers live as long as the page.
pub fn socket(url: &str, on_open: impl FnMut() + 'static, on_message: impl FnMut(&str, &Value) + 'static, on_close: impl FnOnce() + 'static) {
    let Ok(ws) = web_sys::WebSocket::new(url) else { return };
    let (mut on_open, mut on_message) = (on_open, on_message);
    let open = Closure::<dyn FnMut()>::new(move || on_open());
    let msg = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |e: web_sys::MessageEvent| {
        if let Some(m) = e.data().as_string().and_then(|t| serde_json::from_str::<Value>(&t).ok()) {
            on_message(m["type"].as_str().unwrap_or(""), &m["data"]);
        }
    });
    ws.set_onopen(Some(open.as_ref().unchecked_ref()));
    ws.set_onmessage(Some(msg.as_ref().unchecked_ref()));
    // Dropping the handlers inside onclose frees them once per reconnect.
    let own = ws.clone();
    let close = Closure::once_into_js(move || {
        own.set_onopen(None);
        own.set_onmessage(None);
        drop((open, msg));
        on_close();
    });
    ws.set_onclose(Some(close.unchecked_ref()));
}
pub fn retry_delay(attempt: u32, max: u64) -> Duration {
    Duration::from_millis(max.min(500 << attempt.min(10)))
}

fn connect() {
    refresh();
    let host = window().location().host().unwrap_or_default();
    socket(
        &format!("ws://{host}/ws"),
        || {
            ATTEMPT.set(0);
            st().online.set(true);
        },
        on_push,
        || {
            st().online.set(false);
            set_timeout(connect, retry_delay(ATTEMPT.replace(ATTEMPT.get() + 1), 15_000));
        },
    );
}

fn on_push(kind: &str, d: &Value) {
    let s = st();
    let platform = || Platform::deserialize(&d["platform"]).ok();
    let mark = |hit: &dyn Fn(&Msg) -> bool| {
        s.messages.update(|l| l.iter_mut().filter(|m| Some(m.platform) == platform() && hit(m)).for_each(|m| Arc::make_mut(m).deleted = true));
    };
    match kind {
        "hello" => load(d),
        "chat" => {
            if let Ok(m) = Msg::deserialize(d) {
                s.messages.update(|l| {
                    let i = l.iter().rposition(|x| x.ts <= m.ts).map_or(0, |i| i + 1);
                    l.insert(i, Arc::new(m));
                    let extra = l.len().saturating_sub(1500);
                    l.drain(..extra);
                });
            }
        }
        "event" => {
            if let Ok(e) = Ev::deserialize(d) {
                s.events.update(|l| {
                    l.insert(0, e);
                    l.truncate(200);
                });
            }
        }
        "delete" => mark(&|m| d["id"] == m.id.as_str()),
        "clearUser" => {
            let ids: Vec<String> = parse_list(&d["ids"]);
            mark(&|m| ids.contains(&m.id));
        }
        "status" => {
            let next: Statuses = parse(d);
            let changed = s.status.with_untracked(|was| Platform::ALL.iter().any(|p| was.of(*p).state != next.of(*p).state));
            s.status.set(next);
            if changed {
                refresh();
            }
        }
        "stats" => s.stats.set(parse(d)),
        "obs" => s.obs.set(parse(d)),
        "settings" => s.settings.set(d.clone()),
        "update" => s.update.set(parse(d)),
        _ => {}
    }
    let l = LISTENER.with(|l| l.borrow().clone());
    if let Some(f) = l {
        f(kind, d);
    }
}

// ---------- helpers ----------
pub fn now() -> f64 {
    js_sys::Date::now()
}
pub fn local(k: &str) -> Option<String> {
    window().local_storage().ok()??.get_item(k).ok()?
}
pub fn set_local(k: &str, v: &str) {
    if let Ok(Some(s)) = window().local_storage() {
        let _ = s.set_item(k, v);
    }
}
pub fn toast(text: impl Into<String>, ok: bool) {
    thread_local!(static ID: Cell<u32> = const { Cell::new(0) });
    let id = ID.replace(ID.get() + 1);
    let t = st().toasts;
    t.update(|l| {
        let extra = l.len().saturating_sub(3);
        l.drain(..extra);
        l.push(Toast { id, text: text.into(), ok });
    });
    set_timeout(move || t.update(|l| l.retain(|x| x.id != id)), Duration::from_millis(3500));
}
pub fn confirm(title: impl Into<String>, body: impl Into<String>, danger: &'static str, yes: impl Fn() + Send + Sync + 'static) {
    st().confirm.set(Some(Confirm { title: title.into(), body: body.into(), danger, yes: Callback::new(move |_| yes()) }));
}
pub fn copy(text: String) {
    let p = window().navigator().clipboard().write_text(&text);
    leptos::task::spawn_local(async move {
        let ok = wasm_bindgen_futures::JsFuture::from(p).await.is_ok();
        toast(if ok { "Copied to clipboard" } else { "Copy failed" }, ok);
    });
}
pub fn encode(s: &str) -> String {
    js_sys::encode_uri_component(s).into()
}
/// Local time/date text with Intl options, in the user's language.
pub fn fmt_date(ts: f64, options: Value) -> String {
    let lang = window().navigator().language().unwrap_or_else(|| "en-US".into());
    let options = js_sys::JSON::parse(&options.to_string()).unwrap_or(JsValue::UNDEFINED);
    js_sys::Date::new(&ts.into()).to_locale_string(&lang, &options).into()
}
pub fn fmt_time(ts: f64) -> String {
    fmt_date(ts, json!({ "hour": "2-digit", "minute": "2-digit" }))
}
pub fn fmt_num(n: impl Into<Option<u64>>) -> String {
    match n.into() {
        None => "—".into(),
        Some(n) if n >= 10_000 => format!("{:.1}k", n as f64 / 1000.0),
        Some(n) => js_sys::Number::from(n as f64).to_locale_string(&window().navigator().language().unwrap_or_else(|| "en-US".into())).into(),
    }
}
pub fn fmt_dur(ms: f64) -> String {
    let s = (ms.max(0.0) / 1000.0) as u64;
    format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
}
pub fn uptime(s: &PlatStats, now: f64) -> String {
    match &s.started_at {
        Some(t) if s.live => fmt_dur(now - js_sys::Date::parse(t)),
        _ => "—".into(),
    }
}
pub fn open_window(url: &str, name: &str, features: &str) -> Option<web_sys::Window> {
    window().open_with_url_and_target_and_features(url, name, features).ok()?
}
pub fn open_auth(p: Platform) {
    let w = open_window(&format!("/auth/{}/start", p.id()), "sf-auth", "width=520,height=760");
    fn poll(w: Option<web_sys::Window>) {
        if w.as_ref().is_none_or(|w| w.closed().unwrap_or(true)) {
            return refresh();
        }
        set_timeout(move || poll(w), Duration::from_millis(700));
    }
    set_timeout(move || poll(w), Duration::from_millis(700));
}
