#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backend;

use backend::{
    account_dashboard_url, activate_license_key, config_path, deactivate_license_key,
    execute_backend_streaming, fetch_account_status, find_binary, get_api_key, is_pro,
    list_models_for_backend, load_config, mask_key, open_url_in_browser, poll_browser_login,
    revoke_account_token, save_config, scan_all_backends, start_browser_login, AccountInfo,
    BackendItem, CustomCliSpec, LoginPollResult, OmniConfig,
};
use eframe::egui::{
    self, Align, Color32, FontFamily, FontId, Frame, Key, Layout, Margin, RichText, Rounding,
    ScrollArea, Stroke, TextEdit, Vec2,
};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

#[derive(PartialEq, Clone, Copy)]
enum ActiveTab {
    Grid,
    Pipe,
    Keys,
    Account,
}

#[derive(PartialEq, Clone, Copy)]
enum AgentState {
    Idle,
    Running,
    Done,
    Error,
}

struct AgentNode {
    id: usize,
    backend_id: String,
    accent: Color32,
    model: String,
    pane_prompt: String,
    state: AgentState,
    started_at: Option<Instant>,
    elapsed_secs: f32,
    output_lines: Vec<String>,
    last_prompt: String,
}

enum AppEvent {
    OutputLine {
        node_id: usize,
        line: String,
    },
    NodeFinished {
        node_id: usize,
        result: Result<String, String>,
    },
    ScanFinished(Vec<BackendItem>),
    AccountLoginStarted {
        code: String,
        login_url: String,
    },
    AccountLoginCompleted(Result<AccountInfo, String>),
    AccountStatusRefreshed {
        result: Result<Option<AccountInfo>, String>,
        silent: bool,
    },
    AccountSignedOut(String),
}

struct OmniPipeApp {
    config: OmniConfig,
    backends: Vec<BackendItem>,
    tab: ActiveTab,
    nodes: Vec<AgentNode>,
    next_id: usize,
    shared_prompt: String,
    expanded_node_id: Option<usize>,
    show_right_panel: bool,
    tx: Sender<AppEvent>,
    rx: Receiver<AppEvent>,
    clock: Instant,
    // Pipe tab
    pipe_chain: Vec<String>,
    pipe_output: Vec<String>,
    pipe_running: bool,
    // Keys & Custom CLI tab
    key_inputs: [String; 4],
    license_input: String,
    custom_cli_name: String,
    custom_cli_flag: String,
    status_msg: Option<String>,
    // Cloud Account Manager
    account_busy: bool,
    pending_login_code: Option<String>,
    pending_login_url: Option<String>,
}

impl OmniPipeApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::setup_clean_theme(&cc.egui_ctx);

        let config = load_config();
        let backends = scan_all_backends(&config);
        let (tx, rx) = channel();

        let mut app = Self {
            config,
            backends,
            tab: ActiveTab::Grid,
            nodes: Vec::new(),
            next_id: 1,
            shared_prompt: String::new(),
            expanded_node_id: None,
            show_right_panel: true,
            tx,
            rx,
            clock: Instant::now(),
            pipe_chain: Vec::new(),
            pipe_output: Vec::new(),
            pipe_running: false,
            key_inputs: [String::new(), String::new(), String::new(), String::new()],
            license_input: String::new(),
            custom_cli_name: String::new(),
            custom_cli_flag: "-p".to_string(),
            status_msg: None,
            account_busy: false,
            pending_login_code: None,
            pending_login_url: None,
        };

        app.init_real_detected_nodes();
        if app
            .config
            .account
            .as_ref()
            .map(|a| !a.token.trim().is_empty())
            .unwrap_or(false)
        {
            app.refresh_account(true);
        }
        app
    }

    fn setup_clean_theme(ctx: &egui::Context) {
        let mut style = (*ctx.style()).clone();
        style.spacing.item_spacing = Vec2::new(8.0, 6.0);
        style.spacing.button_padding = Vec2::new(10.0, 5.0);
        style.spacing.window_margin = Margin::same(12.0);
        ctx.set_style(style);

        let mut v = egui::Visuals::dark();
        v.panel_fill = Color32::from_rgb(11, 11, 13);
        v.window_fill = Color32::from_rgb(16, 16, 19);
        v.extreme_bg_color = Color32::from_rgb(8, 8, 10);
        v.faint_bg_color = Color32::from_rgb(18, 18, 22);

        v.widgets.noninteractive.bg_fill = Color32::from_rgb(16, 16, 19);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(34, 34, 40));
        v.widgets.noninteractive.fg_stroke =
            Stroke::new(1.0_f32, Color32::from_rgb(228, 228, 231));
        v.widgets.noninteractive.rounding = Rounding::same(6.0);

        v.widgets.inactive.bg_fill = Color32::from_rgb(22, 22, 26);
        v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(44, 44, 52));
        v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(212, 212, 216));
        v.widgets.inactive.rounding = Rounding::same(6.0);

        v.widgets.hovered.bg_fill = Color32::from_rgb(32, 32, 38);
        v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(113, 113, 122));
        v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(244, 244, 245));
        v.widgets.hovered.rounding = Rounding::same(6.0);

        v.widgets.active.bg_fill = Color32::from_rgb(44, 44, 52);
        v.widgets.active.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(228, 228, 231));
        v.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(255, 255, 255));
        v.widgets.active.rounding = Rounding::same(6.0);

        ctx.set_visuals(v);
    }

    fn accent_for(backend_id: &str) -> Color32 {
        match backend_id {
            "cli:agy" => Color32::from_rgb(129, 140, 248),     // Indigo
            "cli:claude" => Color32::from_rgb(244, 152, 98),   // Warm Amber/Terracotta
            "cli:fcc-claude" => Color32::from_rgb(251, 146, 60), // Vibrant Orange
            "cli:codex" => Color32::from_rgb(74, 222, 128),    // Emerald
            "cli:opencode" => Color32::from_rgb(56, 189, 248), // Sky
            "api:gemini" => Color32::from_rgb(167, 139, 250),  // Violet
            "api:groq" => Color32::from_rgb(251, 191, 36),     // Gold
            "api:openai" => Color32::from_rgb(52, 211, 153),   // Mint
            "api:anthropic" => Color32::from_rgb(251, 146, 60),
            _ => Color32::from_rgb(232, 121, 249),             // Custom CLI accent
        }
    }

    fn init_real_detected_nodes(&mut self) {
        self.nodes.clear();
        let ready: Vec<BackendItem> = self
            .backends
            .iter()
            .filter(|b| b.available)
            .cloned()
            .collect();

        if ready.is_empty() {
            self.add_node("cli:agy");
            self.add_node("cli:claude");
        } else {
            for b in ready {
                self.add_node(&b.id);
            }
        }

        self.pipe_chain = self
            .nodes
            .iter()
            .take(2)
            .map(|n| n.backend_id.clone())
            .collect();
    }

    fn add_node(&mut self, backend_id: &str) {
        let saved_model = self
            .config
            .models
            .get(backend_id)
            .cloned()
            .unwrap_or_else(|| "Default".to_string());

        let id = self.next_id;
        self.next_id += 1;

        self.nodes.push(AgentNode {
            id,
            backend_id: backend_id.to_string(),
            accent: Self::accent_for(backend_id),
            model: saved_model,
            pane_prompt: String::new(),
            state: AgentState::Idle,
            started_at: None,
            elapsed_secs: 0.0,
            output_lines: Vec::new(),
            last_prompt: String::new(),
        });
    }

    fn broadcast_shared_prompt(&mut self) {
        let prompt = self.shared_prompt.trim().to_string();
        if prompt.is_empty() {
            return;
        }
        self.shared_prompt.clear();
        self.config = load_config();

        if prompt.starts_with('/') {
            self.execute_global_slash_command(&prompt);
            return;
        }

        if self.tab == ActiveTab::Pipe {
            self.run_pipe_chain(&prompt);
            return;
        }

        let ids: Vec<usize> = self.nodes.iter().map(|n| n.id).collect();
        for id in ids {
            self.start_node(id, &prompt);
        }
    }

    fn execute_global_slash_command(&mut self, raw: &str) {
        let parts: Vec<&str> = raw.splitn(3, ' ').collect();
        let cmd = parts[0].to_lowercase();

        match cmd.as_str() {
            "/clear" => {
                for n in &mut self.nodes {
                    n.output_lines.clear();
                    n.state = AgentState::Idle;
                    n.elapsed_secs = 0.0;
                }
            }
            "/scan" => {
                self.rescan_backends();
            }
            "/add-cli" => {
                if parts.len() >= 2 {
                    let raw_name = parts[1].trim().trim_start_matches("cli:").to_string();
                    let flag = if parts.len() >= 3 {
                        parts[2].trim().to_string()
                    } else {
                        "-p".to_string()
                    };
                    self.config.custom_clis.insert(
                        raw_name.clone(),
                        CustomCliSpec {
                            binary: raw_name.clone(),
                            flag,
                        },
                    );
                    let _ = save_config(&self.config);
                    self.backends = scan_all_backends(&self.config);
                    let cid = format!("cli:{raw_name}");
                    self.add_node(&cid);
                }
            }
            "/add" | "/use" => {
                if parts.len() >= 2 {
                    let raw_b = parts[1].trim();
                    let b_id = if raw_b.contains(':') {
                        raw_b.to_string()
                    } else {
                        format!("cli:{raw_b}")
                    };
                    self.add_node(&b_id);
                }
            }
            "/model" => {
                if parts.len() >= 2 {
                    let m = raw.splitn(2, ' ').nth(1).unwrap_or("").trim().to_string();
                    for n in &mut self.nodes {
                        n.model = if m.eq_ignore_ascii_case("reset") {
                            "Default".to_string()
                        } else {
                            m.clone()
                        };
                    }
                }
            }
            "/auth" => {
                if parts.len() >= 3 {
                    let prov = parts[1].trim().to_lowercase();
                    let key = parts[2].trim().trim_matches('"').trim_matches('\'').to_string();
                    self.config.api_keys.insert(prov.clone(), key);
                    let _ = save_config(&self.config);
                    self.backends = scan_all_backends(&self.config);
                }
            }
            "/activate" => {
                if parts.len() >= 2 {
                    let _ = activate_license_key(&mut self.config, parts[1].trim());
                }
            }
            "/pipe" => {
                if parts.len() >= 3 {
                    self.pipe_chain = parts[1]
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect();
                    self.tab = ActiveTab::Pipe;
                    self.run_pipe_chain(parts[2].trim());
                }
            }
            _ => {
                for n in &mut self.nodes {
                    n.output_lines.push("Commands: /model <name> | /use <backend_id> | /add-cli <name> | /auth <provider> <key> | /pipe <A,B> <prompt> | /scan | /clear".to_string());
                }
            }
        }
    }

    fn execute_pane_slash_command(&mut self, node_id: usize, raw: &str) {
        let parts: Vec<&str> = raw.splitn(3, ' ').collect();
        let cmd = parts[0].to_lowercase();

        let Some(idx) = self.nodes.iter().position(|n| n.id == node_id) else {
            return;
        };

        match cmd.as_str() {
            "/clear" => {
                self.nodes[idx].output_lines.clear();
                self.nodes[idx].state = AgentState::Idle;
                self.nodes[idx].elapsed_secs = 0.0;
            }
            "/scan" => {
                self.rescan_backends();
                self.nodes[idx]
                    .output_lines
                    .push("Scanning PC for CLI agents, Ollama models, and API keys...".to_string());
            }
            "/add-cli" => {
                if parts.len() < 2 {
                    self.nodes[idx]
                        .output_lines
                        .push("Usage: /add-cli <binary_name> [flag] (e.g. /add-cli fcc-claude -p)".to_string());
                    return;
                }
                let raw_name = parts[1].trim().trim_start_matches("cli:").to_string();
                let flag = if parts.len() >= 3 {
                    parts[2].trim().to_string()
                } else {
                    "-p".to_string()
                };
                self.config.custom_clis.insert(
                    raw_name.clone(),
                    CustomCliSpec {
                        binary: raw_name.clone(),
                        flag: flag.clone(),
                    },
                );
                let _ = save_config(&self.config);
                self.backends = scan_all_backends(&self.config);
                let cid = format!("cli:{raw_name}");
                self.nodes[idx].backend_id = cid.clone();
                self.nodes[idx].accent = Self::accent_for(&cid);
                let found_str = match find_binary(&raw_name) {
                    Some(p) => format!("found at {}", p.display()),
                    None => "saved to config.json".to_string(),
                };
                self.nodes[idx]
                    .output_lines
                    .push(format!("Registered custom CLI {cid} (flag: {flag}, {found_str}) and switched pane to it."));
            }
            "/use" => {
                if parts.len() < 2 {
                    self.nodes[idx]
                        .output_lines
                        .push("Usage: /use <backend_id> (e.g. /use cli:fcc-claude, /use cli:claude, /use cli:agy)".to_string());
                    return;
                }
                let raw_b = parts[1].trim();
                let new_b = if raw_b.contains(':') {
                    raw_b.to_string()
                } else {
                    format!("cli:{raw_b}")
                };
                self.nodes[idx].backend_id = new_b.clone();
                self.nodes[idx].accent = Self::accent_for(&new_b);
                self.nodes[idx].model = self
                    .config
                    .models
                    .get(&new_b)
                    .cloned()
                    .unwrap_or_else(|| "Default".to_string());
                self.nodes[idx]
                    .output_lines
                    .push(format!("Switched this pane to {new_b}"));
            }
            "/model" => {
                let b_id = self.nodes[idx].backend_id.clone();
                if parts.len() < 2
                    || parts[1].trim().eq_ignore_ascii_case("list")
                    || parts[1].trim().eq_ignore_ascii_case("ls")
                {
                    let models = list_models_for_backend(&b_id);
                    let cur_m = self.nodes[idx].model.clone();
                    self.nodes[idx]
                        .output_lines
                        .push(format!("Available models for {b_id} (active: {cur_m}):"));
                    for (m_id, m_desc) in models {
                        self.nodes[idx]
                            .output_lines
                            .push(format!("  - {m_id} ({m_desc})"));
                    }
                    self.nodes[idx]
                        .output_lines
                        .push("Switch with: /model <model_name> or /model reset".to_string());
                    return;
                }
                let raw_arg = raw.splitn(2, ' ').nth(1).unwrap_or("").trim();
                if raw_arg.eq_ignore_ascii_case("reset") || raw_arg.eq_ignore_ascii_case("default")
                {
                    self.nodes[idx].model = "Default".to_string();
                    self.config.models.remove(&b_id);
                    let _ = save_config(&self.config);
                    self.nodes[idx]
                        .output_lines
                        .push(format!("Model for {b_id} reset to Default."));
                } else {
                    let avail = list_models_for_backend(&b_id);
                    let hyphenated = raw_arg.split_whitespace().collect::<Vec<_>>().join("-").to_lowercase();
                    let mut resolved = hyphenated.clone();
                    let tokens: Vec<String> = raw_arg
                        .split_whitespace()
                        .map(|t| t.to_lowercase())
                        .collect();
                    for (m_id, m_desc) in &avail {
                        if m_id.eq_ignore_ascii_case(raw_arg) || m_id.eq_ignore_ascii_case(&hyphenated) {
                            resolved = m_id.clone();
                            break;
                        }
                        let hay = format!("{} {}", m_id.to_lowercase(), m_desc.to_lowercase());
                        if tokens.iter().all(|tok| hay.contains(tok)) {
                            resolved = m_id.clone();
                            break;
                        }
                    }
                    self.nodes[idx].model = resolved.clone();
                    self.config.models.insert(b_id.clone(), resolved.clone());
                    let _ = save_config(&self.config);
                    self.nodes[idx]
                        .output_lines
                        .push(format!("Model for {b_id} set to {resolved}"));
                }
            }
            "/auth" => {
                if parts.len() < 3 {
                    self.nodes[idx]
                        .output_lines
                        .push("Usage: /auth <provider> <api_key> (gemini, openai, anthropic, groq)".to_string());
                    return;
                }
                let prov = parts[1].trim().to_lowercase();
                let key = parts[2].trim().trim_matches('"').trim_matches('\'').to_string();
                self.config.api_keys.insert(prov.clone(), key.clone());
                let _ = save_config(&self.config);
                self.backends = scan_all_backends(&self.config);
                self.nodes[idx]
                    .output_lines
                    .push(format!("Saved API key for api:{prov} ({})", mask_key(&key)));
            }
            "/activate" => {
                if parts.len() < 2 {
                    self.nodes[idx]
                        .output_lines
                        .push("Usage: /activate <LICENSE_KEY> (or OPIPE-DEV-PRO)".to_string());
                    return;
                }
                match activate_license_key(&mut self.config, parts[1].trim()) {
                    Ok(msg) => self.nodes[idx].output_lines.push(msg),
                    Err(err) => self.nodes[idx].output_lines.push(format!("x {err}")),
                }
            }
            _ => {
                self.nodes[idx].output_lines.push(
                    "Commands: /model [name] | /use <backend_id> | /add-cli <name> | /auth <provider> <key> | /scan | /clear | /activate <key>".to_string(),
                );
            }
        }
    }

    fn start_node(&mut self, node_id: usize, user_prompt: &str) {
        let trimmed = user_prompt.trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed.starts_with('/') {
            self.execute_pane_slash_command(node_id, trimmed);
            return;
        }

        let Some(node) = self.nodes.iter_mut().find(|n| n.id == node_id) else {
            return;
        };

        node.state = AgentState::Running;
        node.started_at = Some(Instant::now());
        node.elapsed_secs = 0.0;
        node.last_prompt = trimmed.to_string();
        node.output_lines.clear();
        node.output_lines.push(format!("> {trimmed}"));
        node.output_lines.push(String::new());

        let final_prompt = trimmed.to_string();

        let backend_id = node.backend_id.clone();
        let model_opt = if node.model.eq_ignore_ascii_case("Default") || node.model.trim().is_empty()
        {
            None
        } else {
            Some(node.model.clone())
        };
        let cfg = self.config.clone();
        let tx = self.tx.clone();

        thread::spawn(move || {
            let tx_line = tx.clone();
            let res = execute_backend_streaming(
                &cfg,
                &backend_id,
                &final_prompt,
                model_opt.as_deref(),
                move |line| {
                    let _ = tx_line.send(AppEvent::OutputLine { node_id, line });
                },
            );
            let _ = tx.send(AppEvent::NodeFinished {
                node_id,
                result: res,
            });
        });
    }

    fn run_pipe_chain(&mut self, prompt: &str) {
        if self.pipe_chain.len() < 2 || self.pipe_running {
            return;
        }
        self.pipe_running = true;
        self.pipe_output.clear();
        self.pipe_output.push(format!("❯ Initial Prompt: {prompt}"));

        let chain = self.pipe_chain.clone();
        let cfg = self.config.clone();
        let tx = self.tx.clone();
        let initial = prompt.to_string();

        thread::spawn(move || {
            let mut payload = initial.clone();
            for (idx, b_id) in chain.iter().enumerate() {
                let _ = tx.send(AppEvent::OutputLine {
                    node_id: 0,
                    line: format!("\n── Stage {}/{}: {} ──", idx + 1, chain.len(), b_id),
                });
                let stage_prompt = if idx == 0 {
                    payload.clone()
                } else {
                    format!(
                        "Original request:\n{}\n\nPrevious stage ({}) output:\n{}\n\nRefine and complete:",
                        initial,
                        chain[idx - 1],
                        payload
                    )
                };
                let tx_line = tx.clone();
                match execute_backend_streaming(&cfg, b_id, &stage_prompt, None, move |l| {
                    let _ = tx_line.send(AppEvent::OutputLine {
                        node_id: 0,
                        line: l,
                    });
                }) {
                    Ok(out) => payload = out,
                    Err(e) => {
                        let _ = tx.send(AppEvent::NodeFinished {
                            node_id: 0,
                            result: Err(e),
                        });
                        return;
                    }
                }
            }
            let _ = tx.send(AppEvent::NodeFinished {
                node_id: 0,
                result: Ok(payload),
            });
        });
    }

    fn rescan_backends(&mut self) {
        self.config = load_config();
        let cfg = self.config.clone();
        let tx = self.tx.clone();
        self.status_msg = Some("Scanning local CLIs, Ollama, and API keys...".into());
        thread::spawn(move || {
            let items = scan_all_backends(&cfg);
            let _ = tx.send(AppEvent::ScanFinished(items));
        });
    }

    fn start_account_login(&mut self) {
        if self.account_busy {
            return;
        }
        self.account_busy = true;
        self.pending_login_code = None;
        self.pending_login_url = None;
        self.status_msg = Some("Starting browser sign-in...".into());
        let tx = self.tx.clone();

        thread::spawn(move || {
            let (code, login_url) = match start_browser_login() {
                Ok(pair) => pair,
                Err(e) => {
                    let _ = tx.send(AppEvent::AccountLoginCompleted(Err(e)));
                    return;
                }
            };

            let _ = open_url_in_browser(&login_url);
            let _ = tx.send(AppEvent::AccountLoginStarted {
                code: code.clone(),
                login_url,
            });

            for _ in 0..150 {
                thread::sleep(Duration::from_secs(2));
                match poll_browser_login(&code) {
                    Ok(LoginPollResult::Pending) => continue,
                    Ok(LoginPollResult::Approved(acc)) => {
                        let _ = tx.send(AppEvent::AccountLoginCompleted(Ok(acc)));
                        return;
                    }
                    Ok(LoginPollResult::Expired) => {
                        let _ = tx.send(AppEvent::AccountLoginCompleted(Err(
                            "Login code expired before approval. Please try again.".to_string(),
                        )));
                        return;
                    }
                    Err(e) => {
                        let _ = tx.send(AppEvent::AccountLoginCompleted(Err(e)));
                        return;
                    }
                }
            }

            let _ = tx.send(AppEvent::AccountLoginCompleted(Err(
                "Login timed out after 5 minutes.".to_string(),
            )));
        });
    }

    fn refresh_account(&mut self, silent: bool) {
        let token = match self.config.account.as_ref().map(|a| a.token.trim().to_string()) {
            Some(t) if !t.is_empty() => t,
            _ => {
                if !silent {
                    self.status_msg = Some("Not signed in.".into());
                }
                return;
            }
        };

        if !silent {
            self.account_busy = true;
            self.status_msg = Some("Refreshing account status...".into());
        }
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = fetch_account_status(&token);
            let _ = tx.send(AppEvent::AccountStatusRefreshed { result, silent });
        });
    }

    fn sign_out_account(&mut self) {
        let prev = self.config.account.take();
        let _ = save_config(&self.config);
        self.pending_login_code = None;
        self.pending_login_url = None;

        if let Some(acc) = prev {
            let token = acc.token;
            let email = acc.email;
            let tx = self.tx.clone();
            self.account_busy = true;
            self.status_msg = Some("Signing out...".into());
            thread::spawn(move || {
                if !token.trim().is_empty() {
                    revoke_account_token(&token);
                }
                let msg = match email {
                    Some(e) if !e.is_empty() => format!("✓ Signed out ({e})."),
                    _ => "✓ Signed out.".to_string(),
                };
                let _ = tx.send(AppEvent::AccountSignedOut(msg));
            });
        } else {
            self.status_msg = Some("Already signed out.".into());
        }
    }
}

impl eframe::App for OmniPipeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                AppEvent::OutputLine { node_id: 0, line } => {
                    self.pipe_output.push(line);
                }
                AppEvent::NodeFinished { node_id: 0, result } => {
                    self.pipe_running = false;
                    if let Err(e) = result {
                        self.pipe_output.push(format!("✕ Error: {e}"));
                    } else {
                        self.pipe_output.push("\n✓ Pipeline completed.".into());
                    }
                }
                AppEvent::OutputLine { node_id, line } => {
                    if let Some(n) = self.nodes.iter_mut().find(|n| n.id == node_id) {
                        n.output_lines.push(line);
                        if let Some(st) = n.started_at {
                            n.elapsed_secs = st.elapsed().as_secs_f32();
                        }
                    }
                }
                AppEvent::NodeFinished { node_id, result } => {
                    if let Some(n) = self.nodes.iter_mut().find(|n| n.id == node_id) {
                        if let Some(st) = n.started_at.take() {
                            n.elapsed_secs = st.elapsed().as_secs_f32();
                        }
                        match result {
                            Ok(_) => {
                                n.state = AgentState::Done;
                            }
                            Err(err) => {
                                n.state = AgentState::Error;
                                n.output_lines.push(format!("✕ {err}"));
                            }
                        }
                    }
                }
                AppEvent::ScanFinished(items) => {
                    self.backends = items;
                    self.status_msg = Some("Synced with ~/.omnipipe/config.json".into());
                }
                AppEvent::AccountLoginStarted { code, login_url } => {
                    self.pending_login_code = Some(code.clone());
                    self.pending_login_url = Some(login_url);
                    self.status_msg = Some(format!(
                        "Waiting for browser approval (code: {code})..."
                    ));
                }
                AppEvent::AccountLoginCompleted(res) => {
                    self.account_busy = false;
                    self.pending_login_code = None;
                    self.pending_login_url = None;
                    match res {
                        Ok(acc) => {
                            let label = acc.email.clone().unwrap_or_else(|| "user".into());
                            let plan = if acc.is_pro { "Pro" } else { "Free" };
                            self.config.account = Some(acc);
                            let _ = save_config(&self.config);
                            self.status_msg = Some(format!("✓ Signed in as {label} ({plan})"));
                        }
                        Err(e) => {
                            self.status_msg = Some(format!("✕ {e}"));
                        }
                    }
                }
                AppEvent::AccountStatusRefreshed { result, silent } => {
                    if !silent {
                        self.account_busy = false;
                    }
                    match result {
                        Ok(Some(acc)) => {
                            let label = acc.email.clone().unwrap_or_else(|| "user".into());
                            let plan = if acc.is_pro { "Pro" } else { "Free" };
                            self.config.account = Some(acc);
                            let _ = save_config(&self.config);
                            if !silent {
                                self.status_msg =
                                    Some(format!("✓ Synced account: {label} ({plan})"));
                            }
                        }
                        Ok(None) => {
                            self.config.account = None;
                            let _ = save_config(&self.config);
                            self.status_msg = Some(
                                "Session expired or revoked. Please sign in again.".into(),
                            );
                        }
                        Err(e) => {
                            if !silent {
                                self.status_msg = Some(format!("✕ {e}"));
                            }
                        }
                    }
                }
                AppEvent::AccountSignedOut(msg) => {
                    self.account_busy = false;
                    self.status_msg = Some(msg);
                }
            }
        }

        let mut any_running = self.pipe_running || self.account_busy;
        for n in &mut self.nodes {
            if n.state == AgentState::Running {
                any_running = true;
                if let Some(st) = n.started_at {
                    n.elapsed_secs = st.elapsed().as_secs_f32();
                }
            }
        }
        if any_running {
            ctx.request_repaint_after(Duration::from_millis(33));
        }

        let t = self.clock.elapsed().as_secs_f32();
        let pulse = (t * 4.0).sin() * 0.5 + 0.5;
        let running_count = self
            .nodes
            .iter()
            .filter(|n| n.state == AgentState::Running)
            .count();

        // 1. TOP BAR — Clean, modern, zero clutter
        egui::TopBottomPanel::top("header_bar")
            .frame(
                Frame::none()
                    .fill(Color32::from_rgb(14, 14, 17))
                    .inner_margin(Margin::symmetric(16.0, 10.0))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(28, 28, 34))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("[o-o]")
                            .font(FontId::new(13.0, FontFamily::Monospace))
                            .color(Color32::from_rgb(161, 161, 170)),
                    );
                    ui.label(
                        RichText::new("OmniPipe")
                            .font(FontId::new(15.0, FontFamily::Proportional))
                            .strong()
                            .color(Color32::from_rgb(244, 244, 245)),
                    );
                    ui.label(
                        RichText::new(if is_pro(&self.config) { "PRO" } else { "FREE" })
                            .font(FontId::new(10.5, FontFamily::Monospace))
                            .color(Color32::from_rgb(113, 113, 122)),
                    );

                    ui.add_space(20.0);

                    // Clean Navigation Tabs
                    for (tab_val, label) in [
                        (ActiveTab::Grid, "Workspace Grid"),
                        (ActiveTab::Pipe, "Pipe Chain"),
                        (ActiveTab::Keys, "API Keys"),
                        (ActiveTab::Account, "Account"),
                    ] {
                        let selected = self.tab == tab_val;
                        let btn = egui::Button::new(
                            RichText::new(label).size(12.5).color(if selected {
                                Color32::from_rgb(244, 244, 245)
                            } else {
                                Color32::from_rgb(140, 140, 150)
                            }),
                        )
                        .fill(if selected {
                            Color32::from_rgb(30, 30, 36)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if selected {
                            Stroke::new(1.0_f32, Color32::from_rgb(82, 82, 95))
                        } else {
                            Stroke::NONE
                        });
                        if ui.add(btn).clicked() {
                            self.tab = tab_val;
                        }
                    }

                    // Right Toolbar Controls
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .button(
                                RichText::new(if self.show_right_panel {
                                    "Hide Overview"
                                } else {
                                    "Show Overview"
                                })
                                .size(12.0),
                            )
                            .clicked()
                        {
                            self.show_right_panel = !self.show_right_panel;
                        }

                        ui.menu_button(RichText::new("+ Add Pane").size(12.0).strong(), |ui| {
                            let list: Vec<(String, String, bool)> = self
                                .backends
                                .iter()
                                .map(|b| (b.id.clone(), b.name.clone(), b.available))
                                .collect();
                            for (b_id, b_name, avail) in list {
                                let label = format!(
                                    "{} {} ({})",
                                    if avail { "●" } else { "○" },
                                    b_id,
                                    b_name
                                );
                                if ui.button(RichText::new(label).monospace()).clicked() {
                                    self.add_node(&b_id);
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                            ui.label(
                                RichText::new("Add Custom CLI:")
                                    .font(FontId::new(11.0, FontFamily::Monospace))
                                    .color(Color32::from_rgb(161, 161, 170)),
                            );
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [130.0, 20.0],
                                    TextEdit::singleline(&mut self.custom_cli_name)
                                        .hint_text("e.g. fcc-claude")
                                        .font(FontId::new(11.0, FontFamily::Monospace)),
                                );
                                ui.add_sized(
                                    [42.0, 20.0],
                                    TextEdit::singleline(&mut self.custom_cli_flag)
                                        .hint_text("-p")
                                        .font(FontId::new(11.0, FontFamily::Monospace)),
                                );
                                if ui.button("Add").clicked()
                                    && !self.custom_cli_name.trim().is_empty()
                                {
                                    let raw = self
                                        .custom_cli_name
                                        .trim()
                                        .trim_start_matches("cli:")
                                        .to_string();
                                    let fl = if self.custom_cli_flag.trim().is_empty() {
                                        "-p".to_string()
                                    } else {
                                        self.custom_cli_flag.trim().to_string()
                                    };
                                    self.config.custom_clis.insert(
                                        raw.clone(),
                                        CustomCliSpec {
                                            binary: raw.clone(),
                                            flag: fl,
                                        },
                                    );
                                    let _ = save_config(&self.config);
                                    self.backends = scan_all_backends(&self.config);
                                    let cid = format!("cli:{raw}");
                                    self.add_node(&cid);
                                    self.custom_cli_name.clear();
                                    ui.close_menu();
                                }
                            });
                        });

                        if ui.button(RichText::new("Clear All").size(12.0)).clicked() {
                            for n in &mut self.nodes {
                                n.output_lines.clear();
                                n.state = AgentState::Idle;
                                n.elapsed_secs = 0.0;
                            }
                        }

                        if ui.button(RichText::new("Rescan").size(12.0)).clicked() {
                            self.rescan_backends();
                        }

                        if self.expanded_node_id.is_some() {
                            if ui
                                .button(
                                    RichText::new("Show All Panes")
                                        .size(12.0)
                                        .color(Color32::from_rgb(129, 140, 248)),
                                )
                                .clicked()
                            {
                                self.expanded_node_id = None;
                            }
                        }
                    });
                });
            });

        // 2. BOTTOM SHARED PROMPT DOCK (shown on workspace tabs)
        if self.tab == ActiveTab::Grid || self.tab == ActiveTab::Pipe {
            egui::TopBottomPanel::bottom("bottom_prompt_dock")
                .frame(
                    Frame::none()
                        .fill(Color32::from_rgb(14, 14, 17))
                        .inner_margin(Margin::symmetric(16.0, 12.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(28, 28, 34))),
                )
                .show(ctx, |ui| {
                    let border_col = if running_count > 0 {
                        Color32::from_rgb(74, 222, 128).gamma_multiply(0.5 + 0.5 * pulse)
                    } else {
                        Color32::from_rgb(52, 52, 62)
                    };

                    Frame::none()
                        .fill(Color32::from_rgb(20, 20, 24))
                        .stroke(Stroke::new(1.0_f32, border_col))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(12.0, 9.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("❯")
                                        .font(FontId::new(14.0, FontFamily::Monospace))
                                        .color(Color32::from_rgb(161, 161, 170)),
                                );

                                let btn_w = 165.0;
                                let input_w = (ui.available_width() - btn_w - 16.0).max(120.0);

                                let resp = ui.add_sized(
                                    [input_w, 24.0],
                                    TextEdit::singleline(&mut self.shared_prompt)
                                        .hint_text("Broadcast prompt to all panes (or type /model, /use, /auth, /scan, /clear)...")
                                        .font(FontId::new(13.0, FontFamily::Monospace))
                                        .frame(false),
                                );

                                let enter =
                                    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                let can_run = !self.shared_prompt.trim().is_empty();

                                let btn_label = if self.tab == ActiveTab::Pipe {
                                    format!("Run {}-Stage Pipe ↵", self.pipe_chain.len())
                                } else {
                                    format!("Send to {} Panes ↵", self.nodes.len())
                                };

                                if ui
                                    .add_enabled(
                                        can_run,
                                        egui::Button::new(
                                            RichText::new(btn_label)
                                                .font(FontId::new(12.0, FontFamily::Monospace))
                                                .strong(),
                                        )
                                        .min_size(Vec2::new(btn_w, 26.0)),
                                    )
                                    .clicked()
                                    || (enter && can_run)
                                {
                                    self.broadcast_shared_prompt();
                                    resp.request_focus();
                                }
                            });
                        });
                });
        }

        // 3. RIGHT OVERVIEW SIDEBAR
        if self.show_right_panel && self.tab == ActiveTab::Grid {
            egui::SidePanel::right("right_overview")
                .resizable(true)
                .default_width(230.0)
                .min_width(190.0)
                .frame(
                    Frame::none()
                        .fill(Color32::from_rgb(14, 14, 17))
                        .inner_margin(Margin::symmetric(12.0, 12.0))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(28, 28, 34))),
                )
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} panes · {} running",
                            self.nodes.len(),
                            running_count
                        ))
                        .font(FontId::new(11.5, FontFamily::Monospace))
                        .color(Color32::from_rgb(161, 161, 170)),
                    );
                    ui.add_space(10.0);

                    ScrollArea::vertical().id_salt("overview_scroll").show(ui, |ui| {
                        for n in &self.nodes {
                            let (status_col, status_txt) = match n.state {
                                AgentState::Running => (
                                    Color32::from_rgb(74, 222, 128),
                                    format!("● {:.0}s", n.elapsed_secs),
                                ),
                                AgentState::Done => (
                                    Color32::from_rgb(74, 222, 128),
                                    format!("✓ {:.1}s", n.elapsed_secs),
                                ),
                                AgentState::Error => {
                                    (Color32::from_rgb(248, 113, 113), "✕ error".to_string())
                                }
                                AgentState::Idle => {
                                    (Color32::from_rgb(113, 113, 122), "Idle".to_string())
                                }
                            };

                            Frame::none()
                                .fill(Color32::from_rgb(19, 19, 23))
                                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(34, 34, 40)))
                                .rounding(Rounding::same(6.0))
                                .inner_margin(Margin::symmetric(10.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(&n.backend_id)
                                                .font(FontId::new(12.0, FontFamily::Monospace))
                                                .strong()
                                                .color(n.accent),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(status_txt)
                                                        .font(FontId::new(
                                                            11.0,
                                                            FontFamily::Monospace,
                                                        ))
                                                        .color(status_col),
                                                );
                                            },
                                        );
                                    });
                                    let prompt_summary = if n.last_prompt.trim().is_empty() {
                                        format!("model: {}", n.model)
                                    } else {
                                        n.last_prompt.as_str().to_string()
                                    };
                                    ui.label(
                                        RichText::new(prompt_summary)
                                            .size(11.0)
                                            .color(Color32::from_rgb(130, 130, 140)),
                                    );
                                });
                            ui.add_space(6.0);
                        }
                    });
                });
        }

        // 4. CENTRAL WORKSPACE
        egui::CentralPanel::default()
            .frame(
                Frame::none()
                    .fill(Color32::from_rgb(11, 11, 13))
                    .inner_margin(Margin::symmetric(14.0, 12.0)),
            )
            .show(ctx, |ui| match self.tab {
                ActiveTab::Grid => self.render_grid_view(ui, pulse),
                ActiveTab::Pipe => self.render_pipe_view(ui),
                ActiveTab::Keys => self.render_keys_view(ui),
                ActiveTab::Account => self.render_account_view(ui),
            });
    }
}

impl OmniPipeApp {
    fn render_grid_view(&mut self, ui: &mut egui::Ui, pulse: f32) {
        let visible_indices: Vec<usize> = (0..self.nodes.len())
            .filter(|&i| match self.expanded_node_id {
                Some(exp_id) => self.nodes[i].id == exp_id,
                None => true,
            })
            .collect();

        if visible_indices.is_empty() {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new("No panes open. Click '+ Add Pane' in the top bar.")
                        .color(Color32::from_rgb(130, 130, 140)),
                );
            });
            return;
        }

        let avail = ui.available_size();
        let count = visible_indices.len();
        let cols = if count == 1 {
            1
        } else if count == 2 {
            2
        } else {
            3
        };
        let rows = (count + cols - 1) / cols;
        let gap = 10.0_f32;

        // Compact card dimensions so 3 panes always fit side-by-side cleanly
        let card_w = ((avail.x - gap * ((cols - 1) as f32)) / (cols as f32)).max(180.0);
        let card_h = ((avail.y - gap * ((rows - 1) as f32)) / (rows as f32)).max(150.0);

        let mut remove_id: Option<usize> = None;
        let mut run_req: Option<(usize, String)> = None;

        for r in 0..rows {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for c in 0..cols {
                    let slot = r * cols + c;
                    if slot >= visible_indices.len() {
                        break;
                    }
                    let node_idx = visible_indices[slot];
                    let act = ui
                        .allocate_ui_with_layout(
                            Vec2::new(card_w, card_h),
                            Layout::top_down(Align::Min),
                            |ui| self.render_pane_card(ui, node_idx, Vec2::new(card_w, card_h), pulse),
                        )
                        .inner;
                    match act {
                        CardAction::Remove(id) => remove_id = Some(id),
                        CardAction::Run(id, p) => run_req = Some((id, p)),
                        CardAction::None => {}
                    }
                }
            });
            if r + 1 < rows {
                ui.add_space(gap);
            }
        }

        if let Some(id) = remove_id {
            if self.nodes.len() > 1 {
                self.nodes.retain(|n| n.id != id);
                if self.expanded_node_id == Some(id) {
                    self.expanded_node_id = None;
                }
            }
        }
        if let Some((id, prompt)) = run_req {
            self.start_node(id, &prompt);
        }
    }

    fn render_pane_card(
        &mut self,
        ui: &mut egui::Ui,
        idx: usize,
        size: Vec2,
        pulse: f32,
    ) -> CardAction {
        let mut action = CardAction::None;
        let node_id = self.nodes[idx].id;
        let backend_id = self.nodes[idx].backend_id.clone();
        let accent = self.nodes[idx].accent;
        let state = self.nodes[idx].state;
        let elapsed = self.nodes[idx].elapsed_secs;

        let border_stroke = match state {
            AgentState::Running => {
                Stroke::new(1.5_f32, accent.gamma_multiply(0.55 + 0.45 * pulse))
            }
            AgentState::Error => Stroke::new(1.2_f32, Color32::from_rgb(239, 68, 68)),
            _ => Stroke::new(1.0_f32, Color32::from_rgb(34, 34, 42)),
        };

        let inner_w = (size.x - 20.0).max(140.0);
        let inner_h = (size.y - 16.0).max(120.0);

        Frame::none()
            .fill(Color32::from_rgb(16, 16, 20))
            .stroke(border_stroke)
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                ui.set_width(inner_w);
                ui.set_height(inner_h);

                // Force TOP-DOWN vertical layout inside the card so Header, Prompt, and Logs stack vertically!
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    // 1. PANE HEADER: Backend Name + Status + Model Selector + Expand/Close
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("●").size(11.0).color(accent));
                        ui.label(
                            RichText::new(&backend_id)
                                .font(FontId::new(12.5, FontFamily::Monospace))
                                .strong()
                                .color(Color32::from_rgb(244, 244, 245)),
                        );

                        match state {
                            AgentState::Running => {
                                ui.spinner();
                                ui.label(
                                    RichText::new(format!("{:.1}s", elapsed))
                                        .font(FontId::new(10.5, FontFamily::Monospace))
                                        .color(Color32::from_rgb(74, 222, 128)),
                                );
                            }
                            AgentState::Done => {
                                ui.label(
                                    RichText::new(format!("✓ {:.1}s", elapsed))
                                        .font(FontId::new(10.5, FontFamily::Monospace))
                                        .color(Color32::from_rgb(74, 222, 128)),
                                );
                            }
                            AgentState::Error => {
                                ui.label(
                                    RichText::new("error")
                                        .font(FontId::new(10.5, FontFamily::Monospace))
                                        .color(Color32::from_rgb(248, 113, 113)),
                                );
                            }
                            AgentState::Idle => {}
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .small_button(RichText::new("x").monospace())
                                .on_hover_text("Close pane")
                                .clicked()
                            {
                                action = CardAction::Remove(node_id);
                            }

                            if ui
                                .small_button(RichText::new("[+]").monospace())
                                .on_hover_text("Maximize / restore pane")
                                .clicked()
                            {
                                if self.expanded_node_id == Some(node_id) {
                                    self.expanded_node_id = None;
                                } else {
                                    self.expanded_node_id = Some(node_id);
                                }
                            }

                            let models = list_models_for_backend(&backend_id);
                            egui::ComboBox::from_id_salt(format!("cb_model_{node_id}"))
                                .width(105.0)
                                .selected_text(
                                    RichText::new(&self.nodes[idx].model)
                                        .font(FontId::new(10.5, FontFamily::Monospace))
                                        .color(Color32::from_rgb(180, 180, 190)),
                                )
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(
                                        &mut self.nodes[idx].model,
                                        "Default".to_string(),
                                        "Default",
                                    );
                                    for (m_id, m_desc) in models {
                                        ui.selectable_value(
                                            &mut self.nodes[idx].model,
                                            m_id.clone(),
                                            format!("{m_id} ({m_desc})"),
                                        );
                                    }
                                });
                        });
                    });

                    ui.add_space(5.0);

                    // 2. PANE PROMPT FIELD
                    Frame::none()
                        .fill(Color32::from_rgb(22, 22, 27))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(42, 42, 52)))
                        .rounding(Rounding::same(5.0))
                        .inner_margin(Margin::symmetric(8.0, 4.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Prompt >")
                                        .font(FontId::new(11.0, FontFamily::Monospace))
                                        .strong()
                                        .color(accent),
                                );
                                let input_w = (ui.available_width() - 46.0).max(60.0);
                                let resp = ui.add_sized(
                                    [input_w, 18.0],
                                    TextEdit::singleline(&mut self.nodes[idx].pane_prompt)
                                        .hint_text("Ask or type /model, /use, /clear...")
                                        .font(FontId::new(11.0, FontFamily::Monospace))
                                        .frame(false),
                                );
                                let enter =
                                    resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                                let has_txt = !self.nodes[idx].pane_prompt.trim().is_empty();
                                if (ui.small_button(RichText::new("Run").monospace()).clicked()
                                    || enter)
                                    && has_txt
                                {
                                    let p = self.nodes[idx].pane_prompt.trim().to_string();
                                    self.nodes[idx].pane_prompt.clear();
                                    action = CardAction::Run(node_id, p);
                                    resp.request_focus();
                                }
                            });
                        });

                    ui.add_space(5.0);

                    // 3. TERMINAL RESPONSE AREA
                    let log_h = (ui.available_height() - 2.0).max(50.0);
                    Frame::none()
                        .fill(Color32::from_rgb(10, 10, 13))
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(26, 26, 32)))
                        .rounding(Rounding::same(6.0))
                        .inner_margin(Margin::symmetric(8.0, 6.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.set_height((log_h - 12.0).max(40.0));
                            ScrollArea::vertical()
                                .id_salt(format!("log_area_{node_id}"))
                                .max_height((log_h - 12.0).max(40.0))
                                .auto_shrink([false, false])
                                .stick_to_bottom(true)
                                .show(ui, |ui| {
                                    if self.nodes[idx].output_lines.is_empty() {
                                        ui.label(
                                            RichText::new("Ready — type in Prompt > above (or broadcast below) and press Enter.")
                                                .font(FontId::new(11.0, FontFamily::Monospace))
                                                .color(Color32::from_rgb(90, 90, 102)),
                                        );
                                    } else {
                                        for line in &self.nodes[idx].output_lines {
                                            let color = if line.starts_with('>') || line.starts_with('❯') {
                                                accent
                                            } else if line.starts_with('x') || line.starts_with('✕') {
                                                Color32::from_rgb(248, 113, 113)
                                            } else {
                                                Color32::from_rgb(212, 212, 218)
                                            };
                                            ui.label(
                                                RichText::new(line)
                                                    .font(FontId::new(11.5, FontFamily::Monospace))
                                                    .color(color),
                                            );
                                        }
                                    }
                                });
                        });
                });
            });

        action
    }

    fn render_pipe_view(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new("Sequential Pipe Chain (Stage 1 → Stage 2 → ...)")
                .font(FontId::new(15.0, FontFamily::Proportional))
                .strong()
                .color(Color32::from_rgb(244, 244, 245)),
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new("Click backends to build your chain, then type your prompt in the bottom box.")
                .size(12.0)
                .color(Color32::from_rgb(148, 148, 160)),
        );
        ui.add_space(10.0);

        ui.horizontal_wrapped(|ui| {
            for b in &self.backends {
                let in_chain = self.pipe_chain.contains(&b.id);
                let btn = egui::Button::new(
                    RichText::new(format!(
                        "{} {}",
                        if b.available { "●" } else { "○" },
                        b.id
                    ))
                    .monospace(),
                )
                .stroke(if in_chain {
                    Stroke::new(1.2_f32, Color32::from_rgb(129, 140, 248))
                } else {
                    Stroke::new(1.0_f32, Color32::from_rgb(44, 44, 52))
                });
                if ui.add(btn).clicked() {
                    if let Some(pos) = self.pipe_chain.iter().position(|x| x == &b.id) {
                        if self.pipe_chain.len() > 1 {
                            self.pipe_chain.remove(pos);
                        }
                    } else {
                        self.pipe_chain.push(b.id.clone());
                    }
                }
            }
        });

        ui.add_space(10.0);
        ui.horizontal_wrapped(|ui| {
            for (i, s) in self.pipe_chain.iter().enumerate() {
                ui.label(
                    RichText::new(format!(" {}. {} ", i + 1, s))
                        .monospace()
                        .background_color(Color32::from_rgb(28, 28, 34))
                        .color(Color32::from_rgb(244, 244, 245)),
                );
                if i + 1 < self.pipe_chain.len() {
                    ui.label(RichText::new("→").monospace());
                }
            }
        });

        ui.add_space(12.0);
        Frame::none()
            .fill(Color32::from_rgb(15, 15, 18))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(32, 32, 40)))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::same(12.0))
            .show(ui, |ui| {
                ui.set_min_size(ui.available_size());
                ScrollArea::vertical()
                    .id_salt("pipe_output_scroll")
                    .auto_shrink([false, false])
                    .stick_to_bottom(true)
                    .show(ui, |ui| {
                        if self.pipe_output.is_empty() {
                            ui.label(
                                RichText::new("Ready — type a prompt below to run the sequential pipe chain.")
                                    .monospace()
                                    .color(Color32::from_rgb(100, 100, 112)),
                            );
                        } else {
                            for l in &self.pipe_output {
                                ui.label(RichText::new(l).monospace());
                            }
                        }
                    });
            });
    }

    fn render_keys_view(&mut self, ui: &mut egui::Ui) {
        ScrollArea::vertical().id_salt("keys_scroll").show(ui, |ui| {
            ui.label(
                RichText::new("Cloud API Keys")
                    .font(FontId::new(15.0, FontFamily::Proportional))
                    .strong()
                    .color(Color32::from_rgb(244, 244, 245)),
            );
            ui.label(
                RichText::new(format!("Config file: {}", config_path().display()))
                    .font(FontId::new(11.5, FontFamily::Monospace))
                    .color(Color32::from_rgb(113, 113, 122)),
            );
            self.render_status_banner(ui);
            ui.add_space(10.0);

            let providers = [
                ("gemini", "Google Gemini (api:gemini)"),
                ("openai", "OpenAI (api:openai)"),
                ("anthropic", "Anthropic Claude (api:anthropic)"),
                ("groq", "Groq Cloud (api:groq)"),
            ];

            for (idx, (prov, title)) in providers.iter().enumerate() {
                let current_masked = match get_api_key(&self.config, prov) {
                    Some((k, src)) => format!("{} ({})", mask_key(&k), src),
                    None => "Not configured".to_string(),
                };

                Frame::none()
                    .fill(Color32::from_rgb(18, 18, 22))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(36, 36, 44)))
                    .rounding(Rounding::same(6.0))
                    .inner_margin(Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(*title).strong());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(current_masked)
                                        .monospace()
                                        .color(Color32::from_rgb(161, 161, 170)),
                                );
                            });
                        });
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 80.0).max(120.0);
                            ui.add_sized(
                                [w, 22.0],
                                TextEdit::singleline(&mut self.key_inputs[idx])
                                    .hint_text(format!("Paste {prov} API key..."))
                                    .password(true)
                                    .font(FontId::new(12.0, FontFamily::Monospace)),
                            );
                            if ui.button("Save").clicked() && !self.key_inputs[idx].trim().is_empty() {
                                let val = self.key_inputs[idx].trim().to_string();
                                self.config.api_keys.insert((*prov).to_string(), val);
                                let _ = save_config(&self.config);
                                self.key_inputs[idx].clear();
                                self.backends = scan_all_backends(&self.config);
                                self.status_msg = Some(format!("✓ Saved API key for {prov}."));
                            }
                        });
                    });
                ui.add_space(6.0);
            }
        });
    }

    fn render_status_banner(&self, ui: &mut egui::Ui) {
        if let Some(msg) = &self.status_msg {
            let color = if msg.starts_with('✓') {
                Color32::from_rgb(74, 222, 128)
            } else if msg.starts_with('✕') {
                Color32::from_rgb(248, 113, 113)
            } else {
                Color32::from_rgb(180, 180, 190)
            };
            ui.add_space(6.0);
            Frame::none()
                .fill(Color32::from_rgb(20, 20, 25))
                .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.45)))
                .rounding(Rounding::same(6.0))
                .inner_margin(Margin::symmetric(10.0, 6.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(
                        RichText::new(msg)
                            .font(FontId::new(12.0, FontFamily::Monospace))
                            .color(color),
                    );
                });
        }
    }

    fn render_account_view(&mut self, ui: &mut egui::Ui) {
        ScrollArea::vertical().id_salt("account_scroll").show(ui, |ui| {
            ui.label(
                RichText::new("OmniPipe Account Manager")
                    .font(FontId::new(15.0, FontFamily::Proportional))
                    .strong()
                    .color(Color32::from_rgb(244, 244, 245)),
            );
            ui.label(
                RichText::new(format!("Synced with ~/.omnipipe/config.json ({})", config_path().display()))
                    .font(FontId::new(11.5, FontFamily::Monospace))
                    .color(Color32::from_rgb(113, 113, 122)),
            );
            self.render_status_banner(ui);
            ui.add_space(10.0);

            // 1. CLOUD ACCOUNT CARD
            let acc_opt = self
                .config
                .account
                .as_ref()
                .filter(|a| !a.token.trim().is_empty())
                .cloned();
            let effective_pro = is_pro(&self.config);

            Frame::none()
                .fill(Color32::from_rgb(18, 18, 22))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(36, 36, 44)))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Cloud Session").size(13.5).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (badge_text, badge_col) = match &acc_opt {
                                Some(acc) if acc.is_pro => {
                                    ("● PRO ACCOUNT", Color32::from_rgb(74, 222, 128))
                                }
                                Some(_) => ("● FREE ACCOUNT", Color32::from_rgb(180, 180, 190)),
                                None => ("○ SIGNED OUT", Color32::from_rgb(113, 113, 122)),
                            };
                            ui.label(RichText::new(badge_text).monospace().color(badge_col));
                        });
                    });

                    ui.add_space(8.0);
                    if let Some(acc) = acc_opt {
                        ui.label(
                            RichText::new(
                                acc.email
                                    .as_deref()
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("Signed-in user"),
                            )
                            .size(14.0)
                            .strong()
                            .color(Color32::from_rgb(244, 244, 245)),
                        );
                        ui.label(
                            RichText::new(format!(
                                "Subscription: {}  ·  Effective app tier: {}",
                                acc.subscription_status.as_deref().unwrap_or("free"),
                                if effective_pro { "Pro" } else { "Free" }
                            ))
                            .font(FontId::new(11.5, FontFamily::Monospace))
                            .color(Color32::from_rgb(161, 161, 170)),
                        );
                        if let Some(uid) = &acc.user_id {
                            if !uid.is_empty() {
                                ui.label(
                                    RichText::new(format!("User ID: {uid}"))
                                        .font(FontId::new(11.0, FontFamily::Monospace))
                                        .color(Color32::from_rgb(113, 113, 122)),
                                );
                            }
                        }

                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(!self.account_busy, egui::Button::new("Refresh Status"))
                                .clicked()
                            {
                                self.refresh_account(false);
                            }
                            if ui.button("Manage on Web ↗").clicked() {
                                if let Err(e) = open_url_in_browser(&account_dashboard_url()) {
                                    self.status_msg = Some(format!("✕ {e}"));
                                }
                            }
                            if ui
                                .add_enabled(!self.account_busy, egui::Button::new("Sign Out"))
                                .clicked()
                            {
                                self.sign_out_account();
                            }
                            if self.account_busy {
                                ui.spinner();
                            }
                        });
                    } else {
                        ui.label(
                            RichText::new("Sign in with Google or Email to sync your OmniPipe account across CLI and Desktop.")
                                .size(12.5)
                                .color(Color32::from_rgb(161, 161, 170)),
                        );
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    !self.account_busy,
                                    egui::Button::new(RichText::new("Sign in with Browser").strong()),
                                )
                                .clicked()
                            {
                                self.start_account_login();
                            }
                            if ui.button("Open Web Account ↗").clicked() {
                                if let Err(e) = open_url_in_browser(&account_dashboard_url()) {
                                    self.status_msg = Some(format!("✕ {e}"));
                                }
                            }
                            if self.account_busy {
                                ui.spinner();
                            }
                        });

                        if self.account_busy {
                            if let Some(code) = self.pending_login_code.clone() {
                                ui.add_space(10.0);
                                Frame::none()
                                    .fill(Color32::from_rgb(14, 14, 18))
                                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(56, 56, 68)))
                                    .rounding(Rounding::same(6.0))
                                    .inner_margin(Margin::symmetric(10.0, 8.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(format!("Verification code: {code}"))
                                                    .font(FontId::new(12.5, FontFamily::Monospace))
                                                    .strong()
                                                    .color(Color32::from_rgb(244, 244, 245)),
                                            );
                                            if let Some(url) = self.pending_login_url.clone() {
                                                if ui.small_button("Open Browser Again").clicked() {
                                                    if let Err(e) = open_url_in_browser(&url) {
                                                        self.status_msg = Some(format!("✕ {e}"));
                                                    }
                                                }
                                            }
                                        });
                                    });
                            }
                        }
                    }
                });

            ui.add_space(10.0);

            // 2. LOCAL LICENSE OVERRIDE CARD
            Frame::none()
                .fill(Color32::from_rgb(18, 18, 22))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(36, 36, 44)))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let local_active = self.config.license.active
                        && self
                            .config
                            .license
                            .key
                            .as_deref()
                            .map(|k| !k.trim().is_empty())
                            .unwrap_or(false);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Local License Override").size(13.5).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                RichText::new(if local_active {
                                    "● LOCAL KEY ACTIVE"
                                } else {
                                    "○ NONE"
                                })
                                .monospace()
                                .color(if local_active {
                                    Color32::from_rgb(74, 222, 128)
                                } else {
                                    Color32::from_rgb(113, 113, 122)
                                }),
                            );
                        });
                    });

                    if local_active {
                        ui.add_space(6.0);
                        let key_label = self.config.license.key.as_deref().unwrap_or("").to_string();
                        let mode_label = self.config.license.mode.as_deref().unwrap_or("local").to_string();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!("Active key: {key_label} ({mode_label})"))
                                    .font(FontId::new(11.5, FontFamily::Monospace))
                                    .color(Color32::from_rgb(161, 161, 170)),
                            );
                            if ui.button("Remove Local License").clicked() {
                                match deactivate_license_key(&mut self.config) {
                                    Ok(msg) => self.status_msg = Some(msg),
                                    Err(e) => self.status_msg = Some(format!("✕ {e}")),
                                }
                            }
                        });
                    }

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 90.0).max(120.0);
                        ui.add_sized(
                            [w, 22.0],
                            TextEdit::singleline(&mut self.license_input)
                                .hint_text("Enter license key (optional override)...")
                                .font(FontId::new(12.0, FontFamily::Monospace)),
                        );
                        if ui.button("Activate").clicked() && !self.license_input.trim().is_empty()
                        {
                            let key = self.license_input.trim().to_string();
                            match activate_license_key(&mut self.config, &key) {
                                Ok(msg) => {
                                    self.status_msg = Some(format!("✓ {msg}"));
                                    self.license_input.clear();
                                }
                                Err(e) => {
                                    self.status_msg = Some(format!("✕ {e}"));
                                }
                            }
                        }
                    });
                });
        });
    }
}

enum CardAction {
    None,
    Remove(usize),
    Run(usize, String),
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("OmniPipe")
            .with_inner_size([1220.0, 740.0])
            .with_min_inner_size([860.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "OmniPipe",
        options,
        Box::new(|cc| Ok(Box::new(OmniPipeApp::new(cc)))),
    )
}
