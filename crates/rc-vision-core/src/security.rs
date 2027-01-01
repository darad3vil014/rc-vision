use serde::{Deserialize, Serialize};
use std::fmt;

/// Wrapper for sensitive secret material (passwords, tokens) that redacts itself
/// in `Debug`/`Display` and zeroes its heap bytes on drop.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct SecretText {
    inner: String,
}

impl SecretText {
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            inner: value.into(),
        }
    }

    pub fn expose(&self) -> &str {
        &self.inner
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}

impl Drop for SecretText {
    fn drop(&mut self) {
        // SAFETY: Overwriting bytes with zeros keeps valid UTF-8 (all ASCII NULs) before freeing.
        unsafe {
            for b in self.inner.as_bytes_mut() {
                std::ptr::write_volatile(b, 0);
            }
        }
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.inner.is_empty() {
            f.write_str("<empty>")
        } else {
            f.write_str("<redacted>")
        }
    }
}

impl fmt::Display for SecretText {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

/// Device credentials held in memory for authentication; never persisted in plaintext config files.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct DeviceCredentials {
    pub username: String,
    pub password: SecretText,
}

impl DeviceCredentials {
    pub fn new(username: impl Into<String>, password: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            password: SecretText::new(password),
        }
    }
}

impl fmt::Debug for DeviceCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeviceCredentials")
            .field("username", &self.username)
            .field("password", &self.password)
            .finish()
    }
}

/// Serializable envelope used ONLY for encrypted OS keyring / AES-GCM storage.
#[derive(Serialize, Deserialize)]
pub struct StoredCredentialPayload {
    pub username: String,
    pub password: String,
}

impl StoredCredentialPayload {
    pub fn from_credentials(creds: &DeviceCredentials) -> Self {
        Self {
            username: creds.username.clone(),
            password: creds.password.expose().to_string(),
        }
    }

    pub fn into_credentials(self) -> DeviceCredentials {
        DeviceCredentials::new(self.username, self.password)
    }
}
