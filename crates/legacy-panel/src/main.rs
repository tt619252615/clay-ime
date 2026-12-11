#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// The Ollama client lives with the translation worker that ships.
#[path = "../../translation-worker/src/ollama.rs"]
mod ollama;
mod platform;

use eframe::egui::{self, Color32, RichText};
use std::{sync::mpsc, time::Duration};

const ENDPOINT: &str = "http://127.0.0.1:11434";
const DEFAULT_MODEL: &str = "kaelri/hy-mt2:1.8b-q4_K_M";
const INK: Color32 = Color32::from_rgb(55, 52, 46);
const CLAY: Color32 = Color32::from_rgb(190, 103, 77);

enum Event {
    Models(Result<Vec<String>, String>),
    Translation(u64, Result<String, String>),
    Submitted(u64, Result<(), String>),
}

struct App {
    hotkey: Option<platform::HotkeyListener>,
    target: Option<platform::TargetWindow>,
    tx: mpsc::Sender<Event>,
    rx: mpsc::Receiver<Event>,
    models: Vec<String>,
    model: String,
    source: String,
    translated: String,
    status: String,
    busy: bool,
    visible: bool,
    generation: u64,
    auto_submit: bool,
    focus_input: bool,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let ctx = &cc.egui_ctx;
        let mut fonts = egui::FontDefinitions::default();
        if let Ok(bytes) = std::fs::read("C:\\Windows\\Fonts\\msyh.ttc") {
            fonts.font_data.insert("chinese".into(), egui::FontData::from_owned(bytes).into());
            fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "chinese".into());
        }
        ctx.set_fonts(fonts);
        let mut style = (*ctx.style()).clone();
        style.visuals = egui::Visuals::light();
        style.visuals.panel_fill = Color32::from_rgb(248, 246, 239);
        style.visuals.window_fill = style.visuals.panel_fill;
        style.visuals.override_text_color = Some(INK);
        style.visuals.selection.bg_fill = Color32::from_rgb(231, 204, 185);
        style.spacing.item_spacing = egui::vec2(12.0, 12.0);
        style.spacing.button_padding = egui::vec2(16.0, 10.0);
        ctx.set_style(style);
        let (tx, rx) = mpsc::channel();
        let hotkey = platform::HotkeyListener::start();
        let status = match &hotkey {
            Ok(_) => "就绪 · 在目标输入框按 Ctrl + Alt + Space".into(),
            Err(e) => format!("快捷键不可用：{e}"),
        };
        let app = Self {
            hotkey: hotkey.ok(), target: None, tx, rx, models: vec![],
            model: DEFAULT_MODEL.into(), source: String::new(), translated: String::new(),
            status, busy: false, visible: true, generation: 0, auto_submit: true, focus_input: true,
        };
        app.refresh_models();
        app
    }

    fn refresh_models(&self) {
        let tx = self.tx.clone();
        std::thread::spawn(move || { let _ = tx.send(Event::Models(ollama::list_models(ENDPOINT))); });
    }

    fn translate(&mut self) {
        if self.busy || self.source.trim().is_empty() { return; }
        self.generation += 1;
        let id = self.generation;
        self.busy = true;
        self.translated.clear();
        self.status = "正在本机翻译… 首次加载模型可能稍慢".into();
        let (tx, model, source) = (self.tx.clone(), self.model.clone(), self.source.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::Translation(id, ollama::translate(ENDPOINT, &model, &source)));
        });
    }

    fn submit(&mut self, ctx: &egui::Context) {
        if self.translated.is_empty() { return; }
        let Some(target) = self.target else {
            self.status = "尚未绑定目标。请在目标输入框按 Ctrl + Alt + Space，或复制译文。".into();
            return;
        };
        self.busy = true;
        self.visible = false;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        let (tx, text, id) = (self.tx.clone(), self.translated.clone(), self.generation);
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(180));
            let _ = tx.send(Event::Submitted(id, platform::submit_text(target, &text)));
        });
    }

    fn cancel(&mut self, ctx: &egui::Context) {
        if self.busy { self.generation += 1; self.busy = false; }
        self.visible = false;
        self.status = "已取消；没有提交文本".into();
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(70));
        let activations: Vec<_> = self.hotkey.as_ref().map(|h| h.events.try_iter().collect()).unwrap_or_default();
        for platform::HotkeyEvent::Activated(target) in activations {
            if self.busy { continue; }
            self.target = Some(target);
            self.visible = true;
            self.focus_input = true;
            self.status = "中文留在这里，确认后只提交英文".into();
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Models(Ok(models)) => {
                    if !models.contains(&self.model) {
                        if let Some(first) = models.first() { self.model = first.clone(); }
                    }
                    self.models = models;
                }
                Event::Models(Err(e)) => self.status = e,
                Event::Translation(id, result) if id == self.generation => {
                    self.busy = false;
                    match result {
                        Ok(text) => {
                            self.translated = text;
                            self.status = "翻译完成 · 可编辑后提交".into();
                            if self.auto_submit && self.target.is_some() { self.submit(ctx); }
                        }
                        Err(e) => self.status = e,
                    }
                }
                Event::Submitted(id, result) if id == self.generation => {
                    self.busy = false;
                    match result {
                        Ok(()) => {
                            self.source.clear(); self.translated.clear(); self.target = None;
                            self.status = "英文已提交".into();
                        }
                        Err(e) => {
                            self.status = format!("提交未完成：{e}。译文已保留，请检查目标后手动处理。 ");
                            self.target = None;
                            self.visible = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                        }
                    }
                }
                _ => {}
            }
        }
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) { self.cancel(ctx); }
        if ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Enter)) { self.translate(); }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::from_rgb(248,246,239)).inner_margin(26.0)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("✳").size(39.0).color(CLAY));
                ui.vertical(|ui| {
                    ui.label(RichText::new("Clay / 言译").size(25.0).strong());
                    ui.label(RichText::new("用中文思考，以英文表达。").size(12.0).color(Color32::from_gray(120)));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("收起").clicked() { self.cancel(ctx); }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("● LOCAL ONLY").color(Color32::from_rgb(103,125,93)).size(11.0));
                ui.label(RichText::new("Ollama · 无云端 API").size(11.0));
            });
            ui.separator();
            ui.label("中文草稿");
            let response = ui.add_enabled(!self.busy, egui::TextEdit::multiline(&mut self.source)
                .desired_width(f32::INFINITY).desired_rows(4).font(egui::TextStyle::Body)
                .hint_text("请先使用系统中文输入法输入…\n例如：明天下午三点我们开个会，讨论一下项目进度。"));
            if self.focus_input { response.request_focus(); self.focus_input = false; }
            if response.changed() { self.translated.clear(); }
            ui.horizontal(|ui| {
                let button = egui::Button::new(RichText::new(if self.busy { "正在处理…" } else { "确认并译成英文  ↗" }).color(Color32::WHITE)).fill(CLAY);
                if ui.add_enabled(!self.busy && !self.source.trim().is_empty(), button).clicked() { self.translate(); }
                ui.label(RichText::new("Ctrl + Enter").size(11.0).color(Color32::from_gray(125)));
                if self.busy { ui.spinner(); }
            });
            ui.add_enabled(!self.busy, egui::Checkbox::new(&mut self.auto_submit, "确认后自动提交英文到原输入框"));
            if !self.translated.is_empty() {
                ui.separator();
                ui.label(RichText::new("ENGLISH").size(11.0).color(CLAY));
                ui.add(egui::TextEdit::multiline(&mut self.translated).desired_rows(3).desired_width(f32::INFINITY));
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.busy, egui::Button::new("提交英文")).clicked() { self.submit(ctx); }
                    if ui.button("复制译文").clicked() { ctx.copy_text(self.translated.clone()); self.status = "译文已复制".into(); }
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("本机模型").size(11.0));
                egui::ComboBox::from_id_salt("model").selected_text(&self.model).width(310.0).show_ui(ui, |ui| {
                    for name in &self.models { ui.selectable_value(&mut self.model, name.clone(), name); }
                });
                if ui.small_button("刷新").clicked() { self.refresh_models(); }
            });
            if let Some(target) = self.target { ui.label(RichText::new(format!("提交至：{}", target.title())).size(11.0)); }
            ui.label(RichText::new(&self.status).size(12.0).color(Color32::from_gray(100)));
            ui.add_space(4.0);
            ui.label(RichText::new("Ctrl + Alt + Space 唤起  ·  Esc 取消  ·  关闭窗口退出\n输入辅助版 0.1 · 非 TSF 系统输入法 · 请勿用于密码框").size(10.0).color(Color32::from_gray(140)));
        });
    }
}

fn main() -> eframe::Result<()> {
    if std::env::args().any(|a| a == "--smoke-test") {
        let result = (|| -> Result<(), String> {
            let models = ollama::list_models(ENDPOINT)?;
            let model = models.iter().find(|m| m.as_str() == DEFAULT_MODEL).or(models.first()).ok_or("No local model")?;
            let translated = ollama::translate(ENDPOINT, model, "明天下午三点开会讨论项目进度。")?;
            std::fs::write("smoke-test.json", serde_json::to_string_pretty(&serde_json::json!({"model": model, "source": "明天下午三点开会讨论项目进度。", "translation": translated})).unwrap()).map_err(|e| e.to_string())?;
            Ok(())
        })();
        if let Err(e) = result { eprintln!("{e}"); std::process::exit(1); }
        return Ok(());
    }
    eframe::run_native("Clay · 言译", eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([620.0, 650.0]).with_min_inner_size([560.0, 560.0]).with_always_on_top(),
        ..Default::default()
    }, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}
