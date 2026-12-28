//! Application state and user-action handling for the `toolver` TUI.

use crate::tool::{
    ToolInfo, ToolSpec, ToolStatus, build_tool_specs, inspect_tool, save_custom_tools,
    scan_tools, switch_managed_version,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::widgets::TableState;

/// Currently open modal overlay, if any.
#[derive(Debug, Clone)]
pub enum Popup {
    /// Inspect details and managed versions for the selected tool.
    Details { version_index: usize },
    /// Form for adding a new custom tool to `~/.config/toolver/tools.toml`.
    AddTool(AddToolForm),
    /// Confirmation prompt before switching a version or deleting a custom tool.
    Confirm(ConfirmAction),
    /// Keyboard shortcut reference.
    Help,
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    SwitchVersion {
        tool_name: String,
        version_index: usize,
        command_preview: String,
    },
    DeleteCustomTool {
        tool_name: String,
    },
}

#[derive(Debug, Clone)]
pub struct AddToolForm {
    pub fields: [String; 4], // [name, command, args, category]
    pub active_field: usize,
    pub error: Option<String>,
}

impl AddToolForm {
    pub fn new() -> Self {
        Self {
            fields: [
                String::new(),
                String::new(),
                "--version".to_string(),
                "Custom".to_string(),
            ],
            active_field: 0,
            error: None,
        }
    }

    pub const LABELS: [&'static str; 4] = [
        "Display Name",
        "Command (on PATH)",
        "Version Args (space-separated)",
        "Category",
    ];
}

/// Top-level state for the terminal menu.
pub struct App {
    pub specs: Vec<ToolSpec>,
    pub tools: Vec<ToolInfo>,
    pub filtered_indices: Vec<usize>,
    pub table_state: TableState,
    pub search_query: String,
    pub search_mode: bool,
    pub installed_only: bool,
    pub popup: Option<Popup>,
    pub status_message: String,
    pub status_is_error: bool,
    pub should_quit: bool,
}

impl App {
    pub fn new(custom_tools: Vec<ToolSpec>) -> Self {
        let specs = build_tool_specs(&custom_tools);
        let tools = scan_tools(&specs);
        let mut app = Self {
            specs,
            tools,
            filtered_indices: Vec::new(),
            table_state: TableState::default(),
            search_query: String::new(),
            search_mode: false,
            installed_only: false,
            popup: None,
            status_message: "Press ? for help, Enter to inspect, / to search, q to quit."
                .to_string(),
            status_is_error: false,
            should_quit: false,
        };
        app.recompute_filter();
        app
    }

    /// Construct an `App` from pre-scanned snapshots (handy for unit tests).
    #[cfg(test)]
    pub fn from_tools(specs: Vec<ToolSpec>, tools: Vec<ToolInfo>) -> Self {
        let mut app = Self {
            specs,
            tools,
            filtered_indices: Vec::new(),
            table_state: TableState::default(),
            search_query: String::new(),
            search_mode: false,
            installed_only: false,
            popup: None,
            status_message: String::new(),
            status_is_error: false,
            should_quit: false,
        };
        app.recompute_filter();
        app
    }

    pub fn installed_count(&self) -> usize {
        self.tools
            .iter()
            .filter(|t| t.status == ToolStatus::Installed)
            .count()
    }

    pub fn missing_count(&self) -> usize {
        self.tools
            .iter()
            .filter(|t| t.status == ToolStatus::Missing)
            .count()
    }

    pub fn error_count(&self) -> usize {
        self.tools
            .iter()
            .filter(|t| t.status == ToolStatus::Error)
            .count()
    }

    pub fn selected_tool(&self) -> Option<&ToolInfo> {
        let row = self.table_state.selected()?;
        let tool_idx = *self.filtered_indices.get(row)?;
        self.tools.get(tool_idx)
    }

    pub fn selected_tool_index(&self) -> Option<usize> {
        let row = self.table_state.selected()?;
        self.filtered_indices.get(row).copied()
    }

    pub fn recompute_filter(&mut self) {
        let query = self.search_query.trim().to_ascii_lowercase();
        let prev_tool_name = self.selected_tool().map(|t| t.name.clone());

        self.filtered_indices = self
            .tools
            .iter()
            .enumerate()
            .filter(|(_, tool)| {
                if self.installed_only && tool.status != ToolStatus::Installed {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                tool.name.to_ascii_lowercase().contains(&query)
                    || tool.command.to_ascii_lowercase().contains(&query)
                    || tool.category.to_ascii_lowercase().contains(&query)
                    || tool
                        .version
                        .as_deref()
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .contains(&query)
            })
            .map(|(idx, _)| idx)
            .collect();

        if self.filtered_indices.is_empty() {
            self.table_state.select(None);
            return;
        }

        // Preserve selection when possible after filtering or refreshing.
        let restored = prev_tool_name.and_then(|name| {
            self.filtered_indices
                .iter()
                .position(|&idx| self.tools[idx].name == name)
        });
        let next = restored.unwrap_or_else(|| {
            self.table_state
                .selected()
                .unwrap_or(0)
                .min(self.filtered_indices.len() - 1)
        });
        self.table_state.select(Some(next));
    }

    pub fn select_next(&mut self) {
        if self.filtered_indices.is_empty() {
            return;
        }
        let next = match self.table_state.selected() {
            Some(i) if i + 1 < self.filtered_indices.len() => i + 1,
            Some(_) => 0,
            None => 0,
        };
        self.table_state.select(Some(next));
    }

    pub fn select_previous(&mut self) {
        if self.filtered_indices.is_empty() {
            return;
        }
        let prev = match self.table_state.selected() {
            Some(0) => self.filtered_indices.len() - 1,
            Some(i) => i - 1,
            None => 0,
        };
        self.table_state.select(Some(prev));
    }

    pub fn refresh_all(&mut self) {
        self.tools = scan_tools(&self.specs);
        self.recompute_filter();
        self.set_info(format!(
            "Refreshed {} tools ({} installed, {} missing).",
            self.tools.len(),
            self.installed_count(),
            self.missing_count()
        ));
    }

    pub fn refresh_selected(&mut self) {
        let Some(idx) = self.selected_tool_index() else {
            return;
        };
        let refreshed = inspect_tool(&self.specs[idx]);
        let name = refreshed.name.clone();
        self.tools[idx] = refreshed;
        self.recompute_filter();
        self.set_info(format!("Refreshed {name}."));
    }

    fn set_info(&mut self, msg: impl Into<String>) {
        self.status_message = msg.into();
        self.status_is_error = false;
    }

    fn set_error(&mut self, msg: impl Into<String>) {
        self.status_message = msg.into();
        self.status_is_error = true;
    }

    /// Dispatch a keyboard event according to the active mode/popup.
    pub fn handle_key(&mut self, key: KeyEvent) {
        // Ctrl+C always exits cleanly.
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        if self.popup.is_some() {
            self.handle_popup_key(key);
            return;
        }

        if self.search_mode {
            self.handle_search_key(key);
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Down | KeyCode::Char('j') => self.select_next(),
            KeyCode::Up | KeyCode::Char('k') => self.select_previous(),
            KeyCode::Home | KeyCode::Char('g') => {
                if !self.filtered_indices.is_empty() {
                    self.table_state.select(Some(0));
                }
            }
            KeyCode::End | KeyCode::Char('G') => {
                if !self.filtered_indices.is_empty() {
                    self.table_state
                        .select(Some(self.filtered_indices.len() - 1));
                }
            }
            KeyCode::Char('/') => {
                self.search_mode = true;
                self.set_info("Type to filter. Press Enter to keep filter or Esc to clear.");
            }
            KeyCode::Char('i') => {
                self.installed_only = !self.installed_only;
                self.recompute_filter();
                let state = if self.installed_only { "on" } else { "off" };
                self.set_info(format!("Installed-only filter: {state}."));
            }
            KeyCode::Char('r') => self.refresh_all(),
            KeyCode::Char('R') => self.refresh_selected(),
            KeyCode::Enter | KeyCode::Char('v') => {
                if let Some(tool) = self.selected_tool() {
                    let initial_idx = tool
                        .managed_versions
                        .iter()
                        .position(|v| v.active)
                        .unwrap_or(0);
                    self.popup = Some(Popup::Details {
                        version_index: initial_idx,
                    });
                }
            }
            KeyCode::Char('a') => {
                self.popup = Some(Popup::AddTool(AddToolForm::new()));
            }
            KeyCode::Char('d') => {
                if let Some(tool) = self.selected_tool() {
                    if tool.is_custom {
                        let name = tool.name.clone();
                        self.popup = Some(Popup::Confirm(ConfirmAction::DeleteCustomTool {
                            tool_name: name,
                        }));
                    } else {
                        self.set_error(
                            "Only custom tools added by you can be deleted (built-ins stay in the catalog).",
                        );
                    }
                }
            }
            KeyCode::Char('?') => {
                self.popup = Some(Popup::Help);
            }
            _ => {}
        }
    }

    fn handle_search_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => {
                self.search_query.clear();
                self.search_mode = false;
                self.recompute_filter();
                self.set_info("Search cleared.");
            }
            KeyCode::Enter => {
                self.search_mode = false;
                if self.search_query.is_empty() {
                    self.set_info("Showing all matching tools.");
                } else {
                    self.set_info(format!(
                        "Filtered by \"{}\" ({} match(es)). Press / then Esc to clear.",
                        self.search_query,
                        self.filtered_indices.len()
                    ));
                }
            }
            KeyCode::Backspace => {
                self.search_query.pop();
                self.recompute_filter();
            }
            KeyCode::Char(c) => {
                self.search_query.push(c);
                self.recompute_filter();
            }
            _ => {}
        }
    }

    fn handle_popup_key(&mut self, key: KeyEvent) {
        let Some(popup) = self.popup.clone() else {
            return;
        };

        match popup {
            Popup::Help => match key.code {
                KeyCode::Esc | KeyCode::Enter | KeyCode::Char('q') | KeyCode::Char('?') => {
                    self.popup = None;
                }
                _ => {}
            },
            Popup::Details { version_index } => {
                let len = self
                    .selected_tool()
                    .map(|t| t.managed_versions.len())
                    .unwrap_or(0);
                match key.code {
                    KeyCode::Esc | KeyCode::Char('q') => self.popup = None,
                    KeyCode::Down | KeyCode::Char('j') if len > 0 => {
                        let next = (version_index + 1) % len;
                        self.popup = Some(Popup::Details {
                            version_index: next,
                        });
                    }
                    KeyCode::Up | KeyCode::Char('k') if len > 0 => {
                        let prev = if version_index == 0 {
                            len - 1
                        } else {
                            version_index - 1
                        };
                        self.popup = Some(Popup::Details {
                            version_index: prev,
                        });
                    }
                    KeyCode::Char('r') => {
                        self.refresh_selected();
                    }
                    KeyCode::Enter if len > 0 => {
                        if let Some(tool) = self.selected_tool() {
                            let target = &tool.managed_versions[version_index];
                            if target.can_switch {
                                self.popup =
                                    Some(Popup::Confirm(ConfirmAction::SwitchVersion {
                                        tool_name: tool.name.clone(),
                                        version_index,
                                        command_preview: target.switch_preview.clone(),
                                    }));
                            } else {
                                self.set_info(format!(
                                    "Run in your shell to switch: {}",
                                    target.switch_preview
                                ));
                                self.popup = None;
                            }
                        }
                    }
                    _ => {}
                }
            }
            Popup::Confirm(action) => match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.popup = None;
                    self.set_info("Cancelled.");
                }
                KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.popup = None;
                    self.execute_confirm(action);
                }
                _ => {}
            },
            Popup::AddTool(mut form) => match key.code {
                KeyCode::Esc => {
                    self.popup = None;
                }
                KeyCode::Tab | KeyCode::Down => {
                    form.active_field = (form.active_field + 1) % form.fields.len();
                    self.popup = Some(Popup::AddTool(form));
                }
                KeyCode::BackTab | KeyCode::Up => {
                    form.active_field = if form.active_field == 0 {
                        form.fields.len() - 1
                    } else {
                        form.active_field - 1
                    };
                    self.popup = Some(Popup::AddTool(form));
                }
                KeyCode::Backspace => {
                    form.fields[form.active_field].pop();
                    form.error = None;
                    self.popup = Some(Popup::AddTool(form));
                }
                KeyCode::Char(c) => {
                    form.fields[form.active_field].push(c);
                    form.error = None;
                    self.popup = Some(Popup::AddTool(form));
                }
                KeyCode::Enter => {
                    let name = form.fields[0].trim().to_string();
                    let command = form.fields[1].trim().to_string();
                    let args: Vec<String> = form.fields[2]
                        .split_whitespace()
                        .map(str::to_string)
                        .collect();
                    let category = if form.fields[3].trim().is_empty() {
                        "Custom".to_string()
                    } else {
                        form.fields[3].trim().to_string()
                    };

                    if name.is_empty() || command.is_empty() {
                        form.error = Some("Both Display Name and Command are required.".into());
                        self.popup = Some(Popup::AddTool(form));
                        return;
                    }

                    let spec = ToolSpec {
                        name: name.clone(),
                        category,
                        command,
                        args: if args.is_empty() {
                            vec!["--version".into()]
                        } else {
                            args
                        },
                        preferred_manager: None,
                        is_custom: true,
                    };

                    let info = inspect_tool(&spec);
                    if let Some(pos) = self
                        .specs
                        .iter()
                        .position(|s| s.name.eq_ignore_ascii_case(&spec.name))
                    {
                        self.specs[pos] = spec;
                        self.tools[pos] = info;
                    } else {
                        self.specs.push(spec);
                        self.tools.push(info);
                    }

                    self.popup = None;
                    self.recompute_filter();
                    if let Some(row) = self
                        .filtered_indices
                        .iter()
                        .position(|&idx| self.tools[idx].name.eq_ignore_ascii_case(&name))
                    {
                        self.table_state.select(Some(row));
                    }

                    match save_custom_tools(&self.specs) {
                        Ok(path) => {
                            self.set_info(format!("Added \"{name}\" and saved to {}.", path.display()));
                        }
                        Err(e) => {
                            self.set_error(format!("Added \"{name}\" in session, but save failed: {e}"));
                        }
                    }
                }
                _ => {}
            },
        }
    }

    fn execute_confirm(&mut self, action: ConfirmAction) {
        match action {
            ConfirmAction::SwitchVersion {
                tool_name,
                version_index,
                ..
            } => {
                let Some(pos) = self.tools.iter().position(|t| t.name == tool_name) else {
                    return;
                };
                let Some(target) = self.tools[pos].managed_versions.get(version_index).cloned()
                else {
                    return;
                };
                match switch_managed_version(&self.tools[pos], &target) {
                    Ok(msg) => {
                        self.tools[pos] = inspect_tool(&self.specs[pos]);
                        self.recompute_filter();
                        self.set_info(msg);
                    }
                    Err(err) => self.set_error(err),
                }
            }
            ConfirmAction::DeleteCustomTool { tool_name } => {
                if let Some(pos) = self
                    .specs
                    .iter()
                    .position(|s| s.name == tool_name && s.is_custom)
                {
                    self.specs.remove(pos);
                    self.tools.remove(pos);
                    self.recompute_filter();
                    match save_custom_tools(&self.specs) {
                        Ok(path) => {
                            self.set_info(format!(
                                "Removed \"{tool_name}\" and updated {}.",
                                path.display()
                            ));
                        }
                        Err(e) => {
                            self.set_error(format!("Removed \"{tool_name}\", but save failed: {e}"));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_app() -> App {
        let specs = vec![
            ToolSpec {
                name: "Rust Compiler".into(),
                category: "Language".into(),
                command: "rustc".into(),
                args: vec!["--version".into()],
                preferred_manager: None,
                is_custom: false,
            },
            ToolSpec {
                name: "Docker".into(),
                category: "Container".into(),
                command: "docker".into(),
                args: vec!["--version".into()],
                preferred_manager: None,
                is_custom: false,
            },
        ];
        let tools = vec![
            ToolInfo {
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
            },
            ToolInfo {
                name: "Docker".into(),
                category: "Container".into(),
                command: "docker".into(),
                args: vec!["--version".into()],
                status: ToolStatus::Missing,
                version: None,
                raw_output: "not found".into(),
                path: None,
                detected_manager: None,
                managed_versions: Vec::new(),
                is_custom: false,
            },
        ];
        App::from_tools(specs, tools)
    }

    #[test]
    fn navigation_wraps_around() {
        let mut app = sample_app();
        assert_eq!(app.selected_tool().unwrap().name, "Rust Compiler");
        app.handle_key(KeyEvent::from(KeyCode::Char('j')));
        assert_eq!(app.selected_tool().unwrap().name, "Docker");
        app.handle_key(KeyEvent::from(KeyCode::Char('j')));
        assert_eq!(app.selected_tool().unwrap().name, "Rust Compiler");
        app.handle_key(KeyEvent::from(KeyCode::Char('k')));
        assert_eq!(app.selected_tool().unwrap().name, "Docker");
    }

    #[test]
    fn search_and_installed_filter_narrow_results() {
        let mut app = sample_app();
        app.handle_key(KeyEvent::from(KeyCode::Char('i')));
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.selected_tool().unwrap().name, "Rust Compiler");

        app.handle_key(KeyEvent::from(KeyCode::Char('i')));
        assert_eq!(app.filtered_indices.len(), 2);

        app.handle_key(KeyEvent::from(KeyCode::Char('/')));
        for c in "dock".chars() {
            app.handle_key(KeyEvent::from(KeyCode::Char(c)));
        }
        assert_eq!(app.filtered_indices.len(), 1);
        assert_eq!(app.selected_tool().unwrap().name, "Docker");

        app.handle_key(KeyEvent::from(KeyCode::Esc));
        assert_eq!(app.filtered_indices.len(), 2);
    }
}
