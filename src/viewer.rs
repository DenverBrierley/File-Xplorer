use super::*;
use crate::player::Player;
use ::image::{DynamicImage, ImageDecoder, ImageReader};

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Photo,
    Audio,
    Video,
}
fn kind(path: &Path) -> Option<Kind> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "jfif" | "bmp" | "webp" | "tif" | "tiff" | "gif" | "ico" => {
                Kind::Photo
            }
            "mp3" | "m4a" | "aac" | "wav" | "wma" | "flac" | "ogg" | "opus" => Kind::Audio,
            "mp4" | "m4v" | "mov" | "avi" | "wmv" | "mkv" | "webm" | "mpg" | "mpeg" | "3gp" => {
                Kind::Video
            }
            _ => return None,
        },
    )
}
struct Decoded {
    pixels: ColorImage,
    original: [u32; 2],
}
fn decode(path: &Path, limit: u32) -> Result<Decoded, String> {
    let mut decoder = ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    if decoder.total_bytes() > 256 * 1024 * 1024 {
        return Err("This image is too large to preview safely.".into());
    }
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(|e| e.to_string())?;
    if let Some(o) = orientation {
        img.apply_orientation(o)
    }
    let original = [img.width(), img.height()];
    if img.width().max(img.height()) > limit {
        img = img.thumbnail(limit, limit);
    }
    let rgba = img.into_rgba8();
    Ok(Decoded {
        pixels: ColorImage::from_rgba_unmultiplied(
            [rgba.width() as usize, rgba.height() as usize],
            rgba.as_raw(),
        ),
        original,
    })
}
struct Photo {
    texture: TextureHandle,
    original: [u32; 2],
    turn: u8,
    zoom: f32,
    offset: Vec2,
}
impl Photo {
    fn reset(&mut self) {
        self.zoom = 1.;
        self.offset = Vec2::ZERO
    }
    fn show(&mut self, ui: &mut Ui) {
        let (rect, r) = ui.allocate_exact_size(
            vec2(ui.available_width(), (ui.available_height() - 57.).max(1.)),
            Sense::click_and_drag(),
        );
        let native =
            vec2(self.original[0] as f32, self.original[1] as f32) / ui.ctx().pixels_per_point();
        let dims = if self.turn % 2 == 0 {
            native
        } else {
            vec2(native.y, native.x)
        };
        let available = rect.shrink(12.).size().max(Vec2::splat(1.));
        let fit = (available.x / dims.x).min(available.y / dims.y).min(1.);
        if r.double_clicked() {
            if self.zoom == 1. {
                self.zoom = if fit < 1. { 1. / fit } else { 2. }
            } else {
                self.reset()
            }
        }
        if r.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            self.zoom *= (scroll * 0.003).exp();
        }
        if r.dragged() {
            self.offset += r.drag_delta();
        }
        ui.horizontal_centered(|ui| {
            ui.add_space(15.);
            ui.colored_label(DIM, format!("{} × {}", self.original[0], self.original[1]));
            ui.add_space(20.);
            if icon(ui, "\u{e71f}", "Zoom out") {
                self.zoom /= 1.25;
            }
            ui.label(format!("{:.0}%", fit * self.zoom * 100.));
            if icon(ui, "\u{e8a3}", "Zoom in") {
                self.zoom *= 1.25;
            }
            if ui.button("Fit").clicked() {
                self.reset()
            }
            if ui.button("100%").clicked() {
                self.zoom = 1. / fit;
                self.offset = Vec2::ZERO;
            }
            if icon(ui, "\u{e7ad}", "Rotate clockwise   R") || ui.input(|i| i.key_pressed(Key::R)) {
                self.turn = (self.turn + 1) % 4;
                self.reset();
                ui.ctx().request_repaint();
            }
        });
        self.zoom = self.zoom.clamp(0.1, 16. / fit);
        let scale = fit * self.zoom;
        let max = ((dims * scale - available) * 0.5).max(Vec2::ZERO);
        self.offset = self.offset.clamp(-max, max);
        let target = Rect::from_center_size(rect.center() + self.offset, native * scale);
        let mut canvas = ui.new_child(UiBuilder::new().max_rect(rect));
        canvas.set_clip_rect(rect);
        Image::new(&self.texture)
            .rotate(
                self.turn as f32 * std::f32::consts::FRAC_PI_2,
                vec2(0.5, 0.5),
            )
            .paint_at(&canvas, target);
    }
}
enum Content {
    Loading(Receiver<Result<Decoded, String>>, Arc<()>),
    Image(Photo),
    Playback(Player),
    Failure(String),
}
pub struct Viewer {
    files: Vec<PathBuf>,
    index: usize,
    kind: Kind,
    content: Content,
    volume: f32,
}
impl Viewer {
    pub fn open(tab: &Tab, path: &Path, ctx: &Context) -> Option<Self> {
        let kind_filter = kind(path)?;
        let files: Vec<_> = tab
            .visible
            .iter()
            .map(|&i| &tab.rows[i])
            .filter(|e| !e.dir && kind(&e.path) == Some(kind_filter))
            .map(|e| e.path.clone())
            .collect();
        let index = files.iter().position(|p| p == path)?;
        let mut v = Self {
            files,
            index,
            kind: kind_filter,
            content: Content::Failure(String::new()),
            volume: 0.75,
        };
        v.load(ctx);
        Some(v)
    }
    fn load(&mut self, ctx: &Context) {
        let path = self.files[self.index].clone();
        self.content = Content::Failure(String::new());
        self.content = if self.kind == Kind::Photo {
            let (tx, rx) = mpsc::channel();
            let ctx = ctx.clone();
            let limit = ctx.input(|i| i.max_texture_side.min(4096)) as u32;
            // Skip superseded requests and bound memory when paging through large photos.
            let ticket = Arc::new(());
            let pending = Arc::downgrade(&ticket);
            std::thread::spawn(move || {
                static DECODER: std::sync::Mutex<()> = std::sync::Mutex::new(());
                let _guard = DECODER.lock().unwrap_or_else(|e| e.into_inner());
                if pending.upgrade().is_none() {
                    return;
                }
                let _ = tx.send(decode(&path, limit));
                ctx.request_repaint();
            });
            Content::Loading(rx, ticket)
        } else {
            match Player::new(&path, self.kind == Kind::Video, self.volume) {
                Ok(p) => Content::Playback(p),
                Err(e) => Content::Failure(e),
            }
        }
    }
    pub fn show(&mut self, ctx: &Context) -> bool {
        let mut leave = ctx.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Backspace));
        let mut step = ctx.input(|i| {
            if i.key_pressed(Key::PageDown)
                || self.kind == Kind::Photo && i.key_pressed(Key::ArrowRight)
            {
                1
            } else if i.key_pressed(Key::PageUp)
                || self.kind == Kind::Photo && i.key_pressed(Key::ArrowLeft)
            {
                -1
            } else {
                0
            }
        });
        let path = &self.files[self.index];
        let name = label(path);
        TopBottomPanel::top("viewer_header")
            .frame(frame(SIDE))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    leave |= ui
                        .button("\u{e72b}   Files")
                        .on_hover_text("Return to folder   Esc")
                        .clicked();
                    ui.separator();
                    ui.add_enabled_ui(self.files.len() > 1, |ui| {
                        if icon(ui, "\u{e76b}", "Previous   Page Up") {
                            step = -1
                        }
                        ui.colored_label(DIM, format!("{} / {}", self.index + 1, self.files.len()));
                        if icon(ui, "\u{e76c}", "Next   Page Down") {
                            step = 1
                        }
                    });
                    ui.add_sized(
                        [ui.available_width() - 154., 28.],
                        Label::new(RichText::new(&name).strong()).truncate(),
                    )
                    .on_hover_text(path.display().to_string());
                    if ui.button("Open externally").clicked() {
                        match open(path) {
                            Ok(()) => leave = true,
                            Err(e) => self.content = Content::Failure(e),
                        }
                    }
                });
            });
        if leave {
            return true;
        }
        if step != 0 && self.files.len() > 1 {
            self.index =
                (self.index as isize + step).rem_euclid(self.files.len() as isize) as usize;
            self.load(ctx);
            ctx.request_repaint();
            return false;
        }
        if let Content::Loading(rx, _ticket) = &self.content {
            match rx.try_recv() {
                Ok(Ok(d)) => {
                    self.content = Content::Image(Photo {
                        texture: ctx.load_texture("photo", d.pixels, TextureOptions::LINEAR),
                        original: d.original,
                        turn: 0,
                        zoom: 1.,
                        offset: Vec2::ZERO,
                    })
                }
                Ok(Err(e)) => self.content = Content::Failure(e),
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.content = Content::Failure("Image decoding failed.".into())
                }
                _ => {}
            }
        }
        CentralPanel::default()
            .frame(Frame::new().fill(C::from_rgb(13, 14, 17)))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.;
                match &mut self.content {
                    Content::Loading(..) => {
                        ui.centered_and_justified(|ui| ui.spinner());
                    }
                    Content::Image(p) => p.show(ui),
                    Content::Playback(p) => {
                        let res = p.show(ui, &name);
                        self.volume = p.volume;
                        if let Err(e) = res {
                            self.content = Content::Failure(e.to_string());
                            ctx.request_repaint();
                        }
                    }
                    Content::Failure(e) => {
                        ui.add_space(ui.available_height() * 0.33);
                        ui.vertical_centered(|ui| {
                            ui.heading("Preview unavailable");
                            ui.add_space(12.);
                            ui.colored_label(DIM, e.as_str());
                            ui.add_space(12.);
                            ui.label("Try Open externally to use your Windows default app.");
                        });
                    }
                }
            });
        false
    }
}
#[test]
fn photo_formats() {
    assert_eq!(kind(Path::new("PHOTO.JPG")), Some(Kind::Photo));
    assert_eq!(kind(Path::new("song.MP3")), Some(Kind::Audio));
    assert_eq!(kind(Path::new("clip.mp4")), Some(Kind::Video));
    assert_eq!(kind(Path::new("notes.txt")), None);
    let d = decode(Path::new("assets/xplorer.png"), 128).unwrap();
    assert_eq!(d.original, [256, 256]);
    assert_eq!(d.pixels.size, [128, 128]);
    assert!(decode(Path::new("Cargo.toml"), 128).is_err());
}

#[test]
fn photo_navigation() {
    let ctx = Context::default();
    let folder = std::env::current_dir().unwrap().join("assets");
    let mut tab = Tab::new(folder.clone(), &ctx);
    for _ in 0..100 {
        tab.poll();
        if tab.loading.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let mut v = Viewer::open(&tab, &folder.join("xplorer.png"), &ctx).unwrap();
    let frame = |viewer: &mut Viewer, key: Option<Key>| {
        let mut leave = false;
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(820., 460.))),
            events: key
                .into_iter()
                .map(|key| Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                })
                .collect(),
            ..Default::default()
        };
        let _ = ctx.run(input, |ctx| leave = viewer.show(ctx));
        leave
    };
    for _ in 0..100 {
        frame(&mut v, None);
        if matches!(v.content, Content::Image(_)) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    frame(&mut v, Some(Key::R));
    assert!(matches!(v.content, Content::Image(Photo { turn: 1, .. })));
    let first = v.index;
    frame(&mut v, Some(Key::ArrowRight));
    assert_ne!(v.index, first);
    frame(&mut v, Some(Key::ArrowLeft));
    assert_eq!(v.index, first);
    assert!(frame(&mut v, Some(Key::Escape)));
}
