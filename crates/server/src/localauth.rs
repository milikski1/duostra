//! Local access control: localhost is NOT trusted by itself. Every UI client needs a session cookie,
//! obtained via a one-time pairing code (desktop app gets one automatically). Overlay uses a read-only key.
use crate::{
    store::Store,
    util::{now, rand, sha256, text},
};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

pub struct LocalAuth {
    store: Arc<Store>,
    codes: Mutex<HashMap<String, i64>>,
}

impl LocalAuth {
    pub fn new(store: Arc<Store>) -> LocalAuth {
        if store.secret("overlayKey").is_null() {
            store.set_secret("overlayKey", rand(18).into());
        }
        LocalAuth { store, codes: Default::default() }
    }
    pub fn create_session(&self, label: &str) -> String {
        let token = rand(32);
        self.store.update_secret("sessions", |cur| {
            let mut list: Vec<Value> = cur.as_array().cloned().unwrap_or_default();
            list.retain(|s| s["label"] != label || label == "paired");
            list.drain(..list.len().saturating_sub(20));
            list.push(json!({ "h": sha256(&token), "label": label, "created": now() }));
            *cur = list.into();
        });
        token
    }
    pub fn check(&self, token: &str) -> bool {
        if token.is_empty() {
            return false;
        }
        let h = sha256(token);
        self.store.secret("sessions").as_array().is_some_and(|l| l.iter().any(|s| s["h"] == h))
    }
    pub fn create_pair_code(&self, ttl_ms: i64) -> String {
        let code = rand(9);
        self.codes.lock().unwrap().insert(code.clone(), now() + ttl_ms);
        code
    }
    pub fn redeem(&self, code: &str) -> Option<String> {
        let exp = self.codes.lock().unwrap().remove(code)?;
        (exp > now()).then(|| self.create_session("paired"))
    }
    pub fn revoke_all(&self) {
        self.store.set_secret("sessions", json!([]));
    }
    pub fn overlay_key(&self) -> String {
        text(&self.store.secret("overlayKey")).to_string()
    }
    pub fn check_overlay(&self, k: &str) -> bool {
        !k.is_empty() && k == self.overlay_key()
    }
    pub fn rotate_overlay(&self) -> String {
        self.store.set_secret("overlayKey", rand(18).into());
        self.overlay_key()
    }
}

/// The session token from a Cookie header.
pub fn session_token(cookie: &str) -> &str {
    cookie.split(';').find_map(|c| c.trim().strip_prefix("sf_session=")).unwrap_or("")
}
pub fn session_cookie(token: &str) -> String {
    format!("sf_session={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=31536000")
}
