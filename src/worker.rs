//! Processes of their own that draw what could fill the memory or take hours: pages of PDF files and the files of plugins.
//!
//! A small file can unpack to gigabytes, claim a huge size or show a pattern millions of times, to name some. The
//! libraries have no limits, and looking at the file first refused harmless ones and was easy to get around. So the
//! program starts itself once more, several times for several pictures at once. Such a process limits its own memory and
//! time, and when it fails, only this file is not shown.
use crate::lang::tr;
use image::RgbaImage;
use std::ffi::OsString;
use std::fs::File;
use std::io::{BufRead, BufReader, Read, Write, stdin};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio, exit};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// The pictures that are drawn at once share half of the free memory, but each gets what almost every one needs.
const USUAL_MEMORY: RangeInclusive<u64> = 256 << 20..=1 << 30;
/// The few that need more get nearly all of it, one after the other.
const MOST_MEMORY: RangeInclusive<u64> = 1 << 30..=4 << 30;
/// For a picture.
pub const MOST_TIME: Duration = Duration::from_secs(60);

/// How the process ends when the time is over.
const TOO_LONG: i32 = 2;
/// Rust ends a program that made a mistake with this.
const PANIC: i32 = 101;

/// What such a process does. The name is its first argument, before the file.
#[derive(Clone, Copy)]
pub enum Work {
    /// The file is a PDF, and it is asked for the number of a page.
    Pdf,
    /// The file is a plugin, and it is asked with the content of a file.
    Plugin,
}

impl Work {
    fn name(self) -> &'static str {
        match self {
            Work::Pdf => "--pdf-worker",
            Work::Plugin => "--plugin-worker",
        }
    }
}

pub struct Drawn {
    pub picture: RgbaImage,
    pub page: usize,
    /// how many the file has
    pub pages: usize,
}

/// The processes for one file or plugin. Those that have nothing to do wait for the next picture.
pub struct Pool {
    work: Work,
    file: PathBuf,
    idle: Mutex<Vec<Worker>>,
}

impl Pool {
    pub fn new(work: Work, file: &Path) -> Self {
        Self { work, file: file.into(), idle: Mutex::default() }
    }

    /// Threads can ask for several pictures at once.
    pub fn draw(&self, request: &[u8]) -> Result<Drawn, String> {
        static LARGE: Mutex<()> = Mutex::new(());
        let threads = rayon::current_num_threads();
        let mut worker = match self.take_idle() {
            Some(worker) => worker,
            None => self.start(within(USUAL_MEMORY, free() / 2 / threads as u64), MOST_TIME)?,
        };
        if let Some(drawn) = worker.draw(request)? {
            // many files are read at once, and each of them has some
            if WORKERS.load(Relaxed) <= 2 * threads {
                lock(&self.idle).push(worker);
            }
            return Ok(drawn);
        }
        drop(worker);
        // nothing in here waits for another picture, so everyone gets a turn
        let _one_at_a_time = lock(&LARGE);
        self.start(within(MOST_MEMORY, free().saturating_sub(1 << 30)), MOST_TIME)?
            .draw(request)?
            .ok_or_else(cannot_open)
    }

    fn take_idle(&self) -> Option<Worker> {
        self.forget_ended();
        lock(&self.idle).pop()
    }

    /// Some have waited for too long and are gone.
    fn forget_ended(&self) {
        lock(&self.idle).retain_mut(|worker| matches!(worker.process.try_wait(), Ok(None)));
    }

    pub fn start(&self, memory: u64, time: Duration) -> Result<Worker, String> {
        // they count as processes, and Linux keeps them in its list until somebody asks
        crate::plugin::all().iter().for_each(|plugin| plugin.workers.forget_ended());
        Worker::start(command(self.work, &self.file).map_err(text)?, memory, time)
    }
}

fn free() -> u64 {
    crate::sys::free_memory().unwrap_or(0)
}

fn within(range: RangeInclusive<u64>, bytes: u64) -> u64 {
    bytes.clamp(*range.start(), *range.end())
}

/// Also when a thread failed while it held the lock: what the locks here guard is whole at every moment.
pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn cannot_open() -> String {
    tr("This file cannot be opened: it is damaged, or needs too much memory or time.").into()
}

fn text(error: std::io::Error) -> String {
    error.to_string()
}

/// How many processes there are.
static WORKERS: AtomicUsize = AtomicUsize::new(0);

/// A process that has read its file. It ends with this, and also when the program is gone.
pub struct Worker {
    process: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        WORKERS.fetch_sub(1, Relaxed);
    }
}

impl Worker {
    fn start(mut command: Command, memory: u64, time: Duration) -> Result<Self, String> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut process = command.spawn().map_err(text)?;
        let (Some(input), Some(output)) = (process.stdin.take(), process.stdout.take()) else {
            return Err("pipe".into());
        };
        WORKERS.fetch_add(1, Relaxed);
        let mut worker = Self { process, input, output: BufReader::new(output) };
        // when the process ends too early, the missing answer tells it
        let _ = worker.input.write_all(&[memory, time.as_millis() as u64].map(u64::to_le_bytes).concat());
        // the tests print something before the answers
        let _ = worker.output.read_until(0, &mut Vec::new());
        Ok(worker)
    }

    /// None when the process broke down, which is what too little memory leads to.
    pub fn draw(&mut self, request: &[u8]) -> Result<Option<Drawn>, String> {
        let length = (request.len() as u64).to_le_bytes();
        let _ = self.input.write_all(&length).and_then(|()| self.input.write_all(request));
        let Ok([width, height, page, pages]) = read_numbers(&mut self.output) else { return self.broken() };
        if width == 0 {
            let mut error = String::new();
            let _ = (&mut self.output).take(height).read_to_string(&mut error);
            return Err(error);
        }
        let (width, height) = (width as u32, height as u32);
        crate::img::check_size(width, height).map_err(|_| cannot_open())?;
        let length = width as usize * height as usize * 4;
        let mut pixels = Vec::new();
        // this program must not end when others have taken the memory
        pixels.try_reserve_exact(length).map_err(|_| cannot_open())?;
        let _ = (&mut self.output).take(length as u64).read_to_end(&mut pixels);
        if pixels.len() != length {
            return self.broken();
        }
        let picture = RgbaImage::from_raw(width, height, pixels).ok_or("size")?;
        Ok(Some(Drawn { picture, page: page as usize, pages: pages as usize }))
    }

    fn broken(&mut self) -> Result<Option<Drawn>, String> {
        // it has ended, or else only the connection is gone and waiting would never end
        for _ in 0..100 {
            if let Some(status) = self.process.try_wait().map_err(text)? {
                let known = matches!(status.code(), Some(TOO_LONG | PANIC));
                return if known { Err(cannot_open()) } else { Ok(None) };
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Ok(None)
    }
}

fn read_numbers<const N: usize>(from: &mut impl Read) -> std::io::Result<[u64; N]> {
    let mut numbers = [0; N];
    for number in &mut numbers {
        let mut bytes = [0; 8];
        from.read_exact(&mut bytes)?;
        *number = u64::from_le_bytes(bytes);
    }
    Ok(numbers)
}

#[cfg(not(test))]
fn command(work: Work, file: &Path) -> std::io::Result<Command> {
    // on Linux this is still the running program when an update has replaced the file
    let program = if cfg!(windows) { std::env::current_exe()? } else { "/proc/self/exe".into() };
    let mut command = Command::new(program);
    command.arg(work.name()).arg(file);
    Ok(command)
}

/// The program is the one with the tests here, and one of them does the work.
#[cfg(test)]
fn command(work: Work, file: &Path) -> std::io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command.args(["--exact", "worker::tests::worker", "--nocapture"]);
    command.env(tests::WORK, work.name()).env(tests::FILE, file);
    Ok(command)
}

/// The other side of `Worker`: when these arguments ask for it, this draws whatever is wanted and never returns.
pub fn run_if_asked(mut args: impl Iterator<Item = OsString>) {
    let Some(name) = args.next() else { return };
    let Some(work) = [Work::Pdf, Work::Plugin].into_iter().find(|work| name == work.name()) else { return };
    let file = PathBuf::from(args.next().unwrap_or_default());
    // the first thread has only 1 MB for calls on Windows, and drawings can be deep
    let thread = std::thread::Builder::new().stack_size(8 << 20).spawn(move || {
        let mut requests = Requests::receive()?;
        let done = match work {
            Work::Pdf => crate::pdf::draw_pages(&file, &mut requests),
            Work::Plugin => crate::plugin::draw_files(&file, &mut requests),
        };
        done.or_else(|error| requests.answer([0, error.len() as u64, 0, 0], error.as_bytes()))
    });
    exit(if thread.is_ok_and(|thread| thread.join().is_ok()) { 0 } else { PANIC })
}

/// Until when the process has to be done; None while there is nothing to draw.
static END: Mutex<Option<Instant>> = Mutex::new(None);

/// What the program asks this process for.
pub struct Requests {
    wanted: Receiver<Vec<u8>>,
    output: File,
    time: Duration,
}

impl Requests {
    fn receive() -> Result<Self, String> {
        let mut output = crate::sys::take_stdout().map_err(text)?;
        // the answers begin behind this
        output.write_all(&[0]).map_err(text)?;
        let mut input = stdin();
        let [memory, time] = read_numbers(&mut input).map_err(text)?;
        crate::sys::limit_memory(memory).map_err(text)?;
        let time = Duration::from_millis(time);
        *lock(&END) = Some(Instant::now() + time);
        std::thread::spawn(|| {
            loop {
                std::thread::sleep(Duration::from_millis(200));
                if lock(&END).is_some_and(|end| end < Instant::now()) {
                    exit(TOO_LONG);
                }
            }
        });
        let (tx, wanted) = channel();
        std::thread::spawn(move || {
            while let Ok([length]) = read_numbers(&mut input) {
                let mut request = vec![0; length as usize];
                if input.read_exact(&mut request).is_err() {
                    break;
                }
                let _ = tx.send(request);
            }
            // the program is gone, also in the middle of a picture
            exit(0)
        });
        Ok(Self { wanted, output, time })
    }

    /// None when nothing is wanted for so long.
    pub fn next(&mut self, patience: Duration) -> Option<Vec<u8>> {
        let request = self.wanted.recv_timeout(patience).ok()?;
        *lock(&END) = Some(Instant::now() + self.time);
        Some(request)
    }

    pub fn send(
        &mut self,
        (width, height): (u32, u32),
        pixels: &[u8],
        page: usize,
        pages: usize,
    ) -> Result<(), String> {
        self.answer([width.into(), height.into(), page as u64, pages as u64], pixels)
    }

    fn answer(&mut self, numbers: [u64; 4], data: &[u8]) -> Result<(), String> {
        *lock(&END) = None;
        let sent = self.output.write_all(&numbers.map(u64::to_le_bytes).concat());
        sent.and_then(|()| self.output.write_all(data)).map_err(text)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const WORK: &str = "PIXEL_PANEL_WORK";
    pub const FILE: &str = "PIXEL_PANEL_FILE";

    /// Not a test: `command` starts the tests with only this one, and it does the work of the other process.
    #[test]
    fn worker() {
        run_if_asked([WORK, FILE].into_iter().filter_map(std::env::var_os));
    }

    pub fn processes(pool: &Pool) -> usize {
        lock(&pool.idle).len()
    }

    /// As after a while without anything to do.
    pub fn stop_idle(pool: &Pool) {
        for worker in lock(&pool.idle).iter_mut() {
            worker.process.kill().and_then(|()| worker.process.wait()).unwrap();
        }
    }

    /// The process gives up by itself after a second with this request.
    pub fn takes_too_long(pool: &Pool, request: &[u8]) {
        let mut worker = pool.start(1 << 30, Duration::from_secs(1)).unwrap();
        assert_eq!(worker.draw(request).err(), Some(cannot_open()));
        assert_eq!(worker.process.wait().unwrap().code(), Some(TOO_LONG));
    }

    /// The process ends when nobody can ask it any more, although this request keeps it busy.
    pub fn ends_with_the_program(pool: &Pool, request: &[u8]) {
        let mut command = command(pool.work, &pool.file).unwrap();
        let mut process = command.stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let mut input = process.stdin.take().unwrap();
        let numbers = [1 << 30, 60_000, request.len() as u64].map(u64::to_le_bytes).concat();
        input.write_all(&[&numbers, request].concat()).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        assert!(process.try_wait().unwrap().is_none(), "it draws");
        drop(input);
        assert_eq!(process.wait().unwrap().code(), Some(0));
    }
}
