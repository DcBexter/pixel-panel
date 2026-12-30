//! Many files at once: converting and renaming, and the patterns for names and texts.
use crate::caught;
use crate::img::{self, Doc, SaveOptions};
use crate::lang::{tf, tr};
use crate::ops::{Colors, Effect, Op, Rect, Resize, Text};
use crate::worker::lock;
use jiff::ZonedDateTime;
use jiff::fmt::strtime::{BrokenDownTime, Config, PosixCustom};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::ops::Range;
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
    pub bpp: u32,
    /// place in the list and length of it
    pub index: usize,
    pub count: usize,
    /// what `###` becomes
    pub number: i64,
}

impl<'a> FileFacts<'a> {
    pub fn of_doc(doc: &'a Doc, index: usize, count: usize, number: i64) -> Self {
        Self { path: &doc.path, doc: Some(doc), size: doc.frames[0].0.dimensions(), bpp: doc.bpp, index, count, number }
    }
}

fn format_date(time: Option<SystemTime>, format: &str) -> String {
    let Some(time) = time else { return String::new() };
    let Ok(time) = ZonedDateTime::try_from(time) else { return String::new() };
    let mut out = String::new();
    // without it %c and %x are no usual dates
    let config = Config::new().custom(PosixCustom::new());
    match BrokenDownTime::from(&time).format_with_config(&config, format, &mut out) {
        Ok(()) => out,
        Err(_) => format.to_string(),
    }
}

/// The size of a file for people.
pub fn file_size(bytes: u64) -> String {
    in_language(&plain_size(bytes))
}

/// A text with the decimal sign of the language in its numbers.
pub fn in_language(numbers: &str) -> String {
    numbers.replace('.', tr("."))
}

/// The same in every language, because it can be part of a file name.
fn plain_size(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1_048_576 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.2} MB", bytes as f64 / 1_048_576.0),
    }
}

/// Fills in `*`, `###`, `$N`, `$F`, `$D`, `$W`, `$H`, `$B`, `$S`, `$X`, `$T(format)`, `$U(format)` and `$E36867`.
/// What comes out can be a file name.
pub fn fill_pattern(pattern: &str, facts: &FileFacts) -> String {
    fill(pattern, facts, plain_size)
}

/// The same as a text for people.
pub fn fill_text(pattern: &str, facts: &FileFacts) -> String {
    fill(pattern, facts, file_size)
}

fn fill(pattern: &str, facts: &FileFacts, size_text: fn(u64) -> String) -> String {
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
                out += &pattern_field(letter, &mut rest, facts, size_text);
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
fn pattern_field(letter: char, rest: &mut &str, facts: &FileFacts, size_text: fn(u64) -> String) -> String {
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
        'B' => facts.bpp.to_string(),
        'S' => {
            let bytes = facts.doc.map(|doc| doc.bytes).or_else(|| Some(std::fs::metadata(facts.path).ok()?.len()));
            size_text(bytes.unwrap_or(0))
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
    /// the place of a file in the list and what became of it, as they get done
    pub report: Mutex<Vec<(usize, String)>>,
}

impl Progress {
    /// Takes the report, in the order of the files.
    pub fn lines(&self) -> Vec<String> {
        let mut report = std::mem::take(&mut *lock(&self.report));
        report.sort_by_key(|line| line.0);
        report.into_iter().map(|line| line.1).collect()
    }
}

/// The files in groups, each of which is worked on at once before the next one follows. All are in a single one, unless
/// as many as there are cores would not fit into the memory. Without `ops` they are only read.
pub fn groups(files: &[PathBuf], ops: Option<&[Op]>) -> Vec<Range<usize>> {
    // a file at which the program fails is told when its turn comes
    let need = |file: &PathBuf| caught(|| img::memory_to_work(file, ops)).ok().flatten().unwrap_or(0);
    // one alone waits for no others
    let needs: Vec<_> = if files.len() < 2 { vec![0; files.len()] } else { files.par_iter().map(need).collect() };
    let threads = rayon::current_num_threads();
    let mut largest = needs.clone();
    largest.sort_unstable_by(|a, b| b.cmp(a));
    let all = largest.iter().take(threads).fold(0, |sum: u64, need| sum.saturating_add(*need));
    let mut room = crate::sys::free_memory().map_or(all, |free| all.min(free / 2));
    // the system may give this process less than is free
    while !img::can_be_had(room) {
        room /= 2;
    }
    groups_within(room, &needs, threads)
}

/// `room`: what may be taken by those that are worked on at the same time, no more than there are threads.
fn groups_within(room: u64, needs: &[u64], threads: usize) -> Vec<Range<usize>> {
    let (mut groups, mut start) = (Vec::new(), 0);
    // the largest of the group, the smallest of them on top
    let (mut largest, mut sum) = (BinaryHeap::new(), 0_u64);
    for (place, &need) in needs.iter().enumerate() {
        let beside =
            if largest.len() < threads { 0 } else { largest.peek().map_or(0, |smallest: &Reverse<u64>| smallest.0) };
        if place > start && sum.saturating_add(need.saturating_sub(beside)) > room {
            groups.push(start..place);
            (start, sum) = (place, 0);
            largest.clear();
        }
        largest.push(Reverse(need));
        sum = sum.saturating_add(need);
        if largest.len() > threads {
            sum -= largest.pop().map_or(0, |smallest| smallest.0);
        }
    }
    groups.push(start..needs.len());
    groups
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
fn same_file(path: &Path) -> PathBuf {
    let full = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    if cfg!(windows) { full.to_string_lossy().to_lowercase().into() } else { full }
}

/// The file under its name and, where a link leads to another one, that one too: writing to the link changes both.
pub fn same_files(path: &Path) -> impl Iterator<Item = PathBuf> {
    std::iter::once(same_file(path)).chain(std::fs::canonicalize(path).ok().map(|real| same_file(&real)))
}

/// Reads a picture. What goes wrong is told in the words of the window, with those of the library behind them.
pub fn load(path: &Path, page: usize, rotate: bool) -> Result<Doc, String> {
    caught(|| img::load(path, page, rotate))?.map_err(|error| img::in_plain_words(path, &error))
}

/// The same for the first frame of an animation only.
pub fn load_first(path: &Path, rotate: bool) -> Result<Doc, String> {
    caught(|| img::load_first(path, rotate))?.map_err(|error| img::in_plain_words(path, &error))
}

/// The error with the file it is about, which some name themselves.
pub fn with_name(file: &Path, error: &str) -> String {
    let name = file.display().to_string();
    if error.starts_with(&format!("{name}: ")) { error.into() } else { format!("{name}: {error}") }
}

fn is_same(a: &Path, b: &Path) -> bool {
    same_files(a).any(|id| same_files(b).any(|other| other == id))
}

/// Whether something has this name. `Path::exists` says no to a link that leads nowhere, which would then be replaced.
pub fn name_exists(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Another file has the name `to` already. `file` itself can have it in another spelling.
pub fn is_taken(to: &Path, file: &Path) -> bool {
    let real = |path| std::fs::canonicalize(path).ok();
    // Windows keeps some letters apart which are the same in lower case, such as ẞ and ß. The real path alone would not
    // do: that of a link is the file it leads to.
    let same = same_file(to) == same_file(file) && (!cfg!(windows) || real(to) == real(file));
    !same && name_exists(to)
}

impl Batch {
    /// The new name of a file.
    pub fn target(&self, path: &Path, doc: Option<&Doc>, size: (u32, u32), index: usize, count: usize) -> PathBuf {
        let bpp = doc.map_or(32, |doc| doc.bpp);
        self.target_with(FileFacts { path, doc, size, bpp, index, count, number: 0 })
    }

    /// Like `target`; the number comes from the place in the list.
    fn target_with(&self, mut facts: FileFacts) -> PathBuf {
        let file = facts.path;
        let mut name = file_stem(file);
        if self.mode != Mode::Convert {
            facts.number = self.first_number + facts.index as i64 * self.number_step;
            // a name is always inside the folder, so that one at the beginning says nothing new
            let pattern = self.pattern.strip_prefix("$D").unwrap_or(&self.pattern);
            let text = fill_pattern(pattern, &facts);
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
        let sources = if self.mode == Mode::Rename {
            files.iter().map(|file| same_file(file)).collect()
        } else {
            files.par_iter().flat_map_iter(|file| same_files(file)).collect()
        };
        let run = Run { ops: self.changes.ops(), rotate, count: files.len(), sources, used_names: Mutex::default() };
        let places: HashMap<_, _> = files.iter().enumerate().map(|(place, file)| (file.as_path(), place)).collect();
        let tell = |file: &Path, result: Result<String, String>| {
            let line = match result {
                Ok(to) => format!("{} {} {}", file.display(), rust_bausteine::look::icon::ARROW_RIGHT, to),
                Err(error) => {
                    progress.failed.fetch_add(1, Relaxed);
                    format!("{} {}", tr("Error:"), with_name(file, &error))
                }
            };
            lock(&progress.report).push((places[file], line));
            progress.done.fetch_add(1, Relaxed);
        };
        if self.mode == Mode::Rename {
            return self.rename_all(files, &run, progress, tell);
        }
        for group in groups(files, Some(&run.ops)) {
            group.into_par_iter().with_max_len(1).for_each(|place| {
                if !progress.stop.load(Relaxed) {
                    let file = &files[place];
                    // a mistake of the program at one file does not keep the others from their turn
                    tell(file, caught(|| self.convert_file(file, place, &run)).flatten());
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
        tell: impl Fn(&Path, Result<String, String>),
    ) {
        let targets = self.new_names(files, run, progress);
        // from here on it counts the renamed files
        progress.done.store(0, Relaxed);
        let Some(targets) = targets else { return };
        let wanted: Vec<_> = targets.iter().map(|target| Some(same_file(target.as_ref().ok()?))).collect();
        for chain in chains(files, &wanted) {
            if progress.stop.load(Relaxed) {
                return;
            }
            let (first, last) = (chain[0], chain[chain.len() - 1]);
            let mut from = files[first].clone();
            // the last one wants the name of the first, which steps aside
            if last != first && wanted[last] == Some(same_file(&from)) {
                let aside = from.with_added_extension(format!("{}.part", std::process::id()));
                if std::fs::rename(&from, &aside).is_ok() {
                    from = aside;
                }
            }
            for index in chain.into_iter().rev() {
                let file = &files[index];
                let now = if index == first { &from } else { file };
                let renamed = targets[index].clone().and_then(|to| rename(now, file, to));
                tell(file, renamed.map(|to| to.display().to_string()));
            }
        }
    }

    /// The new name of each file, before any gets it. None when that was cancelled.
    fn new_names(&self, files: &[PathBuf], run: &Run, progress: &Progress) -> Option<Vec<Result<PathBuf, String>>> {
        let needs_size = ["$W", "$H", "$B"].iter().any(|field| self.pattern.contains(field));
        let new_name = |index: usize, file: &Path| {
            let (size, bpp) = if needs_size { size_and_bpp(file, run.rotate)? } else { Default::default() };
            let facts = FileFacts { path: file, doc: None, size, bpp, index, count: run.count, number: 0 };
            Ok(self.free_name(file, self.target_with(facts), run))
        };
        // one after the other, or numbers could be given out in the wrong order
        let one = |(index, file): (usize, &PathBuf)| {
            progress.done.store(index, Relaxed);
            (!progress.stop.load(Relaxed)).then(|| caught(|| new_name(index, file)).flatten())
        };
        files.iter().enumerate().map(one).collect()
    }

    /// The name itself, or with a number behind it when a file or another picture of this run has it.
    fn free_name(&self, file: &Path, plain: PathBuf, run: &Run) -> PathBuf {
        let own: Vec<_> = same_files(file).collect();
        let mut taken = lock(&run.used_names);
        let mut is_free = |to: &PathBuf| {
            let (exists, ids): (_, Vec<_>) = (name_exists(to), same_files(to).collect());
            let free = if self.mode == Mode::Rename {
                // the others of this run are about to give their names away
                !exists || run.sources.contains(&ids[0])
            } else {
                // replaces a picture only when that is allowed, and never another one of this run
                !exists || (self.overwrite && ids.iter().all(|id| own.contains(id) || !run.sources.contains(id)))
            };
            let free = free && !ids.iter().any(|id| taken.contains(id));
            if free {
                taken.extend(ids);
            }
            free
        };
        let found = numbered(&plain).find(|to| is_free(to));
        found.unwrap_or(plain)
    }

    /// Returns where the picture is now, and what is missing in it.
    fn convert_file(&self, file: &Path, index: usize, run: &Run) -> Result<String, String> {
        let mut picture = load(file, 0, run.rotate)?;
        apply_ops(&mut picture.frames, &run.ops, None)?;
        let size = picture.frames[0].0.dimensions();
        let to = self.free_name(file, self.target(file, Some(&picture), size, index, run.count), run);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        let missing = save_from(&picture, Some((&run.ops, run.rotate)), &to, &self.save, self.delete_originals)?;
        if let Some(time) = picture.modified.filter(|_| self.keep_date) {
            img::set_date(&to, time);
        }
        if self.delete_originals && !is_same(&to, file) {
            // the other pages are nowhere else
            let deleted = missing
                .clone()
                .map_or(Ok(()), Err)
                .and_then(|()| trash::delete(file).map_err(|error| error.to_string()));
            deleted.map_err(|error| tf("saved, but the original could not be deleted: {}", &[&error]))?;
        }
        Ok(missing.map_or(to.display().to_string(), |missing| format!("{} ({missing})", to.display())))
    }
}

/// The name itself, then the same with (2), (3) … behind it.
fn numbered(plain: &Path) -> impl Iterator<Item = PathBuf> {
    let end = plain.extension().unwrap_or_default().to_string_lossy();
    let with_number = move |number: u32| plain.with_file_name(format!("{} ({number}).{end}", file_stem(plain)));
    std::iter::once(plain.to_path_buf()).chain((2..).map(with_number))
}

/// The name itself, or the first with a number behind it that nothing has yet.
pub fn free_place(plain: &Path) -> Option<PathBuf> {
    numbered(plain).find(|name| !name_exists(name))
}

/// What a pattern can tell about the picture itself, from the beginning of the file when that is enough.
fn size_and_bpp(file: &Path, rotate: bool) -> Result<((u32, u32), u32), String> {
    if let Some(header) = img::read_header(file, rotate) {
        return Ok((header.size, header.bpp));
    }
    let picture = load(file, 0, rotate)?;
    Ok((picture.frames[0].0.dimensions(), picture.bpp))
}

/// The files in groups: one, the one whose name it wants, the one whose name that one wants …
fn chains(files: &[PathBuf], wanted: &[Option<PathBuf>]) -> Vec<Vec<usize>> {
    let mut waiting: HashMap<PathBuf, usize> =
        files.iter().enumerate().map(|(index, file)| (same_file(file), index)).collect();
    let mut done = vec![false; files.len()];
    let mut chains = Vec::new();
    for first in 0..files.len() {
        if !done[first] {
            waiting.remove(&same_file(&files[first]));
            let next = |&last: &usize| waiting.remove(wanted[last].as_ref()?);
            let chain: Vec<usize> = std::iter::successors(Some(first), next).collect();
            chain.iter().for_each(|&index| done[index] = true);
            chains.push(chain);
        }
    }
    chains
}

/// Gives a file its new name, unless another one has it. `now` is where the file is at the moment.
fn rename(now: &Path, file: &Path, to: PathBuf) -> Result<PathBuf, String> {
    let result = if is_taken(&to, now) {
        Err(tf("There is already a file with the name {}.", &[&to.display()]))
    } else {
        std::fs::create_dir_all(to.parent().unwrap_or(Path::new("")))
            .and_then(|()| std::fs::rename(now, &to))
            .map_err(|error| error.to_string())
    };
    let Err(error) = result else { return Ok(to) };
    if now == file {
        return Err(error);
    }
    // back from where it stepped aside, or beside its old name when another file has that by now
    let back = free_place(file).filter(|name| std::fs::rename(now, name).is_ok());
    match back.as_deref().unwrap_or(now) {
        place if place == file => Err(error),
        place => Err(format!("{error} ({})", place.display())),
    }
}

/// Saves what was made from the file of `doc`: what is in it, where the changes are made already. `all`: a TIFF gets the
/// other pages of the file too, with these changes and turned upright or not. Returns what of the file is missing in the
/// new one, which then must not take the place of the old one. `only`: the file of `doc` will be gone.
pub fn save_from(
    doc: &Doc,
    all: Option<(&[Op], bool)>,
    to: &Path,
    options: &SaveOptions,
    only: bool,
) -> Result<Option<String>, String> {
    doc.check_whole(to)?;
    let all = all.filter(|_| doc.pages > 1 && img::is_tiff(to));
    let written = match all {
        Some(_) => doc.pages,
        None if img::can_hold_several(to) => doc.frames.len(),
        None => 1,
    };
    let missing = doc.missing_in(written);
    if let Some(missing) = missing.as_ref().filter(|_| is_same(to, &doc.path)) {
        return Err(format!("{} ({missing})", tf("There is already a file with the name {}.", &[&to.display()])));
    }
    let saved = if let Some((ops, rotate)) = all {
        img::save_pages(doc, rotate, to, options, only, |_, img, millis| changed((img, millis), ops))
    } else {
        img::save_and_wait(&doc.frames, to, options, doc.exif.as_deref(), only)
    };
    saved.map(|()| missing)
}

/// Saves each page or frame of `doc` as a picture of its own: name_001.png, name_002.png … `place` makes the place of
/// one into the one it really gets. Only a few pages are in the memory at a time.
pub fn extract_pages(
    doc: &Doc,
    folder: &Path,
    ending: &str,
    options: &SaveOptions,
    ops: &[Op],
    rotate: bool,
    place: impl Fn(PathBuf) -> Result<PathBuf, String> + Sync,
) -> Result<(), String> {
    let stem = file_stem(&doc.path);
    // the changes are made already to what is in `doc`, but not to pages that are still to be read
    let ops = if doc.pages > 1 { ops } else { &[] };
    let write = |page, img, millis| {
        let to = place(folder.join(format!("{stem}_{:03}.{ending}", page + 1)))?;
        img::save_and_wait(&[changed((img, millis), ops)?], &to, options, None, false)
    };
    img::map_pages(doc, rotate, write).map(|_| ())
}

/// Makes the changes to every frame, or to a part of each. All of them stay in the memory, so this fails as soon as
/// there is no room for those that follow and to show or save them.
pub fn apply_ops(frames: &mut crate::Frames, ops: &[Op], part: Option<Rect>) -> Result<(), String> {
    if ops.is_empty() {
        return Ok(());
    }
    let mut alike = frames.chunk_by_mut(|a, b| a.0.dimensions() == b.0.dimensions());
    alike.try_for_each(|frames| apply_to_alike(frames, ops, part))
}

/// The same for frames of one size, which become equally large.
fn apply_to_alike(frames: &mut [(Arc<image::RgbaImage>, u32)], ops: &[Op], part: Option<Rect>) -> Result<(), String> {
    let mut left = frames.len() as u64;
    for (frame, _) in frames {
        // whoever else has the frame keeps it, for example to undo the change
        let freed = if Arc::strong_count(frame) > 1 { 0 } else { frame.len() };
        let picture = Arc::make_mut(frame);
        ops.iter().try_for_each(|op| op.run(picture, part))?;
        left -= 1;
        let more = left.saturating_mul(picture.len().saturating_sub(freed) as u64);
        // one is shown or saved
        let beside = img::memory_to_change(picture.dimensions(), &[]);
        if more > 0 && !img::is_room_for(more.saturating_add(beside)) {
            return Err(tr(img::TOO_LARGE).into());
        }
    }
    Ok(())
}

/// A page that was read just now, with the changes.
fn changed(page: (Arc<image::RgbaImage>, u32), ops: &[Op]) -> Result<(Arc<image::RgbaImage>, u32), String> {
    let mut frames = vec![page];
    apply_ops(&mut frames, ops, None)?;
    Ok(frames.swap_remove(0))
}

/// All pages of the file with the changes, or what is in `doc`, where the changes are made already.
pub fn all_frames(doc: &Doc, ops: &[Op], rotate: bool) -> Result<crate::Frames, String> {
    // whatever the name of the file they go into
    doc.check_whole("all.tif".as_ref())?;
    let mut pages = img::all_pages(doc, rotate)?;
    if doc.pages > 1 {
        apply_ops(&mut pages, ops, None)?;
    }
    Ok(pages)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(path: &Path) -> FileFacts<'_> {
        FileFacts { path, doc: None, size: (640, 480), bpp: 24, index: 4, count: 12, number: 7 }
    }

    #[test]
    fn the_report_is_in_the_order_of_the_files() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<_> = (0..200).map(|number| dir.path().join(format!("gone{number}.png"))).collect();
        let progress = Progress::default();
        Batch::default().run(&files, false, &progress);
        let lines = progress.lines();
        assert_eq!(lines.len(), files.len());
        for (line, file) in lines.iter().zip(&files) {
            assert!(line.contains(&*file.display().to_string()), "{line} and not {}", file.display());
        }
    }

    #[test]
    fn patterns() {
        let path = Path::new("album").join("sea side.jpg");
        let sep = std::path::MAIN_SEPARATOR;
        for (pattern, want) in [
            ("*_x", "sea side_x".to_string()),
            ("img_###", "img_007".into()),
            ("$D$F  $X", format!("album{sep}sea side.jpg  5/12")),
            ("$N $Wx$H $B #", "sea side 640x480 24 7".into()),
            ("100$$ $q $", "100$ $q $".into()),
            ("$T(%Y)", String::new()),
        ] {
            assert_eq!(fill_pattern(pattern, &about(&path)), want, "{pattern}");
        }
        // without the closing bracket the text stays as it is
        assert!(fill_pattern("$U(%Q", &about(&path)).ends_with("(%Q"));
        assert_eq!(fill_pattern("$U(%Y)", &about(&path)), ZonedDateTime::now().strftime("%Y").to_string());
        assert_eq!(fill_pattern("$U(%&)", &about(&path)), "%&");
        assert_eq!([500, 2048, 3 << 20].map(plain_size), ["500 B", "2.0 KB", "3.00 MB"]);
    }

    #[test]
    fn sizes_have_the_decimal_sign_of_the_language_but_names_do_not() {
        let _language = crate::tests::LANGUAGE.lock();
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), [0; 1536]).unwrap();
        crate::lang::set_language("de");
        let (told, name) = (file_size(1536), fill_pattern("$S", &about(file.path())));
        crate::lang::set_language("en");
        assert_eq!([told, name, file_size(1536)], ["1,5 KB", "1.5 KB", "1.5 KB"]);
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
    #[cfg_attr(not(debug_assertions), ignore = "too large a number is a mistake only where it is checked")]
    fn a_mistake_of_the_program_at_one_file_leaves_the_others() {
        let dir = tempfile::tempdir().unwrap();
        let files = pictures(dir.path(), 2);
        for mode in [Mode::ConvertRename, Mode::Rename] {
            // there is no number for the second file
            let batch = Batch { mode, pattern: format!("{mode:?} #"), first_number: i64::MAX, ..Default::default() };
            let progress = Progress::default();
            batch.run(&files, true, &progress);
            assert_eq!((progress.done.load(Relaxed), progress.failed.load(Relaxed)), (2, 1), "{mode:?}");
            let report = progress.lines().join("\n");
            assert!(report.contains(&format!("{}: ", files[1].display())) && report.contains("overflow"), "{report}");
        }
    }

    #[test]
    fn a_file_that_cannot_be_read_is_told_in_plain_words_with_the_details_behind() {
        let _language = crate::tests::LANGUAGE.lock();
        let dir = tempfile::tempdir().unwrap();
        let [damaged, cut, gone] = ["damaged.png", "cut.jpg", "gone.png"].map(|name| dir.path().join(name));
        std::fs::write(&damaged, "damaged").unwrap();
        std::fs::write(&cut, [0xff, 0xd8, 0xff, 0xe0]).unwrap();
        for (file, words) in [(&damaged, img::NO_PICTURE), (&cut, img::NO_PICTURE), (&gone, img::NO_FILE)] {
            let error = img::load(file, 0, true).err().unwrap();
            let details = error.trim_end();
            let progress = Progress::default();
            Batch::default().run(std::slice::from_ref(file), true, &progress);
            let line = format!("Error: {}: {words} ({details})", file.display());
            assert_eq!(progress.lines(), [line]);
        }
    }

    /// Its frames are 20 x 10, 20 x 10 …
    fn read_film(folder: &Path) -> Doc {
        let film = folder.join("film.gif");
        let frames: Vec<_> = [1, 2]
            .map(|gray| (Arc::new(image::RgbaImage::from_pixel(20, 10, image::Rgba([gray * 90, 0, 0, 255]))), 100))
            .into();
        img::save(&frames, &film, &SaveOptions::default(), None).unwrap();
        img::load(&film, 0, true).unwrap()
    }

    #[test]
    fn an_animation_without_its_end_takes_no_place() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let mut doc = Doc { cut_off: true, ..read_film(dir.path()) };
        let save = |doc: &Doc, name: &str| save_from(doc, None, &at(name), &SaveOptions::default(), false);
        std::fs::write(at("mine.gif"), "mine").unwrap();
        for name in ["mine.gif", "new.gif", "new.tif"] {
            assert!(save(&doc, name).is_err(), "{name}");
        }
        assert_eq!(std::fs::read(at("mine.gif")).unwrap(), b"mine");
        assert!(!at("new.gif").exists() && !at("new.tif").exists());
        assert!(all_frames(&doc, &[], true).is_err());
        // one picture of it is no less than usual, and a whole one is saved
        assert!(save(&doc, "one.png").is_ok_and(|missing| missing.is_some()));
        doc.cut_off = false;
        assert_eq!(save(&doc, "mine.gif"), Ok(None));
        assert_eq!(img::load(&at("mine.gif"), 0, true).unwrap().frames.len(), 2);
    }

    /// Those to an animation are made in the memory, those to the pages of a file when each is read.
    #[test]
    fn changes_are_made_once_to_frames_and_pages() {
        let dir = tempfile::tempdir().unwrap();
        let ops = [Op::Right];
        let mut film = read_film(dir.path());
        let pages = dir.path().join("pages.tif");
        img::save(&film.frames, &pages, &SaveOptions::default(), None).unwrap();
        apply_ops(&mut film.frames, &ops, None).unwrap();
        for (doc, stem) in [(film, "film"), (img::load(&pages, 0, true).unwrap(), "pages")] {
            let sizes: Vec<_> =
                all_frames(&doc, &ops, true).unwrap().iter().map(|(frame, _)| frame.dimensions()).collect();
            assert_eq!(sizes, [(10, 20); 2], "{stem}");
            extract_pages(&doc, dir.path(), "png", &SaveOptions::default(), &ops, true, Ok).unwrap();
            let size = |page| image::image_dimensions(dir.path().join(format!("{stem}_00{page}.png"))).unwrap();
            assert_eq!([1, 2].map(size), [(10, 20); 2], "{stem}");
        }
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
    fn pages_that_are_not_saved_keep_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        let pages: Vec<_> = (1..4).map(|side| (Arc::new(image::RgbaImage::new(side, side)), 50)).collect();
        for name in ["pages.tif", "film.gif"] {
            img::save(&pages, &at(name), &SaveOptions::default(), None).unwrap();
        }
        let files = [at("pages.tif"), at("film.gif")];
        let mut batch = Batch { delete_originals: true, ..Default::default() };
        let progress = Progress::default();
        batch.run(&files, true, &progress);
        assert!(files.iter().all(|file| file.exists()) && at("pages.jpg").exists() && at("film.jpg").exists());
        let report = progress.lines().join("\n");
        assert!(
            progress.failed.load(Relaxed) == 2
                && report.contains("Only page 1 of 3 is saved")
                && report.contains("frame"),
            "{report}"
        );
        // without deleting it is only told
        batch.delete_originals = false;
        let progress = Progress::default();
        batch.run(&files[..1], true, &progress);
        let report = progress.lines().join("\n");
        assert!(progress.failed.load(Relaxed) == 0 && report.contains("Only page 1 of 3 is saved"), "{report}");
        // an animation under the name of a format without one here would be replaced by its first frame
        std::fs::rename(at("film.gif"), at("film.webp")).unwrap();
        let batch = Batch { format: "webp".into(), overwrite: true, ..Default::default() };
        let progress = Progress::default();
        batch.run(&[at("film.webp")], true, &progress);
        assert_eq!(progress.failed.load(Relaxed), 1);
        assert_eq!(img::load(&at("film.webp"), 0, true).unwrap().frames.len(), 3);
    }

    #[test]
    fn an_error_names_its_file_once() {
        let told = |error| with_name(Path::new("a.jpg"), error);
        assert_eq!([told("no"), told("a.jpg: no"), told("b.jpg: no")], ["a.jpg: no", "a.jpg: no", "a.jpg: b.jpg: no"]);
    }

    #[test]
    fn a_link_to_another_picture_of_the_run_is_not_written_to() {
        let dir = tempfile::tempdir().unwrap();
        let files = pictures(dir.path(), 2);
        let link = dir.path().join("p1.jpg");
        // p1.png would become p1.jpg, which leads to p0.png
        if !crate::tests::link_file(&link, &files[0]) {
            return;
        }
        let batch = Batch { overwrite: true, delete_originals: false, ..Default::default() };
        batch.run(&files, true, &Progress::default());
        assert!(link.is_symlink() && dir.path().join("p1 (2).jpg").exists());
        assert_eq!(image::image_dimensions(&files[0]).unwrap().0, 40);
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
    fn renaming_spares_what_it_cannot_read() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = pictures(dir.path(), 1);
        files.push(dir.path().join("40.png"));
        std::fs::write(&files[1], "damaged").unwrap();
        let batch = Batch { mode: Mode::Rename, pattern: "$W".into(), ..Default::default() };
        let progress = Progress::default();
        batch.run(&files, true, &progress);
        // the damaged one keeps its name, so the other one, 40 pixels wide, cannot have it
        assert_eq!((progress.done.load(Relaxed), progress.failed.load(Relaxed)), (2, 2), "{:?}", progress.report);
        assert_eq!(std::fs::read(&files[1]).unwrap(), b"damaged");
        assert!(files[0].exists());
    }

    #[test]
    fn a_file_that_stepped_aside_comes_back() {
        let dir = tempfile::tempdir().unwrap();
        let [aside, old, second, taken] =
            ["a.png.1.part", "a.png", "a (2).png", "b.png"].map(|name| dir.path().join(name));
        std::fs::write(&taken, "b").unwrap();
        for (back, old_name_is_taken) in [(&old, false), (&second, true)] {
            std::fs::write(&aside, "a").unwrap();
            let error = rename(&aside, &old, taken.clone()).unwrap_err();
            // another place than before is told
            assert_eq!(error.contains("a (2).png"), old_name_is_taken, "{error}");
            assert_eq!(std::fs::read(back).unwrap(), b"a");
            assert!(!aside.exists() && std::fs::read(&taken).unwrap() == b"b");
        }
    }

    #[test]
    fn renaming_stops_between_two_groups() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = pictures(dir.path(), 2);
        files.reverse();
        files.push(dir.path().join("x.png"));
        std::fs::write(&files[2], "x").unwrap();
        // p1 and p0 change their names, then x would become p2
        let batch = Batch { mode: Mode::Rename, pattern: "p#".into(), first_number: 0, ..Default::default() };
        let run = Run {
            ops: Vec::new(),
            rotate: true,
            count: files.len(),
            sources: files.iter().map(|file| same_file(file)).collect(),
            used_names: Mutex::default(),
        };
        let (progress, told) = (Progress::default(), Mutex::new(Vec::new()));
        // what stepped aside keeps its ending, so that it can be found should the program end here
        let aside = dir.path().join(format!("p1.png.{}.part", std::process::id()));
        batch.rename_all(&files, &run, &progress, |file, result| {
            told.lock().unwrap().push((file_stem(file), result.is_ok(), aside.exists()));
            progress.stop.store(true, Relaxed);
        });
        assert_eq!(*told.lock().unwrap(), [("p0".into(), true, true), ("p1".into(), true, false)]);
        assert_eq!([0, 1].map(|index| image::image_dimensions(&files[index]).unwrap().0), [40, 41]);
        assert!(files[2].exists() && !dir.path().join("p2.png").exists());
    }

    #[test]
    fn a_name_is_taken_by_another_file_only() {
        let dir = tempfile::tempdir().unwrap();
        // the second is the sign for Kelvin, a file of its own on every system
        let [small, kelvin, large] = ["k.png", "\u{212a}.png", "K.png"].map(|name| dir.path().join(name));
        std::fs::write(&small, "k").unwrap();
        assert!(!is_taken(&kelvin, &small) && !is_taken(&large, &small), "free, or the same file on Windows");
        std::fs::write(&kelvin, "kelvin").unwrap();
        assert!(rename(&small, &small, kelvin.clone()).is_err());
        assert_eq!(std::fs::read(&kelvin).unwrap(), b"kelvin");
        #[cfg(not(windows))]
        {
            std::fs::write(&large, "large").unwrap();
            assert!(is_taken(&large, &small));
            std::fs::remove_file(&large).unwrap();
        }
        rename(&small, &small, large.clone()).unwrap();
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
        assert!(names.contains(&"K.png".into()) && !names.contains(&"k.png".into()), "{names:?}");
    }

    #[test]
    fn a_link_that_leads_nowhere_has_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name);
        std::fs::create_dir(at("gone")).unwrap();
        crate::tests::link_folder(&at("a.png"), &at("gone"));
        std::fs::remove_dir(at("gone")).unwrap();
        std::fs::write(at("b.png"), "b").unwrap();
        assert!(is_taken(&at("a.png"), &at("b.png")));
        for mode in [Mode::Rename, Mode::Convert] {
            let batch = Batch { mode, ..Default::default() };
            let run =
                Run { ops: Vec::new(), rotate: true, count: 1, sources: HashSet::new(), used_names: Mutex::default() };
            assert_eq!(batch.free_name(&at("b.png"), at("a.png"), &run), at("a (2).png"));
        }
        // and what comes back after stepping aside does not replace it either
        assert!(rename(&at("b.png"), &at("a.png"), at("a.png")).is_err());
        assert!(at("a.png").symlink_metadata().is_ok() && at("a (2).png").exists());
    }

    #[cfg(not(windows))]
    #[test]
    fn renaming_a_link_spares_the_file_it_leads_to() {
        let dir = tempfile::tempdir().unwrap();
        let [file, link, new] = ["a.png", "link.png", "new.png"].map(|name| dir.path().join(name));
        std::fs::write(&file, "a").unwrap();
        std::os::unix::fs::symlink(&file, &link).unwrap();
        // both lead to the same file, but the names are two
        assert!(rename(&link, &link, file.clone()).is_err());
        rename(&link, &link, new.clone()).unwrap();
        assert!(!file.is_symlink() && std::fs::read(&file).unwrap() == b"a");
        assert!(new.is_symlink() && !name_exists(&link));
    }

    #[test]
    fn new_names_can_be_cancelled() {
        let dir = tempfile::tempdir().unwrap();
        let mut files = pictures(dir.path(), 2);
        // a grey photo on its side, and a format where all of it has to be read
        for name in ["photo.jpg", "moving.gif"] {
            files.push(dir.path().join(name));
            let picture = Arc::new(image::RgbaImage::new(30, 20));
            img::save(&[(picture, 0)], files.last().unwrap(), &SaveOptions::default(), None).unwrap();
        }
        img::turn_jpeg(&files[2], img::JpegTurn::Right, false).unwrap();
        let batch = Batch { mode: Mode::Rename, pattern: "$Wx$H $B".into(), ..Default::default() };
        let run = || Run {
            ops: Vec::new(),
            rotate: true,
            count: files.len(),
            sources: HashSet::new(),
            used_names: Mutex::default(),
        };
        let progress = Progress::default();
        let names = batch.new_names(&files, &run(), &progress).unwrap();
        let names: Vec<_> = names.into_iter().map(|name| file_stem(&name.unwrap())).collect();
        assert_eq!(names, ["40x20 32", "41x20 32", "20x30 8", "30x20 32"]);
        assert_eq!(progress.done.load(Relaxed), 3, "the bar moves");
        progress.stop.store(true, Relaxed);
        assert!(batch.new_names(&files, &run(), &progress).is_none());
        batch.run(&files, true, &progress);
        assert!(progress.done.load(Relaxed) == 0 && files.iter().all(|file| file.exists()));
    }

    #[test]
    fn frames_that_become_too_large_together_are_told() {
        let _language = crate::tests::LANGUAGE.lock();
        let resize = [Op::Resize(Resize { width: 1500.0, height: 1500.0, ..Default::default() })];
        let small = Arc::new(image::RgbaImage::new(1, 1));
        // three terabytes, which no computer has: the first of them is enough to know that
        let mut frames = vec![(small.clone(), 70); 350_000];
        assert_eq!(apply_ops(&mut frames, &resize, None), Err(img::TOO_LARGE.into()));
        assert_eq!((frames[0].0.width(), frames[1].0.width()), (1500, 1));
        // those of another size are not known to grow
        let mut frames = vec![(small, 70); 3];
        frames.push((Arc::new(image::RgbaImage::new(1500, 1500)), 70));
        apply_ops(&mut frames, &resize, None).unwrap();
        assert!(frames.iter().all(|(frame, _)| frame.dimensions() == (1500, 1500)));
    }

    /// Does the test with this name with a gigabyte of memory. That of all tests would be limited, so another process
    /// does it.
    fn with_a_gigabyte(name: &str, test: impl FnOnce()) {
        const INSIDE: &str = "PIXEL_PANEL_LITTLE_MEMORY";
        if std::env::var_os(INSIDE).is_some() {
            crate::sys::limit_memory(1 << 30).unwrap();
            return test();
        }
        let mut command = std::process::Command::new(std::env::current_exe().unwrap());
        command.args(["--exact", &format!("batch::tests::{name}"), "--nocapture"]);
        let done = command.env(INSIDE, "").output().unwrap();
        assert!(done.status.success(), "{}", String::from_utf8_lossy(&done.stderr));
        // a name that is wrong would do nothing
        assert!(String::from_utf8_lossy(&done.stdout).contains("1 passed"), "{name}");
    }

    #[test]
    fn changes_and_animations_leave_room_to_undo_show_and_save() {
        with_a_gigabyte("changes_and_animations_leave_room_to_undo_show_and_save", leave_room);
    }

    fn leave_room() {
        let flip = |mut frames: crate::Frames| apply_ops(&mut frames, &[Op::FlipH], None);
        // 80 megabytes, which the frames share until they are changed
        let shared = |count| vec![(Arc::new(image::RgbaImage::new(5000, 4000)), 70); count];
        assert_eq!(flip(shared(3)), Ok(()));
        // the frames alone would fit
        assert_eq!(flip(shared(9)), Err(img::TOO_LARGE.into()));
        // what stays as large as it is needs nothing more
        assert_eq!(flip(vec![(Arc::new(image::RgbaImage::new(10_000, 6000)), 0)]), Ok(()));
        // 200 frames of 64 megabytes in a few kilobytes
        let film = tempfile::Builder::new().suffix(".gif").tempfile().unwrap();
        let frame = b",\0\0\0\0\x01\0\x01\0\x80\0\0\0\xff\xff\xff\x02\x02D\x01\0";
        std::fs::write(film.path(), [&b"GIF89a\0\x10\0\x10\0\0\0"[..], &frame.repeat(200), b";"].concat()).unwrap();
        let film = img::load(film.path(), 0, true).unwrap();
        assert!(film.cut_off && film.frames.len() > 1 && img::can_be_had(256 << 20), "{}", film.frames.len());
    }

    #[test]
    fn a_long_gif_needs_little_memory_to_be_saved() {
        with_a_gigabyte("a_long_gif_needs_little_memory_to_be_saved", save_a_long_gif);
    }

    fn save_a_long_gif() {
        let folder = tempfile::tempdir().unwrap();
        let film = folder.path().join("film.gif");
        let mut value = 1_u32;
        let noise = image::RgbaImage::from_fn(1000, 1000, |_, _| {
            value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            image::Rgba([(value >> 24) as u8, (value >> 16) as u8, 0, 255])
        });
        let frames = vec![(Arc::new(noise), 70); 60];
        let large = (Arc::new(image::RgbaImage::new(7000, 6000)), 70);
        // the rest of the memory is taken
        let mut taken = Vec::new();
        while img::can_be_had(72 << 20) {
            taken.push(Vec::<u8>::with_capacity(8 << 20));
        }
        std::hint::black_box(&taken);
        img::save(&frames, &film, &SaveOptions::default(), None).unwrap();
        // more than there was, so not all of it can have been there at once
        let bytes = std::fs::metadata(&film).unwrap().len();
        assert!(bytes > 72 << 20, "{bytes}");
        // what does not fit at all is told, even after other frames, and the old file stays
        let some = [&frames[..3], &[large]].concat();
        let error = img::save(&some, &film, &SaveOptions::default(), None).unwrap_err();
        assert_eq!(error, format!("{}: {}", film.display(), img::TOO_LARGE));
        assert_eq!(std::fs::metadata(&film).unwrap().len(), bytes);
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
        drop(taken);
        let film = img::load(&film, 0, true).unwrap();
        assert_eq!((film.frames.len(), film.cut_off), (60, false));
    }

    #[test]
    fn files_wait_when_those_before_them_fill_the_memory() {
        let sizes = |groups: Vec<Range<usize>>| groups.iter().map(ExactSizeIterator::len).collect::<Vec<_>>();
        let within = |room, needs: &[u64]| {
            let groups = groups_within(room, needs, 3);
            assert!(groups.iter().cloned().flatten().eq(0..needs.len()), "each one once, in their order");
            sizes(groups)
        };
        assert_eq!(within(10, &[1; 50]), [50]);
        assert_eq!(within(10, &[4; 5]), [2, 2, 1]);
        // only as many as there are threads are worked on at once
        assert_eq!(within(12, &[4; 50]), [50]);
        // a large one does not hold up small ones, unless it leaves them no room
        assert_eq!(within(10, &[1, 1, 1, 8, 1, 1, 1]), [7]);
        assert_eq!(within(10, &[1, 1, 9, 1, 1, 1, 99, 1, 1]), [2, 2, 2, 1, 2]);
        assert_eq!(within(0, &[0, 0, 1, 0]), [2, 1, 1]);
        assert_eq!((within(u64::MAX, &[u64::MAX; 4]), within(5, &[])), (vec![4], vec![0]));
        assert_eq!(sizes(groups(&["gone.png".into(), "gone.gif".into()], Some(&[]))), [2]);
    }
}
