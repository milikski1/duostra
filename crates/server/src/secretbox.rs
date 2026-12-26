//! Same on-disk format as Electron's safeStorage, so accounts connected in Duostra 1.0.x keep working:
//! "v10" + 12-byte nonce + AES-256-GCM ciphertext, keyed by the DPAPI-protected key in the folder's `Local State`.
use crate::store::{SecretBox, read_json};
use aes_gcm::{Aes256Gcm, Key, KeyInit, Nonce, aead::Aead};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::{fs, io, path::Path, ptr};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{CRYPT_INTEGER_BLOB, CryptProtectData, CryptUnprotectData},
};

pub struct DpapiBox(Aes256Gcm);

impl DpapiBox {
    /// Reads the folder's key, or creates one when the folder has none yet.
    pub fn open(dir: &Path) -> io::Result<DpapiBox> {
        let file = dir.join("Local State");
        let mut state = read_json(&file);
        let stored = state["os_crypt"]["encrypted_key"].as_str().map(str::to_owned);
        let key = match stored.as_deref().map(unwrap_key) {
            Some(Ok(k)) => k,
            other => {
                // A key from another Windows account can't be opened here. Keep it aside; secrets.bin is set aside by Store too.
                if other.is_some() {
                    fs::copy(&file, dir.join(format!("Local State.unreadable-{}.bak", crate::util::now())))?;
                }
                let mut k = vec![0u8; 32];
                rand::Rng::fill(&mut rand::rng(), &mut k[..]);
                let blob = [b"DPAPI".as_slice(), &dpapi(&k, true)?].concat();
                if !state.is_object() {
                    state = json!({});
                }
                if !state["os_crypt"].is_object() {
                    state["os_crypt"] = json!({});
                }
                state["os_crypt"]["encrypted_key"] = Value::from(STANDARD.encode(blob));
                fs::create_dir_all(dir)?;
                fs::write(file, state.to_string())?;
                k
            }
        };
        Ok(DpapiBox(Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&key))))
    }
}

impl SecretBox for DpapiBox {
    fn encrypt(&self, s: &str) -> io::Result<Vec<u8>> {
        let nonce: [u8; 12] = rand::random();
        let ct = self.0.encrypt(Nonce::from_slice(&nonce), s.as_bytes()).map_err(|_| io::Error::other("encrypt failed"))?;
        Ok([b"v10".as_slice(), &nonce, &ct].concat())
    }
    fn decrypt(&self, b: &[u8]) -> io::Result<String> {
        let b = b.strip_prefix(b"v10").filter(|b| b.len() > 12).ok_or_else(|| io::Error::other("not a v10 blob"))?;
        let pt = self.0.decrypt(Nonce::from_slice(&b[..12]), &b[12..]).map_err(|_| io::Error::other("wrong key"))?;
        String::from_utf8(pt).map_err(io::Error::other)
    }
}

fn unwrap_key(k: &str) -> io::Result<Vec<u8>> {
    let raw = STANDARD.decode(k).map_err(io::Error::other)?;
    let key = dpapi(raw.strip_prefix(b"DPAPI").ok_or_else(|| io::Error::other("unknown key format"))?, false)?;
    if key.len() == 32 { Ok(key) } else { Err(io::Error::other("bad key length")) }
}

fn dpapi(data: &[u8], protect: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 };
    let mut out = CRYPT_INTEGER_BLOB { cbData: 0, pbData: ptr::null_mut() };
    // SAFETY: `input` outlives the call; Windows allocates `out`, which is copied and then freed once.
    unsafe {
        let ok = if protect {
            CryptProtectData(&input, ptr::null(), ptr::null(), ptr::null(), ptr::null(), 0, &mut out)
        } else {
            CryptUnprotectData(&input, ptr::null_mut(), ptr::null(), ptr::null(), ptr::null(), 0, &mut out)
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData as _);
        Ok(v)
    }
}
