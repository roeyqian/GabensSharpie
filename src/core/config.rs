use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::core::appinfo::Node;

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub appinfo_path: PathBuf,
    pub modifications_path: PathBuf,
}

#[derive(Serialize, Deserialize)]
pub struct LocalConfig {
    pub version: u32,
    pub apps: Vec<LocalAppEntry>,
}

impl Default for LocalConfig {
    fn default() -> Self {
        Self {
            version: 1,
            apps: Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct LocalAppEntry {
    pub id: u32,
    pub name: String,
    pub app_type: String,
    pub modified: bool,
    pub metainfo: Node,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BaseConfig {
    pub window_width: f32,
    pub window_height: f32,
    pub window_x: i32,
    pub window_y: i32,
    pub is_fullscreen: bool,
    pub left_panel_width: f32,
}

impl Default for BaseConfig {
    fn default() -> Self {
        Self {
            window_width: 1024.0,
            window_height: 720.0,
            window_x: 80,
            window_y: 80,
            is_fullscreen: false,
            left_panel_width: 420.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RuntimeConfigPaths {
    pub base_path: PathBuf,
    pub base: BaseConfig,
    pub steam_path: PathBuf,
}

pub fn detect_paths() -> Result<AppPaths> {
    let steam_path = std::env::var("STEAM_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files (x86)\Steam"));
    let appinfo_path = steam_path.join("appcache").join("appinfo.vdf");
    if !appinfo_path.is_file() {
        bail!(
            "cannot find appinfo.vdf at {} (set STEAM_PATH env var to your Steam directory)",
            appinfo_path.display()
        );
    }

    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("GabenSharpie");
    fs::create_dir_all(&base).with_context(|| format!("failed creating {}", base.display()))?;
    let modifications_path = base.join("modifications.json");

    Ok(AppPaths {
        appinfo_path,
        modifications_path,
    })
}

pub fn init_or_load_runtime_configs() -> Result<RuntimeConfigPaths> {
    let config_dir = config_dir_path();
    fs::create_dir_all(&config_dir)
        .with_context(|| format!("failed creating {}", config_dir.display()))?;

    let base_path = config_dir.join("base.toml");
    let steam_path = config_dir.join("steam.toml");
    let base = load_or_reset_base_config(&base_path)?;
    load_or_reset_steam_config(&steam_path)?;

    Ok(RuntimeConfigPaths {
        base_path,
        base,
        steam_path,
    })
}

pub fn config_dir_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|parent| parent.join("config")))
        .unwrap_or_else(|| PathBuf::from("config"))
}

pub fn save_base_config(path: &Path, base: &BaseConfig) -> Result<()> {
    let content = toml::to_string_pretty(base)?;
    fs::write(path, content).with_context(|| format!("failed writing {}", path.display()))
}

pub fn save_local_config(path: &Path, apps: Vec<LocalAppEntry>) -> Result<()> {
    let snapshot = LocalConfig { version: 1, apps };
    let content = toml::to_string_pretty(&snapshot)?;
    fs::write(path, content).with_context(|| format!("failed writing {}", path.display()))
}

pub fn load_local_config(path: &Path) -> Result<LocalConfig> {
    let content = fs::read_to_string(path).with_context(|| format!("failed reading {}", path.display()))?;
    toml::from_str(&content).context("invalid steam.toml format")
}

fn load_or_reset_base_config(path: &Path) -> Result<BaseConfig> {
    if path.is_file() {
        match fs::read_to_string(path)
            .with_context(|| format!("failed reading {}", path.display()))
            .and_then(|raw| toml::from_str::<BaseConfig>(&raw).context("invalid base.toml format"))
        {
            Ok(base) => return Ok(base),
            Err(_) => {
                let defaults = BaseConfig::default();
                save_base_config(path, &defaults)?;
                return Ok(defaults);
            }
        }
    }

    let defaults = BaseConfig::default();
    save_base_config(path, &defaults)?;
    Ok(defaults)
}

fn load_or_reset_steam_config(path: &Path) -> Result<LocalConfig> {
    if path.is_file() {
        match fs::read_to_string(path)
            .with_context(|| format!("failed reading {}", path.display()))
            .and_then(|raw| toml::from_str::<LocalConfig>(&raw).context("invalid steam.toml format"))
        {
            Ok(cfg) => return Ok(cfg),
            Err(_) => {
                let defaults = LocalConfig::default();
                let content = toml::to_string_pretty(&defaults)?;
                fs::write(path, content)
                    .with_context(|| format!("failed writing {}", path.display()))?;
                return Ok(defaults);
            }
        }
    }

    let defaults = LocalConfig::default();
    let content = toml::to_string_pretty(&defaults)?;
    fs::write(path, content).with_context(|| format!("failed writing {}", path.display()))?;
    Ok(defaults)
}

