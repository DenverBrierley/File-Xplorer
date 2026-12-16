#![cfg_attr(not(test), windows_subsystem = "windows")]
mod browser;
mod ops;
mod player;
#[cfg(test)]
mod regression;
mod search;
mod share;
mod titlebar;
mod viewer;
use browser::Tab;
use eframe::egui::*;
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::Ordering::Relaxed,
        mpsc::{self, Receiver},
        Arc,
    },
};
use windows::{
    core::PCWSTR,
    Win32::{
        System::WinRT::{RoInitialize, RO_INIT_SINGLETHREADED},
        UI::Shell::ShellExecuteW,
        UI::WindowsAndMessaging::SW_SHOW,
    },
};
type C = Color32;
const BASE: C = C::from_rgb(24, 25, 29);
const SIDE: C = C::from_rgb(30, 31, 36);
const ACC: C = C::from_rgb(255, 156, 90);
const DIM: C = C::from_rgb(161, 166, 179);
const FG: C = C::from_rgb(233, 235, 241);
const SEL: C = C::from_rgb(67, 51, 44);
fn label(p: &Path) -> String {
    p.file_name()
        .unwrap_or(p.as_os_str())
        .to_string_lossy()
        .to_string()
}
fn size(n: u64) -> String {
    let mut v = n as f64;
    for u in ["B", "KB", "MB", "GB", "TB"] {
        if v < 1024.0 {
            return if u == "B" {
                format!("{n} B")
            } else {
                format!("{v:.1} {u}")
            };
        }
        v /= 1024.0;
    }
    format!("{v:.1} PB")
}
fn open(p: &Path) -> Result<(), String> {
    let file = ops::wide(p);
    let code = unsafe {
        ShellExecuteW(
            None,
            PCWSTR::null(),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOW,
        )
    };
    if code.0 as usize <= 32 {
        Err(format!(
            "Windows could not open {} ({})",
            p.display(),
            code.0 as usize
        ))
    } else {
        Ok(())
    }
}
struct Job {
    progress: Arc<ops::Progress>,
    rx: Receiver<Result<(), String>>,
    title: String,
}
struct App {
    tabs: Vec<Tab>,
    active: usize,
    places: Vec<(String, String, PathBuf)>,
    drives: u32,
    clip: Vec<PathBuf>,
    cut: bool,
    job: Option<Job>,
    message: String,
    dialog: Option<(&'static str, String, Vec<PathBuf>)>,
    address: Option<String>,
    share: Option<share::Share>,
    viewer: Option<viewer::Viewer>,
}
fn icon(ui: &mut Ui, s: &str, tip: &str) -> bool {
    ui.add(
        Button::new(RichText::new(s).size(16.))
            .frame(false)
            .min_size(vec2(30., 29.)),
    )
    .on_hover_text(tip)
    .clicked()
}
fn frame(color: C) -> Frame {
    Frame::new()
        .fill(color)
        .inner_margin(Margin::symmetric(14, 9))
}
fn main() -> eframe::Result {
    unsafe {
        let _ = RoInitialize(RO_INIT_SINGLETHREADED);
    }
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/xplorer.png"))
                    .expect("embedded window icon"),
            )
            .with_decorations(false)
            .with_inner_size([1120., 720.])
            .with_min_inner_size([820., 460.]),
        ..Default::default()
    };
    eframe::run_native(
        "File Xplorer",
        options,
        Box::new(|cc| {
            let ctx = &cc.egui_ctx;
            let mut fonts = FontDefinitions::default();
            for (i, n) in ["segoeui", "segmdl2"].iter().enumerate() {
                if let Ok(data) = fs::read(format!(r"C:\Windows\Fonts\{n}.ttf")) {
                    fonts
                        .font_data
                        .insert(n.to_string(), FontData::from_owned(data).into());
                    fonts
                        .families
                        .get_mut(&FontFamily::Proportional)
                        .unwrap()
                        .insert(i, n.to_string());
                }
            }
            ctx.set_fonts(fonts);
            ctx.style_mut(|s| {
                s.visuals = Visuals::dark();
                let v = &mut s.visuals;
                v.override_text_color = Some(FG);
                v.panel_fill = BASE;
                v.window_fill = SIDE;
                v.extreme_bg_color = C::from_gray(18);
                v.widgets.inactive.bg_fill = C::from_gray(49);
                v.widgets.inactive.weak_bg_fill = C::from_gray(49);
                v.widgets.hovered.weak_bg_fill = C::from_gray(64);
                v.selection.bg_fill = SEL;
                v.selection.stroke = Stroke::new(1_f32, ACC);
                s.spacing.interact_size.y = 28.;
                s.spacing.button_padding = vec2(8., 5.);
                for t in [TextStyle::Body, TextStyle::Button] {
                    s.text_styles.insert(t, FontId::proportional(14.));
                }
            });
            let home = dirs::home_dir().unwrap_or(PathBuf::from("C:\\"));
            let start = std::env::args_os()
                .nth(1)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or(home.clone());
            let places = [
                ("\u{e80f}", "Home", Some(home)),
                ("\u{e7f4}", "Desktop", dirs::desktop_dir()),
                ("\u{e896}", "Downloads", dirs::download_dir()),
                ("\u{e8a5}", "Documents", dirs::document_dir()),
                ("\u{eb9f}", "Pictures", dirs::picture_dir()),
                ("\u{e8d6}", "Music", dirs::audio_dir()),
                ("\u{e714}", "Videos", dirs::video_dir()),
            ]
            .into_iter()
            .filter_map(|(i, n, p)| p.map(|p| (i.to_string(), n.to_string(), p)))
            .collect();
            Ok(Box::new(App {
                tabs: vec![Tab::new(start, ctx)],
                active: 0,
                places,
                drives: unsafe { ops::GetLogicalDrives() },
                clip: vec![],
                cut: false,
                job: None,
                message: String::new(),
                dialog: None,
                address: None,
                share: None,
                viewer: None,
            }))
        }),
    )
}
impl App {
    fn start(
        &mut self,
        ctx: &Context,
        title: String,
        work: impl FnOnce(&ops::Progress) -> Result<(), String> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        let progress = Arc::new(ops::Progress::default());
        self.job = Some(Job {
            progress: progress.clone(),
            rx,
            title,
        });
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work(&progress));
            ctx.request_repaint();
        });
    }
    fn action(&mut self, ctx: &Context, a: &'static str) {
        let can_close = self.tabs.len() > 1;
        let t = &mut self.tabs[self.active];
        let items = t.selection();
        let dir = t.path.clone();
        self.message.clear();
        match a {
            "New tab" => {
                self.tabs.push(Tab::new(dir, ctx));
                self.active = self.tabs.len() - 1;
            }
            "Close tab" if can_close => {
                self.tabs.remove(self.active);
                self.active = self.active.min(self.tabs.len() - 1);
            }
            "Back" if t.everywhere => {
                t.query.clear();
                t.set_scope(false, ctx);
            }
            "Open file location" if items.len() == 1 => {
                if let Some(parent) = items[0].parent() {
                    t.go(parent.to_owned(), ctx)
                }
            }
            "Back" => {
                if let Some(p) = t.back.pop() {
                    t.forward.push(dir);
                    t.everywhere = false;
                    t.path = p;
                    t.query.clear();
                    t.reload(ctx)
                }
            }
            "Forward" => {
                if let Some(p) = t.forward.pop() {
                    t.back.push(dir);
                    t.everywhere = false;
                    t.path = p;
                    t.query.clear();
                    t.reload(ctx)
                }
            }
            "Up" => {
                if let Some(p) = dir.parent() {
                    t.go(p.to_owned(), ctx)
                }
            }
            "Refresh" => {
                self.drives = unsafe { ops::GetLogicalDrives() };
                t.reload(ctx)
            }
            "Hidden" => {
                t.hidden = !t.hidden;
                t.reload(ctx)
            }
            "Select all" => t.selected = (0..t.visible.len()).collect(),
            "Open externally" if items.len() == 1 => {
                if let Err(e) = open(&items[0]) {
                    self.message = e
                }
            }
            "Open" if items.len() == 1 => {
                if t.rows[t.visible[*t.selected.first().unwrap()]].dir {
                    t.go(items[0].clone(), ctx)
                } else if let Some(v) = viewer::Viewer::open(t, &items[0], ctx) {
                    self.viewer = Some(v);
                } else if let Err(e) = open(&items[0]) {
                    self.message = e
                }
            }
            "Copy" | "Cut" if !items.is_empty() => {
                self.clip = items;
                self.cut = a == "Cut";
            }
            "Copy path" => ctx.copy_text(
                items
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
                    .join("\r\n"),
            ),
            "Share" if !items.is_empty() => {
                self.share = None;
                match share::show(items) {
                    Ok(s) => self.share = Some(s),
                    Err(e) => self.message = e.to_string(),
                }
            }
            _ if self.job.is_some() => {
                self.message = "Wait for the current operation to finish.".into()
            }
            "Paste" if !self.clip.is_empty() => {
                let sources = self.clip.clone();
                let moving = self.cut;
                if moving {
                    self.clip.clear()
                }
                self.start(
                    ctx,
                    if moving { "Moving" } else { "Copying" }.into(),
                    move |pr| pr.paste(&sources, &dir, moving).map_err(|e| e.to_string()),
                );
            }
            "Rename" if items.len() == 1 => self.dialog = Some((a, label(&items[0]), items)),
            "New folder" | "New file" => self.dialog = Some((a, String::new(), vec![dir])),
            "Recycle" if !items.is_empty() => self.dialog = Some((a, String::new(), items)),
            _ => {}
        }
        self.address = None;
    }
    fn modal(&mut self, ctx: &Context) {
        let Some((a, mut name, items)) = self.dialog.take() else {
            return;
        };
        let mut ok = false;
        let mut close = false;
        let modal = Modal::new(Id::new("dialog")).show(ctx, |ui| {
            ui.set_width(380.);
            ui.heading(a);
            ui.add_space(8.);
            if a == "Recycle" {
                ui.label(format!("Move {} item(s) to the Recycle Bin?", items.len()));
                for p in items.iter().take(3) {
                    ui.label(label(p));
                }
            } else {
                let r = ui.add(TextEdit::singleline(&mut name).desired_width(360.));
                r.request_focus();
                ok = ui.input(|i| i.key_pressed(Key::Enter));
            }
            ui.colored_label(ACC, &self.message);
            ui.horizontal(|ui| {
                close = ui.button("Cancel").clicked();
                ok |= ui
                    .button(if a == "Recycle" {
                        "Move to bin"
                    } else {
                        "Save"
                    })
                    .clicked();
            });
        });
        if close || modal.should_close() {
            self.message.clear();
            return;
        }
        if ok {
            if a == "Recycle" {
                self.start(ctx, "Recycling".into(), move |_| {
                    trash::delete_all(items).map_err(|e| e.to_string())
                });
                return;
            }
            let result = ops::child(
                if a == "Rename" {
                    items[0].parent().unwrap()
                } else {
                    &items[0]
                },
                &name,
            )
            .and_then(|p| match a {
                "Rename" => ops::transfer(&items[0], &p, true),
                "New folder" => fs::create_dir(p),
                _ => fs::File::create_new(p).map(drop),
            });
            match result {
                Ok(()) => {
                    self.message.clear();
                    self.tabs[self.active].reload(ctx);
                    return;
                }
                Err(e) => self.message = e.to_string(),
            }
        }
        self.dialog = Some((a, name, items));
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.render(ctx)
    }
}
impl App {
    fn render(&mut self, ctx: &Context) {
        if let Some(job) = &self.job {
            if ctx.input(|i| i.viewport().close_requested()) {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose);
                self.message = "Finish or cancel the transfer before closing.".into();
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
            match job.rx.try_recv() {
                Ok(result) => {
                    self.message = result.err().unwrap_or("Done".into());
                    self.job = None;
                    for t in &mut self.tabs {
                        t.reload(ctx)
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.message = "Transfer interrupted".into();
                    self.job = None;
                }
                _ => {}
            }
        }
        let mut action = None;
        let mut navigate = None;
        let mut close = None;
        let mut search = false;
        let mut edit = false;
        if self.dialog.is_none() && self.viewer.is_none() {
            let typing = ctx.wants_keyboard_input();
            ctx.input(|i| {
                if i.modifiers.ctrl {
                    search = i.key_pressed(Key::F);
                    edit = i.key_pressed(Key::L);
                    if i.key_pressed(Key::T) {
                        action = Some("New tab")
                    }
                    if i.key_pressed(Key::W) {
                        action = Some("Close tab")
                    }
                }
                if !typing {
                    for ev in &i.events {
                        match ev {
                            Event::Copy => action = Some("Copy"),
                            Event::Cut => action = Some("Cut"),
                            Event::Paste(_) => action = Some("Paste"),
                            _ => {}
                        }
                    }
                    let keys: &[(Key, &str)] = if i.modifiers.ctrl {
                        &[
                            (Key::C, "Copy"),
                            (Key::X, "Cut"),
                            (Key::V, "Paste"),
                            (Key::A, "Select all"),
                            (Key::H, "Hidden"),
                            (Key::N, "New folder"),
                        ]
                    } else if i.modifiers.alt {
                        &[
                            (Key::ArrowLeft, "Back"),
                            (Key::ArrowRight, "Forward"),
                            (Key::ArrowUp, "Up"),
                        ]
                    } else {
                        &[
                            (Key::Enter, "Open"),
                            (Key::Delete, "Recycle"),
                            (Key::F2, "Rename"),
                            (Key::F5, "Refresh"),
                            (Key::Backspace, "Up"),
                        ]
                    };
                    for &(k, a) in keys {
                        if i.key_pressed(k) {
                            action = Some(a)
                        }
                    }
                    if i.pointer.button_pressed(PointerButton::Extra1) {
                        action = Some("Back")
                    }
                    if i.pointer.button_pressed(PointerButton::Extra2) {
                        action = Some("Forward")
                    }
                }
            });
        }
        let old_tab = self.active;
        titlebar::show(self, ctx, &mut action, &mut close);
        if self.active != old_tab || action.is_some() || close.is_some() {
            self.viewer = None;
        }
        if let Some(viewer) = &mut self.viewer {
            if viewer.show(ctx) {
                self.viewer = None;
                ctx.request_repaint();
            }
            return;
        }
        if let Some(n) = close {
            if self.tabs.len() > 1 {
                self.tabs.remove(n);
                if n < self.active || self.active == self.tabs.len() {
                    self.active -= 1
                }
                self.address = None;
            } else if self.job.is_some() {
                self.message = "Finish or cancel the transfer before closing.".into();
            } else {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
        }
        let t = &mut self.tabs[self.active];
        t.poll();
        let path = t.path.clone();
        if edit {
            self.address = Some(path.display().to_string())
        }
        TopBottomPanel::top("nav")
            .frame(frame(SIDE))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (g, a) in [
                        ("\u{e72b}", "Back"),
                        ("\u{e72a}", "Forward"),
                        ("\u{e74a}", "Up"),
                        ("\u{e72c}", "Refresh"),
                    ] {
                        if icon(ui, g, a) {
                            action = Some(a)
                        }
                    }
                    ui.add_space(14.);
                    let width =
                        ui.available_width() - (ui.available_width() * 0.4).clamp(284., 395.);
                    if let Some(addr) = &mut self.address {
                        let r = ui.add_sized(
                            [width, 32.],
                            TextEdit::singleline(addr)
                                .id(Id::new("address"))
                                .margin(Margin::symmetric(10, 6)),
                        );
                        if edit || r.gained_focus() {
                            r.request_focus()
                        }
                        if r.lost_focus() {
                            if ui.input(|i| i.key_pressed(Key::Enter)) {
                                let p = PathBuf::from(addr.trim_matches('"'));
                                if p.is_absolute() {
                                    navigate = Some(p)
                                } else {
                                    self.message = "Enter an absolute folder path.".into()
                                }
                            }
                            self.address = None;
                        }
                    } else {
                        let (rect, r) = ui.allocate_exact_size(vec2(width, 32.), Sense::click());
                        ui.painter().rect_filled(rect, 6, C::from_rgb(42, 44, 50));
                        let mut x = rect.left() + 12.;
                        let parts = path.ancestors().take(4).collect::<Vec<_>>();
                        for (j, p) in parts.iter().rev().enumerate() {
                            let txt = if j == 0 && p.parent().is_some() {
                                "…".into()
                            } else {
                                label(p)
                            };
                            let gal =
                                ui.painter()
                                    .layout_no_wrap(txt, FontId::proportional(14.), FG);
                            let area =
                                Rect::from_min_size(pos2(x, rect.top()), vec2(gal.size().x, 32.))
                                    .intersect(rect);
                            let crumb = ui.interact(area, ui.id().with(j), Sense::click());
                            if crumb.clicked() {
                                navigate = Some(p.to_path_buf())
                            }
                            if crumb.hovered() {
                                ui.painter().rect_filled(area, 4, C::from_gray(67));
                            }
                            ui.painter().with_clip_rect(rect).galley(
                                pos2(x, rect.top() + 6.),
                                gal,
                                FG,
                            );
                            x = area.right() + 11.;
                            if *p != path {
                                ui.painter().with_clip_rect(rect).text(
                                    pos2(x, rect.center().y),
                                    Align2::LEFT_CENTER,
                                    "›",
                                    FontId::proportional(17.),
                                    DIM,
                                );
                                x += 17.;
                            }
                            if x >= rect.right() {
                                break;
                            }
                        }
                        if r.on_hover_text(format!("{}\nCtrl+L to edit", path.display()))
                            .clicked()
                        {
                            self.address = Some(path.display().to_string());
                            ctx.memory_mut(|m| m.request_focus(Id::new("address")));
                        }
                    }
                    search::bar(ui, t, search);
                });
            });
        TopBottomPanel::bottom("status")
            .frame(frame(SIDE))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.colored_label(DIM, format!("{} items", t.visible.len()));
                    if t.scan.is_some() {
                        ui.spinner();
                        ui.colored_label(DIM, "Searching drives…");
                    }
                    if !t.selected.is_empty() {
                        ui.colored_label(ACC, format!("  {} selected", t.selected.len()));
                    }
                    if let Some(job) = &self.job {
                        ui.spinner();
                        ui.label(format!(
                            "{} · {} done",
                            job.title,
                            job.progress.done.load(Relaxed)
                        ));
                        if ui.button("Cancel").clicked() {
                            job.progress.cancel.store(true, Relaxed)
                        }
                    } else if !self.clip.is_empty() {
                        ui.label(format!(
                            "  {} to {}",
                            self.clip.len(),
                            if self.cut { "move" } else { "copy" }
                        ));
                        if ui.small_button("×").clicked() {
                            self.clip.clear();
                        }
                    }
                    if !self.message.is_empty() {
                        ui.add(Label::new(RichText::new(&self.message).color(ACC)).truncate())
                            .on_hover_text(&self.message);
                    }
                });
            });
        SidePanel::left("side")
            .exact_width(196.)
            .resizable(false)
            .frame(frame(SIDE))
            .show(ctx, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(12.);
                    for group in ["QUICK ACCESS", "THIS PC"] {
                        ui.label(
                            RichText::new(group)
                                .size(11.)
                                .color(DIM)
                                .extra_letter_spacing(1.3),
                        );
                        ui.add_space(8.);
                        let mut links = vec![];
                        if group == "QUICK ACCESS" {
                            links = self.places.clone()
                        } else {
                            for i in 0..26 {
                                if self.drives & (1 << i) != 0 {
                                    let d = (b'A' + i) as char;
                                    links.push((
                                        "\u{eda2}".to_owned(),
                                        format!("Drive ({d}:)"),
                                        PathBuf::from(format!("{d}:\\")),
                                    ))
                                }
                            }
                        }
                        for (glyph, name, p) in links {
                            let active = p == path;
                            let (rect, r) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 35.),
                                Sense::click(),
                            );
                            if active || r.hovered() {
                                ui.painter().rect_filled(
                                    rect,
                                    6,
                                    if active { SEL } else { C::from_gray(53) },
                                );
                            }
                            let color = if active { ACC } else { FG };
                            for (off, text, sz) in [(11., glyph, 16.), (42., name, 14.)] {
                                ui.painter().text(
                                    rect.left_center() + vec2(off, 0.),
                                    Align2::LEFT_CENTER,
                                    text,
                                    FontId::proportional(sz),
                                    color,
                                );
                            }
                            if r.clicked() {
                                navigate = Some(p)
                            }
                        }
                        ui.add_space(18.);
                    }
                    if ui
                        .add(Button::new("\u{e74d}      Recycle Bin").frame(false))
                        .clicked()
                    {
                        if let Err(e) = open(Path::new("shell:RecycleBinFolder")) {
                            self.message = e
                        }
                    }
                });
            });
        CentralPanel::default().frame(frame(BASE)).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.menu_button("＋  New", |ui| {
                    for a in ["New folder", "New file"] {
                        if ui.button(a).clicked() {
                            action = Some(a);
                            ui.close_menu()
                        }
                    }
                });
                ui.separator();
                let len = t.selected.len();
                for (g, a, enabled) in [
                    ("\u{e8c6}", "Cut", len > 0),
                    ("\u{e8c8}", "Copy", len > 0),
                    ("\u{e77f}", "Paste", !self.clip.is_empty()),
                    ("\u{e8ac}", "Rename", len == 1),
                    ("\u{e72d}", "Share", len > 0),
                    ("\u{e74d}", "Recycle", len > 0),
                ] {
                    if ui
                        .add_enabled(
                            enabled,
                            Button::new(RichText::new(g).size(16.)).frame(false),
                        )
                        .on_hover_text(a)
                        .clicked()
                    {
                        action = Some(a)
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .selectable_label(t.hidden, "\u{e7b3}   Hidden items")
                        .clicked()
                    {
                        action = Some("Hidden")
                    }
                });
            });
            ui.add_space(6.);
            ui.separator();
            let w = ui.available_width() - 20.;
            let xs = [8., w - 333., w - 161., w - 75.];
            let (head, _) = ui.allocate_exact_size(vec2(w, 29.), Sense::hover());
            for (i, n) in ["Name", "Date modified", "Type", "Size"].iter().enumerate() {
                let pos = head.left_center() + vec2(xs[i], 0.);
                let r = ui.interact(
                    Rect::from_min_size(
                        pos - vec2(0., 14.),
                        vec2(xs.get(i + 1).copied().unwrap_or(w) - xs[i], 28.),
                    ),
                    ui.id().with(("sort", i)),
                    Sense::click(),
                );
                if r.clicked() {
                    t.reverse = t.sort == i && !t.reverse;
                    t.sort = i;
                    t.apply()
                }
                let mark = if t.sort != i {
                    ""
                } else if t.reverse {
                    "   ↓"
                } else {
                    "   ↑"
                };
                ui.painter().text(
                    pos,
                    Align2::LEFT_CENTER,
                    format!("{n}{mark}"),
                    FontId::proportional(13.),
                    if r.hovered() { ACC } else { DIM },
                );
            }
            if t.visible.is_empty() {
                ui.add_space(65.);
                ui.vertical_centered(|ui| {
                    if t.loading.is_some() || t.scan.is_some() {
                        ui.spinner();
                    } else if !t.error.is_empty() {
                        ui.colored_label(ACC, &t.error);
                    } else {
                        ui.label(if t.everywhere && t.query.is_empty() {
                            "Type a name to search all local drives"
                        } else if t.query.is_empty() {
                            "This folder is empty"
                        } else {
                            "No matching items"
                        });
                    }
                });
                return;
            }
            let mut scroll = ScrollArea::vertical()
                .id_salt(self.active)
                .auto_shrink([false, false]);
            if t.reset {
                scroll = scroll.vertical_scroll_offset(0.);
                t.reset = false
            }
            let height = if t.everywhere { 50. } else { 35. };
            scroll.show_rows(ui, height, t.visible.len(), |ui, range| {
                for i in range {
                    let (rect, r) = ui.allocate_exact_size(vec2(w, height), Sense::click());
                    if r.clicked() || r.double_clicked() {
                        let m = ui.input(|i| i.modifiers);
                        t.select(i, m.ctrl, m.shift)
                    }
                    if r.secondary_clicked() && !t.selected.contains(&i) {
                        t.select(i, false, false)
                    }
                    if r.double_clicked() {
                        action = Some("Open")
                    }
                    r.context_menu(|ui| {
                        if t.everywhere
                            && t.selected.len() == 1
                            && ui.button("Open file location").clicked()
                        {
                            action = Some("Open file location");
                            ui.close_menu();
                        }
                        for a in [
                            "Open",
                            "Open externally",
                            "Copy",
                            "Cut",
                            "Copy path",
                            "Share",
                            "Rename",
                            "Recycle",
                        ] {
                            if ui.button(a).clicked() {
                                action = Some(a);
                                ui.close_menu();
                            }
                        }
                    });
                    let e = &t.rows[t.visible[i]];
                    if t.selected.contains(&i) || r.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            5,
                            if t.selected.contains(&i) { SEL } else { SIDE },
                        );
                    }
                    let pt = rect.left_center() + vec2(9., 0.);
                    if e.dir {
                        ui.painter().rect_filled(
                            Rect::from_min_size(pt - vec2(0., 8.), vec2(9., 6.)),
                            2,
                            C::from_rgb(222, 145, 49),
                        );
                        ui.painter().rect_filled(
                            Rect::from_min_size(pt - vec2(0., 5.), vec2(20., 13.)),
                            2,
                            C::from_rgb(255, 201, 94),
                        );
                    } else {
                        let (g, c) = match e.kind.as_str() {
                            "PNG" | "JPG" | "WEBP" | "JPEG" | "GIF" | "BMP" | "TIF" | "TIFF"
                            | "ICO" | "JFIF" => ("\u{eb9f}", C::LIGHT_GREEN),
                            "MP3" | "WAV" | "FLAC" | "M4A" | "OGG" | "AAC" | "WMA" | "OPUS" => {
                                ("\u{e8d6}", ACC)
                            }
                            "MP4" | "MOV" | "AVI" | "MKV" | "WMV" | "WEBM" | "M4V" | "MPEG"
                            | "MPG" | "3GP" => ("\u{e714}", C::LIGHT_BLUE),
                            "PDF" => ("\u{e8a5}", C::LIGHT_RED),
                            _ => ("\u{e8a5}", DIM),
                        };
                        ui.painter()
                            .text(pt, Align2::LEFT_CENTER, g, FontId::proportional(17.), c);
                    }
                    let date = e
                        .modified
                        .map(|v| {
                            chrono::DateTime::<chrono::Local>::from(v)
                                .format("%d %b %Y  %H:%M")
                                .to_string()
                        })
                        .unwrap_or_default();
                    let bytes = if e.dir { String::new() } else { size(e.size) };
                    for (j, txt) in [e.name.as_str(), &date, &e.kind, &bytes].iter().enumerate() {
                        let mut clip = rect;
                        clip.max.x = rect.left() + xs.get(j + 1).copied().unwrap_or(w) - 5.;
                        ui.painter().with_clip_rect(clip).text(
                            rect.left_center()
                                + vec2(
                                    if j == 0 { 41. } else { xs[j] },
                                    if j == 0 && t.everywhere { -9. } else { 0. },
                                ),
                            Align2::LEFT_CENTER,
                            txt,
                            FontId::proportional(if j == 0 { 14. } else { 13. }),
                            if j == 0 { FG } else { DIM },
                        );
                    }
                    if t.everywhere {
                        if let Some(parent) = e.path.parent() {
                            let mut clip = rect;
                            clip.max.x = rect.left() + xs[1] - 5.;
                            ui.painter().with_clip_rect(clip).text(
                                rect.left_center() + vec2(41., 10.),
                                Align2::LEFT_CENTER,
                                parent.display().to_string(),
                                FontId::proportional(12.),
                                DIM,
                            );
                        }
                    }
                    r.on_hover_text(e.path.display().to_string());
                }
            });
        });
        if let Some(p) = navigate {
            t.go(p, ctx);
            self.address = None;
            self.message.clear()
        }
        if let Some(a) = action {
            self.action(ctx, a)
        }
        self.modal(ctx);
    }
}
#[test]
fn navigation_and_selection() {
    let ctx = Context::default();
    let path = std::env::current_dir().unwrap().join("src");
    let mut app = App {
        tabs: vec![Tab::new(path.clone(), &ctx)],
        active: 0,
        places: vec![],
        drives: 0,
        clip: vec![],
        cut: false,
        job: None,
        message: String::new(),
        dialog: None,
        address: None,
        share: None,
        viewer: None,
    };
    let t = &mut app.tabs[0];
    for _ in 0..100 {
        t.poll();
        if t.loading.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(t.visible.len() >= 3);
    t.select(0, false, false);
    t.select(2, false, true);
    assert_eq!(t.selection().len(), 3);
    t.query = "MAIN.RS".into();
    t.apply();
    assert_eq!(t.visible.len(), 1);
    t.select(0, false, false);
    let input = RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 720.))),
        events: vec![Event::Copy],
        ..Default::default()
    };
    let output = ctx.run(input, |c| app.render(c));
    assert!(!output.shapes.is_empty());
    assert_eq!(app.clip, vec![path.join("main.rs")]);
    app.action(&ctx, "New tab");
    app.action(&ctx, "Up");
    assert_ne!(app.tabs[1].path, path);
    app.action(&ctx, "Back");
    assert_eq!(app.tabs[1].path, path);
    app.action(&ctx, "Close tab");
    assert_eq!(app.tabs[0].query, "MAIN.RS");
    let send = |app: &mut App, events| {
        let out = ctx.run(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120., 720.))),
                events,
                ..Default::default()
            },
            |c| app.render(c),
        );
        out.viewport_output[&ViewportId::ROOT].commands.clone()
    };
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let click = |x| {
        let p = pos2(x, 20.);
        vec![Event::PointerMoved(p), button(p, true), button(p, false)]
    };
    send(&mut app, vec![]);
    send(&mut app, click(248.));
    assert_eq!(app.tabs.len(), 2);
    send(&mut app, vec![]);
    send(&mut app, click(429.));
    assert_eq!(app.tabs.len(), 1);
    assert!(send(&mut app, click(1005.)).contains(&ViewportCommand::Minimized(true)));
    assert!(send(&mut app, click(1051.)).contains(&ViewportCommand::Maximized(true)));
    assert!(send(&mut app, click(1097.)).contains(&ViewportCommand::Close));
    let p = pos2(520., 20.);
    send(&mut app, vec![Event::PointerMoved(p), button(p, true)]);
    assert!(send(&mut app, vec![Event::PointerMoved(pos2(580., 30.))])
        .contains(&ViewportCommand::StartDrag));
}
