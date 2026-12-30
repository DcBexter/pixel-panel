//! The command line: `/convert=…` or `--convert=…`. What needs no window is done here.
use crate::batch::{self, FileFacts, fill_pattern};
use crate::img::{self, NO_FILE, SaveOptions};
use crate::lang::{mark, tf, tr};
use crate::ops::{Colors, Effect, Filter, Op, Resize, Side};
use crate::worker::lock;
use crate::{Frames, caught};
use image::RgbaImage;
use rayon::prelude::*;
use std::collections::HashSet;
use std::ffi::OsString;
use std::fmt::Display;
use std::io::Write;
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const HELP: &str = "Pixel Panel: pixel-panel [files or folder] [options]    (/option or --option)

/help or -h  /version or -V
/fs  /thumbs  /title=text  /pos=(x,y,w,h)     how the window opens
/slideshow=folder or list.txt  /closeslideshow
/filelist=list.txt  /file=name  /page=N
/convert=pattern     save as; the ending gives the format, e.g. /convert=D:\\out\\*.png
                     replaces files that are there; TIFF keeps all pages
                     * and $N name, ### number, $W $H size, $D folder, $T(%Y-%m-%d) date
/resize=(w,h)  /resize=(50p,50p)  /resize_long=N  /resize_short=N  /aspectratio  /noresample
/crop=(x,y,w,h,corner)     0 top left, 1 top right, 2 bottom left, 3 bottom right, 4 middle
/canvas=(left,top,right,bottom)     numbers below 0 cut off
/autocrop  /rotate_r  /rotate_l  /rotate=degrees  /hflip  /vflip
/gray  /invert  /auto  /bright=-255..255  /contrast=-127..127  /gamma=0.01..6.99
/saturation=-255..255  /sharpen=1..99  /blur=1..99  /bpp=1|4|8
/effect=Name,N       N is the strength, 20 without it (Edges 5, Median 9);
                     the names and what N can be: Sharpen 1..99, Blur 1..99,
                     Emboss -60000..60000, OilPaint 0..255, Edges 0..5, Median 3..9,
                     Explosion 1..60000, Pixelize 2..60000, Sepia without N,
                     RainDrops 1..60000, Button3d 1..60000, RedEye -60000..60000
/jpgq=1..100  /dpi=1..65535  /keepdate
/noexif              without the camera information (EXIF), which often has the place (GPS)
/tifc=0..3           0 not compressed, 1 LZW, 2 Deflate, 3 PackBits
/info=list.txt       size and format of all files; without a name to the screen
/extract=(folder,ending)   all pages or frames as single files; replaces files that are there
/multitif=(out.tif,files...)  /append=out.tif
/panorama=(1|2,files...)   1 side by side, 2 below each other
/capture=0..3        screen, screen with the pointer, window in front, choose an area
/clippaste  /clipcopy  /print
/wall=0..4           as wallpaper: centred, tiled, stretched, whole picture, fill the screen
/register  /unregister  /defaults    file types of this program for the current person
/silent              no messages
/cmdexit             never opens the window

Ends with 0 when everything worked, 1 when an option is wrong or a file or folder cannot be read,
2 when one cannot be changed or saved. In PowerShell this waits for the program and shows its
messages: pixel-panel [...] | Out-Host";

/// What the command line asks for.
#[derive(Default, Debug, PartialEq)]
pub struct Args {
    pub files: Vec<PathBuf>,
    /// the files come from a list and not from the folder
    pub listed: bool,
    pub ops: Vec<Op>,
    pub save_options: SaveOptions,
    pub convert: Option<String>,
    pub info: Option<String>,
    pub extract: Option<(PathBuf, String)>,
    pub multitif: Option<PathBuf>,
    pub append: Option<PathBuf>,
    /// one below the other?
    pub panorama: Option<bool>,
    pub page: usize,
    /// this page alone, also when it is the first
    pub one_page: bool,
    pub fullscreen: bool,
    pub thumbs: bool,
    pub slideshow: bool,
    pub close_after: bool,
    pub title: Option<String>,
    pub window_rect: Option<[f32; 4]>,
    pub capture: Option<u8>,
    pub paste: bool,
    pub copy: bool,
    pub print: bool,
    pub wallpaper: Option<u8>,
    pub silent: bool,
    pub exit: bool,
    pub help: bool,
    pub version: bool,
    pub register: Option<bool>,
    pub defaults: bool,
    pub screenshot: Option<PathBuf>,
    /// for pictures of a state of the window
    pub show_command: Option<String>,
}

/// "(1,2,3)" or "1,2,3"
fn split_list(value: &str) -> Vec<&str> {
    let value = value.trim();
    let inside = value.strip_prefix('(').and_then(|text| text.strip_suffix(')')).unwrap_or(value);
    inside.split(',').map(str::trim).collect()
}

/// A whole number in this range.
fn whole(text: &str, range: &RangeInclusive<i32>) -> Option<i32> {
    // "80.0" is one too
    let number: f64 = text.parse().ok()?;
    (number.fract() == 0.0 && (f64::from(*range.start())..=f64::from(*range.end())).contains(&number))
        .then_some(number as i32)
}

/// The words for a number that `whole` takes.
fn whole_from(range: &RangeInclusive<i32>) -> String {
    tf("a whole number from {} to {}", &[range.start(), range.end()])
}

/// An option as it was given, and what stands behind its `=`.
struct Value<'a> {
    option: &'a str,
    text: Option<String>,
}

impl Value<'_> {
    fn bad(&self, expected: impl Display) -> String {
        format!("{}: {}", self.option, tf("Expected: {}", &[&expected]))
    }

    fn text(&self, expected: &str) -> Result<&str, String> {
        self.text.as_deref().filter(|text| !text.is_empty()).ok_or_else(|| self.bad(expected))
    }

    fn number(&self, range: RangeInclusive<f32>) -> Result<f32, String> {
        // Rust also reads "nan" and "inf" as numbers
        let number = self.text.as_deref().and_then(|text| text.parse().ok()).filter(|number| range.contains(number));
        number.ok_or_else(|| self.bad(tf("a number from {} to {}", &[range.start(), range.end()])))
    }

    fn whole(&self, range: RangeInclusive<i32>) -> Result<i32, String> {
        let number = self.text.as_deref().and_then(|text| whole(text, &range));
        number.ok_or_else(|| self.bad(whole_from(&range)))
    }

    /// Exactly as many whole numbers as there are places.
    fn numbers<const N: usize>(&self, places: &str, range: RangeInclusive<i32>) -> Result<[i32; N], String> {
        let list: Option<Vec<i32>> =
            self.text.as_deref().and_then(|text| split_list(text).iter().map(|part| whole(part, &range)).collect());
        list.and_then(|list| list.try_into().ok()).ok_or_else(|| self.bad(places))
    }
}

/// Farther than any picture goes, and still small enough to be added up.
const FAR: RangeInclusive<i32> = -1_000_000_000..=1_000_000_000;
/// The longest side a picture can get; more makes no difference to effects that count in pixels.
const LONGEST: i32 = 60_000;

pub fn parse(args: impl IntoIterator<Item = impl Into<OsString>>) -> Result<Args, String> {
    let mut parsed = Args::default();
    let mut colors = Colors::NONE;
    let (mut aspect, mut nearest) = (false, false);
    let mut args = args.into_iter().map(Into::into);
    while let Some(arg) = args.next() {
        let arg = match arg.into_string() {
            Ok(text) => text,
            // a file can have a name that is no proper text, an option cannot
            Err(name) => {
                parsed.files.push(non_text_file(name)?.into());
                continue;
            }
        };
        let Some(opt) = option_text(&arg) else {
            parsed.files.extend(named_files(&arg)?);
            continue;
        };
        let (name, text) = opt.split_once('=').map_or((opt, None), |(name, text)| (name, Some(text)));
        let value = Value { option: &arg, text: text.map(|text| text.trim_matches('"').to_string()) };
        match name.to_lowercase().as_str() {
            "fs" | "one_fs" => parsed.fullscreen = true,
            "thumbs" => parsed.thumbs = true,
            "title" => parsed.title = Some(value.text(tr("a text"))?.into()),
            "pos" => parsed.window_rect = Some(window_rect(&value)?),
            "slideshow" => {
                parsed.slideshow = true;
                add_folder_or_list(&mut parsed, value.text(tr("a folder or a list"))?)?;
            }
            "filelist" => add_folder_or_list(&mut parsed, value.text(tr("a folder or a list"))?)?,
            "file" => parsed.files.push(value.text(tr("a file"))?.into()),
            "closeslideshow" => parsed.close_after = true,
            "page" => (parsed.page, parsed.one_page) = (value.whole(1..=i32::MAX)? as usize - 1, true),
            "convert" => parsed.convert = Some(value.text(tr("a file name such as *.png"))?.into()),
            "info" => parsed.info = Some(value.text.unwrap_or_default()),
            "extract" => parsed.extract = Some(extract_option(&value)?),
            "multitif" => {
                let to = first_and_files(&mut parsed.files, value.text(tr(PAGES))?);
                parsed.multitif = Some(file_for_pages(&value, &to)?);
            }
            "panorama" => parsed.panorama = panorama_option(&mut parsed.files, &value)?,
            "append" => parsed.append = Some(file_for_pages(&value, value.text(tr(PAGES))?)?),
            "aspectratio" => aspect = true,
            "resample" => nearest = false,
            "noresample" => nearest = true,
            "bright" => colors.brightness = value.whole(-255..=255)?,
            "contrast" => colors.contrast = value.whole(-127..=127)?,
            "gamma" => colors.gamma = value.number(0.01..=6.99)?,
            "saturation" => colors.saturation = value.whole(-255..=255)?,
            "jpgq" => parsed.save_options.quality = value.whole(1..=100)? as u8,
            "tifc" => parsed.save_options.tiff_packing = value.whole(0..=3)? as u8,
            "dpi" => parsed.save_options.dpi = value.whole(1..=65_535)? as u16,
            "keepdate" => parsed.save_options.keep_date = true,
            "noexif" => parsed.save_options.keep_exif = false,
            "capture" => {
                parsed.capture = Some(if value.text.is_none() { 0 } else { value.whole(0..=3)? as u8 });
            }
            "clippaste" => parsed.paste = true,
            "clipcopy" => parsed.copy = true,
            "print" => parsed.print = true,
            "wall" => parsed.wallpaper = Some(value.whole(0..=4)? as u8),
            "silent" => parsed.silent = true,
            "cmdexit" | "killmesoftly" => parsed.exit = true,
            // the program starts itself with the second one after an update
            "one" | "updated" => {}
            "?" | "help" => parsed.help = true,
            "version" => parsed.version = true,
            "register" => parsed.register = Some(true),
            "unregister" => parsed.register = Some(false),
            "defaults" => parsed.defaults = true,
            "screenshot" => {
                let file = value.text.clone().map(OsString::from).or_else(|| args.next());
                parsed.screenshot = Some(file.ok_or_else(|| value.bad(tr("a file")))?.into());
            }
            "show" => parsed.show_command = value.text,
            name if add_change(&mut parsed.ops, name, &value)? => {}
            // a file from the root folder, e.g. "/picture.jpg"
            _ if is_root_file(&arg) => {
                parsed.files.extend(expand_wildcards(Path::new(&arg)));
            }
            _ => return Err(unknown_option(&arg)),
        }
    }
    if colors != Colors::NONE {
        parsed.ops.push(Op::Colors(colors));
    }
    set_resize_options(&mut parsed.ops, aspect, nearest);
    Ok(parsed)
}

/// What stands behind the signs of an option. None: the argument is a file.
fn option_text(arg: &str) -> Option<&str> {
    match arg {
        "-h" => Some("help"),
        "-V" => Some("version"),
        // on Linux a slash begins a path
        _ => arg.strip_prefix("--").or_else(|| arg.strip_prefix('/').filter(|_| cfg!(windows) || !is_path(arg))),
    }
}

/// The files an argument stands for. When it begins with `-` and none is there, it was meant as an option.
fn named_files(arg: &str) -> Result<Vec<PathBuf>, String> {
    let files = expand_wildcards(Path::new(arg));
    if arg.starts_with('-') && !files.iter().any(|file| file.exists()) {
        return Err(unknown_option(arg));
    }
    Ok(files)
}

fn unknown_option(arg: &str) -> String {
    format!("{arg}: {}", tr("This option is not known."))
}

/// A file name that is no proper text. An option cannot be like that, so one that looks like an option is an error.
fn non_text_file(name: OsString) -> Result<OsString, String> {
    let text = name.to_string_lossy().into_owned();
    if text.starts_with("--") || cfg!(windows) && text.starts_with('/') {
        return Err(format!("{text}: {}", tr("This is not valid text.")));
    }
    Ok(name)
}

/// The window position and size: x, y, width and height, the size at least 1.
fn window_rect(value: &Value) -> Result<[f32; 4], String> {
    let rect: [i32; 4] = value.numbers("(x,y,w,h)", FAR)?;
    if rect[2] < 1 || rect[3] < 1 {
        return Err(value.bad("(x,y,w,h), w > 0, h > 0"));
    }
    Ok(rect.map(|number| number as f32))
}

/// The folder and the file ending for the pictures, png when no ending is given.
fn extract_option(value: &Value) -> Result<(PathBuf, String), String> {
    let expected = "(folder,ending)";
    Ok(match split_list(value.text(expected)?)[..] {
        [folder] => (folder.into(), "png".into()),
        [folder, ending] => (folder.into(), ending.into()),
        _ => return Err(value.bad(expected)),
    })
}

/// The arrangement of the pictures: "1" beside each other, "2" one below the other. The list comes first.
fn panorama_option(files: &mut Vec<PathBuf>, value: &Value) -> Result<Option<bool>, String> {
    let expected = "(1|2,files...)";
    match first_and_files(files, value.text(expected)?).as_str() {
        "1" => Ok(Some(false)),
        "2" => Ok(Some(true)),
        _ => Err(value.bad(expected)),
    }
}

/// Gives every resize the aspect ratio and the filter that the options chose.
fn set_resize_options(ops: &mut [Op], aspect: bool, nearest: bool) {
    let filter = if nearest { Filter::Nearest } else { Filter::Lanczos };
    for op in ops {
        if let Op::Resize(resize) = op {
            resize.keep_ratio |= aspect;
            resize.filter = filter;
        }
    }
}

/// "/picture.jpg" can also be a file from the root folder. On Linux it always is one, so a missing file is told as such.
fn is_root_file(arg: &str) -> bool {
    Path::new(arg).exists() || cfg!(not(windows)) && arg.starts_with('/')
}

const PAGES: &str = mark("a file for several pages: .tif or .gif");

/// The file that gets many pictures. In another format only the first would be left.
fn file_for_pages(value: &Value, file: &str) -> Result<PathBuf, String> {
    Some(PathBuf::from(file)).filter(|path| img::can_hold_several(path)).ok_or_else(|| value.bad(tr(PAGES)))
}

/// Adds a change to the pictures. False: no option for one has this name.
fn add_change(ops: &mut Vec<Op>, name: &str, value: &Value) -> Result<bool, String> {
    let side =
        |side| value.number(1.0..=LONGEST as f32).map(|width| Op::Resize(Resize { width, side, ..Default::default() }));
    ops.push(match name {
        "resize" => resize_to(value)?,
        "resize_long" => side(Side::Long)?,
        "resize_short" => side(Side::Short)?,
        "crop" => {
            let expected = "(x,y,w,h) / (x,y,w,h,0..4)";
            let with_corner = || value.numbers::<4>(expected, FAR).map(|[x, y, w, h]| [x, y, w, h, 0]);
            let [x, y, width, height, corner] = with_corner().or_else(|_| value.numbers(expected, FAR))?;
            if width < 1 || height < 1 || !(0..=4).contains(&corner) {
                return Err(value.bad(expected));
            }
            Op::CropAt { size: [width as u32, height as u32], at: [x, y], corner: corner as u8 }
        }
        "canvas" => Op::Canvas { add: value.numbers("(left,top,right,bottom)", FAR)?, back: [255; 4] },
        "autocrop" => Op::Trim(8),
        "rotate_r" => Op::Right,
        "rotate_l" => Op::Left,
        "rotate" => Op::Turn {
            degrees: value.number(f32::MIN..=f32::MAX).map_err(|_| value.bad(tr("a number of degrees")))?,
            back: [255; 4],
        },
        "hflip" => Op::FlipH,
        "vflip" => Op::FlipV,
        "gray" => Op::Gray,
        "invert" | "swap_bw" => Op::Negative(None),
        "auto" => Op::Auto,
        "sharpen" => Op::Effect(Effect::Sharpen, value.whole(1..=99)?),
        "blur" => Op::Effect(Effect::Blur, value.whole(1..=99)?),
        "effect" => effect(value)?,
        "bpp" => match value.whole(1..=32)? {
            bits @ (1 | 4 | 8) => Op::Depth { colors: 1 << bits, dither: true, gray: false },
            // what pictures have anyway
            24 | 32 => return Ok(true),
            _ => return Err(value.bad("1|4|8")),
        },
        _ => return Ok(false),
    });
    Ok(true)
}

/// Name and strength, such as "Emboss,60".
fn effect(value: &Value) -> Result<Op, String> {
    let text = value.text("Name,N")?;
    let (name, strength) = text.split_once(',').map_or((text, None), |(name, rest)| (name, Some(rest)));
    // the window has red eyes in another place
    let mut known = crate::ops::EFFECTS.iter().map(|effect| effect.0).chain([Effect::RedEye]);
    let found = known.find(|effect| format!("{effect:?}").eq_ignore_ascii_case(name.trim()));
    let effect = found.ok_or_else(|| value.bad(tr("the name of an effect, see --help")))?;
    // what each of them makes a difference of; the window offers only the usual part of it
    let range = match effect {
        Effect::Sharpen | Effect::Blur => 1..=99,
        Effect::OilPaint => 0..=255,
        Effect::Edges => 0..=5,
        Effect::Median => 3..=9,
        Effect::Emboss | Effect::RedEye => -LONGEST..=LONGEST,
        Effect::Explosion | Effect::Button3d | Effect::RainDrops => 1..=LONGEST,
        Effect::Pixelize => 2..=LONGEST,
        Effect::Sepia if strength.is_some() => {
            return Err(format!("{}: {}", value.option, tr("This effect has no strength.")));
        }
        Effect::Sepia => 1..=1,
    };
    let strength = match strength {
        Some(text) => whole(text.trim(), &range).ok_or_else(|| value.bad(whole_from(&range)))?,
        None => 20.clamp(*range.start(), *range.end()),
    };
    Ok(Op::Effect(effect, strength))
}

/// "(800,600)" or "(50p,50p)"
fn resize_to(value: &Value) -> Result<Op, String> {
    let expected = tr("(w,h) up to 60000 pixels, or percent such as (50p,50p)");
    let parts = split_list(value.text(expected)?);
    let percent = parts.iter().any(|part| part.ends_with('p'));
    let number = |part: &&str| {
        let number =
            part.strip_suffix('p').unwrap_or(part).parse().ok().filter(|side| (0.0..=LONGEST as f32).contains(side));
        // 0 follows from the other one, and "50p,600" would be 600 percent
        number.filter(|side| *side == 0.0 || part.ends_with('p') == percent)
    };
    let sides: Option<Vec<f32>> = parts.iter().map(number).collect();
    let (width, height) = match sides.as_deref() {
        Some(&[width]) => (width, 0.0),
        Some(&[width, height]) => (width, height),
        _ => return Err(value.bad(expected)),
    };
    if width == 0.0 && height == 0.0 {
        return Err(value.bad(expected));
    }
    Ok(Op::Resize(Resize { width, height, percent, keep_ratio: false, ..Default::default() }))
}

/// "/home/me/a.jpg" or "/a.jpg", but not "/convert=/home/me/*.jpg"
fn is_path(arg: &str) -> bool {
    Path::new(arg).exists() || arg.split('=').next().unwrap_or(arg)[1..].contains('/')
}

/// "(first,file,file…)": adds the files and returns the first.
fn first_and_files(files: &mut Vec<PathBuf>, value: &str) -> String {
    let parts = split_list(value);
    files.extend(parts[1..].iter().flat_map(|file| expand_wildcards(Path::new(file))));
    parts[0].to_string()
}

/// Files for `*.jpg`; Windows leaves that to the program.
fn expand_wildcards(path: &Path) -> Vec<PathBuf> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    // on Linux a name can have these characters itself
    if !name.contains(['*', '?']) || path.exists() {
        return vec![path.to_path_buf()];
    }
    let dir = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    // a folder that cannot be read is told where the files are read
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![dir.to_path_buf()] };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|file| {
            file.is_file()
                && matches_wildcard(
                    name.as_bytes(),
                    file.file_name().unwrap_or_default().to_string_lossy().to_lowercase().as_bytes(),
                )
        })
        .collect();
    files.sort();
    files
}

fn matches_wildcard(pattern: &[u8], text: &[u8]) -> bool {
    match (pattern.first(), text.first()) {
        (Some(b'*'), _) => {
            matches_wildcard(&pattern[1..], text) || (!text.is_empty() && matches_wildcard(pattern, &text[1..]))
        }
        (Some(b'?'), Some(_)) => matches_wildcard(&pattern[1..], &text[1..]),
        (Some(a), Some(b)) => a == b && matches_wildcard(&pattern[1..], &text[1..]),
        (None, None) => true,
        _ => false,
    }
}

/// A folder, or a text file with one name in each line.
fn add_folder_or_list(args: &mut Args, value: &str) -> Result<(), String> {
    let path = Path::new(value);
    if path.is_dir() {
        args.files.push(path.into());
        return Ok(());
    }
    if img::is_picture(path) {
        args.files.push(path.into());
        return Ok(());
    }
    let list = read_file_list(path).map_err(|error| {
        if path.exists() { format!("{value}: {error}") } else { format!("{value}: {} ({error})", tr(NO_FILE)) }
    });
    args.files.extend(list?);
    args.listed = true;
    Ok(())
}

pub fn read_file_list(path: &Path) -> std::io::Result<Vec<PathBuf>> {
    let data = std::fs::read(path)?;
    let text = if data.starts_with(&[0xff, 0xfe]) {
        String::from_utf16_lossy(
            &data[2..].as_chunks::<2>().0.iter().map(|pair| u16::from_le_bytes(*pair)).collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(&data).trim_start_matches('\u{feff}').to_string()
    };
    let dir = path.parent().unwrap_or(Path::new(""));
    Ok(text.lines().map(str::trim).filter(|line| !line.is_empty()).map(|line| dir.join(line)).collect())
}

impl Args {
    fn needs_no_window(&self) -> bool {
        self.convert.is_some()
            || self.info.is_some()
            || self.extract.is_some()
            || self.multitif.is_some()
            || self.append.is_some()
            || self.exit
    }

    /// The options that end at once: help, version, registration and defaults. None: none of them is given.
    fn run_command(&self) -> Option<i32> {
        if self.help {
            print(HELP);
            return Some(0);
        }
        if self.version {
            print(concat!("Pixel Panel ", env!("CARGO_PKG_VERSION")));
            return Some(0);
        }
        if let Some(enabled) = self.register {
            return Some(exit_code(
                self.silent,
                if enabled { crate::sys::register() } else { crate::sys::unregister() },
            ));
        }
        if self.defaults {
            return Some(exit_code(self.silent, crate::sys::choose_defaults()));
        }
        None
    }

    /// Does what needs no window. None: open the window.
    pub fn run(&self, rotate: bool) -> Option<i32> {
        if let Some(code) = self.run_command() {
            return Some(code);
        }
        if !self.needs_no_window() {
            return None;
        }
        let (files, folder_code) = self.all_files();
        if files.is_empty() && !self.exit {
            let found = if folder_code == 0 { Err(tr("No picture was found.").into()) } else { Ok(()) };
            return Some(folder_code.max(exit_code(self.silent, found)));
        }
        // where nothing is written, nothing can be overwritten: that saves opening each file for it
        let writes = self.convert.is_some() || self.extract.is_some();
        let sources = files.par_iter().filter(|_| writes).flat_map_iter(|file| batch::same_files(file)).collect();
        let job = Job { rotate, sources, count: files.len(), written: Mutex::default() };
        let (files_code, found) = self.run_all(&files, &job);
        let mut code = folder_code.max(files_code);
        match self.write_pages(&found.pages) {
            Ok(pages_code) => code = code.max(pages_code),
            Err(error) => return Some(exit_code(self.silent, Err(error))),
        }
        match self.info.as_deref() {
            Some("") => print(&found.infos),
            Some(path) => {
                let written = std::fs::write(path, found.infos).map_err(|error| format!("{path}: {error}"));
                code = code.max(exit_code(self.silent, written) * 2);
            }
            None => {}
        }
        Some(code)
    }

    /// The files given and those of the folders given, and the exit code: 1 when a folder cannot be read.
    fn all_files(&self) -> (Vec<PathBuf>, i32) {
        let (mut files, mut code) = (Vec::new(), 0);
        for file in &self.files {
            let found = if file.is_dir() { crate::list_folder(file) } else { Ok(vec![file.clone()]) };
            match found {
                Ok(mut found) => files.append(&mut found),
                Err(error) => code = exit_code(self.silent, Err(error)),
            }
        }
        (files, code)
    }

    /// Writes the collected pages into one file. An error means that the file to add to cannot be read.
    fn write_pages(&self, collected: &Frames) -> Result<i32, String> {
        let mut code = 0;
        for (to, append) in [(&self.multitif, false), (&self.append, true)] {
            let Some(to) = to else { continue };
            let mut pages = Vec::new();
            if append && to.exists() {
                let read = batch::load(to, 0, false).and_then(|doc| img::all_pages(&doc, false));
                pages = read.map_err(|error| batch::with_name(to, &error))?;
            }
            // both files get them
            pages.extend(collected.iter().cloned());
            if pages.is_empty() {
                // each picture that could not be read has been told
                return Ok(1);
            }
            code = code.max(exit_code(self.silent, img::save(&pages, to, &self.save_options, None)) * 2);
        }
        Ok(code)
    }

    /// Goes through all pictures, or through the one made from them. Returns the exit code.
    fn run_all(&self, files: &[PathBuf], job: &Job) -> (i32, Collected) {
        let mut all = Collected::default();
        let mut code = 0;
        let mut take = |result: Result<Collected, (i32, String)>| match result {
            Ok(mut found) => {
                all.pages.append(&mut found.pages);
                all.infos += &found.infos;
                if !self.silent && !found.notes.is_empty() {
                    tell(&found.notes);
                }
            }
            Err((worse, text)) => code = code.max(exit_code(self.silent, Err(text)) * worse),
        };
        if let Some(down) = self.panorama {
            let joined = || load_and_join(files, down, job.rotate);
            let result = caught(|| self.run_one(0, doc_without_file(joined()?, "panorama"), job));
            take(result.flatten().map_err(|error| (1, error)));
            return (code, all);
        }
        let only_info = self.info.is_some()
            && !self.one_page
            && self.ops.is_empty()
            && self.convert.is_none()
            && self.extract.is_none()
            && self.multitif.is_none()
            && self.append.is_none();
        // what a file tells without its pixels needs no memory, so all of them at once
        let from_header = |file: &PathBuf| {
            // a mistake of the program at one file does not keep the others from their turn
            let header = caught(|| img::read_header(file, job.rotate)).ok().flatten()?;
            Some(Collected { infos: describe_picture(file, &header), ..Default::default() })
        };
        let known: Vec<_> = files.par_iter().map(|file| only_info.then(|| from_header(file)).flatten()).collect();
        let unknown = files.iter().enumerate().zip(&known).filter(|(_, known)| known.is_none());
        let (places, rest): (Vec<_>, Vec<_>) = unknown.map(|((place, file), _)| (place, file.clone())).unzip();
        let run = |place: usize| {
            let (index, file) = (places[place], &rest[place]);
            let told = |error: String| batch::with_name(file, &error);
            let doc = batch::load(file, self.page, job.rotate).and_then(|doc| self.pick_page(doc));
            let doc = doc.map_err(|error| (1, told(error)))?;
            caught(|| self.run_one(index, doc, job)).flatten().map_err(|error| (2, told(error)))
        };
        // the others as many at once as fit; what all of them have to say comes in the order of the files
        let mut known = known.into_iter();
        for group in batch::groups(&rest, (!only_info).then_some(&self.ops)) {
            let results: Vec<_> = group.into_par_iter().with_max_len(1).map(run).collect();
            for result in results {
                // up to the gap that this one fills
                known.by_ref().map_while(|known| known).for_each(|known| take(Ok(known)));
                take(result);
            }
        }
        known.flatten().for_each(|known| take(Ok(known)));
        (code, all)
    }

    /// The page or frame that was asked for. Reading gives the last one instead of one that is not there.
    fn pick_page(&self, mut doc: img::Doc) -> Result<img::Doc, String> {
        if self.page >= doc.pages.max(doc.frames.len()) {
            let count = pages_in_file(&doc);
            let is_there = self.page < count;
            let no_page = || tf("There is no page {}, the file has {}.", &[&(self.page + 1), &count]);
            return Err(if is_there { tr(img::TOO_LARGE).into() } else { no_page() });
        }
        if self.one_page && doc.frames.len() > 1 {
            doc.frames = vec![doc.frames.swap_remove(self.page)];
            doc.cut_off = false;
        }
        Ok(doc)
    }

    /// Everything that is asked for one picture; `index` is its place in the list.
    fn run_one(&self, index: usize, mut doc: img::Doc, job: &Job) -> Result<Collected, String> {
        let mut found = Collected::default();
        batch::apply_ops(&mut doc.frames, &self.ops, None)?;
        if let Some(pattern) = &self.convert {
            found.notes = self.convert_to(pattern, index, &doc, job)?;
        }
        if self.info.is_some() {
            let header = img::Header {
                pages: pages_in_file(&doc),
                format: doc.format.clone(),
                size: doc.frames[0].0.dimensions(),
                bpp: doc.bpp,
                bytes: doc.bytes,
            };
            found.infos = describe_picture(&doc.path, &header);
        }
        if let Some((dir, end)) = &self.extract {
            self.extract_to(dir, end, &doc, job)?;
        }
        if self.multitif.is_some() || self.append.is_some() {
            found.pages = batch::all_frames(&doc, &self.ops, job.rotate)?;
        }
        Ok(found)
    }

    /// Returns what is worth knowing about the new file.
    fn convert_to(&self, pattern: &str, index: usize, doc: &img::Doc, job: &Job) -> Result<String, String> {
        let mut to = PathBuf::from(fill_pattern(pattern, &FileFacts::of_doc(doc, index, job.count, index as i64 + 1)));
        if to.extension().is_none() {
            to.set_extension("png");
        }
        job.claim(&to, &doc.path)?;
        if let Some(dir) = to.parent().filter(|parent| !parent.as_os_str().is_empty()) {
            create_folder(dir)?;
        }
        // a page that was asked for goes alone
        let all = (!self.one_page).then_some((&*self.ops, job.rotate));
        let missing = batch::save_from(doc, all, &to, &self.save_options, false)?.filter(|_| !self.one_page);
        Ok(missing.map_or(String::new(), |missing| format!("{}: {missing}", to.display())))
    }

    fn extract_to(&self, dir: &Path, end: &str, doc: &img::Doc, job: &Job) -> Result<(), String> {
        create_folder(dir)?;
        let place = |to: PathBuf| job.claim(&to, &doc.path).map(|()| to);
        batch::extract_pages(doc, dir, end, &self.save_options, &self.ops, job.rotate, place)
    }
}

/// One run without a window.
struct Job {
    rotate: bool,
    sources: HashSet<PathBuf>,
    count: usize,
    written: Mutex<HashSet<PathBuf>>,
}

impl Job {
    /// Keeps a name for the picture made from `source`. Fails when another picture of this run has it.
    fn claim(&self, to: &Path, source: &Path) -> Result<(), String> {
        let (ids, own): (Vec<_>, Vec<_>) = (batch::same_files(to).collect(), batch::same_files(source).collect());
        // a.png must not become a.jpg when that one is still to be converted itself
        let is_source = ids.iter().any(|id| !own.contains(id) && self.sources.contains(id));
        let mut written = lock(&self.written);
        // a.png and a.gif would both become a.jpg
        let is_written = ids.iter().any(|id| written.contains(id));
        written.extend(ids);
        if is_source || is_written {
            return Err(tf("There is already a file with the name {}.", &[&to.display()]));
        }
        Ok(())
    }
}

/// What is collected from the pictures before it is written.
#[derive(Default)]
struct Collected {
    pages: Frames,
    infos: String,
    /// what is worth knowing although it worked
    notes: String,
}

/// The pages of the file, or its frames, also those that found no room in the memory.
fn pages_in_file(doc: &img::Doc) -> usize {
    let counted = if doc.cut_off { img::read_header(&doc.path, false) } else { None };
    counted.map_or(doc.pages.max(doc.frames.len()), |header| header.pages)
}

fn describe_picture(path: &Path, header: &img::Header) -> String {
    let img::Header { format, size: (width, height), bpp, bytes, pages } = header;
    format!(
        "[{}]\nFormat = {format}\nSize = {width} x {height}, {bpp} BPP\nPages = {pages}\nBytes = {bytes}\n\n",
        path.display()
    )
}

/// To the screen, or to where the output was sent. Nobody may be there to read it any more, and `println!` would panic.
fn print(text: &str) {
    let _ = writeln!(std::io::stdout(), "{text}");
}

/// The same for what went wrong.
pub fn tell(text: &str) {
    let _ = writeln!(std::io::stderr(), "{text}");
}

fn create_folder(folder: &Path) -> Result<(), String> {
    std::fs::create_dir_all(folder).map_err(|error| format!("{}: {error}", folder.display()))
}

fn exit_code(silent: bool, result: Result<(), String>) -> i32 {
    if let Err(error) = result {
        if !silent {
            tell(&error);
        }
        return 1;
    }
    0
}

pub fn load_and_join(files: &[PathBuf], down: bool, rotate: bool) -> Result<RgbaImage, String> {
    let list: Result<Vec<RgbaImage>, String> = files
        .par_iter()
        .map(|file| {
            let mut doc = batch::load_first(file, rotate).map_err(|error| batch::with_name(file, &error))?;
            Ok(Arc::unwrap_or_clone(doc.frames.swap_remove(0).0))
        })
        .collect();
    let list = list?;
    if list.is_empty() {
        return Err(tr("No picture was found.").into());
    }
    crate::ops::panorama(&list, down).ok_or_else(|| tr("The picture would be too large.").into())
}

/// A picture that is in no file yet.
pub fn doc_without_file(picture: RgbaImage, name: &str) -> img::Doc {
    img::Doc {
        path: name.into(),
        bytes: 0,
        frames: vec![(Arc::new(picture), 0)],
        page: 0,
        pages: 1,
        format: String::new(),
        bpp: 32,
        modified: None,
        exif: None,
        load_ms: 0,
        cut_off: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Args {
        parse(args.iter().map(|text| text.to_string())).unwrap()
    }

    #[test]
    fn options() {
        let args = p(&["a.jpg", "--resize=(800,600)", "--aspectratio", "--gray", "--jpgq=95", "--convert=out/*.png"]);
        assert_eq!(
            (args.files.len(), args.ops.len(), args.save_options.quality, args.convert.as_deref()),
            (1, 2, 95, Some("out/*.png"))
        );
        assert!(
            matches!(&args.ops[0], Op::Resize(resize) if resize.keep_ratio && resize.width == 800.0 && !resize.percent)
        );
        assert!(
            matches!(&p(&["--resize=(50p,25p)"]).ops[0], Op::Resize(resize) if resize.percent && resize.height == 25.0 && !resize.keep_ratio)
        );
        assert!(matches!(&p(&["--crop=(1,2,30,40,3)"]).ops[0], Op::CropAt { size: [30, 40], at: [1, 2], corner: 3 }));
        assert_eq!(p(&["--screenshot", "x.png"]).screenshot, Some("x.png".into()));
        assert_eq!(p(&["--page=3"]).page, 2);
        let bad = ["--nonsense", "--resize=(a,b)", "--crop=(10,10)", "--resize_long=0", "--bpp=2"]
            .map(|arg| (arg, parse([arg.to_string()])));
        assert!(bad.iter().all(|(_, args)| args.is_err()), "{bad:?}");
        for option in ["resize_long", "resize_short", "resize", "rotate", "gamma", "bright", "sharpen", "jpgq", "page"]
        {
            for number in ["nan", "inf", "-inf", "1e99"] {
                assert!(parse([format!("--{option}={number}")]).is_err(), "{option} {number}");
            }
        }
        assert!(parse(["--crop=(0,0,nan,9)"]).is_err() && parse(["--canvas=1,1,1,inf"]).is_err());
        // no change is needed for the depth that pictures have anyway
        assert!(p(&["--bpp=24"]).ops.is_empty() && p(&["--bpp=32"]).ops.is_empty());
        assert!(matches!(p(&["--bpp=4"]).ops[..], [Op::Depth { colors: 16, .. }]));
        assert!(p(&["/hflip", "/fs"]).fullscreen && p(&["--version"]).version);
        assert_eq!(p(&["/convert=/out/*.png"]).convert.as_deref(), Some("/out/*.png"));
        #[cfg(not(windows))]
        assert_eq!(p(&["/gone.jpg", "/home/gone.jpg"]).files.len(), 2);
    }

    #[test]
    fn wrong_values_are_told() {
        for option in [
            "page=0",
            "page=-5",
            "page=1.5",
            "jpgq=0",
            "jpgq=101",
            "tifc=4",
            "dpi=0",
            "dpi=70000",
            "wall=5",
            "capture=4",
            "capture=9x",
            "bright=256",
            "contrast=-128",
            "gamma=0",
            "gamma=7",
            "saturation=300",
            "sharpen=0",
            "blur=100",
            "resize=(0,0)",
            "resize=(-1,5)",
            "resize=(50p,600)",
            "resize=(1,2,3)",
            "resize_long=60001",
            "convert=",
            "convert",
            "crop=(1,2)",
            "crop=(0,0,10,10,5)",
            "crop=(0,0,3000000000,100)",
            "canvas=(1,2,3)",
            "pos=(1,2)",
            "pos=(1,2,0,9)",
            "multitif=(all.png,a.jpg)",
            "append=all.jpg",
            "panorama=(7,a.jpg)",
            "extract=(a,png,b)",
            "effect=Nothing,5",
            "effect=Edges,6",
            "effect=Emboss,x",
            "effect=RainDrops,abc",
            "effect=RainDrops,0",
            "effect=Sepia,5",
            "effect=Sepia,",
            "effect=Blur,5,5",
            "bpp=1.5",
            "quatsch",
        ] {
            let error = parse([format!("--{option}")]).err();
            assert!(
                error.as_ref().is_some_and(|text| text.starts_with(&format!("--{option}: "))),
                "{option} {error:?}"
            );
        }
        assert_eq!(p(&["--multitif=(o.gif,C:/a (1),b)"]).files, [Path::new("C:/a (1)"), Path::new("b")]);
        assert!(matches!(&p(&["--resize=(0,600)"]).ops[0], Op::Resize(resize) if resize.height == 600.0));
        assert!(p(&["-h"]).help && p(&["--help"]).help && p(&["/?"]).help);
    }

    #[test]
    fn what_begins_with_a_minus_is_a_file_only_when_it_is_there() {
        for arg in ["-x", "-", "-gone.png", "-gone*.png"] {
            let error = parse([arg]).err();
            assert!(error.as_ref().is_some_and(|text| text.starts_with(&format!("{arg}: "))), "{arg} {error:?}");
        }
        assert!(p(&["-V"]).version && p(&["--updated"]) == Args::default());
        // a name without a folder is looked for where the program was started
        let file = tempfile::Builder::new().prefix("-").suffix(".png").tempfile_in(".").unwrap();
        let name = file.path().file_name().unwrap().to_str().unwrap();
        assert_eq!(p(&[name]).files, [Path::new(name)]);
        assert_eq!(p(&["gone.png"]).files, [Path::new("gone.png")]);
        #[cfg(not(windows))]
        assert_eq!(p(&["/home/me/-x.png"]).files, [Path::new("/home/me/-x.png")]);
    }

    #[test]
    fn errors_are_told_in_the_language_of_the_person() {
        let _language = crate::tests::LANGUAGE.lock();
        crate::lang::set_language("de");
        let told = [
            ("--jpgq=200", "--jpgq=200: Erwartet wird: eine ganze Zahl von 1 bis 100"),
            ("--gamma=9", "--gamma=9: Erwartet wird: eine Zahl von 0.01 bis 6.99"),
            ("--effect=Edges,9", "--effect=Edges,9: Erwartet wird: eine ganze Zahl von 0 bis 5"),
            ("--append=a.jpg", "--append=a.jpg: Erwartet wird: eine Datei für mehrere Seiten: .tif oder .gif"),
            ("--quatsch", "--quatsch: Diese Option gibt es nicht."),
        ]
        .map(|(arg, wanted)| (parse([arg]).unwrap_err(), wanted));
        crate::lang::set_language("en");
        assert!(told.iter().all(|(error, wanted)| error == wanted), "{told:?}");
    }

    #[test]
    fn the_help_fits_into_its_window() {
        let long: Vec<_> = HELP.lines().filter(|line| line.chars().count() > 97).collect();
        assert!(long.is_empty(), "{long:#?}");
    }

    #[test]
    fn effects_have_their_strength() {
        assert!(matches!(p(&["--effect=edges"]).ops[..], [Op::Effect(Effect::Edges, 5)]));
        assert!(matches!(p(&["--effect=RainDrops"]).ops[..], [Op::Effect(Effect::RainDrops, 20)]));
        assert!(matches!(p(&["--effect=RainDrops,99"]).ops[..], [Op::Effect(Effect::RainDrops, 99)]));
        for (effect, _, _, most, _) in crate::ops::EFFECTS.iter().filter(|effect| effect.0 != Effect::Sepia) {
            assert!(HELP.contains(&format!("{effect:?}")), "{effect:?}");
            let small = format!("--effect={effect:?},{most}").to_lowercase();
            assert!(
                matches!(p(&[&small]).ops[..], [Op::Effect(found, strength)] if (found, strength) == (*effect, *most))
            );
        }
    }

    #[test]
    fn names_that_are_no_text() {
        #[cfg(windows)]
        let name = |start: &str| -> OsString {
            let units: Vec<u16> = start.encode_utf16().chain([0xd800]).collect();
            std::os::windows::ffi::OsStringExt::from_wide(&units)
        };
        #[cfg(not(windows))]
        let name = |start: &str| -> OsString {
            std::os::unix::ffi::OsStringExt::from_vec([start.as_bytes(), b"\xff"].concat())
        };
        assert_eq!(parse([name("photo")]).unwrap().files, [PathBuf::from(name("photo"))]);
        assert!(parse([name("--convert=")]).is_err());
    }

    #[test]
    fn pages_are_not_lost_without_a_word() {
        let _language = crate::tests::LANGUAGE.lock();
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).display().to_string();
        let pages: Vec<_> = (1..4).map(|side| (Arc::new(RgbaImage::new(side, 9)), 50)).collect();
        for name in ["m.tif", "m.gif"] {
            img::save(&pages, at(name).as_ref(), &SaveOptions::default(), None).unwrap();
        }
        let run = |args: &[String]| parse(args).unwrap().run(true);
        let width = |name: &str, page| {
            let doc = img::load(at(name).as_ref(), page, true).unwrap();
            (doc.pages.max(doc.frames.len()), doc.frames[0].0.width())
        };
        for (source, to) in [("m.tif", "t.tif"), ("m.gif", "g.gif")] {
            // one page alone, also the first; one that is not there is told
            for page in [1, 3] {
                let args = [at(source), format!("--page={page}"), format!("--convert={}", at(to))];
                assert_eq!(run(&args), Some(0));
                assert_eq!(width(to, 0).0, 1, "{source} {page}");
            }
            let args = [at(source), "--page=4".into(), "--silent".into(), format!("--convert={}", at("no.png"))];
            assert_eq!(run(&args), Some(1));
        }
        assert!(width("t.tif", 0).1 == 3 && !Path::new(&at("no.png")).exists());
        // the other pages of a file that would be replaced
        let args = [at("m.tif"), "--page=2".into(), "--silent".into(), format!("--convert={}", at("m.tif"))];
        assert_eq!((run(&args), width("m.tif", 0).0), (Some(2), 3));
        // what goes into another format is told
        let args = parse([at("m.tif")]).unwrap();
        let doc = img::load(at("m.tif").as_ref(), 0, true).unwrap();
        let job = Job { rotate: true, sources: HashSet::new(), count: 1, written: Mutex::default() };
        assert!(
            args.convert_to(&at("m.jpg"), 0, &doc, &job)
                .unwrap()
                .ends_with("Only page 1 of 3 is saved; TIFF keeps all pages.")
        );
        assert_eq!(args.convert_to(&at("n.tif"), 0, &doc, &job).unwrap(), "");
        // a new file and one to add to get the pages both
        let args = [format!("--multitif=({},{})", at("new.tif"), at("m.gif")), format!("--append={}", at("t.tif"))];
        assert_eq!(run(&args), Some(0));
        assert_eq!((width("new.tif", 0).0, width("t.tif", 0).0), (3, 4));
        // nothing of the picture would be left
        let args = [at("m.tif"), "--silent".into(), "--crop=(99,0,5,5)".into(), format!("--convert={}", at("c.png"))];
        assert_eq!((run(&args), Path::new(&at("c.png")).exists()), (Some(2), false));
    }

    #[test]
    fn the_camera_information_can_be_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        // the smallest there is: a table with one entry, that the picture stands upright
        let exif = b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x01\0\0\0\0\0\0\0";
        let picture = (Arc::new(RgbaImage::new(20, 10)), 0);
        img::save(&[picture], &at("photo.jpg"), &SaveOptions::default(), Some(exif)).unwrap();
        for (option, name, kept) in [("--noexif", "without", false), ("--keepdate", "with", true)] {
            for ending in ["jpg", "png", "webp"] {
                let to = at(&format!("{name}.{ending}"));
                let args =
                    [at("photo.jpg").display().to_string(), option.into(), format!("--convert={}", to.display())];
                assert_eq!(parse(args).unwrap().run(true), Some(0));
                assert_eq!(img::load(&to, 0, true).unwrap().exif.is_some(), kept, "{name}.{ending}");
            }
        }
    }

    #[test]
    fn a_folder_that_cannot_be_read_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        for name in ["open", "locked"] {
            std::fs::create_dir(at(name)).unwrap();
            RgbaImage::new(9, 9).save(at(name).join("a.png")).unwrap();
        }
        if !crate::tests::lock_folder(&at("locked"), true) {
            return;
        }
        let list = at("list.txt");
        let info = format!("--info={}", list.display());
        let run = |files: &[PathBuf]| {
            let files = files.iter().map(|file| file.display().to_string());
            parse(files.chain([info.clone(), "--silent".into()])).unwrap().run(true)
        };
        // what can be read is still worked on
        let both = run(&[at("locked"), at("open")]);
        let found = std::fs::read_to_string(&list).unwrap_or_default();
        let _ = std::fs::remove_file(&list);
        let alone = [run(&[at("locked")]), run(&[at("locked/*.png")])];
        crate::tests::lock_folder(&at("locked"), false);
        assert_eq!((both, alone), (Some(1), [Some(1); 2]));
        assert!(found.contains("Size = 9 x 9") && !list.exists(), "{found}");
    }

    #[test]
    fn a_mistake_of_the_program_ends_the_file_and_not_the_run() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.png");
        img::save(&[(Arc::new(RgbaImage::new(9, 9)), 0)], &file, &SaveOptions::default(), None).unwrap();
        let to = dir.path().join("b.png").display().to_string();
        // a pixel has no tenth value
        let ops = vec![Op::Swap([9; 3])];
        let args = Args { files: vec![file], ops, convert: Some(to), silent: true, ..Default::default() };
        assert_eq!(args.run(true), Some(2));
        assert_eq!(Args { panorama: Some(true), ..args }.run(true), Some(1));
    }

    #[test]
    fn wildcards() {
        assert!(
            matches_wildcard(b"*.jpg", b"a.b.jpg")
                && matches_wildcard(b"im?_*", b"img_")
                && matches_wildcard(b"*", b"")
        );
        assert!(!matches_wildcard(b"*.jpg", b"a.jpeg") && !matches_wildcard(b"?", b""));
    }

    #[test]
    fn work_without_a_window() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        for (name, size) in [("a.png", 30), ("b.png", 40)] {
            img::save(&[(Arc::new(RgbaImage::new(size, 20)), 0)], &at(name), &SaveOptions::default(), None).unwrap();
        }
        let opt = |name: &str, value: String| format!("--{name}={value}");
        let run = |args: Vec<String>| parse(args).unwrap().run(true);
        let (folder, all) = (dir.path().display().to_string(), at("*.png").display().to_string());
        assert_eq!(
            run(vec![all.clone(), "--rotate_r".into(), opt("convert", format!("{folder}/new/$N_$W.jpg"))]),
            Some(0)
        );
        assert_eq!(image::image_dimensions(at("new/a_20.jpg")).unwrap(), (20, 30));
        assert_eq!(run(vec![opt("multitif", format!("({folder}/m.tif,{all})"))]), Some(0));
        assert_eq!(run(vec![at("a.png").display().to_string(), opt("append", format!("{folder}/m.tif"))]), Some(0));
        assert_eq!(img::load(&at("m.tif"), 0, true).unwrap().pages, 3);
        assert_eq!(run(vec![at("m.tif").display().to_string(), opt("extract", format!("({folder}/x,bmp)"))]), Some(0));
        assert!(at("x/m_003.bmp").exists());
        assert_eq!(
            run(vec![opt("panorama", format!("(1,{all})")), opt("convert", format!("{folder}/p.png"))]),
            Some(0)
        );
        assert_eq!(image::image_dimensions(at("p.png")).unwrap(), (70, 20));
        assert_eq!(run(vec!["gone.png".into(), "--silent".into(), opt("info", format!("{folder}/i.txt"))]), Some(1));
        assert_eq!(run(vec!["a.png".into()]), None);
        // a list that cannot be written is something that cannot be saved
        assert_eq!(
            run(vec![at("a.png").display().to_string(), "--silent".into(), opt("info", folder.clone())]),
            Some(2)
        );
        // a.png would replace a.jpg before that one is read
        img::save(&[(Arc::new(RgbaImage::new(50, 20)), 0)], &at("a.jpg"), &SaveOptions::default(), None).unwrap();
        let both = ["a.png", "a.jpg"].map(|name| at(name).display().to_string());
        let code = run([both.to_vec(), vec!["--silent".into(), opt("convert", format!("{folder}/*.jpg"))]].concat());
        assert_eq!((code, image::image_dimensions(at("a.jpg")).unwrap()), (Some(2), (50, 20)));
        // two pictures with one new name: the second is told and not lost without a word
        let code = run([both.to_vec(), vec!["--silent".into(), opt("convert", format!("{folder}/same.bmp"))]].concat());
        assert_eq!((code, at("same.bmp").exists()), (Some(2), true));
        // two files with one name do not take the pages from each other, and each page gets the changes
        for folder in ["one", "two"] {
            std::fs::create_dir(at(folder)).unwrap();
            std::fs::copy(at("m.tif"), at(folder).join("m.tif")).unwrap();
        }
        let page = |name: &str, page| img::load(&at(name), page, true).unwrap();
        let one = at("one/m.tif").display().to_string();
        let extract = opt("extract", format!("({folder}/y,png)"));
        let twice = vec![one.clone(), at("two/m.tif").display().to_string(), "--silent".into(), extract];
        assert_eq!(run(twice), Some(2));
        let half = "--resize=(50p,50p)".to_string();
        assert_eq!(run(vec![one.clone(), half.clone(), opt("extract", format!("({folder}/z,png)"))]), Some(0));
        assert_eq!(page("z/m_002.png", 0).frames[0].0.dimensions(), (20, 10));
        // a file with pages keeps them all when it is written over itself, or only the one that was asked for
        assert_eq!(run(vec![one.clone(), half, opt("convert", format!("{folder}/one/*.tif"))]), Some(0));
        assert_eq!((page("one/m.tif", 1).pages, page("one/m.tif", 1).frames[0].0.dimensions()), (3, (20, 10)));
        assert_eq!(run(vec![one, "--page=2".into(), opt("convert", format!("{folder}/second.tif"))]), Some(0));
        assert_eq!((page("second.tif", 0).pages, page("second.tif", 0).frames[0].0.dimensions()), (1, (20, 10)));
        // nothing found is no success
        let none = at("*.xyz").display().to_string();
        assert_eq!(run(vec![none, "--silent".into(), opt("convert", format!("{folder}/w/*.jpg"))]), Some(1));
        // the order stays that of the files
        run([both.to_vec(), vec![opt("info", format!("{folder}/order.txt"))]].concat());
        let text = std::fs::read_to_string(at("order.txt")).unwrap();
        assert!(text.find("a.png").unwrap() < text.find("a.jpg").unwrap());
        // an animation that found no room as a whole still tells how long it is
        let frames: Vec<_> = (0..5).map(|_| (Arc::new(RgbaImage::new(9, 9)), 70)).collect();
        img::save(&frames, &at("film.gif"), &SaveOptions::default(), None).unwrap();
        let mut film = page("film.gif", 0);
        assert_eq!((film.frames.len(), pages_in_file(&film)), (5, 5));
        film.frames.truncate(2);
        film.cut_off = true;
        assert_eq!(pages_in_file(&film), 5);
        // also when some of them have to be read as a whole, as those with pages, and one cannot be read
        std::fs::write(at("bad.png"), "bad").unwrap();
        let names = ["m.tif", "a.png", "bad.png", "one/m.tif", "two/m.tif", "a.jpg", "same.bmp"];
        let mixed = names.map(|name| at(name).display().to_string());
        assert_eq!(
            run([mixed.to_vec(), vec!["--silent".into(), opt("info", format!("{folder}/i.txt"))]].concat()),
            Some(1)
        );
        let text = std::fs::read_to_string(at("i.txt")).unwrap();
        let told: Vec<_> = text.lines().filter(|line| line.starts_with('[')).collect();
        let expected = names.iter().filter(|name| **name != "bad.png").map(|name| format!("[{}]", at(name).display()));
        assert_eq!(told, expected.collect::<Vec<_>>());
        // what is read from the beginning of a file is what reading all of it tells
        for file in ["a.png", "a.jpg", "same.bmp"] {
            let (header, doc) = (img::read_header(&at(file), true).unwrap(), page(file, 0));
            let size = doc.frames[0].0.dimensions();
            assert_eq!((header.format, header.size, header.bpp, header.bytes), (doc.format, size, doc.bpp, doc.bytes));
        }
        assert!(img::read_header(&at("m.tif"), true).is_none());
        // a file whose end is missing is told, though its beginning is whole
        for ending in ["png", "bmp", "webp", "qoi"] {
            let file = at(&format!("cut.{ending}"));
            img::save(&[(Arc::new(RgbaImage::new(90, 90)), 0)], &file, &SaveOptions::default(), None).unwrap();
            let info =
                || run(vec![file.display().to_string(), "--silent".into(), opt("info", format!("{folder}/i.txt"))]);
            assert!(img::read_header(&file, true).is_some() && info() == Some(0), "{ending}");
            let data = std::fs::read(&file).unwrap();
            std::fs::write(&file, &data[..data.len() - 9]).unwrap();
            assert_eq!(info(), Some(1), "{ending}");
        }
    }
}
