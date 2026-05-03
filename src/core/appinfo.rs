use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use thiserror::Error;

pub const APPINFO_29: u64 = 0x107564429;
pub const APPINFO_28: u64 = 0x107564428;

const TYPE_DICT: u8 = 0x00;
const TYPE_STRING: u8 = 0x01;
const TYPE_INT32: u8 = 0x02;
const SECTION_END: u8 = 0x08;

#[derive(Debug, Error)]
pub enum AppInfoError {
    #[error("unsupported VDF version: {0:#x}")]
    UnsupportedVersion(u64),
    #[error("invalid app info format")]
    InvalidFormat,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value")]
pub enum Node {
    Dict(Vec<(String, Node)>),
    Str(String),
    Int(u32),
}

impl Node {
    fn as_dict_mut(&mut self) -> Option<&mut Vec<(String, Node)>> {
        match self {
            Node::Dict(v) => Some(v),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AppEntry {
    pub appid: u32,
    pub size: u32,
    pub state: u32,
    pub last_update: u32,
    pub access_token: u64,
    pub checksum_text: [u8; 20],
    pub change_number: u32,
    pub checksum_binary: [u8; 20],
    pub sections: Node,
}

pub struct AppInfoService {
    path: PathBuf,
    pub appinfo: AppInfo,
}

impl AppInfoService {
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let appinfo = AppInfo::load(&path)?;
        Ok(Self { path, appinfo })
    }

    pub fn reload(&mut self) -> Result<()> {
        self.appinfo = AppInfo::load(&self.path)?;
        Ok(())
    }

    pub fn save_modified_apps(&mut self, modified_ids: &[u32]) -> Result<()> {
        self.create_backup()?;
        for id in modified_ids {
            self.appinfo.update_app(*id)?;
        }
        self.appinfo.write_data()
    }

    pub fn undo_from_backup(&mut self) -> Result<()> {
        let backup_path = self.backup_path();
        fs::copy(&backup_path, &self.path).with_context(|| {
            format!("failed restoring backup from {}", backup_path.display())
        })?;
        self.reload()
    }

    fn create_backup(&self) -> Result<()> {
        let backup_path = self.backup_path();
        fs::copy(&self.path, &backup_path)
            .with_context(|| format!("failed creating backup {}", backup_path.display()))?;
        Ok(())
    }

    fn backup_path(&self) -> PathBuf {
        Path::new(&format!("{}.bak", self.path.to_string_lossy())).to_path_buf()
    }
}

pub struct AppInfo {
    path: PathBuf,
    data: Vec<u8>,
    version: u64,
    offset: usize,
    string_offset: usize,
    string_pool: Vec<String>,
    pub apps: HashMap<u32, AppEntry>,
}

impl AppInfo {
    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        let data = fs::read(&path).with_context(|| format!("failed reading {}", path.display()))?;
        let mut this = Self {
            path,
            data,
            version: 0,
            offset: 0,
            string_offset: 0,
            string_pool: Vec::new(),
            apps: HashMap::new(),
        };
        this.verify_version()?;
        if this.version == APPINFO_29 {
            this.string_offset = this.read_i64()? as usize;
            let prev = this.offset;
            this.offset = this.string_offset;
            let count = this.read_u32()? as usize;
            for _ in 0..count {
                let pooled = this.read_string()?;
                this.string_pool.push(pooled);
            }
            this.offset = prev;
        }
        this.read_all_apps()?;
        Ok(this)
    }

    pub fn write_data(&self) -> Result<()> {
        fs::write(&self.path, &self.data)
            .with_context(|| format!("failed writing {}", self.path.display()))
    }

    pub fn set_string_path(&mut self, appid: u32, path: &[&str], value: String) -> Result<()> {
        let app = self.apps.get_mut(&appid).context("app id not found")?;
        set_path(&mut app.sections, path, Node::Str(value));
        Ok(())
    }

    pub fn set_int_path(&mut self, appid: u32, path: &[&str], value: u32) -> Result<()> {
        let app = self.apps.get_mut(&appid).context("app id not found")?;
        set_path(&mut app.sections, path, Node::Int(value));
        Ok(())
    }

    pub fn get_string_path(&self, appid: u32, path: &[&str]) -> Option<String> {
        let app = self.apps.get(&appid)?;
        match get_path(&app.sections, path)? {
            Node::Str(v) => Some(v.clone()),
            _ => None,
        }
    }

    pub fn get_int_path(&self, appid: u32, path: &[&str]) -> Option<u32> {
        let app = self.apps.get(&appid)?;
        match get_path(&app.sections, path)? {
            Node::Int(v) => Some(*v),
            _ => None,
        }
    }

    pub fn update_app(&mut self, appid: u32) -> Result<()> {
        let Some(snapshot) = self.apps.get(&appid).cloned() else {
            bail!("app id not found");
        };
        let old_size = snapshot.size;
        let encoded_sub = self.encode_subsections(&snapshot.sections)?;
        let old_header = encode_header(&snapshot);
        let old_header_prefix = encode_header_prefix(&snapshot);
        let size = (encoded_sub.len() + old_header.len() - 8) as u32;
        let checksum_text = checksum_text(&snapshot.sections);
        let checksum_binary = checksum_binary(&encoded_sub);
        let mut updated = snapshot.clone();
        updated.size = size;
        updated.checksum_text = checksum_text;
        updated.checksum_binary = checksum_binary;
        let updated_header = encode_header(&updated);
        let app_location = find_bytes(&self.data, &old_header)
            .or_else(|| find_bytes(&self.data, &old_header_prefix))
            .context("unable to find app block in binary data")?;
        // `size` in appinfo includes bytes after the first 8 bytes (appid + size).
        // So the full block length is exactly `8 + size`.
        let app_end = app_location + old_size as usize + 8;
        let old_block_len = app_end - app_location;
        let new_block_len = updated_header.len() + encoded_sub.len();
        self.data.splice(
            app_location..app_end,
            updated_header.into_iter().chain(encoded_sub),
        );
        self.apps.insert(appid, updated);
        if self.version == APPINFO_29 {
            let delta = new_block_len as isize - old_block_len as isize;
            self.update_string_offset_and_count(delta);
        }
        Ok(())
    }

    fn verify_version(&mut self) -> Result<()> {
        self.version = self.read_u64()?;
        if self.version != APPINFO_28 && self.version != APPINFO_29 {
            return Err(AppInfoError::UnsupportedVersion(self.version).into());
        }
        Ok(())
    }

    fn stop_reading(&self) -> bool {
        match self.version {
            APPINFO_28 => self.offset >= self.data.len().saturating_sub(4),
            APPINFO_29 => self.offset >= self.string_offset.saturating_sub(4),
            _ => true,
        }
    }

    fn read_all_apps(&mut self) -> Result<()> {
        while !self.stop_reading() {
            let header = self.read_header()?;
            let sections = self.parse_subsections()?;
            let app = AppEntry {
                appid: header.appid,
                size: header.size,
                state: header.state,
                last_update: header.last_update,
                access_token: header.access_token,
                checksum_text: header.checksum_text,
                change_number: header.change_number,
                checksum_binary: header.checksum_binary,
                sections,
            };
            self.apps.insert(app.appid, app);
        }
        Ok(())
    }

    fn read_header(&mut self) -> Result<AppEntry> {
        let appid = self.read_u32()?;
        let size = self.read_u32()?;
        let state = self.read_u32()?;
        let last_update = self.read_u32()?;
        let access_token = self.read_u64()?;
        let checksum_text = self.read_20()?;
        let change_number = self.read_u32()?;
        let checksum_binary = self.read_20()?;
        Ok(AppEntry {
            appid,
            size,
            state,
            last_update,
            access_token,
            checksum_text,
            change_number,
            checksum_binary,
            sections: Node::Dict(Vec::new()),
        })
    }

    fn parse_subsections(&mut self) -> Result<Node> {
        let mut dict = Vec::<(String, Node)>::new();
        loop {
            let value_type = self.read_byte()?;
            if value_type == SECTION_END {
                break;
            }
            let key = if self.version == APPINFO_29 {
                let idx = self.read_u32()? as usize;
                self.string_pool
                    .get(idx)
                    .cloned()
                    .ok_or(AppInfoError::InvalidFormat)?
            } else {
                self.read_string()?
            };
            let value = match value_type {
                TYPE_DICT => self.parse_subsections()?,
                TYPE_STRING => Node::Str(self.read_string()?),
                TYPE_INT32 => Node::Int(self.read_u32()?),
                _ => return Err(AppInfoError::InvalidFormat.into()),
            };
            dict.push((key, value));
        }
        Ok(Node::Dict(dict))
    }

    fn encode_subsections(&mut self, node: &Node) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let Node::Dict(items) = node else {
            return Err(AppInfoError::InvalidFormat.into());
        };
        for (key, value) in items {
            let encoded_key = if self.version == APPINFO_28 {
                encode_string(key)
            } else {
                self.encode_key_appinfo29(key)?
            };
            match value {
                Node::Dict(_) => {
                    out.push(TYPE_DICT);
                    out.extend(encoded_key);
                    out.extend(self.encode_subsections(value)?);
                }
                Node::Str(v) => {
                    out.push(TYPE_STRING);
                    out.extend(encoded_key);
                    out.extend(encode_string(v));
                }
                Node::Int(v) => {
                    out.push(TYPE_INT32);
                    out.extend(encoded_key);
                    out.extend(v.to_le_bytes());
                }
            }
        }
        out.push(SECTION_END);
        Ok(out)
    }

    fn encode_key_appinfo29(&mut self, key: &str) -> Result<Vec<u8>> {
        if let Some(index) = self.string_pool.iter().position(|s| s == key) {
            return Ok((index as u32).to_le_bytes().to_vec());
        }
        self.string_pool.push(key.to_string());
        self.data.extend(encode_string(key));
        let idx = (self.string_pool.len() - 1) as u32;
        Ok(idx.to_le_bytes().to_vec())
    }

    fn update_string_offset_and_count(&mut self, delta: isize) {
        if delta != 0 {
            self.string_offset = self.string_offset.saturating_add_signed(delta);
        }
        let string_count = self.string_pool.len() as u32;
        let encoded_offset = (self.string_offset as i64).to_le_bytes();
        if self.data.len() >= 16 {
            self.data[8..16].copy_from_slice(&encoded_offset);
        }
        if self.data.len() >= self.string_offset + 4 {
            self.data[self.string_offset..self.string_offset + 4]
                .copy_from_slice(&string_count.to_le_bytes());
        }
    }

    fn read_20(&mut self) -> Result<[u8; 20]> {
        if self.offset + 20 > self.data.len() {
            return Err(AppInfoError::InvalidFormat.into());
        }
        let mut out = [0u8; 20];
        out.copy_from_slice(&self.data[self.offset..self.offset + 20]);
        self.offset += 20;
        Ok(out)
    }

    fn read_byte(&mut self) -> Result<u8> {
        if self.offset >= self.data.len() {
            return Err(AppInfoError::InvalidFormat.into());
        }
        let out = self.data[self.offset];
        self.offset += 1;
        Ok(out)
    }

    fn read_u32(&mut self) -> Result<u32> {
        if self.offset + 4 > self.data.len() {
            return Err(AppInfoError::InvalidFormat.into());
        }
        let mut bytes = [0u8; 4];
        bytes.copy_from_slice(&self.data[self.offset..self.offset + 4]);
        self.offset += 4;
        Ok(u32::from_le_bytes(bytes))
    }

    fn read_u64(&mut self) -> Result<u64> {
        if self.offset + 8 > self.data.len() {
            return Err(AppInfoError::InvalidFormat.into());
        }
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&self.data[self.offset..self.offset + 8]);
        self.offset += 8;
        Ok(u64::from_le_bytes(bytes))
    }

    fn read_i64(&mut self) -> Result<i64> {
        if self.offset + 8 > self.data.len() {
            return Err(AppInfoError::InvalidFormat.into());
        }
        let mut bytes = [0u8; 8];
        bytes.copy_from_slice(&self.data[self.offset..self.offset + 8]);
        self.offset += 8;
        Ok(i64::from_le_bytes(bytes))
    }

    fn read_string(&mut self) -> Result<String> {
        let start = self.offset;
        while self.offset < self.data.len() && self.data[self.offset] != 0 {
            self.offset += 1;
        }
        if self.offset >= self.data.len() {
            return Err(AppInfoError::InvalidFormat.into());
        }
        let bytes = &self.data[start..self.offset];
        self.offset += 1;
        let utf8 = String::from_utf8(bytes.to_vec());
        if let Ok(s) = utf8 {
            Ok(s)
        } else {
            Ok(bytes.iter().map(|b| *b as char).collect())
        }
    }
}

fn checksum_binary(data: &[u8]) -> [u8; 20] {
    let mut hasher = Sha1::new();
    hasher.update(data);
    hasher.finalize().into()
}

fn checksum_text(data: &Node) -> [u8; 20] {
    let text = dict_to_text_vdf(data, 0);
    let mut hasher = Sha1::new();
    hasher.update(text);
    hasher.finalize().into()
}

fn encode_header(app: &AppEntry) -> Vec<u8> {
    let mut out = Vec::with_capacity(68);
    out.extend(app.appid.to_le_bytes());
    out.extend(app.size.to_le_bytes());
    out.extend(app.state.to_le_bytes());
    out.extend(app.last_update.to_le_bytes());
    out.extend(app.access_token.to_le_bytes());
    out.extend(app.checksum_text);
    out.extend(app.change_number.to_le_bytes());
    out.extend(app.checksum_binary);
    out
}

fn encode_header_prefix(app: &AppEntry) -> Vec<u8> {
    let mut out = Vec::with_capacity(24);
    out.extend(app.appid.to_le_bytes());
    out.extend(app.size.to_le_bytes());
    out.extend(app.state.to_le_bytes());
    out.extend(app.last_update.to_le_bytes());
    out.extend(app.access_token.to_le_bytes());
    out
}

fn encode_string(s: &str) -> Vec<u8> {
    let mut out = s.as_bytes().to_vec();
    out.push(0);
    out
}

fn dict_to_text_vdf(node: &Node, tabs: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let Node::Dict(items) = node else {
        return out;
    };
    let prefix = vec![b'\t'; tabs];
    for (k, v) in items {
        match v {
            Node::Dict(_) => {
                out.extend(&prefix);
                out.extend(format!("\"{}\"\n", k.replace('\\', "\\\\")).as_bytes());
                out.extend(&prefix);
                out.extend(b"{\n");
                out.extend(dict_to_text_vdf(v, tabs + 1));
                out.extend(&prefix);
                out.extend(b"}\n");
            }
            Node::Str(s) => {
                out.extend(&prefix);
                out.extend(
                    format!(
                        "\"{}\"\t\t\"{}\"\n",
                        k.replace('\\', "\\\\"),
                        s.replace('\\', "\\\\")
                    )
                        .as_bytes(),
                );
            }
            Node::Int(i) => {
                out.extend(&prefix);
                out.extend(format!("\"{}\"\t\t\"{}\"\n", k.replace('\\', "\\\\"), i).as_bytes());
            }
        }
    }
    out
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}


fn get_path<'a>(node: &'a Node, path: &[&str]) -> Option<&'a Node> {
    let mut cur = node;
    for p in path {
        let Node::Dict(items) = cur else {
            return None;
        };
        cur = items.iter().find(|(k, _)| k == p).map(|(_, v)| v)?;
    }
    Some(cur)
}

fn set_path(node: &mut Node, path: &[&str], value: Node) {
    if path.is_empty() {
        *node = value;
        return;
    }
    let mut cur = node;
    for (index, p) in path.iter().enumerate() {
        let is_last = index == path.len() - 1;
        if cur.as_dict_mut().is_none() {
            *cur = Node::Dict(Vec::new());
        }
        let dict = cur.as_dict_mut().expect("dict expected");
        if is_last {
            if let Some((_, existing)) = dict.iter_mut().find(|(k, _)| k == p) {
                *existing = value;
            } else {
                dict.push(((*p).to_string(), value));
            }
            return;
        }
        let pos = dict.iter().position(|(k, _)| k == p);
        if let Some(pos) = pos {
            cur = &mut dict[pos].1;
        } else {
            dict.push(((*p).to_string(), Node::Dict(Vec::new())));
            let len = dict.len();
            cur = &mut dict[len - 1].1;
        }
    }
}

