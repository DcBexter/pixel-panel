//! Video and sound. The system plays them: Media Foundation in Windows, libmpv in Linux. In Windows libmpv can be
//! loaded for what the system cannot play. This gets the pictures of a
//! video in the size they are shown in and puts them on the canvas.
use crate::lang::{mark, tf, tr};
use crate::ui::with_spoken_name;
use crate::{App, Command};
use eframe::egui::{self, Align, Color32, ColorImage, FontId, Layout, Rect, Sense, Slider, Vec2, pos2, vec2};
use rust_bausteine::look::{button, icon, icon_button, main_button, slider, step};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

const VIDEO: &[&str] =
    &["mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "asf", "mpg", "mpeg", "mts", "m2ts", "3gp", "3g2"];
const SOUND: &[&str] = &["mp3", "m4a", "aac", "wav", "flac", "ogg", "oga", "opus", "wma"];

pub fn endings() -> impl Iterator<Item = &'static str> {
    VIDEO.iter().chain(SOUND).copied()
}

pub fn is_media(path: &Path) -> bool {
    let end = crate::img::ending(path);
    endings().any(|known| known == end)
}

/// The sign for a file of which there is no small picture.
pub fn sign(path: &Path) -> &'static str {
    if SOUND.contains(&crate::img::ending(path).as_str()) { icon::MUSIC_NOTES } else { icon::FILM_STRIP }
}

/// What to install when the system cannot play anything.
const NEEDED: &str = if cfg!(windows) { "Media Feature Pack" } else { "libmpv2 / mpv-libs" };

/// Something that Windows lacks, and the page on which one gets it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Extension {
    name: &'static str,
    pub address: &'static str,
    pub button: &'static str,
}

const fn in_store(name: &'static str, address: &'static str) -> Extension {
    Extension { name, address, button: mark("Open the Microsoft Store") }
}

const HEVC: Extension = in_store("HEVC (H.265)", "ms-windows-store://pdp/?ProductId=9NMZLZ57R3T7");
const AV1: Extension = in_store("AV1", "ms-windows-store://pdp/?ProductId=9MVZQVXJBQ9V");
const VP9: Extension = in_store("VP9", "ms-windows-store://pdp/?ProductId=9N4D0MSMP0PT");
const MPEG2: Extension = in_store("MPEG-2", "ms-windows-store://pdp/?ProductId=9N95Q1ZZPMH4");
const OGG: Extension = in_store("Ogg", "ms-windows-store://pdp/?ProductId=9N5TDP8VCMHS");
/// The N editions of Windows come without everything for video and sound.
const FEATURES: Extension =
    Extension { name: NEEDED, address: "ms-settings:optionalfeatures", button: mark("Open the settings of Windows") };

/// The extension for the kind of picture or sound in a file. Asked only after Windows could not play it.
fn extension_for(path: &Path) -> Option<Extension> {
    // ponytail: the list of tracks is at the start or in the last 8 MB; follow the boxes of the MP4 if it is not
    let read = || -> std::io::Result<Vec<u8>> {
        let (mut file, mut data) = (std::fs::File::open(path)?, Vec::new());
        let length = file.metadata()?.len();
        (&mut file).take(1 << 20).read_to_end(&mut data)?;
        file.seek(SeekFrom::Start(length.saturating_sub(8 << 20).max(data.len() as u64)))?;
        file.read_to_end(&mut data)?;
        Ok(data)
    };
    let data = read().ok()?;
    let has = |text: &[u8]| data.windows(text.len()).any(|part| part == text);
    // MP4 and MOV: "stsd", version, count and size of the entry with 4 bytes each, then the kind
    let kinds: Vec<&[u8]> = data.windows(20).filter(|part| part.starts_with(b"stsd")).map(|part| &part[16..]).collect();
    let is = |names: &[&[u8]]| names.iter().any(|name| kinds.contains(name));
    if is(&[b"hvc1", b"hev1", b"dvh1", b"dvhe"]) || has(b"V_MPEGH/ISO/HEVC") {
        Some(HEVC)
    } else if is(&[b"av01"]) || has(b"V_AV1") {
        Some(AV1)
    } else if is(&[b"vp09", b"vp08"]) || has(b"V_VP9") || has(b"V_VP8") {
        Some(VP9)
    } else if has(b"V_MPEG2") || matches!(crate::img::ending(path).as_str(), "mpg" | "mpeg") {
        Some(MPEG2)
    } else {
        data.starts_with(b"OggS").then_some(OGG)
    }
}

/// Something that plays a file.
trait Engine {
    fn error(&self) -> Option<String>;
    fn size(&self) -> Option<(u32, u32)>;
    /// The picture that is due now as RGBA; None while the one before is still right.
    fn frame(&self, size: [usize; 2], always: bool) -> Option<Vec<u8>>;
    fn position(&self) -> f64;
    /// 0 as long as it is not known.
    fn duration(&self) -> f64;
    fn seek(&self, seconds: f64);
    fn paused(&self) -> bool;
    fn pause(&self, on: bool);
    fn ended(&self) -> bool;
    fn set_volume(&self, volume: f32);
}

type Open = fn(&Path) -> Result<Box<dyn Engine>, Option<String>>;

/// One after the other, until one can play the file.
const ENGINES: &[Open] = &[
    #[cfg(windows)]
    system::open,
    mpv::open,
];

/// A file that is playing.
pub struct Player {
    pub path: PathBuf,
    /// the size of the file
    pub bytes: u64,
    engine: Box<dyn Engine>,
    /// the place in `ENGINES` of the one to try when this cannot play the file
    next: usize,
    texture: Option<egui::TextureHandle>,
}

impl Player {
    /// An error without a text means that the system lacks the parts for it.
    fn open(path: &Path, volume: f32, first: usize) -> Result<Self, Option<String>> {
        let mut told = None;
        for (index, open) in ENGINES.iter().enumerate().skip(first) {
            match open(path) {
                Ok(engine) => {
                    engine.set_volume(volume);
                    let bytes = std::fs::metadata(path).map_or(0, |metadata| metadata.len());
                    return Ok(Self { path: path.to_path_buf(), bytes, engine, next: index + 1, texture: None });
                }
                Err(error) => told = told.or(error),
            }
        }
        Err(told)
    }

    pub fn ended(&self) -> bool {
        self.engine.ended()
    }

    pub fn pause(&self, on: bool) {
        self.engine.pause(on);
    }

    pub fn toggle(&self) {
        if self.ended() {
            self.engine.seek(0.0);
            self.engine.pause(false);
        } else {
            self.engine.pause(!self.engine.paused());
        }
    }

    /// Takes the picture that is due, in the size of the place it is shown in.
    fn take_frame(&mut self, ctx: &egui::Context, room: Vec2) {
        let Some(size) = self.engine.size().filter(|size| size.0 > 0 && size.1 > 0) else { return };
        let size = vec2(size.0 as f32, size.1 as f32);
        // the card enlarges a small video better than the processor
        let scale = (room.x / size.x).min(room.y / size.y).min(1.0);
        let shown = [(size.x * scale).round().max(2.0) as usize, (size.y * scale).round().max(2.0) as usize];
        let resized = self.texture.as_ref().is_none_or(|texture| texture.resolution() != shown);
        let Some(pixels) = self.engine.frame(shown, resized) else { return };
        let picture = ColorImage::from_rgba_premultiplied(shown, &pixels);
        match &mut self.texture {
            Some(texture) => texture.set(picture, egui::TextureOptions::LINEAR),
            None => self.texture = Some(ctx.load_texture("video", picture, egui::TextureOptions::LINEAR)),
        }
    }
}

/// "1:05" or "1:02:05"
fn time_text(seconds: f64) -> String {
    let seconds = if seconds.is_finite() { seconds.max(0.0) as u64 } else { 0 };
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{rest:02}") } else { format!("{minutes}:{rest:02}") }
}

impl App {
    pub fn show_media(&mut self, path: &Path) {
        self.reset();
        self.error = None;
        match Player::open(path, self.conf.volume, 0) {
            Ok(player) => {
                self.player = Some(player);
                if self.screenshot.is_none() {
                    self.conf.remember(path);
                }
            }
            Err(Some(error)) => self.error = Some((path.to_path_buf(), error)),
            Err(None) => {
                self.error = Some((path.to_path_buf(), crate::scan::missing(NEEDED)));
                self.extension = cfg!(windows).then_some(FEATURES);
                self.unplayable = cfg!(windows);
            }
        }
    }

    /// Lets go of the file when it is one of these, because an open one cannot be moved or deleted in Windows.
    pub fn release(&mut self, files: &[PathBuf]) {
        if self.player.as_ref().is_some_and(|player| files.contains(&player.path)) {
            self.released = self.player.take().map(|player| player.path);
        }
    }

    /// Plays on after `release` when the file or one after it is still there.
    pub fn show_again(&mut self) {
        if self.released.take().is_some() && self.wanted.is_none() && !self.files.is_empty() {
            self.go_to(self.position);
        }
    }

    /// Looks after the player in each frame.
    pub fn media_step(&mut self) {
        let back = || self.ctx.input(|input| input.events.contains(&egui::Event::WindowFocused(true)));
        if self.extension.is_some() && self.wanted.is_none() && back() {
            // perhaps from the Store, with the extension
            self.go_to(self.position);
        }
        let Some(player) = &self.player else { return };
        if let Some(mut error) = player.engine.error() {
            let (path, last) = (player.path.clone(), player.next == ENGINES.len());
            match Player::open(&path, self.conf.volume, player.next) {
                Ok(player) => {
                    self.player = Some(player);
                    self.ctx.request_repaint();
                    return;
                }
                Err(Some(other)) => error = other,
                Err(None) => {}
            }
            // the last one plays nearly everything, so then something is wrong with the file
            self.unplayable = !last;
            self.extension = extension_for(&path).filter(|_| !last);
            if let Some(extension) = self.extension {
                error = tf("Windows needs an extension from the Microsoft Store for this file: {}", &[&extension.name]);
            }
            self.error = Some((path, error));
            self.player = None;
        } else if self.in_thumbs {
            player.pause(true);
        } else {
            // now and then in a pause too: the picture of a new position comes late
            let still = player.engine.paused() || player.ended();
            self.ctx.request_repaint_after(Duration::from_millis(if still { 200 } else { 10 }));
        }
    }

    /// Loads the free library and plays the file with it.
    fn get_free_player(&mut self) {
        self.run_in_background(tr("Downloading libmpv …"), || {
            let done = free::install();
            Box::new(|app| match done {
                Ok(()) => app.go_to(app.position),
                Err(error) => app.error(error),
            })
        });
    }

    /// The ways out when a file cannot be played, below the message; `color` is that of the text.
    pub fn media_offers(&mut self, ui: &mut egui::Ui, top: egui::Pos2, color: Color32) {
        if !self.unplayable {
            return;
        }
        let place = |row: f32| Rect::from_center_size(top + vec2(0.0, 40.0 + row * 36.0), vec2(280.0, 28.0));
        let text = tr("The free libmpv of the mpv project plays nearly every file.");
        // a widget and not only painted, so that it is read out too
        let galley = ui.painter().layout_no_wrap(text.into(), FontId::proportional(15.0), color);
        let line = Rect::from_center_size(top + vec2(0.0, 6.0), galley.size());
        ui.put(line, egui::Label::new(galley).selectable(false));
        let mut at = |row: f32, add: fn(&mut egui::Ui, &str) -> egui::Response, text: &str| {
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(place(row)).layout(Layout::top_down_justified(Align::Center)),
                |ui| add(ui, text),
            )
            .inner
            .clicked()
        };
        if at(0.0, main_button, tr("Download for free (53 MB)")) {
            self.get_free_player();
        }
        if let Some(extension) = self.extension
            && at(1.0, button, tr(extension.button))
            && let Err(error) = open::that_detached(extension.address)
        {
            self.error(error.to_string());
        }
    }

    /// The video, or the name of the sound file, in place of the picture; `color` is that of the text.
    pub fn media_canvas(&mut self, ui: &mut egui::Ui, area: Rect, color: Color32) {
        // no stop for Tab, like the picture
        let response = ui.allocate_rect(area, Sense::CLICK);
        let Some(player) = &mut self.player else { return };
        let name = crate::ui::file_name(&player.path);
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, &name));
        player.take_frame(&self.ctx, area.size() * ui.pixels_per_point());
        if let Some(texture) = &player.texture {
            let size = texture.resolution_vec2();
            let size = size * (area.width() / size.x).min(area.height() / size.y);
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(texture.id(), Rect::from_center_size(area.center(), size), whole, Color32::WHITE);
        } else {
            let (center, middle) = (area.center(), egui::Align2::CENTER_CENTER);
            ui.painter().text(center - vec2(0.0, 24.0), middle, sign(&player.path), FontId::proportional(72.0), color);
            ui.painter().text(center + vec2(0.0, 44.0), middle, name, FontId::proportional(15.0), color);
        }
        if response.clicked() {
            // the second click of two takes back what the first one did
            self.run(Command::Play);
        }
        if let Some(command) = self.double_click(&response) {
            self.run(command);
        }
        self.media_wheel(ui, &response);
        // over the video, so that this does not jump when the bar goes away with the pointer
        if self.fullscreen && self.pointer_moved.elapsed() < Duration::from_secs(2) {
            let bar = Rect::from_min_max(pos2(area.left(), area.bottom() - 40.0), area.max);
            ui.painter().rect_filled(bar, 0.0, ui.visuals().panel_fill);
            ui.scope_builder(egui::UiBuilder::new().max_rect(bar.shrink(6.0)), |ui| self.media_bar(ui));
        }
    }

    /// The bar with the button, the position and the volume.
    pub fn media_bar(&mut self, ui: &mut egui::Ui) {
        let Some(player) = &self.player else { return };
        let (engine, still) = (&player.engine, player.engine.paused() || player.ended());
        let (now, length) = (engine.position(), engine.duration());
        ui.horizontal(|ui| {
            let (sign, name) = if still { (icon::PLAY, mark("Play")) } else { (icon::PAUSE, mark("Pause")) };
            if icon_button(ui, sign, tr(name)).clicked() {
                player.toggle();
            }
            ui.label(format!("{} / {}", time_text(now), time_text(length)));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().slider_width = 90.0;
                let volume = slider(ui, Slider::new(&mut self.conf.volume, 0.0..=1.0).show_value(false));
                if with_spoken_name(volume, tr("Volume")).on_hover_text(tr("Volume")).changed() {
                    engine.set_volume(self.conf.volume);
                }
                ui.label(icon::SPEAKER_HIGH);
                ui.spacing_mut().slider_width = (ui.available_width() - step::L).max(40.0);
                let mut target = now;
                let place = Slider::new(&mut target, 0.0..=length.max(0.1)).show_value(false);
                let place = ui.add_enabled_ui(length > 0.0, |ui| slider(ui, place)).inner;
                if with_spoken_name(place, tr("Position")).changed() {
                    engine.seek(target);
                }
            });
        });
    }
}

#[cfg(windows)]
mod system {
    use super::{Path, tr};
    use std::sync::OnceLock;
    use windows::Win32::Foundation::{RECT, S_OK};
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICBitmapCacheOnDemand,
    };
    use windows::Win32::Media::MediaFoundation::{
        CLSID_MFMediaEngineClassFactory, IMFAttributes, IMFMediaEngine, IMFMediaEngineClassFactory,
        IMFMediaEngineNotify, IMFMediaEngineNotify_Impl, MF_MEDIA_ENGINE_CALLBACK, MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT,
        MF_VERSION,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoIncrementMTAUsage};
    use windows::core::{BSTR, HRESULT, Interface, Result as WinResult, implement};

    type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
    type CreateAttributes = unsafe extern "system" fn(*mut Option<IMFAttributes>, u32) -> HRESULT;

    /// Loaded when it is needed: the N editions of Windows do not have it, and the program has to start there too.
    fn library() -> Option<&'static libloading::Library> {
        static LIBRARY: OnceLock<Option<libloading::Library>> = OnceLock::new();
        let load = || {
            // SAFETY: a library of the system, with functions as its documentation describes them
            unsafe {
                // COM is there for tests too, where no window has started it
                let _ = CoIncrementMTAUsage();
                let library = libloading::Library::new(crate::sys::system_folder().join("mfplat.dll")).ok()?;
                (library.get::<Startup>(b"MFStartup").ok()?(MF_VERSION, 0) == S_OK).then_some(library)
            }
        };
        LIBRARY.get_or_init(load).as_ref()
    }

    /// The engine wants somebody to tell what happens; here it is asked in each frame instead.
    #[implement(IMFMediaEngineNotify)]
    struct Nobody;

    impl IMFMediaEngineNotify_Impl for Nobody_Impl {
        fn EventNotify(&self, _: u32, _: usize, _: u32) -> WinResult<()> {
            Ok(())
        }
    }

    // ponytail: without a D3D device the processor decodes; give the engine one if 4K stutters
    pub struct Engine {
        engine: IMFMediaEngine,
        images: IWICImagingFactory,
    }

    pub fn open(path: &Path) -> Result<Box<dyn super::Engine>, Option<String>> {
        Ok(Box::new(Engine::new(path)?))
    }

    impl Engine {
        /// An error without a text means that the system lacks the parts for it.
        fn new(path: &Path) -> Result<Self, Option<String>> {
            let library = library().ok_or(None)?;
            // SAFETY: the interfaces are used as the documentation says, all on the thread of the window
            let make = || unsafe {
                let mut attributes = None;
                library.get::<CreateAttributes>(b"MFCreateAttributes").map_err(|_| windows::core::Error::empty())?(
                    &mut attributes,
                    2,
                )
                .ok()?;
                let attributes: IMFAttributes = attributes.ok_or_else(windows::core::Error::empty)?;
                let notify: IMFMediaEngineNotify = Nobody.into();
                attributes.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
                // DXGI_FORMAT_B8G8R8A8_UNORM
                attributes.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, 87)?;
                let factory: IMFMediaEngineClassFactory =
                    CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
                let images = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
                let player = Self { engine: factory.CreateInstance(0, &attributes)?, images };
                player.engine.SetSource(&BSTR::from(path.display().to_string()))?;
                player.engine.Play()?;
                WinResult::Ok(player)
            };
            make().map_err(|error| Some(error.message()))
        }
    }

    impl super::Engine for Engine {
        fn error(&self) -> Option<String> {
            // SAFETY: the engine lives as long as `self`; what it gives counts its own references
            let error = unsafe { self.engine.GetError() }.ok()?;
            // SAFETY: `error` was just given to us and stays until the end of this function
            let why = unsafe { error.GetExtendedErrorCode() }.err().map_or(String::new(), |error| error.message());
            Some(format!("{}\n{why}", tr("Windows cannot play this file.")).trim().to_string())
        }

        fn size(&self) -> Option<(u32, u32)> {
            let (mut width, mut height) = (0, 0);
            // SAFETY: both numbers are there during the call
            unsafe { self.engine.GetNativeVideoSize(Some(&mut width), Some(&mut height)) }.ok()?;
            Some((width, height))
        }

        /// The picture that is due now as RGBA; None while the one before is still right.
        fn frame(&self, [width, height]: [usize; 2], always: bool) -> Option<Vec<u8>> {
            // SAFETY: the time is written before it returns, and the buffer has the size that the call is told
            unsafe {
                let mut time = 0;
                // S_FALSE means that nothing is new, so only the plain answer will do
                let new = (self.engine.vtable().OnVideoStreamTick)(self.engine.as_raw(), &mut time) == S_OK;
                if !new && !always {
                    return None;
                }
                let (format, target) = (&GUID_WICPixelFormat32bppBGRA, WICBitmapCacheOnDemand);
                let bitmap = self.images.CreateBitmap(width as u32, height as u32, format, target).ok()?;
                let all = RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 };
                self.engine.TransferVideoFrame(&bitmap, None, &all, None).ok()?;
                let mut pixels = vec![0; width * height * 4];
                bitmap.CopyPixels(std::ptr::null(), width as u32 * 4, &mut pixels).ok()?;
                for pixel in pixels.as_chunks_mut::<4>().0 {
                    *pixel = [pixel[2], pixel[1], pixel[0], 255];
                }
                Some(pixels)
            }
        }

        fn position(&self) -> f64 {
            // SAFETY: the engine lives as long as `self` and answers with a plain number
            unsafe { self.engine.GetCurrentTime() }
        }

        /// 0 as long as it is not known.
        fn duration(&self) -> f64 {
            // SAFETY: as for the position; before the length is known it is not a number, which is sorted out here
            Some(unsafe { self.engine.GetDuration() }).filter(|length| length.is_finite()).unwrap_or(0.0)
        }

        fn seek(&self, seconds: f64) {
            // SAFETY: a plain number, and a place outside the file is an error and nothing worse
            let _ = unsafe { self.engine.SetCurrentTime(seconds) };
        }

        fn paused(&self) -> bool {
            // SAFETY: the engine lives as long as `self` and answers with a plain value
            unsafe { self.engine.IsPaused() }.as_bool()
        }

        fn pause(&self, on: bool) {
            // SAFETY: the engine lives as long as `self`; both calls take nothing
            let _ = unsafe { if on { self.engine.Pause() } else { self.engine.Play() } };
        }

        fn ended(&self) -> bool {
            // SAFETY: the engine lives as long as `self` and answers with a plain value
            unsafe { self.engine.IsEnded() }.as_bool()
        }

        fn set_volume(&self, volume: f32) {
            // SAFETY: a plain number, and in the range from 0 to 1 that the engine takes
            let _ = unsafe { self.engine.SetVolume(volume.clamp(0.0, 1.0) as f64) };
        }
    }

    impl Drop for Engine {
        fn drop(&mut self) {
            // SAFETY: the last call; what is still on its way finds the engine shut down, and COM frees it after that
            let _ = unsafe { self.engine.Shutdown() };
        }
    }
}

/// The free library that plays what Windows cannot. It is loaded only when the person asks for it.
mod free {
    use super::{Path, PathBuf, tr};

    const ADDRESS: &str =
        "https://github.com/mpv-player/mpv/releases/download/v0.42.0/libmpv-v0.42.0-x86_64-w64-mingw32-lgpl.zip";
    const CHECKSUM: &str = "sha256:8e5f77430efc53ef175804ba6618527e3af0448a0dcabf04d3cc72659d1a6fce";

    pub fn folder() -> PathBuf {
        crate::conf::settings_dir().join("libmpv-0.42.0")
    }

    pub fn install() -> Result<(), String> {
        let data = rust_bausteine::update::download(&crate::update::PROGRAM, ADDRESS, 15)?;
        if !rust_bausteine::update::checksum_matches(&data, CHECKSUM) {
            return Err(tr("The file loaded is damaged. Nothing was changed.").into());
        }
        unpack(&data, &folder()).map_err(|error| error.to_string())
    }

    /// In a folder beside it first, so that half a library is never taken for a whole one.
    fn unpack(data: &[u8], to: &Path) -> std::io::Result<()> {
        let above = to.parent().unwrap_or(to);
        std::fs::create_dir_all(above)?;
        let new = tempfile::tempdir_in(above)?;
        let archive = new.path().join("libmpv.zip");
        std::fs::write(&archive, data)?;
        // part of Windows since 10
        let mut tar = std::process::Command::new(crate::sys::system_folder().join("tar.exe"));
        tar.arg("-xf").arg(&archive).arg("-C").arg(new.path()).args(["libmpv-2.dll", "LICENSE.LGPL"]);
        // no black window
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut tar, 0x0800_0000);
        let output = tar.output()?;
        if !output.status.success() {
            return Err(std::io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_string()));
        }
        std::fs::remove_file(archive)?;
        let _ = std::fs::remove_dir_all(to);
        std::fs::rename(new.path(), to)
    }
}

mod mpv {
    use super::{Path, PathBuf};
    use std::cell::RefCell;
    use std::ffi::{CStr, CString, c_char, c_int, c_void};
    use std::ptr::{null, null_mut};
    use std::sync::OnceLock;

    /// The functions of libmpv that are used, see mpv/client.h and mpv/render.h.
    struct Mpv {
        create: unsafe extern "C" fn() -> *mut c_void,
        set_option: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
        initialize: unsafe extern "C" fn(*mut c_void) -> c_int,
        command: unsafe extern "C" fn(*mut c_void, *const *const c_char) -> c_int,
        get: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char,
        set: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> c_int,
        free: unsafe extern "C" fn(*mut c_void),
        wait_event: unsafe extern "C" fn(*mut c_void, f64) -> *const Event,
        error_string: unsafe extern "C" fn(c_int) -> *const c_char,
        destroy: unsafe extern "C" fn(*mut c_void),
        render_create: unsafe extern "C" fn(*mut *mut c_void, *mut c_void, *const Param) -> c_int,
        render_update: unsafe extern "C" fn(*mut c_void) -> u64,
        render: unsafe extern "C" fn(*mut c_void, *const Param) -> c_int,
        render_free: unsafe extern "C" fn(*mut c_void),
        _library: libloading::Library,
    }

    #[repr(C)]
    struct Param {
        kind: c_int,
        data: *const c_void,
    }

    #[repr(C)]
    struct Event {
        id: c_int,
        error: c_int,
        reply: u64,
        data: *const EndFile,
    }

    #[repr(C)]
    struct EndFile {
        reason: c_int,
        error: c_int,
    }

    /// The library, once it is there; it can come while the program runs.
    fn mpv() -> Option<&'static Mpv> {
        static MPV: OnceLock<Mpv> = OnceLock::new();
        if let Some(mpv) = MPV.get() {
            return Some(mpv);
        }
        let mpv = load()?;
        Some(MPV.get_or_init(|| mpv))
    }

    fn load() -> Option<Mpv> {
        let names = if cfg!(windows) {
            [super::free::folder().join("libmpv-2.dll")].to_vec()
        } else {
            ["libmpv.so.2", "libmpv.so.1"].map(PathBuf::from).to_vec()
        };
        names.iter().find_map(|name| {
            // SAFETY: the names and types are those of the header files
            unsafe {
                let library = libloading::Library::new(name).ok()?;
                Some(Mpv {
                    create: *library.get(b"mpv_create").ok()?,
                    set_option: *library.get(b"mpv_set_option_string").ok()?,
                    initialize: *library.get(b"mpv_initialize").ok()?,
                    command: *library.get(b"mpv_command").ok()?,
                    get: *library.get(b"mpv_get_property_string").ok()?,
                    set: *library.get(b"mpv_set_property_string").ok()?,
                    free: *library.get(b"mpv_free").ok()?,
                    wait_event: *library.get(b"mpv_wait_event").ok()?,
                    error_string: *library.get(b"mpv_error_string").ok()?,
                    destroy: *library.get(b"mpv_terminate_destroy").ok()?,
                    render_create: *library.get(b"mpv_render_context_create").ok()?,
                    render_update: *library.get(b"mpv_render_context_update").ok()?,
                    render: *library.get(b"mpv_render_context_render").ok()?,
                    render_free: *library.get(b"mpv_render_context_free").ok()?,
                    _library: library,
                })
            }
        })
    }

    pub fn open(path: &Path) -> Result<Box<dyn super::Engine>, Option<String>> {
        Ok(Box::new(Engine::new(path)?))
    }

    pub struct Engine {
        mpv: &'static Mpv,
        handle: *mut c_void,
        renderer: *mut c_void,
        error: RefCell<Option<String>>,
    }

    impl Engine {
        /// An error without a text means that the system lacks the parts for it.
        fn new(path: &Path) -> Result<Self, Option<String>> {
            let mpv = mpv().ok_or(None)?;
            // SAFETY: all texts end with 0 and live during the calls; what is made here is given back in `drop`
            unsafe {
                let handle = (mpv.create)();
                if handle.is_null() {
                    return Err(Some("mpv_create".into()));
                }
                let mut player = Self { mpv, handle, renderer: null_mut(), error: RefCell::default() };
                for (name, value) in [
                    (c"vo", c"libmpv"),
                    (c"keep-open", c"yes"),
                    // the picture on the cover of an album is no video
                    (c"audio-display", c"no"),
                    // without a sound card the video still runs
                    (c"audio-fallback-to-null", c"yes"),
                    (c"ytdl", c"no"),
                    // it stops the program when it has to turn a picture in the memory, so that is done here
                    (c"video-rotate", c"no"),
                ] {
                    (mpv.set_option)(handle, name.as_ptr(), value.as_ptr());
                }
                // a library that lacks one of these must not play: files could go online by themselves
                for (name, value) in [
                    // a list or a film of parts under the name of a video would open web addresses
                    (c"access-references", c"no"),
                    // and the description of a broadcast (SDP) a connection of its own, past the option above
                    (c"demuxer-lavf-o", c"protocol_whitelist=file"),
                ] {
                    player.check((mpv.set_option)(handle, name.as_ptr(), value.as_ptr()))?;
                }
                player.check((mpv.initialize)(handle))?;
                // MPV_RENDER_PARAM_API_TYPE: into the memory
                let how = [Param { kind: 1, data: c"sw".as_ptr().cast() }, Param { kind: 0, data: null() }];
                let made = (mpv.render_create)(&mut player.renderer, handle, how.as_ptr());
                player.check(made)?;
                let file =
                    CString::new(path.as_os_str().as_encoded_bytes()).map_err(|error| Some(error.to_string()))?;
                let command = [c"loadfile".as_ptr(), file.as_ptr(), null()];
                player.check((mpv.command)(handle, command.as_ptr()))?;
                Ok(player)
            }
        }

        fn text(&self, code: c_int) -> String {
            // SAFETY: the texts of the library never change
            unsafe { CStr::from_ptr((self.mpv.error_string)(code)) }.to_string_lossy().into_owned()
        }

        fn check(&self, code: c_int) -> Result<(), Option<String>> {
            if code < 0 { Err(Some(format!("mpv: {}", self.text(code)))) } else { Ok(()) }
        }

        fn get(&self, name: &CStr) -> Option<String> {
            // SAFETY: the text is copied before it is given back
            unsafe {
                let value = (self.mpv.get)(self.handle, name.as_ptr());
                if value.is_null() {
                    return None;
                }
                let text = CStr::from_ptr(value).to_string_lossy().into_owned();
                (self.mpv.free)(value.cast());
                Some(text)
            }
        }

        fn number(&self, name: &CStr) -> f64 {
            self.get(name).and_then(|text| text.parse().ok()).unwrap_or(0.0)
        }

        fn set(&self, name: &CStr, value: &str) {
            if let Ok(value) = CString::new(value) {
                // SAFETY: both texts live during the call
                unsafe { (self.mpv.set)(self.handle, name.as_ptr(), value.as_ptr()) };
            }
        }

        /// How far to the right a telephone wants its video turned, in degrees.
        fn turned(&self) -> u32 {
            self.number(c"current-tracks/video/demux-rotation") as u32
        }
    }

    impl super::Engine for Engine {
        fn error(&self) -> Option<String> {
            const NOTHING: c_int = 0;
            const END_FILE: c_int = 7;
            const BECAUSE_OF_ERROR: c_int = 4;
            loop {
                // SAFETY: an event is valid until the next call
                let event = unsafe { &*(self.mpv.wait_event)(self.handle, 0.0) };
                match event.id {
                    NOTHING => break,
                    END_FILE if !event.data.is_null() => {
                        // SAFETY: not null, with this event it is an `EndFile`, and it is read before the next call
                        let end = unsafe { &*event.data };
                        if end.reason == BECAUSE_OF_ERROR {
                            *self.error.borrow_mut() = Some(format!("mpv: {}", self.text(end.error)));
                        }
                    }
                    _ => {}
                }
            }
            self.error.borrow().clone()
        }

        fn size(&self) -> Option<(u32, u32)> {
            let size = |name| Some(self.number(name) as u32).filter(|&side| side > 0);
            let (width, height) = (size(c"dwidth")?, size(c"dheight")?);
            Some(if self.turned() % 180 == 90 { (height, width) } else { (width, height) })
        }

        /// The picture that is due now as RGBA; None while the one before is still right.
        fn frame(&self, [width, height]: [usize; 2], always: bool) -> Option<Vec<u8>> {
            const NEW_FRAME: u64 = 1;
            let turned = self.turned();
            let (width, height) = if turned % 180 == 90 { (height, width) } else { (width, height) };
            // SAFETY: the buffer has the size that the call is told
            unsafe {
                if (self.mpv.render_update)(self.renderer) & NEW_FRAME == 0 && !always {
                    return None;
                }
                let (size, stride) = ([width as c_int, height as c_int], width * 4);
                let mut pixels = vec![0_u8; stride * height];
                let params = [
                    Param { kind: 17, data: size.as_ptr().cast() },
                    Param { kind: 18, data: c"rgb0".as_ptr().cast() },
                    Param { kind: 19, data: (&raw const stride).cast() },
                    Param { kind: 20, data: pixels.as_mut_ptr().cast() },
                    Param { kind: 0, data: null() },
                ];
                if (self.mpv.render)(self.renderer, params.as_ptr()) < 0 {
                    return None;
                }
                pixels.iter_mut().skip(3).step_by(4).for_each(|alpha| *alpha = 255);
                let mut picture = image::RgbaImage::from_raw(width as u32, height as u32, pixels)?;
                let op = match turned {
                    90 => crate::ops::Op::Right,
                    180 => crate::ops::Op::Half,
                    270 => crate::ops::Op::Left,
                    _ => return Some(picture.into_raw()),
                };
                op.run(&mut picture, None).ok()?;
                Some(picture.into_raw())
            }
        }

        fn position(&self) -> f64 {
            self.number(c"time-pos")
        }

        /// 0 as long as it is not known.
        fn duration(&self) -> f64 {
            self.number(c"duration")
        }

        fn seek(&self, seconds: f64) {
            self.set(c"time-pos", &seconds.to_string());
        }

        fn paused(&self) -> bool {
            self.get(c"pause").as_deref() == Some("yes")
        }

        fn pause(&self, on: bool) {
            self.set(c"pause", if on { "yes" } else { "no" });
        }

        fn ended(&self) -> bool {
            self.get(c"eof-reached").as_deref() == Some("yes")
        }

        fn set_volume(&self, volume: f32) {
            self.set(c"volume", &(volume.clamp(0.0, 1.0) * 100.0).to_string());
        }
    }

    impl Drop for Engine {
        fn drop(&mut self) {
            // SAFETY: made in `new`, and the renderer goes first as the documentation says
            unsafe {
                if !self.renderer.is_null() {
                    (self.mpv.render_free)(self.renderer);
                }
                (self.mpv.destroy)(self.handle);
            }
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn times_and_kinds() {
        assert_eq!([0.0, 65.9, 3725.0, f64::NAN].map(time_text), ["0:00", "1:05", "1:02:05", "0:00"]);
        assert!(is_media(Path::new("a.MP4")) && is_media(Path::new("b.mp3")) && !is_media(Path::new("c.png")));
        assert!(!crate::img::is_picture(Path::new("a.mp4")));
    }

    /// Only missing parts may end a test early.
    fn skipped(error: Option<String>) {
        assert_eq!(error, None);
        nothing_checked(&format!("{NEEDED} or libmpv"));
    }

    /// Past the capture of the tests, or a green one would hide it.
    pub fn nothing_checked(missing: &str) {
        use std::io::Write;
        let name = std::thread::current().name().unwrap_or_default().to_string();
        let _ = writeln!(std::io::stderr(), "{name}: nothing checked, {missing} is missing");
    }

    /// Plays a sound that is made here, up to its end. Servers have no parts for it, and that has to be told.
    #[test]
    fn a_sound_plays_to_its_end() {
        let _one = crate::tests::one_player();
        let dir = tempfile::tempdir().unwrap();
        // letters that mean something in an address
        let path = dir.path().join("50% ä #1.wav");
        std::fs::write(&path, crate::tests::silence()).unwrap();
        let player = match Player::open(&path, 0.0, 0) {
            Ok(player) => player,
            Err(error) => return skipped(error),
        };
        let start = Instant::now();
        while !player.ended() && player.engine.error().is_none() {
            assert!(start.elapsed() < Duration::from_secs(20), "it does not end");
            std::thread::sleep(Duration::from_millis(5));
        }
        // a computer without a sound card cannot play it in Windows
        if player.engine.error().is_none() {
            assert!((player.engine.duration() - 1.0).abs() < 0.1);
        }
        drop(player);
        std::fs::remove_file(&path).unwrap();
    }

    /// In Windows this needs the library in the folder of the settings; without it the test says so.
    #[test]
    fn the_free_library_plays_a_sound() {
        let _one = crate::tests::one_player();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ä #1.wav");
        std::fs::write(&path, crate::tests::silence()).unwrap();
        let player = match Player::open(&path, 0.0, ENGINES.len() - 1) {
            Ok(player) => player,
            Err(error) => return skipped(error),
        };
        let start = Instant::now();
        while !player.ended() {
            assert_eq!(player.engine.error(), None);
            assert!(start.elapsed() < Duration::from_secs(20), "it does not end");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A part of an MP4 file: length, name, content.
    fn part(name: &str, content: &[&[u8]]) -> Vec<u8> {
        let content = content.concat();
        [&(content.len() as u32 + 8).to_be_bytes()[..], name.as_bytes(), &content].concat()
    }

    /// Lists that call themselves a video must not reach the internet, whatever plays them.
    #[test]
    fn a_video_that_names_an_address_opens_nothing() {
        let _one = crate::tests::one_player();
        let dir = tempfile::tempdir().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = format!("http://{}/a.mp4", listener.local_addr().unwrap());
        // free again after this line, for whoever listens to the broadcast
        let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let broadcast = "v=0\no=- 0 0 IN IP4 127.0.0.1\ns=x\nc=IN IP4 127.0.0.1\nt=0 0\n";
        let manifest = "<MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" mediaPresentationDuration=\"PT1S\" \
            profiles=\"urn:mpeg:dash:profile:isoff-on-demand:2011\"><Period><AdaptationSet mimeType=\"video/mp4\">\
            <Representation id=\"1\" bandwidth=\"1\">";
        let manifest_end = "</Representation></AdaptationSet></Period></MPD>";
        let hls = format!("#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\n{address}\n#EXT-X-ENDLIST\n");
        let asx = format!("<asx version=\"3.0\"><entry><ref href=\"{address}\"/></entry></asx>");
        let smil = format!("<?wpl version=\"1.0\"?><smil><body><seq><media src=\"{address}\"/></seq></body></smil>");
        // a film of parts that lie elsewhere, as QuickTime has them
        let place = [b"\0\0\0\0url ", &(address.len() as u32 + 1).to_be_bytes()[..], address.as_bytes(), b"\0"];
        let elsewhere = part("rmra", &[&part("rmda", &[&part("rdrf", &place)])]);
        let film = [part("ftyp", &[b"qt  \0\0\0\0qt  "]), part("moov", &[&elsewhere])].concat();
        let cases: [(&str, Vec<u8>); 16] = [
            ("dash.mp4", format!("{manifest}<BaseURL>{address}</BaseURL>{manifest_end}").into()),
            ("m3u.mp4", format!("#EXTM3U\n{address}\n").into()),
            ("hls.mp4", hls.clone().into()),
            ("hls.ts", hls.clone().into()),
            ("hls.mp3", hls.clone().into()),
            ("hls.wmv", hls.into()),
            ("pls.mp4", format!("[playlist]\nFile1={address}\nNumberOfEntries=1\n").into()),
            ("pls.mp3", format!("[playlist]\nFile1={address}\nNumberOfEntries=1\n").into()),
            ("asx.wmv", asx.clone().into()),
            ("asx.asf", asx.clone().into()),
            ("asx.wma", asx.into()),
            ("ref.asf", format!("[Reference]\r\nRef1={address}\r\n").into()),
            ("wpl.wma", smil.into()),
            ("film.mov", film),
            ("edl.mp4", format!("# mpv EDL v0\n{address}\n").into()),
            ("sdp.mp4", format!("{broadcast}m=video {port} RTP/AVP 96\na=rtpmap:96 H264/90000\n").into()),
        ];
        for first in 0..ENGINES.len() {
            for (name, content) in &cases {
                let path = dir.path().join(name);
                std::fs::write(&path, content).unwrap();
                let player = match Player::open(&path, 0.0, first) {
                    Ok(player) => player,
                    Err(error) => {
                        skipped(error);
                        break;
                    }
                };
                let start = Instant::now();
                while player.engine.error().is_none() && start.elapsed() < Duration::from_secs(3) {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(listener.accept().is_err(), "{name} opens the address");
                assert!(std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok(), "{name} listens to a broadcast");
            }
        }
    }

    #[test]
    fn the_extension_for_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let found = |name: &str, start: &[u8], end: &[u8]| {
            // longer than what is read, so that the end counts too
            let data = [start, &vec![0; 10 << 20], end].concat();
            std::fs::write(dir.path().join(name), data).unwrap();
            extension_for(&dir.path().join(name))
        };
        let track = |kind: &[u8]| [b"stsd\0\0\0\0\0\0\0\x01\0\0\0\x99", kind].concat();
        assert_eq!(found("a.mp4", b"", &track(b"hvc1")), Some(HEVC));
        assert_eq!(found("a.mov", &track(b"av01"), b""), Some(AV1));
        assert_eq!(found("a.mkv", b"\x1aE V_MPEGH/ISO/HEVC", b""), Some(HEVC));
        assert_eq!(found("a.webm", b"\x1aE V_VP9", b""), Some(VP9));
        assert_eq!(found("a.mpg", b"", b""), Some(MPEG2));
        assert_eq!(found("a.ogg", b"OggS", b""), Some(OGG));
        // letters somewhere in the picture say nothing
        assert_eq!(found("a.mp4", b"hvc1", &track(b"apcn")), None);
    }

    #[test]
    fn a_file_that_is_no_video_is_told() {
        let _one = crate::tests::one_player();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.mp4");
        std::fs::write(&path, "nothing").unwrap();
        let player = match Player::open(&path, 0.0, 0) {
            Ok(player) => player,
            Err(error) => return skipped(error),
        };
        let start = Instant::now();
        while player.engine.error().is_none() {
            assert!(start.elapsed() < Duration::from_secs(20), "no error");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
