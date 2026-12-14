use eframe::egui;
pub struct ForgeApp{workspace:String,provider:String,model:String,input:String,transcript:Vec<(bool,String)>,status:String}
impl ForgeApp{
pub fn new(_cc:&eframe::CreationContext<'_>)->Self{Self{workspace:std::env::current_dir().unwrap_or_default().display().to_string(),provider:crate::config::provider_id(),model:crate::config::model(),input:String::new(),transcript:Vec::new(),status:"Ready".into()}}
}
impl eframe::App for ForgeApp{
fn update(&mut self,ctx:&egui::Context,_frame:&mut eframe::Frame){
egui::SidePanel::left("sidebar").default_width(230.0).show(ctx,|ui|{
ui.heading("FORGECODE");ui.label("Native AI coding assistant");ui.separator();
ui.label("WORKSPACE");ui.text_edit_singleline(&mut self.workspace);
ui.label("PROVIDER");ui.text_edit_singleline(&mut self.provider);
ui.label("MODEL");ui.text_edit_singleline(&mut self.model);
ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT),|ui|{ui.label("v0.1.0 · Apache-2.0");ui.label(&self.status);});
});
egui::TopBottomPanel::top("top").show(ctx,|ui|{ui.horizontal(|ui|{ui.heading("ForgeCode");ui.separator();ui.label("AI workspace");});});
egui::CentralPanel::default().show(ctx,|ui|{
ui.heading("Conversation");ui.separator();
egui::ScrollArea::vertical().stick_to_bottom(true).show(ui,|ui|{for(user,text)in &self.transcript{ui.group(|ui|{ui.strong(if *user{"YOU"}else{"FORGE"});ui.label(text);});}});
ui.separator();ui.label("Ask ForgeCode");
ui.add(egui::TextEdit::multiline(&mut self.input).desired_rows(4).hint_text("Describe a task or ask about your code…"));
if ui.button("Send").clicked()&&!self.input.trim().is_empty(){let prompt=std::mem::take(&mut self.input);self.transcript.push((true,prompt));self.transcript.push((false,"Use the CLI command forge chat for live model responses in this early desktop shell.".into()));self.status="CLI chat is available".into();}
});
}
}
