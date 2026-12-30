//! The picture on the canvas: zoom, moving, selection.
//!
//! Only what can be seen, with some space around it, goes to the graphics card, already in the size of the screen.
//! So every picture size works, and moving it costs nothing until the space around is used up.
use crate::conf::{Conf, DoubleClick, Fit, MouseDrag, Wheel};
use crate::img::{NO_FILE, NO_PICTURE, TOO_LARGE};
use crate::ops::{self, Filter, Op, Rect as Part};
use crate::{App, Command, Then};
use eframe::egui::text::LayoutJob;
use eframe::egui::{self, Color32, CursorIcon, PointerButton, Pos2, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use rust_bausteine::look;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Weak};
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
    /// the picture on the card, and the pages beside it
    pub textures: HashMap<usize, Texture>,
    pub drag: Drag,
    pub area: Rect,
    /// the pixel under the pointer
    pub hover: Option<[u32; 2]>,
    /// when the zoom last changed by a step
    zoomed_at: Option<Instant>,
    /// where the wheel begins on the page it turned to: `BEGIN` or `END`
    pub next_page_at: Option<f32>,
    /// how far the wheel went on at the edge of a page, in lines
    past_edge: f32,
    /// the wheel turned the page, and what is left of that scroll must not move the new one
    page_turned: bool,
    /// the page the zoom fits, while others of the file are scrolled to
    pub fit_size: Option<Vec2>,
    pub pages: crate::pages::Pages,
}

/// Heights beyond every picture, which `keep_in_range` brings to its edges.
pub const BEGIN: f32 = f32::NEG_INFINITY;
pub const END: f32 = f32::INFINITY;

/// How long the zoom must be still before the picture is made sharp again.
const ZOOM_SETTLE: Duration = Duration::from_millis(100);

impl Default for View {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: Pos2::ZERO,
            fit: Some(Fit::OnlyBig),
            after_shown: None,
            textures: HashMap::new(),
            drag: Drag::None,
            area: Rect::ZERO,
            hover: None,
            zoomed_at: None,
            next_page_at: None,
            past_edge: 0.0,
            page_turned: false,
            fit_size: None,
            pages: Default::default(),
        }
    }
}

pub struct Texture {
    handle: egui::TextureHandle,
    /// the part of the picture it shows
    part: Rect,
    zoom: f32,
    image: Weak<image::RgbaImage>,
    preview: Option<Op>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Drag {
    None,
    New(Pos2),
    Move(Vec2),
    /// which edges move: left, top, right, bottom
    Edges([bool; 4]),
    Scroll,
}

/// What the wheel and the fingers on a touchpad did since the last frame.
struct WheelTurn {
    /// up is positive
    lines: f32,
    ctrl: bool,
    shift: bool,
    /// in points, a little with every frame
    delta: Vec2,
    /// 1 without one
    pinch: f32,
    scrolling: bool,
    events: Vec<egui::Event>,
}

impl WheelTurn {
    fn read(input: &egui::InputState) -> Self {
        let (events, scrolling) = (input.events.clone(), input.is_scrolling());
        let (lines, ctrl) = wheel_lines(events.clone());
        Self {
            lines,
            ctrl,
            shift: input.modifiers.shift,
            delta: if ctrl { vec2(0.0, lines * 50.0) } else { input.smooth_scroll_delta() },
            // egui makes a pinch of the wheel with ctrl, for some frames
            pinch: if scrolling { 1.0 } else { input.zoom_delta() },
            scrolling,
            events,
        }
    }
}

/// What a turn of the wheel is there for.
enum WheelMeaning {
    ZoomStep,
    Pinch,
    /// the pages one below the other
    Pages,
    /// one page at a time
    ThroughPages,
    /// a page from side to side
    Sideways,
    /// another file
    Browse,
    Move,
    Nothing,
}

impl View {
    /// Adds up how far the wheel goes on at the edge of a page. True: far enough for the next one.
    fn goes_past_edge(&mut self, lines: f32, height: f32, area: f32) -> bool {
        let half = area / self.zoom / 2.0;
        let left = if lines < 0.0 { height - self.center.y - half } else { self.center.y - half };
        // touchpads send many small steps, a page turns only after a whole one
        let before = if self.past_edge * lines < 0.0 { 0.0 } else { self.past_edge };
        let past = if left * self.zoom > 1.0 { 0.0 } else { before + lines };
        let is_enough = past.abs() > 0.99;
        self.past_edge = if is_enough { 0.0 } else { past };
        is_enough
    }

    /// The picture is another one than before.
    pub fn changed(&mut self) {
        self.textures.clear();
    }

    /// With a height the next page begins there, and stays where it is from side to side.
    pub fn new_picture(&mut self, keep: bool, height: Option<f32>) {
        self.textures.clear();
        self.fit_size = None;
        self.pages.stop();
        if !keep {
            // the next frame takes the setting
            self.zoom = 0.0;
        }
        self.center = height.map_or(pos2(f32::MAX, f32::MAX), |height| pos2(self.center.x, height));
        self.past_edge = 0.0;
    }

    pub fn fit(&mut self, fit: Fit) {
        self.fit = Some(fit);
        self.fit_size = None;
    }
}

fn fit_zoom(fit: Fit, size: Vec2, area: Vec2) -> f32 {
    let (width_ratio, height_ratio) = (area.x / size.x, area.y / size.y);
    match fit {
        Fit::Window => width_ratio.min(height_ratio),
        Fit::OnlyBig => width_ratio.min(height_ratio).min(1.0),
        Fit::Width => width_ratio,
        Fit::Height => height_ratio,
        Fit::Off => 1.0,
    }
    .clamp(0.001, 40.0)
}

/// The next step up or down, or a fixed number of percent.
pub fn next_zoom(zoom: f32, up: bool, step: f32) -> f32 {
    let now = (zoom * 100.0).round();
    let target = if step > 0.0 {
        if up { now + step } else { now - step }
    } else if up {
        ZOOM_STEPS.iter().copied().find(|&candidate| candidate > now).unwrap_or(4000.0)
    } else {
        ZOOM_STEPS.iter().rev().copied().find(|&candidate| candidate < now).unwrap_or(1.0)
    };
    target.clamp(1.0, 4000.0) / 100.0
}

/// Where the middle may be: the picture never leaves an empty space it could fill.
pub fn keep_in_range(center: f32, size: f32, seen: f32, middle: bool) -> f32 {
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
        Drag::Edges([left, top, right, bottom]) => match (left || right, top || bottom) {
            (true, true) if (left && top) || (right && bottom) => CursorIcon::ResizeNwSe,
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
    for event in events {
        if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event {
            // touchpads send many small steps in points
            lines += if unit == egui::MouseWheelUnit::Point { delta.y / 50.0 } else { delta.y };
            ctrl |= modifiers.ctrl;
        }
    }
    (lines, ctrl)
}

/// Draws the preview on the pixels shown; true when it could not be drawn.
fn preview_failed(op: &Op, selection: Option<Part>, pixels: &mut image::RgbaImage, part: Rect, zoom: f32) -> bool {
    let scale = zoom.min(1.0);
    // the selection inside the part shown
    let inside = selection.map(|[selection_x, selection_y, width, height]| {
        let selected =
            Rect::from_min_size(pos2(selection_x as f32, selection_y as f32), vec2(width as f32, height as f32))
                .intersect(part);
        let offset = (selected.min - part.min) * scale;
        [
            offset.x as u32,
            offset.y as u32,
            ((selected.width().max(0.0) * scale) as u32).min(pixels.width() - offset.x as u32),
            ((selected.height().max(0.0) * scale) as u32).min(pixels.height() - offset.y as u32),
        ]
    });
    inside.is_none_or(|shown| shown[2] > 0 && shown[3] > 0) && op.scaled(scale).run(pixels, inside).is_err()
}

impl App {
    pub fn zoom_to(&mut self, zoom: f32, around: Option<Pos2>) {
        let pixels_per_point = self.ctx.pixels_per_point();
        let view = &mut self.view;
        let zoom = zoom.clamp(0.01, 40.0);
        if let Some(point) = around {
            // the point under the pointer stays where it is
            let from = (point - view.area.center()) * pixels_per_point;
            view.center += from / view.zoom - from / zoom;
        }
        if zoom != view.zoom {
            view.zoomed_at = Some(Instant::now());
        }
        view.zoom = zoom;
        view.fit = None;
    }

    pub fn zoom_step(&mut self, up: bool, around: Option<Pos2>) {
        self.zoom_to(next_zoom(self.view.zoom, up, self.conf.zoom_step), around);
    }

    pub fn to_screen(&self, point: Pos2) -> Pos2 {
        self.view.area.center() + (point - self.view.center) * self.view.zoom / self.ctx.pixels_per_point()
    }

    pub fn to_image(&self, point: Pos2) -> Pos2 {
        self.view.center + (point - self.view.area.center()) * self.ctx.pixels_per_point() / self.view.zoom
    }

    pub fn canvas(&mut self, ui: &mut egui::Ui) {
        let mut area = ui.available_rect_before_wrap();
        let [r, g, b] = if self.fullscreen { [0; 3] } else { self.conf.background };
        let back = Color32::from_rgb(r, g, b);
        ui.painter().rect_filled(area, 0.0, back);
        if self.player.is_some() {
            self.media_canvas(ui, area, text_on(back));
            return;
        }
        // the bar at the right is no place for the picture
        let track = (self.pages_flow() && !self.fullscreen).then(|| {
            let left = area.right() - (ui.spacing().scroll.bar_width + 2.0).max(12.0);
            let track = Rect::from_min_max(pos2(left, area.top()), area.max);
            area.max.x = left;
            track
        });
        // no stop for Tab: its keys work wherever the focus is
        let response = ui.allocate_rect(area, Sense::CLICK | Sense::DRAG);
        self.view.area = area;
        if self.pages_flow() {
            self.press_page(&response);
        }
        let Some(img) = self.image().cloned() else {
            self.empty(ui, area, back);
            if response.double_clicked() {
                self.run(Command::Open);
            }
            return;
        };
        let name = self.doc.as_ref().map_or(String::new(), |doc| crate::ui::file_name(&doc.path));
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
        let pixels_per_point = self.ctx.pixels_per_point();
        let size = vec2(img.width() as f32, img.height() as f32);
        if self.view.zoom == 0.0 {
            self.view.fit = Some(self.conf.fit);
        }
        if let Some(fit) = self.view.fit {
            self.view.zoom = fit_zoom(fit, self.view.fit_size.unwrap_or(size), area.size() * pixels_per_point);
        }
        if self.pages_flow() {
            self.hold_pages();
            self.pointer(ui, &response, size);
            // a command of the mouse may have closed the file
            if self.pages_flow() {
                self.move_pages();
                let painter = ui.painter_at(area);
                self.draw_pages(&painter);
                self.draw_selection(&painter);
                self.draw_paint(&painter);
                if let Some(track) = track {
                    self.scroll_bar(ui, track);
                }
            }
            return;
        }
        let seen = area.size() * pixels_per_point / self.view.zoom;
        let hold_it = |view: &mut View, seen: Vec2, conf: &Conf| {
            view.center = pos2(
                keep_in_range(view.center.x, size.x, seen.x, conf.centered),
                keep_in_range(view.center.y, size.y, seen.y, conf.centered),
            );
        };
        hold_it(&mut self.view, seen, &self.conf);
        self.pointer(ui, &response, size);
        let seen = area.size() * pixels_per_point / self.view.zoom;
        hold_it(&mut self.view, seen, &self.conf);

        let visible = Rect::from_center_size(self.view.center, seen).intersect(Rect::from_min_size(Pos2::ZERO, size));
        let page = self.doc.as_ref().map_or(0, |doc| doc.page);
        self.make_texture(page, &img, visible);
        let painter = ui.painter_at(area);
        if self.conf.checkers {
            let all = Rect::from_min_max(self.to_screen(Pos2::ZERO), self.to_screen(size.to_pos2())).intersect(area);
            checkers(&painter, all);
        }
        self.draw_texture(&painter, page, Vec2::ZERO);
        self.draw_selection(&painter);
        self.draw_paint(&painter);
    }

    /// Draws what is on the card of a page that begins at this place of the picture.
    pub fn draw_texture(&self, painter: &egui::Painter, page: usize, begin: Vec2) {
        let Some(texture) = self.view.textures.get(&page) else { return };
        let pixels_per_point = self.ctx.pixels_per_point();
        let part = texture.part.translate(begin);
        let mut on_screen = Rect::from_min_max(self.to_screen(part.min), self.to_screen(part.max));
        // whole pixels, or a picture at 100 % would be blurred
        let whole = |point: Pos2| (point.to_vec2() * pixels_per_point).round() / pixels_per_point;
        on_screen = Rect::from_min_size(whole(on_screen.min).to_pos2(), whole(on_screen.size().to_pos2()));
        // look: white leaves the picture as it is
        painter.image(
            texture.handle.id(),
            on_screen,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    fn empty(&mut self, ui: &mut egui::Ui, area: Rect, back: Color32) {
        let gray = text_on(back);
        let mut job = match self.failed() {
            Some((path, error)) => failure_text(path, error, gray),
            None if self.loading() => {
                // a quick load gets no sign, it would only flicker
                if self.slow_load().is_some() {
                    ui.put(Rect::from_center_size(area.center(), Vec2::splat(32.0)), egui::Spinner::new().color(gray));
                }
                return;
            }
            None => {
                let key = self.conf.keys.text(crate::Command::Open).unwrap_or(crate::tr("Open …").into());
                let text = crate::lang::tf("Drop a picture here, or press {} to open one", &[&key]);
                LayoutJob::single_section(text, text_format(15.0, gray))
            }
        };
        job.wrap.max_width = area.width() - 40.0;
        let galley = ui.painter().layout_job(job);
        // a low window has room for the text only
        let start = self.failed().is_none() && area.height() > 180.0;
        let text_center = area.center() + vec2(0.0, if start { 58.0 } else { 0.0 });
        if start {
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let place = Rect::from_center_size(area.center() - vec2(0.0, 20.0), Vec2::splat(96.0));
            ui.painter().image(self.logo(), place, whole, Color32::WHITE);
        }
        let below = text_center.y + galley.size().y / 2.0 + 16.0;
        ui.put(Rect::from_center_size(text_center, galley.size()), egui::Label::new(galley).selectable(false));
        self.media_offers(ui, pos2(area.center().x, below), gray);
    }

    pub fn loading(&self) -> bool {
        self.wanted.is_some()
    }

    /// Brings the part seen to the card, unless it is there. True when that was work.
    pub fn make_texture(&mut self, page: usize, img: &Arc<image::RgbaImage>, visible: Rect) -> bool {
        let zoom = self.view.zoom;
        // the preview is of the picture, not of the pages beside it
        let is_picture = self.doc.as_ref().is_none_or(|doc| doc.page == page);
        let preview = self.preview.clone().filter(|_| is_picture);
        if let Some(texture) = self.view.textures.get(&page)
            && texture.image.as_ptr() == Arc::as_ptr(img)
            && texture.preview == preview
            && texture.part.expand(0.5).contains_rect(visible)
        {
            if texture.zoom == zoom {
                return false;
            }
            // still zooming: the card scales the old picture until the zoom rests, so no resize per step
            if let Some(since) = self.view.zoomed_at
                && self.screenshot.is_none()
                && since.elapsed() < ZOOM_SETTLE
            {
                self.ctx.request_repaint_after(ZOOM_SETTLE - since.elapsed());
                return false;
            }
        }
        let part = self.texture_part(visible, vec2(img.width() as f32, img.height() as f32));
        let pixels = self.texture_pixels(img, part, is_picture);
        // it may have been given up
        let preview = self.preview.clone().filter(|_| is_picture);
        let shown = [pixels.width() as usize, pixels.height() as usize];
        let picture = egui::ColorImage::from_rgba_unmultiplied(shown, &pixels);
        let options = if self.conf.smooth { egui::TextureOptions::LINEAR } else { egui::TextureOptions::NEAREST };
        let handle = match self.view.textures.remove(&page) {
            Some(mut texture) => {
                texture.handle.set(picture, options);
                texture.handle
            }
            None => self.ctx.load_texture("picture", picture, options),
        };
        self.view.textures.insert(page, Texture { handle, part, zoom, image: Arc::downgrade(img), preview });
        true
    }

    /// The part of the picture to make: what is seen, with some space around it, within the size the card takes.
    fn texture_part(&self, visible: Rect, size: Vec2) -> Rect {
        let zoom = self.view.zoom;
        let limit = self.ctx.input(|input| input.max_texture_side) as f32;
        let flows = self.pages_flow();
        if flows && self.preview.is_none() && self.whole_page_fits(size) {
            return Rect::from_min_size(Pos2::ZERO, size);
        }
        // a page that scrolls in shows only a strip at first
        let around = if flows { self.view.area.size() * self.ctx.pixels_per_point() / zoom } else { visible.size() };
        // space for moving, but for a preview only what is seen, because it has to be fast
        let space = if self.preview.is_some() || self.slideshow.is_some() { Vec2::ZERO } else { around * 0.5 };
        let space = space
            .min((Vec2::splat(limit) / zoom.min(1.0) - visible.size()).max(Vec2::ZERO) / 2.0 - Vec2::splat(2.0))
            .max(Vec2::ZERO);
        let all = Rect::from_min_size(Pos2::ZERO, size);
        let part = visible.expand2(space).intersect(all);
        Rect::from_min_max(part.min.floor(), part.max.ceil()).intersect(all)
    }

    /// The pixels of the part, in the size they are shown in, with the preview drawn on them.
    fn texture_pixels(&mut self, img: &Arc<image::RgbaImage>, part: Rect, with_preview: bool) -> image::RgbaImage {
        let zoom = self.view.zoom;
        let (x, y) = (part.min.x as f64, part.min.y as f64);
        let (part_width, part_height) = (part.width().max(1.0), part.height().max(1.0));
        let mut pixels = if zoom < 1.0 {
            let (width, height) =
                (((part_width * zoom).round() as u32).max(1), ((part_height * zoom).round() as u32).max(1));
            let filter = if self.conf.smooth { Filter::Lanczos } else { Filter::Nearest };
            ops::resize_part(
                img,
                [x, y, part_width as f64, part_height as f64],
                width,
                height,
                filter,
                !crate::img::is_opaque(img),
            )
        } else {
            image::imageops::crop_imm(&**img, x as u32, y as u32, part_width as u32, part_height as u32).to_image()
        };
        if with_preview
            && let Some(op) = &self.preview
            && preview_failed(op, self.selection, &mut pixels, part, zoom)
        {
            self.preview = None;
        }
        pixels
    }

    fn pointer(&mut self, ui: &egui::Ui, response: &egui::Response, size: Vec2) {
        let pos = ui.input(|input| input.pointer.latest_pos());
        if ui.input(|input| input.pointer.delta() != Vec2::ZERO) {
            self.pointer_moved = Instant::now();
        }
        self.hide_cursor_when_still(ui);
        self.view.hover =
            pos.filter(|_| response.contains_pointer()).map(|point| self.to_image(point)).and_then(|point| {
                (point.x >= 0.0 && point.y >= 0.0 && point.x < size.x && point.y < size.y)
                    .then_some([point.x as u32, point.y as u32])
            });
        self.wheel(ui, response, pos, size);

        let free = self.dialog.is_none();
        if free && !self.fullscreen && self.paint_pointer(ui, response) {
            if response.dragged_by(PointerButton::Secondary) || response.dragged_by(PointerButton::Middle) {
                self.view.center -= response.drag_delta() * ui.pixels_per_point() / self.view.zoom;
            }
            return;
        }
        if self.fullscreen || !free {
            // no selection here: clicks browse, and every button moves the picture
            self.browse_pointer(ui, response, free);
            return;
        }
        let command = if response.clicked_by(PointerButton::Middle) {
            Some(Command::Fullscreen)
        } else {
            self.double_click(response)
        };
        if let Some(command) = command {
            self.selection = None;
            self.run(command);
            return;
        }
        self.side_buttons(ui, response);
        self.select(ui, response, pos, size);
        look::context_menu(response, |ui| self.canvas_menu(ui));
    }

    /// What a double click asks for, when there was one.
    pub fn double_click(&self, response: &egui::Response) -> Option<Command> {
        let command = match self.conf.mouse.double_click {
            DoubleClick::Fullscreen => Command::Fullscreen,
            DoubleClick::Original => Command::Original,
            DoubleClick::FitWindow => Command::Fit(Fit::Window),
            DoubleClick::Thumbs => Command::Thumbs,
            DoubleClick::Nothing => return None,
        };
        response.double_clicked().then_some(command)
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
    fn browse_pointer(&mut self, ui: &egui::Ui, response: &egui::Response, free: bool) {
        if response.dragged() {
            self.view.center -= response.drag_delta() * ui.pixels_per_point() / self.view.zoom;
        } else if free
            && self.slideshow.is_none()
            && let Some(command) = self.double_click(response)
        {
            self.run(command);
        } else if free && response.clicked() {
            self.run(Command::Next);
        } else if free && response.secondary_clicked() {
            self.run(Command::Previous);
        }
    }

    /// The mouse buttons on the side go to the previous and the next picture.
    fn side_buttons(&mut self, ui: &egui::Ui, response: &egui::Response) {
        for (button, command) in [(PointerButton::Extra1, Command::Previous), (PointerButton::Extra2, Command::Next)] {
            if response.hovered() && ui.input(|input| input.pointer.button_clicked(button)) {
                self.run(command);
            }
        }
    }

    fn wheel(&mut self, ui: &egui::Ui, response: &egui::Response, pos: Option<Pos2>, size: Vec2) {
        if !response.contains_pointer() {
            return;
        }
        let turn = ui.input(WheelTurn::read);
        let area = self.view.area.size() * ui.pixels_per_point();
        let way = turn.delta * ui.pixels_per_point() / self.view.zoom;
        match self.meaning_of(&turn, size, area) {
            WheelMeaning::ZoomStep => self.zoom_step(turn.lines > 0.0, pos),
            WheelMeaning::Pinch => self.zoom_to(self.view.zoom * turn.pinch, pos),
            WheelMeaning::Pages => self.wheel_pages(&turn.events, if turn.ctrl { 0.0 } else { turn.delta.x }),
            WheelMeaning::ThroughPages => self.wheel_through_pages(turn.lines, way, turn.scrolling, size.y, area.y),
            WheelMeaning::Sideways => self.wheel_through_pages(0.0, way, turn.scrolling, size.y, area.y),
            WheelMeaning::Browse => self.wheel_browse(turn.lines),
            WheelMeaning::Move => self.view.center -= way,
            WheelMeaning::Nothing => {}
        }
    }

    /// What the person wants with it, by the settings and by what is shown. `size` is that of the picture, `area` that
    /// of the window in pixels of the screen.
    fn meaning_of(&self, turn: &WheelTurn, size: Vec2, area: Vec2) -> WheelMeaning {
        let has_pages = self.has_pages();
        let wheel = match (turn.ctrl, self.conf.wheel(), self.conf.mouse.ctrl_wheel) {
            // when both would zoom, ctrl is free to go through the pages
            (true, Wheel::Zoom, Wheel::Zoom) if has_pages => Wheel::Browse,
            (true, _, with_ctrl) => with_ctrl,
            (false, without, _) => without,
        };
        if wheel == Wheel::Zoom && turn.lines != 0.0 {
            return WheelMeaning::ZoomStep;
        }
        // without lines it may be a pinch
        if turn.pinch != 1.0 && !(wheel == Wheel::Zoom && turn.ctrl) {
            return WheelMeaning::Pinch;
        }
        let shown = size * self.view.zoom;
        let (wider, higher) = (shown.x > area.x + 1.0, shown.y > area.y + 1.0);
        match wheel {
            Wheel::Zoom => WheelMeaning::Nothing,
            _ if self.pages_flow() => WheelMeaning::Pages,
            Wheel::Browse if has_pages && turn.shift && wider => WheelMeaning::Sideways,
            Wheel::Browse if has_pages => WheelMeaning::ThroughPages,
            Wheel::Browse if !wider && !higher => WheelMeaning::Browse,
            _ if turn.delta == Vec2::ZERO => WheelMeaning::Nothing,
            _ => WheelMeaning::Move,
        }
    }

    /// The wheel moves the page, and at its edge turns to the next one. It stops at the last page.
    fn wheel_through_pages(&mut self, lines: f32, way: Vec2, scrolling: bool, height: f32, area: f32) {
        if self.view.page_turned {
            if self.wanted.is_some() || (scrolling && lines == 0.0) {
                return;
            }
            self.view.page_turned = false;
        }
        if lines != 0.0 && self.dialog.is_none() && self.view.goes_past_edge(lines, height, area) {
            self.view.page_turned = self.turn_page(lines < 0.0);
        }
        if !self.view.page_turned {
            self.view.center -= way;
        }
    }

    /// To the top of the next page or the bottom of the previous one, so that reading goes on. False at the last.
    pub fn turn_page(&mut self, down: bool) -> bool {
        let page = self.page_and_count().0;
        let (target, height) = if down { (Some(page + 1), BEGIN) } else { (page.checked_sub(1), END) };
        target.is_some_and(|target| self.set_page_at(target, Some(height)))
    }

    /// Over a video the wheel can only browse.
    pub fn media_wheel(&mut self, ui: &egui::Ui, response: &egui::Response) {
        if response.contains_pointer() {
            let (lines, ctrl) = wheel_lines(ui.input(|input| input.events.clone()));
            if Wheel::Browse == if ctrl { self.conf.mouse.ctrl_wheel } else { self.conf.wheel() } {
                self.wheel_browse(lines);
            }
            if ui.input(|input| input.pointer.delta() != Vec2::ZERO) {
                self.pointer_moved = Instant::now();
            }
            self.hide_cursor_when_still(ui);
        }
    }

    /// The wheel browses the folder when the picture fits, a step for each line.
    fn wheel_browse(&mut self, lines: f32) {
        if lines.abs() >= 0.5 && self.dialog.is_none() {
            self.run(if lines > 0.0 { Command::Previous } else { Command::Next });
        }
    }

    fn select(&mut self, ui: &egui::Ui, response: &egui::Response, pos: Option<Pos2>, size: Vec2) {
        let mouse = self.conf.mouse;
        if (mouse.left_drag == MouseDrag::Select || mouse.right_drag == MouseDrag::Select)
            && let Some(point) = pos.filter(|_| response.hovered() || response.dragged())
        {
            let now = if self.view.drag == Drag::None { self.drag_at(point) } else { self.view.drag };
            ui.set_cursor_icon(cursor_icon(now));
        }
        if response.drag_started()
            && let Some(point) = ui.input(|input| input.pointer.press_origin())
        {
            self.start_drag(ui, point);
        }
        if response.clicked() {
            self.fit_selection_on_click(ui, pos);
        }
        if response.dragged()
            && let Some(point) = pos.map(|point| self.to_image(point))
        {
            self.drag_selection(ui, response, point, size);
        }
        if response.drag_stopped() {
            self.end_drag();
        }
    }

    /// What a press at this point of the screen grabs: an edge or the inside of the selection, or nothing.
    pub fn drag_at(&self, point: Pos2) -> Drag {
        let Some([x, y, width, height]) = self.selection else { return Drag::None };
        let selection_rect = Rect::from_min_max(
            self.to_screen(pos2(x as f32, y as f32)),
            self.to_screen(pos2((x + width) as f32, (y + height) as f32)),
        );
        if !selection_rect.expand(6.0).contains(point) {
            return Drag::None;
        }
        let near = [
            selection_rect.left() - point.x,
            selection_rect.top() - point.y,
            selection_rect.right() - point.x,
            selection_rect.bottom() - point.y,
        ]
        .map(|distance| distance.abs() < 6.0);
        if near.contains(&true) {
            Drag::Edges(near)
        } else {
            Drag::Move(self.to_image(point) - pos2(x as f32, y as f32))
        }
    }

    /// A press starts a drag: a new selection, or the part of the selection under the press.
    fn start_drag(&mut self, ui: &egui::Ui, point: Pos2) {
        let mouse = self.conf.mouse;
        let selects = ui.input(|input| {
            (mouse.left_drag == MouseDrag::Select && input.pointer.primary_down())
                || (mouse.right_drag == MouseDrag::Select && input.pointer.secondary_down())
        });
        self.view.drag = if selects {
            match self.drag_at(point) {
                Drag::None => Drag::New(self.to_image(point)),
                drag => drag,
            }
        } else {
            Drag::Scroll
        };
    }

    /// A click takes the selection away; one into it makes it as large as the window before, if the person wants that.
    fn fit_selection_on_click(&mut self, ui: &egui::Ui, pos: Option<Pos2>) {
        if let (Some([x, y, width, height]), Some(point)) = (self.selection.take(), pos)
            && self.conf.mouse.click_fits_selection
            && Rect::from_min_size(pos2(x as f32, y as f32), vec2(width as f32, height as f32))
                .contains(self.to_image(point))
        {
            let area = self.view.area.size() * ui.pixels_per_point();
            self.zoom_to(fit_zoom(Fit::Window, vec2(width as f32, height as f32), area), None);
            self.view.center = pos2(x as f32 + width as f32 / 2.0, y as f32 + height as f32 / 2.0);
        }
    }

    /// While something is dragged: the picture scrolls, or the selection is made, moved or resized.
    fn drag_selection(&mut self, ui: &egui::Ui, response: &egui::Response, point: Pos2, size: Vec2) {
        let whole = |first: Pos2, second: Pos2| -> Part {
            let rect = Rect::from_two_pos(first, second).intersect(Rect::from_min_size(Pos2::ZERO, size));
            let (x, y) = (rect.left().floor(), rect.top().floor());
            [x as u32, y as u32, (rect.right().ceil() - x).max(1.0) as u32, (rect.bottom().ceil() - y).max(1.0) as u32]
        };
        match (self.view.drag, self.selection) {
            (Drag::Scroll, _) => self.view.center -= response.drag_delta() * ui.pixels_per_point() / self.view.zoom,
            (Drag::New(from), _) => {
                let mut target = point;
                if ui.input(|input| input.modifiers.shift) {
                    // a square
                    let drag_vector = point - from;
                    let side = drag_vector.x.abs().max(drag_vector.y.abs());
                    target = from + vec2(side.copysign(drag_vector.x), side.copysign(drag_vector.y));
                }
                let inside = |corner: Pos2| corner.clamp(Pos2::ZERO, size.to_pos2());
                self.selection = Some(whole(inside(from), inside(target)));
            }
            (Drag::Move(offset), Some([_, _, width, height])) => {
                let target = point - offset;
                let x = target.x.round().clamp(0.0, size.x - width as f32) as u32;
                let y = target.y.round().clamp(0.0, size.y - height as f32) as u32;
                self.selection = Some([x, y, width, height]);
            }
            (Drag::Edges(edges), Some(selection)) => self.resize_edges(edges, selection, point, size),
            _ => {}
        }
    }

    /// The edges that the press grabbed follow the pointer, one pixel at least apart.
    fn resize_edges(&mut self, edges: [bool; 4], [x, y, width, height]: Part, point: Pos2, size: Vec2) {
        let mut bounds = [x as f32, y as f32, (x + width) as f32, (y + height) as f32];
        let target = point.clamp(Pos2::ZERO, size.to_pos2()).round();
        for (index, on) in edges.into_iter().enumerate() {
            if on {
                let coordinate = if index % 2 == 0 { target.x } else { target.y };
                bounds[index] = if index < 2 {
                    coordinate.min(bounds[index + 2] - 1.0)
                } else {
                    coordinate.max(bounds[index - 2] + 1.0)
                };
            }
        }
        self.selection =
            Some([bounds[0] as u32, bounds[1] as u32, (bounds[2] - bounds[0]) as u32, (bounds[3] - bounds[1]) as u32]);
    }

    /// A drag ends; a jump of the hand while clicking is no selection.
    fn end_drag(&mut self) {
        self.view.drag = Drag::None;
        if self.selection.is_some_and(|[_, _, width, height]| (width.max(height) as f32) * self.view.zoom < 5.0) {
            self.selection = None;
        }
    }

    fn draw_selection(&self, painter: &egui::Painter) {
        let Some([x, y, width, height]) = self.selection else { return };
        let selection_rect = Rect::from_min_max(
            self.to_screen(pos2(x as f32, y as f32)),
            self.to_screen(pos2((x + width) as f32, (y + height) as f32)),
        );
        // look: on the picture
        let shade = Color32::from_black_alpha(110);
        let area = self.view.area;
        for band in [
            Rect::from_min_max(area.min, pos2(area.right(), selection_rect.top())),
            Rect::from_min_max(pos2(area.left(), selection_rect.bottom()), area.max),
            Rect::from_min_max(
                pos2(area.left(), selection_rect.top()),
                pos2(selection_rect.left(), selection_rect.bottom()),
            ),
            Rect::from_min_max(
                pos2(selection_rect.right(), selection_rect.top()),
                pos2(area.right(), selection_rect.bottom()),
            ),
        ] {
            if band.is_positive() {
                painter.rect_filled(band, 0.0, shade);
            }
        }
        // look: on the picture
        painter.rect_stroke(selection_rect, 0.0, Stroke::new(1.0, Color32::WHITE), StrokeKind::Outside);
        // thirds help to cut photos well
        // look: on the picture
        let line = Stroke::new(0.5, Color32::from_white_alpha(70));
        for i in 1..3 {
            let (grid_x, grid_y) = (
                selection_rect.left() + selection_rect.width() * i as f32 / 3.0,
                selection_rect.top() + selection_rect.height() * i as f32 / 3.0,
            );
            painter.vline(grid_x, selection_rect.y_range(), line);
            painter.hline(selection_rect.x_range(), grid_y, line);
        }
        if selection_rect.width() > 40.0 && selection_rect.height() > 40.0 {
            for corner in [
                selection_rect.left_top(),
                selection_rect.center_top(),
                selection_rect.right_top(),
                selection_rect.left_center(),
                selection_rect.right_center(),
                selection_rect.left_bottom(),
                selection_rect.center_bottom(),
                selection_rect.right_bottom(),
            ] {
                // look: on the picture
                painter.rect(
                    Rect::from_center_size(corner, Vec2::splat(7.0)),
                    1.5,
                    Color32::WHITE,
                    Stroke::new(1.0, Color32::from_gray(60)),
                    StrokeKind::Outside,
                );
            }
        }
    }
}

/// The colour for text on the ground the person has chosen for pictures: as quiet as it can be read well (WCAG: 4.5).
fn text_on(back: Color32) -> Color32 {
    let light = |color: Color32| {
        let [r, g, b, _] = egui::Rgba::from(color).to_array();
        0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
    };
    let contrast = |color: &Color32| {
        let (a, b) = (light(*color), light(back));
        a.max(b) / a.min(b)
    };
    // look: black or white is always enough
    let colors = [150, 70, 255, 0].map(Color32::from_gray);
    colors.into_iter().find(|color| contrast(color) >= 4.5).unwrap_or(Color32::BLACK) // look: see above
}

fn text_format(size: f32, color: Color32) -> egui::TextFormat {
    egui::TextFormat::simple(egui::FontId::proportional(size), color)
}

/// What the window says about a file that cannot be shown.
pub fn failure_text(path: &Path, error: &str, color: Color32) -> LayoutJob {
    // these say already what is the matter
    let known = [NO_FILE, TOO_LARGE].map(crate::tr);
    let told = known.into_iter().find_map(|words| Some((words, error.strip_prefix(words)?)));
    if told.is_none() && crate::media::is_media(path) {
        return LayoutJob::single_section(format!("{}\n{error}", path.display()), text_format(15.0, color));
    }
    // what happened first; the words of the library about it stay small below
    let (text, details) = told.unwrap_or((crate::tr(NO_PICTURE), error));
    let mut job = LayoutJob::single_section(format!("{text}\n"), text_format(15.0, color));
    let below = format!("{}\n{}", path.display(), details.trim_start());
    job.append(below.trim_end(), 0.0, text_format(12.0, color));
    job
}

pub fn checkers(painter: &egui::Painter, all: Rect) {
    let cell_size = 10.0;
    // look: the squares behind transparent parts
    painter.rect_filled(all, 0.0, Color32::from_gray(205));
    let mut mesh = egui::Mesh::default();
    for row in 0..(all.height() / cell_size).ceil() as i32 {
        for column in (row % 2..(all.width() / cell_size).ceil() as i32).step_by(2) {
            let cell = Rect::from_min_size(
                all.min + vec2(column as f32 * cell_size, row as f32 * cell_size),
                Vec2::splat(cell_size),
            )
            .intersect(all);
            // look: the squares behind transparent parts
            mesh.add_colored_rect(cell, Color32::from_gray(160));
        }
    }
    painter.add(mesh);
}

#[cfg(test)]
impl View {
    /// The zoom the picture on the card was made for.
    pub fn texture_zoom(&self) -> Option<f32> {
        self.textures.values().next().map(|texture| texture.zoom)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pinch_zooms_whatever_the_wheel_does() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = App::new(&egui::Context::default(), Default::default(), Default::default(), tx, rx);
        let size = Vec2::splat(100.0);
        let mut meaning = |wheel, ctrl, lines| {
            app.conf.set_wheel(wheel);
            app.conf.mouse.ctrl_wheel = wheel;
            let turn = WheelTurn {
                lines,
                ctrl,
                shift: false,
                delta: Vec2::ZERO,
                pinch: 1.5,
                scrolling: false,
                events: Vec::new(),
            };
            app.meaning_of(&turn, size, size)
        };
        for wheel in [Wheel::Browse, Wheel::Zoom, Wheel::Move] {
            assert!(matches!(meaning(wheel, false, 0.0), WheelMeaning::Pinch), "{wheel:?}");
        }
        assert!(matches!(meaning(Wheel::Move, true, 0.0), WheelMeaning::Pinch));
        // the wheel with ctrl zooms by steps only, and egui makes a pinch of it too
        assert!(matches!(meaning(Wheel::Zoom, true, 1.0), WheelMeaning::ZoomStep));
        assert!(matches!(meaning(Wheel::Zoom, true, 0.0), WheelMeaning::Nothing));
    }

    #[test]
    fn text_can_be_read_on_every_background() {
        for gray in 0..=255 {
            let back = Color32::from_gray(gray);
            let light = |color: Color32| egui::Rgba::from(color).r() + 0.05;
            let (a, b) = (light(text_on(back)), light(back));
            assert!(a.max(b) / a.min(b) >= 4.5, "{gray}");
        }
    }

    #[test]
    fn only_a_picture_gets_the_words_about_a_picture() {
        let sizes = |job: &LayoutJob| job.sections.iter().map(|part| part.format.font_id.size).collect::<Vec<_>>();
        let film = failure_text(Path::new("a.mp4"), "no player", Color32::GRAY);
        assert_eq!((film.text.as_str(), sizes(&film)), ("a.mp4\nno player", vec![15.0]));
        let picture = failure_text(Path::new("a.png"), "bad header", Color32::GRAY);
        assert!(picture.text.len() > 40 && picture.text.ends_with("\na.png\nbad header"));
        assert_eq!(sizes(&picture), [15.0, 12.0]);
    }

    #[test]
    fn a_picture_that_is_too_large_is_not_called_damaged() {
        let _language = crate::tests::LANGUAGE.lock();
        let error = format!("{} (Memory limit exceeded)", crate::img::TOO_LARGE);
        let told = failure_text(Path::new("a.png"), &error, Color32::GRAY);
        assert_eq!(told.text, format!("{}\na.png\n(Memory limit exceeded)", crate::img::TOO_LARGE));
        assert_eq!(told.sections.iter().map(|part| part.format.font_id.size).collect::<Vec<_>>(), [15.0, 12.0]);
    }

    #[test]
    fn zoom_steps() {
        assert_eq!(
            [(1.0, true), (1.0, false), (0.98, true), (0.334, false), (40.0, true), (0.01, false)]
                .map(|(zoom, up)| next_zoom(zoom, up, 0.0)),
            [1.15, 0.87, 1.0, 0.28, 40.0, 0.01]
        );
        assert_eq!((next_zoom(1.0, true, 10.0), next_zoom(0.05, false, 10.0)), (1.1, 0.01));
    }

    #[test]
    fn fitting_and_holding() {
        let (size, area) = (vec2(4000.0, 2000.0), vec2(1000.0, 1000.0));
        assert_eq!(
            [Fit::Window, Fit::OnlyBig, Fit::Width, Fit::Height, Fit::Off].map(|fit| fit_zoom(fit, size, area)),
            [0.25, 0.25, 0.25, 0.5, 1.0]
        );
        assert_eq!(fit_zoom(Fit::OnlyBig, vec2(10.0, 10.0), area), 1.0);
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
