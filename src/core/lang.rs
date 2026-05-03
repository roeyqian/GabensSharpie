use std::fs;
use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LanguagePack {
    pub language_label: String,
    pub search_placeholder: String,
    pub label_logs: String,
    pub label_id: String,
    pub label_name: String,
    pub label_sort_as: String,
    pub label_developer: String,
    pub label_publisher: String,
    pub label_original_date: String,
    pub label_steam_date: String,
    pub button_save: String,
    pub button_reload: String,
    pub button_save_local: String,
    pub button_load_local: String,
    pub button_undo: String,
    pub button_lang_zh: String,
    pub button_lang_en: String,
    pub filter_all: String,
    pub filter_program: String,
    pub filter_dlc: String,
    pub status_ready: String,
    pub status_saved: String,
    pub status_saved_local: String,
    pub status_loaded_local: String,
    pub status_reloaded: String,
    pub status_switched: String,
    pub status_category_changed_prefix: String,
    pub status_in_memory_updated: String,
    pub status_live_update_failed_prefix: String,
    pub status_undo_completed: String,
    pub status_undo_failed_prefix: String,
    pub status_save_failed_prefix: String,
    pub status_reload_failed_prefix: String,
    pub status_save_local_failed_prefix: String,
    pub status_load_local_failed_prefix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LanguageCatalog {
    pub en: LanguagePack,
    pub zh: LanguagePack,
}

impl LanguageCatalog {
    pub fn pack_for(&self, code: &str) -> LanguagePack {
        if normalize_language_code(code) == "zh" {
            self.zh.clone()
        } else {
            self.en.clone()
        }
    }
}

pub fn detect_default_language() -> String {
    let locale = sys_locale::get_locale()
        .or_else(|| std::env::var("LC_ALL").ok())
        .or_else(|| std::env::var("LANG").ok())
        .or_else(|| std::env::var("LANGUAGE").ok())
        .unwrap_or_else(|| "en".to_string())
        .to_lowercase();

    if locale.starts_with("zh") || locale.contains("chinese") {
        "zh".to_string()
    } else {
        "en".to_string()
    }
}

pub fn normalize_language_code(code: &str) -> &'static str {
    if code.trim().to_lowercase().starts_with("zh") {
        "zh"
    } else {
        "en"
    }
}

pub fn load_or_init_language_catalog() -> Result<LanguageCatalog> {
    let path = language_file_path();
    let asset_defaults = load_language_catalog_from_assets()?;

    if path.is_file() {
        match fs::read_to_string(&path)
            .with_context(|| format!("failed reading {}", path.display()))
            .and_then(|raw| toml::from_str::<LanguageCatalog>(&raw).context("invalid lang.toml format"))
        {
            Ok(catalog) => return Ok(catalog),
            Err(_) => {
                write_language_catalog(&path, &asset_defaults)?;
                return Ok(asset_defaults);
            }
        }
    }

    write_language_catalog(&path, &asset_defaults)?;
    Ok(asset_defaults)
}

fn write_language_catalog(path: &PathBuf, catalog: &LanguageCatalog) -> Result<()> {
    let body = toml::to_string_pretty(catalog)?;
    fs::write(path, body).with_context(|| format!("failed writing {}", path.display()))
}

fn language_file_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|parent| parent.join("lang.toml")))
        .unwrap_or_else(|| PathBuf::from("lang.toml"))
}

fn load_language_catalog_from_assets() -> Result<LanguageCatalog> {
    let base = assets_lang_dir()?;
    let en = read_language_pack_json(&base.join("en.json"))?;
    let zh = read_language_pack_json(&base.join("zh.json"))?;
    Ok(LanguageCatalog { en, zh })
}

fn read_language_pack_json(path: &PathBuf) -> Result<LanguagePack> {
    let raw = fs::read_to_string(path).with_context(|| format!("failed reading {}", path.display()))?;
    serde_json::from_str::<LanguagePack>(&raw).with_context(|| format!("invalid language json {}", path.display()))
}

fn assets_lang_dir() -> Result<PathBuf> {
    if let Ok(exe) = std::env::current_exe()
        && let Some(parent) = exe.parent()
    {
        let candidate = parent.join("assets").join("lang");
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }

    let manifest_candidate = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("lang");
    if manifest_candidate.is_dir() {
        return Ok(manifest_candidate);
    }

    anyhow::bail!("cannot find assets/lang directory")
}

