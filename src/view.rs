//! The picture on the canvas: zoom, moving, selection.
//!
//! Only what can be seen, with some space around it, goes to the graphics card, already in the size of the screen.
//! So every picture size works, and moving it costs nothing until the space around is used up.
use crate::conf::{Conf, Fit};
use crate::ops::{self, Filter, Op, Rect as Part};
use crate::{App, Command, Then};
use eframe::egui::{self, Color32, CursorIcon, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The steps of the zoom in percent.
pub const ZOOM_STEPS: &[f32] = &[
    1.0, 2.0, 3.0, 10.0, 14.0, 16.0, 19.0, 21.0, 25.0, 28.0, 33.0, 38.0, 43.0, 50.0, 57.0, 66.0, 76.0, 87.0, 100.0,
    115.0, 132.0, 150.0, 174.0, 200.0, 230.0, 260.0, 300.0, 350.0, 400.0, 450.0, 500.0, 600.0, 700.0, 800.0, 900.0,
    1000.0, 1200.0, 1400.0, 1600.0, 2000.0, 3000.0, 4000.0,
];

pub struct View {
    /// pixels of the screen for one of the picture
    pub zoom: f32,
    /// the point of the picture in the middle
    pub center: Pos2,
    /// follows the size of the window until the person zooms
    pub fit: Option<Fit>,
    /// done once the picture is there
    pub after_shown: Option<Then>,
    texture: Option<Texture>,
    drag: Drag,
    pub area: Rect,
    /// the pixel under the pointer
    pub hover: Option<[u32; 2]>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: Pos2::ZERO,
            fit: Some(Fit::OnlyBig),
            after_shown: None,
            texture: None,
            drag: Drag::None,
            area: Rect::ZERO,
            hover: None,
        }
    }
}

struct Texture {
    handle: egui::TextureHandle,
    /// the part of the picture it shows
    part: Rect,
    zoom: f32,
    image: *const image::RgbaImage,
    preview: Option<Op>,
}

#[derive(Clone, Copy, PartialEq)]
enum Drag {
    None,
    New(Pos2),
    Move(Vec2),
    /// which edges move: left, top, right, bottom
    Edges([bool; 4]),
    Scroll,
}

impl View {
    /// The picture is another one than before.
    pub fn changed(&mut self) {
        self.texture = None;
    }

    pub fn new_picture(&mut self, keep: bool) {
        self.texture = None;
        if !keep {
            // the next frame takes the setting
            self.zoom = 0.0;
        }
        self.center = pos2(f32::MAX, f32::MAX);
    }

    pub fn fit(&mut self, f: Fit) {
        self.fit = Some(f);
    }
}

fn fit_zoom(fit: Fit, size: Vec2, area: Vec2) -> f32 {
    let (x, y) = (area.x / size.x, area.y / size.y);
    match fit {
        Fit::Window => x.min(y),
        Fit::OnlyBig => x.min(y).min(1.0),
        Fit::Width => x,
        Fit::Height => y,
        Fit::Off => 1.0,
    }
    .clamp(0.001, 40.0)
}

/// The next step up or down, or a fixed number of percent.
pub fn next_zoom(zoom: f32, up: bool, step: f32) -> f32 {
    let now = (zoom * 100.0).round();
    let to = if step > 0.0 {
        if up { now + step } else { now - step }
    } else if up {
        ZOOM_STEPS.iter().copied().find(|&s| s > now).unwrap_or(4000.0)
    } else {
        ZOOM_STEPS.iter().rev().copied().find(|&s| s < now).unwrap_or(1.0)
    };
    to.clamp(1.0, 4000.0) / 100.0
}

/// Where the middle may be: the picture never leaves an empty space it could fill.
fn keep_in_range(center: f32, size: f32, seen: f32, middle: bool) -> f32 {
    if size <= seen {
        if middle { size / 2.0 } else { seen / 2.0 }
    } else if center == f32::MAX {
        // a new picture begins at the middle or at the top left
        if middle { size / 2.0 } else { seen / 2.0 }
    } else {
        center.clamp(seen / 2.0, size - seen / 2.0)
    }
}

/// The cursor over the picture, for what a press there would do.
fn cursor_icon(now: Drag) -> CursorIcon {
    match now {
        Drag::Scroll => CursorIcon::Grabbing,
        Drag::Move(_) => CursorIcon::Move,
        Drag::Edges([l, t, rr, b]) => match (l || rr, t || b) {
            (true, true) if (l && t) || (rr && b) => CursorIcon::ResizeNwSe,
            (true, true) => CursorIcon::ResizeNeSw,
            (true, false) => CursorIcon::ResizeHorizontal,
            _ => CursorIcon::ResizeVertical,
        },
        _ => CursorIcon::Default,
    }
}

/// The scroll of the wheel in lines, and whether ctrl is held.
fn wheel_lines(events: Vec<egui::Event>) -> (f32, bool) {
    let mut lines = 0.0;
    let mut ctrl = false;
    for e in events {
        if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e {
            // touchpads send many small steps in points
            lines += if unit == egui::MouseWheelUnit::Point { delta.y / 50.0 } else { delta.y };
            ctrl |= modifiers.ctrl;
        }
    }
    (lines, ctrl)
}

/// Draws the preview on the pixels shown; true when it could not be drawn.
fn preview_failed(op: &Op, sel: Option<Part>, px: &mut image::RgbaImage, part: Rect, zoom: f32) -> bool {
    let k = zoom.min(1.0);
    // the selection inside the part shown
    let inside = sel.map(|[sx, sy, sw, sh]| {
        let s = Rect::from_min_size(pos2(sx as f32, sy as f32), vec2(sw as f32, sh as f32)).intersect(part);
        let at = (s.min - part.min) * k;
        [
            at.x as u32,
            at.y as u32,
            ((s.width().max(0.0) * k) as u32).min(px.width() - at.x as u32),
            ((s.height().max(0.0) * k) as u32).min(px.height() - at.y as u32),
        ]
    });
    inside.is_none_or(|i| i[2] > 0 && i[3] > 0) && op.scaled(k).run(px, inside).is_err()
}

impl App {
    pub fn zoom_to(&mut self, zoom: f32, around: Option<Pos2>) {
        let ppp = self.ctx.pixels_per_point();
        let v = &mut self.view;
        let zoom = zoom.clamp(0.01, 40.0);
        if let Some(p) = around {
            // the point under the pointer stays where it is
            let from = (p - v.area.center()) * ppp;
            v.center += from / v.zoom - from / zoom;
        }
        v.zoom = zoom;
        v.fit = None;
    }

    pub fn zoom_step(&mut self, up: bool, around: Option<Pos2>) {
        self.zoom_to(next_zoom(self.view.zoom, up, self.conf.zoom_step), around);
    }

    fn to_screen(&self, p: Pos2) -> Pos2 {
        self.view.area.center() + (p - self.view.center) * self.view.zoom / self.ctx.pixels_per_point()
    }

    fn to_image(&self, p: Pos2) -> Pos2 {
        self.view.center + (p - self.view.area.center()) * self.ctx.pixels_per_point() / self.view.zoom
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        let area = ui.available_rect_before_wrap();
        let back = if self.fullscreen {
            Color32::BLACK
        } else {
            Color32::from_rgb(self.conf.background[0], self.conf.background[1], self.conf.background[2])
        };
        ui.painter().rect_filled(area, 0.0, back);
        let r = ui.allocate_rect(area, Sense::click_and_drag());
        self.view.area = area;
        let Some(img) = self.image().cloned() else {
            self.empty(ui, area, back);
            if r.double_clicked() {
                self.run(Command::Open);
            }
            return;
        };
        let ppp = self.ctx.pixels_per_point();
        let size = vec2(img.width() as f32, img.height() as f32);
        if self.view.zoom == 0.0 {
            self.view.fit = Some(self.conf.fit);
        }
        if let Some(f) = self.view.fit {
            self.view.zoom = fit_zoom(f, size, area.size() * ppp);
        }
        let seen = area.size() * ppp / self.view.zoom;
        let hold_it = |v: &mut View, seen: Vec2, c: &Conf| {
            v.center = pos2(
                keep_in_range(v.center.x, size.x, seen.x, c.centered),
                keep_in_range(v.center.y, size.y, seen.y, c.centered),
            );
        };
        hold_it(&mut self.view, seen, &self.conf);
        self.pointer(ui, &r, size);
        let seen = area.size() * ppp / self.view.zoom;
        hold_it(&mut self.view, seen, &self.conf);

        let visible = Rect::from_center_size(self.view.center, seen).intersect(Rect::from_min_size(Pos2::ZERO, size));
        self.make_texture(&img, visible, size);
        let painter = ui.painter_at(area);
        if self.conf.checkers {
            let all = Rect::from_min_max(self.to_screen(Pos2::ZERO), self.to_screen(size.to_pos2())).intersect(area);
            checkers(&painter, all);
        }
        if let Some(t) = &self.view.texture {
            let mut to = Rect::from_min_max(self.to_screen(t.part.min), self.to_screen(t.part.max));
            // whole pixels, or a picture at 100 % would be blurred
            let whole = |p: Pos2| (p.to_vec2() * ppp).round() / ppp;
            to = Rect::from_min_size(whole(to.min).to_pos2(), whole(to.size().to_pos2()));
            painter.image(t.handle.id(), to, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        self.draw_selection(&painter);
    }

    fn empty(&mut self, ui: &egui::Ui, area: Rect, back: Color32) {
        let text = match self.failed() {
            Some(e) => e.to_string(),
            None if self.loading() => return,
            None => crate::tr("Drop a picture here, or press O to open one").to_string(),
        };
        let gray = if back.intensity() > 0.5 { Color32::from_gray(70) } else { Color32::from_gray(150) };
        let galley = ui.painter().layout(text, egui::FontId::proportional(15.0), gray, area.width() - 40.0);
        let start = self.failed().is_none();
        let at = area.center() + vec2(0.0, if start { 58.0 } else { 0.0 });
        if start {
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let place = Rect::from_center_size(area.center() - vec2(0.0, 20.0), Vec2::splat(96.0));
            ui.painter().image(self.logo(), place, whole, Color32::WHITE);
        }
        ui.painter().galley(at - galley.size() / 2.0, galley, gray);
    }

    pub fn loading(&self) -> bool {
        self.wanted.is_some()
    }

    fn make_texture(&mut self, img: &Arc<image::RgbaImage>, visible: Rect, size: Vec2) {
        let zoom = self.view.zoom;
        if let Some(t) = &self.view.texture
            && t.image == Arc::as_ptr(img)
            && t.zoom == zoom
            && t.preview == self.preview
            && t.part.expand(0.5).contains_rect(visible)
        {
            return;
        }
        let part = self.texture_part(visible, size);
        let px = self.texture_pixels(img, part);
        let shown = [px.width() as usize, px.height() as usize];
        let picture = egui::ColorImage::from_rgba_unmultiplied(shown, &px);
        let how = if self.conf.smooth { egui::TextureOptions::LINEAR } else { egui::TextureOptions::NEAREST };
        let new = |handle| Texture { handle, part, zoom, image: Arc::as_ptr(img), preview: self.preview.clone() };
        self.view.texture = Some(match self.view.texture.take() {
            Some(mut t) => {
                t.handle.set(picture, how);
                new(t.handle)
            }
            None => new(self.ctx.load_texture("picture", picture, how)),
        });
    }

    /// The part of the picture to make: what is seen, with some space around it, within the size the card takes.
    fn texture_part(&self, visible: Rect, size: Vec2) -> Rect {
        let zoom = self.view.zoom;
        let limit = self.ctx.input(|i| i.max_texture_side) as f32;
        // space for moving, but for a preview only what is seen, because it has to be fast
        let space = if self.preview.is_some() || self.slideshow.is_some() { Vec2::ZERO } else { visible.size() * 0.5 };
        let space = space
            .min((Vec2::splat(limit) / zoom.min(1.0) - visible.size()).max(Vec2::ZERO) / 2.0 - Vec2::splat(2.0))
            .max(Vec2::ZERO);
        let all = Rect::from_min_size(Pos2::ZERO, size);
        let part = visible.expand2(space).intersect(all);
        Rect::from_min_max(part.min.floor(), part.max.ceil()).intersect(all)
    }

    /// The pixels of the part, in the size they are shown in, with the preview drawn on them.
    fn texture_pixels(&mut self, img: &Arc<image::RgbaImage>, part: Rect) -> image::RgbaImage {
        let zoom = self.view.zoom;
        let (x, y) = (part.min.x as f64, part.min.y as f64);
        let (pw, ph) = (part.width().max(1.0), part.height().max(1.0));
        let mut px = if zoom < 1.0 {
            let (w, h) = (((pw * zoom).round() as u32).max(1), ((ph * zoom).round() as u32).max(1));
            let filter = if self.conf.smooth { Filter::Lanczos } else { Filter::Nearest };
            ops::resize_part(img, [x, y, pw as f64, ph as f64], w, h, filter, !crate::img::is_opaque(img))
        } else {
            image::imageops::crop_imm(&**img, x as u32, y as u32, pw as u32, ph as u32).to_image()
        };
        if let Some(op) = &self.preview
            && preview_failed(op, self.selection, &mut px, part, zoom)
        {
            self.preview = None;
        }
        px
    }

    fn pointer(&mut self, ui: &egui::Ui, r: &egui::Response, size: Vec2) {
        let pos = ui.input(|i| i.pointer.latest_pos());
        if ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
            self.pointer_moved = Instant::now();
        }
        self.hide_cursor_when_still(ui);
        self.view.hover = pos.filter(|_| r.contains_pointer()).map(|p| self.to_image(p)).and_then(|p| {
            (p.x >= 0.0 && p.y >= 0.0 && p.x < size.x && p.y < size.y).then_some([p.x as u32, p.y as u32])
        });
        self.wheel(ui, r, pos, size);

        let free = self.dialog.is_none();
        if self.fullscreen || !free {
            // no selection here: clicks browse, and every button moves the picture
            self.browse_pointer(ui, r, free);
            return;
        }
        if r.double_clicked() || r.clicked_by(PointerButton::Middle) {
            self.selection = None;
            self.run(Command::Fullscreen);
            return;
        }
        self.side_buttons(ui, r);
        self.select(ui, r, pos, size);
        r.context_menu(|ui| self.canvas_menu(ui));
    }

    /// In full screen the cursor goes away while the pointer stands still.
    fn hide_cursor_when_still(&self, ui: &egui::Ui) {
        if self.fullscreen && self.dialog.is_none() {
            let still = self.pointer_moved.elapsed();
            if still > Duration::from_secs(2) {
                ui.set_cursor_icon(CursorIcon::None);
            } else {
                self.ctx.request_repaint_after(Duration::from_secs(2) - still + Duration::from_millis(20));
            }
        }
    }

    /// Drags and clicks when no selection can be made: they browse, and every button moves the picture.
    fn browse_pointer(&mut self, ui: &egui::Ui, r: &egui::Response, free: bool) {
        if r.dragged() {
            self.view.center -= r.drag_delta() * ui.pixels_per_point() / self.view.zoom;
        } else if free && r.double_clicked() && self.slideshow.is_none() {
            self.run(Command::Fullscreen);
        } else if free && r.clicked() {
            self.run(Command::Next);
        } else if free && r.secondary_clicked() {
            self.run(Command::Previous);
        }
    }

    /// The mouse buttons on the side go to the previous and the next picture.
    fn side_buttons(&mut self, ui: &egui::Ui, r: &egui::Response) {
        for (b, c) in [(PointerButton::Extra1, Command::Previous), (PointerButton::Extra2, Command::Next)] {
            if r.hovered() && ui.input(|i| i.pointer.button_clicked(b)) {
                self.run(c);
            }
        }
    }

    fn wheel(&mut self, ui: &egui::Ui, r: &egui::Response, pos: Option<Pos2>, size: Vec2) {
        if !r.contains_pointer() {
            return;
        }
        let (delta, pinch, events) = ui.input(|i| (i.smooth_scroll_delta(), i.zoom_delta(), i.events.clone()));
        let (lines, ctrl) = wheel_lines(events);
        if ctrl {
            if lines != 0.0 {
                self.zoom_step(lines > 0.0, pos);
            }
            return;
        }
        if pinch != 1.0 {
            self.zoom_to(self.view.zoom * pinch, pos);
            return;
        }
        let area = self.view.area.size() * ui.pixels_per_point();
        let fits = size.y * self.view.zoom <= area.y + 1.0 && size.x * self.view.zoom <= area.x + 1.0;
        if self.conf.wheel_browses && fits {
            self.wheel_browse(lines);
        } else if delta != Vec2::ZERO {
            self.view.center -= delta * ui.pixels_per_point() / self.view.zoom;
        }
    }

    /// The wheel browses the folder when the picture fits, a step for each line.
    fn wheel_browse(&mut self, lines: f32) {
        if lines.abs() >= 0.5 && self.dialog.is_none() {
            self.run(if lines > 0.0 { Command::Previous } else { Command::Next });
        }
    }

    fn select(&mut self, ui: &egui::Ui, r: &egui::Response, pos: Option<Pos2>, size: Vec2) {
        if let Some(p) = pos.filter(|_| r.hovered() || r.dragged()) {
            let now = if self.view.drag == Drag::None { self.drag_at(p) } else { self.view.drag };
            ui.set_cursor_icon(cursor_icon(now));
        }
        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            self.start_drag(ui, p);
        }
        if r.clicked() {
            self.fit_selection_on_click(ui, pos);
        }
        if r.dragged()
            && let Some(p) = pos.map(|p| self.to_image(p))
        {
            self.drag_selection(ui, r, p, size);
        }
        if r.drag_stopped() {
            self.end_drag();
        }
    }

    /// What a press at this point of the screen grabs: an edge or the inside of the selection, or nothing.
    fn drag_at(&self, p: Pos2) -> Drag {
        let Some([x, y, w, h]) = self.selection else { return Drag::None };
        let s = Rect::from_min_max(
            self.to_screen(pos2(x as f32, y as f32)),
            self.to_screen(pos2((x + w) as f32, (y + h) as f32)),
        );
        if !s.expand(6.0).contains(p) {
            return Drag::None;
        }
        let near = [s.left() - p.x, s.top() - p.y, s.right() - p.x, s.bottom() - p.y].map(|d| d.abs() < 6.0);
        if near.contains(&true) { Drag::Edges(near) } else { Drag::Move(self.to_image(p) - pos2(x as f32, y as f32)) }
    }

    /// A press starts a drag: a new selection, or the part of the selection under the press.
    fn start_drag(&mut self, ui: &egui::Ui, p: Pos2) {
        self.view.drag = if ui.input(|i| i.pointer.primary_down()) {
            match self.drag_at(p) {
                Drag::None => Drag::New(self.to_image(p)),
                d => d,
            }
        } else {
            Drag::Scroll
        };
    }

    /// A click into the selection makes it as large as the window.
    fn fit_selection_on_click(&mut self, ui: &egui::Ui, pos: Option<Pos2>) {
        if let (Some([x, y, w, h]), Some(p)) = (self.selection.take(), pos)
            && Rect::from_min_size(pos2(x as f32, y as f32), vec2(w as f32, h as f32)).contains(self.to_image(p))
        {
            let area = self.view.area.size() * ui.pixels_per_point();
            self.zoom_to(fit_zoom(Fit::Window, vec2(w as f32, h as f32), area), None);
            self.view.center = pos2(x as f32 + w as f32 / 2.0, y as f32 + h as f32 / 2.0);
        }
    }

    /// While something is dragged: the picture scrolls, or the selection is made, moved or resized.
    fn drag_selection(&mut self, ui: &egui::Ui, r: &egui::Response, p: Pos2, size: Vec2) {
        let whole = |a: Pos2, b: Pos2| -> Part {
            let r = Rect::from_two_pos(a, b).intersect(Rect::from_min_size(Pos2::ZERO, size));
            let (x, y) = (r.left().floor(), r.top().floor());
            [x as u32, y as u32, (r.right().ceil() - x).max(1.0) as u32, (r.bottom().ceil() - y).max(1.0) as u32]
        };
        match (self.view.drag, self.selection) {
            (Drag::Scroll, _) => self.view.center -= r.drag_delta() * ui.pixels_per_point() / self.view.zoom,
            (Drag::New(from), _) => {
                let mut to = p;
                if ui.input(|i| i.modifiers.shift) {
                    // a square
                    let d = p - from;
                    let n = d.x.abs().max(d.y.abs());
                    to = from + vec2(n.copysign(d.x), n.copysign(d.y));
                }
                let inside = |a: Pos2| a.clamp(Pos2::ZERO, size.to_pos2());
                self.selection = Some(whole(inside(from), inside(to)));
            }
            (Drag::Move(d), Some([_, _, w, h])) => {
                let to = p - d;
                let x = to.x.round().clamp(0.0, size.x - w as f32) as u32;
                let y = to.y.round().clamp(0.0, size.y - h as f32) as u32;
                self.selection = Some([x, y, w, h]);
            }
            (Drag::Edges(e), Some(sel)) => self.resize_edges(e, sel, p, size),
            _ => {}
        }
    }

    /// The edges that the press grabbed follow the pointer, one pixel at least apart.
    fn resize_edges(&mut self, e: [bool; 4], [x, y, w, h]: Part, p: Pos2, size: Vec2) {
        let mut c = [x as f32, y as f32, (x + w) as f32, (y + h) as f32];
        let to = p.clamp(Pos2::ZERO, size.to_pos2()).round();
        for (i, on) in e.into_iter().enumerate() {
            if on {
                let v = if i % 2 == 0 { to.x } else { to.y };
                c[i] = if i < 2 { v.min(c[i + 2] - 1.0) } else { v.max(c[i - 2] + 1.0) };
            }
        }
        self.selection = Some([c[0] as u32, c[1] as u32, (c[2] - c[0]) as u32, (c[3] - c[1]) as u32]);
    }

    /// A drag ends; a jump of the hand while clicking is no selection.
    fn end_drag(&mut self) {
        self.view.drag = Drag::None;
        if self.selection.is_some_and(|[_, _, w, h]| (w.max(h) as f32) * self.view.zoom < 5.0) {
            self.selection = None;
        }
    }

    fn draw_selection(&self, painter: &egui::Painter) {
        let Some([x, y, w, h]) = self.selection else { return };
        let s = Rect::from_min_max(
            self.to_screen(pos2(x as f32, y as f32)),
            self.to_screen(pos2((x + w) as f32, (y + h) as f32)),
        );
        let shade = Color32::from_black_alpha(110);
        let a = self.view.area;
        for r in [
            Rect::from_min_max(a.min, pos2(a.right(), s.top())),
            Rect::from_min_max(pos2(a.left(), s.bottom()), a.max),
            Rect::from_min_max(pos2(a.left(), s.top()), pos2(s.left(), s.bottom())),
            Rect::from_min_max(pos2(s.right(), s.top()), pos2(a.right(), s.bottom())),
        ] {
            if r.is_positive() {
                painter.rect_filled(r, 0.0, shade);
            }
        }
        painter.rect_stroke(s, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Outside);
        // thirds help to cut photos well
        let line = Stroke::new(0.5, Color32::from_white_alpha(70));
        for i in 1..3 {
            let (fx, fy) = (s.left() + s.width() * i as f32 / 3.0, s.top() + s.height() * i as f32 / 3.0);
            painter.vline(fx, s.y_range(), line);
            painter.hline(s.x_range(), fy, line);
        }
        if s.width() > 40.0 && s.height() > 40.0 {
            for p in [
                s.left_top(),
                s.center_top(),
                s.right_top(),
                s.left_center(),
                s.right_center(),
                s.left_bottom(),
                s.center_bottom(),
                s.right_bottom(),
            ] {
                painter.rect(
                    Rect::from_center_size(p, Vec2::splat(7.0)),
                    1.5,
                    Color32::WHITE,
                    Stroke::new(1.0, Color32::from_gray(60)),
                    StrokeKind::Outside,
                );
            }
        }
    }
}

fn checkers(painter: &egui::Painter, all: Rect) {
    let n = 10.0;
    painter.rect_filled(all, 0.0, Color32::from_gray(205));
    let mut mesh = egui::Mesh::default();
    for row in 0..(all.height() / n).ceil() as i32 {
        for column in (row % 2..(all.width() / n).ceil() as i32).step_by(2) {
            let r =
                Rect::from_min_size(all.min + vec2(column as f32 * n, row as f32 * n), Vec2::splat(n)).intersect(all);
            mesh.add_colored_rect(r, Color32::from_gray(160));
        }
    }
    painter.add(mesh);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_steps() {
        assert_eq!(
            [(1.0, true), (1.0, false), (0.98, true), (0.334, false), (40.0, true), (0.01, false)]
                .map(|(z, u)| next_zoom(z, u, 0.0)),
            [1.15, 0.87, 1.0, 0.28, 40.0, 0.01]
        );
        assert_eq!((next_zoom(1.0, true, 10.0), next_zoom(0.05, false, 10.0)), (1.1, 0.01));
    }

    #[test]
    fn fitting_and_holding() {
        let (s, a) = (vec2(4000.0, 2000.0), vec2(1000.0, 1000.0));
        assert_eq!(
            [Fit::Window, Fit::OnlyBig, Fit::Width, Fit::Height, Fit::Off].map(|f| fit_zoom(f, s, a)),
            [0.25, 0.25, 0.25, 0.5, 1.0]
        );
        assert_eq!(fit_zoom(Fit::OnlyBig, vec2(10.0, 10.0), a), 1.0);
        assert_eq!(
            (
                keep_in_range(-50.0, 100.0, 40.0, true),
                keep_in_range(90.0, 100.0, 40.0, true),
                keep_in_range(9.0, 20.0, 40.0, true)
            ),
            (20.0, 80.0, 10.0)
        );
    }
}
