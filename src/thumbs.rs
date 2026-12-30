//! The overview: folders at the left, small pictures at the right.
use crate::lang::{tf, tr};
use crate::{App, Command, compare_natural, img, ui};
use eframe::egui::{
    self, Align2, Color32, FontId, Key, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use rust_bausteine::look::{self, icon, slider, step};
use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

type ThumbResult = Result<(image::RgbaImage, (u32, u32)), String>;

/// Textures kept; those farthest from what is seen go first.
const MAX_TEXTURES: usize = 1500;
/// The memory the textures may take; a big thumbnail on a big screen takes much of it.
const MAX_TEXTURE_BYTES: usize = 512 << 20;

/// Most folders are read in this time: waiting for them is quicker than a frame without pictures.
const SHORT_WAIT: Duration = Duration::from_millis(30);

enum Thumb {
    Ready(egui::TextureHandle, (u32, u32)),
    Bad,
}

fn texture_bytes(thumb: &Thumb) -> usize {
    match thumb {
        Thumb::Ready(texture, _) => texture.resolution().iter().product::<usize>() * 4,
        Thumb::Bad => 0,
    }
}

/// What the threads work on: always the pictures seen right now, so that scrolling does not pile up work.
#[derive(Default)]
struct Wanted {
    list: Vec<PathBuf>,
    side: u32,
    rotate: bool,
    /// in the hands of a thread, or finished and not taken in yet
    busy: HashSet<PathBuf>,
    stop: bool,
}

/// The picture, the side it was made for, and what came out.
type Finished = (PathBuf, u32, ThumbResult);

struct Workers {
    wanted: Arc<(Mutex<Wanted>, Condvar)>,
    rx: Receiver<Finished>,
}

impl Workers {
    /// Only what is taken in here can be wanted again: what is finished a moment later would be made twice.
    fn take_finished(&self) -> Vec<Finished> {
        let finished: Vec<_> = self.rx.try_iter().collect();
        let mut wanted = self.wanted.0.lock().unwrap();
        for (path, ..) in &finished {
            wanted.busy.remove(path);
        }
        finished
    }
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
    subfolders: HashMap<PathBuf, Subfolders>,
    columns: usize,
    reload: bool,
    /// the folder listing on its way
    listing: Option<Receiver<crate::Listing>>,
    /// why the folder cannot be read
    unreadable: Option<String>,
    /// the size of the one file the status bar tells about, looked up once and not with every frame
    told_size: RefCell<Option<(PathBuf, u64)>>,
    scroll_to_cursor: bool,
    /// the folder shown comes into sight in the tree
    scroll_to_folder: bool,
    open_requested: bool,
}

/// The folders inside one of the tree, read on a thread: a network folder takes long.
#[derive(Default)]
struct Subfolders {
    /// true: the system hides it
    list: Vec<(PathBuf, bool)>,
    /// to be read again; the list from before stays in sight meanwhile
    old: bool,
    coming: Option<Receiver<Vec<(PathBuf, bool)>>>,
}

/// How a line of the tree came out the last time it was drawn.
#[derive(Clone, Copy)]
struct FolderLine {
    scale: f32,
    size: Vec2,
    widgets: [egui::Id; 2],
}

/// The folders in this one, and whether the system hides them.
fn subfolders(dir: &Path) -> Vec<(PathBuf, bool)> {
    let mut folders: Vec<(PathBuf, bool)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        // the listing knows the type already; only a link has to be looked at
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir() || kind.is_symlink() && entry.path().is_dir()))
        .map(|entry| (entry.path(), hidden(&entry)))
        .collect();
    folders.sort_by(|(a, _), (b, _)| compare_natural(&ui::file_name(a), &ui::file_name(b)));
    folders
}

#[cfg(windows)]
fn hidden(entry: &std::fs::DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt;
    entry.metadata().is_ok_and(|metadata| metadata.file_attributes() & 6 != 0)
}

#[cfg(not(windows))]
fn hidden(entry: &std::fs::DirEntry) -> bool {
    entry.file_name().to_string_lossy().starts_with('.')
}

impl Thumbs {
    pub fn open(&mut self, dir: &Path) {
        self.folder = dir.to_path_buf();
        self.wanted = None;
        self.reload = true;
        // the list of the folder before is not the one of this folder
        self.files.clear();
        self.unreadable = None;
        self.picked.clear();
        self.cursor = 0;
        self.scroll_to_cursor = true;
        self.scroll_to_folder = true;
    }

    pub fn refresh(&mut self) {
        self.reload = true;
        self.subfolders.values_mut().for_each(|inside| inside.old = true);
    }

    /// The folders to show in this one: a hidden one only on the way to the folder that is open.
    fn subfolders(&mut self, ctx: &egui::Context, dir: &Path) -> Vec<PathBuf> {
        let mut wait = Duration::ZERO;
        let inside = self.subfolders.entry(dir.to_path_buf()).or_insert_with(|| {
            wait = SHORT_WAIT;
            Subfolders { old: true, ..Default::default() }
        });
        if std::mem::take(&mut inside.old) {
            let dir = dir.to_path_buf();
            inside.coming = Some(crate::in_back(ctx, move || subfolders(&dir)));
        }
        if let Some(list) = inside.coming.as_ref().and_then(|rx| rx.recv_timeout(wait).ok()) {
            (inside.list, inside.coming) = (list, None);
        }
        let shown = inside.list.iter().filter(|(folder, hidden)| !hidden || self.folder.starts_with(folder));
        shown.map(|(folder, _)| folder.clone()).collect()
    }

    /// Files are gone or have another name: seen at once, before the folder is listed again.
    pub fn files_changed(&mut self, gone: &[PathBuf], renamed: &[(PathBuf, PathBuf)]) {
        for (old_path, new_path) in renamed {
            self.files.iter_mut().filter(|file| *file == old_path).for_each(|file| *file = new_path.clone());
        }
        let gone: HashSet<&PathBuf> = gone.iter().collect();
        let left = self.files.iter().filter(|file| !gone.contains(file)).cloned().collect();
        self.set_files(left);
        self.refresh();
    }

    /// Another list; what is picked stays picked.
    fn set_files(&mut self, files: Vec<PathBuf>) {
        let picked = self.picked();
        let places: HashMap<&PathBuf, usize> = files.iter().enumerate().map(|(index, file)| (file, index)).collect();
        self.picked = picked.iter().filter_map(|file| places.get(file).copied()).collect();
        // a deleted picture leaves its place to the next one
        let next = self.files.iter().skip(self.cursor);
        let place = self.wanted.iter().chain(next).find_map(|file| places.get(file).copied());
        self.cursor = place.unwrap_or(self.cursor.min(files.len().saturating_sub(1)));
        if self.picked.is_empty() && !files.is_empty() {
            self.picked.insert(self.cursor);
        }
        self.files = files;
        self.told_size.take();
    }

    /// Takes in the folder listing once the background has read it, which may take a moment.
    fn take_listing(&mut self, wait: Duration) {
        match self.listing.as_ref().map(|rx| rx.recv_timeout(wait)) {
            Some(Ok(listing)) => {
                self.unreadable = listing.as_ref().err().cloned();
                self.set_files(listing.unwrap_or_default());
                (self.wanted, self.listing) = (None, None);
            }
            // the thread is gone
            Some(Err(RecvTimeoutError::Disconnected)) => self.listing = None,
            _ => {}
        }
    }

    /// The folder is still being listed.
    pub fn loading(&self) -> bool {
        self.reload || self.listing.is_some()
    }

    /// Keeps the textures within their limits. The nearest to what is seen stay, up to three quarters of the limits, so
    /// that not every new one brings the next round; what is seen always does.
    fn drop_far_textures(&mut self, seen: &Range<usize>) {
        let bytes: usize = self.textures.values().map(texture_bytes).sum();
        if self.textures.len() <= MAX_TEXTURES && bytes <= MAX_TEXTURE_BYTES {
            return;
        }
        let distance =
            |index: usize| if index < seen.start { seen.start - index } else { index.saturating_sub(seen.end) };
        let places = self.files.iter().enumerate().filter(|(_, file)| self.textures.contains_key(*file));
        let mut order: Vec<(usize, &PathBuf)> = places.map(|(index, file)| (distance(index), file)).collect();
        order.sort_by_key(|(distance, _)| *distance);
        let (mut kept, mut size) = (0, 0);
        let mut near = HashSet::new();
        for (away, file) in order {
            let of = texture_bytes(&self.textures[file]);
            if away == 0 || (kept < MAX_TEXTURES / 4 * 3 && size + of <= MAX_TEXTURE_BYTES / 4 * 3) {
                (kept, size) = (kept + 1, size + of);
                near.insert(file.clone());
            }
        }
        self.textures.retain(|path, _| near.contains(path));
    }

    pub fn forget(&mut self, path: &Path) {
        self.textures.remove(path);
        self.told_size.take();
    }

    pub fn picked_paths(&self) -> impl Iterator<Item = &Path> {
        self.picked.iter().filter_map(|&index| self.files.get(index).map(PathBuf::as_path))
    }

    pub fn picked(&self) -> Vec<PathBuf> {
        self.picked_paths().map(Path::to_path_buf).collect()
    }

    /// The picture the arrow keys are at, as egui knows it.
    pub fn cursor_id(&self) -> Option<egui::Id> {
        self.files.get(self.cursor).map(|path| cell_id(path))
    }

    /// Those picked; when it is one at most, the whole folder.
    pub fn picked_or_all(&self) -> Vec<PathBuf> {
        if self.picked.len() > 1 { self.picked() } else { self.files.clone() }
    }

    pub fn status(&self) -> Vec<String> {
        let mut lines = vec![tf("Pictures: {}", &[&self.files.len()])];
        if !self.picked.is_empty() {
            lines.push(tf("Selected: {}", &[&self.picked.len()]));
        }
        if let (1, Some(path)) = (self.picked.len(), self.picked.first().and_then(|&index| self.files.get(index))) {
            lines.push(ui::file_name(path));
            if let Some(Thumb::Ready(_, (width, height))) = self.textures.get(path) {
                lines.push(format!("{width} × {height}"));
            }
            let mut told = self.told_size.borrow_mut();
            if told.as_ref().is_none_or(|told| told.0 != *path) {
                *told = Some((path.clone(), std::fs::metadata(path).map_or(0, |metadata| metadata.len())));
            }
            lines.extend(told.as_ref().map(|told| crate::batch::file_size(told.1)));
        }
        lines
    }

    /// True when the key means something here.
    pub fn key(&mut self, key: Key, modifiers: Modifiers) -> bool {
        let count = self.files.len();
        if modifiers.ctrl && key == Key::A {
            self.picked = (0..count).collect();
            return true;
        }
        if modifiers.ctrl || modifiers.alt || count == 0 {
            return false;
        }
        let (cursor, row) = (self.cursor, self.columns.max(1));
        let target = match key {
            Key::ArrowLeft => cursor.saturating_sub(1),
            Key::ArrowRight => cursor + 1,
            Key::ArrowUp => cursor.saturating_sub(row),
            Key::ArrowDown => cursor + row,
            Key::PageUp => cursor.saturating_sub(row * 4),
            Key::PageDown => cursor + row * 4,
            Key::Home => 0,
            Key::End => count - 1,
            Key::Enter => {
                self.open_requested = true;
                return true;
            }
            _ => return false,
        }
        .min(count - 1);
        self.pick(target, modifiers.shift, false);
        self.scroll_to_cursor = true;
        true
    }

    fn pick(&mut self, index: usize, range: bool, more: bool) {
        if range {
            let (first, last) = (self.cursor.min(index), self.cursor.max(index));
            self.picked.extend(first..=last);
        } else if more {
            if !self.picked.remove(&index) {
                self.picked.insert(index);
            }
        } else {
            self.picked = BTreeSet::from([index]);
        }
        self.cursor = index;
    }

    fn workers(&mut self, ctx: &egui::Context) -> &Workers {
        self.workers.get_or_insert_with(|| {
            let ((tx, rx), wanted) = (channel(), Arc::<(Mutex<Wanted>, Condvar)>::default());
            for _ in 0..std::thread::available_parallelism().map_or(2, |parallelism| parallelism.get().clamp(2, 12) - 1)
            {
                let (tx, wanted, ctx) = (tx.clone(), wanted.clone(), ctx.clone());
                std::thread::spawn(move || run_worker(&wanted, &tx, &ctx));
            }
            Workers { wanted, rx }
        })
    }
}

/// Waits for the next picture of the list and takes it; None when the viewer is closed.
fn next_job(wanted: &(Mutex<Wanted>, Condvar)) -> Option<(PathBuf, u32, bool)> {
    let mut guard = wanted.0.lock().unwrap();
    loop {
        if guard.stop {
            return None;
        }
        if let Some(path) = guard.list.pop() {
            guard.busy.insert(path.clone());
            return Some((path, guard.side, guard.rotate));
        }
        guard = wanted.1.wait(guard).unwrap();
    }
}

/// Makes thumbnails until the viewer is closed or nobody reads the results any more.
fn run_worker(wanted: &(Mutex<Wanted>, Condvar), tx: &Sender<Finished>, ctx: &egui::Context) {
    while let Some((path, side, rotate)) = next_job(wanted) {
        let result = crate::caught(|| img::thumbnail(&path, side, rotate)).flatten();
        if tx.send((path, side, result)).is_err() {
            return;
        }
        ctx.request_repaint();
    }
}

impl App {
    pub fn thumbs_ui(&mut self, ui: &mut egui::Ui) {
        let side = (self.conf.thumb_size * ui.pixels_per_point()).round() as u32;
        let mut wait = Duration::ZERO;
        if std::mem::take(&mut self.thumbs.reload) {
            self.reload_thumbs();
            // the list from before can stay in sight
            if self.thumbs.files.is_empty() {
                wait = SHORT_WAIT;
            }
        }
        self.thumbs.take_listing(wait);
        if self.thumbs.side != side {
            self.thumbs.side = side;
            self.thumbs.textures.clear();
        }
        let ctx = self.ctx.clone();
        for (path, _, result) in self.thumbs.workers(&ctx).take_finished().into_iter().filter(|job| job.1 == side) {
            let thumb = Self::thumb_from(&ctx, result);
            self.thumbs.textures.insert(path, thumb);
        }

        let mut target_folder = None;
        self.folder_panel(ui, &mut target_folder);
        egui::CentralPanel::default().show(ui, |ui| {
            self.thumbs_bar(ui, &mut target_folder);
            ui.add_space(step::XS);
            self.grid(ui);
        });
        if let Some(folder) = target_folder {
            self.thumbs.open(&folder);
        }
        if std::mem::take(&mut self.thumbs.open_requested) {
            self.open_picked();
        }
    }

    /// Lists the folder again in the background.
    fn reload_thumbs(&mut self) {
        let rx = crate::list_sorted_in_back(
            self.thumbs.folder.clone(),
            None,
            self.conf.sort,
            self.conf.sort_descending,
            self.ctx.clone(),
        );
        self.thumbs.listing = Some(rx);
    }

    /// The texture of a finished thumbnail, or the mark of a broken one.
    fn thumb_from(ctx: &egui::Context, result: ThumbResult) -> Thumb {
        match result {
            Ok((thumbnail, size)) => {
                let color_image = egui::ColorImage::from_rgba_unmultiplied(
                    [thumbnail.width() as usize, thumbnail.height() as usize],
                    &thumbnail,
                );
                Thumb::Ready(ctx.load_texture("thumb", color_image, egui::TextureOptions::LINEAR), size)
            }
            Err(_) => Thumb::Bad,
        }
    }

    /// The tree of the folders at the left.
    fn folder_panel(&mut self, ui: &mut egui::Ui, target_folder: &mut Option<PathBuf>) {
        // in a narrow window the pictures keep more than half of it
        let most = (ui.available_width() * 0.4).clamp(100.0, 500.0);
        egui::Panel::left("folders").default_size(240.0).size_range(most.min(150.0)..=most).show(ui, |ui| {
            egui::ScrollArea::both().auto_shrink(false).show(ui, |ui| {
                // look: the lines of the tree
                ui.spacing_mut().item_spacing.y = 1.0;
                for root in crate::sys::root_folders() {
                    self.folder_row(ui, &root, 0, target_folder);
                }
            });
        });
    }

    /// The row above the grid: up, back to the picture, the size of the thumbnails and the folder shown.
    fn thumbs_bar(&mut self, ui: &mut egui::Ui, target_folder: &mut Option<PathBuf>) {
        ui.horizontal(|ui| {
            let up = self.thumbs.folder.parent().map(Path::to_path_buf);
            if ui::sign_button(ui, up.is_some(), icon::ARROW_UP, tr("Folder above")) {
                *target_folder = up;
            }
            if self.path().is_some()
                && ui.button(format!("{}  {}", icon::ARROW_LEFT, tr("Back to the picture"))).clicked()
            {
                self.in_thumbs = false;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let size = egui::Slider::new(&mut self.conf.thumb_size, 80.0..=320.0).step_by(20.0).show_value(false);
                ui::with_spoken_name(slider(ui, size), tr("Size of the thumbnails"))
                    .on_hover_text(tr("Size of the thumbnails"));
                let path = crate::ui::bold(self.thumbs.folder.display().to_string());
                ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.add(egui::Label::new(path).truncate())
                });
            });
        });
    }

    fn open_picked(&mut self) {
        let (picked, cursor) = (self.thumbs.picked(), self.thumbs.cursor);
        if picked.len() > 1 {
            self.save_changes_then(move |app| app.set_list(picked, 0));
        } else if let Some(path) = self.thumbs.files.get(cursor).cloned() {
            self.save_changes_then(move |app| app.open(&path));
        }
    }

    /// One folder of the tree and, when it is open, those inside.
    fn folder_row(&mut self, ui: &mut egui::Ui, dir: &Path, depth: usize, target_folder: &mut Option<PathBuf>) {
        let id = egui::Id::unique(("folder", dir));
        let here = self.thumbs.folder == dir;
        // open at first: the way to the folder shown
        let mut open = ui.data(|data| data.get_temp(id)).unwrap_or(self.thumbs.folder.starts_with(dir) && !here);
        let line = Self::folder_line(ui, dir, depth, here, id, &mut open, target_folder);
        if here && std::mem::take(&mut self.thumbs.scroll_to_folder) && !ui.clip_rect().contains_rect(line) {
            ui.scroll_to_rect(line, Some(egui::Align::Center));
        }
        if open && depth < 40 {
            for child in self.thumbs.subfolders(ui.ctx(), dir) {
                self.folder_row(ui, &child, depth + 1, target_folder);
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
        target_folder: &mut Option<PathBuf>,
    ) -> Rect {
        // Out of sight a line only takes its room, thousands of folders would hold up every frame. The lines close by
        // are there for Tab, the one with the focus keeps it, and a program that reads aloud finds them all.
        let known: Option<FolderLine> = ui.data(|data| data.get_temp(id));
        let scale = ui.pixels_per_point();
        if let Some(known) = known.filter(|known| known.scale == scale)
            && !ui.clip_rect().y_range().expand(500.0).contains(ui.cursor().top())
            && !ui.memory(|memory| memory.focused().is_some_and(|focus| known.widgets.contains(&focus)))
            && ui.ctx().accesskit_node_builder(ui.unique_id(), |_| ()).is_none()
        {
            return ui.allocate_space(known.size).1;
        }
        let line = ui.horizontal(|ui| {
            // look: one level of the tree
            ui.add_space(depth as f32 * 14.0);
            // look: the caret belongs to its folder
            ui.spacing_mut().item_spacing.x = 2.0;
            let caret = Self::folder_caret(ui, dir, id, open);
            let sign = if depth == 0 { icon::HARD_DRIVE } else { icon::FOLDER };
            let name = ui::file_name(dir);
            let label = ui::with_spoken_name(ui.selectable_label(here, format!("{sign}  {name}")), &name);
            if label.clicked() {
                *target_folder = Some(dir.to_path_buf());
            }
            if label.double_clicked() {
                ui.data_mut(|data| data.insert_temp(id, !*open));
            }
            for widget in [&caret, &label] {
                if widget.gained_focus() && !ui.clip_rect().contains_rect(widget.rect) {
                    widget.scroll_to_me(None);
                }
            }
            [caret.id, label.id]
        });
        let rect = line.response.rect;
        ui.data_mut(|data| data.insert_temp(id, FolderLine { scale, size: rect.size(), widgets: line.inner }));
        rect
    }

    /// The caret that opens or closes a folder; a click toggles it and remembers it under the id.
    fn folder_caret(ui: &mut egui::Ui, dir: &Path, id: egui::Id, open: &mut bool) -> egui::Response {
        let sign = if *open { icon::CARET_DOWN } else { icon::CARET_RIGHT };
        let caret = egui::Button::new(RichText::new(sign).size(11.0)).frame(false).min_size(vec2(16.0, 20.0));
        let caret = ui::with_spoken_name(ui.add(caret), &tf("Folders in {}", &[&ui::file_name(dir)]));
        caret.ctx.accesskit_node_builder(caret.id, |node| node.set_expanded(*open));
        if caret.clicked() {
            *open = !*open;
            ui.data_mut(|data| data.insert_temp(id, *open));
        }
        caret
    }

    /// Why there are no pictures.
    fn empty_grid(&self, ui: &mut egui::Ui) {
        let text = match &self.thumbs.unreadable {
            _ if self.thumbs.loading() => tr("Loading …"),
            Some(error) => error,
            None => tr("There are no pictures in this folder."),
        };
        // justified, a text on several lines would get gaps between its letters
        let middle = egui::Layout::centered_and_justified(egui::Direction::TopDown).with_cross_justify(false);
        // a small window has no room for the reason and the whole path, and in it the buttons above can be wider
        let size = ui.available_rect_before_wrap().intersect(ui.clip_rect()).size();
        let area = egui::ScrollArea::vertical().id_salt(&self.thumbs.folder).max_width(size.x).auto_shrink(false);
        area.show(ui, |ui| {
            // what has the focus and what is open above need the keys themselves
            let free = ui.memory(|memory| memory.focused().is_none() && memory.allows_interaction(ui.layer_id()));
            if free && !egui::Popup::is_any_open(ui.ctx()) {
                crate::dialogs::scroll_with_keys(ui);
            }
            ui.allocate_ui_with_layout(size, middle, |ui| ui.weak(text))
        });
    }

    fn grid(&mut self, ui: &mut egui::Ui) {
        let count = self.thumbs.files.len();
        if count == 0 {
            self.empty_grid(ui);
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
            let now = egui::scroll_area::State::load(ui.ctx(), id).map_or(0.0, |scroll| scroll.clamped_offset().y);
            let height = ui.available_height();
            if row < now || row + cell.y > now + height {
                area = area.vertical_scroll_offset((row - (height - cell.y) / 2.0).max(0.0));
            }
        }
        area.show_rows(ui, cell.y, count.div_ceil(columns), |ui, rows| {
            seen = rows.start * columns..(rows.end * columns).min(count);
            let start = ui.max_rect().left_top();
            for index in seen.clone() {
                let position =
                    start + vec2((index % columns) as f32 * cell.x, (index / columns - rows.start) as f32 * cell.y);
                open |= self.cell(ui, index, Rect::from_min_size(position, cell).shrink(3.0), &mut missing);
            }
            ui.allocate_space(vec2(ui.available_width(), rows.len() as f32 * cell.y));
        });
        // the last one is taken first
        missing.reverse();
        let (thumb_side, rotate) = (self.thumbs.side, self.conf.rotate_exif);
        let shared = self.thumbs.workers(&self.ctx.clone()).wanted.clone();
        {
            let mut state = shared.0.lock().unwrap();
            if !missing.is_empty() || !state.list.is_empty() {
                missing.retain(|path| !state.busy.contains(path));
                (state.list, state.side, state.rotate) = (missing, thumb_side, rotate);
                shared.1.notify_all();
            }
        }
        self.thumbs.drop_far_textures(&seen);
        if open {
            self.open_picked();
        }
    }

    /// Draws one picture; true when it shall be opened.
    fn cell(&mut self, ui: &mut egui::Ui, index: usize, rect: Rect, missing: &mut Vec<PathBuf>) -> bool {
        let path = self.thumbs.files[index].clone();
        // Tab stops at one of them only, from there the arrow keys go on
        let sense = if index == self.thumbs.cursor { Sense::click() } else { Sense::CLICK };
        let response = ui.interact(rect, cell_id(&path), sense);
        let visuals = ui.visuals();
        let picked = self.thumbs.picked.contains(&index);
        response
            .widget_info(|| egui::WidgetInfo::selected(egui::Role::ListBoxOption, true, picked, ui::file_name(&path)));
        let (back, text) = cell_colors(visuals, picked, response.hovered());
        ui.painter().rect_filled(rect, 6.0, back);
        let room = Rect::from_min_max(rect.min + vec2(5.0, 5.0), pos2(rect.right() - 5.0, rect.bottom() - 23.0));
        match self.thumbs.textures.get(&path) {
            Some(Thumb::Ready(texture, _)) => _ = paint_picture(ui, room, texture),
            _ if crate::media::is_media(&path) => paint_sign(ui, room, crate::media::sign(&path)),
            state => {
                paint_sign(ui, room, if state.is_some() { icon::IMAGE_BROKEN } else { icon::IMAGE });
                if state.is_none() {
                    missing.push(path.clone());
                }
            }
        }
        let mut job = egui::text::LayoutJob::simple_singleline(ui::file_name(&path), FontId::proportional(12.0), text);
        job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width() - 8.0);
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        ui.painter().galley(pos2(rect.center().x - galley.size().x / 2.0, rect.bottom() - 20.0), galley, text);
        if index == self.thumbs.cursor && picked {
            ui.painter().rect_stroke(
                rect,
                6.0,
                Stroke::new(1.5, visuals.selection.stroke.color.gamma_multiply(0.7)),
                StrokeKind::Inside,
            );
        }
        // Enter opens what is picked
        if response.clicked() && !ui.input(|input| input.key_pressed(Key::Enter)) {
            let modifiers = ui.input(|input| input.modifiers);
            self.thumbs.pick(index, modifiers.shift, modifiers.command);
        }
        if response.secondary_clicked() && !picked {
            self.thumbs.pick(index, false, false);
        }
        look::context_menu(&response, |ui| self.cell_menu(ui));
        response.double_clicked()
    }

    /// The right click menu of a picture.
    fn cell_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(220.0);
        if ui.button(tr("Open")).clicked() {
            self.thumbs.open_requested = true;
            ui.close();
        }
        for command in [
            Command::SlideshowNow,
            Command::Batch,
            Command::Rename,
            Command::MoveTo,
            Command::CopyTo,
            Command::CopyPath,
            Command::ShowInFolder,
            Command::Delete,
        ] {
            self.entry(ui, command);
        }
    }
}

fn cell_id(path: &Path) -> egui::Id {
    egui::Id::unique(("thumb", path))
}

/// Background and text colour of a picture: picked, hovered, or plain.
pub fn cell_colors(visuals: &egui::Visuals, picked: bool, hovered: bool) -> (Color32, Color32) {
    if picked {
        (visuals.selection.bg_fill.gamma_multiply(0.55), visuals.strong_text_color())
    } else if hovered {
        (visuals.widgets.hovered.weak_bg_fill, visuals.text_color())
    } else {
        (Color32::TRANSPARENT, visuals.text_color())
    }
}

/// Paints a loaded thumbnail into the room, smaller when it does not fit. Returns its place.
pub fn paint_picture(ui: &egui::Ui, room: Rect, texture: &egui::TextureHandle) -> Rect {
    let size = texture.resolution_vec2() / ui.pixels_per_point();
    let size = size * (room.width() / size.x).min(room.height() / size.y).min(1.0);
    let shown = Rect::from_center_size(room.center(), size);
    ui.painter().image(texture.id(), shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    shown
}

/// The mark of a video, a sound, or a picture that is still loading or broken.
pub fn paint_sign(ui: &egui::Ui, room: Rect, sign: &str) {
    let weak = ui.visuals().weak_text_color();
    ui.painter().text(room.center(), Align2::CENTER_CENTER, sign, FontId::proportional(28.0), weak);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_list_keeps_what_is_picked() {
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        let mut thumbs = Thumbs { files: paths(&["a", "b", "c", "d"]), ..Default::default() };
        thumbs.pick(1, false, false);
        let (tx, rx) = channel();
        thumbs.listing = Some(rx);
        // picked while the list is on its way
        thumbs.pick(2, false, false);
        tx.send(Ok(paths(&["d", "c", "b", "a"]))).unwrap();
        thumbs.take_listing(Duration::ZERO);
        assert_eq!((thumbs.picked(), thumbs.cursor, thumbs.loading()), (paths(&["c"]), 1, false));
        // the next one takes the place of a deleted one, a renamed one stays picked
        thumbs.files_changed(&paths(&["c"]), &[]);
        assert_eq!((thumbs.picked(), &thumbs.files), (paths(&["b"]), &paths(&["d", "b", "a"])));
        thumbs.files_changed(&[], &[("b".into(), "x".into())]);
        assert_eq!(thumbs.picked(), paths(&["x"]));
        thumbs.pick(2, false, true);
        thumbs.files_changed(&paths(&["d"]), &[]);
        assert_eq!(thumbs.picked(), paths(&["x", "a"]));
    }

    #[test]
    fn the_size_told_is_the_one_of_the_file_picked_and_looked_up_again_after_a_change() {
        let dir = tempfile::tempdir().unwrap();
        let files = ["a.png", "b.png"].map(|name| dir.path().join(name));
        std::fs::write(&files[0], "1").unwrap();
        std::fs::write(&files[1], "22").unwrap();
        let mut thumbs = Thumbs::default();
        thumbs.set_files(files.to_vec());
        let size = |thumbs: &Thumbs| thumbs.status().pop().unwrap();
        let bytes = crate::batch::file_size;
        assert_eq!(size(&thumbs), bytes(1));
        thumbs.pick(1, false, false);
        assert_eq!(size(&thumbs), bytes(2));
        for (length, saved) in [(3, true), (4, false)] {
            std::fs::write(&files[1], vec![0; length]).unwrap();
            assert_eq!(size(&thumbs), bytes(length as u64 - 1), "not asked again");
            if saved {
                thumbs.forget(&files[1])
            } else {
                thumbs.set_files(files.to_vec())
            }
            assert_eq!(size(&thumbs), bytes(length as u64));
        }
    }

    #[test]
    fn a_listing_that_breaks_off_does_not_load_forever() {
        let (_, rx) = channel();
        let mut thumbs = Thumbs { listing: Some(rx), ..Default::default() };
        thumbs.take_listing(Duration::ZERO);
        assert!(!thumbs.loading());
    }

    #[test]
    fn the_tree_shows_folders_and_links_to_them() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::create_dir(at("f2")).unwrap();
        std::fs::create_dir(at("f10")).unwrap();
        std::fs::write(at("f3.png"), "").unwrap();
        let link = |from: &str, to: &str| crate::tests::link_folder(&at(from), &at(to));
        link("f4", "f2");
        // one that leads nowhere is no folder
        std::fs::create_dir(at("gone")).unwrap();
        link("f5", "gone");
        std::fs::remove_dir(at("gone")).unwrap();
        assert_eq!(subfolders(dir.path()), ["f2", "f4", "f10"].map(|name| (at(name), false)));
    }

    #[test]
    fn a_hidden_folder_is_in_the_tree_while_it_is_open() {
        let list = [("a", false), ("b", true), ("c", true)].map(|(name, hidden)| (Path::new("x").join(name), hidden));
        let inside = Subfolders { list: list.into(), ..Default::default() };
        let mut thumbs = Thumbs { subfolders: [("x".into(), inside)].into(), ..Default::default() };
        for (open, shown) in [("x", &["a"][..]), ("x/a", &["a"]), ("x/b/deep", &["a", "b"]), ("x/c", &["a", "c"])] {
            thumbs.folder = open.into();
            let found = thumbs.subfolders(&egui::Context::default(), "x".as_ref());
            assert_eq!(found, shown.iter().map(|name| Path::new("x").join(name)).collect::<Vec<_>>(), "{open}");
        }
    }

    #[test]
    fn lines_of_the_tree_out_of_sight_only_take_their_room() {
        let ctx = egui::Context::default();
        let (tx, rx) = channel();
        let mut app = App::new(&ctx, Default::default(), Default::default(), tx, rx);
        let dirs: Vec<PathBuf> = (0..300).map(|index| format!("{index}{}", "x".repeat(index / 9)).into()).collect();
        // the lines drawn, the room all of them take, and how far it is scrolled
        let mut frame = |events: Vec<egui::Event>, offset: Option<f32>| {
            let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0));
            let mut seen = (0, Vec2::ZERO, 0.0);
            let mut out =
                ctx.run_ui(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                    let mut area = egui::ScrollArea::both().auto_shrink(false);
                    area = if let Some(offset) = offset { area.vertical_scroll_offset(offset) } else { area };
                    let out = area.show(ui, |ui| dirs.iter().for_each(|dir| app.folder_row(ui, dir, 1, &mut None)));
                    let drawn = |dir: &&PathBuf| {
                        let line: FolderLine =
                            ui.data(|data| data.get_temp(egui::Id::unique(("folder", *dir)))).unwrap();
                        ui.ctx().viewport(|viewport| viewport.this_pass.widgets.contains(line.widgets[1]))
                    };
                    seen = (dirs.iter().filter(drawn).count(), out.content_size, out.state.clamped_offset().y);
                });
            out.textures_delta.clear();
            seen
        };
        let (all, size, _) = frame(Vec::new(), None);
        assert_eq!(all, dirs.len(), "each is measured once");
        for offset in [0.0, 3000.0] {
            let (drawn, room, _) = frame(Vec::new(), Some(offset));
            assert!((10..100).contains(&drawn), "{drawn}");
            assert_eq!(room, size);
        }
        // Tab goes through all of them and takes the tree along, two stops for each
        frame(Vec::new(), Some(0.0));
        let tab = |pressed| egui::Event::Key {
            key: Key::Tab,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for _ in 0..200 {
            frame(vec![tab(true), tab(false)], None);
            frame(Vec::new(), None);
        }
        let focus = ctx.memory(|memory| memory.focused());
        let line = |dir: &PathBuf| ctx.data(|data| data.get_temp::<FolderLine>(egui::Id::unique(("folder", dir))));
        let at = dirs.iter().position(|dir| line(dir).is_some_and(|line| line.widgets.contains(&focus.unwrap())));
        assert_eq!(at, Some(99));
        // the one with the focus keeps it when it is scrolled away
        frame(Vec::new(), Some(0.0));
        frame(Vec::new(), Some(0.0));
        assert_eq!(ctx.memory(|memory| memory.focused()), focus);
        // a program that reads the screen aloud finds all of them
        ctx.enable_accesskit();
        assert_eq!(frame(Vec::new(), None).0, dirs.len());
    }

    #[test]
    fn textures_far_away_go_first() {
        let files: Vec<_> = (0..MAX_TEXTURES + 1).map(|index| PathBuf::from(index.to_string())).collect();
        let textures = files.iter().map(|file| (file.clone(), Thumb::Bad)).collect();
        let mut thumbs = Thumbs { files, textures, ..Default::default() };
        thumbs.drop_far_textures(&(1000..1020));
        assert_eq!(thumbs.textures.len(), MAX_TEXTURES / 4 * 3);
        let kept = |index: usize| thumbs.textures.contains_key(&thumbs.files[index]);
        assert!((1000..1020).all(kept) && !kept(0) && kept(MAX_TEXTURES));
    }

    #[test]
    fn a_finished_thumbnail_is_not_made_again_before_it_is_taken_in() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.png");
        image::RgbaImage::new(8, 8).save(&path).unwrap();
        let (ctx, (tx, finished)) = (egui::Context::default(), channel());
        ctx.set_request_repaint_callback(move |_| _ = tx.send(()));
        let mut thumbs = Thumbs::default();
        let workers = thumbs.workers(&ctx);
        let state = || workers.wanted.0.lock().unwrap();
        (state().list, state().side) = (vec![path.clone()], 8);
        workers.wanted.1.notify_all();
        finished.recv().unwrap();
        assert!(state().busy.contains(&path));
        assert_eq!(workers.take_finished().len(), 1);
        assert!(state().busy.is_empty());
    }

    #[test]
    fn picking() {
        let mut thumbs = Thumbs {
            files: (0..10).map(|index| PathBuf::from(index.to_string())).collect(),
            columns: 4,
            ..Default::default()
        };
        thumbs.key(Key::ArrowRight, Modifiers::NONE);
        thumbs.key(Key::ArrowDown, Modifiers::SHIFT);
        assert_eq!(thumbs.picked.iter().copied().collect::<Vec<_>>(), [1, 2, 3, 4, 5]);
        thumbs.pick(3, false, true);
        assert_eq!(thumbs.picked().len(), 4);
        thumbs.key(Key::PageDown, Modifiers::NONE);
        assert_eq!((thumbs.cursor, thumbs.picked_or_all().len()), (9, 10));
        assert!(!thumbs.key(Key::B, Modifiers::NONE));
    }
}
