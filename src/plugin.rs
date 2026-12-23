//! Plugins: shared libraries in the `Plugins` folder which open more formats or add effects.
//! The interface is described in plugins/README.md.
use image::RgbaImage;
use libloading::Library;
use std::ffi::{CStr, c_char};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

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
        let here = crate::conf::exe_dir();
        let add = |files: &mut Vec<PathBuf>, dir: &Path, all: bool| {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let (p, name) = (e.path(), e.file_name());
                let own = || name.to_string_lossy().trim_start_matches("lib").starts_with("pixel_panel_");
                if p.extension().is_some_and(|x| x == end)
                    && (all || own())
                    && !files.iter().any(|f| f.file_name() == p.file_name())
                {
                    files.push(p);
                }
            }
        };
        for d in crate::conf::data_dirs("Plugins") {
            add(&mut files, &d, true);
        }
        // right beside the program: where the portable version and cargo put them
        add(&mut files, &here, false);
        files.sort();
        files.into_iter().map(|f| open_library(f, off)).collect()
    });
}

pub fn all() -> &'static [Plugin] {
    ALL.get().map_or(&[], |a| a)
}

fn active() -> impl Iterator<Item = &'static Plugin> {
    all().iter().filter(|p| !p.disabled && p.problem.is_none())
}

fn open_library(file: PathBuf, off: &[String]) -> Plugin {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let mut p = Plugin {
        name: stem.clone(),
        version: String::new(),
        description: String::new(),
        endings: Vec::new(),
        effects: Vec::new(),
        problem: None,
        disabled: off.contains(&stem),
        load: None,
        effect: None,
        free: None,
        _lib: None,
        file,
    };
    // not even loaded, because one that crashes has to be switched off too
    if p.disabled {
        return p;
    }
    // SAFETY: the person put the library into the folder for plugins; the texts are read right away and the
    // functions are used only while the library stays loaded, which is until the program ends.
    unsafe {
        let lib = match Library::new(&p.file) {
            Ok(l) => l,
            Err(e) => {
                p.problem = Some(e.to_string());
                return p;
            }
        };
        let Some(i) = lib.get::<InfoFn>(b"pp_info").ok().and_then(|f| f().as_ref()) else {
            p.problem = Some("pp_info?".into());
            return p;
        };
        if i.abi != ABI {
            p.problem = Some(format!("ABI {}, not {ABI}", i.abi));
            return p;
        }
        let text = |t: *const c_char| {
            if t.is_null() { String::new() } else { CStr::from_ptr(t).to_string_lossy().into_owned() }
        };
        let list = |t| text(t).split(';').filter(|e| !e.is_empty()).map(String::from).collect::<Vec<_>>();
        p.name = text(i.name);
        p.version = text(i.version);
        p.description = text(i.text);
        p.load = lib.get::<LoadFn>(b"pp_load").ok().map(|f| *f);
        p.effect = lib.get::<EffectFn>(b"pp_effect").ok().map(|f| *f);
        p.free = lib.get::<FreeFn>(b"pp_free").ok().map(|f| *f);
        if p.load.is_some() {
            p.endings = list(i.endings).iter().map(|e| e.to_lowercase()).collect();
        }
        if p.effect.is_some() {
            p.effects = list(i.effects);
        }
        p._lib = Some(lib);
    }
    p
}

impl Plugin {
    pub fn key(&self) -> String {
        self.file.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Lets the plugin fill in a picture and takes a copy of it.
    fn picture(&self, call: impl FnOnce(*mut Picture) -> i32) -> Result<RgbaImage, String> {
        let mut out = Picture { width: 0, height: 0, pixels: std::ptr::null_mut(), len: 0 };
        let code = call(&mut out);
        let want = (out.width as usize).checked_mul(out.height as usize).and_then(|n| n.checked_mul(4));
        let img = if code == 0 && !out.pixels.is_null() && want == Some(out.len) && out.len > 0 {
            // SAFETY: the plugin says that so many bytes are there
            let data = unsafe { std::slice::from_raw_parts(out.pixels, out.len) }.to_vec();
            RgbaImage::from_raw(out.width, out.height, data)
        } else {
            None
        };
        if let Some(free) = self.free.filter(|_| !out.pixels.is_null()) {
            // SAFETY: it is the picture the plugin has just made
            unsafe { free(&mut out) };
        }
        img.ok_or_else(|| format!("{}: {code}", self.name))
    }
}

pub fn endings() -> impl Iterator<Item = String> {
    active().flat_map(|p| p.endings.iter().cloned())
}

/// The names of all effects.
pub fn effects() -> Vec<String> {
    active().flat_map(|p| p.effects.iter().cloned()).collect()
}

/// The picture when a plugin opens files with this ending.
pub fn load_picture(ending: &str, data: &[u8]) -> Option<Result<RgbaImage, String>> {
    let p = active().find(|p| p.endings.iter().any(|e| e == ending))?;
    let f = p.load?;
    // SAFETY: the pointer and the length belong together, `out` is there during the call
    Some(p.picture(|out| unsafe { f(data.as_ptr(), data.len(), out) }))
}

pub fn run_effect(name: &str, strength: i32, img: &RgbaImage) -> Result<RgbaImage, String> {
    let found = active().find_map(|p| Some((p, p.effects.iter().position(|e| e == name)?, p.effect?)));
    let (p, i, f) = found.ok_or_else(|| format!("{name}?"))?;
    let from = Picture { width: img.width(), height: img.height(), pixels: img.as_ptr().cast_mut(), len: img.len() };
    // SAFETY: the plugin only reads `from`, which is what `const` in the interface says
    p.picture(|out| unsafe { f(i as u32, strength, &from, out) })
}
