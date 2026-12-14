use eframe::egui;
use std::path::PathBuf;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

enum Event { Text(String), Terminal(String), Finished(Result<(), String>), Approval { prompt: String, response: tokio::sync::oneshot::Sender<bool> } }

pub struct ForgeApp {
    workspace: String,
    provider: String,
    model: String,
    input: String,
    terminal: String,
    terminal_output: String,
    api_key: String,
    transcript: Vec<(bool, String)>,
    files: Vec<String>,
    selected: Option<String>,
    preview: String,
    diff: String,
    git_status: String,
    git_history: String,
    git_view: String,
    status: String,
    tx: UnboundedSender<Event>,
    rx: UnboundedReceiver<Event>,
    busy: bool,
    history: std::sync::Arc<tokio::sync::Mutex<Vec<serde_json::Value>>>,
    pending_approval: Option<(String, tokio::sync::oneshot::Sender<bool>)>,
}

impl ForgeApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let workspace = std::env::current_dir().unwrap_or_default().display().to_string();
        let files = crate::tools::Workspace::new(std::path::Path::new(&workspace))
            .and_then(|w| w.list()).unwrap_or_default();
        Self {
            workspace, provider: crate::config::provider_id(), model: crate::config::model(),
            input: String::new(), terminal: String::new(), terminal_output: String::new(), api_key: String::new(), transcript: Vec::new(), files,
            selected: None, preview: String::new(), diff: String::new(), git_status: String::new(), git_history: String::new(), git_view: "diff".into(), status: "Ready".into(),
            tx, rx, busy: false, history: std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new())), pending_approval: None,
        }
    }

    fn send_prompt(&mut self) {
        let prompt = std::mem::take(&mut self.input);
        crate::config::set_runtime(&self.provider, &self.model);
        if prompt.trim().is_empty() || self.busy { return; }
        self.transcript.push((true, prompt.clone()));
        self.transcript.push((false, String::new()));
        self.busy = true;
        self.status = "Agent working…".into();
        let path = PathBuf::from(self.workspace.clone());
        let tx = self.tx.clone();
        let approval = gui_approval(tx.clone());
        let history = self.history.clone();
        tokio::spawn(async move {
            let mut history = history.lock().await;
            let result = crate::agent::run_agent_with_history(&path, &prompt, &mut history, |s| {
                let _ = tx.send(Event::Text(s.to_owned()));
            }, approval).await;
            let _ = tx.send(Event::Finished(result.map(|_| ()).map_err(|e| format!("{e:#}"))));
        });
    }
}

impl eframe::App for ForgeApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Text(s) => {
                    if let Some((false, last)) = self.transcript.last_mut() { last.push_str(&s); }
                    else { self.status.push_str(&s); }
                }
                Event::Terminal(output) => self.terminal_output.push_str(&output),
                Event::Approval { prompt, response } => { self.pending_approval = Some((prompt, response)); }
                Event::Finished(result) => {
                    self.busy = false;
                    self.status = match result { Ok(()) => "Ready".into(), Err(e) => format!("Error: {e}") };
                }
            }
        }

        let mut approval_answer = None;
        if let Some((prompt, _)) = self.pending_approval.as_ref() {
            egui::Window::new("Permission required").collapsible(false).resizable(false).show(ctx, |ui| {
                ui.label(prompt);
                ui.horizontal(|ui| { if ui.button("Approve").clicked() { approval_answer = Some(true); } if ui.button("Deny").clicked() { approval_answer = Some(false); } });
            });
        }
        if let Some(answer) = approval_answer { if let Some((_, response)) = self.pending_approval.take() { let _ = response.send(answer); } }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("FORGECODE");
                ui.separator();
                ui.label("Workspace");
                ui.text_edit_singleline(&mut self.workspace);
                ui.separator();
                ui.label("Provider");
                ui.text_edit_singleline(&mut self.provider);
                ui.label("Model");
                ui.text_edit_singleline(&mut self.model);
            });
        });

        egui::SidePanel::left("files").default_width(240.0).show(ctx, |ui| {
            ui.heading("Explorer");
            if ui.button("Refresh").clicked() {
                self.files = crate::tools::Workspace::new(std::path::Path::new(&self.workspace))
                    .and_then(|w| w.list()).unwrap_or_default();
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for file in &self.files {
                    if ui.selectable_label(self.selected.as_ref() == Some(file), file).clicked() {
                        self.selected = Some(file.clone());
                        self.preview = crate::tools::Workspace::new(std::path::Path::new(&self.workspace))
                            .and_then(|w| w.read(file)).unwrap_or_else(|e| e.to_string());
                    }
                }
            });
        });

        egui::SidePanel::right("details").default_width(330.0).show(ctx, |ui| {
            ui.heading("File preview");
            egui::ScrollArea::vertical().show(ui, |ui| { ui.monospace(&self.preview); });
            ui.separator();
            ui.heading("Git");
            ui.horizontal(|ui| {
                if ui.selectable_label(self.git_view == "status", "Status").clicked() { self.git_view = "status".into(); self.git_status = crate::git::output("status", std::path::Path::new(&self.workspace)).unwrap_or_else(|e| e.to_string()); }
                if ui.selectable_label(self.git_view == "diff", "Diff").clicked() { self.git_view = "diff".into(); self.diff = crate::git::output("diff", std::path::Path::new(&self.workspace)).unwrap_or_else(|e| e.to_string()); }
                if ui.selectable_label(self.git_view == "history", "History").clicked() { self.git_view = "history".into(); self.git_history = crate::git::output("history", std::path::Path::new(&self.workspace)).unwrap_or_else(|e| e.to_string()); }
            });
            egui::ScrollArea::vertical().max_height(240.0).show(ui, |ui| {
                match self.git_view.as_str() { "status" => ui.monospace(&self.git_status), "history" => ui.monospace(&self.git_history), _ => ui.monospace(&self.diff) };
            });
            ui.separator();
            ui.heading("Settings · API key");
            ui.add(egui::TextEdit::singleline(&mut self.api_key).password(true).hint_text("API key (hidden)"));
            if ui.button("Save key to OS keychain").clicked() { match crate::config::store_key(&self.provider, &mut self.api_key) { Ok(()) => self.status = "Credential stored in OS keychain".into(), Err(e) => self.status = format!("Keychain error: {e}") } }
            ui.separator();
            ui.heading("Terminal");
            ui.label("Program and arguments (space separated)");
            ui.text_edit_singleline(&mut self.terminal);
            egui::ScrollArea::vertical().max_height(120.0).show(ui, |ui| { ui.monospace(&self.terminal_output); });
            if ui.button("Run approved command").clicked() && !self.terminal.trim().is_empty() {
                let command = self.terminal.trim().to_owned();
                let tx = self.tx.clone();
                let root = PathBuf::from(self.workspace.clone());
                let approval = gui_approval(tx.clone());
                tokio::spawn(async move {
                    let result = if let Ok(ws) = crate::tools::Workspace::new(&root) {
                        let mut parts = command.split_whitespace();
                        let program = parts.next().unwrap_or("");
                        let args = parts.map(str::to_owned).collect::<Vec<_>>();
                        if approval(format!("Run program {program:?} with arguments {args:?}?")).await { ws.run_command(program, &args).await.map_err(|e| format!("{e:#}")) } else { Err("Command denied by user".into()) }
                    } else { Err("Invalid workspace".into()) };
                    let _ = tx.send(Event::Terminal(format!("\n[terminal] {result:?}\n")));
                });
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("Conversation");
            egui::ScrollArea::vertical().stick_to_bottom(true).show(ui, |ui| {
                for (user, text) in &self.transcript {
                    ui.group(|ui| { ui.strong(if *user { "YOU" } else { "FORGE" }); ui.label(text); });
                }
            });
            ui.separator();
            ui.add_enabled_ui(!self.busy, |ui| {
                ui.add(egui::TextEdit::multiline(&mut self.input).desired_rows(4)
                    .hint_text("Describe a coding task…"));
                if ui.button("Send").clicked() { self.send_prompt(); }
            });
            ui.label(&self.status);
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(80));
    }
}

fn gui_approval(tx: UnboundedSender<Event>) -> crate::agent::ApprovalFn {
    std::sync::Arc::new(move |prompt| {
        let tx = tx.clone();
        Box::pin(async move {
            let (response, answer) = tokio::sync::oneshot::channel();
            if tx.send(Event::Approval { prompt, response }).is_err() { return false; }
            answer.await.unwrap_or(false)
        })
    })
}
