use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{sync::LazyLock, time::Instant};

pub fn rand(n: usize) -> String {
    let mut b = vec![0u8; n];
    rand::Rng::fill(&mut rand::rng(), &mut b[..]);
    URL_SAFE_NO_PAD.encode(b)
}
pub fn sha256(s: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(s))
}
pub fn now() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
pub fn parse_ts(v: &Value) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(v.as_str()?).ok().map(|d| d.timestamp_millis())
}
/// Length as the platforms and the UI count it (UTF-16 units, like JavaScript).
pub fn len16(s: &str) -> usize {
    s.encode_utf16().count()
}
pub fn truncate(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or("")
}

/// Token bucket: `capacity` sends per `window_ms`. take() returns 0 when allowed, else ms to wait.
pub struct TokenBucket {
    capacity: f64,
    rate: f64,
    tokens: f64,
    last: f64,
}
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
impl TokenBucket {
    pub fn new(capacity: f64, window_ms: f64) -> Self {
        TokenBucket { capacity, rate: capacity / window_ms, tokens: capacity, last: 0.0 }
    }
    pub fn take(&mut self) -> u64 {
        self.take_at(START.elapsed().as_secs_f64() * 1000.0)
    }
    pub fn take_at(&mut self, t: f64) -> u64 {
        self.tokens = self.capacity.min(self.tokens + (t - self.last) * self.rate);
        self.last = t;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            return 0;
        }
        ((1.0 - self.tokens) / self.rate).ceil() as u64
    }
}

/// Insert keeping chronological order by platform timestamp (network/poll delay safe), cap length.
pub fn insert_sorted(arr: &mut Vec<Value>, item: Value, cap: usize) {
    let ts = item["ts"].as_i64().unwrap_or(0);
    let i = arr.iter().rposition(|x| x["ts"].as_i64().unwrap_or(0) <= ts).map_or(0, |i| i + 1);
    arr.insert(i, item);
    if arr.len() > cap {
        arr.drain(..arr.len() - cap);
    }
}

/// Exponential backoff with jitter.
pub fn backoff(attempt: u32, max: u64) -> u64 {
    max.min(1000u64.saturating_mul(1 << attempt.min(20))) + rand::random_range(0..500)
}

#[derive(Debug, Clone, Default)]
pub struct ApiError {
    pub message: String,
    pub status: u16,
    pub code: String,
    pub retry_after_ms: u64,
}
impl ApiError {
    pub fn new(message: impl Into<String>) -> Self {
        ApiError { message: message.into(), ..Default::default() }
    }
    pub fn status(message: impl Into<String>, status: u16) -> Self {
        ApiError { message: message.into(), status, ..Default::default() }
    }
}
impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl From<reqwest::Error> for ApiError {
    fn from(e: reqwest::Error) -> Self {
        ApiError::new(e.without_url().to_string()) // URLs can carry codes and tokens; keep them out of logs
    }
}

static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)https?://|www\.|(?-u:\b)[a-z0-9-]+\.(ru|xyz|tk|top|gg|ly)(?-u:\b)").unwrap());
static SPAM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(follow|viewers?|primes?)(?-u:\b).*(?-u:\b)(cheap|buy|best)(?-u:\b)|(?-u:\b)buy(?-u:\b).*(?-u:\b)followers(?-u:\b)").unwrap());

fn repeats(s: &str) -> bool {
    let (mut prev, mut n) = ('\n', 0);
    s.chars().any(|c| {
        n = if c == prev && c != '\n' { n + 1 } else { 1 };
        prev = c;
        n >= 15
    })
}

/// Highlight reasons + suspicious heuristics for a normalized message.
pub fn classify(msg: &Value, hl: &Value, self_names: &[String]) -> (Vec<&'static str>, Option<&'static str>) {
    let body = text(&msg["text"]);
    let lower = body.to_lowercase();
    let u = &msg["user"];
    let on = |k: &str| hl[k] == true;
    let is = |k: &str| u[k] == true;
    let set = |v: &Value| !v.is_null() && *v != false;
    let list = |k: &str| hl[k].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s| !s.is_empty());
    let mentioned = |n: &String| !n.is_empty() && Regex::new(&format!("(^|[^0-9A-Za-z_])@?{}([^0-9A-Za-z_]|$)", regex::escape(&n.to_lowercase()))).is_ok_and(|r| r.is_match(&lower));
    let name = text(&u["name"]).to_lowercase();
    let reasons = [
        ("mention", on("mentions") && self_names.iter().any(mentioned)),
        ("mod", on("mods") && (is("isMod") || is("isOwner") || is("isBroadcaster"))),
        ("sub", on("subs") && is("isSub")),
        ("member", on("members") && is("isMember")),
        ("paid", on("paid") && set(&msg["paid"])),
        ("first", on("first") && set(&msg["first"])),
        ("keyword", list("keywords").any(|k| lower.contains(&k.to_lowercase()))),
        ("user", list("users").any(|n| n.to_lowercase() == name)),
    ];
    let letters = body.chars().filter(char::is_ascii_alphabetic).count();
    let caps = body.chars().filter(char::is_ascii_uppercase).count();
    let sus = if LINK.is_match(body) {
        Some("link")
    } else if letters >= 15 && caps as f64 / letters as f64 > 0.8 {
        Some("caps")
    } else if repeats(body) {
        Some("repeat")
    } else if SPAM.is_match(body) {
        Some("spam")
    } else {
        None
    };
    (reasons.into_iter().filter(|r| r.1).map(|r| r.0).collect(), sus)
}

/// CSV cell escaping incl. spreadsheet formula-injection guard.
pub fn csv_cell(v: &str) -> String {
    let s = if v.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{v}") } else { v.to_string() };
    if s.contains(['"', ',', '\n', '\r']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s }
}

/// Shallow `{...base, ...patch}`.
pub fn assign(base: &mut Value, patch: Value) {
    if !base.is_object() {
        *base = json!({});
    }
    if let (Some(b), Value::Object(p)) = (base.as_object_mut(), patch) {
        b.extend(p);
    }
}
