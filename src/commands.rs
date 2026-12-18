use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const COMMANDS_FILE_NAME: &str = "commands.toml";

const DEFAULT_COMMANDS_TEMPLATE: &str = r#"[[commands]]
id = "cmd_001"
group = "Diag"
name = "System Version"
pinned = true
action = { type = "send", text = "cat /etc/version", enter = true }

[[commands]]
id = "cmd_002"
group = "Log"
name = "Tail Syslog"
pinned = true
action = { type = "send", text = "tail -f /var/log/syslog", enter = true }

[[commands]]
id = "cmd_003"
group = "Net"
name = "Show eth0 IP"
pinned = false
action = { type = "send", text = "ip -4 -o addr show eth0", enter = true }

[[commands]]
id = "cmd_004"
group = "Net"
name = "tcpdump eth0 port ..."
pinned = false
action = { type = "send", text = "tcpdump -i eth0 port ", enter = false }

[[commands]]
id = "cmd_005"
group = "Transfer"
name = "Upload & Restart"
pinned = false
action = { type = "lua", script = "scripts/batch_flash.lua" }
"#;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Action {
    Send {
        text: String,
        enter: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        rz_files: Vec<PathBuf>,
    },
    Lua {
        script: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandItem {
    pub id: String,
    pub group: String,
    pub name: String,
    #[serde(default)]
    pub pinned: bool,
    pub action: Action,
}

impl CommandItem {
    pub fn preview_text(&self) -> String {
        match &self.action {
            Action::Send { text, rz_files, .. } => {
                let single = text.replace("\r\n", " ↵ ").replace('\n', " ↵ ");
                if rz_files.is_empty() {
                    single
                } else {
                    let names: Vec<String> = rz_files
                        .iter()
                        .map(|p| {
                            p.file_name()
                                .and_then(|n| n.to_str())
                                .unwrap_or("?")
                                .to_string()
                        })
                        .collect();
                    format!("{single}  [rz: {}]", names.join(", "))
                }
            }
            Action::Lua { script } => format!("lua: {}", script.display()),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct CommandsFile {
    #[serde(default)]
    commands: Vec<CommandItem>,
}

pub fn load_or_init(path: &Path) -> Result<Vec<CommandItem>, String> {
    if !path.exists() {
        fs::write(path, DEFAULT_COMMANDS_TEMPLATE)
            .map_err(|err| format!("failed to create {}: {err}", path.display()))?;
        let parsed = toml::from_str::<CommandsFile>(DEFAULT_COMMANDS_TEMPLATE)
            .map_err(|err| format!("failed to parse default commands: {err}"))?;
        return Ok(parsed.commands);
    }

    let raw = fs::read_to_string(path)
        .map_err(|err| format!("failed to read {}: {err}", path.display()))?;
    let parsed = toml::from_str::<CommandsFile>(&raw)
        .map_err(|err| format!("failed to parse {}: {err}", path.display()))?;
    Ok(parsed.commands)
}

pub fn save(path: &Path, commands: &[CommandItem]) -> Result<(), String> {
    let file = CommandsFile {
        commands: commands.to_vec(),
    };
    let serialized = toml::to_string_pretty(&file)
        .map_err(|err| format!("failed to serialize commands: {err}"))?;
    fs::write(path, serialized).map_err(|err| format!("failed to write {}: {err}", path.display()))
}

pub fn collect_groups(commands: &[CommandItem]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut groups = Vec::new();
    for item in commands {
        let g = item.group.trim();
        if !g.is_empty() && seen.insert(g.to_string()) {
            groups.push(g.to_string());
        }
    }
    groups
}

pub fn filter_commands<'a>(
    commands: &'a [CommandItem],
    group: Option<&str>,
    query: &str,
) -> Vec<(usize, &'a CommandItem)> {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|t| !t.is_empty())
        .collect();

    let mut matched: Vec<(usize, &'a CommandItem)> = commands
        .iter()
        .enumerate()
        .filter(|(_, item)| {
            if let Some(g) = group
                && item.group != g
            {
                return false;
            }
            if tokens.is_empty() {
                return true;
            }
            let name_lc = item.name.to_lowercase();
            let group_lc = item.group.to_lowercase();
            let body_lc = match &item.action {
                Action::Send { text, rz_files, .. } => {
                    let mut s = text.to_lowercase();
                    for p in rz_files {
                        s.push(' ');
                        s.push_str(&p.to_string_lossy().to_lowercase());
                    }
                    s
                }
                Action::Lua { script } => script.to_string_lossy().to_lowercase(),
            };
            tokens
                .iter()
                .all(|tok| name_lc.contains(tok) || group_lc.contains(tok) || body_lc.contains(tok))
        })
        .collect();

    matched.sort_by_key(|a| std::cmp::Reverse(a.1.pinned));
    matched
}

pub fn next_command_id(commands: &[CommandItem]) -> String {
    let used: HashSet<&str> = commands.iter().map(|c| c.id.as_str()).collect();
    let mut n = commands.len() + 1;
    loop {
        let candidate = format!("cmd_{n:03}");
        if !used.contains(candidate.as_str()) {
            return candidate;
        }
        n += 1;
    }
}

pub fn move_command_step(
    commands: &mut [CommandItem],
    orig_idx: usize,
    group_filter: Option<&str>,
    delta: i32,
) -> bool {
    let Some(cur) = commands.get(orig_idx) else {
        return false;
    };
    let pinned = cur.pinned;
    let matches_scope =
        |item: &CommandItem| item.pinned == pinned && group_filter.is_none_or(|g| item.group == g);

    let target = if delta < 0 {
        (0..orig_idx).rev().find(|&i| matches_scope(&commands[i]))
    } else if delta > 0 {
        ((orig_idx + 1)..commands.len()).find(|&i| matches_scope(&commands[i]))
    } else {
        None
    };

    if let Some(other) = target {
        commands.swap(orig_idx, other);
        true
    } else {
        false
    }
}

pub fn move_command_edge(
    commands: &mut Vec<CommandItem>,
    orig_idx: usize,
    group_filter: Option<&str>,
    to_top: bool,
) -> bool {
    let Some(cur) = commands.get(orig_idx) else {
        return false;
    };
    let pinned = cur.pinned;
    let matches_scope =
        |item: &CommandItem| item.pinned == pinned && group_filter.is_none_or(|g| item.group == g);

    let target = if to_top {
        (0..orig_idx).find(|&i| matches_scope(&commands[i]))
    } else {
        ((orig_idx + 1)..commands.len())
            .rev()
            .find(|&i| matches_scope(&commands[i]))
    };

    let Some(dest) = target else {
        return false;
    };
    let item = commands.remove(orig_idx);
    commands.insert(dest, item);
    true
}

pub fn duplicate_command(commands: &[CommandItem], orig_idx: usize) -> Option<CommandItem> {
    let src = commands.get(orig_idx)?;
    let mut copy = src.clone();
    copy.id = next_command_id(commands);
    copy.name = format!("{} (副本)", src.name);
    Some(copy)
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn rename_group(commands: &mut [CommandItem], old_group: &str, new_group: &str) -> usize {
    let new_name = new_group.trim();
    if new_name.is_empty() || new_name == old_group {
        return 0;
    }
    let mut count = 0;
    for item in commands.iter_mut() {
        if item.group == old_group {
            item.group = new_name.to_string();
            count += 1;
        }
    }
    count
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{
        Action, CommandItem, CommandsFile, DEFAULT_COMMANDS_TEMPLATE, collect_groups,
        duplicate_command, filter_commands, move_command_edge, move_command_step, next_command_id,
        rename_group,
    };

    fn sample_commands() -> Vec<CommandItem> {
        vec![
            CommandItem {
                id: "cmd_001".to_string(),
                group: "Diag".to_string(),
                name: "Check CAN0".to_string(),
                pinned: false,
                action: Action::Send {
                    text: "ip -details link show can0".to_string(),
                    enter: true,
                    rz_files: Vec::new(),
                },
            },
            CommandItem {
                id: "cmd_002".to_string(),
                group: "Net".to_string(),
                name: "tcpdump eth0".to_string(),
                pinned: true,
                action: Action::Send {
                    text: "tcpdump -i eth0 port ".to_string(),
                    enter: false,
                    rz_files: Vec::new(),
                },
            },
            CommandItem {
                id: "cmd_003".to_string(),
                group: "Flash".to_string(),
                name: "Batch Flash".to_string(),
                pinned: true,
                action: Action::Lua {
                    script: PathBuf::from("scripts/batch_flash.lua"),
                },
            },
            CommandItem {
                id: "cmd_004".to_string(),
                group: "Diag".to_string(),
                name: "Tail Vehicle Log".to_string(),
                pinned: false,
                action: Action::Send {
                    text: "tail -f /var/log/vehicle.log".to_string(),
                    enter: true,
                    rz_files: Vec::new(),
                },
            },
        ]
    }

    #[test]
    fn parses_default_commands_template() {
        let parsed: CommandsFile =
            toml::from_str(DEFAULT_COMMANDS_TEMPLATE).expect("default template should parse");
        assert_eq!(parsed.commands.len(), 5);
        assert!(matches!(parsed.commands[4].action, Action::Lua { .. }));
    }

    #[test]
    fn sorts_pinned_first_while_preserving_original_order() {
        let cmds = sample_commands();
        let res = filter_commands(&cmds, None, "");
        let ids: Vec<&str> = res.iter().map(|(_, c)| c.id.as_str()).collect();
        assert_eq!(ids, vec!["cmd_002", "cmd_003", "cmd_001", "cmd_004"]);
    }

    #[test]
    fn filters_by_group_and_case_insensitive_keywords() {
        let cmds = sample_commands();
        let by_group = filter_commands(&cmds, Some("Diag"), "");
        assert_eq!(by_group.len(), 2);

        let by_body = filter_commands(&cmds, None, "VEHICLE.LOG");
        assert_eq!(by_body.len(), 1);
        assert_eq!(by_body[0].1.id, "cmd_004");

        let by_script = filter_commands(&cmds, None, "batch_flash.lua");
        assert_eq!(by_script.len(), 1);
        assert_eq!(by_script[0].1.id, "cmd_003");
    }

    #[test]
    fn collects_groups_and_generates_unique_id() {
        let cmds = sample_commands();
        assert_eq!(collect_groups(&cmds), vec!["Diag", "Net", "Flash"]);
        assert_eq!(next_command_id(&cmds), "cmd_005");
    }

    #[test]
    fn roundtrips_multiline_send_with_multiple_rz_files() {
        let item = CommandItem {
            id: "cmd_010".to_string(),
            group: "烧录".to_string(),
            name: "导入参数".to_string(),
            pinned: false,
            action: Action::Send {
                text: "cd /opt/cfg\nrz -y".to_string(),
                enter: true,
                rz_files: vec![PathBuf::from("a/calib.json"), PathBuf::from("b/map.yaml")],
            },
        };
        let file = CommandsFile {
            commands: vec![item.clone()],
        };
        let raw = toml::to_string_pretty(&file).expect("serialize");
        let parsed: CommandsFile = toml::from_str(&raw).expect("deserialize");
        assert_eq!(parsed.commands, vec![item]);
        assert!(parsed.commands[0].preview_text().contains("↵"));
        assert!(
            parsed.commands[0]
                .preview_text()
                .contains("[rz: calib.json, map.yaml]")
        );
        let hits = filter_commands(&parsed.commands, None, "calib.json");
        assert_eq!(hits.len(), 1);
    }

    #[test]
    fn reorders_duplicates_and_renames_groups_cleanly() {
        let mut cmds = sample_commands();
        // cmd_001 (Diag, unpinned) & cmd_004 (Diag, unpinned)
        assert!(move_command_step(&mut cmds, 3, Some("Diag"), -1));
        let diag_ids: Vec<&str> = filter_commands(&cmds, Some("Diag"), "")
            .into_iter()
            .map(|(_, c)| c.id.as_str())
            .collect();
        assert_eq!(diag_ids, vec!["cmd_004", "cmd_001"]);

        assert!(move_command_edge(&mut cmds, 0, Some("Diag"), false));
        let diag_ids2: Vec<&str> = filter_commands(&cmds, Some("Diag"), "")
            .into_iter()
            .map(|(_, c)| c.id.as_str())
            .collect();
        assert_eq!(diag_ids2, vec!["cmd_001", "cmd_004"]);

        let dup = duplicate_command(&cmds, 0).expect("duplicate");
        assert_eq!(dup.id, "cmd_005");
        assert!(dup.name.ends_with("(副本)"));

        let renamed = rename_group(&mut cmds, "Diag", "诊断");
        assert_eq!(renamed, 2);
        assert_eq!(filter_commands(&cmds, Some("诊断"), "").len(), 2);
    }
}
