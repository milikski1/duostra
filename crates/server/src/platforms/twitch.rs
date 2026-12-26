//! Twitch: OAuth (authorization code, server-side secret), EventSub WebSocket for chat + events, Helix for send/mod/stats.
use super::{Ctx, ModAction, send, url};
use crate::util::{ApiError, TokenBucket, assign, backoff, len16, now, parse_ts, text, truncate};
use futures_util::StreamExt;
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    net::TcpStream,
    task::{AbortHandle, JoinSet},
    time::{Instant, sleep, sleep_until},
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

// Minimal scopes for enabled features.
pub const SCOPES: [&str; 8] = [
    "user:read:chat",
    "user:write:chat", // chat receive / send
    "moderator:read:followers", // follow alerts
    "channel:read:subscriptions",
    "bits:read",
    "channel:read:redemptions", // sub / cheer / channel points alerts
    "moderator:manage:banned_users",
    "moderator:manage:chat_messages", // moderation
];
pub const MAX_LEN: usize = 500;

fn subscriptions(b: &str) -> Vec<(&'static str, &'static str, Value, &'static str)> {
    let own = json!({ "broadcaster_user_id": b });
    let chat = json!({ "broadcaster_user_id": b, "user_id": b });
    vec![
        ("channel.chat.message", "1", chat.clone(), "user:read:chat"),
        ("channel.chat.message_delete", "1", chat.clone(), "user:read:chat"),
        ("channel.chat.clear_user_messages", "1", chat, "user:read:chat"),
        ("channel.follow", "2", json!({ "broadcaster_user_id": b, "moderator_user_id": b }), "moderator:read:followers"),
        ("channel.subscribe", "1", own.clone(), "channel:read:subscriptions"),
        ("channel.subscription.message", "1", own.clone(), "channel:read:subscriptions"),
        ("channel.subscription.gift", "1", own.clone(), "channel:read:subscriptions"),
        ("channel.cheer", "1", own.clone(), "bits:read"),
        ("channel.raid", "1", json!({ "to_broadcaster_user_id": b }), ""),
        ("channel.channel_points_custom_reward_redemption.add", "1", own.clone(), "channel:read:redemptions"),
        ("stream.online", "1", own.clone(), ""),
        ("stream.offline", "1", own, ""),
    ]
}

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub struct Twitch {
    cx: Ctx,
    pub auth_base: String,
    pub api_base: String,
    pub events_url: String,
    bucket: Mutex<TokenBucket>,
    badges: Mutex<HashMap<String, Value>>,
    refreshing: tokio::sync::Mutex<()>,
    task: Mutex<Option<AbortHandle>>,
}

impl Twitch {
    pub fn new(cx: Ctx) -> Twitch {
        Twitch {
            cx,
            auth_base: "https://id.twitch.tv/oauth2".into(),
            api_base: "https://api.twitch.tv/helix".into(),
            events_url: "wss://eventsub.wss.twitch.tv/ws".into(),
            bucket: Mutex::new(TokenBucket::new(20.0, 30_000.0)), // Twitch: 20 msgs / 30s for regular users (higher for broadcaster/mods)
            badges: Default::default(),
            refreshing: Default::default(),
            task: Default::default(),
        }
    }
    pub fn tokens(&self) -> Value {
        self.cx.store.secret("twitch")
    }
    fn token(&self, k: &str) -> String {
        text(&self.tokens()[k]).to_string()
    }
    pub fn configured(&self) -> bool {
        let (id, secret) = (self.cx.creds)();
        !id.is_empty() && !secret.is_empty()
    }
    fn log(&self, level: &str, m: impl AsRef<str>) {
        self.cx.hub.log(level, "twitch", m);
    }
    fn status(&self, patch: Value) {
        self.cx.hub.set_status("twitch", patch);
    }

    pub fn auth_url(&self, state: &str) -> Result<String, ApiError> {
        let (id, _) = (self.cx.creds)();
        if id.is_empty() {
            return Err(ApiError::new("Twitch Client ID not configured"));
        }
        let q = [("client_id", id.as_str()), ("redirect_uri", &self.cx.redirect_uri), ("response_type", "code"), ("scope", &SCOPES.join(" ")), ("state", state), ("force_verify", "true")];
        Ok(url(&format!("{}/authorize", self.auth_base), &q))
    }

    pub async fn handle_callback(self: &Arc<Self>, code: &str) -> Result<(), ApiError> {
        let t = self.token_request(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", &self.cx.redirect_uri)]).await?;
        let v = self.validate(text(&t["access_token"])).await?.ok_or_else(|| ApiError::new("Twitch returned an invalid token"))?;
        let scopes = if v["scopes"].is_array() { v["scopes"].clone() } else { json!([]) };
        self.cx.store.set_secret("twitch", json!({ "access": t["access_token"], "refresh": t["refresh_token"], "userId": v["user_id"], "login": v["login"], "scopes": scopes }));
        let u = self.api(Method::GET, &format!("users?id={}", text(&v["user_id"])), None).await?;
        let name = super::first_text(&[&u["data"][0]["display_name"], &v["login"]]).unwrap_or_default().to_string();
        self.cx.store.update_secret("twitch", |t| assign(t, json!({ "displayName": name })));
        self.start();
        Ok(())
    }

    async fn token_request(&self, params: &[(&str, &str)]) -> Result<Value, ApiError> {
        let (id, secret) = (self.cx.creds)();
        let form: Vec<_> = [("client_id", id.as_str()), ("client_secret", secret.as_str())].into_iter().chain(params.iter().copied()).collect();
        let (status, _, j) = send(self.cx.http.post(format!("{}/token", self.auth_base)).form(&form)).await?;
        if status >= 300 {
            return Err(ApiError::status(format!("Twitch token error: {}", j["message"].as_str().map_or(status.to_string(), str::to_string)), status));
        }
        Ok(j)
    }

    async fn validate(&self, access: &str) -> Result<Option<Value>, ApiError> {
        let (status, _, j) = send(self.cx.http.get(format!("{}/validate", self.auth_base)).header("Authorization", format!("OAuth {access}"))).await?;
        Ok((status < 300).then_some(j))
    }

    /// Single-flight: callers that saw the same stale token share one refresh.
    async fn refresh(self: &Arc<Self>, stale: String) -> Result<(), ApiError> {
        // Runs in its own task so stopping the connection can't lose a token Twitch already replaced.
        let me = self.clone();
        tokio::spawn(async move {
            let _guard = me.refreshing.lock().await;
            let t = me.tokens();
            let refresh = text(&t["refresh"]);
            if refresh.is_empty() {
                return Err(ApiError::status("Not authenticated", 401));
            }
            if t["access"] != stale.as_str() {
                return Ok(());
            }
            let r = me.token_request(&[("grant_type", "refresh_token"), ("refresh_token", refresh)]).await;
            if let Err(ApiError { status: 400 | 401, .. }) = &r {
                me.status(json!({ "state": "auth_error", "error": "Session expired – reconnect Twitch" }));
            }
            let n = r?;
            // Disconnected while refreshing: don't bring the account back.
            me.cx.store.update_secret("twitch", |t| {
                if t.is_object() {
                    let refresh = if n["refresh_token"].is_string() { n["refresh_token"].clone() } else { t["refresh"].clone() };
                    assign(t, json!({ "access": n["access_token"], "refresh": refresh }));
                }
            });
            me.log("info", "Access token refreshed");
            Ok(())
        })
        .await
        .map_err(|e| ApiError::new(e.to_string()))?
    }

    pub async fn api(self: &Arc<Self>, method: Method, path: &str, body: Option<Value>) -> Result<Value, ApiError> {
        for retry in [true, false] {
            if self.tokens().is_null() {
                return Err(ApiError::status("Twitch not connected", 401));
            }
            let access = self.token("access");
            let mut r = self.cx.http.request(method.clone(), format!("{}/{path}", self.api_base)).header("Client-Id", (self.cx.creds)().0).bearer_auth(&access);
            if let Some(b) = &body {
                r = r.json(b);
            }
            let (status, headers, j) = send(r).await?;
            if status == 401 && retry {
                self.refresh(access).await?;
                continue;
            }
            if status == 429 {
                let reset = headers.get("ratelimit-reset").and_then(|v| v.to_str().ok()?.parse::<i64>().ok());
                let retry_after_ms = reset.map_or(5000, |r| (r * 1000 - now()).max(1000) as u64);
                return Err(ApiError { message: "Twitch rate limit reached".into(), status, retry_after_ms, ..Default::default() });
            }
            if status >= 300 {
                return Err(ApiError::status(j["message"].as_str().filter(|m| !m.is_empty()).map_or(format!("Twitch API {status}"), str::to_string), status));
            }
            return Ok(j);
        }
        unreachable!()
    }

    fn has_scope(&self, s: &str) -> bool {
        s.is_empty() || self.tokens()["scopes"].as_array().is_some_and(|l| l.iter().any(|x| x == s))
    }

    // ---------- lifecycle ----------
    pub fn start(self: &Arc<Self>) {
        self.stop();
        let t = self.tokens();
        if t.is_null() {
            return self.status(json!({ "state": "disconnected" }));
        }
        if !self.configured() {
            return self.status(json!({ "state": "error", "error": "Twitch app credentials missing (Settings → Accounts)" }));
        }
        self.cx.hub.set_self_name("twitch", text(&t["login"]));
        let me = self.clone();
        *self.task.lock().unwrap() = Some(tokio::spawn(async move { me.run().await }).abort_handle());
    }
    pub fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
    }
    pub async fn disconnect(&self) {
        let access = self.token("access");
        self.stop();
        if !access.is_empty() {
            let _ = self.cx.http.post(format!("{}/revoke", self.auth_base)).form(&[("client_id", (self.cx.creds)().0), ("token", access)]).send().await;
        }
        self.cx.store.set_secret("twitch", Value::Null);
        self.status(json!({ "state": "disconnected", "user": null, "error": null }));
        self.cx.hub.set_stats("twitch", json!({ "live": false, "viewers": 0 }));
    }

    async fn run(self: Arc<Self>) {
        let mut attempt = 0;
        loop {
            self.status(json!({ "state": "connecting", "user": self.tokens()["displayName"], "error": null }));
            match self.session(&mut attempt).await {
                Err(e) if e.status == 400 || e.status == 401 => return self.log("error", format!("Startup failed: {e}")),
                Err(e) => self.log("error", format!("Startup failed: {e}")),
                Ok(why) => self.log("warn", why),
            }
            let d = backoff(attempt, self.cx.store.setting("/reconnect/maxDelayMs").as_u64().unwrap_or(30_000));
            attempt += 1;
            self.status(json!({ "state": "reconnecting", "retryIn": d }));
            sleep(Duration::from_millis(d)).await;
        }
    }

    /// Err = could not start; Ok(reason) = was running and the socket ended.
    async fn session(self: &Arc<Self>, attempt: &mut u32) -> Result<String, ApiError> {
        let access = self.token("access");
        if self.validate(&access).await?.is_none() {
            self.refresh(access).await?;
        }
        self.load_badges().await;
        let mut jobs = JoinSet::new(); // aborted when the session ends
        let me = self.clone();
        jobs.spawn(async move {
            loop {
                me.poll_stats().await;
                sleep(Duration::from_secs(60)).await;
            }
        });
        // Twitch requires hourly token validation for long-running apps.
        let me = self.clone();
        jobs.spawn(async move {
            loop {
                sleep(Duration::from_secs(3600)).await;
                let access = me.token("access");
                if !matches!(me.validate(&access).await, Ok(Some(_))) {
                    let _ = me.refresh(access).await;
                }
            }
        });

        let mut ws: Socket = match connect_async(&self.events_url).await {
            Ok((ws, _)) => ws,
            Err(e) => return Ok(format!("EventSub error: {e}")),
        };
        let mut old: Option<Socket> = None; // keep reading the old socket until the new one says welcome
        let mut keepalive = 25;
        let mut deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let m = tokio::select! {
                m = ws.next() => m,
                Some(Ok(Message::Text(t))) = async { match &mut old { Some(o) => o.next().await, None => std::future::pending().await } } => {
                    let m: Value = serde_json::from_str(&t).unwrap_or_default();
                    if m["metadata"]["message_type"] == "notification" {
                        self.on_notification(&m, &mut jobs);
                    }
                    continue;
                }
                _ = sleep_until(deadline) => return Ok("Keepalive timeout".into()),
            };
            let raw = match m {
                Some(Ok(Message::Text(t))) => t,
                Some(Ok(Message::Close(_))) | None => return Ok("EventSub socket closed, reconnecting".into()),
                Some(Err(e)) => return Ok(format!("EventSub error: {e}")),
                _ => continue,
            };
            let Ok(m) = serde_json::from_str::<Value>(&raw) else { continue };
            let kind = text(&m["metadata"]["message_type"]);
            if kind == "session_welcome" {
                keepalive = m["payload"]["session"]["keepalive_timeout_seconds"].as_u64().unwrap_or(10) + 5;
                *attempt = 0;
                let connected = json!({ "state": "connected", "user": self.tokens()["displayName"], "error": null });
                if old.take().is_some() {
                    self.log("info", "Migrated EventSub session");
                    self.status(connected);
                } else {
                    let (me, id) = (self.clone(), text(&m["payload"]["session"]["id"]).to_string());
                    jobs.spawn(async move {
                        me.subscribe(&id).await;
                        me.status(connected);
                    });
                }
            }
            deadline = Instant::now() + Duration::from_secs(keepalive);
            match kind {
                "session_reconnect" => match connect_async(text(&m["payload"]["session"]["reconnect_url"])).await {
                    Ok((next, _)) => old = Some(std::mem::replace(&mut ws, next)),
                    Err(e) => return Ok(format!("EventSub error: {e}")),
                },
                "revocation" => self.log("warn", format!("Subscription revoked: {} ({})", text(&m["payload"]["subscription"]["type"]), text(&m["payload"]["subscription"]["status"]))),
                "notification" => self.on_notification(&m, &mut jobs),
                _ => {}
            }
        }
    }

    async fn subscribe(self: &Arc<Self>, session_id: &str) {
        let mut unavailable = vec![];
        for (kind, version, condition, scope) in subscriptions(&self.token("userId")) {
            if !self.has_scope(scope) {
                unavailable.push(kind);
                continue;
            }
            let body = json!({ "type": kind, "version": version, "condition": condition, "transport": { "method": "websocket", "session_id": session_id } });
            if let Err(e) = self.api(Method::POST, "eventsub/subscriptions", Some(body)).await {
                unavailable.push(kind);
                self.log("warn", format!("Subscribe {kind} failed: {e}"));
            }
        }
        self.status(json!({ "unavailable": unavailable }));
    }

    pub fn normalize_chat(&self, e: &Value, ts: &Value) -> Value {
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let badges = list(&e["badges"]);
        let has = |id: &str| badges.iter().any(|b| b["set_id"] == id);
        let known = self.badges.lock().unwrap();
        let shown: Vec<Value> = badges
            .iter()
            .map(|b| known.get(&format!("{}/{}", text(&b["set_id"]), text(&b["id"]))).cloned().unwrap_or_else(|| json!({ "id": b["set_id"], "title": b["set_id"] })))
            .collect();
        let part = |f: &Value| {
            let id = text(&f["emote"]["id"]);
            let safe = !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
            match text(&f["type"]) {
                "emote" if safe => json!({ "t": "emote", "url": format!("https://static-cdn.jtvnw.net/emoticons/v2/{id}/default/dark/1.0"), "alt": f["text"] }),
                "mention" => json!({ "t": "mention", "v": f["text"] }),
                _ => json!({ "t": "text", "v": f["text"] }),
            }
        };
        json!({
            "id": e["message_id"], "platform": "twitch", "ts": parse_ts(ts).unwrap_or_else(now),
            "user": {
                "id": e["chatter_user_id"], "login": e["chatter_user_login"], "name": e["chatter_user_name"], "color": e["color"].as_str().filter(|c| !c.is_empty()),
                "badges": shown, "isMod": has("moderator"), "isBroadcaster": has("broadcaster"), "isVip": has("vip"), "isSub": has("subscriber") || has("founder")
            },
            "text": text(&e["message"]["text"]),
            "parts": list(&e["message"]["fragments"]).iter().map(part).collect::<Vec<_>>(),
            "reply": e["reply"].is_object().then(|| json!({ "user": e["reply"]["parent_user_name"], "text": e["reply"]["parent_message_body"] })),
            "paid": e["cheer"].is_object().then(|| json!({ "amount": format!("{} bits", e["cheer"]["bits"]) })),
            "highlighted": e["message_type"] == "channel_points_highlighted"
        })
    }

    fn on_notification(self: &Arc<Self>, m: &Value, jobs: &mut JoinSet<()>) {
        let (e, ts) = (&m["payload"]["event"], &m["metadata"]["message_timestamp"]);
        let hub = &self.cx.hub;
        let ev = |kind: &str, user: &Value, details: String| hub.add_event(json!({ "platform": "twitch", "type": kind, "user": user, "details": details, "ts": parse_ts(ts).unwrap_or_else(now) }));
        let tier = || text(&e["tier"]).parse::<f64>().unwrap_or(1000.0) / 1000.0;
        let quoted = |s: &Value| if text(s).is_empty() { String::new() } else { format!(" · \"{}\"", text(s)) };
        let anon = json!("Anonymous");
        let giver = if e["is_anonymous"] == true { &anon } else { &e["user_name"] };
        match text(&m["payload"]["subscription"]["type"]) {
            "channel.chat.message" => hub.add_message(self.normalize_chat(e, ts)),
            "channel.chat.message_delete" => hub.delete_message("twitch", text(&e["message_id"])),
            "channel.chat.clear_user_messages" => hub.clear_user("twitch", text(&e["target_user_id"])),
            "channel.follow" => ev("follow", &e["user_name"], "New follower".into()),
            "channel.subscribe" if e["is_gift"] != true => ev("sub", &e["user_name"], format!("Tier {} subscription", tier())),
            "channel.subscription.message" => ev("sub", &e["user_name"], format!("Resubscribed · {} months{}", e["cumulative_months"], quoted(&e["message"]["text"]))),
            "channel.subscription.gift" => ev("gift", giver, format!("Gifted {} Tier {} sub{}", e["total"], tier(), if e["total"].as_u64() > Some(1) { "s" } else { "" })),
            "channel.cheer" => ev("cheer", giver, format!("{} bits{}", e["bits"], quoted(&e["message"]))),
            "channel.raid" => ev("raid", &e["from_broadcaster_user_name"], format!("Raiding with {} viewers", e["viewers"])),
            "channel.channel_points_custom_reward_redemption.add" => ev("redeem", &e["user_name"], format!("{}{}", text(&e["reward"]["title"]), quoted(&e["user_input"]))),
            "stream.online" | "stream.offline" => {
                let me = self.clone();
                jobs.spawn(async move { me.poll_stats().await });
            }
            _ => {}
        }
    }

    async fn load_badges(self: &Arc<Self>) {
        for path in ["chat/badges/global".to_string(), format!("chat/badges?broadcaster_id={}", self.token("userId"))] {
            let j = self.api(Method::GET, &path, None).await.unwrap_or_default();
            let mut badges = self.badges.lock().unwrap();
            for set in j["data"].as_array().into_iter().flatten() {
                for v in set["versions"].as_array().into_iter().flatten() {
                    badges.insert(format!("{}/{}", text(&set["set_id"]), text(&v["id"])), json!({ "id": set["set_id"], "title": v["title"], "url": v["image_url_1x"] }));
                }
            }
        }
    }

    async fn poll_stats(self: &Arc<Self>) {
        let id = self.token("userId");
        let r = async {
            let j = self.api(Method::GET, &format!("streams?user_id={id}"), None).await?;
            let s = &j["data"][0];
            if s.is_object() {
                return Ok(json!({ "live": true, "viewers": s["viewer_count"], "title": s["title"], "category": s["game_name"], "startedAt": s["started_at"] }));
            }
            let j = self.api(Method::GET, &format!("channels?broadcaster_id={id}"), None).await?;
            let c = &j["data"][0];
            Ok::<_, ApiError>(json!({ "live": false, "viewers": 0, "title": c["title"], "category": c["game_name"], "startedAt": null }))
        };
        match r.await {
            Ok(s) => self.cx.hub.set_stats("twitch", s),
            Err(e) => self.log("warn", format!("Stats poll failed: {e}")),
        }
    }

    // ---------- actions ----------
    pub async fn send(self: &Arc<Self>, msg: &str) -> Result<Value, ApiError> {
        if msg.trim().is_empty() {
            return Err(ApiError::new("Empty message"));
        }
        if len16(msg) > MAX_LEN {
            return Err(ApiError::new(format!("Twitch messages are limited to {MAX_LEN} characters")));
        }
        if !self.has_scope("user:write:chat") {
            return Err(ApiError::new("Missing permission user:write:chat – reconnect Twitch"));
        }
        let wait = self.bucket.lock().unwrap().take();
        if wait > 5000 {
            return Err(ApiError { message: "Twitch rate limit – try again shortly".into(), status: 429, retry_after_ms: wait, ..Default::default() });
        }
        sleep(Duration::from_millis(wait)).await;
        let id = self.token("userId");
        let j = self.api(Method::POST, "chat/messages", Some(json!({ "broadcaster_id": id, "sender_id": id, "message": msg }))).await?;
        let d = &j["data"][0];
        if d["is_sent"] != true {
            return Err(ApiError::new(format!("Twitch dropped the message: {}", d["drop_reason"]["message"].as_str().unwrap_or("unknown reason"))));
        }
        Ok(json!({ "id": d["message_id"] }))
    }

    pub fn capabilities(&self) -> Value {
        let ban = self.has_scope("moderator:manage:banned_users");
        json!({ "delete": self.has_scope("moderator:manage:chat_messages"), "timeout": ban, "ban": ban, "unban": ban, "userInfo": true })
    }

    pub async fn moderate(self: &Arc<Self>, m: &ModAction) -> Result<(), ApiError> {
        let action = m.action.as_str();
        if self.capabilities()[action] != true {
            return Err(ApiError::new(format!("Not authorized to {action} on Twitch")));
        }
        let b = self.token("userId");
        let path = |p: &str, extra: &[(&str, &str)]| {
            let q: Vec<_> = [("broadcaster_id", b.as_str()), ("moderator_id", b.as_str())].into_iter().chain(extra.iter().copied()).collect();
            url(&format!("http://x/{p}"), &q)["http://x/".len()..].to_string()
        };
        match action {
            "delete" => self.api(Method::DELETE, &path("moderation/chat", &[("message_id", &m.message_id)]), None).await?,
            "unban" => self.api(Method::DELETE, &path("moderation/bans", &[("user_id", &m.user_id)]), None).await?,
            _ => {
                let mut data = json!({ "user_id": m.user_id, "reason": truncate(&m.reason, 500) });
                if action == "timeout" {
                    data["duration"] = m.duration.unwrap_or(600).clamp(1, 1_209_600).into();
                }
                self.api(Method::POST, &path("moderation/bans", &[]), Some(json!({ "data": data }))).await?
            }
        };
        Ok(())
    }

    pub async fn user_info(self: &Arc<Self>, user_id: &str) -> Result<Option<Value>, ApiError> {
        let path = url("http://x/users", &[("id", user_id)]);
        let j = self.api(Method::GET, &path["http://x/".len()..], None).await?;
        let u = &j["data"][0];
        Ok(u.is_object().then(|| json!({ "name": u["display_name"], "login": u["login"], "created": u["created_at"], "avatar": u["profile_image_url"], "description": u["description"], "url": format!("https://twitch.tv/{}", text(&u["login"])) })))
    }
}
