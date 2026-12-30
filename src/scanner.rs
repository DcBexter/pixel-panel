//! The window for scanning on Linux, which has none of its own as Windows does. SANE does the work through its program
//! `scanimage`, and that also tells what a scanner can do.
use crate::conf::ScanChoice;
use crate::dialogs::{Dialog, answer_if, number_field};
use crate::lang::{tf, tr};
use crate::scan::{missing, no_scanner};
use crate::ui::{button, with_spoken_name};
use crate::{App, caught, in_back};
use eframe::egui::{self, Slider, Ui};
use image::RgbaImage;
use rust_bausteine::look::{slider, step};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Left, top, width and height in millimetres on the glass.
type Area = [f32; 4];

/// Width and height in millimetres.
const PAPER: &[(&str, f32, f32)] = &[
    ("A3", 297.0, 420.0),
    ("A4", 210.0, 297.0),
    ("A5", 148.0, 210.0),
    ("A6", 105.0, 148.0),
    ("Letter", 215.9, 279.4),
    ("Legal", 215.9, 355.6),
];

/// Offered when a scanner can do any resolution.
const RESOLUTIONS: &[u32] = &[75, 100, 150, 200, 300, 400, 600, 1200, 2400, 4800];

/// The brightness or the contrast.
#[derive(Clone, Debug, PartialEq)]
struct Light {
    range: RangeInclusive<f32>,
    /// what the scanner takes by itself
    usual: f32,
    value: f32,
}

impl Light {
    fn read(text: &str, name: &str) -> Option<Self> {
        let (values, set) = option(text, name)?;
        let usual = number(set)?;
        Some(Self { range: range(values)?, usual, value: usual })
    }

    fn changed(&self) -> Option<f32> {
        (self.value != self.usual).then_some(self.value)
    }
}

/// What a scanner can do with the source and the colours that are set.
#[derive(Clone, Debug, Default, PartialEq)]
struct Options {
    sources: Vec<String>,
    source: String,
    modes: Vec<String>,
    mode: String,
    resolutions: Vec<u32>,
    /// of the glass in millimetres, when the scanner can scan a part of it
    size: Option<[f32; 2]>,
    brightness: Option<Light>,
    contrast: Option<Light>,
}

/// The values of an option and what is set, from a line like `--mode Gray|Color [Gray]`; None when it cannot be used now.
fn option<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    text.lines().find_map(|line| {
        let (values, set) = line.trim_start().strip_prefix(name)?.strip_prefix(' ')?.split_once(" [")?;
        let set = set.split(']').next()?;
        let values = values.split(" (in steps").next()?;
        (!matches!(set, "inactive" | "read-only")).then_some((values, set))
    })
}

/// The number at the beginning, without the unit after it.
fn number(text: &str) -> Option<f32> {
    let end = text.find(|sign: char| !matches!(sign, '0'..='9' | '.' | '-')).unwrap_or(text.len());
    text[..end].parse().ok()
}

fn range(values: &str) -> Option<RangeInclusive<f32>> {
    let (from, to) = values.split_once("..")?;
    Some(number(from)?..=number(to)?)
}

impl Options {
    fn read(text: &str) -> Self {
        // some options can also be left to the scanner
        let words = |name| -> (Vec<String>, String) {
            option(text, name).map_or_else(Default::default, |(values, set)| {
                let known = values.split('|').filter(|value| !value.is_empty() && *value != "auto");
                (known.map(String::from).collect(), set.into())
            })
        };
        let resolutions = option(text, "--resolution").map_or_else(Vec::new, |(values, set)| match range(values) {
            Some(range) => {
                let usual: Vec<u32> =
                    RESOLUTIONS.iter().copied().filter(|&resolution| range.contains(&(resolution as f32))).collect();
                if usual.is_empty() { number(set).map(|set| set as u32).into_iter().collect() } else { usual }
            }
            None => values.split('|').filter_map(number).map(|resolution| resolution as u32).collect(),
        });
        // old scanners count in pixels, and nobody knows how large those are
        let length = |name| option(text, name).filter(|(values, _)| values.ends_with("mm"));
        let most = |name| length(name).and_then(|(values, _)| range(values)).map(|range| *range.end());
        let ((sources, source), (modes, mode)) = (words("--source"), words("--mode"));
        Self {
            sources,
            source,
            modes,
            mode,
            resolutions,
            size: most("-x").zip(most("-y")).map(|(width, height)| [width, height]),
            brightness: Light::read(text, "--brightness"),
            contrast: Light::read(text, "--contrast"),
        }
    }

    /// What was chosen last where the scanner has it, otherwise what suits most papers.
    fn fit(&self, choice: &mut ScanChoice) {
        choice.source.clone_from(&self.source);
        if !self.modes.contains(&choice.mode) {
            let color = self.modes.iter().find(|mode| mode.to_lowercase().contains("color"));
            choice.mode.clone_from(color.unwrap_or(&self.mode));
        }
        if !self.resolutions.contains(&choice.resolution) {
            choice.resolution =
                self.resolutions.iter().copied().min_by_key(|resolution| resolution.abs_diff(300)).unwrap_or(0);
        }
    }
}

fn is_feeder(source: &str) -> bool {
    let source = source.to_lowercase();
    ["adf", "feeder", "duplex"].iter().any(|name| source.contains(name))
}

/// The usual names of the scanners in the language of the program, the others as they are.
fn shown(name: &str) -> String {
    match name.to_lowercase().as_str() {
        "flatbed" => tr("Flatbed").into(),
        "adf" | "automatic document feeder" => tr("Document feeder").into(),
        "color" => tr("Colour").into(),
        "gray" | "grayscale" | "true gray" => tr("Greyscale").into(),
        "lineart" | "black & white" => tr("Black and white").into(),
        _ => name.into(),
    }
}

// ---- scanimage ----

/// Runs `scanimage` in this folder until it ends or is told to stop. What it prints goes into the files `out` and
/// `errors` there. True when it went well.
fn run(args: &[String], folder: &Path, stop: &AtomicBool, mut meanwhile: impl FnMut()) -> Result<bool, String> {
    let file = |name: &str| std::fs::File::create(folder.join(name)).map_err(|error| error.to_string());
    let mut child = Command::new("scanimage")
        .args(args)
        .current_dir(folder)
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(file("out")?)
        .stderr(file("errors")?)
        .spawn()
        .map_err(|error| match error.kind() {
            std::io::ErrorKind::NotFound => missing("sane-utils / sane-backends"),
            _ => format!("scanimage: {error}"),
        })?;
    let mut stopped: Option<Instant> = None;
    loop {
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            return Ok(status.success());
        }
        if stop.load(Relaxed) {
            match stopped {
                None => {
                    // like Ctrl+C: it tells the scanner to move back before it ends
                    // SAFETY: the process is ours and was not waited for, so the number is still its own
                    unsafe { libc::kill(child.id() as libc::pid_t, libc::SIGINT) };
                    stopped = Some(Instant::now());
                }
                Some(since) if since.elapsed() > Duration::from_secs(10) => {
                    let _ = child.kill();
                }
                Some(_) => {}
            }
        }
        meanwhile();
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// What went wrong, from what `scanimage` has printed.
fn reason(folder: &Path) -> String {
    let text = std::fs::read(folder.join("errors")).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    if text.contains("no SANE devices") {
        return no_scanner();
    }
    if text.contains("out of documents") {
        return tr("There is no paper in the feeder.").into();
    }
    let noise = ["Scanning ", "Scanned ", "Batch ", "Output format", "scanimage: rounded value"];
    let last = text.lines().rfind(|line| !line.trim().is_empty() && !noise.iter().any(|start| line.starts_with(start)));
    last.unwrap_or("scanimage?").trim().into()
}

/// The answer to a question that needs no paper.
fn ask(args: &[String], stop: &AtomicBool) -> Result<String, String> {
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    if !run(args, folder.path(), stop, || {})? {
        return Err(reason(folder.path()));
    }
    let text = std::fs::read(folder.path().join("out")).map_err(|error| error.to_string())?;
    Ok(String::from_utf8_lossy(&text).into_owned())
}

/// The names for SANE and for the person. This looks through the network too, which takes some seconds.
fn find_scanners(stop: &AtomicBool) -> Result<Vec<(String, String)>, String> {
    let text = ask(&["--formatted-device-list=%d\t%v %m%n".into()], stop)?;
    let mut list: Vec<(String, String)> =
        text.lines().filter_map(|line| line.split_once('\t')).map(|(id, name)| (id.into(), name.into())).collect();
    // two of the same kind
    let names: Vec<String> = list.iter().map(|(_, name)| name.clone()).collect();
    for (id, name) in &mut list {
        if names.iter().filter(|other| *other == name).count() > 1 {
            *name = format!("{name} ({id})");
        }
    }
    // one that SANE is told to use does not have to be in the list
    if let Some(own) = own_scanner().filter(|own| !list.iter().any(|(id, _)| id == own)) {
        list.insert(0, (own.clone(), own));
    }
    if list.is_empty() { Err(no_scanner()) } else { Ok(list) }
}

fn own_scanner() -> Option<String> {
    std::env::var("SANE_DEFAULT_DEVICE").ok().filter(|own| !own.is_empty())
}

fn read_options(choice: &ScanChoice, stop: &AtomicBool) -> Result<Options, String> {
    let mut args = vec![format!("--device-name={}", choice.scanner)];
    args.extend(source_and_mode(choice));
    args.push("--all-options".into());
    Ok(Options::read(&ask(&args, stop)?))
}

/// What the other options depend on.
fn source_and_mode(choice: &ScanChoice) -> impl Iterator<Item = String> {
    let set = [("source", &choice.source), ("mode", &choice.mode)].into_iter().filter(|(_, value)| !value.is_empty());
    set.map(|(name, value)| format!("--{name}={value}"))
}

/// What `scanimage` is to do for these pages.
fn scan_args(choice: &ScanChoice, area: Option<Area>, light: [Option<f32>; 2], all_pages: bool) -> Vec<String> {
    let mut args = vec![
        format!("--device-name={}", choice.scanner),
        "--format=png".into(),
        // in the folder it runs in
        "--batch=page%04d.png".into(),
    ];
    if !all_pages {
        args.push("--batch-count=1".into());
    }
    args.extend(source_and_mode(choice));
    if choice.resolution > 0 {
        args.push(format!("--resolution={}", choice.resolution));
    }
    for (name, value) in ["brightness", "contrast"].into_iter().zip(light) {
        args.extend(value.map(|value| format!("--{name}={value}")));
    }
    for (name, value) in ["-l", "-t", "-x", "-y"].into_iter().zip(area.into_iter().flatten()) {
        args.extend([name.into(), format!("{value:.2}")]);
    }
    args
}

/// The pages that are whole, in their order.
fn page_files(folder: &Path) -> Vec<PathBuf> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut pages: Vec<PathBuf> = files.filter(|path| path.extension().is_some_and(|end| end == "png")).collect();
    pages.sort();
    pages
}

/// The pages, and what went wrong after them. None and no error when it was stopped before the first one was done.
fn scan(args: &[String], stop: &AtomicBool, count: &AtomicUsize) -> Result<(Vec<RgbaImage>, Option<String>), String> {
    let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
    let went_well = run(args, folder.path(), stop, || count.store(page_files(folder.path()).len(), Relaxed))?;
    let files = page_files(folder.path());
    let stopped = stop.load(Relaxed);
    if files.is_empty() && !stopped {
        return Err(reason(folder.path()));
    }
    let mut problem = (!went_well && !stopped).then(|| reason(folder.path()));
    let mut pages = Vec::new();
    for file in files {
        match crate::img::load(&file, 0, false) {
            Ok(page) => pages.extend(page.frames.into_iter().next().map(|frame| Arc::unwrap_or_clone(frame.0))),
            // the page it was at when it was stopped
            Err(_) if stopped => {}
            Err(error) => problem = Some(error),
        }
    }
    match problem {
        Some(problem) if pages.is_empty() => Err(problem),
        problem => Ok((pages, problem)),
    }
}

// ---- the window ----

enum Answer {
    Scanners(Vec<(String, String)>),
    Options(Options),
    Preview(Option<RgbaImage>),
    Pages(Vec<RgbaImage>, Option<String>),
}

/// What `scanimage` is doing. It ends when nobody waits for it any more.
struct Job {
    title: &'static str,
    /// the scanner moves, so the person can stop it
    scans: bool,
    answer: Receiver<Result<Answer, String>>,
    stop: Arc<AtomicBool>,
    pages: Arc<AtomicUsize>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

/// The preview takes the place of the picture in the window, where a part of it can be selected.
struct Preview {
    picture: Arc<RgbaImage>,
    /// the selection that `area` already knows
    selection: Option<[u32; 4]>,
    /// what was open before
    before: Option<PathBuf>,
    in_thumbs: bool,
}

impl Preview {
    /// Whether it is still in the window, and as it was scanned.
    fn is_shown(&self, app: &App) -> bool {
        app.image().is_some_and(|picture| Arc::ptr_eq(picture, &self.picture))
    }
}

pub struct ScanDialog {
    choice: ScanChoice,
    scanners: Vec<(String, String)>,
    options: Option<Options>,
    /// the options were asked for once more, now with the colours that suit best
    asked_mode: bool,
    /// of the glass, when the options were there last
    options_size: Option<[f32; 2]>,
    /// None: all of it
    area: Option<Area>,
    preview: Option<Preview>,
    job: Option<Job>,
    /// done, and what went wrong after them
    pages: Option<(Vec<RgbaImage>, Option<String>)>,
}

impl ScanDialog {
    pub fn new(app: &App) -> Self {
        let mut choice = app.conf.scan.clone();
        if let Some(own) = own_scanner().filter(|_| choice.scanner.is_empty()) {
            (choice.scanner, choice.name) = (own.clone(), own);
        }
        let mut dialog = Self {
            choice,
            scanners: Vec::new(),
            options: None,
            asked_mode: false,
            options_size: None,
            area: None,
            preview: None,
            job: None,
            pages: None,
        };
        // the one from the last time is there at once, looking for all of them takes some seconds
        if dialog.choice.scanner.is_empty() {
            dialog.find(&app.ctx);
        } else {
            dialog.ask_options(&app.ctx);
        }
        dialog
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        (title, scans): (&'static str, bool),
        work: impl FnOnce(&AtomicBool, &AtomicUsize) -> Result<Answer, String> + Send + 'static,
    ) {
        let (stop, pages) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let (stop_there, pages_there) = (stop.clone(), pages.clone());
        let answer = in_back(ctx, move || caught(move || work(&stop_there, &pages_there)).flatten());
        self.job = Some(Job { title, scans, answer, stop, pages });
    }

    fn find(&mut self, ctx: &egui::Context) {
        self.options = None;
        self.start(ctx, (tr("Looking for scanners …"), false), |stop, _| find_scanners(stop).map(Answer::Scanners));
    }

    fn ask_options(&mut self, ctx: &egui::Context) {
        self.options = None;
        self.asked_mode = false;
        let choice = self.choice.clone();
        self.start(ctx, (tr("Waiting for the scanner …"), false), move |stop, _| {
            read_options(&choice, stop).map(Answer::Options)
        });
    }

    /// All of the glass in a low resolution.
    fn scan_preview(&mut self, ctx: &egui::Context) {
        let Some(options) = &self.options else { return };
        let mut choice = self.choice.clone();
        let low = options.resolutions.iter().copied().filter(|&resolution| resolution >= 75).min();
        choice.resolution = low.or(options.resolutions.iter().copied().max()).unwrap_or(0);
        let args = scan_args(&choice, options.size.map(|[width, height]| [0.0, 0.0, width, height]), [None; 2], false);
        self.start(ctx, (tr("Waiting for the scanner …"), true), move |stop, count| {
            scan(&args, stop, count).map(|(pages, _)| Answer::Preview(pages.into_iter().next()))
        });
    }

    fn scan(&mut self, ctx: &egui::Context) {
        let Some(options) = &self.options else { return };
        let all = options.size.map(|[width, height]| [0.0, 0.0, width, height]);
        let light = [&options.brightness, &options.contrast].map(|light| light.as_ref().and_then(Light::changed));
        let args = scan_args(&self.choice, self.area.or(all), light, is_feeder(&self.choice.source));
        self.start(ctx, (tr("Waiting for the scanner …"), true), move |stop, count| {
            scan(&args, stop, count).map(|(pages, problem)| Answer::Pages(pages, problem))
        });
    }

    fn take_answer(&mut self, app: &mut App) {
        let Some(job) = &self.job else { return };
        let answer = match job.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("scanimage?".into()),
        };
        self.job = None;
        match answer {
            Ok(Answer::Scanners(list)) => {
                if !list.iter().any(|(id, _)| *id == self.choice.scanner)
                    && let Some((id, name)) = list.first()
                {
                    let resolution = self.choice.resolution;
                    self.choice =
                        ScanChoice { scanner: id.clone(), name: name.clone(), resolution, ..Default::default() };
                }
                self.scanners = list;
                self.ask_options(&app.ctx);
            }
            Ok(Answer::Options(options)) => {
                options.fit(&mut self.choice);
                if self.choice.mode != options.mode && !self.asked_mode {
                    // other colours can come with other options
                    self.ask_options(&app.ctx);
                    self.asked_mode = true;
                    return;
                }
                // another source can be smaller
                if self.options_size != options.size {
                    self.area = None;
                    self.options_size = options.size;
                }
                self.options = Some(options);
            }
            Ok(Answer::Preview(None)) => {}
            Ok(Answer::Preview(Some(picture))) => self.show_preview(app, picture),
            Ok(Answer::Pages(pages, problem)) => self.pages = (!pages.is_empty()).then_some((pages, problem)),
            // the one from the last time is not there, but maybe another one
            Err(_) if self.options.is_none() && self.scanners.is_empty() && !self.choice.scanner.is_empty() => {
                self.choice = ScanChoice { resolution: self.choice.resolution, ..Default::default() };
                self.find(&app.ctx);
            }
            Err(error) => app.error(error),
        }
    }

    // ---- preview ----

    fn show_preview(&mut self, app: &mut App, picture: RgbaImage) {
        let (before, in_thumbs) = match self.preview.take() {
            Some(preview) => (preview.before, preview.in_thumbs),
            None => (app.path().map(Path::to_path_buf), app.in_thumbs),
        };
        app.show_unsaved_picture(picture, tr("Preview"));
        // nobody misses it
        app.dirty = false;
        let Some(picture) = app.image().cloned() else { return };
        self.preview = Some(Preview { picture, selection: None, before, in_thumbs });
        self.select_area(app);
    }

    /// The selection in the preview is the area, and the other way round.
    fn select_area(&mut self, app: &mut App) {
        let Some(size) = self.options.as_ref().and_then(|options| options.size) else { return };
        let Some(preview) = self.preview.as_mut().filter(|preview| preview.is_shown(app)) else { return };
        app.selection = self.area.map(|area| to_pixels(area, size, preview.picture.dimensions()));
        preview.selection = app.selection;
    }

    fn take_selection(&mut self, app: &App) {
        let Some(size) = self.options.as_ref().and_then(|options| options.size) else { return };
        let Some(preview) = self.preview.as_mut().filter(|preview| preview.is_shown(app)) else { return };
        if app.selection != preview.selection {
            preview.selection = app.selection;
            self.area = app.selection.map(|part| to_millimetres(part, size, preview.picture.dimensions()));
        }
    }

    // ---- fields ----

    fn fields(&mut self, app: &mut App, ui: &mut Ui) {
        egui::Grid::new("scan").num_columns(2).show(ui, |ui| {
            ui.label(tr("Scanner"));
            ui.horizontal(|ui| {
                let mut id = self.choice.scanner.clone();
                pick(ui, tr("Scanner"), &mut id, self.scanners.iter().cloned(), &self.choice.name);
                if id != self.choice.scanner {
                    let name = self.scanners.iter().find(|scanner| scanner.0 == id).map(|scanner| scanner.1.clone());
                    let resolution = self.choice.resolution;
                    self.choice =
                        ScanChoice { scanner: id, name: name.unwrap_or_default(), resolution, ..Default::default() };
                    self.ask_options(ui.ctx());
                }
                if ui.button(tr("Search again")).clicked() {
                    self.find(ui.ctx());
                }
            });
            ui.end_row();
            if self.options.is_some() {
                self.option_fields(app, ui);
            }
        });
    }

    fn option_fields(&mut self, app: &mut App, ui: &mut Ui) {
        let Some(mut options) = self.options.take() else { return };
        let words = |list: &[String]| list.iter().map(|name| (name.clone(), shown(name))).collect::<Vec<_>>();
        let (source, mode) = (self.choice.source.clone(), self.choice.mode.clone());
        if !options.sources.is_empty() {
            ui.label(tr("Source"));
            pick(ui, tr("Source"), &mut self.choice.source, words(&options.sources), "");
            ui.end_row();
        }
        if !options.modes.is_empty() {
            ui.label(tr("Colours"));
            pick(ui, tr("Colours"), &mut self.choice.mode, words(&options.modes), "");
            ui.end_row();
        }
        if !options.resolutions.is_empty() {
            ui.label(tr("Resolution"));
            let list = options.resolutions.iter().map(|&resolution| (resolution, format!("{resolution} dpi")));
            pick(ui, tr("Resolution"), &mut self.choice.resolution, list, "");
            ui.end_row();
        }
        for (name, light) in [(tr("Brightness"), &mut options.brightness), (tr("Contrast"), &mut options.contrast)] {
            if let Some(Light { range, value, .. }) = light {
                ui.label(name);
                with_spoken_name(slider(ui, Slider::new(value, range.clone()).fixed_decimals(0)), name);
                ui.end_row();
            }
        }
        let size = options.size;
        self.options = Some(options);
        if let Some(size) = size {
            self.area_fields(app, ui, size);
        }
        // each source has its own options, and some do not go with all colours
        if self.choice.source != source {
            self.choice.mode.clear();
        }
        if (&self.choice.source, &self.choice.mode) != (&source, &mode) {
            self.ask_options(ui.ctx());
        }
    }

    fn area_fields(&mut self, app: &mut App, ui: &mut Ui, size: [f32; 2]) {
        let before = self.area;
        ui.label(tr("Area"));
        pick(ui, tr("Area"), &mut self.area, papers(size), tr("Own selection"));
        ui.end_row();
        let shown_area = self.area.unwrap_or([0.0, 0.0, size[0], size[1]]);
        let area = millimetre_fields(ui, shown_area, size);
        if area != shown_area {
            self.area = Some(on_the_glass(area, size));
        }
        if self.area != before {
            self.select_area(app);
        }
    }
}

/// The areas to choose from: all of the glass, and the papers that lie on it.
fn papers(size: [f32; 2]) -> Vec<(Option<Area>, String)> {
    // the glass is often a little smaller than its paper
    let fitting = PAPER.iter().filter(|paper| paper.1 <= size[0] + 2.0 && paper.2 <= size[1] + 2.0);
    let named =
        fitting.map(|paper| (Some([0.0, 0.0, paper.1.min(size[0]), paper.2.min(size[1])]), paper.0.to_string()));
    std::iter::once((None, tr("Everything").to_string())).chain(named).collect()
}

/// The fields for the area in two rows: where it begins, and how large it is. Returns what they say now.
fn millimetre_fields(ui: &mut Ui, mut area: Area, size: [f32; 2]) -> Area {
    for (index, names) in [[tr("Left"), tr("Top")], [tr("Width"), tr("Height")]].into_iter().enumerate() {
        ui.label(names.join(if index == 0 { ", " } else { " × " }));
        ui.horizontal(|ui| {
            for (axis, name) in names.into_iter().enumerate() {
                let most = if index == 0 { size[axis] - 1.0 } else { size[axis] - area[axis] };
                let least = index as f32;
                number_field(ui, name, &mut area[index * 2 + axis], least..=most.max(least));
            }
            ui.label("mm");
        });
        ui.end_row();
    }
    area
}

/// The same place, but not larger than what is left of the glass there.
fn on_the_glass([left, top, width, height]: Area, size: [f32; 2]) -> Area {
    [left, top, width.min(size[0] - left), height.min(size[1] - top)]
}

/// A list to choose from; `other` stands there when the value is not in it.
fn pick<T: PartialEq>(
    ui: &mut Ui,
    name: &str,
    value: &mut T,
    list: impl IntoIterator<Item = (T, String)>,
    other: &str,
) {
    let list: Vec<(T, String)> = list.into_iter().collect();
    let text = list.iter().find(|entry| entry.0 == *value).map_or(other, |entry| &entry.1);
    let combo = egui::ComboBox::from_id_salt(name).selected_text(text).width(200.0).truncate();
    let response = combo.show_ui(ui, |ui| {
        for (choice, text) in list {
            ui.selectable_value(value, choice, text);
        }
    });
    with_spoken_name(response.response, name);
}

fn to_pixels([left, top, width, height]: Area, size: [f32; 2], (columns, rows): (u32, u32)) -> [u32; 4] {
    let part = |from: f32, length: f32, size: f32, count: u32| {
        let first = ((from / size * count as f32).round() as u32).min(count - 1);
        (first, ((length / size * count as f32).round() as u32).clamp(1, count - first))
    };
    let ((x, width), (y, height)) = (part(left, width, size[0], columns), part(top, height, size[1], rows));
    [x, y, width, height]
}

fn to_millimetres([x, y, width, height]: [u32; 4], size: [f32; 2], (columns, rows): (u32, u32)) -> Area {
    let (across, down) = (size[0] / columns as f32, size[1] / rows as f32);
    [x as f32 * across, y as f32 * down, width as f32 * across, height as f32 * down]
}

impl Dialog for ScanDialog {
    fn title(&self) -> String {
        tr("Scan").into()
    }

    /// The preview is where the picture is.
    fn at_side(&self) -> bool {
        true
    }

    fn show(&mut self, app: &mut App, ui: &mut Ui) {
        self.take_answer(app);
        self.take_selection(app);
        ui.add_enabled_ui(self.job.is_none(), |ui| {
            self.fields(app, ui);
            if self.options.is_some() {
                ui.add_space(step::XS);
                let feeder = is_feeder(&self.choice.source);
                let preview = ui.add_enabled(!feeder, egui::Button::new(tr("Preview")));
                if preview.on_disabled_hover_text(tr("A preview would use up the first page.")).clicked() {
                    self.scan_preview(ui.ctx());
                }
                if self.preview.as_ref().is_some_and(|preview| preview.is_shown(app)) {
                    ui.label(tr("Draw a selection in the picture to scan only this part."));
                }
            }
        });
        if let Some(job) = &self.job {
            ui.add_space(step::XS);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(match job.pages.load(Relaxed) {
                    0 => job.title.to_string(),
                    count => tf("Pages scanned: {}", &[&count]),
                });
            });
        }
    }

    fn buttons(&mut self, app: &mut App, ui: &mut Ui) -> bool {
        if let Some((pages, problem)) = self.pages.take() {
            app.conf.scan = self.choice.clone();
            // the scan takes the place of the preview
            self.preview = None;
            app.save_changes_then(move |app| {
                app.show_scanned(pages);
                if let Some(problem) = problem {
                    app.error(problem);
                }
            });
            return false;
        }
        if let Some(job) = self.job.as_ref().filter(|job| job.scans) {
            let stopping = job.stop.load(Relaxed);
            if ui.add_enabled_ui(!stopping, |ui| button(ui, tr("Cancel"))).inner {
                job.stop.store(true, Relaxed);
            }
            return true;
        }
        let blocked = self.options.is_none().then(|| tr("Waiting for the scanner …"));
        match answer_if(ui, tr("Scan"), blocked) {
            Some(true) => self.scan(ui.ctx()),
            Some(false) => return false,
            None => {}
        }
        true
    }

    fn closed(&mut self, app: &mut App) {
        let Some(preview) = self.preview.take().filter(|preview| preview.is_shown(app)) else { return };
        app.reset();
        if let Some(path) = preview.before {
            app.open(&path);
        }
        app.in_thumbs = preview.in_thumbs;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn options_of_scanners_are_read() {
        let hp = "
All options specific to device `hpaio:/net/x':
  Scan mode:
    --mode auto|Lineart|Gray|Color [Lineart]
        Selects the scan mode.
    --resolution 75|100|200|300|600|1200dpi [75]
    --source Flatbed|ADF|Duplex [ADF] [advanced]
  Advanced:
    --brightness -1000..1000 (in steps of 1) [0]
    --contrast -100..100% (in steps of 1) [inactive]
  Geometry:
    -l 0..215.9mm [0]
    -t 0..355.6mm [0]
    -x 0..215.9mm (in steps of 0.0999908) [215.9]
    -y 0..355.6mm [355.6]";
        let options = Options::read(hp);
        let expected = Options {
            sources: ["Flatbed", "ADF", "Duplex"].map(String::from).into(),
            source: "ADF".into(),
            modes: ["Lineart", "Gray", "Color"].map(String::from).into(),
            mode: "Lineart".into(),
            resolutions: vec![75, 100, 200, 300, 600, 1200],
            size: Some([215.9, 355.6]),
            brightness: Some(Light { range: -1000.0..=1000.0, usual: 0.0, value: 0.0 }),
            contrast: None,
        };
        assert_eq!(options, expected);
        let mut choice = ScanChoice::default();
        options.fit(&mut choice);
        assert_eq!((&*choice.source, &*choice.mode, choice.resolution), ("ADF", "Color", 300));
        // any resolution, and a size that is not in millimetres
        let other =
            Options::read("  --resolution 50..600dpi (in steps of 1) [50]\n  -x 0..5000pel [1]\n  -y 0..9mm [1]");
        assert_eq!((other.resolutions, other.size), (vec![75, 100, 150, 200, 300, 400, 600], None));
        assert_eq!(Options::read("what?"), Options::default());
    }

    #[test]
    fn only_what_the_scanner_has_is_asked_for() {
        let choice = ScanChoice { scanner: "x y".into(), ..Default::default() };
        let args = scan_args(&choice, None, [None; 2], true);
        assert_eq!(args, ["--device-name=x y", "--format=png", "--batch=page%04d.png"]);
        let choice = ScanChoice { mode: "Color".into(), resolution: 600, ..choice };
        let args = scan_args(&choice, Some([10.0, 20.0, 50.55, 30.0]), [Some(-5.0), None], false);
        let more = ["--batch-count=1", "--mode=Color", "--resolution=600", "--brightness=-5"];
        assert_eq!(args[3..7], more);
        assert_eq!(args[7..], ["-l", "10.00", "-t", "20.00", "-x", "50.55", "-y", "30.00"]);
    }

    #[test]
    fn a_selection_is_a_place_on_the_glass() {
        let (size, pixels) = ([200.0, 300.0], (400, 600));
        assert_eq!(to_millimetres([20, 40, 100, 60], size, pixels), [10.0, 20.0, 50.0, 30.0]);
        assert_eq!(to_pixels([10.0, 20.0, 50.0, 30.0], size, pixels), [20, 40, 100, 60]);
        assert_eq!(to_pixels([199.9, 0.0, 50.0, 300.0], size, pixels), [399, 0, 1, 600]);
        // moved to the side, it still ends on the glass
        assert_eq!(on_the_glass([150.0, 20.0, 100.0, 60.0], size), [150.0, 20.0, 50.0, 60.0]);
    }

    #[test]
    fn only_papers_that_lie_on_the_glass_are_offered() {
        // a little smaller than A4
        let list = papers([215.9, 296.0]);
        let names: Vec<_> = list.iter().skip(1).map(|(_, name)| name.as_str()).collect();
        assert_eq!((list[0].0, names), (None, vec!["A4", "A5", "A6", "Letter"]));
        assert_eq!(list[1].0, Some([0.0, 0.0, 210.0, 296.0]));
    }
}
