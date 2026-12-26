//! Duostra backend: one process, one set of platform connections, shared by desktop app, OBS dock and overlay.
pub mod history;
pub mod hub;
pub mod localauth;
pub mod migrate;
pub mod obs;
pub mod platforms;
#[cfg(windows)]
pub mod secretbox;
pub mod store;
pub mod util;

use axum::{
    Router,
    body::Bytes,
    extract::{
        DefaultBodyLimit, FromRequest, FromRequestParts, Path, Query, Request, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header},
    middleware::{Next, from_fn_with_state},
    response::{Html, IntoResponse, Redirect, Response},
    routing::{delete, get, post, put},
};
use futures_util::{SinkExt, StreamExt};
use history::{Filter, History};
use hub::{Hub, Scope};
use localauth::{LocalAuth, session_cookie, session_token};
use obs::Obs;
use platforms::{Creds, Ctx, ModAction, twitch::Twitch, youtube::YouTube};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    env, io,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
    time::Duration,
};
use store::{SecretBox, Store};
use util::{ApiError, now, rand, text, truncate};

pub static OVERLAYS: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(include_str!("../overlays.json")).unwrap());

/// The built web UI (`cargo xtask web`), compiled into release builds.
#[derive(rust_embed::RustEmbed)]
#[folder = "../web/dist"]
#[allow_missing = true]
struct Assets;

/// In-app updates; only the installed desktop app has them.
pub trait Updater: Send + Sync {
    fn state(&self) -> Value;
    fn check(&self);
    fn install(&self) -> bool;
}

#[derive(Default)]
pub struct Options {
    pub data_dir: PathBuf,
    pub secret_box: Option<Box<dyn SecretBox>>,
    /// Defaults to $PORT, then 4848.
    pub port: Option<u16>,
    /// Serve the UI from a folder instead of the built-in copy.
    pub web_dir: Option<PathBuf>,
    pub updater: Option<Arc<dyn Updater>>,
}

pub struct App {
    pub hub: Arc<Hub>,
    pub store: Arc<Store>,
    pub auth: LocalAuth,
    pub twitch: Arc<Twitch>,
    pub youtube: Arc<YouTube>,
    pub obs: Arc<Obs>,
    pub url: String,
    port: u16,
    web_dir: Option<PathBuf>,
    updater: Option<Arc<dyn Updater>>,
    oauth_states: Mutex<HashMap<String, (String, i64)>>, // state -> (platform, expiry)
    recent_sends: Mutex<HashMap<String, i64>>,           // clientId / text fingerprint -> time (duplicate guard)
}
type Ax = State<Arc<App>>;

pub async fn start_server(o: Options) -> io::Result<Arc<App>> {
    for dir in [PathBuf::from("."), o.data_dir.clone()] {
        let _ = dotenvy::from_path(dir.join(".env")); // optional; real environment variables win
    }
    let port = o.port.or_else(|| env::var("PORT").ok()?.parse().ok()).unwrap_or(4848);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?; // before touching data: another copy may own it
    let store = Arc::new(Store::new(&o.data_dir, o.secret_box)?);
    let history = History::open(&o.data_dir);
    let failed = history.as_ref().err().map(|e| format!("SQLite unavailable, history disabled: {e}"));
    let hub = Arc::new(Hub::new(store.clone(), history.ok()));
    if let Some(m) = failed {
        hub.log("warn", "history", m);
    }
    let base = format!("http://localhost:{port}");
    let http = platforms::http_client();
    let cx = |platform: &str, prefix: &'static str, key: &'static str| {
        let s = store.clone();
        let creds: Creds = Arc::new(move || {
            let saved = s.secret("appCreds");
            let get = |env_key: &str, k: &str| env::var(format!("{prefix}_CLIENT_{env_key}")).ok().filter(|v| !v.is_empty()).unwrap_or_else(|| text(&saved[format!("{key}{k}")]).to_string());
            (get("ID", "Id"), get("SECRET", "Secret"))
        });
        Ctx { hub: hub.clone(), store: store.clone(), creds, redirect_uri: format!("{base}/auth/{platform}/callback"), http: http.clone() }
    };
    let app = Arc::new(App {
        auth: LocalAuth::new(store.clone()),
        twitch: Arc::new(Twitch::new(cx("twitch", "TWITCH", "twitch"))),
        youtube: Arc::new(YouTube::new(cx("youtube", "GOOGLE", "google"))),
        obs: Obs::new(hub.clone()),
        hub,
        store,
        url: base,
        port,
        web_dir: o.web_dir,
        updater: o.updater,
        oauth_states: Default::default(),
        recent_sends: Default::default(),
    });

    let router = Router::new()
        .route("/pair", get(pair))
        .route("/api/pair", post(async |State(a): Ax| api(json!({ "code": a.auth.create_pair_code(600_000), "expiresInMin": 10 }))))
        .route("/api/pair/revoke", post(revoke))
        .route("/auth/{platform}/start", get(auth_start))
        .route("/auth/{platform}/callback", get(auth_callback))
        .route("/api/disconnect/{platform}", post(disconnect))
        .route("/api/reconnect/{platform}", post(reconnect))
        .route("/api/state", get(async |State(a): Ax| api(a.public_state())))
        .route("/api/update/check", post(update_check))
        .route("/api/update/install", post(update_install))
        .route("/api/settings", put(save_settings))
        .route("/api/credentials", put(credentials))
        .route("/api/logs", get(async |State(a): Ax| api(json!(a.hub.lock().logs))))
        .route("/api/send", post(send))
        .route("/api/mod", post(moderate))
        .route("/api/user/{platform}/{id}", get(user_info))
        .route("/api/feature", post(feature))
        .route("/api/test-alert", post(test_alert))
        .route("/api/obs/config", put(obs_config))
        .route("/api/obs/connect", post(async |State(a): Ax| { a.obs.connect().await; api(a.obs.state()) }))
        .route("/api/obs/disconnect", post(async |State(a): Ax| { a.obs.disconnect(); api(a.obs.state()) }))
        .route("/api/obs/action", post(obs_action))
        .route("/api/obs/add-overlay", post(obs_add_overlay))
        .route("/api/goals/reset", post(async |State(a): Ax| { a.hub.reset_goals(); ok() }))
        .route("/api/history", get(async |State(a): Ax, Query(f): Query<Filter>| a.history(|h| h.search(&f).map(|r| api(json!(r))))))
        .route("/api/history", delete(async |State(a): Ax| a.history(|h| h.clear().map(|_| ok()))))
        .route("/api/history/activity", get(async |State(a): Ax, Query(f): Query<Filter>| {
            let hours = f.get("hours").and_then(|h| h.parse().ok()).filter(|h| *h > 0).unwrap_or(24).min(720);
            a.history(|h| h.activity(hours).map(|r| api(json!(r))))
        }))
        .route("/api/history/export.csv", get(export_csv))
        .route("/api/data/delete-all", post(delete_all))
        .route("/api/overlay/config", get(async |State(a): Ax, Query(q): Query<Filter>| match a.auth.check_overlay(param(&q, "key")) {
            true => api(json!({ "overlay": a.store.setting("/overlay") })),
            false => err(401, "Bad key"),
        }))
        .route("/api/overlay/rotate", post(async |State(a): Ax| { a.auth.rotate_overlay(); api(json!({ "url": a.overlay_url() })) }))
        .route("/ws", get(ws))
        .fallback(static_file)
        .layer(DefaultBodyLimit::max(256 * 1024))
        .layer(from_fn_with_state(app.clone(), guard))
        .with_state(app.clone());
    tokio::spawn(async move { axum::serve(listener, router).await });

    let a = app.clone();
    tokio::spawn(async move {
        let mut n = 0u32;
        loop {
            if n.is_multiple_of(720)
                && let Some(h) = &a.hub.history
            {
                h.prune(&a.store); // hourly
            }
            n = n.wrapping_add(1);
            tokio::time::sleep(Duration::from_secs(5)).await;
            a.hub.tick();
        }
    });
    app.twitch.start();
    app.youtube.start();
    if app.store.setting("/obs/autoConnect") == true {
        let obs = app.obs.clone();
        tokio::spawn(async move { obs.connect().await });
    }
    Ok(app)
}

// ---- replies ----
fn api(v: Value) -> Response {
    axum::Json(v).into_response()
}
fn ok() -> Response {
    api(json!({ "ok": true }))
}
fn err(status: u16, msg: impl AsRef<str>) -> Response {
    (StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR), api(json!({ "error": msg.as_ref() }))).into_response()
}
fn param<'a>(q: &'a Filter, k: &str) -> &'a str {
    q.get(k).map_or("", String::as_str)
}
/// The app relies on plain 302s (axum's named helpers use 303/307/308).
fn redirect(to: &str) -> Response {
    (StatusCode::FOUND, [(header::LOCATION, to)]).into_response()
}

/// JSON request body; an empty one is Null.
struct Body(Value);
impl<S: Send + Sync> FromRequest<S> for Body {
    type Rejection = Response;
    async fn from_request(req: Request, s: &S) -> Result<Self, Response> {
        let is_json = req.headers().get(header::CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(b"application/json"));
        let b = Bytes::from_request(req, s).await.map_err(IntoResponse::into_response)?;
        if b.is_empty() {
            return Ok(Body(Value::Null));
        }
        if !is_json {
            return Err(err(415, "Unsupported Media Type"));
        }
        serde_json::from_slice(&b).map(Body).map_err(|e| err(400, e.to_string()))
    }
}

impl App {
    fn authed(&self, h: &HeaderMap) -> bool {
        h.get(header::COOKIE).and_then(|c| c.to_str().ok()).is_some_and(|c| self.auth.check(session_token(c)))
    }
    fn local(&self, host: &str) -> bool {
        host == format!("localhost:{}", self.port) || host == format!("127.0.0.1:{}", self.port)
    }
    /// None = no Origin header.
    fn origin_ok(&self, h: &HeaderMap) -> Option<bool> {
        let o = h.get(header::ORIGIN)?;
        Some(o.to_str().ok().and_then(|o| o.strip_prefix("http://")).is_some_and(|h| self.local(h)))
    }
    pub fn overlay_url(&self) -> String {
        format!("{}/overlay.html?key={}", self.url, self.auth.overlay_key())
    }
    fn public_state(&self) -> Value {
        let mut s = self.hub.snapshot(Scope::Full);
        let account = |t: Value, configured: bool, caps: Value| {
            let on = !t.is_null();
            json!({ "connected": on, "user": t["displayName"], "configured": configured, "capabilities": if on { caps } else { json!({}) } })
        };
        util::assign(&mut s, json!({
            "settings": self.store.settings(), "obs": self.obs.state(),
            "accounts": {
                "twitch": account(self.twitch.tokens(), self.twitch.configured(), self.twitch.capabilities()),
                "youtube": account(self.youtube.tokens(), self.youtube.configured(), self.youtube.capabilities())
            },
            "security": { "tokensEncrypted": self.store.encrypted(), "obsPasswordSet": !self.store.secret("obsPassword").is_null() },
            "history": { "available": self.hub.history.is_some(), "count": self.hub.history.as_ref().map_or(0, History::count) },
            "overlayUrl": self.overlay_url(),
            "limits": { "twitch": platforms::twitch::MAX_LEN, "youtube": platforms::youtube::MAX_LEN },
            "update": self.updater.as_ref().map(|u| u.state()) // null when not running as the installed desktop app
        }));
        s
    }
    fn history(&self, f: impl FnOnce(&History) -> rusqlite::Result<Response>) -> Response {
        match &self.hub.history {
            None => err(503, "SQLite unavailable"),
            Some(h) => f(h).unwrap_or_else(|e| err(500, e.to_string())),
        }
    }
    async fn send_to(&self, platform: &str, msg: &str) -> Value {
        let r = if platform == "twitch" { self.twitch.send(msg).await } else { self.youtube.send(msg).await };
        match r {
            Ok(v) => json!({ "ok": true, "id": v["id"] }),
            Err(e) => {
                self.hub.log("warn", platform, format!("Send failed: {e}"));
                json!({ "ok": false, "error": e.message, "retryAfterMs": e.retry_after_ms })
            }
        }
    }
}

// ---- Local security: DNS-rebinding (Host), CSRF (Origin), session cookie ----
fn is_public(path: &str) -> bool {
    ["/assets/", "/overlay", "/pair", "/api/overlay"].iter().any(|p| path.starts_with(p)) || ["/auth/twitch/callback", "/auth/youtube/callback", "/favicon.png", "/ws"].contains(&path)
}
async fn guard(State(a): Ax, req: Request, next: Next) -> Response {
    let (h, path) = (req.headers(), req.uri().path().to_string());
    if !h.get(header::HOST).and_then(|v| v.to_str().ok()).is_some_and(|v| a.local(v)) {
        return (StatusCode::FORBIDDEN, "Forbidden host").into_response();
    }
    if req.method() != Method::GET {
        let site = h.get("sec-fetch-site");
        match a.origin_ok(h) {
            Some(false) => return err(403, "Forbidden origin"),
            None if site.is_some_and(|s| s != "same-origin") => return err(403, "Forbidden"),
            _ => {}
        }
    }
    let mut res = if is_public(&path) || a.authed(h) {
        next.run(req).await
    } else if path == "/" || path.ends_with(".html") {
        (StatusCode::UNAUTHORIZED, Html(locked_page(""))).into_response()
    } else {
        err(401, "Not paired")
    };
    let h = res.headers_mut();
    h.insert("X-Content-Type-Options", HeaderValue::from_static("nosniff"));
    h.insert("Referrer-Policy", HeaderValue::from_static("no-referrer"));
    if h.get(header::CONTENT_TYPE).is_some_and(|t| t.as_bytes().starts_with(b"text/html")) {
        // the Overlays page frames live previews
        let framing = if path.starts_with("/overlay.html") { "'self'" } else { "'none'" };
        h.insert(header::CONTENT_SECURITY_POLICY, format!("{CSP}; frame-ancestors {framing}").parse().unwrap());
    }
    res
}

async fn static_file(State(a): Ax, uri: Uri) -> Response {
    let path = match uri.path().trim_start_matches('/') {
        "" => "index.html",
        p => p,
    };
    let safe = path.split(['/', '\\']).all(|s| !s.is_empty() && s != ".." && !s.contains(':'));
    let data = match &a.web_dir {
        _ if !safe => None,
        Some(d) => tokio::fs::read(d.join(path)).await.ok(),
        None => Assets::get(path).map(|f| f.data.into_owned()),
    };
    let Some(data) = data else { return err(404, "Not found") };
    let mime = match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("wasm") => "application/wasm",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-cache")], data).into_response()
}

// ---- pairing ----
async fn pair(State(a): Ax, Query(q): Query<Filter>, h: HeaderMap) -> Response {
    let next = if param(&q, "next") == "dock" { "/#/dock" } else { "/" };
    if a.authed(&h) {
        return redirect(next);
    }
    match a.auth.redeem(param(&q, "code")) {
        Some(t) => ([(header::SET_COOKIE, session_cookie(&t))], redirect(next)).into_response(),
        None => (StatusCode::UNAUTHORIZED, Html(locked_page(r#"<p style="color:#f87171">That pairing code is invalid or expired.</p>"#))).into_response(),
    }
}
async fn revoke(State(a): Ax) -> Response {
    a.auth.revoke_all();
    let t = a.auth.create_session("paired");
    ([(header::SET_COOKIE, session_cookie(&t))], ok()).into_response()
}

// ---- OAuth ----
async fn auth_start(State(a): Ax, Path(p): Path<String>) -> Response {
    let state = rand(24);
    let url = match p.as_str() {
        "twitch" => a.twitch.auth_url(&state),
        "youtube" => a.youtube.auth_url(&state),
        _ => return err(404, "Not found"),
    };
    match url {
        Ok(url) => {
            let mut states = a.oauth_states.lock().unwrap();
            states.retain(|_, s| s.1 > now());
            states.insert(state, (p, now() + 600_000));
            Redirect::to(&url).into_response()
        }
        Err(e) => result_page(false, &e.message),
    }
}
async fn auth_callback(State(a): Ax, Path(p): Path<String>, Query(q): Query<Filter>) -> Response {
    let (state, code, error) = (param(&q, "state"), param(&q, "code"), param(&q, "error"));
    let s = a.oauth_states.lock().unwrap().remove(state);
    if !s.is_some_and(|(platform, exp)| platform == p && exp > now()) {
        return (StatusCode::BAD_REQUEST, result_page(false, "Invalid or expired sign-in attempt. Please try again.")).into_response();
    }
    if !error.is_empty() || code.is_empty() {
        let why = if error.is_empty() { "no code".into() } else { truncate(error, 80) };
        return result_page(false, &format!("Authorization was not granted ({why})."));
    }
    let (name, r) = if p == "twitch" { ("Twitch", a.twitch.handle_callback(code).await) } else { ("YouTube", a.youtube.handle_callback(code, state).await) };
    match r {
        Ok(()) => result_page(true, &format!("{name} connected!")),
        Err(e) => {
            a.hub.log("error", &p, format!("OAuth failed: {e}"));
            result_page(false, &e.message)
        }
    }
}
async fn disconnect(State(a): Ax, Path(p): Path<String>) -> Response {
    match p.as_str() {
        "twitch" => a.twitch.disconnect().await,
        "youtube" => a.youtube.disconnect().await,
        _ => return err(404, "Not found"),
    }
    ok()
}
async fn reconnect(State(a): Ax, Path(p): Path<String>) -> Response {
    match p.as_str() {
        "twitch" => a.twitch.start(),
        "youtube" => a.youtube.start(),
        _ => return err(404, "Not found"),
    }
    ok()
}

// ---- state & settings ----
const NO_UPDATER: &str = "Updates only work in the installed desktop app";
async fn update_check(State(a): Ax) -> Response {
    let Some(u) = &a.updater else { return err(404, NO_UPDATER) };
    u.check();
    api(u.state())
}
async fn update_install(State(a): Ax) -> Response {
    let Some(u) = &a.updater else { return err(404, NO_UPDATER) };
    if u.install() { ok() } else { err(409, "No update is ready yet") }
}
async fn save_settings(State(a): Ax, Body(b): Body) -> Response {
    let s = match a.store.update_settings(&b) {
        Ok(s) => s,
        Err(e) => return err(500, format!("Could not save settings: {e}")),
    };
    a.hub.broadcast("settings", &s);
    a.hub.broadcast("overlay", &a.hub.overlay_config());
    if let Some(h) = &a.hub.history {
        h.prune(&a.store);
    }
    api(s)
}
async fn credentials(State(a): Ax, Body(b): Body) -> Response {
    a.store.update_secret("appCreds", |cur| {
        for k in ["twitchId", "twitchSecret", "googleId", "googleSecret"] {
            let v = truncate(text(&b[k]).trim(), 200);
            if !v.is_empty() {
                util::assign(cur, json!({ k: v }));
            }
        }
    });
    ok()
}

// ---- messaging ----
async fn send(State(a): Ax, Body(b): Body) -> Response {
    let (msg, target, id) = (text(&b["text"]), text(&b["target"]), text(&b["clientId"]));
    if msg.trim().is_empty() {
        return err(400, "Message is empty");
    }
    if !["twitch", "youtube", "both"].contains(&target) {
        return err(400, "Invalid target");
    }
    {
        let now = now();
        let fingerprint = format!("{target}|{msg}");
        let mut recent = a.recent_sends.lock().unwrap();
        recent.retain(|_, t| *t >= now - 60_000);
        if !id.is_empty() && recent.contains_key(id) {
            return err(409, "Duplicate send ignored");
        }
        if recent.get(&fingerprint).is_some_and(|t| *t > now - 2000) {
            return err(409, "Same message sent less than 2s ago");
        }
        if !id.is_empty() {
            recent.insert(id.into(), now);
        }
        recent.insert(fingerprint, now);
    }
    let to = async |p: &str| if target == p || target == "both" { Some(a.send_to(p, msg).await) } else { None };
    let (t, y) = tokio::join!(to("twitch"), to("youtube"));
    let results: serde_json::Map<_, _> = [("twitch", t), ("youtube", y)].into_iter().filter_map(|(k, v)| Some((k.to_string(), v?))).collect();
    api(json!({ "results": results }))
}

// ---- moderation ----
async fn moderate(State(a): Ax, Body(b): Body) -> Response {
    let (platform, action) = (text(&b["platform"]), text(&b["action"]));
    if !["twitch", "youtube"].contains(&platform) || !["delete", "timeout", "ban", "unban"].contains(&action) {
        return err(400, "Invalid request");
    }
    if action == "ban" && b["confirm"] != true {
        return err(400, "Permanent bans require confirmation");
    }
    let m = ModAction {
        action: action.into(),
        message_id: text(&b["messageId"]).into(),
        user_id: text(&b["userId"]).into(),
        duration: b["duration"].as_f64().map(|d| d as i64).filter(|d| *d != 0),
        reason: text(&b["reason"]).into(),
    };
    let r = if platform == "twitch" { a.twitch.moderate(&m).await } else { a.youtube.moderate(&m).await };
    match r {
        Ok(()) => {
            a.hub.log("info", platform, format!("Moderation: {action} {}", if m.user_id.is_empty() { &m.message_id } else { &m.user_id }));
            ok()
        }
        Err(e) => err(if e.status == 403 { 403 } else { 502 }, e.message),
    }
}
async fn user_info(State(a): Ax, Path((p, id)): Path<(String, String)>) -> Response {
    let r: Result<Option<Value>, ApiError> = match p.as_str() {
        "twitch" => a.twitch.user_info(&id).await,
        "youtube" => a.youtube.user_info(&id).await,
        _ => return err(404, "Not found"),
    };
    match r {
        Ok(Some(u)) => api(u),
        Ok(None) => err(404, "User not found"),
        Err(e) => err(502, e.message),
    }
}
async fn feature(State(a): Ax, Body(b): Body) -> Response {
    let m = a.hub.lock().messages.iter().find(|m| m["id"] == b["id"]).cloned();
    if let Some(m) = &m {
        let u = &m["user"];
        a.hub.broadcast("feature", &json!({ "id": m["id"], "platform": m["platform"], "user": { "name": u["name"], "color": u["color"], "badges": u["badges"] }, "parts": m["parts"], "paid": m["paid"] }));
    }
    api(json!({ "ok": m.is_some() }))
}

// ---- alerts test mode (clearly labelled simulated events) ----
async fn test_alert(State(a): Ax, Body(b): Body) -> Response {
    let kind = text(&b["type"]);
    let (platform, details) = match kind {
        "follow" => ("twitch", "New follower"),
        "sub" => ("twitch", "Tier 1 subscription"),
        "gift" => ("twitch", "Gifted 5 Tier 1 subs"),
        "raid" => ("twitch", "Raiding with 42 viewers"),
        "cheer" => ("twitch", "500 bits"),
        "redeem" => ("twitch", "Hydrate!"),
        "superchat" => ("youtube", "$10.00 · \"Love the stream!\""),
        "supersticker" => ("youtube", "$5.00 · Sticker"),
        "member" => ("youtube", "New member"),
        "giftmember" => ("youtube", "Gifted 3 memberships"),
        _ => return err(400, "Unknown alert type"),
    };
    a.hub.add_event(json!({ "platform": platform, "type": kind, "user": "TestUser", "details": details, "simulated": true }));
    ok()
}

// ---- OBS (password stored server-side, never returned) ----
async fn obs_config(State(a): Ax, Body(b): Body) -> Response {
    let mut patch = json!({});
    let url = text(&b["url"]);
    let host = url.strip_prefix("ws://").or_else(|| url.strip_prefix("wss://")).and_then(|r| r.split('/').next()).unwrap_or("");
    if !host.is_empty() && host.chars().all(|c| c.is_ascii_alphanumeric() || "_.-[]:".contains(c)) {
        patch["url"] = url.into();
    }
    if b["autoConnect"].is_boolean() {
        patch["autoConnect"] = b["autoConnect"].clone();
    }
    if let Err(e) = a.store.update_settings(&json!({ "obs": patch })) {
        return err(500, format!("Could not save settings: {e}"));
    }
    if let Some(p) = b["password"].as_str() {
        a.store.set_secret("obsPassword", if p.is_empty() { Value::Null } else { p.into() });
    }
    ok()
}
async fn obs_action(State(a): Ax, Body(b): Body) -> Response {
    let action = text(&b["action"]);
    if action == "stopStream" && b["confirm"] != true {
        return err(400, "Stopping the stream requires confirmation");
    }
    a.obs.call(action, text(&b["scene"])).await.map_or_else(|e| err(400, e), |_| ok())
}
async fn obs_add_overlay(State(a): Ax, Body(b): Body) -> Response {
    let id = text(&b["id"]);
    let Some(o) = OVERLAYS.get(id) else { return err(400, "Unknown overlay") };
    let url = format!("{}&w={}", a.overlay_url(), id.replacen(':', "&s=", 1));
    a.obs.add_overlay(o, &url).await.map_or_else(|e| err(400, e), api)
}

// ---- history ----
async fn export_csv(State(a): Ax, Query(f): Query<Filter>) -> Response {
    let name = format!("attachment; filename=\"duostra-chat-{}.csv\"", chrono::Utc::now().format("%Y-%m-%d"));
    a.history(|h| h.csv(&f).map(|c| ([(header::CONTENT_TYPE, "text/csv; charset=utf-8".to_string()), (header::CONTENT_DISPOSITION, name)], c).into_response()))
}
async fn delete_all(State(a): Ax) -> Response {
    if let Some(Err(e)) = a.hub.history.as_ref().map(History::clear) {
        return err(500, e.to_string());
    }
    tokio::join!(a.twitch.disconnect(), a.youtube.disconnect());
    a.store.set_secret("appCreds", Value::Null);
    a.store.set_secret("obsPassword", Value::Null);
    ok()
}

// ---- WebSocket ----
async fn ws(State(a): Ax, headers: HeaderMap, req: Request) -> Response {
    let q: Filter = Query::try_from_uri(req.uri()).map(|Query(q)| q).unwrap_or_default();
    // An overlay link always gets the read-only overlay feed, even in a browser that also holds a session cookie.
    let scope = match q.get("overlay") {
        Some(k) => a.auth.check_overlay(k).then_some(Scope::Overlay),
        None => a.authed(&headers).then_some(Scope::Full),
    };
    let Some(scope) = scope.filter(|_| a.origin_ok(&headers) != Some(false)) else { return err(403, "Forbidden") };
    let (mut parts, _) = req.into_parts();
    match WebSocketUpgrade::from_request_parts(&mut parts, &a).await {
        Ok(up) => up.max_message_size(4096).on_upgrade(move |s| client(a, s, scope)),
        Err(e) => e.into_response(),
    }
}
async fn client(a: Arc<App>, socket: WebSocket, scope: Scope) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    a.hub.add_client(scope, tx);
    loop {
        tokio::select! {
            m = rx.recv() => {
                let Some(m) = m else { return };
                if sink.send(Message::text(m)).await.is_err() { return }
            },
            m = stream.next() => if !matches!(m, Some(Ok(_))) { return },
        }
    }
}

const CSP: &str = "default-src 'self'; img-src 'self' https: data:; style-src 'self' 'unsafe-inline'; connect-src 'self' ws://localhost:* ws://127.0.0.1:*; script-src 'self' 'wasm-unsafe-eval'";
const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><title>Duostra</title>
<body style="font-family:Segoe UI,sans-serif;background:#0e0e12;color:#e5e5ea;display:grid;place-items:center;height:100vh;margin:0">
"#;
fn locked_page(msg: &str) -> String {
    format!(
        r#"{PAGE}<div style="max-width:440px;text-align:center"><h2>🔒 Duostra is locked</h2>{msg}
<p>This local dashboard needs to be paired before it can be used.</p>
<p>Use the pairing link printed in the Duostra console, or in the desktop app open <b>Settings → OBS</b> and copy the <b>OBS dock URL</b>.</p></div>"#
    )
}
fn result_page(ok: bool, msg: &str) -> Response {
    let msg = msg.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;");
    Html(format!(r#"{PAGE}<div style="text-align:center"><div style="font-size:48px">{}</div><h2>{msg}</h2><p>You can close this window.</p></div>"#, if ok { "✅" } else { "⚠️" })).into_response()
}
