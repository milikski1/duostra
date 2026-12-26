//! Central state: one set of platform connections shared by desktop app, OBS dock and overlay clients.
use crate::{
    history::History,
    store::{Store, read_json},
    util::{assign, classify, insert_sorted, now, parse_ts, text, truncate},
};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    sync::{Arc, Mutex, MutexGuard},
};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Clone, Copy, PartialEq)]
pub enum Scope {
    Full,
    Overlay,
}

pub struct Inner {
    pub messages: Vec<Value>,
    pub events: VecDeque<Value>,
    pub logs: VecDeque<Value>,
    pub status: Value,
    pub stats: Value,
    pub goal_counts: Map<String, Value>,
    self_names: BTreeMap<&'static str, String>,
    counts: [u64; 2],
    recent: VecDeque<(i64, usize)>,  // receive timestamps for messages/minute
    minutes: BTreeMap<i64, [u64; 2]>, // minute -> [twitch, youtube] for last 3h
    trend: Vec<Value>,               // one {m, twitch, youtube} viewer sample per minute while live, last 3h
    session_start: i64,
    clients: Vec<(Scope, UnboundedSender<String>)>,
}

pub struct Hub {
    pub store: Arc<Store>,
    pub history: Option<History>,
    inner: Mutex<Inner>,
}

const PLATFORMS: [&str; 2] = ["twitch", "youtube"];
fn idx(platform: &str) -> usize {
    (platform == "youtube") as usize
}

fn pick(v: &Value, keys: &[&str]) -> Value {
    keys.iter().filter_map(|k| v.get(k).map(|x| (k.to_string(), x.clone()))).collect::<Map<_, _>>().into()
}

// Overlay gets only public fields: no user ids, no internal flags.
fn public_msg(m: &Value) -> Value {
    let mut out = pick(m, &["id", "platform", "ts", "parts", "paid", "deleted"]);
    out["user"] = pick(&m["user"], &["name", "color", "badges", "isMod", "isOwner", "isBroadcaster", "isSub", "isMember", "isVip", "isVerified"]);
    out
}
fn public_event(e: &Value) -> Value {
    let mut out = pick(e, &["id", "platform", "type", "user", "details", "ts"]);
    out["simulated"] = (e["simulated"] == true).into();
    out
}
fn public_stats(d: &Value) -> Value {
    let mut out = pick(d, &["combinedViewers", "streamStart"]);
    for p in PLATFORMS {
        out[p] = pick(&d[p], &["viewers", "live"]);
    }
    out
}

impl Inner {
    fn broadcast(&mut self, kind: &str, data: &Value) {
        let full = json!({ "type": kind, "data": data }).to_string();
        let public = match kind {
            "chat" => Some(public_msg(data)),
            "event" => Some(public_event(data)),
            "stats" => Some(public_stats(data)),
            "delete" | "clearUser" | "feature" | "overlay" | "goals" => Some(data.clone()),
            _ => None,
        }
        .map(|d| json!({ "type": kind, "data": d }).to_string());
        self.clients.retain(|(scope, tx)| match scope {
            Scope::Full => tx.send(full.clone()).is_ok(),
            Scope::Overlay => public.as_ref().map_or(!tx.is_closed(), |p| tx.send(p.clone()).is_ok()),
        });
    }

    fn stats_snapshot(&mut self) -> Value {
        let now = now();
        while self.recent.front().is_some_and(|r| r.0 < now - 60_000) {
            self.recent.pop_front();
        }
        let mut mpm = [0u64; 2];
        for r in &self.recent {
            mpm[r.1] += 1;
        }
        let live = PLATFORMS.map(|p| self.stats[p]["live"] == true);
        let viewers: [u64; 2] = std::array::from_fn(|i| if live[i] { self.stats[PLATFORMS[i]]["viewers"].as_u64().unwrap_or(0) } else { 0 });
        if live[0] || live[1] {
            let m = now / 60_000 * 60_000;
            if self.trend.last().is_some_and(|s| s["m"] == m) {
                self.trend.pop();
            }
            self.trend.push(json!({ "m": m, "twitch": viewers[0], "youtube": viewers[1] }));
            if self.trend.len() > 180 {
                self.trend.remove(0);
            }
        }
        let start = (0..2).filter(|&i| live[i]).filter_map(|i| parse_ts(&self.stats[PLATFORMS[i]]["startedAt"])).min();
        let skip = self.minutes.len().saturating_sub(60);
        json!({
            "twitch": self.stats["twitch"], "youtube": self.stats["youtube"],
            "combinedViewers": viewers[0] + viewers[1],
            "counts": { "twitch": self.counts[0], "youtube": self.counts[1] }, "total": self.counts[0] + self.counts[1],
            "mpm": { "twitch": mpm[0], "youtube": mpm[1] }, "streamStart": start, "sessionStart": self.session_start,
            "trend": self.trend,
            "minutes": self.minutes.iter().skip(skip).map(|(m, v)| json!({ "m": m * 60_000, "twitch": v[0], "youtube": v[1] })).collect::<Vec<_>>()
        })
    }
}

impl Hub {
    pub fn new(store: Arc<Store>, history: Option<History>) -> Hub {
        let counts = read_json(&store.dir.join("goals.json"));
        let goal_counts = counts.as_object().into_iter().flatten().filter(|(_, n)| n.as_u64().is_some_and(|n| n > 0)).map(|(k, v)| (k.clone(), v.clone())).collect();
        Hub {
            store,
            history,
            inner: Mutex::new(Inner {
                messages: vec![],
                events: VecDeque::new(),
                logs: VecDeque::new(),
                status: json!({ "twitch": { "state": "disconnected" }, "youtube": { "state": "disconnected" } }),
                stats: json!({ "twitch": {}, "youtube": {} }),
                goal_counts, // real events since the last goal reset, by type; survives restarts
                self_names: BTreeMap::new(),
                counts: [0; 2],
                recent: VecDeque::new(),
                minutes: BTreeMap::new(),
                trend: vec![],
                session_start: now(),
                clients: vec![],
            }),
        }
    }
    pub fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap()
    }

    pub fn log(&self, level: &str, source: &str, msg: impl AsRef<str>) {
        let msg = msg.as_ref();
        println!("[{source}] {msg}");
        let mut i = self.lock();
        i.logs.push_back(json!({ "ts": now(), "level": level, "source": source, "msg": truncate(msg, 500) }));
        if i.logs.len() > 300 {
            i.logs.pop_front();
        }
    }
    pub fn set_self_name(&self, platform: &'static str, name: &str) {
        self.lock().self_names.insert(platform, name.to_string());
    }

    pub fn add_message(&self, mut msg: Value) {
        let rx = now();
        let hl = self.store.setting("/highlights");
        let mut i = self.lock();
        let names: Vec<String> = i.self_names.values().cloned().collect();
        let (reasons, sus) = classify(&msg, &hl, &names);
        assign(&mut msg, json!({ "rx": rx, "hl": reasons, "sus": sus }));
        let p = idx(text(&msg["platform"]));
        insert_sorted(&mut i.messages, msg.clone(), 1000);
        i.counts[p] += 1;
        i.recent.push_back((rx, p));
        i.minutes.entry(rx / 60_000).or_default()[p] += 1;
        if i.minutes.len() > 180 {
            i.minutes.pop_first();
        }
        if let Some(h) = &self.history {
            h.add(&msg, &self.store);
        }
        i.broadcast("chat", &msg);
    }

    pub fn add_event(&self, mut ev: Value) {
        let kind = text(&ev["type"]).to_string();
        if ev["id"].is_null() {
            ev["id"] = format!("{}:{kind}:{}:{}", text(&ev["platform"]), now(), crate::util::rand(4)).into();
        }
        if ev["ts"].is_null() {
            ev["ts"] = now().into();
        }
        let mut saved = Ok(());
        {
            let mut i = self.lock();
            i.events.push_front(ev.clone());
            i.events.truncate(200);
            // test alerts never count toward goals
            if ev["simulated"] != true {
                let mut counts = i.goal_counts.clone();
                let n = counts.get(&kind).and_then(Value::as_u64).unwrap_or(0) + 1;
                counts.insert(kind, n.into());
                saved = self.set_goals(&mut i, counts);
            }
            i.broadcast("event", &ev);
        }
        self.report_goals(saved);
    }

    pub fn reset_goals(&self) {
        let r = self.set_goals(&mut self.lock(), Map::new());
        self.report_goals(r);
    }
    fn set_goals(&self, i: &mut Inner, counts: Map<String, Value>) -> std::io::Result<()> {
        i.goal_counts = counts;
        let v = Value::Object(i.goal_counts.clone());
        i.broadcast("goals", &v);
        fs::write(self.store.dir.join("goals.json"), v.to_string())
    }
    fn report_goals(&self, r: std::io::Result<()>) {
        if let Err(e) = r {
            self.log("warn", "goals", format!("Could not save goal progress: {e}"));
        }
    }

    pub fn delete_message(&self, platform: &str, id: &str) {
        let mut i = self.lock();
        if let Some(m) = i.messages.iter_mut().find(|m| m["platform"] == platform && m["id"] == id) {
            m["deleted"] = true.into();
        }
        if let Some(h) = &self.history {
            h.delete(platform, id);
        }
        i.broadcast("delete", &json!({ "platform": platform, "id": id }));
    }

    pub fn clear_user(&self, platform: &str, user_id: &str) {
        let mut i = self.lock();
        let mut ids = vec![];
        for m in i.messages.iter_mut().filter(|m| m["platform"] == platform && m["user"]["id"] == user_id) {
            m["deleted"] = true.into();
            ids.push(m["id"].clone());
        }
        if let Some(h) = &self.history {
            h.delete_user(platform, user_id);
        }
        i.broadcast("clearUser", &json!({ "platform": platform, "ids": ids }));
    }

    pub fn set_status(&self, platform: &str, mut patch: Value) {
        patch["at"] = now().into();
        let mut i = self.lock();
        assign(&mut i.status[platform], patch);
        let s = i.status.clone();
        i.broadcast("status", &s);
    }
    pub fn set_stats(&self, platform: &str, mut patch: Value) {
        patch["at"] = now().into();
        let mut i = self.lock();
        assign(&mut i.stats[platform], patch);
        let s = i.stats_snapshot();
        i.broadcast("stats", &s);
    }
    pub fn tick(&self) {
        let mut i = self.lock();
        let s = i.stats_snapshot();
        i.broadcast("stats", &s);
    }
    pub fn broadcast(&self, kind: &str, data: &Value) {
        self.lock().broadcast(kind, data);
    }

    pub fn add_client(&self, scope: Scope, tx: UnboundedSender<String>) {
        let mut i = self.lock();
        let hello = json!({ "type": "hello", "data": self.snapshot_of(&mut i, scope) }).to_string();
        if tx.send(hello).is_ok() {
            i.clients.push((scope, tx));
        }
    }
    pub fn snapshot(&self, scope: Scope) -> Value {
        self.snapshot_of(&mut self.lock(), scope)
    }
    fn snapshot_of(&self, i: &mut Inner, scope: Scope) -> Value {
        let stats = i.stats_snapshot();
        match scope {
            Scope::Full => json!({ "messages": i.messages, "events": i.events, "status": i.status, "stats": stats }),
            Scope::Overlay => json!({
                "messages": i.messages[i.messages.len().saturating_sub(50)..].iter().map(public_msg).collect::<Vec<_>>(),
                "events": i.events.iter().take(20).map(public_event).collect::<Vec<_>>(),
                "stats": public_stats(&stats), "goalCounts": i.goal_counts,
                "overlay": self.overlay_config(), "appearance": pick(&self.store.setting("/appearance"), &["twitchColor", "youtubeColor"])
            }),
        }
    }

    /// Overlay settings plus per-widget options, as sent to overlay clients.
    pub fn overlay_config(&self) -> Value {
        let s = self.store.settings();
        let mut o = s["overlay"].clone();
        o["widgets"] = s["widgets"].clone();
        o["alerts"] = pick(&s["alerts"], &["enabled", "duration", "sound", "volume"]);
        o
    }
}
