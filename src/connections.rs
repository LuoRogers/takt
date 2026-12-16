use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::config::AppConfig;

pub const CONNECTIONS_FILE_NAME: &str = "connections.toml";

const DEFAULT_CONNECTIONS_TEMPLATE: &str = r#"# Takt 已保存连接
# 本文件包含明文密码，请勿提交到公共仓库。
# 新建连接时会拷贝 config.toml 中 [connection] 的当前全局默认值，
# 保存后各字段独立生效。手工编辑时省略的字段才回退到全局默认值。
#
# [[connections]]
# name = "CBOX"
# host = "192.168.10.25"
# port = 22
# username = "root"
# password = "your_password"
# identity_file = ""
# login_script = "scripts/login_cbox.lua"
"#;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedConnection {
    pub name: String,
    pub host: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub username: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub password: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub identity_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login_script: Option<String>,
}

impl SavedConnection {
    /// Builds the effective configuration for a session opened from this
    /// connection. Omitted (`None`) fields inherit `base`; an explicit value,
    /// including an empty string, overrides it. Saved connections created by
    /// the UI store concrete values for every field.
    pub fn effective_config(&self, base: &AppConfig) -> AppConfig {
        let mut cfg = base.clone();
        if let Some(port) = self.port {
            cfg.connection.default_port = port;
        }
        if let Some(username) = &self.username {
            cfg.connection.username = username.trim().to_string();
        }
        if let Some(password) = &self.password {
            cfg.connection.password = password.clone();
        }
        if let Some(identity_file) = &self.identity_file {
            cfg.connection.identity_file = identity_file.trim().to_string();
        }
        if let Some(login_script) = &self.login_script {
            cfg.connection.login_script = login_script.trim().to_string();
        }
        cfg
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct ConnectionsFile {
    #[serde(default)]
    connections: Vec<SavedConnection>,
}

pub fn load_or_init(path: &Path) -> Result<Vec<SavedConnection>, String> {
    if !path.exists() {
        fs::write(path, DEFAULT_CONNECTIONS_TEMPLATE)
            .map_err(|err| format!("failed to create {}: {err}", path.display()))?;
        return Ok(Vec::new());
    }
    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let parsed = toml::from_str::<ConnectionsFile>(&raw)
        .map_err(|err| format!("failed to parse {}: {err}", path.display()))?;
    Ok(parsed.connections)
}

pub fn save(path: &Path, connections: &[SavedConnection]) -> Result<(), String> {
    let serialized = toml::to_string_pretty(&ConnectionsFile {
        connections: connections.to_vec(),
    })
    .map_err(|err| format!("failed to serialize connections: {err}"))?;
    fs::write(path, serialized).map_err(|err| format!("failed to write {}: {err}", path.display()))
}

pub fn filter_saved_connections<'a>(
    connections: &'a [SavedConnection],
    query: &str,
) -> Vec<(usize, &'a SavedConnection)> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|token| !token.is_empty())
        .collect();
    connections
        .iter()
        .enumerate()
        .filter(|(_, connection)| {
            tokens.iter().all(|token| {
                connection.name.to_lowercase().contains(token)
                    || connection.host.to_lowercase().contains(token)
                    || connection
                        .username
                        .as_deref()
                        .is_some_and(|user| user.to_lowercase().contains(token))
                    || connection
                        .port
                        .is_some_and(|port| port.to_string().contains(token))
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        ConnectionsFile, DEFAULT_CONNECTIONS_TEMPLATE, SavedConnection, filter_saved_connections,
    };
    use crate::config::AppConfig;

    #[test]
    fn template_and_optional_fields_parse_cleanly() {
        let template: ConnectionsFile =
            toml::from_str(DEFAULT_CONNECTIONS_TEMPLATE).expect("template should parse");
        assert!(template.connections.is_empty());

        let raw = r#"
[[connections]]
name = "CBOX"
host = "192.168.10.25"
password = "secret"

[[connections]]
name = "EBOX"
host = "192.168.10.26"
port = 2222
username = "admin"
"#;
        let parsed: ConnectionsFile = toml::from_str(raw).expect("connections should parse");
        assert_eq!(parsed.connections.len(), 2);
        assert_eq!(parsed.connections[0].name, "CBOX");
        assert_eq!(parsed.connections[0].password.as_deref(), Some("secret"));
        assert_eq!(parsed.connections[0].port, None);
        assert_eq!(parsed.connections[1].port, Some(2222));
        assert_eq!(parsed.connections[1].username.as_deref(), Some("admin"));
    }

    #[test]
    fn effective_config_inherits_missing_fields_and_explicit_empty_overrides() {
        let mut base = AppConfig::default();
        base.connection.default_port = 22;
        base.connection.username = "root".to_string();
        base.connection.password = "global-password".to_string();
        base.connection.identity_file = "keys/global".to_string();
        base.connection.login_script = "scripts/global.lua".to_string();

        let inherited = SavedConnection {
            name: "Inherited".to_string(),
            host: "192.168.10.25".to_string(),
            ..Default::default()
        };
        let cfg = inherited.effective_config(&base);
        assert_eq!(cfg.connection.default_port, 22);
        assert_eq!(cfg.connection.username, "root");
        assert_eq!(cfg.connection.password, "global-password");
        assert_eq!(cfg.connection.identity_file, "keys/global");
        assert_eq!(cfg.connection.login_script, "scripts/global.lua");

        let cleared = SavedConnection {
            name: "Cleared".to_string(),
            host: "192.168.10.26".to_string(),
            port: Some(2222),
            username: Some("  admin  ".to_string()),
            password: Some(String::new()),
            identity_file: Some("  ".to_string()),
            login_script: Some(String::new()),
        };
        let cfg = cleared.effective_config(&base);
        assert_eq!(cfg.connection.default_port, 2222);
        assert_eq!(cfg.connection.username, "admin");
        assert_eq!(cfg.connection.password, "");
        assert_eq!(cfg.connection.identity_file, "");
        assert_eq!(cfg.connection.login_script, "");

        let overridden = SavedConnection {
            name: "EBOX".to_string(),
            host: "192.168.10.26".to_string(),
            port: Some(2222),
            username: Some("admin".to_string()),
            password: Some(" device-password ".to_string()),
            identity_file: Some("keys/ebox".to_string()),
            login_script: Some("scripts/ebox.lua".to_string()),
        };
        let cfg = overridden.effective_config(&base);
        assert_eq!(cfg.connection.default_port, 2222);
        assert_eq!(cfg.connection.username, "admin");
        assert_eq!(cfg.connection.password, " device-password ");
        assert_eq!(cfg.connection.identity_file, "keys/ebox");
        assert_eq!(cfg.connection.login_script, "scripts/ebox.lua");
    }

    #[test]
    fn filter_matches_name_address_port_and_override_user() {
        let connections = vec![
            SavedConnection {
                name: "CBOX-1F".to_string(),
                host: "192.168.10.25".to_string(),
                port: Some(2222),
                ..Default::default()
            },
            SavedConnection {
                name: "EBOX".to_string(),
                host: "192.168.20.8".to_string(),
                username: Some("admin".to_string()),
                ..Default::default()
            },
        ];
        let names = |query: &str| {
            filter_saved_connections(&connections, query)
                .into_iter()
                .map(|(_, item)| item.name.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(names("cbox"), vec!["CBOX-1F"]);
        assert_eq!(names("20.8"), vec!["EBOX"]);
        assert_eq!(names("2222"), vec!["CBOX-1F"]);
        assert_eq!(names("admin"), vec!["EBOX"]);
        assert_eq!(names("box 1f"), vec!["CBOX-1F"]);
        assert!(names("missing").is_empty());
    }

    #[test]
    fn connections_roundtrip_through_toml() {
        let connections = vec![
            SavedConnection {
                name: "CBOX".to_string(),
                host: "192.168.10.25".to_string(),
                port: Some(2222),
                username: Some("admin".to_string()),
                password: Some(" device-password ".to_string()),
                identity_file: None,
                login_script: Some("scripts/cbox.lua".to_string()),
            },
            SavedConnection {
                name: "EBOX".to_string(),
                host: "192.168.10.26".to_string(),
                ..Default::default()
            },
        ];
        let text = toml::to_string_pretty(&ConnectionsFile {
            connections: connections.clone(),
        })
        .expect("serialize connections");
        let parsed: ConnectionsFile = toml::from_str(&text).expect("parse serialized connections");
        assert_eq!(parsed.connections, connections);
        assert_eq!(text.matches("[[connections]]").count(), 2);
    }
}
