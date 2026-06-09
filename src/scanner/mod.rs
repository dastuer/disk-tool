pub mod usn;
pub mod fallback;

/// A node in the directory tree.
/// `size` is the total size of all files in this directory and its descendants.
/// `children` contains both subdirectories and files (files are leaf nodes with empty children).
#[derive(Debug, Clone, Default)]
pub struct DirNode {
    pub name: String,
    pub size: u64,
    pub children: Vec<DirNode>,
    pub file_count: u64,
    pub dir_count: u64,
    pub mtime: u64, // last modification time as raw i64 timestamp
    pub is_dir: bool,
}

impl DirNode {
    /// Total number of items (files + dirs) in this subtree.
    pub fn item_count(&self) -> u64 {
        self.file_count + self.dir_count
    }

    /// Sort children by the given mode.
    pub fn sort_children(&mut self, mode: SortMode) {
        match mode {
            SortMode::Size => self.children.sort_by(|a, b| b.size.cmp(&a.size)),
            SortMode::Name => self.children.sort_by(|a, b| {
                a.name.to_lowercase().cmp(&b.name.to_lowercase())
            }),
            SortMode::Count => self.children.sort_by(|a, b| {
                b.item_count().cmp(&a.item_count())
            }),
            SortMode::Mtime => self.children.sort_by(|a, b| b.mtime.cmp(&a.mtime)),
        }
    }

    /// Recursively sort all children in the tree.
    pub fn sort_recursive(&mut self, mode: SortMode) {
        self.sort_children(mode);
        for child in &mut self.children {
            child.sort_recursive(mode);
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SortMode {
    Size,
    Name,
    Count,
    Mtime,
}

impl Default for SortMode {
    fn default() -> Self {
        SortMode::Size
    }
}
