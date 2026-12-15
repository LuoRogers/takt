use std::collections::HashSet;
use std::fs;
use std::net::Ipv4Addr;
use std::path::Path;

use serde::{Deserialize, Serialize};

pub const CONFIG_FILE_NAME: &str = "config.toml";
pub const IP_HISTORY_CSV_PATH: &str = "workspace/ip_list.csv";

const DEFAULT_CONFIG_TEMPLATE: &str = r#"[connection]
ip_prefix = "192.168.10."
default_port = 22
username = "root"
password = ""
identity_file = ""
auto_reconnect = true
reconnect_interval_secs = 3
login_script = ""

[terminal]
font_size = 14.0
line_height = 1.25
cursor_style = "block"
copy_on_select = true
right_click_paste = true

[grid]
gap_px = 2.0
compact_font_delta = 1.8
refresh_hz = 25
show_add_slot = true

[transfer]
sz_download_dir = "workspace/downloads"
batch_firmware = ""
batch_lock_enabled = false
"#;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AppConfig {
    #[serde(default)]
    pub connection: ConnectionConfig,
    #[serde(default)]
    pub terminal: TerminalConfig,
    #[serde(default)]
    pub grid: GridConfig,
    #[serde(default)]
    pub transfer: TransferConfig,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CursorStyle {
    #[default]
    Block,
    Bar,
    Underline,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TerminalConfig {
    #[serde(default = "default_font_size")]
    pub font_size: f32,
    #[serde(default = "default_line_height")]
    pub line_height: f32,
    #[serde(default)]
    pub cursor_style: CursorStyle,
    #[serde(default = "default_true")]
    pub copy_on_select: bool,
    #[serde(default = "default_true")]
    pub right_click_paste: bool,
}

fn default_font_size() -> f32 {
    14.0
}

fn default_line_height() -> f32 {
    1.25
}

fn default_true() -> bool {
    true
}

impl Default for TerminalConfig {
    fn default() -> Self {
        Self {
            font_size: default_font_size(),
            line_height: default_line_height(),
            cursor_style: CursorStyle::Block,
            copy_on_select: true,
            right_click_paste: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct GridConfig {
    #[serde(default = "default_grid_gap")]
    pub gap_px: f32,
    #[serde(default = "default_compact_font_delta")]
    pub compact_font_delta: f32,
    #[serde(default = "default_grid_refresh_hz")]
    pub refresh_hz: u64,
    #[serde(default = "default_true")]
    pub show_add_slot: bool,
}

fn default_grid_gap() -> f32 {
    2.0
}

fn default_compact_font_delta() -> f32 {
    1.8
}

fn default_grid_refresh_hz() -> u64 {
    25
}

impl Default for GridConfig {
    fn default() -> Self {
        Self {
            gap_px: default_grid_gap(),
            compact_font_delta: default_compact_font_delta(),
            refresh_hz: default_grid_refresh_hz(),
            show_add_slot: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TransferConfig {
    #[serde(default = "default_sz_download_dir")]
    pub sz_download_dir: String,
    #[serde(default)]
    pub batch_firmware: String,
    #[serde(default)]
    pub batch_lock_enabled: bool,
}

fn default_sz_download_dir() -> String {
    "workspace/downloads".to_string()
}

impl Default for TransferConfig {
    fn default() -> Self {
        Self {
            sz_download_dir: default_sz_download_dir(),
            batch_firmware: String::new(),
            batch_lock_enabled: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FirmwareLockInfo {
    pub filename: String,
    pub short_sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectionConfig {
    #[serde(default = "default_ip_prefix")]
    pub ip_prefix: String,
    #[serde(default = "default_port")]
    pub default_port: u16,
    #[serde(default = "default_username")]
    pub username: String,
    #[serde(default)]
    pub password: String,
    #[serde(default)]
    pub identity_file: String,
    #[serde(default = "default_auto_reconnect")]
    pub auto_reconnect: bool,
    #[serde(default = "default_reconnect_interval_secs")]
    pub reconnect_interval_secs: u64,
    #[serde(default)]
    pub login_script: String,
}

fn default_ip_prefix() -> String {
    "192.168.10.".to_string()
}

fn default_port() -> u16 {
    22
}

fn default_username() -> String {
    "root".to_string()
}

fn default_auto_reconnect() -> bool {
    true
}

fn default_reconnect_interval_secs() -> u64 {
    3
}

impl Default for ConnectionConfig {
    fn default() -> Self {
        Self {
            ip_prefix: default_ip_prefix(),
            default_port: default_port(),
            username: default_username(),
            password: String::new(),
            identity_file: String::new(),
            auto_reconnect: default_auto_reconnect(),
            reconnect_interval_secs: default_reconnect_interval_secs(),
            login_script: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedTarget {
    pub host: String,
    pub port: u16,
    pub username: Option<String>,
}

pub fn load_or_init(path: &Path) -> Result<AppConfig, String> {
    if !path.exists() {
        fs::write(path, DEFAULT_CONFIG_TEMPLATE)
            .map_err(|err| format!("failed to create {}: {err}", path.display()))?;
        return Ok(AppConfig::default());
    }

    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let cfg = toml::from_str::<AppConfig>(&raw)
        .map_err(|err| format!("failed to parse {}: {err}", path.display()))?;
    if cfg.connection.default_port == 0 {
        return Err(format!(
            "invalid connection.default_port = 0 in {} (must be 1..=65535)",
            path.display()
        ));
    }
    Ok(cfg)
}

pub fn save(path: &Path, config: &AppConfig) -> Result<(), String> {
    let serialized = toml::to_string_pretty(config)
        .map_err(|err| format!("failed to serialize config: {err}"))?;
    fs::write(path, serialized).map_err(|err| format!("failed to write {}: {err}", path.display()))
}

fn count_ipv4_prefix_octets(ip_prefix: &str) -> usize {
    let trimmed = ip_prefix.trim().trim_end_matches('.');
    if trimmed.is_empty() {
        return 0;
    }
    let parts: Vec<&str> = trimmed.split('.').collect();
    if parts.len() > 3
        || !parts
            .iter()
            .all(|p| !p.is_empty() && p.parse::<u8>().is_ok())
    {
        return 0;
    }
    parts.len()
}

fn is_valid_partial_ipv4_suffix(host_part: &str, max_octets: usize) -> bool {
    if max_octets == 0 || host_part.is_empty() {
        return false;
    }
    let parts: Vec<&str> = host_part.split('.').collect();
    parts.len() <= max_octets
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.parse::<u8>().is_ok())
}

pub fn is_short_code_input(input: &str, ip_prefix: &str) -> bool {
    let prefix_octets = count_ipv4_prefix_octets(ip_prefix);
    if prefix_octets == 0 {
        return false;
    }
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return true;
    }
    if trimmed.contains('@') {
        return false;
    }
    let host_part = trimmed.split(':').next().unwrap_or("");
    if host_part.is_empty() {
        return false;
    }
    let max_octets = 4 - prefix_octets;
    let parts: Vec<&str> = host_part.split('.').collect();
    if parts.len() > max_octets {
        return false;
    }
    parts
        .iter()
        .all(|p| p.bytes().all(|b| b.is_ascii_digit()) && p.len() <= 3)
}

pub fn short_code_hint(ip_prefix: &str) -> &'static str {
    match count_ipv4_prefix_octets(ip_prefix) {
        1 => "1.2.25",
        2 => "12.25",
        3 => "25",
        _ => "主机:端口",
    }
}

pub fn resolve_target(
    input: &str,
    ip_prefix: &str,
    default_port: u16,
) -> Result<ResolvedTarget, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("target host is empty".to_string());
    }

    let (username, host_and_port) = match trimmed.split_once('@') {
        Some((user, rest)) => {
            let user = user.trim();
            if user.is_empty() {
                return Err("username before '@' is empty".to_string());
            }
            (Some(user.to_string()), rest.trim())
        }
        None => (None, trimmed),
    };

    let (host_part, port) = match host_and_port.rsplit_once(':') {
        Some((h, p)) => {
            let parsed_port = p.parse::<u16>().map_err(|_| format!("invalid port: {p}"))?;
            if parsed_port == 0 {
                return Err("port must be 1..=65535".to_string());
            }
            (h.trim(), parsed_port)
        }
        None => {
            if default_port == 0 {
                return Err("port must be 1..=65535".to_string());
            }
            (host_and_port, default_port)
        }
    };

    if host_part.is_empty() {
        return Err("target host is empty".to_string());
    }

    let prefix_octets = count_ipv4_prefix_octets(ip_prefix);
    let max_suffix_octets = 4usize.saturating_sub(prefix_octets);
    let host = if prefix_octets > 0 && is_valid_partial_ipv4_suffix(host_part, max_suffix_octets) {
        let prefix = ip_prefix.trim();
        if prefix.ends_with('.') {
            format!("{prefix}{host_part}")
        } else {
            format!("{prefix}.{host_part}")
        }
    } else {
        host_part.to_string()
    };

    Ok(ResolvedTarget {
        host,
        port,
        username,
    })
}

pub fn format_tab_label(host: &str, ip_prefix: &str) -> String {
    let prefix = ip_prefix.trim().trim_end_matches('.');
    if !prefix.is_empty()
        && let Some(rest) = host.strip_prefix(prefix)
        && rest.starts_with('.')
        && rest.len() > 1
    {
        return rest.to_string();
    }
    host.to_string()
}

pub fn load_ip_history_csv(path: &Path) -> Result<Vec<String>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    Ok(parse_ip_history_csv(&raw))
}

pub fn parse_ip_history_csv(content: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();

    for line in content.lines().rev() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        for col in trimmed.split(',') {
            let cell = col.trim().trim_matches('"').trim();
            if is_valid_ip_entry(cell) && seen.insert(cell.to_string()) {
                out.push(cell.to_string());
                break;
            }
        }
    }
    out
}

fn is_valid_ip_entry(cell: &str) -> bool {
    if cell.parse::<Ipv4Addr>().is_ok() {
        return true;
    }
    if let Some((ip, port)) = cell.rsplit_once(':') {
        return ip.parse::<Ipv4Addr>().is_ok() && port.parse::<u16>().is_ok();
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{
        AppConfig, ResolvedTarget, format_tab_label, is_short_code_input, parse_ip_history_csv,
        resolve_target,
    };

    #[test]
    fn loads_legacy_config_with_reconnect_defaults() {
        let legacy = r#"
[connection]
ip_prefix = "192.168.10."
default_port = 2222
username = "dev"
password = "pw"
"#;
        let cfg: AppConfig = toml::from_str(legacy).expect("legacy config should parse");
        assert!(cfg.connection.auto_reconnect);
        assert_eq!(cfg.connection.reconnect_interval_secs, 3);
        assert_eq!(cfg.transfer.sz_download_dir, "workspace/downloads");
        assert!(!cfg.transfer.batch_lock_enabled);
    }

    #[test]
    fn resolves_short_code_and_user_host_port() {
        assert_eq!(
            resolve_target("25", "192.168.10.", 2222),
            Ok(ResolvedTarget {
                host: "192.168.10.25".to_string(),
                port: 2222,
                username: None,
            })
        );
        assert_eq!(
            resolve_target("dev@10.0.0.8:2200", "192.168.10.", 2222),
            Ok(ResolvedTarget {
                host: "10.0.0.8".to_string(),
                port: 2200,
                username: Some("dev".to_string()),
            })
        );
        assert_eq!(
            resolve_target("localhost:22", "192.168.10.", 2222),
            Ok(ResolvedTarget {
                host: "localhost".to_string(),
                port: 22,
                username: None,
            })
        );
    }

    #[test]
    fn formats_short_tab_label_correctly() {
        assert_eq!(format_tab_label("192.168.10.25", "192.168.10."), ".25");
        assert_eq!(format_tab_label("192.168.10.25", "192.168.10"), ".25");
        assert_eq!(format_tab_label("10.0.0.8", "192.168.10."), "10.0.0.8");
        assert_eq!(format_tab_label("192.168.10.25", ""), "192.168.10.25");
    }

    #[test]
    fn detects_short_code_input() {
        assert!(is_short_code_input("", "192.168.10."));
        assert!(is_short_code_input("25", "192.168.10."));
        assert!(is_short_code_input("25:2222", "192.168.10."));
        assert!(!is_short_code_input("10.0.0.1", "192.168.10."));
        assert!(!is_short_code_input("root@10.0.0.1", "192.168.10."));
        assert!(!is_short_code_input("localhost", "192.168.10."));

        // 2-octet prefix (e.g. 172.31.) supports 1..=2 suffix octets (e.g. 12.25)
        assert!(is_short_code_input("12", "172.31."));
        assert!(is_short_code_input("12.", "172.31."));
        assert!(is_short_code_input("12.25", "172.31."));
        assert!(is_short_code_input("12.25:2222", "172.31."));
        assert!(!is_short_code_input("192.168.1.25", "172.31."));

        // 1-octet prefix (e.g. 10.) supports 1..=3 suffix octets
        assert!(is_short_code_input("1.2.25", "10."));
        assert!(!is_short_code_input("192.168.1.25", "10."));

        assert_eq!(
            resolve_target("12.25", "172.31.", 22),
            Ok(ResolvedTarget {
                host: "172.31.12.25".to_string(),
                port: 22,
                username: None,
            })
        );
        assert_eq!(
            resolve_target("root@12.25:2222", "172.31", 22),
            Ok(ResolvedTarget {
                host: "172.31.12.25".to_string(),
                port: 2222,
                username: Some("root".to_string()),
            })
        );
        assert_eq!(
            resolve_target("1.2.25", "10.", 22),
            Ok(ResolvedTarget {
                host: "10.1.2.25".to_string(),
                port: 22,
                username: None,
            })
        );
    }

    #[test]
    fn parses_csv_history_dedup_newest_first_with_tolerance() {
        let csv = "\
timestamp,ip,mac
2026-12-14 10:00:00,192.168.10.25,aa:bb
broken line without ip
2026-12-14 10:05:00,\"192.168.10.31\",cc:dd
2026-12-14 10:10:00,192.168.10.25,aa:bb
2026-12-14 10:15:00,10.0.0.8:2222,ee:ff
";
        assert_eq!(
            parse_ip_history_csv(csv),
            vec![
                "10.0.0.8:2222".to_string(),
                "192.168.10.25".to_string(),
                "192.168.10.31".to_string(),
            ]
        );
    }

    #[test]
    fn rejects_invalid_targets() {
        assert!(resolve_target("   ", "192.168.10.", 22).is_err());
        assert!(resolve_target("25:abc", "192.168.10.", 22).is_err());
        assert!(resolve_target("@10.0.0.1", "192.168.10.", 22).is_err());
    }
}
