use super::*;
use egui::{Painter, Shape};

impl Canvas {
    pub(super) fn map(
        &mut self,
        ui: &mut Ui,
        session: &mut Session,
        g: &mut Graph,
        selected: usize,
        area: Rect,
    ) {
        let (body, foot) = area.split_top_bottom_at_y(area.bottom() - 54.);
        let (top, window) = body.split_top_bottom_at_y(body.top() + 52.);
        let n = &g.nodes[selected];
        let text = if self.cable.is_some() {
            "Drop on a destination card · Esc to cancel".to_string()
        } else if n.id.is_none() {
            "Final mix is what you hear and export".into()
        } else {
            format!(
                "From {} to {}",
                n.name,
                g.nodes[g.find(n.patch.output).unwrap_or(g.nodes.len() - 1)].name
            )
        };
        let mut title = top.shrink2(vec2(20., 6.));
        if area.width() > 780. && self.cable.is_none() {
            let mut help = section(ui, title, Layout::right_to_left(Align::Center));
            let hint = help.colored_label(
                DIM,
                "Drag a dot to connect  ·  Drag background to pan  ·  Scroll to zoom",
            );
            title.max.x = hint.rect.left() - 16.;
        }
        let mut summary = section(ui, title, Layout::left_to_right(Align::Center));
        summary.add(Icon::Activity.image(18., n.color));
        summary
            .add(
                egui::Label::new(RichText::new(&text).font(theme::semibold(16.)).color(TEXT))
                    .truncate(),
            )
            .on_hover_text(text);
        // Moving a floating window changes screen coordinates, not framing.
        let resized = window.size() != self.view.window.size();
        self.view.window = window;
        if resized || self.view.zoom == 0. {
            self.view.fit(g, false);
            self.reveal = true;
        }
        if self.reveal {
            self.reveal = false;
            self.view.reveal(n.rect);
        }
        let mut surface = section(ui, window, Layout::top_down(Align::Min));
        self.background(&mut surface);
        if g.nodes.len() == 1 {
            let mut empty = section(ui, window.shrink(20.), Layout::top_down(Align::Center));
            empty.add_space((window.height() / 2. - 88.).max(0.));
            empty.add(Icon::AudioWaveform.image(42., TEAL));
            empty.label(RichText::new("Start with a sound").font(theme::semibold(23.)));
            empty.colored_label(
                DIM,
                "Go back and add audio or a MIDI clip. Each track becomes a card here.",
            );
            if empty
                .add(tool(Icon::ChevronRight, "Back to song", TEAL))
                .clicked()
            {
                self.visible = false;
            }
            return;
        }
        if let Some((id, point)) = self.moving
            && let Some(i) = g.find(Some(id))
        {
            g.nodes[i].rect = Rect::from_min_size(point, graph::CARD);
        }
        self.wires(surface.painter(), g, selected);
        // Paint the selected card last so it stays reachable when cards overlap.
        for i in (0..g.nodes.len())
            .filter(|i| *i != selected)
            .chain([selected])
        {
            self.card(&mut surface, session, g, i);
        }
        self.drag_cable(&mut surface, session, g);
        ui.painter().rect_filled(foot, 0, PANEL);
        let mut tools = section(
            ui,
            foot.shrink2(vec2(16., 6.)),
            Layout::left_to_right(Align::Center),
        );
        if foot.width() > 690. {
            for (kind, title) in [
                (Route::Main, "Sound"),
                (Route::Copy, "Copy"),
                (Route::Space, "Make space"),
                (Route::Key, "Key"),
            ] {
                let (r, _) = tools.allocate_exact_size(vec2(30., 12.), Sense::hover());
                line(
                    tools.painter(),
                    vec![r.left_center(), r.right_center()],
                    kind,
                    Stroke::new(2.5, kind.color(TEAL)),
                );
                tools.colored_label(DIM, title);
                tools.add_space(6.);
            }
        }
        tools.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add(Button::new("Auto-layout"))
                .on_hover_text("Arrange the cards in columns. Undo restores your saved positions.")
                .clicked()
            {
                if g.nodes.iter().any(|n| n.patch.position.is_some()) {
                    self.result(session.reset_mix_positions());
                }
                self.view.zoom = 0.;
            }
            if ui
                .button("Fit")
                .on_hover_text("Show all cards · drag empty space to move the map")
                .clicked()
            {
                self.view.fit(g, true);
            }
            if ui.button("+").on_hover_text("Zoom in").clicked() {
                self.view.zoom_at(window.center(), 1.2);
            }
            ui.label(
                RichText::new(format!("{:.0}%", 100. * self.view.zoom)).font(theme::mono(12.)),
            );
            if ui.button("−").on_hover_text("Zoom out").clicked() {
                self.view.zoom_at(window.center(), 1. / 1.2);
            }
        });
    }

    fn background(&mut self, ui: &mut Ui) {
        let window = self.view.window;
        let drag = ui
            .interact(window, ui.scope_id().with("pan"), Sense::drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        if drag.dragged() && ui.rect_contains_pointer(window) {
            self.view.center -= drag.drag_delta() / self.view.zoom;
        }
        if let Some(p) = ui.input(|i| i.pointer.hover_pos())
            && ui.rect_contains_pointer(window)
            && !egui::Popup::is_any_open(ui.ctx())
        {
            let factor = ui.input(|i| (i.smooth_scroll_delta.y * 0.004).exp() * i.zoom_delta());
            if factor != 1. {
                self.view.zoom_at(p, factor);
            }
        }
        let pitch = (24. * self.view.zoom).clamp(16., 38.);
        let origin = window.center() - self.view.center.to_vec2() * self.view.zoom;
        let mut y = window.top() + (origin.y - window.top()).rem_euclid(pitch);
        while y < window.bottom() {
            let mut x = window.left() + (origin.x - window.left()).rem_euclid(pitch);
            while x < window.right() {
                ui.painter()
                    .circle_filled(pos2(x, y), 1., Color32::from_rgb(35, 41, 55));
                x += pitch;
            }
            y += pitch;
        }
    }

    fn wires(&self, p: &Painter, g: &Graph, selected: usize) {
        let up = g.connected(selected, true);
        let down = g.connected(selected, false);
        for bright in [false, true] {
            for &(a, b, route) in &g.edges {
                if bright != (up.contains(&b) || down.contains(&a)) {
                    continue;
                }
                let start = self.port(&g.nodes[a], route);
                let dest = self.view.screen(g.nodes[b].rect).left_center();
                let color = route.color(g.nodes[a].color);
                let color = if bright {
                    color
                } else {
                    theme::lerp_color(BG, color, 0.59)
                };
                let z = self.view.zoom;
                let mut points = vec![];
                // A return to the same column (notably Make space) needs to
                // wrap around the cards or both its arrow and line disappear.
                if dest.x < start.x && (dest.y - start.y).abs() > 85. * z {
                    let y = dest.y + (start.y - dest.y).signum() * 64. * z;
                    let turn = pos2(start.x + 26. * z, y);
                    let end = pos2(dest.x - 12. * z, y);
                    curve_between(
                        &mut points,
                        start,
                        turn,
                        vec2(51. * z, 0.),
                        vec2(37. * z, 0.),
                    );
                    points.push(end);
                    // Keep the return bend and glow inside the left Fit gutter.
                    curve_between(
                        &mut points,
                        end,
                        dest,
                        vec2(-12. * z, 0.),
                        vec2(-18. * z, 0.),
                    );
                } else if dest.x - start.x > 350. * z
                    && g.nodes.iter().any(|n| n.patch.role != Role::Track)
                {
                    let x = (start.x + dest.x) * 0.5;
                    let mut y = start.y * 0.75 + dest.y * 0.25;
                    for n in &g.nodes {
                        let r = self.view.screen(n.rect).expand(10. * z);
                        if r.contains(pos2(x, y)) {
                            y = if y < r.center().y {
                                r.top()
                            } else {
                                r.bottom()
                            };
                        }
                    }
                    let a = pos2(x - 110. * z, y);
                    let b = pos2(x + 110. * z, y);
                    curve(&mut points, start, a, z);
                    points.push(b);
                    curve(&mut points, b, dest, z);
                } else {
                    curve(&mut points, start, dest, z);
                }
                let at = if points.len() > 34 { 18 } else { 15 };
                let mid = points[at];
                let dir = (points[at + 1] - points[at - 1]).normalized();
                let width = if bright { 3.4 } else { 2.2 };
                p.add(Shape::line(points.clone(), Stroke::new(width + 4., BG)));
                if bright {
                    p.add(Shape::line(
                        points.clone(),
                        Stroke::new(width + 5., color.gamma_multiply(0.13)),
                    ));
                }
                line(p, points, route, Stroke::new(width, color));
                if route == Route::Copy
                    && let Some(send) = g.nodes[a]
                        .routing
                        .sends
                        .iter()
                        .find(|s| Some(s.target) == g.nodes[b].id)
                {
                    let marker = if send.tap == rizz_engine::mix::v2::Tap::PreFader {
                        "Pre"
                    } else {
                        "Post"
                    };
                    p.text(
                        mid + vec2(0., -12.),
                        egui::Align2::CENTER_CENTER,
                        marker,
                        theme::medium(11.),
                        color,
                    );
                }
                let side = dir.rot90() * 5.;
                p.add(Shape::convex_polygon(
                    vec![mid + dir * 7., mid - dir * 4. + side, mid - dir * 4. - side],
                    color,
                    Stroke::NONE,
                ));
            }
        }
    }

    fn port(&self, n: &Node, route: Route) -> Pos2 {
        self.view.screen(n.rect).right_center()
            + vec2(
                0.,
                match route {
                    Route::Main => -17.,
                    Route::Copy => 18.,
                    Route::Space => 0.,
                    Route::Key => -8.,
                },
            ) * self.view.zoom
    }

    fn card(&mut self, ui: &mut Ui, session: &mut Session, g: &Graph, i: usize) {
        let n = &g.nodes[i];
        let r = self.view.screen(n.rect);
        if !ui.is_rect_visible(r.expand(16.))
            && !self.moving.is_some_and(|(id, _)| Some(id) == n.id)
        {
            return;
        }
        let z = self.view.zoom;
        let id = ui.scope_id().with(n.id);
        let hit = ui.interact(
            r,
            id,
            if n.id.is_none() {
                Sense::click()
            } else {
                Sense::click_and_drag()
            },
        );
        hit.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Select {}", n.name))
        });
        if hit.clicked() || hit.drag_started() {
            self.select(n.id);
        }
        if hit.double_clicked() {
            self.view.center = n.rect.center();
            self.view.zoom = 1.2;
        }
        if let Some(track) = n.id {
            if hit.drag_started_by(egui::PointerButton::Primary) {
                self.moving = Some((track, n.rect.min));
            }
            if let Some((moving, ref mut pos)) = self.moving
                && moving == track
            {
                if ui.rect_contains_pointer(self.view.window) {
                    *pos += hit.drag_delta() / z;
                }
                if hit.drag_stopped_by(egui::PointerButton::Primary)
                    && ui.rect_contains_pointer(self.view.window)
                {
                    let mut patch = n.patch.clone();
                    patch.position = Some([pos.x, pos.y]);
                    self.moving = None;
                    self.result(session.set_mix_patch(track, patch));
                }
            }
        }
        let active = self.selected == n.id || hit.has_focus();
        let c = n.color;
        let p = ui.painter();
        let radius = (12. * z) as u8;
        let border = if active {
            c
        } else if hit.hovered() {
            TEXT
        } else {
            theme::lerp_color(EDGE, c, 0.32)
        };
        let tint = if active {
            0.13
        } else if n.id.is_none() {
            0.1
        } else {
            0.045
        };
        if active {
            p.rect_filled(r.expand(5.), radius + 5, c.gamma_multiply(0.11));
        }
        p.rect(
            r,
            radius,
            theme::lerp_color(RAISED, c, tint),
            Stroke::new(if active { 2. } else { 1. }, border),
            StrokeKind::Inside,
        );
        if z < 0.42 {
            p.rect_filled(r.shrink(2.), radius, c.gamma_multiply(0.4));
            return;
        }
        let at = |x, y| r.min + vec2(x, y) * z;
        let icon = Rect::from_min_size(at(15., 13.), Vec2::splat(33. * z));
        p.rect_filled(icon, 8, c.gamma_multiply(0.15));
        n.icon().paint(ui, icon, 20. * z, c);
        let kind = if n.id.is_some() {
            format!("{}  {:02}", n.kind(), i + 1)
        } else {
            "STEREO OUT".into()
        };
        p.text(
            at(58., 18.),
            Align2::LEFT_CENTER,
            kind,
            theme::semibold(10. * z),
            c,
        );
        let mut job = egui::text::LayoutJob::simple_singleline(
            n.name.replace('\n', " "),
            theme::semibold(16. * z),
            TEXT,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(143. * z);
        let galley = p.layout_job(job);
        p.galley(at(58., 26.), galley, TEXT);
        for (j, value) in [n.meter.peak_l, n.meter.peak_r].into_iter().enumerate() {
            let y = 54. + j as f32 * 5.;
            let a = at(16., y);
            p.line_segment([a, at(204., y)], (3. * z, BG));
            let level = ((value.log10() * 20. + 60.) / 60.).clamp(0., 1.);
            if level > 0. {
                p.line_segment(
                    [a, at(16. + 188. * level, y)],
                    (3. * z, if value >= 1. { PINK } else { TEAL }),
                );
            }
        }
        if n.id.is_none() || n.patch.role != Role::Track || n.patch.duck_from.is_some() {
            p.circle(r.left_center(), 7. * z, BG, (2. * z, c));
            p.circle_filled(r.left_center(), 3. * z, c);
        }
        if z < 0.65 {
            return;
        }
        let hint = if n.id.is_none() {
            format!("{} · click to see the combined volume", n.name)
        } else {
            format!("{} · select or drag to move", n.name)
        };
        hit.on_hover_text(hint);
        let volume = Rect::from_min_size(at(14., 67.), vec2(90., 25.) * z);
        let mut db = n.volume;
        let mut child = ui.new_child(
            UiBuilder::new()
                .id_salt(("volume", n.id))
                .max_rect(volume)
                .layout(Layout::left_to_right(Align::Center)),
        );
        child.set_clip_rect(volume.intersect(ui.clip_rect()));
        child.spacing_mut().interact_size = vec2(88., 24.) * z;
        child.spacing_mut().button_padding = vec2(3., 1.);
        child
            .style_mut()
            .text_styles
            .insert(egui::TextStyle::Monospace, theme::mono(12. * z));
        let value = child
            .add(
                egui::DragValue::new(&mut db)
                    .speed(0.2)
                    .range(-60.0..=6.)
                    .clamp_existing_to_range(false)
                    .fixed_decimals(1)
                    .suffix(" dB"),
            )
            .on_hover_text("Volume · drag or click to type a number");
        let action = if n.id.is_some() {
            Action::SetTrackVolume(i, db)
        } else {
            Action::SetMasterVolume(db)
        };
        self.level(session, &value, action);
        if let Some(track) = n.id {
            for (solo, x, label, on, color) in [
                (false, 134., "M", PINK, n.mute),
                (true, 168., "S", GOLD, n.solo),
            ] {
                let rect = Rect::from_min_size(at(x, 67.), vec2(29., 25.) * z);
                let response = ui.interact(rect, id.with(("switch", solo)), Sense::click());
                let name = format!("{} {}", if solo { "Solo" } else { "Mute" }, n.name);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &name));
                let focus = response.hovered() || response.has_focus();
                ui.painter().rect(
                    rect,
                    5,
                    if color { on } else { PANEL },
                    (1., if focus { TEXT } else { EDGE }),
                    StrokeKind::Inside,
                );
                ui.painter().text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    theme::semibold(12. * z),
                    if color { BG } else { TEXT },
                );
                if response.on_hover_text(name).clicked() {
                    self.select(n.id);
                    self.result(session.apply(if solo {
                        Action::SetSolo(i, !n.solo)
                    } else {
                        Action::SetMute(i, !n.mute)
                    }));
                }
            }
            for route in [Route::Main, Route::Copy] {
                let center = self.port(n, route);
                let color = route.color(c);
                let hit = ui.interact(
                    Rect::from_center_size(center, Vec2::splat(32. * z)),
                    id.with(("port", route)),
                    Sense::click_and_drag(),
                );
                let hint = if route == Route::Main {
                    "Sound goes to · drag to a group or Final mix"
                } else {
                    "Send a copy · drag to a group, echo or room"
                };
                hit.widget_info(|| {
                    egui::WidgetInfo::labeled(
                        egui::Role::Button,
                        true,
                        format!("{}: {hint}", n.name),
                    )
                });
                if hit.clicked() || hit.drag_started() {
                    self.select(n.id);
                }
                if hit.drag_started_by(egui::PointerButton::Primary) {
                    self.cable = Some((track, route));
                }
                let focus = hit.hovered() || hit.has_focus() || hit.dragged();
                let size = if focus { 10. } else { 7.5 };
                ui.painter().circle(center, size * z, BG, (2. * z, color));
                if route == Route::Main {
                    ui.painter().circle_filled(center, 3.5 * z, color);
                } else {
                    for d in [vec2(0., 3.), vec2(3., 0.)] {
                        ui.painter()
                            .line_segment([center - d * z, center + d * z], (1.5 * z, color));
                    }
                }
                hit.on_hover_text(hint)
                    .on_hover_cursor(egui::CursorIcon::Crosshair);
            }
        }
    }

    fn drag_cable(&mut self, ui: &mut Ui, session: &mut Session, g: &Graph) {
        let Some((track, route)) = self.cable else {
            return;
        };
        let Some(from) = g.find(Some(track)) else {
            return;
        };
        let Some(pos) = ui.input(|i| i.pointer.latest_pos()) else {
            return;
        };
        let mut path = vec![];
        let source = &g.nodes[from];
        let color = route.color(source.color);
        curve(&mut path, self.port(source, route), pos, self.view.zoom);
        line(ui.painter(), path, route, Stroke::new(3., color));
        if !ui.rect_contains_pointer(self.view.window) {
            return;
        }
        let options = g.eligible(from, route);
        for (i, n) in g.nodes.iter().enumerate().rev() {
            let r = self.view.screen(n.rect).expand(10.);
            if !r.contains(pos) {
                continue;
            }
            ui.painter().rect_stroke(
                r,
                13,
                (2., if options[i].is_ok() { TEAL } else { PINK }),
                StrokeKind::Inside,
            );
            if ui.input(|i| i.pointer.primary_released()) {
                if let Err(reason) = options[i] {
                    self.error = Some(reason.into());
                } else if route.get(&source.patch) != n.id {
                    let mut patch = source.patch.clone();
                    route.set(&mut patch, n.id);
                    self.result(session.set_mix_patch(track, patch));
                }
            }
            break;
        }
    }
}

fn curve(points: &mut Vec<Pos2>, a: Pos2, b: Pos2, z: f32) {
    let control = vec2(((b.x - a.x).abs() * 0.48).max(55. * z), 0.);
    curve_between(points, a, b, control, -control);
}

fn curve_between(points: &mut Vec<Pos2>, a: Pos2, b: Pos2, outgoing: Vec2, incoming: Vec2) {
    for step in 0..=32 {
        let t = step as f32 / 32.;
        let u = 1. - t;
        let q = a.to_vec2() * u.powi(3)
            + (a + outgoing).to_vec2() * (3. * u * u * t)
            + (b + incoming).to_vec2() * (3. * u * t * t)
            + b.to_vec2() * t.powi(3);
        points.push(q.to_pos2());
    }
}

fn line(p: &Painter, points: Vec<Pos2>, kind: Route, stroke: Stroke) {
    match kind {
        Route::Main => {
            p.add(Shape::line(points, stroke));
        }
        Route::Copy => p.extend(Shape::dashed_line(&points, stroke, 8., 5.)),
        Route::Key => p.extend(Shape::dashed_line(&points, stroke, 4., 4.)),
        Route::Space => p.extend(Shape::dotted_line(
            &points,
            stroke.color,
            7.,
            stroke.width * 0.67,
        )),
    }
}
