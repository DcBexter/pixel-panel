//! Plugins: shared libraries in the `Plugins` folder which open more formats or add effects.
//! The interface is described in plugins/README.md.
use crate::worker::{Pool, Requests, Work};
use image::RgbaImage;
use libloading::Library;
use std::ffi::{CStr, c_char};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Goes up when the interface changes; plugins with another number are listed, but not used.
pub const ABI: u32 = 1;

#[repr(C)]
struct Info {
    abi: u32,
    name: *const c_char,
    version: *const c_char,
    text: *const c_char,
    /// "svg;svgz"
    endings: *const c_char,
    /// "Vignette;Film grain"
    effects: *const c_char,
}

/// RGBA, 8 bits each, without gaps
#[repr(C)]
struct Picture {
    width: u32,
    height: u32,
    pixels: *mut u8,
    len: usize,
}

type InfoFn = unsafe extern "C" fn() -> *const Info;
type LoadFn = unsafe extern "C" fn(*const u8, usize, *mut Picture) -> i32;
type EffectFn = unsafe extern "C" fn(u32, i32, *const Picture, *mut Picture) -> i32;
type FreeFn = unsafe extern "C" fn(*mut Picture);

pub struct Plugin {
    pub file: PathBuf,
    pub name: String,
    pub version: String,
    pub description: String,
    pub endings: Vec<String>,
    pub effects: Vec<String>,
    /// why it is not used
    pub problem: Option<String>,
    pub disabled: bool,
    /// the processes that open files with it
    pub workers: Pool,
    load: Option<LoadFn>,
    effect: Option<EffectFn>,
    free: Option<FreeFn>,
    // the functions above live as long as this
    _lib: Option<Library>,
}

static ALL: OnceLock<Vec<Plugin>> = OnceLock::new();

/// Loads the plugins, once. Those named in `off` stay unused.
pub fn load_all(off: &[String]) {
    ALL.get_or_init(|| {
        let end = std::env::consts::DLL_EXTENSION;
        let mut files: Vec<PathBuf> = Vec::new();
        let add = |files: &mut Vec<PathBuf>, folder: &Path, all: bool| {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let (path, name) = (entry.path(), entry.file_name());
                let own = || name.to_string_lossy().trim_start_matches("lib").starts_with("pixel_panel_");
                if path.extension().is_some_and(|extension| extension == end)
                    && (all || own())
                    && !files.iter().any(|listed| listed.file_name() == path.file_name())
                {
                    files.push(path);
                }
            }
        };
        for folder in crate::conf::data_dirs("Plugins") {
            add(&mut files, &folder, true);
        }
        // right beside the program: only cargo puts them there. The program that people get may lie in the folder for
        // downloads, where anything can turn up
        if cfg!(debug_assertions) {
            add(&mut files, &crate::conf::exe_dir(), false);
        }
        files.sort();
        files.into_iter().map(|file| open_library(file, off)).collect()
    });
}

pub fn all() -> &'static [Plugin] {
    ALL.get().map_or(&[], |plugins| plugins)
}

fn active() -> impl Iterator<Item = &'static Plugin> {
    all().iter().filter(|plugin| !plugin.disabled && plugin.problem.is_none())
}

/// Loads a library. Others that it needs can lie beside it.
#[cfg(windows)]
unsafe fn load_library(file: &Path) -> Result<Library, libloading::Error> {
    use libloading::os::windows::{LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, Library as System};
    let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
    // these flags want the whole path
    let file = std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf());
    // SAFETY: loading runs code of the library, which the caller trusts
    unsafe { System::load_with_flags(file, flags) }.map(Library::from)
}

#[cfg(not(windows))]
unsafe fn load_library(file: &Path) -> Result<Library, libloading::Error> {
    // SAFETY: loading runs code of the library, which the caller trusts
    unsafe { Library::new(file) }
}

fn open_library(file: PathBuf, off: &[String]) -> Plugin {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut plugin = Plugin {
        name: stem.clone(),
        version: String::new(),
        description: String::new(),
        endings: Vec::new(),
        effects: Vec::new(),
        problem: None,
        disabled: off.contains(&stem),
        workers: Pool::new(Work::Plugin, &file),
        load: None,
        effect: None,
        free: None,
        _lib: None,
        file,
    };
    // not even loaded, because one that crashes has to be switched off too
    if plugin.disabled {
        return plugin;
    }
    // SAFETY: the person put the library into the folder for plugins; the texts are read right away and the
    // functions are used only while the library stays loaded, which is until the program ends.
    unsafe {
        let lib = match load_library(&plugin.file) {
            Ok(library) => library,
            Err(error) => {
                plugin.problem = Some(error.to_string());
                return plugin;
            }
        };
        let Some(info) = lib.get::<InfoFn>(b"pp_info").ok().and_then(|function| function().as_ref()) else {
            plugin.problem = Some("pp_info?".into());
            return plugin;
        };
        if info.abi != ABI {
            plugin.problem = Some(format!("ABI {}, not {ABI}", info.abi));
            return plugin;
        }
        let text = |pointer: *const c_char| {
            if pointer.is_null() { String::new() } else { CStr::from_ptr(pointer).to_string_lossy().into_owned() }
        };
        let list =
            |pointer| text(pointer).split(';').filter(|item| !item.is_empty()).map(String::from).collect::<Vec<_>>();
        plugin.name = text(info.name);
        plugin.version = text(info.version);
        plugin.description = text(info.text);
        plugin.load = lib.get::<LoadFn>(b"pp_load").ok().map(|function| *function);
        plugin.effect = lib.get::<EffectFn>(b"pp_effect").ok().map(|function| *function);
        plugin.free = lib.get::<FreeFn>(b"pp_free").ok().map(|function| *function);
        if plugin.load.is_some() {
            plugin.endings = list(info.endings).iter().map(|ending| ending.to_lowercase()).collect();
        }
        if plugin.effect.is_some() {
            plugin.effects = list(info.effects);
        }
        plugin._lib = Some(lib);
    }
    plugin
}

impl Plugin {
    pub fn key(&self) -> String {
        self.file.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Lets the plugin fill in a picture and hands over its size and pixels.
    fn picture<T>(
        &self,
        fill: impl FnOnce(*mut Picture) -> i32,
        take: impl FnOnce((u32, u32), &[u8]) -> T,
    ) -> Result<T, String> {
        let mut out = Picture { width: 0, height: 0, pixels: std::ptr::null_mut(), len: 0 };
        let code = fill(&mut out);
        let want = (out.width as usize).checked_mul(out.height as usize).and_then(|count| count.checked_mul(4));
        let whole = code == 0 && !out.pixels.is_null() && want == Some(out.len) && out.len > 0;
        // SAFETY: the plugin says that so many bytes are there
        let taken =
            whole.then(|| take((out.width, out.height), unsafe { std::slice::from_raw_parts(out.pixels, out.len) }));
        if let Some(free) = self.free.filter(|_| !out.pixels.is_null()) {
            // SAFETY: it is the picture the plugin has just made
            unsafe { free(&mut out) };
        }
        taken.ok_or_else(|| format!("{}: {code}", self.name))
    }
}

pub fn endings() -> impl Iterator<Item = String> {
    active().flat_map(|plugin| plugin.endings.iter().cloned())
}

/// The names of all effects.
pub fn effects() -> Vec<String> {
    active().flat_map(|plugin| plugin.effects.iter().cloned()).collect()
}

/// The picture when a plugin opens files with this ending. A process of its own does that, see worker.rs.
pub fn load_picture(ending: &str, data: &[u8]) -> Option<Result<RgbaImage, String>> {
    let plugin = active().find(|plugin| plugin.endings.iter().any(|supported| supported == ending))?;
    Some(plugin.workers.draw(data).map(|drawn| drawn.picture))
}

/// The work of the process: a picture for each file that comes. It has only this one plugin.
pub fn draw_files(library: &Path, requests: &mut Requests) -> Result<(), String> {
    /// Starting takes longer than drawing a small file, so the process stays for the next ones.
    const PATIENCE: Duration = Duration::from_secs(10);
    let plugin = open_library(library.into(), &[]);
    let function = plugin.load.ok_or("pp_load?")?;
    while let Some(data) = requests.next(PATIENCE) {
        // SAFETY: the pointer and the length belong together, `out` is there during the call
        let fill = |out| unsafe { function(data.as_ptr(), data.len(), out) };
        let Ok(sent) = plugin.picture(fill, |size, pixels| requests.send(size, pixels, 0, 1)) else {
            // maybe it had too little memory: without an answer the program tries once more with more of it
            return Ok(());
        };
        sent?;
    }
    Ok(())
}

pub fn run_effect(name: &str, strength: i32, img: &RgbaImage) -> Result<RgbaImage, String> {
    let found = active().find_map(|plugin| {
        Some((plugin, plugin.effects.iter().position(|candidate| candidate == name)?, plugin.effect?))
    });
    let (plugin, index, function) = found.ok_or_else(|| format!("{name}?"))?;
    let from = Picture { width: img.width(), height: img.height(), pixels: img.as_ptr().cast_mut(), len: img.len() };
    // SAFETY: the plugin only reads `from`, which is what `const` in the interface says
    let fill = |out| unsafe { function(index as u32, strength, &from, out) };
    plugin
        .picture(fill, |(width, height), pixels| RgbaImage::from_raw(width, height, pixels.to_vec()))?
        .ok_or("size".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::tests::{ends_with_the_program, processes, stop_idle, takes_too_long};
    use crate::worker::{MOST_TIME, cannot_open};
    use std::io::Write;
    use std::sync::LazyLock;

    /// The plugin for SVG. `cargo test` makes no library of it that could be loaded.
    fn svg() -> Plugin {
        static FILE: LazyLock<PathBuf> = LazyLock::new(|| {
            let mut cargo = std::process::Command::new(std::env::var_os("CARGO").unwrap_or("cargo".into()));
            // with the whole workspace the libraries it needs are the ones that are there already
            cargo.args(["build", "--workspace", "--lib", "--locked", "--message-format=json"]);
            let built = cargo.current_dir(env!("CARGO_MANIFEST_DIR")).output().unwrap();
            assert!(built.status.success(), "{}", String::from_utf8_lossy(&built.stderr));
            let messages = built.stdout.split(|&byte| byte == b'\n');
            let messages = messages.filter_map(|line| serde_json::from_slice::<serde_json::Value>(line).ok());
            let files = messages.filter(|message| message["target"]["name"] == "pixel_panel_svg");
            let files = files.flat_map(|message| message["filenames"].as_array().cloned().unwrap_or_default());
            let mut files = files.filter_map(|file| file.as_str().map(PathBuf::from));
            files.find(|file| file.extension().is_some_and(|end| end == std::env::consts::DLL_EXTENSION)).unwrap()
        });
        let plugin = open_library(FILE.clone(), &[]);
        assert_eq!((plugin.problem.as_deref(), &plugin.endings[..]), (None, &["svg".into(), "svgz".into()][..]));
        plugin
    }

    fn drawing(inside: &str) -> Vec<u8> {
        let kind = r#"xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink""#;
        format!(r#"<svg {kind} width="64" height="48">{inside}</svg>"#).into_bytes()
    }

    fn packed(data: &[u8]) -> Vec<u8> {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
        encoder.write_all(data).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn a_process_draws_the_same_picture() {
        let plugin = svg();
        // other tests have processes too: with so many threads there is room to keep the ones here as well
        let many_threads = rayon::ThreadPoolBuilder::new().num_threads(64).build().unwrap();
        let draw = |data: &[u8]| many_threads.install(|| plugin.workers.draw(data));
        let here = |data: &[u8]| {
            // SAFETY: the pointer and the length belong together, `out` is there during the call
            let fill = |out| unsafe { plugin.load.unwrap()(data.as_ptr(), data.len(), out) };
            let copy = |(width, height), pixels: &[u8]| RgbaImage::from_raw(width, height, pixels.to_vec()).unwrap();
            plugin.picture(fill, copy).unwrap()
        };
        let files = [
            std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/packaging/icon.svg")).unwrap(),
            drawing(r#"<text x="4" y="30" font-size="20" font-family="sans-serif">Text</text>"#),
            packed(&drawing(r#"<circle cx="20" cy="20" r="15" fill="teal" opacity="0.4"/>"#)),
        ];
        for data in &files {
            let drawn = draw(data).unwrap();
            assert_eq!((drawn.page, drawn.pages), (0, 1));
            assert!(drawn.picture == here(data));
        }
        assert_eq!(processes(&plugin.workers), 1, "one for all of them");
        // the first thread of a program does not have room for that many groups in each other
        let deep = ["<g opacity='0.9'>".repeat(1000), "<path d='M0 0h9v9z'/>".into(), "</g>".repeat(1000)].concat();
        assert!(draw(&drawing(&deep)).is_ok());
        stop_idle(&plugin.workers);
        assert!(draw(&files[0]).is_ok());
        assert_eq!(processes(&plugin.workers), 1);
    }

    #[test]
    fn a_trap_costs_only_its_own_file() {
        let _language = crate::tests::LANGUAGE.lock();
        let plugin = svg();
        // PNG files without their pixels, which say that they have 14 000 and 300 000 on each side: 784 MB and 360 GB
        let [large, trap] = [
            "iVBORw0KGgoAAAANSUhEUgAANrAAADawCAYAAACk2/VpAAAAAElEQVQ1rwYeAAAAAElFTkSuQmCC",
            "iVBORw0KGgoAAAANSUhEUgAEk+AABJPgCAYAAAADtKSQAAAAAElEQVQ1rwYeAAAAAElFTkSuQmCC",
        ]
        .map(|png| drawing(&format!(r#"<image width="64" height="48" xlink:href="data:image/png;base64,{png}"/>"#)));
        let with = |memory| plugin.workers.start(memory, MOST_TIME).unwrap().draw(&large).unwrap();
        assert!(with(256 << 20).is_none(), "the limit holds");
        assert!(with(2 << 30).is_some());
        for broken in [&trap[..], b"<svg"] {
            assert_eq!(plugin.workers.draw(broken).err(), Some(cannot_open()));
        }
        assert!(plugin.workers.draw(&drawing("")).is_ok());
    }

    #[test]
    fn a_drawing_that_takes_too_long_is_given_up() {
        let _language = crate::tests::LANGUAGE.lock();
        // each mask shows the next one twice: two to the power of sixty in the end
        let shown = |next: usize| format!(r#"<rect width="64" height="48" fill="white" mask="url(#m{next})"/>"#);
        let mask = |index: usize| format!(r#"<mask id="m{index}">{}</mask>"#, shown(index + 1).repeat(2));
        let masks: String = (0..60).map(mask).collect();
        let last = r#"<mask id="m60"><rect width="9" height="9" fill="white"/></mask>"#;
        let endless = drawing(&[&masks, last, &shown(0)].concat());
        let plugin = svg();
        takes_too_long(&plugin.workers, &endless);
        ends_with_the_program(&plugin.workers, &endless);
    }
}
