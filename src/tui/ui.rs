use crate::app::{format_count, format_size, App};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
    Frame,
};

/// Main render function.
pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1), // header
            Constraint::Length(1), // separator
            Constraint::Min(1),   // file list
            Constraint::Length(1), // footer
        ])
        .split(area);

    render_header(frame, app, chunks[0]);
    render_separator(frame, chunks[1]);
    render_file_list(frame, app, chunks[2]);
    render_footer(frame, app, chunks[3]);

    // Render delete confirmation dialog on top
    if app.confirm_delete.is_some() {
        render_delete_dialog(frame, app, area);
    }
}

fn render_header(frame: &mut Frame, app: &mut App, area: Rect) {
    let path = app.display_path();
    let total = format_size(app.total_size());
    let items = format_count(app.total_items());

    let header_text = format!(
        "  {}  Total: {}  Items: {}",
        path, total, items
    );

    let header = Paragraph::new(header_text).style(
        Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD),
    );
    frame.render_widget(header, area);
}

fn render_separator(frame: &mut Frame, area: Rect) {
    let sep = "─".repeat(area.width as usize);
    let separator = Paragraph::new(sep).style(Style::default().fg(Color::DarkGray));
    frame.render_widget(separator, area);
}

fn render_file_list(frame: &mut Frame, app: &mut App, area: Rect) {
    let dir = app.current_dir();
    let visible_height = area.height as usize;

    if dir.children.is_empty() {
        let empty = Paragraph::new("  (empty directory)").style(Style::default().fg(Color::DarkGray));
        frame.render_widget(empty, area);
        return;
    }

    // Calculate scroll offset to keep selected item visible
    let scroll = if app.selected >= visible_height {
        app.selected - visible_height + 1
    } else {
        0
    };

    // Find max size for bar scaling
    let max_size = dir
        .children
        .iter()
        .map(|c| c.size)
        .max()
        .unwrap_or(1)
        .max(1);

    // Build visible lines
    let mut lines: Vec<Line> = Vec::new();
    for (i, child) in dir.children.iter().enumerate().skip(scroll) {
        if lines.len() >= visible_height {
            break;
        }

        let is_selected = i == app.selected;

        // Size column (right-aligned)
        let size_str = format_size(child.size);
        let size_span = Span::styled(
            format!("{:>9}", size_str),
            if is_selected {
                Style::default().fg(Color::White).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(Color::Yellow)
            },
        );

        // Bar chart
        let bar_width = 16;
        let ratio = child.size as f64 / max_size as f64;
        let filled = (ratio * bar_width as f64).round() as usize;
        let bar: String = std::iter::repeat('█')
            .take(filled)
            .chain(std::iter::repeat('░').take(bar_width - filled))
            .collect();
        let bar_span = Span::styled(
            format!(" {} ", bar),
            Style::default().fg(if is_selected { Color::Cyan } else { Color::DarkGray }),
        );

        // Item count — show dash for files, count for directories
        let count_str = if child.is_dir {
            format_count(child.item_count())
        } else {
            "-".to_string()
        };
        let count_span = Span::styled(
            format!("{:>9}", count_str),
            Style::default().fg(Color::DarkGray),
        );

        // Name with directory indicator
        let name_style = if is_selected {
            Style::default()
                .fg(Color::White)
                .add_modifier(Modifier::BOLD)
        } else if child.is_dir {
            Style::default().fg(Color::Blue)
        } else {
            Style::default().fg(Color::White)
        };
        let name_span = Span::styled(format!(" {}", child.name), name_style);

        // Selected indicator
        let cursor = if is_selected {
            Span::styled("▸ ", Style::default().fg(Color::Green).add_modifier(Modifier::BOLD))
        } else {
            Span::raw("  ")
        };

        let line = Line::from(vec![cursor, size_span, bar_span, count_span, name_span]);
        lines.push(line);
    }

    let list = Paragraph::new(lines);
    frame.render_widget(list, area);
}

fn render_footer(frame: &mut Frame, app: &mut App, area: Rect) {
    let sort_hint = match app.sort_mode {
        crate::scanner::SortMode::Size => "[s]ize",
        crate::scanner::SortMode::Name => "[n]ame",
        crate::scanner::SortMode::Count => "[i]tems",
        crate::scanner::SortMode::Mtime => "[m]time",
    };

    let current_size = format_size(app.current_dir().size);
    let footer_text = format!(
        "  Dir: {}   Sort: {}   [d]elete  [?]help  [q]uit",
        current_size, sort_hint
    );

    let footer = Paragraph::new(footer_text).style(Style::default().fg(Color::DarkGray));
    frame.render_widget(footer, area);
}

fn render_delete_dialog(frame: &mut Frame, app: &mut App, area: Rect) {
    let confirm = app.confirm_delete.as_ref().unwrap();
    let size_str = format_size(confirm.size);

    let dialog_width = 50.min(area.width - 4);
    let dialog_height = 5;
    let x = (area.width - dialog_width) / 2;
    let y = (area.height - dialog_height) / 2;
    let dialog_area = Rect::new(x, y, dialog_width, dialog_height);

    // Clear background
    frame.render_widget(Clear, dialog_area);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Red))
        .title(" Delete ")
        .title_style(Style::default().fg(Color::Red).add_modifier(Modifier::BOLD));

    let inner = block.inner(dialog_area);
    frame.render_widget(block, dialog_area);

    let text = vec![
        Line::from(vec![
            Span::raw("  Delete: "),
            Span::styled(&confirm.path, Style::default().fg(Color::White).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::raw("  Size: "),
            Span::styled(size_str, Style::default().fg(Color::Yellow)),
        ]),
        Line::from(""),
        Line::from(Span::styled(
            "  Press [y] to confirm, any other key to cancel",
            Style::default().fg(Color::Red),
        )),
    ];

    let paragraph = Paragraph::new(text);
    frame.render_widget(paragraph, inner);
}
