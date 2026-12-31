use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{
    Align, Color32, Context, EventFilter, FontId, Id, Key, Layout, RichText, ScrollArea, Sense,
    Stroke, Ui, vec2,
};
use filerift_core::{
    ConflictResolution, DirectoryListing, FileConflict, FileEntry, MountPoint, PackFormat,
    ShellOutput, SortField, SortOrder, TransferJob, TransferKind, TransferStep, TransferSummary,
    calculate_dir_size, compare_directories, create_archive, create_directory, create_file,
    default_start_dir, delete_entries, format_archive_path, is_supported_archive,
    list_archive_directory, list_directory, list_mounts, open_terminal_in, open_with_system,
    rename_entry, run_shell_command, split_archive_path, trash_entries,
};

use crate::editor::{EditorAction, EditorState};
use crate::icons::{IconKind, draw_icon, format_bytes, icon_button};
use crate::props_ui::{PropertiesUiState, PropsAction};
use crate::rename_ui::{MultiRenameUiState, RenameUiAction};
use crate::search_ui::{SearchAction, SearchUiState};
use crate::settings::{
    AppSettings, Bookmark, FontFamilyChoice, PaneColors, SessionState, ThemeChoice, apply_settings,
};
use crate::single_instance::SingleInstanceGuard;
use crate::viewer::ViewerState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PaneId {
    Left,
    Right,
}

impl PaneId {
    fn opposite(self) -> Self {
        match self {
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }
}

struct PaneState {
    path: String,
    path_input: String,
    listing: Option<DirectoryListing>,
    cursor: usize,
    selected: HashSet<String>,
    sort_field: SortField,
    sort_order: SortOrder,
    history: Vec<String>,
    history_pos: usize,
    filter: String,
    filter_open: bool,
    filter_focus: bool,
    dir_sizes: HashMap<String, u64>,
    scroll_to_cursor: bool,
}

impl PaneState {
    fn new(start: PathBuf) -> Self {
        let path_str = start.to_string_lossy().into_owned();
        Self {
            path: path_str.clone(),
            path_input: path_str.clone(),
            listing: None,
            cursor: 0,
            selected: HashSet::new(),
            sort_field: SortField::Name,
            sort_order: SortOrder::Asc,
            history: vec![path_str],
            history_pos: 0,
            filter: String::new(),
            filter_open: false,
            filter_focus: false,
            dir_sizes: HashMap::new(),
            scroll_to_cursor: false,
        }
    }

    fn is_in_archive(&self) -> bool {
        split_archive_path(&self.path).is_some()
    }

    fn can_go_back(&self) -> bool {
        self.history_pos > 0
    }

    fn can_go_forward(&self) -> bool {
        self.history_pos + 1 < self.history.len()
    }

    fn record_history(&mut self, path: String) {
        if self.history.get(self.history_pos).map(String::as_str) == Some(path.as_str()) {
            return;
        }
        self.history.truncate(self.history_pos + 1);
        self.history.push(path);
        if self.history.len() > 64 {
            self.history.remove(0);
        }
        self.history_pos = self.history.len() - 1;
    }

    fn visible_entries(&self) -> Vec<&FileEntry> {
        let Some(listing) = &self.listing else {
            return Vec::new();
        };
        let q = self.filter.trim().to_ascii_lowercase();
        if q.is_empty() {
            listing.entries.iter().collect()
        } else {
            listing
                .entries
                .iter()
                .filter(|e| e.is_parent || e.name.to_ascii_lowercase().contains(&q))
                .collect()
        }
    }

    fn cursor_entry(&self) -> Option<&FileEntry> {
        self.visible_entries().into_iter().nth(self.cursor)
    }

    fn reload(&mut self, show_hidden: bool, keep_selection: bool) -> Result<(), String> {
        let listing = if let Some((archive_path, internal_dir)) = split_archive_path(&self.path) {
            list_archive_directory(
                &archive_path,
                &internal_dir,
                self.sort_field,
                self.sort_order,
            )
            .map_err(|e| e.to_string())?
        } else {
            list_directory(
                std::path::Path::new(&self.path),
                show_hidden,
                self.sort_field,
                self.sort_order,
            )
            .map_err(|e| e.to_string())?
        };
        let changed = listing.path != self.path;
        self.path = listing.path.clone();
        self.path_input = listing.path.clone();

        if changed || !keep_selection {
            self.selected.clear();
        } else {
            let valid: HashSet<&str> = listing.entries.iter().map(|e| e.path.as_str()).collect();
            self.selected.retain(|p| valid.contains(p.as_str()));
        }

        self.listing = Some(listing);
        let vis_len = self.visible_entries().len();
        if vis_len == 0 {
            self.cursor = 0;
        } else {
            self.cursor = self.cursor.min(vis_len - 1);
        }
        Ok(())
    }

    fn target_entries(&self) -> Vec<FileEntry> {
        let Some(listing) = &self.listing else {
            return Vec::new();
        };
        if !self.selected.is_empty() {
            return listing
                .entries
                .iter()
                .filter(|e| !e.is_parent && self.selected.contains(&e.path))
                .cloned()
                .collect();
        }
        self.cursor_entry()
            .filter(|e| !e.is_parent)
            .cloned()
            .into_iter()
            .collect()
    }
    fn tab_title(&self) -> String {
        if let Some((archive_path, inner)) = split_archive_path(&self.path) {
            let name = archive_path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "archive".to_string());
            if inner.is_empty() {
                return format!("[{name}]");
            }
            let leaf = inner.rsplit('/').next().unwrap_or(&inner);
            return format!("[{name}]/{leaf}");
        }
        let p = std::path::Path::new(&self.path);
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| self.path.clone())
    }
}

struct PaneTabs {
    tabs: Vec<PaneState>,
    active_tab: usize,
}

impl PaneTabs {
    fn from_paths(paths: &[String], active: usize, fallback: PathBuf, show_hidden: bool) -> Self {
        let mut tabs = Vec::new();
        for p in paths {
            let mut st = PaneState::new(PathBuf::from(p));
            st.path = p.clone();
            st.path_input = p.clone();
            if st.reload(show_hidden, false).is_ok() {
                st.history = vec![st.path.clone()];
                st.history_pos = 0;
                tabs.push(st);
            }
        }
        if tabs.is_empty() {
            let mut first = PaneState::new(fallback);
            let _ = first.reload(show_hidden, false);
            first.history = vec![first.path.clone()];
            first.history_pos = 0;
            tabs.push(first);
        }
        let active_tab = active.min(tabs.len() - 1);
        Self { tabs, active_tab }
    }

    fn tab_paths(&self) -> Vec<String> {
        self.tabs.iter().map(|t| t.path.clone()).collect()
    }

    fn active(&self) -> &PaneState {
        &self.tabs[self.active_tab]
    }

    fn active_mut(&mut self) -> &mut PaneState {
        &mut self.tabs[self.active_tab]
    }

    fn new_tab(&mut self, show_hidden: bool) {
        let cur_path = self.active().path.clone();
        self.new_tab_at(cur_path, show_hidden);
    }

    fn new_tab_at(&mut self, target_path: String, show_hidden: bool) {
        let mut tab = PaneState::new(PathBuf::from(&target_path));
        tab.path = target_path.clone();
        tab.path_input = target_path;
        let _ = tab.reload(show_hidden, false);
        self.tabs.push(tab);
        self.active_tab = self.tabs.len() - 1;
    }

    fn close_tab(&mut self, idx: usize) {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return;
        }
        self.tabs.remove(idx);
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
    }

    fn next_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.active_tab = (self.active_tab + 1) % self.tabs.len();
        }
    }
}

enum ModalState {
    Copy {
        sources: Vec<PathBuf>,
        dest: String,
    },
    Extract {
        archive_path: PathBuf,
        internal_paths: Vec<String>,
        dest: String,
    },
    Pack {
        sources: Vec<PathBuf>,
        dest_dir: PathBuf,
        archive_name: String,
        format: PackFormat,
    },
    Move {
        sources: Vec<PathBuf>,
        dest: String,
    },
    Rename {
        source: PathBuf,
        original_name: String,
        new_name: String,
    },
    MkDir {
        parent: PathBuf,
        name: String,
    },
    NewFile {
        parent: PathBuf,
        name: String,
    },
    Delete {
        targets: Vec<FileEntry>,
        permanent: bool,
    },
}

struct ActiveTransfer {
    job: TransferJob,
    conflict: FileConflict,
    selected_btn: usize,
    just_opened: bool,
}

#[derive(Clone)]
enum ContextAction {
    Open,
    OpenSystem(String),
    View,
    Edit,
    Copy,
    Move,
    Rename,
    Pack,
    CopyPath(String),
    NewFile,
    NewFolder,
    Trash,
    DeletePermanent,
    Properties,
}

#[derive(Clone, Copy)]
struct ContextMenuState {
    pane: PaneId,
    row_idx: usize,
    pos: egui::Pos2,
    selected_item: usize,
}

enum ContextMenuItem {
    Separator,
    Action {
        label: &'static str,
        action: ContextAction,
    },
}

struct Toast {
    message: String,
    is_error: bool,
    expires_at: Instant,
}

pub struct FileRiftApp {
    active: PaneId,
    left: PaneTabs,
    right: PaneTabs,
    mounts: Vec<MountPoint>,
    show_hidden: bool,
    quick_view: bool,
    quick_viewer: ViewerState,
    f3_viewer_open: bool,
    f3_viewer: ViewerState,
    f4_editor: EditorState,
    search_ui: SearchUiState,
    rename_ui: MultiRenameUiState,
    props_ui: PropertiesUiState,
    cmd_input: String,
    cmd_focus_requested: bool,
    cmd_output: Option<ShellOutput>,
    settings: AppSettings,
    settings_open: bool,
    about_open: bool,
    hotlist_open: bool,
    hotlist_label: String,
    theme_source: Option<String>,
    modal: Option<ModalState>,
    modal_just_opened: bool,
    active_transfer: Option<ActiveTransfer>,
    kbd_context_menu: Option<ContextMenuState>,
    context_menu_just_opened: bool,
    last_cursor_pos: Option<egui::Pos2>,
    toast: Option<Toast>,
    instance_guard: Option<SingleInstanceGuard>,
    should_close: bool,
    want_raise: bool,
}

impl FileRiftApp {
    pub fn new(ctx: &Context, instance_guard: Option<SingleInstanceGuard>) -> Self {
        let settings = AppSettings::load();
        let theme_source = apply_settings(ctx, &settings);
        let start = default_start_dir();
        let mounts = list_mounts();
        let show_hidden = settings.show_hidden;

        let (left, right) = if let Some(sess) = SessionState::load() {
            (
                PaneTabs::from_paths(
                    &sess.left_tabs,
                    sess.left_active,
                    start.clone(),
                    show_hidden,
                ),
                PaneTabs::from_paths(&sess.right_tabs, sess.right_active, start, show_hidden),
            )
        } else {
            (
                PaneTabs::from_paths(&[], 0, start.clone(), show_hidden),
                PaneTabs::from_paths(&[], 0, start, show_hidden),
            )
        };

        Self {
            active: PaneId::Left,
            left,
            right,
            mounts,
            show_hidden,
            quick_view: false,
            quick_viewer: ViewerState::default(),
            f3_viewer_open: false,
            f3_viewer: ViewerState::default(),
            f4_editor: EditorState::default(),
            search_ui: SearchUiState::default(),
            rename_ui: MultiRenameUiState::default(),
            props_ui: PropertiesUiState::default(),
            cmd_input: String::new(),
            cmd_focus_requested: false,
            cmd_output: None,
            settings,
            settings_open: false,
            about_open: false,
            hotlist_open: false,
            hotlist_label: String::new(),
            theme_source,
            modal: None,
            modal_just_opened: false,
            active_transfer: None,
            kbd_context_menu: None,
            context_menu_just_opened: false,
            last_cursor_pos: None,
            toast: None,
            instance_guard,
            should_close: false,
            want_raise: false,
        }
    }

    pub fn should_close(&self) -> bool {
        self.should_close
    }

    pub fn take_raise_request(&mut self) -> bool {
        std::mem::take(&mut self.want_raise)
    }

    pub fn trigger_context_menu(&mut self, ctx: &Context) {
        if self.f4_editor.open
            || self.search_ui.open
            || self.rename_ui.open
            || self.props_ui.open
            || self.cmd_output.is_some()
            || self.settings_open
            || self.about_open
            || self.hotlist_open
            || self.f3_viewer_open
            || self.modal.is_some()
            || self.active_transfer.is_some()
        {
            return;
        }
        let allowed_inputs = Self::allowed_text_input_ids();
        let text_input_focused =
            ctx.memory(|m| m.focused().is_some_and(|id| allowed_inputs.contains(&id)));
        if text_input_focused {
            return;
        }
        let active = self.active;
        let idx = self.pane(active).cursor;
        let pos = self
            .last_cursor_pos
            .unwrap_or_else(|| ctx.screen_rect().center());
        self.kbd_context_menu = Some(ContextMenuState {
            pane: active,
            row_idx: idx,
            pos,
            selected_item: 0,
        });
        self.context_menu_just_opened = true;
    }

    fn save_session(&self) {
        let session = SessionState {
            left_tabs: self.left.tab_paths(),
            left_active: self.left.active_tab,
            right_tabs: self.right.tab_paths(),
            right_active: self.right.active_tab,
        };
        let _ = session.save();
    }

    fn tabs(&self, id: PaneId) -> &PaneTabs {
        match id {
            PaneId::Left => &self.left,
            PaneId::Right => &self.right,
        }
    }

    fn tabs_mut(&mut self, id: PaneId) -> &mut PaneTabs {
        match id {
            PaneId::Left => &mut self.left,
            PaneId::Right => &mut self.right,
        }
    }

    fn pane(&self, id: PaneId) -> &PaneState {
        self.tabs(id).active()
    }

    fn pane_mut(&mut self, id: PaneId) -> &mut PaneState {
        self.tabs_mut(id).active_mut()
    }

    fn set_toast(&mut self, message: impl Into<String>, is_error: bool) {
        self.toast = Some(Toast {
            message: message.into(),
            is_error,
            expires_at: Instant::now() + Duration::from_secs(3),
        });
    }

    fn refresh_both(&mut self, keep_selection: bool) {
        let hidden = self.show_hidden;
        if let Err(err) = self.left.active_mut().reload(hidden, keep_selection) {
            self.set_toast(err, true);
        }
        if let Err(err) = self.right.active_mut().reload(hidden, keep_selection) {
            self.set_toast(err, true);
        }
    }

    fn navigate(&mut self, id: PaneId, target: String) {
        self.navigate_internal(id, target, true);
    }

    fn navigate_internal(&mut self, id: PaneId, target: String, push_history: bool) {
        let hidden = self.show_hidden;
        let pane = self.pane_mut(id);
        let prev = pane.path.clone();
        pane.path = target;
        pane.cursor = 0;
        pane.filter.clear();
        pane.filter_open = false;
        match pane.reload(hidden, false) {
            Ok(()) => {
                if push_history {
                    let resolved = pane.path.clone();
                    pane.record_history(resolved);
                }
                self.save_session();
            }
            Err(err) => {
                pane.path = prev;
                self.set_toast(err, true);
            }
        }
    }

    fn go_back(&mut self, id: PaneId) {
        let target = {
            let pane = self.pane_mut(id);
            if !pane.can_go_back() {
                return;
            }
            pane.history_pos -= 1;
            pane.history[pane.history_pos].clone()
        };
        self.navigate_internal(id, target, false);
    }

    fn go_forward(&mut self, id: PaneId) {
        let target = {
            let pane = self.pane_mut(id);
            if !pane.can_go_forward() {
                return;
            }
            pane.history_pos += 1;
            pane.history[pane.history_pos].clone()
        };
        self.navigate_internal(id, target, false);
    }

    fn open_hotlist(&mut self) {
        self.hotlist_label = self.pane(self.active).tab_title();
        self.hotlist_open = true;
    }

    fn activate_cursor(&mut self, id: PaneId) {
        let entry = self.pane(id).cursor_entry().cloned();
        let Some(entry) = entry else {
            return;
        };
        if entry.is_dir {
            self.navigate(id, entry.path);
        } else if !self.pane(id).is_in_archive()
            && is_supported_archive(std::path::Path::new(&entry.path))
        {
            let vfs_root = format_archive_path(std::path::Path::new(&entry.path), "");
            self.navigate(id, vfs_root);
        } else if !self.pane(id).is_in_archive()
            && let Err(err) = open_with_system(std::path::Path::new(&entry.path))
        {
            self.set_toast(format!("Could not open file: {err}"), true);
        }
    }

    fn open_copy_modal(&mut self) {
        let opposite = self.pane(self.active.opposite());
        if opposite.is_in_archive() {
            self.set_toast(
                "Opposite pane is inside an archive. Navigate to a real folder first.",
                true,
            );
            return;
        }
        let dest = opposite.path.clone();

        if let Some((archive_path, _)) = split_archive_path(&self.pane(self.active).path) {
            let targets = self.pane(self.active).target_entries();
            let internal_paths: Vec<String> = targets
                .into_iter()
                .filter_map(|e| split_archive_path(&e.path).map(|(_, inner)| inner))
                .collect();
            self.modal = Some(ModalState::Extract {
                archive_path,
                internal_paths,
                dest,
            });
            self.modal_just_opened = true;
            return;
        }

        let targets = self.pane(self.active).target_entries();
        if targets.is_empty() {
            self.set_toast("No items selected to copy.", true);
            return;
        }
        self.modal = Some(ModalState::Copy {
            sources: targets.into_iter().map(|e| PathBuf::from(e.path)).collect(),
            dest,
        });
        self.modal_just_opened = true;
    }

    fn open_pack_modal(&mut self) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast("Cannot pack while inside an archive.", true);
            return;
        }
        let opposite = self.pane(self.active.opposite());
        if opposite.is_in_archive() {
            self.set_toast(
                "Switch opposite pane to a real folder to save the archive.",
                true,
            );
            return;
        }
        let targets = self.pane(self.active).target_entries();
        if targets.is_empty() {
            self.set_toast("Select one or more items to pack.", true);
            return;
        }
        let default_stem = if targets.len() == 1 {
            targets[0].name.clone()
        } else {
            "archive".to_string()
        };
        self.modal = Some(ModalState::Pack {
            sources: targets.into_iter().map(|e| PathBuf::from(e.path)).collect(),
            dest_dir: PathBuf::from(&opposite.path),
            archive_name: default_stem,
            format: PackFormat::Zip,
        });
        self.modal_just_opened = true;
    }

    fn open_move_modal(&mut self) {
        if self.pane(self.active).is_in_archive()
            || self.pane(self.active.opposite()).is_in_archive()
        {
            self.set_toast("Archives are read-only for Move. Use F5 to extract.", true);
            return;
        }
        let targets = self.pane(self.active).target_entries();
        if targets.is_empty() {
            self.set_toast("No items selected to move.", true);
            return;
        }
        let dest = self.pane(self.active.opposite()).path.clone();
        self.modal = Some(ModalState::Move {
            sources: targets.into_iter().map(|e| PathBuf::from(e.path)).collect(),
            dest,
        });
        self.modal_just_opened = true;
    }

    fn open_rename_modal(&mut self) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast("Cannot rename entries inside an archive.", true);
            return;
        }
        let entry = self
            .pane(self.active)
            .cursor_entry()
            .filter(|e| !e.is_parent)
            .cloned();
        let Some(entry) = entry else {
            self.set_toast("Select a file or folder to rename.", true);
            return;
        };
        self.modal = Some(ModalState::Rename {
            source: PathBuf::from(entry.path),
            original_name: entry.name.clone(),
            new_name: entry.name,
        });
        self.modal_just_opened = true;
    }

    fn open_mkdir_modal(&mut self) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast("Cannot create directories inside an archive.", true);
            return;
        }
        let parent = PathBuf::from(&self.pane(self.active).path);
        self.modal = Some(ModalState::MkDir {
            parent,
            name: String::new(),
        });
        self.modal_just_opened = true;
    }

    fn open_new_file_modal(&mut self) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast("Cannot create files inside an archive.", true);
            return;
        }
        let parent = PathBuf::from(&self.pane(self.active).path);
        self.modal = Some(ModalState::NewFile {
            parent,
            name: String::new(),
        });
        self.modal_just_opened = true;
    }

    fn open_delete_modal(&mut self, permanent: bool) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast("Cannot delete entries inside an archive.", true);
            return;
        }
        let targets = self.pane(self.active).target_entries();
        if targets.is_empty() {
            self.set_toast("No items selected to delete.", true);
            return;
        }
        self.modal = Some(ModalState::Delete { targets, permanent });
        self.modal_just_opened = true;
    }

    fn open_f3_viewer(&mut self, ctx: &Context) {
        let entry = self.pane(self.active).cursor_entry().cloned();
        let Some(entry) = entry else {
            self.set_toast("No file selected to view.", true);
            return;
        };
        if entry.is_dir || entry.is_parent {
            self.set_toast("Select a file to open in F3 Viewer.", true);
            return;
        }
        self.f3_viewer.clear();
        self.f3_viewer.load_if_needed(ctx, &entry.path, "f3_viewer");
        self.f3_viewer_open = true;
    }

    fn open_f4_editor(&mut self) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast(
                "Cannot edit files inside an archive. Extract with F5 first.",
                true,
            );
            return;
        }
        let entry = self.pane(self.active).cursor_entry().cloned();
        let Some(entry) = entry else {
            self.set_toast("No file selected to edit.", true);
            return;
        };
        if entry.is_dir || entry.is_parent {
            self.set_toast("Select a file to open in F4 Editor.", true);
            return;
        }
        if let Err(err) = self.f4_editor.open_file(std::path::Path::new(&entry.path)) {
            self.set_toast(err, true);
        }
    }

    fn open_search_window(&mut self) {
        let dir = if let Some((archive_path, _)) = split_archive_path(&self.pane(self.active).path)
        {
            archive_path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| "/".to_string())
        } else {
            self.pane(self.active).path.clone()
        };
        self.search_ui.open_for_dir(dir, self.show_hidden);
    }

    fn open_multi_rename(&mut self) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast("Cannot batch-rename entries inside an archive.", true);
            return;
        }
        let targets = self.pane(self.active).target_entries();
        if targets.is_empty() {
            self.set_toast("Select one or more files for Multi-Rename (Ctrl+M).", true);
            return;
        }
        let paths: Vec<PathBuf> = targets.into_iter().map(|e| PathBuf::from(e.path)).collect();
        self.rename_ui.open_with(paths);
    }

    fn run_compare_directories(&mut self) {
        let left_entries = self
            .left
            .active()
            .listing
            .as_ref()
            .map(|l| l.entries.clone())
            .unwrap_or_default();
        let right_entries = self
            .right
            .active()
            .listing
            .as_ref()
            .map(|l| l.entries.clone())
            .unwrap_or_default();

        let (left_diff, right_diff) = compare_directories(&left_entries, &right_entries);
        let l_cnt = left_diff.len();
        let r_cnt = right_diff.len();
        self.left.active_mut().selected = left_diff;
        self.right.active_mut().selected = right_diff;
        if l_cnt == 0 && r_cnt == 0 {
            self.set_toast("Directories match (no differing files found).", false);
        } else {
            self.set_toast(
                format!("Compare: {l_cnt} unique/newer on Left, {r_cnt} on Right."),
                false,
            );
        }
    }

    fn open_properties(&mut self) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast(
                "Properties are only available for local filesystem items.",
                true,
            );
            return;
        }
        let entry = self
            .pane(self.active)
            .cursor_entry()
            .filter(|e| !e.is_parent)
            .cloned();
        let Some(entry) = entry else {
            self.set_toast("Select a file or folder for Properties (Alt+Enter).", true);
            return;
        };
        if let Err(err) = self.props_ui.open_for(std::path::Path::new(&entry.path)) {
            self.set_toast(err, true);
        }
    }

    fn calculate_active_folder_sizes(&mut self) {
        if self.pane(self.active).is_in_archive() {
            self.set_toast(
                "Folder size calculation is only available outside archives.",
                true,
            );
            return;
        }
        let dirs: Vec<String> = self
            .pane(self.active)
            .visible_entries()
            .into_iter()
            .filter(|e| e.is_dir && !e.is_parent)
            .map(|e| e.path.clone())
            .collect();
        let mut total = 0u64;
        let mut count = 0usize;
        for d in dirs {
            if let Ok(sum) = calculate_dir_size(std::path::Path::new(&d)) {
                self.pane_mut(self.active).dir_sizes.insert(d, sum.bytes);
                total += sum.bytes;
                count += 1;
            }
        }
        self.set_toast(
            format!("Calculated {count} folder(s): {}", format_bytes(total)),
            false,
        );
    }

    fn open_terminal_here(&mut self) {
        let dir = if let Some((archive_path, _)) = split_archive_path(&self.pane(self.active).path)
        {
            archive_path
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"))
        } else {
            PathBuf::from(&self.pane(self.active).path)
        };
        if let Err(err) = open_terminal_in(&dir) {
            self.set_toast(err.to_string(), true);
        }
    }

    fn execute_command_line(&mut self) {
        let cmd = self.cmd_input.trim().to_string();
        if cmd.is_empty() {
            return;
        }
        let dir = if let Some((archive_path, _)) = split_archive_path(&self.pane(self.active).path)
        {
            archive_path
                .parent()
                .map(PathBuf::from)
                .unwrap_or_else(|| PathBuf::from("/"))
        } else {
            PathBuf::from(&self.pane(self.active).path)
        };
        self.cmd_input.clear();
        match run_shell_command(&dir, &cmd) {
            Ok(out) => {
                self.refresh_both(true);
                if out.stdout.trim().is_empty() && out.stderr.trim().is_empty() {
                    self.set_toast(
                        format!("Ran `{cmd}` (exit {})", out.exit_code),
                        out.exit_code != 0,
                    );
                } else {
                    self.cmd_output = Some(out);
                }
            }
            Err(err) => self.set_toast(err.to_string(), true),
        }
    }

    fn pane_focus_id() -> Id {
        Id::new("filerift_pane_focus")
    }

    fn allowed_text_input_ids() -> [Id; 5] {
        [
            Id::new("path_input_left"),
            Id::new("path_input_right"),
            Id::new("filter_input_left"),
            Id::new("filter_input_right"),
            Id::new("cmd_line_input"),
        ]
    }

    fn handle_shortcuts(&mut self, ctx: &Context) {
        if self.f4_editor.open
            || self.search_ui.open
            || self.rename_ui.open
            || self.props_ui.open
            || self.cmd_output.is_some()
            || self.settings_open
            || self.about_open
            || self.hotlist_open
        {
            if self.cmd_output.is_some() && ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.cmd_output = None;
            }
            if self.settings_open && ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.settings_open = false;
            }
            if self.about_open && ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.about_open = false;
            }
            if self.hotlist_open && ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.hotlist_open = false;
            }
            return;
        }
        if self.f3_viewer_open {
            if ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::F3)) {
                self.f3_viewer_open = false;
            }
            return;
        }
        if self.modal.is_some() {
            return;
        }
        if self.active_transfer.is_some() {
            let pane_focus = Self::pane_focus_id();
            let lock = EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            };
            ctx.memory_mut(|m| {
                m.request_focus(pane_focus);
                m.set_focus_lock_filter(pane_focus, lock);
            });
            return;
        }
        if self.kbd_context_menu.is_some() {
            let pane_focus = Self::pane_focus_id();
            let menu_lock = EventFilter {
                tab: true,
                horizontal_arrows: true,
                vertical_arrows: true,
                escape: true,
            };
            ctx.memory_mut(|m| {
                m.request_focus(pane_focus);
                m.set_focus_lock_filter(pane_focus, menu_lock);
            });
            return;
        }

        let pane_focus = Self::pane_focus_id();
        let allowed_inputs = Self::allowed_text_input_ids();
        let pane_lock = EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: false,
        };

        // Never let toolbar buttons, tabs, mounts, or headers hold keyboard focus.
        // Only the 5 explicit text inputs or our file-pane focus anchor may hold focus.
        ctx.memory_mut(|m| {
            let keep_text_focus = m.focused().is_some_and(|id| allowed_inputs.contains(&id));
            if !keep_text_focus {
                m.request_focus(pane_focus);
                m.set_focus_lock_filter(pane_focus, pane_lock);
            }
        });

        // Tab MUST always switch strictly between Left and Right file panes
        let tab_consumed = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::NONE, Key::Tab)
                || i.consume_key(egui::Modifiers::SHIFT, Key::Tab)
        });
        if tab_consumed {
            self.active = self.active.opposite();
            self.pane_mut(self.active).scroll_to_cursor = true;
            ctx.memory_mut(|m| {
                m.request_focus(pane_focus);
                m.set_focus_lock_filter(pane_focus, pane_lock);
            });
            return;
        }

        // Ctrl+Down focuses the bottom Command Line bar (Double Commander behavior)
        let ctrl_down_consumed = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::CTRL, Key::ArrowDown)
                || i.consume_key(egui::Modifiers::COMMAND, Key::ArrowDown)
        });
        if ctrl_down_consumed {
            self.cmd_focus_requested = true;
            return;
        }

        let text_input_focused =
            ctx.memory(|m| m.focused().is_some_and(|id| allowed_inputs.contains(&id)));
        if text_input_focused {
            return;
        }

        // Ctrl+Up opens a new tab in the active pane (into highlighted folder/archive, or current dir)
        let ctrl_up_consumed = ctx.input_mut(|i| {
            i.consume_key(egui::Modifiers::CTRL, Key::ArrowUp)
                || i.consume_key(egui::Modifiers::COMMAND, Key::ArrowUp)
        });
        if ctrl_up_consumed {
            let active = self.active;
            let hidden = self.show_hidden;
            let target_path = self.pane(active).cursor_entry().and_then(|entry| {
                if entry.is_parent {
                    None
                } else if entry.is_dir {
                    Some(entry.path.clone())
                } else if !self.pane(active).is_in_archive()
                    && is_supported_archive(std::path::Path::new(&entry.path))
                {
                    Some(format_archive_path(std::path::Path::new(&entry.path), ""))
                } else {
                    None
                }
            });
            if let Some(path) = target_path {
                self.tabs_mut(active).new_tab_at(path, hidden);
            } else {
                self.tabs_mut(active).new_tab(hidden);
            }
            self.save_session();
            return;
        }

        let active = self.active;
        let (
            down,
            up,
            shift_down,
            shift_up,
            space,
            ctrl_a,
            esc,
            enter,
            back,
            f3,
            f4,
            shift_f4,
            f5,
            alt_f5,
            f6,
            shift_f6,
            f7,
            alt_f7,
            f8,
            shift_f8,
            shift_f10,
            ctrl_q,
            ctrl_h,
            ctrl_r,
            ctrl_u,
            ctrl_t,
            ctrl_w,
            ctrl_pgdn,
            ctrl_comma,
            ctrl_d,
            alt_left,
            alt_right,
            slash,
            ctrl_m,
            shift_f2,
            alt_enter,
            alt_shift_enter,
            f9,
            page_down,
            page_up,
            home_key,
            end_key,
        ) = ctx.input(|i| {
            let ctrl = i.modifiers.ctrl || i.modifiers.command;
            (
                !ctrl && !i.modifiers.shift && i.key_pressed(Key::ArrowDown),
                !ctrl && !i.modifiers.shift && i.key_pressed(Key::ArrowUp),
                !ctrl && i.modifiers.shift && i.key_pressed(Key::ArrowDown),
                !ctrl && i.modifiers.shift && i.key_pressed(Key::ArrowUp),
                i.key_pressed(Key::Space) || i.key_pressed(Key::Insert),
                ctrl && i.key_pressed(Key::A),
                i.key_pressed(Key::Escape),
                !i.modifiers.alt && i.key_pressed(Key::Enter),
                i.key_pressed(Key::Backspace),
                i.key_pressed(Key::F3),
                !i.modifiers.shift && i.key_pressed(Key::F4),
                i.modifiers.shift && i.key_pressed(Key::F4),
                !i.modifiers.alt && i.key_pressed(Key::F5),
                i.modifiers.alt && i.key_pressed(Key::F5),
                !i.modifiers.shift && i.key_pressed(Key::F6),
                i.modifiers.shift && i.key_pressed(Key::F6),
                !i.modifiers.alt && i.key_pressed(Key::F7),
                i.modifiers.alt && i.key_pressed(Key::F7),
                !i.modifiers.shift && (i.key_pressed(Key::F8) || i.key_pressed(Key::Delete)),
                i.modifiers.shift && (i.key_pressed(Key::F8) || i.key_pressed(Key::Delete)),
                i.modifiers.shift && i.key_pressed(Key::F10),
                ctrl && i.key_pressed(Key::Q),
                ctrl && i.key_pressed(Key::H),
                ctrl && i.key_pressed(Key::R),
                ctrl && i.key_pressed(Key::U),
                ctrl && i.key_pressed(Key::T),
                ctrl && i.key_pressed(Key::W),
                ctrl && i.key_pressed(Key::PageDown),
                ctrl && i.key_pressed(Key::Comma),
                ctrl && i.key_pressed(Key::D),
                i.modifiers.alt && i.key_pressed(Key::ArrowLeft),
                i.modifiers.alt && i.key_pressed(Key::ArrowRight),
                !ctrl && !i.modifiers.alt && i.key_pressed(Key::Slash),
                ctrl && i.key_pressed(Key::M),
                i.modifiers.shift && i.key_pressed(Key::F2),
                i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::Enter),
                i.modifiers.alt && i.modifiers.shift && i.key_pressed(Key::Enter),
                i.key_pressed(Key::F9),
                !ctrl && i.key_pressed(Key::PageDown),
                !ctrl && i.key_pressed(Key::PageUp),
                !ctrl && i.key_pressed(Key::Home),
                !ctrl && i.key_pressed(Key::End),
            )
        });

        if down {
            let pane = self.pane_mut(active);
            let len = pane.visible_entries().len();
            if len > 0 {
                pane.cursor = (pane.cursor + 1).min(len - 1);
                pane.scroll_to_cursor = true;
            }
        }
        if up {
            let pane = self.pane_mut(active);
            pane.cursor = pane.cursor.saturating_sub(1);
            pane.scroll_to_cursor = true;
        }
        if shift_down {
            let pane = self.pane_mut(active);
            let len = pane.visible_entries().len();
            if let Some(entry) = pane.cursor_entry().cloned() {
                if !entry.is_parent {
                    if pane.selected.contains(&entry.path) {
                        pane.selected.remove(&entry.path);
                    } else {
                        pane.selected.insert(entry.path);
                    }
                }
                if len > 0 {
                    pane.cursor = (pane.cursor + 1).min(len - 1);
                    pane.scroll_to_cursor = true;
                }
            }
        }
        if shift_up {
            let pane = self.pane_mut(active);
            if let Some(entry) = pane.cursor_entry().cloned() {
                if !entry.is_parent {
                    if pane.selected.contains(&entry.path) {
                        pane.selected.remove(&entry.path);
                    } else {
                        pane.selected.insert(entry.path);
                    }
                }
                pane.cursor = pane.cursor.saturating_sub(1);
                pane.scroll_to_cursor = true;
            }
        }
        if shift_f10 {
            self.trigger_context_menu(ctx);
            return;
        }
        if page_down {
            let pane = self.pane_mut(active);
            let len = pane.visible_entries().len();
            if len > 0 {
                pane.cursor = (pane.cursor + 15).min(len - 1);
                pane.scroll_to_cursor = true;
            }
        }
        if page_up {
            let pane = self.pane_mut(active);
            pane.cursor = pane.cursor.saturating_sub(15);
            pane.scroll_to_cursor = true;
        }
        if home_key {
            let pane = self.pane_mut(active);
            pane.cursor = 0;
            pane.scroll_to_cursor = true;
        }
        if end_key {
            let pane = self.pane_mut(active);
            let len = pane.visible_entries().len();
            if len > 0 {
                pane.cursor = len - 1;
                pane.scroll_to_cursor = true;
            }
        }
        if space {
            let pane = self.pane_mut(active);
            let len = pane.visible_entries().len();
            if let Some(entry) = pane.cursor_entry().cloned() {
                if !entry.is_parent {
                    if pane.selected.contains(&entry.path) {
                        pane.selected.remove(&entry.path);
                    } else {
                        pane.selected.insert(entry.path);
                    }
                }
                if len > 0 {
                    pane.cursor = (pane.cursor + 1).min(len - 1);
                    pane.scroll_to_cursor = true;
                }
            }
        }
        if ctrl_a {
            let pane = self.pane_mut(active);
            let paths: Vec<String> = pane
                .visible_entries()
                .into_iter()
                .filter(|e| !e.is_parent)
                .map(|e| e.path.clone())
                .collect();
            for p in paths {
                pane.selected.insert(p);
            }
        }
        if esc {
            let pane = self.pane_mut(active);
            if pane.filter_open || !pane.filter.is_empty() {
                pane.filter.clear();
                pane.filter_open = false;
            } else {
                pane.selected.clear();
            }
        }
        if enter {
            self.activate_cursor(active);
        }
        if back {
            let parent = self
                .pane(active)
                .listing
                .as_ref()
                .and_then(|l| l.parent.clone());
            if let Some(parent) = parent {
                self.navigate(active, parent);
            }
        }
        if f3 {
            self.open_f3_viewer(ctx);
        }
        if shift_f4 {
            self.open_new_file_modal();
        } else if f4 {
            self.open_f4_editor();
        }
        if alt_f5 {
            self.open_pack_modal();
        } else if f5 {
            self.open_copy_modal();
        }
        if shift_f6 {
            self.open_rename_modal();
        } else if f6 {
            self.open_move_modal();
        }
        if alt_f7 {
            self.open_search_window();
        } else if f7 {
            self.open_mkdir_modal();
        }
        if shift_f8 {
            self.open_delete_modal(true);
        } else if f8 {
            self.open_delete_modal(false);
        }
        if ctrl_q {
            self.quick_view = !self.quick_view;
        }
        if ctrl_h {
            self.show_hidden = !self.show_hidden;
            self.refresh_both(true);
        }
        if ctrl_r {
            let hidden = self.show_hidden;
            if let Err(err) = self.pane_mut(active).reload(hidden, true) {
                self.set_toast(err, true);
            }
        }
        if ctrl_u {
            let left_path = self.left.active().path.clone();
            let right_path = self.right.active().path.clone();
            self.navigate(PaneId::Left, right_path);
            self.navigate(PaneId::Right, left_path);
        }
        if ctrl_t {
            let hidden = self.show_hidden;
            self.tabs_mut(active).new_tab(hidden);
            self.save_session();
        }
        if ctrl_w {
            let idx = self.tabs(active).active_tab;
            self.tabs_mut(active).close_tab(idx);
            self.save_session();
        }
        if ctrl_pgdn {
            self.tabs_mut(active).next_tab();
            self.save_session();
        }
        if ctrl_comma {
            self.settings_open = true;
        }
        if ctrl_d {
            self.open_hotlist();
        }
        if alt_left {
            self.go_back(active);
        }
        if alt_right {
            self.go_forward(active);
        }
        if slash {
            let pane = self.pane_mut(active);
            pane.filter_open = true;
            pane.filter_focus = true;
        }
        if ctrl_m {
            self.open_multi_rename();
        }
        if shift_f2 {
            self.run_compare_directories();
        }
        if alt_enter {
            self.open_properties();
        }
        if alt_shift_enter {
            self.calculate_active_folder_sizes();
        }
        if f9 {
            self.open_terminal_here();
        }
    }

    fn render_menu_bar(&mut self, ctx: &Context, ui: &mut Ui) {
        egui::menu::bar(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("View (F3)").clicked() {
                    ui.close_menu();
                    self.open_f3_viewer(ctx);
                }
                if ui.button("Edit (F4)").clicked() {
                    ui.close_menu();
                    self.open_f4_editor();
                }
                if ui.button("New File... (Shift+F4)").clicked() {
                    ui.close_menu();
                    self.open_new_file_modal();
                }
                if ui.button("Find Files... (Alt+F7)").clicked() {
                    ui.close_menu();
                    self.open_search_window();
                }
                ui.separator();
                if ui.button("Copy / Extract (F5)").clicked() {
                    ui.close_menu();
                    self.open_copy_modal();
                }
                if ui.button("Pack Archive... (Alt+F5)").clicked() {
                    ui.close_menu();
                    self.open_pack_modal();
                }
                if ui.button("Move (F6)").clicked() {
                    ui.close_menu();
                    self.open_move_modal();
                }
                if ui.button("Rename (Shift+F6)").clicked() {
                    ui.close_menu();
                    self.open_rename_modal();
                }
                if ui.button("Multi-Rename Tool... (Ctrl+M)").clicked() {
                    ui.close_menu();
                    self.open_multi_rename();
                }
                if ui.button("New Folder (F7)").clicked() {
                    ui.close_menu();
                    self.open_mkdir_modal();
                }
                if ui.button("Move to Trash (F8)").clicked() {
                    ui.close_menu();
                    self.open_delete_modal(false);
                }
                if ui.button("Delete Permanently (Shift+F8)").clicked() {
                    ui.close_menu();
                    self.open_delete_modal(true);
                }
                ui.separator();
                if ui.button("Properties... (Alt+Enter)").clicked() {
                    ui.close_menu();
                    self.open_properties();
                }
                if ui.button("Open Terminal Here (F9)").clicked() {
                    ui.close_menu();
                    self.open_terminal_here();
                }
                ui.separator();
                if ui.button("Quit").clicked() {
                    ui.close_menu();
                    self.should_close = true;
                }
            });

            ui.menu_button("View", |ui| {
                if ui.button("Refresh Active Pane (Ctrl+R)").clicked() {
                    ui.close_menu();
                    let hidden = self.show_hidden;
                    if let Err(err) = self.pane_mut(self.active).reload(hidden, true) {
                        self.set_toast(err, true);
                    }
                }
                if ui
                    .checkbox(&mut self.show_hidden, "Show Hidden Files (Ctrl+H)")
                    .changed()
                {
                    ui.close_menu();
                    self.settings.show_hidden = self.show_hidden;
                    let _ = self.settings.save();
                    self.refresh_both(true);
                }
                if ui
                    .checkbox(&mut self.quick_view, "Quick Preview (Ctrl+Q)")
                    .changed()
                {
                    ui.close_menu();
                }
                if ui.button("Swap Panes (Ctrl+U)").clicked() {
                    ui.close_menu();
                    let left_path = self.left.active().path.clone();
                    let right_path = self.right.active().path.clone();
                    self.navigate(PaneId::Left, right_path);
                    self.navigate(PaneId::Right, left_path);
                }
                if ui.button("Compare Directories (Shift+F2)").clicked() {
                    ui.close_menu();
                    self.run_compare_directories();
                }
                if ui
                    .button("Calculate Folder Sizes (Alt+Shift+Enter)")
                    .clicked()
                {
                    ui.close_menu();
                    self.calculate_active_folder_sizes();
                }
            });

            ui.menu_button("Tabs", |ui| {
                if ui.button("New Tab (Ctrl+T / Ctrl+Up)").clicked() {
                    ui.close_menu();
                    let hidden = self.show_hidden;
                    self.tabs_mut(self.active).new_tab(hidden);
                }
                let can_close = self.tabs(self.active).tabs.len() > 1;
                if ui
                    .add_enabled(can_close, egui::Button::new("Close Tab (Ctrl+W)"))
                    .clicked()
                {
                    ui.close_menu();
                    let idx = self.tabs(self.active).active_tab;
                    self.tabs_mut(self.active).close_tab(idx);
                }
                if ui
                    .add_enabled(can_close, egui::Button::new("Next Tab (Ctrl+PgDn)"))
                    .clicked()
                {
                    ui.close_menu();
                    self.tabs_mut(self.active).next_tab();
                }
            });

            ui.menu_button("Bookmarks", |ui| {
                if ui.button("Directory Hotlist... (Ctrl+D)").clicked() {
                    ui.close_menu();
                    self.open_hotlist();
                }
                if ui.button("Quick Filter (/)").clicked() {
                    ui.close_menu();
                    let pane = self.pane_mut(self.active);
                    pane.filter_open = true;
                    pane.filter_focus = true;
                }
                if !self.settings.bookmarks.is_empty() {
                    ui.separator();
                    let mut jump_bm: Option<String> = None;
                    for bm in &self.settings.bookmarks {
                        if ui
                            .button(format!("★ {}", bm.label))
                            .on_hover_text(&bm.path)
                            .clicked()
                        {
                            jump_bm = Some(bm.path.clone());
                            ui.close_menu();
                        }
                    }
                    if let Some(target) = jump_bm {
                        self.navigate(self.active, target);
                    }
                }
            });

            ui.menu_button("Settings", |ui| {
                if ui.button("Preferences... (Ctrl+,)").clicked() {
                    ui.close_menu();
                    self.settings_open = true;
                }
                ui.menu_button("Theme", |ui| {
                    for (choice, label) in [
                        (ThemeChoice::System, "System (Qt6)"),
                        (ThemeChoice::Light, "Light"),
                        (ThemeChoice::Dark, "Dark"),
                    ] {
                        if ui
                            .selectable_value(&mut self.settings.theme, choice, label)
                            .clicked()
                        {
                            ui.close_menu();
                            self.theme_source = apply_settings(ctx, &self.settings);
                            let _ = self.settings.save();
                        }
                    }
                });
                ui.separator();
                if ui.button("Reset to Defaults").clicked() {
                    ui.close_menu();
                    self.settings = AppSettings::default();
                    self.show_hidden = self.settings.show_hidden;
                    self.theme_source = apply_settings(ctx, &self.settings);
                    let _ = self.settings.save();
                    self.refresh_both(true);
                    self.set_toast("Settings reset to defaults.", false);
                }
            });

            ui.menu_button("Help", |ui| {
                if ui.button("About FileRift").clicked() {
                    ui.close_menu();
                    self.about_open = true;
                }
            });
        });
    }

    fn render_toolbar(&mut self, ctx: &Context, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if icon_button(
                ui,
                IconKind::Refresh,
                "Refresh",
                false,
                "Refresh active pane (Ctrl+R)",
            )
            .clicked()
            {
                let hidden = self.show_hidden;
                if let Err(err) = self.pane_mut(self.active).reload(hidden, true) {
                    self.set_toast(err, true);
                }
            }

            let hidden_icon = if self.show_hidden {
                IconKind::Eye
            } else {
                IconKind::EyeOff
            };
            let hidden_label = if self.show_hidden {
                "Hidden: On"
            } else {
                "Hidden: Off"
            };
            if icon_button(
                ui,
                hidden_icon,
                hidden_label,
                self.show_hidden,
                "Toggle hidden files (Ctrl+H)",
            )
            .clicked()
            {
                self.show_hidden = !self.show_hidden;
                self.settings.show_hidden = self.show_hidden;
                let _ = self.settings.save();
                self.refresh_both(true);
            }

            if icon_button(ui, IconKind::Swap, "Swap", false, "Swap panes (Ctrl+U)").clicked() {
                let left_path = self.left.active().path.clone();
                let right_path = self.right.active().path.clone();
                self.navigate(PaneId::Left, right_path);
                self.navigate(PaneId::Right, left_path);
            }

            if icon_button(ui, IconKind::FolderPlus, "MkDir", false, "New Folder (F7)").clicked() {
                self.open_mkdir_modal();
            }

            if icon_button(
                ui,
                IconKind::Archive,
                "Pack",
                false,
                "Create .zip, .tar.gz, or .7z archive (Alt+F5)",
            )
            .clicked()
            {
                self.open_pack_modal();
            }

            if icon_button(
                ui,
                IconKind::QuickView,
                "Quick View",
                self.quick_view,
                "Toggle Quick Preview in opposite pane (Ctrl+Q)",
            )
            .clicked()
            {
                self.quick_view = !self.quick_view;
            }

            if icon_button(
                ui,
                IconKind::View,
                "Find",
                self.search_ui.open,
                "Recursive File Search & Grep (Alt+F7)",
            )
            .clicked()
            {
                self.open_search_window();
            }

            if icon_button(
                ui,
                IconKind::Star,
                "Hotlist",
                self.hotlist_open,
                "Directory Hotlist / Bookmarks (Ctrl+D)",
            )
            .clicked()
            {
                self.open_hotlist();
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if icon_button(
                    ui,
                    IconKind::Settings,
                    "Settings",
                    self.settings_open,
                    "Open Preferences (Ctrl+,)",
                )
                .clicked()
                {
                    self.settings_open = !self.settings_open;
                }

                let (theme_icon, theme_label) = match self.settings.theme {
                    ThemeChoice::System => (IconKind::ThemeAuto, "System"),
                    ThemeChoice::Light => (IconKind::Sun, "Light"),
                    ThemeChoice::Dark => (IconKind::Moon, "Dark"),
                };
                let tooltip = match (&self.settings.theme, &self.theme_source) {
                    (ThemeChoice::System, Some(src)) => {
                        format!("Active: {src} — click to switch System / Light / Dark")
                    }
                    _ => "Switch theme: System (Qt6) / Light / Dark".to_string(),
                };
                if icon_button(ui, theme_icon, theme_label, false, &tooltip).clicked() {
                    self.settings.theme = self.settings.theme.next();
                    self.theme_source = apply_settings(ctx, &self.settings);
                    let _ = self.settings.save();
                }
            });
        });
    }

    fn render_pane(&mut self, ui: &mut Ui, id: PaneId, pane_w: f32) {
        let is_active = self.active == id;
        let visuals = ui.visuals().clone();
        let border_stroke = if is_active {
            Stroke::new(1.5_f32, visuals.selection.bg_fill)
        } else {
            visuals.widgets.noninteractive.bg_stroke
        };

        let frame = egui::Frame::new()
            .fill(visuals.extreme_bg_color)
            .stroke(border_stroke)
            .corner_radius(4.0)
            .inner_margin(6.0);

        ui.allocate_ui_with_layout(
            vec2(pane_w, ui.available_height()),
            Layout::top_down(Align::LEFT),
            |ui| {
                ui.set_max_width(pane_w);
                frame.show(ui, |ui| {
                    let inner_w = (pane_w - 12.0).max(160.0);
                    ui.set_min_width(inner_w);
                    ui.set_max_width(inner_w);
                    ui.set_min_height(ui.available_height());

                    if self.quick_view && id == self.active.opposite() {
                        self.render_quick_view(ui.ctx().clone(), ui);
                        return;
                    }

                    // 0. Tab strip
                    let mut switch_tab: Option<usize> = None;
                    let mut close_tab: Option<usize> = None;
                    let mut add_tab = false;
                    ui.horizontal_wrapped(|ui| {
                        let tabs = self.tabs(id);
                        let multi = tabs.tabs.len() > 1;
                        for (t_idx, tab_state) in tabs.tabs.iter().enumerate() {
                            let selected_tab = t_idx == tabs.active_tab;
                            let label = tab_state.tab_title();
                            if ui
                                .selectable_label(selected_tab, RichText::new(label).small())
                                .clicked()
                            {
                                switch_tab = Some(t_idx);
                            }
                            if multi
                                && ui
                                    .add(egui::Button::new(RichText::new("×").small()).frame(false))
                                    .on_hover_text("Close tab (Ctrl+W)")
                                    .clicked()
                            {
                                close_tab = Some(t_idx);
                            }
                        }
                        if ui
                            .small_button("+")
                            .on_hover_text("New tab (Ctrl+T)")
                            .clicked()
                        {
                            add_tab = true;
                        }
                    });
                    if let Some(t_idx) = switch_tab {
                        self.active = id;
                        self.tabs_mut(id).active_tab = t_idx;
                    }
                    if let Some(t_idx) = close_tab {
                        self.active = id;
                        self.tabs_mut(id).close_tab(t_idx);
                    }
                    if add_tab {
                        self.active = id;
                        let hidden = self.show_hidden;
                        self.tabs_mut(id).new_tab(hidden);
                    }
                    ui.separator();

                    // 1. Mount bar
                    let mut jump_to: Option<String> = None;
                    ui.horizontal_wrapped(|ui| {
                        let current_str = self.pane(id).path.clone();
                        for mount in &self.mounts {
                            let icon = if mount.label == "Home" {
                                IconKind::Home
                            } else {
                                IconKind::Drive
                            };
                            let is_current = current_str == mount.path
                                || (mount.path != "/"
                                    && current_str.starts_with(&format!("{}/", mount.path)));
                            if icon_button(ui, icon, &mount.label, is_current, &mount.path)
                                .clicked()
                            {
                                jump_to = Some(mount.path.clone());
                            }
                        }
                    });
                    if let Some(target) = jump_to {
                        self.active = id;
                        self.navigate(id, target);
                    }

                    ui.add_space(3.0);

                    // 2. Path input + Back / Forward history buttons
                    let mut navigate_input: Option<String> = None;
                    let mut path_focused = false;
                    let mut want_back = false;
                    let mut want_fwd = false;
                    ui.horizontal(|ui| {
                        let can_back = self.pane(id).can_go_back();
                        let can_fwd = self.pane(id).can_go_forward();
                        if ui
                            .add_enabled(can_back, egui::Button::new("◀").small())
                            .on_hover_text("Back (Alt+Left)")
                            .clicked()
                        {
                            want_back = true;
                        }
                        if ui
                            .add_enabled(can_fwd, egui::Button::new("▶").small())
                            .on_hover_text("Forward (Alt+Right)")
                            .clicked()
                        {
                            want_fwd = true;
                        }
                        let pane = self.pane_mut(id);
                        let path_id = match id {
                            PaneId::Left => Id::new("path_input_left"),
                            PaneId::Right => Id::new("path_input_right"),
                        };
                        let resp = ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(&mut pane.path_input)
                                .id(path_id)
                                .font(egui::TextStyle::Monospace),
                        );
                        if resp.gained_focus() {
                            path_focused = true;
                        }
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            navigate_input = Some(pane.path_input.trim().to_string());
                        }
                    });
                    if want_back {
                        self.active = id;
                        self.go_back(id);
                    }
                    if want_fwd {
                        self.active = id;
                        self.go_forward(id);
                    }
                    if path_focused {
                        self.active = id;
                    }
                    if let Some(target) = navigate_input {
                        self.active = id;
                        self.navigate(id, target);
                    }

                    // 2b. Inline Quick Filter bar (activated via `/`)
                    if self.pane(id).filter_open {
                        ui.add_space(2.0);
                        let mut clear_filter = false;
                        let mut open_filtered = false;
                        ui.horizontal(|ui| {
                            ui.small("Filter:");
                            let pane = self.pane_mut(id);
                            let filter_id = match id {
                                PaneId::Left => Id::new("filter_input_left"),
                                PaneId::Right => Id::new("filter_input_right"),
                            };
                            let resp = ui.add_sized(
                                [(ui.available_width() - 32.0).max(80.0), 20.0],
                                egui::TextEdit::singleline(&mut pane.filter)
                                    .id(filter_id)
                                    .hint_text("type to filter... (Esc to close)")
                                    .font(egui::TextStyle::Monospace),
                            );
                            if pane.filter_focus {
                                resp.request_focus();
                                pane.filter_focus = false;
                            }
                            if resp.changed() {
                                pane.cursor = 0;
                            }
                            if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                                clear_filter = true;
                            }
                            if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                                open_filtered = true;
                            }
                            if ui.small_button("×").on_hover_text("Clear filter").clicked() {
                                clear_filter = true;
                            }
                        });
                        if clear_filter {
                            let pane = self.pane_mut(id);
                            pane.filter.clear();
                            pane.filter_open = false;
                        } else if open_filtered {
                            self.active = id;
                            self.activate_cursor(id);
                        }
                    }

                    ui.add_space(4.0);

                    // 3. Column headers (strictly clamped and clipped within inner_w)
                    let total_w = (inner_w - 14.0).max(160.0);
                    let (name_w, ext_w, size_w, date_w, attr_w) = compute_column_widths(total_w);

                    let mut sort_clicked: Option<SortField> = None;
                    let (hdr_rect, _) = ui.allocate_exact_size(vec2(total_w, 20.0), Sense::hover());
                    let mut hdr_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(hdr_rect)
                            .layout(Layout::left_to_right(Align::Center)),
                    );
                    hdr_ui.spacing_mut().item_spacing.x = 0.0;

                    let sf = self.pane(id).sort_field;
                    let so = self.pane(id).sort_order;
                    let arrow = match so {
                        SortOrder::Asc => " ▲",
                        SortOrder::Desc => " ▼",
                    };
                    let cols = [
                        ("Name", Some(SortField::Name), name_w, Align::LEFT),
                        ("Ext", Some(SortField::Extension), ext_w, Align::LEFT),
                        ("Size", Some(SortField::Size), size_w, Align::RIGHT),
                        ("Modified", Some(SortField::Modified), date_w, Align::LEFT),
                        ("Attr", None, attr_w, Align::LEFT),
                    ];
                    let mut hx = hdr_rect.left();
                    for (label, field, width, align) in cols {
                        let cell_rect = egui::Rect::from_min_size(
                            egui::pos2(hx, hdr_rect.top()),
                            vec2(width, hdr_rect.height()),
                        );
                        hx += width;
                        let text = match field {
                            Some(f) if sf == f => format!("{label}{arrow}"),
                            _ => label.to_string(),
                        };
                        let layout = if align == Align::RIGHT {
                            Layout::right_to_left(Align::Center)
                        } else {
                            Layout::left_to_right(Align::Center)
                        };
                        let mut cell_ui = hdr_ui
                            .new_child(egui::UiBuilder::new().max_rect(cell_rect).layout(layout));
                        cell_ui.set_clip_rect(cell_rect.intersect(hdr_ui.clip_rect()));
                        cell_ui.add_space(4.0);
                        if let Some(f) = field {
                            if cell_ui
                                .add(
                                    egui::Button::new(RichText::new(text).strong().small())
                                        .frame(false),
                                )
                                .clicked()
                            {
                                sort_clicked = Some(f);
                            }
                        } else {
                            cell_ui.label(RichText::new(text).strong().small());
                        }
                    }
                    ui.separator();

                    if let Some(field) = sort_clicked {
                        let hidden = self.show_hidden;
                        let pane = self.pane_mut(id);
                        if pane.sort_field == field {
                            pane.sort_order = match pane.sort_order {
                                SortOrder::Asc => SortOrder::Desc,
                                SortOrder::Desc => SortOrder::Asc,
                            };
                        } else {
                            pane.sort_field = field;
                            pane.sort_order = SortOrder::Asc;
                        }
                        if let Err(err) = pane.reload(hidden, true) {
                            self.set_toast(err, true);
                        }
                    }

                    // 4. File rows
                    let status_height = 24.0;
                    let list_height = (ui.available_height() - status_height).max(80.0);
                    let mut clicked_row: Option<(usize, bool, bool)> = None;
                    let mut right_clicked_row: Option<(usize, egui::Pos2)> = None;
                    let want_scroll = self.pane(id).scroll_to_cursor;
                    let mut active_cursor_pos: Option<egui::Pos2> = None;

                    ScrollArea::vertical()
                        .id_salt(("pane_scroll", id as u8))
                        .max_height(list_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.pane(id).listing.is_none() {
                                ui.label("Loading...");
                                return;
                            }
                            let vis_entries: Vec<FileEntry> = self
                                .pane(id)
                                .visible_entries()
                                .into_iter()
                                .cloned()
                                .collect();
                            let cursor = self.pane(id).cursor;
                            let selected = &self.pane(id).selected;
                            let is_dark = ui.visuals().dark_mode;
                            let selected_bg = if is_dark {
                                Color32::from_rgba_unmultiplied(251, 191, 36, 36)
                            } else {
                                Color32::from_rgba_unmultiplied(217, 119, 6, 38)
                            };
                            let selected_fg = if is_dark {
                                Color32::from_rgb(253, 230, 138)
                            } else {
                                Color32::from_rgb(146, 64, 14)
                            };

                            let icon_size = self.settings.icon_size.clamp(12.0, 26.0);
                            let font_size = self.settings.font_size.clamp(10.0, 22.0);
                            let list_family = self.settings.list_font.to_egui();
                            let row_h = (icon_size + 8.0).max(font_size + 8.0);

                            for (idx, entry) in vis_entries.iter().enumerate() {
                                let is_cursor = idx == cursor;
                                let is_selected = selected.contains(&entry.path);

                                let (row_rect, row_resp) =
                                    ui.allocate_exact_size(vec2(total_w, row_h), Sense::click());

                                if is_active && is_cursor {
                                    active_cursor_pos =
                                        Some(egui::pos2(row_rect.left() + 32.0, row_rect.bottom()));
                                }

                                if is_cursor && want_scroll {
                                    row_resp.scroll_to_me(None);
                                }

                                if is_cursor {
                                    ui.painter().rect_filled(
                                        row_rect,
                                        2.0,
                                        ui.visuals().selection.bg_fill,
                                    );
                                } else if is_selected {
                                    ui.painter().rect_filled(row_rect, 2.0, selected_bg);
                                } else if idx % 2 == 1 {
                                    ui.painter().rect_filled(
                                        row_rect,
                                        0.0,
                                        ui.visuals().faint_bg_color,
                                    );
                                }

                                let fg = if is_cursor {
                                    ui.visuals().selection.stroke.color
                                } else if is_selected {
                                    selected_fg
                                } else {
                                    ui.visuals().text_color()
                                };
                                let muted = if is_cursor {
                                    ui.visuals().selection.stroke.color
                                } else if is_selected {
                                    selected_fg
                                } else {
                                    ui.visuals().weak_text_color()
                                };

                                let row_clip = ui.clip_rect();
                                let mut rx = row_rect.left();

                                // Name column (left-aligned, strictly clipped to name_w)
                                let name_rect = egui::Rect::from_min_size(
                                    egui::pos2(rx, row_rect.top()),
                                    vec2(name_w, row_h),
                                );
                                rx += name_w;
                                {
                                    let mut cell_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(name_rect)
                                            .layout(Layout::left_to_right(Align::Center)),
                                    );
                                    cell_ui.set_clip_rect(name_rect.intersect(row_clip));
                                    cell_ui.add_space(4.0);
                                    draw_icon(
                                        &mut cell_ui,
                                        IconKind::for_file(
                                            entry.kind,
                                            entry.is_parent,
                                            entry.is_symlink,
                                        ),
                                        icon_size,
                                        fg,
                                    );
                                    cell_ui.add_space(5.0);
                                    let mut name_text = RichText::new(&entry.name)
                                        .font(FontId::new(font_size, list_family.clone()))
                                        .color(fg);
                                    if entry.is_dir {
                                        name_text = name_text.strong();
                                    }
                                    cell_ui.add(
                                        egui::Label::new(name_text).truncate().selectable(false),
                                    );
                                }

                                // Extension column (left-aligned)
                                let ext_rect = egui::Rect::from_min_size(
                                    egui::pos2(rx, row_rect.top()),
                                    vec2(ext_w, row_h),
                                );
                                rx += ext_w;
                                {
                                    let mut cell_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(ext_rect)
                                            .layout(Layout::left_to_right(Align::Center)),
                                    );
                                    cell_ui.set_clip_rect(ext_rect.intersect(row_clip));
                                    cell_ui.add_space(4.0);
                                    cell_ui.add(
                                        egui::Label::new(
                                            RichText::new(entry.extension.as_deref().unwrap_or(""))
                                                .small()
                                                .color(muted),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                }

                                // Size column (right-aligned)
                                let size_rect = egui::Rect::from_min_size(
                                    egui::pos2(rx, row_rect.top()),
                                    vec2(size_w, row_h),
                                );
                                rx += size_w;
                                {
                                    let size_str = if entry.is_dir {
                                        if let Some(&bytes) =
                                            self.pane(id).dir_sizes.get(&entry.path)
                                        {
                                            format_bytes(bytes)
                                        } else {
                                            "<DIR>".to_string()
                                        }
                                    } else {
                                        format_bytes(entry.size)
                                    };
                                    let mut cell_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(size_rect)
                                            .layout(Layout::right_to_left(Align::Center)),
                                    );
                                    cell_ui.set_clip_rect(size_rect.intersect(row_clip));
                                    cell_ui.add_space(4.0);
                                    cell_ui.add(
                                        egui::Label::new(
                                            RichText::new(size_str).small().monospace().color(fg),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                }

                                // Modified column (left-aligned)
                                let date_rect = egui::Rect::from_min_size(
                                    egui::pos2(rx, row_rect.top()),
                                    vec2(date_w, row_h),
                                );
                                rx += date_w;
                                {
                                    let mut cell_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(date_rect)
                                            .layout(Layout::left_to_right(Align::Center)),
                                    );
                                    cell_ui.set_clip_rect(date_rect.intersect(row_clip));
                                    cell_ui.add_space(4.0);
                                    cell_ui.add(
                                        egui::Label::new(
                                            RichText::new(
                                                entry.modified_iso.as_deref().unwrap_or(""),
                                            )
                                            .small()
                                            .monospace()
                                            .color(muted),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                }

                                // Attributes column (left-aligned)
                                let attr_rect = egui::Rect::from_min_size(
                                    egui::pos2(rx, row_rect.top()),
                                    vec2(attr_w, row_h),
                                );
                                {
                                    let mut cell_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(attr_rect)
                                            .layout(Layout::left_to_right(Align::Center)),
                                    );
                                    cell_ui.set_clip_rect(attr_rect.intersect(row_clip));
                                    cell_ui.add_space(4.0);
                                    cell_ui.add(
                                        egui::Label::new(
                                            RichText::new(&entry.attributes)
                                                .small()
                                                .monospace()
                                                .color(muted),
                                        )
                                        .truncate()
                                        .selectable(false),
                                    );
                                }

                                if row_resp.double_clicked() {
                                    clicked_row = Some((idx, true, false));
                                } else if row_resp.clicked() {
                                    let ctrl =
                                        ui.input(|i| i.modifiers.ctrl || i.modifiers.command);
                                    clicked_row = Some((idx, false, ctrl));
                                }

                                if row_resp.secondary_clicked() {
                                    let click_pos = ui
                                        .input(|i| i.pointer.interact_pos())
                                        .unwrap_or(row_rect.center());
                                    right_clicked_row = Some((idx, click_pos));
                                }
                            }
                        });

                    if let Some(pos) = active_cursor_pos {
                        self.last_cursor_pos = Some(pos);
                    }
                    if want_scroll {
                        self.pane_mut(id).scroll_to_cursor = false;
                    }

                    if let Some((idx, click_pos)) = right_clicked_row {
                        self.active = id;
                        self.pane_mut(id).cursor = idx;
                        self.kbd_context_menu = Some(ContextMenuState {
                            pane: id,
                            row_idx: idx,
                            pos: click_pos,
                            selected_item: 0,
                        });
                        self.context_menu_just_opened = true;
                    }

                    if let Some((idx, is_double, ctrl)) = clicked_row {
                        self.active = id;
                        self.pane_mut(id).cursor = idx;
                        if ctrl {
                            let path_opt = self
                                .pane(id)
                                .cursor_entry()
                                .filter(|e| !e.is_parent)
                                .map(|e| e.path.clone());
                            if let Some(p) = path_opt {
                                let sel = &mut self.pane_mut(id).selected;
                                if sel.contains(&p) {
                                    sel.remove(&p);
                                } else {
                                    sel.insert(p);
                                }
                            }
                        }
                        if is_double {
                            self.activate_cursor(id);
                        }
                    }

                    // 5. Status bar
                    ui.separator();
                    ui.horizontal(|ui| {
                        let in_archive = self.pane(id).is_in_archive();
                        if let Some(l) = &self.pane(id).listing {
                            let prefix = if in_archive { "[ARCHIVE] " } else { "" };
                            ui.small(format!(
                                "{prefix}{} dirs, {} files ({})",
                                l.total_dirs,
                                l.total_files,
                                format_bytes(l.total_bytes)
                            ));
                            let sel_count = self.pane(id).selected.len();
                            if sel_count > 0 {
                                let sel_bytes: u64 = l
                                    .entries
                                    .iter()
                                    .filter(|e| self.pane(id).selected.contains(&e.path))
                                    .map(|e| e.size)
                                    .sum();
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.small(
                                        RichText::new(format!(
                                            "{sel_count} selected ({})",
                                            format_bytes(sel_bytes)
                                        ))
                                        .strong(),
                                    );
                                });
                            }
                        }
                    });
                });
            },
        );
    }

    fn render_quick_view(&mut self, ctx: Context, ui: &mut Ui) {
        let entry_path = self
            .pane(self.active)
            .cursor_entry()
            .filter(|e| !e.is_parent)
            .map(|e| e.path.clone());

        if let Some(path) = entry_path {
            self.quick_viewer.load_if_needed(&ctx, &path, "quick_view");
            self.quick_viewer.render(ui, "quick_view");
        } else {
            self.quick_viewer.clear();
            ui.heading("Quick Preview (Ctrl+Q)");
            ui.separator();
            ui.label("Select a file in the active pane to preview it here.");
        }
    }

    fn render_f3_viewer_window(&mut self, ctx: &Context) {
        if !self.f3_viewer_open {
            return;
        }
        let title = self
            .f3_viewer
            .data
            .as_ref()
            .map(|d| format!("FileRift Viewer — {}", d.file_name))
            .unwrap_or_else(|| "FileRift Viewer (F3)".to_string());

        let mut open = self.f3_viewer_open;
        let screen = ctx.screen_rect().size();
        let win_size = vec2((screen.x * 0.86).max(520.0), (screen.y * 0.84).max(400.0));

        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size(win_size)
            .show(ctx, |ui| {
                self.f3_viewer.render(ui, "f3_viewer");
            });
        self.f3_viewer_open = open;
    }

    fn render_fn_bar(&mut self, ctx: &Context, ui: &mut Ui) {
        ui.columns(7, |cols| {
            if icon_button(
                &mut cols[0],
                IconKind::View,
                "F3 View",
                self.f3_viewer_open,
                "Open Viewer (F3)",
            )
            .clicked()
            {
                self.open_f3_viewer(ctx);
            }
            if icon_button(
                &mut cols[1],
                IconKind::Edit,
                "F4 Edit",
                self.f4_editor.open,
                "Open Editor (F4)",
            )
            .clicked()
            {
                self.open_f4_editor();
            }
            if icon_button(
                &mut cols[2],
                IconKind::Copy,
                "F5 Copy",
                false,
                "Copy to opposite pane (F5)",
            )
            .clicked()
            {
                self.open_copy_modal();
            }
            if icon_button(
                &mut cols[3],
                IconKind::Move,
                "F6 Move",
                false,
                "Move (F6) / Rename (Shift+F6)",
            )
            .clicked()
            {
                self.open_move_modal();
            }
            if icon_button(
                &mut cols[4],
                IconKind::FolderPlus,
                "F7 MkDir",
                false,
                "Create directory (F7)",
            )
            .clicked()
            {
                self.open_mkdir_modal();
            }
            if icon_button(
                &mut cols[5],
                IconKind::Trash,
                "F8 Trash",
                false,
                "Move to Trash (F8) / Permanent Delete (Shift+F8)",
            )
            .clicked()
            {
                let shift = ctx.input(|i| i.modifiers.shift);
                self.open_delete_modal(shift);
            }
            if icon_button(
                &mut cols[6],
                IconKind::QuickView,
                "Ctrl+Q View",
                self.quick_view,
                "Quick Preview (Ctrl+Q)",
            )
            .clicked()
            {
                self.quick_view = !self.quick_view;
            }
        });
    }

    fn render_modal(&mut self, ctx: &Context) {
        let Some(mut modal) = self.modal.take() else {
            return;
        };

        let mut close = false;
        let mut confirm = false;

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close = true;
        }
        if !self.modal_just_opened && ctx.input(|i| i.key_pressed(Key::Enter)) {
            confirm = true;
        }

        let title = match &modal {
            ModalState::Copy { sources, .. } => format!("Copy {} item(s)", sources.len()),
            ModalState::Extract { internal_paths, .. } => {
                if internal_paths.is_empty() {
                    "Extract entire archive".to_string()
                } else {
                    format!("Extract {} item(s) from archive", internal_paths.len())
                }
            }
            ModalState::Pack { sources, .. } => format!("Pack {} item(s)", sources.len()),
            ModalState::Move { sources, .. } => format!("Move {} item(s)", sources.len()),
            ModalState::Rename { .. } => "Rename".to_string(),
            ModalState::MkDir { .. } => "Create Directory (F7)".to_string(),
            ModalState::NewFile { .. } => "Create New File (Shift+F4)".to_string(),
            ModalState::Delete { targets, permanent } => {
                if *permanent {
                    format!("Permanently delete {} item(s)?", targets.len())
                } else {
                    format!("Move {} item(s) to Trash?", targets.len())
                }
            }
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([440.0, 150.0])
            .show(ctx, |ui| {
                match &mut modal {
                    ModalState::Copy { dest, .. } => {
                        ui.label("Copy to destination directory:");
                        let resp = ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(dest).font(egui::TextStyle::Monospace),
                        );
                        if self.modal_just_opened {
                            resp.request_focus();
                        }
                        ui.small(
                            "If a destination file already exists, you will be prompted per file.",
                        );
                    }
                    ModalState::Extract { dest, .. } => {
                        ui.label("Extract to destination directory:");
                        let resp = ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(dest).font(egui::TextStyle::Monospace),
                        );
                        if self.modal_just_opened {
                            resp.request_focus();
                        }
                        ui.small(
                            "If a destination file already exists, you will be prompted per file.",
                        );
                    }
                    ModalState::Pack {
                        dest_dir,
                        archive_name,
                        format,
                        ..
                    } => {
                        ui.label(format!("Archive name in {}:", dest_dir.display()));
                        let resp = ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(archive_name)
                                .font(egui::TextStyle::Monospace),
                        );
                        if self.modal_just_opened {
                            resp.request_focus();
                        }
                        ui.horizontal(|ui| {
                            ui.label("Format:");
                            ui.radio_value(format, PackFormat::Zip, ".zip");
                            ui.radio_value(format, PackFormat::TarGz, ".tar.gz");
                            ui.radio_value(format, PackFormat::SevenZ, ".7z");
                        });
                    }
                    ModalState::Move { dest, .. } => {
                        ui.label("Move to destination directory:");
                        let resp = ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(dest).font(egui::TextStyle::Monospace),
                        );
                        if self.modal_just_opened {
                            resp.request_focus();
                        }
                        ui.small(
                            "If a destination file already exists, you will be prompted per file.",
                        );
                    }
                    ModalState::Rename {
                        original_name,
                        new_name,
                        ..
                    } => {
                        ui.label(format!("New name for \"{original_name}\":"));
                        let resp = ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(new_name).font(egui::TextStyle::Monospace),
                        );
                        if self.modal_just_opened {
                            resp.request_focus();
                        }
                    }
                    ModalState::MkDir { parent, name } => {
                        ui.label(format!("Create folder inside {}:", parent.display()));
                        let resp = ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(name)
                                .hint_text("new-folder")
                                .font(egui::TextStyle::Monospace),
                        );
                        if self.modal_just_opened {
                            resp.request_focus();
                        }
                    }
                    ModalState::NewFile { parent, name } => {
                        ui.label(format!("Create file inside {}:", parent.display()));
                        let resp = ui.add_sized(
                            [ui.available_width(), 24.0],
                            egui::TextEdit::singleline(name)
                                .hint_text("notes.txt")
                                .font(egui::TextStyle::Monospace),
                        );
                        if self.modal_just_opened {
                            resp.request_focus();
                        }
                        ui.small("The new file will open immediately in the F4 Editor.");
                    }
                    ModalState::Delete { targets, permanent } => {
                        if *permanent {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                "Permanently delete the following item(s) (cannot be undone):",
                            );
                        } else {
                            ui.label("Move the following item(s) to system Trash:");
                        }
                        ScrollArea::vertical().max_height(120.0).show(ui, |ui| {
                            for t in targets.iter().take(15) {
                                ui.monospace(&t.name);
                            }
                            if targets.len() > 15 {
                                ui.small(format!("...and {} more", targets.len() - 15));
                            }
                        });
                    }
                }

                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Confirm (Enter)").clicked() {
                        confirm = true;
                    }
                    if ui.button("Cancel (Esc)").clicked() {
                        close = true;
                    }
                });
            });

        self.modal_just_opened = false;

        if confirm {
            match modal {
                ModalState::Copy { sources, dest } => {
                    match TransferJob::plan_copy(&sources, &PathBuf::from(dest.trim())) {
                        Ok(job) => self.start_transfer(job),
                        Err(e) => self.set_toast(e.to_string(), true),
                    }
                }
                ModalState::Extract {
                    archive_path,
                    internal_paths,
                    dest,
                } => match TransferJob::plan_extract(
                    &archive_path,
                    &internal_paths,
                    &PathBuf::from(dest.trim()),
                ) {
                    Ok(job) => self.start_transfer(job),
                    Err(e) => self.set_toast(e.to_string(), true),
                },
                ModalState::Pack {
                    sources,
                    dest_dir,
                    archive_name,
                    format,
                } => {
                    let trimmed = archive_name.trim();
                    if !trimmed.is_empty() {
                        let ext = format.extension();
                        let file_name =
                            if trimmed.to_ascii_lowercase().ends_with(&format!(".{ext}")) {
                                trimmed.to_string()
                            } else {
                                format!("{trimmed}.{ext}")
                            };
                        let output_path = dest_dir.join(&file_name);
                        match create_archive(&sources, &output_path, format) {
                            Ok(res) => {
                                self.pane_mut(self.active).selected.clear();
                                self.refresh_both(true);
                                self.set_toast(
                                    format!("Created {file_name} ({} file(s))", res.processed),
                                    false,
                                );
                            }
                            Err(e) => self.set_toast(e.to_string(), true),
                        }
                    }
                }
                ModalState::Move { sources, dest } => {
                    match TransferJob::plan_move(&sources, &PathBuf::from(dest.trim())) {
                        Ok(job) => self.start_transfer(job),
                        Err(e) => self.set_toast(e.to_string(), true),
                    }
                }
                ModalState::Rename {
                    source,
                    original_name,
                    new_name,
                } => {
                    let trimmed = new_name.trim();
                    if !trimmed.is_empty() && trimmed != original_name {
                        match rename_entry(&source, trimmed) {
                            Ok(_) => {
                                self.refresh_both(true);
                                self.set_toast(format!("Renamed to {trimmed}"), false);
                            }
                            Err(e) => self.set_toast(e.to_string(), true),
                        }
                    }
                }
                ModalState::MkDir { parent, name } => {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        match create_directory(&parent, trimmed) {
                            Ok(_) => {
                                self.refresh_both(true);
                                self.set_toast(format!("Created directory \"{trimmed}\""), false);
                            }
                            Err(e) => self.set_toast(e.to_string(), true),
                        }
                    }
                }
                ModalState::NewFile { parent, name } => {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        match create_file(&parent, trimmed) {
                            Ok(created_path) => {
                                self.refresh_both(true);
                                if let Err(err) = self.f4_editor.open_file(&created_path) {
                                    self.set_toast(err, true);
                                } else {
                                    self.set_toast(format!("Created \"{trimmed}\""), false);
                                }
                            }
                            Err(e) => self.set_toast(e.to_string(), true),
                        }
                    }
                }
                ModalState::Delete { targets, permanent } => {
                    let paths: Vec<PathBuf> =
                        targets.into_iter().map(|t| PathBuf::from(t.path)).collect();
                    let result = if permanent {
                        delete_entries(&paths)
                    } else {
                        trash_entries(&paths)
                    };
                    match result {
                        Ok(res) => {
                            self.pane_mut(self.active).selected.clear();
                            self.refresh_both(true);
                            let verb = if permanent {
                                "Permanently deleted"
                            } else {
                                "Moved to Trash:"
                            };
                            self.set_toast(format!("{verb} {} item(s)", res.processed), false);
                        }
                        Err(e) => self.set_toast(e.to_string(), true),
                    }
                }
            }
        } else if !close {
            self.modal = Some(modal);
        }
    }

    fn start_transfer(&mut self, mut job: TransferJob) {
        let step = job.step();
        self.handle_transfer_step(job, step);
    }

    fn handle_transfer_step(&mut self, job: TransferJob, step: TransferStep) {
        match step {
            TransferStep::Conflict(conflict) => {
                self.refresh_both(true);
                self.active_transfer = Some(ActiveTransfer {
                    job,
                    conflict,
                    selected_btn: 0,
                    just_opened: true,
                });
            }
            TransferStep::Finished(summary) => {
                self.active_transfer = None;
                self.pane_mut(self.active).selected.clear();
                self.refresh_both(true);
                self.set_toast(format_transfer_summary(&summary), false);
            }
            TransferStep::Error(err) => {
                self.active_transfer = None;
                self.refresh_both(true);
                self.set_toast(err, true);
            }
        }
    }

    fn render_conflict_dialog(&mut self, ctx: &Context) {
        let Some(mut transfer) = self.active_transfer.take() else {
            return;
        };

        const CHOICES: [(&str, ConflictResolution); 6] = [
            ("Overwrite (O)", ConflictResolution::Overwrite),
            ("Overwrite All (A)", ConflictResolution::OverwriteAll),
            ("Overwrite Older (U)", ConflictResolution::OverwriteOlder),
            ("Skip (S)", ConflictResolution::Skip),
            ("Skip All (K)", ConflictResolution::SkipAll),
            ("Cancel (Esc)", ConflictResolution::Cancel),
        ];

        let mut chosen: Option<ConflictResolution> = None;
        let just_opened = std::mem::take(&mut transfer.just_opened);

        if !just_opened {
            ctx.input_mut(|i| {
                if i.consume_key(egui::Modifiers::NONE, Key::Escape) {
                    chosen = Some(ConflictResolution::Cancel);
                } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowRight)
                    || i.consume_key(egui::Modifiers::NONE, Key::Tab)
                    || i.consume_key(egui::Modifiers::NONE, Key::ArrowDown)
                {
                    transfer.selected_btn = (transfer.selected_btn + 1) % CHOICES.len();
                } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)
                    || i.consume_key(egui::Modifiers::SHIFT, Key::Tab)
                    || i.consume_key(egui::Modifiers::NONE, Key::ArrowUp)
                {
                    transfer.selected_btn = if transfer.selected_btn == 0 {
                        CHOICES.len() - 1
                    } else {
                        transfer.selected_btn - 1
                    };
                } else if i.consume_key(egui::Modifiers::NONE, Key::Enter)
                    || i.consume_key(egui::Modifiers::NONE, Key::Space)
                {
                    chosen = Some(CHOICES[transfer.selected_btn].1);
                } else if i.consume_key(egui::Modifiers::NONE, Key::O) {
                    chosen = Some(ConflictResolution::Overwrite);
                } else if i.consume_key(egui::Modifiers::NONE, Key::A) {
                    chosen = Some(ConflictResolution::OverwriteAll);
                } else if i.consume_key(egui::Modifiers::NONE, Key::U) {
                    chosen = Some(ConflictResolution::OverwriteOlder);
                } else if i.consume_key(egui::Modifiers::NONE, Key::S) {
                    chosen = Some(ConflictResolution::Skip);
                } else if i.consume_key(egui::Modifiers::NONE, Key::K) {
                    chosen = Some(ConflictResolution::SkipAll);
                }
            });
        }

        let title = match transfer.job.kind() {
            TransferKind::Copy => "File already exists — Copy",
            TransferKind::Move => "File already exists — Move",
            TransferKind::Extract => "File already exists — Extract",
        };

        egui::Window::new(title)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([540.0, 220.0])
            .show(ctx, |ui| {
                ui.strong("Target file already exists:");
                ui.monospace(transfer.conflict.dest_path.display().to_string());
                ui.add_space(6.0);

                egui::Grid::new("conflict_compare_grid")
                    .num_columns(3)
                    .spacing([14.0, 4.0])
                    .show(ui, |ui| {
                        ui.strong("");
                        ui.strong("Size");
                        ui.strong("Modified");
                        ui.end_row();

                        ui.label("Existing target:");
                        ui.monospace(format_bytes(transfer.conflict.dst_size));
                        ui.monospace(
                            transfer
                                .conflict
                                .dst_modified_iso
                                .as_deref()
                                .unwrap_or("unknown"),
                        );
                        ui.end_row();

                        ui.label("New source:");
                        ui.monospace(format_bytes(transfer.conflict.src_size));
                        ui.monospace(
                            transfer
                                .conflict
                                .src_modified_iso
                                .as_deref()
                                .unwrap_or("unknown"),
                        );
                        ui.end_row();
                    });

                ui.add_space(4.0);
                ui.small(format!("From: {}", transfer.conflict.source_label));
                ui.separator();

                ui.horizontal_wrapped(|ui| {
                    for (idx, (label, resolution)) in CHOICES.iter().enumerate() {
                        let selected = idx == transfer.selected_btn;
                        let mut btn = egui::Button::new(*label);
                        if selected {
                            btn = btn
                                .fill(ui.visuals().selection.bg_fill)
                                .stroke(Stroke::new(1.5_f32, ui.visuals().selection.stroke.color));
                        }
                        let resp = ui.add(btn);
                        if resp.hovered() {
                            transfer.selected_btn = idx;
                        }
                        if resp.clicked() {
                            chosen = Some(*resolution);
                        }
                    }
                });
                ui.add_space(4.0);
                ui.small("Use ←/→ or Tab + Enter, or shortcut keys: O, A, U, S, K, Esc.");
            });

        if let Some(resolution) = chosen {
            let mut job = transfer.job;
            let step = job.resolve_conflict(resolution);
            self.handle_transfer_step(job, step);
        } else {
            self.active_transfer = Some(transfer);
        }
    }
    fn render_settings_window(&mut self, ctx: &Context) {
        if !self.settings_open {
            return;
        }
        let mut open = self.settings_open;
        let mut changed = false;

        egui::Window::new("Settings — FileRift")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .fixed_size([440.0, 440.0])
            .show(ctx, |ui| {
                ui.strong("Behavior");
                if ui
                    .checkbox(
                        &mut self.settings.single_instance,
                        "Single instance only (focus existing window on relaunch)",
                    )
                    .changed()
                {
                    if self.settings.single_instance && self.instance_guard.is_none() {
                        self.instance_guard = SingleInstanceGuard::try_acquire();
                    } else if !self.settings.single_instance {
                        self.instance_guard = None;
                    }
                    changed = true;
                }

                ui.separator();
                ui.strong("Theme");
                ui.horizontal(|ui| {
                    changed |= ui
                        .radio_value(
                            &mut self.settings.theme,
                            ThemeChoice::System,
                            "System (Qt6)",
                        )
                        .changed();
                    changed |= ui
                        .radio_value(&mut self.settings.theme, ThemeChoice::Light, "Light")
                        .changed();
                    changed |= ui
                        .radio_value(&mut self.settings.theme, ThemeChoice::Dark, "Dark")
                        .changed();
                });

                ui.separator();
                ui.strong("Panel Colors");
                let prev_custom = self.settings.use_custom_colors;
                if ui
                    .checkbox(
                        &mut self.settings.use_custom_colors,
                        "Use custom panel colors",
                    )
                    .changed()
                {
                    if !prev_custom && self.settings.use_custom_colors {
                        self.settings.colors = PaneColors::from_visuals(ui.visuals());
                    }
                    changed = true;
                }

                ui.add_enabled_ui(self.settings.use_custom_colors, |ui| {
                    egui::Grid::new("settings_colors_grid")
                        .num_columns(2)
                        .spacing([16.0, 6.0])
                        .show(ui, |ui| {
                            ui.label("Pane background:");
                            changed |= ui
                                .color_edit_button_srgb(&mut self.settings.colors.pane_bg)
                                .changed();
                            ui.end_row();

                            ui.label("Alternate row:");
                            changed |= ui
                                .color_edit_button_srgb(&mut self.settings.colors.alt_row_bg)
                                .changed();
                            ui.end_row();

                            ui.label("Text & icons:");
                            changed |= ui
                                .color_edit_button_srgb(&mut self.settings.colors.pane_text)
                                .changed();
                            ui.end_row();

                            ui.label("Cursor / accent:");
                            changed |= ui
                                .color_edit_button_srgb(&mut self.settings.colors.cursor_bg)
                                .changed();
                            ui.end_row();

                            ui.label("Cursor text & icon:");
                            changed |= ui
                                .color_edit_button_srgb(&mut self.settings.colors.cursor_text)
                                .changed();
                            ui.end_row();
                        });

                    if ui.small_button("Sync from active theme").clicked() {
                        self.settings.use_custom_colors = false;
                        self.theme_source = apply_settings(ctx, &self.settings);
                        self.settings.colors = PaneColors::from_visuals(&ctx.style().visuals);
                        self.settings.use_custom_colors = true;
                        changed = true;
                    }
                });

                ui.separator();
                ui.strong("Fonts & Icons");
                egui::Grid::new("settings_fonts_grid")
                    .num_columns(2)
                    .spacing([16.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("UI / List font size:");
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut self.settings.font_size, 10.0..=22.0)
                                    .suffix(" px"),
                            )
                            .changed();
                        ui.end_row();

                        ui.label("Monospace font size:");
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut self.settings.mono_font_size, 10.0..=22.0)
                                    .suffix(" px"),
                            )
                            .changed();
                        ui.end_row();

                        ui.label("File list font:");
                        ui.horizontal(|ui| {
                            changed |= ui
                                .radio_value(
                                    &mut self.settings.list_font,
                                    FontFamilyChoice::Proportional,
                                    "Proportional",
                                )
                                .changed();
                            changed |= ui
                                .radio_value(
                                    &mut self.settings.list_font,
                                    FontFamilyChoice::Monospace,
                                    "Monospace",
                                )
                                .changed();
                        });
                        ui.end_row();

                        ui.label("Icon size:");
                        changed |= ui
                            .add(
                                egui::Slider::new(&mut self.settings.icon_size, 12.0..=26.0)
                                    .suffix(" px"),
                            )
                            .changed();
                        ui.end_row();
                    });

                ui.separator();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Save & Close").clicked() {
                        match self.settings.save() {
                            Ok(()) => self.set_toast("Settings saved.", false),
                            Err(e) => self.set_toast(e, true),
                        }
                        self.settings_open = false;
                    }
                    if ui.button("Reset Defaults").clicked() {
                        self.settings = AppSettings::default();
                        self.show_hidden = self.settings.show_hidden;
                        changed = true;
                    }
                });
            });

        if changed {
            self.theme_source = apply_settings(ctx, &self.settings);
            let _ = self.settings.save();
        }
        if !open {
            self.settings_open = false;
        }
    }

    fn render_hotlist_window(&mut self, ctx: &Context) {
        if !self.hotlist_open {
            return;
        }
        let mut open = self.hotlist_open;
        let current_path = self.pane(self.active).path.clone();
        let mut jump_to: Option<String> = None;
        let mut remove_idx: Option<usize> = None;

        egui::Window::new("Directory Hotlist (Ctrl+D)")
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([440.0, 320.0])
            .show(ctx, |ui| {
                ui.label(format!("Current: {current_path}"));
                ui.horizontal(|ui| {
                    ui.label("Label:");
                    ui.add(
                        egui::TextEdit::singleline(&mut self.hotlist_label).desired_width(180.0),
                    );
                    if ui.button("Add Current").clicked() {
                        let label = if self.hotlist_label.trim().is_empty() {
                            self.pane(self.active).tab_title()
                        } else {
                            self.hotlist_label.trim().to_string()
                        };
                        if !self
                            .settings
                            .bookmarks
                            .iter()
                            .any(|b| b.path == current_path)
                        {
                            self.settings.bookmarks.push(Bookmark {
                                label,
                                path: current_path.clone(),
                            });
                            let _ = self.settings.save();
                            self.set_toast("Bookmark added to Hotlist.", false);
                        }
                    }
                });
                ui.separator();

                if self.settings.bookmarks.is_empty() {
                    ui.small(
                        "No bookmarks saved yet. Click 'Add Current' to bookmark this folder.",
                    );
                } else {
                    ScrollArea::vertical().max_height(210.0).show(ui, |ui| {
                        for (idx, bm) in self.settings.bookmarks.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if ui
                                    .button(format!("★ {}", bm.label))
                                    .on_hover_text(&bm.path)
                                    .clicked()
                                {
                                    jump_to = Some(bm.path.clone());
                                }
                                ui.weak(&bm.path);
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("×").on_hover_text("Remove").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                });
                            });
                        }
                    });
                }
            });

        if let Some(idx) = remove_idx {
            self.settings.bookmarks.remove(idx);
            let _ = self.settings.save();
        }
        if let Some(target) = jump_to {
            self.hotlist_open = false;
            self.navigate(self.active, target);
        } else {
            self.hotlist_open = open;
        }
    }

    fn apply_context_action(
        &mut self,
        ctx: &Context,
        id: PaneId,
        idx: usize,
        action: ContextAction,
    ) {
        self.active = id;
        self.pane_mut(id).cursor = idx;
        match action {
            ContextAction::Open => self.activate_cursor(id),
            ContextAction::OpenSystem(p) => {
                if let Err(err) = open_with_system(std::path::Path::new(&p)) {
                    self.set_toast(format!("Could not open file: {err}"), true);
                }
            }
            ContextAction::View => self.open_f3_viewer(ctx),
            ContextAction::Edit => self.open_f4_editor(),
            ContextAction::Copy => self.open_copy_modal(),
            ContextAction::Move => self.open_move_modal(),
            ContextAction::Rename => self.open_rename_modal(),
            ContextAction::Pack => self.open_pack_modal(),
            ContextAction::CopyPath(p) => {
                ctx.copy_text(p);
                self.set_toast("Path copied to clipboard.", false);
            }
            ContextAction::NewFile => self.open_new_file_modal(),
            ContextAction::NewFolder => self.open_mkdir_modal(),
            ContextAction::Trash => self.open_delete_modal(false),
            ContextAction::DeletePermanent => self.open_delete_modal(true),
            ContextAction::Properties => self.open_properties(),
        }
    }

    fn render_kbd_context_menu(&mut self, ctx: &Context) {
        let Some(mut menu) = self.kbd_context_menu else {
            return;
        };
        let entry_opt = self
            .pane(menu.pane)
            .visible_entries()
            .into_iter()
            .nth(menu.row_idx)
            .cloned();
        let Some(entry) = entry_opt else {
            self.kbd_context_menu = None;
            return;
        };
        let in_archive = self.pane(menu.pane).is_in_archive();

        let mut items: Vec<ContextMenuItem> = Vec::new();
        if !entry.is_parent {
            items.push(ContextMenuItem::Action {
                label: "Open",
                action: ContextAction::Open,
            });
            if !in_archive && !entry.is_dir {
                items.push(ContextMenuItem::Action {
                    label: "Open with System App",
                    action: ContextAction::OpenSystem(entry.path.clone()),
                });
                items.push(ContextMenuItem::Action {
                    label: "View (F3)",
                    action: ContextAction::View,
                });
                items.push(ContextMenuItem::Action {
                    label: "Edit (F4)",
                    action: ContextAction::Edit,
                });
            }
            items.push(ContextMenuItem::Separator);
            items.push(ContextMenuItem::Action {
                label: "Copy / Extract (F5)",
                action: ContextAction::Copy,
            });
            if !in_archive {
                items.push(ContextMenuItem::Action {
                    label: "Move (F6)",
                    action: ContextAction::Move,
                });
                items.push(ContextMenuItem::Action {
                    label: "Rename (Shift+F6)",
                    action: ContextAction::Rename,
                });
                items.push(ContextMenuItem::Action {
                    label: "Pack Archive... (Alt+F5)",
                    action: ContextAction::Pack,
                });
            }
            items.push(ContextMenuItem::Action {
                label: "Copy Full Path",
                action: ContextAction::CopyPath(entry.path.clone()),
            });
            items.push(ContextMenuItem::Separator);
        }
        if !in_archive {
            items.push(ContextMenuItem::Action {
                label: "New File... (Shift+F4)",
                action: ContextAction::NewFile,
            });
            items.push(ContextMenuItem::Action {
                label: "New Folder... (F7)",
                action: ContextAction::NewFolder,
            });
            if !entry.is_parent {
                items.push(ContextMenuItem::Separator);
                items.push(ContextMenuItem::Action {
                    label: "Move to Trash (F8)",
                    action: ContextAction::Trash,
                });
                items.push(ContextMenuItem::Action {
                    label: "Delete Permanently (Shift+F8)",
                    action: ContextAction::DeletePermanent,
                });
                items.push(ContextMenuItem::Separator);
                items.push(ContextMenuItem::Action {
                    label: "Properties... (Alt+Enter)",
                    action: ContextAction::Properties,
                });
            }
        }

        let action_count = items
            .iter()
            .filter(|i| matches!(i, ContextMenuItem::Action { .. }))
            .count();
        if action_count == 0 {
            self.kbd_context_menu = None;
            return;
        }
        if menu.selected_item >= action_count {
            menu.selected_item = action_count - 1;
        }

        let mut close_menu = false;
        let mut activate_selected = false;
        ctx.input_mut(|i| {
            if i.consume_key(egui::Modifiers::NONE, Key::Escape)
                || i.consume_key(egui::Modifiers::NONE, Key::ArrowLeft)
            {
                close_menu = true;
            } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowDown) {
                menu.selected_item = (menu.selected_item + 1) % action_count;
            } else if i.consume_key(egui::Modifiers::NONE, Key::ArrowUp) {
                menu.selected_item = if menu.selected_item == 0 {
                    action_count - 1
                } else {
                    menu.selected_item - 1
                };
            } else if i.consume_key(egui::Modifiers::NONE, Key::Home) {
                menu.selected_item = 0;
            } else if i.consume_key(egui::Modifiers::NONE, Key::End) {
                menu.selected_item = action_count - 1;
            } else if i.consume_key(egui::Modifiers::NONE, Key::Enter)
                || i.consume_key(egui::Modifiers::NONE, Key::Space)
            {
                activate_selected = true;
            } else {
                let _ = i.consume_key(egui::Modifiers::NONE, Key::Tab);
                let _ = i.consume_key(egui::Modifiers::SHIFT, Key::Tab);
            }
        });

        if close_menu {
            self.kbd_context_menu = None;
            return;
        }

        let mut chosen: Option<ContextAction> = None;
        if activate_selected {
            let mut action_idx = 0usize;
            for item in &items {
                if let ContextMenuItem::Action { action, .. } = item {
                    if action_idx == menu.selected_item {
                        chosen = Some(action.clone());
                        break;
                    }
                    action_idx += 1;
                }
            }
        }

        let resp = egui::Area::new("kbd_context_menu".into())
            .order(egui::Order::Foreground)
            .fixed_pos(menu.pos)
            .constrain(true)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    let menu_w = 215.0_f32;
                    ui.set_min_width(menu_w);
                    ui.spacing_mut().item_spacing.y = 2.0_f32;

                    let mut action_idx = 0usize;
                    for item in &items {
                        match item {
                            ContextMenuItem::Separator => {
                                ui.separator();
                            }
                            ContextMenuItem::Action { label, action } => {
                                let is_selected = action_idx == menu.selected_item;
                                let (row_rect, row_resp) =
                                    ui.allocate_exact_size(vec2(menu_w, 22.0_f32), Sense::click());

                                if row_resp.hovered() {
                                    menu.selected_item = action_idx;
                                }

                                let highlight = is_selected || row_resp.hovered();
                                if highlight {
                                    ui.painter().rect_filled(
                                        row_rect,
                                        3.0_f32,
                                        ui.visuals().selection.bg_fill,
                                    );
                                }

                                let text_color = if highlight {
                                    ui.visuals().strong_text_color()
                                } else {
                                    ui.visuals().text_color()
                                };

                                ui.painter().text(
                                    egui::pos2(row_rect.left() + 8.0_f32, row_rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    *label,
                                    FontId::proportional(13.0_f32),
                                    text_color,
                                );

                                if row_resp.clicked() {
                                    chosen = Some(action.clone());
                                }
                                action_idx += 1;
                            }
                        }
                    }
                });
            });

        let just_opened = std::mem::take(&mut self.context_menu_just_opened);
        if let Some(action) = chosen {
            self.kbd_context_menu = None;
            self.apply_context_action(ctx, menu.pane, menu.row_idx, action);
        } else if !just_opened && resp.response.clicked_elsewhere() {
            self.kbd_context_menu = None;
        } else {
            self.kbd_context_menu = Some(menu);
        }
    }

    fn render_about_window(&mut self, ctx: &Context) {
        if !self.about_open {
            return;
        }
        let mut open = self.about_open;
        egui::Window::new("About FileRift")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.heading(format!("FileRift v{}", env!("CARGO_PKG_VERSION")));
                ui.label("Dual-pane file manager written in pure Rust (egui / winit).");
                ui.small("Inspired by Double Commander — Licensed under GPL-3.0-or-later.");
                if let Some(src) = &self.theme_source {
                    ui.small(format!("Detected theme palette: {src}"));
                }
            });
        self.about_open = open;
    }

    pub fn update(&mut self, ctx: &Context) {
        if let Some(guard) = &self.instance_guard {
            if guard.take_raise_request() {
                self.want_raise = true;
            }
            ctx.request_repaint_after(Duration::from_millis(350));
        }

        self.handle_shortcuts(ctx);

        if let Some(toast) = &self.toast
            && Instant::now() >= toast.expires_at
        {
            self.toast = None;
        }

        egui::TopBottomPanel::top("menu_bar").show(ctx, |ui| {
            self.render_menu_bar(ctx, ui);
        });

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            self.render_toolbar(ctx, ui);
        });

        egui::TopBottomPanel::bottom("fn_bar").show(ctx, |ui| {
            // Integrated Command Line bar (Double Commander style)
            ui.horizontal(|ui| {
                let prompt_dir = self.pane(self.active).tab_title();
                ui.monospace(format!("{prompt_dir} $"));
                let resp = ui.add_sized(
                    [(ui.available_width() - 108.0).max(120.0), 22.0],
                    egui::TextEdit::singleline(&mut self.cmd_input)
                        .id(Id::new("cmd_line_input"))
                        .hint_text("Run shell command in active pane... (Ctrl+Down to focus, Enter to run)")
                        .font(egui::TextStyle::Monospace),
                );
                if self.cmd_focus_requested {
                    resp.request_focus();
                    self.cmd_focus_requested = false;
                }
                if resp.has_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                    resp.surrender_focus();
                    ctx.memory_mut(|m| m.request_focus(Self::pane_focus_id()));
                }
                if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    self.execute_command_line();
                    ctx.memory_mut(|m| m.request_focus(Self::pane_focus_id()));
                }
                if ui
                    .small_button("F9 Terminal")
                    .on_hover_text("Open system terminal in active directory (F9)")
                    .clicked()
                {
                    self.open_terminal_here();
                }
            });
            ui.separator();
            ui.add_space(2.0);
            self.render_fn_bar(ctx, ui);
            ui.add_space(2.0);
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            // Keep our file-pane focus anchor alive in egui's used_ids every frame
            let _ = ui.interact(
                egui::Rect::NOTHING,
                Self::pane_focus_id(),
                Sense::focusable_noninteractive(),
            );
            let gap = 6.0;
            let pane_w = ((ui.available_width() - gap) * 0.5).max(180.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                self.render_pane(ui, PaneId::Left, pane_w);
                self.render_pane(ui, PaneId::Right, pane_w);
            });
        });

        self.render_f3_viewer_window(ctx);
        match self.search_ui.render_window(ctx) {
            SearchAction::None => {}
            SearchAction::GoToFile {
                parent_dir,
                file_path,
            } => {
                let active = self.active;
                self.search_ui.open = false;
                self.navigate(active, parent_dir);
                if let Some(pos) = self
                    .pane(active)
                    .visible_entries()
                    .iter()
                    .position(|e| e.path == file_path)
                {
                    let pane = self.pane_mut(active);
                    pane.cursor = pos;
                    pane.scroll_to_cursor = true;
                }
            }
            SearchAction::ViewFile(path) => {
                self.f3_viewer.clear();
                self.f3_viewer.load_if_needed(ctx, &path, "f3_viewer");
                self.f3_viewer_open = true;
            }
            SearchAction::EditFile(path) => {
                if let Err(err) = self.f4_editor.open_file(std::path::Path::new(&path)) {
                    self.set_toast(err, true);
                }
            }
        }
        if let EditorAction::Saved(msg) = self.f4_editor.render_window(ctx) {
            self.quick_viewer.clear();
            self.refresh_both(true);
            self.set_toast(msg, false);
        }
        match self.rename_ui.render_window(ctx) {
            RenameUiAction::None => {}
            RenameUiAction::Renamed(n) => {
                self.pane_mut(self.active).selected.clear();
                self.refresh_both(true);
                self.set_toast(format!("Multi-Rename: renamed {n} item(s)."), false);
            }
            RenameUiAction::Error(err) => self.set_toast(err, true),
        }
        if let PropsAction::PermissionsChanged = self.props_ui.render_window(ctx) {
            self.refresh_both(true);
        }
        if let Some(out) = self.cmd_output.clone() {
            let mut open = true;
            egui::Window::new(format!(
                "Command Output — {} (exit {})",
                out.command, out.exit_code
            ))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_size([620.0, 340.0])
            .show(ctx, |ui| {
                ScrollArea::both()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if !out.stdout.is_empty() {
                            ui.add(
                                egui::Label::new(RichText::new(&out.stdout).monospace().small())
                                    .selectable(true),
                            );
                        }
                        if !out.stderr.is_empty() {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&out.stderr)
                                        .monospace()
                                        .small()
                                        .color(ui.visuals().error_fg_color),
                                )
                                .selectable(true),
                            );
                        }
                    });
            });
            if !open {
                self.cmd_output = None;
            }
        }
        self.render_settings_window(ctx);
        self.render_hotlist_window(ctx);
        self.render_about_window(ctx);
        self.render_kbd_context_menu(ctx);
        self.render_modal(ctx);
        self.render_conflict_dialog(ctx);

        if let Some(toast) = &self.toast {
            let color = if toast.is_error {
                ctx.style().visuals.error_fg_color
            } else {
                ctx.style().visuals.strong_text_color()
            };
            egui::Area::new("toast".into())
                .anchor(egui::Align2::RIGHT_BOTTOM, [-12.0, -40.0])
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.label(RichText::new(&toast.message).color(color));
                    });
                });
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    pub fn on_exit(&mut self) {
        self.save_session();
    }
}

/// Format a concise summary for a completed or cancelled transfer job.
fn format_transfer_summary(s: &TransferSummary) -> String {
    let verb = match s.kind {
        TransferKind::Copy => "Copied",
        TransferKind::Move => "Moved",
        TransferKind::Extract => "Extracted",
    };
    let mut msg = if s.cancelled {
        format!(
            "Cancelled — {verb} {} file(s) ({})",
            s.processed,
            format_bytes(s.bytes)
        )
    } else {
        format!("{verb} {} file(s) ({})", s.processed, format_bytes(s.bytes))
    };
    if s.overwritten > 0 {
        msg.push_str(&format!(", {} overwritten", s.overwritten));
    }
    if s.skipped > 0 {
        msg.push_str(&format!(", {} skipped", s.skipped));
    }
    msg
}

/// Compute exact column widths that strictly sum to `total_w` (never overflowing client width).
fn compute_column_widths(total_w: f32) -> (f32, f32, f32, f32, f32) {
    let mut ext_w = 48.0_f32;
    let mut size_w = 68.0_f32;
    let mut date_w = 108.0_f32;
    let mut attr_w = 76.0_f32;

    let min_name_w = (total_w * 0.34).max(110.0);
    let fixed = ext_w + size_w + date_w + attr_w;
    if total_w - fixed < min_name_w {
        let avail_for_fixed = (total_w - min_name_w).max(60.0);
        let scale = avail_for_fixed / fixed;
        ext_w = (ext_w * scale).floor();
        size_w = (size_w * scale).floor();
        date_w = (date_w * scale).floor();
        attr_w = (attr_w * scale).floor();
    }
    let name_w = (total_w - ext_w - size_w - date_w - attr_w).max(40.0);
    (name_w, ext_w, size_w, date_w, attr_w)
}
