//! Integration: the real server on a random port, no platform accounts connected.
use duostra_server::{App, Options, Updater, hub::Hub, start_server, util::now};
use futures_util::{SinkExt, StreamExt};
use reqwest::{Client, Method, Response, redirect::Policy};
use serde_json::{Value, json};
use std::{
    fs,
    sync::{Arc, Mutex},
    time::Duration,
};
use tempfile::{TempDir, tempdir};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{Message, client::IntoClientRequest},
};

struct T {
    app: Arc<App>,
    http: Client,
    cookie: String,
    _dirs: [TempDir; 2],
}
async fn setup_with(updater: Option<Arc<dyn Updater>>) -> T {
    let (web, data) = (tempdir().unwrap(), tempdir().unwrap());
    fs::write(web.path().join("index.html"), "<p>app</p>").unwrap();
    fs::write(web.path().join("overlay.html"), "<p>overlay</p>").unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let app = start_server(Options { data_dir: data.path().into(), port: Some(port), web_dir: Some(web.path().into()), updater, ..Default::default() }).await.unwrap();
    let cookie = format!("sf_session={}", app.auth.create_session("test"));
    // Skips Windows' slow ::1 attempt; the server only listens on 127.0.0.1.
    let http = Client::builder().redirect(Policy::none()).resolve("localhost", ([127, 0, 0, 1], port).into()).build().unwrap();
    T { app, http, cookie, _dirs: [web, data] }
}
async fn setup() -> T {
    setup_with(None).await
}
impl T {
    async fn call(&self, m: Method, path: &str, body: Value) -> Response {
        let r = self.http.request(m, format!("{}{path}", self.app.url)).header("cookie", &self.cookie).header("origin", &self.app.url);
        if body.is_null() { r } else { r.json(&body) }.send().await.unwrap()
    }
    async fn get(&self, path: &str) -> Response {
        self.call(Method::GET, path, Value::Null).await
    }
    async fn post(&self, path: &str, body: Value) -> Response {
        self.call(Method::POST, path, body).await
    }
    /// Collects what a socket receives; None when the server refuses it.
    async fn ws(&self, query: &str, cookie: bool) -> Option<Arc<Mutex<Vec<Value>>>> {
        let mut r = format!("{}/ws{query}", self.app.url.replace("http://localhost", "ws://127.0.0.1")).into_client_request().unwrap();
        if cookie {
            r.headers_mut().insert("cookie", self.cookie.parse().unwrap());
        }
        let (mut ws, _) = connect_async(r).await.ok()?;
        let got = Arc::new(Mutex::new(vec![serde_json::from_str(ws.next().await?.ok()?.to_text().ok()?).ok()?]));
        let out = got.clone();
        tokio::spawn(async move {
            while let Some(Ok(m)) = ws.next().await {
                out.lock().unwrap().push(serde_json::from_str(m.to_text().unwrap()).unwrap());
            }
        });
        Some(got)
    }
    fn message(&self, platform: &str, id: &str, text: &str) {
        self.app.hub.add_message(json!({ "id": id, "platform": platform, "ts": now(), "user": { "id": "secret-id", "name": "Bob", "badges": [] }, "text": text, "parts": [{ "t": "text", "v": text }] }));
    }
}
async fn body(r: Response) -> Value {
    r.json().await.unwrap()
}
fn csp(r: &Response) -> String {
    r.headers()["content-security-policy"].to_str().unwrap().into()
}

#[tokio::test]
async fn unpaired_requests_and_wrong_hosts_are_rejected() {
    let t = setup().await;
    assert_eq!(t.http.get(format!("{}/api/state", t.app.url)).send().await.unwrap().status(), 401);
    let r = t.http.get(format!("{}/", t.app.url)).send().await.unwrap();
    assert_eq!(r.status(), 401);
    assert!(r.text().await.unwrap().contains("locked"));
    let r = t.http.get(format!("{}/api/state", t.app.url)).header("host", "evil.com").header("cookie", &t.cookie).send().await.unwrap();
    assert_eq!(r.status(), 403); // DNS rebinding
}

#[tokio::test]
async fn pairing_sets_a_strict_cookie_and_grants_access() {
    let t = setup().await;
    let r = t.http.get(format!("{}/pair?code={}", t.app.url, t.app.auth.create_pair_code(600_000))).send().await.unwrap();
    assert_eq!(r.status(), 302);
    let sc = r.headers()["set-cookie"].to_str().unwrap().to_string();
    assert!(sc.contains("HttpOnly") && sc.contains("SameSite=Strict"));
    let page = t.http.get(format!("{}/", t.app.url)).header("cookie", sc.split(';').next().unwrap()).send().await.unwrap();
    assert_eq!(page.status(), 200);
    assert!(csp(&page).contains("default-src 'self'"));
    let st = body(t.get("/api/state").await).await;
    assert_eq!(st["accounts"]["twitch"]["connected"], false);
    assert_eq!(st["update"], Value::Null);
    assert!(!st.to_string().contains("obsPassword\""));
    assert_eq!(t.get("/%2e%2e/secrets.bin").await.status(), 404);
}

#[tokio::test]
async fn cross_origin_post_is_blocked() {
    let t = setup().await;
    let post = |k: &str, v: &str| t.http.post(format!("{}/api/goals/reset", t.app.url)).header("cookie", &t.cookie).header(k, v).send();
    assert_eq!(post("origin", "https://evil.com").await.unwrap().status(), 403);
    assert_eq!(post("sec-fetch-site", "cross-site").await.unwrap().status(), 403);
    assert_eq!(post("origin", &t.app.url).await.unwrap().status(), 200);
}

#[tokio::test]
async fn send_reports_failure_per_platform_and_rejects_duplicates() {
    let t = setup().await;
    let m = json!({ "text": "hello", "target": "both", "clientId": "c1" });
    let r = body(t.post("/api/send", m.clone()).await).await;
    assert_eq!((&r["results"]["twitch"]["ok"], &r["results"]["youtube"]["ok"]), (&json!(false), &json!(false)));
    assert_eq!(t.post("/api/send", m).await.status(), 409);
}

#[tokio::test]
async fn ban_and_stop_stream_require_confirmation() {
    let t = setup().await;
    assert_eq!(t.post("/api/mod", json!({ "platform": "twitch", "action": "ban", "userId": "1" })).await.status(), 400);
    assert_eq!(t.post("/api/obs/action", json!({ "action": "stopStream" })).await.status(), 400);
}

#[tokio::test]
async fn overlay_socket_needs_its_key_and_gets_public_data_only() {
    let t = setup().await;
    let q = format!("?overlay={}", t.app.auth.overlay_key());
    assert!(t.ws("?overlay=wrong", false).await.is_none());
    assert!(t.ws("?overlay=wrong", true).await.is_none(), "a bad key is refused even with a session cookie");
    assert!(t.ws("", false).await.is_none());
    let got = t.ws(&q, true).await.unwrap(); // overlay feed even with a session cookie
    t.post("/api/test-alert", json!({ "type": "follow" })).await;
    t.message("twitch", "x", "hi");
    t.app.hub.set_status("twitch", json!({ "state": "connecting" }));
    tokio::time::sleep(Duration::from_millis(150)).await;
    let msgs = got.lock().unwrap().clone();
    assert_eq!(msgs[0]["type"], "hello");
    assert_eq!(msgs[0]["data"]["overlay"]["chatStyle"], "box");
    assert!(msgs[0]["data"].get("settings").is_none());
    assert_eq!(msgs.iter().find(|m| m["type"] == "event").unwrap()["data"]["simulated"], true);
    assert!(msgs.iter().any(|m| m["type"] == "chat"));
    assert!(!json!(msgs).to_string().contains("secret-id"));
    assert!(!msgs.iter().any(|m| m["type"] == "status" || m["type"] == "obs"));
}

#[tokio::test]
async fn overlay_settings_are_sent_and_goals_count_real_events_and_survive_restarts() {
    let t = setup().await;
    t.call(Method::PUT, "/api/settings", json!({ "widgets": { "goal": { "target": 10, "title": "Subs!" } } })).await;
    let got = t.ws(&format!("?overlay={}", t.app.auth.overlay_key()), false).await.unwrap();
    let o = got.lock().unwrap()[0]["data"]["overlay"].clone();
    assert_eq!((&o["widgets"]["goal"]["target"], &o["widgets"]["goal"]["type"]), (&json!(10), &json!("follow")));
    assert_eq!(o["alerts"]["enabled"]["follow"], true);
    t.app.hub.add_event(json!({ "platform": "twitch", "type": "follow", "user": "Real" }));
    t.app.hub.add_event(json!({ "platform": "twitch", "type": "follow", "user": "Fake", "simulated": true }));
    assert_eq!(t.app.hub.lock().goal_counts["follow"], 1);
    assert_eq!(Hub::new(t.app.store.clone(), None).lock().goal_counts["follow"], 1);
    t.post("/api/goals/reset", Value::Null).await;
    assert!(t.app.hub.lock().goal_counts.is_empty());
}

struct FakeUpdater(Mutex<(Value, u32)>);
impl Updater for FakeUpdater {
    fn state(&self) -> Value {
        self.0.lock().unwrap().0.clone()
    }
    fn check(&self) {}
    fn install(&self) -> bool {
        let mut s = self.0.lock().unwrap();
        let ready = s.0["state"] == "ready";
        s.1 += ready as u32;
        ready
    }
}
#[tokio::test]
async fn update_routes_404_without_updater_409_until_ready_then_install() {
    assert_eq!(setup().await.post("/api/update/install", Value::Null).await.status(), 404);
    let u = Arc::new(FakeUpdater(Mutex::new((json!({ "state": "downloading" }), 0))));
    let t = setup_with(Some(u.clone())).await;
    assert_eq!(t.post("/api/update/install", Value::Null).await.status(), 409);
    u.0.lock().unwrap().0 = json!({ "state": "ready", "version": "9.9.9" });
    assert_eq!(body(t.get("/api/state").await).await["update"]["version"], "9.9.9");
    assert_eq!(t.post("/api/update/install", Value::Null).await.status(), 200);
    assert_eq!(u.0.lock().unwrap().1, 1);
}

#[tokio::test]
async fn history_is_opt_in_searchable_exportable_and_deletable() {
    let t = setup().await;
    t.message("youtube", "h0", "findme before opt-in");
    t.call(Method::PUT, "/api/settings", json!({ "history": { "enabled": true } })).await;
    t.message("youtube", "h1", "=cmd findme");
    t.message("twitch", "h2", "100% other");
    let find = async |q: &str| body(t.get(&format!("/api/history?{q}")).await).await.as_array().unwrap().len();
    assert_eq!((find("q=findme").await, find("q=100%25").await, find("platform=twitch&user=BOB").await, find("q=&user=&platform=").await), (1, 1, 1, 2));
    assert_eq!(body(t.get("/api/history/activity?hours=24").await).await[0]["youtube"], 1);
    assert!(t.get("/api/history/export.csv?q=").await.text().await.unwrap().contains("'=cmd findme"));
    t.app.hub.delete_message("twitch", "h2");
    assert_eq!(find("").await, 1);
    t.call(Method::DELETE, "/api/history", Value::Null).await;
    assert_eq!(find("").await, 0);
}

#[tokio::test]
async fn overlays_can_be_framed_by_the_app_only() {
    let t = setup().await;
    assert!(csp(&t.http.get(format!("{}/overlay.html?key=x", t.app.url)).send().await.unwrap()).contains("frame-ancestors 'self'"));
    assert!(csp(&t.get("/").await).contains("frame-ancestors 'none'"));
}

/// Enough of OBS WebSocket v5 to log in with a password and add overlays.
async fn fake_obs(calls: Arc<Mutex<Vec<(String, Value)>>>) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", l.local_addr().unwrap());
    tokio::spawn(async move {
        while let Ok((s, _)) = l.accept().await {
            let mut ws = tokio_tungstenite::accept_async(s).await.unwrap();
            let send = |v: Value| Message::text(v.to_string());
            ws.send(send(json!({ "op": 0, "d": { "rpcVersion": 1, "authentication": { "challenge": "ch", "salt": "sa" } } }))).await.unwrap();
            let id: Value = serde_json::from_str(ws.next().await.unwrap().unwrap().to_text().unwrap()).unwrap();
            // base64(sha256(base64(sha256("pw" + "sa")) + "ch")), computed independently
            if id["d"]["authentication"] != "OBS_AUTH" && id["d"]["authentication"] != expected_auth() {
                let frame = tokio_tungstenite::tungstenite::protocol::CloseFrame { code: 4009.into(), reason: "Authentication failed.".into() };
                let _ = ws.close(Some(frame)).await;
                continue;
            }
            ws.send(send(json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } }))).await.unwrap();
            let (mut scenes, mut inputs) = (vec![json!({ "sceneName": "Game" })], Vec::<Value>::new());
            while let Some(Ok(m)) = ws.next().await {
                let Ok(m) = serde_json::from_str::<Value>(m.to_text().unwrap()) else { break };
                let (kind, a) = (m["d"]["requestType"].as_str().unwrap().to_string(), m["d"]["requestData"].clone());
                let reply = match kind.as_str() {
                    "GetStreamStatus" | "GetRecordStatus" => json!({ "outputActive": false }),
                    "GetCurrentProgramScene" => json!({ "currentProgramSceneName": "Game" }),
                    "GetSceneList" => json!({ "scenes": scenes }),
                    "CreateScene" => { scenes.push(json!({ "sceneName": a["sceneName"] })); json!({}) }
                    "GetSceneItemList" => json!({ "sceneItems": inputs.iter().filter(|i| i["sceneName"] == a["sceneName"]).map(|i| json!({ "sourceName": i["inputName"] })).collect::<Vec<_>>() }),
                    "GetInputList" => json!({ "inputs": inputs }),
                    "CreateInput" => { inputs.push(a.clone()); json!({ "sceneItemId": 7 }) }
                    "GetVideoSettings" => json!({ "baseWidth": 1280, "baseHeight": 720 }),
                    _ => json!({}),
                };
                calls.lock().unwrap().push((kind, a));
                ws.send(send(json!({ "op": 7, "d": { "requestId": m["d"]["requestId"], "requestStatus": { "result": true, "code": 100 }, "responseData": reply } }))).await.unwrap();
            }
        }
    });
    url
}
fn expected_auth() -> Value {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use sha2::{Digest, Sha256};
    let secret = STANDARD.encode(Sha256::digest("pwsa"));
    STANDARD.encode(Sha256::digest(secret + "ch")).into()
}

#[tokio::test]
async fn obs_login_and_add_overlay_creates_once_then_only_refreshes_the_link() {
    let t = setup().await;
    let calls = Arc::new(Mutex::new(vec![]));
    let url = fake_obs(calls.clone()).await;
    let add = async |id: &str| t.post("/api/obs/add-overlay", json!({ "id": id })).await;
    assert_eq!(add("chat").await.status(), 400); // OBS not connected
    t.call(Method::PUT, "/api/obs/config", json!({ "url": url, "password": "nope" })).await;
    let s = body(t.post("/api/obs/connect", Value::Null).await).await;
    assert_eq!((&s["connected"], &s["error"]), (&json!(false), &json!("Authentication failed.")));
    t.call(Method::PUT, "/api/obs/config", json!({ "password": "pw" })).await;
    let s = body(t.post("/api/obs/connect", Value::Null).await).await;
    assert_eq!((&s["connected"], &s["scene"]), (&json!(true), &json!("Game")));
    let input_url = |i: usize| calls.lock().unwrap().iter().filter(|c| c.0 == "CreateInput").nth(i).unwrap().1["inputSettings"]["url"].as_str().unwrap().to_string();
    assert_eq!(body(add("chat").await).await, json!({ "scene": "Game", "updated": false }));
    assert!(input_url(0).ends_with("&w=chat"));
    calls.lock().unwrap().retain(|c| c.0 != "SetSceneItemTransform");
    assert_eq!(body(add("chat").await).await, json!({ "scene": "Game", "updated": true }));
    assert_eq!(calls.lock().unwrap().iter().filter(|c| c.0 == "CreateInput" || c.0 == "SetSceneItemTransform").count(), 1);
    assert_eq!(body(add("scene:brb").await).await["scene"], "Duostra Be right back scene");
    assert!(input_url(1).ends_with("&w=scene&s=brb"));
    assert_eq!(add("constructor").await.status(), 400);
}
