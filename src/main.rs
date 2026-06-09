mod app;
mod ntfs;
mod scanner;
mod tui;

use anyhow::Result;
use std::env;
use std::io::Write;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::thread;

fn main() -> Result<()> {
    let args: Vec<String> = env::args().collect();

    // Parse target: drive letter or directory path
    let (drive, scan_path) = parse_target(&args);

    // Check admin privileges by attempting USN volume open
    let is_admin = check_admin(drive);

    let progress = Arc::new(AtomicU64::new(0));
    let progress_clone = progress.clone();

    // Start progress display thread
    let spinner_handle = thread::spawn(move || {
        let spin_chars = ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'];
        let mut i = 0;
        loop {
            let count = progress_clone.load(Ordering::Relaxed);
            let ch = spin_chars[i % spin_chars.len()];
            eprint!("\r  {} Scanning... {} items found   ", ch, app::format_count(count));
            let _ = std::io::stderr().flush();
            i += 1;
            thread::sleep(std::time::Duration::from_millis(80));

            // Check if we should stop (progress sentinel)
            if count == u64::MAX {
                break;
            }
        }
        eprint!("\r{}\r", " ".repeat(60));
    });

    // Run the scanner
    let root = if is_admin {
        println!("  Running as Administrator - using USN Journal (fast mode)");
        scanner::usn::scan_with_usn(drive, progress.clone())?
    } else {
        scanner::fallback::scan_with_walk(&scan_path, progress.clone())?
    };

    // Signal spinner to stop
    progress.store(u64::MAX, Ordering::Relaxed);
    let _ = spinner_handle.join();

    // Sort by size by default
    let mut root = root;
    root.sort_recursive(scanner::SortMode::Size);

    // Create app and run TUI
    let mut app = app::App::new(root, progress.clone());
    app.from_cache = false;

    tui::run_tui(&mut app)?;

    Ok(())
}

/// Parse command line arguments to determine target drive and path.
fn parse_target(args: &[String]) -> (char, std::path::PathBuf) {
    if args.len() > 1 {
        let target = &args[1];
        // Check if it's a drive letter like "C:" or "C:\"
        if target.len() >= 2 && target.as_bytes()[1] == b':' {
            let drive = (target.as_bytes()[0] as char).to_ascii_uppercase();
            let path = if target.len() > 2 {
                std::path::PathBuf::from(target)
            } else {
                std::path::PathBuf::from(format!("{}\\", drive))
            };
            return (drive, path);
        }
        // Otherwise treat as a path
        let path = std::path::PathBuf::from(target);
        let drive = path
            .to_string_lossy()
            .chars()
            .next()
            .unwrap_or('C')
            .to_ascii_uppercase();
        return (drive, path);
    }

    // Default: current directory
    let cwd = env::current_dir().unwrap_or_else(|_| std::path::PathBuf::from("C:\\"));
    let drive = cwd
        .to_string_lossy()
        .chars()
        .next()
        .unwrap_or('C')
        .to_ascii_uppercase();
    (drive, cwd)
}

/// Check if we have admin privileges by trying to open the volume.
fn check_admin(drive: char) -> bool {
    ntfs::UsnVolume::open(drive).is_ok()
}
