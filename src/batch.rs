//! Many files at once: converting and renaming, and the patterns for names and texts.
use crate::img::{self, Doc, SaveOptions};
use crate::lang::{tf, tr};
use crate::ops::{Colors, Effect, Op, Resize, Text};
use chrono::{DateTime, Local};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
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

fn format_date(time: Option<SystemTime>, format: &str) -> String {
    let Some(time) = time else { return String::new() };
    let items: Vec<_> = chrono::format::StrftimeItems::new(format).collect();
    if items.contains(&chrono::format::Item::Error) {
        return format.to_string();
    }
    DateTime::<Local>::from(time).format_with_items(items.iter()).to_string()
}

pub fn file_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.2} MB", bytes as f64 / 1_048_576.0),
    }
}

/// Fills in `*`, `###`, `$N`, `$F`, `$D`, `$W`, `$H`, `$B`, `$S`, `$X`, `$T(format)`, `$U(format)` and `$E36867`.
pub fn fill_pattern(pattern: &str, facts: &FileFacts) -> String {
    let mut out = String::new();
    let mut rest = pattern;
    while let Some(character) = rest.chars().next() {
        rest = &rest[character.len_utf8()..];
        match character {
            '*' => out += &file_stem(facts.path),
            '#' => {
                let more = rest.len() - rest.trim_start_matches('#').len();
                rest = &rest[more..];
                out += &format!("{:0w$}", facts.number, w = more + 1);
            }
            '$' => {
                let Some(letter) = rest.chars().next() else {
                    out.push('$');
                    break;
                };
                rest = &rest[letter.len_utf8()..];
                out += &pattern_field(letter, &mut rest, facts);
            }
            character => out.push(character),
        }
    }
    out
}

fn file_stem(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

/// What `$` and this letter stand for. Takes from `rest` what belongs to it.
fn pattern_field(letter: char, rest: &mut &str, facts: &FileFacts) -> String {
    const USUAL: &str = "%Y-%m-%d %H:%M:%S";
    match letter {
        'N' => file_stem(facts.path),
        'F' => facts.path.file_name().unwrap_or_default().to_string_lossy().into_owned(),
        'D' => {
            let mut directory = facts.path.parent().unwrap_or(Path::new("")).to_string_lossy().into_owned();
            if !directory.is_empty() && !directory.ends_with(std::path::is_separator) {
                directory.push(std::path::MAIN_SEPARATOR);
            }
            directory
        }
        'W' => facts.size.0.to_string(),
        'H' => facts.size.1.to_string(),
        'B' => facts.doc.map_or(32, |doc| doc.bpp).to_string(),
        'S' => {
            let bytes = facts.doc.map(|doc| doc.bytes).or_else(|| Some(std::fs::metadata(facts.path).ok()?.len()));
            file_size(bytes.unwrap_or(0))
        }
        'X' => format!("{}/{}", facts.index + 1, facts.count),
        'T' => {
            let date_format = in_brackets(rest).unwrap_or(USUAL);
            let modified = facts.doc.map_or_else(
                || std::fs::metadata(facts.path).and_then(|file_metadata| file_metadata.modified()).ok(),
                |doc| doc.modified,
            );
            format_date(modified, date_format)
        }
        'U' => format_date(Some(SystemTime::now()), in_brackets(rest).unwrap_or(USUAL)),
        'E' => {
            let (tag, after) =
                rest.split_at(rest.len() - rest.trim_start_matches(|character: char| character.is_ascii_digit()).len());
            *rest = after;
            // the one entry people use: when the picture was taken
            if tag == "36867" {
                img::date_taken(facts.path).unwrap_or_default().replace(':', "-")
            } else {
                String::new()
            }
        }
        '$' => "$".into(),
        character => format!("${character}"),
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

/// How many pictures can be worked on at once: reading, changing and saving takes up to 16 bytes for a pixel. `free` is
/// the memory nobody uses, of which half may be taken.
fn pictures_at_once(free: u64, largest_pixels: u64, threads: usize) -> usize {
    (free / 2 / largest_pixels.saturating_mul(16).max(1)).clamp(1, threads as u64) as usize
}

/// How many of these files to work on before the next ones follow: all, unless they are so large that as many as there
/// are cores would not fit into the memory.
pub fn group_size(files: &[PathBuf]) -> usize {
    let pixels = |file: &PathBuf| image::image_dimensions(file).map_or(0, |size| size.0 as u64 * size.1 as u64);
    let largest = files.par_iter().map(pixels).max().unwrap_or(0);
    let threads = rayon::current_num_threads();
    let at_once = crate::sys::free_memory().map_or(threads, |free| pictures_at_once(free, largest, threads));
    if at_once < threads { at_once } else { files.len().max(1) }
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
pub fn same_file(path: &Path) -> PathBuf {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if cfg!(windows) { full.to_string_lossy().to_lowercase().into() } else { full }
}

impl Batch {
    /// The new name of a file.
    pub fn target(&self, file: &Path, doc: Option<&Doc>, size: (u32, u32), index: usize, count: usize) -> PathBuf {
        let mut name = file.file_stem().unwrap_or_default().to_string_lossy().into_owned();
        if self.mode != Mode::Convert {
            let number = self.first_number + index as i64 * self.number_step;
            // a name is always inside the folder, so that one at the beginning says nothing new
            let pattern = self.pattern.strip_prefix("$D").unwrap_or(&self.pattern);
            let text = fill_pattern(pattern, &FileFacts { path: file, doc, size, index, count, number });
            // a pattern can make subfolders, but no characters which are not allowed
            name = text.chars().map(|character| if "<>:\"|?*".contains(character) { '-' } else { character }).collect();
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

    pub fn run(&self, files: &[PathBuf], rotate: bool, progress: &Progress) {
        let run = Run {
            ops: self.changes.ops(),
            rotate,
            count: files.len(),
            sources: files.iter().map(|file| same_file(file)).collect(),
            used_names: Mutex::default(),
        };
        let tell = |file: &Path, result: Result<PathBuf, String>| {
            let line = match result {
                Ok(to) => format!("{} {} {}", file.display(), rust_bausteine::look::icon::ARROW_RIGHT, to.display()),
                Err(error) => {
                    progress.failed.fetch_add(1, Relaxed);
                    format!("{} {}: {error}", tr("Error:"), file.display())
                }
            };
            progress.report.lock().unwrap().push(line);
            progress.done.fetch_add(1, Relaxed);
        };
        if self.mode == Mode::Rename {
            return self.rename_all(files, &run, progress, tell);
        }
        let size = group_size(files);
        for (group, some) in files.chunks(size).enumerate() {
            some.par_iter().enumerate().with_max_len(1).for_each(|(place, file)| {
                if !progress.stop.load(Relaxed) {
                    tell(file, self.convert_file(file, group * size + place, &run));
                }
            });
        }
    }

    /// Gives all files their new names. One that another file of the run still has gets free first, so that p1, p2, p3
    /// can become p2, p3, p4.
    fn rename_all(
        &self,
        files: &[PathBuf],
        run: &Run,
        progress: &Progress,
        tell: impl Fn(&Path, Result<PathBuf, String>),
    ) {
        let needs_size = ["$W", "$H", "$B"].iter().any(|field| self.pattern.contains(field));
        let new_name = |(index, file): (usize, &PathBuf)| {
            let doc = if needs_size { Some(img::load(file, 0, run.rotate)?) } else { None };
            let size = doc.as_ref().map_or((0, 0), |picture| picture.frames[0].0.dimensions());
            Ok(self.free_name(file, self.target(file, doc.as_ref(), size, index, run.count), run))
        };
        // one after the other, or numbers could be given out in the wrong order
        let targets: Vec<Result<PathBuf, String>> = files.iter().enumerate().map(new_name).collect();
        let wanted = |index: usize| targets[index].as_ref().ok().map(|to| same_file(to));
        let mut waiting: HashMap<PathBuf, usize> =
            files.iter().enumerate().map(|(index, file)| (same_file(file), index)).collect();
        let mut done = vec![false; files.len()];
        for first in 0..files.len() {
            if done[first] {
                continue;
            }
            if progress.stop.load(Relaxed) {
                return;
            }
            // this file, the one whose name it wants, the one whose name that one wants …
            waiting.remove(&same_file(&files[first]));
            let (mut chain, mut last) = (vec![first], first);
            while let Some(next) = wanted(last).and_then(|name| waiting.remove(&name)) {
                chain.push(next);
                last = next;
            }
            // the last one wants the name of the first, which steps aside
            let mut from = files[first].clone();
            if last != first && wanted(last) == Some(same_file(&from)) {
                let aside = from.with_added_extension(format!("{}.part", std::process::id()));
                if std::fs::rename(&from, &aside).is_ok() {
                    from = aside;
                }
            }
            for index in chain.into_iter().rev() {
                done[index] = true;
                let file = &files[index];
                let now = if index == first { &from } else { file };
                tell(file, targets[index].clone().and_then(|to| rename(now, file, to)));
            }
        }
    }

    /// The name itself, or with a number behind it when a file or another picture of this run has it.
    fn free_name(&self, file: &Path, plain: PathBuf, run: &Run) -> PathBuf {
        let mut taken = run.used_names.lock().unwrap();
        let source = same_file(file);
        let mut to = plain.clone();
        for copy_number in 2.. {
            let id = same_file(&to);
            let own = id == source;
            let free = if self.mode == Mode::Rename {
                // the others of this run are about to give their names away
                !to.exists() || run.sources.contains(&id)
            } else {
                // replaces a picture only when that is allowed, and never another one of this run
                !to.exists() || (self.overwrite && (own || !run.sources.contains(&id)))
            };
            if free && taken.insert(id) {
                break;
            }
            let end = plain.extension().unwrap_or_default().to_string_lossy();
            to = plain.with_file_name(format!("{} ({copy_number}).{end}", file_stem(&plain)));
        }
        to
    }

    fn convert_file(&self, file: &Path, index: usize, run: &Run) -> Result<PathBuf, String> {
        let mut picture = img::load(file, 0, run.rotate)?;
        apply_ops(&mut picture.frames, &run.ops)?;
        let size = picture.frames[0].0.dimensions();
        let to = self.free_name(file, self.target(file, Some(&picture), size, index, run.count), run);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let frames = frames_for(&to, &picture, &run.ops, run.rotate)?;
        img::save(&frames, &to, &self.save, picture.exif.as_deref())?;
        if let Some(time) = picture.modified.filter(|_| self.keep_date) {
            img::set_date(&to, time);
        }
        if self.delete_originals && same_file(&to) != same_file(file) {
            trash::delete(file).map_err(|error| tf("saved, but the original could not be deleted: {}", &[&error]))?;
        }
        Ok(to)
    }
}

/// Gives a file its new name, unless another one has it. `now` is where the file is at the moment.
fn rename(now: &Path, file: &Path, to: PathBuf) -> Result<PathBuf, String> {
    let result = if to.exists() && same_file(&to) != same_file(file) {
        Err(tf("There is already a file with the name {}.", &[&to.display()]))
    } else {
        std::fs::create_dir_all(to.parent().unwrap_or(Path::new("")))
            .and_then(|()| std::fs::rename(now, &to))
            .map_err(|error| error.to_string())
    };
    match result {
        Ok(()) => Ok(to),
        // back from where it stepped aside, or at least a word on where it is
        Err(error) if now != file && (file.exists() || std::fs::rename(now, file).is_err()) => {
            Err(format!("{error} ({})", now.display()))
        }
        Err(error) => Err(error),
    }
}

/// Makes the changes to every frame.
pub fn apply_ops(frames: &mut crate::Frames, ops: &[Op]) -> Result<(), String> {
    if !ops.is_empty() {
        for (frame, _) in frames {
            let picture = Arc::make_mut(frame);
            ops.iter().try_for_each(|op| op.run(picture, None))?;
        }
    }
    Ok(())
}

/// What a file with this name gets: a TIFF all pages with the changes, any other one what is in `doc`, where the changes
/// are made already.
pub fn frames_for(to: &Path, doc: &Doc, ops: &[Op], rotate: bool) -> Result<crate::Frames, String> {
    doc.check_whole(to)?;
    if doc.pages < 2 || !img::is_tiff(to) {
        return Ok(doc.frames.clone());
    }
    let mut pages = img::all_pages(doc, rotate)?;
    apply_ops(&mut pages, ops)?;
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(path: &Path) -> FileFacts<'_> {
        FileFacts { path, doc: None, size: (640, 480), index: 4, count: 12, number: 7 }
    }

    #[test]
    fn patterns() {
        let path = Path::new("album").join("sea side.jpg");
        let sep = std::path::MAIN_SEPARATOR;
        for (pattern, want) in [
            ("*_x", "sea side_x".to_string()),
            ("img_###", "img_007".into()),
            ("$D$F  $X", format!("album{sep}sea side.jpg  5/12")),
            ("$N $Wx$H #", "sea side 640x480 7".into()),
            ("100$$ $q $", "100$ $q $".into()),
            ("$T(%Y)", String::new()),
        ] {
            assert_eq!(fill_pattern(pattern, &about(&path)), want, "{pattern}");
        }
        // without the closing bracket the text stays as it is
        assert!(fill_pattern("$U(%Q", &about(&path)).ends_with("(%Q"));
        assert_eq!(fill_pattern("$U(%Y)", &about(&path)), Local::now().format("%Y").to_string());
        assert_eq!(fill_pattern("$U(%&)", &about(&path)), "%&");
        assert_eq!([500, 2048, 3 << 20].map(file_size), ["500 B", "2.0 KB", "3.00 MB"]);
    }

    fn pictures(dir: &Path, count: u32) -> Vec<PathBuf> {
        (0..count)
            .map(|index| {
                let path = dir.join(format!("p{index}.png"));
                img::save(
                    &[(Arc::new(image::RgbaImage::new(40 + index, 20)), 0)],
                    &path,
                    &SaveOptions::default(),
                    None,
                )
                .unwrap();
                path
            })
            .collect()
    }

    #[test]
    fn converting_many() {
        let dir = tempfile::tempdir().unwrap();
        let files = pictures(dir.path(), 5);
        let mut batch = Batch { folder: dir.path().join("out/deep"), ..Default::default() };
        batch.changes.on = true;
        batch.changes.resize = true;
        batch.changes.size = Resize { width: 50.0, percent: true, ..Default::default() };
        let progress = Progress::default();
        batch.run(&files, true, &progress);
        assert_eq!((progress.done.load(Relaxed), progress.failed.load(Relaxed)), (5, 0), "{:?}", progress.report);
        assert_eq!(image::image_dimensions(dir.path().join("out/deep/p2.jpg")).unwrap(), (21, 10));
        // the second time nothing is overwritten
        batch.run(&files, true, &progress);
        assert!(dir.path().join("out/deep/p2 (2).jpg").exists());
        // and one name for all does not lose any
        batch.mode = Mode::ConvertRename;
        batch.pattern = "../same".into();
        batch.run(&files, true, &progress);
        assert!(dir.path().join("out/deep/_/same (5).jpg").exists());
    }

    #[test]
    fn overwriting_spares_the_other_pictures() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let files = [at("a.png"), at("a.jpg"), at("B.JPG")];
        for (file, side) in files.iter().zip([10, 20, 30]) {
            let img = Arc::new(image::RgbaImage::new(side, side));
            img::save(&[(img, 0)], file, &SaveOptions::default(), None).unwrap();
        }
        // `delete` must not take away what was just saved in the place of the original
        let mut batch = Batch { overwrite: true, delete_originals: true, ..Default::default() };
        let progress = Progress::default();
        // on Linux B.JPG and B.jpg are two files
        batch.run(if cfg!(windows) { &files[1..] } else { &files[1..2] }, true, &progress);
        batch.delete_originals = false;
        batch.run(&[files[0].clone(), files[1].clone()], true, &Progress::default());
        assert_eq!(progress.failed.load(Relaxed), 0, "{:?}", progress.report);
        let side = |name: &str| image::image_dimensions(at(name)).unwrap().0;
        assert_eq!((side("a.jpg"), side("a (2).jpg"), side("B.JPG")), (20, 10, 30));
    }

    #[test]
    fn renaming_loses_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = pictures(dir.path(), 4);
        files.push(dir.path().join("gone.png"));
        let mut batch = Batch { mode: Mode::Rename, pattern: "$Dp#".into(), overwrite: true, ..Default::default() };
        let progress = Progress::default();
        batch.run(&files, true, &progress);
        assert_eq!((progress.done.load(Relaxed), progress.failed.load(Relaxed)), (5, 1), "{:?}", progress.report);
        // each picture has a width of its own, by which it can be told
        let widths = || {
            let mut list: Vec<_> = std::fs::read_dir(dir.path())
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .map(|path| format!("{}={}", file_stem(&path), image::image_dimensions(path).unwrap().0))
                .collect();
            list.sort();
            list.join(" ")
        };
        assert_eq!(widths(), "p1=40 p2=41 p3=42 p4=43");
        // all names go round: the first is the last now
        let turned: Vec<_> = [2, 3, 4, 1].map(|number| dir.path().join(format!("p{number}.png"))).into();
        batch.run(&turned, true, &Progress::default());
        assert_eq!(widths(), "p1=41 p2=42 p3=43 p4=40");
        // a file that is not part of it keeps its name
        batch.first_number = 2;
        batch.run(&turned[3..], true, &Progress::default());
        assert_eq!(widths(), "p2 (2)=41 p2=42 p3=43 p4=40");
    }

    #[test]
    fn large_pictures_take_turns() {
        const GB: u64 = 1 << 30;
        assert_eq!(pictures_at_once(16 * GB, 12_000_000, 16), 16);
        assert_eq!(pictures_at_once(4 * GB, 50_000_000, 16), 2);
        assert_eq!([pictures_at_once(0, 50_000_000, 16), pictures_at_once(GB, 0, 8)], [1, 8]);
        // a header can claim 2^31 by 2^31 pixels: 2^62 times 16 bytes is more than a u64 holds
        assert_eq!(pictures_at_once(GB, 1 << 62, 8), 1);
        assert!(crate::sys::free_memory().is_some_and(|bytes| bytes > 1 << 20));
    }
}
