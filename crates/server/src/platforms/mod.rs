pub mod twitch;
pub mod youtube;

use crate::{
    hub::Hub,
    store::Store,
    util::{ApiError, text},
};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

/// App credentials: environment (.env) first, then what the user saved in Settings.
pub type Creds = Arc<dyn Fn() -> (String, String) + Send + Sync>;

pub struct Ctx {
    pub hub: Arc<Hub>,
    pub store: Arc<Store>,
    pub creds: Creds,
    pub redirect_uri: String,
    pub http: reqwest::Client,
}

pub struct ModAction {
    pub action: String,
    pub message_id: String,
    pub user_id: String,
    pub duration: Option<i64>,
    pub reason: String,
}

pub fn http_client() -> reqwest::Client {
    reqwest::Client::builder().timeout(Duration::from_secs(30)).build().expect("TLS backend")
}

pub fn url(base: &str, query: &[(&str, &str)]) -> String {
    reqwest::Url::parse_with_params(base, query).expect("static base URL").into()
}

/// Status + parsed JSON body (Null when there is none).
pub async fn send(r: reqwest::RequestBuilder) -> Result<(u16, reqwest::header::HeaderMap, Value), ApiError> {
    let r = r.send().await?;
    let (status, headers) = (r.status().as_u16(), r.headers().clone());
    let body = r.bytes().await?;
    Ok((status, headers, serde_json::from_slice(&body).unwrap_or_default()))
}

pub fn first_text<'a>(options: &[&'a Value]) -> Option<&'a str> {
    options.iter().map(|v| text(v)).find(|s| !s.is_empty())
}
