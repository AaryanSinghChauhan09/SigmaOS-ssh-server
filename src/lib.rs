//! SigmaOS SSH server configuration manager.

#![forbid(unsafe_code)]

pub mod tunnel;

pub use tunnel::{ForwardKind, Tunnel, TunnelError, TunnelManager};

use std::collections::BTreeMap;
use std::fmt;

#[derive(Debug)]
pub enum SshError {
    InvalidKey(String),
}
impl fmt::Display for SshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidKey(e) => write!(f, "invalid key: {e}"),
        }
    }
}
impl std::error::Error for SshError {}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SshKey {
    pub id: String,
    pub key_type: String,
    pub public_key: String,
    pub user: String,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SshConfig {
    pub enabled: bool,
    pub port: u16,
    pub keys: BTreeMap<String, SshKey>,
}

impl SshConfig {
    pub fn new() -> Self {
        Self {
            enabled: true,
            port: 22,
            keys: BTreeMap::new(),
        }
    }
    pub fn add_key(&mut self, key: SshKey) -> Result<(), SshError> {
        if key.public_key.is_empty() {
            return Err(SshError::InvalidKey("public key empty".into()));
        }
        self.keys.insert(key.id.clone(), key);
        Ok(())
    }
    pub fn list_keys(&self) -> Vec<&SshKey> {
        self.keys.values().collect()
    }
    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
    pub fn from_json(s: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(s)
    }
}

impl Default for SshConfig {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn test_add_key() {
        let mut cfg = SshConfig::new();
        cfg.add_key(SshKey {
            id: "1".to_string(),
            key_type: "ssh-rsa".to_string(),
            public_key: "AAAAB3NzaC1yc2E...".to_string(),
            user: "sigmaos".to_string(),
        })
        .unwrap();
        assert_eq!(cfg.list_keys().len(), 1);
    }
}
