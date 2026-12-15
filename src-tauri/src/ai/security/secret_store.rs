//! API 密钥安全存储抽象。
//!
//! 优先级：桌面平台 System Keychain（Windows Credential Manager / macOS Keychain /
//! Linux kernel keyring via keyring crate）。Android/iOS 及系统密钥环不可用的环境回退到
//! 应用私有目录中权限受限（Unix 0600）的密钥文件，不写入 localStorage、SQLite 设置表或日志。
//! 返回给前端的设置只暴露 `hasKey` 与后端类型，绝不返回明文密钥。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use super::super::types::AiResult;

const SERVICE: &str = "com.coolapk.oc.ai";
const SECRETS_FILE: &str = "ai-secrets.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecretStatus {
    pub backend: String,
    pub provider_key_set: bool,
    pub embedding_key_set: bool,
}

pub struct SecretStore {
    dir: PathBuf,
    fallback: Mutex<BTreeMap<String, String>>,
}

impl SecretStore {
    pub fn new(dir: &Path) -> Self {
        let mut store = Self { dir: dir.to_path_buf(), fallback: Mutex::new(BTreeMap::new()) };
        if let Ok(map) = load_fallback(&dir.join(SECRETS_FILE)) {
            if let Ok(mut guard) = store.fallback.lock() {
                *guard = map;
            }
        }
        store
    }

    pub fn backend(&self) -> &'static str {
        system_keychain_available()
    }

    pub fn get(&self, key: &str) -> Option<String> {
        if system_keychain_available() == "system-keychain" {
            if let Ok(value) = keychain_get(key) {
                if !value.is_empty() {
                    return Some(value);
                }
            }
        }
        self.fallback.lock().ok().and_then(|map| map.get(key).cloned()).filter(|v| !v.is_empty())
    }

    pub fn set(&self, key: &str, value: &str) -> AiResult<()> {
        let value = value.trim();
        if value.is_empty() {
            return self.delete(key);
        }
        let mut keychain_ok = false;
        if system_keychain_available() == "system-keychain" {
            keychain_ok = keychain_set(key, value).is_ok();
        }
        if !keychain_ok {
            let mut map = self.fallback.lock().map_err(|_| "密钥存储锁异常".to_string())?;
            map.insert(key.to_string(), value.to_string());
            save_fallback(&self.dir.join(SECRETS_FILE), &map)?;
        }
        // 切换到系统密钥环后清掉旧回退文件中的同名值，避免同时保留两份。
        if keychain_ok {
            if let Ok(mut map) = self.fallback.lock() {
                if map.remove(key).is_some() {
                    let _ = save_fallback(&self.dir.join(SECRETS_FILE), &map);
                }
            }
        }
        Ok(())
    }

    pub fn delete(&self, key: &str) -> AiResult<()> {
        if system_keychain_available() == "system-keychain" {
            let _ = keychain_delete(key);
        }
        let mut map = self.fallback.lock().map_err(|_| "密钥存储锁异常".to_string())?;
        if map.remove(key).is_some() {
            save_fallback(&self.dir.join(SECRETS_FILE), &map)?;
        }
        Ok(())
    }

    pub fn status(&self) -> SecretStatus {
        SecretStatus {
            backend: self.backend().to_string(),
            provider_key_set: self.get("provider_api_key").is_some(),
            embedding_key_set: self.get("embedding_api_key").is_some(),
        }
    }
}

fn load_fallback(path: &Path) -> AiResult<BTreeMap<String, String>> {
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let text = std::fs::read_to_string(path).map_err(|_| "无法读取本地密钥文件".to_string())?;
    serde_json::from_str(&text).map_err(|_| "本地密钥文件格式无效".to_string())
}

fn save_fallback(path: &Path, map: &BTreeMap<String, String>) -> AiResult<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|_| "无法创建密钥目录".to_string())?;
    }
    let text = serde_json::to_string(map).map_err(|_| "无法序列化密钥".to_string())?;
    std::fs::write(path, text).map_err(|_| "无法写入本地密钥文件".to_string())?;
    set_private_permissions(path);
    Ok(())
}

#[cfg(unix)]
fn set_private_permissions(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
}

#[cfg(not(unix))]
fn set_private_permissions(_path: &Path) {
    // Windows/Android/iOS 应用私有目录本身受系统沙箱保护。
}

#[cfg(all(feature = "native", any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn system_keychain_available() -> &'static str {
    "system-keychain"
}

#[cfg(not(all(feature = "native", any(target_os = "linux", target_os = "macos", target_os = "windows"))))]
fn system_keychain_available() -> &'static str {
    "protected-file"
}

#[cfg(all(feature = "native", any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn keychain_get(key: &str) -> Result<String, String> {
    let entry = keyring::Entry::new(SERVICE, key).map_err(|_| "无法访问系统密钥环".to_string())?;
    entry.get_password().map_err(|_| "系统密钥环中没有该凭据".to_string())
}

#[cfg(all(feature = "native", any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn keychain_set(key: &str, value: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(SERVICE, key).map_err(|_| "无法访问系统密钥环".to_string())?;
    entry.set_password(value).map_err(|_| "无法写入系统密钥环".to_string())
}

#[cfg(all(feature = "native", any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn keychain_delete(key: &str) -> Result<(), String> {
    let entry = keyring::Entry::new(SERVICE, key).map_err(|_| "无法访问系统密钥环".to_string())?;
    entry.delete_credential().map_err(|_| "无法删除系统密钥环凭据".to_string())
}

#[cfg(not(all(feature = "native", any(target_os = "linux", target_os = "macos", target_os = "windows"))))]
fn keychain_get(_key: &str) -> Result<String, String> { Err("当前平台使用受保护文件存储".into()) }
#[cfg(not(all(feature = "native", any(target_os = "linux", target_os = "macos", target_os = "windows"))))]
fn keychain_set(_key: &str, _value: &str) -> Result<(), String> { Err("当前平台使用受保护文件存储".into()) }
#[cfg(not(all(feature = "native", any(target_os = "linux", target_os = "macos", target_os = "windows"))))]
fn keychain_delete(_key: &str) -> Result<(), String> { Err("当前平台使用受保护文件存储".into()) }

/// 日志/错误信息脱敏：移除常见的 Bearer token、api key 以及调用方传入的密钥值。
pub fn redact_secrets(input: &str, known_secrets: &[Option<String>]) -> String {
    let mut out = input.to_string();
    for secret in known_secrets.iter().flatten() {
        let secret = secret.trim();
        if secret.len() >= 6 {
            out = out.replace(secret, "[REDACTED]");
        }
    }
    let mut result = String::with_capacity(out.len());
    for (idx, line) in out.lines().enumerate() {
        if idx > 0 { result.push('\n'); }
        let lower = line.to_ascii_lowercase();
        if lower.contains("authorization:") || lower.contains("x-api-key:") {
            result.push_str("[REDACTED_HEADER]");
        } else {
            let mut cleaned = line.to_string();
            for marker in ["Bearer ", "bearer "] {
                let mut search_from = 0usize;
                while let Some(rel) = cleaned[search_from..].find(marker) {
                    let pos = search_from + rel;
                    let token_start = pos + marker.len();
                    let token_end = cleaned[token_start..]
                        .find(|c: char| c.is_whitespace() || c == '"' || c == '\'' || c == ',')
                        .map(|offset| token_start + offset)
                        .unwrap_or(cleaned.len());
                    let token = cleaned[token_start..token_end].to_string();
                    if token.len() >= 8 && token != "[REDACTED]" {
                        cleaned.replace_range(token_start..token_end, "[REDACTED]");
                        search_from = token_start + "[REDACTED]".len();
                    } else {
                        search_from = token_end.max(token_start);
                    }
                    if search_from >= cleaned.len() { break; }
                }
            }
            result.push_str(&cleaned);
        }
    }
    result
}
