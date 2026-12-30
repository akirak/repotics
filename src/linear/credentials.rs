//! Encrypted storage for the Linear connection, with the data key held in the OS keychain.

use std::{
    fmt,
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use base64::Engine as _;
use chacha20poly1305::{
    Key, XChaCha20Poly1305, XNonce,
    aead::{Aead, KeyInit},
};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};

use super::LinearError;
use crate::project::data_dir;

const KEYRING_SERVICE: &str = "repotics";
const KEYRING_ACCOUNT: &str = "linear-credentials-key";
const MAGIC: &[u8; 4] = b"RLC1";
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;

const BASE64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// The stored authorization to one Linear workspace.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinearCredentials {
    pub workspace_id: String,
    pub workspace_name: String,
    pub viewer_id: String,
    pub viewer_name: String,
    pub access_token: String,
    pub refresh_token: String,
    /// Unix seconds when the access token expires.
    pub expires_at: u64,
}

impl LinearCredentials {
    pub fn new(
        workspace_id: String,
        workspace_name: String,
        viewer_id: String,
        viewer_name: String,
        access_token: String,
        refresh_token: String,
        expires_in: u64,
    ) -> Self {
        Self {
            workspace_id,
            workspace_name,
            viewer_id,
            viewer_name,
            access_token,
            refresh_token,
            expires_at: unix_now().saturating_add(expires_in),
        }
    }

    pub fn with_tokens(
        &self,
        access_token: String,
        refresh_token: String,
        expires_in: u64,
    ) -> Self {
        let mut updated = self.clone();
        updated.access_token = access_token;
        updated.refresh_token = refresh_token;
        updated.expires_at = unix_now().saturating_add(expires_in);
        updated
    }

    /// Whether these credentials are the same authorization or a later token rotation.
    pub fn supersedes(&self, current: &LinearCredentials) -> bool {
        self.refresh_token == current.refresh_token || self.expires_at >= current.expires_at
    }
}

impl fmt::Debug for LinearCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LinearCredentials")
            .field("workspace_id", &self.workspace_id)
            .field("workspace_name", &self.workspace_name)
            .field("viewer_id", &self.viewer_id)
            .field("viewer_name", &self.viewer_name)
            .field("access_token", &"<redacted>")
            .field("refresh_token", &"<redacted>")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or_default()
}

fn credentials_path() -> Option<PathBuf> {
    data_dir().map(|dir| dir.join("repotics").join("linear").join("credentials.enc"))
}

/// Loads stored credentials, if any.
///
/// A missing file is `Ok(None)`. A file that cannot be unlocked or decrypted returns
/// an error and is left in place rather than silently deleted.
pub fn load() -> Result<Option<LinearCredentials>, LinearError> {
    let Some(path) = credentials_path() else {
        return Ok(None);
    };
    load_from(&path)
}

fn load_from(path: &Path) -> Result<Option<LinearCredentials>, LinearError> {
    let bytes = match fs::read(path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(LinearError::Other(format!(
                "Could not read Linear credentials at {}: {error}",
                path.display()
            )));
        }
    };
    let key = get_key()?;
    let plaintext = decrypt(&key, &bytes)?;
    let credentials: LinearCredentials = serde_json::from_slice(&plaintext)
        .map_err(|error| LinearError::Other(format!("Linear credentials are invalid: {error}")))?;
    Ok(Some(credentials))
}

/// Encrypts and saves `credentials`, replacing any previous file atomically.
pub fn save(credentials: &LinearCredentials) -> Result<(), LinearError> {
    let Some(path) = credentials_path() else {
        return Err(LinearError::Other(
            "No XDG data directory is available for Linear credentials.".to_string(),
        ));
    };
    let key = get_or_create_key()?;
    save_to(&path, &key, credentials)
}

fn save_to(
    path: &Path,
    key: &[u8; KEY_LEN],
    credentials: &LinearCredentials,
) -> Result<(), LinearError> {
    let plaintext = serde_json::to_vec(credentials).map_err(|error| {
        LinearError::Other(format!("Could not serialize Linear credentials: {error}"))
    })?;
    let encrypted = encrypt(key, &plaintext)?;
    if let Some(parent) = path.parent() {
        let mut builder = fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt as _;
            builder.mode(0o700);
        }
        builder.create(parent).map_err(|error| {
            LinearError::Other(format!(
                "Could not create Linear credential directory {}: {error}",
                parent.display()
            ))
        })?;
        set_private_directory(parent);
    }
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    let temp = path.with_file_name(format!(".credentials-{}-{nanos}.tmp", std::process::id()));
    let result = (|| -> std::io::Result<()> {
        let mut options = OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt as _;
            options.mode(0o600);
        }
        let mut file = options.open(&temp)?;
        set_private_file(&temp);
        file.write_all(&encrypted)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, path)?;
        set_private_file(path);
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result.map_err(|error| {
        LinearError::Other(format!(
            "Could not write Linear credentials at {}: {error}",
            path.display()
        ))
    })
}

/// Deletes stored credentials from disk and removes the key from the OS keychain.
pub fn delete() -> Result<(), LinearError> {
    let Some(path) = credentials_path() else {
        return Ok(());
    };
    let file_result = match fs::remove_file(&path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(LinearError::Other(format!(
            "Could not delete Linear credentials at {}: {error}",
            path.display()
        ))),
    };
    if let Ok(entry) = keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT) {
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(error) => log::warn!("Could not remove Linear key from OS keychain: {error}"),
        }
    }
    file_result
}

fn get_key() -> Result<[u8; KEY_LEN], LinearError> {
    let entry = keyring_entry()?;
    let encoded = entry.get_password().map_err(|error| match error {
        keyring::Error::NoEntry => LinearError::Other(
            "The Linear credential key is missing from the OS keychain. Sign in again.".to_string(),
        ),
        other => LinearError::Other(format!("Could not access the OS keychain: {other}")),
    })?;
    decode_key(&encoded)
}

fn get_or_create_key() -> Result<[u8; KEY_LEN], LinearError> {
    let entry = keyring_entry()?;
    match entry.get_password() {
        Ok(encoded) => decode_key(&encoded),
        Err(keyring::Error::NoEntry) => {
            let key = random_key();
            let encoded = BASE64.encode(key);
            entry.set_password(&encoded).map_err(|error| {
                LinearError::Other(format!(
                    "Could not store the Linear credential key in the OS keychain: {error}"
                ))
            })?;
            Ok(key)
        }
        Err(error) => Err(LinearError::Other(format!(
            "Could not access the OS keychain: {error}"
        ))),
    }
}

fn keyring_entry() -> Result<keyring::Entry, LinearError> {
    keyring::Entry::new(KEYRING_SERVICE, KEYRING_ACCOUNT)
        .map_err(|error| LinearError::Other(format!("Could not access the OS keychain: {error}")))
}

fn random_key() -> [u8; KEY_LEN] {
    let mut key = [0u8; KEY_LEN];
    OsRng.fill_bytes(&mut key);
    key
}

fn decode_key(encoded: &str) -> Result<[u8; KEY_LEN], LinearError> {
    let bytes = BASE64.decode(encoded.trim()).map_err(|error| {
        LinearError::Other(format!(
            "The OS keychain holds an invalid Linear key: {error}"
        ))
    })?;
    bytes.try_into().map_err(|_| {
        LinearError::Other("The OS keychain holds a Linear key of the wrong length.".to_string())
    })
}

fn encrypt(key: &[u8; KEY_LEN], plaintext: &[u8]) -> Result<Vec<u8>, LinearError> {
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    let mut nonce = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce);
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce), plaintext)
        .map_err(|_| LinearError::Other("Could not encrypt Linear credentials.".to_string()))?;
    let mut output = Vec::with_capacity(MAGIC.len() + NONCE_LEN + ciphertext.len());
    output.extend_from_slice(MAGIC);
    output.extend_from_slice(&nonce);
    output.extend_from_slice(&ciphertext);
    Ok(output)
}

fn decrypt(key: &[u8; KEY_LEN], bytes: &[u8]) -> Result<Vec<u8>, LinearError> {
    if bytes.len() < MAGIC.len() + NONCE_LEN || &bytes[..MAGIC.len()] != MAGIC {
        return Err(LinearError::Other(
            "Linear credentials are unreadable. Sign in again.".to_string(),
        ));
    }
    let nonce = &bytes[MAGIC.len()..MAGIC.len() + NONCE_LEN];
    let ciphertext = &bytes[MAGIC.len() + NONCE_LEN..];
    let cipher = XChaCha20Poly1305::new(Key::from_slice(key));
    cipher
        .decrypt(XNonce::from_slice(nonce), ciphertext)
        .map_err(|_| {
            LinearError::Other("Could not decrypt Linear credentials. Sign in again.".to_string())
        })
}

#[cfg(unix)]
fn set_private_file(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn set_private_file(_path: &Path) {}

#[cfg(unix)]
fn set_private_directory(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o700));
}

#[cfg(not(unix))]
fn set_private_directory(_path: &Path) {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_file(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default();
        std::env::temp_dir().join(format!(
            "repotics-linear-cred-{name}-{}-{nanos}.enc",
            std::process::id()
        ))
    }

    #[test]
    fn encrypt_round_trip_and_tamper_detection() {
        let key = [7u8; 32];
        let plaintext = b"{\"token\":\"secret\"}";
        let encrypted = encrypt(&key, plaintext).unwrap();
        assert_ne!(&encrypted[4 + NONCE_LEN..], plaintext);
        assert_eq!(decrypt(&key, &encrypted).unwrap(), plaintext);

        let mut tampered = encrypted.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(decrypt(&key, &tampered).is_err());
        assert!(decrypt(&[8u8; 32], &encrypted).is_err());
    }

    #[test]
    fn encrypted_file_round_trip_is_private() {
        let path = temp_file("roundtrip");
        let key = [9u8; 32];
        let credentials = LinearCredentials::new(
            "ws".into(),
            "Workspace".into(),
            "u".into(),
            "User".into(),
            "access".into(),
            "refresh".into(),
            60,
        );
        save_to(&path, &key, &credentials).unwrap();
        let bytes = fs::read(&path).unwrap();
        assert!(bytes.starts_with(MAGIC));
        assert!(!bytes.windows(6).any(|window| window == b"access"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let decrypted = decrypt(&key, &bytes).unwrap();
        let loaded: LinearCredentials = serde_json::from_slice(&decrypted).unwrap();
        assert_eq!(loaded.workspace_id, "ws");
        assert_eq!(loaded.viewer_id, "u");
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn newer_rotation_supersedes_but_a_stale_clone_does_not() {
        let old = LinearCredentials {
            workspace_id: "ws".into(),
            workspace_name: "Workspace".into(),
            viewer_id: "u".into(),
            viewer_name: "User".into(),
            access_token: "access-old".into(),
            refresh_token: "refresh-old".into(),
            expires_at: 1_000,
        };
        let mut newer = old.clone();
        newer.access_token = "access-new".into();
        newer.refresh_token = "refresh-new".into();
        newer.expires_at = 2_000;
        assert!(newer.supersedes(&old));
        assert!(!old.supersedes(&newer));
        assert!(old.supersedes(&old));
    }

    #[test]
    fn debug_output_redacts_tokens() {
        let credentials = LinearCredentials::new(
            "ws".into(),
            "Workspace".into(),
            "u".into(),
            "User".into(),
            "access-secret".into(),
            "refresh-secret".into(),
            60,
        );
        let rendered = format!("{credentials:?}");
        assert!(!rendered.contains("access-secret"));
        assert!(!rendered.contains("refresh-secret"));
    }
}
