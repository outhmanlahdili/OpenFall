use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use tracing::warn;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub active_provider_id: String,
    pub active_model: String,
    pub stt_provider_id: String,
    pub custom_base_url: Option<String>,
    pub confirm_high_risk: bool,
    pub mouse_speed_percent: u8,
    pub ptt_hotkey: String,
    pub double_esc_window_ms: u64,
    pub max_steps: u32,
    pub blocked_window_keywords: Vec<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            active_provider_id: "gemini-live".into(),
            active_model: "gemini-live-1".into(),
            stt_provider_id: "groq-whisper".into(),
            custom_base_url: None,
            confirm_high_risk: true,
            mouse_speed_percent: 70,
            ptt_hotkey: "Ctrl+Space".into(),
            double_esc_window_ms: 500,
            max_steps: 25,
            blocked_window_keywords: Vec::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct SettingsStore {
    path: PathBuf,
}

impl SettingsStore {
    pub fn new() -> Result<Self, String> {
        let base_dir = dirs::config_dir()
            .ok_or_else(|| "Unable to resolve OS config directory".to_string())?;
        Ok(Self {
            path: base_dir.join("OpenFall").join("settings.json"),
        })
    }

    pub fn with_path(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> AppSettings {
        if !self.path.exists() {
            return AppSettings::default();
        }

        match fs::read_to_string(&self.path) {
            Ok(raw) => match serde_json::from_str::<AppSettings>(raw.trim_start_matches('\u{feff}'))
            {
                Ok(settings) => settings,
                Err(err) => {
                    warn!("Failed to parse settings JSON at {:?}: {err}; using defaults", self.path);
                    AppSettings::default()
                }
            },
            Err(err) => {
                warn!("Failed to read settings file at {:?}: {err}; using defaults", self.path);
                AppSettings::default()
            }
        }
    }

    pub fn save(&self, settings: &AppSettings) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create settings directory {:?}: {e}", parent)
                })?;
            }
        }

        let json = serde_json::to_string_pretty(settings)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;

        let tmp_path = self.unique_tmp_path();
        let write_result = (|| -> std::io::Result<()> {
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&tmp_path)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
            Ok(())
        })();

        if let Err(err) = write_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "Failed to write temporary settings file {:?}: {err}",
                tmp_path
            ));
        }

        if let Err(err) = fs::rename(&tmp_path, &self.path) {
            let _ = fs::remove_file(&tmp_path);
            return Err(format!(
                "Failed to replace settings file {:?}: {err}",
                self.path
            ));
        }

        Ok(())
    }

    fn unique_tmp_path(&self) -> PathBuf {
        let seq = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let pid = std::process::id();
        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("settings.json");
        self.path.with_file_name(format!(".{file_name}.{pid}.{seq}.tmp"))
    }
}

pub struct KeyVault;

impl KeyVault {
    pub const SERVICE_NAME: &str = "org.openfall.desktop";
    const MAX_PROVIDER_ID_LEN: usize = 128;

    fn validate_provider_id(provider_id: &str) -> Result<&str, String> {
        let trimmed = provider_id.trim();
        if trimmed.is_empty() {
            return Err("provider_id must not be empty".to_string());
        }
        if trimmed.len() > Self::MAX_PROVIDER_ID_LEN || trimmed.chars().any(char::is_control) {
            return Err("provider_id contains invalid characters or exceeds length limit".to_string());
        }
        Ok(trimmed)
    }

    fn validate_api_key(api_key: &str) -> Result<&str, String> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return Err("API key must not be empty (use delete_key to remove it)".to_string());
        }
        if trimmed.chars().any(char::is_control) {
            return Err("API key must not contain control characters or newlines".to_string());
        }
        Ok(trimmed)
    }

    fn entry(provider_id: &str) -> Result<keyring::Entry, String> {
        let trimmed = Self::validate_provider_id(provider_id)?;
        keyring::Entry::new(Self::SERVICE_NAME, trimmed)
            .map_err(|e| format!("Failed to initialize keyring entry for '{trimmed}': {e}"))
    }

    pub fn set_key(provider_id: &str, api_key: &str) -> Result<(), String> {
        let trimmed_key = Self::validate_api_key(api_key)?;
        let entry = Self::entry(provider_id)?;
        entry
            .set_password(trimmed_key)
            .map_err(|e| format!("Failed to store API key for '{}': {e}", provider_id.trim()))
    }

    pub fn get_key(provider_id: &str) -> Result<Option<String>, String> {
        let entry = Self::entry(provider_id)?;
        match entry.get_password() {
            Ok(secret) => {
                let trimmed = secret.trim();
                if trimmed.is_empty() {
                    Ok(None)
                } else {
                    Ok(Some(trimmed.to_string()))
                }
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(format!(
                "Failed to retrieve API key for '{}': {err}",
                provider_id.trim()
            )),
        }
    }

    pub fn delete_key(provider_id: &str) -> Result<(), String> {
        let entry = Self::entry(provider_id)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(format!(
                "Failed to delete API key for '{}': {err}",
                provider_id.trim()
            )),
        }
    }

    pub fn has_key(provider_id: &str) -> Result<bool, String> {
        Ok(Self::get_key(provider_id)?
            .map(|k| !k.trim().is_empty())
            .unwrap_or(false))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_temp_settings_path(test_name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        std::env::temp_dir()
            .join(format!("openfall_storage_test_{test_name}_{nanos}"))
            .join("settings.json")
    }

    #[test]
    fn settings_store_roundtrip_temp_file() {
        let path = unique_temp_settings_path("roundtrip");
        let store = SettingsStore::with_path(path.clone());

        let settings = AppSettings {
            active_provider_id: "openrouter-free".into(),
            active_model: "meta-llama/llama-3.2-11b-vision-instruct:free".into(),
            stt_provider_id: "groq-whisper".into(),
            custom_base_url: Some("https://example.local/v1".into()),
            confirm_high_risk: false,
            mouse_speed_percent: 45,
            ptt_hotkey: "Alt+Space".into(),
            double_esc_window_ms: 650,
            max_steps: 40,
            blocked_window_keywords: vec!["KeePass".into(), "Bitwarden".into()],
        };

        store.save(&settings).expect("save should succeed");
        let loaded = store.load();

        assert_eq!(loaded.active_provider_id, settings.active_provider_id);
        assert_eq!(loaded.active_model, settings.active_model);
        assert_eq!(loaded.stt_provider_id, settings.stt_provider_id);
        assert_eq!(loaded.custom_base_url, settings.custom_base_url);
        assert_eq!(loaded.confirm_high_risk, settings.confirm_high_risk);
        assert_eq!(loaded.mouse_speed_percent, settings.mouse_speed_percent);
        assert_eq!(loaded.ptt_hotkey, settings.ptt_hotkey);
        assert_eq!(loaded.double_esc_window_ms, settings.double_esc_window_ms);
        assert_eq!(loaded.max_steps, settings.max_steps);
        assert_eq!(loaded.blocked_window_keywords, settings.blocked_window_keywords);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn settings_store_missing_file_returns_defaults() {
        let path = unique_temp_settings_path("missing");
        let store = SettingsStore::with_path(path);
        let loaded = store.load();
        assert_eq!(loaded.active_provider_id, "gemini-live");
        assert_eq!(loaded.max_steps, 25);
        assert!(loaded.custom_base_url.is_none());
        assert!(loaded.blocked_window_keywords.is_empty());
    }

    #[test]
    fn settings_store_partial_json_fills_defaults() {
        let path = unique_temp_settings_path("partial");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, r#"{"active_provider_id": "ollama-local"}"#).unwrap();

        let store = SettingsStore::with_path(path.clone());
        let loaded = store.load();
        assert_eq!(loaded.active_provider_id, "ollama-local");
        assert_eq!(loaded.active_model, "gemini-live-1");
        assert_eq!(loaded.max_steps, 25);
        assert!(loaded.confirm_high_risk);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn settings_store_corrupt_json_returns_defaults() {
        let path = unique_temp_settings_path("corrupt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ not valid json").unwrap();

        let store = SettingsStore::with_path(path.clone());
        let loaded = store.load();
        assert_eq!(loaded.active_provider_id, "gemini-live");
        assert_eq!(loaded.mouse_speed_percent, 70);

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn settings_store_loads_utf8_bom_json() {
        let path = unique_temp_settings_path("bom");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "\u{feff}{\"active_provider_id\": \"gemini-native\"}").unwrap();

        let store = SettingsStore::with_path(path.clone());
        let loaded = store.load();
        assert_eq!(loaded.active_provider_id, "gemini-native");

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn settings_store_concurrent_saves_leave_valid_json_and_no_tmp_files() {
        let path = unique_temp_settings_path("concurrent");
        let store = SettingsStore::with_path(path.clone());
        let dir = path.parent().unwrap().to_path_buf();

        std::thread::scope(|s| {
            for i in 0..4u32 {
                let st = store.clone();
                s.spawn(move || {
                    let cfg = AppSettings {
                        max_steps: 10 + i,
                        ..Default::default()
                    };
                    let _ = st.save(&cfg);
                });
            }
        });

        let loaded = store.load();
        assert!((10..=13).contains(&loaded.max_steps));
        let leftovers: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "leftover tmp files: {leftovers:?}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn key_vault_validates_provider_id_and_api_key_without_leaking() {
        assert!(KeyVault::validate_provider_id("  ").is_err());
        assert!(KeyVault::validate_provider_id("bad\0id").is_err());
        assert!(KeyVault::validate_provider_id(&"a".repeat(129)).is_err());
        assert_eq!(KeyVault::validate_provider_id(" gemini-live ").unwrap(), "gemini-live");

        assert!(KeyVault::validate_api_key("   ").is_err());
        assert!(KeyVault::validate_api_key("sk-abc\ndef").is_err());
        assert!(KeyVault::validate_api_key("sk-abc\0def").is_err());
        assert_eq!(KeyVault::validate_api_key("  sk-test-key \n").unwrap(), "sk-test-key");
    }
}
