use axum::{Json, Router, extract::Request, http::StatusCode, response::IntoResponse};
use duostra_server::{
    hub::Hub,
    localauth::LocalAuth,
    migrate::{MARKER, migrate_legacy},
    platforms::{Ctx, http_client, twitch::Twitch, youtube::YouTube},
    store::{DEFAULTS, SecretBox, Store, merge},
    util::{TokenBucket, classify, csv_cell, insert_sorted, now},
};
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    fs, io,
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tempfile::{TempDir, tempdir};

#[test]
fn message_ordering_late_messages_are_inserted_chronologically_and_capped() {
    let mut a = vec![];
    for ts in [10, 30, 20, 5, 40] {
        insert_sorted(&mut a, json!({ "ts": ts }), 4);
    }
    assert_eq!(a.iter().map(|x| x["ts"].as_i64().unwrap()).collect::<Vec<_>>(), [10, 20, 30, 40]);
}

#[test]
fn rate_limit_blocks_after_capacity_and_refills() {
    let mut b = TokenBucket::new(2.0, 1000.0);
    assert_eq!((b.take_at(0.0), b.take_at(0.0)), (0, 0));
    assert!(b.take_at(0.0) > 0);
    assert_eq!(b.take_at(600.0), 0);
}

#[test]
fn highlights_and_suspicious_detection() {
    let mut hl = DEFAULTS["highlights"].clone();
    hl["keywords"] = json!(["giveaway"]);
    let sus = |t: &str| classify(&json!({ "text": t, "user": {} }), &hl, &[]).1;
    let r = classify(&json!({ "text": "hey @Streamer giveaway when?", "user": { "name": "a", "isMod": true } }), &hl, &["streamer".into()]);
    assert_eq!(r.0, ["mention", "mod", "keyword"]);
    assert_eq!(sus("buy followers at cheap-site.xyz"), Some("link"));
    assert_eq!(sus("THIS IS ALL CAPS SHOUTING"), Some("caps"));
    assert_eq!(sus("nooooooooooooooooo"), Some("repeat"));
    assert_eq!(sus("buy cheap followers"), Some("spam"));
    assert_eq!(sus("hello there, nice stream"), None);
}

#[test]
fn csv_escaping_guards_against_formula_injection() {
    assert_eq!(csv_cell("=HYPERLINK(\"x\")"), "\"'=HYPERLINK(\"\"x\"\")\"");
    assert_eq!(csv_cell("a,b"), "\"a,b\"");
}

#[test]
fn settings_merge_drops_unknown_keys_and_wrong_types() {
    let m = merge(&DEFAULTS, &DEFAULTS, &json!({ "evil": 1, "appearance": { "fontSize": "99", "compact": true }, "highlights": { "keywords": ["x", 5] } }));
    assert!(m.get("evil").is_none());
    assert_eq!(m["appearance"]["fontSize"], 14);
    assert_eq!(m["appearance"]["compact"], true);
    assert_eq!(m["highlights"]["keywords"], json!(["x"]));
}

struct TestBox;
impl SecretBox for TestBox {
    fn encrypt(&self, s: &str) -> io::Result<Vec<u8>> {
        Ok([b"ENC:".to_vec(), s.bytes().rev().collect()].concat())
    }
    fn decrypt(&self, b: &[u8]) -> io::Result<String> {
        let b = b.strip_prefix(b"ENC:").ok_or(io::Error::other("bad key"))?;
        String::from_utf8(b.iter().rev().copied().collect()).map_err(io::Error::other)
    }
}
fn read(dir: &Path, f: &str) -> String {
    fs::read_to_string(dir.join(f)).unwrap()
}
fn find(dir: &Path, prefix: &str) -> Option<String> {
    fs::read_dir(dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).find(|f| f.starts_with(prefix))
}

#[test]
fn store_encrypts_secrets_and_survives_restart() {
    let d = tempdir().unwrap();
    Store::new(d.path(), Some(Box::new(TestBox))).unwrap().set_secret("twitch", json!({ "access": "abc" }));
    assert!(!read(d.path(), "secrets.bin").contains("abc"));
    assert_eq!(Store::new(d.path(), Some(Box::new(TestBox))).unwrap().secret("twitch")["access"], "abc");
}

#[test]
fn store_sets_an_unreadable_secrets_file_aside_and_never_overwrites_it() {
    let d = tempdir().unwrap();
    fs::write(d.path().join("secrets.bin"), "v10-encrypted-with-another-key").unwrap();
    Store::new(d.path(), Some(Box::new(TestBox))).unwrap().set_secret("x", json!(1));
    let bak = find(d.path(), "secrets.bin.unreadable-").expect("backup kept");
    assert_eq!(read(d.path(), &bak), "v10-encrypted-with-another-key");
}

#[cfg(windows)]
#[test]
fn dpapi_box_roundtrips_across_restarts_and_keeps_an_unusable_key_as_backup() {
    use duostra_server::secretbox::DpapiBox;
    let d = tempdir().unwrap();
    let blob = DpapiBox::open(d.path()).unwrap().encrypt("sëcret").unwrap();
    assert!(blob.starts_with(b"v10") && blob.len() == 3 + 12 + "sëcret".len() + 16);
    assert_eq!(DpapiBox::open(d.path()).unwrap().decrypt(&blob).unwrap(), "sëcret");
    fs::write(d.path().join("Local State"), r#"{"os_crypt":{"encrypted_key":"RFBBUElub3BlIQ=="},"keep":1}"#).unwrap();
    assert!(DpapiBox::open(d.path()).unwrap().decrypt(&blob).is_err());
    assert!(find(d.path(), "Local State.unreadable-").is_some());
    assert!(read(d.path(), "Local State").contains("\"keep\":1"));
}

#[test]
fn pairing_code_is_one_time_and_expires() {
    let d = tempdir().unwrap();
    let a = LocalAuth::new(Arc::new(Store::new(d.path(), None).unwrap()));
    let c = a.create_pair_code(600_000);
    let tok = a.redeem(&c).unwrap();
    assert!(a.check(&tok));
    assert!(a.redeem(&c).is_none());
    assert!(a.redeem(&a.create_pair_code(-1)).is_none());
    assert!(!a.check("nope"));
}

#[test]
fn migrate_copies_once_keeps_backups_and_never_repeats() {
    let (l, d) = (tempdir().unwrap(), tempdir().unwrap());
    let (legacy, data) = (l.path(), d.path());
    for (f, v) in [("secrets.bin", "REAL-ACCOUNTS"), ("Local State", "KEY"), ("settings.json", "{}"), ("window.json", "{\"width\":1000}")] {
        fs::write(legacy.join(f), v).unwrap();
    }
    fs::write(data.join("secrets.bin"), "EMPTY").unwrap();
    assert!(migrate_legacy(legacy, data).unwrap());
    assert_eq!((read(data, "secrets.bin"), read(data, "Local State"), read(data, "settings.json")), ("REAL-ACCOUNTS".into(), "KEY".into(), "{}".into()));
    assert_eq!(read(data, "window.json"), "{\"width\":1000}");
    assert!(data.join(MARKER).exists());
    assert_eq!(read(data, &find(data, "secrets.bin.before-migration-").unwrap()), "EMPTY");
    assert!(legacy.join("secrets.bin").exists(), "old folder is left in place");
    // Later starts (updates) must not overwrite data created in the new folder.
    fs::write(data.join("secrets.bin"), "NEWER").unwrap();
    assert!(!migrate_legacy(legacy, data).unwrap());
    assert_eq!(read(data, "secrets.bin"), "NEWER");
}

#[test]
fn migrate_does_nothing_without_old_data() {
    let d = tempdir().unwrap();
    assert!(!migrate_legacy(&d.path().join("missing"), d.path()).unwrap());
    assert!(!d.path().join(MARKER).exists());
}

// ---------- platforms against a local stand-in for the real APIs ----------
type Calls = Arc<Mutex<Vec<String>>>;
/// `f(path_and_query, authorization)` answers every request.
async fn fake_api(f: impl Fn(&str, &str) -> (u16, Value) + Clone + Send + Sync + 'static) -> (String, Calls) {
    let calls = Calls::default();
    let c = calls.clone();
    let app = Router::new().fallback(async move |r: Request| {
        let path = r.uri().to_string();
        let auth = r.headers().get("authorization").map(|v| v.to_str().unwrap().to_string()).unwrap_or_default();
        let (status, body) = f(&path, &auth);
        c.lock().unwrap().push(path);
        (StatusCode::from_u16(status).unwrap(), Json(body)).into_response()
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", l.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(l, app).await });
    (base, calls)
}
fn ctx(d: &TempDir) -> Ctx {
    let store = Arc::new(Store::new(d.path(), None).unwrap());
    Ctx { hub: Arc::new(Hub::new(store.clone(), None)), store, creds: Arc::new(|| ("cid".into(), "sec".into())), redirect_uri: "x".into(), http: http_client() }
}
fn twitch(cx: Ctx, base: &str) -> Arc<Twitch> {
    let mut t = Twitch::new(cx);
    (t.auth_base, t.api_base) = (format!("{base}/oauth2"), format!("{base}/helix"));
    Arc::new(t)
}
fn youtube(cx: Ctx, base: &str) -> Arc<YouTube> {
    let mut y = YouTube::new(cx);
    (y.token_url, y.api_base) = (format!("{base}/token"), format!("{base}/v3"));
    Arc::new(y)
}

#[tokio::test]
async fn twitch_401_triggers_a_single_token_refresh_and_retries() {
    let (base, calls) = fake_api(|p, auth| match p {
        "/oauth2/token" => (200, json!({ "access_token": "new", "refresh_token": "r2" })),
        _ if auth == "Bearer new" => (200, json!({ "data": [{ "id": "1" }] })),
        _ => (401, json!({})),
    })
    .await;
    let d = tempdir().unwrap();
    let cx = ctx(&d);
    let store = cx.store.clone();
    store.set_secret("twitch", json!({ "access": "old", "refresh": "r1", "userId": "1", "scopes": [] }));
    let t = twitch(cx, &base);
    let (a, b) = tokio::join!(t.api(Method::GET, "users?id=1", None), t.api(Method::GET, "users?id=1", None));
    assert_eq!((&a.unwrap()["data"][0]["id"], &b.unwrap()["data"][0]["id"]), (&json!("1"), &json!("1")));
    assert_eq!(calls.lock().unwrap().iter().filter(|c| c.contains("token")).count(), 1);
    assert_eq!(store.secret("twitch")["refresh"], "r2");
}

#[tokio::test]
async fn twitch_failed_refresh_marks_auth_error() {
    let (base, _) = fake_api(|p, _| if p == "/oauth2/token" { (400, json!({ "message": "Invalid refresh token" })) } else { (401, json!({})) }).await;
    let d = tempdir().unwrap();
    let cx = ctx(&d);
    let hub = cx.hub.clone();
    cx.store.set_secret("twitch", json!({ "access": "old", "refresh": "bad", "userId": "1", "scopes": [] }));
    assert!(twitch(cx, &base).api(Method::GET, "users", None).await.is_err());
    assert_eq!(hub.lock().status["twitch"]["state"], "auth_error");
}

#[tokio::test]
async fn twitch_send_enforces_length_and_surfaces_drops_and_rate_limits() {
    let limited = Arc::new(Mutex::new(false));
    let l = limited.clone();
    let (base, _) = fake_api(move |_, _| if *l.lock().unwrap() { (429, json!({})) } else { (200, json!({ "data": [{ "is_sent": false, "drop_reason": { "message": "msg_duplicate" } }] })) }).await;
    let d = tempdir().unwrap();
    let cx = ctx(&d);
    let store = cx.store.clone();
    store.set_secret("twitch", json!({ "access": "a", "refresh": "r", "userId": "1", "scopes": ["user:write:chat"] }));
    let t = twitch(cx, &base);
    assert!(t.send(&"x".repeat(501)).await.unwrap_err().message.contains("500"));
    assert!(t.send("hi").await.unwrap_err().message.contains("msg_duplicate"));
    *limited.lock().unwrap() = true;
    assert_eq!(t.send("hi").await.unwrap_err().status, 429);
    store.set_secret("twitch", json!({ "access": "a", "userId": "1", "scopes": [] }));
    assert!(t.send("hi").await.unwrap_err().message.contains("user:write:chat"));
}

#[test]
fn twitch_chat_payload_normalizes_emotes_badges_replies() {
    let d = tempdir().unwrap();
    let m = Twitch::new(ctx(&d)).normalize_chat(
        &json!({ "message_id": "m1", "chatter_user_id": "9", "chatter_user_name": "Bob", "color": "#f00", "badges": [{ "set_id": "moderator", "id": "1" }],
            "message": { "text": "hi Kappa", "fragments": [{ "type": "text", "text": "hi " }, { "type": "emote", "text": "Kappa", "emote": { "id": "25" } }, { "type": "emote", "text": "x", "emote": { "id": "../evil" } }] },
            "reply": { "parent_user_name": "Amy", "parent_message_body": "yo" } }),
        &json!("2026-01-01T00:00:00Z"),
    );
    assert_eq!(m["user"]["isMod"], true);
    assert_eq!(m["parts"][1]["url"], "https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/1.0");
    assert_eq!(m["parts"][2]["t"], "text"); // invalid emote id never becomes a URL
    assert_eq!(m["reply"]["user"], "Amy");
    assert_eq!(m["ts"], 1767225600000i64);
}

/// The whole EventSub path: welcome, subscriptions, chat + alerts, session migration.
#[tokio::test]
async fn twitch_eventsub_session_receives_chat_and_survives_migration() {
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::{accept_async, tungstenite::Message};
    let (base, calls) = fake_api(|p, _| if p == "/oauth2/validate" { (200, json!({ "user_id": "1" })) } else { (200, json!({ "data": [] })) }).await;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ws_url = format!("ws://{}", l.local_addr().unwrap());
    let next = ws_url.clone();
    tokio::spawn(async move {
        let msg = |kind: &str, payload: Value| Message::text(json!({ "metadata": { "message_type": kind, "message_timestamp": "2026-01-01T00:00:00Z" }, "payload": payload }).to_string());
        let note = |kind: &str, event: Value| msg("notification", json!({ "subscription": { "type": kind }, "event": event }));
        let chat = |id: &str| note("channel.chat.message", json!({ "message_id": id, "chatter_user_name": "Bob", "chatter_user_id": "9", "message": { "text": id, "fragments": [] } }));
        let mut a = accept_async(l.accept().await.unwrap().0).await.unwrap();
        a.send(msg("session_welcome", json!({ "session": { "id": "s1", "keepalive_timeout_seconds": 10 } }))).await.unwrap();
        a.send(chat("first")).await.unwrap();
        a.send(note("channel.subscribe", json!({ "user_name": "Ann", "tier": "2000" }))).await.unwrap();
        a.send(msg("session_reconnect", json!({ "session": { "reconnect_url": next } }))).await.unwrap();
        let mut b = accept_async(l.accept().await.unwrap().0).await.unwrap();
        a.send(chat("on-old-socket")).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        b.send(msg("session_welcome", json!({ "session": { "id": "s1" } }))).await.unwrap();
        b.send(chat("on-new-socket")).await.unwrap();
        while b.next().await.is_some() {}
    });
    let d = tempdir().unwrap();
    let cx = ctx(&d);
    let hub = cx.hub.clone();
    cx.store.set_secret("twitch", json!({ "access": "a", "refresh": "r", "userId": "1", "login": "me", "displayName": "Me", "scopes": ["user:read:chat"] }));
    let mut t = Twitch::new(cx);
    (t.auth_base, t.api_base, t.events_url) = (format!("{base}/oauth2"), format!("{base}/helix"), ws_url);
    let t = Arc::new(t);
    t.start();
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(30)).await;
        if hub.lock().messages.len() == 3 && hub.lock().status["twitch"]["state"] == "connected" {
            break;
        }
    }
    t.stop();
    let i = hub.lock();
    assert_eq!(i.messages.iter().map(|m| m["id"].as_str().unwrap()).collect::<Vec<_>>(), ["first", "on-old-socket", "on-new-socket"]);
    assert_eq!(i.status["twitch"]["state"], "connected");
    assert_eq!(i.events[0]["details"], "Tier 2 subscription");
    // 3 chat topics + raid + online + offline are allowed by this token; subscribed once, not again after migrating.
    assert_eq!(calls.lock().unwrap().iter().filter(|c| c.contains("eventsub/subscriptions")).count(), 6);
}

#[tokio::test]
async fn youtube_super_chat_makes_a_paid_message_and_alert_and_deletions_propagate() {
    let polls = Arc::new(Mutex::new(0));
    let (base, _) = fake_api(move |p, _| {
        if p.contains("liveBroadcasts") {
            return (200, json!({ "items": [{ "id": "v1", "snippet": { "liveChatId": "c1", "title": "Live!", "actualStartTime": "2026-01-01T00:00:00Z" }, "status": { "lifeCycleStatus": "live" } }] }));
        }
        if p.contains("videos") {
            return (200, json!({ "items": [{ "snippet": { "title": "Live!" }, "liveStreamingDetails": { "concurrentViewers": "12" } }] }));
        }
        let mut n = polls.lock().unwrap();
        *n += 1;
        let items = if *n == 1 { json!([]) } else {
            json!([
                { "id": "y1", "snippet": { "type": "superChatEvent", "publishedAt": "2026-01-01T00:01:00Z", "superChatDetails": { "amountDisplayString": "$5.00", "userComment": "gg", "tier": 2 } }, "authorDetails": { "channelId": "u1", "displayName": "Ann", "isChatSponsor": true } },
                { "id": "y2", "snippet": { "type": "messageDeletedEvent", "publishedAt": "2026-01-01T00:02:00Z", "messageDeletedDetails": { "deletedMessageId": "y1" } }, "authorDetails": {} }
            ])
        };
        (200, json!({ "items": items, "nextPageToken": format!("p{n}"), "pollingIntervalMillis": 1 }))
    })
    .await;
    let d = tempdir().unwrap();
    let cx = ctx(&d);
    let hub = cx.hub.clone();
    cx.store.set_secret("youtube", json!({ "access": "a", "refresh": "r", "exp": now() + 3_600_000, "displayName": "Me" }));
    cx.store.update_settings(&json!({ "youtube": { "minPollMs": 10 } })).unwrap();
    let y = youtube(cx, &base);
    y.start();
    tokio::time::sleep(Duration::from_millis(400)).await;
    y.stop();
    let i = hub.lock();
    let m = i.messages.iter().find(|m| m["id"] == "y1").unwrap();
    assert_eq!(m["paid"]["amount"], "$5.00");
    assert!(m["hl"].as_array().unwrap().contains(&json!("paid")));
    assert_eq!(m["deleted"], true);
    assert_eq!(i.events[0]["type"], "superchat");
    assert_eq!(i.stats["youtube"]["viewers"], 12);
}

#[tokio::test]
async fn youtube_quota_exceeded_backs_off_without_crashing() {
    let (base, _) = fake_api(|_, _| (403, json!({ "error": { "message": "quota", "errors": [{ "reason": "quotaExceeded" }] } }))).await;
    let d = tempdir().unwrap();
    let cx = ctx(&d);
    let hub = cx.hub.clone();
    cx.store.set_secret("youtube", json!({ "access": "a", "refresh": "r", "exp": now() + 3_600_000 }));
    let y = youtube(cx, &base);
    y.start();
    tokio::time::sleep(Duration::from_millis(300)).await;
    y.stop();
    let i = hub.lock();
    assert_eq!(i.status["youtube"]["state"], "error");
    assert!(i.status["youtube"]["error"].as_str().unwrap().contains("quota"));
}
