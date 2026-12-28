# toolver

A terminal-based menu written in Rust for inspecting and managing the versions of your installed developer tooling.

## What it does

- **Zero-config scanning**: Automatically checks common tools on your `PATH` (Rust, Cargo, Node.js, npm, Python, Go, Java, GCC, Git, Docker, Make, CMake, curl, jq, ripgrep, tmux, and version managers like `rustup`, `nvm`, `pyenv`, `mise`, `asdf`).
- **Interactive TUI menu**: Built with [`ratatui`](https://ratatui.rs/) and [`crossterm`](https://github.com/crossterm-rs/crossterm).
- **Live filtering & views**: Search by tool name, command, category, or version; toggle showing only installed tools.
- **Version manager integration**: Detects installed versions for `rustup`, `nvm`, `pyenv`, and `mise`. Press `Enter` on a tool to inspect raw output, binary path, and switch versions (with confirmation). For `nvm` (which is a shell function), `toolver` shows the exact `nvm use ...` command to run.
- **Custom tools config**: Press `a` in the menu to add any custom CLI tool. Entries are saved to `~/.config/toolver/tools.toml` (or `$XDG_CONFIG_HOME/toolver/tools.toml`).
- **Script-friendly CLI flags**: Supports `--list`, `--installed`, `--json`, and `--config-path` when you don't want the interactive menu.

## Running it

```bash
git clone https://github.com/evanyklim/toolver.git
cd toolver
cargo run
```

Or build an optimized binary:

```bash
cargo build --release
./target/release/toolver
```

Non-interactive modes:

```bash
cargo run -- --list
cargo run -- --list --installed
cargo run -- --json
cargo run -- --config-path
```

## Keyboard shortcuts

| Key | Action |
| --- | --- |
| `↑` / `↓` or `j` / `k` | Move selection |
| `g` / `G` | Jump to first / last row |
| `/` | Filter tools (Enter keeps filter, Esc clears) |
| `i` | Toggle installed-only filter |
| `Enter` or `v` | Open tool details & managed versions |
| `r` | Refresh all tools |
| `R` | Refresh selected tool only |
| `a` | Add a custom tool (saved to TOML config) |
| `d` | Remove the selected custom tool (marked with `*`) |
| `?` | Show help overlay |
| `q` / `Esc` | Quit (or close active popup) |

## Project layout

- `src/main.rs` — CLI flag handling, terminal setup/teardown (with panic safety), and main event loop.
- `src/tool.rs` — Built-in tool catalog, `PATH` lookup, timeout-protected version probing, version extraction, version manager discovery/switching, and TOML config loading/saving.
- `src/app.rs` — Application state, filtering, selection, modals, and keyboard input handling.
- `src/ui.rs` — `ratatui` layout, table rendering, and popups.

## Ideas for extending it next

- **Startup speed**: Run tool probes in parallel with threads so refreshing stays instant even with dozens of tools.
- **Update checks**: Add an optional check against package managers (`brew`, `apt`, `winget`, `cargo`) or upstream release feeds.
- **Project pinning**: Read `.tool-versions`, `.nvmrc`, `.python-version`, or `rust-toolchain.toml` in the current directory and highlight mismatches against your active versions.
- **More managers**: Add `asdf`, `volta`, `fnm`, `sdkman`, or `conda` discovery and switching.
- **Custom tool config**: Edit `~/.config/toolver/tools.toml` directly to track anything with custom version arguments (for example `docker compose version`).
