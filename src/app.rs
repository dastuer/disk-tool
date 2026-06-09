use crate::scanner::{DirNode, SortMode};
use std::sync::atomic::AtomicU64;
use std::sync::Arc;

/// Application state.
pub struct App {
    /// The full directory tree.
    pub root: DirNode,
    /// Path from root to current view: each element is a child index.
    pub current_path: Vec<usize>,
    /// Currently selected row index in the visible list.
    pub selected: usize,
    /// Sort mode.
    pub sort_mode: SortMode,
    /// Scanned item count (for progress display).
    pub scanned_count: Arc<AtomicU64>,
    /// Whether scanning is still in progress.
    pub scanning: bool,
    /// Whether the result was loaded from cache.
    pub from_cache: bool,
    /// Delete confirmation state.
    pub confirm_delete: Option<ConfirmDelete>,
}

/// State for delete confirmation dialog.
pub struct ConfirmDelete {
    pub path: String,
    pub size: u64,
}

impl App {
    pub fn new(root: DirNode, scanned_count: Arc<AtomicU64>) -> Self {
        let mut app = Self {
            root,
            current_path: Vec::new(),
            selected: 0,
            sort_mode: SortMode::Size,
            scanned_count,
            scanning: false,
            from_cache: false,
            confirm_delete: None,
        };
        app.root.sort_children(SortMode::Size);
        app
    }

    /// Get the currently viewed directory node.
    pub fn current_dir(&self) -> &DirNode {
        let mut node = &self.root;
        for &idx in &self.current_path {
            if idx < node.children.len() {
                node = &node.children[idx];
            }
        }
        node
    }

    /// Get mutable reference to current directory.
    fn current_dir_mut(&mut self) -> &mut DirNode {
        let mut node = &mut self.root;
        for &idx in &self.current_path {
            if idx < node.children.len() {
                node = &mut node.children[idx];
            }
        }
        node
    }

    /// Number of visible items in the current directory.
    pub fn item_count(&self) -> usize {
        self.current_dir().children.len()
    }

    /// Move cursor up.
    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    /// Move cursor down.
    pub fn move_down(&mut self) {
        if self.selected + 1 < self.item_count() {
            self.selected += 1;
        }
    }

    /// Enter the selected directory (only if it's a directory, not a file).
    pub fn enter_directory(&mut self) {
        let dir = self.current_dir();
        if let Some(child) = dir.children.get(self.selected) {
            if child.is_dir {
                self.current_path.push(self.selected);
                self.selected = 0;
            }
        }
    }

    /// Go back to parent directory.
    pub fn go_up(&mut self) {
        if self.current_path.pop().is_some() {
            self.selected = 0;
        }
    }

    /// Change sort mode and re-sort.
    pub fn set_sort(&mut self, mode: SortMode) {
        self.sort_mode = mode;
        // Re-sort current directory
        let dir = self.current_dir_mut();
        dir.sort_children(mode);
        self.selected = 0;
    }

    /// Get the display path string.
    pub fn display_path(&self) -> String {
        let mut path = self.root.name.clone();
        let mut node = &self.root;
        for &idx in &self.current_path {
            if idx < node.children.len() {
                path.push('\\');
                path.push_str(&node.children[idx].name);
                node = &node.children[idx];
            }
        }
        path
    }

    /// Get formatted total size of current directory.
    pub fn current_size_display(&self) -> String {
        format_size(self.current_dir().size)
    }

    /// Get total item count for display.
    pub fn total_items(&self) -> u64 {
        self.root.item_count()
    }

    /// Get total size for display.
    pub fn total_size(&self) -> u64 {
        self.root.size
    }
}

/// Format a byte size into a human-readable string.
pub fn format_size(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut size = bytes as f64;
    for unit in UNITS {
        if size < 1024.0 {
            if *unit == "B" {
                return format!("{:.0} {}", size, unit);
            }
            return format!("{:.1} {}", size, unit);
        }
        size /= 1024.0;
    }
    format!("{:.1} EiB", size)
}

/// Format a count with thousands separators.
pub fn format_count(n: u64) -> String {
    let s = n.to_string();
    let mut result = String::new();
    for (i, c) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            result.push(',');
        }
        result.push(c);
    }
    result.chars().rev().collect()
}
