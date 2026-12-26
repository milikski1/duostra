//! Build steps: `cargo xtask web` builds the UI, `cargo xtask dist` builds the UI, the app and the release files.
use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use sha2::{Digest, Sha512};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize()?;
    // NSIS can't read \\?\ paths
    env::set_current_dir(root.to_string_lossy().trim_start_matches(r"\\?\"))?;
    match env::args().nth(1).as_deref() {
        Some("web") => web(),
        Some("dist") => web().and_then(|_| dist()),
        _ => bail!("usage: cargo xtask web | dist"),
    }
}

fn run(c: &mut Command) -> Result<()> {
    let status = c.status().with_context(|| format!("could not start {:?}", c.get_program()))?;
    ensure!(status.success(), "{:?} failed", c.get_program());
    Ok(())
}
fn cargo() -> Command {
    Command::new(env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
}

fn web() -> Result<()> {
    run(cargo().args(["build", "-p", "duostra-web", "--profile", "wasm", "--target", "wasm32-unknown-unknown"]))?;
    let dist = Path::new("crates/web/dist");
    if dist.exists() {
        fs::remove_dir_all(dist)?;
    }
    copy_dir(Path::new("crates/web/static"), dist)?;
    wasm_bindgen_cli_support::Bindgen::new()
        .input_path("target/wasm32-unknown-unknown/wasm/duostra-web.wasm")
        .web(true)?
        .typescript(false)
        .remove_name_section(true)
        .remove_producers_section(true)
        .out_name("app")
        .generate(dist.join("assets"))
}
fn copy_dir(from: &Path, to: &Path) -> Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)? {
        let e = e?;
        let to = to.join(e.file_name());
        if e.file_type()?.is_dir() { copy_dir(&e.path(), &to)? } else { fs::copy(e.path(), to).map(drop)? }
    }
    Ok(())
}

/// release/Duostra-Setup.exe + latest.yml, the files every GitHub release needs (installed copies read latest.yml).
fn dist() -> Result<()> {
    let version = env!("CARGO_PKG_VERSION");
    run(cargo().args(["build", "-p", "duostra-desktop", "--release"]))?;
    fs::create_dir_all("release")?;
    run(Command::new(makensis()?).args(["/V2", "/INPUTCHARSET", "UTF8", &format!("/DVERSION={version}"), "installer/duostra.nsi"]))?;
    let setup = fs::read("release/Duostra-Setup.exe")?;
    let (hash, size) = (STANDARD.encode(Sha512::digest(&setup)), setup.len());
    let date = Command::new("powershell").args(["-NoProfile", "-Command", "(Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ss.fffZ')"]).output()?;
    let date = String::from_utf8(date.stdout)?;
    let yml = format!("version: {version}\nfiles:\n  - url: Duostra-Setup.exe\n    sha512: {hash}\n    size: {size}\npath: Duostra-Setup.exe\nsha512: {hash}\nreleaseDate: '{}'\n", date.trim());
    fs::write("release/latest.yml", yml)?;
    println!("release/Duostra-Setup.exe ({:.1} MB) and release/latest.yml are ready", size as f64 / 1e6);
    Ok(())
}
fn makensis() -> Result<PathBuf> {
    if let Some(p) = env::var_os("MAKENSIS") {
        return Ok(p.into());
    }
    let p = PathBuf::from(r"C:\Program Files (x86)\NSIS\makensis.exe");
    ensure!(p.exists(), "NSIS 3 is needed to build the installer (winget install NSIS.NSIS), or set MAKENSIS to makensis.exe");
    Ok(p)
}
