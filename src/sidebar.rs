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
        name: crate::i18n::tr(crate::i18n::Text::CmdMgrRoot).to_string(),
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
                    crate::i18n::tr(crate::i18n::Text::CmdMgrNoMatch).to_string()
                } else {
                    crate::i18n::tr(crate::i18n::Text::CmdMgrEmpty).to_string()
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

/// One internal clipboard shared by sessions and commands. Never sent to Windows.
#[derive(Clone)]
pub enum SidebarClipboard {
    Command { node: CommandNode, is_cut: bool },
    Session { session: Box<SessionConfig>, is_cut: bool },
}

impl SidebarClipboard {
    pub fn can_paste(&self, target: Option<&UnifiedRowKind>) -> bool {
        match (self, target) {
            // No selection means root, preserving the previous command behavior.
            (_, None) => true,
            (
                Self::Session { .. },
                Some(UnifiedRowKind::Session { .. } | UnifiedRowKind::SessionFolder { .. }),
            ) => true,
            (
                Self::Command { .. },
                Some(
                    UnifiedRowKind::CmdRoot { .. }
                    | UnifiedRowKind::CmdFolder { .. }
                    | UnifiedRowKind::CmdItem { .. },
                ),
            ) => true,
            _ => false,
        }
    }
}

/// Folder containing a session in the sidebar; an empty string means root.
pub fn session_parent(
    folders: &[FolderConfig],
    sessions: &[SessionConfig],
    id: &str,
) -> Option<String> {
    fn walk(nodes: &[SidebarNode], parent: &str, id: &str) -> Option<String> {
        for node in nodes {
            match node {
                SidebarNode::Folder {
                    id: folder,
                    children,
                    ..
                } => {
                    if let Some(found) = walk(children, folder, id) {
                        return Some(found);
                    }
                }
                SidebarNode::Session { id: session, .. } if session == id => {
                    return Some(parent.to_string());
                }
                SidebarNode::Session { .. } => {}
            }
        }
        None
    }
    walk(&build_sidebar(folders, sessions, ""), "", id)
}

pub fn session_paste_target(
    store: &crate::data::Store,
    target: Option<&UnifiedRowKind>,
) -> Option<String> {
    match target {
        None => Some(String::new()),
        Some(UnifiedRowKind::SessionFolder { id, .. }) => Some(id.clone()),
        Some(UnifiedRowKind::Session { id }) => {
            session_parent(&store.folders, &store.sessions, id)
        }
        _ => None,
    }
}

/// Duplicate or move a session and persist the result.
pub fn paste_session(
    store: &mut crate::data::Store,
    target: &str,
    clip: &SidebarClipboard,
) -> Result<String, String> {
    let SidebarClipboard::Session { session, is_cut } = clip else {
        return Err(crate::i18n::pick("剪贴板中没有会话", "No session in clipboard").into());
    };
    if !target.is_empty()
        && virtual_group_name(target).is_none()
        && !store.folders.iter().any(|f| f.id == target)
    {
        return Err(crate::i18n::pick("目标文件夹已不存在", "Target folder no longer exists").into());
    }
    if let Some(group) = virtual_group_name(target) {
        // A virtual group disappears when its last session leaves it.
        let exists = store.sessions.iter().any(|s| {
            s.parent_id.is_empty() && s.group.trim().eq_ignore_ascii_case(group)
        }) && !store
            .folders
            .iter()
            .any(|f| f.name.eq_ignore_ascii_case(group));
        if !exists || group.is_empty() {
            return Err(crate::i18n::pick("目标分组已不存在", "Target group no longer exists").into());
        }
    }

    let place = |s: &mut SessionConfig| {
        if let Some(group) = virtual_group_name(target) {
            s.parent_id.clear();
            s.group = group.to_string();
        } else {
            s.parent_id = target.to_string();
            s.group.clear();
        }
    };

    let index = store.sessions.iter().position(|s| s.id == session.id);
    let before = store.sessions.clone();
    let id;
    if *is_cut {
        let Some(i) = index else {
            return Err(crate::i18n::pick("剪切的会话已不存在", "Cut session no longer exists").into());
        };
        place(&mut store.sessions[i]);
        id = store.sessions[i].id.clone();
    } else {
        let mut copy = (**session).clone();
        loop {
            copy.id = SessionConfig::new_named("").id;
            if !store.sessions.iter().any(|s| s.id == copy.id) {
                break;
            }
        }
        let base = if copy.name.trim().is_empty() {
            copy.display_target()
        } else {
            copy.name.clone()
        };
        let first = if crate::i18n::is_zh() { format!("{base} - 副本") } else { format!("{base} - Copy") };
        let mut name = first.clone();
        let mut n = 2;
        while store.sessions.iter().any(|s| s.name == name) {
            name = format!("{first} ({n})");
            n += 1;
        }
        copy.name = name;

        let same_location = session_parent(&store.folders, &store.sessions, &session.id)
            .is_some_and(|parent| parent == target);
        if !same_location {
            place(&mut copy);
        }
        id = copy.id.clone();
        if let Some(i) = index.filter(|_| same_location) {
            store.sessions.insert(i + 1, copy);
        } else {
            store.sessions.push(copy);
        }
    }
    if let Err(e) = store.save_sessions() {
        store.sessions = before;
        return Err(if crate::i18n::is_zh() { format!("保存会话失败：{e}") } else { format!("Failed to save sessions: {e}") });
    }
    Ok(id)
}

/// Enabled states in toolbar order: send, new, cut, copy, paste, delete, properties.
pub fn sidebar_icon_states(
    store: &crate::data::Store,
    session_selection: Option<&UnifiedRowKind>,
    selected_cmd: Option<&str>,
    clip: Option<&SidebarClipboard>,
) -> [bool; 7] {
    let mut states = [false, true, false, false, false, false, false];
    let cmd = selected_cmd.and_then(|id| crate::cmdmgr::find_node(&store.commands.items, id));
    if let Some(node) = cmd {
        states = [node.is_command(), true, true, true, false, true, true];
    } else {
        match session_selection {
            Some(UnifiedRowKind::Session { id }) if store.session_by_id(id).is_some() => {
                states = [true, true, true, true, false, true, true];
            }
            Some(UnifiedRowKind::SessionFolder { id, .. })
                if store.folders.iter().any(|f| &f.id == id) =>
            {
                states[5] = true;
                states[6] = true;
            }
            _ => {}
        }
    }
    if let Some(clip) = clip {
        let compatible = if selected_cmd.is_some() {
            matches!(clip, SidebarClipboard::Command { .. })
        } else {
            clip.can_paste(session_selection)
        };
        states[4] = compatible
            && match clip {
                SidebarClipboard::Session { session, is_cut } => {
                    session_paste_target(store, session_selection).is_some()
                        && (!*is_cut || store.session_by_id(&session.id).is_some())
                }
                SidebarClipboard::Command { .. } => true,
            };
    }
    states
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

    fn clipboard_store(name: &str) -> crate::data::Store {
        let dir = std::env::temp_dir().join(format!(
            "omnicrt-sidebar-{name}-{}",
            SessionConfig::new_named("").id
        ));
        let mut store = crate::data::Store::load(dir);
        store.folders = vec![folder("f1", "Lab", ""), folder("f2", "Other", "")];
        let mut first = session("s1", "OLT-1", "f1", "", "10.0.0.1");
        first.password = "local-secret".into();
        store.sessions = vec![
            first,
            session("s2", "Core", "f2", "", "10.0.0.2"),
            session("s3", "Legacy", "", "Old", "10.0.0.3"),
        ];
        store
    }

    #[test]
    fn copying_session_creates_persisted_unique_duplicates() {
        let mut store = clipboard_store("copy");
        let clip = SidebarClipboard::Session {
            session: Box::new(store.sessions[0].clone()),
            is_cut: false,
        };
        let selected = UnifiedRowKind::Session { id: "s1".into() };
        let target = session_paste_target(&store, Some(&selected)).unwrap();
        assert_eq!(target, "f1");
        let a = paste_session(&mut store, &target, &clip).unwrap();
        let b = paste_session(&mut store, &target, &clip).unwrap();
        assert_ne!(a, "s1");
        assert_ne!(a, b);
        assert_eq!(store.session_by_id(&a).unwrap().name, "OLT-1 - 副本");
        assert_eq!(store.session_by_id(&b).unwrap().name, "OLT-1 - 副本 (2)");
        assert_eq!(store.session_by_id(&a).unwrap().password, "local-secret");
        let loaded = crate::data::Store::load(&store.data_dir);
        assert_eq!(loaded.sessions.len(), 5);
        assert_eq!(loaded.session_by_id(&a).unwrap().parent_id, "f1");
        std::fs::remove_dir_all(&store.data_dir).unwrap();
    }

    #[test]
    fn cutting_session_moves_between_folders_virtual_groups_and_root() {
        let mut store = clipboard_store("cut");
        let cut = SidebarClipboard::Session {
            session: Box::new(store.sessions[0].clone()),
            is_cut: true,
        };
        store.sessions[0].name = "Edited after cut".into();
        let selected = UnifiedRowKind::Session { id: "s2".into() };
        let target = session_paste_target(&store, Some(&selected)).unwrap();
        assert_eq!(paste_session(&mut store, &target, &cut).unwrap(), "s1");
        assert_eq!(store.sessions[0].name, "Edited after cut");
        assert_eq!(session_parent(&store.folders, &store.sessions, "s1").unwrap(), "f2");

        let legacy = UnifiedRowKind::Session { id: "s3".into() };
        let virtual_id = session_paste_target(&store, Some(&legacy)).unwrap();
        assert_eq!(virtual_id, "~group:Old");
        paste_session(&mut store, &virtual_id, &cut).unwrap();
        assert_eq!(
            session_parent(&store.folders, &store.sessions, "s1").unwrap(),
            "~group:Old"
        );

        let root = session_paste_target(&store, None).unwrap();
        paste_session(&mut store, &root, &cut).unwrap();
        assert_eq!(session_parent(&store.folders, &store.sessions, "s1").unwrap(), "");
        assert_eq!(store.sessions.len(), 3);
        assert!(paste_session(&mut store, "missing", &cut).is_err());
        let loaded = crate::data::Store::load(&store.data_dir);
        assert!(loaded.session_by_id("s1").unwrap().parent_id.is_empty());

        store.sessions.retain(|s| s.id != "s1");
        assert!(paste_session(&mut store, "f1", &cut).is_err());
        assert_eq!(store.sessions.len(), 2);
        std::fs::remove_dir_all(&store.data_dir).unwrap();
    }

    #[test]
    fn sidebar_icons_follow_selection_and_clipboard_kind() {
        let mut store = clipboard_store("states");
        store.commands.items.push(CommandNode::Command {
            id: "c1".into(),
            name: "Status".into(),
            action: CommandAction::Send,
            content: "show".into(),
            description: String::new(),
            extra: serde_json::Map::new(),
        });
        let sess = UnifiedRowKind::Session { id: "s1".into() };
        let fold = UnifiedRowKind::SessionFolder {
            id: "f1".into(),
            expanded: true,
        };
        let virt = UnifiedRowKind::SessionFolder {
            id: "~group:Old".into(),
            expanded: true,
        };
        let cmd_root = UnifiedRowKind::CmdRoot { expanded: true };
        let clip = SidebarClipboard::Session {
            session: Box::new(store.sessions[0].clone()),
            is_cut: false,
        };
        let cmd_clip = SidebarClipboard::Command {
            node: store.commands.items[0].clone(),
            is_cut: false,
        };
        assert_eq!(
            sidebar_icon_states(&store, Some(&sess), None, None),
            [true, true, true, true, false, true, true]
        );
        assert_eq!(
            sidebar_icon_states(&store, None, Some("c1"), Some(&cmd_clip)),
            [true, true, true, true, true, true, true]
        );
        assert_eq!(
            sidebar_icon_states(&store, Some(&fold), None, Some(&clip)),
            [false, true, false, false, true, true, true]
        );
        assert_eq!(
            sidebar_icon_states(&store, Some(&virt), None, Some(&clip)),
            [false, true, false, false, true, false, false]
        );
        assert!(!sidebar_icon_states(&store, None, Some("c1"), Some(&clip))[4]);
        assert!(!sidebar_icon_states(&store, Some(&cmd_root), None, Some(&clip))[4]);
        assert!(!sidebar_icon_states(&store, Some(&sess), None, Some(&cmd_clip))[4]);
        assert!(sidebar_icon_states(&store, None, None, Some(&clip))[4]);
        assert!(sidebar_icon_states(&store, None, None, Some(&cmd_clip))[4]);
        std::fs::remove_dir_all(&store.data_dir).unwrap();
    }
}
