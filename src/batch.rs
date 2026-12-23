//! Many files at once: converting and renaming, and the patterns for names and texts.
use crate::img::{self, Doc, SaveOptions};
use crate::lang::{tf, tr};
use crate::ops::{Colors, Effect, Op, Resize, Text};
use chrono::{DateTime, Local};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::time::SystemTime;

/// What a pattern can tell about a file.
pub struct FileFacts<'a> {
    pub path: &'a Path,
    /// the picture, when it is known already
    pub doc: Option<&'a Doc>,
    pub size: (u32, u32),
    /// place in the list and length of it
    pub index: usize,
    pub count: usize,
    /// what `###` becomes
    pub number: i64,
}

impl<'a> FileFacts<'a> {
    pub fn of_doc(doc: &'a Doc, index: usize, count: usize, number: i64) -> Self {
        Self { path: &doc.path, doc: Some(doc), size: doc.frames[0].0.dimensions(), index, count, number }
    }
}

fn format_date(t: Option<SystemTime>, format: &str) -> String {
    let Some(t) = t else { return String::new() };
    let items: Vec<_> = chrono::format::StrftimeItems::new(format).collect();
    if items.contains(&chrono::format::Item::Error) {
        return format.to_string();
    }
    DateTime::<Local>::from(t).format_with_items(items.iter()).to_string()
}

pub fn file_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.2} MB", bytes as f64 / 1_048_576.0),
    }
}

/// Fills in `*`, `###`, `$N`, `$F`, `$D`, `$W`, `$H`, `$B`, `$S`, `$X`, `$T(format)`, `$U(format)` and `$E36867`.
pub fn fill_pattern(pattern: &str, a: &FileFacts) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        match c {
            '*' => out += &file_stem(a.path),
            '#' => {
                let more = rest.len() - rest.trim_start_matches('#').len();
                rest = &rest[more..];
                out += &format!("{:0w$}", a.number, w = more + 1);
            }
            '$' => {
                let Some(k) = rest.chars().next() else {
                    out.push('$');
                    break;
                };
                rest = &rest[k.len_utf8()..];
                out += &pattern_field(k, &mut rest, a);
            }
            c => out.push(c),
        }
    }
    out
}

fn file_stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// What `$` and this letter stand for. Takes from `rest` what belongs to it.
fn pattern_field(letter: char, rest: &mut &str, a: &FileFacts) -> String {
    const USUAL: &str = "%Y-%m-%d %H:%M:%S";
    match letter {
        'N' => file_stem(a.path),
        'F' => a.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        'D' => {
            let mut d = a.path.parent().unwrap_or(Path::new("")).to_string_lossy().into_owned();
            if !d.is_empty() && !d.ends_with(std::path::is_separator) {
                d.push(std::path::MAIN_SEPARATOR);
            }
            d
        }
        'W' => a.size.0.to_string(),
        'H' => a.size.1.to_string(),
        'B' => a.doc.map_or(32, |d| d.bpp).to_string(),
        'S' => {
            let n = a.doc.map(|d| d.bytes).or_else(|| Some(std::fs::metadata(a.path).ok()?.len()));
            file_size(n.unwrap_or(0))
        }
        'X' => format!("{}/{}", a.index + 1, a.count),
        'T' => {
            let f = in_brackets(rest).unwrap_or(USUAL);
            let t = a.doc.map_or_else(|| std::fs::metadata(a.path).and_then(|m| m.modified()).ok(), |d| d.modified);
            format_date(t, f)
        }
        'U' => format_date(Some(SystemTime::now()), in_brackets(rest).unwrap_or(USUAL)),
        'E' => {
            let (tag, after) = rest.split_at(rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len());
            *rest = after;
            // the one entry people use: when the picture was taken
            if tag == "36867" { img::date_taken(a.path).unwrap_or_default().replace(':', "-") } else { String::new() }
        }
        '$' => "$".into(),
        c => format!("${c}"),
    }
}

/// The format in brackets at the beginning of `rest`, which then goes on behind it.
fn in_brackets<'a>(rest: &mut &'a str) -> Option<&'a str> {
    let (inside, after) = rest.strip_prefix('(')?.split_once(')')?;
    *rest = after;
    Some(inside)
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Mode {
    Convert,
    ConvertRename,
    Rename,
}

/// The changes to each picture, in the order they are made.
#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Changes {
    pub on: bool,
    pub crop: bool,
    pub crop_size: [u32; 2],
    pub crop_at: [i32; 2],
    pub crop_corner: u8,
    pub trim: bool,
    pub resize: bool,
    pub size: Resize,
    /// quarters to the right
    #[serde(alias = "turn")]
    pub quarter_turns: u8,
    pub flip_h: bool,
    pub flip_v: bool,
    pub auto: bool,
    pub gray: bool,
    pub negative: bool,
    pub colors: Colors,
    pub sharpen: i32,
    pub blur: i32,
    /// 0 leaves them
    #[serde(alias = "depth")]
    pub color_count: u16,
    pub canvas: bool,
    #[serde(alias = "add")]
    pub canvas_margins: [i32; 4],
    #[serde(alias = "back")]
    pub background: [u8; 4],
    pub text: bool,
    #[serde(alias = "write")]
    pub text_options: Text,
    pub overlay: PathBuf,
    pub overlay_corner: u8,
    pub overlay_percent: u8,
}

impl Default for Changes {
    fn default() -> Self {
        Self {
            on: false,
            crop: false,
            crop_size: [800, 600],
            crop_at: [0; 2],
            crop_corner: 0,
            trim: false,
            resize: false,
            size: Resize::default(),
            quarter_turns: 0,
            flip_h: false,
            flip_v: false,
            auto: false,
            gray: false,
            negative: false,
            colors: Colors::NONE,
            sharpen: 0,
            blur: 0,
            color_count: 0,
            canvas: false,
            canvas_margins: [0; 4],
            background: [255; 4],
            text: false,
            text_options: Text::default(),
            overlay: PathBuf::new(),
            overlay_corner: 3,
            overlay_percent: 100,
        }
    }
}

impl Changes {
    pub fn ops(&self) -> Vec<Op> {
        if !self.on {
            return Vec::new();
        }
        let crop = Op::CropAt { size: self.crop_size, at: self.crop_at, corner: self.crop_corner };
        let depth = Op::Depth { colors: self.color_count.max(2), dither: true, gray: false };
        let overlay = Op::Overlay {
            file: self.overlay.clone(),
            corner: self.overlay_corner,
            at: [20; 2],
            percent: self.overlay_percent,
        };
        let turn = [Op::Half, Op::Right, Op::Half, Op::Left][self.quarter_turns as usize % 4].clone();
        [
            (self.crop, crop),
            (self.trim, Op::Trim(8)),
            (self.resize, Op::Resize(self.size.clone())),
            (self.quarter_turns > 0, turn),
            (self.flip_h, Op::FlipH),
            (self.flip_v, Op::FlipV),
            (self.auto, Op::Auto),
            (self.colors != Colors::NONE, Op::Colors(self.colors)),
            (self.gray, Op::Gray),
            (self.negative, Op::Negative(None)),
            (self.blur > 0, Op::Effect(Effect::Blur, self.blur)),
            (self.sharpen > 0, Op::Effect(Effect::Sharpen, self.sharpen)),
            (self.canvas, Op::Canvas { add: self.canvas_margins, back: self.background }),
            (self.text && !self.text_options.text.is_empty(), Op::Text(self.text_options.clone())),
            (!self.overlay.as_os_str().is_empty(), overlay),
            (self.color_count > 0, depth),
        ]
        .into_iter()
        .filter_map(|(on, op)| on.then_some(op))
        .collect()
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Batch {
    pub mode: Mode,
    /// empty: the folder of each file
    pub folder: PathBuf,
    pub format: String,
    pub save: SaveOptions,
    pub pattern: String,
    #[serde(alias = "first")]
    pub first_number: i64,
    #[serde(alias = "step")]
    pub number_step: i64,
    pub changes: Changes,
    pub overwrite: bool,
    #[serde(alias = "delete")]
    pub delete_originals: bool,
    pub keep_date: bool,
}

impl Default for Batch {
    fn default() -> Self {
        Self {
            mode: Mode::Convert,
            folder: PathBuf::new(),
            format: "jpg".into(),
            save: SaveOptions::default(),
            pattern: "image_###".into(),
            first_number: 1,
            number_step: 1,
            changes: Changes::default(),
            overwrite: false,
            delete_originals: false,
            keep_date: true,
        }
    }
}

/// How far it is, read while it runs.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicUsize,
    pub stop: AtomicBool,
    pub failed: AtomicUsize,
    pub report: Mutex<Vec<String>>,
}

/// What stays the same for all files of one run.
struct Run {
    ops: Vec<Op>,
    rotate: bool,
    count: usize,
    sources: HashSet<PathBuf>,
    /// the names given out already
    used_names: Mutex<HashSet<PathBuf>>,
}

/// Equal for two spellings of one file. Windows takes `A.JPG` and `a.jpg` for the same.
pub fn same_file(p: &Path) -> PathBuf {
    let full = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    if cfg!(windows) { full.to_string_lossy().to_lowercase().into() } else { full }
}

impl Batch {
    /// The new name of a file.
    pub fn target(&self, file: &Path, doc: Option<&Doc>, size: (u32, u32), index: usize, count: usize) -> PathBuf {
        let mut name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if self.mode != Mode::Convert {
            let number = self.first_number + index as i64 * self.number_step;
            let text = fill_pattern(&self.pattern, &FileFacts { path: file, doc, size, index, count, number });
            // a pattern can make subfolders, but no characters which are not allowed
            name = text.chars().map(|c| if "<>:\"|?*".contains(c) { '-' } else { c }).collect();
        }
        let end = if self.mode == Mode::Rename {
            file.extension().unwrap_or_default().to_string_lossy().into_owned()
        } else {
            self.format.clone()
        };
        let folder =
            if self.folder.as_os_str().is_empty() { file.parent().unwrap_or(Path::new("")) } else { &self.folder };
        // a name from a pattern must not lead out of the folder
        let name = name.replace("..", "_");
        folder.join(format!("{}.{end}", name.trim_start_matches(['/', '\\', ' '])))
    }

    pub fn run(&self, files: &[PathBuf], rotate: bool, p: &Progress) {
        let run = Run {
            ops: self.changes.ops(),
            rotate,
            count: files.len(),
            sources: files.iter().map(|f| same_file(f)).collect(),
            used_names: Mutex::default(),
        };
        let one = |(i, file): (usize, &PathBuf)| {
            if p.stop.load(Relaxed) {
                return;
            }
            let r = self.process_file(file, i, &run);
            let line = match r {
                Ok(to) => format!("{} {} {}", file.display(), egui_phosphor::regular::ARROW_RIGHT, to.display()),
                Err(e) => {
                    p.failed.fetch_add(1, Relaxed);
                    format!("{} {}: {e}", tr("Error:"), file.display())
                }
            };
            p.report.lock().unwrap().push(line);
            p.done.fetch_add(1, Relaxed);
        };
        if self.mode == Mode::Rename {
            // one after the other, or numbers could be given out in the wrong order
            files.iter().enumerate().for_each(one);
        } else {
            files.par_iter().enumerate().with_max_len(1).for_each(one);
        }
    }

    /// The name itself, or with a number behind it when a file or another picture of this run has it.
    fn free_name(&self, file: &Path, plain: PathBuf, run: &Run) -> PathBuf {
        let mut taken = run.used_names.lock().unwrap();
        let source = same_file(file);
        let mut to = plain.clone();
        for k in 2.. {
            let id = same_file(&to);
            let own = id == source;
            let free = if self.mode == Mode::Rename {
                own || !to.exists()
            } else {
                // replaces a picture only when that is allowed, and never another one of this run
                !to.exists() || (self.overwrite && (own || !run.sources.contains(&id)))
            };
            if free && taken.insert(id) {
                break;
            }
            let end = plain.extension().unwrap_or_default().to_string_lossy();
            to = plain.with_file_name(format!("{} ({k}).{end}", file_stem(&plain)));
        }
        to
    }

    fn process_file(&self, file: &Path, i: usize, run: &Run) -> Result<PathBuf, String> {
        let needs_size = ["$W", "$H", "$B"].iter().any(|k| self.pattern.contains(k));
        let mut doc =
            if self.mode != Mode::Rename || needs_size { Some(img::load(file, 0, run.rotate)?) } else { None };
        if let Some(d) = doc.as_mut().filter(|_| self.mode != Mode::Rename) {
            apply_ops(d, &run.ops)?;
        }
        let size = doc.as_ref().map_or((0, 0), |d| d.frames[0].0.dimensions());
        let to = self.free_name(file, self.target(file, doc.as_ref(), size, i, run.count), run);
        if let Some(d) = to.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        if self.mode == Mode::Rename {
            return std::fs::rename(file, &to).map(|()| to).map_err(|e| e.to_string());
        }
        let d = doc.ok_or("?")?;
        img::save(&d.frames, &to, &self.save, d.exif.as_deref())?;
        if let Some(t) = d.modified.filter(|_| self.keep_date) {
            img::set_date(&to, t);
        }
        if self.delete_originals && same_file(&to) != same_file(file) {
            trash::delete(file).map_err(|e| tf("saved, but the original could not be deleted: {}", &[&e]))?;
        }
        Ok(to)
    }
}

/// Makes the changes to every frame.
pub fn apply_ops(d: &mut Doc, ops: &[Op]) -> Result<(), String> {
    if !ops.is_empty() {
        for (f, _) in &mut d.frames {
            let i = std::sync::Arc::make_mut(f);
            ops.iter().try_for_each(|o| o.run(i, None))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn about(path: &Path) -> FileFacts<'_> {
        FileFacts { path, doc: None, size: (640, 480), index: 4, count: 12, number: 7 }
    }

    #[test]
    fn patterns() {
        let p = Path::new("album").join("sea side.jpg");
        let sep = std::path::MAIN_SEPARATOR;
        for (pattern, want) in [
            ("*_x", "sea side_x".to_string()),
            ("img_###", "img_007".into()),
            ("$D$F  $X", format!("album{sep}sea side.jpg  5/12")),
            ("$N $Wx$H #", "sea side 640x480 7".into()),
            ("100$$ $q $", "100$ $q $".into()),
            ("$T(%Y)", String::new()),
            ("$U(%Q", "x".into()),
        ] {
            let got = fill_pattern(pattern, &about(&p));
            if want != "x" {
                assert_eq!(got, want, "{pattern}");
            }
        }
        assert_eq!(fill_pattern("$U(%Y)", &about(&p)), Local::now().format("%Y").to_string());
        assert_eq!(fill_pattern("$U(%&)", &about(&p)), "%&");
        assert_eq!([500, 2048, 3 << 20].map(file_size), ["500 B", "2.0 KB", "3.00 MB"]);
    }

    fn pictures(dir: &Path, n: u32) -> Vec<PathBuf> {
        (0..n)
            .map(|i| {
                let p = dir.join(format!("p{i}.png"));
                img::save(&[(Arc::new(image::RgbaImage::new(40 + i, 20)), 0)], &p, &SaveOptions::default(), None)
                    .unwrap();
                p
            })
            .collect()
    }

    #[test]
    fn converting_many() {
        let dir = tempfile::tempdir().unwrap();
        let files = pictures(dir.path(), 5);
        let mut b = Batch { folder: dir.path().join("out/deep"), ..Default::default() };
        b.changes.on = true;
        b.changes.resize = true;
        b.changes.size = Resize { width: 50.0, percent: true, ..Default::default() };
        let p = Progress::default();
        b.run(&files, true, &p);
        assert_eq!((p.done.load(Relaxed), p.failed.load(Relaxed)), (5, 0), "{:?}", p.report);
        assert_eq!(image::image_dimensions(dir.path().join("out/deep/p2.jpg")).unwrap(), (21, 10));
        // the second time nothing is overwritten
        b.run(&files, true, &p);
        assert!(dir.path().join("out/deep/p2 (2).jpg").exists());
        // and one name for all does not lose any
        b.mode = Mode::ConvertRename;
        b.pattern = "../same".into();
        b.run(&files, true, &p);
        assert!(dir.path().join("out/deep/_/same (5).jpg").exists());
    }

    #[test]
    fn overwriting_spares_the_other_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let at = |n: &str| dir.path().join(n);
        let files = [at("a.png"), at("a.jpg"), at("B.JPG")];
        for (f, side) in files.iter().zip([10, 20, 30]) {
            let img = Arc::new(image::RgbaImage::new(side, side));
            img::save(&[(img, 0)], f, &SaveOptions::default(), None).unwrap();
        }
        // `delete` must not take away what was just saved in the place of the original
        let mut b = Batch { overwrite: true, delete_originals: true, ..Default::default() };
        let p = Progress::default();
        // on Linux B.JPG and B.jpg are two files
        b.run(if cfg!(windows) { &files[1..] } else { &files[1..2] }, true, &p);
        b.delete_originals = false;
        b.run(&[files[0].clone(), files[1].clone()], true, &Progress::default());
        assert_eq!(p.failed.load(Relaxed), 0, "{:?}", p.report);
        let side = |n: &str| image::image_dimensions(at(n)).unwrap().0;
        assert_eq!((side("a.jpg"), side("a (2).jpg"), side("B.JPG")), (20, 10, 30));
    }

    #[test]
    fn renaming_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = pictures(dir.path(), 4);
        files.push(dir.path().join("gone.png"));
        let b =
            Batch { mode: Mode::Rename, pattern: "p#".into(), first_number: 1, overwrite: true, ..Default::default() };
        let p = Progress::default();
        b.run(&files, true, &p);
        assert_eq!(p.failed.load(Relaxed), 1);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 4);
    }
}
