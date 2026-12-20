use std::fmt;
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DEFAULT_PORT: u16 = 23891;
pub const MAX_SHARES: usize = 64;
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_port")]
    pub port: u16,
    #[serde(default)]
    pub shares: Vec<SharedDir>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: DEFAULT_PORT,
            shares: Vec::new(),
        }
    }
}

fn default_port() -> u16 {
    DEFAULT_PORT
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct SharedDir {
    pub id: String,
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub writable: bool,
}

#[derive(Debug)]
pub enum StateError {
    BadRequest(String),
    NotFound(String),
    Conflict(String),
    Internal(String),
}

impl StateError {
    pub fn message(&self) -> &str {
        match self {
            Self::BadRequest(message)
            | Self::NotFound(message)
            | Self::Conflict(message)
            | Self::Internal(message) => message,
        }
    }
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.message())
    }
}

impl std::error::Error for StateError {}

/// State shared by the HTTP server, the desktop window and the admin page.
pub struct AppState {
    config_path: PathBuf,
    port: u16,
    token: String,
    inner: RwLock<Config>,
}

impl AppState {
    /// Load the config, make sure the launch directory is shared, and persist it.
    ///
    /// `actual_port` is the port the HTTP listener successfully bound to. Saving
    /// the actual port means a fallback port is remembered for the next launch.
    pub fn initialize(config_path: PathBuf, actual_port: u16) -> Result<Self> {
        let existed = config_path.exists();
        let mut config = load_config(&config_path)?;
        let previous_port = config.port;
        config.port = actual_port;

        let mut changed = !existed || previous_port != actual_port;
        match std::env::current_dir().and_then(dunce::canonicalize) {
            Ok(cwd) if cwd.is_dir() => {
                let already_shared = config
                    .shares
                    .iter()
                    .any(|share| same_path(&share.path, &cwd));
                if !already_shared && config.shares.len() < MAX_SHARES {
                    config.shares.insert(
                        0,
                        SharedDir {
                            id: new_id(&config.shares),
                            name: display_name_for(&cwd),
                            path: cwd,
                            writable: false,
                        },
                    );
                    changed = true;
                }
            }
            Ok(_) => {}
            Err(error) => eprintln!("LanDrop: could not resolve the current directory: {error}"),
        }

        if changed {
            save_config(&config_path, &config).context("保存 LanDrop 配置失败")?;
        }

        Ok(Self {
            config_path,
            port: actual_port,
            token: new_token(),
            inner: RwLock::new(config),
        })
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn config_path(&self) -> &Path {
        &self.config_path
    }

    pub fn shares(&self) -> Vec<SharedDir> {
        self.inner
            .read()
            .expect("config lock poisoned")
            .shares
            .clone()
    }

    pub fn share(&self, id: &str) -> Option<SharedDir> {
        self.inner
            .read()
            .expect("config lock poisoned")
            .shares
            .iter()
            .find(|share| share.id == id)
            .cloned()
    }

    pub fn add_share(
        &self,
        raw_path: &str,
        name: Option<&str>,
        writable: bool,
    ) -> Result<SharedDir, StateError> {
        let raw_path = raw_path.trim();
        if raw_path.is_empty() {
            return Err(StateError::BadRequest("请输入文件夹路径".into()));
        }

        let expanded = expand_tilde(raw_path)
            .ok_or_else(|| StateError::BadRequest("无法确定用户主目录".into()))?;
        let path = dunce::canonicalize(&expanded)
            .map_err(|_| StateError::BadRequest(format!("文件夹不存在或无法访问：{raw_path}")))?;
        let metadata = fs::metadata(&path)
            .map_err(|_| StateError::BadRequest(format!("无法访问文件夹：{raw_path}")))?;
        if !metadata.is_dir() {
            return Err(StateError::BadRequest(
                "只能共享文件夹，不能直接共享文件".into(),
            ));
        }

        let fallback_name = display_name_for(&path);
        let name = normalize_name(name, &fallback_name)?;

        let mut guard = self.inner.write().expect("config lock poisoned");
        if guard
            .shares
            .iter()
            .any(|share| same_path(&share.path, &path))
        {
            return Err(StateError::Conflict("这个文件夹已经共享过了".into()));
        }
        if guard.shares.len() >= MAX_SHARES {
            return Err(StateError::BadRequest(format!(
                "最多同时共享 {MAX_SHARES} 个文件夹"
            )));
        }

        let mut draft = guard.clone();
        let share = SharedDir {
            id: new_id(&draft.shares),
            name,
            path,
            writable,
        };
        draft.shares.insert(0, share.clone());
        save_config(&self.config_path, &draft)
            .map_err(|error| StateError::Internal(format!("保存配置失败：{error:#}")))?;
        *guard = draft;
        Ok(share)
    }

    pub fn update_share(
        &self,
        id: &str,
        name: Option<&str>,
        writable: Option<bool>,
    ) -> Result<SharedDir, StateError> {
        let mut guard = self.inner.write().expect("config lock poisoned");
        let mut draft = guard.clone();
        let share = draft
            .shares
            .iter_mut()
            .find(|share| share.id == id)
            .ok_or_else(|| StateError::NotFound("共享目录不存在".into()))?;

        if let Some(name) = name {
            let trimmed = name.trim();
            if trimmed.is_empty() {
                return Err(StateError::BadRequest("显示名称不能为空".into()));
            }
            share.name = validate_display_name(trimmed)?;
        }
        if let Some(writable) = writable {
            share.writable = writable;
        }
        let updated = share.clone();

        save_config(&self.config_path, &draft)
            .map_err(|error| StateError::Internal(format!("保存配置失败：{error:#}")))?;
        *guard = draft;
        Ok(updated)
    }

    pub fn remove_share(&self, id: &str) -> Result<(), StateError> {
        let mut guard = self.inner.write().expect("config lock poisoned");
        if !guard.shares.iter().any(|share| share.id == id) {
            return Err(StateError::NotFound("共享目录不存在".into()));
        }
        let mut draft = guard.clone();
        draft.shares.retain(|share| share.id != id);
        save_config(&self.config_path, &draft)
            .map_err(|error| StateError::Internal(format!("保存配置失败：{error:#}")))?;
        *guard = draft;
        Ok(())
    }

    pub fn local_base_url(&self) -> String {
        format!("http://127.0.0.1:{}", self.port)
    }

    /// URL for the local management view. The random token lives only in the
    /// fragment-like query of the local URL and is sent back as a custom header.
    pub fn admin_url(&self) -> String {
        format!("{}/?admin={}", self.local_base_url(), self.token)
    }

    /// LAN URLs ordered with the most likely address first.
    pub fn access_urls(&self) -> Vec<String> {
        lan_ips()
            .into_iter()
            .map(|ip| format!("http://{ip}:{}", self.port))
            .collect()
    }
}

pub fn load_config(path: &Path) -> Result<Config> {
    match fs::read_to_string(path) {
        Ok(text) => serde_json::from_str(&text)
            .with_context(|| format!("配置文件格式错误：{}", path.display())),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Config::default()),
        Err(error) => Err(error).with_context(|| format!("读取配置失败：{}", path.display())),
    }
}

pub fn save_config(path: &Path, config: &Config) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("无法创建配置目录：{}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(config)?;
    let temp = path.with_extension(format!("json.{}.tmp", std::process::id()));
    fs::write(&temp, json).with_context(|| format!("无法写入临时配置：{}", temp.display()))?;

    // On Unix rename replaces atomically. Some Windows filesystems refuse to
    // replace an existing destination, so fall back to remove + retry there.
    if let Err(first_error) = fs::rename(&temp, path) {
        if path.exists() {
            fs::remove_file(path).with_context(|| format!("无法替换配置：{}", path.display()))?;
            fs::rename(&temp, path).with_context(|| format!("无法保存配置：{}", path.display()))?;
        } else {
            let _ = fs::remove_file(&temp);
            return Err(first_error).with_context(|| format!("无法保存配置：{}", path.display()));
        }
    }
    Ok(())
}

pub fn default_config_path() -> PathBuf {
    if let Some(path) = non_empty_env("LANDROP_CONFIG") {
        return PathBuf::from(path);
    }
    if cfg!(windows) {
        if let Some(appdata) = non_empty_env("APPDATA") {
            return PathBuf::from(appdata).join("LanDrop").join("config.json");
        }
    } else if cfg!(target_os = "macos") {
        if let Some(home) = home_dir() {
            return home
                .join("Library")
                .join("Application Support")
                .join("LanDrop")
                .join("config.json");
        }
    } else if let Some(config_home) = non_empty_env("XDG_CONFIG_HOME") {
        return PathBuf::from(config_home)
            .join("landrop")
            .join("config.json");
    } else if let Some(home) = home_dir() {
        return home.join(".config").join("landrop").join("config.json");
    }

    home_dir()
        .map(|home| home.join(".landrop").join("config.json"))
        .unwrap_or_else(|| PathBuf::from("landrop-config.json"))
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        non_empty_env("USERPROFILE")
            .map(PathBuf::from)
            .or_else(|| non_empty_env("HOME").map(PathBuf::from))
    }
    #[cfg(not(windows))]
    {
        non_empty_env("HOME").map(PathBuf::from)
    }
}

fn non_empty_env(name: &str) -> Option<std::ffi::OsString> {
    std::env::var_os(name).filter(|value| !value.is_empty())
}

fn expand_tilde(raw: &str) -> Option<PathBuf> {
    let home = home_dir()?;
    if raw == "~" {
        return Some(home);
    }
    let rest = raw.strip_prefix("~/").or_else(|| {
        if cfg!(windows) {
            raw.strip_prefix("~\\")
        } else {
            None
        }
    });
    match rest {
        Some(rest) => Some(home.join(rest)),
        None => Some(PathBuf::from(raw)),
    }
}

fn display_name_for(path: &Path) -> String {
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| path.display().to_string());
    name.chars().take(64).collect()
}

fn normalize_name(name: Option<&str>, fallback: &str) -> Result<String, StateError> {
    match name.map(str::trim).filter(|name| !name.is_empty()) {
        Some(name) => validate_display_name(name),
        None => validate_display_name(fallback),
    }
}

fn validate_display_name(name: &str) -> Result<String, StateError> {
    if name.chars().any(char::is_control) {
        return Err(StateError::BadRequest("显示名称不能包含控制字符".into()));
    }
    if name.chars().count() > 64 {
        return Err(StateError::BadRequest("显示名称不能超过 64 个字符".into()));
    }
    Ok(name.to_owned())
}

fn new_id(shares: &[SharedDir]) -> String {
    loop {
        let id = Uuid::new_v4().simple().to_string()[..8].to_owned();
        if !shares.iter().any(|share| share.id == id) {
            return id;
        }
    }
}

fn new_token() -> String {
    format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple())
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    #[cfg(windows)]
    {
        let normalize = |path: &Path| {
            path.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        };
        normalize(left) == normalize(right)
    }
    #[cfg(not(windows))]
    {
        left == right
    }
}

/// All usable non-loopback IPv4 addresses, most likely LAN addresses first.
pub fn lan_ips() -> Vec<std::net::Ipv4Addr> {
    let mut candidates: Vec<(u8, u8, std::net::Ipv4Addr)> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| match interface.ip() {
            IpAddr::V4(ip)
                if !ip.is_loopback()
                    && !ip.is_unspecified()
                    && !ip.is_multicast()
                    && !ip.is_broadcast() =>
            {
                Some((ip_rank(ip), interface_rank(&interface.name), ip))
            }
            _ => None,
        })
        .collect();
    candidates.sort_by_key(|(ip_rank, interface_rank, ip)| (*ip_rank, *interface_rank, *ip));

    // A machine often has Docker/libvirt/VMware bridges in addition to its real
    // network adapter. Those private-looking bridge addresses (for example
    // 172.17.0.1) are not reachable from other LAN devices, so physical-looking
    // interfaces must win the "primary address" ranking.
    let mut seen = std::collections::HashSet::new();
    candidates
        .into_iter()
        .filter_map(|(_, _, ip)| seen.insert(ip).then_some(ip))
        .collect()
}

fn ip_rank(ip: std::net::Ipv4Addr) -> u8 {
    let octets = ip.octets();
    if ip.is_private() {
        0
    } else if octets[0] == 169 && octets[1] == 254 {
        2
    } else {
        1
    }
}

fn interface_rank(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    let virtual_adapter = [
        "docker",
        "veth",
        "virbr",
        "vmnet",
        "vboxnet",
        "vethernet",
        "vmware",
        "virtualbox",
        "hyper-v",
        "wsl",
        "loopback",
        "podman",
        "flannel",
        "kube",
        "lxc",
        "lxd",
        "br-",
    ]
    .iter()
    .any(|marker| lower.contains(marker));
    if virtual_adapter {
        return 2;
    }

    let looks_physical = lower.starts_with("wl")
        || lower.starts_with("ww")
        || lower.starts_with("ethernet")
        || lower.contains("wi-fi")
        || lower.contains("wifi")
        || lower.contains("wireless")
        || lower.contains("ethernet")
        || lower.contains("以太网")
        || lower.contains("无线")
        || ((lower.starts_with("en") || lower.starts_with("eth")) && lower.len() >= 3);
    if looks_physical { 0 } else { 1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    fn make_state(temp: &TempDir, shares: Vec<SharedDir>) -> AppState {
        let config_path = temp.path().join("config").join("config.json");
        let config = Config {
            port: 12345,
            shares,
        };
        save_config(&config_path, &config).unwrap();
        AppState::initialize(config_path, 12345).unwrap()
    }

    #[test]
    fn config_roundtrip_and_port_is_saved() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("nested").join("config.json");
        let config = Config {
            port: 23456,
            shares: vec![SharedDir {
                id: "abc12345".into(),
                name: "Docs".into(),
                path: temp.path().to_path_buf(),
                writable: true,
            }],
        };
        save_config(&path, &config).unwrap();
        let loaded = load_config(&path).unwrap();
        assert_eq!(loaded.port, 23456);
        assert_eq!(loaded.shares, config.shares);

        let state = AppState::initialize(path.clone(), 34567).unwrap();
        assert_eq!(state.port(), 34567);
        let disk = load_config(&path).unwrap();
        assert_eq!(disk.port, 34567);
        assert!(disk.shares.iter().any(|share| share.name == "Docs"));
    }

    #[test]
    fn initialize_adds_current_directory_once() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("config.json");
        let cwd = std::env::current_dir().unwrap();
        let first = AppState::initialize(path.clone(), 30000).unwrap();
        let count = first
            .shares()
            .iter()
            .filter(|share| same_path(&share.path, &cwd))
            .count();
        assert_eq!(count, 1);
        let second = AppState::initialize(path, 30001).unwrap();
        let count = second
            .shares()
            .iter()
            .filter(|share| same_path(&share.path, &cwd))
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn add_update_remove_share() {
        let temp = TempDir::new().unwrap();
        let shared_dir = temp.path().join("photos");
        fs::create_dir(&shared_dir).unwrap();
        let state = make_state(&temp, vec![]);
        let config_count_before = state.shares().len();

        let added = state
            .add_share(shared_dir.to_str().unwrap(), Some("旅途照片"), true)
            .unwrap();
        assert_eq!(added.name, "旅途照片");
        assert!(added.writable);
        assert_eq!(state.shares().len(), config_count_before + 1);

        let duplicate = state.add_share(shared_dir.to_str().unwrap(), None, false);
        assert!(matches!(duplicate, Err(StateError::Conflict(_))));

        let updated = state
            .update_share(&added.id, Some("相册"), Some(false))
            .unwrap();
        assert_eq!(updated.name, "相册");
        assert!(!updated.writable);
        assert_eq!(state.share(&added.id).unwrap().name, "相册");

        state.remove_share(&added.id).unwrap();
        assert!(state.share(&added.id).is_none());
        assert!(matches!(
            state.remove_share(&added.id),
            Err(StateError::NotFound(_))
        ));
    }

    #[test]
    fn rejects_files_invalid_names_and_missing_dirs() {
        let temp = TempDir::new().unwrap();
        let state = make_state(&temp, vec![]);
        let file = temp.path().join("a.txt");
        fs::write(&file, "x").unwrap();
        assert!(matches!(
            state.add_share(file.to_str().unwrap(), None, false),
            Err(StateError::BadRequest(_))
        ));
        assert!(matches!(
            state.add_share(temp.path().to_str().unwrap(), Some("bad\nname"), false),
            Err(StateError::BadRequest(_))
        ));
        assert!(matches!(
            state.add_share(temp.path().to_str().unwrap(), Some(&"x".repeat(65)), false),
            Err(StateError::BadRequest(_))
        ));
        assert!(matches!(
            state.add_share("", None, false),
            Err(StateError::BadRequest(_))
        ));
    }

    #[test]
    fn admin_url_contains_local_host_and_token() {
        let temp = TempDir::new().unwrap();
        let state = AppState::initialize(temp.path().join("config.json"), 23891).unwrap();
        let admin = state.admin_url();
        assert!(admin.starts_with("http://127.0.0.1:23891/?admin="));
        assert!(admin.ends_with(state.token()));
        assert_eq!(state.token().len(), 64);
    }

    #[test]
    fn interface_ranking_prefers_real_lan_adapters() {
        assert!(interface_rank("wlp2s0") < interface_rank("docker0"));
        assert!(interface_rank("enp3s0") < interface_rank("br-1a2b3c"));
        assert!(interface_rank("eth0") < interface_rank("virbr0"));
        assert!(interface_rank("Ethernet") < interface_rank("vEthernet (WSL)"));
        assert!(interface_rank("Wi-Fi") < interface_rank("VMware Network Adapter VMnet8"));
        assert!(interface_rank("以太网") < interface_rank("vEthernet (Default Switch)"));
        assert_eq!(interface_rank("tailscale0"), 1);
    }
}
