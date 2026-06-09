pub mod ui;

use crate::app::App;
use crate::scanner::SortMode;
use anyhow::Result;
use crossterm::{
    event::{self, Event, KeyCode, KeyEventKind},
    terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen},
    execute,
};
use ratatui::{backend::CrosstermBackend, Terminal};
use std::io;
use std::time::Duration;

/// Run the TUI event loop.
pub fn run_tui(app: &mut App) -> Result<()> {
    // Setup terminal
    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let result = run_event_loop(&mut terminal, app);

    // Restore terminal
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

fn run_event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> Result<()> {
    loop {
        // Draw UI
        terminal.draw(|frame| {
            ui::render(frame, app);
        })?;

        // Poll for events (100ms timeout for responsive UI)
        if event::poll(Duration::from_millis(100))? {
            if let Event::Key(key) = event::read()? {
                // Only process key-down events (not releases)
                if key.kind != KeyEventKind::Press {
                    continue;
                }

                // Handle delete confirmation dialog first
                if app.confirm_delete.is_some() {
                    match key.code {
                        KeyCode::Char('y') | KeyCode::Char('Y') => {
                            // Perform delete
                            if let Some(confirm) = app.confirm_delete.take() {
                                let path = confirm.path.clone();
                                let _ = delete_path(&path);
                            }
                            // Refresh would require re-scanning; for now just exit confirm
                        }
                        _ => {
                            // Any other key cancels
                            app.confirm_delete = None;
                        }
                    }
                    continue;
                }

                match key.code {
                    KeyCode::Char('q') | KeyCode::Esc => break,
                    KeyCode::Up | KeyCode::Char('k') => app.move_up(),
                    KeyCode::Down | KeyCode::Char('j') => app.move_down(),
                    KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                        app.enter_directory()
                    }
                    KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') => app.go_up(),
                    KeyCode::Char('s') => app.set_sort(SortMode::Size),
                    KeyCode::Char('n') => app.set_sort(SortMode::Name),
                    KeyCode::Char('i') => app.set_sort(SortMode::Count),
                    KeyCode::Char('m') => app.set_sort(SortMode::Mtime),
                    KeyCode::Char('d') => {
                        let dir = app.current_dir();
                        if let Some(item) = dir.children.get(app.selected) {
                            let full_path = format!("{}\\{}", app.display_path(), item.name);
                            app.confirm_delete = Some(crate::app::ConfirmDelete {
                                path: full_path,
                                size: item.size,
                            });
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(())
}

/// Delete a file or directory.
fn delete_path(path: &str) -> Result<()> {
    let p = std::path::Path::new(path);
    if p.is_dir() {
        std::fs::remove_dir_all(p)?;
    } else {
        std::fs::remove_file(p)?;
    }
    Ok(())
}
