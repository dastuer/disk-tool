use crate::scanner::DirNode;
use anyhow::Result;
use rayon::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Scan a directory tree using parallel read_dir (no admin required).
pub fn scan_with_walk(root_path: &Path, progress: Arc<AtomicU64>) -> Result<DirNode> {
    let name = root_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| root_path.to_string_lossy().to_string());

    let mut root = DirNode {
        name,
        size: 0,
        children: Vec::new(),
        file_count: 0,
        dir_count: 0,
        mtime: 0,
        is_dir: true,
    };

    walk_directory(root_path, &mut root, &progress);
    Ok(root)
}

/// Recursively walk a directory, building the DirNode tree.
/// Uses rayon to parallelize across subdirectories.
fn walk_directory(path: &Path, node: &mut DirNode, progress: &Arc<AtomicU64>) {
    let entries: Vec<_> = match std::fs::read_dir(path) {
        Ok(rd) => rd.filter_map(|e| e.ok()).collect(),
        Err(_) => return,
    };

    // Collect file sizes and identify subdirectories
    let mut child_dirs: Vec<(String, PathBuf, u64)> = Vec::new();
    let mut file_nodes: Vec<DirNode> = Vec::new();

    for entry in &entries {
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };

        // Skip symlinks and junctions to avoid infinite loops
        if ft.is_symlink() {
            continue;
        }

        let mtime = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs())
            .unwrap_or(0);

        if ft.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            child_dirs.push((name, entry.path(), mtime));
        } else if ft.is_file() {
            if let Ok(meta) = entry.metadata() {
                let size = meta.len();
                node.size += size;
                node.file_count += 1;
                file_nodes.push(DirNode {
                    name: entry.file_name().to_string_lossy().to_string(),
                    size,
                    children: Vec::new(),
                    file_count: 0,
                    dir_count: 0,
                    mtime,
                    is_dir: false,
                });
            }
            progress.fetch_add(1, Ordering::Relaxed);
        }
    }

    node.dir_count = child_dirs.len() as u64;

    // Scan subdirectories in parallel using rayon
    let child_nodes: Vec<DirNode> = child_dirs
        .par_iter()
        .map(|(name, child_path, mtime)| {
            let mut child = DirNode {
                name: name.clone(),
                size: 0,
                children: Vec::new(),
                file_count: 0,
                dir_count: 0,
                mtime: *mtime,
                is_dir: true,
            };
            walk_directory(child_path, &mut child, progress);
            child
        })
        .collect();

    // Accumulate child directory sizes into parent
    for child in &child_nodes {
        node.size += child.size;
        node.file_count += child.file_count;
        node.dir_count += child.dir_count;
    }

    // Combine directory nodes and file nodes into children
    node.children = child_nodes;
    node.children.append(&mut file_nodes);
}
