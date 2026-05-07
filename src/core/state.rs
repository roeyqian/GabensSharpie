use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use crate::core::appinfo::{AppInfoService, Node};
use crate::core::config::{
    AppPaths, LocalAppEntry, load_local_config, save_local_config,
};

#[derive(Clone, Debug)]
pub struct AppRow {
    pub id: u32,
    pub name: String,
    pub app_type: String,
    pub modified: bool,
}

#[derive(Clone, Debug)]
pub struct AppForm {
    pub id: u32,
    pub name: String,
    pub sortas: String,
    pub developer: String,
    pub publisher: String,
    pub original_release: String,
    pub steam_release: String,
}

#[derive(Serialize, Deserialize, Clone)]
struct ModifiedEntry {
    original: Node,
    modified: Node,
}

pub struct AppState {
    pub paths: AppPaths,
    pub appinfo_service: AppInfoService,
    pub rows: Vec<AppRow>,
    modified_ids: HashSet<u32>,
    persisted: HashMap<String, ModifiedEntry>,
}

impl AppState {
    pub fn new(paths: AppPaths) -> Result<Self> {
        let appinfo_service = AppInfoService::load(&paths.appinfo_path)?;
        let mut state = Self {
            paths,
            appinfo_service,
            rows: Vec::new(),
            modified_ids: HashSet::new(),
            persisted: HashMap::new(),
        };
        state.load_modifications()?;
        state.populate_rows();
        Ok(state)
    }

    pub fn reload(&mut self) -> Result<()> {
        self.appinfo_service.reload()?;
        self.populate_rows();
        Ok(())
    }

    pub fn filter_rows(&self, query: &str) -> Vec<AppRow> {
        if query.trim().is_empty() {
            return self.rows.clone();
        }
        let q = query.to_lowercase();
        self.rows
            .iter()
            .filter(|r| r.name.to_lowercase().contains(&q))
            .cloned()
            .collect()
    }

    pub fn form_for(&self, id: u32) -> Option<AppForm> {
        let appinfo = &self.appinfo_service.appinfo;
        let name = appinfo.get_string_path(id, &["appinfo", "common", "name"])?;
        let sortas = appinfo
            .get_string_path(id, &["appinfo", "common", "sortas"])
            .unwrap_or_else(|| name.clone());
        let developer = appinfo
            .get_string_path(id, &["appinfo", "extended", "developer"])
            .unwrap_or_default();
        let publisher = appinfo
            .get_string_path(id, &["appinfo", "extended", "publisher"])
            .unwrap_or_default();
        let steam_release = appinfo
            .get_int_path(id, &["appinfo", "common", "steam_release_date"])
            .map(format_date)
            .unwrap_or_else(|| "1970-01-01".to_string());
        let original_release = appinfo
            .get_int_path(id, &["appinfo", "common", "original_release_date"])
            .map(format_date)
            .unwrap_or_else(|| steam_release.clone());

        Some(AppForm {
            id,
            name,
            sortas,
            developer,
            publisher,
            original_release,
            steam_release,
        })
    }

    pub fn apply_form(&mut self, form: &AppForm) -> Result<()> {
        let appid = form.id;
        let appinfo = &mut self.appinfo_service.appinfo;
        if !self.modified_ids.contains(&appid)
            && let Some(app) = appinfo.apps.get(&appid)
        {
            self.persisted.insert(
                appid.to_string(),
                ModifiedEntry {
                    original: app.sections.clone(),
                    modified: app.sections.clone(),
                },
            );
        }

        appinfo.set_string_path(appid, &["appinfo", "common", "name"], form.name.clone())?;
        appinfo.set_string_path(
            appid,
            &["appinfo", "common", "name_localized", "schinese"],
            form.name.clone(),
        )?;
        appinfo.set_string_path(appid, &["appinfo", "common", "sortas"], form.sortas.clone())?;
        appinfo.set_string_path(
            appid,
            &["appinfo", "extended", "developer"],
            form.developer.clone(),
        )?;
        appinfo.set_string_path(
            appid,
            &["appinfo", "common", "associations", "0", "name"],
            form.developer.clone(),
        )?;
        appinfo.set_string_path(
            appid,
            &["appinfo", "extended", "publisher"],
            form.publisher.clone(),
        )?;
        appinfo.set_string_path(
            appid,
            &["appinfo", "common", "associations", "1", "name"],
            form.publisher.clone(),
        )?;

        if let Some(original) = parse_date_to_unix_opt(&form.original_release) {
            appinfo.set_int_path(appid, &["appinfo", "common", "original_release_date"], original)?;
        }
        if let Some(steam) = parse_date_to_unix_opt(&form.steam_release) {
            appinfo.set_int_path(appid, &["appinfo", "common", "steam_release_date"], steam)?;
        }

        if let Some(app) = appinfo.apps.get(&appid)
            && let Some(entry) = self.persisted.get_mut(&appid.to_string())
        {
            entry.modified = app.sections.clone();
        }
        self.modified_ids.insert(appid);
        self.populate_rows();
        Ok(())
    }

    pub fn save_all(&mut self) -> Result<()> {
        let ids: Vec<u32> = self.modified_ids.iter().copied().collect();
        self.appinfo_service.save_modified_apps(&ids)?;
        self.write_modifications()?;
        Ok(())
    }

    pub fn undo_from_backup(&mut self) -> Result<()> {
        self.appinfo_service.undo_from_backup()?;
        self.modified_ids.clear();
        self.persisted.clear();
        self.populate_rows();
        self.write_modifications()?;
        Ok(())
    }

    pub fn save_local_data(&self, path: &Path) -> Result<()> {
        let appinfo = &self.appinfo_service.appinfo;
        let mut apps = Vec::with_capacity(self.rows.len());
        for row in &self.rows {
            if let Some(entry) = appinfo.apps.get(&row.id) {
                apps.push(LocalAppEntry {
                    id: row.id,
                    name: row.name.clone(),
                    app_type: row.app_type.clone(),
                    modified: row.modified,
                    metainfo: entry.sections.clone(),
                });
            }
        }
        save_local_config(path, apps)
    }

    pub fn load_local_data(&mut self, path: &Path) -> Result<()> {
        let snapshot = load_local_config(path)?;
        let appinfo = &mut self.appinfo_service.appinfo;

        for app in snapshot.apps {
            if let Some(target) = appinfo.apps.get_mut(&app.id) {
                if !self.modified_ids.contains(&app.id) {
                    self.persisted.insert(
                        app.id.to_string(),
                        ModifiedEntry {
                            original: target.sections.clone(),
                            modified: app.metainfo.clone(),
                        },
                    );
                } else if let Some(entry) = self.persisted.get_mut(&app.id.to_string()) {
                    entry.modified = app.metainfo.clone();
                }
                target.sections = app.metainfo;
                self.modified_ids.insert(app.id);
            }
        }
        self.populate_rows();
        Ok(())
    }

    fn populate_rows(&mut self) {
        let appinfo = &self.appinfo_service.appinfo;
        let mut rows = Vec::new();
        for id in appinfo.apps.keys() {
            let name = appinfo
                .get_string_path(*id, &["appinfo", "common", "name"])
                .unwrap_or_default();
            let app_type = appinfo
                .get_string_path(*id, &["appinfo", "common", "type"])
                .unwrap_or_default();
            if !name.is_empty() && !app_type.is_empty() {
                rows.push(AppRow {
                    id: *id,
                    name,
                    app_type,
                    modified: self.modified_ids.contains(id),
                });
            }
        }
        rows.sort_by_key(|r| r.name.to_lowercase());
        self.rows = rows;
    }

    fn load_modifications(&mut self) -> Result<()> {
        if !self.paths.modifications_path.exists() {
            self.persisted = HashMap::new();
            return Ok(());
        }
        let content = fs::read_to_string(&self.paths.modifications_path)
            .with_context(|| format!("failed reading {}", self.paths.modifications_path.display()))?;
        self.persisted = serde_json::from_str(&content).unwrap_or_default();

        let appinfo = &mut self.appinfo_service.appinfo;
        for (key, entry) in &self.persisted {
            if let Ok(id) = key.parse::<u32>() {
                self.modified_ids.insert(id);
                if let Some(app) = appinfo.apps.get_mut(&id) {
                    app.sections = entry.modified.clone();
                }
            }
        }
        Ok(())
    }

    fn write_modifications(&self) -> Result<()> {
        let data = serde_json::to_string_pretty(&self.persisted)?;
        fs::write(&self.paths.modifications_path, data)
            .with_context(|| format!("failed writing {}", self.paths.modifications_path.display()))
    }
}

fn parse_date_to_unix_opt(s: &str) -> Option<u32> {
    let date = NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()?;
    let datetime = date.and_hms_opt(0, 0, 0)?;
    let ts = Utc.from_utc_datetime(&datetime).timestamp();
    Some(ts as u32)
}

fn format_date(ts: u32) -> String {
    let dt = Utc.timestamp_opt(ts as i64, 0).single();
    if let Some(dt) = dt {
        format!("{:04}-{:02}-{:02}", dt.year(), dt.month(), dt.day())
    } else {
        "1970-01-01".to_string()
    }
}

