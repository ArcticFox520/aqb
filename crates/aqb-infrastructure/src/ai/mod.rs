use std::sync::Arc;

use aqb_application::ai::ApiKeyStore;
use async_trait::async_trait;

use crate::secrets::SecretStore;

mod repository;

pub use repository::SqliteAiRepository;

#[derive(Clone)]
pub struct SecretApiKeyStore {
    secrets: Arc<SecretStore>,
}

impl SecretApiKeyStore {
    pub fn new(secrets: Arc<SecretStore>) -> Self {
        Self { secrets }
    }
}

#[async_trait]
impl ApiKeyStore for SecretApiKeyStore {
    async fn encrypt(&self, plaintext: &str) -> Result<String, String> {
        self.secrets
            .encrypt(plaintext)
            .map_err(|_| "API Key 加密失败".to_owned())
    }

    async fn decrypt(&self, ciphertext: &str) -> Result<String, String> {
        self.secrets
            .decrypt(ciphertext)
            .map_err(|_| "API Key 解密失败".to_owned())
    }
}
