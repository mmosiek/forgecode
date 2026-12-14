use eframe::egui;
use std::path::PathBuf;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

enum Event {
    Text(String),
    Terminal(String),
    Finished(Result<(), String>),
    Approval {
        prompt: String,
        response: tokio::sync::oneshot::Sender<bool>,
    },
}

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

impl Drop for ForgeApp {
    fn drop(&mut self) {
        zeroize::Zeroize::zeroize(&mut self.api_key);
    }
}

impl ForgeApp {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let workspace = std::env::current_dir()
            .unwrap_or_default()
            .display()
            .to_string();
        let files = crate::tools::Workspace::new(std::path::Path::new(&workspace))
            .and_then(|w| w.list())
            .unwrap_or_default();
        Self {
            workspace,
            provider: crate::config::provider_id(),
            model: crate::config::model(),
            input: String::new(),
            terminal: String::new(),
            terminal_output: String::new(),
            api_key: String::new(),
            transcript: Vec::new(),
            files,
            selected: None,
            preview: String::new(),
            diff: String::new(),
            git_status: String::new(),
            git_history: String::new(),
            git_view: "diff".into(),
            status: "Ready".into(),
            tx,
            rx,
            busy: false,
            history: std::sync::Arc::new(tokio::sync::Mutex::new(Vec::new())),
            pending_approval: None,
        }
    }

    fn send_prompt(&mut self) {
        let prompt = std::mem::take(&mut self.input);
        if prompt.trim().is_empty() || self.busy {
            return;
        }
        crate::config::set_runtime(&self.provider, &self.model);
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
            let result = crate::agent::run_agent_with_history(
                &path,
                &prompt,
                &mut history,
                |s| {
                    let _ = tx.send(Event::Text(s.to_owned()));
                },
                approval,
            )
            .await;
            let _ = tx.send(Event::Finished(
                result.map(|_| ()).map_err(|e| format!("{e:#}")),
            ));
        });
    }

    fn refresh_files(&mut self) {
        self.files = crate::tools::Workspace::new(std::path::Path::new(&self.workspace))
            .and_then(|w| w.list())
            .unwrap_or_default();
    }

    fn refresh_git(&mut self, view: &str) {
        let output = crate::git::output(view, std::path::Path::new(&self.workspace))
            .unwrap_or_else(|e| e.to_string());
        match view {
            "status" => self.git_status = output,
            "history" => self.git_history = output,
            _ => self.diff = output,
        }
        self.git_view = view.to_owned();
    }
}

impl eframe::App for ForgeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Text(s) => {
                    if let Some((false, last)) = self.transcript.last_mut() {
                        last.push_str(&s);
                    } else {
                        self.status.push_str(&s);
                    }
                }
                Event::Terminal(output) => self.terminal_output.push_str(&output),
                Event::Approval { prompt, response } => {
                    self.pending_approval = Some((prompt, response))
                }
                Event::Finished(result) => {
                    self.busy = false;
                    self.status = match result {
                        Ok(()) => "Ready".into(),
                        Err(e) => format!("Error: {e}"),
                    };
                    self.refresh_files();
                    self.refresh_git("status");
                    self.refresh_git("diff");
                }
            }
        }

        let mut approval_answer = None;
        if let Some((prompt, _)) = self.pending_approval.as_ref() {
            egui::Window::new("Permission required")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |window| {
                    window.label(prompt);
                    window.horizontal(|window| {
                        if window.button("Approve").clicked() {
                            approval_answer = Some(true);
                        }
                        if window.button("Deny").clicked() {
                            approval_answer = Some(false);
                        }
                    });
                });
        }
        if let Some(answer) = approval_answer
            && let Some((_, response)) = self.pending_approval.take()
        {
            let _ = response.send(answer);
        }

        ui.vertical(|ui| {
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
                if ui.button("Refresh files").clicked() {
                    self.refresh_files();
                }
            });
            ui.separator();
            ui.columns(3, |columns| {
                columns[0].heading("Explorer");
                egui::ScrollArea::vertical().show(&mut columns[0], |ui| {
                    for file in &self.files {
                        if ui
                            .selectable_label(self.selected.as_ref() == Some(file), file)
                            .clicked()
                        {
                            self.selected = Some(file.clone());
                            self.preview =
                                crate::tools::Workspace::new(std::path::Path::new(&self.workspace))
                                    .and_then(|w| w.read(file))
                                    .unwrap_or_else(|e| e.to_string());
                        }
                    }
                });

                columns[1].heading("Conversation");
                egui::ScrollArea::vertical()
                    .stick_to_bottom(true)
                    .show(&mut columns[1], |ui| {
                        for (user, text) in &self.transcript {
                            ui.group(|ui| {
                                ui.strong(if *user { "YOU" } else { "FORGE" });
                                ui.label(text);
                            });
                        }
                    });
                columns[1].separator();
                columns[1].add_enabled_ui(!self.busy, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.input)
                            .desired_rows(4)
                            .hint_text("Describe a coding task…"),
                    );
                    if ui.button("Send").clicked() {
                        self.send_prompt();
                    }
                });

                columns[2].heading("File preview");
                egui::ScrollArea::vertical()
                    .max_height(160.0)
                    .show(&mut columns[2], |ui| {
                        ui.monospace(&self.preview);
                    });
                columns[2].separator();
                columns[2].heading("Git");
                columns[2].horizontal(|ui| {
                    if ui
                        .selectable_label(self.git_view == "status", "Status")
                        .clicked()
                    {
                        self.refresh_git("status");
                    }
                    if ui
                        .selectable_label(self.git_view == "diff", "Diff")
                        .clicked()
                    {
                        self.refresh_git("diff");
                    }
                    if ui
                        .selectable_label(self.git_view == "history", "History")
                        .clicked()
                    {
                        self.refresh_git("history");
                    }
                });
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(&mut columns[2], |ui| {
                        match self.git_view.as_str() {
                            "status" => ui.monospace(&self.git_status),
                            "history" => ui.monospace(&self.git_history),
                            _ => ui.monospace(&self.diff),
                        };
                    });
                columns[2].separator();
                columns[2].heading("Settings · API key");
                columns[2].add(
                    egui::TextEdit::singleline(&mut self.api_key)
                        .password(true)
                        .hint_text("API key (hidden)"),
                );
                if columns[2].button("Save key to OS keychain").clicked() {
                    self.status = match crate::config::store_key(&self.provider, &mut self.api_key)
                    {
                        Ok(()) => "Credential stored in OS keychain".into(),
                        Err(e) => format!("Keychain error: {e}"),
                    };
                }
                columns[2].separator();
                columns[2].heading("Terminal");
                columns[2].label("Program and arguments (space separated)");
                columns[2].text_edit_singleline(&mut self.terminal);
                if columns[2].button("Run approved command").clicked()
                    && !self.terminal.trim().is_empty()
                {
                    let command = self.terminal.trim().to_owned();
                    let tx = self.tx.clone();
                    let root = PathBuf::from(self.workspace.clone());
                    let approval = gui_approval(tx.clone());
                    tokio::spawn(async move {
                        let result = if let Ok(ws) = crate::tools::Workspace::new(&root) {
                            let mut parts = command.split_whitespace();
                            let program = parts.next().unwrap_or("");
                            let args = parts.map(str::to_owned).collect::<Vec<_>>();
                            if approval(format!("Run program {program:?} with arguments {args:?}?"))
                                .await
                            {
                                ws.run_command(program, &args)
                                    .await
                                    .map_err(|e| format!("{e:#}"))
                            } else {
                                Err("Command denied by user".into())
                            }
                        } else {
                            Err("Invalid workspace".into())
                        };
                        let _ = tx.send(Event::Terminal(format!("[terminal] {result:?}\n")));
                    });
                }
                egui::ScrollArea::vertical()
                    .max_height(100.0)
                    .show(&mut columns[2], |ui| {
                        ui.monospace(&self.terminal_output);
                    });
            });
            ui.separator();
            ui.label(&self.status);
        });
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(80));
    }
}

fn gui_approval(tx: UnboundedSender<Event>) -> crate::agent::ApprovalFn {
    std::sync::Arc::new(move |prompt| {
        let tx = tx.clone();
        Box::pin(async move {
            let (response, answer) = tokio::sync::oneshot::channel();
            if tx.send(Event::Approval { prompt, response }).is_err() {
                return false;
            }
            answer.await.unwrap_or(false)
        })
    })
}
