//! Tool definitions, version detection, version-manager discovery, and config persistence.
//!
//! This module is intentionally kept free of terminal/UI code so it can also power
//! non-interactive modes (`--list`, `--json`) and be unit-tested directly.

use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Maximum time to wait for a single tool's version command before giving up.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(3);

/// A single version-management backend that can list and/or switch tool versions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManagerKind {
    Rustup,
    Nvm,
    Pyenv,
    Mise,
    Asdf,
}

impl ManagerKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Rustup => "rustup",
            Self::Nvm => "nvm",
            Self::Pyenv => "pyenv",
            Self::Mise => "mise",
            Self::Asdf => "asdf",
        }
    }
}

/// Static specification for a tool we know how to inspect.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    pub category: String,
    pub command: String,
    #[serde(default = "default_version_args")]
    pub args: Vec<String>,
    /// Optional hint for which version manager usually handles this tool.
    #[serde(default)]
    pub preferred_manager: Option<ManagerKind>,
    /// Whether the tool came from the user's config file (can be deleted in the UI).
    #[serde(skip)]
    pub is_custom: bool,
}

fn default_version_args() -> Vec<String> {
    vec!["--version".to_string()]
}

/// A version installed through a version manager (such as rustup or pyenv).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ManagedVersion {
    pub manager: ManagerKind,
    pub version: String,
    pub active: bool,
    /// Command description shown to the user before confirming a switch.
    pub switch_preview: String,
    /// Whether `toolver` can execute the switch directly for the current shell/system.
    pub can_switch: bool,
}

/// Status of a tracked tool after probing the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ToolStatus {
    Installed,
    Missing,
    Error,
}

impl ToolStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Missing => "missing",
            Self::Error => "error",
        }
    }
}

/// Runtime inspection snapshot for one tool.
#[derive(Debug, Clone, Serialize)]
pub struct ToolInfo {
    pub name: String,
    pub category: String,
    pub command: String,
    pub args: Vec<String>,
    pub status: ToolStatus,
    pub version: Option<String>,
    pub raw_output: String,
    pub path: Option<String>,
    pub detected_manager: Option<ManagerKind>,
    pub managed_versions: Vec<ManagedVersion>,
    pub is_custom: bool,
}

/// On-disk TOML configuration file format (`~/.config/toolver/tools.toml`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ConfigFile {
    #[serde(default)]
    pub tools: Vec<ToolSpec>,
}

/// Resolve the default config file path (`$XDG_CONFIG_HOME/toolver/tools.toml` or `~/.config/toolver/tools.toml`).
pub fn config_path() -> Option<PathBuf> {
    if let Some(xdg) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(xdg).join("toolver").join("tools.toml"));
    }
    env::var_os("HOME")
        .filter(|v| !v.is_empty())
        .map(|home| PathBuf::from(home).join(".config").join("toolver").join("tools.toml"))
}

/// Load custom tools from the config file. Returns an empty list if the file does not exist yet.
pub fn load_custom_tools() -> Result<Vec<ToolSpec>, String> {
    let Some(path) = config_path() else {
        return Ok(Vec::new());
    };
    load_custom_tools_from(&path)
}

pub fn load_custom_tools_from(path: &Path) -> Result<Vec<ToolSpec>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let contents =
        fs::read_to_string(path).map_err(|e| format!("Failed to read {}: {e}", path.display()))?;
    let mut cfg: ConfigFile =
        toml::from_str(&contents).map_err(|e| format!("Invalid TOML in {}: {e}", path.display()))?;
    for tool in &mut cfg.tools {
        tool.is_custom = true;
    }
    Ok(cfg.tools)
}

/// Save the custom tool list to the config file, creating parent directories if needed.
pub fn save_custom_tools(tools: &[ToolSpec]) -> Result<PathBuf, String> {
    let path = config_path().ok_or_else(|| "Could not determine HOME directory".to_string())?;
    save_custom_tools_to(&path, tools)?;
    Ok(path)
}

pub fn save_custom_tools_to(path: &Path, tools: &[ToolSpec]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
    }
    let cfg = ConfigFile {
        tools: tools.iter().filter(|t| t.is_custom).cloned().collect(),
    };
    let rendered =
        toml::to_string_pretty(&cfg).map_err(|e| format!("Failed to serialize TOML: {e}"))?;
    let header = "# Custom tools tracked by toolver.\n\
                  # Edit manually or press `a` inside the toolver TUI to add entries.\n\n";
    fs::write(path, format!("{header}{rendered}"))
        .map_err(|e| format!("Failed to write {}: {e}", path.display()))
}

/// Built-in catalog of common developer tools so `toolver` is useful with zero configuration.
pub fn default_catalog() -> Vec<ToolSpec> {
    let spec = |name: &str,
                category: &str,
                command: &str,
                args: &[&str],
                manager: Option<ManagerKind>| ToolSpec {
        name: name.to_string(),
        category: category.to_string(),
        command: command.to_string(),
        args: args.iter().map(|s| (*s).to_string()).collect(),
        preferred_manager: manager,
        is_custom: false,
    };

    vec![
        spec("Rust Compiler", "Language", "rustc", &["--version"], Some(ManagerKind::Rustup)),
        spec("Cargo", "Package Mgr", "cargo", &["--version"], Some(ManagerKind::Rustup)),
        spec("Rustup", "Version Mgr", "rustup", &["--version"], None),
        spec("Node.js", "Language", "node", &["--version"], Some(ManagerKind::Nvm)),
        spec("npm", "Package Mgr", "npm", &["--version"], Some(ManagerKind::Nvm)),
        spec("pnpm", "Package Mgr", "pnpm", &["--version"], None),
        spec("Yarn", "Package Mgr", "yarn", &["--version"], None),
        spec("Python 3", "Language", "python3", &["--version"], Some(ManagerKind::Pyenv)),
        spec("pip", "Package Mgr", "pip3", &["--version"], Some(ManagerKind::Pyenv)),
        spec("Go", "Language", "go", &["version"], Some(ManagerKind::Mise)),
        spec("Java", "Language", "java", &["-version"], Some(ManagerKind::Mise)),
        spec("GCC", "Compiler", "gcc", &["--version"], None),
        spec("G++", "Compiler", "g++", &["--version"], None),
        spec("Git", "VCS", "git", &["--version"], None),
        spec("Docker", "Container", "docker", &["--version"], None),
        spec("Make", "Build", "make", &["--version"], None),
        spec("CMake", "Build", "cmake", &["--version"], None),
        spec("curl", "CLI", "curl", &["--version"], None),
        spec("jq", "CLI", "jq", &["--version"], None),
        spec("ripgrep", "CLI", "rg", &["--version"], None),
        spec("tmux", "CLI", "tmux", &["-V"], None),
        spec("nvm", "Version Mgr", "nvm", &["--version"], None),
        spec("pyenv", "Version Mgr", "pyenv", &["--version"], None),
        spec("mise", "Version Mgr", "mise", &["--version"], None),
        spec("asdf", "Version Mgr", "asdf", &["--version"], None),
    ]
}

/// Merge built-in defaults and custom user tools (custom tools appear after defaults, deduplicated by command).
pub fn build_tool_specs(custom_tools: &[ToolSpec]) -> Vec<ToolSpec> {
    let mut specs = default_catalog();
    for custom in custom_tools {
        if let Some(existing) = specs.iter_mut().find(|s| s.name.eq_ignore_ascii_case(&custom.name)) {
            *existing = custom.clone();
        } else {
            specs.push(custom.clone());
        }
    }
    specs
}

/// Probe all tool specs and return their live snapshots.
pub fn scan_tools(specs: &[ToolSpec]) -> Vec<ToolInfo> {
    specs.iter().map(inspect_tool).collect()
}

/// Inspect a single tool on the current system.
pub fn inspect_tool(spec: &ToolSpec) -> ToolInfo {
    if spec.command == "nvm" && find_in_path("nvm").is_none() {
        return inspect_nvm_shell_fn(spec);
    }

    let path = find_in_path(&spec.command).map(|p| p.display().to_string());
    let (status, version, raw_output) = if path.is_none() {
        (
            ToolStatus::Missing,
            None,
            format!("`{}` was not found on PATH.", spec.command),
        )
    } else {
        match run_with_timeout(&spec.command, &spec.args, COMMAND_TIMEOUT) {
            Ok(output) => {
                let stdout = String::from_utf8_lossy(&output.stdout);
                let stderr = String::from_utf8_lossy(&output.stderr);
                let combined = combine_output(&stdout, &stderr);
                let parsed = extract_version(&combined);
                if output.status.success() || parsed.is_some() {
                    (ToolStatus::Installed, parsed, combined)
                } else {
                    (
                        ToolStatus::Error,
                        None,
                        if combined.is_empty() {
                            format!("Exited with status {}", output.status)
                        } else {
                            combined
                        },
                    )
                }
            }
            Err(err) => (ToolStatus::Error, None, err),
        }
    };

    let managed_versions = discover_managed_versions(spec, path.as_deref());
    let detected_manager = managed_versions
        .first()
        .map(|v| v.manager)
        .or_else(|| infer_manager_from_path(path.as_deref()));

    ToolInfo {
        name: spec.name.clone(),
        category: spec.category.clone(),
        command: spec.command.clone(),
        args: spec.args.clone(),
        status,
        version,
        raw_output,
        path,
        detected_manager,
        managed_versions,
        is_custom: spec.is_custom,
    }
}

/// Execute a version switch action for a managed version.
///
/// Returns a human-readable message describing the result.
pub fn switch_managed_version(tool: &ToolInfo, target: &ManagedVersion) -> Result<String, String> {
    if !target.can_switch {
        return Err(format!(
            "Run manually in your shell: {}",
            target.switch_preview
        ));
    }

    let (program, arg_strings): (&str, Vec<String>) = match target.manager {
        ManagerKind::Rustup => (
            "rustup",
            vec!["default".into(), target.version.clone()],
        ),
        ManagerKind::Pyenv => (
            "pyenv",
            vec!["global".into(), target.version.clone()],
        ),
        ManagerKind::Mise => {
            let mise_tool = mise_tool_name(&tool.command);
            (
                "mise",
                vec!["use".into(), "-g".into(), format!("{mise_tool}@{}", target.version)],
            )
        }
        ManagerKind::Asdf => (
            "asdf",
            vec![
                "set".into(),
                "-u".into(),
                asdf_tool_name(&tool.command).into(),
                target.version.clone(),
            ],
        ),
        ManagerKind::Nvm => {
            return Err(format!(
                "nvm is a shell function; run `{}` in your terminal.",
                target.switch_preview
            ));
        }
    };

    let output = run_with_timeout(program, &arg_strings, Duration::from_secs(10))?;
    let combined = combine_output(
        &String::from_utf8_lossy(&output.stdout),
        &String::from_utf8_lossy(&output.stderr),
    );

    if output.status.success() {
        Ok(format!(
            "Switched {} to {} via {}",
            tool.name,
            target.version,
            target.manager.label()
        ))
    } else {
        Err(format!(
            "{} failed: {}",
            target.switch_preview,
            combined.lines().next().unwrap_or("unknown error")
        ))
    }
}

/// Find an executable in `$PATH` without spawning a shell.
pub fn find_in_path(command: &str) -> Option<PathBuf> {
    let candidate = Path::new(command);
    if candidate.components().count() > 1 && is_executable(candidate) {
        return Some(candidate.to_path_buf());
    }

    let path_var = env::var_os("PATH")?;
    for dir in env::split_paths(&path_var) {
        let full = dir.join(command);
        if is_executable(&full) {
            return Some(full);
        }
    }
    None
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|m| m.is_file() && (m.permissions().mode() & 0o111 != 0))
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Run a command with stdout/stderr captured and abort cleanly if it exceeds `timeout`.
fn run_with_timeout(program: &str, args: &[String], timeout: Duration) -> Result<Output, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Failed to run `{program}`: {e}"))?;

    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => {
                return child
                    .wait_with_output()
                    .map_err(|e| format!("Failed to read output from `{program}`: {e}"));
            }
            Ok(None) => {
                if start.elapsed() >= timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("Timed out after {}s", timeout.as_secs()));
                }
                thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(format!("Failed while waiting for `{program}`: {e}")),
        }
    }
}

fn combine_output(stdout: &str, stderr: &str) -> String {
    let out = stdout.trim();
    let err = stderr.trim();
    match (out.is_empty(), err.is_empty()) {
        (true, true) => String::new(),
        (false, true) => out.to_string(),
        (true, false) => err.to_string(),
        (false, false) => format!("{out}\n{err}"),
    }
}

/// Extract a clean version token from typical CLI `--version` output.
///
/// Examples:
/// - `"rustc 1.100.0 (0ef1bc386 2026-11-09)"` -> `Some("1.100.0")`
/// - `"v22.11.0"` -> `Some("22.11.0")`
/// - `"go version go1.23.2 linux/amd64"` -> `Some("1.23.2")`
/// - `"openjdk version \"21.0.4\" 2024-07-16"` -> `Some("21.0.4")`
/// - `"jq-1.7.1"` -> `Some("1.7.1")`
pub fn extract_version(raw: &str) -> Option<String> {
    let first_line = raw.lines().find(|line| !line.trim().is_empty())?.trim();

    for raw_token in first_line.split(|c: char| c.is_whitespace() || c == ',' || c == ';' || c == '"' || c == '\'') {
        let token = raw_token.trim_matches(|c: char| matches!(c, '(' | ')' | '[' | ']' | ':' | ','));
        if token.is_empty() {
            continue;
        }

        // Strip common prefixes like `v22.11.0`, `go1.23.2`, `jq-1.7.1`, `curl`.
        let candidate = strip_version_prefix(token);
        if looks_like_version(candidate) {
            return Some(candidate.to_string());
        }
    }

    None
}

fn strip_version_prefix(token: &str) -> &str {
    let lower = token.to_ascii_lowercase();
    for prefix in ["jq-", "go", "v"] {
        if lower.starts_with(prefix) {
            let rest = &token[prefix.len()..];
            if rest.starts_with(|c: char| c.is_ascii_digit()) {
                return rest;
            }
        }
    }
    token
}

fn looks_like_version(token: &str) -> bool {
    let bytes = token.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_digit() {
        return false;
    }
    if !token.contains('.') {
        return false;
    }
    // Reject tokens that contain unexpected punctuation (e.g. URLs, paths, dates like 2026-11-09 without dots).
    token
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+' | '_'))
        && token.chars().filter(|c| *c == '.').count() >= 1
        && token.chars().any(|c| c.is_ascii_digit())
}

fn infer_manager_from_path(path: Option<&str>) -> Option<ManagerKind> {
    let p = path?;
    if p.contains(".rustup") {
        Some(ManagerKind::Rustup)
    } else if p.contains(".nvm") {
        Some(ManagerKind::Nvm)
    } else if p.contains(".pyenv") {
        Some(ManagerKind::Pyenv)
    } else if p.contains("mise") {
        Some(ManagerKind::Mise)
    } else if p.contains(".asdf") {
        Some(ManagerKind::Asdf)
    } else {
        None
    }
}

fn discover_managed_versions(spec: &ToolSpec, _path: Option<&str>) -> Vec<ManagedVersion> {
    match spec.preferred_manager {
        Some(ManagerKind::Rustup) if matches!(spec.command.as_str(), "rustc" | "cargo") => {
            discover_rustup_toolchains()
        }
        Some(ManagerKind::Nvm) if matches!(spec.command.as_str(), "node" | "npm") => {
            discover_nvm_versions()
        }
        Some(ManagerKind::Pyenv) if matches!(spec.command.as_str(), "python3" | "pip3") => {
            discover_pyenv_versions()
        }
        Some(ManagerKind::Mise) => discover_mise_versions(&spec.command),
        _ => Vec::new(),
    }
}

fn discover_rustup_toolchains() -> Vec<ManagedVersion> {
    if find_in_path("rustup").is_none() {
        return Vec::new();
    }
    let Ok(output) = run_with_timeout("rustup", &["toolchain".into(), "list".into()], COMMAND_TIMEOUT) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                return None;
            }
            let active = trimmed.contains("(default)") || trimmed.contains("(active");
            let name = trimmed.split_whitespace().next()?;
            Some(ManagedVersion {
                manager: ManagerKind::Rustup,
                version: name.to_string(),
                active,
                switch_preview: format!("rustup default {name}"),
                can_switch: true,
            })
        })
        .collect()
}

fn discover_nvm_versions() -> Vec<ManagedVersion> {
    let Some(nvm_dir) = resolve_nvm_dir() else {
        return Vec::new();
    };
    let versions_dir = nvm_dir.join("versions").join("node");
    let Ok(entries) = fs::read_dir(versions_dir) else {
        return Vec::new();
    };
    let active_node = run_with_timeout("node", &["--version".into()], COMMAND_TIMEOUT)
        .ok()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());

    let mut versions: Vec<ManagedVersion> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .map(|e| {
            let ver = e.file_name().to_string_lossy().to_string();
            let active = active_node.as_deref() == Some(ver.as_str());
            ManagedVersion {
                manager: ManagerKind::Nvm,
                switch_preview: format!("nvm use {ver}"),
                version: ver,
                active,
                can_switch: false,
            }
        })
        .collect();
    versions.sort_by(|a, b| b.version.cmp(&a.version));
    versions
}

fn resolve_nvm_dir() -> Option<PathBuf> {
    env::var_os("NVM_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".nvm")))
}

fn inspect_nvm_shell_fn(spec: &ToolSpec) -> ToolInfo {
    let nvm_sh = resolve_nvm_dir().map(|d| d.join("nvm.sh")).filter(|p| p.is_file());
    let (status, version, raw_output, path) = match nvm_sh {
        Some(script_path) => {
            let contents = fs::read_to_string(&script_path).unwrap_or_default();
            let parsed = parse_nvm_version_from_script(&contents);
            (
                ToolStatus::Installed,
                parsed.clone(),
                format!(
                    "Detected nvm shell script at {} (version {}).",
                    script_path.display(),
                    parsed.as_deref().unwrap_or("unknown")
                ),
                Some(script_path.display().to_string()),
            )
        }
        None => (
            ToolStatus::Missing,
            None,
            "`nvm` was not found on PATH or at $NVM_DIR/nvm.sh.".to_string(),
            None,
        ),
    };

    ToolInfo {
        name: spec.name.clone(),
        category: spec.category.clone(),
        command: spec.command.clone(),
        args: spec.args.clone(),
        status,
        version,
        raw_output,
        path,
        detected_manager: None,
        managed_versions: Vec::new(),
        is_custom: spec.is_custom,
    }
}

fn parse_nvm_version_from_script(contents: &str) -> Option<String> {
    // Look for `nvm_echo '0.xx.y'` or `echo '0.xx.y'` inside nvm's `"--version"` case branch.
    let marker_idx = contents.find("\"--version\"")?;
    let tail = &contents[marker_idx..];
    for line in tail.lines().take(6) {
        let trimmed = line.trim();
        let rest = trimmed
            .strip_prefix("nvm_echo ")
            .or_else(|| trimmed.strip_prefix("echo "));
        if let Some(val) = rest {
            let cleaned = val.trim_matches(&['\'', '"', ' '][..]);
            if looks_like_version(cleaned) {
                return Some(cleaned.to_string());
            }
        }
    }
    None
}

fn discover_pyenv_versions() -> Vec<ManagedVersion> {
    if find_in_path("pyenv").is_none() {
        return Vec::new();
    }
    let Ok(output) = run_with_timeout("pyenv", &["versions".into()], COMMAND_TIMEOUT) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let active = line.trim_start().starts_with('*');
            let cleaned = line.trim().trim_start_matches('*').trim();
            let version = cleaned.split_whitespace().next()?;
            Some(ManagedVersion {
                manager: ManagerKind::Pyenv,
                version: version.to_string(),
                active,
                switch_preview: format!("pyenv global {version}"),
                can_switch: true,
            })
        })
        .collect()
}

fn discover_mise_versions(command: &str) -> Vec<ManagedVersion> {
    if find_in_path("mise").is_none() {
        return Vec::new();
    }
    let tool = mise_tool_name(command);
    let Ok(output) = run_with_timeout(
        "mise",
        &["ls".into(), tool.to_string()],
        COMMAND_TIMEOUT,
    ) else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut cols = line.split_whitespace();
            let _name = cols.next()?;
            let version = cols.next()?;
            let active = line.contains("(set by") || line.contains("active");
            Some(ManagedVersion {
                manager: ManagerKind::Mise,
                version: version.to_string(),
                active,
                switch_preview: format!("mise use -g {tool}@{version}"),
                can_switch: true,
            })
        })
        .collect()
}

fn mise_tool_name(command: &str) -> &str {
    match command {
        "python3" | "pip3" => "python",
        "rustc" | "cargo" => "rust",
        "node" | "npm" => "node",
        other => other,
    }
}

fn asdf_tool_name(command: &str) -> &str {
    match command {
        "python3" | "pip3" => "python",
        "node" | "npm" => "nodejs",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_common_cli_versions() {
        assert_eq!(
            extract_version("rustc 1.100.0 (0ef1bc386 2026-11-09)"),
            Some("1.100.0".into())
        );
        assert_eq!(extract_version("v22.11.0"), Some("22.11.0".into()));
        assert_eq!(
            extract_version("git version 2.43.0"),
            Some("2.43.0".into())
        );
        assert_eq!(
            extract_version("go version go1.23.2 linux/amd64"),
            Some("1.23.2".into())
        );
        assert_eq!(
            extract_version("openjdk version \"21.0.4\" 2024-07-16\nOpenJDK Runtime"),
            Some("21.0.4".into())
        );
        assert_eq!(extract_version("Python 3.12.3"), Some("3.12.3".into()));
        assert_eq!(extract_version("jq-1.7.1"), Some("1.7.1".into()));
        assert_eq!(extract_version("10.9.0"), Some("10.9.0".into()));
        assert_eq!(extract_version("GNU Make 4.3\nBuilt for x86_64"), Some("4.3".into()));
        assert_eq!(extract_version("not a version string"), None);
    }

    #[test]
    fn config_roundtrip_saves_only_custom_tools() {
        let dir = env::temp_dir().join(format!("toolver-test-{}", std::process::id()));
        let path = dir.join("tools.toml");
        let tools = vec![
            ToolSpec {
                name: "Built-in".into(),
                category: "CLI".into(),
                command: "ls".into(),
                args: vec!["--version".into()],
                preferred_manager: None,
                is_custom: false,
            },
            ToolSpec {
                name: "Docker Compose".into(),
                category: "Container".into(),
                command: "docker".into(),
                args: vec!["compose".into(), "version".into()],
                preferred_manager: None,
                is_custom: true,
            },
        ];

        save_custom_tools_to(&path, &tools).expect("save should succeed");
        let loaded = load_custom_tools_from(&path).expect("load should succeed");

        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].name, "Docker Compose");
        assert_eq!(loaded[0].args, vec!["compose", "version"]);
        assert!(loaded[0].is_custom);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_tool_specs_overrides_matching_name() {
        let custom = vec![ToolSpec {
            name: "Git".into(),
            category: "VCS".into(),
            command: "git".into(),
            args: vec!["--version".into()],
            preferred_manager: None,
            is_custom: true,
        }];
        let merged = build_tool_specs(&custom);
        let git_entries: Vec<_> = merged.iter().filter(|t| t.name == "Git").collect();
        assert_eq!(git_entries.len(), 1);
        assert!(git_entries[0].is_custom);
    }
}
