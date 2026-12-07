//! Shared `~/.omnipipe/config.json` state, CLI/Ollama/API scanner, and live-streaming execution runners.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::env;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

#[cfg(target_os = "windows")]
use std::os::windows::process::CommandExt;

#[cfg(target_os = "windows")]
const CREATE_NO_WINDOW: u32 = 0x08000000;

pub const DEV_PRO_KEY: &str = "OPIPE-DEV-PRO";
pub const ACCOUNT_API_BASE: &str = "https://omnipipe.vercel.app";

pub fn api_base() -> String {
    env::var("OMNIPIPE_API_URL")
        .ok()
        .map(|s| s.trim().trim_end_matches('/').to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| ACCOUNT_API_BASE.to_string())
}

pub fn account_dashboard_url() -> String {
    format!("{}/account.html", api_base())
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct AccountInfo {
    #[serde(default)]
    pub token: String,
    #[serde(default)]
    pub user_id: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub subscription_status: Option<String>,
    #[serde(default)]
    pub is_pro: bool,
    #[serde(default)]
    pub synced_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct LicenseInfo {
    #[serde(default)]
    pub active: bool,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub instance_name: Option<String>,
    #[serde(default)]
    pub instance_id: Option<String>,
    #[serde(default)]
    pub mode: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CustomCliSpec {
    #[serde(default)]
    pub binary: String,
    #[serde(default)]
    pub flag: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct OmniConfig {
    #[serde(default)]
    pub api_keys: HashMap<String, String>,
    #[serde(default)]
    pub default_backend: Option<String>,
    #[serde(default)]
    pub models: HashMap<String, String>,
    #[serde(default)]
    pub custom_clis: HashMap<String, CustomCliSpec>,
    #[serde(default)]
    pub license: LicenseInfo,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<AccountInfo>,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct BackendItem {
    pub id: String,
    pub category: String,
    pub name: String,
    pub available: bool,
    pub detail: String,
    pub binary_path: Option<PathBuf>,
}

pub fn config_path() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    home.join(".omnipipe").join("config.json")
}

pub fn load_config() -> OmniConfig {
    let path = config_path();
    if !path.exists() {
        return OmniConfig::default();
    }
    match fs::read_to_string(&path) {
        Ok(content) => serde_json::from_str(&content).unwrap_or_default(),
        Err(_) => OmniConfig::default(),
    }
}

pub fn save_config(cfg: &OmniConfig) -> Result<(), String> {
    let path = config_path();
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(cfg).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())
}

pub fn is_pro(cfg: &OmniConfig) -> bool {
    if let Some(acc) = &cfg.account {
        if !acc.token.trim().is_empty() && acc.is_pro {
            return true;
        }
    }
    cfg.license.active && cfg.license.key.as_deref().map(|k| !k.is_empty()).unwrap_or(false)
}

pub fn mask_key(key: &str) -> String {
    let clean = key.trim();
    if clean.is_empty() {
        return "Not configured".to_string();
    }
    if clean.len() <= 8 {
        return "*".repeat(clean.len());
    }
    format!("{}...{}", &clean[..4], &clean[clean.len() - 4..])
}

pub fn get_api_key(cfg: &OmniConfig, provider: &str) -> Option<(String, String)> {
    let env_var = match provider {
        "gemini" => "GEMINI_API_KEY",
        "openai" => "OPENAI_API_KEY",
        "anthropic" => "ANTHROPIC_API_KEY",
        "groq" => "GROQ_API_KEY",
        _ => return None,
    };
    if let Ok(val) = env::var(env_var) {
        let trimmed = val.trim().to_string();
        if !trimmed.is_empty() {
            return Some((trimmed, format!("env:{env_var}")));
        }
    }
    if let Some(val) = cfg.api_keys.get(provider) {
        let trimmed = val.trim().to_string();
        if !trimmed.is_empty() {
            return Some((trimmed, "config.json".to_string()));
        }
    }
    None
}

fn build_search_path() -> String {
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("."));
    let mut extra_dirs = vec![
        home.join(".cargo").join("bin"),
        home.join(".local").join("bin"),
        home.join(".npm-global").join("bin"),
        home.join(".bun").join("bin"),
        home.join(".volta").join("bin"),
        home.join(".opencode").join("bin"),
        PathBuf::from("/opt/homebrew/bin"),
        PathBuf::from("/opt/homebrew/sbin"),
        PathBuf::from("/usr/local/bin"),
        PathBuf::from("/Applications/Antigravity.app/Contents/Resources/app/bin"),
        PathBuf::from("/Applications/Ollama.app/Contents/Resources"),
        home.join("AppData").join("Roaming").join("npm"),
        home.join("AppData").join("Local").join("agy").join("bin"),
        home.join("AppData").join("Local").join("Programs"),
        home.join("AppData").join("Local").join("Programs").join("Ollama"),
        home.join("AppData").join("Local").join("Programs").join("Antigravity"),
        home.join("AppData").join("Local").join("Programs").join("Antigravity").join("bin"),
        home.join("AppData").join("Local").join("Programs").join("claude"),
    ];

    let nvm_node_dir = home.join(".nvm").join("versions").join("node");
    if let Ok(entries) = fs::read_dir(&nvm_node_dir) {
        for entry in entries.flatten() {
            let bin_dir = entry.path().join("bin");
            if bin_dir.is_dir() {
                extra_dirs.push(bin_dir);
            }
        }
    }

    let programs_dir = home.join("AppData").join("Local").join("Programs");
    if let Ok(entries) = fs::read_dir(&programs_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() {
                extra_dirs.push(p.clone());
                let bin_sub = p.join("bin");
                if bin_sub.is_dir() {
                    extra_dirs.push(bin_sub);
                }
                let res_bin = p.join("resources").join("app").join("bin");
                if res_bin.is_dir() {
                    extra_dirs.push(res_bin);
                }
            }
        }
    }

    let current_path = env::var("PATH").unwrap_or_default();
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut parts: Vec<String> = current_path
        .split(sep)
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect();

    for d in extra_dirs {
        if d.exists() {
            let d_str = d.to_string_lossy().to_string();
            if !parts.iter().any(|existing| existing.eq_ignore_ascii_case(&d_str)) {
                parts.push(d_str);
            }
        }
    }
    parts.join(sep)
}

pub fn find_binary(binary_name: &str) -> Option<PathBuf> {
    let search_path = build_search_path();
    let cwd = env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    which::which_in(binary_name, Some(search_path), cwd).ok()
}

pub fn scan_all_backends(cfg: &OmniConfig) -> Vec<BackendItem> {
    let mut items = Vec::new();

    let cli_specs = [
        ("cli:agy", "agy", "Antigravity CLI"),
        ("cli:claude", "claude", "Claude Code"),
        ("cli:fcc-claude", "fcc-claude", "FCC Claude CLI"),
        ("cli:codex", "codex", "OpenAI Codex CLI"),
        ("cli:opencode", "opencode", "OpenCode CLI"),
        ("cli:ollama", "ollama", "Ollama CLI"),
        ("cli:craft-anything", "craft-anything", "Craft Anything"),
    ];

    for (id, bin, name) in cli_specs {
        let found = find_binary(bin);
        let detail = match &found {
            Some(p) => p.to_string_lossy().to_string(),
            None => "Not found in PATH".to_string(),
        };
        items.push(BackendItem {
            id: id.to_string(),
            category: "CLI Agent".to_string(),
            name: name.to_string(),
            available: found.is_some(),
            detail,
            binary_path: found,
        });
    }

    for (custom_name, spec) in &cfg.custom_clis {
        let clean = custom_name.trim().trim_start_matches("cli:");
        if clean.is_empty() {
            continue;
        }
        let cid = format!("cli:{clean}");
        if items.iter().any(|x| x.id.eq_ignore_ascii_case(&cid)) {
            continue;
        }
        let bin_target = if spec.binary.trim().is_empty() {
            clean
        } else {
            spec.binary.trim()
        };
        let found = find_binary(bin_target);
        let detail = match &found {
            Some(p) => p.to_string_lossy().to_string(),
            None => format!("Not found ({bin_target})"),
        };
        items.push(BackendItem {
            id: cid,
            category: "Custom CLI".to_string(),
            name: format!("Custom CLI ({clean})"),
            available: found.is_some(),
            detail,
            binary_path: found,
        });
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_millis(800))
        .timeout_read(Duration::from_millis(800))
        .build();

    if let Ok(resp) = agent.get("http://localhost:11434/api/tags").call() {
        if let Ok(json) = resp.into_json::<Value>() {
            if let Some(models) = json.get("models").and_then(|m| m.as_array()) {
                for m in models {
                    if let Some(name) = m.get("name").and_then(|n| n.as_str()) {
                        items.push(BackendItem {
                            id: format!("ollama:{name}"),
                            category: "Local Model".to_string(),
                            name: format!("Ollama ({name})"),
                            available: true,
                            detail: "localhost:11434".to_string(),
                            binary_path: None,
                        });
                    }
                }
            }
        }
    }

    let api_specs = [
        ("gemini", "api:gemini", "Google Gemini 2.5 Flash", "GEMINI_API_KEY"),
        ("openai", "api:openai", "OpenAI GPT-4o Mini", "OPENAI_API_KEY"),
        ("anthropic", "api:anthropic", "Anthropic Claude 3.5 Sonnet", "ANTHROPIC_API_KEY"),
        ("groq", "api:groq", "Groq Llama 3.3 70B", "GROQ_API_KEY"),
    ];

    for (provider, id, name, env_var) in api_specs {
        let key_info = get_api_key(cfg, provider);
        let (available, detail) = match key_info {
            Some((k, src)) => (true, format!("{} ({})", mask_key(&k), src)),
            None => (false, format!("Missing ({env_var})")),
        };
        items.push(BackendItem {
            id: id.to_string(),
            category: "Cloud API".to_string(),
            name: name.to_string(),
            available,
            detail,
            binary_path: None,
        });
    }

    items
}

pub fn list_models_for_backend(backend_id: &str) -> Vec<(String, String)> {
    let base_id = backend_id.split('@').next().unwrap_or(backend_id).trim().to_lowercase();
    let mut models = Vec::new();

    if base_id == "cli:agy" {
        for (id, desc) in [
            ("gemini-4-argon-medium", "Gemini 4 Argon (Medium)"),
            ("gemini-4-argon-high", "Gemini 4 Argon (High)"),
            ("gemini-4-neon-high", "Gemini 4 Neon (High)"),
            ("gemini-4-neon-xhigh", "Gemini 4 Neon (XHigh)"),
            ("gemini-4-neon-medium", "Gemini 4 Neon (Medium)"),
            ("gemini-4-carbon-high", "Gemini 4 Carbon (High)"),
            ("gemini-4-carbon-medium", "Gemini 4 Carbon (Medium)"),
            ("gemini-4-hydrogen-high", "Gemini 4 Hydrogen (High)"),
            ("gemini-3.8-flash-high", "Gemini 3.8 Flash (High)"),
            ("claude-sonnet-5-5-high", "Claude Sonnet 5.5 (High)"),
            ("claude-opus-5-5-high", "Claude Opus 5.5 (High)"),
        ] {
            models.push((id.to_string(), desc.to_string()));
        }
    } else if base_id == "cli:claude" || base_id.contains("claude") {
        for (id, desc) in [
            ("sonnet", "Claude Sonnet (Default)"),
            ("opus", "Claude Opus"),
            ("haiku", "Claude Haiku"),
            ("claude-sonnet-4-5", "Claude Sonnet 4.5"),
            ("claude-opus-4-1", "Claude Opus 4.1"),
        ] {
            models.push((id.to_string(), desc.to_string()));
        }
    } else if base_id == "cli:codex" {
        for (id, desc) in [
            ("o4-mini", "OpenAI o4-mini (Default)"),
            ("o3", "OpenAI o3"),
            ("gpt-4.1", "OpenAI GPT-4.1"),
            ("gpt-4o", "OpenAI GPT-4o"),
        ] {
            models.push((id.to_string(), desc.to_string()));
        }
    } else if base_id == "cli:opencode" {
        for (id, desc) in [
            ("opencode/deepseek-v4.1-flash-free", "DeepSeek v4.1 Flash"),
            ("opencode/nemotron-3.5-lightning-free", "Nemotron 3.5 Lightning"),
            ("opencode/mimo-v2.6-flash-free", "MiMo v2.6 Flash"),
            ("opencode/beam-free", "OpenCode Beam"),
        ] {
            models.push((id.to_string(), desc.to_string()));
        }
    } else if base_id == "api:gemini" {
        for (id, desc) in [
            ("gemini-2.5-flash", "Gemini 2.5 Flash (Default)"),
            ("gemini-2.5-pro", "Gemini 2.5 Pro"),
            ("gemini-2.0-flash", "Gemini 2.0 Flash"),
        ] {
            models.push((id.to_string(), desc.to_string()));
        }
    } else if base_id == "api:openai" {
        for (id, desc) in [
            ("gpt-4o-mini", "GPT-4o Mini (Default)"),
            ("gpt-4o", "GPT-4o"),
            ("gpt-4.1", "GPT-4.1"),
        ] {
            models.push((id.to_string(), desc.to_string()));
        }
    } else if base_id == "api:anthropic" {
        for (id, desc) in [
            ("claude-3-5-sonnet-latest", "Claude 3.5 Sonnet"),
            ("claude-3-7-sonnet-latest", "Claude 3.7 Sonnet"),
        ] {
            models.push((id.to_string(), desc.to_string()));
        }
    } else if base_id == "api:groq" {
        for (id, desc) in [
            ("llama-3.3-70b-versatile", "Llama 3.3 70B"),
            ("llama-3.1-8b-instant", "Llama 3.1 8B"),
        ] {
            models.push((id.to_string(), desc.to_string()));
        }
    }

    models
}

/// Stream output line-by-line via `on_line` callback while also returning the full output string.
pub fn execute_backend_streaming<F>(
    cfg: &OmniConfig,
    backend_id: &str,
    prompt: &str,
    model_override: Option<&str>,
    mut on_line: F,
) -> Result<String, String>
where
    F: FnMut(String),
{
    let (clean_id, inline_model) = match backend_id.split_once('@') {
        Some((b, m)) => (b.trim(), Some(m.trim().to_string())),
        None => (backend_id.trim(), None),
    };

    let parts: Vec<&str> = clean_id.splitn(2, ':').collect();
    if parts.len() != 2 {
        return Err(format!(
            "Invalid backend ID '{clean_id}'. Expected 'cli:<agent>', 'api:<provider>', or 'ollama:<model>'."
        ));
    }
    let prefix = parts[0].trim().to_lowercase();
    let target = parts[1].trim();

    let effective_model = model_override
        .filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("default"))
        .map(|s| s.to_string())
        .or(inline_model)
        .or_else(|| cfg.models.get(clean_id).cloned());

    match prefix.as_str() {
        "cli" => {
            let custom_spec = cfg.custom_clis.get(target);
            run_cli_agent_streaming(target, prompt, effective_model.as_deref(), custom_spec, &mut on_line)
        }
        "ollama" => {
            on_line(format!("● Connecting to local Ollama ({})...", effective_model.as_deref().unwrap_or(target)));
            let res = run_ollama(effective_model.as_deref().unwrap_or(target), prompt)?;
            for line in res.lines() {
                on_line(line.to_string());
            }
            Ok(res)
        }
        "api" => {
            on_line(format!(
                "● Calling Cloud API api:{} ({})...",
                target,
                effective_model.as_deref().unwrap_or("default")
            ));
            let res = run_cloud_api(cfg, target, prompt, effective_model.as_deref())?;
            for line in res.lines() {
                on_line(line.to_string());
            }
            Ok(res)
        }
        _ => Err(format!("Unknown backend prefix '{prefix}'.")),
    }
}

fn run_cli_agent_streaming<F>(
    agent_name: &str,
    prompt: &str,
    model_override: Option<&str>,
    custom_spec: Option<&CustomCliSpec>,
    on_line: &mut F,
) -> Result<String, String>
where
    F: FnMut(String),
{
    let bin_lookup = custom_spec
        .map(|s| s.binary.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or(agent_name);

    let bin_path = find_binary(bin_lookup)
        .or_else(|| find_binary(agent_name))
        .ok_or_else(|| {
            format!("CLI agent binary '{bin_lookup}' was not found on your system PATH.")
        })?;

    let ext = bin_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let mut args: Vec<String> = Vec::new();
    match agent_name {
        "agy" | "claude" | "fcc-claude" => {
            if let Some(m) = model_override {
                if !m.is_empty() {
                    args.push("--model".to_string());
                    args.push(m.to_string());
                }
            }
            args.push("-p".to_string());
            args.push(prompt.to_string());
        }
        "codex" => {
            if let Some(m) = model_override {
                if !m.is_empty() {
                    args.push("--model".to_string());
                    args.push(m.to_string());
                }
            }
            args.push(prompt.to_string());
        }
        "ollama" => {
            args.push("run".to_string());
            args.push(model_override.unwrap_or("llama3.2").to_string());
            args.push(prompt.to_string());
        }
        "opencode" => {
            args.push("run".to_string());
            if let Some(m) = model_override {
                if !m.is_empty() {
                    args.push("--model".to_string());
                    args.push(m.to_string());
                }
            }
            args.push(prompt.to_string());
        }
        _ => {
            if let Some(m) = model_override {
                if !m.is_empty() {
                    args.push("--model".to_string());
                    args.push(m.to_string());
                }
            }
            let flag = custom_spec
                .map(|s| s.flag.trim())
                .filter(|f| !f.is_empty())
                .unwrap_or("-p");
            if !flag.eq_ignore_ascii_case("none") {
                args.push(flag.to_string());
            }
            args.push(prompt.to_string());
        }
    }

    on_line(format!(
        "● Spawned {} {}",
        agent_name,
        model_override.map(|m| format!("(--model {m})")).unwrap_or_default()
    ));

    let mut cmd = if cfg!(windows) && (ext == "cmd" || ext == "bat") {
        let mut c = Command::new("cmd.exe");
        c.arg("/C").arg(&bin_path);
        for a in &args {
            c.arg(a);
        }
        c
    } else if cfg!(windows) && ext == "ps1" {
        let mut c = Command::new("powershell.exe");
        c.arg("-NoProfile")
            .arg("-ExecutionPolicy")
            .arg("Bypass")
            .arg("-File")
            .arg(&bin_path);
        for a in &args {
            c.arg(a);
        }
        c
    } else {
        let mut c = Command::new(&bin_path);
        for a in &args {
            c.arg(a);
        }
        c
    };

    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());

    #[cfg(target_os = "windows")]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Failed to launch CLI agent '{agent_name}': {e}"))?;

    let mut collected = Vec::new();

    if let Some(stdout) = child.stdout.take() {
        let reader = BufReader::new(stdout);
        for line in reader.lines().map_while(Result::ok) {
            on_line(line.clone());
            collected.push(line);
        }
    }

    let mut err_lines = Vec::new();
    if let Some(stderr) = child.stderr.take() {
        let reader = BufReader::new(stderr);
        for line in reader.lines().map_while(Result::ok) {
            if !line.trim().is_empty() {
                err_lines.push(line);
            }
        }
    }

    let status = child
        .wait()
        .map_err(|e| format!("Failed waiting for CLI agent '{agent_name}': {e}"))?;

    if !status.success() && collected.is_empty() {
        let detail = if err_lines.is_empty() {
            format!("exit status {status}")
        } else {
            err_lines.join("\n")
        };
        return Err(format!("CLI agent '{agent_name}' error: {detail}"));
    }

    if collected.is_empty() && !err_lines.is_empty() {
        for l in &err_lines {
            on_line(l.clone());
        }
        return Ok(err_lines.join("\n"));
    }

    Ok(collected.join("\n"))
}

fn run_ollama(model_name: &str, prompt: &str) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(3))
        .timeout_read(Duration::from_secs(120))
        .build();

    let payload = serde_json::json!({
        "model": model_name,
        "prompt": prompt,
        "stream": false
    });

    match agent.post("http://localhost:11434/api/generate").send_json(payload) {
        Ok(resp) => {
            let json: Value = resp.into_json().map_err(|e| e.to_string())?;
            if let Some(err) = json.get("error").and_then(|e| e.as_str()) {
                return Err(format!("Ollama error: {err}"));
            }
            Ok(json
                .get("response")
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .trim()
                .to_string())
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(format!("Ollama HTTP {code}: {body}"))
        }
        Err(e) => Err(format!(
            "Could not connect to local Ollama server at http://localhost:11434 ({e})."
        )),
    }
}

fn run_cloud_api(cfg: &OmniConfig, provider: &str, prompt: &str, model_override: Option<&str>) -> Result<String, String> {
    let (api_key, _) = get_api_key(cfg, provider).ok_or_else(|| {
        format!("No API key configured for 'api:{provider}'. Open the API Keys tab or run `opipe auth {provider} <KEY>`.")
    })?;

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(60))
        .build();

    match provider {
        "gemini" => {
            let model_name = model_override.unwrap_or("gemini-2.5-flash");
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/{model_name}:generateContent?key={api_key}"
            );
            let payload = serde_json::json!({
                "contents": [{ "parts": [{ "text": prompt }] }]
            });
            match agent.post(&url).send_json(payload) {
                Ok(resp) => {
                    let data: Value = resp.into_json().map_err(|e| e.to_string())?;
                    let text = data
                        .get("candidates")
                        .and_then(|c| c.get(0))
                        .and_then(|c| c.get("content"))
                        .and_then(|c| c.get("parts"))
                        .and_then(|p| p.as_array())
                        .map(|parts| {
                            parts
                                .iter()
                                .filter_map(|p| p.get("text").and_then(|t| t.as_str()))
                                .collect::<Vec<_>>()
                                .join("")
                        })
                        .unwrap_or_default();
                    Ok(text.trim().to_string())
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let body = resp.into_string().unwrap_or_default();
                    Err(format!("Gemini API error (HTTP {code}): {}", extract_err(&body)))
                }
                Err(e) => Err(format!("Network error contacting Gemini API: {e}")),
            }
        }
        "openai" | "groq" => {
            let (url, default_m, label) = if provider == "openai" {
                ("https://api.openai.com/v1/chat/completions", "gpt-4o-mini", "OpenAI")
            } else {
                ("https://api.groq.com/openai/v1/chat/completions", "llama-3.3-70b-versatile", "Groq")
            };
            let model = model_override.unwrap_or(default_m);
            let payload = serde_json::json!({
                "model": model,
                "messages": [{ "role": "user", "content": prompt }]
            });
            match agent
                .post(url)
                .set("Authorization", &format!("Bearer {api_key}"))
                .send_json(payload)
            {
                Ok(resp) => {
                    let data: Value = resp.into_json().map_err(|e| e.to_string())?;
                    let text = data
                        .get("choices")
                        .and_then(|c| c.get(0))
                        .and_then(|c| c.get("message"))
                        .and_then(|m| m.get("content"))
                        .and_then(|t| t.as_str())
                        .unwrap_or_default();
                    Ok(text.trim().to_string())
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let body = resp.into_string().unwrap_or_default();
                    Err(format!("{label} API error (HTTP {code}): {}", extract_err(&body)))
                }
                Err(e) => Err(format!("Network error contacting {label} API: {e}")),
            }
        }
        "anthropic" => {
            let model = model_override.unwrap_or("claude-3-5-sonnet-latest");
            let payload = serde_json::json!({
                "model": model,
                "max_tokens": 4096,
                "messages": [{ "role": "user", "content": prompt }]
            });
            match agent
                .post("https://api.anthropic.com/v1/messages")
                .set("x-api-key", &api_key)
                .set("anthropic-version", "2023-06-01")
                .send_json(payload)
            {
                Ok(resp) => {
                    let data: Value = resp.into_json().map_err(|e| e.to_string())?;
                    let text = data
                        .get("content")
                        .and_then(|c| c.as_array())
                        .map(|blocks| {
                            blocks
                                .iter()
                                .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                                .collect::<Vec<_>>()
                                .join("")
                        })
                        .unwrap_or_default();
                    Ok(text.trim().to_string())
                }
                Err(ureq::Error::Status(code, resp)) => {
                    let body = resp.into_string().unwrap_or_default();
                    Err(format!("Anthropic API error (HTTP {code}): {}", extract_err(&body)))
                }
                Err(e) => Err(format!("Network error contacting Anthropic API: {e}")),
            }
        }
        _ => Err(format!("Unsupported provider '{provider}'.")),
    }
}

pub fn activate_license_key(cfg: &mut OmniConfig, key: &str) -> Result<String, String> {
    let clean = key.trim();
    if clean.is_empty() {
        return Err("License key cannot be empty.".to_string());
    }
    if clean == DEV_PRO_KEY {
        cfg.license = LicenseInfo {
            active: true,
            key: Some(clean.to_string()),
            instance_name: Some("omnipipe-desktop".to_string()),
            instance_id: None,
            mode: Some("dev_override".to_string()),
        };
        save_config(cfg)?;
        return Ok("OmniPipe Pro activated via developer override key (OPIPE-DEV-PRO).".to_string());
    }

    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .build();

    let resp = agent
        .post("https://api.lemonsqueezy.com/v1/licenses/activate")
        .set("Accept", "application/json")
        .send_form(&[("license_key", clean), ("instance_name", "omnipipe-desktop")]);

    match resp {
        Ok(r) => {
            let data: Value = r.into_json().unwrap_or_default();
            if data.get("activated").and_then(|a| a.as_bool()) == Some(true) {
                cfg.license = LicenseInfo {
                    active: true,
                    key: Some(clean.to_string()),
                    instance_name: Some("omnipipe-desktop".to_string()),
                    instance_id: data
                        .get("instance")
                        .and_then(|i| i.get("id"))
                        .and_then(|id| id.as_str())
                        .map(|s| s.to_string()),
                    mode: Some("lemonsqueezy".to_string()),
                };
                save_config(cfg)?;
                Ok("OmniPipe Pro license activated!".to_string())
            } else {
                Err("License activation rejected by server.".to_string())
            }
        }
        Err(e) => Err(format!("License activation failed: {e}")),
    }
}

pub fn deactivate_license_key(cfg: &mut OmniConfig) -> Result<String, String> {
    cfg.license = LicenseInfo::default();
    save_config(cfg)?;
    Ok("✓ Local license override removed.".to_string())
}

pub fn open_url_in_browser(url: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let spawn_res = Command::new("cmd")
        .args(["/C", "start", "", url])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();

    #[cfg(target_os = "macos")]
    let spawn_res = Command::new("open").arg(url).spawn();

    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let spawn_res = Command::new("xdg-open").arg(url).spawn();

    spawn_res
        .map(|_| ())
        .map_err(|e| format!("Could not open browser: {e}"))
}

pub fn start_browser_login() -> Result<(String, String), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(10))
        .build();
    let url = format!("{}/api/cli/start", api_base());
    match agent.post(&url).call() {
        Ok(resp) => {
            let data: Value = resp.into_json().map_err(|e| e.to_string())?;
            let code = data
                .get("code")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            let login_url = data
                .get("loginUrl")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .trim()
                .to_string();
            if code.is_empty() || login_url.is_empty() {
                return Err("Login server returned an incomplete response.".to_string());
            }
            Ok((code, login_url))
        }
        Err(ureq::Error::Status(code, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(format!("Could not start login (HTTP {code}): {}", extract_err(&body)))
        }
        Err(e) => Err(format!("Network error starting login: {e}")),
    }
}

pub enum LoginPollResult {
    Pending,
    Approved(AccountInfo),
    Expired,
}

pub fn poll_browser_login(code: &str) -> Result<LoginPollResult, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(10))
        .build();
    let url = format!("{}/api/cli/poll?code={}", api_base(), code.trim());
    match agent.get(&url).call() {
        Ok(resp) => {
            let data: Value = resp.into_json().map_err(|e| e.to_string())?;
            let status = data.get("status").and_then(|v| v.as_str()).unwrap_or("");
            if status == "expired" {
                return Ok(LoginPollResult::Expired);
            }
            if status == "approved" {
                let token = data
                    .get("token")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .trim()
                    .to_string();
                if token.is_empty() {
                    return Ok(LoginPollResult::Pending);
                }
                let user = data.get("user");
                return Ok(LoginPollResult::Approved(AccountInfo {
                    token,
                    user_id: user
                        .and_then(|u| u.get("id"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    email: user
                        .and_then(|u| u.get("email"))
                        .and_then(|v| v.as_str())
                        .map(|s| s.to_string()),
                    subscription_status: Some(
                        data.get("subscriptionStatus")
                            .and_then(|v| v.as_str())
                            .unwrap_or("free")
                            .to_string(),
                    ),
                    is_pro: data.get("isPro").and_then(|v| v.as_bool()).unwrap_or(false),
                    synced_at: None,
                }));
            }
            Ok(LoginPollResult::Pending)
        }
        Err(ureq::Error::Status(404 | 410, _)) => Ok(LoginPollResult::Expired),
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(format!("Polling failed (HTTP {status}): {}", extract_err(&body)))
        }
        Err(e) => Err(format!("Network error while waiting for approval: {e}")),
    }
}

pub fn fetch_account_status(token: &str) -> Result<Option<AccountInfo>, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(10))
        .build();
    let url = format!("{}/api/me", api_base());
    match agent
        .get(&url)
        .set("Authorization", &format!("Bearer {}", token.trim()))
        .call()
    {
        Ok(resp) => {
            let data: Value = resp.into_json().map_err(|e| e.to_string())?;
            if data.get("authenticated").and_then(|v| v.as_bool()) != Some(true) {
                return Ok(None);
            }
            let user = data.get("user");
            Ok(Some(AccountInfo {
                token: token.trim().to_string(),
                user_id: user
                    .and_then(|u| u.get("id"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                email: user
                    .and_then(|u| u.get("email"))
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
                subscription_status: Some(
                    data.get("subscriptionStatus")
                        .and_then(|v| v.as_str())
                        .unwrap_or("free")
                        .to_string(),
                ),
                is_pro: data.get("isPro").and_then(|v| v.as_bool()).unwrap_or(false),
                synced_at: None,
            }))
        }
        Err(ureq::Error::Status(401, _)) => Ok(None),
        Err(ureq::Error::Status(status, resp)) => {
            let body = resp.into_string().unwrap_or_default();
            Err(format!("Failed to refresh account (HTTP {status}): {}", extract_err(&body)))
        }
        Err(e) => Err(format!("Network error refreshing account: {e}")),
    }
}

pub fn revoke_account_token(token: &str) {
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(6))
        .timeout_read(Duration::from_secs(6))
        .build();
    let url = format!("{}/api/cli/revoke", api_base());
    let _ = agent
        .post(&url)
        .set("Authorization", &format!("Bearer {}", token.trim()))
        .call();
}

fn extract_err(body: &str) -> String {
    if let Ok(json) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = json
            .get("error")
            .and_then(|e| e.get("message").or(Some(e)))
            .and_then(|m| m.as_str())
        {
            return msg.to_string();
        }
    }
    body.chars().take(240).collect()
}
