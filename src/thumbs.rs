//! The overview: folders at the left, small pictures at the right.
use crate::lang::{tf, tr};
use crate::{App, Command, compare_natural, img, ui};
use eframe::egui::{
    self, Align2, Color32, FontId, Key, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use egui_phosphor::regular as icon;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};

type ThumbResult = Result<(image::RgbaImage, (u32, u32)), String>;

/// Textures kept; those farthest from what is seen go first.
const MAX_TEXTURES: usize = 1500;

enum Thumb {
    Ready(egui::TextureHandle, (u32, u32)),
    Bad,
}

/// What the threads work on: always the pictures seen right now, so that scrolling does not pile up work.
#[derive(Default)]
struct Wanted {
    list: Vec<PathBuf>,
    side: u32,
    rotate: bool,
    /// in the hands of a thread
    busy: std::collections::HashSet<PathBuf>,
    stop: bool,
}

struct Workers {
    wanted: Arc<(Mutex<Wanted>, Condvar)>,
    rx: Receiver<(PathBuf, u32, ThumbResult)>,
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.wanted.0.lock().unwrap().stop = true;
        self.wanted.1.notify_all();
    }
}

#[derive(Default)]
pub struct Thumbs {
    pub folder: PathBuf,
    pub files: Vec<PathBuf>,
    picked: BTreeSet<usize>,
    /// the one the arrow keys start from
    cursor: usize,
    /// to be picked when the list is there
    pub wanted: Option<PathBuf>,
    textures: HashMap<PathBuf, Thumb>,
    side: u32,
    workers: Option<Workers>,
    subfolders: HashMap<PathBuf, Vec<PathBuf>>,
    columns: usize,
    reload: bool,
    scroll_to_cursor: bool,
    /// the folder shown comes into sight in the tree
    scroll_to_folder: bool,
    open_requested: bool,
}

fn subfolders(dir: &Path) -> Vec<PathBuf> {
    let mut l: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| !hidden(e))
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    l.sort_by(|a, b| compare_natural(&ui::file_name(a), &ui::file_name(b)));
    l
}

#[cfg(windows)]
fn hidden(e: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    e.metadata().is_ok_and(|m| m.file_attributes() & 6 != 0)
}

#[cfg(not(windows))]
fn hidden(e: &std::fs::DirEntry) -> bool {
    e.file_name().to_string_lossy().starts_with('.')
}

impl Thumbs {
    pub fn open(&mut self, dir: &Path) {
        self.folder = dir.to_path_buf();
        self.wanted = None;
        self.reload = true;
        self.picked.clear();
        self.cursor = 0;
        self.scroll_to_cursor = true;
        self.scroll_to_folder = true;
    }

    pub fn refresh(&mut self) {
        self.wanted = self.files.get(self.cursor).cloned();
        self.reload = true;
        self.subfolders.clear();
    }

    pub fn forget(&mut self, p: &Path) {
        self.textures.remove(p);
    }

    pub fn picked(&self) -> Vec<PathBuf> {
        self.picked.iter().filter_map(|&i| self.files.get(i).cloned()).collect()
    }

    /// Those picked; when it is one at most, the whole folder.
    pub fn picked_or_all(&self) -> Vec<PathBuf> {
        if self.picked.len() > 1 { self.picked() } else { self.files.clone() }
    }

    pub fn status(&self) -> Vec<String> {
        let mut l = vec![tf("Pictures: {}", &[&self.files.len()])];
        if !self.picked.is_empty() {
            l.push(tf("Selected: {}", &[&self.picked.len()]));
        }
        if let (1, Some(p)) = (self.picked.len(), self.picked.first().and_then(|&i| self.files.get(i))) {
            l.push(ui::file_name(p));
            if let Some(Thumb::Ready(_, (w, h))) = self.textures.get(p) {
                l.push(format!("{w} × {h}"));
            }
            l.push(crate::batch::file_size(std::fs::metadata(p).map_or(0, |m| m.len())));
        }
        l
    }

    /// True when the key means something here.
    pub fn key(&mut self, key: Key, m: Modifiers) -> bool {
        let n = self.files.len();
        if m.ctrl && key == Key::A {
            self.picked = (0..n).collect();
            return true;
        }
        if m.ctrl || m.alt || n == 0 {
            return false;
        }
        let (c, row) = (self.cursor, self.columns.max(1));
        let to = match key {
            Key::ArrowLeft => c.saturating_sub(1),
            Key::ArrowRight => c + 1,
            Key::ArrowUp => c.saturating_sub(row),
            Key::ArrowDown => c + row,
            Key::PageUp => c.saturating_sub(row * 4),
            Key::PageDown => c + row * 4,
            Key::Home => 0,
            Key::End => n - 1,
            Key::Enter => {
                self.open_requested = true;
                return true;
            }
            _ => return false,
        }
        .min(n - 1);
        self.pick(to, m.shift, false);
        self.scroll_to_cursor = true;
        true
    }

    fn pick(&mut self, i: usize, range: bool, more: bool) {
        if range {
            let (a, b) = (self.cursor.min(i), self.cursor.max(i));
            self.picked.extend(a..=b);
        } else if more {
            if !self.picked.remove(&i) {
                self.picked.insert(i);
            }
        } else {
            self.picked = BTreeSet::from([i]);
        }
        self.cursor = i;
    }

    fn workers(&mut self, ctx: &egui::Context) -> &Workers {
        self.workers.get_or_insert_with(|| {
            let ((tx, rx), wanted) = (channel(), Arc::<(Mutex<Wanted>, Condvar)>::default());
            for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 12) - 1) {
                let (tx, wanted, ctx) = (tx.clone(), wanted.clone(), ctx.clone());
                std::thread::spawn(move || run_worker(&wanted, &tx, &ctx));
            }
            Workers { wanted, rx }
        })
    }
}

/// Waits for the next picture of the list and takes it; None when the viewer is closed.
fn next_job(wanted: &(Mutex<Wanted>, Condvar)) -> Option<(PathBuf, u32, bool)> {
    let mut w = wanted.0.lock().unwrap();
    loop {
        if w.stop {
            return None;
        }
        if let Some(p) = w.list.pop() {
            w.busy.insert(p.clone());
            return Some((p, w.side, w.rotate));
        }
        w = wanted.1.wait(w).unwrap();
    }
}

/// Makes thumbnails until the viewer is closed or nobody reads the results any more.
fn run_worker(wanted: &(Mutex<Wanted>, Condvar), tx: &Sender<(PathBuf, u32, ThumbResult)>, ctx: &egui::Context) {
    while let Some((p, side, rotate)) = next_job(wanted) {
        let r = std::panic::catch_unwind(|| img::thumbnail(&p, side, rotate)).unwrap_or_else(|_| Err("panic".into()));
        if tx.send((p.clone(), side, r)).is_err() {
            return;
        }
        wanted.0.lock().unwrap().busy.remove(&p);
        ctx.request_repaint();
    }
}

impl App {
    pub fn thumbs_ui(&mut self, ui: &mut egui::Ui) {
        let side = (self.conf.thumb_size * ui.pixels_per_point()).round() as u32;
        if std::mem::take(&mut self.thumbs.reload) {
            self.reload_thumbs();
        }
        if self.thumbs.side != side {
            self.thumbs.side = side;
            self.thumbs.textures.clear();
        }
        let ctx = self.ctx.clone();
        let mut got: Vec<_> = self.thumbs.workers(&ctx).rx.try_iter().collect();
        for (p, s, r) in got.drain(..).filter(|g| g.1 == side) {
            debug_assert_eq!(s, side);
            let t = Self::thumb_from(&ctx, r);
            self.thumbs.textures.insert(p, t);
        }

        let mut to = None;
        self.folder_panel(ui, &mut to);
        egui::CentralPanel::default().show(ui, |ui| {
            self.thumbs_bar(ui, &mut to);
            ui.add_space(2.0);
            self.grid(ui);
        });
        if let Some(d) = to {
            self.thumbs.open(&d);
        }
        if std::mem::take(&mut self.thumbs.open_requested) {
            self.open_picked();
        }
    }

    /// Lists the folder again and picks the wanted picture, or the first one.
    fn reload_thumbs(&mut self) {
        self.thumbs.files = crate::list_folder(&self.thumbs.folder);
        crate::sort(&mut self.thumbs.files, self.conf.sort, self.conf.sort_descending);
        let t = &mut self.thumbs;
        t.picked.clear();
        t.cursor = t.wanted.take().and_then(|w| t.files.iter().position(|f| *f == w)).unwrap_or(0);
        if !t.files.is_empty() {
            t.picked.insert(t.cursor);
        }
    }

    /// The texture of a finished thumbnail, or the mark of a broken one.
    fn thumb_from(ctx: &egui::Context, r: ThumbResult) -> Thumb {
        match r {
            Ok((i, size)) => {
                let c = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
                Thumb::Ready(ctx.load_texture("thumb", c, egui::TextureOptions::LINEAR), size)
            }
            Err(_) => Thumb::Bad,
        }
    }

    /// The tree of the folders at the left.
    fn folder_panel(&mut self, ui: &mut egui::Ui, to: &mut Option<PathBuf>) {
        egui::Panel::left("folders").default_size(240.0).size_range(150.0..=500.0).show(ui, |ui| {
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                for r in crate::sys::root_folders() {
                    self.folder_row(ui, &r, 0, to);
                }
            });
        });
    }

    /// The row above the grid: up, back to the picture, the size of the thumbnails and the folder shown.
    fn thumbs_bar(&mut self, ui: &mut egui::Ui, to: &mut Option<PathBuf>) {
        ui.horizontal(|ui| {
            let up = self.thumbs.folder.parent().map(Path::to_path_buf);
            if ui
                .add_enabled(up.is_some(), egui::Button::new(icon::ARROW_UP))
                .on_hover_text(tr("Folder above"))
                .clicked()
            {
                *to = up;
            }
            if self.doc.is_some() && ui.button(format!("{}  {}", icon::ARROW_LEFT, tr("Back to the picture"))).clicked()
            {
                self.in_thumbs = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let slider = egui::Slider::new(&mut self.conf.thumb_size, 80.0..=320.0).step_by(20.0).show_value(false);
                ui::with_spoken_name(ui.add(slider), tr("Size of the thumbnails"))
                    .on_hover_text(tr("Size of the thumbnails"));
                let path = RichText::new(self.thumbs.folder.display().to_string()).strong();
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(path).truncate())
                });
            });
        });
    }

    fn open_picked(&mut self) {
        let (picked, at) = (self.thumbs.picked(), self.thumbs.cursor);
        if picked.len() > 1 {
            self.save_changes_then(move |app| app.set_list(picked, 0));
        } else if let Some(p) = self.thumbs.files.get(at).cloned() {
            self.save_changes_then(move |app| app.open(&p));
        }
    }

    /// One folder of the tree and, when it is open, those inside.
    fn folder_row(&mut self, ui: &mut egui::Ui, dir: &Path, depth: usize, to: &mut Option<PathBuf>) {
        let id = egui::Id::unique(("folder", dir));
        let here = self.thumbs.folder == dir;
        // open at first: the way to the folder shown
        let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(self.thumbs.folder.starts_with(dir) && !here);
        let line = Self::folder_line(ui, dir, depth, here, id, &mut open, to);
        if here && std::mem::take(&mut self.thumbs.scroll_to_folder) && !ui.clip_rect().contains_rect(line) {
            ui.scroll_to_rect(line, Some(egui::Align::Center));
        }
        if open && depth < 40 {
            let inside = self.thumbs.subfolders.entry(dir.to_path_buf()).or_insert_with(|| subfolders(dir)).clone();
            for d in inside {
                self.folder_row(ui, &d, depth + 1, to);
            }
        }
    }

    /// The line of one folder: its caret, its name, and a double click that opens it too.
    fn folder_line(
        ui: &mut egui::Ui,
        dir: &Path,
        depth: usize,
        here: bool,
        id: egui::Id,
        open: &mut bool,
        to: &mut Option<PathBuf>,
    ) -> Rect {
        let line = ui.horizontal(|ui| {
            ui.add_space(depth as f32 * 14.0);
            ui.spacing_mut().item_spacing.x = 2.0;
            Self::folder_caret(ui, id, open);
            let sign = if depth == 0 { icon::HARD_DRIVE } else { icon::FOLDER };
            let label = ui.selectable_label(here, format!("{sign}  {}", ui::file_name(dir)));
            if label.clicked() {
                *to = Some(dir.to_path_buf());
            }
            if label.double_clicked() {
                ui.data_mut(|d| d.insert_temp(id, !*open));
            }
        });
        line.response.rect
    }

    /// The caret that opens or closes a folder; a click toggles it and remembers it under the id.
    fn folder_caret(ui: &mut egui::Ui, id: egui::Id, open: &mut bool) {
        let sign = if *open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
        if ui.add(egui::Button::new(RichText::new(sign).size(11.0)).frame(false).min_size(vec2(16.0, 20.0))).clicked() {
            *open = !*open;
            ui.data_mut(|d| d.insert_temp(id, *open));
        }
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let n = self.thumbs.files.len();
        if n == 0 {
            ui.centered_and_justified(|ui| ui.weak(tr("There are no pictures in this folder.")));
            return;
        }
        let side = self.conf.thumb_size;
        let cell = vec2(side + 16.0, side + 34.0);
        let columns = ((ui.available_width() - 12.0) / cell.x).floor().max(1.0) as usize;
        self.thumbs.columns = columns;
        let mut missing = Vec::new();
        let mut seen = 0..0;
        let mut open = false;
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let mut area = egui::ScrollArea::vertical().auto_shrink(false).id_salt(&self.thumbs.folder);
        if std::mem::take(&mut self.thumbs.scroll_to_cursor) {
            // the row with the cursor in sight
            let row = (self.thumbs.cursor / columns) as f32 * cell.y;
            let id = ui.make_persistent_id(&self.thumbs.folder);
            let now = egui::scroll_area::State::load(ui.ctx(), id).map_or(0.0, |s| s.clamped_offset().y);
            let height = ui.available_height();
            if row < now || row + cell.y > now + height {
                area = area.vertical_scroll_offset((row - (height - cell.y) / 2.0).max(0.0));
            }
        }
        area.show_rows(ui, cell.y, n.div_ceil(columns), |ui, rows| {
            seen = rows.start * columns..(rows.end * columns).min(n);
            let start = ui.max_rect().left_top();
            for i in seen.clone() {
                let at = start + vec2((i % columns) as f32 * cell.x, (i / columns - rows.start) as f32 * cell.y);
                open |= self.cell(ui, i, Rect::from_min_size(at, cell).shrink(3.0), &mut missing);
            }
            ui.allocate_space(vec2(ui.available_width(), rows.len() as f32 * cell.y));
        });
        // the last one is taken first
        missing.reverse();
        let (s, rotate) = (self.thumbs.side, self.conf.rotate_exif);
        let w = self.thumbs.workers(&self.ctx.clone()).wanted.clone();
        {
            let mut l = w.0.lock().unwrap();
            if !missing.is_empty() || !l.list.is_empty() {
                missing.retain(|p| !l.busy.contains(p));
                (l.list, l.side, l.rotate) = (missing, s, rotate);
                w.1.notify_all();
            }
        }
        if self.thumbs.textures.len() > MAX_TEXTURES {
            let around = seen.start.saturating_sub(MAX_TEXTURES / 4)..seen.end + MAX_TEXTURES / 4;
            let near: std::collections::HashSet<_> = self
                .thumbs
                .files
                .iter()
                .enumerate()
                .filter(|(i, _)| around.contains(i))
                .map(|(_, p)| p.clone())
                .collect();
            self.thumbs.textures.retain(|p, _| near.contains(p));
        }
        if open {
            self.open_picked();
        }
    }

    /// Draws one picture; true when it shall be opened.
    fn cell(&mut self, ui: &mut egui::Ui, i: usize, r: Rect, missing: &mut Vec<PathBuf>) -> bool {
        let path = self.thumbs.files[i].clone();
        let resp = ui.interact(r, egui::Id::unique(("thumb", &path)), Sense::click());
        let v = ui.visuals();
        let picked = self.thumbs.picked.contains(&i);
        let (back, text) = cell_colors(v, picked, resp.hovered());
        ui.painter().rect_filled(r, 6.0, back);
        let room = Rect::from_min_max(r.min + vec2(5.0, 5.0), pos2(r.right() - 5.0, r.bottom() - 23.0));
        match self.thumbs.textures.get(&path) {
            Some(Thumb::Ready(t, _)) => paint_picture(ui, room, t),
            state => {
                paint_placeholder(ui, room, state.is_some());
                if state.is_none() {
                    missing.push(path.clone());
                }
            }
        }
        let mut job = egui::text::LayoutJob::simple_singleline(ui::file_name(&path), FontId::proportional(12.0), text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 8.0);
        let g = ui.fonts_mut(|f| f.layout_job(job));
        ui.painter().galley(pos2(r.center().x - g.size().x / 2.0, r.bottom() - 20.0), g, text);
        if i == self.thumbs.cursor && picked {
            ui.painter().rect_stroke(
                r,
                6.0,
                Stroke::new(1.5, v.selection.stroke.color.gamma_multiply(0.7)),
                StrokeKind::Inside,
            );
        }
        if resp.clicked() {
            let m = ui.input(|i| i.modifiers);
            self.thumbs.pick(i, m.shift, m.command);
        }
        if resp.secondary_clicked() && !picked {
            self.thumbs.pick(i, false, false);
        }
        resp.context_menu(|ui| self.cell_menu(ui));
        resp.double_clicked()
    }

    /// The right click menu of a picture.
    fn cell_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(220.0);
        if ui.button(tr("Open")).clicked() {
            self.thumbs.open_requested = true;
            ui.close();
        }
        for (t, c) in [
            (tr("Slideshow with this list"), Command::SlideshowNow),
            (tr("Convert or rename many …"), Command::Batch),
            (tr("Rename …"), Command::Rename),
            (tr("Move to folder …"), Command::MoveTo),
            (tr("Copy to folder …"), Command::CopyTo),
            (tr("Copy file name"), Command::CopyPath),
            (tr("Show in folder"), Command::ShowInFolder),
            (tr("Delete"), Command::Delete),
        ] {
            if ui.add_enabled(self.allowed(c), egui::Button::new(t)).clicked() {
                ui.close();
                self.run(c);
            }
        }
    }
}

/// Background and text colour of a picture: picked, hovered, or plain.
fn cell_colors(v: &egui::Visuals, picked: bool, hovered: bool) -> (Color32, Color32) {
    if picked {
        (v.selection.bg_fill.gamma_multiply(0.55), v.strong_text_color())
    } else if hovered {
        (v.widgets.hovered.weak_bg_fill, v.text_color())
    } else {
        (Color32::TRANSPARENT, v.text_color())
    }
}

/// Paints a loaded thumbnail into the room, smaller when it does not fit.
fn paint_picture(ui: &egui::Ui, room: Rect, t: &egui::TextureHandle) {
    let s = t.resolution_vec2() / ui.pixels_per_point();
    let s = s * (room.width() / s.x).min(room.height() / s.y).min(1.0);
    let to = Rect::from_center_size(room.center(), s);
    ui.painter().image(t.id(), to, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
}

/// The mark of a picture that is still loading, or broken.
fn paint_placeholder(ui: &egui::Ui, room: Rect, broken: bool) {
    let sign = if broken { icon::IMAGE_BROKEN } else { icon::IMAGE };
    let weak = ui.visuals().weak_text_color();
    ui.painter().text(room.center(), Align2::CENTER_CENTER, sign, FontId::proportional(28.0), weak);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picking() {
        let mut t =
            Thumbs { files: (0..10).map(|i| PathBuf::from(i.to_string())).collect(), columns: 4, ..Default::default() };
        t.key(Key::ArrowRight, Modifiers::NONE);
        t.key(Key::ArrowDown, Modifiers::SHIFT);
        assert_eq!(t.picked.iter().copied().collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        t.pick(3, false, true);
        assert_eq!(t.picked().len(), 4);
        t.key(Key::PageDown, Modifiers::NONE);
        assert_eq!((t.cursor, t.picked_or_all().len()), (9, 10));
        assert!(!t.key(Key::B, Modifiers::NONE));
    }
}
