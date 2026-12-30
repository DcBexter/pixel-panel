//! Pixel Panel: a fast picture viewer, editor and converter.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod batch;
mod cli;
mod conf;
#[cfg(not(windows))]
mod desktop;
mod dialogs;
mod img;
mod keys;
mod lang;
mod media;
mod ops;
mod page_bar;
mod pages;
mod paint;
mod pdf;
mod plugin;
mod scan;
#[cfg(not(windows))]
mod scanner;
mod sys;
mod thumbs;
mod ui;
mod update;
mod view;
mod worker;

use conf::{Advance, Conf, Fit, Sort};
use dialogs::Dialog;
use eframe::egui::{self, Key, ViewportCommand, vec2};
use image::RgbaImage;
use lang::{tf, tr};
use ops::{Op, Rect};
use rayon::prelude::*;
use rust_bausteine::settings::Problem;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, atomic::Ordering::Relaxed};
use std::time::{Duration, Instant};

pub const ICON: &[u8] = include_bytes!("../packaging/icon.png");

pub type Frames = Vec<(Arc<RgbaImage>, u32)>;
type Loaded = (PathBuf, usize, Result<Arc<img::Doc>, String>);
/// The files of a folder, or why it cannot be read.
pub type Listing = Result<Vec<PathBuf>, String>;
/// What a job in the background leaves to do in the window.
pub type Then = Box<dyn FnOnce(&mut App) + Send>;

/// Everything a menu, a button or a key can ask for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Open,
    Reopen,
    Thumbs,
    Slideshow,
    SlideshowNow,
    Batch,
    Search,
    Rename,
    MoveTo,
    CopyTo,
    Delete,
    Save,
    SaveAs,
    Print,
    ShowInFolder,
    Wall(sys::WallpaperMode),
    Exit,
    Undo,
    Redo,
    CustomSelection,
    SelectAll,
    Ratio(u32, u32),
    InsertText,
    InsertPicture,
    Paint,
    Cut,
    Crop,
    Trim,
    Copy,
    CopyPath,
    Paste,
    Clear,
    Info,
    Histogram,
    New,
    Panorama,
    Left,
    Right,
    Turn,
    FlipV,
    FlipH,
    Lossless(img::JpegTurn),
    Resize,
    Canvas,
    Frame,
    Depth,
    Gray,
    Negative(Option<u8>),
    Colors,
    Auto,
    Sharpen,
    RedEye,
    Effects,
    Swap([u8; 3]),
    Channel(u8),
    Replace,
    Extract,
    Settings,
    Types,
    Plugins,
    Capture,
    Scan,
    Ocr,
    Hex,
    Status,
    Toolbar,
    PageBar,
    Menu,
    Fit(Fit),
    Fullscreen,
    ZoomIn,
    ZoomOut,
    Original,
    LockZoom,
    Checkers,
    Next,
    Previous,
    First,
    Last,
    Random,
    NextPage,
    PreviousPage,
    FirstPage,
    LastPage,
    Play,
    AutoView,
    Minimize,
    Refresh,
    Sort(Sort),
    SortDown,
    Help,
    CommandLine,
    Update,
    WhatsNew,
    About,
}

/// The slideshow or the automatic viewing.
pub struct Slideshow {
    pub next_change: Instant,
    pub paused: bool,
    pub exit_at_end: bool,
}

pub struct Job {
    pub title: String,
    pub since: Instant,
    pub progress: Option<(Arc<batch::Progress>, usize)>,
    rx: Receiver<Then>,
}

pub struct App {
    pub ctx: egui::Context,
    pub conf: Conf,
    pub doc: Option<Arc<img::Doc>>,
    /// the picture as it is now; empty when nothing is open
    pub frames: Frames,
    /// a video or a sound in place of the picture
    pub player: Option<media::Player>,
    /// closed only while its file is moved or deleted
    pub released: Option<PathBuf>,
    /// where to get what Windows lacks for the file that could not be played
    pub extension: Option<media::Extension>,
    /// Windows cannot play the file, but something else may
    pub unplayable: bool,
    /// there while the person draws
    pub paint: Option<paint::Paint>,
    pub undo: Vec<Frames>,
    pub redo: Vec<Frames>,
    pub dirty: bool,
    pub frame: usize,
    pub playing: bool,
    pub frame_since: Instant,
    pub files: Vec<PathBuf>,
    pub position: usize,
    /// The file shown is gone from the list. This is the place of the one behind it, or the length of the list.
    next_place: Option<usize>,
    /// the list comes from the person and not from the folder
    pub files_are_own_list: bool,
    pub view: view::View,
    pub selection: Option<Rect>,
    /// shown on the picture before it is made
    pub preview: Option<Op>,
    pub thumbs: thumbs::Thumbs,
    pub in_thumbs: bool,
    pub dialog: Option<Box<dyn Dialog>>,
    pub message: Option<(String, String)>,
    pub job: Option<Job>,
    pub slideshow: Option<Slideshow>,
    pub fullscreen: bool,
    pub pointer_moved: Instant,
    pub title: Option<String>,
    logo: Option<egui::TextureHandle>,
    pub update: rust_bausteine::update::Updater,
    pub screenshot: Option<PathBuf>,
    frames_drawn: u32,
    /// the file that cannot be shown, and why
    error: Option<(PathBuf, String)>,
    wanted: Option<(PathBuf, usize)>,
    /// since when the wanted picture is loading
    loading_since: Option<Instant>,
    browsing_forward: bool,
    loading: HashSet<(PathBuf, usize)>,
    loaded: Vec<Loaded>,
    /// loaded ahead since the last picture was shown; once each, or two that do not fit together would take turns
    prefetched: Vec<(PathBuf, usize)>,
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
    /// a folder, the file in it that was opened, and the listing on its way
    list_rx: Option<(PathBuf, Option<PathBuf>, Receiver<Listing>)>,
    /// the person's own list, while it is being sorted
    sorted_rx: Option<Receiver<Vec<PathBuf>>>,
    /// dropped on the window, but not opened yet
    dropped: Vec<PathBuf>,
    closing: bool,
    last_title: String,
    shown_ms: u128,
    /// what had the focus in the open dialog or message
    last_focus: Option<egui::Id>,
    /// something of the main window had the focus in the last frame
    had_focus: bool,
}

fn main() {
    sys::only_system_libraries();
    worker::run_if_asked(std::env::args_os().skip(1));
    sys::attach_console();
    let (conf, problem) = conf::load();
    lang::set_language(&conf.language());
    let mut args = match cli::parse(std::env::args_os().skip(1)) {
        Ok(parsed) => parsed,
        Err(error) => {
            let silent =
                |arg: std::ffi::OsString| ["/silent", "--silent"].iter().any(|name| arg.eq_ignore_ascii_case(name));
            if !std::env::args_os().any(silent) {
                cli::tell(&format!("{error}\n\npixel-panel --help"));
            }
            std::process::exit(1);
        }
    };
    for file in &mut args.files {
        *file = std::path::absolute(&*file).unwrap_or_default();
    }
    plugin::load_all(&conf.plugins_off);
    if let Some(code) = args.run(conf.rotate_exif) {
        std::process::exit(code);
    }
    let conf = if args.screenshot.is_some() { Conf { window_rect: None, maximized: false, ..conf } } else { conf };
    let port = viewport(&conf, &args);
    // the picture loads while the window opens
    let (tx, rx) = channel();
    if let [file] = &args.files[..]
        && file.is_file()
        && !media::is_media(file)
    {
        load_in_back(tx.clone(), file.clone(), args.page, conf.rotate_exif, None);
    }
    let app: eframe::AppCreator = Box::new(move |creation| {
        let mut app = App::new(&creation.egui_ctx, conf, std::mem::take(&mut args), tx, rx);
        let problem = problem.filter(|_| app.screenshot.is_none());
        report_problem(&mut app, problem);
        Ok(Box::new(app))
    });
    let options = || eframe::NativeOptions { viewport: port.clone(), ..Default::default() };
    let run = rust_bausteine::window::run(sys::NAME, options, app);
    if let Err(error) = run {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(sys::NAME)
            .set_description(error.to_string())
            .show();
        std::process::exit(1);
    }
}

/// The window as the command line and the settings ask for it.
fn viewport(conf: &Conf, args: &cli::Args) -> egui::ViewportBuilder {
    let mut port = egui::ViewportBuilder::default()
        .with_title(sys::NAME)
        .with_app_id("pixel-panel")
        .with_min_inner_size([360.0, 240.0])
        .with_inner_size([787.0, 564.0])
        .with_drag_and_drop(true);
    if let Ok(picture) = image::load_from_memory(ICON) {
        let picture = picture.into_rgba8();
        port = port.with_icon(egui::IconData {
            width: picture.width(),
            height: picture.height(),
            rgba: picture.into_raw(),
        });
    }
    if let Some([x, y, width, height]) = args.window_rect.or(conf.window_rect) {
        port = port.with_position([x, y]).with_inner_size([width, height]);
    }
    port = port.with_maximized(conf.maximized && args.window_rect.is_none()).with_fullscreen(args.fullscreen);
    if args.screenshot.is_some() {
        port = port.with_active(false).with_mouse_passthrough(true);
        if cfg!(windows) {
            port = port.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    port
}

/// Tells the person what could not be read from the settings file.
fn report_problem(app: &mut App, problem: Option<Problem>) {
    match problem {
        Some(Problem::Damaged { kept }) => {
            app.error(tf("The settings were damaged. The old file is now here: {}", &[&kept.display()]));
        }
        Some(Problem::Unreadable(error)) => app.error(tf(
            "The settings cannot be read. The defaults apply until the next start, changes are not saved: {}",
            &[&error],
        )),
        None => {}
    }
}

/// A load that takes longer than this gets a sign in the window and the status bar.
const SLOW_LOAD: Duration = Duration::from_millis(200);

/// The pictures kept ready next to the one shown: the memory of their frames.
const MAX_LOADED_BYTES: usize = 1 << 30;

fn loaded_bytes(loaded: &Loaded) -> usize {
    loaded.2.as_ref().map_or(0, |doc| doc.frames.iter().map(|(frame, _)| frame.as_raw().len()).sum())
}

fn load_in_back(tx: Sender<Loaded>, path: PathBuf, page: usize, rotate: bool, ctx: Option<egui::Context>) {
    std::thread::spawn(move || {
        let result = caught(|| img::load(&path, page, rotate)).flatten();
        let result = result.map_err(|error| if path.exists() { error } else { tr(img::NO_FILE).into() });
        let _ = tx.send((path, page, result.map(Arc::new)));
        if let Some(context) = ctx {
            context.request_repaint();
        }
    });
}

/// Does it, and when the program itself fails at it, says so with what is known about it.
pub fn caught<T>(work: impl FnOnce() -> T) -> Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).map_err(|cause| {
        let text = cause.downcast_ref::<String>().map(String::as_str);
        let details = text.or(cause.downcast_ref::<&str>().copied()).unwrap_or("?");
        tf("This is a mistake in Pixel Panel, not yours. Everything else goes on working. Details: {}", &[&details])
    })
}

/// "img2" comes before "img10".
pub fn compare_natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let digits =
            |text: &str| text.len() - text.trim_start_matches(|character: char| character.is_ascii_digit()).len();
        let (x, y) = (digits(a), digits(b));
        if x > 0 && y > 0 {
            let (number_a, number_b) = (a[..x].trim_start_matches('0'), b[..y].trim_start_matches('0'));
            let order = number_a.len().cmp(&number_b.len()).then_with(|| number_a.cmp(number_b));
            if order.is_ne() {
                return order;
            }
            (a, b) = (&a[x..], &b[y..]);
            continue;
        }
        let (mut chars_a, mut chars_b) = (a.chars(), b.chars());
        match (chars_a.next(), chars_b.next()) {
            (Some(char_a), Some(char_b)) => {
                let order = char_a.to_lowercase().cmp(char_b.to_lowercase());
                if order.is_ne() {
                    return order;
                }
                (a, b) = (chars_a.as_str(), chars_b.as_str());
            }
            (next_a, next_b) => return next_a.is_some().cmp(&next_b.is_some()),
        }
    }
}

/// A name that sorts as `natural` says.
struct NaturalName(String);

impl Ord for NaturalName {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        compare_natural(&self.0, &other.0)
    }
}

impl PartialOrd for NaturalName {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for NaturalName {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for NaturalName {}

/// The pictures of a folder.
pub fn list_folder(dir: &Path) -> Listing {
    list_files(dir, img::is_picture, Sort::Name, false)
}

/// Everything in a folder that can be shown: pictures, video and sound.
fn list_viewable(dir: &Path, key: Sort, down: bool) -> Listing {
    list_files(dir, |path| img::is_picture(path) || media::is_media(path), key, down)
}

/// The name of the threads for that.
const BESIDE_THE_WINDOW: &str = "beside the window";

/// Long work split for several threads gets some of its own here: loading and drawing wait for those of rayon, and this
/// would keep them.
fn beside_the_window<T: Send>(work: impl FnOnce() -> T + Send) -> T {
    static THREADS: std::sync::LazyLock<Option<rayon::ThreadPool>> = std::sync::LazyLock::new(|| {
        // two on a computer with four: one is no faster than none, and more slow down what is loaded meanwhile
        let count = 1 + rayon::current_num_threads() / 4;
        rayon::ThreadPoolBuilder::new().num_threads(count).thread_name(|_| BESIDE_THE_WINDOW.into()).build().ok()
    });
    match &*THREADS {
        Some(threads) => threads.install(work),
        None => work(),
    }
}

/// Does what may take long on a thread, and wakes the window when the answer is there.
pub fn in_back<T: Send + 'static>(ctx: &egui::Context, work: impl FnOnce() -> T + Send + 'static) -> Receiver<T> {
    let ((tx, rx), ctx) = (channel(), ctx.clone());
    std::thread::spawn(move || {
        let _ = tx.send(work());
        ctx.request_repaint();
    });
    rx
}

/// The viewable files of a folder, sorted, read on a thread: a network folder takes long. `shown` is in the list even
/// when its name does not say that it is a picture, as long as the file is there.
pub fn list_sorted_in_back(
    dir: PathBuf,
    shown: Option<PathBuf>,
    key: Sort,
    down: bool,
    ctx: egui::Context,
) -> Receiver<Listing> {
    in_back(&ctx, move || {
        let mut list = list_viewable(&dir, key, down)?;
        if let Some(path) = shown.filter(|path| !list.contains(path) && path.exists()) {
            list.insert(0, path);
        }
        Ok(list)
    })
}

/// What to say about a folder that cannot be read. The reason comes first: a small window may not have room for all.
pub fn folder_error(dir: &Path, error: &std::io::Error) -> String {
    tf("The folder cannot be read: {}", &[&format!("{error}: {}", dir.display())])
}

fn list_files(dir: &Path, wanted: impl Fn(&Path) -> bool, key: Sort, down: bool) -> Listing {
    let mut known = HashMap::new();
    let mut list: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|error| folder_error(dir, &error))?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            // the listing knows the type already; only a link has to be looked at
            let kind = entry.file_type().ok().filter(|_| wanted(&path))?;
            if !(kind.is_file() || kind.is_symlink() && path.is_file()) {
                return None;
            }
            if matches!(key, Sort::Date | Sort::Size) {
                // on Windows the listing knows these too, asking for each file takes a hundred times as long
                let metadata = if kind.is_symlink() { std::fs::metadata(&path) } else { entry.metadata() };
                known.extend(metadata.map(|metadata| (path.clone(), metadata)));
            }
            Some(path)
        })
        .collect();
    // by name first, which also puts files in order that have the same date or size
    sort(&mut list, Sort::Name, key == Sort::Name && down);
    if key != Sort::Name {
        sort_with(&mut list, key, down, |path| known.remove(path), img::date_taken);
    }
    Ok(list)
}

fn sort(list: &mut [PathBuf], key: Sort, down: bool) {
    sort_with(list, key, down, |path| std::fs::metadata(path).ok(), img::date_taken);
}

/// `meta` and `taken` are asked once for each file.
fn sort_with(
    list: &mut [PathBuf],
    key: Sort,
    down: bool,
    mut meta: impl FnMut(&Path) -> Option<std::fs::Metadata>,
    taken: impl Fn(&Path) -> Option<String> + Sync,
) {
    let name = |path: &Path| NaturalName(path.file_name().unwrap_or_default().to_string_lossy().into_owned());
    match key {
        Sort::Off => return,
        Sort::Name => list.sort_by_cached_key(|path| name(path)),
        Sort::Date => list.sort_by_cached_key(|path| meta(path).and_then(|metadata| metadata.modified().ok())),
        Sort::Size => list.sort_by_cached_key(|path| meta(path).map(|metadata| metadata.len())),
        // each file has to be opened
        Sort::Taken => beside_the_window(|| list.par_sort_by_cached_key(|path| taken(path))),
        Sort::Ending => list.sort_by_cached_key(|path| (img::ending(path), name(path))),
    }
    if down {
        list.reverse();
    }
}

/// Whether the ending of the name says a format that can be written.
pub fn can_be_saved(path: &Path) -> bool {
    img::format_to_save(&img::ending(path)).is_some()
}

/// Saves the file shown, with `frames` as they are by now.
fn save_shown(doc: &img::Doc, frames: &Frames, to: &Path, options: &img::SaveOptions) -> Result<(), String> {
    doc.check_whole(to)?;
    if doc.pages < 2 || !img::is_tiff(to) {
        return img::save(frames, to, options, doc.exif.as_deref());
    }
    // the other pages of the file must not get lost
    let page = |index, img, millis| Ok(if index == doc.page { frames[0].clone() } else { (img, millis) });
    img::save_pages(doc, false, to, options, true, page)
}

/// What runs once the picture of the command line is there: its operations, then copy, print or wallpaper.
fn after_open(ops: Vec<Op>, copy: bool, print: bool, wall: Option<u8>) -> Then {
    Box::new(move |app: &mut App| {
        // when only some frames can be changed the picture stays as it is in the file
        let mut frames = app.frames.clone();
        match batch::apply_ops(&mut frames, &ops, None) {
            Ok(()) => {
                app.frames = frames;
                app.dirty |= !ops.is_empty();
            }
            Err(error) => app.message = Some((tr("Error:").into(), error)),
        }
        app.view.changed();
        use sys::WallpaperMode::*;
        [(copy, Command::Copy), (print, Command::Print)]
            .into_iter()
            .filter(|entry| entry.0)
            .for_each(|entry| app.run(entry.1));
        if let Some(mode) = wall {
            app.run(Command::Wall([Center, Tile, Stretch, Fit, Fill][mode.min(4) as usize]));
        }
    })
}

impl App {
    pub fn new(ctx: &egui::Context, conf: Conf, args: cli::Args, tx: Sender<Loaded>, rx: Receiver<Loaded>) -> Self {
        ui::style(ctx, &conf);
        let mut app = Self {
            ctx: ctx.clone(),
            conf,
            doc: None,
            frames: Vec::new(),
            player: None,
            released: None,
            extension: None,
            unplayable: false,
            paint: None,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            frame: 0,
            playing: true,
            frame_since: Instant::now(),
            files: Vec::new(),
            position: 0,
            next_place: None,
            files_are_own_list: false,
            view: view::View::default(),
            selection: None,
            preview: None,
            thumbs: thumbs::Thumbs::default(),
            in_thumbs: false,
            dialog: None,
            message: None,
            job: None,
            slideshow: None,
            fullscreen: args.fullscreen,
            pointer_moved: Instant::now(),
            title: args.title.clone(),
            logo: None,
            update: rust_bausteine::update::Updater::new(update::PROGRAM),
            screenshot: args.screenshot.clone(),
            frames_drawn: 0,
            error: None,
            wanted: None,
            loading_since: None,
            browsing_forward: true,
            loading: HashSet::new(),
            loaded: Vec::new(),
            prefetched: Vec::new(),
            tx,
            rx,
            list_rx: None,
            sorted_rx: None,
            dropped: Vec::new(),
            closing: false,
            last_title: String::new(),
            shown_ms: 0,
            last_focus: None,
            had_focus: false,
        };
        app.begin(args);
        app
    }

    fn begin(&mut self, args: cli::Args) {
        // the tests never go to the internet
        if self.screenshot.is_none() && !cfg!(test) {
            self.update.start(&self.ctx, &self.conf.update);
        }
        self.open_args(&args);
        if args.slideshow {
            self.start_show(args.close_after);
        }
        if let Some(what) = args.capture {
            match sys::capture_screen(what) {
                Ok(picture) => self.show_unsaved_picture(picture, "capture"),
                Err(error) => self.error(error),
            }
        }
        if args.paste {
            self.run(Command::Paste);
        }
        let (ops, copy, print, wall) = (args.ops, args.copy, args.print, args.wallpaper);
        if copy || print || wall.is_some() || !ops.is_empty() {
            self.view.after_shown = Some(after_open(ops, copy, print, wall));
        }
        if let Some(name) = args.show_command {
            // a state of the window for a picture of it
            self.show_states(&name);
        }
    }

    /// Opens what the command line names: a folder, one picture or a list of files.
    fn open_args(&mut self, args: &cli::Args) {
        match &args.files[..] {
            [folder] if folder.is_dir() && !args.slideshow => {
                self.thumbs.open(folder);
                self.in_thumbs = true;
            }
            [folder] if folder.is_dir() => {
                // a slideshow needs the list before it starts
                self.files = list_viewable(folder, self.conf.sort, self.conf.sort_descending).unwrap_or_default();
                if self.files.is_empty() {
                    self.thumbs.open(folder);
                    self.in_thumbs = true;
                } else {
                    self.go_to(0);
                }
            }
            [file] if !args.listed => {
                // it is loading already, see `main`
                if file.is_file() && !media::is_media(file) {
                    self.loading.insert((file.clone(), args.page));
                }
                self.open_page(file, args.page);
                if args.thumbs {
                    self.run(Command::Thumbs);
                }
            }
            [] => {
                if args.thumbs {
                    self.run(Command::Thumbs);
                }
            }
            files => self.open_files(args, files),
        }
    }

    /// Several files: one panorama when asked for, otherwise a list of them.
    fn open_files(&mut self, args: &cli::Args, files: &[PathBuf]) {
        if let (Some(down), rotate) = (args.panorama, self.conf.rotate_exif) {
            match cli::load_and_join(files, down, rotate) {
                Ok(picture) => self.show_unsaved_picture(picture, "panorama"),
                Err(error) => self.error(error),
            }
        } else {
            self.set_list(files.to_vec(), 0);
        }
    }

    /// Opens the window states named on the command line, one picture each.
    fn show_states(&mut self, names: &str) {
        for name in names.split(',') {
            let found = ui::MENU_COMMANDS
                .iter()
                .chain(&[Command::Paint, Command::Ocr, Command::Scan, Command::Update, Command::WhatsNew])
                .find(|command| format!("{command:?}").eq_ignore_ascii_case(name))
                .copied();
            if let Some(command) = found {
                self.view.after_shown = Some(Box::new(move |app| app.run(command)));
                if self.wanted.is_none() {
                    self.run(command);
                }
            }
        }
    }

    /// The key that opens a window must not press a button in it at once.
    fn forget_keys(&self) {
        let key = |event: &egui::Event| matches!(event, egui::Event::Key { .. } | egui::Event::Text(_));
        self.ctx.input_mut(|input| input.events.retain(|event| !key(event)));
    }

    pub fn error(&mut self, text: impl Into<String>) {
        self.forget_keys();
        self.message = Some((tr("That did not work").into(), text.into()));
    }

    /// What went wrong with single files, all of it; `done` is the number of those that went well.
    pub fn report_failures(&mut self, done: usize, bad: &[String]) {
        match bad {
            [] => {}
            [error] if done == 0 => self.error(error),
            _ => {
                let count = tf("Done: {}, not possible: {}", &[&done, &bad.len()]);
                self.error(format!("{count}\n\n{}", bad.join("\n")));
            }
        }
    }

    pub fn store_settings(&mut self) {
        if let Err(error) = self.conf.store() {
            self.error(tf("The settings could not be saved: {}", &[&error]));
        }
    }

    pub fn open_dialog(&mut self, dialog: impl Dialog + 'static) {
        self.close_dialog();
        self.forget_keys();
        self.ctx.memory_mut(egui::Memory::stop_text_input);
        self.dialog = Some(Box::new(dialog));
    }

    pub fn close_dialog(&mut self) {
        if let Some(mut dialog) = self.dialog.take() {
            dialog.closed(self);
        }
        self.preview = None;
    }

    pub fn path(&self) -> Option<&Path> {
        let shown = self.doc.as_ref().map(|doc| &doc.path).or(self.player.as_ref().map(|player| &player.path));
        shown.map(PathBuf::as_path).filter(|path| path.is_absolute() || path.exists())
    }

    /// The file that is shown or on its way, also when it cannot be shown.
    fn current(&self) -> Option<&Path> {
        let wanted = self.wanted.as_ref().map(|wanted| wanted.0.as_path());
        wanted.or(self.path()).or(self.error.as_ref().map(|failed| failed.0.as_path()))
    }

    /// No file and no picture without one; the list can have the files of a folder even so.
    fn nothing_open(&self) -> bool {
        self.doc.is_none() && self.current().is_none()
    }

    pub fn image(&self) -> Option<&Arc<RgbaImage>> {
        self.frames.get(self.frame).or(self.frames.first()).map(|frame| &frame.0)
    }

    /// The files a command works on: those picked in the overview or the one shown.
    fn picked_paths(&self) -> impl Iterator<Item = &Path> {
        let shown = self.path().filter(|_| !self.in_thumbs);
        let picked = self.in_thumbs.then(|| self.thumbs.picked_paths());
        shown.into_iter().chain(picked.into_iter().flatten())
    }

    pub fn picked(&self) -> Vec<PathBuf> {
        self.picked_paths().map(Path::to_path_buf).collect()
    }

    // ---- opening and browsing ----

    pub fn open(&mut self, path: &Path) {
        self.open_page(path, 0);
    }

    fn open_page(&mut self, path: &Path, page: usize) {
        let path = std::path::absolute(path).unwrap_or(path.to_path_buf());
        if path.is_dir() {
            self.thumbs.open(&path);
            self.in_thumbs = true;
            return;
        }
        self.in_thumbs = false;
        self.next_place = None;
        self.wanted = Some((path.clone(), page));
        if !self.files.contains(&path) || self.files_are_own_list {
            self.files_are_own_list = false;
            self.files = vec![path.clone()];
            self.position = 0;
            self.read_folder_of(&path);
        } else {
            self.position = self.files.iter().position(|file| *file == path).unwrap_or(0);
        }
    }

    /// The files beside this one become the list.
    fn read_folder_of(&mut self, path: &Path) {
        if let Some(dir) = path.parent() {
            self.read_folder(dir.to_path_buf(), Some(path.to_path_buf()));
        }
    }

    fn read_folder(&mut self, dir: PathBuf, shown: Option<PathBuf>) {
        let (key, down) = (self.conf.sort, self.conf.sort_descending);
        let rx = list_sorted_in_back(dir.clone(), shown.clone(), key, down, self.ctx.clone());
        self.list_rx = Some((dir, shown, rx));
    }

    /// A list of the person's own instead of the folder.
    pub fn set_list(&mut self, files: Vec<PathBuf>, index: usize) {
        self.files = files.into_iter().map(|file| std::path::absolute(&file).unwrap_or(file)).collect();
        self.files_are_own_list = true;
        (self.list_rx, self.sorted_rx) = (None, None);
        self.in_thumbs = false;
        self.go_to(index);
    }

    pub fn go_to(&mut self, index: usize) {
        if let Some(path) = self.files.get(index) {
            self.wanted = Some((path.clone(), 0));
            (self.position, self.next_place) = (index, None);
        }
    }

    fn go_by(&mut self, step: isize) {
        let count = self.files.len() as isize;
        if count == 0 {
            return;
        }
        self.browsing_forward = step > 0;
        let to = match self.next_place {
            Some(next) => next as isize + if step > 0 { step - 1 } else { step },
            None => self.position as isize + step,
        };
        let to = if self.conf.loop_folder || self.slideshow.is_some() {
            to.rem_euclid(count)
        } else {
            to.clamp(0, count - 1)
        };
        if self.next_place.is_some() || to != self.position as isize {
            self.go_to(to as usize);
        }
    }

    pub fn set_page(&mut self, page: usize) {
        self.set_page_at(page, None);
    }

    /// Shows another page, from the height given or where a new picture begins. False when there is no such page.
    pub fn set_page_at(&mut self, page: usize, height: Option<f32>) -> bool {
        let Some(doc) = &self.doc else { return false };
        if self.frames.len() > 1 {
            self.playing = false;
            self.frame = page.min(self.frames.len() - 1);
            return true;
        }
        if page >= doc.pages || page == doc.page {
            return false;
        }
        self.browsing_forward = page > doc.page;
        // of this file, also when the changes are saved as another one
        let target = (doc.path.clone(), page);
        self.save_changes_then(move |app| {
            app.wanted = Some(target);
            app.view.next_page_at = height;
        });
        true
    }

    /// Whether the file has pages that are loaded one at a time, as a PDF does.
    pub fn has_pages(&self) -> bool {
        self.frames.len() == 1 && self.doc.as_ref().is_some_and(|doc| doc.pages > 1)
    }

    pub fn page_and_count(&self) -> (usize, usize) {
        if self.frames.len() > 1 {
            (self.frame, self.frames.len())
        } else {
            self.doc.as_ref().map_or((0, 0), |doc| (doc.page, doc.pages))
        }
    }

    fn forget_loaded(&mut self, path: &Path) {
        self.loaded.retain(|loaded| loaded.0 != path);
        if self.path() == Some(path) {
            self.view.pages.small = Default::default();
        }
    }

    /// Starts what has to be loaded and takes in what is ready.
    fn load_step(&mut self) {
        self.take_loaded();
        self.take_listing();
        self.take_sorted();
        self.loading_since = self.wanted.as_ref().map(|_| self.loading_since.unwrap_or_else(Instant::now));
        if let Some(since) = self.loading_since
            && since.elapsed() < SLOW_LOAD
        {
            self.ctx.request_repaint_after(SLOW_LOAD - since.elapsed());
        }
        if let Some(wanted) = self.wanted.clone() {
            self.show_or_load(wanted);
            if self.wanted.is_none() {
                self.loading_since = None;
            }
        } else if self.loading.is_empty() && self.screenshot.is_none() {
            self.prefetch_next();
        }
    }

    /// The file being loaded, once the wait has taken longer than a moment: a quick one shows nothing.
    pub fn slow_load(&self) -> Option<&Path> {
        let (path, _) = self.wanted.as_ref()?;
        self.loading_since.filter(|since| since.elapsed() >= SLOW_LOAD).map(|_| path.as_path())
    }

    /// Takes in the pictures that the background has loaded.
    fn take_loaded(&mut self) {
        for (path, page, result) in self.rx.try_iter().collect::<Vec<_>>() {
            let path = std::path::absolute(&path).unwrap_or(path);
            self.loading.remove(&(path.clone(), page));
            self.loaded.retain(|loaded| (&loaded.0, loaded.1) != (&path, page));
            self.loaded.push((path, page, result));
            self.drop_loaded();
        }
    }

    /// Keeps the pages near the one shown and three others at most, within the memory. The oldest go first.
    fn drop_loaded(&mut self) {
        let shown = self.doc.as_ref().map(|doc| doc.path.clone());
        let near = if self.pages_flow() { self.view.pages.near.clone() } else { Vec::new() };
        // how soon it is needed
        let rank = |loaded: &Loaded| {
            let place = near.iter().position(|page| *page == loaded.1);
            place.filter(|_| Some(&loaded.0) == shown.as_ref()).unwrap_or(usize::MAX)
        };
        while self.loaded.len() > 1
            && (self.loaded.iter().filter(|loaded| rank(loaded) == usize::MAX).count() > 3
                || self.loaded.iter().map(loaded_bytes).sum::<usize>() > MAX_LOADED_BYTES)
        {
            let last = (0..self.loaded.len()).min_by_key(|&index| std::cmp::Reverse(rank(&self.loaded[index])));
            drop(self.loaded.remove(last.unwrap_or(0)));
        }
    }

    /// Takes in the folder listing once the background has read it.
    fn take_listing(&mut self) {
        let Some((_, opened, rx)) = &self.list_rx else { return };
        let Ok(listing) = rx.try_recv() else { return };
        // a folder that cannot be read leaves the list as it is; the overview says why
        let list = listing.unwrap_or_default();
        // nothing when only a folder was opened
        let now = self.current().or(opened.as_deref());
        let place = now.map(|now| list.iter().position(|file| file == now));
        self.list_rx = None;
        if !self.files_are_own_list && !list.is_empty() {
            // a file that is gone leaves its place to the next one
            let next = self.next_place.unwrap_or(self.position).min(list.len());
            self.next_place = (place == Some(None)).then_some(next);
            self.position = place.flatten().unwrap_or(next.min(list.len() - 1));
            self.files = list;
        }
    }

    /// Sorts the person's own list on a thread: some orders have to look into each file.
    fn sort_own_list(&mut self) {
        let (mut files, key, down) = (self.files.clone(), self.conf.sort, self.conf.sort_descending);
        self.sorted_rx = Some(in_back(&self.ctx, move || {
            sort(&mut files, key, down);
            files
        }));
    }

    /// Takes in the person's own list once it is sorted. The place stays at the same file.
    fn take_sorted(&mut self) {
        let Some(list) = self.sorted_rx.as_ref().and_then(|rx| rx.try_recv().ok()) else { return };
        self.sorted_rx = None;
        // another list has taken its place, or it was cleared
        if self.files_are_own_list && list.len() == self.files.len() {
            let now = self.files.get(self.position);
            self.position = list.iter().position(|file| Some(file) == now).unwrap_or(0);
            self.files = list;
        }
    }

    /// The wanted picture is shown when it is in the cache, otherwise it is loaded.
    fn show_or_load(&mut self, wanted: (PathBuf, usize)) {
        // one that is not there goes the way of the pictures, which ends with a message that says so
        if media::is_media(&wanted.0) && wanted.0.exists() {
            self.wanted = None;
            self.show_media(&wanted.0);
        } else if let Some(index) = self.loaded.iter().position(|loaded| (&loaded.0, loaded.1) == (&wanted.0, wanted.1))
        {
            self.wanted = None;
            let (_, _, result) = self.loaded[index].clone();
            self.show(&wanted.0, result);
        } else {
            self.start_load(wanted);
        }
    }

    /// The two that may come next: the pages beside the one shown, then the files beside this one.
    fn near(&self) -> Vec<(PathBuf, usize)> {
        let Some(doc) = &self.doc else { return Vec::new() };
        let mut pages = Vec::new();
        // those that are one below the other load as they are scrolled to
        if self.has_pages() && !self.pages_flow() {
            pages.extend((doc.page + 1 < doc.pages).then_some(doc.page + 1));
            pages.extend(doc.page.checked_sub(1));
        }
        let count = self.files.len();
        let mut offsets = if count > 1 { vec![1, count - 1] } else { Vec::new() };
        if !self.browsing_forward {
            pages.reverse();
            offsets.reverse();
        }
        let pages = pages.into_iter().map(|page| (doc.path.clone(), page));
        let files = offsets.into_iter().map(|offset| (self.files[(self.position + offset) % count].clone(), 0));
        pages.chain(files).take(2).collect()
    }

    /// What may come next is loaded before it is asked for.
    fn prefetch_next(&mut self) {
        for target in self.near() {
            let known = self.prefetched.contains(&target)
                || self.loaded.iter().any(|loaded| (&loaded.0, loaded.1) == (&target.0, target.1));
            if !media::is_media(&target.0) && !known {
                // also one that is too large, so that it is looked at once and not with every frame
                self.prefetched.push(target.clone());
                if std::fs::metadata(&target.0).is_ok_and(|metadata| metadata.len() < 100 << 20) {
                    self.start_load(target);
                    break;
                }
            }
        }
    }

    fn start_load(&mut self, target: (PathBuf, usize)) {
        // with the key held down only some of the pictures are loaded, not all at once
        if self.loading.len() < 3 && self.loading.insert(target.clone()) {
            load_in_back(self.tx.clone(), target.0, target.1, self.conf.rotate_exif, Some(self.ctx.clone()));
        }
    }

    fn show(&mut self, path: &Path, result: Result<Arc<img::Doc>, String>) {
        self.error = None;
        self.prefetched.clear();
        match result {
            Ok(doc) => {
                self.shown_ms = doc.load_ms as u128;
                self.set_doc(doc);
                if self.screenshot.is_none() {
                    self.conf.remember(path);
                }
            }
            Err(error) => {
                self.reset();
                self.error = Some((path.to_path_buf(), error));
                self.forget_loaded(path);
            }
        }
        if let (Some(slideshow), true) = (&mut self.slideshow, self.conf.slideshow.advance != Advance::ByHand) {
            slideshow.next_change = Instant::now() + self.conf.slideshow.stay();
        }
        if let Some(callback) = self.view.after_shown.take() {
            callback(self);
        }
    }

    fn set_doc(&mut self, doc: Arc<img::Doc>) {
        let same = self.doc.as_ref().is_some_and(|previous| previous.path == doc.path && previous.pages > 1);
        self.reset();
        self.frames = doc.frames.clone();
        self.doc = Some(doc);
        self.playing = true;
        if !same {
            self.view.pages.forget();
        }
        let height = self.view.next_page_at.take().filter(|_| same);
        self.view.new_picture(self.conf.zoom_lock || same, height);
    }

    fn reset(&mut self) {
        self.doc = None;
        self.player = None;
        self.extension = None;
        self.unplayable = false;
        self.frames.clear();
        self.undo.clear();
        self.redo.clear();
        self.dirty = false;
        self.frame = 0;
        self.frame_since = Instant::now();
        self.selection = None;
        self.view.changed();
    }

    /// A picture that is in no file yet.
    pub fn show_unsaved_picture(&mut self, picture: RgbaImage, name: &str) {
        self.wanted = None;
        self.in_thumbs = false;
        self.error = None;
        self.set_doc(Arc::new(cli::doc_without_file(picture, name)));
        self.dirty = true;
    }

    // ---- changing ----

    pub fn run_in_background(&mut self, title: impl Into<String>, work: impl FnOnce() -> Then + Send + 'static) {
        self.run_in_background_with_progress(title, None, work);
    }

    pub fn run_in_background_with_progress(
        &mut self,
        title: impl Into<String>,
        progress: Option<(Arc<batch::Progress>, usize)>,
        work: impl FnOnce() -> Then + Send + 'static,
    ) {
        if self.job.is_some() {
            return;
        }
        let ((tx, rx), ctx) = (channel(), self.ctx.clone());
        self.job = Some(Job { title: title.into(), since: Instant::now(), progress, rx });
        std::thread::spawn(move || {
            let then = caught(work).unwrap_or_else(|error| Box::new(|app: &mut App| app.error(error)));
            let _ = tx.send(then);
            ctx.request_repaint();
        });
    }

    /// Changes all frames in the background; can be undone.
    pub fn apply(&mut self, op: Op) {
        if self.frames.is_empty() {
            return;
        }
        let (mut frames, part) = (self.frames.clone(), self.selection);
        self.run_in_background(tr("Working …"), move || {
            let result = batch::apply_ops(&mut frames, std::slice::from_ref(&op), part);
            Box::new(move |app| match result {
                Ok(()) => app.set_changed_frames(frames, op.in_place()),
                Err(error) => app.error(error),
            })
        });
    }

    pub fn set_changed_frames(&mut self, frames: Frames, same_size: bool) {
        let before = std::mem::replace(&mut self.frames, frames);
        self.undo.push(before);
        let extra = self.undo.len().saturating_sub(self.conf.undo_steps);
        self.undo.drain(..extra);
        self.redo.clear();
        self.dirty = true;
        if !same_size {
            self.selection = None;
        }
        self.view.changed();
    }

    fn undo_redo(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        if let Some(frames) = from.pop() {
            to.push(std::mem::replace(&mut self.frames, frames));
            self.selection = None;
            self.dirty = true;
            self.view.changed();
        }
    }

    /// Asks what to do with changes that are not saved, then goes on.
    pub fn save_changes_then(&mut self, then: impl FnOnce(&mut App) + Send + 'static) {
        if self.dirty && self.screenshot.is_none() {
            self.open_dialog(dialogs::Unsaved(Some(Box::new(then))));
        } else {
            then(self);
        }
    }

    pub fn save_to(&mut self, to: PathBuf, options: img::SaveOptions, then: Option<Then>) {
        let Some(doc) = self.doc.clone() else { return };
        let (frames, path) = (self.frames.clone(), to.clone());
        self.run_in_background(tr("Saving …"), move || {
            let result = save_shown(&doc, &frames, &path, &options);
            Box::new(move |app| match result {
                Err(error) => app.error(error),
                Ok(()) => {
                    app.saved(to);
                    if let Some(callback) = then {
                        callback(app);
                    }
                }
            })
        });
    }

    fn saved(&mut self, to: PathBuf) {
        self.dirty = false;
        self.forget_loaded(&to);
        self.thumbs.forget(&to);
        let metadata = std::fs::metadata(&to).ok();
        if let Some(doc) = &mut self.doc {
            let doc = Arc::make_mut(doc);
            doc.format = img::ending(&to).to_uppercase();
            doc.bytes = metadata.as_ref().map_or(0, |metadata| metadata.len());
            doc.modified = metadata.and_then(|metadata| metadata.modified().ok());
            doc.path = to.clone();
            if !img::is_tiff(&to) {
                // only the page shown went into it
                (doc.page, doc.pages) = (0, 1);
            }
            self.view.pages.forget();
        }
        self.conf.remember(&to);
        if !self.files.contains(&to) {
            self.list_rx = None;
            self.read_folder_of(&to);
        }
    }

    /// Files are gone or have another name.
    pub fn files_changed(&mut self, gone: &[PathBuf], renamed: &[(PathBuf, PathBuf)]) {
        for (old_path, new_path) in renamed {
            self.files.iter_mut().filter(|file| *file == old_path).for_each(|file| *file = new_path.clone());
            self.forget_loaded(old_path);
            if let Some(doc) = self.doc.as_mut().filter(|doc| doc.path == *old_path) {
                Arc::make_mut(doc).path = new_path.clone();
            }
            if let Some(failed) = self.error.as_mut().filter(|failed| failed.0 == *old_path) {
                failed.0 = new_path.clone();
            }
        }
        if !gone.is_empty() {
            let gone: HashSet<&PathBuf> = gone.iter().collect();
            let playing = self.player.as_ref().map(|player| &player.path).or(self.released.as_ref());
            let failed = self.error.as_ref().map(|failed| &failed.0);
            let shown = self.doc.as_ref().map(|doc| &doc.path).or(playing).or(failed);
            let shown_gone = shown.is_some_and(|path| gone.contains(path));
            let left = |place: usize| self.files.iter().take(place).filter(|file| !gone.contains(file)).count();
            let (position, next) = (left(self.position), self.next_place.map(left));
            self.files.retain(|file| !gone.contains(file));
            (self.position, self.next_place) = (position.min(self.files.len().saturating_sub(1)), next);
            self.loaded.retain(|loaded| !gone.contains(&loaded.0));
            if shown_gone {
                (self.dirty, self.error, self.next_place) = (false, None, None);
                if self.files.is_empty() {
                    self.reset()
                } else {
                    self.wanted = Some((self.files[self.position].clone(), 0))
                }
            }
        }
        self.thumbs.files_changed(gone, renamed);
        // a list on its way may still have the old names
        if self.sorted_rx.is_some() {
            self.sort_own_list();
        }
        match self.list_rx.take() {
            Some((_, Some(path), _)) => {
                let new_path = renamed.iter().find(|(old_path, _)| *old_path == path).map(|(_, new_path)| new_path);
                self.read_folder_of(new_path.unwrap_or(&path));
            }
            Some((dir, None, _)) => self.read_folder(dir, None),
            None => {}
        }
    }

    pub fn delete(&mut self, files: Vec<PathBuf>) {
        self.release(&files);
        self.run_in_background(tr("Deleting …"), move || {
            let (mut gone, mut bad) = (Vec::new(), Vec::new());
            for file in files {
                match trash::delete(&file) {
                    Ok(()) => gone.push(file),
                    Err(error) => bad.push(format!("{}: {error}", file.display())),
                }
            }
            Box::new(move |app| {
                app.files_changed(&gone, &[]);
                app.show_again();
                app.report_failures(gone.len(), &bad);
            })
        });
    }

    // ---- slideshow ----

    pub fn start_show(&mut self, exit: bool) {
        if self.files.is_empty() {
            return;
        }
        self.in_thumbs = false;
        self.slideshow = Some(Slideshow {
            next_change: Instant::now() + self.conf.slideshow.stay(),
            paused: false,
            exit_at_end: exit,
        });
        if self.conf.slideshow.fullscreen {
            self.set_fullscreen(true);
        }
        if self.wanted.is_none() && self.doc.as_ref().is_none_or(|doc| self.files.get(self.position) != Some(&doc.path))
        {
            self.go_to(self.position);
        }
    }

    fn show_step(&mut self) {
        let Some(slideshow) = &self.slideshow else { return };
        // a video is shown to its end, however long that takes
        let playing = self.player.as_ref().map(|player| !player.ended());
        if playing == Some(true)
            || slideshow.paused
            || self.conf.slideshow.advance == Advance::ByHand
            || self.wanted.is_some()
        {
            return;
        }
        let now = Instant::now();
        if now < slideshow.next_change && playing.is_none() {
            self.ctx.request_repaint_after(slideshow.next_change - now);
            return;
        }
        let end = self.next_place.unwrap_or(self.position + 1) >= self.files.len();
        if self.conf.slideshow.advance == Advance::Random {
            self.random();
        } else if end && slideshow.exit_at_end {
            self.closing = true;
        } else if end && !self.conf.slideshow.repeat {
            self.end_show();
        } else {
            self.go_by(1);
        }
        if let Some(slideshow) = &mut self.slideshow {
            slideshow.next_change = now + self.conf.slideshow.stay();
        }
    }

    pub fn end_show(&mut self) {
        self.slideshow = None;
        self.set_fullscreen(false);
    }

    fn random(&mut self) {
        let count = self.files.len();
        if count > 1 {
            let tick = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.subsec_nanos() as usize / 100);
            self.go_to((self.position + 1 + tick % (count - 1)) % count);
        }
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        self.pointer_moved = Instant::now();
        self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
    }

    // ---- commands ----

    pub fn allowed(&self, command: Command) -> bool {
        use Command::*;
        let open = !self.frames.is_empty() && !self.in_thumbs;
        let files = !self.files.is_empty() && !self.in_thumbs;
        let (page, pages) = self.page_and_count();
        match command {
            Open | Thumbs | Slideshow | Batch | Search | Exit | Paste | New | Panorama | Settings | Types | Plugins
            | Capture | Scan | Status | Toolbar | PageBar | Menu | Fit(_) | Fullscreen | LockZoom | Checkers
            | Minimize | Sort(_) | SortDown | Help | CommandLine | Update | WhatsNew | About => true,
            Wall(sys::WallpaperMode::Previous) => true,
            // asked for with every frame, and there can be thousands
            Rename => self.picked_paths().take(2).count() == 1,
            MoveTo | CopyTo | Delete | ShowInFolder | CopyPath => self.picked_paths().next().is_some(),
            Random => files && self.files.len() > 1,
            Next | Last | AutoView | Previous | First => files && (self.files.len() > 1 || self.next_place.is_some()),
            SlideshowNow => files || !self.thumbs.files.is_empty(),
            Refresh => open || self.in_thumbs,
            Play => self.slideshow.is_some() || self.player.is_some() || (open && self.frames.len() > 1),
            Clear => open || (self.player.is_some() && !self.in_thumbs),
            // with this setting off nothing would seem to happen
            Lossless(_) => self.conf.rotate_exif && self.picked_paths().any(img::is_jpeg),
            _ => self.allowed_on_picture(command, open, page, pages),
        }
    }

    /// The commands that work on the picture shown, so one has to be open.
    fn allowed_on_picture(&self, command: Command, open: bool, page: usize, pages: usize) -> bool {
        use Command::*;
        match command {
            Undo => open && !self.undo.is_empty(),
            Redo => open && !self.redo.is_empty(),
            Cut | Crop => open && self.selection.is_some(),
            RedEye => open && self.selection.is_some(),
            Hex | Reopen => open && self.path().is_some(),
            NextPage | LastPage => open && page + 1 < pages,
            PreviousPage | FirstPage => open && page > 0,
            Extract => open && pages > 1,
            _ => open,
        }
    }

    pub fn run(&mut self, command: Command) {
        use Command::*;
        if !self.allowed(command)
            || (self.job.is_some() && !matches!(command, ZoomIn | ZoomOut | Fullscreen | Minimize))
        {
            return;
        }
        match command {
            Open => self.open_picker(),
            Reopen => self.save_changes_then(App::reopen_shown),
            Refresh => self.refresh_all(),
            Thumbs => self.toggle_thumbs(),
            Slideshow => self.open_slideshow_dialog(),
            SlideshowNow => self.slideshow_now(),
            AutoView => self.toggle_auto_view(),
            Batch => self.open_batch(),
            Search => self.open_search(),
            Rename => self.rename_picked(),
            MoveTo | CopyTo => {
                self.open_dialog(dialogs::Transfer { files: self.picked(), copy: command == CopyTo, to: None })
            }
            Delete => self.delete_picked(),
            Save => self.save_current(),
            SaveAs => {
                let dialog = dialogs::SaveAs::new(self, None);
                self.open_dialog(dialog);
            }
            Print | Wall(_) => self.print_or_wallpaper(command),
            ShowInFolder => self.show_picked_in_folder(),
            Exit => self.save_changes_then(|app| app.closing = true),
            Undo => self.undo_redo(true),
            Redo => self.undo_redo(false),
            CustomSelection => {
                let dialog = dialogs::Selection::new(self);
                self.open_dialog(dialog);
            }
            SelectAll => self.selection = self.image().map(|picture| [0, 0, picture.width(), picture.height()]),
            Ratio(width, height) => self.select_ratio(width, height),
            InsertText => self.open_dialog(dialogs::InsertText::new(self.selection)),
            InsertPicture => self.open_dialog(dialogs::Overlay::default()),
            Paint => self.toggle_paint(),
            Cut => {
                self.run(Copy);
                self.apply(Op::Fill([255; 4]));
            }
            Crop => {
                if let Some(selection) = self.selection {
                    self.apply(Op::Crop(selection));
                }
            }
            Trim => self.apply(Op::Trim(8)),
            Copy => self.copy_selection(),
            CopyPath => self
                .ctx
                .copy_text(self.picked().iter().map(|path| path.display().to_string()).collect::<Vec<_>>().join("\n")),
            Paste => self.ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            Clear => self.save_changes_then(|app| {
                app.reset();
                app.wanted = None;
                app.files.clear();
            }),
            Info => {
                let dialog = dialogs::Info::new(self);
                self.open_dialog(dialog);
            }
            Histogram => {
                let dialog = dialogs::Histogram::new(self);
                self.open_dialog(dialog);
            }
            New => self.open_dialog(dialogs::NewPicture::default()),
            Panorama => self.open_dialog(dialogs::Join::default()),
            Left => self.apply(Op::Left),
            Right => self.apply(Op::Right),
            FlipV => self.apply(Op::FlipV),
            FlipH => self.apply(Op::FlipH),
            Turn => self.open_dialog(dialogs::Turn::default()),
            Lossless(turn) => self.save_changes_then(move |app| app.turn_without_loss(turn)),
            Resize => {
                let dialog = dialogs::ResizeDialog::new(self);
                self.open_dialog(dialog);
            }
            Canvas => self.open_dialog(dialogs::Canvas::default()),
            Frame => self.open_dialog(dialogs::FrameDialog::default()),
            Depth => self.open_dialog(dialogs::Depth::default()),
            Gray => self.apply(Op::Gray),
            Negative(index) => self.apply(Op::Negative(index)),
            Colors => self.open_dialog(dialogs::ColorsDialog::default()),
            Auto => self.apply(Op::Auto),
            Sharpen => self.apply(Op::Effect(ops::Effect::Sharpen, 20)),
            RedEye => self.apply(Op::Effect(ops::Effect::RedEye, 20)),
            Effects => self.open_dialog(dialogs::Effects::default()),
            Swap(order) => self.apply(Op::Swap(order)),
            Channel(index) => self.apply(Op::Channel(index)),
            Replace => self.open_dialog(dialogs::Replace::default()),
            Extract => self.extract_pages(),
            Settings => self.open_dialog(dialogs::Settings::default()),
            Types => self.open_dialog(dialogs::Types::default()),
            Plugins => self.open_dialog(dialogs::Plugins),
            Capture => self.open_dialog(dialogs::Capture::new(self.conf.capture.clone())),
            Scan => self.save_changes_then(App::scan),
            Ocr => self.recognize_text(),
            Hex => self.open_hex(),
            Status => self.conf.status_bar ^= true,
            Toolbar => self.conf.toolbar ^= true,
            PageBar => self.conf.page_bar ^= true,
            Menu => self.conf.menu_bar ^= true,
            Fit(fit) => {
                self.conf.fit = fit;
                self.view.fit(fit);
                self.fit_page(fit);
            }
            Fullscreen => self.toggle_fullscreen(),
            ZoomIn => self.zoom_step(true, None),
            ZoomOut => self.zoom_step(false, None),
            Original => self.zoom_to(1.0, None),
            LockZoom => self.conf.zoom_lock ^= true,
            Checkers => {
                self.conf.checkers ^= true;
                self.view.changed();
            }
            Next => self.save_changes_then(|app| app.go_by(1)),
            Previous => self.save_changes_then(|app| app.go_by(-1)),
            First => self.save_changes_then(|app| app.go_to(0)),
            Last => self.save_changes_then(|app| app.go_to(app.files.len() - 1)),
            Random => self.save_changes_then(App::random),
            NextPage => self.set_page(self.page_and_count().0 + 1),
            PreviousPage => self.set_page(self.page_and_count().0 - 1),
            FirstPage => self.set_page(0),
            LastPage => self.set_page(self.page_and_count().1 - 1),
            Play if self.slideshow.is_some() => self.toggle_show_pause(),
            Play if self.player.is_some() => self.player.iter().for_each(media::Player::toggle),
            Play => {
                self.playing ^= true;
                self.frame_since = Instant::now();
            }
            Minimize => self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            Sort(key) => {
                self.conf.sort = key;
                self.resort();
            }
            SortDown => {
                self.conf.sort_descending ^= true;
                self.resort();
            }
            Help => self.open_dialog(dialogs::KeysAndMouse::default()),
            CommandLine => self.open_dialog(dialogs::CommandLine),
            Update => self.update.look(&self.ctx),
            WhatsNew => self.update.whats_new(&self.ctx),
            About => self.update.open_about(),
        }
    }

    // the commands that take more than a line

    fn open_picker(&mut self) {
        let mut picker = rfd::FileDialog::new()
            .add_filter(tr("Pictures, video and sound"), &sys::file_types())
            .add_filter(tr("All files"), &["*"]);
        if let Some(folder) =
            self.path().and_then(Path::parent).or(self.conf.recent_folders.first().map(|path| path.as_path()))
        {
            picker = picker.set_directory(folder);
        }
        match picker.pick_files() {
            Some(files) if files.len() == 1 => self.save_changes_then(move |app| app.open(&files[0])),
            Some(files) => self.save_changes_then(move |app| app.set_list(files, 0)),
            None => {}
        }
    }

    /// Forgets the picture shown and loads it again.
    fn reopen_shown(&mut self) {
        if let Some(doc) = self.doc.clone() {
            self.forget_loaded(&doc.path);
            self.wanted = Some((doc.path.clone(), doc.page));
        }
    }

    /// Turns the JPG files themselves, the one shown or those picked, without packing them again.
    fn turn_without_loss(&mut self, turn: img::JpegTurn) {
        let mut files = self.picked();
        files.retain(|path| img::is_jpeg(path));
        let keep_date = self.conf.save_options.keep_date;
        self.run_in_background(tr("Working …"), move || {
            // each error names its file
            let bad: Vec<String> =
                files.iter().filter_map(|file| img::turn_jpeg(file, turn, keep_date).err()).collect();
            Box::new(move |app| {
                for file in &files {
                    app.forget_loaded(file);
                    app.thumbs.forget(file);
                }
                if app.doc.as_ref().is_some_and(|doc| files.contains(&doc.path)) {
                    app.reopen_shown();
                }
                app.report_failures(files.len() - bad.len(), &bad);
            })
        });
    }

    fn refresh_all(&mut self) {
        self.thumbs.refresh();
        if let Some(path) = self.path().map(Path::to_path_buf).filter(|_| !self.files_are_own_list) {
            self.read_folder_of(&path);
        }
        self.view.changed();
    }

    fn toggle_thumbs(&mut self) {
        if self.in_thumbs {
            self.in_thumbs = false;
            if self.nothing_open() {
                // a folder was opened and no picture yet: browsing goes on in it
                self.files.clone_from(&self.thumbs.files);
                (self.position, self.next_place, self.files_are_own_list, self.list_rx) = (0, None, false, None);
                if self.thumbs.loading() {
                    self.read_folder(self.thumbs.folder.clone(), None);
                }
            }
            return;
        }
        let now = self.path().map(Path::to_path_buf);
        // the folder that was opened, though nothing in it
        let listed = self.files.first().and_then(|file| file.parent());
        let seen = self.list_rx.as_ref().map(|list| &*list.0).or(listed).map(Path::to_path_buf);
        let seen = seen.filter(|folder| self.nothing_open() && folder.is_dir());
        let dir = now.as_deref().and_then(Path::parent).map(Path::to_path_buf).or(seen);
        let dir = dir.or(self.conf.recent_folders.first().cloned());
        let dir = dir.filter(|path| path.is_dir()).or(sys::root_folders().first().cloned()).unwrap_or_default();
        self.thumbs.open(&dir);
        self.thumbs.wanted = now;
        self.in_thumbs = true;
    }

    fn open_slideshow_dialog(&mut self) {
        let files = if self.in_thumbs { self.thumbs.picked_or_all() } else { self.files.clone() };
        let waiting = self.list_rx.is_some() && !self.in_thumbs;
        self.open_dialog(dialogs::SlideshowDialog::new(files, self.conf.slideshow.clone(), waiting));
    }

    fn slideshow_now(&mut self) {
        if self.in_thumbs {
            let files = self.thumbs.picked_or_all();
            self.set_list(files, 0);
        }
        self.start_show(false);
    }

    fn toggle_auto_view(&mut self) {
        if self.slideshow.take().is_none() {
            self.slideshow = Some(Slideshow {
                next_change: Instant::now() + self.conf.slideshow.stay(),
                paused: false,
                exit_at_end: false,
            });
        }
    }

    fn open_batch(&mut self) {
        let mut files = if self.in_thumbs { self.thumbs.picked_or_all() } else { self.picked() };
        files.retain(|path| !media::is_media(path));
        self.open_dialog(dialogs::BatchDialog::new(files, self.conf.batch.clone()));
    }

    fn open_search(&mut self) {
        let dir = if self.in_thumbs {
            Some(self.thumbs.folder.clone())
        } else {
            self.path().and_then(Path::parent).map(Path::to_path_buf)
        };
        self.open_dialog(dialogs::Search::new(dir.or(self.conf.recent_folders.first().cloned()).unwrap_or_default()));
    }

    fn rename_picked(&mut self) {
        if let [path] = &self.picked()[..] {
            self.open_dialog(dialogs::Rename::new(path.clone()));
        }
    }

    fn delete_picked(&mut self) {
        let files = self.picked();
        if self.conf.ask_delete {
            let text = match &files[..] {
                [file] => tf("Move {} to the recycle bin?", &[&file.file_name().unwrap_or_default().to_string_lossy()]),
                list => tf("Move the selected files to the recycle bin? Number: {}", &[&list.len()]),
            };
            self.open_dialog(dialogs::Confirm::new(tr("Delete"), text, move |app| app.delete(files)));
        } else {
            self.delete(files);
        }
    }

    /// Saves over the file shown when its format can be written, otherwise asks for a name.
    fn save_current(&mut self) {
        let path = self.path().map(Path::to_path_buf);
        match path.filter(|path| {
            // an animation saved as one picture would lose its other frames
            let one_picture_only = self.frames.len() > 1 && !img::can_hold_several(path);
            !one_picture_only && can_be_saved(path)
        }) {
            Some(path) => self.save_to(path, self.conf.save_options.clone(), None),
            None => self.run(Command::SaveAs),
        }
    }

    /// Prints the picture, or sets it as the wallpaper when the command is a wall one.
    fn print_or_wallpaper(&mut self, command: Command) {
        // the wallpaper before needs none
        let picture = self.image().cloned().unwrap_or_default();
        self.run_in_background(tr("Working …"), move || {
            let result = if let Command::Wall(mode) = command {
                sys::set_wallpaper(&picture, mode)
            } else {
                sys::print(&picture)
            };
            Box::new(move |app| result.unwrap_or_else(|error| app.error(error)))
        });
    }

    fn show_picked_in_folder(&mut self) {
        if let Some(path) = self.picked().first() {
            sys::show_in_folder(path);
        }
    }

    fn select_ratio(&mut self, width: u32, height: u32) {
        if let Some(picture) = self.image() {
            // as large as possible, in the middle
            let scale = (picture.width() as f32 / width as f32).min(picture.height() as f32 / height as f32);
            let (selection_width, selection_height) =
                (((width as f32 * scale) as u32).max(1), ((height as f32 * scale) as u32).max(1));
            self.selection = Some([
                (picture.width() - selection_width) / 2,
                (picture.height() - selection_height) / 2,
                selection_width,
                selection_height,
            ]);
        }
    }

    fn copy_selection(&mut self) {
        if let Some(picture) = self.image() {
            let picture = match self.selection {
                Some([x, y, width, height]) => image::imageops::crop_imm(&**picture, x, y, width, height).to_image(),
                None => (**picture).clone(),
            };
            let size = [picture.width() as usize, picture.height() as usize];
            self.ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(size, &picture));
        }
    }

    /// Saves every page of the file, one PNG each, into a folder asked for.
    fn extract_pages(&mut self) {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            self.extract_pages_to(folder);
        }
    }

    fn extract_pages_to(&mut self, folder: PathBuf) {
        let Some(doc) = &self.doc else { return };
        // the frames of an animation as they are now; pages are read from the file
        let doc = img::Doc { frames: self.frames.clone(), ..(**doc).clone() };
        let rotate = self.conf.rotate_exif;
        self.run_in_background(tr("Saving …"), move || {
            // what is there already stays, as in the batch
            let place = |to: PathBuf| Ok(batch::free_place(&to).unwrap_or(to));
            let result = batch::extract_pages(&doc, &folder, "png", &Default::default(), &[], rotate, place);
            Box::new(move |app| result.unwrap_or_else(|error| app.error(error)))
        });
    }

    fn open_hex(&mut self) {
        if let Some(path) = self.path() {
            self.open_dialog(dialogs::Hex::new(path));
        }
    }

    fn toggle_fullscreen(&mut self) {
        if self.slideshow.is_some() { self.end_show() } else { self.set_fullscreen(!self.fullscreen) }
    }

    fn toggle_show_pause(&mut self) {
        if let Some(slideshow) = &mut self.slideshow {
            slideshow.paused ^= true;
            if let Some(player) = &self.player {
                player.pause(slideshow.paused);
            }
        }
    }

    fn resort(&mut self) {
        match self.files.get(self.position).cloned() {
            _ if self.files_are_own_list => self.sort_own_list(),
            // the folder is read again in the background, sorted; its list then takes the place of this one
            Some(path) => self.read_folder_of(&path),
            None if self.list_rx.is_some() => self.files_changed(&[], &[]),
            None => {}
        }
        self.thumbs.refresh();
    }

    /// What has the focus in the main window, except for the picture the arrow keys are at in the overview.
    fn focus(&self) -> Option<egui::Id> {
        let at = self.thumbs.cursor_id().filter(|_| self.in_thumbs);
        self.ctx.memory(|memory| memory.focused()).filter(|id| Some(*id) != at)
    }

    fn keys(&mut self) {
        let busy = self.dialog.is_some() || self.message.is_some() || self.update.is_open();
        if busy || egui::Popup::is_any_open(&self.ctx) {
            return;
        }
        let focus = self.focus();
        // a slider or a field needs the keys itself, a button only those that press it
        if focus.and_then(|id| self.ctx.read_response(id)).is_some_and(|response| response.sense.senses_drag()) {
            return;
        }
        let events = self.ctx.input(|input| input.events.clone());
        for event in events {
            match event {
                // the system reports Ctrl+C and Ctrl+X like this
                egui::Event::Copy => self.key_press(Key::C, egui::Modifiers::CTRL),
                egui::Event::Cut => self.key_press(Key::X, egui::Modifiers::CTRL),
                egui::Event::PasteImage(picture) if self.job.is_none() => self.paste_image(&picture),
                egui::Event::Paste(text) if self.job.is_none() => self.paste_text(&text),
                egui::Event::Key { key: Key::Enter | Key::Space, .. } if focus.is_some() => {}
                // Esc has taken the focus away, and that is all it does
                egui::Event::Key { key: Key::Escape, .. } if self.had_focus => {}
                egui::Event::Key { key, pressed: true, modifiers: held, .. } => self.key_press(key, held),
                _ => {}
            }
        }
    }

    /// A picture that was copied in another program.
    fn paste_image(&mut self, pasted: &egui::ColorImage) {
        let bytes: Vec<u8> = pasted.pixels().iter().flat_map(|pixel| pixel.to_srgba_unmultiplied()).collect();
        if let Some(picture) = RgbaImage::from_raw(pasted.resolution()[0] as u32, pasted.resolution()[1] as u32, bytes)
        {
            self.save_changes_then(move |app| app.show_unsaved_picture(picture, "clipboard"));
        }
    }

    /// Text that was pasted: a file name, when it names a file.
    fn paste_text(&mut self, text: &str) {
        let text = text.trim().trim_matches('"');
        // copied files come as their names or addresses, and not every program writes `%20` for a space in these
        let path = sys::from_uri(text).filter(|path| path.is_file());
        let path = path.unwrap_or_else(|| text.trim_start_matches("file://").into());
        if path.is_file() {
            self.save_changes_then(move |app| app.open(&path));
        }
    }

    /// A key that no text field takes: Escape, or the command the key stands for.
    fn key_press(&mut self, key: Key, modifiers: egui::Modifiers) {
        if key == Key::Escape {
            self.escape();
        } else if self.in_thumbs && self.thumbs.key(key, modifiers) {
            // read aloud, the picture is named; and egui does not move the focus once more
            self.ctx.memory_mut(|memory| {
                self.thumbs.cursor_id().into_iter().for_each(|id| memory.request_focus(id));
                memory.move_focus(egui::FocusDirection::None);
            });
        } else if let Some(command) = self.conf.keys.command(key, modifiers, self.slideshow.is_some())
            && self.allowed(command)
        {
            self.ctx.memory_mut(|memory| memory.move_focus(egui::FocusDirection::None));
            self.run(command);
        }
    }

    fn escape(&mut self) {
        if self.slideshow.is_some() {
            let exit = self.slideshow.as_ref().is_some_and(|slideshow| slideshow.exit_at_end);
            self.end_show();
            self.closing |= exit;
        } else if self.fullscreen {
            self.set_fullscreen(false);
        } else if self.selection.is_some() {
            self.selection = None;
        } else if self.paint.is_some() {
            self.paint = None;
        } else if self.in_thumbs && self.path().is_some() {
            self.in_thumbs = false;
        } else {
            self.run(Command::Exit);
        }
    }

    fn animate(&mut self) {
        if self.frames.len() < 2 || !self.playing || self.in_thumbs || self.screenshot.is_some() {
            return;
        }
        let stay = Duration::from_millis(self.frames[self.frame.min(self.frames.len() - 1)].1 as u64);
        let gone = self.frame_since.elapsed();
        if gone >= stay {
            self.frame = (self.frame + 1) % self.frames.len();
            // exact on the average, but without catching up after a break
            self.frame_since = if gone > stay * 2 { Instant::now() } else { self.frame_since + stay };
        }
        let stay = Duration::from_millis(self.frames[self.frame].1 as u64);
        self.ctx.request_repaint_after(stay.saturating_sub(self.frame_since.elapsed()));
    }

    fn window_title(&mut self) {
        let title = match (&self.title, &self.doc) {
            (Some(title), _) => title.clone(),
            (_, Some(doc)) if !self.in_thumbs => {
                let star = if self.dirty { "*" } else { "" };
                format!("{}{star} – {}", doc.path.file_name().unwrap_or_default().to_string_lossy(), sys::NAME)
            }
            _ if self.in_thumbs => format!("{} – {}", self.thumbs.folder.display(), sys::NAME),
            _ => match &self.player {
                Some(player) => format!("{} – {}", ui::file_name(&player.path), sys::NAME),
                None => sys::NAME.to_string(),
            },
        };
        if title != self.last_title {
            self.ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }
    }

    /// The logo of the program, for the window about it and for the empty window.
    pub fn logo(&mut self) -> egui::TextureId {
        let load = || {
            let png = image::load_from_memory(ICON).unwrap_or_default().to_rgba8();
            let size = [png.width() as usize, png.height() as usize];
            self.ctx.load_texture("logo", egui::ColorImage::from_rgba_unmultiplied(size, &png), Default::default())
        };
        self.logo.get_or_insert_with(load).id()
    }

    pub fn failed(&self) -> Option<&(PathBuf, String)> {
        self.error.as_ref()
    }

    /// After 120 frames the window's picture goes to a file.
    fn screenshot_step(&mut self) {
        let Some(to) = self.screenshot.clone() else { return };
        self.frames_drawn += 1;
        self.ctx.request_repaint();
        if self.frames_drawn == 120 {
            let ctx = self.ctx.clone();
            let save = move |picture: Arc<egui::ColorImage>| {
                let bytes: Vec<u8> = picture.pixels().iter().flat_map(|pixel| pixel.to_array()).collect();
                let done = image::save_buffer(
                    &to,
                    &bytes,
                    picture.resolution()[0] as u32,
                    picture.resolution()[1] as u32,
                    image::ColorType::Rgba8,
                );
                if let Err(error) = done {
                    eprintln!("{}: {error}", to.display());
                    std::process::exit(1);
                }
                ctx.send_viewport_cmd(ViewportCommand::Close);
            };
            self.ctx.send_viewport_cmd(ViewportCommand::Screenshot(egui::ScreenshotCallback::new(save)));
        }
        if self.frames_drawn > 1200 {
            eprintln!("no picture of the window");
            std::process::exit(1);
        }
    }

    fn close_request(&mut self) {
        if self.ctx.input(|input| input.viewport().close_requested())
            && self.dirty
            && !self.closing
            && self.screenshot.is_none()
        {
            self.ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            self.run(Command::Exit);
        }
        if self.closing {
            self.ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }

    fn finish_job(&mut self) {
        let Some(job) = &self.job else { return };
        if let Ok(then) = job.rx.try_recv() {
            self.job = None;
            then(self);
        }
    }

    fn dropped(&mut self) {
        let new: Vec<PathBuf> = self
            .ctx
            .input(|input| input.raw.dropped_files.iter().map(|dropped| dropped.path().to_path_buf()).collect());
        let waited = new.is_empty();
        if !waited {
            self.dropped = new;
        }
        // what came during a job also waits for the window with its report, or a question could take that one's place
        if self.job.is_some() || (waited && self.dialog.is_some()) {
            return;
        }
        let files = &mut self.dropped;
        if files.is_empty() || self.dialog.as_mut().is_some_and(|dialog| dialog.drop_files(&self.ctx, files)) {
            return;
        }
        let files = std::mem::take(files);
        self.save_changes_then(move |app| if files.len() == 1 { app.open(&files[0]) } else { app.set_list(files, 0) });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.step_and_draw(ui);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        // after an update the new version has the settings already
        if self.screenshot.is_some() || self.update.replaced() {
            return;
        }
        if let Some(job) = &self.job
            && let Some((progress, _)) = &job.progress
        {
            progress.stop.store(true, Relaxed);
        }
        // that a file which cannot be read is not replaced was said at the start
        if let Err(error) = self.conf.store()
            && error.kind() != std::io::ErrorKind::Other
        {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title(sys::NAME)
                .set_description(tf("The settings could not be saved: {}", &[&error]))
                .show();
        }
    }
}

impl App {
    /// One frame: what happened, then the window.
    pub fn step_and_draw(&mut self, ui: &mut egui::Ui) {
        self.finish_job();
        // while a job runs, its result must land on the picture it started with
        if self.job.is_none() {
            self.load_step();
        }
        self.keys();
        self.dropped();
        self.media_step();
        if self.job.is_none() {
            self.show_step();
        }
        self.animate();
        self.draw(ui);
        self.window_title();
        self.close_request();
        self.screenshot_step();
        self.had_focus = self.focus().is_some();
        let place = self.ctx.input(|input| {
            let viewport = input.viewport();
            (
                viewport.outer_rect,
                viewport.inner_rect,
                viewport.maximized.unwrap_or(false),
                viewport.minimized.unwrap_or(false),
            )
        });
        if let ((Some(outer), Some(inner), maximized, false), false) = (place, self.fullscreen) {
            self.conf.maximized = maximized;
            if !maximized {
                let size = vec2(inner.width(), inner.height());
                self.conf.window_rect = Some([outer.left(), outer.top(), size.x, size.y]);
            }
        }
    }
}

#[cfg(test)]
mod tests;
