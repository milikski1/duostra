//! YouTube: Google OAuth (code + PKCE), YouTube Data API v3 live chat polling (honours pollingIntervalMillis + quota).
use super::{Ctx, ModAction, send, url};
use crate::util::{ApiError, TokenBucket, assign, backoff, len16, now, parse_ts, rand, sha256, text};
use reqwest::Method;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{task::AbortHandle, time::sleep};

// youtube.force-ssl is the single scope Google requires for reading AND sending/moderating live chat.
pub const SCOPE: &str = "https://www.googleapis.com/auth/youtube.force-ssl";
pub const MAX_LEN: usize = 200;

#[derive(Default)]
struct Live {
    chat: Option<String>,
    broadcast: String,
    page: Option<String>,
    viewers: Option<AbortHandle>,
}

pub struct YouTube {
    cx: Ctx,
    pub auth_url: String,
    pub token_url: String,
    pub revoke_url: String,
    pub api_base: String,
    pkce: Mutex<HashMap<String, String>>,
    bucket: Mutex<TokenBucket>,
    refreshing: tokio::sync::Mutex<()>,
    live: Mutex<Live>,
    task: Mutex<Option<AbortHandle>>,
}

impl YouTube {
    pub fn new(cx: Ctx) -> YouTube {
        YouTube {
            cx,
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            revoke_url: "https://oauth2.googleapis.com/revoke".into(),
            api_base: "https://www.googleapis.com/youtube/v3".into(),
            pkce: Default::default(),
            bucket: Mutex::new(TokenBucket::new(10.0, 30_000.0)),
            refreshing: Default::default(),
            live: Default::default(),
            task: Default::default(),
        }
    }
    pub fn tokens(&self) -> Value {
        self.cx.store.secret("youtube")
    }
    pub fn configured(&self) -> bool {
        let (id, secret) = (self.cx.creds)();
        !id.is_empty() && !secret.is_empty()
    }
    fn log(&self, level: &str, m: impl AsRef<str>) {
        self.cx.hub.log(level, "youtube", m);
    }
    fn status(&self, patch: Value) {
        self.cx.hub.set_status("youtube", patch);
    }

    pub fn auth_url(&self, state: &str) -> Result<String, ApiError> {
        let (id, _) = (self.cx.creds)();
        if id.is_empty() {
            return Err(ApiError::new("Google Client ID not configured"));
        }
        let verifier = rand(48);
        let challenge = sha256(&verifier);
        self.pkce.lock().unwrap().insert(state.into(), verifier);
        let q = [
            ("client_id", id.as_str()),
            ("redirect_uri", &self.cx.redirect_uri),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("state", state),
            ("access_type", "offline"),
            ("prompt", "consent"),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ];
        Ok(url(&self.auth_url, &q))
    }

    pub async fn handle_callback(self: &Arc<Self>, code: &str, state: &str) -> Result<(), ApiError> {
        let verifier = self.pkce.lock().unwrap().remove(state).ok_or_else(|| ApiError::new("OAuth session expired, try again"))?;
        let t = self.token_request(&[("grant_type", "authorization_code"), ("code", code), ("redirect_uri", &self.cx.redirect_uri), ("code_verifier", &verifier)]).await?;
        self.cx.store.set_secret("youtube", json!({ "access": t["access_token"], "refresh": t["refresh_token"], "exp": expiry(&t) }));
        let j = self.api(Method::GET, "channels", &[("part", "snippet"), ("mine", "true")], None).await?;
        let ch = &j["items"][0];
        if !ch.is_object() {
            self.cx.store.set_secret("youtube", Value::Null);
            return Err(ApiError::new("This Google account has no YouTube channel"));
        }
        self.cx.store.update_secret("youtube", |t| assign(t, json!({ "channelId": ch["id"], "displayName": ch["snippet"]["title"] })));
        self.start();
        Ok(())
    }

    async fn token_request(&self, params: &[(&str, &str)]) -> Result<Value, ApiError> {
        let (id, secret) = (self.cx.creds)();
        let form: Vec<_> = [("client_id", id.as_str()), ("client_secret", secret.as_str())].into_iter().chain(params.iter().copied()).collect();
        let (status, _, j) = send(self.cx.http.post(&self.token_url).form(&form)).await?;
        if status >= 300 {
            let why = super::first_text(&[&j["error_description"], &j["error"]]).map_or(status.to_string(), str::to_string);
            return Err(ApiError::status(format!("Google token error: {why}"), status));
        }
        Ok(j)
    }

    /// Single-flight: callers that saw the same stale token share one refresh.
    async fn refresh(self: &Arc<Self>, stale: String) -> Result<(), ApiError> {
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
                me.status(json!({ "state": "auth_error", "error": "Session expired – reconnect YouTube" }));
            }
            let n = r?;
            // Disconnected while refreshing: don't bring the account back.
            me.cx.store.update_secret("youtube", |t| {
                if t.is_object() {
                    assign(t, json!({ "access": n["access_token"], "exp": expiry(&n) }));
                }
            });
            me.log("info", "Access token refreshed");
            Ok(())
        })
        .await
        .map_err(|e| ApiError::new(e.to_string()))?
    }

    pub async fn api(self: &Arc<Self>, method: Method, path: &str, query: &[(&str, &str)], body: Option<Value>) -> Result<Value, ApiError> {
        for retry in [true, false] {
            let mut t = self.tokens();
            if t.is_null() {
                return Err(ApiError::status("YouTube not connected", 401));
            }
            if retry && t["exp"].as_f64().is_some_and(|e| e > 0.0 && e < (now() + 60_000) as f64) {
                self.refresh(text(&t["access"]).into()).await?;
                t = self.tokens();
            }
            let access = text(&t["access"]);
            let mut r = self.cx.http.request(method.clone(), url(&format!("{}/{path}", self.api_base), query)).bearer_auth(access);
            if let Some(b) = &body {
                r = r.json(b);
            }
            let (status, _, j) = send(r).await?;
            if status == 401 && retry {
                self.refresh(access.into()).await?;
                continue;
            }
            if status >= 300 {
                let code = text(&j["error"]["errors"][0]["reason"]).to_string();
                let message = if code == "quotaExceeded" { "YouTube API daily quota exceeded".into() } else { super::first_text(&[&j["error"]["message"]]).map_or(format!("YouTube API {status}"), str::to_string) };
                return Err(ApiError { message, status, code, retry_after_ms: 0 });
            }
            return Ok(j);
        }
        unreachable!()
    }

    // ---------- lifecycle ----------
    pub fn start(self: &Arc<Self>) {
        self.stop();
        let t = self.tokens();
        if t.is_null() {
            return self.status(json!({ "state": "disconnected" }));
        }
        if !self.configured() {
            return self.status(json!({ "state": "error", "error": "Google app credentials missing (Settings → Accounts)" }));
        }
        self.cx.hub.set_self_name("youtube", text(&t["displayName"]));
        self.status(json!({ "state": "connecting", "user": t["displayName"], "error": null }));
        let me = self.clone();
        let task = tokio::spawn(async move {
            let mut attempt = 0;
            while let Some(ms) = me.step(&mut attempt).await {
                sleep(Duration::from_millis(ms)).await;
            }
        });
        *self.task.lock().unwrap() = Some(task.abort_handle());
    }
    pub fn stop(&self) {
        if let Some(t) = self.task.lock().unwrap().take() {
            t.abort();
        }
        self.clear_live();
    }
    fn clear_live(&self) {
        if let Some(v) = std::mem::take(&mut *self.live.lock().unwrap()).viewers {
            v.abort();
        }
    }
    pub async fn disconnect(&self) {
        let t = self.tokens();
        self.stop();
        if let Some(token) = super::first_text(&[&t["refresh"], &t["access"]]) {
            let _ = self.cx.http.post(&self.revoke_url).form(&[("token", token)]).send().await;
        }
        self.cx.store.set_secret("youtube", Value::Null);
        self.status(json!({ "state": "disconnected", "user": null, "error": null }));
        self.cx.hub.set_stats("youtube", json!({ "live": false, "viewers": 0 }));
    }

    /// One poll. Returns how long to wait before the next one, or None to stop.
    async fn step(self: &Arc<Self>, attempt: &mut u32) -> Option<u64> {
        let r = async {
            if self.live.lock().unwrap().chat.is_none() && !self.find_broadcast().await? {
                self.status(json!({ "state": "connected", "live": false, "error": null, "note": "No active livestream – checking every 60s" }));
                return Ok(60_000); // liveBroadcasts.list costs 1 quota unit
            }
            self.poll().await
        };
        let e: ApiError = match r.await {
            Ok(ms) => {
                *attempt = 0;
                return Some(ms);
            }
            Err(e) => e,
        };
        if e.code == "quotaExceeded" {
            self.status(json!({ "state": "error", "error": format!("{e} – retrying in 15 min") }));
            return Some(15 * 60_000);
        }
        if ["liveChatEnded", "liveChatNotFound", "liveChatDisabled"].contains(&e.code.as_str()) || e.status == 404 {
            self.log("info", format!("Chat ended: {e}"));
            self.end_chat();
            return Some(5000);
        }
        if e.status == 401 || e.status == 400 && self.cx.hub.lock().status["youtube"]["state"] == "auth_error" {
            return None;
        }
        let d = backoff(*attempt, self.cx.store.setting("/reconnect/maxDelayMs").as_u64().unwrap_or(30_000));
        *attempt += 1;
        self.log("warn", format!("Poll failed: {e}; retry in {}s", (d as f64 / 1000.0).round()));
        self.status(json!({ "state": "reconnecting", "error": e.message, "retryIn": d }));
        Some(d)
    }

    fn end_chat(&self) {
        self.clear_live();
        self.cx.hub.set_stats("youtube", json!({ "live": false, "viewers": 0, "status": "offline" }));
    }

    async fn find_broadcast(self: &Arc<Self>) -> Result<bool, ApiError> {
        let j = self.api(Method::GET, "liveBroadcasts", &[("part", "snippet,status"), ("broadcastStatus", "active"), ("broadcastType", "all"), ("maxResults", "5")], None).await?;
        let Some(b) = j["items"].as_array().and_then(|l| l.iter().find(|i| !text(&i["snippet"]["liveChatId"]).is_empty())) else { return Ok(false) };
        let id = text(&b["id"]).to_string();
        self.log("info", format!("Found live broadcast \"{}\"", text(&b["snippet"]["title"])));
        self.cx.hub.set_stats("youtube", json!({ "live": true, "title": b["snippet"]["title"], "startedAt": b["snippet"]["actualStartTime"], "status": b["status"]["lifeCycleStatus"], "url": format!("https://youtu.be/{id}") }));
        let me = self.clone();
        let viewers = tokio::spawn(async move {
            loop {
                me.poll_viewers().await;
                sleep(Duration::from_secs(60)).await;
            }
        })
        .abort_handle();
        *self.live.lock().unwrap() = Live { chat: Some(text(&b["snippet"]["liveChatId"]).into()), broadcast: id, page: None, viewers: Some(viewers) };
        Ok(true)
    }

    async fn poll_viewers(self: &Arc<Self>) {
        let id = self.live.lock().unwrap().broadcast.clone();
        if id.is_empty() {
            return;
        }
        match self.api(Method::GET, "videos", &[("part", "liveStreamingDetails,snippet"), ("id", &id)], None).await {
            Ok(j) => {
                let (v, d) = (&j["items"][0], &j["items"][0]["liveStreamingDetails"]);
                let viewers = text(&d["concurrentViewers"]).parse::<u64>().ok();
                self.cx.hub.set_stats("youtube", json!({ "live": d["actualEndTime"].is_null(), "viewers": viewers, "title": v["snippet"]["title"], "startedAt": d["actualStartTime"] }));
            }
            Err(e) => self.log("warn", format!("Viewer poll failed: {e}")),
        }
    }

    async fn poll(self: &Arc<Self>) -> Result<u64, ApiError> {
        let (chat, page) = {
            let l = self.live.lock().unwrap();
            (l.chat.clone().unwrap_or_default(), l.page.clone())
        };
        let mut q = vec![("liveChatId", chat.as_str()), ("part", "snippet,authorDetails"), ("maxResults", "200")];
        if let Some(p) = &page {
            q.push(("pageToken", p));
        }
        let j = self.api(Method::GET, "liveChat/messages", &q, None).await?;
        self.live.lock().unwrap().page = j["nextPageToken"].as_str().map(str::to_string);
        self.status(json!({ "state": "connected", "live": true, "error": null, "note": null }));
        for it in j["items"].as_array().into_iter().flatten() {
            self.on_item(it, page.is_none());
        }
        if !text(&j["offlineAt"]).is_empty() {
            self.end_chat();
            return Ok(60_000);
        }
        let min = self.cx.store.setting("/youtube/minPollMs").as_f64().unwrap_or(8000.0) as u64;
        Ok(j["pollingIntervalMillis"].as_u64().unwrap_or(5000).max(min))
    }

    pub fn normalize(&self, it: &Value) -> Value {
        let (s, a) = (&it["snippet"], &it["authorDetails"]);
        let badges: Vec<Value> = [("isChatOwner", "owner", "Owner"), ("isChatModerator", "moderator", "Moderator"), ("isChatSponsor", "member", "Member"), ("isVerified", "verified", "Verified")]
            .iter()
            .filter(|b| a[b.0] == true)
            .map(|b| json!({ "id": b.1, "title": b.2 }))
            .collect();
        let body = text(&s["displayMessage"]);
        json!({
            "id": it["id"], "platform": "youtube", "ts": parse_ts(&s["publishedAt"]).unwrap_or_else(now),
            "user": { "id": a["channelId"], "name": text(&a["displayName"]), "avatar": a["profileImageUrl"], "badges": badges, "isMod": a["isChatModerator"], "isOwner": a["isChatOwner"], "isMember": a["isChatSponsor"], "isVerified": a["isVerified"] },
            "text": body, "parts": [{ "t": "text", "v": body }]
        })
    }

    fn on_item(&self, it: &Value, backlog: bool) {
        let (s, hub) = (&it["snippet"], &self.cx.hub);
        let ev = |kind: &str, details: String| {
            if !backlog {
                hub.add_event(json!({ "platform": "youtube", "type": kind, "user": text(&it["authorDetails"]["displayName"]), "details": details, "ts": parse_ts(&s["publishedAt"]) }));
            }
        };
        let message = |body: &str, paid: Option<&Value>| {
            let mut m = self.normalize(it);
            assign(&mut m, json!({ "text": body, "parts": [{ "t": "text", "v": body }] }));
            if let Some(d) = paid {
                m["paid"] = json!({ "amount": d["amountDisplayString"], "tier": d["tier"] });
            }
            hub.add_message(m);
        };
        match text(&s["type"]) {
            "textMessageEvent" => hub.add_message(self.normalize(it)),
            "superChatEvent" => {
                let d = &s["superChatDetails"];
                let (amount, comment) = (text(&d["amountDisplayString"]), text(&d["userComment"]));
                message(comment, Some(d));
                ev("superchat", if comment.is_empty() { amount.into() } else { format!("{amount} · \"{comment}\"") });
            }
            "superStickerEvent" => {
                let d = &s["superStickerDetails"];
                let alt = text(&d["superStickerMetadata"]["altText"]);
                message(&format!("[Super Sticker: {alt}]"), Some(d));
                ev("supersticker", format!("{} · {}", text(&d["amountDisplayString"]), if alt.is_empty() { "Sticker" } else { alt }));
            }
            "newSponsorEvent" => {
                let d = &s["newSponsorDetails"];
                let level = text(&d["memberLevelName"]);
                let what = if d["isUpgrade"] == true { "Upgraded to" } else { "New member" };
                ev("member", if level.is_empty() { what.into() } else { format!("{what} · {level}") });
            }
            "memberMilestoneChatEvent" => {
                let d = &s["memberMilestoneChatDetails"];
                if !text(&d["userComment"]).is_empty() {
                    message(text(&d["userComment"]), None);
                }
                ev("member", format!("Member for {} months", d["memberMonth"]));
            }
            "membershipGiftingEvent" => ev("giftmember", format!("Gifted {} memberships", s["membershipGiftingDetails"]["giftMembershipsCount"])),
            "messageDeletedEvent" => hub.delete_message("youtube", text(&s["messageDeletedDetails"]["deletedMessageId"])),
            "userBannedEvent" => hub.clear_user("youtube", text(&s["userBannedDetails"]["bannedUserDetails"]["channelId"])),
            "chatEndedEvent" => self.end_chat(),
            _ => {}
        }
    }

    // ---------- actions ----------
    fn chat_id(&self) -> Option<String> {
        self.live.lock().unwrap().chat.clone()
    }
    pub async fn send(self: &Arc<Self>, msg: &str) -> Result<Value, ApiError> {
        if msg.trim().is_empty() {
            return Err(ApiError::new("Empty message"));
        }
        if len16(msg) > MAX_LEN {
            return Err(ApiError::new(format!("YouTube messages are limited to {MAX_LEN} characters")));
        }
        let chat = self.chat_id().ok_or_else(|| ApiError::new("No active YouTube livestream chat"))?;
        let wait = self.bucket.lock().unwrap().take();
        if wait > 5000 {
            return Err(ApiError { message: "YouTube rate limit – try again shortly".into(), status: 429, retry_after_ms: wait, ..Default::default() });
        }
        sleep(Duration::from_millis(wait)).await;
        let body = json!({ "snippet": { "liveChatId": chat, "type": "textMessageEvent", "textMessageDetails": { "messageText": msg } } });
        let j = self.api(Method::POST, "liveChat/messages", &[("part", "snippet")], Some(body)).await?;
        Ok(json!({ "id": j["id"] }))
    }

    // You are the channel owner, so delete/ban are allowed while a chat is active. (No VIP concept on YouTube.)
    pub fn capabilities(&self) -> Value {
        let live = self.chat_id().is_some();
        json!({ "delete": live, "timeout": live, "ban": live, "unban": false, "userInfo": true })
    }

    pub async fn moderate(self: &Arc<Self>, m: &ModAction) -> Result<(), ApiError> {
        let action = m.action.as_str();
        if self.capabilities()[action] != true {
            return Err(ApiError::new(format!("Cannot {action} on YouTube right now (no active chat or unsupported)")));
        }
        if action == "delete" {
            return self.api(Method::DELETE, "liveChat/messages", &[("id", &m.message_id)], None).await.map(drop);
        }
        let mut snippet = json!({ "liveChatId": self.chat_id(), "type": if action == "ban" { "permanent" } else { "temporary" }, "bannedUserDetails": { "channelId": m.user_id } });
        if action == "timeout" {
            snippet["banDurationSeconds"] = m.duration.unwrap_or(300).max(1).into();
        }
        self.api(Method::POST, "liveChat/bans", &[("part", "snippet")], Some(json!({ "snippet": snippet }))).await.map(drop)
    }

    pub async fn user_info(self: &Arc<Self>, channel_id: &str) -> Result<Option<Value>, ApiError> {
        let j = self.api(Method::GET, "channels", &[("part", "snippet,statistics"), ("id", channel_id)], None).await?;
        let (c, s) = (&j["items"][0], &j["items"][0]["statistics"]);
        let subs = if s["hiddenSubscriberCount"] == true { json!("hidden") } else { s["subscriberCount"].clone() };
        Ok(c.is_object().then(|| json!({ "name": c["snippet"]["title"], "created": c["snippet"]["publishedAt"], "avatar": c["snippet"]["thumbnails"]["default"]["url"], "description": c["snippet"]["description"], "subscribers": subs, "url": format!("https://youtube.com/channel/{}", text(&c["id"])) })))
    }
}

fn expiry(t: &Value) -> i64 {
    now() + t["expires_in"].as_i64().unwrap_or(3600) * 1000
}
