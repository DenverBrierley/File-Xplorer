use super::*;
use browser::Entry;
use std::{
    os::windows::fs::MetadataExt,
    time::{Duration, Instant},
};
#[link(name = "kernel32")]
extern "system" {
    fn GetDriveTypeW(root: *const u16) -> u32;
}

fn local_drives() -> Vec<PathBuf> {
    let drives = unsafe { ops::GetLogicalDrives() };
    (0..26)
        .filter(|n| drives & (1 << n) != 0)
        .map(|n| PathBuf::from(format!("{}:\\", (b'A' + n) as char)))
        .filter(|p| {
            matches!(
                unsafe { GetDriveTypeW(ops::wide(p).as_ptr()) },
                2 | 3 | 5 | 6
            )
        })
        .collect()
}

pub struct Scan {
    rx: Receiver<Vec<Entry>>,
    _ticket: Arc<()>,
}
impl Scan {
    pub fn start(ctx: &Context, query: String, hidden: bool) -> Self {
        Self::with_roots(ctx, query, hidden, local_drives)
    }
    fn with_roots(
        ctx: &Context,
        query: String,
        hidden: bool,
        roots: impl FnOnce() -> Vec<PathBuf> + Send + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::sync_channel(8);
        let ticket = Arc::new(());
        let active = Arc::downgrade(&ticket);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Wait until typing pauses. Dropping the scan cancels pending and active walks.
            std::thread::sleep(Duration::from_millis(240));
            if active.strong_count() == 0 {
                return;
            }
            let mut stack = roots();
            stack.reverse();
            let mut batch = vec![];
            let mut last = Instant::now();
            while let Some(dir) = stack.pop() {
                if active.strong_count() == 0 {
                    return;
                }
                let Ok(entries) = fs::read_dir(dir) else {
                    continue;
                };
                for e in entries.flatten() {
                    if active.strong_count() == 0 {
                        return;
                    }
                    let Ok(m) = e.metadata() else { continue };
                    let attr = m.file_attributes();
                    if !hidden && attr & 6 != 0 {
                        continue;
                    }
                    // Never recurse through junctions or symbolic links.
                    if attr & 0x410 == 0x10 {
                        stack.push(e.path())
                    }
                    let name = e.file_name().to_string_lossy().into_owned();
                    let key = name.to_lowercase();
                    if key.contains(&query) {
                        batch.push(Entry::new(e.path(), m, name, key));
                    }
                    if batch.len() >= 512
                        || (!batch.is_empty() && last.elapsed() >= Duration::from_millis(90))
                    {
                        if tx.send(std::mem::take(&mut batch)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                        last = Instant::now();
                    }
                }
            }
            if !batch.is_empty() {
                let _ = tx.send(batch);
            }
            drop(tx);
            ctx.request_repaint();
        });
        Self {
            rx,
            _ticket: ticket,
        }
    }
    pub fn drain(&self, rows: &mut Vec<Entry>, visible: &mut Vec<usize>) -> bool {
        for _ in 0..8 {
            match self.rx.try_recv() {
                Ok(batch) => {
                    visible.extend(rows.len()..rows.len() + batch.len());
                    rows.extend(batch);
                }
                Err(mpsc::TryRecvError::Empty) => return false,
                Err(mpsc::TryRecvError::Disconnected) => return true,
            }
        }
        false
    }
}

pub fn bar(ui: &mut Ui, tab: &mut Tab, focus: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.), Sense::hover());
    let id = ui.id().with("search box");
    ui.painter().rect_filled(rect, 6, C::from_rgb(18, 19, 23));
    let scope = if tab.everywhere {
        "Everything".to_owned()
    } else {
        label(&tab.path)
    };
    let font = FontId::proportional(13.);
    let text = ui.painter().layout_no_wrap(scope, font, ACC);
    let width = (text.size().x + 32.).min(rect.width() * 0.46);
    let chip = Rect::from_min_size(rect.min + vec2(4., 4.), vec2(width, 24.));
    let hit = ui
        .interact(chip, id.with("scope"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    ui.painter().rect_filled(
        chip,
        5,
        if hit.hovered() {
            C::from_rgb(92, 61, 42)
        } else {
            SEL
        },
    );
    let mut clip = chip;
    clip.max.x -= 21.;
    ui.painter().with_clip_rect(clip).galley(
        chip.left_center() + vec2(8., -text.size().y / 2.),
        text,
        ACC,
    );
    ui.painter().text(
        chip.right_center() - vec2(12., 0.),
        Align2::CENTER_CENTER,
        if tab.everywhere {
            "\u{e8b7}"
        } else {
            "\u{e711}"
        },
        FontId::proportional(11.),
        ACC,
    );
    let switch = hit
        .on_hover_text(if tab.everywhere {
            format!("Search only {}", tab.path.display())
        } else {
            format!(
                "{}\nRemove folder tag to search all local drives",
                tab.path.display()
            )
        })
        .clicked();
    let mut field = rect;
    field.min.x = chip.right() + 4.;
    field.max.x -= 4.;
    let response = ui.put(
        field,
        TextEdit::singleline(&mut tab.query)
            .id(id)
            .frame(false)
            .margin(Margin::symmetric(4, 6))
            .hint_text(if tab.everywhere {
                "Search all drives"
            } else {
                "Search   Ctrl+F"
            }),
    );
    if response.has_focus() {
        ui.painter().hline(
            rect.x_range().shrink(4.),
            rect.bottom() - 1.,
            Stroke::new(1_f32, ACC),
        );
    }
    if switch || focus {
        response.request_focus()
    }
    if switch {
        tab.set_scope(!tab.everywhere, ui.ctx());
    } else if response.changed() {
        tab.query_changed(ui.ctx())
    }
    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
        tab.query.clear();
        tab.set_scope(false, ui.ctx());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_tag_switches_scope_and_preserves_text() {
        let ctx = Context::default();
        let mut tab = Tab::new(std::env::current_dir().unwrap().join("src"), &ctx);
        tab.query = "main.rs".into();
        let frame = |t: &mut Tab, events| {
            let _ = ctx.run(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(320., 60.))),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    CentralPanel::default().frame(Frame::NONE).show(ctx, |ui| {
                        ui.horizontal(|ui| bar(ui, t, false));
                    });
                },
            );
        };
        let click = |x| {
            let pos = pos2(x, 16.);
            let button = |pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            vec![Event::PointerMoved(pos), button(true), button(false)]
        };
        frame(&mut tab, vec![]);
        frame(&mut tab, click(41.));
        assert!(tab.everywhere && tab.scan.is_some());
        assert_eq!(tab.query, "main.rs");
        frame(&mut tab, vec![]);
        frame(&mut tab, click(65.));
        assert!(!tab.everywhere && tab.scan.is_none());
        assert_eq!(tab.query, "main.rs");
        for _ in 0..100 {
            tab.poll();
            if tab.loading.is_none() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(tab.visible.len(), 1);
        tab.query.clear();
        tab.set_scope(true, &ctx);
        assert!(tab.scan.is_none() && tab.visible.is_empty());
        tab.go(std::env::current_dir().unwrap(), &ctx);
        assert!(!tab.everywhere);
    }
    #[test]
    fn recursive_results_include_each_origin() {
        let ctx = Context::default();
        let root = std::env::temp_dir().join(format!("xplorer-search-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let a = root.join("first");
        let b = root.join("second");
        fs::create_dir_all(a.join("nested")).unwrap();
        fs::create_dir_all(b.join("Match folder")).unwrap();
        let files = [a.join("nested/MATCH.txt"), b.join("match.txt")];
        for p in &files {
            fs::write(p, "").unwrap();
        }
        fs::write(a.join("unrelated.txt"), "").unwrap();
        let scan = Scan::with_roots(&ctx, "match".into(), false, move || vec![a, b]);
        let mut rows = vec![];
        let mut visible = vec![];
        let start = Instant::now();
        while !scan.drain(&mut rows, &mut visible) {
            assert!(start.elapsed() < Duration::from_secs(5));
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(visible.len(), 3);
        assert!(rows.iter().any(|r| r.dir && r.name == "Match folder"));
        for p in files {
            assert!(rows.iter().any(|r| r.path == p));
        }
        fs::remove_dir_all(root).unwrap();
    }
}
