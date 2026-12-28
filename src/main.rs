//! `toolver`: a terminal-based menu for inspecting and managing installed developer tool versions.

mod app;
mod tool;
mod ui;

use app::App;
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::io::{self, IsTerminal};
use std::time::Duration;
use tool::{build_tool_specs, config_path, load_custom_tools, scan_tools};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if args.iter().any(|a| a == "-h" || a == "--help") {
        print_help();
        return;
    }
    if args.iter().any(|a| a == "-V" || a == "--version") {
        println!("toolver {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if args.iter().any(|a| a == "--config-path") {
        match config_path() {
            Some(path) => println!("{}", path.display()),
            None => {
                eprintln!("Could not determine config path (HOME is not set).");
                std::process::exit(1);
            }
        }
        return;
    }

    let custom_tools = match load_custom_tools() {
        Ok(tools) => tools,
        Err(err) => {
            eprintln!("Warning: {err}");
            Vec::new()
        }
    };

    if args.iter().any(|a| a == "--json") {
        let specs = build_tool_specs(&custom_tools);
        let tools = scan_tools(&specs);
        match serde_json::to_string_pretty(&tools) {
            Ok(json) => println!("{json}"),
            Err(err) => {
                eprintln!("Failed to serialize JSON: {err}");
                std::process::exit(1);
            }
        }
        return;
    }

    if args.iter().any(|a| a == "--list") || !io::stdout().is_terminal() {
        let specs = build_tool_specs(&custom_tools);
        let tools = scan_tools(&specs);
        print_table(&tools, args.iter().any(|a| a == "--installed"));
        return;
    }

    if let Err(err) = run_tui(custom_tools) {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}

fn run_tui(custom_tools: Vec<tool::ToolSpec>) -> io::Result<()> {
    // Ensure the terminal returns to normal mode if a panic occurs.
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        default_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let mut app = App::new(custom_tools);
    let result = event_loop(&mut terminal, &mut app);

    // Always restore terminal state before returning.
    disable_raw_mode()?;
    execute!(terminal.backend_mut(), LeaveAlternateScreen)?;
    terminal.show_cursor()?;

    result
}

fn event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    app: &mut App,
) -> io::Result<()> {
    while !app.should_quit {
        terminal.draw(|frame| ui::render(frame, app))?;

        if event::poll(Duration::from_millis(100))?
            && let Event::Key(key) = event::read()?
            && key.kind == KeyEventKind::Press
        {
            app.handle_key(key);
        }
    }
    Ok(())
}

fn print_table(tools: &[tool::ToolInfo], installed_only: bool) {
    println!(
        "{:<18} {:<12} {:<12} {:<10} {:<10} PATH",
        "TOOL", "CATEGORY", "VERSION", "STATUS", "MANAGER"
    );
    println!("{}", "-".repeat(88));
    for t in tools {
        if installed_only && t.status != tool::ToolStatus::Installed {
            continue;
        }
        let version = t.version.as_deref().unwrap_or("-");
        let manager = t.detected_manager.map(|m| m.label()).unwrap_or("-");
        let path = t.path.as_deref().unwrap_or("-");
        println!(
            "{:<18} {:<12} {:<12} {:<10} {:<10} {}",
            t.name,
            t.category,
            version,
            t.status.label(),
            manager,
            path
        );
    }
}

fn print_help() {
    println!(
        "toolver {} — terminal-based menu for managing installed tool versions\n\n\
         USAGE:\n\
           toolver                 Launch the interactive terminal menu\n\
           toolver --list          Print detected tools as a plain table\n\
           toolver --installed     (With --list) show only installed tools\n\
           toolver --json          Print detected tools as JSON\n\
           toolver --config-path   Show the custom tools TOML path\n\
           toolver --version       Print version\n\
           toolver --help          Show this help message\n",
        env!("CARGO_PKG_VERSION")
    );
}
