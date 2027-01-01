pub mod credentials;
pub mod desktop;
pub mod paths;

pub use credentials::{CredentialStore, EncryptedFileCredentialStore, HybridCredentialStore};
pub use desktop::{
    detect_system_theme_async, pick_directory, pick_export_json_file, pick_export_media_file,
    pick_import_json_file, send_desktop_notification,
};
pub use paths::PlatformPaths;

#[cfg(test)]
mod tests {
    use super::*;
    use rc_vision_core::DeviceCredentials;
    use tempfile::TempDir;
    use uuid::Uuid;

    #[tokio::test]
    async fn encrypted_credential_fallback_roundtrip_and_no_plaintext() {
        let dir = TempDir::new().expect("tempdir");
        let paths = PlatformPaths::from_base_dir(dir.path());
        paths.ensure_dirs().expect("ensure dirs");

        let store = HybridCredentialStore::fallback_only(
            &paths.fallback_vault_path,
            &paths.fallback_key_path,
        );
        let id = Uuid::new_v4();
        let creds = DeviceCredentials::new("operator", "CameraPass!2026");
        store.save_credentials(id, &creds).await.expect("save");

        // Ensure ciphertext file does not contain plaintext password.
        let disk_contents =
            std::fs::read_to_string(&paths.fallback_vault_path).expect("read vault");
        assert!(!disk_contents.contains("CameraPass!2026"));
        assert!(!disk_contents.contains("operator"));

        let loaded = store
            .load_credentials(id)
            .await
            .expect("load")
            .expect("present");
        assert_eq!(loaded.username, "operator");
        assert_eq!(loaded.password.expose(), "CameraPass!2026");

        store.delete_credentials(id).await.expect("delete");
        let after_delete = store.load_credentials(id).await.expect("load after delete");
        assert!(after_delete.is_none());
    }
}
