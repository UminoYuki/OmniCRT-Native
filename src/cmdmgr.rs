//! SecureCRT-style Command Manager (命令管理) data model and pure tree logic.
//!
//! Kept free of Win32 dependencies so all tree operations, filtering,
//! drag-and-drop moves, clipboard naming, and send payload generation can be
//! unit-tested directly.

use crate::unescape::{unescape_steps, SendStep};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const COMMANDS_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub enum CommandAction {
    #[default]
    Send,
    Script,
}

impl CommandAction {
    pub fn is_script(self) -> bool {
        matches!(self, Self::Script)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Send => "send",
            Self::Script => "script",
        }
    }

    pub fn from_str_lossy(s: &str) -> Self {
        if s.eq_ignore_ascii_case("script") || s.contains("脚本") {
            Self::Script
        } else {
            Self::Send
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum CommandNode {
    Folder {
        #[serde(default)]
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default = "default_true")]
        expanded: bool,
        #[serde(default)]
        children: Vec<CommandNode>,
        #[serde(flatten)]
        extra: serde_json::Map<String, serde_json::Value>,
    },
    Command {
        #[serde(default)]
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        action: CommandAction,
        #[serde(default)]
        content: String,
        #[serde(default)]
        description: String,
        #[serde(flatten)]
        extra: serde_json::Map<String, serde_json::Value>,
    },
}

impl CommandNode {
    pub fn new_folder(name: impl Into<String>) -> Self {
        Self::Folder {
            id: new_id("fld"),
            name: name.into(),
            expanded: true,
            children: Vec::new(),
            extra: serde_json::Map::new(),
        }
    }

    pub fn new_command(
        name: impl Into<String>,
        action: CommandAction,
        content: impl Into<String>,
        description: impl Into<String>,
    ) -> Self {
        Self::Command {
            id: new_id("cmd"),
            name: name.into(),
            action,
            content: content.into(),
            description: description.into(),
            extra: serde_json::Map::new(),
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Self::Folder { id, .. } | Self::Command { id, .. } => id,
        }
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Folder { name, .. } | Self::Command { name, .. } => name,
        }
    }

    pub fn is_folder(&self) -> bool {
        matches!(self, Self::Folder { .. })
    }

    pub fn is_command(&self) -> bool {
        matches!(self, Self::Command { .. })
    }

    pub fn ensure_ids(&mut self) {
        match self {
            Self::Folder { id, children, .. } => {
                if id.trim().is_empty() {
                    *id = new_id("fld");
                }
                for child in children {
                    child.ensure_ids();
                }
            }
            Self::Command { id, .. } => {
                if id.trim().is_empty() {
                    *id = new_id("cmd");
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandStore {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub items: Vec<CommandNode>,
}

fn default_version() -> u32 {
    COMMANDS_SCHEMA_VERSION
}

impl Default for CommandStore {
    fn default() -> Self {
        Self {
            version: COMMANDS_SCHEMA_VERSION,
            items: Vec::new(),
        }
    }
}

impl CommandStore {
    pub fn parse_json(raw: &str) -> Option<Self> {
        let trimmed = raw.trim_start_matches('\u{feff}').trim();
        if trimmed.is_empty() {
            return Some(Self::default());
        }
        let mut store = if let Ok(s) = serde_json::from_str::<CommandStore>(trimmed) {
            s
        } else if let Ok(items) = serde_json::from_str::<Vec<CommandNode>>(trimmed) {
            CommandStore {
                version: COMMANDS_SCHEMA_VERSION,
                items,
            }
        } else {
            return None;
        };
        for item in &mut store.items {
            item.ensure_ids();
        }
        Some(store)
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| r#"{"version":1,"items":[]}"#.into())
    }
}

pub fn new_id(prefix: &str) -> String {
    static SEQ: AtomicU64 = AtomicU64::new(1);
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{ms}-{n}")
}

/// Flattened visible tree row for UI rendering and keyboard navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatRow {
    pub id: String,
    pub name: String,
    pub depth: usize,
    pub is_folder: bool,
    pub expanded: bool,
    pub has_children: bool,
    pub action: CommandAction,
    pub description: String,
}

/// Target for drag-and-drop or programmatic node movement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropTarget {
    /// Append inside the folder with this id (empty string = root).
    IntoFolder(String),
    /// Insert as a sibling immediately before the node with this id.
    Before(String),
    /// Insert as a sibling immediately after the node with this id.
    After(String),
}

pub fn find_node<'a>(items: &'a [CommandNode], id: &str) -> Option<&'a CommandNode> {
    for node in items {
        if node.id() == id {
            return Some(node);
        }
        if let CommandNode::Folder { children, .. } = node {
            if let Some(found) = find_node(children, id) {
                return Some(found);
            }
        }
    }
    None
}

pub fn find_node_mut<'a>(items: &'a mut [CommandNode], id: &str) -> Option<&'a mut CommandNode> {
    for node in items {
        if node.id() == id {
            return Some(node);
        }
        if let CommandNode::Folder { children, .. } = node {
            if let Some(found) = find_node_mut(children, id) {
                return Some(found);
            }
        }
    }
    None
}

/// Return the parent folder id for `id`, or `Some("")` when `id` is at root,
/// or `None` if `id` is not in the tree.
pub fn find_parent_id(items: &[CommandNode], id: &str) -> Option<String> {
    find_parent_inner(items, "", id)
}

fn find_parent_inner(items: &[CommandNode], current_parent: &str, id: &str) -> Option<String> {
    for node in items {
        if node.id() == id {
            return Some(current_parent.to_string());
        }
        if let CommandNode::Folder {
            id: fid, children, ..
        } = node
        {
            if let Some(found) = find_parent_inner(children, fid, id) {
                return Some(found);
            }
        }
    }
    None
}

/// Return `true` if `candidate_id` is inside the subtree rooted at `ancestor_id`.
pub fn is_descendant(items: &[CommandNode], ancestor_id: &str, candidate_id: &str) -> bool {
    if ancestor_id.is_empty() || candidate_id.is_empty() {
        return false;
    }
    let Some(CommandNode::Folder { children, .. }) = find_node(items, ancestor_id) else {
        return false;
    };
    find_node(children, candidate_id).is_some()
}

/// List all folders as `(id, display_path)` in tree order, optionally skipping
/// `exclude_subtree_id` and all of its descendants.
pub fn list_folders(items: &[CommandNode], exclude_subtree_id: Option<&str>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    collect_folders(items, "", exclude_subtree_id, &mut out);
    out
}

fn collect_folders(
    items: &[CommandNode],
    prefix: &str,
    exclude_subtree_id: Option<&str>,
    out: &mut Vec<(String, String)>,
) {
    for node in items {
        if let CommandNode::Folder {
            id, name, children, ..
        } = node
        {
            if exclude_subtree_id == Some(id.as_str()) {
                continue;
            }
            let path = if prefix.is_empty() {
                name.clone()
            } else {
                format!("{prefix} / {name}")
            };
            out.push((id.clone(), path.clone()));
            collect_folders(children, &path, exclude_subtree_id, out);
        }
    }
}

/// Resolve which folder id a "new item" or "paste" action should target based
/// on the currently selected node id.
pub fn target_folder_for_selection(items: &[CommandNode], selected_id: Option<&str>) -> String {
    let Some(sel) = selected_id else {
        return String::new();
    };
    match find_node(items, sel) {
        Some(CommandNode::Folder { id, .. }) => id.clone(),
        Some(CommandNode::Command { .. }) => find_parent_id(items, sel).unwrap_or_default(),
        None => String::new(),
    }
}

pub fn insert_node(items: &mut Vec<CommandNode>, parent_id: &str, node: CommandNode) -> bool {
    if parent_id.is_empty() {
        items.push(node);
        return true;
    }
    if let Some(CommandNode::Folder { children, .. }) = find_node_mut(items, parent_id) {
        children.push(node);
        return true;
    }
    false
}

pub fn remove_node(items: &mut Vec<CommandNode>, id: &str) -> Option<CommandNode> {
    if let Some(pos) = items.iter().position(|n| n.id() == id) {
        return Some(items.remove(pos));
    }
    for node in items.iter_mut() {
        if let CommandNode::Folder { children, .. } = node {
            if let Some(removed) = remove_node(children, id) {
                return Some(removed);
            }
        }
    }
    None
}

pub fn rename_node(items: &mut [CommandNode], id: &str, new_name: &str) -> bool {
    let trimmed = new_name.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(node) = find_node_mut(items, id) {
        match node {
            CommandNode::Folder { name, .. } | CommandNode::Command { name, .. } => {
                *name = trimmed.to_string();
            }
        }
        return true;
    }
    false
}

pub fn set_folder_expanded(items: &mut [CommandNode], id: &str, value: bool) -> bool {
    if let Some(CommandNode::Folder { expanded, .. }) = find_node_mut(items, id) {
        if *expanded != value {
            *expanded = value;
            return true;
        }
    }
    false
}

pub fn toggle_folder_expanded(items: &mut [CommandNode], id: &str) -> Option<bool> {
    if let Some(CommandNode::Folder { expanded, .. }) = find_node_mut(items, id) {
        *expanded = !*expanded;
        return Some(*expanded);
    }
    None
}

/// Move `src_id` to `target`, rejecting no-ops and folder cycles.
pub fn move_node(items: &mut Vec<CommandNode>, src_id: &str, target: DropTarget) -> bool {
    if find_node(items, src_id).is_none() {
        return false;
    }
    match &target {
        DropTarget::IntoFolder(fid) => {
            if fid == src_id || is_descendant(items, src_id, fid) {
                return false;
            }
            if !fid.is_empty() && !matches!(find_node(items, fid), Some(CommandNode::Folder { .. })) {
                return false;
            }
        }
        DropTarget::Before(tid) | DropTarget::After(tid) => {
            if tid == src_id || is_descendant(items, src_id, tid) {
                return false;
            }
            if find_node(items, tid).is_none() {
                return false;
            }
        }
    }

    let Some(node) = remove_node(items, src_id) else {
        return false;
    };

    match target {
        DropTarget::IntoFolder(fid) => {
            if fid.is_empty() {
                items.push(node);
                true
            } else if let Some(CommandNode::Folder {
                children, expanded, ..
            }) = find_node_mut(items, &fid)
            {
                *expanded = true;
                children.push(node);
                true
            } else {
                items.push(node);
                false
            }
        }
        DropTarget::Before(tid) => insert_relative(items, &tid, node, false),
        DropTarget::After(tid) => insert_relative(items, &tid, node, true),
    }
}

fn insert_relative(
    items: &mut Vec<CommandNode>,
    target_id: &str,
    node: CommandNode,
    after: bool,
) -> bool {
    if let Some(pos) = items.iter().position(|n| n.id() == target_id) {
        let idx = if after { pos + 1 } else { pos };
        items.insert(idx, node);
        return true;
    }
    for item in items.iter_mut() {
        if let CommandNode::Folder { children, .. } = item {
            if find_node(children, target_id).is_some() {
                return insert_relative(children, target_id, node, after);
            }
        }
    }
    items.push(node);
    false
}

/// Deep-clone a node (recursively for folders) assigning fresh unique IDs.
pub fn clone_with_fresh_ids(node: &CommandNode) -> CommandNode {
    match node {
        CommandNode::Folder {
            name,
            expanded,
            children,
            extra,
            ..
        } => CommandNode::Folder {
            id: new_id("fld"),
            name: name.clone(),
            expanded: *expanded,
            children: children.iter().map(clone_with_fresh_ids).collect(),
            extra: extra.clone(),
        },
        CommandNode::Command {
            name,
            action,
            content,
            description,
            extra,
            ..
        } => CommandNode::Command {
            id: new_id("cmd"),
            name: name.clone(),
            action: *action,
            content: content.clone(),
            description: description.clone(),
            extra: extra.clone(),
        },
    }
}

/// Return a sibling-unique name. If `desired` already exists (case-insensitive)
/// among `siblings`, appends ` (2)`, ` (3)`, etc., stripping an existing
/// trailing ` (N)` suffix first.
pub fn unique_sibling_name(siblings: &[CommandNode], desired: &str) -> String {
    let trimmed = desired.trim();
    let base_raw = if trimmed.is_empty() { "未命名" } else { trimmed };
    let exists = |cand: &str| siblings.iter().any(|s| s.name().eq_ignore_ascii_case(cand));
    if !exists(base_raw) {
        return base_raw.to_string();
    }
    let stem = strip_copy_suffix(base_raw);
    let mut n = 2usize;
    loop {
        let cand = format!("{stem} ({n})");
        if !exists(&cand) {
            return cand;
        }
        n += 1;
    }
}

fn strip_copy_suffix(name: &str) -> &str {
    if let Some(open) = name.rfind(" (") {
        if name.ends_with(')') {
            let num = &name[open + 2..name.len() - 1];
            if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) {
                return &name[..open];
            }
        }
    }
    name
}

fn siblings_in<'a>(items: &'a [CommandNode], folder_id: &str) -> Option<&'a [CommandNode]> {
    if folder_id.is_empty() {
        return Some(items);
    }
    match find_node(items, folder_id) {
        Some(CommandNode::Folder { children, .. }) => Some(children.as_slice()),
        _ => None,
    }
}

/// Paste a clipboard node into `target_folder_id` (empty string = root).
/// - When `is_cut` is false: clones with fresh IDs and a unique sibling name.
/// - When `is_cut` is true: moves the original node (if still present in `items`)
///   or inserts a fresh clone if it was already removed; rejects cycles.
/// Returns the inserted/moved node's id.
pub fn paste_node(
    items: &mut Vec<CommandNode>,
    target_folder_id: &str,
    clip: &CommandNode,
    is_cut: bool,
) -> Option<String> {
    if !target_folder_id.is_empty()
        && !matches!(find_node(items, target_folder_id), Some(CommandNode::Folder { .. }))
    {
        return None;
    }
    if is_cut {
        let src_id = clip.id();
        if src_id == target_folder_id || is_descendant(items, src_id, target_folder_id) {
            return None;
        }
        let current_parent = find_parent_id(items, src_id);
        let mut node = remove_node(items, src_id).unwrap_or_else(|| clone_with_fresh_ids(clip));
        // Only deduplicate name when moving into a different folder (or re-inserting).
        if current_parent.as_deref() != Some(target_folder_id) {
            let new_name = {
                let sibs = siblings_in(items, target_folder_id)?;
                unique_sibling_name(sibs, node.name())
            };
            match &mut node {
                CommandNode::Folder { name, .. } | CommandNode::Command { name, .. } => {
                    *name = new_name;
                }
            }
        }
        let id = node.id().to_string();
        if target_folder_id.is_empty() {
            items.push(node);
        } else if let Some(CommandNode::Folder {
            children, expanded, ..
        }) = find_node_mut(items, target_folder_id)
        {
            *expanded = true;
            children.push(node);
        }
        Some(id)
    } else {
        let mut cloned = clone_with_fresh_ids(clip);
        let new_name = {
            let sibs = siblings_in(items, target_folder_id)?;
            unique_sibling_name(sibs, cloned.name())
        };
        match &mut cloned {
            CommandNode::Folder { name, .. } | CommandNode::Command { name, .. } => {
                *name = new_name;
            }
        }
        let id = cloned.id().to_string();
        if target_folder_id.is_empty() {
            items.push(cloned);
        } else if let Some(CommandNode::Folder {
            children, expanded, ..
        }) = find_node_mut(items, target_folder_id)
        {
            *expanded = true;
            children.push(cloned);
        }
        Some(id)
    }
}

/// Filter and flatten the command tree for display.
///
/// SecureCRT semantics:
/// - Empty query: respects each folder's persisted `expanded` flag.
/// - Query ending with `/` (e.g. `"tr369/"`): matches folder names only
///   (case-insensitive substring) and reveals all descendants of matched folders.
/// - Plain query: matches command names and folder names (case-insensitive
///   substring). Matched folders reveal all their descendants; matched commands
///   reveal their ancestor folders.
pub fn flatten_filtered(items: &[CommandNode], query: &str) -> Vec<FlatRow> {
    let trimmed = query.trim();
    let mut rows = Vec::new();
    if trimmed.is_empty() {
        flatten_unfiltered(items, 0, &mut rows);
        return rows;
    }
    let folder_only = trimmed.ends_with('/');
    let needle = trimmed.trim_end_matches('/').trim().to_lowercase();
    if needle.is_empty() {
        // Query was just "/" -> show all folders and their contents.
        if folder_only {
            flatten_folders_only(items, 0, &mut rows);
        } else {
            flatten_unfiltered(items, 0, &mut rows);
        }
        return rows;
    }
    flatten_matching(items, 0, &needle, folder_only, false, &mut rows);
    rows
}

fn flatten_unfiltered(items: &[CommandNode], depth: usize, rows: &mut Vec<FlatRow>) {
    for node in items {
        match node {
            CommandNode::Folder {
                id,
                name,
                expanded,
                children,
                ..
            } => {
                rows.push(FlatRow {
                    id: id.clone(),
                    name: name.clone(),
                    depth,
                    is_folder: true,
                    expanded: *expanded,
                    has_children: !children.is_empty(),
                    action: CommandAction::Send,
                    description: String::new(),
                });
                if *expanded {
                    flatten_unfiltered(children, depth + 1, rows);
                }
            }
            CommandNode::Command {
                id,
                name,
                action,
                description,
                ..
            } => {
                rows.push(FlatRow {
                    id: id.clone(),
                    name: name.clone(),
                    depth,
                    is_folder: false,
                    expanded: false,
                    has_children: false,
                    action: *action,
                    description: description.clone(),
                });
            }
        }
    }
}

fn flatten_folders_only(items: &[CommandNode], depth: usize, rows: &mut Vec<FlatRow>) {
    for node in items {
        if let CommandNode::Folder {
            id,
            name,
            children,
            ..
        } = node
        {
            rows.push(FlatRow {
                id: id.clone(),
                name: name.clone(),
                depth,
                is_folder: true,
                expanded: true,
                has_children: !children.is_empty(),
                action: CommandAction::Send,
                description: String::new(),
            });
            flatten_all_expanded(children, depth + 1, rows);
        }
    }
}

fn flatten_all_expanded(items: &[CommandNode], depth: usize, rows: &mut Vec<FlatRow>) {
    for node in items {
        match node {
            CommandNode::Folder {
                id,
                name,
                children,
                ..
            } => {
                rows.push(FlatRow {
                    id: id.clone(),
                    name: name.clone(),
                    depth,
                    is_folder: true,
                    expanded: true,
                    has_children: !children.is_empty(),
                    action: CommandAction::Send,
                    description: String::new(),
                });
                flatten_all_expanded(children, depth + 1, rows);
            }
            CommandNode::Command {
                id,
                name,
                action,
                description,
                ..
            } => {
                rows.push(FlatRow {
                    id: id.clone(),
                    name: name.clone(),
                    depth,
                    is_folder: false,
                    expanded: false,
                    has_children: false,
                    action: *action,
                    description: description.clone(),
                });
            }
        }
    }
}

fn flatten_matching(
    items: &[CommandNode],
    depth: usize,
    needle: &str,
    folder_only: bool,
    ancestor_matched: bool,
    rows: &mut Vec<FlatRow>,
) -> bool {
    let mut any_matched = false;
    for node in items {
        match node {
            CommandNode::Folder {
                id,
                name,
                children,
                ..
            } => {
                let self_matches = ancestor_matched || name.to_lowercase().contains(needle);
                let start = rows.len();
                rows.push(FlatRow {
                    id: id.clone(),
                    name: name.clone(),
                    depth,
                    is_folder: true,
                    expanded: true,
                    has_children: !children.is_empty(),
                    action: CommandAction::Send,
                    description: String::new(),
                });
                let child_matched = if self_matches {
                    flatten_all_expanded(children, depth + 1, rows);
                    true
                } else {
                    flatten_matching(children, depth + 1, needle, folder_only, false, rows)
                };
                if self_matches || child_matched {
                    any_matched = true;
                } else {
                    rows.truncate(start);
                }
            }
            CommandNode::Command {
                id,
                name,
                action,
                description,
                ..
            } => {
                let matched = ancestor_matched
                    || (!folder_only && name.to_lowercase().contains(needle));
                if matched {
                    rows.push(FlatRow {
                        id: id.clone(),
                        name: name.clone(),
                        depth,
                        is_folder: false,
                        expanded: false,
                        has_children: false,
                        action: *action,
                        description: description.clone(),
                    });
                    any_matched = true;
                }
            }
        }
    }
    any_matched
}

/// First command id in the flattened view, used when pressing Enter in the filter box.
pub fn first_command_id(rows: &[FlatRow]) -> Option<String> {
    rows.iter()
        .find(|r| !r.is_folder)
        .map(|r| r.id.clone())
}

/// Prepare SecureCRT-compatible send steps for a send-string command.
///
/// - Literal `\r\n` and `\n` (from multi-line pasting) are sent as `\r` (Enter).
/// - Supports SecureCRT escapes `\r`, `\n`, `\t`, `\e`, `\b`, `\0`, `\p`, `\xNN`, `\\`.
/// - Unknown escape sequences (e.g. `\U` in Windows paths) stay literal.
/// - Auto-appends a trailing `\r` unless the content already ends with a newline or `\r`.
pub fn prepare_send_steps(content: &str) -> Vec<SendStep> {
    if content.is_empty() {
        return Vec::new();
    }
    let normalized = content.replace("\r\n", "\r").replace('\n', "\r");
    unescape_steps(&normalized, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_tree() -> Vec<CommandNode> {
        vec![
            CommandNode::Command {
                id: "c1".into(),
                name: "get2".into(),
                action: CommandAction::Send,
                content: "display version".into(),
                description: "Check version".into(),
                extra: Default::default(),
            },
            CommandNode::Folder {
                id: "f1".into(),
                name: "TR369".into(),
                expanded: true,
                children: vec![
                    CommandNode::Command {
                        id: "c2".into(),
                        name: "get".into(),
                        action: CommandAction::Send,
                        content: "usp get".into(),
                        description: String::new(),
                        extra: Default::default(),
                    },
                    CommandNode::Folder {
                        id: "f2".into(),
                        name: "Sub".into(),
                        expanded: false,
                        children: vec![CommandNode::Command {
                            id: "c3".into(),
                            name: "deep_cmd".into(),
                            action: CommandAction::Script,
                            content: "send(\"hi\")".into(),
                            description: "Deep script".into(),
                            extra: Default::default(),
                        }],
                        extra: Default::default(),
                    },
                ],
                extra: Default::default(),
            },
            CommandNode::Folder {
                id: "f3".into(),
                name: "Customer".into(),
                expanded: true,
                children: vec![CommandNode::Command {
                    id: "c4".into(),
                    name: "telnet_device".into(),
                    action: CommandAction::Script,
                    content: "send(\"telnet\")".into(),
                    description: String::new(),
                    extra: Default::default(),
                }],
                extra: Default::default(),
            },
        ]
    }

    #[test]
    fn json_round_trip_and_unknown_fields() {
        let mut store = CommandStore {
            version: 1,
            items: sample_tree(),
        };
        if let CommandNode::Command { extra, .. } = &mut store.items[0] {
            extra.insert("customTag".into(), serde_json::json!("olt"));
        }
        let raw = store.to_json_pretty();
        let back = CommandStore::parse_json(&raw).expect("parse");
        assert_eq!(back.version, 1);
        assert_eq!(back.items.len(), 3);
        match &back.items[0] {
            CommandNode::Command { name, extra, .. } => {
                assert_eq!(name, "get2");
                assert_eq!(extra.get("customTag").and_then(|v| v.as_str()), Some("olt"));
            }
            _ => panic!("expected command"),
        }
    }

    #[test]
    fn filter_plain_and_trailing_slash() {
        let tree = sample_tree();
        // Unfiltered respects collapsed f2
        let flat = flatten_filtered(&tree, "");
        let ids: Vec<&str> = flat.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["c1", "f1", "c2", "f2", "f3", "c4"]);

        // Trailing '/' matches folder names only and expands children
        let by_folder = flatten_filtered(&tree, "sub/");
        let ids: Vec<&str> = by_folder.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["f1", "f2", "c3"]);

        // Trailing '/' should NOT match command name "get2"
        let no_cmd = flatten_filtered(&tree, "get2/");
        assert!(no_cmd.is_empty());

        // Plain query matches deep command even inside collapsed folder
        let deep = flatten_filtered(&tree, "DEEP");
        let ids: Vec<&str> = deep.iter().map(|r| r.id.as_str()).collect();
        assert_eq!(ids, vec!["f1", "f2", "c3"]);
        assert_eq!(first_command_id(&deep).as_deref(), Some("c3"));
    }

    #[test]
    fn move_node_reorder_and_cycle_guard() {
        let mut tree = sample_tree();
        // Cannot move folder into itself or its descendant
        assert!(!move_node(&mut tree, "f1", DropTarget::IntoFolder("f1".into())));
        assert!(!move_node(&mut tree, "f1", DropTarget::IntoFolder("f2".into())));
        assert!(!move_node(&mut tree, "f1", DropTarget::Before("c3".into())));
        // Move c1 after f3
        assert!(move_node(&mut tree, "c1", DropTarget::After("f3".into())));
        assert_eq!(tree.last().unwrap().id(), "c1");
        // Move c1 into f3
        assert!(move_node(&mut tree, "c1", DropTarget::IntoFolder("f3".into())));
        assert_eq!(find_parent_id(&tree, "c1").as_deref(), Some("f3"));
        // Move c1 back out to root before f1
        assert!(move_node(&mut tree, "c1", DropTarget::Before("f1".into())));
        assert_eq!(tree[0].id(), "c1");
    }

    #[test]
    fn copy_cut_paste_and_unique_naming() {
        let mut tree = sample_tree();
        let clip = find_node(&tree, "c1").unwrap().clone();
        let id2 = paste_node(&mut tree, "", &clip, false).unwrap();
        assert_ne!(id2, "c1");
        assert_eq!(find_node(&tree, &id2).unwrap().name(), "get2 (2)");

        let clip2 = find_node(&tree, &id2).unwrap().clone();
        let id3 = paste_node(&mut tree, "", &clip2, false).unwrap();
        assert_eq!(find_node(&tree, &id3).unwrap().name(), "get2 (3)");

        // Cut folder f2 and paste into f3
        let f2_clip = find_node(&tree, "f2").unwrap().clone();
        let moved = paste_node(&mut tree, "f3", &f2_clip, true).unwrap();
        assert_eq!(moved, "f2");
        assert_eq!(find_parent_id(&tree, "f2").as_deref(), Some("f3"));
        // Cycle cut rejected
        let f3_clip = find_node(&tree, "f3").unwrap().clone();
        assert!(paste_node(&mut tree, "f2", &f3_clip, true).is_none());
    }

    #[test]
    fn prepare_send_steps_handles_multiline_and_escapes() {
        assert!(prepare_send_steps("").is_empty());
        // Auto-appends final \r
        assert_eq!(
            prepare_send_steps("display version"),
            vec![SendStep::Bytes(b"display version\r".to_vec())]
        );
        // Does not double-append when ending with literal newline
        assert_eq!(
            prepare_send_steps("cmd1\r\ncmd2\r\n"),
            vec![SendStep::Bytes(b"cmd1\rcmd2\r".to_vec())]
        );
        // Does not double-append when ending with escaped \r
        assert_eq!(
            prepare_send_steps(r"system-view\r"),
            vec![SendStep::Bytes(b"system-view\r".to_vec())]
        );
        // Supports \p pause and keeps unknown escapes literal
        assert_eq!(
            prepare_send_steps(r"cd C:\Users\demo\pdir"),
            vec![
                SendStep::Bytes(br"cd C:\Users\demo".to_vec()),
                SendStep::PauseMs(1000),
                SendStep::Bytes(b"dir\r".to_vec()),
            ]
        );
    }

    #[test]
    fn list_folders_excludes_subtree() {
        let tree = sample_tree();
        let all = list_folders(&tree, None);
        assert_eq!(
            all,
            vec![
                ("f1".into(), "TR369".into()),
                ("f2".into(), "TR369 / Sub".into()),
                ("f3".into(), "Customer".into()),
            ]
        );
        let excl = list_folders(&tree, Some("f1"));
        assert_eq!(excl, vec![("f3".into(), "Customer".into())]);
    }

    #[test]
    fn recursive_folder_copy_assigns_fresh_ids() {
        let mut tree = sample_tree();
        let f1 = find_node(&tree, "f1").unwrap().clone();
        let new_f1_id = paste_node(&mut tree, "", &f1, false).unwrap();
        assert_ne!(new_f1_id, "f1");
        let copied = find_node(&tree, &new_f1_id).unwrap();
        assert_eq!(copied.name(), "TR369 (2)");
        if let CommandNode::Folder { children, .. } = copied {
            assert_eq!(children.len(), 2);
            assert_ne!(children[0].id(), "c2");
            assert_ne!(children[1].id(), "f2");
        } else {
            panic!("expected folder");
        }
    }

    #[test]
    fn target_folder_rename_expand_and_bare_array_parse() {
        let mut tree = sample_tree();
        assert_eq!(target_folder_for_selection(&tree, None), "");
        assert_eq!(target_folder_for_selection(&tree, Some("c1")), "");
        assert_eq!(target_folder_for_selection(&tree, Some("f1")), "f1");
        assert_eq!(target_folder_for_selection(&tree, Some("c2")), "f1");

        assert!(rename_node(&mut tree, "c1", "  get2_new  "));
        assert_eq!(find_node(&tree, "c1").unwrap().name(), "get2_new");
        assert!(!rename_node(&mut tree, "c1", "   "));

        assert_eq!(toggle_folder_expanded(&mut tree, "f2"), Some(true));
        let slash_rows = flatten_filtered(&tree, "/");
        assert!(slash_rows.iter().all(|r| r.id != "c1"));
        assert!(slash_rows.iter().any(|r| r.id == "f1"));

        // Bare JSON array without wrapper object still loads cleanly
        let bare = serde_json::to_string(&tree).unwrap();
        let parsed = CommandStore::parse_json(&bare).expect("parse bare array");
        assert_eq!(parsed.version, COMMANDS_SCHEMA_VERSION);
        assert_eq!(parsed.items.len(), 3);
    }
}
