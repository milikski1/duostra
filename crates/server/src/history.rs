//! Optional local chat history (SQLite). Off by default; user opts in.
use crate::{
    store::Store,
    util::{csv_cell, now, text},
};
use rusqlite::{Connection, Result, params, params_from_iter, types::Value as Sql};
use serde_json::{Value, json};
use std::{collections::HashMap, path::Path, sync::Mutex};

pub struct History(Mutex<Connection>);
pub type Filter = HashMap<String, String>;

impl History {
    pub fn open(dir: &Path) -> Result<History> {
        let db = Connection::open(dir.join("history.db"))?;
        db.execute_batch(
            "CREATE TABLE IF NOT EXISTS messages(key TEXT PRIMARY KEY, platform TEXT NOT NULL, ts INTEGER NOT NULL, user_id TEXT, user_name TEXT, text TEXT, paid TEXT);
             CREATE INDEX IF NOT EXISTS ix_ts ON messages(ts); CREATE INDEX IF NOT EXISTS ix_user ON messages(user_name COLLATE NOCASE);",
        )?;
        Ok(History(Mutex::new(db)))
    }
    fn run(&self, sql: &str, p: impl rusqlite::Params) {
        if let Err(e) = self.0.lock().unwrap().execute(sql, p) {
            eprintln!("[history] {e}");
        }
    }
    pub fn add(&self, m: &Value, store: &Store) {
        if store.setting("/history/enabled") != true {
            return;
        }
        let key = format!("{}:{}", text(&m["platform"]), text(&m["id"]));
        self.run(
            "INSERT OR IGNORE INTO messages VALUES (?,?,?,?,?,?,?)",
            params![key, m["platform"].as_str(), m["ts"].as_i64(), m["user"]["id"].as_str(), m["user"]["name"].as_str(), m["text"].as_str(), m["paid"]["amount"].as_str()],
        );
    }
    // Respect platform deletions: deleted/banned content is removed from local history.
    pub fn delete(&self, platform: &str, id: &str) {
        self.run("DELETE FROM messages WHERE key = ?", [format!("{platform}:{id}")]);
    }
    pub fn delete_user(&self, platform: &str, user_id: &str) {
        self.run("DELETE FROM messages WHERE platform = ? AND user_id = ?", [platform, user_id]);
    }
    pub fn clear(&self) -> Result<()> {
        self.0.lock().unwrap().execute_batch("DELETE FROM messages; VACUUM;")
    }
    pub fn prune(&self, store: &Store) {
        let days = store.setting("/history/retentionDays").as_f64().unwrap_or(30.0);
        self.run("DELETE FROM messages WHERE ts < ?", [now() - (days * 86_400_000.0) as i64]);
    }
    pub fn count(&self) -> i64 {
        self.0.lock().unwrap().query_row("SELECT COUNT(*) FROM messages", [], |r| r.get(0)).unwrap_or(0)
    }

    fn filter(f: &Filter) -> (String, Vec<Sql>) {
        let (mut w, mut p) = (vec![], vec![]);
        let get = |k: &str| f.get(k).filter(|v| !v.is_empty());
        if let Some(q) = get("q") {
            w.push("text LIKE ? ESCAPE '\\'");
            p.push(Sql::Text(format!("%{}%", q.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_"))));
        }
        if let Some(v) = get("platform").filter(|v| *v == "twitch" || *v == "youtube") {
            w.push("platform = ?");
            p.push(Sql::Text(v.clone()));
        }
        if let Some(v) = get("user") {
            w.push("user_name = ? COLLATE NOCASE");
            p.push(Sql::Text(v.clone()));
        }
        for (k, sql) in [("from", "ts >= ?"), ("to", "ts <= ?")] {
            if let Some(n) = get(k).and_then(|v| v.parse().ok()) {
                w.push(sql);
                p.push(Sql::Integer(n));
            }
        }
        (if w.is_empty() { String::new() } else { format!("WHERE {}", w.join(" AND ")) }, p)
    }

    pub fn search(&self, f: &Filter) -> Result<Vec<Value>> {
        let (cond, p) = Self::filter(f);
        let limit = f.get("limit").and_then(|v| v.parse::<u32>().ok()).filter(|n| *n > 0).unwrap_or(200).min(1000);
        let db = self.0.lock().unwrap();
        let mut st = db.prepare(&format!("SELECT platform, ts, user_name, text, paid FROM messages {cond} ORDER BY ts DESC LIMIT {limit}"))?;
        let rows = st.query_map(params_from_iter(p), |r| {
            Ok(json!({ "platform": r.get::<_, String>(0)?, "ts": r.get::<_, i64>(1)?, "user": r.get::<_, Option<String>>(2)?, "text": r.get::<_, Option<String>>(3)?, "paid": r.get::<_, Option<String>>(4)? }))
        })?;
        rows.collect()
    }

    /// Messages per 5 minutes for the last `hours`.
    pub fn activity(&self, hours: i64) -> Result<Vec<Value>> {
        let db = self.0.lock().unwrap();
        let mut st = db.prepare("SELECT (ts / 300000) * 300000 AS t, SUM(platform='twitch'), SUM(platform='youtube') FROM messages WHERE ts >= ? GROUP BY t ORDER BY t")?;
        let rows = st.query_map([now() - hours * 3_600_000], |r| Ok(json!({ "t": r.get::<_, i64>(0)?, "twitch": r.get::<_, i64>(1)?, "youtube": r.get::<_, i64>(2)? })))?;
        rows.collect()
    }

    pub fn csv(&self, f: &Filter) -> Result<String> {
        let (cond, p) = Self::filter(f);
        let db = self.0.lock().unwrap();
        let mut st = db.prepare(&format!("SELECT ts, platform, user_name, text, paid FROM messages {cond} ORDER BY ts"))?;
        let mut rows = st.query(params_from_iter(p))?;
        let mut out = String::from("timestamp,platform,user,message,paid\n");
        while let Some(r) = rows.next()? {
            let ts = chrono::DateTime::from_timestamp_millis(r.get(0)?).unwrap_or_default().to_rfc3339_opts(chrono::SecondsFormat::Millis, true);
            let mut cells = vec![csv_cell(&ts)];
            for i in 1..5 {
                cells.push(csv_cell(&r.get::<_, Option<String>>(i)?.unwrap_or_default()));
            }
            out += &(cells.join(",") + "\n");
        }
        Ok(out)
    }
}
