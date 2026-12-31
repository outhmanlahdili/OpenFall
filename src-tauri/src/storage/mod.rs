use serde::{Deserialize, Serialize};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use tracing::warn;

static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub const CURRENT_SETTINGS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum VoiceMode {
    #[default]
    Live,
    PushToTalk,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppSettings {
    pub schema_version: u32,
    pub active_provider_id: String,
    pub active_model: String,
    pub fallback_provider_id: Option<String>,
    pub stt_provider_id: String,
    pub voice_mode: VoiceMode,
    pub custom_base_url: Option<String>,
    pub confirm_high_risk: bool,
    pub mouse_speed_percent: u8,
    pub ptt_hotkey: String,
    pub double_esc_window_ms: u64,
    pub max_steps: u32,
    pub blocked_window_keywords: Vec<String>,
}

impl AppSettings {
    /// Clamps numeric settings to safe operational bounds on load and save.
    pub fn clamp_numeric_fields(&mut self) {
        self.mouse_speed_percent = self.mouse_speed_percent.clamp(10, 100);
        self.double_esc_window_ms = self.double_esc_window_ms.clamp(200, 2000);
        self.max_steps = self.max_steps.clamp(1, 200);
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            schema_version: CURRENT_SETTINGS_SCHEMA_VERSION,
            active_provider_id: "gemini-live".into(),
            active_model: "gemini-live-1".into(),
            fallback_provider_id: None,
            stt_provider_id: "groq-whisper".into(),
            voice_mode: VoiceMode::Live,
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
    corrupt_backup_warning: Arc<Mutex<Option<String>>>,
}

impl SettingsStore {
    pub fn new() -> Result<Self, String> {
        let base_dir = dirs::config_dir()
            .ok_or_else(|| "Unable to resolve OS config directory".to_string())?;
        Ok(Self {
            path: base_dir.join("OpenFall").join("settings.json"),
            corrupt_backup_warning: Arc::new(Mutex::new(None)),
        })
    }

    pub fn with_path(path: PathBuf) -> Self {
        Self {
            path,
            corrupt_backup_warning: Arc::new(Mutex::new(None)),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Returns a startup warning if the last `load()` encountered a corrupt
    /// `settings.json`, backed it up to `settings.json.bak`, and reset
    /// `blocked_window_keywords` to defaults.
    pub fn last_corrupt_backup_warning(&self) -> Option<String> {
        self.corrupt_backup_warning
            .lock()
            .ok()
            .and_then(|g| g.clone())
    }

    fn backup_path(&self) -> PathBuf {
        let file_name = self
            .path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("settings.json");
        self.path.with_file_name(format!("{file_name}.bak"))
    }

    pub fn load(&self) -> AppSettings {
        if let Ok(mut w) = self.corrupt_backup_warning.lock() {
            *w = None;
        }
        if !self.path.exists() {
            return AppSettings::default();
        }

        match fs::read_to_string(&self.path) {
            Ok(raw) => match serde_json::from_str::<AppSettings>(raw.trim_start_matches('\u{feff}'))
            {
                Ok(mut settings) => {
                    settings.clamp_numeric_fields();
                    settings
                }
                Err(err) => {
                    let bak_path = self.backup_path();
                    let backup_note = match fs::copy(&self.path, &bak_path) {
                        Ok(_) => format!("Backed up corrupt file to {:?}.", bak_path),
                        Err(copy_err) => {
                            format!("Could not create backup {:?}: {copy_err}.", bak_path)
                        }
                    };
                    let warning = format!(
                        "Settings file {:?} was corrupt ({err}); blocked_window_keywords was reset to defaults. {backup_note}",
                        self.path
                    );
                    warn!("{warning}");
                    if let Ok(mut w) = self.corrupt_backup_warning.lock() {
                        *w = Some(warning);
                    }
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
        let mut normalized = settings.clone();
        normalized.clamp_numeric_fields();

        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| {
                    format!("Failed to create settings directory {:?}: {e}", parent)
                })?;
            }
        }

        let json = serde_json::to_string_pretty(&normalized)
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
            schema_version: CURRENT_SETTINGS_SCHEMA_VERSION,
            active_provider_id: "openrouter-free".into(),
            active_model: "meta-llama/llama-3.2-11b-vision-instruct:free".into(),
            fallback_provider_id: Some("gemini-flash".into()),
            stt_provider_id: "groq-whisper".into(),
            voice_mode: VoiceMode::PushToTalk,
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

        assert_eq!(loaded.schema_version, CURRENT_SETTINGS_SCHEMA_VERSION);
        assert_eq!(loaded.active_provider_id, settings.active_provider_id);
        assert_eq!(loaded.active_model, settings.active_model);
        assert_eq!(loaded.fallback_provider_id, settings.fallback_provider_id);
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
    fn settings_store_corrupt_json_backs_up_and_warns() {
        let path = unique_temp_settings_path("corrupt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let corrupt_contents = "{ not valid json";
        fs::write(&path, corrupt_contents).unwrap();

        let store = SettingsStore::with_path(path.clone());
        let loaded = store.load();
        assert_eq!(loaded.active_provider_id, "gemini-live");
        assert_eq!(loaded.mouse_speed_percent, 70);

        let bak_path = path.with_file_name("settings.json.bak");
        assert!(bak_path.exists(), "expected corrupt backup at {bak_path:?}");
        assert_eq!(fs::read_to_string(&bak_path).unwrap(), corrupt_contents);
        let warning = store
            .last_corrupt_backup_warning()
            .expect("expected startup warning for corrupt settings");
        assert!(warning.contains("blocked_window_keywords"));

        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn settings_store_clamps_numeric_fields_on_load_and_save() {
        let path = unique_temp_settings_path("clamp");
        let store = SettingsStore::with_path(path.clone());
        let extreme = AppSettings {
            mouse_speed_percent: 250,
            double_esc_window_ms: 5,
            max_steps: 9999,
            ..Default::default()
        };
        store.save(&extreme).expect("save should clamp and succeed");
        let loaded = store.load();
        assert_eq!(loaded.mouse_speed_percent, 100);
        assert_eq!(loaded.double_esc_window_ms, 200);
        assert_eq!(loaded.max_steps, 200);

        fs::write(
            &path,
            r#"{"mouse_speed_percent": 0, "double_esc_window_ms": 999999, "max_steps": 0}"#,
        )
        .unwrap();
        let clamped_load = store.load();
        assert_eq!(clamped_load.mouse_speed_percent, 10);
        assert_eq!(clamped_load.double_esc_window_ms, 2000);
        assert_eq!(clamped_load.max_steps, 1);
        assert!(store.last_corrupt_backup_warning().is_none());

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

    #[test]
    fn settings_voice_mode_defaults_to_live_and_roundtrips() {
        let legacy: AppSettings =
            serde_json::from_str(r#"{"active_provider_id":"gemini-live"}"#).unwrap();
        assert_eq!(legacy.voice_mode, VoiceMode::Live);

        let ptt = AppSettings {
            voice_mode: VoiceMode::PushToTalk,
            ..Default::default()
        };
        let encoded = serde_json::to_string(&ptt).unwrap();
        assert!(encoded.contains(r#""voice_mode":"push_to_talk""#));
        let decoded: AppSettings = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded.voice_mode, VoiceMode::PushToTalk);

        let live = AppSettings::default();
        let encoded_live = serde_json::to_string(&live).unwrap();
        assert!(encoded_live.contains(r#""voice_mode":"live""#));
        let decoded_live: AppSettings = serde_json::from_str(&encoded_live).unwrap();
        assert_eq!(decoded_live.voice_mode, VoiceMode::Live);
    }
}
