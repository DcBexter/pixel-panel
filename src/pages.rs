//! The pages of a file one below the other, as a reader for PDF shows them.
//!
//! One page is the picture that everything works on, the others are only drawn beside it. Places are pixels of that
//! page, so they go below zero above it. When another page comes to the middle, it becomes the picture.
use crate::conf::Fit;
use crate::view::{self, BEGIN, Drag, END};
use crate::{App, img};
use eframe::egui::{self, Color32, Pos2, Rect, Vec2, pos2, vec2};
use std::sync::Arc;

/// Between two pages, in points.
const GAP: f32 = 10.0;

/// How far a notch of the wheel goes, in points; browsers do the same.
const NOTCH: f32 = 100.0;

/// How far the pages still have to go, and what is known about them.
#[derive(Default)]
pub struct Pages {
    /// in points, down is positive
    glide: f32,
    /// of the pages loaded so far; the others count as large as the picture
    sizes: std::collections::HashMap<usize, Vec2>,
    /// the pages that are kept, the nearest first
    pub near: Vec<usize>,
    middle: Option<usize>,
    /// a press has chosen the picture, until the pages move on
    chosen: bool,
    /// a press on the pages is not over yet
    pressed: bool,
    /// where the pointer holds the handle of the scroll bar, from its top
    pub bar_held: Option<f32>,
    pub small: crate::page_bar::SmallPages,
}

impl Pages {
    pub fn stop(&mut self) {
        self.glide = 0.0;
    }

    /// The page in the middle, unless a press has chosen another one.
    pub fn in_sight(&self) -> Option<usize> {
        self.middle.filter(|_| !self.chosen)
    }

    /// Another file.
    pub fn forget(&mut self) {
        *self = Self::default();
    }
}

/// How far the wheel moves the pages, in points: what should glide, and what a touchpad has already made smooth.
fn wheel_way(events: &[egui::Event]) -> (f32, f32) {
    let (mut glide, mut direct) = (0.0, 0.0);
    for event in events {
        if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = event {
            match unit {
                // with shift it goes from side to side
                _ if modifiers.shift => {}
                egui::MouseWheelUnit::Point => direct -= delta.y,
                _ => glide -= delta.y * NOTCH,
            }
        }
    }
    (glide, direct)
}

impl App {
    /// Whether the pages are shown one below the other.
    pub fn pages_flow(&self) -> bool {
        self.has_pages() && !self.conf.pages_one_by_one && self.slideshow.is_none()
    }

    pub fn page_size(&self) -> Vec2 {
        self.image().map_or(Vec2::ZERO, |img| vec2(img.width() as f32, img.height() as f32))
    }

    /// What the window shows, in pixels of the picture.
    pub fn seen(&self) -> Vec2 {
        self.view.area.size() * self.ctx.pixels_per_point() / self.view.zoom
    }

    fn gap(&self) -> f32 {
        GAP * self.ctx.pixels_per_point() / self.view.zoom
    }

    /// The places of the pages from the picture to what is seen, and one more on both sides.
    pub fn sheets(&self) -> Vec<(usize, Rect)> {
        let Some(doc) = &self.doc else { return Vec::new() };
        let (size, half, gap) = (self.page_size(), self.seen().y / 2.0, self.gap());
        let (top, bottom) = (self.view.center.y - half, self.view.center.y + half);
        let size_of = |page| self.view.pages.sizes.get(&page).copied().unwrap_or(size);
        let left = |width: f32| if self.conf.centered { (size.x - width) / 2.0 } else { 0.0 };
        let picture = Rect::from_min_size(Pos2::ZERO, size);

        let mut sheets = Vec::new();
        let mut last = picture;
        for page in (0..doc.page).rev() {
            if last.bottom() < top {
                break;
            }
            let size = size_of(page);
            last = Rect::from_min_size(pos2(left(size.x), last.top() - gap - size.y), size);
            sheets.push((page, last));
        }
        sheets.reverse();
        sheets.push((doc.page, picture));
        last = picture;
        for page in doc.page + 1..doc.pages {
            if last.top() > bottom {
                break;
            }
            let size = size_of(page);
            last = Rect::from_min_size(pos2(left(size.x), last.bottom() + gap), size);
            sheets.push((page, last));
        }
        sheets
    }

    /// Keeps the middle between the first and the last page.
    pub fn hold_pages(&mut self) {
        let (size, seen) = (self.page_size(), self.seen());
        let start = size.y.min(seen.y) / 2.0;
        // a new page begins at its top
        self.view.center.y = match self.view.center.y {
            f32::MAX | BEGIN => start,
            END => size.y - start,
            y => y,
        };
        let sheets = self.sheets();
        let pages = self.page_and_count().1;
        let (mut low, mut high) = (f32::MIN, f32::MAX);
        if let Some((0, first)) = sheets.first() {
            low = first.top() + first.height().min(seen.y) / 2.0;
        }
        if let Some((page, last)) = sheets.last()
            && page + 1 == pages
        {
            high = last.bottom() - last.height().min(seen.y) / 2.0;
        }
        if self.page_in_work() {
            let (top, bottom) = self.held_between();
            (low, high) = (low.max(top), high.min(bottom));
        }
        let held = self.view.center.y.max(low).min(high);
        if held != self.view.center.y {
            self.view.center.y = held;
            self.view.pages.stop();
        }
        // from side to side as far as the widest page goes
        let (top, bottom) = (held - seen.y / 2.0, held + seen.y / 2.0);
        let visible = sheets.iter().filter(|(_, sheet)| sheet.bottom() > top && sheet.top() < bottom);
        let widest = visible.fold(size.x, |widest, (_, sheet)| widest.max(sheet.width()));
        let side = if self.conf.centered { (widest - size.x) / 2.0 } else { 0.0 };
        self.view.center.x = view::keep_in_range(self.view.center.x + side, widest, seen.x, self.conf.centered) - side;
    }

    /// Where the middle may be while the picture must stay: a strip of it can be seen.
    fn held_between(&self) -> (f32, f32) {
        let (height, seen) = (self.page_size().y, self.seen().y);
        let away = seen / 2.0 - height.min(seen) / 10.0;
        (-away, height + away)
    }

    /// The picture is changed, or about to be: it must stay the picture, and be seen.
    fn page_in_work(&self) -> bool {
        self.dirty || self.dialog.is_some() || self.preview.is_some() || self.job.is_some()
    }

    /// No other page may become the picture now.
    fn page_is_held(&self) -> bool {
        let pressed = self.view.pages.pressed && self.view.drag == Drag::None;
        pressed || !matches!(self.view.drag, Drag::None | Drag::Scroll) || self.page_in_work() || self.loading()
    }

    /// The wheel over the pages. They glide there in `move_pages`.
    pub fn wheel_pages(&mut self, events: &[egui::Event], sideways: f32) {
        let (glide, direct) = wheel_way(events);
        let way = glide + direct;
        self.view.pages.chosen &= way == 0.0;
        // changes that are not saved keep the page: who goes on is asked
        if way != 0.0 && self.dirty && self.dialog.is_none() {
            let ((top, bottom), y, pixel) = (self.held_between(), self.view.center.y, 1.0 / self.view.zoom);
            if (way > 0.0 && y >= bottom - pixel) || (way < 0.0 && y <= top + pixel) {
                self.view.pages.stop();
                self.turn_page(way > 0.0);
                return;
            }
        }
        // the other way it turns at once
        if glide * self.view.pages.glide < 0.0 {
            self.view.pages.stop();
        }
        self.view.pages.glide += glide;
        self.view.center += vec2(-sideways, direct) * self.ctx.pixels_per_point() / self.view.zoom;
    }

    /// A step of the way the wheel has asked for; the page that comes to the middle becomes the picture.
    pub fn move_pages(&mut self) {
        let glide = self.view.pages.glide;
        if glide != 0.0 {
            let time = self.ctx.input(|input| input.stable_dt).min(0.1);
            let part = if glide.abs() < 0.5 { 1.0 } else { egui::emath::exponential_smooth_factor(0.9, 0.15, time) };
            self.view.pages.glide -= glide * part;
            self.view.center.y += glide * part * self.ctx.pixels_per_point() / self.view.zoom;
            self.ctx.request_repaint();
        }
        self.view.pages.chosen &= self.view.drag != Drag::Scroll;
        self.hold_pages();
        let sheets = self.sheets();
        let (y, gap, half) = (self.view.center.y, self.gap(), self.seen().y / 2.0);
        let Some(&(page, sheet)) = sheets.iter().find(|(_, sheet)| y < sheet.bottom() + gap / 2.0).or(sheets.last())
        else {
            return;
        };
        self.load_pages(&sheets, page);
        // the page with the selection stays as long as it can be seen
        let stays =
            (self.selection.is_some() || self.view.pages.chosen) && y - half < self.page_size().y && y + half > 0.0;
        if !stays && !self.page_is_held() && self.take_page(page, sheet) {
            self.hold_pages();
        }
    }

    /// A press on another page is meant for that one.
    pub fn press_page(&mut self, response: &egui::Response) {
        let (pos, down) = self.ctx.input(|input| {
            (input.pointer.latest_pos().filter(|_| input.pointer.any_pressed()), input.pointer.any_down())
        });
        self.view.pages.pressed &= down;
        let Some(pos) = pos.filter(|_| response.contains_pointer() && !self.fullscreen) else { return };
        self.view.pages.pressed = true;
        if self.page_in_work()
            || self.loading()
            || self.view.zoom == 0.0
            || self.view.center.y.abs() == f32::MAX
            || self.view.center.y.is_infinite()
        {
            return;
        }
        let point = self.to_image(pos);
        if self.drag_at(pos) == Drag::None
            && let Some(&(page, sheet)) = self.sheets().iter().find(|(_, sheet)| sheet.contains(point))
        {
            self.take_page(page, sheet);
            self.view.pages.chosen = true;
        }
    }

    /// Makes another page the picture. Nothing moves on the screen. False when it is not loaded, or shown already.
    fn take_page(&mut self, page: usize, sheet: Rect) -> bool {
        let now = self.page_and_count().0;
        let Some(Ok(doc)) = self.loaded_page(page).filter(|_| page != now) else { return false };
        let (doc, size) = (doc.clone(), self.page_size());
        // what is on the card stays there
        let textures = std::mem::take(&mut self.view.textures);
        self.reset();
        self.view.textures = textures;
        self.browsing_forward = page > now;
        self.frames = doc.frames.clone();
        self.doc = Some(doc);
        self.view.center -= sheet.min.to_vec2();
        // pages of other sizes do not change the zoom on the way
        self.view.fit_size.get_or_insert(size);
        true
    }

    pub fn loaded_page(&self, page: usize) -> Option<&Result<Arc<img::Doc>, String>> {
        let path = &self.doc.as_ref()?.path;
        self.loaded.iter().find(|loaded| loaded.0 == *path && loaded.1 == page).map(|loaded| &loaded.2)
    }

    /// Loads what is seen and what comes next, from the middle on.
    fn load_pages(&mut self, sheets: &[(usize, Rect)], middle: usize) {
        let Some(path) = self.doc.as_ref().map(|doc| doc.path.clone()) else { return };
        for (_, page, result) in self.loaded.iter().filter(|loaded| loaded.0 == path) {
            if let Ok(doc) = result {
                let (width, height) = doc.frames[0].0.dimensions();
                self.view.pages.sizes.insert(*page, vec2(width as f32, height as f32));
            }
        }
        if self.view.pages.middle.replace(middle) != Some(middle) {
            // each page is tried once from here, or some that do not fit together would take turns
            self.prefetched.retain(|target| target.0 != path);
        }
        let y = self.view.center.y;
        let away = |sheet: &Rect| (sheet.top() - y).max(y - sheet.bottom()).max(0.0);
        let mut near: Vec<_> = sheets.iter().map(|(page, sheet)| (*page, away(sheet))).collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        // half of the memory for them
        let bytes = self.image().map_or(1, |img| img.as_raw().len()).max(1);
        near.truncate((crate::MAX_LOADED_BYTES / 2 / bytes).clamp(3, 12));
        self.view.pages.near = near.into_iter().map(|(page, _)| page).collect();
        if self.loading() {
            return;
        }
        for page in self.view.pages.near.clone() {
            let target = (path.clone(), page);
            if self.loading.len() < 3 && self.loaded_page(page).is_none() && !self.prefetched.contains(&target) {
                self.prefetched.push(target.clone());
                self.start_load(target);
            }
        }
    }

    /// Where the middle is between its first and its last place, how far that is, and the part of the file seen.
    pub fn place_in_file(&self) -> (f32, f32, f32) {
        let Some(doc) = &self.doc else { return (0.0, 0.0, 1.0) };
        let (size, gap, seen) = (self.page_size(), self.gap(), self.seen().y);
        let height = |page: usize| {
            if page == doc.page { size.y } else { self.view.pages.sizes.get(&page).map_or(size.y, |size| size.y) }
        };
        let before: f32 = (0..doc.page).map(|page| height(page) + gap).sum();
        let whole = before + (doc.page..doc.pages).map(|page| height(page) + gap).sum::<f32>() - gap;
        let first = height(0).min(seen) / 2.0;
        let last = whole - height(doc.pages - 1).min(seen) / 2.0;
        (before + self.view.center.y - first, last - first, (seen / whole).min(1.0))
    }

    /// Moves the pages at once. Changes that are not saved keep the page: who goes farther is asked.
    pub fn move_in_file(&mut self, way: f32) {
        self.view.pages.stop();
        self.view.pages.chosen = false;
        let (top, bottom) = self.held_between();
        let target = self.view.center.y + way;
        if self.dirty && self.dialog.is_none() && !(top..=bottom).contains(&target) {
            self.turn_page(way > 0.0);
        } else {
            self.view.center.y = target;
        }
        self.ctx.request_repaint();
    }

    /// Draws the pages beside the picture, and the picture.
    pub fn draw_pages(&mut self, painter: &egui::Painter) {
        let current = self.page_and_count().0;
        let window = Rect::from_center_size(self.view.center, self.seen());
        let sheets = self.sheets();
        let near = std::mem::take(&mut self.view.pages.near);
        self.view.textures.retain(|page, _| near.contains(page) || *page == current);
        self.view.pages.near = near;
        // what is seen first, the others are made ready when there is time
        let (seen, hidden): (Vec<_>, Vec<_>) = sheets.into_iter().partition(|(_, sheet)| sheet.intersects(window));
        let mut made = false;
        for (page, sheet) in seen {
            let visible = window.intersect(sheet).translate(-sheet.min.to_vec2());
            // one with each frame, and the picture always
            made |= (!made || page == current) && self.make_page(page, visible);
            self.draw_sheet(painter, page, sheet);
        }
        made = made || hidden.into_iter().any(|(page, sheet)| self.make_hidden_page(page, sheet.size()));
        if made {
            self.ctx.request_repaint();
        }
    }

    /// The picture of a page, or why it cannot be read. None: it is not loaded yet.
    fn page_picture(&self, page: usize) -> Option<Result<Arc<image::RgbaImage>, String>> {
        if page == self.page_and_count().0 {
            return self.image().cloned().map(Ok);
        }
        self.loaded_page(page).map(|result| result.as_ref().map(|doc| doc.frames[0].0.clone()).map_err(Clone::clone))
    }

    /// Makes the texture of a page that is loaded. False: there was nothing to do.
    fn make_page(&mut self, page: usize, visible: Rect) -> bool {
        self.page_picture(page).and_then(Result::ok).is_some_and(|img| self.make_texture(page, &img, visible))
    }

    /// The same for a page out of sight, when it is near and the card takes it as one piece.
    fn make_hidden_page(&mut self, page: usize, size: Vec2) -> bool {
        self.view.pages.near.contains(&page)
            && self.whole_page_fits(size)
            && self.make_page(page, Rect::from_min_size(Pos2::ZERO, size))
    }

    /// Draws one page, or a sheet of paper until it is there.
    fn draw_sheet(&self, painter: &egui::Painter, page: usize, sheet: Rect) {
        let place = Rect::from_min_max(self.to_screen(sheet.min), self.to_screen(sheet.max));
        if self.conf.checkers {
            view::checkers(painter, place.intersect(self.view.area));
        }
        let picture = self.page_picture(page);
        if self.view.textures.contains_key(&page) && matches!(picture, Some(Ok(_))) {
            self.draw_texture(painter, page, sheet.min.to_vec2());
            return;
        }
        // look: a sheet of paper until the page is there
        painter.rect_filled(place, 0.0, Color32::from_gray(245));
        match (picture, &self.doc) {
            (Some(Err(error)), Some(doc)) => {
                let mut job = view::failure_text(&doc.path, &error, Color32::from_gray(80)); // look: on paper
                job.wrap.max_width = (place.width() - 40.0).max(1.0);
                let galley = painter.layout_job(job);
                let corner = place.center() - galley.size() / 2.0;
                // look: on paper
                painter.with_clip_rect(place.intersect(self.view.area)).galley(corner, galley, Color32::BLACK);
            }
            (Some(Ok(_)), _) => self.ctx.request_repaint(),
            _ => {}
        }
    }

    /// Whether the card takes a page as one piece, so that scrolling makes nothing new.
    pub fn whole_page_fits(&self, size: Vec2) -> bool {
        let shown = size * self.view.zoom.min(1.0);
        let limit = self.ctx.input(|input| input.max_texture_side) as f32;
        shown.max_elem() <= limit && shown.x * shown.y <= 16e6
    }

    /// A page that is fitted to the window as a whole comes to its middle.
    pub fn fit_page(&mut self, fit: Fit) {
        if self.pages_flow() && matches!(fit, Fit::Window | Fit::OnlyBig | Fit::Height) {
            self.view.center.y = BEGIN;
            self.view.pages.stop();
        }
    }
}
