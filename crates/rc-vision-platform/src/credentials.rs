use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::Engine;
use rand::Rng;
use rc_vision_core::{DeviceCredentials, RcError, RcResult, StoredCredentialPayload};
#[cfg(target_os = "linux")]
use secret_service::{EncryptionType, SecretService};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tokio::sync::Mutex;
#[cfg(target_os = "linux")]
use tracing::{debug, warn};
use uuid::Uuid;

#[cfg(target_os = "linux")]
const SERVICE_NAME: &str = "rc-vision";

/// Cross-platform credential storage abstraction.
pub trait CredentialStore: Send + Sync {
    fn save_credentials(
        &self,
        device_id: Uuid,
        creds: &DeviceCredentials,
    ) -> impl std::future::Future<Output = RcResult<()>> + Send;

    fn load_credentials(
        &self,
        device_id: Uuid,
    ) -> impl std::future::Future<Output = RcResult<Option<DeviceCredentials>>> + Send;

    fn delete_credentials(
        &self,
        device_id: Uuid,
    ) -> impl std::future::Future<Output = RcResult<()>> + Send;

    fn backend_name(&self) -> &'static str;
}

/// Encrypted AES-256-GCM local credential vault fallback when OS keyring is unavailable.
pub struct EncryptedFileCredentialStore {
    vault_path: PathBuf,
    key_path: PathBuf,
    lock: Mutex<()>,
}

impl EncryptedFileCredentialStore {
    pub fn new(vault_path: impl Into<PathBuf>, key_path: impl Into<PathBuf>) -> Self {
        Self {
            vault_path: vault_path.into(),
            key_path: key_path.into(),
            lock: Mutex::new(()),
        }
    }

    fn load_or_create_key(&self) -> RcResult<[u8; 32]> {
        if let Some(parent) = self.key_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        if self.key_path.exists() {
            let raw = std::fs::read(&self.key_path)?;
            if raw.len() == 32 {
                let mut key = [0u8; 32];
                key.copy_from_slice(&raw);
                return Ok(key);
            }
            // Derive a normalized 256-bit key if stored encoded.
            let digest = Sha256::digest(&raw);
            let mut key = [0u8; 32];
            key.copy_from_slice(&digest);
            return Ok(key);
        }

        let mut key = [0u8; 32];
        rand::rng().fill_bytes(&mut key);
        std::fs::write(&self.key_path, key)?;
        restrict_file_permissions(&self.key_path)?;
        Ok(key)
    }

    fn read_vault_map(
        &self,
        key_bytes: &[u8; 32],
    ) -> RcResult<HashMap<String, StoredCredentialPayload>> {
        if !self.vault_path.exists() {
            return Ok(HashMap::new());
        }
        let encoded = std::fs::read_to_string(&self.vault_path)?;
        let trimmed = encoded.trim();
        if trimmed.is_empty() {
            return Ok(HashMap::new());
        }

        let blob = base64::engine::general_purpose::STANDARD
            .decode(trimmed)
            .map_err(|e| RcError::CredentialStore(format!("corrupt vault base64: {e}")))?;

        if blob.len() < 12 {
            return Err(RcError::CredentialStore(
                "corrupt encrypted vault header".into(),
            ));
        }

        let (nonce_bytes, ciphertext) = blob.split_at(12);
        let cipher = Aes256Gcm::new(
            &Key::<Aes256Gcm>::try_from(key_bytes.as_slice())
                .map_err(|_| RcError::CredentialStore("invalid key length".into()))?,
        );
        let nonce = Nonce::try_from(nonce_bytes)
            .map_err(|_| RcError::CredentialStore("invalid nonce length".into()))?;
        let plaintext = cipher
            .decrypt(&nonce, ciphertext)
            .map_err(|_| RcError::CredentialStore("failed to decrypt credential vault".into()))?;

        serde_json::from_slice(&plaintext)
            .map_err(|e| RcError::CredentialStore(format!("failed to parse decrypted vault: {e}")))
    }

    fn write_vault_map(
        &self,
        key_bytes: &[u8; 32],
        map: &HashMap<String, StoredCredentialPayload>,
    ) -> RcResult<()> {
        if let Some(parent) = self.vault_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let plaintext = serde_json::to_vec(map)
            .map_err(|e| RcError::CredentialStore(format!("serialize vault error: {e}")))?;

        let mut nonce_bytes = [0u8; 12];
        rand::rng().fill_bytes(&mut nonce_bytes);

        let cipher = Aes256Gcm::new(
            &Key::<Aes256Gcm>::try_from(key_bytes.as_slice())
                .map_err(|_| RcError::CredentialStore("invalid key length".into()))?,
        );
        let nonce = Nonce::try_from(nonce_bytes.as_slice())
            .map_err(|_| RcError::CredentialStore("invalid nonce length".into()))?;
        let ciphertext = cipher
            .encrypt(&nonce, plaintext.as_ref())
            .map_err(|_| RcError::CredentialStore("failed to encrypt credential vault".into()))?;

        let mut blob = Vec::with_capacity(12 + ciphertext.len());
        blob.extend_from_slice(&nonce_bytes);
        blob.extend_from_slice(&ciphertext);

        let b64 = base64::engine::general_purpose::STANDARD.encode(blob);
        std::fs::write(&self.vault_path, b64)?;
        restrict_file_permissions(&self.vault_path)?;
        Ok(())
    }
}

impl CredentialStore for EncryptedFileCredentialStore {
    async fn save_credentials(&self, device_id: Uuid, creds: &DeviceCredentials) -> RcResult<()> {
        let _guard = self.lock.lock().await;
        let key = self.load_or_create_key()?;
        let mut map = self.read_vault_map(&key)?;
        map.insert(
            device_id.to_string(),
            StoredCredentialPayload::from_credentials(creds),
        );
        self.write_vault_map(&key, &map)
    }

    async fn load_credentials(&self, device_id: Uuid) -> RcResult<Option<DeviceCredentials>> {
        let _guard = self.lock.lock().await;
        let key = self.load_or_create_key()?;
        let mut map = self.read_vault_map(&key)?;
        Ok(map
            .remove(&device_id.to_string())
            .map(StoredCredentialPayload::into_credentials))
    }

    async fn delete_credentials(&self, device_id: Uuid) -> RcResult<()> {
        let _guard = self.lock.lock().await;
        let key = self.load_or_create_key()?;
        let mut map = self.read_vault_map(&key)?;
        if map.remove(&device_id.to_string()).is_some() {
            self.write_vault_map(&key, &map)?;
        }
        Ok(())
    }

    fn backend_name(&self) -> &'static str {
        "AES-256-GCM Encrypted Fallback"
    }
}

/// Hybrid credential store: Linux Freedesktop Secret Service first (on Linux), AES-256-GCM encrypted vault fallback.
pub struct HybridCredentialStore {
    fallback: EncryptedFileCredentialStore,
    prefer_secret_service: bool,
}

impl HybridCredentialStore {
    pub fn new(vault_path: impl Into<PathBuf>, key_path: impl Into<PathBuf>) -> Self {
        Self {
            fallback: EncryptedFileCredentialStore::new(vault_path, key_path),
            prefer_secret_service: cfg!(target_os = "linux"),
        }
    }

    pub fn fallback_only(vault_path: impl Into<PathBuf>, key_path: impl Into<PathBuf>) -> Self {
        Self {
            fallback: EncryptedFileCredentialStore::new(vault_path, key_path),
            prefer_secret_service: false,
        }
    }

    #[cfg(target_os = "linux")]
    async fn try_secret_service_save(
        &self,
        device_id: Uuid,
        creds: &DeviceCredentials,
    ) -> RcResult<()> {
        let ss = SecretService::connect(EncryptionType::Dh)
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        let collection = ss
            .get_default_collection()
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        if collection
            .is_locked()
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?
        {
            collection
                .unlock()
                .await
                .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        }
        let payload = serde_json::to_vec(&StoredCredentialPayload::from_credentials(creds))
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        let id_str = device_id.to_string();
        let attrs = HashMap::from([("service", SERVICE_NAME), ("device_id", id_str.as_str())]);
        let label = format!("RC Vision Device {device_id}");
        collection
            .create_item(&label, attrs, &payload, true, "application/json")
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        Ok(())
    }

    #[cfg(target_os = "linux")]
    async fn try_secret_service_load(
        &self,
        device_id: Uuid,
    ) -> RcResult<Option<DeviceCredentials>> {
        let ss = SecretService::connect(EncryptionType::Dh)
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        let collection = ss
            .get_default_collection()
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        let id_str = device_id.to_string();
        let attrs = HashMap::from([("service", SERVICE_NAME), ("device_id", id_str.as_str())]);
        let items = collection
            .search_items(attrs)
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        let Some(item) = items.into_iter().next() else {
            return Ok(None);
        };
        if item
            .is_locked()
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?
        {
            item.unlock()
                .await
                .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        }
        let bytes = item
            .get_secret()
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        let payload: StoredCredentialPayload =
            serde_json::from_slice(&bytes).map_err(|e| RcError::CredentialStore(e.to_string()))?;
        Ok(Some(payload.into_credentials()))
    }

    #[cfg(target_os = "linux")]
    async fn try_secret_service_delete(&self, device_id: Uuid) -> RcResult<()> {
        let ss = SecretService::connect(EncryptionType::Dh)
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        let collection = ss
            .get_default_collection()
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        let id_str = device_id.to_string();
        let attrs = HashMap::from([("service", SERVICE_NAME), ("device_id", id_str.as_str())]);
        let items = collection
            .search_items(attrs)
            .await
            .map_err(|e| RcError::CredentialStore(e.to_string()))?;
        for item in items {
            let _ = item.delete().await;
        }
        Ok(())
    }
}

impl CredentialStore for HybridCredentialStore {
    async fn save_credentials(&self, device_id: Uuid, creds: &DeviceCredentials) -> RcResult<()> {
        #[cfg(target_os = "linux")]
        if self.prefer_secret_service {
            match self.try_secret_service_save(device_id, creds).await {
                Ok(()) => {
                    debug!(%device_id, "saved device credentials in Linux Secret Service");
                    return Ok(());
                }
                Err(err) => {
                    warn!(%device_id, error = %err, "Secret Service unavailable, using encrypted vault fallback");
                }
            }
        }
        self.fallback.save_credentials(device_id, creds).await
    }

    async fn load_credentials(&self, device_id: Uuid) -> RcResult<Option<DeviceCredentials>> {
        #[cfg(target_os = "linux")]
        if self.prefer_secret_service {
            match self.try_secret_service_load(device_id).await {
                Ok(Some(creds)) => return Ok(Some(creds)),
                Ok(None) => {}
                Err(err) => {
                    debug!(%device_id, error = %err, "Secret Service lookup failed, checking encrypted vault fallback");
                }
            }
        }
        self.fallback.load_credentials(device_id).await
    }

    async fn delete_credentials(&self, device_id: Uuid) -> RcResult<()> {
        #[cfg(target_os = "linux")]
        if self.prefer_secret_service {
            let _ = self.try_secret_service_delete(device_id).await;
        }
        self.fallback.delete_credentials(device_id).await
    }

    fn backend_name(&self) -> &'static str {
        if self.prefer_secret_service {
            "Linux Secret Service (+ AES-256-GCM Fallback)"
        } else {
            "AES-256-GCM Encrypted Vault"
        }
    }
}

#[cfg(unix)]
fn restrict_file_permissions(path: &Path) -> RcResult<()> {
    use std::os::unix::fs::PermissionsExt;
    let perms = std::fs::Permissions::from_mode(0o600);
    std::fs::set_permissions(path, perms)?;
    Ok(())
}

#[cfg(not(unix))]
fn restrict_file_permissions(_path: &Path) -> RcResult<()> {
    Ok(())
}
