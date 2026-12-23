//! Pixel Panel: a fast picture viewer, editor and converter.
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod batch;
mod cli;
mod conf;
mod dialogs;
mod img;
mod lang;
mod ops;
mod plugin;
mod sys;
mod thumbs;
mod ui;
mod update;
mod view;

use conf::{Advance, Conf, Fit, Sort};
use dialogs::Dialog;
use eframe::egui::{self, Key, ViewportCommand, vec2};
use eframe::egui_wgpu::{self, wgpu};
use image::RgbaImage;
use lang::{tf, tr};
use ops::{Op, Rect};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, atomic::Ordering::Relaxed};
use std::time::{Duration, Instant};

pub const ICON: &[u8] = include_bytes!("../packaging/icon.png");

pub type Frames = Vec<(Arc<RgbaImage>, u32)>;
type Loaded = (PathBuf, usize, Result<Arc<img::Doc>, String>);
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
    Hex,
    Status,
    Toolbar,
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
    pub undo: Vec<Frames>,
    pub redo: Vec<Frames>,
    pub dirty: bool,
    pub frame: usize,
    pub playing: bool,
    pub frame_since: Instant,
    pub files: Vec<PathBuf>,
    pub position: usize,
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
    pub update: update::State,
    pub screenshot: Option<PathBuf>,
    frames_drawn: u32,
    error: Option<String>,
    wanted: Option<(PathBuf, usize)>,
    browsing_forward: bool,
    loading: HashSet<(PathBuf, usize)>,
    loaded: Vec<Loaded>,
    tx: Sender<Loaded>,
    rx: Receiver<Loaded>,
    list_rx: Option<(PathBuf, Receiver<Vec<PathBuf>>)>,
    closing: bool,
    last_title: String,
    shown_ms: u128,
}

fn main() {
    sys::attach_console();
    let conf = conf::load();
    lang::set_language(&conf.language());
    let mut args = match cli::parse(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n\n{}", cli::HELP);
            std::process::exit(1);
        }
    };
    for f in &mut args.files {
        *f = std::path::absolute(&*f).unwrap_or_default();
    }
    plugin::load_all(&conf.plugins_off);
    if let Some(code) = args.run(conf.rotate_exif) {
        std::process::exit(code);
    }
    let conf = if args.screenshot.is_some() { Conf { window_rect: None, maximized: false, ..conf } } else { conf };
    let mut port = egui::ViewportBuilder::default()
        .with_title(sys::NAME)
        .with_app_id("pixel-panel")
        .with_min_inner_size([360.0, 240.0])
        .with_inner_size([787.0, 564.0])
        .with_drag_and_drop(true);
    if let Ok(i) = image::load_from_memory(ICON) {
        let i = i.into_rgba8();
        port = port.with_icon(egui::IconData { width: i.width(), height: i.height(), rgba: i.into_raw() });
    }
    if let Some([x, y, w, h]) = args.window_rect.or(conf.window_rect) {
        port = port.with_position([x, y]).with_inner_size([w, h]);
    }
    port = port.with_maximized(conf.maximized && args.window_rect.is_none()).with_fullscreen(args.fullscreen);
    if args.screenshot.is_some() {
        port = port.with_active(false).with_mouse_passthrough(true);
        if cfg!(windows) {
            port = port.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    let mut opt = eframe::NativeOptions { viewport: port, ..Default::default() };
    // every Windows has DirectX 12; trying Vulkan and OpenGL too makes the start a quarter longer
    if cfg!(windows)
        && let egui_wgpu::WgpuSetup::CreateNew(setup) = &mut opt.wgpu_options.wgpu_setup
    {
        setup.instance_descriptor.backends = wgpu::Backends::DX12.with_env();
    }
    // the picture loads while the window opens
    let (tx, rx) = channel();
    if let [f] = &args.files[..]
        && f.is_file()
    {
        load_in_back(tx.clone(), f.clone(), args.page, conf.rotate_exif, None);
    }
    let run = eframe::run_native(
        sys::NAME,
        opt,
        Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, conf, std::mem::take(&mut args), tx, rx)))),
    );
    if let Err(e) = run {
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title(sys::NAME)
            .set_description(e.to_string())
            .show();
        std::process::exit(1);
    }
}

fn load_in_back(tx: Sender<Loaded>, path: PathBuf, page: usize, rotate: bool, ctx: Option<egui::Context>) {
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(|| img::load(&path, page, rotate)).unwrap_or_else(|_| Err("panic".into()));
        let _ = tx.send((path, page, r.map(Arc::new)));
        if let Some(c) = ctx {
            c.request_repaint();
        }
    });
}

/// "img2" comes before "img10".
pub fn compare_natural(a: &str, b: &str) -> std::cmp::Ordering {
    let (mut a, mut b) = (a, b);
    loop {
        let digits = |s: &str| s.len() - s.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        let (x, y) = (digits(a), digits(b));
        if x > 0 && y > 0 {
            let (n, m) = (a[..x].trim_start_matches('0'), b[..y].trim_start_matches('0'));
            let o = n.len().cmp(&m.len()).then_with(|| n.cmp(m));
            if o.is_ne() {
                return o;
            }
            (a, b) = (&a[x..], &b[y..]);
            continue;
        }
        let (mut c, mut d) = (a.chars(), b.chars());
        match (c.next(), d.next()) {
            (Some(p), Some(q)) => {
                let o = p.to_lowercase().cmp(q.to_lowercase());
                if o.is_ne() {
                    return o;
                }
                (a, b) = (c.as_str(), d.as_str());
            }
            (p, q) => return p.is_some().cmp(&q.is_some()),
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

pub fn list_folder(dir: &Path) -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            // the listing knows the type already; only a link has to be looked at
            let is_file = || entry.file_type().is_ok_and(|kind| kind.is_file() || kind.is_symlink() && path.is_file());
            (img::is_picture(&path) && is_file()).then_some(path)
        })
        .collect();
    sort(&mut list, Sort::Name, false);
    list
}

pub fn sort(list: &mut [PathBuf], by: Sort, down: bool) {
    let name = |p: &Path| NaturalName(p.file_name().unwrap_or_default().to_string_lossy().into_owned());
    let meta = |p: &Path| std::fs::metadata(p).ok();
    match by {
        Sort::Off => return,
        Sort::Name => list.sort_by_cached_key(|p| name(p)),
        Sort::Date => list.sort_by_cached_key(|p| meta(p).and_then(|m| m.modified().ok())),
        Sort::Size => list.sort_by_cached_key(|p| meta(p).map(|m| m.len())),
        Sort::Taken => list.sort_by_cached_key(|p| img::date_taken(p)),
        Sort::Ending => list.sort_by_cached_key(|p| (img::ending(p), name(p))),
    }
    if down {
        list.reverse();
    }
}

/// What runs once the picture of the command line is there: its operations, then copy, print or wallpaper.
fn after_open(ops: Vec<Op>, copy: bool, print: bool, wall: Option<u8>) -> Then {
    Box::new(move |app: &mut App| {
        for (f, _) in &mut app.frames {
            let i = Arc::make_mut(f);
            if let Err(e) = ops.iter().try_for_each(|o| o.run(i, None)) {
                app.message = Some((tr("Error:").into(), e));
            }
        }
        app.view.changed();
        app.dirty |= !ops.is_empty();
        use sys::WallpaperMode::*;
        [(copy, Command::Copy), (print, Command::Print)].into_iter().filter(|c| c.0).for_each(|c| app.run(c.1));
        if let Some(w) = wall {
            app.run(Command::Wall([Center, Tile, Stretch, Fit, Fill][w.min(4) as usize]));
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
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            frame: 0,
            playing: true,
            frame_since: Instant::now(),
            files: Vec::new(),
            position: 0,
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
            update: update::State::default(),
            screenshot: args.screenshot.clone(),
            frames_drawn: 0,
            error: None,
            wanted: None,
            browsing_forward: true,
            loading: HashSet::new(),
            loaded: Vec::new(),
            tx,
            rx,
            list_rx: None,
            closing: false,
            last_title: String::new(),
            shown_ms: 0,
        };
        app.begin(args);
        app
    }

    fn begin(&mut self, args: cli::Args) {
        self.open_args(&args);
        if args.slideshow {
            self.start_show(args.close_after);
        }
        if let Some(what) = args.capture {
            match sys::capture_screen(what) {
                Ok(i) => self.show_unsaved_picture(i, "capture"),
                Err(e) => self.error(e),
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
            [f] if f.is_dir() => {
                self.files = list_folder(f);
                sort(&mut self.files, self.conf.sort, self.conf.sort_descending);
                if args.thumbs || self.files.is_empty() || !args.slideshow {
                    self.thumbs.open(f);
                    self.in_thumbs = true;
                } else {
                    self.go_to(0);
                }
            }
            [f] if !args.listed => {
                // it is loading already
                self.loading.insert((f.clone(), args.page));
                self.open_page(f, args.page);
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
                Ok(i) => self.show_unsaved_picture(i, "panorama"),
                Err(e) => self.error(e),
            }
        } else {
            self.set_list(files.to_vec(), 0);
        }
    }

    /// Opens the window states named on the command line, one picture each.
    fn show_states(&mut self, names: &str) {
        for n in names.split(',') {
            let found = ui::MENU_COMMANDS.iter().find(|c| format!("{c:?}").eq_ignore_ascii_case(n)).copied();
            if let Some(c) = found {
                self.view.after_shown = Some(Box::new(move |app| app.run(c)));
                if self.wanted.is_none() {
                    self.run(c);
                }
            }
        }
    }

    pub fn error(&mut self, e: impl Into<String>) {
        self.message = Some((tr("That did not work").into(), e.into()));
    }

    pub fn open_dialog(&mut self, d: impl Dialog + 'static) {
        self.close_dialog();
        self.dialog = Some(Box::new(d));
    }

    pub fn close_dialog(&mut self) {
        self.dialog = None;
        self.preview = None;
    }

    pub fn path(&self) -> Option<&Path> {
        self.doc.as_ref().map(|d| d.path.as_path()).filter(|p| p.is_absolute() || p.exists())
    }

    pub fn image(&self) -> Option<&Arc<RgbaImage>> {
        self.frames.get(self.frame).or(self.frames.first()).map(|f| &f.0)
    }

    /// The files a command works on: those picked in the overview or the one shown.
    pub fn picked(&self) -> Vec<PathBuf> {
        if self.in_thumbs { self.thumbs.picked() } else { self.path().map(Path::to_path_buf).into_iter().collect() }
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
        self.wanted = Some((path.clone(), page));
        if !self.files.contains(&path) || self.files_are_own_list {
            self.files_are_own_list = false;
            self.files = vec![path.clone()];
            self.position = 0;
            self.read_folder(&path);
        } else {
            self.position = self.files.iter().position(|p| *p == path).unwrap_or(0);
        }
    }

    fn read_folder(&mut self, path: &Path) {
        let Some(dir) = path.parent().map(Path::to_path_buf) else { return };
        let ((tx, rx), by, down, ctx) = (channel(), self.conf.sort, self.conf.sort_descending, self.ctx.clone());
        self.list_rx = Some((path.to_path_buf(), rx));
        std::thread::spawn(move || {
            let mut l = list_folder(&dir);
            sort(&mut l, by, down);
            let _ = tx.send(l);
            ctx.request_repaint();
        });
    }

    /// A list of the person's own instead of the folder.
    pub fn set_list(&mut self, files: Vec<PathBuf>, at: usize) {
        self.files = files.into_iter().map(|f| std::path::absolute(&f).unwrap_or(f)).collect();
        self.files_are_own_list = true;
        self.list_rx = None;
        self.in_thumbs = false;
        self.go_to(at);
    }

    pub fn go_to(&mut self, at: usize) {
        if let Some(p) = self.files.get(at) {
            self.wanted = Some((p.clone(), 0));
            self.position = at;
        }
    }

    fn go_by(&mut self, by: isize) {
        let n = self.files.len() as isize;
        if n == 0 {
            return;
        }
        self.browsing_forward = by > 0;
        let to = self.position as isize + by;
        let to = if self.conf.loop_folder || self.slideshow.is_some() { to.rem_euclid(n) } else { to.clamp(0, n - 1) };
        if to != self.position as isize {
            self.go_to(to as usize);
        }
    }

    pub fn set_page(&mut self, page: usize) {
        let Some(d) = &self.doc else { return };
        if self.frames.len() > 1 {
            self.playing = false;
            self.frame = page.min(self.frames.len() - 1);
        } else if page < d.pages && page != d.page {
            self.wanted = Some((d.path.clone(), page));
        }
    }

    pub fn page_and_count(&self) -> (usize, usize) {
        if self.frames.len() > 1 {
            (self.frame, self.frames.len())
        } else {
            self.doc.as_ref().map_or((0, 0), |d| (d.page, d.pages))
        }
    }

    fn forget_loaded(&mut self, path: &Path) {
        self.loaded.retain(|c| c.0 != path);
    }

    /// Starts what has to be loaded and takes in what is ready.
    fn load_step(&mut self) {
        self.take_loaded();
        self.take_listing();
        if let Some(w) = self.wanted.clone() {
            self.show_or_load(w);
        } else if self.loading.is_empty() && self.screenshot.is_none() {
            self.prefetch_next();
        }
    }

    /// Takes in the pictures that the background has loaded.
    fn take_loaded(&mut self) {
        for (p, page, r) in self.rx.try_iter().collect::<Vec<_>>() {
            let p = std::path::absolute(&p).unwrap_or(p);
            self.loading.remove(&(p.clone(), page));
            self.loaded.retain(|c| (&c.0, c.1) != (&p, page));
            self.loaded.push((p, page, r));
            if self.loaded.len() > 3 {
                self.loaded.drain(..1);
            }
        }
    }

    /// Takes in the folder listing once the background has read it.
    fn take_listing(&mut self) {
        if let Some((path, l)) = self.list_rx.as_ref().and_then(|(p, rx)| Some((p.clone(), rx.try_recv().ok()?))) {
            self.list_rx = None;
            if !self.files_are_own_list && !l.is_empty() {
                // the file shown stays in the list even when its name does not say that it is a picture
                self.files = l;
                let now = self.wanted.as_ref().map_or(path, |w| w.0.clone());
                match self.files.iter().position(|p| *p == now) {
                    Some(i) => self.position = i,
                    None => {
                        self.files.insert(0, now);
                        self.position = 0;
                    }
                }
            }
        }
    }

    /// The wanted picture is shown when it is in the cache, otherwise it is loaded.
    fn show_or_load(&mut self, w: (PathBuf, usize)) {
        if let Some(i) = self.loaded.iter().position(|c| (&c.0, c.1) == (&w.0, w.1)) {
            self.wanted = None;
            let (_, _, r) = self.loaded[i].clone();
            self.show(&w.0, r);
        } else {
            self.start_load(w);
        }
    }

    /// The next picture of the list is loaded before it is asked for.
    fn prefetch_next(&mut self) {
        // the next one is ready before it is asked for
        let n = self.files.len();
        let near = if self.browsing_forward { [1, n.wrapping_sub(1)] } else { [n.wrapping_sub(1), 1] };
        if n > 1 && self.doc.is_some() {
            for d in near {
                let p = self.files[(self.position + d) % n].clone();
                let small = || std::fs::metadata(&p).is_ok_and(|m| m.len() < 100 << 20);
                if !self.loaded.iter().any(|c| c.0 == p) && small() {
                    self.start_load((p, 0));
                    break;
                }
            }
        }
    }

    fn start_load(&mut self, w: (PathBuf, usize)) {
        // with the key held down only some of the pictures are loaded, not all at once
        if self.loading.len() < 3 && self.loading.insert(w.clone()) {
            load_in_back(self.tx.clone(), w.0, w.1, self.conf.rotate_exif, Some(self.ctx.clone()));
        }
    }

    fn show(&mut self, path: &Path, r: Result<Arc<img::Doc>, String>) {
        self.error = None;
        match r {
            Ok(d) => {
                self.shown_ms = d.load_ms as u128;
                self.set_doc(d);
                if self.screenshot.is_none() {
                    self.conf.remember(path);
                }
            }
            Err(e) => {
                self.reset();
                self.error = Some(format!("{}\n{e}", path.display()));
                self.forget_loaded(path);
            }
        }
        if let (Some(s), true) = (&mut self.slideshow, self.conf.slideshow.advance != Advance::ByHand) {
            s.next_change = Instant::now() + Duration::from_secs_f32(self.conf.slideshow.seconds.max(0.1));
        }
        if let Some(f) = self.view.after_shown.take() {
            f(self);
        }
    }

    fn set_doc(&mut self, d: Arc<img::Doc>) {
        let same = self.doc.as_ref().is_some_and(|o| o.path == d.path && o.pages > 1);
        self.reset();
        self.frames = d.frames.clone();
        self.doc = Some(d);
        self.playing = true;
        self.view.new_picture(self.conf.zoom_lock || same);
    }

    fn reset(&mut self) {
        self.doc = None;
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
    pub fn show_unsaved_picture(&mut self, i: RgbaImage, name: &str) {
        self.wanted = None;
        self.in_thumbs = false;
        self.error = None;
        self.set_doc(Arc::new(cli::doc_without_file(i, name)));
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
            let then = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Box::new(|app: &mut App| app.error("panic")));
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
            let r = frames.iter_mut().try_for_each(|(f, _)| op.run(Arc::make_mut(f), part));
            Box::new(move |app| match r {
                Ok(()) => app.set_changed_frames(frames, op.in_place()),
                Err(e) => app.error(e),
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
        if let Some(f) = from.pop() {
            to.push(std::mem::replace(&mut self.frames, f));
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

    pub fn save_to(&mut self, to: PathBuf, opt: img::SaveOptions, then: Option<Then>) {
        let Some(d) = self.doc.clone() else { return };
        let (frames, p) = (self.frames.clone(), to.clone());
        self.run_in_background(tr("Saving …"), move || {
            // the other pages of the file must not get lost
            let r = if d.pages > 1 && matches!(img::ending(&p).as_str(), "tif" | "tiff") {
                cli::load_all_pages((*d).clone(), false).and_then(|mut all| {
                    all[d.page] = frames[0].clone();
                    img::save(&all, &p, &opt, None)
                })
            } else {
                img::save(&frames, &p, &opt, d.exif.as_deref())
            };
            Box::new(move |app| match r {
                Err(e) => app.error(e),
                Ok(()) => {
                    app.saved(to);
                    if let Some(f) = then {
                        f(app);
                    }
                }
            })
        });
    }

    fn saved(&mut self, to: PathBuf) {
        self.dirty = false;
        self.forget_loaded(&to);
        self.thumbs.forget(&to);
        let m = std::fs::metadata(&to).ok();
        if let Some(d) = &mut self.doc {
            let d = Arc::make_mut(d);
            d.format = img::ending(&to).to_uppercase();
            d.bytes = m.as_ref().map_or(0, |m| m.len());
            d.modified = m.and_then(|m| m.modified().ok());
            d.path = to.clone();
        }
        self.conf.remember(&to);
        if !self.files.contains(&to) {
            self.list_rx = None;
            self.read_folder(&to);
        }
    }

    /// Files are gone or have another name.
    pub fn files_changed(&mut self, gone: &[PathBuf], renamed: &[(PathBuf, PathBuf)]) {
        for (a, b) in renamed {
            self.files.iter_mut().filter(|p| *p == a).for_each(|p| *p = b.clone());
            self.forget_loaded(a);
            if let Some(d) = self.doc.as_mut().filter(|d| d.path == *a) {
                Arc::make_mut(d).path = b.clone();
            }
        }
        if !gone.is_empty() {
            let shown_gone = self.doc.as_ref().is_some_and(|d| gone.contains(&d.path));
            let before = self.files[..self.position.min(self.files.len())].iter().filter(|p| gone.contains(p)).count();
            self.files.retain(|p| !gone.contains(p));
            self.position = (self.position - before).min(self.files.len().saturating_sub(1));
            gone.iter().for_each(|g| self.forget_loaded(g));
            if shown_gone {
                self.dirty = false;
                if self.files.is_empty() {
                    self.reset()
                } else {
                    self.wanted = Some((self.files[self.position].clone(), 0))
                }
            }
        }
        self.thumbs.refresh();
    }

    pub fn delete(&mut self, files: Vec<PathBuf>) {
        self.run_in_background(tr("Deleting …"), move || {
            let (mut gone, mut bad) = (Vec::new(), None);
            for f in files {
                match trash::delete(&f) {
                    Ok(()) => gone.push(f),
                    Err(e) => bad = Some(format!("{}: {e}", f.display())),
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

    // ---- slideshow ----

    pub fn start_show(&mut self, exit: bool) {
        if self.files.is_empty() {
            return;
        }
        self.in_thumbs = false;
        self.slideshow = Some(Slideshow {
            next_change: Instant::now() + Duration::from_secs_f32(self.conf.slideshow.seconds.max(0.1)),
            paused: false,
            exit_at_end: exit,
        });
        if self.conf.slideshow.fullscreen {
            self.set_fullscreen(true);
        }
        if self.wanted.is_none() && self.doc.as_ref().is_none_or(|d| self.files.get(self.position) != Some(&d.path)) {
            self.go_to(self.position);
        }
    }

    fn show_step(&mut self) {
        let Some(s) = &self.slideshow else { return };
        if s.paused || self.conf.slideshow.advance == Advance::ByHand || self.wanted.is_some() {
            return;
        }
        let now = Instant::now();
        if now < s.next_change {
            self.ctx.request_repaint_after(s.next_change - now);
            return;
        }
        let end = self.position + 1 >= self.files.len();
        if self.conf.slideshow.advance == Advance::Random {
            self.random();
        } else if end && s.exit_at_end {
            self.closing = true;
        } else if end && !self.conf.slideshow.repeat {
            self.end_show();
        } else {
            self.go_by(1);
        }
        if let Some(s) = &mut self.slideshow {
            s.next_change = now + Duration::from_secs_f32(self.conf.slideshow.seconds.max(0.1));
        }
    }

    pub fn end_show(&mut self) {
        self.slideshow = None;
        self.set_fullscreen(false);
    }

    fn random(&mut self) {
        let n = self.files.len();
        if n > 1 {
            let t = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |t| t.subsec_nanos() as usize / 100);
            self.go_to((self.position + 1 + t % (n - 1)) % n);
        }
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        self.fullscreen = on;
        self.pointer_moved = Instant::now();
        self.ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
    }

    // ---- commands ----

    pub fn allowed(&self, c: Command) -> bool {
        use Command::*;
        let open = !self.frames.is_empty() && !self.in_thumbs;
        let files = !self.files.is_empty() && !self.in_thumbs;
        let (page, pages) = self.page_and_count();
        match c {
            Open | Thumbs | Slideshow | Batch | Search | Exit | Paste | New | Panorama | Settings | Types | Plugins
            | Capture | Status | Toolbar | Menu | Fit(_) | Fullscreen | LockZoom | Checkers | Minimize | Sort(_)
            | SortDown | Help | CommandLine | Update | About => true,
            Wall(sys::WallpaperMode::Previous) => true,
            Rename => self.picked().len() == 1,
            MoveTo | CopyTo | Delete | ShowInFolder | CopyPath => !self.picked().is_empty(),
            Next | Last | Random | AutoView | Previous | First => files && self.files.len() > 1,
            SlideshowNow => files || !self.thumbs.files.is_empty(),
            Refresh => open || self.in_thumbs,
            Play => self.slideshow.is_some() || (open && self.frames.len() > 1),
            _ => self.allowed_on_picture(c, open, page, pages),
        }
    }

    /// The commands that work on the picture shown, so one has to be open.
    fn allowed_on_picture(&self, c: Command, open: bool, page: usize, pages: usize) -> bool {
        use Command::*;
        match c {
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

    pub fn run(&mut self, c: Command) {
        use Command::*;
        if !self.allowed(c) || (self.job.is_some() && !matches!(c, ZoomIn | ZoomOut | Fullscreen | Minimize)) {
            return;
        }
        match c {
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
                self.open_dialog(dialogs::Transfer { files: self.picked(), copy: c == CopyTo, to: None })
            }
            Delete => self.delete_picked(),
            Save => self.save_current(),
            SaveAs => {
                let d = dialogs::SaveAs::new(self, None);
                self.open_dialog(d);
            }
            Print | Wall(_) => self.print_or_wallpaper(c),
            ShowInFolder => self.show_picked_in_folder(),
            Exit => self.save_changes_then(|app| app.closing = true),
            Undo => self.undo_redo(true),
            Redo => self.undo_redo(false),
            CustomSelection => {
                let d = dialogs::Selection::new(self);
                self.open_dialog(d);
            }
            SelectAll => self.selection = self.image().map(|i| [0, 0, i.width(), i.height()]),
            Ratio(w, h) => self.select_ratio(w, h),
            InsertText => self.open_dialog(dialogs::InsertText::new(self.selection)),
            InsertPicture => self.open_dialog(dialogs::Overlay::default()),
            Cut => {
                self.run(Copy);
                self.apply(Op::Fill([255; 4]));
            }
            Crop => {
                if let Some(s) = self.selection {
                    self.apply(Op::Crop(s));
                }
            }
            Trim => self.apply(Op::Trim(8)),
            Copy => self.copy_selection(),
            CopyPath => {
                self.ctx.copy_text(self.picked().iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))
            }
            Paste => self.ctx.send_viewport_cmd(ViewportCommand::RequestPaste),
            Clear => self.save_changes_then(|app| {
                app.reset();
                app.wanted = None;
                app.files.clear();
            }),
            Info => {
                let d = dialogs::Info::new(self);
                self.open_dialog(d);
            }
            Histogram => {
                let d = dialogs::Histogram::new(self);
                self.open_dialog(d);
            }
            New => self.open_dialog(dialogs::NewPicture::default()),
            Panorama => self.open_dialog(dialogs::Join::default()),
            Left => self.apply(Op::Left),
            Right => self.apply(Op::Right),
            FlipV => self.apply(Op::FlipV),
            FlipH => self.apply(Op::FlipH),
            Turn => self.open_dialog(dialogs::Turn::default()),
            Resize => {
                let d = dialogs::ResizeDialog::new(self);
                self.open_dialog(d);
            }
            Canvas => self.open_dialog(dialogs::Canvas::default()),
            Frame => self.open_dialog(dialogs::FrameDialog::default()),
            Depth => self.open_dialog(dialogs::Depth::default()),
            Gray => self.apply(Op::Gray),
            Negative(c) => self.apply(Op::Negative(c)),
            Colors => self.open_dialog(dialogs::ColorsDialog::default()),
            Auto => self.apply(Op::Auto),
            Sharpen => self.apply(Op::Effect(ops::Effect::Sharpen, 20)),
            RedEye => self.apply(Op::Effect(ops::Effect::RedEye, 20)),
            Effects => self.open_dialog(dialogs::Effects::default()),
            Swap(s) => self.apply(Op::Swap(s)),
            Channel(c) => self.apply(Op::Channel(c)),
            Replace => self.open_dialog(dialogs::Replace::default()),
            Extract => self.extract_pages(),
            Settings => self.open_dialog(dialogs::Settings::default()),
            Types => self.open_dialog(dialogs::Types::default()),
            Plugins => self.open_dialog(dialogs::Plugins),
            Capture => self.open_dialog(dialogs::Capture::new(self.conf.capture.clone())),
            Hex => self.open_hex(),
            Status => self.conf.status_bar ^= true,
            Toolbar => self.conf.toolbar ^= true,
            Menu => self.conf.menu_bar ^= true,
            Fit(f) => {
                self.conf.fit = f;
                self.view.fit(f);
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
            Play => {
                self.playing ^= true;
                self.frame_since = Instant::now();
            }
            Minimize => self.ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            Sort(s) => {
                self.conf.sort = s;
                self.resort();
            }
            SortDown => {
                self.conf.sort_descending ^= true;
                self.resort();
            }
            Help => self.open_dialog(dialogs::Help(false)),
            CommandLine => self.open_dialog(dialogs::Help(true)),
            Update => self.look_for_update(),
            About => self.open_dialog(update::About),
        }
    }

    // the commands that take more than a line

    fn open_picker(&mut self) {
        let mut d =
            rfd::FileDialog::new().add_filter(tr("Pictures"), &img::endings()).add_filter(tr("All files"), &["*"]);
        if let Some(f) = self.path().and_then(Path::parent).or(self.conf.recent_folders.first().map(|p| p.as_path())) {
            d = d.set_directory(f);
        }
        match d.pick_files() {
            Some(f) if f.len() == 1 => self.save_changes_then(move |app| app.open(&f[0])),
            Some(f) => self.save_changes_then(move |app| app.set_list(f, 0)),
            None => {}
        }
    }

    /// Forgets the picture shown and loads it again.
    fn reopen_shown(&mut self) {
        if let Some(d) = self.doc.clone() {
            self.forget_loaded(&d.path);
            self.wanted = Some((d.path.clone(), d.page));
        }
    }

    fn refresh_all(&mut self) {
        self.thumbs.refresh();
        if let Some(p) = self.path().map(Path::to_path_buf).filter(|_| !self.files_are_own_list) {
            self.read_folder(&p);
        }
        self.view.changed();
    }

    fn toggle_thumbs(&mut self) {
        if self.in_thumbs {
            self.in_thumbs = false;
            return;
        }
        let now = self.path().map(Path::to_path_buf);
        let dir =
            now.as_deref().and_then(Path::parent).map(Path::to_path_buf).or(self.conf.recent_folders.first().cloned());
        let dir = dir.filter(|d| d.is_dir()).or(sys::root_folders().first().cloned()).unwrap_or_default();
        self.thumbs.open(&dir);
        self.thumbs.wanted = now;
        self.in_thumbs = true;
    }

    fn open_slideshow_dialog(&mut self) {
        let files = if self.in_thumbs { self.thumbs.picked_or_all() } else { self.files.clone() };
        self.open_dialog(dialogs::SlideshowDialog::new(files, self.conf.slideshow.clone()));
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
            let seconds = self.conf.slideshow.seconds.max(0.1);
            self.slideshow = Some(Slideshow {
                next_change: Instant::now() + Duration::from_secs_f32(seconds),
                paused: false,
                exit_at_end: false,
            });
        }
    }

    fn open_batch(&mut self) {
        let files = if self.in_thumbs { self.thumbs.picked_or_all() } else { self.picked() };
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
        if let [p] = &self.picked()[..] {
            self.open_dialog(dialogs::Rename::new(p.clone()));
        }
    }

    fn delete_picked(&mut self) {
        let files = self.picked();
        if self.conf.ask_delete {
            let text = match &files[..] {
                [f] => tf("Move {} to the recycle bin?", &[&f.file_name().unwrap_or_default().to_string_lossy()]),
                l => tf("Move the selected files to the recycle bin? Number: {}", &[&l.len()]),
            };
            self.open_dialog(dialogs::Confirm::new(tr("Delete"), text, move |app| app.delete(files)));
        } else {
            self.delete(files);
        }
    }

    /// Saves over the file shown when its format can be written, otherwise asks for a name.
    fn save_current(&mut self) {
        let p = self.path().map(Path::to_path_buf);
        match p.filter(|p| {
            img::FORMATS.iter().any(|f| f.0 == img::ending(p)) || matches!(img::ending(p).as_str(), "jpeg" | "tiff")
        }) {
            Some(p) => self.save_to(p, self.conf.save_options.clone(), None),
            None => self.run(Command::SaveAs),
        }
    }

    /// Prints the picture, or sets it as the wallpaper when the command is a wall one.
    fn print_or_wallpaper(&mut self, c: Command) {
        let Some(i) = self.image().cloned() else {
            if let Err(e) = sys::set_wallpaper(&RgbaImage::new(1, 1), sys::WallpaperMode::Previous) {
                self.error(e);
            }
            return;
        };
        self.run_in_background(tr("Working …"), move || {
            let r = if let Command::Wall(w) = c { sys::set_wallpaper(&i, w) } else { sys::print(&i) };
            Box::new(move |app| r.unwrap_or_else(|e| app.error(e)))
        });
    }

    fn show_picked_in_folder(&mut self) {
        if let Some(p) = self.picked().first() {
            sys::show_in_folder(p);
        }
    }

    fn select_ratio(&mut self, w: u32, h: u32) {
        if let Some(i) = self.image() {
            // as large as possible, in the middle
            let k = (i.width() as f32 / w as f32).min(i.height() as f32 / h as f32);
            let (sw, sh) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
            self.selection = Some([(i.width() - sw) / 2, (i.height() - sh) / 2, sw, sh]);
        }
    }

    fn copy_selection(&mut self) {
        if let Some(i) = self.image() {
            let i = match self.selection {
                Some([x, y, w, h]) => image::imageops::crop_imm(&**i, x, y, w, h).to_image(),
                None => (**i).clone(),
            };
            let size = [i.width() as usize, i.height() as usize];
            self.ctx.copy_image(egui::ColorImage::from_rgba_unmultiplied(size, &i));
        }
    }

    /// Saves every page of the file, one PNG each, into a folder asked for.
    fn extract_pages(&mut self) {
        if let (Some(d), Some(dir)) = (self.doc.clone(), rfd::FileDialog::new().pick_folder()) {
            let (frames, rotate) = (self.frames.clone(), self.conf.rotate_exif);
            self.run_in_background(tr("Saving …"), move || {
                let name = d.path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let all = if frames.len() > 1 { Ok(frames) } else { cli::load_all_pages((*d).clone(), rotate) };
                let r = all.and_then(|all| {
                    all.into_iter().enumerate().try_for_each(|(i, f)| {
                        img::save(&[f], &dir.join(format!("{name}_{:03}.png", i + 1)), &Default::default(), None)
                    })
                });
                Box::new(move |app| r.unwrap_or_else(|e| app.error(e)))
            });
        }
    }

    fn open_hex(&mut self) {
        if let Some(p) = self.path() {
            self.open_dialog(dialogs::Hex::new(p));
        }
    }

    fn toggle_fullscreen(&mut self) {
        if self.slideshow.is_some() { self.end_show() } else { self.set_fullscreen(!self.fullscreen) }
    }

    fn toggle_show_pause(&mut self) {
        if let Some(s) = &mut self.slideshow {
            s.paused ^= true;
        }
    }

    fn resort(&mut self) {
        let now = self.files.get(self.position).cloned();
        sort(&mut self.files, self.conf.sort, self.conf.sort_descending);
        self.position = now.and_then(|n| self.files.iter().position(|p| *p == n)).unwrap_or(0);
        self.thumbs.refresh();
    }

    fn keys(&mut self) {
        let typing = self.ctx.egui_wants_keyboard_input();
        if self.dialog.is_some() || self.message.is_some() || typing {
            return;
        }
        let events = self.ctx.input(|i| i.events.clone());
        for e in events {
            match e {
                egui::Event::Copy => self.run(Command::Copy),
                egui::Event::Cut => self.run(Command::Cut),
                egui::Event::PasteImage(i) => self.paste_image(&i),
                egui::Event::Paste(t) => self.paste_text(&t),
                egui::Event::Key { key, pressed: true, modifiers: m, .. } => self.key_press(key, m),
                _ => {}
            }
        }
    }

    /// A picture that was copied in another program.
    fn paste_image(&mut self, i: &egui::ColorImage) {
        let px: Vec<u8> = i.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
        if let Some(i) = RgbaImage::from_raw(i.resolution()[0] as u32, i.resolution()[1] as u32, px) {
            self.save_changes_then(move |app| app.show_unsaved_picture(i, "clipboard"));
        }
    }

    /// Text that was pasted: a file name, when it names a file.
    fn paste_text(&mut self, t: &str) {
        // copied files come as their names
        let p = PathBuf::from(t.trim().trim_matches('"').trim_start_matches("file://"));
        if p.is_file() {
            self.save_changes_then(move |app| app.open(&p));
        }
    }

    /// A key that no text field takes: Escape, or the command the key stands for.
    fn key_press(&mut self, key: Key, m: egui::Modifiers) {
        if key == Key::Escape {
            self.escape();
        } else if (!self.in_thumbs || !self.thumbs.key(key, m))
            && let Some(c) = ui::command(key, m, self.slideshow.is_some())
        {
            self.run(c);
        }
    }

    fn escape(&mut self) {
        if self.slideshow.is_some() {
            let exit = self.slideshow.as_ref().is_some_and(|s| s.exit_at_end);
            self.end_show();
            self.closing |= exit;
        } else if self.fullscreen {
            self.set_fullscreen(false);
        } else if self.selection.is_some() {
            self.selection = None;
        } else if self.in_thumbs && self.doc.is_some() {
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
        let t = match (&self.title, &self.doc) {
            (Some(t), _) => t.clone(),
            (_, Some(d)) if !self.in_thumbs => {
                let star = if self.dirty { "*" } else { "" };
                format!("{}{star} – {}", d.path.file_name().unwrap_or_default().to_string_lossy(), sys::NAME)
            }
            _ if self.in_thumbs => format!("{} – {}", self.thumbs.folder.display(), sys::NAME),
            _ => sys::NAME.to_string(),
        };
        if t != self.last_title {
            self.ctx.send_viewport_cmd(ViewportCommand::Title(t.clone()));
            self.last_title = t;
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

    pub fn failed(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// After 120 frames the window's picture goes to a file.
    fn screenshot_step(&mut self) {
        let Some(to) = self.screenshot.clone() else { return };
        self.frames_drawn += 1;
        self.ctx.request_repaint();
        if self.frames_drawn == 120 {
            let ctx = self.ctx.clone();
            let save = move |i: Arc<egui::ColorImage>| {
                let px: Vec<u8> = i.pixels().iter().flat_map(|c| c.to_array()).collect();
                let done = image::save_buffer(
                    &to,
                    &px,
                    i.resolution()[0] as u32,
                    i.resolution()[1] as u32,
                    image::ColorType::Rgba8,
                );
                if let Err(e) = done {
                    eprintln!("{}: {e}", to.display());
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
        if self.ctx.input(|i| i.viewport().close_requested())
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
        let Some(j) = &self.job else { return };
        if let Ok(then) = j.rx.try_recv() {
            self.job = None;
            then(self);
        }
    }

    fn dropped(&mut self) {
        let files: Vec<PathBuf> =
            self.ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if files.is_empty() || self.dialog.as_mut().is_some_and(|d| d.drop_files(&files)) {
            return;
        }
        self.save_changes_then(move |app| if files.len() == 1 { app.open(&files[0]) } else { app.set_list(files, 0) });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        self.step_and_draw(ui);
    }

    fn on_exit(&mut self) {
        if self.screenshot.is_some() {
            return;
        }
        if let Some(j) = &self.job
            && let Some((p, _)) = &j.progress
        {
            p.stop.store(true, Relaxed);
        }
        self.conf.store();
    }
}

impl App {
    /// One frame: what happened, then the window.
    pub fn step_and_draw(&mut self, ui: &mut egui::Ui) {
        self.finish_job();
        self.load_step();
        self.keys();
        self.dropped();
        self.show_step();
        self.animate();
        self.update_step();
        self.draw(ui);
        self.window_title();
        self.close_request();
        self.screenshot_step();
        let place = self.ctx.input(|i| {
            let v = i.viewport();
            (v.outer_rect, v.inner_rect, v.maximized.unwrap_or(false), v.minimized.unwrap_or(false))
        });
        if let ((Some(o), Some(i), max, false), false) = (place, self.fullscreen) {
            self.conf.maximized = max;
            if !max {
                let size = vec2(i.width(), i.height());
                self.conf.window_rect = Some([o.left(), o.top(), size.x, size.y]);
            }
        }
    }
}

#[cfg(test)]
mod tests;
