//! Terminal UI rendering using `ratatui`.

use crate::app::{AddToolForm, App, ConfirmAction, Popup};
use crate::tool::ToolStatus;
use ratatui::layout::{Alignment, Constraint, Direction, Layout, Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, Borders, Cell, Clear, Paragraph, Row, Table, Wrap,
};
use ratatui::Frame;

const ACCENT: Color = Color::Cyan;
const OK_COLOR: Color = Color::Green;
const WARN_COLOR: Color = Color::Yellow;
const ERR_COLOR: Color = Color::Red;
const MUTED: Color = Color::DarkGray;

/// Render the entire `toolver` screen for the current frame.
pub fn render(frame: &mut Frame, app: &mut App) {
    let area = frame.area();

    let mut constraints = vec![Constraint::Length(3)];
    if app.search_mode || !app.search_query.is_empty() {
        constraints.push(Constraint::Length(3));
    }
    constraints.push(Constraint::Min(6));
    constraints.push(Constraint::Length(2));
    constraints.push(Constraint::Length(1));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(area);

    let mut idx = 0;
    render_header(frame, chunks[idx], app);
    idx += 1;

    if app.search_mode || !app.search_query.is_empty() {
        render_search_bar(frame, chunks[idx], app);
        idx += 1;
    }

    render_table(frame, chunks[idx], app);
    idx += 1;

    render_status_bar(frame, chunks[idx], app);
    idx += 1;

    render_footer(frame, chunks[idx], app);

    if let Some(popup) = app.popup.clone() {
        match popup {
            Popup::Details { version_index } => render_details_popup(frame, app, version_index),
            Popup::AddTool(form) => render_add_tool_popup(frame, &form),
            Popup::Confirm(action) => render_confirm_popup(frame, &action),
            Popup::Help => render_help_popup(frame),
        }
    }
}

fn render_header(frame: &mut Frame, area: Rect, app: &App) {
    let filter_badge = if app.installed_only {
        Span::styled(
            "  [installed only]",
            Style::default().fg(WARN_COLOR).add_modifier(Modifier::BOLD),
        )
    } else {
        Span::raw("")
    };

    let err_span = if app.error_count() > 0 {
        Span::styled(
            format!("  {} error", app.error_count()),
            Style::default().fg(ERR_COLOR),
        )
    } else {
        Span::raw("")
    };

    let title = Line::from(vec![
        Span::styled(
            " toolver ",
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  Installed Tool Version Menu   "),
        Span::styled(
            format!("{} installed", app.installed_count()),
            Style::default().fg(OK_COLOR),
        ),
        Span::raw("  •  "),
        Span::styled(
            format!("{} missing", app.missing_count()),
            Style::default().fg(MUTED),
        ),
        err_span,
        filter_badge,
    ]);

    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT));
    let header = Paragraph::new(title).block(block);
    frame.render_widget(header, area);
}

fn render_search_bar(frame: &mut Frame, area: Rect, app: &App) {
    let cursor = if app.search_mode { "_" } else { "" };
    let border_color = if app.search_mode { ACCENT } else { MUTED };
    let text = Line::from(vec![
        Span::styled(" / ", Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)),
        Span::raw(format!("{}{}", app.search_query, cursor)),
        Span::styled(
            format!("   ({} match(es))", app.filtered_indices.len()),
            Style::default().fg(MUTED),
        ),
    ]);
    let widget = Paragraph::new(text).block(
        Block::default()
            .title(" Filter ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(border_color)),
    );
    frame.render_widget(widget, area);
}

fn render_table(frame: &mut Frame, area: Rect, app: &mut App) {
    let header_cells = ["Tool", "Category", "Version", "Status", "Manager", "Path"]
        .into_iter()
        .map(|h| {
            Cell::from(h).style(
                Style::default()
                    .fg(ACCENT)
                    .add_modifier(Modifier::BOLD),
            )
        });
    let header = Row::new(header_cells).height(1).bottom_margin(1);

    let rows: Vec<Row> = app
        .filtered_indices
        .iter()
        .map(|&idx| {
            let tool = &app.tools[idx];
            let display_name = if tool.is_custom {
                format!("{} *", tool.name)
            } else {
                tool.name.clone()
            };
            let version = tool.version.as_deref().unwrap_or("-");
            let (status_text, status_color) = match tool.status {
                ToolStatus::Installed => ("installed", OK_COLOR),
                ToolStatus::Missing => ("missing", MUTED),
                ToolStatus::Error => ("error", ERR_COLOR),
            };
            let manager = match tool.detected_manager {
                Some(m) if !tool.managed_versions.is_empty() => {
                    format!("{} ({})", m.label(), tool.managed_versions.len())
                }
                Some(m) => m.label().to_string(),
                None => "-".to_string(),
            };
            let path = tool.path.as_deref().unwrap_or("-");

            Row::new(vec![
                Cell::from(display_name),
                Cell::from(tool.category.as_str()).style(Style::default().fg(MUTED)),
                Cell::from(version).style(Style::default().fg(if tool.version.is_some() {
                    Color::White
                } else {
                    MUTED
                })),
                Cell::from(status_text).style(Style::default().fg(status_color)),
                Cell::from(manager).style(Style::default().fg(WARN_COLOR)),
                Cell::from(path).style(Style::default().fg(MUTED)),
            ])
        })
        .collect();

    let widths = [
        Constraint::Percentage(19),
        Constraint::Percentage(12),
        Constraint::Percentage(14),
        Constraint::Percentage(11),
        Constraint::Percentage(13),
        Constraint::Percentage(31),
    ];

    let table_title = format!(
        " Tools ({}/{}) ",
        app.filtered_indices.len(),
        app.tools.len()
    );
    let table = Table::new(rows, widths)
        .header(header)
        .block(
            Block::default()
                .title(table_title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Gray)),
        )
        .row_highlight_style(
            Style::default()
                .bg(Color::Rgb(30, 58, 78))
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    frame.render_stateful_widget(table, area, &mut app.table_state);

    if app.filtered_indices.is_empty() {
        let empty = Paragraph::new("No matching tools. Press `/` then `Esc` to clear the filter.")
            .alignment(Alignment::Center)
            .style(Style::default().fg(MUTED));
        let inner = area.inner(Margin {
            vertical: 3,
            horizontal: 2,
        });
        if inner.height > 0 && inner.width > 0 {
            frame.render_widget(empty, inner);
        }
    }
}

fn render_status_bar(frame: &mut Frame, area: Rect, app: &App) {
    let color = if app.status_is_error {
        ERR_COLOR
    } else {
        Color::Gray
    };
    let widget = Paragraph::new(format!(" {}", app.status_message))
        .style(Style::default().fg(color))
        .block(
            Block::default()
                .borders(Borders::TOP)
                .border_style(Style::default().fg(MUTED)),
        );
    frame.render_widget(widget, area);
}

fn render_footer(frame: &mut Frame, area: Rect, app: &App) {
    let hints = if app.search_mode {
        " Type to filter  •  Enter: keep  •  Esc: clear "
    } else if app.popup.is_some() {
        " ↑/↓: navigate  •  Enter: confirm/select  •  Esc: close "
    } else {
        " ↑/↓ or j/k: move  •  Enter: details  •  /: search  •  i: installed  •  a: add  •  d: delete custom  •  r: refresh  •  ?: help  •  q: quit "
    };
    let footer = Paragraph::new(hints)
        .style(Style::default().fg(Color::Black).bg(Color::Gray))
        .alignment(Alignment::Left);
    frame.render_widget(footer, area);
}

fn render_details_popup(frame: &mut Frame, app: &App, version_index: usize) {
    let Some(tool) = app.selected_tool() else {
        return;
    };
    let area = centered_rect(76, 72, frame.area());
    frame.render_widget(Clear, area);

    let title = format!(
        " {} ({}) ",
        tool.name,
        if tool.is_custom { "custom" } else { "built-in" }
    );
    let block = Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(6),
            Constraint::Length(5),
            Constraint::Min(5),
            Constraint::Length(1),
        ])
        .split(inner);

    let meta = vec![
        Line::from(vec![
            Span::styled("Command:  ", Style::default().fg(ACCENT)),
            Span::raw(format!("{} {}", tool.command, tool.args.join(" "))),
        ]),
        Line::from(vec![
            Span::styled("Category: ", Style::default().fg(ACCENT)),
            Span::raw(&tool.category),
        ]),
        Line::from(vec![
            Span::styled("Status:   ", Style::default().fg(ACCENT)),
            Span::styled(
                tool.status.label(),
                Style::default().fg(match tool.status {
                    ToolStatus::Installed => OK_COLOR,
                    ToolStatus::Missing => MUTED,
                    ToolStatus::Error => ERR_COLOR,
                }),
            ),
        ]),
        Line::from(vec![
            Span::styled("Version:  ", Style::default().fg(ACCENT)),
            Span::raw(tool.version.as_deref().unwrap_or("-")),
        ]),
        Line::from(vec![
            Span::styled("Path:     ", Style::default().fg(ACCENT)),
            Span::raw(tool.path.as_deref().unwrap_or("not found on PATH")),
        ]),
    ];
    frame.render_widget(Paragraph::new(meta).wrap(Wrap { trim: false }), chunks[0]);

    let raw = Paragraph::new(tool.raw_output.as_str())
        .style(Style::default().fg(Color::Gray))
        .wrap(Wrap { trim: false })
        .block(
            Block::default()
                .title(" Raw Output ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(MUTED)),
        );
    frame.render_widget(raw, chunks[1]);

    let versions_block = Block::default()
        .title(" Managed Versions ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(MUTED));

    let version_lines: Vec<Line> = if tool.managed_versions.is_empty() {
        vec![
            Line::from(Span::styled(
                "No switchable version manager entries detected for this tool.",
                Style::default().fg(MUTED),
            )),
            Line::from(Span::styled(
                "Supported discovery: rustup, nvm, pyenv, mise.",
                Style::default().fg(MUTED),
            )),
        ]
    } else {
        tool.managed_versions
            .iter()
            .enumerate()
            .map(|(i, mv)| {
                let marker = if i == version_index { "▸ " } else { "  " };
                let active = if mv.active { " (active)" } else { "" };
                let mode = if mv.can_switch {
                    format!("Enter -> {}", mv.switch_preview)
                } else {
                    format!("manual: {}", mv.switch_preview)
                };
                let style = if i == version_index {
                    Style::default()
                        .fg(Color::White)
                        .bg(Color::Rgb(30, 58, 78))
                        .add_modifier(Modifier::BOLD)
                } else if mv.active {
                    Style::default().fg(OK_COLOR)
                } else {
                    Style::default()
                };
                Line::from(Span::styled(
                    format!("{marker}[{}] {}{active}   — {mode}", mv.manager.label(), mv.version),
                    style,
                ))
            })
            .collect()
    };
    frame.render_widget(
        Paragraph::new(version_lines)
            .block(versions_block)
            .wrap(Wrap { trim: false }),
        chunks[2],
    );

    let hint = if tool.managed_versions.is_empty() {
        "r: refresh tool  •  Esc/q: close"
    } else {
        "↑/↓: choose version  •  Enter: switch/show command  •  r: refresh  •  Esc/q: close"
    };
    frame.render_widget(
        Paragraph::new(hint)
            .style(Style::default().fg(MUTED))
            .alignment(Alignment::Center),
        chunks[3],
    );
}

fn render_add_tool_popup(frame: &mut Frame, form: &AddToolForm) {
    let area = centered_rect(64, 58, frame.area());
    frame.render_widget(Clear, area);

    let block = Block::default()
        .title(" Add Custom Tool ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(ACCENT));
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(2),
            Constraint::Length(1),
        ])
        .split(inner);

    for (i, label) in AddToolForm::LABELS.iter().enumerate() {
        let is_active = i == form.active_field;
        let cursor = if is_active { "_" } else { "" };
        let field = Paragraph::new(format!(" {}{}", form.fields[i], cursor)).block(
            Block::default()
                .title(format!(" {label} "))
                .borders(Borders::ALL)
                .border_style(Style::default().fg(if is_active { ACCENT } else { MUTED })),
        );
        frame.render_widget(field, chunks[i]);
    }

    if let Some(err) = &form.error {
        frame.render_widget(
            Paragraph::new(err.as_str()).style(Style::default().fg(ERR_COLOR)),
            chunks[4],
        );
    } else {
        frame.render_widget(
            Paragraph::new("Saved to ~/.config/toolver/tools.toml (custom tools show `*`).")
                .style(Style::default().fg(MUTED)),
            chunks[4],
        );
    }

    frame.render_widget(
        Paragraph::new("Tab/↑/↓: next field  •  Enter: save  •  Esc: cancel")
            .style(Style::default().fg(MUTED))
            .alignment(Alignment::Center),
        chunks[5],
    );
}

fn render_confirm_popup(frame: &mut Frame, action: &ConfirmAction) {
    let area = centered_rect(60, 28, frame.area());
    frame.render_widget(Clear, area);

    let (title, body) = match action {
        ConfirmAction::SwitchVersion {
            tool_name,
            command_preview,
            ..
        } => (
            " Confirm Version Switch ",
            format!("Switch {tool_name} by running:\n\n  {command_preview}\n\nProceed? (y/n)"),
        ),
        ConfirmAction::DeleteCustomTool { tool_name } => (
            " Confirm Remove Custom Tool ",
            format!("Remove \"{tool_name}\" from your custom config?\n\nProceed? (y/n)"),
        ),
    };

    let popup = Paragraph::new(body)
        .wrap(Wrap { trim: false })
        .alignment(Alignment::Center)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(WARN_COLOR)),
        );
    frame.render_widget(popup, area);
}

fn render_help_popup(frame: &mut Frame) {
    let area = centered_rect(66, 66, frame.area());
    frame.render_widget(Clear, area);

    let lines = vec![
        Line::from(Span::styled(
            "Navigation & Filtering",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from("  ↑/↓ or j/k     Move selection up/down"),
        Line::from("  g / G          Jump to first / last tool"),
        Line::from("  /              Search by name, command, category, or version"),
        Line::from("  i              Toggle showing installed tools only"),
        Line::from(""),
        Line::from(Span::styled(
            "Inspection & Version Management",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from("  Enter or v     Open details & managed versions popup"),
        Line::from("  r              Refresh all tools"),
        Line::from("  R              Refresh selected tool only"),
        Line::from(""),
        Line::from(Span::styled(
            "Custom Tools (~/.config/toolver/tools.toml)",
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        )),
        Line::from("  a              Add a custom tool"),
        Line::from("  d              Remove the selected custom tool (marked with *)"),
        Line::from(""),
        Line::from("  ?              Toggle this help menu"),
        Line::from("  q / Esc        Quit (or close popup)"),
    ];

    let widget = Paragraph::new(lines).block(
        Block::default()
            .title(" Keyboard Shortcuts ")
            .borders(Borders::ALL)
            .border_style(Style::default().fg(ACCENT)),
    );
    frame.render_widget(widget, area);
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);

    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool::{ToolInfo, ToolSpec};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    #[test]
    fn renders_main_screen_without_panicking() {
        let specs = vec![ToolSpec {
            name: "Rust Compiler".into(),
            category: "Language".into(),
            command: "rustc".into(),
            args: vec!["--version".into()],
            preferred_manager: None,
            is_custom: false,
        }];
        let tools = vec![ToolInfo {
            name: "Rust Compiler".into(),
            category: "Language".into(),
            command: "rustc".into(),
            args: vec!["--version".into()],
            status: ToolStatus::Installed,
            version: Some("1.100.0".into()),
            raw_output: "rustc 1.100.0".into(),
            path: Some("/usr/bin/rustc".into()),
            detected_manager: None,
            managed_versions: Vec::new(),
            is_custom: false,
        }];

        let mut app = App::from_tools(specs, tools);
        let backend = TestBackend::new(100, 24);
        let mut terminal = Terminal::new(backend).unwrap();

        terminal.draw(|frame| render(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer().clone();
        let text: String = buffer.content().iter().map(|cell| cell.symbol()).collect();
        assert!(text.contains("toolver"));
        assert!(text.contains("Rust Compiler"));
        assert!(text.contains("1.100.0"));
    }
}
