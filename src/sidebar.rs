//! Session-tree placement shared by the Windows sidebar and unit tests.
//!
//! Legacy OmniCRT bookmarks often store the folder name in `group` and leave
//! `parentId` empty. A session belongs in a folder when either field matches.

use crate::data::{FolderConfig, SessionConfig};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarNode {
    Folder {
        id: String,
        name: String,
        children: Vec<SidebarNode>,
    },
    Session {
        id: String,
        label: String,
    },
}

/// Prefix for a folder that exists only because sessions share a `group`
/// name and no `FolderConfig` uses that name.
pub const VIRTUAL_GROUP_PREFIX: &str = "~group:";

pub fn is_virtual_folder(id: &str) -> bool {
    id.starts_with(VIRTUAL_GROUP_PREFIX)
}

pub fn virtual_group_name(id: &str) -> Option<&str> {
    id.strip_prefix(VIRTUAL_GROUP_PREFIX)
}

pub fn session_label(session: &SessionConfig) -> String {
    let tag = match session.protocol.as_str() {
        "telnet" => "[TEL]",
        "serial" => "[COM]",
        _ => "[SSH]",
    };
    if session.name.trim().is_empty() {
        format!("{tag} {}", session.display_target())
    } else {
        format!("{tag} {}", session.name)
    }
}

pub fn session_in_folder(session: &SessionConfig, folder: &FolderConfig) -> bool {
    if !session.parent_id.is_empty() {
        return session.parent_id == folder.id;
    }
    !session.group.is_empty() && session.group.eq_ignore_ascii_case(&folder.name)
}

pub fn build_sidebar(
    folders: &[FolderConfig],
    sessions: &[SessionConfig],
    filter: &str,
) -> Vec<SidebarNode> {
    let filter = filter.trim().to_lowercase();
    let mut claimed = vec![false; sessions.len()];
    let mut roots = folder_level("", folders, sessions, &mut claimed, &filter);

    let mut groups: Vec<String> = Vec::new();
    for (i, session) in sessions.iter().enumerate() {
        if claimed[i] || session.group.trim().is_empty() {
            continue;
        }
        if folders
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case(session.group.trim()))
        {
            continue;
        }
        if !groups
            .iter()
            .any(|g| g.eq_ignore_ascii_case(session.group.trim()))
        {
            groups.push(session.group.trim().to_string());
        }
    }
    groups.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
    for group in groups {
        let children: Vec<SidebarNode> = sessions
            .iter()
            .enumerate()
            .filter(|(i, s)| {
                !claimed[*i]
                    && s.parent_id.is_empty()
                    && s.group.trim().eq_ignore_ascii_case(&group)
                    && session_matches_filter(s, &filter)
            })
            .map(|(_, s)| SidebarNode::Session {
                id: s.id.clone(),
                label: session_label(s),
            })
            .collect();
        let name_hit = !filter.is_empty() && group.to_lowercase().contains(&filter);
        if children.is_empty() && !name_hit {
            continue;
        }
        let children = if name_hit && children.is_empty() {
            sessions
                .iter()
                .filter(|s| s.parent_id.is_empty() && s.group.trim().eq_ignore_ascii_case(&group))
                .map(|s| SidebarNode::Session {
                    id: s.id.clone(),
                    label: session_label(s),
                })
                .collect()
        } else {
            children
        };
        roots.push(SidebarNode::Folder {
            id: format!("{VIRTUAL_GROUP_PREFIX}{group}"),
            name: group,
            children,
        });
    }

    for (i, session) in sessions.iter().enumerate() {
        if claimed[i] {
            continue;
        }
        if !session.group.trim().is_empty()
            && (folders
                .iter()
                .any(|f| f.name.eq_ignore_ascii_case(session.group.trim()))
                || groups_contain_session(session, folders))
        {
            continue;
        }
        if session_matches_filter(session, &filter) {
            roots.push(SidebarNode::Session {
                id: session.id.clone(),
                label: session_label(session),
            });
        }
    }
    roots
}

fn groups_contain_session(session: &SessionConfig, folders: &[FolderConfig]) -> bool {
    !session.group.trim().is_empty()
        && !folders
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case(session.group.trim()))
}

fn folder_level(
    parent_id: &str,
    folders: &[FolderConfig],
    sessions: &[SessionConfig],
    claimed: &mut [bool],
    filter: &str,
) -> Vec<SidebarNode> {
    let mut out = Vec::new();
    for folder in folders.iter().filter(|f| f.parent_id == parent_id) {
        let mut children = folder_level(&folder.id, folders, sessions, claimed, filter);
        for (i, session) in sessions.iter().enumerate() {
            if claimed[i] || !session_in_folder(session, folder) {
                continue;
            }
            claimed[i] = true;
            if session_matches_filter(session, filter) {
                children.push(SidebarNode::Session {
                    id: session.id.clone(),
                    label: session_label(session),
                });
            }
        }
        let name_hit = filter.is_empty() || folder.name.to_lowercase().contains(filter);
        if !filter.is_empty() && !name_hit && children.is_empty() {
            continue;
        }
        if name_hit && !filter.is_empty() && children.is_empty() {
            // Folder name matched: show its sessions even when the session text does not.
            children = folder_level_unfiltered(&folder.id, folders, sessions);
        }
        out.push(SidebarNode::Folder {
            id: folder.id.clone(),
            name: folder.name.clone(),
            children,
        });
    }
    out
}

fn folder_level_unfiltered(
    parent_id: &str,
    folders: &[FolderConfig],
    sessions: &[SessionConfig],
) -> Vec<SidebarNode> {
    let mut claimed = vec![false; sessions.len()];
    folder_level(parent_id, folders, sessions, &mut claimed, "")
}

fn session_matches_filter(session: &SessionConfig, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    session.name.to_lowercase().contains(filter)
        || session.host.to_lowercase().contains(filter)
        || session.serial_port.to_lowercase().contains(filter)
        || session.group.to_lowercase().contains(filter)
        || session.protocol.to_lowercase().contains(filter)
}


use crate::cmdmgr::{flatten_filtered, CommandAction, CommandNode};
use std::collections::HashSet;

pub const CMD_ROOT_KEY: &str = "__cmd_root__";
pub const CMD_EMPTY_HINT_KEY: &str = "__cmd_empty_hint__";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnifiedRowKind {
    SessionFolder {
        id: String,
        expanded: bool,
    },
    Session {
        id: String,
    },
    CmdRoot {
        expanded: bool,
    },
    CmdFolder {
        id: String,
        expanded: bool,
    },
    CmdItem {
        id: String,
        action: CommandAction,
        description: String,
    },
    CmdEmptyHint,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnifiedRow {
    pub key: String,
    pub name: String,
    pub depth: usize,
    pub kind: UnifiedRowKind,
}

impl UnifiedRow {
    pub fn is_selectable(&self) -> bool {
        !matches!(self.kind, UnifiedRowKind::CmdEmptyHint)
    }

    pub fn is_folder_like(&self) -> bool {
        matches!(
            self.kind,
            UnifiedRowKind::SessionFolder { .. }
                | UnifiedRowKind::CmdRoot { .. }
                | UnifiedRowKind::CmdFolder { .. }
        )
    }

    pub fn is_expanded(&self) -> bool {
        match &self.kind {
            UnifiedRowKind::SessionFolder { expanded, .. }
            | UnifiedRowKind::CmdRoot { expanded }
            | UnifiedRowKind::CmdFolder { expanded, .. } => *expanded,
            _ => false,
        }
    }

    pub fn cmd_id(&self) -> Option<&str> {
        match &self.kind {
            UnifiedRowKind::CmdFolder { id, .. } | UnifiedRowKind::CmdItem { id, .. } => {
                Some(id.as_str())
            }
            _ => None,
        }
    }

    pub fn description(&self) -> &str {
        match &self.kind {
            UnifiedRowKind::CmdItem { description, .. } => description.as_str(),
            _ => "",
        }
    }
}

pub fn key_for_session_folder(id: &str) -> String {
    format!("sf:{id}")
}

pub fn key_for_session(id: &str) -> String {
    format!("s:{id}")
}

pub fn key_for_cmd_folder(id: &str) -> String {
    format!("cf:{id}")
}

pub fn key_for_cmd_item(id: &str) -> String {
    format!("c:{id}")
}

pub fn build_unified_rows(
    folders: &[FolderConfig],
    sessions: &[SessionConfig],
    collapsed_session_folders: &HashSet<String>,
    commands: &[CommandNode],
    cmd_root_expanded: bool,
    filter: &str,
) -> Vec<UnifiedRow> {
    let filtering = !filter.trim().is_empty();
    let mut out = Vec::new();
    let sess_nodes = build_sidebar(folders, sessions, filter);
    flatten_session_nodes(&sess_nodes, 0, filtering, collapsed_session_folders, &mut out);

    let root_expanded = filtering || cmd_root_expanded;
    out.push(UnifiedRow {
        key: CMD_ROOT_KEY.to_string(),
        name: "命令管理".to_string(),
        depth: 0,
        kind: UnifiedRowKind::CmdRoot {
            expanded: root_expanded,
        },
    });

    if root_expanded {
        let cmd_rows = flatten_filtered(commands, filter);
        if cmd_rows.is_empty() {
            out.push(UnifiedRow {
                key: CMD_EMPTY_HINT_KEY.to_string(),
                name: if filtering {
                    "无匹配命令".to_string()
                } else {
                    "暂无命令 · 点上方 + 或右键新建".to_string()
                },
                depth: 1,
                kind: UnifiedRowKind::CmdEmptyHint,
            });
        } else {
            for r in cmd_rows {
                if r.is_folder {
                    out.push(UnifiedRow {
                        key: key_for_cmd_folder(&r.id),
                        name: r.name,
                        depth: r.depth + 1,
                        kind: UnifiedRowKind::CmdFolder {
                            id: r.id,
                            expanded: r.expanded,
                        },
                    });
                } else {
                    out.push(UnifiedRow {
                        key: key_for_cmd_item(&r.id),
                        name: r.name,
                        depth: r.depth + 1,
                        kind: UnifiedRowKind::CmdItem {
                            id: r.id,
                            action: r.action,
                            description: r.description,
                        },
                    });
                }
            }
        }
    }

    out
}

fn flatten_session_nodes(
    nodes: &[SidebarNode],
    depth: usize,
    filtering: bool,
    collapsed: &HashSet<String>,
    out: &mut Vec<UnifiedRow>,
) {
    for node in nodes {
        match node {
            SidebarNode::Folder { id, name, children } => {
                let expanded = filtering || !collapsed.contains(id);
                out.push(UnifiedRow {
                    key: key_for_session_folder(id),
                    name: name.clone(),
                    depth,
                    kind: UnifiedRowKind::SessionFolder {
                        id: id.clone(),
                        expanded,
                    },
                });
                if expanded {
                    flatten_session_nodes(children, depth + 1, filtering, collapsed, out);
                }
            }
            SidebarNode::Session { id, label } => {
                out.push(UnifiedRow {
                    key: key_for_session(id),
                    name: label.clone(),
                    depth,
                    kind: UnifiedRowKind::Session { id: id.clone() },
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(id: &str, name: &str, parent: &str) -> FolderConfig {
        FolderConfig {
            id: id.into(),
            name: name.into(),
            parent_id: parent.into(),
            extra: serde_json::Map::new(),
        }
    }

    fn session(id: &str, name: &str, parent: &str, group: &str, host: &str) -> SessionConfig {
        let mut s = SessionConfig::new_named(name);
        s.id = id.into();
        s.parent_id = parent.into();
        s.group = group.into();
        s.host = host.into();
        s.protocol = "ssh".into();
        s.port = 22;
        s
    }

    fn child_labels(nodes: &[SidebarNode], folder_name: &str) -> Vec<String> {
        for node in nodes {
            if let SidebarNode::Folder { name, children, .. } = node {
                if name == folder_name {
                    return children
                        .iter()
                        .filter_map(|c| match c {
                            SidebarNode::Session { label, .. } => Some(label.clone()),
                            _ => None,
                        })
                        .collect();
                }
                let nested = child_labels(children, folder_name);
                if !nested.is_empty() {
                    return nested;
                }
            }
        }
        Vec::new()
    }

    #[test]
    fn nests_by_parent_id() {
        let folders = vec![folder("f1", "Lab", "")];
        let sessions = vec![session("s1", "Core", "f1", "", "10.0.0.1")];
        let tree = build_sidebar(&folders, &sessions, "");
        assert_eq!(child_labels(&tree, "Lab"), vec!["[SSH] Core"]);
        assert!(tree
            .iter()
            .all(|n| !matches!(n, SidebarNode::Session { .. })));
    }

    #[test]
    fn nests_by_group_when_parent_id_empty() {
        let folders = vec![
            folder("f1", "common", ""),
            folder("f2", "CNT", ""),
            folder("f3", "mifibra", ""),
        ];
        let sessions = vec![
            session("s1", "edge", "", "CNT", "192.168.1.1"),
            session("s2", "core", "", "common", "192.168.1.2"),
            session("s3", "olt", "", "mifibra", "192.168.1.3"),
        ];
        let tree = build_sidebar(&folders, &sessions, "");
        assert_eq!(child_labels(&tree, "CNT"), vec!["[SSH] edge"]);
        assert_eq!(child_labels(&tree, "common"), vec!["[SSH] core"]);
        assert_eq!(child_labels(&tree, "mifibra"), vec!["[SSH] olt"]);
        assert!(!tree
            .iter()
            .any(|n| matches!(n, SidebarNode::Session { .. })));
    }

    #[test]
    fn unmatched_group_becomes_virtual_folder() {
        let folders = vec![folder("f1", "Lab", "")];
        let sessions = vec![session("s1", "sw1", "", "Access", "10.1.1.1")];
        let tree = build_sidebar(&folders, &sessions, "");
        assert_eq!(child_labels(&tree, "Access"), vec!["[SSH] sw1"]);
        match &tree[1] {
            SidebarNode::Folder { id, .. } => assert!(is_virtual_folder(id)),
            other => panic!("expected virtual folder, got {other:?}"),
        }
    }

    #[test]
    fn label_does_not_repeat_host_when_name_exists() {
        let mut s = session("s1", "192.168.1.1-23", "", "", "192.168.1.1");
        s.protocol = "telnet".into();
        s.port = 23;
        assert_eq!(session_label(&s), "[TEL] 192.168.1.1-23");
        s.name.clear();
        assert_eq!(session_label(&s), "[TEL] 192.168.1.1:23");
    }

    #[test]
    fn parent_id_wins_over_group() {
        let folders = vec![folder("f1", "Lab", ""), folder("f2", "Other", "")];
        let sessions = vec![session("s1", "Core", "f1", "Other", "10.0.0.1")];
        let tree = build_sidebar(&folders, &sessions, "");
        assert_eq!(child_labels(&tree, "Lab"), vec!["[SSH] Core"]);
        assert!(child_labels(&tree, "Other").is_empty());
    }

    #[test]
    fn unified_rows_put_sessions_above_commands_and_show_empty_hint() {
        let folders = vec![folder("f1", "Lab", "")];
        let sessions = vec![session("s1", "Core", "f1", "", "10.0.0.1")];
        let rows = build_unified_rows(&folders, &sessions, &HashSet::new(), &[], true, "");
        assert_eq!(rows.len(), 4);
        assert!(matches!(rows[0].kind, UnifiedRowKind::SessionFolder { ref id, expanded: true } if id == "f1"));
        assert_eq!(rows[0].depth, 0);
        assert!(matches!(rows[1].kind, UnifiedRowKind::Session { ref id } if id == "s1"));
        assert_eq!(rows[1].depth, 1);
        assert!(matches!(rows[2].kind, UnifiedRowKind::CmdRoot { expanded: true }));
        assert_eq!(rows[2].name, "命令管理");
        assert!(matches!(rows[3].kind, UnifiedRowKind::CmdEmptyHint));
        assert!(!rows[3].is_selectable());
    }

    #[test]
    fn unified_rows_filter_both_and_expand_collapsed_groups() {
        let folders = vec![folder("f1", "Lab", "")];
        let sessions = vec![
            session("s1", "OLT-1", "f1", "", "10.0.0.1"),
            session("s2", "Core", "f1", "", "10.0.0.2"),
        ];
        let mut collapsed = HashSet::new();
        collapsed.insert("f1".to_string());
        let cmds = vec![CommandNode::Command {
            id: "c1".into(),
            name: "OLT status".into(),
            action: CommandAction::Send,
            content: "display ont info".into(),
            description: String::new(),
            extra: serde_json::Map::new(),
        }];
        // Collapsed when unfiltered
        let unfiltered = build_unified_rows(&folders, &sessions, &collapsed, &cmds, false, "");
        assert_eq!(unfiltered.len(), 2);
        assert!(matches!(unfiltered[0].kind, UnifiedRowKind::SessionFolder { expanded: false, .. }));
        assert!(matches!(unfiltered[1].kind, UnifiedRowKind::CmdRoot { expanded: false }));

        // Filtering auto-expands both session folders and command root
        let filtered = build_unified_rows(&folders, &sessions, &collapsed, &cmds, false, "olt");
        assert_eq!(filtered.len(), 4);
        assert!(matches!(filtered[1].kind, UnifiedRowKind::Session { ref id } if id == "s1"));
        assert!(matches!(filtered[2].kind, UnifiedRowKind::CmdRoot { expanded: true }));
        assert!(matches!(filtered[3].kind, UnifiedRowKind::CmdItem { ref id, .. } if id == "c1"));
        assert_eq!(filtered[3].depth, 1);
    }
}
