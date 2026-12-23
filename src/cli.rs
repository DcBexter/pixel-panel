//! The command line: `/convert=…` or `--convert=…`. What needs no window is done here.
use crate::batch::{self, FileFacts, fill_pattern};
use crate::img::{self, SaveOptions};
use crate::lang::tf;
use crate::ops::{Colors, Effect, Filter, Op, Resize, Side};
use image::RgbaImage;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const HELP: &str = "Pixel Panel: pixel-panel [files or folder] [options]    (/option or --option)

/fs  /thumbs  /title=text  /pos=(x,y,w,h)     how the window opens
/slideshow=folder or list.txt  /closeslideshow
/filelist=list.txt  /file=name  /page=N
/convert=pattern     save as; the ending gives the format, e.g. /convert=D:\\out\\*.png
                     * and $N name, ### number, $W $H size, $D folder, $T(%Y-%m-%d) date
/resize=(w,h)  /resize=(50p,50p)  /resize_long=N  /resize_short=N  /aspectratio  /resample
/crop=(x,y,w,h,corner)  /canvas=(left,top,right,bottom)  /autocrop
/rotate_r  /rotate_l  /rotate=degrees  /hflip  /vflip
/gray  /invert  /auto  /bright=N  /contrast=N  /gamma=N  /saturation=N  /sharpen=N  /blur=N  /effect=Name,N  /bpp=1|4|8
/jpgq=1..100  /tifc=0..3  /dpi=N  /keepdate
/info=list.txt       size and format of all files; without a name to the screen
/extract=(folder,ending)   all pages or frames as single files
/multitif=(out.tif,files…)  /append=out.tif  /panorama=(1|2,files…)   1 side by side, 2 below each other
/capture=0..3        screen, screen with the pointer, window in front, choose an area
/clippaste  /clipcopy  /print  /wall=0..4
/register  /unregister  /defaults    file types of this program for the current person
/silent              no messages";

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
    pub register: Option<bool>,
    pub defaults: bool,
    pub updated: bool,
    pub screenshot: Option<PathBuf>,
    /// for pictures of a state of the window
    pub show_command: Option<String>,
}

/// "(1,2,3)" or "1,2,3"
fn split_list(v: &str) -> Vec<&str> {
    v.trim().trim_start_matches('(').trim_end_matches(')').split(',').map(str::trim).collect()
}

fn parse_numbers<const N: usize>(v: &str) -> Option<[f32; N]> {
    let mut out = [0.0; N];
    for (i, t) in split_list(v).iter().take(N).enumerate() {
        out[i] = t.parse().ok()?;
    }
    Some(out)
}

pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let mut a = Args { save_options: SaveOptions { ..Default::default() }, ..Default::default() };
    let mut colors = Colors::NONE;
    let (mut aspect, mut nearest) = (false, false);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        // on Linux a slash begins a path
        let opt = arg.strip_prefix("--").or_else(|| arg.strip_prefix('/').filter(|_| cfg!(windows)));
        let Some(opt) = opt else {
            a.files.extend(expand_wildcards(Path::new(&arg)));
            continue;
        };
        let (name, v) = opt.split_once('=').map_or((opt, None), |(n, v)| (n, Some(v)));
        let v = v.map(|v| v.trim_matches('"').to_string());
        let bad = || format!("{arg}?");
        let text = || v.clone().ok_or_else(bad);
        let num = || v.as_deref().and_then(|v| v.parse::<f32>().ok()).ok_or_else(bad);
        match name.to_lowercase().as_str() {
            "fs" | "one_fs" => a.fullscreen = true,
            "thumbs" => a.thumbs = true,
            "title" => a.title = Some(text()?),
            "pos" => a.window_rect = Some(parse_numbers(&text()?).ok_or_else(bad)?),
            "slideshow" => {
                a.slideshow = true;
                add_folder_or_list(&mut a, &text()?)?;
            }
            "filelist" => add_folder_or_list(&mut a, &text()?)?,
            "file" => a.files.push(text()?.into()),
            "closeslideshow" => a.close_after = true,
            "page" => a.page = (num()? as usize).max(1) - 1,
            "convert" => a.convert = Some(text()?),
            "info" => a.info = Some(v.unwrap_or_default()),
            "extract" => {
                let t = text()?;
                let l = split_list(&t);
                a.extract = Some((l[0].into(), l.get(1).unwrap_or(&"png").to_string()));
            }
            "multitif" => a.multitif = Some(first_and_files(&mut a.files, &text()?).into()),
            "panorama" => {
                let way = first_and_files(&mut a.files, &text()?);
                a.panorama = Some(way == "2");
            }
            "append" => a.append = Some(text()?.into()),
            "resize" => {
                let t = text()?;
                let l = split_list(&t);
                let percent = l.iter().any(|n| n.ends_with('p'));
                let n =
                    |i: usize| l.get(i).map_or(Ok(0.0), |t| t.trim_end_matches('p').parse::<f32>()).map_err(|_| bad());
                a.ops.push(Op::Resize(Resize {
                    width: n(0)?,
                    height: n(1)?,
                    percent,
                    keep_ratio: false,
                    ..Default::default()
                }));
            }
            "resize_long" => a.ops.push(Op::Resize(Resize { width: num()?, side: Side::Long, ..Default::default() })),
            "resize_short" => a.ops.push(Op::Resize(Resize { width: num()?, side: Side::Short, ..Default::default() })),
            "aspectratio" => aspect = true,
            "resample" => nearest = false,
            "noresample" => nearest = true,
            "crop" => {
                let [x, y, w, h, c] = parse_numbers(&text()?).ok_or_else(bad)?;
                a.ops.push(Op::CropAt { size: [w as u32, h as u32], at: [x as i32, y as i32], corner: c as u8 });
            }
            "canvas" => a.ops.push(Op::Canvas {
                add: parse_numbers(&text()?).ok_or_else(bad)?.map(|n: f32| n as i32),
                back: [255; 4],
            }),
            "autocrop" => a.ops.push(Op::Trim(8)),
            "rotate_r" => a.ops.push(Op::Right),
            "rotate_l" => a.ops.push(Op::Left),
            "rotate" => a.ops.push(Op::Turn { degrees: num()?, back: [255; 4] }),
            "hflip" => a.ops.push(Op::FlipH),
            "vflip" => a.ops.push(Op::FlipV),
            "gray" => a.ops.push(Op::Gray),
            "invert" => a.ops.push(Op::Negative(None)),
            "auto" => a.ops.push(Op::Auto),
            "swap_bw" => a.ops.push(Op::Negative(None)),
            "bright" => colors.brightness = num()? as i32,
            "contrast" => colors.contrast = num()? as i32,
            "gamma" => colors.gamma = num()?,
            "saturation" => colors.saturation = num()? as i32,
            "sharpen" => a.ops.push(Op::Effect(Effect::Sharpen, num()? as i32)),
            "blur" => a.ops.push(Op::Effect(Effect::Blur, num()? as i32)),
            "effect" => {
                // name and strength, such as /effect=Emboss,60
                let t = text()?;
                let (name, n) = t.split_once(',').unwrap_or((&t, "20"));
                let e = serde_json::from_value(name.trim().into()).map_err(|_| bad())?;
                a.ops.push(Op::Effect(e, n.trim().parse().map_err(|_| bad())?));
            }
            "bpp" => {
                if let b @ (1 | 4 | 8) = num()? as u32 {
                    a.ops.push(Op::Depth { colors: 1 << b, dither: true, gray: false });
                }
            }
            "jpgq" => a.save_options.quality = num()? as u8,
            "tifc" => a.save_options.tiff_packing = num()? as u8,
            "dpi" => a.save_options.dpi = num()? as u16,
            "keepdate" => a.save_options.keep_date = true,
            "capture" => a.capture = Some(v.as_deref().unwrap_or("0").parse().map_err(|_| bad())?),
            "clippaste" => a.paste = true,
            "clipcopy" => a.copy = true,
            "print" => a.print = true,
            "wall" => a.wallpaper = Some(num()? as u8),
            "silent" => a.silent = true,
            "cmdexit" | "killmesoftly" => a.exit = true,
            "one" => {}
            "?" | "help" => a.help = true,
            "register" => a.register = Some(true),
            "unregister" => a.register = Some(false),
            "defaults" => a.defaults = true,
            "updated" => a.updated = true,
            "screenshot" => a.screenshot = Some(v.or_else(|| args.next()).ok_or_else(bad)?.into()),
            "show" => a.show_command = v,
            // a file from the root folder, e.g. "/picture.jpg"
            _ if Path::new(&arg).exists() => a.files.push(arg.into()),
            _ => return Err(bad()),
        }
    }
    if colors != Colors::NONE {
        a.ops.push(Op::Colors(colors));
    }
    let filter = if nearest { Filter::Nearest } else { Filter::Lanczos };
    for o in &mut a.ops {
        if let Op::Resize(r) = o {
            r.keep_ratio |= aspect;
            r.filter = filter;
        }
    }
    Ok(a)
}

/// "(first,file,file…)": adds the files and returns the first.
fn first_and_files(files: &mut Vec<PathBuf>, v: &str) -> String {
    let l = split_list(v);
    files.extend(l[1..].iter().flat_map(|f| expand_wildcards(Path::new(f))));
    l[0].to_string()
}

/// Files for `*.jpg`; Windows leaves that to the program.
fn expand_wildcards(p: &Path) -> Vec<PathBuf> {
    let name = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
    // on Linux a name can have these characters itself
    if !name.contains(['*', '?']) || p.exists() {
        return vec![p.to_path_buf()];
    }
    let dir = p.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|f| {
            f.is_file()
                && matches_wildcard(
                    name.as_bytes(),
                    f.file_name().unwrap_or_default().to_string_lossy().to_lowercase().as_bytes(),
                )
        })
        .collect();
    files.sort();
    files
}

fn matches_wildcard(p: &[u8], t: &[u8]) -> bool {
    match (p.first(), t.first()) {
        (Some(b'*'), _) => matches_wildcard(&p[1..], t) || (!t.is_empty() && matches_wildcard(p, &t[1..])),
        (Some(b'?'), Some(_)) => matches_wildcard(&p[1..], &t[1..]),
        (Some(a), Some(b)) => a == b && matches_wildcard(&p[1..], &t[1..]),
        (None, None) => true,
        _ => false,
    }
}

/// A folder, or a text file with one name in each line.
fn add_folder_or_list(a: &mut Args, v: &str) -> Result<(), String> {
    let p = Path::new(v);
    if p.is_dir() {
        a.files.push(p.into());
        return Ok(());
    }
    if img::is_picture(p) {
        a.files.push(p.into());
        return Ok(());
    }
    a.files.extend(read_file_list(p).map_err(|e| format!("{v}: {e}"))?);
    a.listed = true;
    Ok(())
}

pub fn read_file_list(p: &Path) -> std::io::Result<Vec<PathBuf>> {
    let data = std::fs::read(p)?;
    let text = if data.starts_with(&[0xff, 0xfe]) {
        String::from_utf16_lossy(
            &data[2..].as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).collect::<Vec<_>>(),
        )
    } else {
        String::from_utf8_lossy(&data).trim_start_matches('\u{feff}').to_string()
    };
    let dir = p.parent().unwrap_or(Path::new(""));
    Ok(text.lines().map(str::trim).filter(|l| !l.is_empty()).map(|l| dir.join(l)).collect())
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

    /// Does what needs no window. None: open the window.
    pub fn run(&self, rotate: bool) -> Option<i32> {
        if self.help {
            println!("{HELP}");
            return Some(0);
        }
        if let Some(on) = self.register {
            return Some(exit_code(self.silent, if on { crate::sys::register() } else { crate::sys::unregister() }));
        }
        if self.defaults {
            return Some(exit_code(self.silent, crate::sys::choose_defaults()));
        }
        if !self.needs_no_window() {
            return None;
        }
        let files: Vec<PathBuf> =
            self.files.iter().flat_map(|f| if f.is_dir() { crate::list_folder(f) } else { vec![f.clone()] }).collect();
        let sources = files.iter().map(|f| batch::same_file(f)).collect();
        let job = Job { rotate, sources, count: files.len(), written: Mutex::default() };
        let (mut code, found) = self.run_all(&files, &job);
        match self.write_pages(found.pages) {
            Ok(c) => code = code.max(c),
            Err(e) => return Some(exit_code(self.silent, Err(e))),
        }
        match self.info.as_deref() {
            Some("") => println!("{}", found.infos),
            Some(p) => {
                let written = std::fs::write(p, found.infos).map_err(|e| format!("{p}: {e}"));
                code = code.max(exit_code(self.silent, written));
            }
            None => {}
        }
        Some(code)
    }

    /// Writes the collected pages into one file. An error means that the file to add to cannot be read.
    fn write_pages(&self, mut collected: crate::Frames) -> Result<i32, String> {
        let mut code = 0;
        for (to, append) in [(&self.multitif, false), (&self.append, true)] {
            let Some(to) = to else { continue };
            let mut pages = Vec::new();
            if append && to.exists() {
                pages = img::load(to, 0, false).and_then(|d| load_all_pages(d, false))?;
            }
            pages.append(&mut collected);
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
            }
            Err((worse, text)) => code = code.max(exit_code(self.silent, Err(text)) * worse),
        };
        if let Some(down) = self.panorama {
            let joined = load_and_join(files, down, job.rotate);
            take(joined.and_then(|img| self.run_one(0, doc_without_file(img, "panorama"), job)).map_err(|e| (1, e)));
            return (code, all);
        }
        let run = |(i, file): (usize, &PathBuf)| {
            let doc = img::load(file, self.page, job.rotate).map_err(|e| (1, format!("{}: {e}", file.display())))?;
            self.run_one(i, doc, job).map_err(|e| (2, e))
        };
        // all at once, but what they have to say comes in the order of the files
        let results: Vec<_> = files.par_iter().enumerate().with_max_len(1).map(run).collect();
        results.into_iter().for_each(take);
        (code, all)
    }

    /// Everything that is asked for one picture; `i` is its place in the list.
    fn run_one(&self, i: usize, mut d: img::Doc, job: &Job) -> Result<Collected, String> {
        let mut found = Collected::default();
        batch::apply_ops(&mut d, &self.ops)?;
        if let Some(pattern) = &self.convert {
            self.convert_to(pattern, i, &d, job)?;
        }
        if self.info.is_some() {
            found.infos = describe_picture(&d);
        }
        if let Some((dir, end)) = &self.extract {
            self.extract_to(dir, end, &d, job.rotate)?;
        }
        if self.multitif.is_some() || self.append.is_some() {
            found.pages = load_all_pages(d, job.rotate)?;
        }
        Ok(found)
    }

    fn convert_to(&self, pattern: &str, i: usize, d: &img::Doc, job: &Job) -> Result<(), String> {
        let mut to = PathBuf::from(fill_pattern(pattern, &FileFacts::of_doc(d, i, job.count, i as i64 + 1)));
        if to.extension().is_none() {
            to.set_extension("png");
        }
        // a.png must not become a.jpg when that one is still to be converted itself
        let id = batch::same_file(&to);
        let is_source = id != batch::same_file(&d.path) && job.sources.contains(&id);
        // a.png and a.gif would both become a.jpg
        if is_source || !job.written.lock().unwrap().insert(id) {
            return Err(tf("There is already a file with the name {}.", &[&to.display()]));
        }
        if let Some(dir) = to.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        img::save(&d.frames, &to, &self.save_options, d.exif.as_deref())
    }

    fn extract_to(&self, dir: &Path, end: &str, d: &img::Doc, rotate: bool) -> Result<(), String> {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let stem = d.path.file_stem().unwrap_or_default().to_string_lossy();
        for page in 0..d.pages.max(d.frames.len()) {
            let frame =
                if d.pages > 1 { img::load(&d.path, page, rotate)?.frames[0].clone() } else { d.frames[page].clone() };
            img::save(&[frame], &dir.join(format!("{stem}_{:03}.{end}", page + 1)), &self.save_options, None)?;
        }
        Ok(())
    }
}

/// One run without a window.
struct Job {
    rotate: bool,
    sources: HashSet<PathBuf>,
    count: usize,
    written: Mutex<HashSet<PathBuf>>,
}

/// What is collected from the pictures before it is written.
#[derive(Default)]
struct Collected {
    pages: crate::Frames,
    infos: String,
}

fn describe_picture(d: &img::Doc) -> String {
    let (w, h) = d.frames[0].0.dimensions();
    let pages = d.pages.max(d.frames.len());
    format!(
        "[{}]\nFormat = {}\nSize = {w} x {h}, {} BPP\nPages = {pages}\nBytes = {}\n\n",
        d.path.display(),
        d.format,
        d.bpp,
        d.bytes
    )
}

fn exit_code(silent: bool, r: Result<(), String>) -> i32 {
    if let Err(e) = r {
        if !silent {
            eprintln!("{e}");
        }
        return 1;
    }
    0
}

/// All pages of a file with several.
pub fn load_all_pages(d: img::Doc, rotate: bool) -> Result<crate::Frames, String> {
    if d.pages < 2 {
        return Ok(d.frames);
    }
    (0..d.pages).map(|p| Ok(img::load(&d.path, p, rotate)?.frames.swap_remove(0))).collect()
}

pub fn load_and_join(files: &[PathBuf], down: bool, rotate: bool) -> Result<RgbaImage, String> {
    let list: Result<Vec<RgbaImage>, String> = files
        .par_iter()
        .map(|f| Ok((*img::load(f, 0, rotate).map_err(|e| format!("{}: {e}", f.display()))?.frames[0].0).clone()))
        .collect();
    crate::ops::panorama(&list?, down).ok_or_else(|| "0".into())
}

/// A picture that is in no file yet.
pub fn doc_without_file(i: RgbaImage, name: &str) -> img::Doc {
    img::Doc {
        path: name.into(),
        bytes: 0,
        frames: vec![(Arc::new(i), 0)],
        page: 0,
        pages: 1,
        format: String::new(),
        bpp: 32,
        modified: None,
        exif: None,
        load_ms: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Args {
        parse(args.iter().map(|s| s.to_string())).unwrap()
    }

    #[test]
    fn options() {
        let a = p(&["a.jpg", "--resize=(800,600)", "--aspectratio", "--gray", "--jpgq=95", "--convert=out/*.png"]);
        assert_eq!(
            (a.files.len(), a.ops.len(), a.save_options.quality, a.convert.as_deref()),
            (1, 2, 95, Some("out/*.png"))
        );
        assert!(matches!(&a.ops[0], Op::Resize(r) if r.keep_ratio && r.width == 800.0 && !r.percent));
        assert!(
            matches!(&p(&["--resize=(50p,25p)"]).ops[0], Op::Resize(r) if r.percent && r.height == 25.0 && !r.keep_ratio)
        );
        assert!(matches!(&p(&["--crop=(1,2,30,40,3)"]).ops[0], Op::CropAt { size: [30, 40], at: [1, 2], corner: 3 }));
        assert_eq!(p(&["--screenshot", "x.png"]).screenshot, Some("x.png".into()));
        assert_eq!(p(&["--page=3"]).page, 2);
        assert!(parse(["--nonsense".to_string()]).is_err() && parse(["--resize=(a,b)".to_string()]).is_err());
        #[cfg(windows)]
        assert!(p(&["/hflip", "/fs"]).fullscreen);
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
        let at = |n: &str| dir.path().join(n);
        for (n, s) in [("a.png", 30), ("b.png", 40)] {
            img::save(&[(Arc::new(RgbaImage::new(s, 20)), 0)], &at(n), &SaveOptions::default(), None).unwrap();
        }
        let opt = |name: &str, v: String| format!("--{name}={v}");
        let run = |args: Vec<String>| parse(args).unwrap().run(true);
        let (d, all) = (dir.path().display().to_string(), at("*.png").display().to_string());
        assert_eq!(run(vec![all.clone(), "--rotate_r".into(), opt("convert", format!("{d}/new/$N_$W.jpg"))]), Some(0));
        assert_eq!(image::image_dimensions(at("new/a_20.jpg")).unwrap(), (20, 30));
        assert_eq!(run(vec![opt("multitif", format!("({d}/m.tif,{all})"))]), Some(0));
        assert_eq!(run(vec![at("a.png").display().to_string(), opt("append", format!("{d}/m.tif"))]), Some(0));
        assert_eq!(img::load(&at("m.tif"), 0, true).unwrap().pages, 3);
        assert_eq!(run(vec![at("m.tif").display().to_string(), opt("extract", format!("({d}/x,bmp)"))]), Some(0));
        assert!(at("x/m_003.bmp").exists());
        assert_eq!(run(vec![opt("panorama", format!("(1,{all})")), opt("convert", format!("{d}/p.png"))]), Some(0));
        assert_eq!(image::image_dimensions(at("p.png")).unwrap(), (70, 20));
        assert_eq!(run(vec!["gone.png".into(), "--silent".into(), opt("info", format!("{d}/i.txt"))]), Some(1));
        assert_eq!(run(vec!["a.png".into()]), None);
        // a.png would replace a.jpg before that one is read
        img::save(&[(Arc::new(RgbaImage::new(50, 20)), 0)], &at("a.jpg"), &SaveOptions::default(), None).unwrap();
        let both = ["a.png", "a.jpg"].map(|n| at(n).display().to_string());
        let code = run([both.to_vec(), vec!["--silent".into(), opt("convert", format!("{d}/*.jpg"))]].concat());
        assert_eq!((code, image::image_dimensions(at("a.jpg")).unwrap()), (Some(2), (50, 20)));
        // two pictures with one new name: the second is told and not lost without a word
        let code = run([both.to_vec(), vec!["--silent".into(), opt("convert", format!("{d}/same.bmp"))]].concat());
        assert_eq!((code, at("same.bmp").exists()), (Some(2), true));
        // the order stays that of the files
        run([both.to_vec(), vec![opt("info", format!("{d}/order.txt"))]].concat());
        let text = std::fs::read_to_string(at("order.txt")).unwrap();
        assert!(text.find("a.png").unwrap() < text.find("a.jpg").unwrap());
    }
}
