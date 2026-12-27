//! What tells where one is in a file with pages: the scroll bar at the right, and the small pages at the left.
use crate::lang::tf;
use crate::thumbs::{cell_colors, paint_picture, paint_sign};
use crate::view::BEGIN;
use crate::{App, img, ops};
use eframe::egui::{self, Align2, FontId, Rect, Sense, Stroke, StrokeKind, Vec2, pos2, vec2};
use rust_bausteine::look::{icon, step};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};

/// The longer side of a small page, in points.
const SIDE: f32 = 240.0;

/// Small pages farther away than this are made again when they are needed.
const KEPT: usize = 200;

/// The handle of the scroll bar stays large enough to be caught, in points.
const HANDLE: f32 = 32.0;

/// A window narrower than this has room for the picture only.
const NARROW: f32 = 400.0;

type Made = (usize, Result<image::RgbaImage, String>);

/// The small pages. A thread makes those that are seen, one after the other, and ends when there are no more.
#[derive(Default)]
pub struct SmallPages {
    /// None: the page cannot be drawn
    textures: HashMap<usize, Option<egui::TextureHandle>>,
    missing: Arc<Mutex<Vec<usize>>>,
    rx: Option<Receiver<Made>>,
    /// height for each point of width, of the page seen first: all get the same room, so that none moves
    shape: Option<f32>,
    /// the page that was brought into sight last
    shown: Option<usize>,
    offset: f32,
    height: f32,
}

impl SmallPages {
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.textures.len()
    }

    fn take_made(&mut self, ctx: &egui::Context) {
        while let Some(rx) = &self.rx {
            match rx.try_recv() {
                Ok((page, made)) => {
                    let texture = made.ok().map(|small| {
                        let size = [small.width() as usize, small.height() as usize];
                        let picture = egui::ColorImage::from_rgba_unmultiplied(size, &small);
                        ctx.load_texture("page", picture, egui::TextureOptions::LINEAR)
                    });
                    self.textures.insert(page, texture);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => self.rx = None,
            }
        }
    }

    /// Makes these, the first one first, and forgets what was wanted before.
    fn want(&mut self, pages: Vec<usize>, path: PathBuf, rotate: bool, ctx: &egui::Context) {
        let start = !pages.is_empty() && self.rx.is_none();
        *self.missing.lock().unwrap_or_else(PoisonError::into_inner) = pages;
        if !start {
            return;
        }
        let (tx, rx) = channel();
        self.rx = Some(rx);
        let (missing, ctx) = (self.missing.clone(), ctx.clone());
        let side = (SIDE * ctx.pixels_per_point()) as u32;
        std::thread::spawn(move || {
            // it holds the file only while there is something to do
            let reader = img::PageReader::new(&path, rotate);
            loop {
                let next = {
                    let mut missing = missing.lock().unwrap_or_else(PoisonError::into_inner);
                    if missing.is_empty() { None } else { Some(missing.remove(0)) }
                };
                let Some(page) = next else { break };
                let made = crate::caught(|| match &reader {
                    Ok(reader) => reader.page(page).map(|(img, _)| ops::shrink(&img, side)),
                    Err(error) => Err(error.clone()),
                });
                // nobody waits for it when another file is open
                if tx.send((page, made.flatten())).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
            drop((reader, tx));
            // what was wanted in the last moment starts another one
            ctx.request_repaint();
        });
    }

    /// Where the list has to be so that the page is seen; None when it is, or was already brought into sight.
    fn bring(&mut self, page: usize, row: f32) -> Option<f32> {
        // before it was drawn once, nobody knows how much is seen
        if self.height == 0.0 || self.shown.replace(page) == Some(page) {
            return None;
        }
        let (top, bottom) = (page as f32 * row, (page + 1) as f32 * row);
        if top < self.offset {
            Some(top)
        } else if bottom > self.offset + self.height {
            Some((bottom - self.height).max(0.0))
        } else {
            None
        }
    }
}

impl App {
    /// The small pages at the left of a file that has several.
    pub fn page_bar(&mut self, ui: &mut egui::Ui) {
        let room = self.ctx.content_rect().width() >= NARROW;
        if !self.conf.page_bar || !self.has_pages() || self.slideshow.is_some() || !room {
            return;
        }
        let frame = egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::same(step::XS as i8));
        egui::Panel::left("pages")
            .frame(frame)
            .default_size(130.0)
            .size_range(90.0..=220.0)
            .show(ui, |ui| self.small_pages(ui));
    }

    fn small_pages(&mut self, ui: &mut egui::Ui) {
        let Some(doc) = self.doc.clone() else { return };
        let (current, size, ctx) = (self.page_in_sight(), self.page_size(), self.ctx.clone());
        let small = &mut self.view.pages.small;
        small.take_made(&ctx);
        let shape = *small.shape.get_or_insert((size.y / size.x.max(1.0)).clamp(0.4, 1.6));
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let bar = ui.spacing().scroll.allocated_width();
        let width = ui.available_width() - bar;
        let row = ((width - 16.0) * shape + 34.0).round();
        let mut area = egui::ScrollArea::vertical().auto_shrink(false).id_salt(&doc.path);
        if let Some(offset) = small.bring(current, row) {
            area = area.vertical_scroll_offset(offset);
        }
        let (mut missing, mut wanted, mut seen) = (Vec::new(), None, 0..0);
        let output = area.show_rows(ui, row, doc.pages, |ui, rows| {
            seen = rows.clone();
            let start = ui.max_rect().left_top();
            for page in rows.clone() {
                let corner = start + vec2(0.0, (page - rows.start) as f32 * row);
                let cell = Rect::from_min_size(corner, vec2(width, row)).shrink(2.0);
                if self.small_page(ui, page, page == current, cell, &mut missing) {
                    wanted = Some(page);
                }
            }
            ui.allocate_space(vec2(width, rows.len() as f32 * row));
        });
        let small = &mut self.view.pages.small;
        (small.offset, small.height) = (output.state.clamped_offset().y, output.inner_rect.height());
        small.textures.retain(|page, _| page + KEPT >= seen.start && *page <= seen.end + KEPT);
        small.want(missing, doc.path.clone(), self.conf.rotate_exif, &ctx);
        if let Some(page) = wanted {
            self.go_to_page(page);
        }
    }

    /// Draws a small page with its number; true when it was clicked.
    fn small_page(&self, ui: &egui::Ui, page: usize, current: bool, cell: Rect, missing: &mut Vec<usize>) -> bool {
        // no stop for Tab: Space goes to the next file, wherever the focus is
        let response = ui.interact(cell, ui.scope_id().with(("page", page)), Sense::CLICK);
        let name = tf("Page {}", &[&(page + 1)]);
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, current, &name));
        let (back, text) = cell_colors(ui.visuals(), current, response.hovered());
        ui.painter().rect_filled(cell, 6.0, back);
        let room = Rect::from_min_max(cell.min + vec2(6.0, 6.0), pos2(cell.right() - 6.0, cell.bottom() - 20.0));
        match self.view.pages.small.textures.get(&page) {
            Some(Some(texture)) => {
                let place = paint_picture(ui, room, texture);
                self.mark_part_seen(ui, page, place);
            }
            Some(None) => paint_sign(ui, room, icon::IMAGE_BROKEN),
            None => {
                paint_sign(ui, room, icon::IMAGE);
                missing.push(page);
            }
        }
        let number = pos2(cell.center().x, cell.bottom() - 10.0);
        ui.painter().text(number, Align2::CENTER_CENTER, page + 1, FontId::proportional(12.0), text);
        response.clicked()
    }

    /// A frame around the part of the page that the window shows, when that is not all of it.
    fn mark_part_seen(&self, ui: &egui::Ui, page: usize, place: Rect) {
        if self.view.zoom == 0.0 || !self.view.center.y.is_finite() || self.view.center.y == f32::MAX {
            return;
        }
        let window = Rect::from_center_size(self.view.center, self.seen());
        let sheets = if self.pages_flow() { self.sheets() } else { Vec::new() };
        let own = (self.page_and_count().0, Rect::from_min_size(egui::Pos2::ZERO, self.page_size()));
        let Some((_, sheet)) = sheets.into_iter().chain([own]).find(|sheet| sheet.0 == page) else { return };
        let part = sheet.intersect(window);
        if !part.is_positive() || part.size().x * part.size().y > 0.98 * sheet.width() * sheet.height() {
            return;
        }
        let scale = place.size() / sheet.size();
        let shown = Rect::from_min_size(place.min + (part.min - sheet.min) * scale, part.size() * scale);
        let color = ui.visuals().selection.bg_fill;
        ui.painter().rect_filled(shown, 0.0, color.gamma_multiply(0.15));
        ui.painter().rect_stroke(shown, 0.0, Stroke::new(1.5, color), StrokeKind::Inside);
    }

    /// The page in the middle, also while it is still loading.
    fn page_in_sight(&self) -> usize {
        let now = self.page_and_count().0;
        if self.pages_flow() { self.view.pages.in_sight().unwrap_or(now) } else { now }
    }

    /// To the top of a page.
    fn go_to_page(&mut self, page: usize) {
        self.view.pages.stop();
        if page == self.page_and_count().0 {
            self.view.center.y = BEGIN;
        } else {
            self.set_page(page);
        }
    }

    /// The bar at the right, for all pages together.
    pub fn scroll_bar(&mut self, ui: &egui::Ui, track: Rect) {
        let response = ui.interact(track, ui.scope_id().with("pages"), Sense::CLICK | Sense::DRAG);
        let (page, pages) = (self.page_in_sight(), self.page_and_count().1);
        let name = tf("Page {}", &[&format!("{}/{pages}", page + 1)]);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ScrollBar, true, &name));
        if response.contains_pointer() {
            let events = ui.input(|input| input.events.clone());
            self.wheel_pages(&events, 0.0);
        }
        let (now, last, part) = self.place_in_file();
        ui.painter().rect_filled(track, 0.0, ui.visuals().extreme_bg_color);
        if last <= 0.0 {
            return;
        }
        let length = (track.height() * part).max(HANDLE).min(track.height());
        let way = (track.height() - length).max(1.0);
        let top = track.top() + way * (now / last).clamp(0.0, 1.0);
        let handle = Rect::from_min_size(pos2(track.left(), top), vec2(track.width(), length));
        let pos = ui.input(|input| input.pointer.latest_pos()).filter(|_| response.is_pointer_button_down_on());
        if let Some(pos) = pos {
            // beside the handle its middle jumps to the pointer
            let held = if handle.contains(pos) { pos.y - handle.top() } else { length / 2.0 };
            let held = *self.view.pages.bar_held.get_or_insert(held);
            let target = ((pos.y - held - track.top()) / way).clamp(0.0, 1.0) * last;
            // a press alone moves nothing
            if (target - now).abs() / last * way > 0.5 {
                self.move_in_file(target - now);
            }
            let text = ui.painter().layout_no_wrap(name, FontId::proportional(13.0), ui.visuals().strong_text_color());
            let middle = handle.center().y.clamp(track.top() + 16.0, (track.bottom() - 16.0).max(track.top() + 16.0));
            let corner = pos2(track.left() - text.size().x - 20.0, middle - text.size().y / 2.0);
            let sign = Rect::from_min_size(corner, text.size()).expand2(vec2(8.0, 4.0));
            ui.painter().rect(sign, 4.0, ui.visuals().window_fill, ui.visuals().window_stroke, StrokeKind::Inside);
            ui.painter().galley(corner, text, ui.visuals().strong_text_color());
        } else {
            self.view.pages.bar_held = None;
        }
        let color = ui.style().interact(&response).fg_stroke.color;
        let strength = if response.hovered() || pos.is_some() { 0.8 } else { 0.5 };
        ui.painter().rect_filled(handle.shrink2(vec2(2.0, 1.0)), 4.0, color.gamma_multiply(strength));
    }
}
