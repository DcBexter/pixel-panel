//! Drawing on the picture with the mouse.
use crate::lang::{mark, tr};
use crate::ui::{self, with_spoken_name};
use crate::{App, Command};
use eframe::egui::{self, Color32, CursorIcon, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2, pos2, vec2};
use image::{Pixel, Rgba, RgbaImage};
use rayon::prelude::*;
use rust_bausteine::look::{icon, slider};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Brush,
    Line,
    Arrow,
    Rectangle,
    Ellipse,
    Fill,
    Eraser,
    Pick,
}

const TOOLS: &[(Tool, &str, &str)] = &[
    (Tool::Brush, icon::PAINT_BRUSH, mark("Brush")),
    (Tool::Line, icon::LINE_SEGMENT, mark("Line")),
    (Tool::Arrow, icon::ARROW_UP_RIGHT, mark("Arrow")),
    (Tool::Rectangle, icon::RECTANGLE, mark("Rectangle")),
    (Tool::Ellipse, icon::CIRCLE, mark("Ellipse")),
    (Tool::Fill, icon::PAINT_BUCKET, mark("Fill an area")),
    (Tool::Eraser, icon::ERASER, mark("Eraser")),
    (Tool::Pick, icon::EYEDROPPER, mark("Take a colour from the picture")),
];

/// The tool in the hand and what is being drawn with it, in pixels of the picture.
pub struct Paint {
    pub tool: Tool,
    pub color: [u8; 4],
    pub width: f32,
    pub filled: bool,
    points: Vec<Pos2>,
}

impl Default for Paint {
    fn default() -> Self {
        Self { tool: Tool::Brush, color: [230, 30, 30, 255], width: 6.0, filled: false, points: Vec::new() }
    }
}

/// How far a point is from the line between two others.
fn line_distance(point: Pos2, a: Pos2, b: Pos2) -> f32 {
    let (along, to) = (b - a, point - a);
    let part = if along == Vec2::ZERO { 0.0 } else { (to.dot(along) / along.length_sq()).clamp(0.0, 1.0) };
    (to - along * part).length()
}

/// How far a point is from the edge of a rectangle; inside it is less than 0. Straight, so that corners stay sharp.
fn rectangle_distance(point: Pos2, rect: Rect) -> f32 {
    let away = (point - rect.center()).abs() - rect.size() / 2.0;
    away.x.max(away.y)
}

/// The same for the ellipse in a rectangle. Exact at the edge, which is where it counts.
fn ellipse_distance(point: Pos2, rect: Rect) -> f32 {
    let radius = (rect.size() / 2.0).max(Vec2::splat(0.5));
    let from = point - rect.center();
    let (near, steep) = ((from / radius).length(), (from / (radius * radius)).length());
    if steep == 0.0 { -radius.min_elem() } else { near * (near - 1.0) / steep }
}

/// The two short lines of an arrow.
fn arrow_head(from: Pos2, to: Pos2, width: f32) -> [[Pos2; 2]; 2] {
    let back = (from - to).normalized() * (width * 4.0 + 6.0).min((from - to).length());
    [0.5, -0.5].map(|angle| [to, to + egui::emath::Rot2::from_angle(angle) * back])
}

impl Paint {
    /// The lines the tool draws.
    fn lines(&self) -> Vec<[Pos2; 2]> {
        let (Some(&first), Some(&last)) = (self.points.first(), self.points.last()) else { return Vec::new() };
        match self.tool {
            Tool::Brush | Tool::Eraser if self.points.len() > 1 => {
                self.points.windows(2).map(|pair| [pair[0], pair[1]]).collect()
            }
            Tool::Arrow => [&[[first, last]][..], &arrow_head(first, last, self.width)].concat(),
            _ => vec![[first, last]],
        }
    }

    /// Draws what the points say.
    fn draw(&self, img: &mut RgbaImage) {
        let (Some(&first), Some(&last)) = (self.points.first(), self.points.last()) else { return };
        let half = self.width.max(1.0) / 2.0;
        let edge = |distance: f32| if self.filled { distance } else { distance.abs() - half };
        match self.tool {
            Tool::Fill => fill(img, first, self.color),
            Tool::Pick => {}
            Tool::Rectangle | Tool::Ellipse => {
                let rect = Rect::from_two_pos(first, last);
                let away = if self.tool == Tool::Ellipse { ellipse_distance } else { rectangle_distance };
                self.cover(img, &[(rect, &|point| edge(away(point, rect)))]);
            }
            _ => {
                let lines = self.lines();
                let each: Vec<_> = lines.iter().map(|&[a, b]| move |point| line_distance(point, a, b) - half).collect();
                let parts: Vec<Part> =
                    lines.iter().zip(&each).map(|(&[a, b], away)| (Rect::from_two_pos(a, b), away as _)).collect();
                self.cover(img, &parts);
            }
        }
    }

    /// Puts the colour, or nothing for the eraser, where the distance to one of the parts is less than 0. Each pixel
    /// once, so that a clear colour does not get darker where a line crosses itself.
    fn cover(&self, img: &mut RgbaImage, parts: &[Part]) {
        let all = Rect::from_min_size(Pos2::ZERO, vec2(img.width() as f32, img.height() as f32));
        let around = |rect: Rect| {
            let rect = rect.expand(self.width / 2.0 + 2.0).intersect(all);
            Rect::from_min_max(rect.min.floor(), rect.max.ceil())
        };
        let whole = parts.iter().fold(Rect::NOTHING, |whole, part| whole.union(around(part.0)));
        if !whole.is_positive() {
            return;
        }
        let wide = whole.width() as usize;
        let mut mask = vec![0.0_f32; wide * whole.height() as usize];
        for (rect, away) in parts {
            let near = around(*rect);
            if !near.is_positive() {
                continue;
            }
            let columns = (near.left() - whole.left()) as usize..(near.right() - whole.left()) as usize;
            let rows = (near.top() - whole.top()) as usize..(near.bottom() - whole.top()) as usize;
            mask[rows.start * wide..rows.end * wide].par_chunks_mut(wide).enumerate().for_each(|(row, line)| {
                let y = near.top() + row as f32 + 0.5;
                for (column, covered) in columns.clone().zip(&mut line[columns.clone()]) {
                    let point = pos2(whole.left() + column as f32 + 0.5, y);
                    *covered = covered.max((0.5 - away(point)).clamp(0.0, 1.0));
                }
            });
        }
        for (index, covered) in mask.into_iter().enumerate().filter(|entry| entry.1 > 0.0) {
            let at = (whole.left() as u32 + (index % wide) as u32, whole.top() as u32 + (index / wide) as u32);
            let pixel = &mut img[at];
            if self.tool == Tool::Eraser {
                pixel[3] = (pixel[3] as f32 * (1.0 - covered)).round() as u8;
            } else {
                let [r, g, b, a] = self.color;
                pixel.blend(&Rgba([r, g, b, (a as f32 * covered).round() as u8]));
            }
        }
    }

    /// The same on the screen while the button is held.
    fn show(&self, painter: &egui::Painter, to_screen: impl Fn(Pos2) -> Pos2, scale: f32) {
        let (Some(&first), Some(&last)) = (self.points.first(), self.points.last()) else { return };
        let [r, g, b, a] = if self.tool == Tool::Eraser { [255, 255, 255, 200] } else { self.color };
        let color = Color32::from_rgba_unmultiplied(r, g, b, a);
        let stroke = Stroke::new(self.width.max(1.0) * scale, color);
        let rect = Rect::from_two_pos(to_screen(first), to_screen(last));
        match (self.tool, self.filled) {
            (Tool::Fill | Tool::Pick, _) => {}
            (Tool::Rectangle, true) => _ = painter.rect_filled(rect, 0.0, color),
            (Tool::Rectangle, false) => _ = painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Middle),
            (Tool::Ellipse, filled) => {
                let (center, radius) = (rect.center(), rect.size() / 2.0);
                painter.add(if filled {
                    egui::epaint::EllipseShape::filled(center, radius, color)
                } else {
                    egui::epaint::EllipseShape::stroke(center, radius, stroke)
                });
            }
            (Tool::Brush | Tool::Eraser, _) => {
                painter.circle_filled(to_screen(first), stroke.width / 2.0, color);
                painter.add(Shape::line(self.points.iter().map(|point| to_screen(*point)).collect(), stroke));
            }
            _ => self.lines().iter().for_each(|line| _ = painter.line_segment(line.map(&to_screen), stroke)),
        }
    }
}

/// Where something is, and how far a point is from it.
type Part<'a> = (Rect, &'a (dyn Fn(Pos2) -> f32 + Sync));

/// Fills everything of nearly the same colour that hangs together with the pixel at this point.
fn fill(img: &mut RgbaImage, at: Pos2, color: [u8; 4]) {
    const NEAR: u8 = 32;
    let (width, height) = img.dimensions();
    let start = (at.x as u32, at.y as u32);
    let Some(&from) = img.get_pixel_checked(start.0, start.1) else { return };
    let mut seen = vec![false; width as usize * height as usize];
    seen[start.1 as usize * width as usize + start.0 as usize] = true;
    let mut todo = vec![start];
    while let Some((x, y)) = todo.pop() {
        let pixel = &mut img[(x, y)];
        if pixel.0.iter().zip(from.0).any(|(a, b)| a.abs_diff(b) > NEAR) {
            continue;
        }
        pixel.blend(&Rgba(color));
        // marked before it waits, so that no pixel waits more than once
        todo.extend([(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)].into_iter().filter(
            |next| {
                next.0 < width
                    && next.1 < height
                    && !std::mem::replace(&mut seen[next.1 as usize * width as usize + next.0 as usize], true)
            },
        ));
    }
}

impl App {
    pub fn toggle_paint(&mut self) {
        self.paint = if self.paint.is_some() { None } else { Some(Paint::default()) };
        self.selection = None;
        self.playing = false;
        if self.fullscreen {
            self.set_fullscreen(false);
        }
    }

    /// The bar with the tools.
    pub fn paint_bar(&mut self, ui: &mut egui::Ui) {
        let mut close = false;
        let Some(paint) = &mut self.paint else { return };
        ui.horizontal_wrapped(|ui| {
            for (tool, sign, name) in TOOLS {
                let button = egui::Button::selectable(paint.tool == *tool, egui::RichText::new(*sign).size(20.0));
                let response = with_spoken_name(ui.add(button.min_size(vec2(30.0, 28.0))), tr(name));
                if response.on_hover_text(tr(name)).clicked() {
                    paint.tool = *tool;
                }
            }
            ui.separator();
            ui::color_field(ui, tr("Colour"), |ui| ui.color_edit_button_srgba_unmultiplied(&mut paint.color));
            ui.label(tr("Width"));
            let width = egui::Slider::new(&mut paint.width, 1.0..=200.0).logarithmic(true).fixed_decimals(0);
            with_spoken_name(slider(ui, width), tr("Width"));
            ui.add_enabled(
                matches!(paint.tool, Tool::Rectangle | Tool::Ellipse),
                egui::Checkbox::new(&mut paint.filled, tr("Filled")),
            );
            ui.separator();
            close = ui::button(ui, tr("Close"));
        });
        if close {
            self.run(Command::Paint);
        }
    }

    /// The left button draws; true when it does, so that it means nothing else.
    pub fn paint_pointer(&mut self, ui: &egui::Ui, response: &egui::Response) -> bool {
        let Some(mut paint) = self.paint.take() else { return false };
        let (pressed, down, shift, pos) = ui.input(|input| {
            let pointer = &input.pointer;
            (pointer.primary_pressed(), pointer.primary_down(), input.modifiers.shift, pointer.latest_pos())
        });
        if response.hovered() || response.is_pointer_button_down_on() {
            ui.set_cursor_icon(CursorIcon::Crosshair);
        }
        if let Some(point) = pos.map(|pos| self.to_image(pos)) {
            if pressed && response.contains_pointer() && self.job.is_none() {
                self.playing = false;
                paint.points = vec![point];
            } else if down && !paint.points.is_empty() {
                paint.add(point, shift);
            }
        }
        if !down && !paint.points.is_empty() {
            self.finish_drawing(&mut paint);
        }
        self.paint = Some(paint);
        true
    }

    /// The button is up: what was drawn goes into the picture, or the colour of the picture into the hand.
    fn finish_drawing(&mut self, paint: &mut Paint) {
        let index = self.frame.min(self.frames.len() - 1);
        if paint.tool == Tool::Pick {
            let point = paint.points[0];
            // left of the picture is no pixel, and as a number without sign it would be the first one
            if let Some(pixel) = self.frames[index]
                .0
                .get_pixel_checked(point.x as u32, point.y as u32)
                .filter(|_| point.x >= 0.0 && point.y >= 0.0)
            {
                paint.color = pixel.0;
            }
        } else if paint.tool != Tool::Fill || (paint.points[0].x >= 0.0 && paint.points[0].y >= 0.0) {
            let mut frames = self.frames.clone();
            paint.draw(Arc::make_mut(&mut frames[index].0));
            self.set_changed_frames(frames, true);
        }
        paint.points.clear();
    }

    pub fn draw_paint(&self, painter: &egui::Painter) {
        if let Some(paint) = &self.paint {
            paint.show(painter, |point| self.to_screen(point), self.view.zoom / self.ctx.pixels_per_point());
        }
    }
}

impl Paint {
    /// The pointer has moved on; with Shift a rectangle is a square, an ellipse a circle and a line is level.
    fn add(&mut self, point: Pos2, shift: bool) {
        let first = self.points[0];
        let way = point - first;
        match self.tool {
            Tool::Brush | Tool::Eraser => {
                if self.points.last() != Some(&point) {
                    self.points.push(point);
                }
            }
            Tool::Rectangle | Tool::Ellipse if shift => {
                let side = way.x.abs().max(way.y.abs());
                self.points = vec![first, first + vec2(side.copysign(way.x), side.copysign(way.y))];
            }
            Tool::Line | Tool::Arrow if shift => {
                let level = if way.x.abs() > way.y.abs() { vec2(way.x, 0.0) } else { vec2(0.0, way.y) };
                self.points = vec![first, first + level];
            }
            Tool::Fill | Tool::Pick => {}
            _ => self.points = vec![first, point],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WHITE: [u8; 4] = [255; 4];
    const RED: [u8; 4] = [255, 0, 0, 255];

    fn drawn(tool: Tool, filled: bool, color: [u8; 4], points: &[(f32, f32)]) -> RgbaImage {
        let mut img = RgbaImage::from_pixel(100, 60, Rgba(WHITE));
        let points = points.iter().map(|point| pos2(point.0, point.1)).collect();
        Paint { tool, color, width: 6.0, filled, points }.draw(&mut img);
        img
    }

    #[test]
    fn every_tool_draws_where_it_should() {
        let at = |img: &RgbaImage, places: &[(u32, u32)]| places.iter().map(|place| img[*place].0).collect::<Vec<_>>();
        let line = drawn(Tool::Line, false, RED, &[(10.0, 30.0), (90.0, 30.0)]);
        assert_eq!(at(&line, &[(50, 30), (50, 27), (50, 25), (50, 34), (3, 30)]), [RED, RED, WHITE, WHITE, WHITE]);
        let dot = drawn(Tool::Brush, false, RED, &[(20.0, 20.0)]);
        assert_eq!(at(&dot, &[(20, 20), (26, 20)]), [RED, WHITE]);
        let arrow = drawn(Tool::Arrow, false, RED, &[(10.0, 30.0), (90.0, 30.0)]);
        assert_eq!(at(&arrow, &[(50, 30), (70, 20), (70, 40), (20, 20)]), [RED, RED, RED, WHITE]);
        for tool in [Tool::Rectangle, Tool::Ellipse] {
            let points = [(80.0, 50.0), (20.0, 10.0)];
            let (empty, full) = (drawn(tool, false, RED, &points), drawn(tool, true, RED, &points));
            assert_eq!(at(&empty, &[(20, 30), (50, 10), (50, 30), (5, 5)]), [RED, RED, WHITE, WHITE], "{tool:?}");
            assert_eq!(at(&full, &[(50, 30), (22, 30), (16, 30)]), [RED, RED, WHITE], "{tool:?}");
            let corner = if tool == Tool::Rectangle { RED } else { WHITE };
            assert_eq!(at(&full, &[(21, 11)]), [corner]);
        }
        let hole = drawn(Tool::Eraser, false, RED, &[(10.0, 30.0), (90.0, 30.0)]);
        assert_eq!(at(&hole, &[(50, 30), (50, 40)]), [[255, 255, 255, 0], WHITE]);
        // a line over itself is not darker there
        let clear = drawn(Tool::Brush, false, [0, 0, 0, 128], &[(10.0, 30.0), (90.0, 30.0), (10.0, 30.0)]);
        assert_eq!(clear[(50, 30)], clear[(15, 30)]);
        assert!((120..=135).contains(&clear[(50, 30)][0]));
        // far outside of the picture nothing happens
        assert_eq!(drawn(Tool::Line, false, RED, &[(-900.0, -900.0), (-800.0, 900.0)]).as_raw(), &vec![255; 24_000]);
    }

    #[test]
    fn filling_stops_at_a_line() {
        let mut img = drawn(Tool::Rectangle, false, RED, &[(20.0, 10.0), (80.0, 50.0)]);
        fill(&mut img, pos2(50.0, 30.0), [0, 0, 255, 255]);
        assert_eq!(
            [(50, 30), (30, 20), (20, 30), (5, 5)].map(|place| img[place].0),
            [[0, 0, 255, 255], [0, 0, 255, 255], RED, WHITE]
        );
    }
}
