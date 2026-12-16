use super::*;

fn control(ui: &mut Ui, rect: Rect, glyph: &str, tip: &str, danger: bool) -> Response {
    let r = ui.interact(
        rect,
        ui.id().with((tip, rect.left() as i32)),
        Sense::click(),
    );
    if r.hovered() {
        ui.painter().rect_filled(
            rect,
            if danger { 0 } else { 4 },
            if danger {
                C::from_rgb(196, 43, 28)
            } else {
                C::from_white_alpha(24)
            },
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        glyph,
        FontId::proportional(12.),
        FG,
    );
    r.on_hover_text(tip)
}

pub fn show(
    app: &mut App,
    ctx: &Context,
    action: &mut Option<&'static str>,
    close: &mut Option<usize>,
) {
    let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
    if !maximized && app.dialog.is_none() {
        resize(ctx);
    }
    TopBottomPanel::top("tabs")
        .exact_height(42.)
        .show_separator_line(false)
        .frame(Frame::new().fill(C::from_rgb(17, 18, 21)))
        .show(ctx, |ui| {
            let bar = ui.max_rect();
            let buttons = bar.right() - 138.;
            let count = app.tabs.len();
            // Always leave a draggable gap, even when the tab strip overflows.
            let space = buttons - 148. - bar.left();
            let width = (space / count as f32).clamp(126., 218.);
            let strip = Rect::from_min_size(
                bar.min + vec2(10., 6.),
                vec2(space.min(width * count as f32), 36.),
            );
            let mut tabs = ui.new_child(
                UiBuilder::new()
                    .max_rect(strip)
                    .layout(Layout::left_to_right(Align::Center)),
            );
            tabs.spacing_mut().item_spacing = Vec2::ZERO;
            let last = ctx.data_mut(|d| {
                let id = Id::new("shown tab");
                let prev = d.get_temp::<(usize, usize)>(id);
                d.insert_temp(id, (app.active, count));
                prev
            });
            ScrollArea::horizontal()
                .id_salt("tab scroll")
                .show(&mut tabs, |ui| {
                    for (i, tab) in app.tabs.iter().enumerate() {
                        let active = i == app.active;
                        let (rect, _) = ui.allocate_exact_size(vec2(width, 36.), Sense::hover());
                        let mut body = rect;
                        body.max.x -= 30.;
                        let r = ui
                            .interact(body, ui.id().with(i), Sense::click())
                            .on_hover_text(tab.path.display().to_string());
                        if active && last != Some((app.active, count)) {
                            ui.scroll_to_rect(rect, None);
                        }
                        if r.clicked() {
                            app.active = i;
                            app.address = None;
                        }
                        if r.middle_clicked() {
                            *close = Some(i);
                        }
                        let p = ui.painter();
                        if active || r.hovered() {
                            p.rect_filled(
                                rect.shrink2(vec2(1., 0.)),
                                CornerRadius {
                                    nw: 8,
                                    ne: 8,
                                    sw: 0,
                                    se: 0,
                                },
                                if active { SIDE } else { C::from_gray(39) },
                            );
                        } else {
                            p.vline(
                                rect.right(),
                                rect.top() + 9. ..=rect.bottom() - 9.,
                                Stroke::new(1_f32, C::from_gray(58)),
                            );
                        }
                        p.text(
                            rect.left_center() + vec2(14., 0.),
                            Align2::LEFT_CENTER,
                            "\u{e8b7}",
                            FontId::proportional(16.),
                            if active { ACC } else { DIM },
                        );
                        p.with_clip_rect(body).text(
                            rect.left_center() + vec2(40., 0.),
                            Align2::LEFT_CENTER,
                            label(&tab.path),
                            FontId::proportional(14.),
                            if active { FG } else { DIM },
                        );
                        let x = Rect::from_center_size(
                            rect.right_center() - vec2(17., 0.),
                            vec2(23., 23.),
                        );
                        if control(ui, x, "\u{e711}", "Close tab", false).clicked() {
                            *close = Some(i);
                        }
                    }
                });
            let plus = Rect::from_min_size(strip.right_top() + vec2(5., 3.), vec2(30., 30.));
            if control(ui, plus, "\u{e710}", "New tab   Ctrl+T", false).clicked() {
                *action = Some("New tab")
            }
            let drag = ui.interact(
                Rect::from_min_max(pos2(plus.right(), bar.top()), pos2(buttons, bar.bottom())),
                ui.id().with("drag"),
                Sense::click_and_drag(),
            );
            if drag.double_clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized))
            } else if drag.drag_started_by(PointerButton::Primary) {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag)
            }
            let middle = if maximized {
                ("\u{e923}", "Restore")
            } else {
                ("\u{e922}", "Maximize")
            };
            for (i, (g, tip)) in [("\u{e921}", "Minimize"), middle, ("\u{e8bb}", "Close")]
                .into_iter()
                .enumerate()
            {
                let rect =
                    Rect::from_min_size(pos2(buttons + 46. * i as f32, bar.top()), vec2(46., 36.));
                if control(ui, rect, g, tip, i == 2).clicked() {
                    match i {
                        0 => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
                        1 => ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized)),
                        _ if app.job.is_some() => {
                            app.message = "Finish or cancel the transfer before closing.".into()
                        }
                        _ => ctx.send_viewport_cmd(ViewportCommand::Close),
                    }
                }
            }
        });
}
fn resize(ctx: &Context) {
    use ResizeDirection::*;
    let Some(p) = ctx.pointer_hover_pos() else {
        return;
    };
    let r = ctx.screen_rect();
    let edge = |a: f32, b: f32, v: f32| {
        if v < a + 4. {
            -1
        } else if v > b - 4. {
            1
        } else {
            0
        }
    };
    let (dir, cursor) = match (
        edge(r.left(), r.right(), p.x),
        edge(r.top(), r.bottom(), p.y),
    ) {
        (-1, -1) => (NorthWest, CursorIcon::ResizeNwSe),
        (1, 1) => (SouthEast, CursorIcon::ResizeNwSe),
        (1, -1) => (NorthEast, CursorIcon::ResizeNeSw),
        (-1, 1) => (SouthWest, CursorIcon::ResizeNeSw),
        (-1, 0) => (West, CursorIcon::ResizeHorizontal),
        (1, 0) => (East, CursorIcon::ResizeHorizontal),
        (0, -1) => (North, CursorIcon::ResizeVertical),
        (0, 1) => (South, CursorIcon::ResizeVertical),
        _ => return,
    };
    ctx.set_cursor_icon(cursor);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir))
    }
}
