//! Secrets (API keys and tokens) live in the operating system's keychain,
//! never in the workspace database or in logs. Hosted browser workers instead
//! use an account-specific encrypted file with a separately supplied key.

const SERVICE: &str = "opentern";
static DESKTOP_ACCOUNT: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);
pub fn desktop_account(id: Option<&str>) {
    if let Ok(mut current) = DESKTOP_ACCOUNT.write() {
        *current = id
            .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
            .map(str::to_owned);
    }
}
fn service() -> String {
    DESKTOP_ACCOUNT
        .read()
        .ok()
        .and_then(|id| id.clone())
        .map_or_else(|| SERVICE.into(), |id| format!("{SERVICE}:{id}"))
}
pub fn account_token(id: &str) -> Option<String> {
    if hosted() {
        return None;
    }
    keyring::Entry::new("wantotrading-accounts", id)
        .ok()?
        .get_password()
        .ok()
        .filter(|s| !s.is_empty())
}
pub fn save_account_token(id: &str, token: &str) -> Result<(), String> {
    if hosted() {
        return Err("Desktop account storage is not available in a hosted worker".into());
    }
    let entry = keyring::Entry::new("wantotrading-accounts", id).map_err(|e| e.to_string())?;
    if token.is_empty() {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    } else {
        entry.set_password(token).map_err(|e| e.to_string())
    }
}
static FILE_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

// A hosted worker has no host OS keychain. The gateway supplies a distinct key
// per account, and the worker keeps only ciphertext in its private data mount.
// Absence of this configuration never falls back to the host user's keychain.
fn hosted() -> bool {
    std::env::var_os("WANTO_BROWSER_WORKER").is_some()
}
fn cipher() -> Result<chacha20poly1305::ChaCha20Poly1305, String> {
    use chacha20poly1305::aead::KeyInit;
    let value = std::env::var("WANTO_SECRET_KEY").map_err(|_| "Workspace secret key is not configured")?;
    if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("Invalid workspace secret key".into());
    }
    let mut bytes = [0; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&value[i * 2..i * 2 + 2], 16).map_err(|_| "Invalid workspace secret key")?;
    }
    Ok(chacha20poly1305::ChaCha20Poly1305::new((&bytes).into()))
}
fn file() -> Result<std::path::PathBuf, String> {
    std::env::var_os("WANTO_SECRET_FILE")
        .map(std::path::PathBuf::from)
        .ok_or_else(|| "Workspace secret storage is not configured".into())
}
fn read_sealed() -> Result<std::collections::BTreeMap<String, String>, String> {
    read_at(&file()?, &cipher()?)
}
fn read_at(
    path: &std::path::Path,
    sealer: &chacha20poly1305::ChaCha20Poly1305,
) -> Result<std::collections::BTreeMap<String, String>, String> {
    use chacha20poly1305::aead::Aead;
    if !path.exists() {
        return Ok(Default::default());
    }
    let bytes = std::fs::read(path).map_err(|_| "Workspace secret storage could not be read")?;
    if bytes.len() < 28 || bytes.len() > 1024 * 1024 {
        return Err("Invalid workspace secret storage".into());
    }
    let nonce: [u8; 12] = bytes[..12].try_into().map_err(|_| "Invalid workspace secret storage")?;
    let plain = sealer
        .decrypt((&nonce).into(), &bytes[12..])
        .map_err(|_| "Workspace secret storage could not be unlocked")?;
    serde_json::from_slice(&plain).map_err(|_| "Invalid workspace secret storage".into())
}
fn write_sealed(values: &std::collections::BTreeMap<String, String>) -> Result<(), String> {
    write_at(&file()?, &cipher()?, values)
}
fn write_at(
    path: &std::path::Path,
    sealer: &chacha20poly1305::ChaCha20Poly1305,
    values: &std::collections::BTreeMap<String, String>,
) -> Result<(), String> {
    use chacha20poly1305::aead::Aead;
    use std::io::Write;
    let plain = serde_json::to_vec(values).map_err(|_| "Invalid workspace secret")?;
    if plain.len() > 1024 * 1024 {
        return Err("Workspace secret storage is full".into());
    }
    let mut nonce = [0; 12];
    getrandom::fill(&mut nonce).map_err(|_| "Workspace encryption could not start")?;
    let encrypted = sealer
        .encrypt((&nonce).into(), plain.as_ref())
        .map_err(|_| "Workspace encryption failed")?;
    let temp = path.with_extension("tmp");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut out = options
        .open(&temp)
        .map_err(|_| "Workspace secret storage could not be written")?;
    out.write_all(&nonce)
        .and_then(|_| out.write_all(&encrypted))
        .and_then(|_| out.sync_all())
        .map_err(|_| "Workspace secret storage could not be written")?;
    drop(out);
    std::fs::rename(&temp, path).map_err(|_| "Workspace secret storage could not be committed".to_string())
}

/// A stored secret, if there is one (and the keychain is reachable).
pub fn get(key: &str) -> Option<String> {
    if std::env::var("WANTO_BROWSER_GUEST").as_deref() == Ok("1") {
        return None;
    }
    if hosted() {
        let _lock = FILE_LOCK.lock().ok()?;
        return read_sealed().ok()?.remove(key).filter(|s| !s.is_empty());
    }
    keyring::Entry::new(&service(), key)
        .and_then(|e| e.get_password())
        .ok()
        .filter(|s| !s.is_empty())
}

/// Stores (or, with an empty value, removes) a secret.
pub fn set(key: &str, value: &str) -> Result<(), String> {
    if std::env::var("WANTO_BROWSER_GUEST").as_deref() == Ok("1") {
        return Err("Sign in to configure account credentials".into());
    }
    if hosted() {
        let _lock = FILE_LOCK
            .lock()
            .map_err(|_| "Workspace secret storage is unavailable")?;
        if key.len() > 160 || value.len() > 16384 {
            return Err("Workspace secret is too long".into());
        }
        let mut values = read_sealed()?;
        if value.is_empty() {
            values.remove(key);
        } else {
            values.insert(key.into(), value.into());
        }
        return write_sealed(&values);
    }
    let e = keyring::Entry::new(&service(), key).map_err(|e| e.to_string())?;
    if value.is_empty() {
        match e.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err.to_string()),
        }
    } else {
        e.set_password(value).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chacha20poly1305::aead::KeyInit;
    #[test]
    fn hosted_vault_roundtrip_tamper_and_account_keys() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("vault.enc");
        let a = chacha20poly1305::ChaCha20Poly1305::new((&[7; 32]).into());
        let b = chacha20poly1305::ChaCha20Poly1305::new((&[9; 32]).into());
        let values = std::collections::BTreeMap::from([("synthetic-key".into(), "private-test-value".into())]);
        write_at(&file, &a, &values).unwrap();
        let first = std::fs::read(&file).unwrap();
        assert!(!first.windows(18).any(|w| w == b"private-test-value"));
        assert_eq!(read_at(&file, &a).unwrap(), values);
        assert!(read_at(&file, &b).is_err());
        write_at(&file, &a, &values).unwrap();
        assert_ne!(first, std::fs::read(&file).unwrap());
        let mut corrupt = std::fs::read(&file).unwrap();
        *corrupt.last_mut().unwrap() ^= 1;
        std::fs::write(&file, corrupt).unwrap();
        assert!(read_at(&file, &a).is_err());
    }
}
