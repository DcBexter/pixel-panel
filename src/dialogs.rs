//! The windows for everything that needs a question first.
use crate::batch::{self, Batch, Mode, Progress};
use crate::conf::{Advance, CaptureOptions, Conf, DoubleClick, Look, MouseDrag, SlideshowOptions, Wheel};
use crate::img::{self, FORMATS, SaveOptions};
use crate::lang::{mark, tf, tr, tr_any};
use crate::ops::{self, Colors, Op, Rect, Resize, Side, Text};
use crate::ui::{button, file_name, main_button, sign_button, with_spoken_name};
use crate::{App, Command, Then, cli, keys, plugin, sys};
use eframe::egui::{self, Color32, DragValue, Grid, Key, RichText, ScrollArea, Sense, Slider, TextEdit, Ui, vec2};
use rust_bausteine::look::{danger_button, icon, row, slider, step};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Duration;

pub trait Dialog {
    fn title(&self) -> String;
    /// Draws what stands above the buttons. It scrolls when the window is too small for it.
    fn show(&mut self, app: &mut App, ui: &mut Ui);
    /// The row of buttons at the end, which is always in sight; false closes the window.
    fn buttons(&mut self, _: &mut App, ui: &mut Ui) -> bool {
        !main_button(ui, tr("Close"))
    }
    fn width(&self) -> f32 {
        400.0
    }
    /// Stands at the side because the picture shows a preview.
    fn at_side(&self) -> bool {
        false
    }
    /// It closes, for whatever reason: the place to put back what it has changed in the window.
    fn closed(&mut self, _: &mut App) {}
    /// Files dropped on the window; false opens them now. What stays in the list opens once this closes.
    fn drop_files(&mut self, _: &egui::Context, _: &mut Vec<PathBuf>) -> bool {
        false
    }
}

/// The two buttons at the end: None while neither is pressed.
fn answer(ui: &mut Ui, yes: &str) -> Option<bool> {
    answer_if(ui, yes, None)
}

/// Like `answer`; while `blocked` says why, the yes button is off and shows the reason on hover.
pub fn answer_if(ui: &mut Ui, yes: &str, blocked: Option<&str>) -> Option<bool> {
    let ok = match blocked {
        None => main_button(ui, yes),
        Some(reason) => {
            ui.add_enabled_ui(false, |ui| rust_bausteine::look::main_button(ui, yes))
                .inner
                .on_disabled_hover_text(reason);
            false
        }
    };
    let no = button(ui, tr("Cancel"));
    if ok { Some(true) } else { no.then_some(false) }
}

/// Like `answer` when something is lost for good: Enter presses Cancel.
fn answer_for_good(ui: &mut Ui, yes: &str) -> Option<bool> {
    let lost = danger_button(ui, yes).clicked();
    let cancel = rust_bausteine::look::button(ui, tr("Cancel"));
    if ui.memory(|memory| memory.focused().is_none() && memory.allows_interaction(ui.layer_id())) {
        cancel.request_focus();
    }
    if lost { Some(true) } else { cancel.clicked().then_some(false) }
}

/// The height for a list that scrolls by itself: as much as it wants, but `rest` of the window is for everything else.
fn list_height(ui: &Ui, most: f32, rest: f32) -> f32 {
    (ui.ctx().content_rect().height() - rest).min(most).max(80.0)
}

/// Page and arrow keys move a long text. Nothing in it takes the focus, which the view would follow in a small window.
/// To be called inside of what scrolls.
pub fn scroll_with_keys(ui: &Ui) {
    let pressed = |more, less| ui.input(|input| input.num_presses(more) as f32 - input.num_presses(less) as f32);
    let page = (ui.clip_rect().height() - 40.0).max(40.0);
    let down = pressed(Key::PageDown, Key::PageUp) * page + pressed(Key::ArrowDown, Key::ArrowUp) * 40.0;
    ui.scroll_with_delta(-vec2(pressed(Key::ArrowRight, Key::ArrowLeft) * 40.0, down));
}

/// Held down, with the mouse or the space bar, it shows the picture as it was.
fn compare_button(ui: &mut Ui) -> bool {
    let response = ui.button(tr("Hold to compare"));
    response.is_pointer_button_down_on() || response.has_focus() && ui.input(|input| input.key_down(Key::Space))
}

fn color_field(ui: &mut Ui, name: &str, color: &mut [u8; 4]) -> egui::Response {
    crate::ui::color_field(ui, name, |ui| ui.color_edit_button_srgba_unmultiplied(color))
}

pub fn number_field<N: egui::emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    number: &mut N,
    range: std::ops::RangeInclusive<N>,
) -> egui::Response {
    with_spoken_name(ui.add_sized(vec2(72.0, 24.0), DragValue::new(number).range(range)), name)
}

/// A slider behind its name, or below it in a narrow window.
fn slider_row(ui: &mut Ui, name: &str, bar: Slider) {
    ui.horizontal_wrapped(|ui| {
        ui.label(name);
        // unlike a button it would not go to the next line by itself; its number needs room too
        if ui.available_size_before_wrap().x < ui.spacing().slider_width + 60.0 {
            ui.end_row();
        }
        with_spoken_name(slider(ui, bar), name);
    });
}

const CORNERS: &[&str] =
    &[mark("Top left"), mark("Top right"), mark("Bottom left"), mark("Bottom right"), mark("Middle")];

fn corner(ui: &mut Ui, name: &str, selected: &mut u8) {
    let combo =
        egui::ComboBox::from_id_salt(name).selected_text(tr(CORNERS[*selected as usize % 5])).show_ui(ui, |ui| {
            for (index, label) in CORNERS.iter().enumerate() {
                ui.selectable_value(selected, index as u8, tr(label));
            }
        });
    with_spoken_name(combo.response, name);
}

fn choice<T: PartialEq + Copy>(ui: &mut Ui, name: &str, current: &mut T, choices: &[(T, &'static str)]) {
    choose(ui, egui::ComboBox::from_id_salt(name).width(200.0), name, current, choices);
}

fn choose<T: PartialEq + Copy>(
    ui: &mut Ui,
    combo: egui::ComboBox,
    name: &str,
    current: &mut T,
    choices: &[(T, &'static str)],
) {
    let text = choices.iter().find(|entry| entry.0 == *current).map_or("", |entry| tr(entry.1));
    let combo = combo.selected_text(text).show_ui(ui, |ui| {
        for (value, label) in choices {
            ui.selectable_value(current, *value, tr(label));
        }
    });
    with_spoken_name(combo.response, name);
}

fn pick_folder(start: &Path) -> Option<PathBuf> {
    let dialog = rfd::FileDialog::new();
    if start.is_dir() { dialog.set_directory(start) } else { dialog }.pick_folder()
}

// ---- small questions ----

pub struct Confirm {
    title: String,
    text: String,
    then: Option<Then>,
    /// what is lost cannot be brought back
    for_good: bool,
    /// the window that asked, which comes back after the answer
    back: Option<Box<dyn Dialog>>,
}

impl Confirm {
    pub fn new(title: &str, text: String, then: impl FnOnce(&mut App) + Send + 'static) -> Self {
        Self { title: title.into(), text, then: Some(Box::new(then)), for_good: false, back: None }
    }

    fn for_good(self) -> Self {
        Self { for_good: true, ..self }
    }

    fn back_to(self, dialog: impl Dialog + 'static) -> Self {
        Self { back: Some(Box::new(dialog)), ..self }
    }
}

impl Dialog for Confirm {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        ui.label(&self.text);
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let ask = if self.for_good { answer_for_good } else { answer };
        match ask(ui, &self.title) {
            None => true,
            Some(yes) => {
                if let Some(action) = self.then.take().filter(|_| yes) {
                    action(app);
                }
                false
            }
        }
    }

    fn closed(&mut self, app: &mut App) {
        if let Some(back) = self.back.take() {
            app.dialog = Some(back);
        }
    }
}

/// Changes would get lost.
pub struct Unsaved(pub Option<Then>);

impl Dialog for Unsaved {
    fn title(&self) -> String {
        tr("The picture was changed").into()
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        ui.label(tr("Do you want to save the changes?"));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        if main_button(ui, tr("Save as …")) {
            let dialog = SaveAs::new(app, self.0.take());
            app.open_dialog(dialog);
            return false;
        }
        if button(ui, tr("Do not save")) {
            app.dirty = false;
            if let Some(action) = self.0.take() {
                action(app);
            }
            return false;
        }
        !button(ui, tr("Cancel"))
    }
}

pub struct Rename {
    path: PathBuf,
    name: String,
    fresh: bool,
}

impl Rename {
    pub fn new(path: PathBuf) -> Self {
        Self { name: file_name(&path), path, fresh: true }
    }
}

impl Dialog for Rename {
    fn title(&self) -> String {
        tr("Rename").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        let response =
            with_spoken_name(ui.add(TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY)), tr("New name"));
        // a message about the name comes first
        if app.message.is_none() && std::mem::take(&mut self.fresh) {
            response.request_focus();
            // the ending stays unmarked, because it is seldom meant
            let count = self.path.file_stem().unwrap_or_default().to_string_lossy().chars().count();
            let mut state = TextEdit::load_state(ui.ctx(), response.id).unwrap_or_default();
            state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(count),
            )));
            state.store(ui.ctx(), response.id);
        }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        match answer(ui, tr("Rename")) {
            None => true,
            Some(false) => false,
            Some(true) => {
                let new_name = self.name.trim();
                if new_name.is_empty() || new_name.contains(['/', '\\']) {
                    app.error(tr("The name cannot be empty and cannot contain a slash or backslash."));
                    self.fresh = true;
                    return true;
                }
                let to = self.path.with_file_name(new_name);
                if to == self.path {
                    return false;
                }
                if batch::is_taken(&to, &self.path) {
                    app.error(tf("There is already a file with the name {}.", &[&new_name]));
                    self.fresh = true;
                    return true;
                }
                app.release(std::slice::from_ref(&self.path));
                match std::fs::rename(&self.path, &to) {
                    Ok(()) => app.files_changed(&[], &[(self.path.clone(), to)]),
                    Err(error) => app.error(error.to_string()),
                }
                app.show_again();
                false
            }
        }
    }
}

pub struct Transfer {
    pub files: Vec<PathBuf>,
    pub copy: bool,
    pub to: Option<PathBuf>,
}

impl Dialog for Transfer {
    fn title(&self) -> String {
        if self.copy { tr("Copy to folder") } else { tr("Move to folder") }.into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        ui.label(match &self.files[..] {
            [file] => file_name(file),
            list => tf("Files: {}", &[&list.len()]),
        });
        ui.add_space(step::XS);
        // folders used before are one click away
        for folder in &app.conf.recent_folders {
            ui.radio_value(&mut self.to, Some(folder.clone()), folder.display().to_string());
        }
        if ui.button(tr("Another folder …")).clicked()
            && let Some(folder) = pick_folder(self.to.as_deref().unwrap_or(Path::new("")))
        {
            app.conf.recent_folders.retain(|known| *known != folder);
            app.conf.recent_folders.insert(0, folder.clone());
            self.to = Some(folder);
        }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let blocked = self.to.is_none().then(|| tr("Pick a folder first."));
        match (answer_if(ui, if self.copy { tr("Copy") } else { tr("Move") }, blocked), self.to.clone()) {
            (Some(false), _) => false,
            (Some(true), Some(to)) => {
                let (files, copy) = (std::mem::take(&mut self.files), self.copy);
                // when the picture shown moves away, its changes would be lost
                if !copy && app.path().is_some_and(|shown| files.iter().any(|file| file == shown)) {
                    app.save_changes_then(move |app| transfer(app, files, to, copy));
                } else {
                    transfer(app, files, to, copy);
                }
                false
            }
            _ => true,
        }
    }
}

/// The copy gets its name once it is whole. `wait` until it is on the disk, for when the original goes after that.
fn copy_file(file: &Path, to: &Path, wait: bool) -> std::io::Result<()> {
    img::write_beside(to, wait, |part| {
        std::fs::copy(file, part)?;
        // a large file takes long enough for another one to come in between
        if batch::name_exists(to) { Err(std::io::ErrorKind::AlreadyExists.into()) } else { Ok(()) }
    })
}

/// For another drive, where renaming does not work. When the original has to stay, there is no copy either.
fn move_by_copy(file: &Path, to: &Path) -> std::io::Result<()> {
    copy_file(file, to, true)?;
    std::fs::remove_file(file).inspect_err(|_| {
        if batch::name_exists(file) {
            let _ = std::fs::remove_file(to);
        }
    })
}

fn transfer(app: &mut App, files: Vec<PathBuf>, to: PathBuf, copy: bool) {
    if !copy {
        app.release(&files);
    }
    app.run_in_background(tr("Working …"), move || {
        let (mut done, mut bad) = (Vec::new(), Vec::new());
        for file in files {
            let destination = to.join(file_name(&file));
            let result = if batch::name_exists(&destination) {
                Err(tf("There is already a file with the name {}.", &[&destination.display()]))
            } else if copy {
                copy_file(&file, &destination, false).map_err(|error| error.to_string())
            } else {
                // renaming works on the same drive only
                std::fs::rename(&file, &destination)
                    .or_else(|_| move_by_copy(&file, &destination))
                    .map_err(|error| error.to_string())
            };
            match result {
                Ok(()) => done.push(file),
                Err(error) => bad.push(format!("{}: {error}", file_name(&file))),
            }
        }
        Box::new(move |app| {
            if !copy {
                app.files_changed(&done, &[]);
                app.show_again();
            }
            app.report_failures(done.len(), &bad);
        })
    });
}

// ---- saving ----

pub struct SaveAs {
    format: usize,
    opt: SaveOptions,
    then: Option<Then>,
}

/// The settings of one format.
fn save_options(ui: &mut Ui, format: &str, options: &mut SaveOptions) {
    match format {
        "jpg" => slider_row(ui, tr("Quality"), Slider::new(&mut options.quality, 1..=100)),
        "png" => choice(
            ui,
            tr("Compression"),
            &mut options.png_level,
            &[(0, mark("Save fast")), (1, mark("Normal")), (2, mark("Smallest file"))],
        ),
        "tif" => choice(
            ui,
            tr("Compression"),
            &mut options.tiff_packing,
            &[(0, mark("Not compressed")), (1, "LZW"), (2, "Deflate (ZIP)"), (3, "PackBits")],
        ),
        _ => {}
    }
    if matches!(format, "jpg" | "png" | "webp") {
        ui.checkbox(&mut options.keep_exif, tr("Keep the camera information (EXIF)"));
    }
}

impl SaveAs {
    pub fn new(app: &App, then: Option<Then>) -> Self {
        let end = app.doc.as_ref().and_then(|doc| img::format_to_save(&img::ending(&doc.path))).unwrap_or("png");
        Self {
            format: FORMATS.iter().position(|entry| entry.0 == end).unwrap_or(0),
            opt: app.conf.save_options.clone(),
            then,
        }
    }
}

impl Dialog for SaveAs {
    fn title(&self) -> String {
        tr("Save as").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Format"));
            let combo = egui::ComboBox::from_id_salt("format")
                .selected_text(FORMATS[self.format].1)
                .height(400.0)
                .show_ui(ui, |ui| {
                    for (index, (end, name)) in FORMATS.iter().enumerate() {
                        ui.selectable_value(&mut self.format, index, format!("{name}  (.{end})"));
                    }
                });
            with_spoken_name(combo.response, tr("Format"));
        });
        let end = FORMATS[self.format].0;
        save_options(ui, end, &mut self.opt);
        if app.frames.len() > 1 && !matches!(end, "gif" | "tif") {
            ui.label(RichText::new(tr("Only the first frame is saved; GIF keeps the animation.")).weak());
        }
        ui.checkbox(&mut self.opt.keep_date, tr("Keep the date of a file that is replaced"));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let end = FORMATS[self.format].0;
        match answer(ui, tr("Choose name and place …")) {
            None => true,
            Some(false) => false,
            Some(true) => {
                let Some(doc) = app.doc.as_ref() else { return false };
                let stem = doc.path.file_stem().unwrap_or_default().to_string_lossy();
                let mut dialog = rfd::FileDialog::new()
                    .add_filter(FORMATS[self.format].1, &[end])
                    .set_file_name(format!("{stem}.{end}"));
                if let Some(dir) = doc.path.parent().filter(|parent| parent.is_dir()).or(app
                    .conf
                    .recent_folders
                    .first()
                    .map(PathBuf::as_path))
                {
                    dialog = dialog.set_directory(dir);
                }
                let Some(to) = dialog.save_file() else { return true };
                match with_ending(to, end) {
                    Ok(to) => {
                        app.conf.save_options = self.opt.clone();
                        app.save_to(to, self.opt.clone(), self.then.take());
                        false
                    }
                    Err(error) => {
                        app.error(error);
                        true
                    }
                }
            }
        }
    }
}

/// The name from the window of the system, with an ending when it has none that says the format.
fn with_ending(to: PathBuf, end: &str) -> Result<PathBuf, String> {
    if crate::can_be_saved(&to) {
        return Ok(to);
    }
    let to = PathBuf::from(format!("{}.{end}", to.display()));
    // the system has only asked about the name without this ending
    if batch::name_exists(&to) {
        Err(tf("There is already a file with the name {}.", &[&to.display()]))
    } else {
        Ok(to)
    }
}

// ---- lists of files ----

/// A file, or why a folder cannot be read.
type Found = Result<PathBuf, String>;

/// A list of files with buttons to change it.
#[derive(Default)]
struct Files {
    list: Vec<PathBuf>,
    current: Option<usize>,
    /// what was added, while the folders in it are being read
    coming: Vec<Receiver<Vec<Found>>>,
    /// why folders cannot be read
    unreadable: Vec<String>,
    /// stands in the list while it is empty
    empty_text: &'static str,
}

impl Files {
    fn new(list: Vec<PathBuf>) -> Self {
        Self { list, ..Default::default() }
    }

    /// Adds files, and the pictures of folders. They are read on a thread: a network folder takes long.
    fn add(&mut self, ctx: &egui::Context, files: Vec<PathBuf>) {
        self.unreadable.clear();
        self.coming.push(crate::in_back(ctx, move || {
            let found = |file: PathBuf| {
                let listing = if file.is_dir() { crate::list_folder(&file) } else { Ok(vec![file]) };
                listing.map_or_else(|error| vec![Err(error)], |files| files.into_iter().map(Ok).collect())
            };
            files.into_iter().flat_map(found).collect()
        }));
    }

    fn take(&mut self, found: Found) {
        match found {
            Ok(file) => self.list.push(file),
            Err(error) => self.unreadable.push(error),
        }
    }

    /// Why nothing can start yet: too few files, or some are still being read.
    fn blocked(&self, least: usize, reason: &'static str) -> Option<&'static str> {
        if self.coming.is_empty() { (self.list.len() < least).then(|| tr(reason)) } else { Some(tr("Loading …")) }
    }

    fn show(&mut self, ui: &mut Ui, height: f32) {
        // in the order in which they were added
        while let Some(result) = self.coming.first().map(Receiver::try_recv) {
            match result {
                Ok(found) => found.into_iter().for_each(|one| self.take(one)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {}
            }
            self.coming.remove(0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tf("Files: {}", &[&self.list.len()]));
            if !self.coming.is_empty() {
                ui.spinner();
            }
        });
        for error in &self.unreadable {
            ui.label(error);
        }
        egui::Frame::group(ui.style()).inner_margin(step::XS).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // in a low window the buttons below come into sight sooner
            self.list_ui(ui, list_height(ui, height, 280.0));
        });
        self.buttons_ui(ui);
    }

    /// The scrollable list; a click selects a file.
    fn list_ui(&mut self, ui: &mut Ui, height: f32) {
        // one row tall like the files, so that nothing below it moves
        let rows = if self.list.is_empty() && !self.empty_text.is_empty() { 1 } else { self.list.len() };
        ScrollArea::vertical()
            .id_salt("files")
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink(false)
            .show_rows(ui, 20.0, rows, |ui, rows| {
                if self.list.is_empty() {
                    ui.label(RichText::new(self.empty_text).weak());
                    return;
                }
                for index in rows {
                    let response = ui.add(
                        egui::Button::selectable(self.current == Some(index), file_name(&self.list[index]))
                            .truncate()
                            .min_size(vec2(ui.available_width(), 20.0)),
                    );
                    if response.on_hover_text(self.list[index].display().to_string()).clicked() {
                        self.current = Some(index);
                    }
                }
            });
    }

    /// The buttons under the list.
    fn buttons_ui(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            self.add_ui(ui);
            self.edit_ui(ui);
            if ui.button(tr("Remove all")).clicked() {
                self.list.clear();
                self.unreadable.clear();
            }
        });
    }

    /// The buttons that add files and folders.
    fn add_ui(&mut self, ui: &mut Ui) {
        if ui.button(tr("Add files …")).clicked()
            && let Some(paths) = rfd::FileDialog::new().add_filter(tr("Pictures"), &img::endings()).pick_files()
        {
            self.add(ui.ctx(), paths);
        }
        if ui.button(tr("Add folder …")).clicked()
            && let Some(folder) = rfd::FileDialog::new().pick_folder()
        {
            self.add(ui.ctx(), vec![folder]);
        }
    }

    /// The buttons that move or remove the selected file.
    fn edit_ui(&mut self, ui: &mut Ui) {
        let on = self.current.filter(|&index| index < self.list.len());
        if sign_button(ui, on.is_some(), icon::ARROW_UP, tr("Up"))
            && let Some(index) = on.filter(|&index| index > 0)
        {
            self.list.swap(index, index - 1);
            self.current = Some(index - 1);
        }
        if sign_button(ui, on.is_some(), icon::ARROW_DOWN, tr("Down"))
            && let Some(index) = on.filter(|&index| index + 1 < self.list.len())
        {
            self.list.swap(index, index + 1);
            self.current = Some(index + 1);
        }
        if ui.add_enabled(on.is_some(), egui::Button::new(tr("Remove"))).clicked()
            && let Some(index) = on
        {
            self.list.remove(index);
        }
    }
}

pub struct SlideshowDialog {
    files: Files,
    show: SlideshowOptions,
    /// the folder is still being read, its files come later
    waiting: bool,
}

impl SlideshowDialog {
    pub fn new(files: Vec<PathBuf>, show: SlideshowOptions, waiting: bool) -> Self {
        Self { files: Files::new(files), show, waiting }
    }

    /// Loads the list from a text file or saves it to one.
    fn list_buttons(&mut self, app: &mut App, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Load list …")).clicked()
                && let Some(path) = rfd::FileDialog::new().add_filter("TXT", &["txt"]).pick_file()
            {
                match cli::read_file_list(&path) {
                    Ok(list) => self.files.list = list,
                    Err(error) => app.error(error.to_string()),
                }
            }
            if ui.add_enabled(!self.files.list.is_empty(), egui::Button::new(tr("Save list …"))).clicked()
                && let Some(path) =
                    rfd::FileDialog::new().add_filter("TXT", &["txt"]).set_file_name("slideshow.txt").save_file()
            {
                let text: String = self.files.list.iter().map(|file| format!("{}\n", file.display())).collect();
                if let Err(error) = std::fs::write(path, text) {
                    app.error(error.to_string());
                }
            }
        });
    }
}

impl Dialog for SlideshowDialog {
    fn title(&self) -> String {
        tr("Slideshow").into()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn drop_files(&mut self, ctx: &egui::Context, paths: &mut Vec<PathBuf>) -> bool {
        self.files.add(ctx, std::mem::take(paths));
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        if self.waiting && app.list_rx.is_none() {
            self.waiting = false;
            // a list the person has made since stays
            if self.files.list.len() < 2 {
                self.files.list.clone_from(&app.files);
            }
        }
        self.files.show(ui, 180.0);
        self.list_buttons(app, ui);
        ui.separator();
        let options = &mut self.show;
        ui.horizontal_wrapped(|ui| {
            ui.radio_value(&mut options.advance, Advance::Timer, tr("One after the other"));
            ui.radio_value(&mut options.advance, Advance::Random, tr("Random"));
            ui.radio_value(&mut options.advance, Advance::ByHand, tr("Only with keys or mouse"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Seconds for each picture"));
            with_spoken_name(
                ui.add_enabled(
                    options.advance != Advance::ByHand,
                    DragValue::new(&mut options.seconds).range(0.1..=3600.0).speed(0.1),
                ),
                tr("Seconds for each picture"),
            );
        });
        ui.checkbox(&mut options.repeat, tr("Begin again at the end"));
        ui.checkbox(&mut options.fullscreen, tr("Full screen"));
        ui.checkbox(&mut options.show_text, tr("Show the file name"));
        ui.label(RichText::new(tr("P stops and goes on, Esc ends it.")).weak());
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let blocked = self.files.blocked(1, mark("Pick at least one picture first."));
        match answer_if(ui, tr("Start"), blocked) {
            None => true,
            Some(yes) => {
                app.conf.slideshow = self.show.clone();
                if yes && !self.files.list.is_empty() {
                    let list = std::mem::take(&mut self.files.list);
                    app.save_changes_then(move |app| {
                        app.set_list(list, 0);
                        app.start_show(false);
                    });
                }
                false
            }
        }
    }
}

pub struct BatchDialog {
    files: Files,
    batch: Batch,
    changes: bool,
    /// what became of each file, once the work is done
    result: Option<String>,
}

impl BatchDialog {
    pub fn new(files: Vec<PathBuf>, batch: Batch) -> Self {
        Self { files: Files::new(files), batch, changes: false, result: None }
    }

    /// The switches below the folder; the settings of the changes open below their switch.
    fn options_ui(&mut self, ui: &mut Ui) {
        let settings = &mut self.batch;
        ui.checkbox(&mut settings.overwrite, tr("Replace files that are there already"));
        ui.checkbox(&mut settings.delete_originals, tr("Move the originals to the recycle bin"));
        ui.checkbox(&mut settings.keep_date, tr("Keep the date of the files"));
        ui.checkbox(&mut settings.changes.on, tr("Change the pictures too"));
        if settings.changes.on {
            ui.indent("changes", |ui| {
                if ui.button(if self.changes { tr("Hide the changes") } else { tr("Set the changes …") }).clicked() {
                    self.changes = !self.changes;
                }
                if self.changes {
                    Self::changes(ui, &mut settings.changes);
                }
            });
        }
    }

    /// Starts the work in the background; true when the list is empty and the window stays.
    fn start(&mut self, app: &mut App) -> bool {
        if self.files.list.is_empty() {
            return true;
        }
        let (files, batch, progress) =
            (std::mem::take(&mut self.files.list), self.batch.clone(), Arc::new(Progress::default()));
        let (count, rotate) = (files.len(), app.conf.rotate_exif);
        app.run_in_background_with_progress(tr("Working …"), Some((progress.clone(), count)), move || {
            batch.run(&files, rotate, &progress);
            Box::new(move |app| {
                app.run(Command::Refresh);
                let mut lines = progress.lines();
                let failed = progress.failed.load(Relaxed);
                lines.insert(0, tf("Done: {}, not possible: {}", &[&(progress.done.load(Relaxed) - failed), &failed]));
                let mut dialog = BatchDialog::new(Vec::new(), batch);
                dialog.result = Some(lines.join("\n"));
                app.open_dialog(dialog);
            })
        });
        false
    }

    fn changes(ui: &mut Ui, changes: &mut batch::Changes) {
        ui.checkbox(&mut changes.resize, tr("Resize"));
        if changes.resize {
            ui.indent("resize", |ui| resize_ui(ui, &mut changes.size, None));
        }
        ui.checkbox(&mut changes.crop, tr("Crop"));
        if changes.crop {
            ui.indent("crop", |ui| {
                ui.horizontal_wrapped(|ui| {
                    number_field(ui, tr("Width"), &mut changes.crop_size[0], 1..=60_000);
                    ui.label("×");
                    number_field(ui, tr("Height"), &mut changes.crop_size[1], 1..=60_000);
                    corner(ui, tr("Place"), &mut changes.crop_corner);
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("Distance to the corner"));
                    number_field(ui, tr("Distance from the side"), &mut changes.crop_at[0], -60_000..=60_000);
                    number_field(ui, tr("Distance from above or below"), &mut changes.crop_at[1], -60_000..=60_000);
                });
            });
        }
        ui.checkbox(&mut changes.trim, tr("Crop borders by itself"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Rotate"));
            choice(
                ui,
                tr("Rotate"),
                &mut changes.quarter_turns,
                &[(0, mark("Not at all")), (1, mark("To the right")), (2, "180°"), (3, mark("To the left"))],
            );
        });
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut changes.flip_h, tr("Flip horizontally"));
            ui.checkbox(&mut changes.flip_v, tr("Flip vertically"));
        });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut changes.auto, tr("Adjust by itself"));
            ui.checkbox(&mut changes.gray, tr("Greyscale"));
            ui.checkbox(&mut changes.negative, tr("Negative"));
        });
        colors_ui(ui, &mut changes.colors);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Sharpen"));
            number_field(ui, tr("Sharpen"), &mut changes.sharpen, 0..=99);
            ui.label(tr("Blur"));
            number_field(ui, tr("Blur"), &mut changes.blur, 0..=99);
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Number of colours"));
            choice(
                ui,
                tr("Number of colours"),
                &mut changes.color_count,
                &[(0, mark("All")), (256, "256"), (16, "16"), (2, mark("2 (black and white)"))],
            );
        });
        ui.separator();
        ui.checkbox(&mut changes.canvas, tr("Canvas size"));
        if changes.canvas {
            ui.indent("canvas", |ui| canvas_ui(ui, &mut changes.canvas_margins, &mut changes.background));
        }
        ui.checkbox(&mut changes.text, tr("Insert text"));
        if changes.text {
            ui.indent("text", |ui| text_ui(ui, &mut changes.text_options));
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Picture on top"));
            if ui
                .button(if changes.overlay.as_os_str().is_empty() {
                    tr("Choose …").to_string()
                } else {
                    file_name(&changes.overlay)
                })
                .clicked()
            {
                changes.overlay =
                    rfd::FileDialog::new().add_filter(tr("Pictures"), &img::endings()).pick_file().unwrap_or_default();
            }
            if !changes.overlay.as_os_str().is_empty() {
                corner(ui, tr("Place"), &mut changes.overlay_corner);
                with_spoken_name(
                    ui.add(DragValue::new(&mut changes.overlay_percent).range(1..=100).suffix(" %")),
                    tr("Opacity"),
                );
            }
        });
    }
}

impl Dialog for BatchDialog {
    fn title(&self) -> String {
        tr("Convert or rename many").into()
    }

    fn width(&self) -> f32 {
        600.0
    }

    fn drop_files(&mut self, ctx: &egui::Context, paths: &mut Vec<PathBuf>) -> bool {
        // the report has no list to show them in
        if self.result.is_none() {
            self.files.add(ctx, std::mem::take(paths));
        }
        true
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        if let Some(report) = &self.result {
            return report_ui(ui, report);
        }
        ui.horizontal_wrapped(|ui| {
            for (mode, label) in [
                (Mode::Convert, tr("Convert")),
                (Mode::ConvertRename, tr("Convert and rename")),
                (Mode::Rename, tr("Rename")),
            ] {
                ui.radio_value(&mut self.batch.mode, mode, label);
            }
        });
        self.files.show(ui, 130.0);
        ui.separator();
        if self.batch.mode != Mode::Rename {
            format_ui(ui, &mut self.batch);
        }
        if self.batch.mode != Mode::Convert {
            naming_ui(ui, &mut self.batch, &self.files.list);
        }
        folder_ui(ui, &mut self.batch.folder);
        if self.batch.mode != Mode::Rename {
            self.options_ui(ui);
        }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        if self.result.is_some() {
            return !main_button(ui, tr("Close"));
        }
        let blocked = self.files.blocked(1, mark("Pick at least one picture first."));
        match answer_if(ui, tr("Start"), blocked) {
            None => true,
            Some(yes) => {
                app.conf.batch = self.batch.clone();
                yes && self.start(app)
            }
        }
    }
}

/// The result of a run.
fn report_ui(ui: &mut Ui, report: &str) {
    ScrollArea::vertical().max_height(list_height(ui, 360.0, 150.0)).auto_shrink(false).show(ui, |ui| {
        scroll_with_keys(ui);
        // one text: a line for a file can take several rows, and egui keeps the layout from frame to frame
        ui.label(report);
    });
}

/// The format and its settings.
fn format_ui(ui: &mut Ui, batch: &mut Batch) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Format"));
        let selected_name = FORMATS.iter().find(|entry| entry.0 == batch.format).map_or("", |entry| entry.1);
        let combo =
            egui::ComboBox::from_id_salt("format").selected_text(selected_name).height(400.0).show_ui(ui, |ui| {
                for (end, name) in FORMATS {
                    ui.selectable_value(&mut batch.format, end.to_string(), format!("{name}  (.{end})"));
                }
            });
        with_spoken_name(combo.response, tr("Format"));
    });
    save_options(ui, &batch.format.clone(), &mut batch.save);
}

/// The new name pattern and its numbers; the first file shows how it will look.
fn naming_ui(ui: &mut Ui, batch: &mut Batch, files: &[PathBuf]) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("New name"));
        with_spoken_name(ui.add(TextEdit::singleline(&mut batch.pattern).desired_width(220.0)), tr("New name"))
            .on_hover_text(tr(
                "### number, * old name, $W width, $H height, $T(%Y-%m-%d) file date, $E36867 date taken",
            ));
        ui.label(tr("from"));
        number_field(ui, tr("First number"), &mut batch.first_number, 0..=9_999_999);
        ui.label("+");
        number_field(ui, tr("Step"), &mut batch.number_step, 1..=1000);
    });
    if let Some(file) = files.first() {
        ui.label(
            RichText::new(format!(
                "{} {} {}",
                file_name(file),
                icon::ARROW_RIGHT,
                file_name(&batch.target(file, None, (0, 0), 0, files.len()))
            ))
            .weak(),
        );
    }
}

/// The folder for the results; empty means the folder of each file.
fn folder_ui(ui: &mut Ui, folder: &mut PathBuf) {
    ui.horizontal(|ui| {
        ui.label(tr("Into the folder"));
        let here = tr("of each file").to_string();
        let text = if folder.as_os_str().is_empty() { here } else { folder.display().to_string() };
        if ui.add(egui::Button::new(format!("{}  {text}", icon::FOLDER)).truncate()).clicked()
            && let Some(chosen) = pick_folder(folder.as_path())
        {
            *folder = chosen;
        }
        if !folder.as_os_str().is_empty() && sign_button(ui, true, icon::X, tr("Use the folder of each file")) {
            *folder = PathBuf::new();
        }
    });
}

/// Joins pictures or puts them into one file with several pages.
#[derive(Default)]
pub struct Join {
    files: Files,
    layout: u8,
}

impl Dialog for Join {
    fn title(&self) -> String {
        tr("Join pictures").into()
    }

    fn width(&self) -> f32 {
        500.0
    }

    fn drop_files(&mut self, ctx: &egui::Context, paths: &mut Vec<PathBuf>) -> bool {
        self.files.add(ctx, std::mem::take(paths));
        true
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        self.files.show(ui, 200.0);
        ui.separator();
        ui.radio_value(&mut self.layout, 0, tr("Side by side in one picture"));
        ui.radio_value(&mut self.layout, 1, tr("Below each other in one picture"));
        ui.radio_value(&mut self.layout, 2, tr("As pages of one TIFF file"));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let blocked = self.files.blocked(2, mark("Pick at least two pictures first."));
        match answer_if(ui, tr("Join"), blocked) {
            None => true,
            Some(false) => false,
            Some(true) => {
                let (files, how, rotate, opt) =
                    (self.files.list.clone(), self.layout, app.conf.rotate_exif, app.conf.save_options.clone());
                if how < 2 {
                    app.save_changes_then(move |app| {
                        app.run_in_background(tr("Working …"), move || {
                            let result = cli::load_and_join(&files, how == 1, rotate);
                            Box::new(move |app| match result {
                                Ok(picture) => app.show_unsaved_picture(picture, "panorama"),
                                Err(error) => app.error(error),
                            })
                        })
                    });
                    return false;
                }
                let Some(to) =
                    rfd::FileDialog::new().add_filter("TIFF", &["tif"]).set_file_name("pages.tif").save_file()
                else {
                    return true;
                };
                app.run_in_background(tr("Saving …"), move || {
                    let result = join_pages(&files, &to, &opt, rotate);
                    Box::new(move |app| match result {
                        Ok(()) => app.save_changes_then(move |app| app.open(&to)),
                        Err(error) => app.error(error),
                    })
                });
                false
            }
        }
    }
}

/// Puts all pages of the files into one TIFF file.
fn join_pages(files: &[PathBuf], to: &Path, options: &SaveOptions, rotate: bool) -> Result<(), String> {
    let mut all_pages = Vec::new();
    for file in files {
        let pages = batch::load(file, 0, rotate).and_then(|doc| batch::all_frames(&doc, &[], rotate));
        all_pages.extend(pages.map_err(|error| batch::with_name(file, &error))?);
    }
    img::save(&all_pages, to, options, None)
}

pub struct Search {
    folder: PathBuf,
    text: String,
    with_subfolders: bool,
    fresh: bool,
    found: Files,
    running: Option<(Arc<std::sync::atomic::AtomicBool>, Receiver<Found>)>,
}

impl Search {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, text: String::new(), with_subfolders: true, fresh: true, found: Files::default(), running: None }
    }

    fn start(&mut self, ctx: &egui::Context) {
        // a search still running is stopped, or its names would mix into this one
        if let Some((stop, _)) = self.running.take() {
            stop.store(true, Relaxed);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.found = Files::default();
        self.running = Some((stop.clone(), rx));
        let (folder, text, deep, ctx) =
            (self.folder.clone(), self.text.to_lowercase(), self.with_subfolders, ctx.clone());
        std::thread::spawn(move || {
            if let Err(error) = std::fs::read_dir(&folder) {
                let _ = tx.send(Err(crate::folder_error(&folder, &error)));
            }
            let mut folders = vec![folder];
            while let Some(current_folder) = folders.pop() {
                if !search_folder(&current_folder, &text, deep, &stop, &tx, &mut folders) {
                    return;
                }
                ctx.request_repaint();
            }
            drop(tx);
            ctx.request_repaint();
        });
    }

    /// Moves the names that the search thread has found so far into the list.
    fn take_found(&mut self) {
        if let Some((_, rx)) = &self.running {
            loop {
                match rx.try_recv() {
                    Ok(found) => self.found.take(found),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        self.running = None;
                        // where nobody could look, nobody knows
                        if self.found.unreadable.is_empty() {
                            self.found.empty_text = tr("Nothing found");
                        }
                        break;
                    }
                }
            }
        }
    }

    /// The name field and the search button; true when a search starts.
    fn query_ui(&mut self, ui: &mut Ui) -> bool {
        let mut go = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Name contains"));
            let response = with_spoken_name(
                ui.add(TextEdit::singleline(&mut self.text).desired_width(200.0)),
                tr("Name contains"),
            );
            if std::mem::take(&mut self.fresh) {
                response.request_focus();
            }
            go = main_button(ui, tr("Search"));
            if self.running.is_some() {
                ui.spinner();
            }
        });
        go
    }
}

/// Looks through one folder and sends the pictures found; false when the search must end.
fn search_folder(
    folder: &Path,
    text: &str,
    deep: bool,
    stop: &std::sync::atomic::AtomicBool,
    tx: &std::sync::mpsc::Sender<Found>,
    folders: &mut Vec<PathBuf>,
) -> bool {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        if stop.load(Relaxed) {
            return false;
        }
        // links are left out, because they can lead in circles
        let (path, is_folder) = (entry.path(), entry.file_type().is_ok_and(|file_type| file_type.is_dir()));
        if is_folder && deep {
            folders.push(path);
        } else if !is_folder
            && (img::is_picture(&path) || crate::media::is_media(&path))
            && file_name(&path).to_lowercase().contains(text)
            && tx.send(Ok(path)).is_err()
        {
            return false;
        }
    }
    true
}

impl Drop for Search {
    fn drop(&mut self) {
        if let Some((stop, _)) = &self.running {
            stop.store(true, Relaxed);
        }
    }
}

impl Dialog for Search {
    fn title(&self) -> String {
        tr("Search files").into()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        self.take_found();
        let go = self.query_ui(ui);
        ui.horizontal(|ui| {
            ui.label(tr("In the folder"));
            if ui.add(egui::Button::new(format!("{}  {}", icon::FOLDER, self.folder.display())).truncate()).clicked()
                && let Some(folder) = pick_folder(&self.folder)
            {
                self.folder = folder;
            }
        });
        ui.checkbox(&mut self.with_subfolders, tr("Also in the folders inside"));
        if go {
            self.start(&app.ctx.clone());
        }
        self.found.show(ui, 220.0);
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let has_found = !self.found.list.is_empty();
        if ui.add_enabled(has_found, egui::Button::new(tr("View all"))).clicked() {
            let (list, index) = (self.found.list.clone(), self.found.current.unwrap_or(0));
            app.save_changes_then(move |app| app.set_list(list, index));
            return false;
        }
        if ui.add_enabled(has_found, egui::Button::new(tr("Convert or rename many …"))).clicked() {
            app.open_dialog(BatchDialog::new(self.found.list.clone(), app.conf.batch.clone()));
            return false;
        }
        !button(ui, tr("Close"))
    }
}

// ---- information ----

pub struct Info {
    facts: Vec<(&'static str, String)>,
    exif: Vec<(String, String)>,
    colors: Option<usize>,
}

impl Info {
    pub fn new(app: &App) -> Self {
        let mut info = Self { facts: Vec::new(), exif: Vec::new(), colors: None };
        let (Some(doc), Some(picture)) = (&app.doc, app.image()) else { return info };
        let (width, height) = picture.dimensions();
        let file_facts = batch::FileFacts::of_doc(doc, app.position, app.files.len().max(1), 0);
        let mut put = |key, value: String| info.facts.push((key, value));
        put(tr("File"), file_name(&doc.path));
        put(tr("Folder"), doc.path.parent().map_or(String::new(), |parent| parent.display().to_string()));
        put(tr("Format"), doc.format.clone());
        put(
            tr("Size"),
            batch::in_language(&format!(
                "{width} × {height}  ({:.2} MP, {:.3})",
                width as f64 * height as f64 / 1e6,
                width as f64 / height as f64
            )),
        );
        put(tr("Colours of the file"), format!("{} BPP", doc.bpp));
        let (page, pages) = app.page_and_count();
        if pages > 1 {
            put(tr("Page"), format!("{} / {pages}", page + 1));
        }
        put(tr("File size"), format!("{}  ({} B)", batch::file_size(doc.bytes), doc.bytes));
        put(tr("In memory"), batch::file_size(app.frames.iter().map(|frame| frame.0.len() as u64).sum()));
        put(tr("Place in the folder"), app.place());
        put(tr("Date changed"), batch::fill_pattern(&format!("$T({})", tr("%Y-%m-%d %H:%M")), &file_facts));
        put(tr("Loaded in"), format!("{} ms", doc.load_ms));
        // the numbers from left to right are the time and the lens; the long list is below
        info.exif = doc.exif.as_deref().map(img::exif_entries).unwrap_or_default();
        info
    }
}

impl Dialog for Info {
    fn title(&self) -> String {
        tr("Information").into()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        // the folder may still be on its way when the window opens
        for (_, place) in self.facts.iter_mut().filter(|fact| fact.0 == tr("Place in the folder")) {
            *place = app.place();
        }
        let row = |ui: &mut Ui, key: &str, value: &str| {
            ui.label(RichText::new(key).weak());
            ui.add(egui::Label::new(value).wrap().selectable(true));
            ui.end_row();
        };
        Grid::new("facts").num_columns(2).spacing([step::L, step::XS]).max_col_width(350.0).show(ui, |ui| {
            for (key, value) in &self.facts {
                row(ui, key, value);
            }
            ui.label(RichText::new(tr("Different colours")).weak());
            match self.colors {
                Some(count) => _ = ui.label(count.to_string()),
                None => {
                    if ui.button(tr("Count")).clicked() {
                        self.colors = app.image().map(|picture| ops::count_colors(picture));
                    }
                }
            }
            ui.end_row();
        });
        if !self.exif.is_empty() {
            ui.collapsing(tf("Camera information ({})", &[&self.exif.len()]), |ui| {
                Grid::new("exif").num_columns(2).striped(true).max_col_width(320.0).show(ui, |ui| {
                    for (key, value) in &self.exif {
                        row(ui, key, value);
                    }
                });
            });
        }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        !main_button(ui, tr("Close")) && !app.conf.keys.is_pressed(ui, Command::Info)
    }
}

pub struct Histogram {
    counts: [[u32; 256]; 4],
    shown: [bool; 4],
}

impl Histogram {
    pub fn new(app: &App) -> Self {
        Self {
            counts: app.image().map_or([[0; 256]; 4], |picture| ops::histogram(picture)),
            shown: [true, true, true, false],
        }
    }
}

impl Dialog for Histogram {
    fn title(&self) -> String {
        tr("Histogram").into()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width().min(512.0), 220.0), Sense::hover());
        let wide = rect.width() / 256.0;
        let painter = ui.painter_at(rect);
        // look: the curves need a dark ground
        painter.rect_filled(rect, 4.0, Color32::from_gray(24));
        // look: the colours of the channels
        let colors = [
            Color32::from_rgb(230, 60, 60),
            Color32::from_rgb(60, 200, 80),
            Color32::from_rgb(80, 120, 255),
            Color32::from_gray(200),
        ];
        // single colours like a white background would press everything else flat
        let mut all_counts: Vec<u32> =
            (0..4).filter(|&channel| self.shown[channel]).flat_map(|channel| self.counts[channel]).collect();
        all_counts.sort_unstable();
        let most = all_counts.get(all_counts.len() * 99 / 100).copied().unwrap_or(1).max(1) as f32;
        for channel in (0..4).filter(|&channel| self.shown[channel]) {
            for (x, &count) in self.counts[channel].iter().enumerate() {
                let x = rect.left() + x as f32 * wide;
                let y = rect.bottom() - (count as f32 / most).min(1.0) * (rect.height() - 4.0);
                painter.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(x, y), egui::pos2(x + wide, rect.bottom())),
                    0.0,
                    colors[channel].gamma_multiply(0.55),
                );
            }
        }
        let hovered_level = response.hover_pos().map(|pos| ((pos.x - rect.left()) / wide).clamp(0.0, 255.0) as usize);
        ui.label(hovered_level.map_or(" ".into(), |level| {
            format!(
                "{level}:   R {}   G {}   B {}",
                self.counts[0][level], self.counts[1][level], self.counts[2][level]
            )
        }));
        ui.horizontal_wrapped(|ui| {
            for (i, label) in [tr("Red"), tr("Green"), tr("Blue"), tr("Brightness")].into_iter().enumerate() {
                ui.checkbox(&mut self.shown[i], label);
            }
        });
    }
}

pub struct Hex {
    data: Vec<u8>,
    name: String,
}

impl Hex {
    pub fn new(path: &Path) -> Self {
        use std::io::Read;
        let mut data = Vec::new();
        // ponytail: the first 16 MB; reading on demand if someone needs more
        let _ = std::fs::File::open(path).and_then(|file| file.take(16 << 20).read_to_end(&mut data));
        Self { data, name: file_name(path) }
    }
}

impl Dialog for Hex {
    fn title(&self) -> String {
        self.name.clone()
    }

    fn width(&self) -> f32 {
        620.0
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        ScrollArea::both().auto_shrink(false).max_height(list_height(ui, 420.0, 150.0)).show_rows(
            ui,
            16.0,
            self.data.len().div_ceil(16),
            |ui, rows| {
                scroll_with_keys(ui);
                for row in rows {
                    let bytes = &self.data[row * 16..(row * 16 + 16).min(self.data.len())];
                    let hex: String = bytes.iter().map(|byte| format!("{byte:02X} ")).collect();
                    let text: String =
                        bytes.iter().map(|&byte| if (32..127).contains(&byte) { byte as char } else { '.' }).collect();
                    let line = RichText::new(format!("{:08X}  {hex:<48} {text}", row * 16)).monospace();
                    ui.add(egui::Label::new(line).extend());
                }
            },
        );
    }
}

/// The text that was read from a picture. It can be corrected before it is copied.
pub struct FoundText(pub String);

impl Dialog for FoundText {
    fn title(&self) -> String {
        tr("Recognize text").into()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        let field = TextEdit::multiline(&mut self.0).desired_rows(12).desired_width(f32::INFINITY);
        with_spoken_name(ui.add(field), tr("Text"));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        if main_button(ui, tr("Copy")) {
            app.ctx.copy_text(self.0.clone());
        }
        !button(ui, tr("Close"))
    }
}

/// The options of the command line.
pub struct CommandLine;

impl Dialog for CommandLine {
    fn title(&self) -> String {
        tr("Command line").into()
    }

    fn width(&self) -> f32 {
        700.0
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        ui.add(egui::Label::new(RichText::new(cli::HELP).monospace()).selectable(true));
        scroll_with_keys(ui);
    }
}

const WHEELS: &[(Wheel, &str)] = &[
    (Wheel::Browse, mark("Browse, move large pictures")),
    (Wheel::Zoom, mark("Zoom")),
    (Wheel::Move, mark("Move the picture")),
];

const DRAGS: &[(MouseDrag, &str)] =
    &[(MouseDrag::Select, mark("Draw a selection")), (MouseDrag::Move, mark("Move the picture"))];

const SELECTION_CLICKS: &[(bool, &str)] =
    &[(true, mark("Fit it to the window")), (false, mark("Remove the selection"))];

const DOUBLE_CLICKS: &[(DoubleClick, &str)] = &[
    (DoubleClick::Fullscreen, mark("Full screen")),
    (DoubleClick::Original, mark("100 %")),
    (DoubleClick::FitWindow, mark("Fit to window")),
    (DoubleClick::Thumbs, mark("Thumbnails")),
    (DoubleClick::Nothing, mark("Nothing")),
];

/// Names on the left, what belongs to them on the right. `rows` gets the width of the names.
fn name_grid(ui: &mut Ui, id: &str, rows: impl FnOnce(&mut Ui, f32)) {
    let width = 250.0_f32.min(ui.available_width() * 0.45);
    Grid::new(id).num_columns(2).striped(true).min_col_width(width).show(ui, |ui| rows(ui, width));
}

/// The name of a row in a `name_grid`. A long one takes a second line: the grid alone would keep the width it had in a
/// larger window.
fn name_ui(ui: &mut Ui, width: f32, name: &str) {
    ui.scope(|ui| {
        ui.set_max_width(width);
        ui.add(egui::Label::new(name).wrap());
    });
}

/// What the mouse does over a picture, each with a list to choose from.
fn mouse_ui(app: &mut App, ui: &mut Ui) {
    fn row<T: PartialEq + Copy>(ui: &mut Ui, width: f32, name: &str, current: &mut T, choices: &[(T, &'static str)]) {
        name_ui(ui, width, name);
        let combo = egui::ComboBox::from_id_salt(name).width(200.0_f32.min(ui.available_width())).truncate();
        choose(ui, combo, name, current, choices);
        ui.end_row();
    }
    let before = (app.conf.wheel(), app.conf.mouse);
    let (mut wheel, mut mouse) = before;
    ui.label(crate::ui::bold(tr("Mouse")));
    name_grid(ui, "mouse", |ui, width| {
        row(ui, width, tr("Wheel"), &mut wheel, WHEELS);
        row(ui, width, tr("Ctrl and wheel"), &mut mouse.ctrl_wheel, WHEELS);
        row(ui, width, tr("Drag with the left button"), &mut mouse.left_drag, DRAGS);
        row(ui, width, tr("Drag with the right button"), &mut mouse.right_drag, DRAGS);
        row(ui, width, tr("Click into the selection"), &mut mouse.click_fits_selection, SELECTION_CLICKS);
        row(ui, width, tr("Double click"), &mut mouse.double_click, DOUBLE_CLICKS);
    });
    if before != (wheel, mouse) {
        app.conf.set_wheel(wheel);
        app.conf.mouse = mouse;
        app.store_settings();
    }
}

/// What the mouse does, and all keys; a click on a key changes it.
#[derive(Default)]
pub struct KeysAndMouse {
    /// The command that waits for a key, and which of its keys the new one replaces.
    waiting: Option<(Command, usize)>,
    /// Which command lost its key by the last change.
    note: String,
}

impl KeysAndMouse {
    /// Gives the waiting command the key that is pressed.
    fn take_key(&mut self, app: &mut App, ui: &Ui) {
        let Some((command, place)) = self.waiting else { return };
        let Some(shortcut) = keys::take_pressed(ui) else { return };
        self.waiting = None;
        let mut own = app.conf.keys.of(command);
        if keys::is_fixed(shortcut) || own.contains(&shortcut) {
            return;
        }
        if let Some(loser) = app.conf.keys.command_of(shortcut) {
            self.note = tf("{} was taken from: {}", &[&keys::text(shortcut), &keys::label(loser)]);
        }
        match own.get_mut(place) {
            Some(old) => *old = shortcut,
            None => own.push(shortcut),
        }
        app.conf.keys.set(command, &own);
        app.store_settings();
    }

    /// The keys of one command as buttons.
    fn command_ui(&mut self, app: &mut App, ui: &mut Ui, name: &str, command: Command) {
        let mut own = app.conf.keys.of(command);
        let waiting = self.waiting.filter(|waiting| waiting.0 == command).map(|waiting| waiting.1);
        for (place, &shortcut) in own.iter().enumerate() {
            let text = if waiting == Some(place) { "…".into() } else { keys::text(shortcut) };
            let key_button = egui::Button::selectable(waiting == Some(place), &text).frame_when_inactive(true);
            let response = ui.add_enabled(!keys::is_fixed(shortcut), key_button);
            if with_spoken_name(response, &format!("{name}: {text}")).clicked() {
                self.wait_for(command, place);
            }
        }
        if waiting == Some(own.len()) {
            _ = ui.selectable_label(true, "…");
        }
        let sign = |ui: &mut Ui, sign: &str, tip: &str| {
            let response = ui.add(egui::Button::new(sign).frame_when_inactive(false));
            with_spoken_name(response, &format!("{name}: {tip}")).on_hover_text(tip).clicked()
        };
        match waiting {
            Some(place) if place < own.len() => {
                if sign(ui, icon::TRASH, tr("Remove")) {
                    own.remove(place);
                    self.waiting = None;
                    app.conf.keys.set(command, &own);
                    app.store_settings();
                }
            }
            Some(_) => {}
            None => {
                if sign(ui, icon::PLUS, tr("Add a key")) {
                    self.wait_for(command, own.len());
                }
            }
        }
        if app.conf.keys.is_changed(command) && sign(ui, icon::ARROW_COUNTER_CLOCKWISE, tr("Reset")) {
            *self = Self::default();
            app.conf.keys.reset(command);
            app.store_settings();
        }
    }

    fn wait_for(&mut self, command: Command, place: usize) {
        *self = Self { waiting: Some((command, place)), note: String::new() };
    }

    /// The list; `around` is the height of everything else in the window.
    fn list_ui(&mut self, app: &mut App, ui: &mut Ui, around: f32) {
        ui.label(crate::ui::bold(if self.waiting.is_some() {
            tr("Press the new key. Esc cancels.")
        } else if self.note.is_empty() {
            tr("Click a key to change it.")
        } else {
            &self.note
        }));
        ui.separator();
        ScrollArea::vertical().id_salt("keys").max_height(list_height(ui, 600.0, around)).auto_shrink(false).show(
            ui,
            |ui| {
                mouse_ui(app, ui);
                for (group, commands) in keys::GROUPS {
                    ui.add_space(step::XS);
                    ui.label(crate::ui::bold(tr(group)));
                    name_grid(ui, group, |ui, width| {
                        for &(name, command) in *commands {
                            name_ui(ui, width, tr(name));
                            ui.horizontal_wrapped(|ui| self.command_ui(app, ui, tr(name), command));
                            ui.end_row();
                        }
                    });
                }
            },
        );
    }

    /// Asks first, and comes back to `window` afterwards.
    fn reset_button(app: &mut App, ui: &mut Ui, window: impl Dialog + 'static) {
        if button(ui, tr("Reset all keys")) {
            let question = tr("Discard all changes to the keys? The mouse stays as it is.").into();
            let ask = Confirm::new(tr("Reset all keys"), question, |app| {
                app.conf.keys = Default::default();
                app.store_settings();
            });
            app.open_dialog(ask.for_good().back_to(window));
        }
    }
}

impl Dialog for KeysAndMouse {
    fn title(&self) -> String {
        tr("Keys and mouse").into()
    }

    fn width(&self) -> f32 {
        620.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        self.take_key(app, ui);
        self.list_ui(app, ui, 245.0);
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let close = main_button(ui, tr("Close"));
        Self::reset_button(app, ui, Self::default());
        !close
    }
}

// ---- changing the picture ----

pub struct Selection {
    rect: Rect,
    size: (u32, u32),
}

impl Selection {
    pub fn new(app: &App) -> Self {
        let size = app.image().map_or((1, 1), |picture| picture.dimensions());
        Self { rect: app.selection.unwrap_or([0, 0, size.0, size.1]), size }
    }
}

impl Dialog for Selection {
    fn title(&self) -> String {
        tr("Selection by numbers").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        let (width, height) = self.size;
        let [x, y, selection_width, selection_height] = &mut self.rect;
        Grid::new("selection").num_columns(4).show(ui, |ui| {
            ui.label("X");
            number_field(ui, "X", x, 0..=width - 1);
            ui.label("Y");
            number_field(ui, "Y", y, 0..=height - 1);
            ui.end_row();
            ui.label(tr("Width"));
            number_field(ui, tr("Width"), selection_width, 1..=width - *x);
            ui.label(tr("Height"));
            number_field(ui, tr("Height"), selection_height, 1..=height - *y);
            ui.end_row();
        });
        app.selection = Some(self.rect);
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        answer(ui, tr("Select")).is_none_or(|yes| {
            if !yes {
                app.selection = None;
            }
            false
        })
    }
}

/// The settings of a text; returns its field.
fn text_ui(ui: &mut Ui, text_item: &mut Text) -> egui::Response {
    let field = with_spoken_name(
        ui.add(
            TextEdit::multiline(&mut text_item.text).desired_rows(2).desired_width(f32::INFINITY).hint_text(tr("Text")),
        ),
        tr("Text"),
    );
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Size"));
        number_field(ui, tr("Size"), &mut text_item.size, 4.0..=2000.0);
        color_field(ui, tr("Text colour"), &mut text_item.color);
        let mut on = text_item.background.is_some();
        if ui.checkbox(&mut on, tr("Background")).changed() {
            text_item.background = on.then_some([0, 0, 0, 160]);
        }
        if let Some(color) = &mut text_item.background {
            color_field(ui, tr("Background"), color);
        }
    });
    ui.horizontal_wrapped(|ui| {
        corner(ui, tr("Place"), &mut text_item.corner);
        ui.label(tr("Distance"));
        number_field(ui, tr("Distance from the side"), &mut text_item.offset[0], -60_000..=60_000);
        number_field(ui, tr("Distance from above or below"), &mut text_item.offset[1], -60_000..=60_000);
    });
    ui.horizontal_wrapped(|ui| {
        let text = if text_item.font.as_os_str().is_empty() {
            tr("Font file …").to_string()
        } else {
            file_name(&text_item.font)
        };
        if ui.button(text).clicked() {
            let dialog = rfd::FileDialog::new().add_filter(tr("Fonts"), &["ttf", "otf", "ttc"]);
            let fonts = Path::new(if cfg!(windows) { r"C:\Windows\Fonts" } else { "/usr/share/fonts" });
            text_item.font = dialog.set_directory(fonts).pick_file().unwrap_or_default();
        }
    });
    field
}

pub struct InsertText {
    text: Text,
    fresh: bool,
}

impl InsertText {
    pub fn new(selection: Option<Rect>) -> Self {
        let mut text = Text::default();
        if let Some([.., height]) = selection {
            // the selection says where and how large; the text begins at its corner
            text.offset = [0, 0];
            text.size = (height as f32 * 0.7).max(8.0);
        }
        Self { text, fresh: true }
    }
}

/// Shows what an operation would do.
fn preview(app: &mut App, op: Op) {
    if app.preview.as_ref() != Some(&op) {
        app.preview = Some(op);
    }
}

fn finish(app: &mut App, done: Option<bool>, op: impl FnOnce() -> Op) -> bool {
    if done == Some(true) {
        app.preview = None;
        app.apply(op());
    }
    done.is_none()
}

impl Dialog for InsertText {
    fn title(&self) -> String {
        tr("Insert text").into()
    }

    fn at_side(&self) -> bool {
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        let field = text_ui(ui, &mut self.text);
        if std::mem::take(&mut self.fresh) {
            field.request_focus();
        }
        // the preview knows only the part shown, so it is right when the whole picture can be seen
        if self.text.text.is_empty() {
            app.preview = None;
        } else {
            preview(app, Op::Text(self.text.clone()));
        }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let blocked = self.text.text.is_empty().then(|| tr("Type a text first."));
        let done = answer_if(ui, tr("Insert"), blocked);
        finish(app, done, || Op::Text(self.text.clone()))
    }
}

pub struct Overlay {
    file: PathBuf,
    corner: u8,
    at: [i32; 2],
    percent: u8,
}

impl Default for Overlay {
    fn default() -> Self {
        Self { file: PathBuf::new(), corner: 3, at: [20, 20], percent: 100 }
    }
}

impl Dialog for Overlay {
    fn title(&self) -> String {
        tr("Insert picture").into()
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        let text = if self.file.as_os_str().is_empty() { tr("Choose …").to_string() } else { file_name(&self.file) };
        if ui.button(text).clicked()
            && let Some(file) = rfd::FileDialog::new().add_filter(tr("Pictures"), &img::endings()).pick_file()
        {
            self.file = file;
        }
        ui.horizontal_wrapped(|ui| {
            corner(ui, tr("Place"), &mut self.corner);
            ui.label(tr("Distance"));
            number_field(ui, tr("Distance from the side"), &mut self.at[0], -60_000..=60_000);
            number_field(ui, tr("Distance from above or below"), &mut self.at[1], -60_000..=60_000);
        });
        slider_row(ui, tr("Opacity"), Slider::new(&mut self.percent, 1..=100).suffix(" %"));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let blocked = self.file.as_os_str().is_empty().then(|| tr("Pick a picture first."));
        let done = answer_if(ui, tr("Insert"), blocked);
        finish(app, done, || Op::Overlay {
            file: self.file.clone(),
            corner: self.corner,
            at: self.at,
            percent: self.percent,
        })
    }
}

pub struct NewPicture {
    pub size: [u32; 2],
    back: [u8; 4],
}

impl Default for NewPicture {
    fn default() -> Self {
        Self { size: [800, 600], back: [255; 4] }
    }
}

impl Dialog for NewPicture {
    fn title(&self) -> String {
        tr("New picture").into()
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        row(ui, tr("Width"), |ui| number_field(ui, tr("Width"), &mut self.size[0], 1..=30_000));
        row(ui, tr("Height"), |ui| number_field(ui, tr("Height"), &mut self.size[1], 1..=30_000));
        row(ui, tr("Colour"), |ui| color_field(ui, tr("Colour"), &mut self.back));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        match answer(ui, tr("Create")) {
            Some(true) => {
                if img::check_size(self.size[0], self.size[1]).is_err() {
                    app.error(tr("The picture would be too large."));
                    return true;
                }
                let picture = image::RgbaImage::from_pixel(self.size[0], self.size[1], image::Rgba(self.back));
                app.save_changes_then(move |app| app.show_unsaved_picture(picture, "new"));
                false
            }
            reply => reply.is_none(),
        }
    }
}

/// A small copy of the picture for changes that also change its size.
#[derive(Default)]
struct Sketch {
    small: Option<(image::RgbaImage, f32)>,
    shown: Option<(Op, egui::TextureHandle)>,
}

impl Sketch {
    fn show(&mut self, app: &App, ui: &mut Ui, op: &Op) {
        let Some(picture) = app.image() else { return };
        let (small, scale) = self.small.get_or_insert_with(|| {
            let shrunk = ops::shrink(picture, 520);
            let scale = shrunk.width() as f32 / picture.width() as f32;
            (shrunk, scale)
        });
        if self.shown.as_ref().is_none_or(|shown| shown.0 != *op) {
            let mut copy = small.clone();
            if op.scaled(*scale).run(&mut copy, None).is_err() {
                return;
            }
            let color_image =
                egui::ColorImage::from_rgba_unmultiplied([copy.width() as usize, copy.height() as usize], &copy);
            self.shown = Some((op.clone(), ui.ctx().load_texture("sketch", color_image, egui::TextureOptions::LINEAR)));
        }
        if let Some((_, texture)) = &self.shown {
            ui.vertical_centered(|ui| {
                ui.add(egui::Image::new(texture).max_size(vec2(ui.available_width(), 260.0)).alt_text(tr("Preview")))
            });
        }
    }
}

pub struct Turn {
    degrees: f32,
    back: [u8; 4],
    sketch: Sketch,
}

impl Default for Turn {
    fn default() -> Self {
        Self { degrees: 0.0, back: [255; 4], sketch: Sketch::default() }
    }
}

impl Turn {
    fn op(&self) -> Op {
        Op::Turn { degrees: self.degrees, back: self.back }
    }
}

impl Dialog for Turn {
    fn title(&self) -> String {
        tr("Rotate by angle").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            with_spoken_name(
                slider(ui, Slider::new(&mut self.degrees, -180.0..=180.0).suffix("°").max_decimals(2)),
                tr("Angle"),
            );
            ui.label(tr("Background"));
            color_field(ui, tr("Background"), &mut self.back);
        });
        let op = self.op();
        self.sketch.show(app, ui, &op);
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        finish(app, answer(ui, tr("Rotate")), || self.op())
    }
}

/// The settings for a new size; `now` is the size it has, when it is known.
fn resize_ui(ui: &mut Ui, resize: &mut Resize, now: Option<(u32, u32)>) {
    ui.horizontal_wrapped(|ui| {
        ui.radio_value(&mut resize.side, Side::Both, tr("Width and height"));
        ui.radio_value(&mut resize.side, Side::Long, tr("Long side"));
        ui.radio_value(&mut resize.side, Side::Short, tr("Short side"));
    });
    ui.horizontal_wrapped(|ui| size_fields_ui(ui, resize, now));
    if resize.side == Side::Both {
        ui.checkbox(&mut resize.keep_ratio, tr("Keep the proportions"));
        if now.is_none() {
            ui.label(RichText::new(tr("0 lets the program work out this side.")).weak());
        }
    }
    if now.is_none() {
        ui.checkbox(&mut resize.no_larger, tr("Do not make small pictures larger"));
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Method"));
        choice(ui, tr("Method"), &mut resize.filter, ops::FILTERS);
    });
    ui.checkbox(&mut resize.sharpen, tr("Sharpen afterwards"));
}

/// The width and height fields of a new size, with the unit switch.
fn size_fields_ui(ui: &mut Ui, resize: &mut Resize, now: Option<(u32, u32)>) {
    let most = if resize.percent { 10_000.0 } else { 60_000.0 };
    let width_response = number_field(ui, tr("Width"), &mut resize.width, 0.0..=most);
    if resize.side == Side::Both {
        ui.label("×");
        let height_response = number_field(ui, tr("Height"), &mut resize.height, 0.0..=most);
        keep_proportions(resize, now, &width_response, &height_response);
        percent_ui(ui, resize, now);
    } else {
        resize.percent = false;
        ui.label(tr("pixels"));
    }
}

/// One number follows the other when the proportions are kept.
fn keep_proportions(
    resize: &mut Resize,
    now: Option<(u32, u32)>,
    width_response: &egui::Response,
    height_response: &egui::Response,
) {
    if let (true, Some((width, height))) = (resize.keep_ratio, now) {
        let ratio = if resize.percent { 1.0 } else { height as f32 / width as f32 };
        if width_response.changed() {
            resize.height = (resize.width * ratio).round();
        } else if height_response.changed() {
            resize.width = (resize.height / ratio).round();
        }
    }
}

/// The switch between pixels and percent; a change resets the size.
fn percent_ui(ui: &mut Ui, resize: &mut Resize, now: Option<(u32, u32)>) {
    let mut percent = resize.percent;
    ui.selectable_value(&mut percent, false, tr("pixels"));
    ui.selectable_value(&mut percent, true, "%");
    if percent != resize.percent {
        resize.percent = percent;
        (resize.width, resize.height) = match now {
            _ if percent => (100.0, 100.0),
            Some((width, height)) => (width as f32, height as f32),
            None => (1920.0, 0.0),
        };
    }
}

pub struct ResizeDialog {
    resize: Resize,
    now: (u32, u32),
}

impl ResizeDialog {
    pub fn new(app: &App) -> Self {
        let now = app.image().map_or((1, 1), |picture| picture.dimensions());
        let resize = Resize {
            width: now.0 as f32,
            height: now.1 as f32,
            percent: false,
            side: Side::Both,
            ..app.conf.resize.clone()
        };
        Self { resize, now }
    }
}

impl Dialog for ResizeDialog {
    fn title(&self) -> String {
        tr("Resize").into()
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        let (width, height) = self.now;
        ui.label(tf("Now: {}", &[&format!("{width} × {height}")]));
        ui.horizontal_wrapped(|ui| {
            for (text, factor) in [(tr("Half"), 0.5), (tr("Double"), 2.0)] {
                if ui.button(text).clicked() {
                    self.resize = Resize {
                        percent: false,
                        side: Side::Both,
                        width: (width as f32 * factor).round(),
                        height: (height as f32 * factor).round(),
                        ..self.resize.clone()
                    };
                }
            }
            for (preset_width, preset_height) in [(1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0), (3840.0, 2160.0)]
            {
                if ui.button(format!("{preset_width} × {preset_height}")).clicked() {
                    self.resize = Resize {
                        percent: false,
                        side: Side::Both,
                        width: preset_width,
                        height: preset_height,
                        keep_ratio: true,
                        ..self.resize.clone()
                    };
                }
            }
        });
        ui.separator();
        resize_ui(ui, &mut self.resize, Some(self.now));
        let (new_width, new_height) = self.resize.target(width, height);
        ui.label(crate::ui::bold(tf("New: {}", &[&format!("{new_width} × {new_height}")])));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let done = answer(ui, tr("Resize"));
        if done == Some(true) {
            app.conf.resize = self.resize.clone();
        }
        finish(app, done, || Op::Resize(self.resize.clone()))
    }
}

fn canvas_ui(ui: &mut Ui, add: &mut [i32; 4], back: &mut [u8; 4]) {
    Grid::new("canvas").num_columns(4).show(ui, |ui| {
        for (index, text) in [tr("Left"), tr("Right"), tr("Top"), tr("Bottom")].into_iter().enumerate() {
            ui.label(text);
            number_field(ui, text, &mut add[[0, 2, 1, 3][index]], -60_000..=60_000);
            if index == 1 {
                ui.end_row();
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Colour"));
        color_field(ui, tr("Background"), back);
        ui.label(RichText::new(tr("Numbers below 0 cut off.")).weak());
    });
}

pub struct Canvas {
    add: [i32; 4],
    back: [u8; 4],
    sketch: Sketch,
}

impl Default for Canvas {
    fn default() -> Self {
        Self { add: [50; 4], back: [255; 4], sketch: Sketch::default() }
    }
}

impl Dialog for Canvas {
    fn title(&self) -> String {
        tr("Canvas size").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        canvas_ui(ui, &mut self.add, &mut self.back);
        let op = Op::Canvas { add: self.add, back: self.back };
        self.sketch.show(app, ui, &op);
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        finish(app, answer(ui, tr("Apply")), || Op::Canvas { add: self.add, back: self.back })
    }
}

pub struct FrameDialog {
    rings: Vec<(u32, [u8; 4])>,
    sketch: Sketch,
}

impl Default for FrameDialog {
    fn default() -> Self {
        Self { rings: vec![(4, [30, 30, 30, 255]), (40, [255; 4]), (2, [30, 30, 30, 255])], sketch: Sketch::default() }
    }
}

impl Dialog for FrameDialog {
    fn title(&self) -> String {
        tr("Add frame").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        for ((thickness, color), label) in self.rings.iter_mut().zip([tr("Outside"), tr("Middle"), tr("Inside")]) {
            ui.horizontal(|ui| {
                ui.add_sized(vec2(90.0, 24.0), egui::Label::new(label));
                number_field(ui, label, thickness, 0..=5000);
                color_field(ui, label, color);
            });
        }
        let op = Op::Frame(self.rings.clone());
        self.sketch.show(app, ui, &op);
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        finish(app, answer(ui, tr("Add frame")), || Op::Frame(self.rings.clone()))
    }
}

pub struct Depth {
    colors: u16,
    dither: bool,
    gray: bool,
}

impl Default for Depth {
    fn default() -> Self {
        Self { colors: 256, dither: true, gray: false }
    }
}

impl Dialog for Depth {
    fn title(&self) -> String {
        tr("Fewer colours").into()
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            for color_count in [256, 16, 2] {
                ui.radio_value(&mut self.colors, color_count, color_count.to_string());
            }
            number_field(ui, tr("Number of colours"), &mut self.colors, 2..=256);
        });
        ui.checkbox(&mut self.gray, tr("Greyscale"));
        ui.checkbox(&mut self.dither, tr("Mix neighbouring pixels (dither)"));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        finish(app, answer(ui, tr("Apply")), || Op::Depth { colors: self.colors, dither: self.dither, gray: self.gray })
    }
}

fn colors_ui(ui: &mut Ui, colors: &mut Colors) {
    // the rest is for the names and the numbers
    let slider_width = 190.0_f32.min(ui.available_width() - 180.0);
    Grid::new("colors").num_columns(2).spacing([step::M, step::XS]).show(ui, |ui| {
        ui.spacing_mut().slider_width = slider_width;
        let mut row = |label: &str, value: &mut i32, limit: i32| {
            ui.label(label);
            // a double click goes back
            if with_spoken_name(slider(ui, Slider::new(value, -limit..=limit)), label).double_clicked() {
                *value = 0;
            }
            ui.end_row();
        };
        row(tr("Brightness"), &mut colors.brightness, 255);
        row(tr("Contrast"), &mut colors.contrast, 127);
        row(tr("Saturation"), &mut colors.saturation, 255);
        row(tr("Red"), &mut colors.channels[0], 255);
        row(tr("Green"), &mut colors.channels[1], 255);
        row(tr("Blue"), &mut colors.channels[2], 255);
        ui.label(tr("Gamma"));
        if with_spoken_name(slider(ui, Slider::new(&mut colors.gamma, 0.01..=6.99).max_decimals(2)), tr("Gamma"))
            .double_clicked()
        {
            colors.gamma = 1.0;
        }
        ui.end_row();
    });
}

pub struct ColorsDialog(Colors);

impl Default for ColorsDialog {
    fn default() -> Self {
        Self(Colors::NONE)
    }
}

impl Dialog for ColorsDialog {
    fn title(&self) -> String {
        tr("Adjust colours").into()
    }

    fn width(&self) -> f32 {
        370.0
    }

    fn at_side(&self) -> bool {
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        colors_ui(ui, &mut self.0);
        let r = ui.horizontal_wrapped(|ui| {
            let before = compare_button(ui);
            if ui.button(tr("Reset")).clicked() {
                self.0 = Colors::NONE;
            }
            before
        });
        if r.inner || self.0 == Colors::NONE { app.preview = None } else { preview(app, Op::Colors(self.0)) }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        finish(app, answer(ui, tr("Adjust colours")), || Op::Colors(self.0))
    }
}

pub struct Effects {
    at: usize,
    all: Vec<(String, Op, i32, i32)>,
}

impl Default for Effects {
    fn default() -> Self {
        Self { at: 0, all: crate::ui::effects() }
    }
}

impl Dialog for Effects {
    fn title(&self) -> String {
        tr("Effects").into()
    }

    fn width(&self) -> f32 {
        300.0
    }

    fn at_side(&self) -> bool {
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        // the strength stays in sight in a small window
        let height = list_height(ui, f32::INFINITY, 330.0);
        ScrollArea::vertical().auto_shrink([false, true]).max_height(height).show(ui, |ui| {
            for (index, effect) in self.all.iter().enumerate() {
                ui.radio_value(&mut self.at, index, &effect.0);
            }
        });
        ui.separator();
        let (_, op, low, high) = &mut self.all[self.at];
        if let Op::Effect(_, strength) | Op::Plugin(_, strength) = op
            && low < high
        {
            ui.label(tr("Strength"));
            with_spoken_name(slider(ui, Slider::new(strength, *low..=*high)), tr("Strength"));
        }
        if compare_button(ui) { app.preview = None } else { preview(app, op.clone()) }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        finish(app, answer(ui, tr("Apply")), || self.all[self.at].1.clone())
    }
}

pub struct Replace {
    from: [u8; 4],
    to: [u8; 4],
    near: u8,
}

impl Default for Replace {
    fn default() -> Self {
        Self { from: [255; 4], to: [0, 0, 0, 255], near: 20 }
    }
}

impl Replace {
    fn op(&self) -> Op {
        let ([r, g, b, _], [to_r, to_g, to_b, _]) = (self.from, self.to);
        Op::Replace { from: [r, g, b], to: [to_r, to_g, to_b], near: self.near }
    }
}

impl Dialog for Replace {
    fn title(&self) -> String {
        tr("Replace colour").into()
    }

    fn width(&self) -> f32 {
        300.0
    }

    fn at_side(&self) -> bool {
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        ui.label(tr("Click on a colour in the picture to choose it."));
        // the canvas does not take clicks while a dialog is open, so it is safe to use them here
        if let (Some([x, y]), Some(picture), true) =
            (app.view.hover, app.image(), ui.input(|input| input.pointer.primary_clicked()))
            && let Some(pixel) = picture.get_pixel_checked(x, y)
        {
            self.from = pixel.0;
        }
        ui.horizontal_wrapped(|ui| {
            color_field(ui, tr("Replace this colour"), &mut self.from);
            ui.label(icon::ARROW_RIGHT);
            color_field(ui, tr("New colour"), &mut self.to);
        });
        ui.label(tr("Also similar colours"));
        with_spoken_name(slider(ui, Slider::new(&mut self.near, 0..=255)), tr("Also similar colours"));
        preview(app, self.op());
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        finish(app, answer(ui, tr("Replace colour")), || self.op())
    }
}

// ---- the program ----

pub struct Capture(CaptureOptions);

impl Capture {
    pub fn new(options: CaptureOptions) -> Self {
        Self(options)
    }
}

impl Dialog for Capture {
    fn title(&self) -> String {
        tr("Take a screenshot").into()
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) {
        let options = &mut self.0;
        for (index, text) in [
            tr("All screens"),
            tr("The screen with the pointer"),
            tr("The window in front"),
            tr("A part that I select afterwards"),
        ]
        .into_iter()
        .enumerate()
        {
            ui.radio_value(&mut options.target, index as u8, text);
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Wait seconds"));
            with_spoken_name(
                ui.add(DragValue::new(&mut options.seconds).range(0.0..=600.0).speed(0.1)),
                tr("Wait seconds"),
            );
        });
        ui.checkbox(&mut options.hide_window, tr("Hide this window meanwhile"));
        ui.horizontal_wrapped(|ui| {
            let mut save = !options.folder.as_os_str().is_empty();
            if ui.checkbox(&mut save, tr("Save at once in the folder")).changed() {
                options.folder = if save { pick_folder(&options.folder).unwrap_or_default() } else { PathBuf::new() };
            }
            ui.label(options.folder.display().to_string());
        });
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        match answer(ui, tr("Start")) {
            None => true,
            Some(false) => false,
            Some(true) => {
                app.conf.capture = self.0.clone();
                let copy = self.0.clone();
                app.save_changes_then(move |app| capture(app, copy));
                false
            }
        }
    }
}

fn capture(app: &mut App, options: CaptureOptions) {
    use egui::ViewportCommand::{Focus, Minimized};
    if options.hide_window {
        app.ctx.send_viewport_cmd(Minimized(true));
    }
    app.run_in_background(tr("Waiting for the screenshot …"), move || {
        // the window needs a moment to disappear
        std::thread::sleep(Duration::from_secs_f32(options.seconds.max(if options.hide_window { 0.5 } else { 0.0 })));
        let result = sys::capture_screen(options.target);
        let saved = result.as_ref().ok().filter(|_| !options.folder.as_os_str().is_empty()).map(|picture| {
            let doc = cli::doc_without_file(picture.clone(), "capture");
            let to = options
                .folder
                .join(format!("{}.png", batch::fill_pattern(&options.name, &batch::FileFacts::of_doc(&doc, 0, 1, 1))));
            img::save(&doc.frames, &to, &SaveOptions::default(), None).map(|()| to)
        });
        Box::new(move |app| {
            app.ctx.send_viewport_cmd(Minimized(false));
            app.ctx.send_viewport_cmd(Focus);
            show_capture(app, result, saved);
        })
    });
}

/// Shows the screenshot; `saved` is where it went, when a folder is set for that.
fn show_capture(app: &mut App, result: Result<image::RgbaImage, String>, saved: Option<Result<PathBuf, String>>) {
    match (result, saved) {
        (Err(error), _) => app.error(error),
        // the picture is not lost when it cannot be saved in the folder
        (Ok(picture), Some(Err(error))) => {
            app.show_unsaved_picture(picture, "capture");
            app.error(error);
        }
        (_, Some(Ok(path))) => app.open(&path),
        (Ok(picture), None) => app.show_unsaved_picture(picture, "capture"),
    }
}

#[derive(Default)]
pub struct Settings {
    tab: u8,
    keys: KeysAndMouse,
}

impl Settings {
    const KEYS: u8 = 3;
}

impl Dialog for Settings {
    fn title(&self) -> String {
        tr("Settings").into()
    }

    fn width(&self) -> f32 {
        540.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        // before the tabs, which would react to the new key too
        self.keys.take_key(app, ui);
        ui.horizontal_wrapped(|ui| {
            let tabs = [tr("Viewing"), tr("Browsing"), tr("Editing"), tr("Key bindings"), tr("Program")];
            for (index, text) in tabs.into_iter().enumerate() {
                if ui.selectable_value(&mut self.tab, index as u8, text).changed() {
                    self.keys = KeysAndMouse::default();
                }
            }
        });
        ui.separator();
        let before = (app.conf.rotate_exif, app.conf.smooth);
        ui.set_min_height(290.0);
        match self.tab {
            0 => viewing_ui(ui, &mut app.conf),
            1 => browsing_ui(ui, &mut app.conf),
            2 => editing_ui(ui, &mut app.conf),
            Self::KEYS => self.keys.list_ui(app, ui, 290.0),
            _ => program_ui(ui, &mut app.conf),
        }
        if before != (app.conf.rotate_exif, app.conf.smooth) {
            app.view.changed();
        }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let close = main_button(ui, tr("Close"));
        if close {
            app.store_settings();
        }
        if self.tab == Self::KEYS {
            KeysAndMouse::reset_button(app, ui, Self { tab: Self::KEYS, ..Default::default() });
        }
        !close
    }
}

/// How a picture is shown.
fn viewing_ui(ui: &mut Ui, config: &mut Conf) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Open pictures"));
        choice(ui, tr("Open pictures"), &mut config.fit, crate::ui::FITS);
    });
    ui.checkbox(&mut config.centered, tr("In the middle of the window"));
    ui.checkbox(&mut config.smooth, tr("Smooth when zooming"));
    ui.checkbox(&mut config.rotate_exif, tr("Turn photos as the camera was held"));
    ui.checkbox(&mut config.checkers, tr("Show transparency as squares"));
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Background"));
        crate::ui::color_field(ui, tr("Background"), |ui| ui.color_edit_button_srgb(&mut config.background));
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Zoom step in percent (0: fixed steps)"));
        with_spoken_name(
            ui.add(DragValue::new(&mut config.zoom_step).range(0.0..=200.0)),
            tr("Zoom step in percent (0: fixed steps)"),
        );
    });
    let hint = tr("$D folder, $F file, $X place in the folder, $W $H size, $S file size, $T date");
    ui.label(tr("Text in full screen"));
    with_spoken_name(
        ui.add(TextEdit::singleline(&mut config.fullscreen_text).desired_width(f32::INFINITY)),
        tr("Text in full screen"),
    )
    .on_hover_text(hint);
    ui.label(tr("Text in the slideshow"));
    with_spoken_name(
        ui.add(TextEdit::singleline(&mut config.slideshow_text).desired_width(f32::INFINITY)),
        tr("Text in the slideshow"),
    )
    .on_hover_text(hint);
}

/// How one gets from picture to picture.
fn browsing_ui(ui: &mut Ui, config: &mut Conf) {
    // the wheel does one or the other; with neither it moves the picture
    if ui.checkbox(&mut config.wheel_browses, tr("The mouse wheel goes to the next picture")).changed() {
        config.wheel_zooms = false;
    }
    if ui.checkbox(&mut config.wheel_zooms, tr("The mouse wheel zooms without Ctrl")).changed() {
        config.wheel_browses = false;
    }
    ui.checkbox(&mut config.pages_one_by_one, tr("Show the pages of a PDF or TIFF one at a time"));
    ui.checkbox(&mut config.loop_folder, tr("After the last picture comes the first one"));
    ui.checkbox(&mut config.ask_delete, tr("Ask before deleting"));
    ui.checkbox(&mut config.zoom_lock, tr("Keep the zoom for the next picture"));
}

/// What is kept while editing, and how files are saved.
fn editing_ui(ui: &mut Ui, config: &mut Conf) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Steps that can be undone"));
        number_field(ui, tr("Steps that can be undone"), &mut config.undo_steps, 0..=20);
    });
    ui.separator();
    let key = config.keys.text(Command::Save).map_or(String::new(), |key| format!("  ({key})"));
    ui.label(crate::ui::bold(format!("{}{key}", tr("Save"))));
    for extension in ["jpg", "png", "tif"] {
        ui.horizontal(|ui| {
            ui.add_sized(vec2(50.0, 24.0), egui::Label::new(extension.to_uppercase()));
            // PNG and TIFF both have a list for the compression
            ui.push_id(extension, |ui| ui.vertical(|ui| save_options(ui, extension, &mut config.save_options)));
        });
    }
}

/// The window of the program, and where its settings are.
fn program_ui(ui: &mut Ui, config: &mut Conf) {
    ui.horizontal_wrapped(|ui| {
        ui.label(tr("Look"));
        let old = config.look;
        ui.radio_value(&mut config.look, Look::System, tr("Like the system"));
        ui.radio_value(&mut config.look, Look::Light, tr("Light"));
        ui.radio_value(&mut config.look, Look::Dark, tr("Dark"));
        if old != config.look {
            crate::ui::choose_look(ui.ctx(), config.look);
        }
    });
    slider_row(ui, tr("Size of the toolbar"), Slider::new(&mut config.icon_size, 14.0..=48.0).step_by(2.0));
    let mut on = !config.update.off;
    if ui.checkbox(&mut on, tr("Look for updates at start (every 6 hours at most)")).changed() {
        config.update.off = !on;
    }
    ui.add_space(step::S);
    ui.label(RichText::new(tf("The settings are in {}", &[&crate::conf::settings_dir().display()])).weak());
}

/// One button per file type; returns the type whose button was clicked.
fn type_buttons(ui: &mut Ui, list: &[(String, bool)]) -> Option<String> {
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        for (file_type, on) in list {
            if type_button(ui, file_type, *on) {
                pick = Some(file_type.clone());
            }
        }
    });
    pick
}

/// A button for a file type; marked when Pixel Panel opens it. True when it is clicked.
fn type_button(ui: &mut Ui, file_type: &str, on: bool) -> bool {
    let text = if on { format!("{} .{file_type}", icon::CHECK) } else { format!(".{file_type}") };
    let tip = if on { tr("Opens with Pixel Panel") } else { tr("Click to choose the program for this type") };
    ui.selectable_label(on, text).on_hover_text(tip).clicked()
}

/// Which files open with this program.
#[derive(Default)]
pub struct Types {
    list: Vec<(String, bool)>,
    asked: f64,
    /// Linux starts a program for each type, so the answer comes from a thread
    coming: Option<Receiver<Vec<(String, bool)>>>,
}

/// Lets the system do something that may take a while.
fn ask_system(app: &mut App, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
    app.run_in_background(tr("Working …"), move || {
        let result = work();
        Box::new(move |app| result.unwrap_or_else(|error| app.error(error)))
    });
}

impl Dialog for Types {
    fn title(&self) -> String {
        tr("Open file types with Pixel Panel").into()
    }

    fn width(&self) -> f32 {
        500.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        let now = ui.input(|input| input.time);
        if let Some(list) = self.coming.as_ref().and_then(|rx| rx.try_recv().ok()) {
            (self.list, self.asked, self.coming) = (list, now, None);
        }
        // the person changes it in another window, so look again from time to time
        if self.coming.is_none() && (self.list.is_empty() || now - self.asked > 2.0) {
            self.coming = Some(crate::in_back(ui.ctx(), || {
                sys::file_types()
                    .into_iter()
                    .map(|file_type| (file_type.clone(), sys::is_default(&file_type)))
                    .collect()
            }));
        }
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        ui.label(if cfg!(windows) {
            tr("Windows lets only you choose the default program, and only one type at a time. The button opens its settings at the right place. For most pictures .jpg, .jpeg, .png, .gif and .webp are enough.")
        } else {
            tr("One click makes Pixel Panel the default program for all these types.")
        });
        ui.add_space(step::XS);
        let all = if cfg!(windows) { tr("Open the Windows settings") } else { tr("Make it the default for all") };
        if button(ui, all) {
            ask_system(app, sys::choose_defaults);
        }
        ui.add_space(step::S);
        ui.label(tr("Or for single types:"));
        if self.list.is_empty() {
            ui.spinner();
        }
        if let Some(file_type) = type_buttons(ui, &self.list) {
            ask_system(app, move || sys::make_default(&file_type));
            self.asked = 0.0;
        }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let close = main_button(ui, tr("Close"));
        if button(ui, tr("Remove from the lists of the system")) {
            ask_system(app, sys::unregister);
        }
        !close
    }
}

/// One plugin in a frame: its switch, what it does and its problem if any.
fn plugin_ui(ui: &mut Ui, app: &mut App, plugin: &plugin::Plugin) {
    let key = plugin.key();
    let mut on = !app.conf.plugins_off.contains(&key);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if ui.checkbox(&mut on, crate::ui::bold(format!("{}  {}", tr_any(&plugin.name), plugin.version))).changed() {
            app.conf.plugins_off.retain(|disabled| *disabled != key);
            if !on {
                app.conf.plugins_off.push(key.clone());
            }
        }
        ui.label(tr_any(&plugin.description));
        let files = plugin.endings.iter().map(|ending| format!(".{ending}")).collect::<Vec<_>>().join(" ");
        ui.label(
            RichText::new(
                [files, plugin.effects.iter().map(|name| tr_any(name)).collect::<Vec<_>>().join(", ")]
                    .iter()
                    .filter(|text| !text.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("   "),
            )
            .weak(),
        );
        if let Some(problem) = &plugin.problem {
            ui.colored_label(ui.visuals().error_fg_color, problem);
        }
    });
}

/// Where the plugins of the person are.
fn plugins_folder() -> PathBuf {
    crate::conf::settings_dir().join("Plugins")
}

pub struct Plugins;

impl Dialog for Plugins {
    fn title(&self) -> String {
        tr("Plugins").into()
    }

    fn width(&self) -> f32 {
        540.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        if plugin::all().is_empty() {
            ui.label(tr("There are no plugins."));
        }
        for installed in plugin::all() {
            plugin_ui(ui, app, installed);
        }
        let changed =
            plugin::all().iter().any(|installed| installed.disabled != app.conf.plugins_off.contains(&installed.key()));
        if changed {
            ui.label(tr("Changes count from the next start."));
        }
        ui.label(tr("Put more plugins into this folder:"));
        ui.add(egui::Label::new(plugins_folder().display().to_string()).wrap().selectable(true));
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let close = main_button(ui, tr("Close"));
        let dir = plugins_folder();
        if button(ui, tr("Open the folder for plugins"))
            && let Err(error) = std::fs::create_dir_all(&dir).and_then(|()| open::that_detached(&dir))
        {
            app.error(error.to_string());
        }
        !close
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ending_that_is_added_leads_to_no_other_file() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::write(at("a.png"), "a").unwrap();
        // the system has asked about this one
        assert_eq!(with_ending(at("a.png"), "jpg"), Ok(at("a.png")));
        assert_eq!(with_ending(at("b.c"), "png"), Ok(at("b.c.png")));
        assert!(with_ending(at("a"), "png").is_err());
        // a link that leads nowhere would be replaced as well
        std::fs::create_dir(at("gone")).unwrap();
        crate::tests::link_folder(&at("link.png"), &at("gone"));
        std::fs::remove_dir(at("gone")).unwrap();
        assert!(with_ending(at("link"), "png").is_err());
    }

    #[test]
    fn a_file_goes_to_another_drive_as_a_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let names = || {
            let mut names: Vec<_> =
                std::fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
            names.sort();
            names
        };
        std::fs::write(at("a.mp4"), "film").unwrap();
        copy_file(&at("a.mp4"), &at("b.mp4"), false).unwrap();
        move_by_copy(&at("a.mp4"), &at("c.mp4")).unwrap();
        assert_eq!(
            (names(), std::fs::read(at("c.mp4")).unwrap()),
            (vec!["b.mp4".into(), "c.mp4".into()], b"film".into())
        );
        // one that is locked against changes is copied and flushed too
        let mut permissions = std::fs::metadata(at("c.mp4")).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(at("c.mp4"), permissions).unwrap();
        copy_file(&at("c.mp4"), &at("d.mp4"), true).unwrap();
        assert!(std::fs::metadata(at("d.mp4")).unwrap().permissions().readonly());
        // another file that has the name by now stays
        assert!(copy_file(&at("d.mp4"), &at("b.mp4"), true).is_err());
        assert_eq!(names(), ["b.mp4", "c.mp4", "d.mp4"]);
        // it breaks off in the middle
        let broken = img::write_beside(&at("e.mp4"), true, |part| {
            std::fs::write(part, "fi")?;
            Err(std::io::Error::other("the drive is gone"))
        });
        assert!(broken.is_err() && names().len() == 3);
        // another program holds the original, which then stays the only one
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            let read_and_write = 3;
            let _held = std::fs::File::options().read(true).share_mode(read_and_write).open(at("b.mp4")).unwrap();
            assert!(move_by_copy(&at("b.mp4"), &at("f.mp4")).is_err());
            assert_eq!(names(), ["b.mp4", "c.mp4", "d.mp4"]);
        }
    }

    #[test]
    fn a_file_that_cannot_be_joined_is_named() {
        let _language = crate::tests::LANGUAGE.lock();
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let picture = (Arc::new(image::RgbaImage::new(9, 9)), 0);
        img::save(&[picture.clone(), picture], &at("a.gif"), &SaveOptions::default(), None).unwrap();
        std::fs::write(at("damaged.png"), "damaged").unwrap();
        let join = |name: &str| join_pages(&[at("a.gif"), at(name)], &at("all.tif"), &SaveOptions::default(), true);
        for (name, words) in [("damaged.png", img::NO_PICTURE), ("gone.png", img::NO_FILE)] {
            let error = join(name).unwrap_err();
            assert!(error.starts_with(&format!("{}: {words} (", at(name).display())), "{error}");
        }
        assert!(!at("all.tif").exists());
        join("a.gif").unwrap();
        assert_eq!(img::load(&at("all.tif"), 0, true).unwrap().pages, 4);
    }

    #[test]
    fn a_new_search_stops_the_one_before() {
        let dir = tempfile::tempdir().unwrap();
        let mut search = Search::new(dir.path().to_path_buf());
        search.start(&egui::Context::default());
        let before = search.running.as_ref().unwrap().0.clone();
        search.start(&egui::Context::default());
        assert!(before.load(Relaxed) && !search.running.as_ref().unwrap().0.load(Relaxed));
    }

    #[test]
    fn a_screenshot_that_cannot_be_saved_is_still_shown() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut app = App::new(&egui::Context::default(), Default::default(), Default::default(), tx, rx);
        show_capture(&mut app, Ok(image::RgbaImage::new(30, 20)), Some(Err("disk full".into())));
        assert_eq!(app.image().map(|picture| picture.dimensions()), Some((30, 20)));
        assert!(app.dirty && app.message.is_some_and(|(_, text)| text == "disk full"));
    }
}
