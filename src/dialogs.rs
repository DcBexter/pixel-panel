//! The windows for everything that needs a question first.
use crate::batch::{self, Batch, Mode, Progress};
use crate::conf::{Advance, Fit, Look, SlideshowOptions};
use crate::img::{self, FORMATS, SaveOptions};
use crate::lang::{mark, tf, tr, tr_any};
use crate::ops::{self, Colors, Op, Rect, Resize, Side, Text};
use crate::ui::{button, file_name, main_button, with_spoken_name};
use crate::{App, Command, Then, cli, plugin, sys};
use eframe::egui::{self, Color32, DragValue, Grid, Key, RichText, ScrollArea, Sense, Slider, TextEdit, Ui, vec2};
use egui_phosphor::regular as icon;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub trait Dialog {
    fn title(&self) -> String;
    /// Draws it; false closes it.
    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool;
    fn width(&self) -> f32 {
        400.0
    }
    /// Stands at the side because the picture shows a preview.
    fn at_side(&self) -> bool {
        false
    }
    /// Files dropped on the window; true when they are taken.
    fn drop_files(&mut self, _: &[PathBuf]) -> bool {
        false
    }
}

/// The two buttons at the end: None while neither is pressed. Enter is the first one.
fn answer(ui: &mut Ui, yes: &str) -> Option<bool> {
    ui.add_space(8.0);
    let enter = ui.input(|i| i.key_pressed(Key::Enter)) && !ui.ctx().any_popup_open();
    ui.horizontal(|ui| {
        let ok = main_button(ui, yes) || enter;
        let no = button(ui, tr("Cancel"));
        if ok { Some(true) } else { no.then_some(false) }
    })
    .inner
}

fn color_field(ui: &mut Ui, name: &str, c: &mut [u8; 4]) {
    with_spoken_name(ui.color_edit_button_srgba_unmultiplied(c), name);
}

fn number_field<N: egui::emath::Numeric>(
    ui: &mut Ui,
    name: &str,
    n: &mut N,
    range: std::ops::RangeInclusive<N>,
) -> egui::Response {
    with_spoken_name(ui.add_sized(vec2(72.0, 24.0), DragValue::new(n).range(range)), name)
}

const CORNERS: &[&str] =
    &[mark("Top left"), mark("Top right"), mark("Bottom left"), mark("Bottom right"), mark("Middle")];

fn corner(ui: &mut Ui, name: &str, c: &mut u8) {
    let r = egui::ComboBox::from_id_salt(name).selected_text(tr(CORNERS[*c as usize % 5])).show_ui(ui, |ui| {
        for (i, t) in CORNERS.iter().enumerate() {
            ui.selectable_value(c, i as u8, tr(t));
        }
    });
    with_spoken_name(r.response, name);
}

fn choice<T: PartialEq + Copy>(ui: &mut Ui, name: &str, now: &mut T, all: &[(T, &'static str)]) {
    let text = all.iter().find(|a| a.0 == *now).map_or("", |a| tr(a.1));
    let r = egui::ComboBox::from_id_salt(name).selected_text(text).width(200.0).show_ui(ui, |ui| {
        for (v, t) in all {
            ui.selectable_value(now, *v, tr(t));
        }
    });
    with_spoken_name(r.response, name);
}

fn pick_folder(start: &Path) -> Option<PathBuf> {
    let d = rfd::FileDialog::new();
    if start.is_dir() { d.set_directory(start) } else { d }.pick_folder()
}

// ---- small questions ----

pub struct Confirm {
    title: String,
    text: String,
    then: Option<Then>,
}

impl Confirm {
    pub fn new(title: &str, text: String, then: impl FnOnce(&mut App) + Send + 'static) -> Self {
        Self { title: title.into(), text, then: Some(Box::new(then)) }
    }
}

impl Dialog for Confirm {
    fn title(&self) -> String {
        self.title.clone()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        ui.label(&self.text);
        let title = self.title.clone();
        match answer(ui, &title) {
            None => true,
            Some(yes) => {
                if let Some(f) = self.then.take().filter(|_| yes) {
                    f(app);
                }
                false
            }
        }
    }
}

/// Changes would get lost.
pub struct Unsaved(pub Option<Then>);

impl Dialog for Unsaved {
    fn title(&self) -> String {
        tr("The picture was changed").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        ui.label(tr("Do you want to save the changes?"));
        ui.add_space(8.0);
        let mut stay = true;
        ui.horizontal(|ui| {
            if main_button(ui, tr("Save as …")) || ui.input(|i| i.key_pressed(Key::Enter)) {
                let d = SaveAs::new(app, self.0.take());
                app.open_dialog(d);
                stay = false;
            }
            if button(ui, tr("Do not save")) {
                app.dirty = false;
                if let Some(f) = self.0.take() {
                    f(app);
                }
                stay = false;
            }
            stay &= !button(ui, tr("Cancel"));
        });
        stay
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let r =
            with_spoken_name(ui.add(TextEdit::singleline(&mut self.name).desired_width(f32::INFINITY)), tr("New name"));
        if std::mem::take(&mut self.fresh) {
            r.request_focus();
            // the ending stays unmarked, because it is seldom meant
            let n = self.path.file_stem().unwrap_or_default().to_string_lossy().chars().count();
            let mut s = TextEdit::load_state(ui.ctx(), r.id).unwrap_or_default();
            s.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                egui::text::CCursor::new(0),
                egui::text::CCursor::new(n),
            )));
            s.store(ui.ctx(), r.id);
        }
        match answer(ui, tr("Rename")) {
            None => true,
            Some(false) => false,
            Some(true) => {
                let new = self.name.trim();
                let to = self.path.with_file_name(new);
                if new.is_empty() || new.contains(['/', '\\']) || to == self.path {
                    return to != self.path;
                }
                // another spelling of the same name is no other file
                let same = to.to_string_lossy().to_lowercase() == self.path.to_string_lossy().to_lowercase();
                if to.exists() && !same {
                    app.error(tf("There is already a file with the name {}.", &[&new]));
                    return true;
                }
                match std::fs::rename(&self.path, &to) {
                    Ok(()) => app.files_changed(&[], &[(self.path.clone(), to)]),
                    Err(e) => app.error(e.to_string()),
                }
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        ui.label(match &self.files[..] {
            [f] => file_name(f),
            l => tf("Files: {}", &[&l.len()]),
        });
        ui.add_space(4.0);
        // folders used before are one click away
        for d in &app.conf.recent_folders {
            ui.radio_value(&mut self.to, Some(d.clone()), d.display().to_string());
        }
        if ui.button(tr("Another folder …")).clicked()
            && let Some(d) = pick_folder(self.to.as_deref().unwrap_or(Path::new("")))
        {
            app.conf.recent_folders.retain(|f| *f != d);
            app.conf.recent_folders.insert(0, d.clone());
            self.to = Some(d);
        }
        match (answer(ui, if self.copy { tr("Copy") } else { tr("Move") }), self.to.clone()) {
            (Some(false), _) => false,
            (Some(true), Some(to)) => {
                transfer(app, std::mem::take(&mut self.files), to, self.copy);
                false
            }
            _ => true,
        }
    }
}

fn transfer(app: &mut App, files: Vec<PathBuf>, to: PathBuf, copy: bool) {
    app.run_in_background(tr("Working …"), move || {
        let (mut gone, mut bad) = (Vec::new(), None);
        for f in files {
            let new = to.join(file_name(&f));
            let r = if new.exists() {
                Err(tf("There is already a file with the name {}.", &[&new.display()]))
            } else if copy {
                std::fs::copy(&f, &new).map(|_| ()).map_err(|e| e.to_string())
            } else {
                // renaming works on the same drive only
                let other =
                    || std::fs::copy(&f, &new).and_then(|_| std::fs::remove_file(&f)).map_err(|e| e.to_string());
                std::fs::rename(&f, &new).or_else(|_| other())
            };
            match r {
                Ok(()) if !copy => gone.push(f),
                Ok(()) => {}
                Err(e) => bad = Some(e),
            }
        }
        Box::new(move |app| {
            app.files_changed(&gone, &[]);
            if let Some(e) = bad {
                app.error(e);
            }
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
fn save_options(ui: &mut Ui, format: &str, o: &mut SaveOptions) {
    match format {
        "jpg" => {
            ui.horizontal(|ui| {
                ui.label(tr("Quality"));
                with_spoken_name(ui.add(Slider::new(&mut o.quality, 1..=100)), tr("Quality"));
            });
        }
        "png" => choice(
            ui,
            tr("Compression"),
            &mut o.png_level,
            &[(0, mark("Save fast")), (1, mark("Normal")), (2, mark("Smallest file"))],
        ),
        "tif" => choice(
            ui,
            tr("Compression"),
            &mut o.tiff_packing,
            &[(0, mark("Not compressed")), (1, "LZW"), (2, "Deflate (ZIP)"), (3, "PackBits")],
        ),
        _ => {}
    }
    if matches!(format, "jpg" | "png" | "webp") {
        ui.checkbox(&mut o.keep_exif, tr("Keep the camera information (EXIF)"));
    }
}

impl SaveAs {
    pub fn new(app: &App, then: Option<Then>) -> Self {
        let end = app.doc.as_ref().map_or(String::new(), |d| img::ending(&d.path));
        let end = match end.as_str() {
            "jpeg" | "jpe" | "jfif" => "jpg",
            "tiff" => "tif",
            "" => "png",
            e => e,
        };
        Self { format: FORMATS.iter().position(|f| f.0 == end).unwrap_or(1), opt: app.conf.save_options.clone(), then }
    }
}

impl Dialog for SaveAs {
    fn title(&self) -> String {
        tr("Save as").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        ui.horizontal(|ui| {
            ui.label(tr("Format"));
            let r = egui::ComboBox::from_id_salt("format").selected_text(FORMATS[self.format].1).height(400.0).show_ui(
                ui,
                |ui| {
                    for (i, (end, n)) in FORMATS.iter().enumerate() {
                        ui.selectable_value(&mut self.format, i, format!("{n}  (.{end})"));
                    }
                },
            );
            with_spoken_name(r.response, tr("Format"));
        });
        let end = FORMATS[self.format].0;
        save_options(ui, end, &mut self.opt);
        if app.frames.len() > 1 && !matches!(end, "gif" | "tif") {
            ui.label(RichText::new(tr("Only the first frame is saved; GIF keeps the animation.")).weak());
        }
        ui.checkbox(&mut self.opt.keep_date, tr("Keep the date of a file that is replaced"));
        match answer(ui, tr("Choose name and place …")) {
            None => true,
            Some(false) => false,
            Some(true) => {
                let Some(d) = app.doc.as_ref() else { return false };
                let stem = d.path.file_stem().unwrap_or_default().to_string_lossy();
                let mut f = rfd::FileDialog::new()
                    .add_filter(FORMATS[self.format].1, &[end])
                    .set_file_name(format!("{stem}.{end}"));
                if let Some(dir) =
                    d.path.parent().filter(|p| p.is_dir()).or(app.conf.recent_folders.first().map(PathBuf::as_path))
                {
                    f = f.set_directory(dir);
                }
                let Some(mut to) = f.save_file() else { return true };
                if !FORMATS.iter().any(|f| f.0 == img::ending(&to))
                    && !matches!(img::ending(&to).as_str(), "jpeg" | "tiff")
                {
                    to = format!("{}.{end}", to.display()).into();
                }
                app.conf.save_options = self.opt.clone();
                app.save_to(to, self.opt.clone(), self.then.take());
                false
            }
        }
    }
}

// ---- lists of files ----

/// A list of files with buttons to change it.
#[derive(Default)]
struct Files {
    list: Vec<PathBuf>,
    current: Option<usize>,
}

impl Files {
    fn add(&mut self, files: &[PathBuf]) {
        for f in files {
            if f.is_dir() { self.list.extend(crate::list_folder(f)) } else { self.list.push(f.clone()) }
        }
    }

    fn show(&mut self, ui: &mut Ui, height: f32) {
        ui.label(tf("Files: {}", &[&self.list.len()]));
        egui::Frame::group(ui.style()).inner_margin(4.0).show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.list_ui(ui, height);
        });
        self.buttons_ui(ui);
    }

    /// The scrollable list; a click selects a file.
    fn list_ui(&mut self, ui: &mut Ui, height: f32) {
        ScrollArea::vertical()
            .id_salt("files")
            .max_height(height)
            .min_scrolled_height(height)
            .auto_shrink(false)
            .show_rows(ui, 20.0, self.list.len(), |ui, rows| {
                for i in rows {
                    let r = ui.add(
                        egui::Button::selectable(self.current == Some(i), file_name(&self.list[i]))
                            .truncate()
                            .min_size(vec2(ui.available_width(), 20.0)),
                    );
                    if r.on_hover_text(self.list[i].display().to_string()).clicked() {
                        self.current = Some(i);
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
            }
        });
    }

    /// The buttons that add files and folders.
    fn add_ui(&mut self, ui: &mut Ui) {
        if ui.button(tr("Add files …")).clicked()
            && let Some(f) = rfd::FileDialog::new().add_filter(tr("Pictures"), &img::endings()).pick_files()
        {
            self.add(&f);
        }
        if ui.button(tr("Add folder …")).clicked()
            && let Some(d) = rfd::FileDialog::new().pick_folder()
        {
            self.add(&[d]);
        }
    }

    /// The buttons that move or remove the selected file.
    fn edit_ui(&mut self, ui: &mut Ui) {
        let on = self.current.filter(|&i| i < self.list.len());
        if ui.add_enabled(on.is_some(), egui::Button::new(icon::ARROW_UP)).on_hover_text(tr("Up")).clicked()
            && let Some(i) = on.filter(|&i| i > 0)
        {
            self.list.swap(i, i - 1);
            self.current = Some(i - 1);
        }
        if ui.add_enabled(on.is_some(), egui::Button::new(icon::ARROW_DOWN)).on_hover_text(tr("Down")).clicked()
            && let Some(i) = on.filter(|&i| i + 1 < self.list.len())
        {
            self.list.swap(i, i + 1);
            self.current = Some(i + 1);
        }
        if ui.add_enabled(on.is_some(), egui::Button::new(tr("Remove"))).clicked()
            && let Some(i) = on
        {
            self.list.remove(i);
        }
    }
}

pub struct SlideshowDialog {
    files: Files,
    show: SlideshowOptions,
}

impl SlideshowDialog {
    pub fn new(files: Vec<PathBuf>, show: SlideshowOptions) -> Self {
        Self { files: Files { list: files, current: None }, show }
    }
}

impl Dialog for SlideshowDialog {
    fn title(&self) -> String {
        tr("Slideshow").into()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn drop_files(&mut self, f: &[PathBuf]) -> bool {
        self.files.add(f);
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        self.files.show(ui, 180.0);
        ui.horizontal(|ui| {
            if ui.button(tr("Load list …")).clicked()
                && let Some(p) = rfd::FileDialog::new().add_filter("TXT", &["txt"]).pick_file()
            {
                match cli::read_file_list(&p) {
                    Ok(l) => self.files.list = l,
                    Err(e) => app.error(e.to_string()),
                }
            }
            if ui.add_enabled(!self.files.list.is_empty(), egui::Button::new(tr("Save list …"))).clicked()
                && let Some(p) =
                    rfd::FileDialog::new().add_filter("TXT", &["txt"]).set_file_name("slideshow.txt").save_file()
            {
                let text: String = self.files.list.iter().map(|f| format!("{}\n", f.display())).collect();
                if let Err(e) = std::fs::write(p, text) {
                    app.error(e.to_string());
                }
            }
        });
        ui.separator();
        let s = &mut self.show;
        ui.horizontal(|ui| {
            ui.radio_value(&mut s.advance, Advance::Timer, tr("One after the other"));
            ui.radio_value(&mut s.advance, Advance::Random, tr("Random"));
            ui.radio_value(&mut s.advance, Advance::ByHand, tr("Only with keys or mouse"));
        });
        ui.horizontal(|ui| {
            ui.label(tr("Seconds for each picture"));
            with_spoken_name(
                ui.add_enabled(
                    s.advance != Advance::ByHand,
                    DragValue::new(&mut s.seconds).range(0.1..=3600.0).speed(0.1),
                ),
                tr("Seconds for each picture"),
            );
        });
        ui.checkbox(&mut s.repeat, tr("Begin again at the end"));
        ui.checkbox(&mut s.fullscreen, tr("Full screen"));
        ui.checkbox(&mut s.show_text, tr("Show the file name"));
        ui.label(RichText::new(tr("P stops and goes on, Esc ends it.")).weak());
        match answer(ui, tr("Start")) {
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
    result: Option<Arc<Mutex<Vec<String>>>>,
}

impl BatchDialog {
    pub fn new(files: Vec<PathBuf>, batch: Batch) -> Self {
        Self { files: Files { list: files, current: None }, batch, changes: false, result: None }
    }

    /// The switches below the folder; the settings of the changes open below their switch.
    fn options_ui(&mut self, ui: &mut Ui) {
        let b = &mut self.batch;
        ui.checkbox(&mut b.overwrite, tr("Replace files that are there already"));
        ui.checkbox(&mut b.delete_originals, tr("Move the originals to the recycle bin"));
        ui.checkbox(&mut b.keep_date, tr("Keep the date of the files"));
        ui.checkbox(&mut b.changes.on, tr("Change the pictures too"));
        if b.changes.on {
            ui.indent("changes", |ui| {
                if ui.button(if self.changes { tr("Hide the changes") } else { tr("Set the changes …") }).clicked() {
                    self.changes = !self.changes;
                }
                if self.changes {
                    Self::changes(ui, &mut b.changes);
                }
            });
        }
    }

    /// Starts the work in the background; true when the list is empty and the window stays.
    fn start(&mut self, app: &mut App) -> bool {
        if self.files.list.is_empty() {
            return true;
        }
        let (files, b, p) = (std::mem::take(&mut self.files.list), self.batch.clone(), Arc::new(Progress::default()));
        let (n, rotate) = (files.len(), app.conf.rotate_exif);
        app.run_in_background_with_progress(tr("Working …"), Some((p.clone(), n)), move || {
            b.run(&files, rotate, &p);
            Box::new(move |app| {
                app.run(Command::Refresh);
                let mut lines = std::mem::take(&mut *p.report.lock().unwrap());
                let failed = p.failed.load(Relaxed);
                lines.insert(0, tf("Done: {}, not possible: {}", &[&(p.done.load(Relaxed) - failed), &failed]));
                let mut d = BatchDialog::new(Vec::new(), b);
                d.result = Some(Arc::new(Mutex::new(lines)));
                app.open_dialog(d);
            })
        });
        false
    }

    fn changes(ui: &mut Ui, c: &mut batch::Changes) {
        ui.checkbox(&mut c.resize, tr("Resize"));
        if c.resize {
            ui.indent("resize", |ui| resize_ui(ui, &mut c.size, None));
        }
        ui.checkbox(&mut c.crop, tr("Crop"));
        if c.crop {
            ui.indent("crop", |ui| {
                ui.horizontal(|ui| {
                    number_field(ui, tr("Width"), &mut c.crop_size[0], 1..=60_000);
                    ui.label("×");
                    number_field(ui, tr("Height"), &mut c.crop_size[1], 1..=60_000);
                    corner(ui, tr("Place"), &mut c.crop_corner);
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Distance to the corner"));
                    number_field(ui, tr("Distance from the side"), &mut c.crop_at[0], -60_000..=60_000);
                    number_field(ui, tr("Distance from above or below"), &mut c.crop_at[1], -60_000..=60_000);
                });
            });
        }
        ui.checkbox(&mut c.trim, tr("Crop borders by itself"));
        ui.horizontal(|ui| {
            ui.label(tr("Rotate"));
            choice(
                ui,
                tr("Rotate"),
                &mut c.quarter_turns,
                &[(0, mark("Not at all")), (1, mark("To the right")), (2, "180°"), (3, mark("To the left"))],
            );
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut c.flip_h, tr("Flip horizontally"));
            ui.checkbox(&mut c.flip_v, tr("Flip vertically"));
        });
        ui.separator();
        ui.horizontal(|ui| {
            ui.checkbox(&mut c.auto, tr("Adjust by itself"));
            ui.checkbox(&mut c.gray, tr("Greyscale"));
            ui.checkbox(&mut c.negative, tr("Negative"));
        });
        colors_ui(ui, &mut c.colors);
        ui.horizontal(|ui| {
            ui.label(tr("Sharpen"));
            number_field(ui, tr("Sharpen"), &mut c.sharpen, 0..=99);
            ui.label(tr("Blur"));
            number_field(ui, tr("Blur"), &mut c.blur, 0..=99);
        });
        ui.horizontal(|ui| {
            ui.label(tr("Number of colours"));
            choice(
                ui,
                tr("Number of colours"),
                &mut c.color_count,
                &[(0, mark("All")), (256, "256"), (16, "16"), (2, mark("2 (black and white)"))],
            );
        });
        ui.separator();
        ui.checkbox(&mut c.canvas, tr("Canvas size"));
        if c.canvas {
            ui.indent("canvas", |ui| canvas_ui(ui, &mut c.canvas_margins, &mut c.background));
        }
        ui.checkbox(&mut c.text, tr("Insert text"));
        if c.text {
            ui.indent("text", |ui| text_ui(ui, &mut c.text_options));
        }
        ui.horizontal(|ui| {
            ui.label(tr("Picture on top"));
            if ui
                .button(if c.overlay.as_os_str().is_empty() {
                    tr("Choose …").to_string()
                } else {
                    file_name(&c.overlay)
                })
                .clicked()
            {
                c.overlay =
                    rfd::FileDialog::new().add_filter(tr("Pictures"), &img::endings()).pick_file().unwrap_or_default();
            }
            if !c.overlay.as_os_str().is_empty() {
                corner(ui, tr("Place"), &mut c.overlay_corner);
                with_spoken_name(
                    ui.add(DragValue::new(&mut c.overlay_percent).range(1..=100).suffix(" %")),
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

    fn drop_files(&mut self, f: &[PathBuf]) -> bool {
        self.files.add(f);
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        if let Some(r) = &self.result {
            return report_ui(ui, r);
        }
        ui.horizontal(|ui| {
            for (m, t) in [
                (Mode::Convert, tr("Convert")),
                (Mode::ConvertRename, tr("Convert and rename")),
                (Mode::Rename, tr("Rename")),
            ] {
                ui.radio_value(&mut self.batch.mode, m, t);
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
        match answer(ui, tr("Start")) {
            None => true,
            Some(yes) => {
                app.conf.batch = self.batch.clone();
                yes && self.start(app)
            }
        }
    }
}

/// The result of a run, with the button that closes it.
fn report_ui(ui: &mut Ui, r: &Arc<Mutex<Vec<String>>>) -> bool {
    let lines = r.lock().unwrap();
    ScrollArea::both().max_height(360.0).auto_shrink(false).show_rows(ui, 18.0, lines.len(), |ui, rows| {
        for l in &lines[rows] {
            ui.label(l);
        }
    });
    ui.add_space(8.0);
    !main_button(ui, tr("Close"))
}

/// The format and its settings.
fn format_ui(ui: &mut Ui, b: &mut Batch) {
    ui.horizontal(|ui| {
        ui.label(tr("Format"));
        let now = FORMATS.iter().find(|f| f.0 == b.format).map_or("", |f| f.1);
        let r = egui::ComboBox::from_id_salt("format").selected_text(now).height(400.0).show_ui(ui, |ui| {
            for (end, n) in FORMATS {
                ui.selectable_value(&mut b.format, end.to_string(), format!("{n}  (.{end})"));
            }
        });
        with_spoken_name(r.response, tr("Format"));
    });
    save_options(ui, &b.format.clone(), &mut b.save);
}

/// The new name pattern and its numbers; the first file shows how it will look.
fn naming_ui(ui: &mut Ui, b: &mut Batch, files: &[PathBuf]) {
    ui.horizontal(|ui| {
        ui.label(tr("New name"));
        with_spoken_name(ui.add(TextEdit::singleline(&mut b.pattern).desired_width(220.0)), tr("New name"))
            .on_hover_text(tr(
                "### number, * old name, $W width, $H height, $T(%Y-%m-%d) file date, $E36867 date taken",
            ));
        ui.label(tr("from"));
        number_field(ui, tr("First number"), &mut b.first_number, 0..=9_999_999);
        ui.label("+");
        number_field(ui, tr("Step"), &mut b.number_step, 1..=1000);
    });
    if let Some(f) = files.first() {
        ui.label(
            RichText::new(format!(
                "{} {} {}",
                file_name(f),
                icon::ARROW_RIGHT,
                file_name(&b.target(f, None, (0, 0), 0, files.len()))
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
            && let Some(d) = pick_folder(folder.as_path())
        {
            *folder = d;
        }
        if !folder.as_os_str().is_empty()
            && ui.button(icon::X).on_hover_text(tr("Use the folder of each file")).clicked()
        {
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

    fn drop_files(&mut self, f: &[PathBuf]) -> bool {
        self.files.add(f);
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        self.files.show(ui, 200.0);
        ui.separator();
        ui.radio_value(&mut self.layout, 0, tr("Side by side in one picture"));
        ui.radio_value(&mut self.layout, 1, tr("Below each other in one picture"));
        ui.radio_value(&mut self.layout, 2, tr("As pages of one TIFF file"));
        match answer(ui, tr("Join")) {
            None => true,
            Some(false) => false,
            Some(true) if self.files.list.len() < 2 => true,
            Some(true) => {
                let (files, how, rotate, opt) =
                    (self.files.list.clone(), self.layout, app.conf.rotate_exif, app.conf.save_options.clone());
                if how < 2 {
                    app.save_changes_then(move |app| {
                        app.run_in_background(tr("Working …"), move || {
                            let r = cli::load_and_join(&files, how == 1, rotate);
                            Box::new(move |app| match r {
                                Ok(i) => app.show_unsaved_picture(i, "panorama"),
                                Err(e) => app.error(e),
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
                    let mut all = Vec::new();
                    let r = files
                        .iter()
                        .try_for_each(|f| cli::load_all_pages(img::load(f, 0, rotate)?, rotate).map(|p| all.extend(p)))
                        .and_then(|()| img::save(&all, &to, &opt, None));
                    Box::new(move |app| match r {
                        Ok(()) => app.save_changes_then(move |app| app.open(&to)),
                        Err(e) => app.error(e),
                    })
                });
                false
            }
        }
    }
}

pub struct Search {
    folder: PathBuf,
    text: String,
    with_subfolders: bool,
    found: Files,
    running: Option<(Arc<std::sync::atomic::AtomicBool>, std::sync::mpsc::Receiver<PathBuf>)>,
}

impl Search {
    pub fn new(folder: PathBuf) -> Self {
        Self { folder, text: String::new(), with_subfolders: true, found: Files::default(), running: None }
    }

    fn start(&mut self, ctx: &egui::Context) {
        let (tx, rx) = std::sync::mpsc::channel();
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.found = Files::default();
        self.running = Some((stop.clone(), rx));
        let (folder, text, deep, ctx) =
            (self.folder.clone(), self.text.to_lowercase(), self.with_subfolders, ctx.clone());
        std::thread::spawn(move || {
            let mut folders = vec![folder];
            while let Some(d) = folders.pop() {
                if !search_folder(&d, &text, deep, &stop, &tx, &mut folders) {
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
                    Ok(p) => self.found.list.push(p),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        self.running = None;
                        break;
                    }
                }
            }
        }
    }

    /// The name field and the search button; true when a search starts.
    fn query_ui(&mut self, ui: &mut Ui) -> bool {
        let mut go = false;
        ui.horizontal(|ui| {
            ui.label(tr("Name contains"));
            let r = with_spoken_name(
                ui.add(TextEdit::singleline(&mut self.text).desired_width(200.0)),
                tr("Name contains"),
            );
            go = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            go |= main_button(ui, tr("Search"));
            if self.running.is_some() {
                ui.spinner();
            }
        });
        go
    }

    /// The buttons at the end; false when the window closes.
    fn buttons_ui(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let mut stay = true;
        ui.horizontal(|ui| {
            let some = !self.found.list.is_empty();
            if ui.add_enabled(some, egui::Button::new(tr("View all"))).clicked() {
                let (list, at) = (self.found.list.clone(), self.found.current.unwrap_or(0));
                app.save_changes_then(move |app| app.set_list(list, at));
                stay = false;
            }
            if ui.add_enabled(some, egui::Button::new(tr("Convert or rename many …"))).clicked() {
                app.open_dialog(BatchDialog::new(self.found.list.clone(), app.conf.batch.clone()));
                stay = false;
            }
            stay &= !button(ui, tr("Close"));
        });
        stay
    }
}

/// Looks through one folder and sends the pictures found; false when the search must end.
fn search_folder(
    d: &Path,
    text: &str,
    deep: bool,
    stop: &std::sync::atomic::AtomicBool,
    tx: &std::sync::mpsc::Sender<PathBuf>,
    folders: &mut Vec<PathBuf>,
) -> bool {
    for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
        if stop.load(Relaxed) {
            return false;
        }
        // links are left out, because they can lead in circles
        let (p, dir) = (e.path(), e.file_type().is_ok_and(|t| t.is_dir()));
        if dir && deep {
            folders.push(p);
        } else if !dir && img::is_picture(&p) && file_name(&p).to_lowercase().contains(text) && tx.send(p).is_err() {
            return false;
        }
    }
    true
}

impl Drop for Search {
    fn drop(&mut self) {
        if let Some((s, _)) = &self.running {
            s.store(true, Relaxed);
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        self.take_found();
        let go = self.query_ui(ui);
        ui.horizontal(|ui| {
            ui.label(tr("In the folder"));
            if ui.add(egui::Button::new(format!("{}  {}", icon::FOLDER, self.folder.display())).truncate()).clicked()
                && let Some(d) = pick_folder(&self.folder)
            {
                self.folder = d;
            }
        });
        ui.checkbox(&mut self.with_subfolders, tr("Also in the folders inside"));
        if go {
            self.start(&app.ctx.clone());
        }
        self.found.show(ui, 220.0);
        ui.add_space(6.0);
        self.buttons_ui(app, ui)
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
        let mut i = Self { facts: Vec::new(), exif: Vec::new(), colors: None };
        let (Some(d), Some(p)) = (&app.doc, app.image()) else { return i };
        let (w, h) = p.dimensions();
        let a = batch::FileFacts::of_doc(d, app.position, app.files.len().max(1), 0);
        let mut put = |k, v: String| i.facts.push((k, v));
        put(tr("File"), file_name(&d.path));
        put(tr("Folder"), d.path.parent().map_or(String::new(), |p| p.display().to_string()));
        put(tr("Format"), d.format.clone());
        put(tr("Size"), format!("{w} × {h}  ({:.2} MP, {:.3})", w as f64 * h as f64 / 1e6, w as f64 / h as f64));
        put(tr("Colours of the file"), format!("{} BPP", d.bpp));
        let (page, pages) = app.page_and_count();
        if pages > 1 {
            put(tr("Page"), format!("{} / {pages}", page + 1));
        }
        put(tr("File size"), format!("{}  ({} B)", batch::file_size(d.bytes), d.bytes));
        put(tr("In memory"), batch::file_size(app.frames.iter().map(|f| f.0.len() as u64).sum()));
        put(tr("Place in the folder"), batch::fill_pattern("$X", &a));
        put(tr("Date changed"), batch::fill_pattern(&format!("$T({})", tr("%Y-%m-%d %H:%M")), &a));
        put(tr("Loaded in"), format!("{} ms", d.load_ms));
        // the numbers from left to right are the time and the lens; the long list is below
        i.exif = d.exif.as_deref().map(img::exif_entries).unwrap_or_default();
        i
    }
}

impl Dialog for Info {
    fn title(&self) -> String {
        tr("Information").into()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let row = |ui: &mut Ui, k: &str, v: &str| {
            ui.label(RichText::new(k).weak());
            ui.add(egui::Label::new(v).wrap().selectable(true));
            ui.end_row();
        };
        Grid::new("facts").num_columns(2).spacing([20.0, 5.0]).max_col_width(350.0).show(ui, |ui| {
            for (k, v) in &self.facts {
                row(ui, k, v);
            }
            ui.label(RichText::new(tr("Different colours")).weak());
            match self.colors {
                Some(n) => _ = ui.label(n.to_string()),
                None => {
                    if ui.button(tr("Count")).clicked() {
                        self.colors = app.image().map(|i| ops::count_colors(i));
                    }
                }
            }
            ui.end_row();
        });
        if !self.exif.is_empty() {
            ui.collapsing(tf("Camera information ({})", &[&self.exif.len()]), |ui| {
                Grid::new("exif").num_columns(2).striped(true).max_col_width(320.0).show(ui, |ui| {
                    for (k, v) in &self.exif {
                        row(ui, k, v);
                    }
                });
            });
        }
        ui.add_space(8.0);
        !main_button(ui, tr("Close")) && !ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::I))
    }
}

pub struct Histogram {
    counts: [[u32; 256]; 4],
    shown: [bool; 4],
}

impl Histogram {
    pub fn new(app: &App) -> Self {
        Self { counts: app.image().map_or([[0; 256]; 4], |i| ops::histogram(i)), shown: [true, true, true, false] }
    }
}

impl Dialog for Histogram {
    fn title(&self) -> String {
        tr("Histogram").into()
    }

    fn width(&self) -> f32 {
        520.0
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) -> bool {
        let (r, resp) = ui.allocate_exact_size(vec2(512.0, 220.0), Sense::hover());
        let p = ui.painter_at(r);
        p.rect_filled(r, 4.0, Color32::from_gray(24));
        let colors = [
            Color32::from_rgb(230, 60, 60),
            Color32::from_rgb(60, 200, 80),
            Color32::from_rgb(80, 120, 255),
            Color32::from_gray(200),
        ];
        // single colours like a white background would press everything else flat
        let mut all: Vec<u32> = (0..4).filter(|&c| self.shown[c]).flat_map(|c| self.counts[c]).collect();
        all.sort_unstable();
        let most = all.get(all.len() * 99 / 100).copied().unwrap_or(1).max(1) as f32;
        for c in (0..4).filter(|&c| self.shown[c]) {
            for (x, &n) in self.counts[c].iter().enumerate() {
                let x = r.left() + x as f32 * 2.0;
                let y = r.bottom() - (n as f32 / most).min(1.0) * (r.height() - 4.0);
                p.rect_filled(
                    egui::Rect::from_min_max(egui::pos2(x, y), egui::pos2(x + 2.0, r.bottom())),
                    0.0,
                    colors[c].gamma_multiply(0.55),
                );
            }
        }
        let at = resp.hover_pos().map(|p| ((p.x - r.left()) / 2.0).clamp(0.0, 255.0) as usize);
        ui.label(at.map_or(" ".into(), |i| {
            format!("{i}:   R {}   G {}   B {}", self.counts[0][i], self.counts[1][i], self.counts[2][i])
        }));
        ui.horizontal(|ui| {
            for (i, t) in [tr("Red"), tr("Green"), tr("Blue"), tr("Brightness")].into_iter().enumerate() {
                ui.checkbox(&mut self.shown[i], t);
            }
        });
        ui.add_space(6.0);
        !main_button(ui, tr("Close"))
    }
}

pub struct Hex {
    data: Vec<u8>,
    name: String,
}

impl Hex {
    pub fn new(p: &Path) -> Self {
        use std::io::Read;
        let mut data = Vec::new();
        // ponytail: the first 16 MB; reading on demand if someone needs more
        let _ = std::fs::File::open(p).and_then(|f| f.take(16 << 20).read_to_end(&mut data));
        Self { data, name: file_name(p) }
    }
}

impl Dialog for Hex {
    fn title(&self) -> String {
        self.name.clone()
    }

    fn width(&self) -> f32 {
        620.0
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) -> bool {
        ScrollArea::vertical().auto_shrink(false).max_height(420.0).show_rows(
            ui,
            16.0,
            self.data.len().div_ceil(16),
            |ui, rows| {
                for r in rows {
                    let b = &self.data[r * 16..(r * 16 + 16).min(self.data.len())];
                    let hex: String = b.iter().map(|b| format!("{b:02X} ")).collect();
                    let text: String =
                        b.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' }).collect();
                    ui.monospace(format!("{:08X}  {hex:<48} {text}", r * 16));
                }
            },
        );
        ui.add_space(6.0);
        !main_button(ui, tr("Close"))
    }
}

/// The keys, or the options of the command line.
pub struct Help(pub bool);

impl Dialog for Help {
    fn title(&self) -> String {
        if self.0 { tr("Command line") } else { tr("Keys and mouse") }.into()
    }

    fn width(&self) -> f32 {
        if self.0 { 700.0 } else { 460.0 }
    }

    fn show(&mut self, _: &mut App, ui: &mut Ui) -> bool {
        if self.0 {
            ui.add(egui::Label::new(RichText::new(cli::HELP).monospace()).selectable(true));
        } else {
            Grid::new("keys").num_columns(2).striped(true).spacing([24.0, 5.0]).show(ui, |ui| {
                for (t, c) in [
                    (tr("Next file"), Command::Next),
                    (tr("Previous file"), Command::Previous),
                    (tr("Open …"), Command::Open),
                    (tr("Thumbnails"), Command::Thumbs),
                    (tr("Full screen"), Command::Fullscreen),
                    (tr("Zoom in"), Command::ZoomIn),
                    (tr("Zoom out"), Command::ZoomOut),
                    (tr("100 %"), Command::Original),
                    (tr("Fit to window"), Command::Fit(Fit::Window)),
                    (tr("Rotate left"), Command::Left),
                    (tr("Rotate right"), Command::Right),
                    (tr("Crop to selection"), Command::Crop),
                    (tr("Resize …"), Command::Resize),
                    (tr("Adjust colours …"), Command::Colors),
                    (tr("Undo"), Command::Undo),
                    (tr("Save as …"), Command::SaveAs),
                    (tr("Convert or rename many …"), Command::Batch),
                    (tr("Slideshow …"), Command::Slideshow),
                    (tr("Delete"), Command::Delete),
                ] {
                    ui.strong(crate::ui::key_text(c).unwrap_or_default());
                    ui.label(t);
                    ui.end_row();
                }
            });
            ui.add_space(6.0);
            ui.label(tr("The other keys stand beside the commands in the menus."));
            ui.separator();
            for t in [
                tr("Wheel: next or previous picture; moves a picture larger than the window"),
                tr("Ctrl and wheel: zoom"),
                tr("Left button: draw a selection; a click into it makes it as large as the window"),
                tr("Right button: move the picture"),
                tr("Double click: full screen"),
            ] {
                ui.label(t);
            }
        }
        ui.add_space(8.0);
        !main_button(ui, tr("Close"))
    }
}

// ---- changing the picture ----

pub struct Selection {
    rect: Rect,
    size: (u32, u32),
}

impl Selection {
    pub fn new(app: &App) -> Self {
        let size = app.image().map_or((1, 1), |i| i.dimensions());
        Self { rect: app.selection.unwrap_or([0, 0, size.0, size.1]), size }
    }
}

impl Dialog for Selection {
    fn title(&self) -> String {
        tr("Selection by numbers").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let (w, h) = self.size;
        let [x, y, sw, sh] = &mut self.rect;
        Grid::new("selection").num_columns(4).show(ui, |ui| {
            ui.label("X");
            number_field(ui, "X", x, 0..=w - 1);
            ui.label("Y");
            number_field(ui, "Y", y, 0..=h - 1);
            ui.end_row();
            ui.label(tr("Width"));
            number_field(ui, tr("Width"), sw, 1..=w - *x);
            ui.label(tr("Height"));
            number_field(ui, tr("Height"), sh, 1..=h - *y);
            ui.end_row();
        });
        app.selection = Some(self.rect);
        answer(ui, tr("OK")).is_none_or(|yes| {
            if !yes {
                app.selection = None;
            }
            false
        })
    }
}

fn text_ui(ui: &mut Ui, t: &mut Text) {
    with_spoken_name(
        ui.add(TextEdit::multiline(&mut t.text).desired_rows(2).desired_width(f32::INFINITY).hint_text(tr("Text"))),
        tr("Text"),
    );
    ui.horizontal(|ui| {
        ui.label(tr("Size"));
        number_field(ui, tr("Size"), &mut t.size, 4.0..=2000.0);
        color_field(ui, tr("Text colour"), &mut t.color);
        let mut on = t.background.is_some();
        if ui.checkbox(&mut on, tr("Background")).changed() {
            t.background = on.then_some([0, 0, 0, 160]);
        }
        if let Some(b) = &mut t.background {
            color_field(ui, tr("Background"), b);
        }
    });
    ui.horizontal(|ui| {
        corner(ui, tr("Place"), &mut t.corner);
        ui.label(tr("Distance"));
        number_field(ui, tr("Distance from the side"), &mut t.offset[0], -60_000..=60_000);
        number_field(ui, tr("Distance from above or below"), &mut t.offset[1], -60_000..=60_000);
    });
    ui.horizontal(|ui| {
        let text = if t.font.as_os_str().is_empty() { tr("Font file …").to_string() } else { file_name(&t.font) };
        if ui.button(text).clicked() {
            let d = rfd::FileDialog::new().add_filter(tr("Fonts"), &["ttf", "otf", "ttc"]);
            let fonts = Path::new(if cfg!(windows) { r"C:\Windows\Fonts" } else { "/usr/share/fonts" });
            t.font = d.set_directory(fonts).pick_file().unwrap_or_default();
        }
    });
}

pub struct InsertText(Text);

impl InsertText {
    pub fn new(sel: Option<Rect>) -> Self {
        let mut t = Text::default();
        if let Some([.., h]) = sel {
            // the selection says where and how large; the text begins at its corner
            t.offset = [0, 0];
            t.size = (h as f32 * 0.7).max(8.0);
        }
        Self(t)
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        text_ui(ui, &mut self.0);
        // in the text Enter begins a new line
        ui.add_space(8.0);
        let done = ui
            .horizontal(|ui| {
                if main_button(ui, tr("Insert")) { Some(true) } else { button(ui, tr("Cancel")).then_some(false) }
            })
            .inner;
        // the preview knows only the part shown, so it is right when the whole picture can be seen
        if done.is_none() && !self.0.text.is_empty() {
            preview(app, Op::Text(self.0.clone()));
        } else {
            app.preview = None;
        }
        if done == Some(true) && self.0.text.is_empty() {
            return true;
        }
        finish(app, done, || Op::Text(self.0.clone()))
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let text = if self.file.as_os_str().is_empty() { tr("Choose …").to_string() } else { file_name(&self.file) };
        if ui.button(text).clicked()
            && let Some(f) = rfd::FileDialog::new().add_filter(tr("Pictures"), &img::endings()).pick_file()
        {
            self.file = f;
        }
        ui.horizontal(|ui| {
            corner(ui, tr("Place"), &mut self.corner);
            ui.label(tr("Distance"));
            number_field(ui, tr("Distance from the side"), &mut self.at[0], -60_000..=60_000);
            number_field(ui, tr("Distance from above or below"), &mut self.at[1], -60_000..=60_000);
        });
        ui.horizontal(|ui| {
            ui.label(tr("Opacity"));
            with_spoken_name(ui.add(Slider::new(&mut self.percent, 1..=100).suffix(" %")), tr("Opacity"));
        });
        let done = answer(ui, tr("Insert"));
        if done == Some(true) && self.file.as_os_str().is_empty() {
            return true;
        }
        finish(app, done, || Op::Overlay {
            file: self.file.clone(),
            corner: self.corner,
            at: self.at,
            percent: self.percent,
        })
    }
}

pub struct NewPicture {
    size: [u32; 2],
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        ui.horizontal(|ui| {
            number_field(ui, tr("Width"), &mut self.size[0], 1..=30_000);
            ui.label("×");
            number_field(ui, tr("Height"), &mut self.size[1], 1..=30_000);
            color_field(ui, tr("Background"), &mut self.back);
        });
        match answer(ui, tr("OK")) {
            Some(true) => {
                let i = image::RgbaImage::from_pixel(self.size[0], self.size[1], image::Rgba(self.back));
                app.save_changes_then(move |app| app.show_unsaved_picture(i, "new"));
                false
            }
            a => a.is_none(),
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
        let Some(i) = app.image() else { return };
        let (small, k) = self.small.get_or_insert_with(|| {
            let s = ops::shrink(i, 520);
            let k = s.width() as f32 / i.width() as f32;
            (s, k)
        });
        if self.shown.as_ref().is_none_or(|s| s.0 != *op) {
            let mut i = small.clone();
            if op.scaled(*k).run(&mut i, None).is_err() {
                return;
            }
            let c = egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], &i);
            self.shown = Some((op.clone(), ui.ctx().load_texture("sketch", c, egui::TextureOptions::LINEAR)));
        }
        if let Some((_, t)) = &self.shown {
            ui.vertical_centered(|ui| {
                ui.add(egui::Image::new(t).max_size(vec2(ui.available_width(), 260.0)).alt_text(tr("Preview")))
            });
        }
    }
}

#[derive(Default)]
pub struct Turn {
    degrees: f32,
    back: Option<[u8; 4]>,
    sketch: Sketch,
}

impl Dialog for Turn {
    fn title(&self) -> String {
        tr("Rotate by angle").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let back = self.back.get_or_insert([255; 4]);
        ui.horizontal(|ui| {
            with_spoken_name(
                ui.add(Slider::new(&mut self.degrees, -180.0..=180.0).suffix("°").max_decimals(2)),
                tr("Angle"),
            );
            ui.label(tr("Background"));
            color_field(ui, tr("Background"), back);
        });
        let op = Op::Turn { degrees: self.degrees, back: *back };
        self.sketch.show(app, ui, &op);
        finish(app, answer(ui, tr("OK")), || op)
    }
}

/// The settings for a new size; `now` is the size it has, when it is known.
fn resize_ui(ui: &mut Ui, r: &mut Resize, now: Option<(u32, u32)>) {
    ui.horizontal(|ui| {
        ui.radio_value(&mut r.side, Side::Both, tr("Width and height"));
        ui.radio_value(&mut r.side, Side::Long, tr("Long side"));
        ui.radio_value(&mut r.side, Side::Short, tr("Short side"));
    });
    ui.horizontal(|ui| size_fields_ui(ui, r, now));
    if r.side == Side::Both {
        ui.checkbox(&mut r.keep_ratio, tr("Keep the proportions"));
        if now.is_none() {
            ui.label(RichText::new(tr("0 lets the program work out this side.")).weak());
        }
    }
    if now.is_none() {
        ui.checkbox(&mut r.no_larger, tr("Do not make small pictures larger"));
    }
    ui.horizontal(|ui| {
        ui.label(tr("Method"));
        choice(ui, tr("Method"), &mut r.filter, ops::FILTERS);
    });
    ui.checkbox(&mut r.sharpen, tr("Sharpen afterwards"));
}

/// The width and height fields of a new size, with the unit switch.
fn size_fields_ui(ui: &mut Ui, r: &mut Resize, now: Option<(u32, u32)>) {
    let most = if r.percent { 10_000.0 } else { 60_000.0 };
    let a = number_field(ui, tr("Width"), &mut r.width, 0.0..=most);
    if r.side == Side::Both {
        ui.label("×");
        let b = number_field(ui, tr("Height"), &mut r.height, 0.0..=most);
        keep_proportions(r, now, &a, &b);
        percent_ui(ui, r, now);
    } else {
        r.percent = false;
        ui.label(tr("pixels"));
    }
}

/// One number follows the other when the proportions are kept.
fn keep_proportions(r: &mut Resize, now: Option<(u32, u32)>, a: &egui::Response, b: &egui::Response) {
    if let (true, Some((w, h))) = (r.keep_ratio, now) {
        let k = if r.percent { 1.0 } else { h as f32 / w as f32 };
        if a.changed() {
            r.height = (r.width * k).round();
        } else if b.changed() {
            r.width = (r.height / k).round();
        }
    }
}

/// The switch between pixels and percent; a change resets the size.
fn percent_ui(ui: &mut Ui, r: &mut Resize, now: Option<(u32, u32)>) {
    let mut percent = r.percent;
    ui.selectable_value(&mut percent, false, tr("pixels"));
    ui.selectable_value(&mut percent, true, "%");
    if percent != r.percent {
        r.percent = percent;
        (r.width, r.height) = match now {
            _ if percent => (100.0, 100.0),
            Some((w, h)) => (w as f32, h as f32),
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
        let now = app.image().map_or((1, 1), |i| i.dimensions());
        let r = Resize {
            width: now.0 as f32,
            height: now.1 as f32,
            percent: false,
            side: Side::Both,
            ..app.conf.resize.clone()
        };
        Self { resize: r, now }
    }
}

impl Dialog for ResizeDialog {
    fn title(&self) -> String {
        tr("Resize").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let (w, h) = self.now;
        ui.label(tf("Now: {}", &[&format!("{w} × {h}")]));
        ui.horizontal_wrapped(|ui| {
            for (t, k) in [(tr("Half"), 0.5), (tr("Double"), 2.0)] {
                if ui.button(t).clicked() {
                    self.resize = Resize {
                        percent: false,
                        side: Side::Both,
                        width: (w as f32 * k).round(),
                        height: (h as f32 * k).round(),
                        ..self.resize.clone()
                    };
                }
            }
            for (sw, sh) in [(1280.0, 720.0), (1920.0, 1080.0), (2560.0, 1440.0), (3840.0, 2160.0)] {
                if ui.button(format!("{sw} × {sh}")).clicked() {
                    self.resize = Resize {
                        percent: false,
                        side: Side::Both,
                        width: sw,
                        height: sh,
                        keep_ratio: true,
                        ..self.resize.clone()
                    };
                }
            }
        });
        ui.separator();
        resize_ui(ui, &mut self.resize, Some(self.now));
        let (nw, nh) = self.resize.target(w, h);
        ui.label(RichText::new(tf("New: {}", &[&format!("{nw} × {nh}")])).strong());
        let done = answer(ui, tr("Resize"));
        if done == Some(true) {
            app.conf.resize = self.resize.clone();
        }
        finish(app, done, || Op::Resize(self.resize.clone()))
    }
}

fn canvas_ui(ui: &mut Ui, add: &mut [i32; 4], back: &mut [u8; 4]) {
    Grid::new("canvas").num_columns(4).show(ui, |ui| {
        for (i, t) in [tr("Left"), tr("Right"), tr("Top"), tr("Bottom")].into_iter().enumerate() {
            ui.label(t);
            number_field(ui, t, &mut add[[0, 2, 1, 3][i]], -60_000..=60_000);
            if i == 1 {
                ui.end_row();
            }
        }
    });
    ui.horizontal(|ui| {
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        canvas_ui(ui, &mut self.add, &mut self.back);
        let op = Op::Canvas { add: self.add, back: self.back };
        self.sketch.show(app, ui, &op);
        finish(app, answer(ui, tr("OK")), || op)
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        for ((n, c), t) in self.rings.iter_mut().zip([tr("Outside"), tr("Middle"), tr("Inside")]) {
            ui.horizontal(|ui| {
                ui.add_sized(vec2(90.0, 24.0), egui::Label::new(t));
                number_field(ui, t, n, 0..=5000);
                color_field(ui, t, c);
            });
        }
        let op = Op::Frame(self.rings.clone());
        self.sketch.show(app, ui, &op);
        finish(app, answer(ui, tr("OK")), || op)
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        ui.horizontal(|ui| {
            for n in [256, 16, 2] {
                ui.radio_value(&mut self.colors, n, n.to_string());
            }
            number_field(ui, tr("Number of colours"), &mut self.colors, 2..=256);
        });
        ui.checkbox(&mut self.gray, tr("Greyscale"));
        ui.checkbox(&mut self.dither, tr("Mix neighbouring pixels (dither)"));
        finish(app, answer(ui, tr("OK")), || Op::Depth { colors: self.colors, dither: self.dither, gray: self.gray })
    }
}

fn colors_ui(ui: &mut Ui, c: &mut Colors) {
    Grid::new("colors").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
        ui.spacing_mut().slider_width = 190.0;
        let mut row = |t: &str, v: &mut i32, n: i32| {
            ui.label(t);
            // a double click goes back
            if with_spoken_name(ui.add(Slider::new(v, -n..=n)), t).double_clicked() {
                *v = 0;
            }
            ui.end_row();
        };
        row(tr("Brightness"), &mut c.brightness, 255);
        row(tr("Contrast"), &mut c.contrast, 127);
        row(tr("Saturation"), &mut c.saturation, 255);
        row(tr("Red"), &mut c.channels[0], 255);
        row(tr("Green"), &mut c.channels[1], 255);
        row(tr("Blue"), &mut c.channels[2], 255);
        ui.label(tr("Gamma"));
        if with_spoken_name(ui.add(Slider::new(&mut c.gamma, 0.01..=6.99).max_decimals(2)), tr("Gamma"))
            .double_clicked()
        {
            c.gamma = 1.0;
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        colors_ui(ui, &mut self.0);
        // held down, the button shows the picture as it was
        let r = ui.horizontal(|ui| {
            let before = ui.button(tr("Hold to compare")).is_pointer_button_down_on();
            if ui.button(tr("Reset")).clicked() {
                self.0 = Colors::NONE;
            }
            before
        });
        if r.inner || self.0 == Colors::NONE {
            app.preview = None
        } else {
            preview(app, Op::Colors(self.0))
        }
        finish(app, answer(ui, tr("OK")), || Op::Colors(self.0))
    }
}

#[derive(Default)]
pub struct Effects {
    at: usize,
    all: Vec<(String, Op, i32, i32)>,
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        if self.all.is_empty() {
            self.all = crate::ui::effects();
        }
        // strength and buttons stay in sight in a small window
        let height = (ui.ctx().content_rect().height() - 330.0).max(90.0);
        ScrollArea::vertical().auto_shrink([false, true]).max_height(height).show(ui, |ui| {
            for (i, e) in self.all.iter().enumerate() {
                ui.radio_value(&mut self.at, i, &e.0);
            }
        });
        ui.separator();
        let (_, op, low, high) = &mut self.all[self.at];
        if let Op::Effect(_, n) | Op::Plugin(_, n) = op
            && low < high
        {
            ui.label(tr("Strength"));
            with_spoken_name(ui.add(Slider::new(n, *low..=*high)), tr("Strength"));
        }
        let op = op.clone();
        let before = ui.button(tr("Hold to compare")).is_pointer_button_down_on();
        if before {
            app.preview = None
        } else {
            preview(app, op.clone())
        }
        finish(app, answer(ui, tr("OK")), || op)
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

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        ui.label(tr("Click on a colour in the picture to choose it."));
        // the canvas does not take clicks while a dialog is open, so it is safe to use them here
        if let (Some([x, y]), Some(i), true) = (app.view.hover, app.image(), ui.input(|i| i.pointer.primary_clicked()))
            && let Some(p) = i.get_pixel_checked(x, y)
        {
            self.from = p.0;
        }
        ui.horizontal(|ui| {
            color_field(ui, tr("Replace this colour"), &mut self.from);
            ui.label(icon::ARROW_RIGHT);
            color_field(ui, tr("New colour"), &mut self.to);
        });
        ui.label(tr("Also similar colours"));
        with_spoken_name(ui.add(Slider::new(&mut self.near, 0..=255)), tr("Also similar colours"));
        let op = Op::Replace {
            from: [self.from[0], self.from[1], self.from[2]],
            to: [self.to[0], self.to[1], self.to[2]],
            near: self.near,
        };
        preview(app, op.clone());
        finish(app, answer(ui, tr("OK")), || op)
    }
}

// ---- the program ----

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CaptureOptions {
    #[serde(alias = "what")]
    pub target: u8,
    pub seconds: f32,
    #[serde(alias = "hide")]
    pub hide_window: bool,
    /// empty: open it in the window
    pub folder: PathBuf,
    pub name: String,
}

impl Default for CaptureOptions {
    fn default() -> Self {
        Self {
            target: 0,
            seconds: 2.0,
            hide_window: true,
            folder: PathBuf::new(),
            name: "capture_$U(%Y%m%d_%H%M%S)".into(),
        }
    }
}

pub struct Capture(CaptureOptions);

impl Capture {
    pub fn new(o: CaptureOptions) -> Self {
        Self(o)
    }
}

impl Dialog for Capture {
    fn title(&self) -> String {
        tr("Take a screenshot").into()
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        let o = &mut self.0;
        for (i, t) in [
            tr("All screens"),
            tr("The screen with the pointer"),
            tr("The window in front"),
            tr("A part that I select afterwards"),
        ]
        .into_iter()
        .enumerate()
        {
            ui.radio_value(&mut o.target, i as u8, t);
        }
        ui.horizontal(|ui| {
            ui.label(tr("Wait seconds"));
            with_spoken_name(ui.add(DragValue::new(&mut o.seconds).range(0.0..=600.0).speed(0.1)), tr("Wait seconds"));
        });
        ui.checkbox(&mut o.hide_window, tr("Hide this window meanwhile"));
        ui.horizontal(|ui| {
            let mut save = !o.folder.as_os_str().is_empty();
            if ui.checkbox(&mut save, tr("Save at once in the folder")).changed() {
                o.folder = if save { pick_folder(&o.folder).unwrap_or_default() } else { PathBuf::new() };
            }
            ui.label(o.folder.display().to_string());
        });
        match answer(ui, tr("Start")) {
            None => true,
            Some(false) => false,
            Some(true) => {
                app.conf.capture = o.clone();
                let o = o.clone();
                app.save_changes_then(move |app| capture(app, o));
                false
            }
        }
    }
}

fn capture(app: &mut App, o: CaptureOptions) {
    use egui::ViewportCommand::{Focus, Minimized};
    if o.hide_window {
        app.ctx.send_viewport_cmd(Minimized(true));
    }
    app.run_in_background(tr("Waiting for the screenshot …"), move || {
        // the window needs a moment to disappear
        std::thread::sleep(Duration::from_secs_f32(o.seconds.max(if o.hide_window { 0.5 } else { 0.0 })));
        let r = sys::capture_screen(o.target);
        let saved = r.as_ref().ok().filter(|_| !o.folder.as_os_str().is_empty()).map(|i| {
            let d = cli::doc_without_file(i.clone(), "capture");
            let to =
                o.folder.join(format!("{}.png", batch::fill_pattern(&o.name, &batch::FileFacts::of_doc(&d, 0, 1, 1))));
            img::save(&d.frames, &to, &SaveOptions::default(), None).map(|()| to)
        });
        Box::new(move |app| {
            app.ctx.send_viewport_cmd(Minimized(false));
            app.ctx.send_viewport_cmd(Focus);
            match (r, saved) {
                (Err(e), _) | (_, Some(Err(e))) => app.error(e),
                (_, Some(Ok(p))) => app.open(&p),
                (Ok(i), None) => app.show_unsaved_picture(i, "capture"),
            }
        })
    });
}

#[derive(Default)]
pub struct Settings(u8);

impl Dialog for Settings {
    fn title(&self) -> String {
        tr("Settings").into()
    }

    fn width(&self) -> f32 {
        540.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        ui.horizontal(|ui| {
            for (i, t) in [tr("Viewing"), tr("Browsing"), tr("Editing"), tr("Program")].into_iter().enumerate() {
                ui.selectable_value(&mut self.0, i as u8, t);
            }
        });
        ui.separator();
        let c = &mut app.conf;
        let before = (c.rotate_exif, c.smooth);
        ui.set_min_height(290.0);
        match self.0 {
            0 => {
                ui.horizontal(|ui| {
                    ui.label(tr("Open pictures"));
                    let all = [
                        (Fit::OnlyBig, mark("Fit only large pictures")),
                        (Fit::Window, mark("Fit to window")),
                        (Fit::Width, mark("Fit to width")),
                        (Fit::Height, mark("Fit to height")),
                        (Fit::Off, mark("Original size")),
                    ];
                    choice(ui, tr("Open pictures"), &mut c.fit, &all);
                });
                ui.checkbox(&mut c.centered, tr("In the middle of the window"));
                ui.checkbox(&mut c.smooth, tr("Smooth when zooming"));
                ui.checkbox(&mut c.rotate_exif, tr("Turn photos as the camera was held"));
                ui.checkbox(&mut c.checkers, tr("Show transparency as squares"));
                ui.horizontal(|ui| {
                    ui.label(tr("Background"));
                    with_spoken_name(ui.color_edit_button_srgb(&mut c.background), tr("Background"));
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Zoom step in percent (0: fixed steps)"));
                    with_spoken_name(
                        ui.add(DragValue::new(&mut c.zoom_step).range(0.0..=200.0)),
                        tr("Zoom step in percent (0: fixed steps)"),
                    );
                });
                let hint = tr("$D folder, $F file, $X place in the folder, $W $H size, $S file size, $T date");
                ui.label(tr("Text in full screen"));
                with_spoken_name(
                    ui.add(TextEdit::singleline(&mut c.fullscreen_text).desired_width(f32::INFINITY)),
                    tr("Text in full screen"),
                )
                .on_hover_text(hint);
                ui.label(tr("Text in the slideshow"));
                with_spoken_name(
                    ui.add(TextEdit::singleline(&mut c.slideshow_text).desired_width(f32::INFINITY)),
                    tr("Text in the slideshow"),
                )
                .on_hover_text(hint);
            }
            1 => {
                ui.checkbox(&mut c.wheel_browses, tr("The mouse wheel goes to the next picture"));
                ui.checkbox(&mut c.loop_folder, tr("After the last picture comes the first one"));
                ui.checkbox(&mut c.ask_delete, tr("Ask before deleting"));
                ui.checkbox(&mut c.zoom_lock, tr("Keep the zoom for the next picture"));
            }
            2 => {
                ui.horizontal(|ui| {
                    ui.label(tr("Steps that can be undone"));
                    number_field(ui, tr("Steps that can be undone"), &mut c.undo_steps, 0..=20);
                });
                ui.separator();
                ui.label(RichText::new(tr("For saving with Ctrl+S")).strong());
                for f in ["jpg", "png", "tif"] {
                    ui.horizontal(|ui| {
                        ui.add_sized(vec2(50.0, 24.0), egui::Label::new(f.to_uppercase()));
                        ui.vertical(|ui| save_options(ui, f, &mut c.save_options));
                    });
                }
            }
            _ => {
                ui.horizontal(|ui| {
                    ui.label(tr("Look"));
                    let old = c.look;
                    ui.radio_value(&mut c.look, Look::System, tr("Like the system"));
                    ui.radio_value(&mut c.look, Look::Light, tr("Light"));
                    ui.radio_value(&mut c.look, Look::Dark, tr("Dark"));
                    if old != c.look {
                        crate::ui::look(&app.ctx, c.look);
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Size of the toolbar"));
                    with_spoken_name(
                        ui.add(Slider::new(&mut c.icon_size, 14.0..=48.0).step_by(2.0)),
                        tr("Size of the toolbar"),
                    );
                });
                let mut on = !c.update_off;
                if ui.checkbox(&mut on, tr("Look for updates at start (every 6 hours at most)")).changed() {
                    c.update_off = !on;
                }
                ui.add_space(6.0);
                ui.label(RichText::new(tf("The settings are in {}", &[&crate::conf::settings_dir().display()])).weak());
            }
        }
        if before != (app.conf.rotate_exif, app.conf.smooth) {
            app.view.changed();
        }
        ui.add_space(8.0);
        let close = main_button(ui, tr("Close"));
        if close {
            app.conf.store();
        }
        !close
    }
}

/// One button per file type; returns the type whose button was clicked.
fn type_buttons(ui: &mut Ui, list: &[(String, bool)]) -> Option<String> {
    let mut pick = None;
    ui.horizontal_wrapped(|ui| {
        for (t, on) in list {
            if type_button(ui, t, *on) {
                pick = Some(t.clone());
            }
        }
    });
    pick
}

/// A button for a file type; marked when Pixel Panel opens it. True when it is clicked.
fn type_button(ui: &mut Ui, t: &str, on: bool) -> bool {
    let text = if on { format!("{} .{t}", icon::CHECK) } else { format!(".{t}") };
    let tip = if on { tr("Opens with Pixel Panel") } else { tr("Click to choose the program for this type") };
    ui.selectable_label(on, text).on_hover_text(tip).clicked()
}

/// Which files open with this program.
#[derive(Default)]
pub struct Types {
    list: Vec<(String, bool)>,
    asked: f64,
}

impl Dialog for Types {
    fn title(&self) -> String {
        tr("Open file types with Pixel Panel").into()
    }

    fn width(&self) -> f32 {
        500.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        // the person changes it in another window, so look again from time to time
        let now = ui.input(|i| i.time);
        if self.list.is_empty() || now - self.asked > 2.0 {
            self.asked = now;
            self.list = sys::file_types().into_iter().map(|t| (t.clone(), sys::is_default(&t))).collect();
        }
        ui.ctx().request_repaint_after(Duration::from_secs(2));
        ui.label(if cfg!(windows) {
            tr("Windows lets only you choose the default program. The button opens its settings at the right place; there one click is enough for all types.")
        } else {
            tr("One click makes Pixel Panel the default program for all these types.")
        });
        ui.add_space(4.0);
        if main_button(ui, tr("Make it the default for all"))
            && let Err(e) = sys::choose_defaults()
        {
            app.error(e);
        }
        ui.add_space(6.0);
        ui.label(tr("Or for single types:"));
        if let Some(t) = type_buttons(ui, &self.list) {
            // the window of the system waits for an answer
            app.run_in_background(tr("Working …"), move || {
                let r = sys::make_default(&t);
                Box::new(move |app| r.unwrap_or_else(|e| app.error(e)))
            });
            self.asked = 0.0;
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let close = main_button(ui, tr("Close"));
            if button(ui, tr("Remove from the lists of the system"))
                && let Err(e) = sys::unregister()
            {
                app.error(e);
            }
            !close
        })
        .inner
    }
}

/// One plugin in a frame: its switch, what it does and its problem if any.
fn plugin_ui(ui: &mut Ui, app: &mut App, p: &plugin::Plugin) {
    let key = p.key();
    let mut on = !app.conf.plugins_off.contains(&key);
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_width(ui.available_width());
        if ui.checkbox(&mut on, RichText::new(format!("{}  {}", tr_any(&p.name), p.version)).strong()).changed() {
            app.conf.plugins_off.retain(|k| *k != key);
            if !on {
                app.conf.plugins_off.push(key.clone());
            }
        }
        ui.label(tr_any(&p.description));
        let files = p.endings.iter().map(|e| format!(".{e}")).collect::<Vec<_>>().join(" ");
        ui.label(
            RichText::new(
                [files, p.effects.iter().map(|name| tr_any(name)).collect::<Vec<_>>().join(", ")]
                    .iter()
                    .filter(|t| !t.is_empty())
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("   "),
            )
            .weak(),
        );
        if let Some(e) = &p.problem {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
    });
}

pub struct Plugins;

impl Dialog for Plugins {
    fn title(&self) -> String {
        tr("Plugins").into()
    }

    fn width(&self) -> f32 {
        540.0
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        if plugin::all().is_empty() {
            ui.label(tr("There are no plugins."));
        }
        for p in plugin::all() {
            plugin_ui(ui, app, p);
        }
        let changed = plugin::all().iter().any(|p| p.disabled != app.conf.plugins_off.contains(&p.key()));
        ui.label(if changed {
            tr("Changes count from the next start.")
        } else {
            tr("Put more plugins into this folder:")
        });
        let dir = crate::conf::settings_dir().join("Plugins");
        ui.horizontal(|ui| {
            let close = main_button(ui, tr("Close"));
            if button(ui, tr("Open the folder for plugins"))
                && let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| open::that_detached(&dir))
            {
                app.error(e.to_string());
            }
            !close
        })
        .inner
    }
}
