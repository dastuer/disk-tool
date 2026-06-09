use anyhow::Result;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use crate::ntfs::{UsnRecord, UsnVolume};
use crate::scanner::DirNode;

/// Scan a drive using USN Journal enumeration (requires admin).
/// Returns the root DirNode with complete tree structure, then fills sizes via parallel walk.
pub fn scan_with_usn(drive: char, progress: Arc<AtomicU64>) -> Result<DirNode> {
    // Phase 1: Enumerate all MFT entries via USN Journal
    let volume = UsnVolume::open(drive)?;
    let records = volume.enumerate()?;
    let total = records.len() as u64;
    progress.store(total, Ordering::Relaxed);

    // Phase 2: Build directory tree from USN records
    // Maps file_ref → UsnRecord
    let record_map: HashMap<u64, &UsnRecord> = records.iter().map(|r| (r.file_ref, r)).collect();

    // Maps parent_ref → list of child UsnRecords (directories only for tree)
    let mut children_map: HashMap<u64, Vec<&UsnRecord>> = HashMap::new();
    for rec in &records {
        children_map
            .entry(rec.parent_ref)
            .or_default()
            .push(rec);
    }

    // Find the root directory (file_ref == 5 on NTFS, or parent_ref == self)
    let root_ref = records
        .iter()
        .find(|r| r.file_ref == 5 || r.parent_ref == r.file_ref)
        .map(|r| r.file_ref)
        .unwrap_or(5);

    // Phase 3: Build DirNode tree recursively
    let mut root = build_tree_from_usn(&record_map, &children_map, root_ref);
    root.name = format!("{}:", drive);

    // Phase 4: Fill sizes by walking directories with read_dir
    let path = format!("{}:\\", drive);
    fill_sizes(&mut root, std::path::Path::new(&path));

    // Recalculate sizes bottom-up
    recalculate_sizes(&mut root);

    Ok(root)
}

/// Build the DirNode tree from USN data (no sizes yet).
fn build_tree_from_usn(
    record_map: &HashMap<u64, &UsnRecord>,
    children_map: &HashMap<u64, Vec<&UsnRecord>>,
    ref_num: u64,
) -> DirNode {
    let rec = record_map.get(&ref_num);
    let name = rec.map(|r| r.name.clone()).unwrap_or_default();

    let mut node = DirNode {
        name,
        size: 0,
        children: Vec::new(),
        file_count: 0,
        dir_count: 0,
        mtime: 0,
        is_dir: true,
    };

    if let Some(children) = children_map.get(&ref_num) {
        for child_rec in children {
            if child_rec.is_dir {
                let child_node = build_tree_from_usn(record_map, children_map, child_rec.file_ref);
                node.children.push(child_node);
            } else {
                node.file_count += 1;
                node.children.push(DirNode {
                    name: child_rec.name.clone(),
                    size: 0,
                    children: Vec::new(),
                    file_count: 0,
                    dir_count: 0,
                    mtime: 0,
                    is_dir: false,
                });
            }
        }
    }

    node.dir_count = node.children.len() as u64;
    node
}

/// Walk the directory tree and fill in file sizes using parallel read_dir.
fn fill_sizes(node: &mut DirNode, path: &std::path::Path) {
    use rayon::prelude::*;

    let entries: Vec<_> = match std::fs::read_dir(path) {
        Ok(rd) => rd
            .filter_map(|e| e.ok())
            .collect(),
        Err(_) => return,
    };

    let child_dirs: Vec<(String, std::path::PathBuf)> = entries
        .iter()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            if ft.is_dir() && !ft.is_symlink() {
                Some((e.file_name().to_string_lossy().to_string(), e.path()))
            } else {
                None
            }
        })
        .collect();

    // Compute file sizes in this directory and update file nodes
    let mut local_file_size: u64 = 0;
    for e in &entries {
        if let Ok(ft) = e.file_type() {
            if ft.is_file() {
                if let Ok(meta) = e.metadata() {
                    let file_name = e.file_name().to_string_lossy().to_string();
                    let file_size = meta.len();
                    local_file_size += file_size;
                    // Update matching file node in children
                    for child in &mut node.children {
                        if !child.is_dir && child.name == file_name {
                            child.size = file_size;
                            break;
                        }
                    }
                }
            }
        }
    }
    node.size += local_file_size;

    // Map child DirNodes by name for lookup
    let mut child_map: HashMap<String, &mut DirNode> = HashMap::new();
    for child in &mut node.children {
        child_map.insert(child.name.clone(), child);
    }

    // Fill sizes for each child directory in parallel
    // Collect results then merge back
    let child_data: Vec<(String, u64, u64, u64)> = child_dirs
        .par_iter()
        .map(|(name, child_path)| {
            let (size, files, dirs) = walk_dir_collect(child_path);
            (name.clone(), size, files, dirs)
        })
        .collect();

    for (name, size, files, dirs) in child_data {
        if let Some(child) = child_map.get_mut(&name) {
            child.size = size;
            child.file_count += files;
            child.dir_count += dirs;
        }
    }

    // Recursively fill child subtrees
    for child in &mut node.children {
        let child_path = path.join(&child.name);
        fill_sizes(child, &child_path);
    }
}

/// Walk a directory tree collecting total size, file count, dir count.
/// Used for initial size estimation in child directories.
fn walk_dir_collect(path: &std::path::Path) -> (u64, u64, u64) {
    let mut total_size: u64 = 0;
    let mut file_count: u64 = 0;
    let mut dir_count: u64 = 0;

    let entries = match std::fs::read_dir(path) {
        Ok(rd) => rd,
        Err(_) => return (0, 0, 0),
    };

    for entry in entries.flatten() {
        let ft = match entry.file_type() {
            Ok(ft) => ft,
            Err(_) => continue,
        };

        if ft.is_symlink() {
            continue;
        }

        if ft.is_dir() {
            dir_count += 1;
        } else if ft.is_file() {
            if let Ok(meta) = entry.metadata() {
                total_size += meta.len();
            }
            file_count += 1;
        }
    }

    (total_size, file_count, dir_count)
}

/// Recursively recalculate sizes bottom-up.
/// Only accumulates from directory children (file sizes are already in the parent).
fn recalculate_sizes(node: &mut DirNode) {
    for child in &mut node.children {
        if child.is_dir {
            recalculate_sizes(child);
            node.size += child.size;
            node.file_count += child.file_count;
            node.dir_count += child.dir_count;
        }
    }
}
