//! Standalone (no desktop app) entry. Tokens stored unencrypted here; the desktop app encrypts them with Windows DPAPI.
use duostra_server::{Options, migrate::migrate_legacy, start_server};
use std::{env, path::PathBuf};

#[tokio::main]
async fn main() -> std::io::Result<()> {
    let base = PathBuf::from(env::var_os("APPDATA").or_else(|| env::var_os("HOME")).unwrap_or_default());
    let data_dir = match env::var_os("DUOSTRA_DATA") {
        Some(d) => d.into(),
        None => {
            let d = base.join("Duostra");
            migrate_legacy(&base.join("StreamFusion"), &d)?; // one-time copy of pre-rename data
            d
        }
    };
    let app = start_server(Options { data_dir, ..Default::default() }).await?;
    println!("\nDuostra running at {}", app.url);
    println!("Open this one-time pairing link (valid 10 min):\n  {}/pair?code={}\n", app.url, app.auth.create_pair_code(600_000));
    tokio::signal::ctrl_c().await
}
