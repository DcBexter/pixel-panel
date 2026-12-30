//! Reading and writing pictures. Everything is worked on as 8 bit RGBA.
use crate::lang::{mark, tf, tr};
use crate::ops::{Op, Palette, quarter_turn, shrink, shrink_part_way};
use crate::worker::lock;
use image::codecs::{bmp, gif, ico, png, webp};
use image::error::{DecodingError, LimitError, LimitErrorKind};
use image::metadata::Orientation;
use image::{
    AnimationDecoder, ColorType, DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageError, ImageFormat,
    ImageReader, RgbaImage,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::HashSet;
use std::fs::{File, Metadata};
use std::io::{BufRead, BufWriter, Cursor, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Instant, SystemTime};
use tiff::TiffError;
use tiff::encoder::{Predictor, Rational, TiffEncoder};
use tiff::tags::{CompressionMethod, PhotometricInterpretation, ResolutionUnit, SampleFormat, Tag};
use zune_jpeg::zune_core::bytestream::{ZByteReaderTrait, ZCursor};
use zune_jpeg::zune_core::{colorspace::ColorSpace, options::DecoderOptions};
use zune_jpeg::{JpegDecoder, JpegScale};

/// The most memory a picture or the kept frames of an animation may take: 536 megapixels.
const LIMIT: u64 = 2 << 30;
/// The same while one is read, with all that the decoder keeps for it and the frames that are there already.
const DECODER_LIMIT: u64 = 2 * LIMIT;
/// The most that a colour profile and the like may unpack to. Those of printers have a few megabytes, and `moxcms`
/// takes none above 10.
const SIDE_DATA: u64 = 64 << 20;
/// What an animation leaves free when it fills the memory: showing or saving pictures takes some as well.
const LEFT_FREE: u64 = 256 << 20;
/// How many bytes of the pages of a file are worked on at once.
const PAGES_AT_ONCE: u64 = 512 << 20;

fn limits(bytes: u64) -> image::Limits {
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(bytes);
    limits
}

/// Fails when a picture of this size would not fit; a small file can claim to be a huge one.
pub fn check_size(width: u32, height: u32) -> image::ImageResult<()> {
    limits(LIMIT).reserve_buffer(width, height, ColorType::Rgba8)
}

/// What a decoder needs for a picture with such colours, which can be up to 16 bytes for a pixel.
fn memory_for((width, height): (u32, u32), color: ColorType) -> u64 {
    let pixels = u64::from(width) * u64::from(height);
    let decoded = pixels.saturating_mul(color.bytes_per_pixel().into());
    // then it becomes RGBA with 8 bits; EXR and TIFF have a copy of their own before that
    decoded.saturating_add(decoded.max(pixels.saturating_mul(4)))
}

/// Fails before anything is read when the decoder would need more memory than it may have, or more than there is.
fn check_decoder(decoder: &impl ImageDecoder) -> image::ImageResult<()> {
    let (width, height) = decoder.dimensions();
    check_size(width, height)?;
    check_room_for(memory_for((width, height), decoder.color_type()))
}

/// Fails when reading may not take so much memory, or when it is not there: a decoder would end the program then.
fn check_room_for(bytes: u64) -> image::ImageResult<()> {
    limits(DECODER_LIMIT).reserve(bytes)?;
    let error = || ImageError::Limits(LimitError::from_kind(LimitErrorKind::InsufficientMemory));
    can_be_had(bytes).then_some(()).ok_or_else(error)
}

/// Whether the system gives this process so much memory right now.
pub fn can_be_had(bytes: u64) -> bool {
    let mut room = Vec::<u8>::new();
    let got = room.try_reserve_exact(bytes as usize);
    // or else the compiler leaves out memory that nobody uses
    std::hint::black_box(&room);
    got.is_ok()
}

/// The same, with what else the computer has to do.
pub fn is_room_for(bytes: u64) -> bool {
    // Linux promises more than there is, and ends the program later
    let free = if cfg!(windows) { None } else { crate::sys::free_memory() };
    free.is_none_or(|free| bytes <= free) && can_be_had(bytes)
}

/// The words about a picture that goes beyond a limit.
pub const TOO_LARGE: &str = mark("The picture is too large: it needs too much memory.");

/// The words about a file that is not there.
pub const NO_FILE: &str = mark("The file was not found. It may have been moved, renamed or deleted.");

/// The words about a picture that cannot be read.
pub const NO_PICTURE: &str =
    mark("The picture cannot be shown. The file may be damaged or in a format Pixel Panel cannot read.");

/// Why this file, or a page of it, cannot be read.
pub fn in_plain_words(path: &Path, error: &str) -> String {
    // some of these end with a line break
    let error = error.trim_end();
    if error.starts_with(tr(TOO_LARGE)) {
        return error.into();
    }
    let words = if path.exists() { NO_PICTURE } else { NO_FILE };
    format!("{} ({error})", tr(words))
}

/// What the library says about a picture. About its limits it has few words, which go behind those for people.
fn text(error: ImageError) -> String {
    match error {
        ImageError::Limits(_) => format!("{} ({error})", tr(TOO_LARGE)),
        _ => error.to_string(),
    }
}

/// Ending and name of the formats to save in.
pub const FORMATS: &[(&str, &str)] = &[
    ("jpg", "JPEG"),
    ("png", "PNG"),
    ("webp", "WebP"),
    ("gif", "GIF"),
    ("tif", "TIFF"),
    ("bmp", "BMP"),
    ("ico", "ICO"),
    ("tga", "TGA"),
    ("ppm", "PPM"),
    ("qoi", "QOI"),
];

/// Other endings of these formats, each with the one it stands for.
const ALIASES: &[(&str, &str)] =
    &[("jpeg", "jpg"), ("jpe", "jpg"), ("jfif", "jpg"), ("tiff", "tif"), ("dib", "bmp"), ("pnm", "ppm")];

/// Endings of the pictures that can only be read.
const ONLY_READ: &[&str] = &["apng", "dds", "exr", "hdr", "ff", "pbm", "pgm", "pam", "pdf"];

/// A picture as it came from the file.
#[derive(Clone)]
pub struct Doc {
    pub path: PathBuf,
    /// the picture, or all pictures of an animation with the milliseconds each one stays
    pub frames: crate::Frames,
    pub page: usize,
    pub pages: usize,
    pub format: String,
    pub bpp: u32,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
    pub exif: Option<Vec<u8>>,
    pub load_ms: u32,
    /// the animation goes on in the file, but no more of it fits into the memory
    pub cut_off: bool,
}

impl Doc {
    /// Fails when a file with this name would get an animation without its end.
    pub fn check_whole(&self, to: &Path) -> Result<(), String> {
        if self.cut_off && can_hold_several(to) {
            return Err(tr("The animation is too long to be saved as a whole.").into());
        }
        Ok(())
    }

    /// What to tell when a file made from this one has only so many of its pages or frames.
    pub fn missing_in(&self, written: usize) -> Option<String> {
        if self.pages > written {
            return Some(tf("Only page {} of {} is saved; TIFF keeps all pages.", &[&(self.page + 1), &self.pages]));
        }
        let whole = written >= self.frames.len() && !self.cut_off;
        (!whole).then(|| tr("Only the first frame is saved; GIF keeps the animation.").into())
    }
}

/// The formats that are written with all pages or frames.
pub fn can_hold_several(path: &Path) -> bool {
    is_tiff(path) || ending(path) == "gif"
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct SaveOptions {
    pub quality: u8,
    pub keep_exif: bool,
    /// 0 fast, 1 normal, 2 small
    #[serde(alias = "png")]
    pub png_level: u8,
    /// 0 none, 1 LZW, 2 deflate, 3 packbits
    #[serde(alias = "tiff")]
    pub tiff_packing: u8,
    pub keep_date: bool,
    pub dpi: u16,
}

impl Default for SaveOptions {
    fn default() -> Self {
        Self { quality: 80, keep_exif: true, png_level: 1, tiff_packing: 1, keep_date: false, dpi: 72 }
    }
}

pub fn ending(path: &Path) -> String {
    path.extension().and_then(|extension| extension.to_str()).unwrap_or_default().to_lowercase()
}

/// The ending in `FORMATS` for this one, None when it cannot be saved.
pub fn format_to_save(ending: &str) -> Option<&'static str> {
    let ending = ALIASES.iter().find(|alias| alias.0 == ending).map_or(ending, |alias| alias.1);
    FORMATS.iter().map(|format| format.0).find(|format| *format == ending)
}

fn own_endings() -> impl Iterator<Item = &'static str> {
    FORMATS.iter().chain(ALIASES).map(|entry| entry.0).chain(ONLY_READ.iter().copied())
}

pub fn endings() -> Vec<String> {
    own_endings().map(String::from).chain(crate::plugin::endings()).collect()
}

pub fn is_picture(path: &Path) -> bool {
    let extension = ending(path);
    own_endings().any(|known| known == extension)
        || crate::plugin::endings().any(|plugin_ending| plugin_ending == extension)
}

pub fn load(path: &Path, page: usize, rotate: bool) -> Result<Doc, String> {
    load_up_to(LIMIT, path, page, rotate)
}

/// Only the first frame of an animation.
pub fn load_first(path: &Path, rotate: bool) -> Result<Doc, String> {
    load_up_to(0, path, 0, rotate)
}

/// All pages of a file with several, or the frames of an animation. Fails when there is not enough memory for them.
pub fn all_pages(doc: &Doc, rotate: bool) -> Result<crate::Frames, String> {
    if doc.pages < 2 {
        return Ok(doc.frames.clone());
    }
    let parts: Result<Vec<_>, _> = pages_in_parts(doc, rotate, true, |_, img, millis| Ok((img, millis)))?.collect();
    Ok(parts?.concat())
}

/// A file with pages, read once for all of them.
pub struct PageReader {
    path: PathBuf,
    data: Vec<u8>,
    pdf: Option<crate::pdf::Reader>,
    rotate: bool,
}

impl PageReader {
    pub fn new(path: &Path, rotate: bool) -> Result<Self, String> {
        let (data, _) = read_file(path)?;
        let pdf = is_pdf(&data, path).then(|| crate::pdf::Reader::new(path));
        Ok(Self { path: path.into(), data, pdf, rotate })
    }

    pub fn page(&self, index: usize) -> Result<(Arc<RgbaImage>, u32), String> {
        if let Some(pdf) = &self.pdf {
            return Ok((Arc::new(pdf.page(index)?.picture), 0));
        }
        Ok(decode(&self.data, &self.path, index, self.rotate)?.frames.swap_remove(0))
    }

    /// The bytes that each page takes in the memory, as its beginning tells them. How large those of a PDF are shows only
    /// when they are drawn: each counts as much as the one that is known.
    fn page_sizes(&self, doc: &Doc) -> Vec<u64> {
        if self.pdf.is_some() {
            return vec![doc.frames[0].0.len() as u64; doc.pages];
        }
        let size = |page| {
            let page = TiffPage::new(&self.data, page);
            let size = open_decoder(page, ImageFormat::Tiff).ok().map(|decoder| decoder.dimensions());
            size.map_or(0, |(width, height)| (u64::from(width) * u64::from(height)).saturating_mul(4))
        };
        tiff_page_offsets(&self.data).into_iter().map(size).collect()
    }
}

/// Works on each page of a file with several, or on each frame of an animation. The results come in their order.
pub fn map_pages<T: Send>(
    doc: &Doc,
    rotate: bool,
    work: impl Fn(usize, Arc<RgbaImage>, u32) -> Result<T, String> + Sync,
) -> Result<Vec<T>, String> {
    if doc.pages < 2 {
        return doc.frames.iter().enumerate().map(|(index, (img, millis))| work(index, img.clone(), *millis)).collect();
    }
    let parts: Result<Vec<_>, _> = pages_in_parts(doc, rotate, false, work)?.collect();
    Ok(parts?.into_iter().flatten().collect())
}

/// The same for a file with several pages, a few at a time. `all_stay`: the pages stay in the memory, which then has to
/// have room for them. A page that cannot be read is told in the same words as a file.
fn pages_in_parts<T: Send>(
    doc: &Doc,
    rotate: bool,
    all_stay: bool,
    work: impl Fn(usize, Arc<RgbaImage>, u32) -> Result<T, String> + Sync,
) -> Result<impl Iterator<Item = Result<Vec<T>, String>>, String> {
    let unreadable = |error: String| in_plain_words(&doc.path, &error);
    let reader = PageReader::new(&doc.path, rotate).map_err(unreadable)?;
    let sizes = reader.page_sizes(doc);
    // several at once, but no more than fit there
    let largest = sizes.iter().copied().max().unwrap_or(0).max(doc.frames[0].0.len() as u64);
    let at_once = (PAGES_AT_ONCE / largest.max(1)).clamp(1, rayon::current_num_threads() as u64) as usize;
    // the pages of a PDF can be smaller than they count, so there only the next ones have to fit
    let ahead = if reader.pdf.is_some() { at_once } else { doc.pages };
    let part = move |first: usize| {
        if all_stay {
            check_room(crate::sys::free_memory(), sizes.iter().skip(first).take(ahead))?;
        }
        let page = |index| {
            let (img, millis) = reader.page(index).map_err(unreadable)?;
            work(index, img, millis)
        };
        // all of them come before the errors are looked at, or else any of them could be told instead of the first
        let pages: Vec<_> = (first..(first + at_once).min(doc.pages)).into_par_iter().map(page).collect();
        pages.into_iter().collect()
    };
    Ok((0..doc.pages).step_by(at_once).map(part))
}

/// Fails when pages of these sizes do not fit into the memory that nobody uses.
fn check_room<'a>(free: Option<u64>, sizes: impl Iterator<Item = &'a u64>) -> Result<(), String> {
    let needed = sizes.fold(0, |sum: u64, size| sum.saturating_add(*size));
    if free.is_some_and(|free| needed > free) {
        return Err(tr("There is not enough free memory for all pages of the file at once.").into());
    }
    Ok(())
}

/// `budget`: an animation ends when its frames take more bytes; 0 reads only the first one.
fn load_up_to(budget: u64, path: &Path, page: usize, rotate: bool) -> Result<Doc, String> {
    let start = Instant::now();
    let (data, metadata) = read_file(path)?;
    let mut doc = decode_up_to(budget, &data, path, page, rotate)?;
    doc.bytes = metadata.len();
    doc.modified = metadata.modified().ok();
    doc.load_ms = start.elapsed().as_millis() as u32;
    Ok(doc)
}

/// The content of a file, and what the system knows about it. Of a PDF only the mark at its beginning, because it can be
/// large and the processes that draw its pages read it themselves.
fn read_file(path: &Path) -> Result<(Vec<u8>, Metadata), String> {
    let read = || {
        let mut file = File::open(path)?;
        let metadata = file.metadata()?;
        let mut data = Vec::new();
        (&mut file).take(PDF_MARK.len() as u64).read_to_end(&mut data)?;
        if !is_pdf(&data, path) {
            file.read_to_end(&mut data)?;
        }
        Ok((data, metadata))
    };
    read().map_err(|error: std::io::Error| error.to_string())
}

pub fn decode(data: &[u8], path: &Path, page: usize, rotate: bool) -> Result<Doc, String> {
    decode_up_to(LIMIT, data, path, page, rotate)
}

fn decode_up_to(budget: u64, data: &[u8], path: &Path, page: usize, rotate: bool) -> Result<Doc, String> {
    let mut doc = Doc {
        path: path.to_path_buf(),
        frames: Vec::new(),
        page: 0,
        pages: 1,
        format: ending(path).to_uppercase(),
        bpp: 32,
        bytes: data.len() as u64,
        modified: None,
        exif: None,
        load_ms: 0,
        cut_off: false,
    };
    if is_pdf(data, path) {
        let page = crate::pdf::Reader::new(path).page(page)?;
        (doc.format, doc.page, doc.pages) = ("PDF".into(), page.page, page.pages);
        doc.frames.push((Arc::new(page.picture), 0));
        return Ok(doc);
    }
    // the content counts, not the name; TGA and drawings have no mark in the content
    let format = image::guess_format(data).ok();
    if format.is_none()
        && let Some(result) = crate::plugin::load_picture(&ending(path), data)
    {
        doc.frames.push((Arc::new(result?), 0));
        return Ok(doc);
    }
    let format = format
        .or_else(|| ImageFormat::from_path(path).ok())
        .ok_or_else(|| tr("This file is no picture the program knows.").to_string())?;
    doc.format = format_name(format);
    if let Some((frames, cut_off)) = animation(data, format, budget).map_err(text)? {
        (doc.frames, doc.cut_off) = (frames, cut_off);
        return Ok(doc);
    }
    if format == ImageFormat::Tiff {
        let page_offsets = tiff_page_offsets(data);
        doc.pages = page_offsets.len().max(1);
        doc.page = page.min(doc.pages - 1);
        if doc.page > 0 {
            decode_still(TiffPage::new(data, page_offsets[doc.page]), format, &mut doc, rotate)?;
            return Ok(doc);
        }
    }
    if format == ImageFormat::Jpeg
        && let Some(decoder) = jpeg_start(ZCursor::new(data))
    {
        // while the scans are read the picture itself is there as well, with 3 bytes for a pixel
        check_room_for(jpeg_coefficients(&decoder, 3)).map_err(text)?;
    }
    decode_still(Cursor::new(data), format, &mut doc, rotate)?;
    Ok(doc)
}

const PDF_MARK: &[u8] = b"%PDF";

fn is_pdf(data: &[u8], path: &Path) -> bool {
    data.starts_with(PDF_MARK) || ending(path) == "pdf"
}

fn format_name(format: ImageFormat) -> String {
    match format {
        ImageFormat::Jpeg => "JPEG".into(),
        ImageFormat::WebP => "WebP".into(),
        other_format => format!("{other_format:?}").to_uppercase(),
    }
}

/// The decoder of a picture that stands still. Side data that would unpack to more than `SIDE_DATA` is left out.
fn open_decoder<'a>(
    mut source: impl BufRead + Seek + 'a,
    format: ImageFormat,
) -> image::ImageResult<Box<dyn ImageDecoder + 'a>> {
    if format == ImageFormat::Ico {
        let mut data = Vec::new();
        source.read_to_end(&mut data)?;
        hide_icon_profiles(&mut data);
        return Ok(Box::new(ImageReader::with_format(Cursor::new(data), format).into_decoder()?));
    }
    if format == ImageFormat::WebP {
        return Ok(Box::new(WebP::new(source)?));
    }
    // a PNG unpacks its profile at once; the others get their limit for the pixels here
    let most = if format == ImageFormat::Png { png_limits(&mut source)? } else { limits(LIMIT) };
    let mut reader = ImageReader::with_format(source, format);
    reader.limits(most);
    Ok(Box::new(reader.into_decoder()?))
}

/// What a PNG may take beside its pixels. Its texts stay packed, so they need no more than the file is long, a few times.
fn png_limits(source: &mut impl Seek) -> std::io::Result<image::Limits> {
    let length = source.seek(SeekFrom::End(0))?;
    source.rewind()?;
    Ok(limits(SIDE_DATA + 3 * length))
}

/// Gives the colour profiles of the PNGs in an icon another name, so that they are skipped: nobody uses them, but they
/// would be unpacked without a limit.
fn hide_icon_profiles(data: &mut [u8]) {
    // entries may share a picture
    let mut seen = HashSet::new();
    for entry in 0..read_number(data, 4, 2, true).unwrap_or(0) {
        let Some(start) = read_number(data, 6 + entry * 16 + 12, 4, true) else { break };
        if read_number(data, start, 8, false) != Some(0x8950_4e47_0d0a_1a0a) {
            continue;
        }
        let mut at = start + 8;
        while seen.insert(at)
            && let Some(length) = read_number(data, at, 4, false)
            && let Some(name) = data.get_mut(at as usize + 4..at as usize + 8)
            && name != b"IDAT"
        {
            if name == b"iCCP" {
                name.copy_from_slice(b"icCP");
            }
            at += 12 + length;
        }
    }
}

/// A WebP that stands still. The library makes room for as much side data as the file names before it looks for it, so
/// here that may be no more than the file is long.
struct WebP<R>(image_webp::WebPDecoder<R>);

impl<R: BufRead + Seek> WebP<R> {
    fn new(mut source: R) -> image::ImageResult<Self> {
        let length = source.seek(SeekFrom::End(0))?;
        source.rewind()?;
        let mut decoder = image_webp::WebPDecoder::new(source).map_err(webp_error)?;
        decoder.set_memory_limit(length.min(SIDE_DATA) as usize);
        Ok(Self(decoder))
    }
}

fn webp_error(error: image_webp::DecodingError) -> ImageError {
    match error {
        image_webp::DecodingError::IoError(error) => ImageError::IoError(error),
        error => ImageError::Decoding(DecodingError::new(ImageFormat::WebP.into(), error)),
    }
}

impl<R: BufRead + Seek> ImageDecoder for WebP<R> {
    fn dimensions(&self) -> (u32, u32) {
        self.0.dimensions()
    }

    fn color_type(&self) -> ColorType {
        if self.0.has_alpha() { ColorType::Rgba8 } else { ColorType::Rgb8 }
    }

    fn icc_profile(&mut self) -> image::ImageResult<Option<Vec<u8>>> {
        self.0.icc_profile().map_err(webp_error)
    }

    fn exif_metadata(&mut self) -> image::ImageResult<Option<Vec<u8>>> {
        self.0.exif_metadata().map_err(webp_error)
    }

    fn read_image(mut self, pixels: &mut [u8]) -> image::ImageResult<()> {
        self.0.read_image(pixels).map_err(webp_error)
    }

    fn read_image_boxed(self: Box<Self>, pixels: &mut [u8]) -> image::ImageResult<()> {
        (*self).read_image(pixels)
    }
}

/// Reads a picture that stands still into `doc`.
fn decode_still(source: impl BufRead + Seek, format: ImageFormat, doc: &mut Doc, rotate: bool) -> Result<(), String> {
    let mut decoder = open_decoder(source, format).map_err(text)?;
    check_decoder(&decoder).map_err(text)?;
    doc.bpp = decoder.original_color_type().bits_per_pixel() as u32;
    doc.exif = decoder.exif_metadata().ok().flatten();
    let icc = decoder.icc_profile().ok().flatten();
    let turn = decoder.orientation().ok();
    let mut img = match DynamicImage::from_decoder(decoder).map_err(text)? {
        DynamicImage::ImageRgb8(img) => with_alpha(&img),
        img => img.into_rgba8(),
    };
    if let Some(turn) = turn.filter(|_| rotate) {
        img = turned(img, turn);
        if let Some(exif) = &mut doc.exif {
            let _ = Orientation::remove_from_exif_chunk(exif);
        }
    }
    if let Some(icc) = icc {
        to_srgb(&mut img, &icc);
    }
    doc.frames.push((Arc::new(img), 0));
    Ok(())
}

fn turned(img: RgbaImage, turn: Orientation) -> RgbaImage {
    use Orientation::*;
    let (img, turn) = match turn {
        Rotate90 => (quarter_turn(&img, true), NoTransforms),
        Rotate90FlipH => (quarter_turn(&img, true), FlipHorizontal),
        Rotate270 => (quarter_turn(&img, false), NoTransforms),
        Rotate270FlipH => (quarter_turn(&img, false), FlipHorizontal),
        turn => (img, turn),
    };
    let mut img = DynamicImage::ImageRgba8(img);
    img.apply_orientation(turn);
    img.into_rgba8()
}

/// Reads the beginning of a JPEG with the settings of `image`, which would read all of the file for it.
fn jpeg_start<R: ZByteReaderTrait>(source: R) -> Option<JpegDecoder<R>> {
    let options = DecoderOptions::default().set_strict_mode(false).set_max_width(usize::MAX);
    let mut decoder = JpegDecoder::new_with_options(source, options.set_max_height(usize::MAX));
    decoder.decode_headers().ok()?;
    Some(decoder)
}

fn jpeg_size<R: ZByteReaderTrait>(decoder: &JpegDecoder<R>) -> Option<(u32, u32)> {
    let (width, height) = decoder.dimensions()?;
    Some((width as u32, height as u32))
}

fn jpeg_orientation<R: ZByteReaderTrait>(decoder: &JpegDecoder<R>) -> Orientation {
    decoder.exif().and_then(|exif| Orientation::from_exif_chunk(exif)).unwrap_or(Orientation::NoTransforms)
}

/// What a JPEG that brings its picture in several scans keeps in the memory until the last one, 0 for others. `beside`:
/// more bytes for each pixel that are there at the same time.
fn jpeg_coefficients<R: ZByteReaderTrait>(decoder: &JpegDecoder<R>, beside: u64) -> u64 {
    if decoder.buffers_all_coefficients() != Some(true) {
        return 0;
    }
    let (width, height) = jpeg_size(decoder).unwrap_or_default();
    // the library keeps them as i16 for progressive files and as i32 for others
    let bytes = if decoder.decoded_scans().is_some() { 2 } else { 4 };
    let colors = decoder.info().map_or(4, |info| u64::from(info.components));
    u64::from(width) * u64::from(height) * (colors * bytes + beside)
}

/// Width and height as they are in the file, before it is turned.
fn size_in_file(path: &Path) -> Option<(u32, u32)> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let format = reader.format()?;
    if format == ImageFormat::Jpeg {
        return jpeg_size(&jpeg_start(reader.into_inner())?);
    }
    Some(open_decoder(reader.into_inner(), format).ok()?.dimensions())
}

/// The bytes that it may take to read a file, to make these changes and to save it; without `ops` it is only read. None
/// when nothing can be told without reading it.
pub fn memory_to_work(path: &Path, ops: Option<&[Op]>) -> Option<u64> {
    let reader = ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let format = reader.format()?;
    let mut source = reader.into_inner();
    if format == ImageFormat::Jpeg {
        let decoder = jpeg_start(source)?;
        let size = jpeg_size(&decoder)?;
        let reading = memory_for(size, ColorType::Rgb8).max(jpeg_coefficients(&decoder, 3));
        return Some(ops.map_or(reading, |ops| reading.max(memory_to_change(size, ops))));
    }
    let frames = count_frames(&mut source, format).map_or(0, |frames| frames.0 as u64);
    source.rewind().ok()?;
    if let Some(ops) = ops.filter(|_| format == ImageFormat::Tiff) {
        return memory_for_pages(source, ops);
    }
    let decoder = open_decoder(source, format).ok()?;
    let reading = memory_for(decoder.dimensions(), decoder.color_type());
    if ops.is_none() && frames == 0 {
        return Some(reading);
    }
    // an animation keeps its frames, and what its decoder needs beside them is no more than for a change
    let frame = memory_to_change(decoder.dimensions(), &[]) / 4;
    let changing = memory_to_change(decoder.dimensions(), ops.unwrap_or_default());
    let kept = frames.min(LIMIT / frame.max(1)).saturating_mul(frame.max(changing / 4));
    Some(reading.max(changing).max(if frames > 0 { frame * 4 } else { 0 }).saturating_add(kept))
}

/// What a picture takes while it is changed and saved: up to 16 bytes for a pixel.
pub fn memory_to_change(size: (u32, u32), ops: &[Op]) -> u64 {
    let pixels = |(width, height)| u64::from(width) * u64::from(height);
    let (mut now, mut most) = (size, 0);
    for op in ops {
        match op {
            Op::Resize(resize) => now = resize.target(now.0, now.1),
            _ => most = pixels(now).max(most),
        }
    }
    most = pixels(now).max(most);
    // one that becomes smaller first is only read
    let read = if most < pixels(size) { pixels(size).saturating_mul(4) } else { 0 };
    most.saturating_mul(16).saturating_add(read)
}

/// The same for a TIFF, of which several pages are worked on at once. They can be larger than the first one.
fn memory_for_pages(source: impl BufRead + Seek, ops: &[Op]) -> Option<u64> {
    let mut decoder = tiff::decoder::Decoder::new(source).ok()?;
    let (mut largest, mut all) = (0, 0_u64);
    for _ in 0..MOST_PAGES {
        let size = decoder.dimensions().ok()?;
        let page = memory_to_change(size, &[]).max(memory_to_change(size, ops));
        (largest, all) = (page.max(largest), all.saturating_add(page));
        if !decoder.more_images() || decoder.next_image().is_err() {
            break;
        }
    }
    Some(largest.max(all.min(PAGES_AT_ONCE * 4)))
}

/// How many frames an animation has, and whether the file has all of them. Nothing is unpacked, so damage inside a frame
/// goes unnoticed. None for a picture that stands still, though every GIF counts as an animation.
fn count_frames(source: impl BufRead + Seek, format: ImageFormat) -> Option<(usize, bool)> {
    match format {
        ImageFormat::Gif => {
            let mut options = ::gif::DecodeOptions::new();
            options.skip_frame_decoding(true);
            let mut decoder = options.read_info(source).ok()?;
            let mut count = 0;
            loop {
                match decoder.next_frame_info() {
                    Ok(Some(_)) => count += 1,
                    end => return Some((count, end.is_ok())),
                }
            }
        }
        ImageFormat::WebP => {
            let decoder = image_webp::WebPDecoder::new(source).ok()?;
            decoder.is_animated().then(|| (decoder.num_frames() as usize, true))
        }
        ImageFormat::Png => count_png_frames(source),
        _ => None,
    }
}

/// The library believes the number at the beginning, but there are no more frames than have a head.
fn count_png_frames(mut source: impl BufRead + Seek) -> Option<(usize, bool)> {
    source.seek(SeekFrom::Start(8)).ok()?;
    let (mut told, mut found) = (None, 0);
    let mut head = [0; 12];
    while source.read_exact(&mut head[..8]).is_ok() {
        let length = read_number(&head, 0, 4, false)? as i64;
        let mut rest = length + 4;
        match &head[4..8] {
            b"acTL" if told.is_none() => {
                source.read_exact(&mut head[8..]).ok()?;
                told = read_number(&head, 8, 4, false);
                rest -= 4;
            }
            b"fcTL" => found += 1,
            b"IDAT" if told.is_none() => return None,
            b"IEND" => break,
            _ => {}
        }
        source.seek_relative(rest).ok()?;
    }
    let told = told? as usize;
    Some((found.min(told), found == told))
}

/// What a file tells about its picture without reading the pixels.
pub struct Header {
    pub format: String,
    pub size: (u32, u32),
    pub bpp: u32,
    pub bytes: u64,
    /// or the frames of an animation
    pub pages: usize,
}

/// None for files with pages, for those of plugins and for those whose beginning is damaged or whose end is missing:
/// they have to be read. Damage in between goes unnoticed.
pub fn read_header(path: &Path, rotate: bool) -> Option<Header> {
    // opened once: with a virus scanner that takes longer than all the reading
    let file = File::open(path).ok()?;
    let bytes = file.metadata().ok()?.len();
    let format = ImageReader::new(from_start(&file)?).with_guessed_format().ok()?.format()?;
    let frames = count_frames(from_start(&file)?, format);
    if !is_whole(&file, bytes, format)? || frames.is_some_and(|(count, whole)| count == 0 || !whole) {
        return None;
    }
    if let Some((pages, _)) = frames {
        let (decoder, needed) = with_limits(open_decoder(from_start(&file)?, format).ok()?, format).ok()?;
        check_room_for(needed).ok()?;
        let color = decoder.color_type();
        // the library takes no animation with deep colours
        let is_deep = color.bytes_per_pixel() > color.channel_count();
        let format = format_name(format);
        return (!is_deep).then(|| Header { format, size: decoder.dimensions(), bpp: 32, bytes, pages });
    }
    let ((width, height), bpp, turn) = if format == ImageFormat::Jpeg {
        let decoder = jpeg_start(from_start(&file)?)?;
        let bpp = if decoder.input_colorspace()? == ColorSpace::Luma { 8 } else { 24 };
        (jpeg_size(&decoder)?, bpp, jpeg_orientation(&decoder))
    } else {
        let mut decoder = open_decoder(from_start(&file)?, format).ok()?;
        let bpp = decoder.original_color_type().bits_per_pixel() as u32;
        check_decoder(&decoder).ok()?;
        (decoder.dimensions(), bpp, decoder.orientation().unwrap_or(Orientation::NoTransforms))
    };
    check_size(width, height).ok()?;
    let on_its_side = rotate && turn.to_exif() > 4;
    let size = if on_its_side { (height, width) } else { (width, height) };
    Some(Header { format: format_name(format), size, bpp, bytes, pages: 1 })
}

fn from_start(mut file: &File) -> Option<std::io::BufReader<&File>> {
    file.rewind().ok()?;
    Some(std::io::BufReader::new(file))
}

/// Whether all of the file is there, as far as its first and last bytes tell. No for formats where they do not.
fn is_whole(mut file: &File, bytes: u64, format: ImageFormat) -> Option<bool> {
    let mut eight_at = |place: SeekFrom| {
        let mut eight = [0; 8];
        file.seek(place).and_then(|_| file.read_exact(&mut eight)).ok()?;
        Some(eight)
    };
    let (start, end) = (eight_at(SeekFrom::Start(0))?, eight_at(SeekFrom::End(-8))?);
    Some(match format {
        // where the frames of a GIF are counted a missing end shows
        ImageFormat::Jpeg | ImageFormat::Gif => true,
        ImageFormat::Bmp => (1..=bytes).contains(&read_number(&start, 2, 4, true)?),
        ImageFormat::Qoi => end == [0, 0, 0, 0, 0, 0, 0, 1],
        ImageFormat::Png => end == *b"IEND\xaeB`\x82",
        ImageFormat::WebP => read_number(&start, 4, 4, true)? + 8 <= bytes,
        _ => false,
    })
}

/// The same as `into_rgba8`, on all cores.
fn with_alpha(img: &image::RgbImage) -> RgbaImage {
    let mut out = RgbaImage::new(img.width(), img.height());
    out.par_chunks_mut(4 << 16).zip(img.par_chunks(3 << 16)).for_each(|(out, source)| {
        for (to, [r, g, b]) in out.as_chunks_mut::<4>().0.iter_mut().zip(source.as_chunks::<3>().0) {
            *to = [*r, *g, *b, 255];
        }
    });
    out
}

/// The decoder of an animation, and the bytes it needs for a frame: several copies of the whole picture.
fn with_limits<D: ImageDecoder>(mut decoder: D, format: ImageFormat) -> image::ImageResult<(D, u64)> {
    let (width, height) = decoder.dimensions();
    check_size(width, height)?;
    let copy = u64::from(width) * u64::from(height) * 4;
    // of a GIF two are enough for a frame that fills the picture, and the decoder counts them itself
    let bytes = if format == ImageFormat::Gif { (3 * copy).min(DECODER_LIMIT) } else { 4 * copy };
    // a frame can claim to be larger than the picture
    decoder.set_limits(limits((bytes + SIDE_DATA).min(DECODER_LIMIT)))?;
    Ok((decoder, bytes))
}

/// Fails when the next frame, for which the decoder needs so many bytes, has no room beside those that are `kept`.
fn check_next_frame(kept: u64, bytes: u64, budget: u64) -> image::ImageResult<()> {
    if kept == 0 {
        return check_room_for(bytes);
    }
    // the same proportion as between the two limits
    limits(budget * 2).reserve(kept + bytes)?;
    check_room_for((bytes + LEFT_FREE).min(DECODER_LIMIT))
}

/// The frames of an animated file, None for a picture that stands still. True: `budget` lets in no more, and the file
/// has more. Above 134 megapixels it only may have more: to look for the next frame would take too much memory.
fn animation(data: &[u8], format: ImageFormat, budget: u64) -> image::ImageResult<Option<(crate::Frames, bool)>> {
    let mut cursor = Cursor::new(data);
    let (mut frames, bytes) = match format {
        ImageFormat::Gif => {
            let (decoder, bytes) = with_limits(gif::GifDecoder::new(cursor)?, format)?;
            (decoder.into_frames(), bytes)
        }
        ImageFormat::WebP => {
            let decoder = webp::WebPDecoder::new(cursor)?;
            if !decoder.has_animation() {
                return Ok(None);
            }
            let (decoder, bytes) = with_limits(decoder, format)?;
            (decoder.into_frames(), bytes)
        }
        ImageFormat::Png => {
            let most = png_limits(&mut cursor)?;
            let decoder = png::PngDecoder::with_limits(cursor, most)?;
            if !decoder.is_apng()? {
                return Ok(None);
            }
            let (decoder, bytes) = with_limits(decoder, format)?;
            (decoder.apng()?.into_frames(), bytes)
        }
        _ => return Ok(None),
    };
    let (mut list, mut size) = (Vec::new(), 0);
    loop {
        let next = check_next_frame(size, bytes, budget).and_then(|()| frames.next().transpose());
        let frame = match next {
            Ok(Some(frame)) => frame,
            Ok(None) => break,
            Err(ImageError::Limits(_)) if !list.is_empty() => return Ok(Some((list, true))),
            // a damaged end still leaves the frames before
            Err(_) if !list.is_empty() => break,
            Err(error) => return Err(error),
        };
        let (numer, denom) = frame.delay().numer_denom_ms();
        let millis = numer / denom.max(1);
        let img = frame.into_buffer();
        size += img.len() as u64;
        if size > budget && !list.is_empty() {
            return Ok(Some((list, true)));
        }
        // browsers show 0 and 10 ms as 100 ms, and files are made for that
        list.push((Arc::new(img), if millis <= 10 { 100 } else { millis }));
    }
    Ok(Some((list, false)).filter(|(list, _)| !list.is_empty()))
}

/// Converts to the colours of the screen when the file brings another profile.
fn to_srgb(img: &mut RgbaImage, icc: &[u8]) {
    use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
    let Ok(source) = ColorProfile::new_from_slice(icc) else { return };
    if source.color_space != DataColorSpace::Rgb {
        return;
    }
    let to = ColorProfile::new_srgb();
    let Ok(converter) = source.create_transform_8bit(Layout::Rgba, &to, Layout::Rgba, TransformOptions::default())
    else {
        return;
    };
    let row = img.width() as usize * 4;
    img.par_chunks_mut(row * 64).for_each(|band| {
        let original_rows = band.to_vec();
        for (source_row, target_row) in original_rows.chunks_exact(row).zip(band.chunks_exact_mut(row)) {
            let _ = converter.transform(source_row, target_row);
        }
    });
}

fn read_number(data: &[u8], at: u64, len: usize, little: bool) -> Option<u64> {
    let bytes = data.get(usize::try_from(at).ok()?..)?.get(..len)?;
    let add = |number: u64, byte: &u8| number << 8 | *byte as u64;
    Some(if little { bytes.iter().rev().fold(0, add) } else { bytes.iter().fold(0, add) })
}

/// More pages than any file has: the end of one whose pages lead in a circle.
const MOST_PAGES: usize = 10_000;

/// Where the pages of a TIFF file begin.
fn tiff_page_offsets(data: &[u8]) -> Vec<u64> {
    let (little, big) = (data.starts_with(b"II"), read_number(data, 2, 2, data.starts_with(b"II")) == Some(43));
    // BigTIFF has wider numbers: first page, count of entries, entry, next page
    let (first, count, entry, next) = if big { (8, 8, 20, 8) } else { (4, 2, 12, 4) };
    let mut pages = Vec::new();
    let mut at = read_number(data, first, next, little);
    while let Some(page_offset) =
        at.filter(|&offset| offset != 0 && !pages.contains(&offset) && pages.len() < MOST_PAGES)
    {
        let Some(entry_count) = read_number(data, page_offset, count, little) else { break };
        pages.push(page_offset);
        at = entry_count
            .checked_mul(entry)
            .and_then(|table_size| table_size.checked_add(page_offset)?.checked_add(count as u64))
            .and_then(|position| read_number(data, position, next, little));
    }
    pages
}

/// A TIFF file with another page as its first one, which is the one decoders read. Only the head is a copy.
struct TiffPage<'a> {
    head: Vec<u8>,
    data: &'a [u8],
    at: usize,
}

impl<'a> TiffPage<'a> {
    fn new(data: &'a [u8], page_offset: u64) -> Self {
        let little = data.starts_with(b"II");
        let (at, len) = if read_number(data, 2, 2, little) == Some(43) { (8, 8) } else { (4, 4) };
        let offset = if little {
            page_offset.to_le_bytes()[..len].to_vec()
        } else {
            page_offset.to_be_bytes()[8 - len..].to_vec()
        };
        Self { head: [&data[..at], &offset].concat(), data, at: 0 }
    }
}

impl BufRead for TiffPage<'_> {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        Ok(self.head.get(self.at..).filter(|rest| !rest.is_empty()).or(self.data.get(self.at..)).unwrap_or_default())
    }

    fn consume(&mut self, amount: usize) {
        self.at += amount;
    }
}

impl Read for TiffPage<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        let count = self.fill_buf()?.read(out)?;
        self.consume(count);
        Ok(count)
    }
}

impl Seek for TiffPage<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        let mut place = Cursor::new(self.data);
        place.set_position(self.at as u64);
        self.at = place.seek(to)? as usize;
        Ok(self.at as u64)
    }
}

pub fn is_opaque(img: &RgbaImage) -> bool {
    img.par_chunks(1 << 20).all(|chunk| chunk.iter().skip(3).step_by(4).all(|&a| a == 255))
}

/// The pixels without transparency, on white.
pub fn rgb_on_white(img: &[u8]) -> Vec<u8> {
    let mut out = vec![0; img.len() / 4 * 3];
    out.par_chunks_mut(3 << 16).zip(img.par_chunks(4 << 16)).for_each(|(out, source)| {
        for (to, [r, g, b, a]) in out.as_chunks_mut::<3>().0.iter_mut().zip(source.as_chunks::<4>().0) {
            let alpha = *a as u32;
            let on_white = |value: u8| ((value as u32 * alpha + 255 * (255 - alpha) + 127) / 255) as u8;
            *to = if alpha == 255 { [*r, *g, *b] } else { [*r, *g, *b].map(on_white) };
        }
    });
    out
}

/// Writes one picture, or an animation or several pages where the format has them.
pub fn save(
    frames: &[(Arc<RgbaImage>, u32)],
    path: &Path,
    opt: &SaveOptions,
    exif: Option<&[u8]>,
) -> Result<(), String> {
    save_and_wait(frames, path, opt, exif, true)
}

/// The same; without `wait` a new file need not be on the disk yet, which for many small ones takes half of the time.
/// That is enough where the picture is still in another file too.
pub fn save_and_wait(
    frames: &[(Arc<RgbaImage>, u32)],
    path: &Path,
    opt: &SaveOptions,
    exif: Option<&[u8]>,
    wait: bool,
) -> Result<(), String> {
    let saved = match format_to_save(&ending(path)) {
        Some("tif") if !frames.is_empty() => save_tiff(path, opt, wait, std::iter::once(Ok(frames))),
        Some("gif") if !frames.is_empty() => {
            check_sides(frames, "gif")?;
            save_in_parts(path, opt, wait, |out| write_gif(out, frames))
        }
        _ => {
            let data = encode(frames, &ending(path), opt, exif)?;
            write_keeping_date(path, opt.keep_date, wait, |part| std::fs::write(part, data))
        }
    };
    saved.map_err(|error| format!("{}: {error}", path.display()))
}

/// Saves all pages of a file with several as TIFF, with what `work` makes of each. Only a few are in the memory at a time.
pub fn save_pages(
    doc: &Doc,
    rotate: bool,
    path: &Path,
    opt: &SaveOptions,
    wait: bool,
    work: impl Fn(usize, Arc<RgbaImage>, u32) -> Result<(Arc<RgbaImage>, u32), String> + Sync,
) -> Result<(), String> {
    // what is wrong with a page has nothing to do with the new file
    let mut bad_page = None;
    let pages = pages_in_parts(doc, rotate, false, work)?.map(|part| {
        part.map_err(|error| {
            bad_page = Some(error);
            ErrorKind::InvalidData.into()
        })
    });
    let saved = save_tiff(path, opt, wait, pages);
    saved.map_err(|error| bad_page.unwrap_or_else(|| format!("{}: {error}", path.display())))
}

fn save_tiff<F: AsRef<[(Arc<RgbaImage>, u32)]>>(
    path: &Path,
    opt: &SaveOptions,
    wait: bool,
    parts: impl Iterator<Item = std::io::Result<F>>,
) -> std::io::Result<()> {
    save_in_parts(path, opt, wait, |out| write_tiff(out, opt, parts))
}

/// Saves what `write` makes, without having all of the file in the memory.
fn save_in_parts(
    path: &Path,
    opt: &SaveOptions,
    wait: bool,
    write: impl FnOnce(&mut BufWriter<File>) -> std::io::Result<()>,
) -> std::io::Result<()> {
    write_keeping_date(path, opt.keep_date, wait, |part| {
        let mut out = BufWriter::with_capacity(1 << 20, File::create(part)?);
        write(&mut out)?;
        out.flush()
    })
}

/// Writes the file as `write_beside` does; with `keep_date` it gets the date the file had before.
fn write_keeping_date(
    path: &Path,
    keep_date: bool,
    wait: bool,
    fill: impl FnOnce(&Path) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let date = std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok().filter(|_| keep_date);
    write_beside(path, wait, fill)?;
    if let Some(modified) = date {
        set_date(path, modified);
    }
    Ok(())
}

pub fn set_date(path: &Path, date: SystemTime) {
    let _ = File::options().write(true).open(path).and_then(|file| file.set_modified(date));
}

/// A turn that a JPG can take without being packed again.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum JpegTurn {
    Left,
    Right,
    Half,
    FlipH,
    FlipV,
}

pub fn is_tiff(path: &Path) -> bool {
    format_to_save(&ending(path)) == Some("tif")
}

pub fn is_jpeg(path: &Path) -> bool {
    format_to_save(&ending(path)) == Some("jpg")
}

/// Turns a JPG without any loss: the packed picture stays as it is, only the note of how to hold it changes (EXIF
/// orientation). So it works for every size, also where moving the packed blocks would cut off an edge.
pub fn turn_jpeg(path: &Path, turn: JpegTurn, keep_date: bool) -> Result<(), String> {
    let told = |error: String| format!("{}: {error}", path.display());
    let data = std::fs::read(path).map_err(|error| told(error.to_string()))?;
    let turned = with_turn(&data, turn).ok_or_else(|| told("JPEG / EXIF?".into()))?;
    let write = |part: &Path| std::fs::write(part, &turned);
    write_keeping_date(path, keep_date, true, write).map_err(|error| told(error.to_string()))
}

/// The number of the orientation after one more turn.
fn next_orientation(now: u8, turn: JpegTurn) -> u8 {
    // first mirrored, then so many quarters to the right
    const MEANING: [(bool, u8); 8] =
        [(false, 0), (true, 0), (false, 2), (true, 2), (true, 3), (false, 1), (true, 1), (false, 3)];
    let (mirrored, quarters) = MEANING[(now.clamp(1, 8) - 1) as usize];
    let after = match turn {
        JpegTurn::Right => (mirrored, quarters + 1),
        JpegTurn::Half => (mirrored, quarters + 2),
        JpegTurn::Left => (mirrored, quarters + 3),
        JpegTurn::FlipH => (!mirrored, 4 - quarters),
        JpegTurn::FlipV => (!mirrored, 6 - quarters),
    };
    MEANING.iter().position(|meaning| *meaning == (after.0, after.1 % 4)).map_or(1, |index| index as u8 + 1)
}

fn with_turn(data: &[u8], turn: JpegTurn) -> Option<Vec<u8>> {
    const MARK: &[u8] = b"Exif\0\0";
    if !data.starts_with(&[0xff, 0xd8]) {
        return None;
    }
    // the parts before the packed picture: FF, kind, length with itself, content
    let (mut at, mut place) = (2, 2..2);
    let mut tiff = b"II*\0\x08\0\0\0\0\0\0\0\0\0".to_vec();
    while let Some(&[0xff, kind @ 0xe0..=0xef, high, low]) = data.get(at..at + 4) {
        let end = at + 2 + u16::from_be_bytes([high, low]) as usize;
        let content = data.get(at + 4..end)?;
        if kind == 0xe1 && content.starts_with(MARK) {
            (place, tiff) = (at..end, content[MARK.len()..].to_vec());
            break;
        }
        if kind == 0xe0 {
            // JFIF wants to be the first
            place = end..end;
        }
        at = end;
    }
    let content = [MARK, &with_orientation(tiff, turn)?].concat();
    let length = u16::try_from(content.len() + 2).ok()?.to_be_bytes();
    Some([&data[..place.start], &[0xff, 0xe1], &length, &content, &data[place.end..]].concat())
}

/// The EXIF data with the orientation turned; an entry for it is added when there is none.
fn with_orientation(mut tiff: Vec<u8>, turn: JpegTurn) -> Option<Vec<u8>> {
    const ORIENTATION: u64 = 0x112;
    let little = tiff.starts_with(b"II");
    let number = |value: u32, len: usize| {
        if little { value.to_le_bytes()[..len].to_vec() } else { value.to_be_bytes()[4 - len..].to_vec() }
    };
    // tag, type (a short number), how many, value in the first two of four bytes
    let entry_with = |value: u8| {
        [number(ORIENTATION as u32, 2), number(3, 2), number(1, 4), number(value as u32, 2), vec![0; 2]].concat()
    };
    let table = read_number(&tiff, 4, 4, little)?;
    let count = read_number(&tiff, table, 2, little)?;
    let first = usize::try_from(table).ok()? + 2;
    let end = first + count as usize * 12;
    let next_table = tiff.get(end..end + 4)?.to_vec();
    let mut entries: Vec<Vec<u8>> = tiff[first..end].chunks(12).map(<[u8]>::to_vec).collect();
    let tag = |entry: &[u8]| read_number(entry, 0, 2, little).unwrap_or(0);
    if let Some(index) = entries.iter().position(|entry| tag(entry) == ORIENTATION) {
        let now = read_number(&entries[index], 8, 2, little)?;
        let entry = entry_with(next_orientation(now.min(8) as u8, turn));
        tiff[first + index * 12..][..12].copy_from_slice(&entry);
        return Some(tiff);
    }
    // a longer table at the end, so that everything else stays where the other entries look for it
    let place = entries.partition_point(|entry| tag(entry) < ORIENTATION);
    entries.insert(place, entry_with(next_orientation(1, turn)));
    tiff.resize(tiff.len().next_multiple_of(2), 0);
    let table = number(u32::try_from(tiff.len()).ok()?, 4);
    tiff[4..8].copy_from_slice(&table);
    tiff.extend([number(entries.len() as u32, 2), entries.concat(), next_table].concat());
    Some(tiff)
}

/// The EXIF data without the small pictures in it. They show the picture as it was before it was cropped or painted
/// over, and other programs show them instead of the picture. Everything else stays where it is.
fn without_previews(exif: &[u8]) -> Vec<u8> {
    // some WebP files have the mark of a JPG here
    let mut tiff = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif).to_vec();
    let _ = remove_second_table(&mut tiff);
    // cameras put larger ones into notes of their own; a picture begins with FF D8 FF, wherever it is
    let mut from = 0;
    while let Some(found) = tiff[from..].windows(3).position(|bytes| bytes == b"\xff\xd8\xff") {
        let start = from + found;
        // the next one begins behind it at the earliest
        from = start + jpeg_length(&tiff[start..]);
        if from == tiff.len() {
            tiff.truncate(start)
        } else {
            tiff[start..from].fill(0)
        }
        from = from.min(tiff.len());
    }
    tiff
}

/// How long the JPG at the beginning of the data is, up to where it stops making sense.
fn jpeg_length(data: &[u8]) -> usize {
    let mut at = 2;
    while let Some(&[0xff, kind]) = data.get(at..at + 2) {
        at += 2;
        if kind == 0xd9 {
            break;
        }
        at += read_number(data, at as u64, 2, false).unwrap_or(0) as usize;
        if kind == 0xda {
            // the packed pixels follow, in which FF 00 is a value and FF D0 to FF D7 are marks of their own
            let is_mark = |pair: &[u8]| pair[0] == 0xff && !matches!(pair[1], 0 | 0xd0..=0xd7);
            at += data.get(at..).and_then(|rest| rest.windows(2).position(is_mark)).unwrap_or(data.len());
        }
    }
    at.min(data.len())
}

/// Empties the table of the preview (IFD1), the strips it leads to, and the link to it in the first table.
fn remove_second_table(tiff: &mut [u8]) -> Option<()> {
    const STRIPS: [u64; 2] = [0x111, 0x117];
    let little = tiff.starts_with(b"II");
    let link = |tiff: &[u8], table: u64| Some(table + 2 + read_number(tiff, table, 2, little)? * 12);
    let first = link(tiff, read_number(tiff, 4, 4, little)?)?;
    let table = read_number(tiff, first, 4, little).filter(|&table| table != 0)?;
    let end = link(tiff, table)?;
    // where the strips are, and how long each is: one number in the entry itself, or a list elsewhere
    let [places, lengths] = STRIPS.map(|tag| -> Vec<u64> {
        let entry = (table + 2..end).step_by(12).find(|&entry| read_number(tiff, entry, 2, little) == Some(tag));
        let list = entry.and_then(|entry| {
            let size = if read_number(tiff, entry + 2, 2, little)? == 3 { 2 } else { 4 };
            let count = read_number(tiff, entry + 4, 4, little)?.min(tiff.len() as u64);
            let at = if count * size > 4 { read_number(tiff, entry + 8, 4, little)? } else { entry + 8 };
            (0..count).map(|index| read_number(tiff, at + index * size, size as usize, little)).collect()
        });
        list.unwrap_or_default()
    });
    let strips = places.iter().zip(&lengths).map(|(place, length)| (*place, place + length));
    let mut parts: Vec<_> = strips.chain([(table, end + 4), (first, first + 4)]).collect();
    // in order, so that strips on top of each other are not emptied again and again
    parts.sort();
    let mut done = 0;
    for (from, to) in parts {
        let to = (to as usize).min(tiff.len()).max(done);
        tiff[(from as usize).clamp(done, to)..to].fill(0);
        done = to;
    }
    Some(())
}

/// First beside the file and then in its place, so that a full disk does not cost the picture that was there. The new
/// file is on the disk before it takes the place of another one, or when the caller wants to wait for that: after a
/// power cut there is the old picture or the new one, not half of it. `fill` writes the file it is given.
pub fn write_beside(path: &Path, wait: bool, fill: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    // a number of its own, because several files can be written at once
    static COUNT: AtomicU32 = AtomicU32::new(0);
    // a link stays one, and the file it leads to gets the picture
    let real = if path.is_symlink() { Cow::Owned(std::fs::canonicalize(path)?) } else { Cow::Borrowed(path) };
    let mut part = real.as_os_str().to_owned();
    part.push(format!(".{}-{}.part", std::process::id(), COUNT.fetch_add(1, Relaxed)));
    let part = Path::new(&part);
    let write = || {
        fill(part)?;
        if wait || real.exists() {
            flush(part)?;
        }
        if let Ok(metadata) = std::fs::metadata(&real) {
            std::fs::set_permissions(part, metadata.permissions())?;
        }
        std::fs::rename(part, &real)
    };
    write().inspect_err(|_| _ = std::fs::remove_file(part))
}

/// Waits until the file is on the disk.
fn flush(path: &Path) -> std::io::Result<()> {
    // Windows wants the right to write for it, which the copy of a write-protected file does not give
    let protected = std::fs::metadata(path)?.permissions();
    let locked = cfg!(windows) && protected.readonly();
    if locked {
        let mut open = protected.clone();
        #[allow(clippy::permissions_set_readonly_false, reason = "only in Windows, where it is a mark of the file")]
        open.set_readonly(false);
        std::fs::set_permissions(path, open)?;
    }
    let file = File::options().read(true).write(cfg!(windows)).open(path)?;
    // some network drives have no way to do it
    file.sync_all().or_else(|error| match (error.kind(), error.raw_os_error()) {
        (ErrorKind::Unsupported | ErrorKind::InvalidInput, _) => Ok(()),
        // ERROR_INVALID_FUNCTION
        (_, Some(1)) if cfg!(windows) => Ok(()),
        _ => Err(error),
    })?;
    if locked { std::fs::set_permissions(path, protected) } else { Ok(()) }
}

pub fn encode(
    frames: &[(Arc<RgbaImage>, u32)],
    ending: &str,
    opt: &SaveOptions,
    exif: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let img = &frames.first().ok_or("no picture")?.0;
    let (width, height) = img.dimensions();
    let mut out = Cursor::new(Vec::new());
    let solid = is_opaque(img);
    let raw = || {
        if solid {
            (Cow::Owned(rgb_on_white(img)), ExtendedColorType::Rgb8)
        } else {
            (Cow::Borrowed(img.as_raw().as_slice()), ExtendedColorType::Rgba8)
        }
    };
    let exif = exif.filter(|_| opt.keep_exif).map(without_previews);
    let format = format_to_save(ending).unwrap_or_default();
    check_sides(frames, format)?;
    match format {
        "jpg" => return jpeg_file(img, opt, exif),
        "png" => {
            use png::CompressionType::{Best, Default, Fast};
            let level = [Fast, Default, Best][opt.png_level.min(2) as usize];
            let mut encoder = png::PngEncoder::new_with_quality(&mut out, level, png::FilterType::Adaptive);
            if let Some(exif_bytes) = exif {
                let _ = encoder.set_exif_metadata(exif_bytes);
            }
            let (data, kind) = raw();
            encoder.write_image(&data, width, height, kind)
        }
        "webp" => {
            let mut encoder = webp::WebPEncoder::new_lossless(&mut out);
            if let Some(exif_bytes) = exif {
                let _ = encoder.set_exif_metadata(exif_bytes);
            }
            let (data, kind) = raw();
            encoder.write_image(&data, width, height, kind)
        }
        "gif" => {
            write_gif(&mut out, frames).map_err(|error| error.to_string())?;
            return Ok(out.into_inner());
        }
        "tif" => {
            write_tiff(&mut out, opt, std::iter::once(Ok(frames))).map_err(|error| error.to_string())?;
            return Ok(out.into_inner());
        }
        "bmp" => bmp::BmpEncoder::new(&mut out).write_image(&rgb_on_white(img), width, height, ExtendedColorType::Rgb8),
        "ico" => icon_sizes(img).and_then(|list| ico::IcoEncoder::new(&mut out).encode_images(&list)),
        "tga" => img.write_to(&mut out, ImageFormat::Tga),
        "qoi" => img.write_to(&mut out, ImageFormat::Qoi),
        "ppm" => {
            let img = image::RgbImage::from_raw(width, height, rgb_on_white(img)).ok_or("size")?;
            img.write_to(&mut out, ImageFormat::Pnm)
        }
        _ => return Err(tf("The program cannot save {} files.", &[&ending.to_uppercase()])),
    }
    .map_err(text)?;
    Ok(out.into_inner())
}

/// Fails when a side is longer than the format has numbers for.
fn check_sides(frames: &[(Arc<RgbaImage>, u32)], format: &str) -> Result<(), String> {
    let most = match format {
        "jpg" | "gif" | "tga" => u16::MAX.into(),
        "webp" => 1 << 14,
        _ => u32::MAX,
    };
    if frames.iter().all(|(img, _)| img.width().max(img.height()) <= most) {
        return Ok(());
    }
    let name = FORMATS.iter().find(|entry| entry.0 == format).map_or(format, |entry| entry.1);
    Err(tf("A {} picture can have at most {} × {} pixels.", &[&name, &most, &most]))
}

fn jpeg_file(img: &RgbaImage, opt: &SaveOptions, exif: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    use jpeg_encoder::{ColorType, Encoder, PixelDensity, SamplingFactor};
    let (width, height) = (img.width() as u16, img.height() as u16);
    let mut out = Vec::new();
    let mut encoder = Encoder::new(&mut out, opt.quality.clamp(1, 100));
    encoder.set_density(PixelDensity::dpi(opt.dpi));
    // full colours; tables made for this picture only save space
    encoder.set_sampling_factor(SamplingFactor::F_1_1);
    encoder.set_optimized_huffman_tables(true);
    if let Some(exif_bytes) = exif {
        let _ = encoder.add_exif_metadata(&exif_bytes);
    }
    let data = rgb_on_white(img);
    if data.as_chunks::<3>().0.iter().all(|pixel| pixel[0] == pixel[1] && pixel[1] == pixel[2]) {
        let gray: Vec<u8> = data.iter().step_by(3).copied().collect();
        encoder.encode(&gray, width, height, ColorType::Luma)
    } else {
        encoder.encode(&data, width, height, ColorType::Rgb)
    }
    .map_err(|error| error.to_string())?;
    Ok(out)
}

fn write_gif(out: &mut impl Write, frames: &[(Arc<RgbaImage>, u32)]) -> std::io::Result<()> {
    // the pages of a file can have different sizes
    let most = |side: fn(&RgbaImage) -> u32| frames.iter().map(|(img, _)| side(img)).max().unwrap_or(0) as u16;
    let (width, height) = (most(RgbaImage::width), most(RgbaImage::height));
    // where a frame can be seen through, the one before it must be gone
    let see_through = frames.iter().any(|(img, _)| !is_opaque(img));
    let write = || -> Result<(), ::gif::EncodingError> {
        let mut encoder = ::gif::Encoder::new(out, width, height, &[])?;
        if frames.len() > 1 {
            encoder.set_repeat(::gif::Repeat::Infinite)?;
        }
        let mut left = frames;
        while !left.is_empty() {
            let (batch, others) = left.split_at(gif_frames_at_once(left)?);
            let packed: std::io::Result<Vec<_>> =
                batch.par_iter().map(|(img, millis)| gif_frame(img, *millis, see_through)).collect();
            for frame in &packed? {
                encoder.write_lzw_pre_encoded_frame(frame)?;
            }
            left = others;
        }
        encoder.into_inner().map(|_| ())
    };
    write().map_err(|error| match error {
        ::gif::EncodingError::Io(error) if error.kind() == ErrorKind::OutOfMemory => {
            std::io::Error::other(tr(TOO_LARGE))
        }
        ::gif::EncodingError::Io(error) => error,
        error => std::io::Error::other(error),
    })
}

/// How many of the next frames are packed at once: one for each core, or as many as there is memory for.
fn gif_frames_at_once(frames: &[(Arc<RgbaImage>, u32)]) -> std::io::Result<usize> {
    // the tables for the colours are largest when these are hardly different
    const TABLES: u64 = 16 << 20;
    let mut count = frames.len().min(rayon::current_num_threads());
    loop {
        let pixels = |(img, _): &(Arc<RgbaImage>, u32)| img.len() / 4;
        let needed = frames[..count].iter().map(|frame| (pixels(frame) + most_packed(pixels(frame))) as u64 + TABLES);
        if is_room_for(needed.sum()) {
            return Ok(count);
        }
        if count == 1 {
            return Err(ErrorKind::OutOfMemory.into());
        }
        count /= 2;
    }
}

/// The most bytes that so many can become with the LZW of a GIF: a code has up to 12 bits and stands for one byte or
/// more, and every few thousand of them there is one to start anew.
fn most_packed(bytes: usize) -> usize {
    bytes + bytes / 2 + bytes / 1024 + 16
}

fn gif_frame(img: &RgbaImage, millis: u32, see_through: bool) -> std::io::Result<::gif::Frame<'static>> {
    // the last place is for pixels that cannot be seen
    let most = 256 - see_through as usize;
    let palette = few_colors(img, most).map_or_else(|| Palette::of_picture(img, most), Palette::new);
    let clear = palette.colors.len() as u8;
    let mut places = Vec::new();
    places.try_reserve_exact(img.len() / 4)?;
    places.resize(img.len() / 4, 0);
    places.par_chunks_mut(1 << 16).zip(img.par_chunks(4 << 16)).for_each(|(places, source)| {
        for (place, [r, g, b, a]) in places.iter_mut().zip(source.as_chunks::<4>().0) {
            *place = if *a == 0 { clear } else { palette.nearest([*r, *g, *b]) };
        }
    });
    let mut colors = palette.colors.concat();
    if see_through {
        colors.extend([0; 3]);
    }
    Ok(::gif::Frame {
        width: img.width() as u16,
        height: img.height() as u16,
        delay: (millis / 10).min(u16::MAX as u32) as u16,
        dispose: if see_through { ::gif::DisposalMethod::Background } else { ::gif::DisposalMethod::Keep },
        transparent: see_through.then_some(clear),
        palette: Some(colors),
        buffer: packed_places(&places)?.into(),
        ..Default::default()
    })
}

/// The same bytes as those of `make_lzw_pre_encoded`, which ends the program when the memory is not enough.
fn packed_places(places: &[u8]) -> std::io::Result<Vec<u8>> {
    use weezl::{BitOrder, encode::Encoder};
    let colors = places.iter().max().map_or(0, |&place| u32::from(place) + 1);
    // the format has no codes with fewer than 2 bits
    let bits = colors.max(4).next_power_of_two().trailing_zeros() as u8;
    let mut packed = Vec::new();
    // the encoder takes 4 KB more for its last bytes
    packed.try_reserve_exact(1 + most_packed(places.len()) + (4 << 10))?;
    packed.push(bits);
    Encoder::new(BitOrder::Lsb, bits).into_vec(&mut packed).encode_all(places).status.map_err(std::io::Error::other)?;
    Ok(packed)
}

/// All colours of a picture that has no more than `most`.
fn few_colors(img: &RgbaImage, most: usize) -> Option<Vec<[u8; 3]>> {
    let mut colors = HashSet::new();
    let mut last = None;
    for &[r, g, b, a] in img.as_chunks::<4>().0 {
        if a > 0 && last != Some([r, g, b]) {
            last = Some([r, g, b]);
            if colors.insert([r, g, b]) && colors.len() > most {
                return None;
            }
        }
    }
    Some(colors.into_iter().collect())
}

/// The usual sizes up to that of the picture, always square.
fn icon_sizes(img: &RgbaImage) -> image::ImageResult<Vec<ico::IcoFrame<'static>>> {
    let (width, height) = img.dimensions();
    let side = width.max(height);
    let square = |size: u32| {
        let scale = size as f64 / side as f64;
        let scaled = |length: u32| ((length as f64 * scale) as u32).max(1);
        let small = crate::ops::resize(img, scaled(width), scaled(height), crate::ops::Filter::Lanczos);
        let mut canvas = RgbaImage::new(size, size);
        let (x, y) = ((size - small.width()) / 2, (size - small.height()) / 2);
        image::imageops::replace(&mut canvas, &small, x as i64, y as i64);
        ico::IcoFrame::as_png(&canvas, size, size, ExtendedColorType::Rgba8)
    };
    [16, 24, 32, 48, 64, 128, 256].into_iter().filter(|&size| size <= side.max(16)).map(square).collect()
}

/// Writes the same file that `write_image` of the library makes, but packed on all cores: a page consists of strips that
/// do not depend on each other. The pages come in parts, so that not all have to be in the memory.
fn write_tiff<F: AsRef<[(Arc<RgbaImage>, u32)]>>(
    out: &mut (impl Write + Seek),
    opt: &SaveOptions,
    mut parts: impl Iterator<Item = std::io::Result<F>>,
) -> std::io::Result<()> {
    let packing = match opt.tiff_packing {
        0 => CompressionMethod::None,
        2 => CompressionMethod::Deflate,
        3 => CompressionMethod::PackBits,
        _ => CompressionMethod::LZW,
    };
    let write = || {
        let mut encoder = TiffEncoder::new(out)?;
        parts.try_for_each(|frames| tiff_pages(&mut encoder, frames?.as_ref(), packing))
    };
    write().map_err(|error: TiffError| match error {
        TiffError::IoError(error) => error,
        // its numbers have 32 bits
        TiffError::IntSizeError => std::io::Error::other(tr("A TIFF file can have at most 4 GB.")),
        error => std::io::Error::other(error),
    })
}

fn tiff_pages<W: Write + Seek>(
    encoder: &mut TiffEncoder<W>,
    frames: &[(Arc<RgbaImage>, u32)],
    packing: CompressionMethod,
) -> tiff::TiffResult<()> {
    let solid: Vec<bool> = frames.par_iter().map(|(img, _)| is_opaque(img)).collect();
    let pages = || frames.iter().zip(&solid).map(|((img, _), solid)| (img, *solid));
    if pages().any(|(img, _)| img.is_empty()) {
        return Err(std::io::Error::other("TIFF: 0").into());
    }
    let strips: Vec<_> = pages()
        .flat_map(|(img, solid)| {
            let row = img.width() as usize * 4;
            img.chunks(row * rows_in_strip(img, solid, packing)).map(move |strip| (strip, solid))
        })
        .collect();
    // about a megabyte for each core at once, so that a large page does not lie in memory twice
    let at_once = rayon::current_num_threads() * if packing == CompressionMethod::PackBits { 64 } else { 1 };
    let mut packed = strips.chunks(at_once).flat_map(|some| {
        some.par_iter().map(|(strip, solid)| packed_strip(strip, *solid, packing)).collect::<Vec<_>>()
    });
    pages().try_for_each(|(img, solid)| tiff_page(encoder, img, solid, packing, &mut packed))
}

fn rows_in_strip(img: &RgbaImage, solid: bool, packing: CompressionMethod) -> usize {
    // PackBits must not go on from one row to the next
    let row = img.width() as usize * if solid { 3 } else { 4 };
    if packing == CompressionMethod::PackBits { 1 } else { 1_000_000_usize.div_ceil(row) }
}

fn packed_strip(strip: &[u8], solid: bool, packing: CompressionMethod) -> std::io::Result<Cow<'_, [u8]>> {
    use tiff::encoder::compression::{CompressionAlgorithm, Deflate, Packbits};
    let pixels = if solid { Cow::Owned(rgb_on_white(strip)) } else { Cow::Borrowed(strip) };
    let mut out = Vec::new();
    match packing {
        CompressionMethod::LZW => {
            use weezl::{BitOrder, encode::Encoder};
            let packed = Encoder::with_tiff_size_switch(BitOrder::Msb, 8).encode(&pixels);
            return packed.map(Cow::Owned).map_err(std::io::Error::other);
        }
        CompressionMethod::Deflate => Deflate::default().write_to(&mut out, &pixels)?,
        CompressionMethod::PackBits => Packbits.write_to(&mut out, &pixels)?,
        _ => return Ok(pixels),
    };
    Ok(out.into())
}

/// Writes the next page; `packed` gives its strips.
fn tiff_page<'a, W: Write + Seek>(
    encoder: &mut TiffEncoder<W>,
    img: &RgbaImage,
    solid: bool,
    packing: CompressionMethod,
    packed: &mut impl Iterator<Item = std::io::Result<Cow<'a, [u8]>>>,
) -> tiff::TiffResult<()> {
    let (channels, rows) = (if solid { 3 } else { 4 }, rows_in_strip(img, solid, packing));
    let mut page = encoder.image_directory()?;
    page.write_tag(Tag::ImageWidth, img.width())?;
    page.write_tag(Tag::ImageLength, img.height())?;
    page.write_tag(Tag::Compression, packing.to_u16())?;
    page.write_tag(Tag::Predictor, Predictor::None.to_u16())?;
    page.write_tag(Tag::PhotometricInterpretation, PhotometricInterpretation::RGB.to_u16())?;
    page.write_tag(Tag::RowsPerStrip, u32::try_from(rows)?)?;
    page.write_tag(Tag::SamplesPerPixel, channels as u16)?;
    page.write_tag(Tag::XResolution, Rational { n: 1, d: 1 })?;
    page.write_tag(Tag::YResolution, Rational { n: 1, d: 1 })?;
    page.write_tag(Tag::ResolutionUnit, ResolutionUnit::None.to_u16())?;
    let (mut places, mut lengths) = (Vec::new(), Vec::new());
    for strip in packed.take((img.height() as usize).div_ceil(rows)) {
        let strip = strip?;
        places.push(u32::try_from(page.write_data(&*strip)?)?);
        lengths.push(u32::try_from(strip.len())?);
    }
    page.write_tag(Tag::BitsPerSample, &[8_u16; 4][..channels])?;
    page.write_tag(Tag::SampleFormat, &[SampleFormat::Uint.to_u16(); 4][..channels])?;
    page.write_tag(Tag::StripOffsets, &places[..])?;
    page.write_tag(Tag::StripByteCounts, &lengths[..])?;
    page.finish()
}

/// A small version for the overview, from the preview inside the file when there is one large enough.
pub fn thumbnail(path: &Path, side: u32, rotate: bool) -> Result<(RgbaImage, (u32, u32)), String> {
    if is_jpeg(path)
        && let Some(r) = exif_thumbnail(path, side, rotate)
    {
        return Ok(r);
    }
    let (data, _) = read_file(path)?;
    if let Some(small) = small_jpeg(&data, path, side, rotate) {
        return Ok(small);
    }
    let _turn = Turn::wait(&data, path);
    let doc = decode_up_to(0, &data, path, 0, rotate)?;
    let img = &doc.frames[0].0;
    Ok((shrink(img, side), img.dimensions()))
}

/// How many pictures can be worked on at once: reading, changing and saving takes up to 16 bytes for a pixel. `free` is
/// the memory nobody uses, of which half may be taken.
fn pictures_at_once(free: u64, largest_pixels: u64, threads: usize) -> usize {
    (free / 2 / largest_pixels.saturating_mul(16).max(1)).clamp(1, threads as u64) as usize
}

/// One of the thumbnails that are made at the same time.
struct Turn;

/// How many of them there are, and the news that one is done.
static TURNS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

impl Turn {
    /// Waits while so many others are made that a picture of this size may not fit into the memory as well. Not for the
    /// threads of rayon: one that waits here could be the one that others wait for.
    fn wait(data: &[u8], path: &Path) -> Self {
        let format = image::guess_format(data).ok().or_else(|| ImageFormat::from_path(path).ok());
        let decoder = format.and_then(|format| open_decoder(Cursor::new(data), format).ok());
        let size = decoder.map_or((0, 0), |decoder| decoder.dimensions());
        let pixels = u64::from(size.0) * u64::from(size.1);
        let most = |free| pictures_at_once(free, pixels, rayon::current_num_threads());
        let too_many = |others: &mut usize| crate::sys::free_memory().is_some_and(|free| *others >= most(free));
        let others = lock(&TURNS.0);
        *TURNS.1.wait_while(others, too_many).unwrap_or_else(PoisonError::into_inner) += 1;
        Self
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        *lock(&TURNS.0) -= 1;
        TURNS.1.notify_all();
    }
}

/// A large JPEG made smaller while it is unpacked, which takes half the time and a small part of the memory. None when
/// it is not that large, or damaged: then the usual way says what is wrong.
fn small_jpeg(data: &[u8], path: &Path, side: u32, rotate: bool) -> Option<(RgbaImage, (u32, u32))> {
    if image::guess_format(data).ok()? != ImageFormat::Jpeg || is_pdf(data, path) {
        return None;
    }
    let mut decoder = jpeg_start(ZCursor::new(data))?;
    let mut size = jpeg_size(&decoder)?;
    check_size(size.0, size.1).ok()?;
    check_room_for(jpeg_coefficients(&decoder, 0)).ok()?;
    // twice what is wanted is left for `shrink`, so that it looks the same
    let scales = [JpegScale::Eighth, JpegScale::Quarter, JpegScale::Half];
    let (scale, (width, height)) = scales.into_iter().find_map(|scale| {
        let (width, height) = decoder.scaled_dimensions(scale)?;
        (width.max(height) >= side as usize * 2).then_some((scale, (width as u32, height as u32)))
    })?;
    let gray = decoder.input_colorspace()? == ColorSpace::Luma;
    let colors = if gray { ColorSpace::Luma } else { ColorSpace::RGB };
    decoder.set_options(decoder.options().jpeg_set_out_colorspace(colors));
    let mut pixels = vec![0; decoder.scaled_output_buffer_size(scale)?];
    decoder.decode_scaled_into(scale, &mut pixels).ok()?;
    let mut img = if gray {
        DynamicImage::ImageLuma8(image::GrayImage::from_raw(width, height, pixels)?).into_rgba8()
    } else {
        with_alpha(&image::RgbImage::from_raw(width, height, pixels)?)
    };
    if let Some(icc) = decoder.icc_profile() {
        to_srgb(&mut img, &icc);
    }
    if rotate {
        let turn = jpeg_orientation(&decoder);
        img = turned(img, turn);
        if turn.to_exif() > 4 {
            size = (size.1, size.0);
        }
    }
    Some((shrink_part_way(&img, size, side), size))
}

fn exif_thumbnail(path: &Path, side: u32, rotate: bool) -> Option<(RgbaImage, (u32, u32))> {
    use exif::{In, Tag};
    let mut file = std::io::BufReader::new(File::open(path).ok()?);
    let exif_data = exif::Reader::new().read_from_container(&mut file).ok()?;
    let num = |tag, section| exif_data.get_field(tag, section).and_then(|field| field.value.get_uint(0));
    let (at, len) = (
        num(Tag::JPEGInterchangeFormat, In::THUMBNAIL)? as usize,
        num(Tag::JPEGInterchangeFormatLength, In::THUMBNAIL)? as usize,
    );
    let mut small = ImageReader::with_format(Cursor::new(exif_data.buf().get(at..)?.get(..len)?), ImageFormat::Jpeg);
    small.limits(limits(SIDE_DATA));
    let small = small.decode().ok()?;
    let (width, height) = size_in_file(path)?;
    // cameras put black bars around small pictures, and edited files keep the old one: then the proportions differ
    let differ = |a: f32, b: f32| (a / b - 1.0).abs() > 0.02;
    if small.width().max(small.height()) < side * 3 / 4
        || differ(width as f32 / height as f32, small.width() as f32 / small.height() as f32)
    {
        return None;
    }
    let orientation = num(Tag::Orientation, In::PRIMARY).unwrap_or(1);
    let turn = Orientation::from_exif(orientation as u8)?;
    let mut small = small;
    if rotate {
        small.apply_orientation(turn);
    }
    let turned = rotate && orientation > 4;
    Some((shrink(&small.into_rgba8(), side), if turned { (height, width) } else { (width, height) }))
}

/// All EXIF entries as text: name and value.
pub fn exif_entries(raw: &[u8]) -> Vec<(String, String)> {
    let Ok(exif_data) = exif::Reader::new().read_raw(raw.to_vec()) else { return Vec::new() };
    // each entry is unpacked when its turn comes and stays; many can point to the same bytes
    let mut unpacked = 0;
    exif_data
        .fields()
        .take_while(|field| {
            unpacked += value_size(&field.value);
            unpacked < SIDE_DATA as usize
        })
        .filter(|field| field.ifd_num == exif::In::PRIMARY && field.tag != exif::Tag::MakerNote)
        .map(|field| {
            let mut value = field.display_value().with_unit(&exif_data).to_string();
            if value.len() > 200 {
                value = value.chars().take(200).chain("…".chars()).collect();
            }
            (field.tag.to_string(), value)
        })
        .collect()
}

/// The bytes that the value of an EXIF entry takes in the memory.
fn value_size(value: &exif::Value) -> usize {
    use exif::Value::*;
    match value {
        Ascii(texts) => texts.iter().map(|text| size_of_val(text) + text.len()).sum(),
        Byte(list) | Undefined(list, _) => list.len(),
        SByte(list) => list.len(),
        Short(list) => size_of_val(&list[..]),
        SShort(list) => size_of_val(&list[..]),
        Long(list) => size_of_val(&list[..]),
        SLong(list) => size_of_val(&list[..]),
        Float(list) => size_of_val(&list[..]),
        Double(list) => size_of_val(&list[..]),
        Rational(list) => size_of_val(&list[..]),
        SRational(list) => size_of_val(&list[..]),
        Unknown(..) => 0,
    }
}

/// The date the picture was taken, "2026-12-23 10:00:00".
pub fn date_taken(path: &Path) -> Option<String> {
    let mut file = std::io::BufReader::new(File::open(path).ok()?);
    let exif_data = exif::Reader::new().read_from_container(&mut file).ok()?;
    let field = exif_data.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)?;
    Some(field.display_value().to_string())
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use moxcms::ColorProfile;

    fn sample(width: u32, height: u32) -> RgbaImage {
        RgbaImage::from_fn(width, height, |x, y| image::Rgba([(x * 8) as u8, (y * 8) as u8, 90, 255]))
    }

    #[test]
    fn every_format_can_be_saved_and_read() {
        let img = Arc::new(sample(31, 20));
        for (extension, _) in FORMATS {
            let data = encode(&[(img.clone(), 0)], extension, &SaveOptions { quality: 95, ..Default::default() }, None)
                .unwrap();
            let doc = decode(&data, Path::new(&format!("x.{extension}")), 0, true)
                .unwrap_or_else(|error| panic!("{extension}: {error}"));
            let back = &doc.frames[0].0;
            if *extension == "ico" {
                assert_eq!(back.dimensions(), (24, 24));
                continue;
            }
            assert_eq!(back.dimensions(), (31, 20), "{extension}");
            let far = img.iter().zip(back.iter()).map(|(original, decoded)| original.abs_diff(*decoded)).max().unwrap();
            assert!(
                far <= if *extension == "gif" {
                    90
                } else if *extension == "jpg" {
                    40
                } else {
                    0
                },
                "{extension}: {far}"
            );
        }
    }

    #[test]
    fn other_endings_of_a_format_count_like_its_own() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.jpg", "a.jpeg", "a.jpe", "a.jfif", "a.JFIF", "a.tiff", "a.dib", "a.pnm"] {
            let path = dir.path().join(name);
            let jpeg = name.starts_with("a.j") || name == "a.JFIF";
            assert!(is_picture(&path) && is_jpeg(&path) == jpeg && is_tiff(&path) == (name == "a.tiff"), "{name}");
            save(&[(Arc::new(sample(16, 8)), 0)], &path, &SaveOptions::default(), None).unwrap();
            assert_eq!(turn_jpeg(&path, JpegTurn::Right, false).is_ok(), jpeg, "{name}");
            let size = if jpeg { (8, 16) } else { (16, 8) };
            assert_eq!(load(&path, 0, true).unwrap().frames[0].0.dimensions(), size, "{name}");
        }
        assert!(!is_jpeg(Path::new("a.png")) && !is_jpeg(Path::new("jfif")) && format_to_save("jp2").is_none());
    }

    #[test]
    fn only_the_beginning_of_a_pdf_is_read() {
        let dir = tempfile::tempdir().unwrap();
        for (name, content, read) in
            [("a.pdf", "%PDF-1.4", 4), ("a.jpg", "%PDF-1.4", 4), ("a.jpg", "no PDF", 6), ("b.png", "", 0)]
        {
            let path = dir.path().join(name);
            std::fs::write(&path, content).unwrap();
            let (data, metadata) = read_file(&path).unwrap();
            assert_eq!((&*data, metadata.len()), (&content.as_bytes()[..read], content.len() as u64));
        }
    }

    #[test]
    fn what_is_said_to_be_saved_is() {
        let picture = [(Arc::new(sample(8, 5)), 0)];
        for ending in endings() {
            let name = PathBuf::from(format!("x.{ending}"));
            let saved = encode(&picture, &ending, &SaveOptions::default(), None);
            assert_eq!(crate::can_be_saved(&name), saved.is_ok(), "{ending}");
            assert!(saved.is_err() || decode(&saved.unwrap(), &name, 0, true).is_ok(), "{ending}");
        }
    }

    #[test]
    fn a_picture_too_large_for_its_format_is_told() {
        let _language = crate::tests::LANGUAGE.lock();
        for (ending, name, most) in
            [("jpg", "JPEG", 65_535), ("gif", "GIF", 65_535), ("tga", "TGA", 65_535), ("webp", "WebP", 16_384)]
        {
            let saved = |width, height| {
                encode(&[(Arc::new(RgbaImage::new(width, height)), 0)], ending, &SaveOptions::default(), None)
            };
            assert!(saved(most, 1).is_ok(), "{ending}");
            let told = format!("A {name} picture can have at most {most} × {most} pixels.");
            assert_eq!([saved(most + 1, 1), saved(1, most + 1)], [Err(told.clone()), Err(told)]);
        }
    }

    #[test]
    fn jpg_keeps_colors_and_camera_data() {
        // red and blue columns, one pixel wide: with coarser colours they would become one purple
        let img = Arc::new(RgbaImage::from_fn(16, 16, |x, _| {
            image::Rgba(if x % 2 == 0 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })
        }));
        let exif = b"II*\0\x08\0\0\0\0\0\0\0\0\0".as_slice();
        let opt = SaveOptions { quality: 95, ..Default::default() };
        let data = encode(&[(img, 0)], "jpg", &opt, Some(exif)).unwrap();
        assert!(data.windows(exif.len()).any(|window| window == exif));
        let back = &decode(&data, Path::new("x.jpg"), 0, true).unwrap().frames[0].0;
        assert!(back[(4, 4)][0] > 200 && back[(5, 4)][0] < 55 && back[(5, 4)][2] > 200);
        let gray = Arc::new(RgbaImage::from_pixel(8, 8, image::Rgba([90, 90, 90, 255])));
        let data = encode(&[(gray, 0)], "jpg", &opt, None).unwrap();
        assert_eq!(decode(&data, Path::new("x.jpg"), 0, true).unwrap().frames[0].0[(3, 3)].0, [90, 90, 90, 255]);
    }

    #[test]
    fn camera_data_keeps_no_old_picture() {
        let small = encode(&[(Arc::new(sample(16, 12)), 0)], "jpg", &SaveOptions::default(), None).unwrap();
        for little in [true, false] {
            let number = |value: usize, len: usize| {
                let bytes = (value as u32).to_be_bytes()[4 - len..].to_vec();
                if little { bytes.into_iter().rev().collect() } else { bytes }
            };
            let entry = |tag, kind, count, value: Vec<u8>| {
                let mut entry = [number(tag, 2), number(kind, 2), number(count, 4), value].concat();
                entry.resize(12, 0);
                entry
            };
            // a note of the camera with a picture, a table with a packed preview and one with three strips of pixels
            let strips: Vec<_> = [500, 510, 520].map(|place| number(place, 4)).concat();
            let lengths: Vec<_> = [10, 10, 5].map(|length| number(length, 2)).concat();
            let previews: [&[Vec<u8>]; 2] = [
                &[entry(0x201, 4, 1, number(600, 4)), entry(0x202, 4, 1, number(small.len(), 4))],
                &[entry(0x111, 4, 3, number(400, 4)), entry(0x117, 3, 3, number(420, 4))],
            ];
            for (has_strips, preview) in [false, true].into_iter().zip(previews) {
                let mut tiff = vec![0; 600];
                let mut put = |at: usize, bytes: &[u8]| tiff[at..at + bytes.len()].copy_from_slice(bytes);
                put(0, if little { b"II*\0" } else { b"MM\0*" });
                put(4, &number(8, 4));
                put(8, &number(2, 2));
                put(10, &entry(0x131, 2, 7, number(200, 4)));
                put(22, &entry(0x927c, 7, small.len() + 8, number(600, 4)));
                put(34, &number(300, 4));
                put(200, b"Camera");
                put(300, &[number(2, 2), preview.concat()].concat());
                put(400, &strips);
                put(420, &lengths);
                put(500, &[77; 25]);
                tiff.extend([&small[..], b"the rest"].concat());
                let has_table = |tiff: &[u8]| {
                    let read = exif::Reader::new().read_raw(tiff.to_vec()).unwrap();
                    read.fields().any(|field| field.ifd_num == exif::In::THUMBNAIL)
                };
                assert!(has_table(&tiff));
                let picture = [(Arc::new(sample(9, 9)), 0)];
                for ending in ["jpg", "png", "webp"] {
                    let data = encode(&picture, ending, &SaveOptions::default(), Some(&tiff)).unwrap();
                    let kept = decode(&data, Path::new("x"), 0, true).unwrap().exif.unwrap();
                    assert!(!has_table(&kept) && !kept.windows(3).any(|bytes| bytes == [0xff, 0xd8, 0xff]), "{ending}");
                    assert_eq!(kept.windows(4).any(|bytes| bytes == [77; 4]), !has_strips, "{ending}");
                    assert_eq!(kept.len(), tiff.len(), "{ending}");
                    assert!(kept.ends_with(b"the rest"));
                    assert_eq!(exif_entries(&kept)[0], ("Software".into(), "\"Camera\"".into()));
                }
            }
        }
        // what cannot be read stays as it is, and a preview that breaks off goes up to the end
        assert_eq!(without_previews(b"II*\0\xff\xff\xff\xff"), b"II*\0\xff\xff\xff\xff");
        assert_eq!(without_previews(&[b"Exif\0\0note", &small[..60]].concat()), b"note");
    }

    #[test]
    fn many_previews_are_no_more_work_than_a_large_one() {
        let start = Instant::now();
        let many = [&b"II*\0\x08\0\0\0\0\0\0\0\0\0"[..], &b"\xff\xd8\xff\xd9".repeat(1 << 20), b"note"].concat();
        assert!(without_previews(&many).ends_with(b"\0note"));
        let count = 200_000_u32;
        let entry = |tag: u16, place: u32| {
            [&tag.to_le_bytes()[..], &4_u16.to_le_bytes(), &count.to_le_bytes(), &place.to_le_bytes()].concat()
        };
        let mut piled =
            [b"II*\0\x08\0\0\0\0\0\x0e\0\0\0\x02\0", &entry(0x111, 44)[..], &entry(0x117, 44 + count * 4)].concat();
        piled.resize(44, 0);
        piled.extend(44_u32.to_le_bytes().repeat(count as usize));
        piled.extend((count * 8).to_le_bytes().repeat(count as usize));
        assert!(without_previews(&piled)[44..].iter().all(|&byte| byte == 0));
        // it takes a fraction of a second, and took minutes
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }

    #[test]
    fn pages_and_animations_come_back() {
        let pages: Vec<_> = [10, 20, 30].map(|side| (Arc::new(sample(side, side + 1)), 50)).into();
        let data = encode(&pages, "tif", &SaveOptions::default(), None).unwrap();
        for (index, side) in [10, 20, 30].into_iter().enumerate() {
            let doc = decode(&data, Path::new("x.tif"), index, true).unwrap();
            assert_eq!((doc.pages, doc.page, doc.frames[0].0.dimensions()), (3, index, (side, side + 1)));
        }
        let same: Vec<_> = (0..3).map(|_| (Arc::new(sample(12, 12)), 70)).collect();
        let doc =
            decode(&encode(&same, "gif", &SaveOptions::default(), None).unwrap(), Path::new("x.gif"), 0, true).unwrap();
        assert_eq!((doc.frames.len(), doc.frames[1].1), (3, 70));
        // pages of different sizes all fit into the GIF
        let doc = decode(&encode(&pages, "gif", &SaveOptions::default(), None).unwrap(), Path::new("x.gif"), 0, true);
        assert_eq!(doc.unwrap().frames[2].0.dimensions(), (30, 31));
    }

    #[test]
    fn a_tiff_file_is_the_one_of_the_library() {
        use tiff::encoder::{Compression, colortype};
        let noisy = |width: u32, height: u32, alpha: u8| {
            // flat on the left, so that there is something to pack
            let byte = |x: u32, y: u32| if x < width / 2 { 9 } else { ((x * 31) ^ (y * 17)) as u8 };
            RgbaImage::from_fn(width, height, |x, y| image::Rgba([byte(x, y), byte(y, x), byte(x + y, x), alpha]))
        };
        // several strips on a page, some that end in the middle, tiny pages and one that can be seen through
        let sizes = [(1300, 700, 255), (1300, 700, 128), (1, 1, 255), (3, 900, 0), (400, 1, 255), (900, 1200, 254)];
        let pages = sizes.map(|(width, height, alpha)| (Arc::new(noisy(width, height, alpha)), 0));
        let packings = [
            Compression::Uncompressed,
            Compression::Lzw,
            Compression::Deflate(Default::default()),
            Compression::Packbits,
        ];
        for (number, packing) in packings.into_iter().enumerate() {
            let mut expected = Cursor::new(Vec::new());
            let mut encoder = TiffEncoder::new(&mut expected).unwrap().with_compression(packing);
            for (img, _) in &pages {
                let (width, height) = img.dimensions();
                if is_opaque(img) {
                    encoder.write_image::<colortype::RGB8>(width, height, &rgb_on_white(img)).unwrap();
                } else {
                    encoder.write_image::<colortype::RGBA8>(width, height, img).unwrap();
                }
            }
            let data = encode(&pages, "tif", &SaveOptions { tiff_packing: number as u8, ..Default::default() }, None);
            let data = data.unwrap();
            assert!(data == expected.into_inner(), "{number}");
            for (index, (img, _)) in pages.iter().enumerate() {
                assert!(
                    decode(&data, Path::new("x.tif"), index, true).unwrap().frames[0].0 == *img,
                    "{number}, {index}"
                );
            }
        }
        let nothing = [(Arc::new(RgbaImage::new(0, 5)), 0)];
        assert!(encode(&nothing, "tif", &SaveOptions::default(), None).is_err());
    }

    #[test]
    fn a_long_animation_is_not_replaced_by_its_beginning() {
        let frames: Vec<_> = (0..5).map(|_| (Arc::new(sample(12, 12)), 70)).collect();
        let data = encode(&frames, "gif", &SaveOptions::default(), None).unwrap();
        // room for two frames
        let doc = decode_up_to(2 * 12 * 12 * 4, &data, Path::new("x.gif"), 0, true).unwrap();
        assert_eq!((doc.frames.len(), doc.cut_off), (2, true));
        assert!(doc.check_whole(Path::new("x.gif")).is_err() && doc.check_whole(Path::new("x.jpg")).is_ok());
        let whole = decode(&data, Path::new("x.gif"), 0, true).unwrap();
        assert!(whole.frames.len() == 5 && whole.check_whole(Path::new("x.gif")).is_ok());
        assert_eq!(decode_up_to(0, &data, Path::new("x.gif"), 0, true).unwrap().frames.len(), 1);
    }

    /// An animated WebP whose frames of a single pixel lie on a larger canvas.
    fn animated_webp(side: u32, frames: usize) -> Vec<u8> {
        let part = |name: &[u8], content: &[u8]| [name, &(content.len() as u32).to_le_bytes(), content].concat();
        let still = encode(&[(Arc::new(sample(1, 1)), 0)], "webp", &SaveOptions::default(), None).unwrap();
        // behind the place on the canvas, width, height, time and flags
        let frame = part(b"ANMF", &[&[0; 12][..], &[100, 0, 0, 0], &still[12..]].concat());
        let size = &(side - 1).to_le_bytes()[..3];
        let head = [part(b"VP8X", &[&[0x12, 0, 0, 0], size, size].concat()), part(b"ANIM", &[0; 6])].concat();
        part(b"RIFF", &[b"WEBP", &head[..], &frame.repeat(frames)].concat())
    }

    #[test]
    fn the_decoder_counts_beside_the_frames_that_are_kept() {
        let _language = crate::tests::LANGUAGE.lock();
        let mut gif = b"GIF89a\x64\0\x64\0\0\0\0".to_vec();
        gif.extend(b",\0\0\0\0\x01\0\x01\0\x80\0\0\0\xff\xff\xff\x02\x02D\x01\0".repeat(6));
        gif.push(b';');
        let canvas = 100 * 100 * 4;
        for (name, data) in [("x.gif", gif), ("x.webp", animated_webp(100, 6))] {
            let read = |budget| decode_up_to(budget, &data, Path::new(name), 0, true).unwrap();
            let doc = read(canvas * 6);
            assert_eq!((doc.frames.len(), doc.cut_off), (6, false), "{name}");
            // the same proportion as a picture with 536 megapixels has to the real limit
            let doc = read(canvas);
            assert_eq!((doc.frames.len(), doc.cut_off), (1, true), "{name}");
            // for the next one the decoder may need no more than there is beside those that are kept
            let doc = read(canvas * 5 / 2);
            assert_eq!((doc.frames.len(), doc.cut_off), (2, true), "{name}");
        }
        let error = decode(&animated_webp(23_168, 6), Path::new("x.webp"), 0, true).err();
        assert_eq!(error, Some(format!("{TOO_LARGE} (Memory limit exceeded)")));
        // what people have still opens: 20 seconds in 4K, of which half has been read
        assert!(check_next_frame(LIMIT / 2, 3840 * 2160 * 4 * 4, LIMIT).is_ok());
        // each of them would fit without the other
        assert!(check_next_frame(LIMIT, LIMIT / 2 * 3, LIMIT).is_err());
    }

    #[test]
    fn gif_keeps_few_colors_and_clear_places() {
        // the clear place moves, and no frame may shine through the one after it
        let frame = |clear: u32| {
            Arc::new(RgbaImage::from_fn(6, 1, |x, _| {
                image::Rgba(if x == clear { [0; 4] } else { [x as u8 * 50, 7, 200, 255] })
            }))
        };
        let data = encode(&[(frame(1), 50), (frame(4), 50)], "gif", &SaveOptions::default(), None).unwrap();
        let back = decode(&data, Path::new("x.gif"), 0, true).unwrap().frames;
        assert_eq!((back.len(), back[1].1), (2, 50));
        for (got, clear) in back.iter().zip([1, 4]) {
            for (x, _, pixel) in got.0.enumerate_pixels() {
                assert_eq!(pixel.0, if x == clear { [0; 4] } else { [x as u8 * 50, 7, 200, 255] }, "{clear} {x}");
            }
        }
        // no pixel can be seen at all
        let clear = [(Arc::new(RgbaImage::new(3, 3)), 0)];
        assert!(encode(&clear, "gif", &SaveOptions::default(), None).is_ok());
    }

    #[test]
    fn a_gif_is_packed_like_by_the_library_and_in_the_memory_counted_for_it() {
        // each value follows from the one before, but nothing repeats soon
        let noise = |colors: u32, count: usize| -> Vec<u8> {
            let mut value = 1_u32;
            let mut next = || {
                value = value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (value >> 16) % colors
            };
            (0..count).map(|_| next() as u8).collect()
        };
        for (colors, count) in [(1, 0), (1, 1), (1, 100_000), (2, 50_000), (5, 4096), (128, 9999), (256, 1_000_000)] {
            let places = noise(colors, count);
            let packed = packed_places(&places).unwrap();
            assert!(packed.len() <= 1 + most_packed(count), "{colors} {count}: {}", packed.len());
            let mut frame = ::gif::Frame { buffer: places.into(), ..Default::default() };
            frame.make_lzw_pre_encoded();
            assert!(packed == *frame.buffer, "{colors} {count}");
        }
    }

    #[test]
    fn a_small_file_cannot_ask_for_all_the_memory() {
        // 65535 x 65535 pixels would be 17 GB
        let gif = b"GIF89a\xff\xff\xff\xff\0\0\0,\0\0\0\0\xff\xff\xff\xff\0\x02\x02D\x01\0;";
        assert!(decode(gif, Path::new("a.gif"), 0, true).is_err());
        let mut bmp = b"BM\0\0\0\0\0\0\0\x006\0\0\0(\0\0\0\xff\xff\0\0\xff\xff\0\0\x01\0\x18\0".to_vec();
        bmp.resize(60, 0);
        assert!(decode(&bmp, Path::new("a.bmp"), 0, true).is_err());
        assert!(check_size(20_000, 20_000).is_ok());
    }

    #[test]
    fn deep_colors_count_as_what_they_are() {
        let _language = crate::tests::LANGUAGE.lock();
        // as 8 bit RGBA these would just fit
        let side = 23_000_u32;
        let hdr = format!("#?RADIANCE\nFORMAT=32-bit_rle_rgbe\n\n-Y {side} +X {side}\n").into_bytes();
        let farbfeld = [b"farbfeld", &side.to_be_bytes()[..], &side.to_be_bytes()].concat();
        let mut png = Cursor::new(Vec::new());
        DynamicImage::new_rgba16(1, 1).write_to(&mut png, ImageFormat::Png).unwrap();
        let mut png = png.into_inner();
        png[16..24].copy_from_slice(&[side.to_be_bytes(); 2].concat());
        let mut sum = flate2::Crc::new();
        sum.update(&png[12..29]);
        png[29..33].copy_from_slice(&sum.sum().to_be_bytes());
        let dir = tempfile::tempdir().unwrap();
        for (name, data) in [("x.hdr", hdr), ("x.ff", farbfeld), ("x.png", png)] {
            let path = dir.path().join(name);
            std::fs::write(&path, &data).unwrap();
            // it is told before the missing pixels are, so nothing was put into the memory
            let too_large = Some(format!("{TOO_LARGE} (Memory limit exceeded)"));
            assert_eq!(decode(&data, &path, 0, true).err(), too_large, "{name}");
            let told = in_plain_words(&path, &load(&path, 0, true).err().unwrap());
            assert_eq!(Some(told), too_large, "not said to be damaged: {name}");
            assert_eq!(thumbnail(&path, 64, true).err(), too_large, "{name}");
        }
        // what people have still opens
        let fits = |width, height, color| memory_for((width, height), color) <= DECODER_LIMIT;
        assert!(fits(12_000, 8_500, ColorType::Rgb8) && fits(20_000, 20_000, ColorType::Rgb8));
        assert!(fits(6000, 4000, ColorType::Rgba16) && fits(16_384, 8192, ColorType::Rgba32F));
        assert!(!fits(side, side, ColorType::Rgba16) && !fits(u32::MAX, u32::MAX, ColorType::Rgb8));
    }

    /// A PNG with a colour profile of so many bytes, all of them 0.
    fn png_with_profile(img: &RgbaImage, size: usize) -> Vec<u8> {
        let mut png = encode(&[(Arc::new(img.clone()), 0)], "png", &SaveOptions::default(), None).unwrap();
        let mut packed = flate2::write::ZlibEncoder::new(b"iCCPx\0\0".to_vec(), flate2::Compression::fast());
        packed.write_all(&vec![0; size]).unwrap();
        let chunk = packed.finish().unwrap();
        let mut sum = flate2::Crc::new();
        sum.update(&chunk);
        let length = (chunk.len() as u32 - 4).to_be_bytes();
        // behind the first chunk, which has a fixed length
        png.splice(33..33, [&length[..], &chunk, &sum.sum().to_be_bytes()].concat());
        png
    }

    #[test]
    fn a_color_profile_cannot_unpack_to_all_the_memory() {
        let profile = |data: &[u8]| {
            let icc = open_decoder(Cursor::new(data), ImageFormat::Png).unwrap().icc_profile().unwrap();
            icc.map(|icc| icc.len())
        };
        // icons have to have clear places
        let mut img = sample(16, 16);
        img.get_pixel_mut(3, 3).0[3] = 0;
        // more than any screen or printer has
        let (large, huge) = (png_with_profile(&img, 20 << 20), png_with_profile(&img, 80 << 20));
        assert_eq!((profile(&large), profile(&huge)), (Some(20 << 20), None));
        // without its profile the picture is still there
        for data in [&large, &huge] {
            assert!(*decode(data, Path::new("x.png"), 0, true).unwrap().frames[0].0 == img);
        }
        // an icon needs none, whatever its size, and keeps its picture
        let entry = [&[16, 16, 0, 0, 1, 0, 32, 0][..], &(large.len() as u32).to_le_bytes(), &38_u32.to_le_bytes()];
        let mut icon = [&[0, 0, 1, 0, 2, 0][..], &entry.concat().repeat(2), &large].concat();
        assert!(*decode(&icon, Path::new("x.ico"), 0, true).unwrap().frames[0].0 == img);
        hide_icon_profiles(&mut icon);
        assert_eq!(profile(&icon[38..]), None);
        // one that is damaged ends the search
        hide_icon_profiles(&mut icon[..60]);
        hide_icon_profiles(&mut [0, 0, 1, 0, 9, 9, 0]);
    }

    #[test]
    fn side_data_of_a_webp_is_there_before_it_gets_memory() {
        let still = encode(&[(Arc::new(sample(9, 9)), 0)], "webp", &SaveOptions::default(), None).unwrap();
        let with_exif = |size: u32| {
            let head = [b"VP8X\x0a\0\0\0\x08\0\0\0\x08\0\0\x08\0\0", &still[12..], b"EXIF"].concat();
            [&b"RIFF\0\x01\0\0WEBP"[..], &head, &size.to_le_bytes(), b"II*\0"].concat()
        };
        for (size, exif) in [(4, Some(b"II*\0".to_vec())), (3 << 30, None)] {
            let doc = decode(&with_exif(size), Path::new("x.webp"), 0, true).unwrap();
            assert!(doc.exif == exif && *doc.frames[0].0 == sample(9, 9));
        }
        // nor when the first frame names it, which the library looks into even when the picture stands still
        let part = |name: &[u8], size: usize, data: &[u8]| [name, &(size as u32).to_le_bytes(), data].concat();
        for name in [b"EXIF", b"ICCP"] {
            let side = part(name, 100 << 20, &[0; 40]);
            let frame = part(b"ANMF", 16 + side.len(), &[&[0; 16][..], &side].concat());
            for side in [side, frame] {
                let head = part(b"VP8X", 10, &[0, 0, 0, 0, 8, 0, 0, 8, 0, 0]);
                let data = [b"WEBP", &head[..], &still[12..], &side].concat();
                let data = part(b"RIFF", data.len(), &data);
                let mut decoder = open_decoder(Cursor::new(&data), ImageFormat::WebP).unwrap();
                let read = if name == b"EXIF" { decoder.exif_metadata() } else { decoder.icc_profile() };
                assert!(matches!(read, Err(ImageError::Decoding(_))), "refused, not looked for: {read:?}");
                assert!(*decode(&data, Path::new("x.webp"), 0, true).unwrap().frames[0].0 == sample(9, 9));
            }
        }
    }

    #[test]
    fn exif_entries_with_the_same_bytes_do_not_add_up_without_end() {
        // 20000 texts, all of them the same 100 KB, of which each byte is an empty text
        let (count, length) = (20_000_u16, 100_000_u32);
        let mut raw = [&b"II*\0\x08\0\0\0"[..], &count.to_le_bytes()].concat();
        let entry = [&[0x0e, 1, 2, 0][..], &length.to_le_bytes(), &(count as u32 * 12 + 14).to_le_bytes()].concat();
        raw.extend(entry.repeat(count.into()));
        raw.resize(raw.len() + 4 + length as usize, 0);
        assert!((1..100).contains(&exif_entries(&raw).len()));
    }

    /// Makes a JPEG claim to be a square of this size.
    fn claim_side(data: &mut [u8], side: u16) {
        let frame = data.windows(2).position(|mark| matches!(mark, [0xff, 0xc0 | 0xc2])).unwrap();
        data[frame + 5..frame + 9].copy_from_slice(&[side.to_be_bytes(); 2].concat());
    }

    #[test]
    fn a_small_jpg_for_the_overview_has_the_same_limits() {
        let small = |several_scans, claimed| {
            let mut data = Vec::new();
            let mut encoder = jpeg_encoder::Encoder::new(&mut data, 80);
            encoder.set_optimized_huffman_tables(several_scans);
            encoder.encode(&[90; 16 * 16 * 3], 16, 16, jpeg_encoder::ColorType::Rgb).unwrap();
            claim_side(&mut data, claimed);
            small_jpeg(&data, Path::new("x.jpg"), 64, true).map(|small| small.1)
        };
        assert_eq!([small(false, 1000), small(true, 1000)], [Some((1000, 1000)); 2]);
        assert_eq!(small(false, 30_000), None, "too many pixels");
        assert_eq!(small(true, 20_000), None, "too much that the library keeps until the last scan");
    }

    #[test]
    fn a_preview_inside_a_photo_cannot_ask_for_much_memory() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("x.jpg");
        let picture = |side| [(Arc::new(sample(side, side)), 0)];
        let look = |claimed| {
            let mut preview = encode(&picture(64), "jpg", &SaveOptions::default(), None).unwrap();
            claim_side(&mut preview, claimed);
            // no entries in the first table, place and length of the preview in the second
            let mut exif = b"II*\0\x08\0\0\0\0\0\x0e\0\0\0\x02\0".to_vec();
            for (tag, value) in [(0x201_u16, 44), (0x202, preview.len() as u32)] {
                exif.extend([&tag.to_le_bytes()[..], &[4, 0, 1, 0, 0, 0], &value.to_le_bytes()].concat());
            }
            exif.extend([&[0; 4][..], &preview].concat());
            let mut photo = Vec::new();
            let mut encoder = jpeg_encoder::Encoder::new(&mut photo, 80);
            encoder.add_exif_metadata(&exif).unwrap();
            encoder.encode(&[90; 80 * 80 * 3], 80, 80, jpeg_encoder::ColorType::Rgb).unwrap();
            std::fs::write(&path, photo).unwrap();
            exif_thumbnail(&path, 64, true).map(|small| (small.0.dimensions(), small.1))
        };
        assert_eq!(look(64), Some(((64, 64), (80, 80))));
        // 75 megabytes
        assert_eq!(look(5000), None);
    }

    #[test]
    fn a_png_may_take_more_when_the_file_is_longer() {
        // its texts are kept packed, so a long file with many of them still opens
        let most = |length| png_limits(&mut Cursor::new(vec![0; length])).unwrap().max_alloc;
        assert_eq!((most(0), most(1000)), (Some(SIDE_DATA), Some(SIDE_DATA + 3000)));
    }

    #[test]
    fn a_progressive_jpeg_counts_what_it_keeps() {
        let _language = crate::tests::LANGUAGE.lock();
        let with_size = |progressive, side: u16| {
            let mut data = Vec::new();
            let mut encoder = jpeg_encoder::Encoder::new(&mut data, 80);
            encoder.set_progressive(progressive);
            encoder.encode(&[90; 16 * 16 * 3], 16, 16, jpeg_encoder::ColorType::Rgb).unwrap();
            claim_side(&mut data, side);
            data
        };
        let error = decode(&with_size(true, 23_168), Path::new("x.jpg"), 0, true).err();
        assert_eq!(error, Some(format!("{TOO_LARGE} (Memory limit exceeded)")));
        let needs = |data: &[u8]| jpeg_coefficients(&jpeg_start(ZCursor::new(data)).unwrap(), 3);
        assert_eq!((needs(&with_size(false, 23_168)), needs(&with_size(true, 100))), (0, 90_000));
        // 100 megapixels, as cameras have them
        assert!(needs(&with_size(true, 10_000)) < LIMIT / 2);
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

    #[test]
    fn frames_count_for_the_memory_and_for_the_header_without_being_read() {
        let _language = crate::tests::LANGUAGE.lock();
        let dir = tempfile::tempdir().unwrap();
        let look = |name: &str, data: &[u8]| {
            let path = dir.path().join(name);
            std::fs::write(&path, data).unwrap();
            let header = read_header(&path, true);
            (
                memory_to_work(&path, Some(&[])),
                header.map(|header| (header.size, header.bpp, header.pages, header.format)),
                path,
            )
        };
        let frame = 100 * 80 * 4;
        let frames: Vec<_> = (0..7).map(|_| (Arc::new(sample(100, 80)), 70)).collect();
        let gif = encode(&frames, "gif", &SaveOptions::default(), None).unwrap();
        for (name, data, count, frame) in [
            ("a.gif", &gif, 7, frame),
            ("a.webp", &animated_webp(100, 6), 6, 40_000),
            ("a.png", &animated_png(5, 5), 5, 256),
        ] {
            let (memory, header, path) = look(name, data);
            assert_eq!(memory, Some(count * frame + 4 * frame), "{name}");
            // the same as reading all of it tells
            let doc = load(&path, 0, true).unwrap();
            let read = (doc.frames[0].0.dimensions(), doc.bpp, doc.frames.len(), doc.format);
            assert_eq!(header, Some(read), "{name}");
            assert_eq!(doc.frames.len() as u64, count, "{name}");
            // one without its end has to be read
            assert!(look(name, &data[..data.len() - 9]).1.is_none(), "{name}");
        }
        // one with another number of frames than it says has to be read too, and only those that can be there count
        for (told, count) in [(3, 3), (u32::MAX, 5)] {
            let (memory, header, _) = look("told.png", &animated_png(5, told));
            assert!(memory == Some((count + 4) * 256) && header.is_none(), "{told}: {memory:?}");
        }
        // 200 frames of 64 megabytes in a few kilobytes: they count up to the limit, but all of them are told
        let mut large = b"GIF89a\0\x10\0\x10\0\0\0".to_vec();
        large.extend(b",\0\0\0\0\x01\0\x01\0\x80\0\0\0\xff\xff\xff\x02\x02D\x01\0".repeat(200));
        large.push(b';');
        assert_eq!(look("large.gif", &large).0, Some(LIMIT + 4 * 4096 * 4096 * 4));
        assert_eq!(look("large.gif", &large).1, Some(((4096, 4096), 32, 200, "GIF".into())));
        // pages that are larger than the first one
        let pages: Vec<_> = [10, 200, 30].map(|side| (Arc::new(sample(side, side)), 0)).into();
        let tiff = encode(&pages, "tif", &SaveOptions::default(), None).unwrap();
        assert_eq!(look("a.tif", &tiff).0, Some((10 * 10 + 200 * 200 + 30 * 30) * 16));
        let only_read = |name: &str| memory_to_work(&dir.path().join(name), None);
        assert_eq!([only_read("a.tif"), only_read("a.gif")], [Some(10 * 10 * 7), Some((7 + 4) * 100 * 80 * 4)]);
        // the colours of our own files come one after the other, which takes more
        let photo = encode(&pages[1..2], "jpg", &SaveOptions::default(), None).unwrap();
        assert_eq!((look("a.jpg", &photo).0, only_read("a.jpg")), (Some(200 * 200 * 16), Some(200 * 200 * 15)));
        // what becomes smaller first takes less, unless something is done before that, and what becomes larger more
        let resize = |side| Op::Resize(crate::ops::Resize { width: side, height: side, ..Default::default() });
        let work = |name: &str, ops: &[Op]| memory_to_work(&dir.path().join(name), Some(ops));
        assert_eq!(work("a.jpg", &[resize(20.0)]), Some(200 * 200 * 15));
        assert_eq!(work("a.jpg", &[Op::Gray, resize(20.0)]), Some(200 * 200 * 16));
        assert_eq!(work("a.jpg", &[resize(1000.0)]), Some(1000 * 1000 * 16));
        assert_eq!(work("a.webp", &[resize(1000.0)]), Some((6 + 4) * 1000 * 1000 * 4));
        assert_eq!(work("a.webp", &[resize(10.0)]), work("a.webp", &[]));
        assert_eq!(work("a.tif", &[resize(1000.0)]), Some(3 * 1000 * 1000 * 16));
        assert_eq!(look("a.txt", b"nothing").0, None);
    }

    /// An animated PNG with 8 x 8 pixels, whose frames change one of them. `told`: how many it says that it has.
    fn animated_png(frames: u32, told: u32) -> Vec<u8> {
        let mut img = sample(8, 8);
        img.get_pixel_mut(0, 0).0[3] = 9;
        let still = encode(&[(Arc::new(img), 0)], "png", &SaveOptions::default(), None).unwrap();
        let chunk = |name: &[u8], parts: &[&[u8]]| {
            let content = [name, &parts.concat()].concat();
            let mut sum = flate2::Crc::new();
            sum.update(&content);
            [&(content.len() as u32 - 4).to_be_bytes()[..], &content, &sum.sum().to_be_bytes()].concat()
        };
        let head = |number: u32, side: u32| {
            let place = [number, side, side, 0, 0].map(u32::to_be_bytes).concat();
            chunk(b"fcTL", &[&place, &[0, 1, 0, 10, 0, 0]])
        };
        let mut pixel = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        pixel.write_all(&[0; 5]).unwrap();
        let pixel = pixel.finish().unwrap();
        let later = (1..frames).flat_map(|frame| {
            let number = (frame * 2).to_be_bytes();
            [head(frame * 2 - 1, 1), chunk(b"fdAT", &[&number, &pixel])].concat()
        });
        let begin = [chunk(b"acTL", &[&told.to_be_bytes(), &[0; 4]]), head(0, 8)].concat();
        [&still[..33], &begin, &still[33..still.len() - 12], &later.collect::<Vec<_>>(), &still[still.len() - 12..]]
            .concat()
    }

    #[test]
    fn a_huge_picture_waits_for_the_other_thumbnails() {
        // three terabytes, which no computer can have in the memory twice
        let huge = [b"farbfeld", &400_000_u32.to_be_bytes()[..], &500_000_u32.to_be_bytes()].concat();
        let other = Turn::wait(b"nothing", Path::new("x"));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _turn = Turn::wait(&huge, Path::new("x.ff"));
            tx.send(()).unwrap();
        });
        let soon = std::time::Duration::from_millis(100);
        assert!(rx.recv_timeout(soon).is_err());
        // small ones go on meanwhile, unless there is only one at a time
        if rayon::current_num_threads() > 1 {
            drop(Turn::wait(b"nothing", Path::new("x")));
        }
        drop(other);
        rx.recv_timeout(100 * soon).unwrap();
    }

    /// A TIFF file with three pages. These entries of the second one get this value.
    pub fn pages_with(dir: &Path, tags: &[u64], value: u32) -> (Doc, Vec<u8>) {
        let pages: Vec<_> = (20..23).map(|width| (Arc::new(sample(width, 15)), 0)).collect();
        let mut data = encode(&pages, "tif", &SaveOptions::default(), None).unwrap();
        let second = tiff_page_offsets(&data)[1];
        for tag in tags {
            let mut entries = (second + 2..).step_by(12);
            let entry = entries.find(|&entry| read_number(&data, entry, 2, true) == Some(*tag)).unwrap() as usize;
            data[entry + 8..entry + 12].copy_from_slice(&value.to_le_bytes());
        }
        let path = dir.join("pages.tif");
        std::fs::write(&path, &data).unwrap();
        (load(&path, 0, true).unwrap(), data)
    }

    #[test]
    fn pages_that_do_not_fit_into_the_memory_are_told() {
        let _language = crate::tests::LANGUAGE.lock();
        let dir = tempfile::tempdir().unwrap();
        // the second page says that it is 4 000 000 000 pixels high, all in one strip
        let (doc, data) = pages_with(dir.path(), &[0x101, 0x116], 4_000_000_000);
        let reader = PageReader { path: doc.path.clone(), data, pdf: None, rotate: true };
        assert_eq!(reader.page_sizes(&doc), [20 * 15 * 4, 21 * 4_000_000_000 * 4, 22 * 15 * 4]);
        let error = all_pages(&doc, true).unwrap_err();
        assert_eq!(error, "There is not enough free memory for all pages of the file at once.");
        // forty sheets of paper with 300 dots per inch
        let (sheets, gb) = ([2480 * 3508 * 4; 40], 1 << 30);
        assert!(check_room(Some(2 * gb), sheets.iter()).is_ok() && check_room(None, sheets.iter()).is_ok());
        assert!(check_room(Some(gb), sheets.iter()).is_err() && check_room(Some(gb), [u64::MAX; 2].iter()).is_err());
    }

    #[test]
    fn pages_saved_a_few_at_a_time_make_the_same_file() {
        let dir = tempfile::tempdir().unwrap();
        // more than there are cores, so that they come in several parts
        let count = rayon::current_num_threads() as u32 * 2 + 1;
        let pages: Vec<_> = (0..count).map(|index| (Arc::new(sample(20 + index, 15)), 0)).collect();
        let [from, whole, parts] = ["from.tif", "whole.tif", "parts.tif"].map(|name| dir.path().join(name));
        save(&pages, &from, &SaveOptions::default(), None).unwrap();
        let turned = |img: &RgbaImage| Arc::new(quarter_turn(img, true));
        let doc = load(&from, 0, true).unwrap();
        for tiff_packing in 0..4 {
            let opt = SaveOptions { tiff_packing, ..Default::default() };
            let all: Vec<_> = pages.iter().map(|(img, millis)| (turned(img), *millis)).collect();
            save(&all, &whole, &opt, None).unwrap();
            save_pages(&doc, true, &parts, &opt, true, |_, img, millis| Ok((turned(&img), millis))).unwrap();
            assert!(std::fs::read(&whole).unwrap() == std::fs::read(&parts).unwrap(), "{tiff_packing}");
            assert_eq!(encode(&all, "tif", &opt, None).unwrap(), std::fs::read(&whole).unwrap());
        }
    }

    #[test]
    fn a_damaged_page_is_told_like_a_damaged_file() {
        let _language = crate::tests::LANGUAGE.lock();
        let dir = tempfile::tempdir().unwrap();
        // there is no such packing
        let (doc, _) = pages_with(dir.path(), &[0x103], 9999);
        let told = in_plain_words(&doc.path, &load(&doc.path, 1, true).err().unwrap());
        assert!(told.starts_with(NO_PICTURE), "{told}");
        let to = dir.path().join("new.tif");
        let keep = |_, img, millis| Ok((img, millis));
        let save = |work: &(dyn Fn(usize, _, _) -> _ + Sync)| {
            save_pages(&doc, true, &to, &SaveOptions::default(), true, work).unwrap_err()
        };
        assert_eq!([all_pages(&doc, true).unwrap_err(), save(&keep)], [told.clone(), told]);
        // the first page with an error is told, though the second one is damaged; nothing is left of the new file
        assert_eq!(save(&|index, _, _| Err(format!("work {index}"))), "work 0");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
        std::fs::remove_file(&doc.path).unwrap();
        assert!(all_pages(&doc, true).unwrap_err().starts_with(NO_FILE));
        // what goes wrong with a page that was read stays as it is
        let (doc, _) = pages_with(dir.path(), &[], 0);
        let fails = |_, _, _| Err::<(Arc<RgbaImage>, u32), _>("work".to_string());
        assert_eq!(save_pages(&doc, true, &to, &SaveOptions::default(), true, fails).unwrap_err(), "work");
        // a new file that cannot be written has nothing to do with the pages
        let nowhere = dir.path().join("gone/new.tif");
        let error = save_pages(&doc, true, &nowhere, &SaveOptions::default(), true, keep).unwrap_err();
        assert!(error.starts_with(&format!("{}: ", nowhere.display())), "{error}");
    }

    #[test]
    fn a_tiff_file_beyond_its_limit_is_told() {
        /// Takes everything and keeps nothing.
        struct Nowhere;
        impl Write for Nowhere {
            fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
                Ok(data.len())
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        impl Seek for Nowhere {
            fn seek(&mut self, _: SeekFrom) -> std::io::Result<u64> {
                Ok(0)
            }
        }
        let _language = crate::tests::LANGUAGE.lock();
        let page = [(Arc::new(RgbaImage::new(4096, 4096)), 0)];
        let opt = SaveOptions { tiff_packing: 0, ..Default::default() };
        let save =
            |count| write_tiff(&mut Nowhere, &opt, (0..count).map(|_| Ok(&page))).map_err(|error| error.to_string());
        // 64 megabytes each
        assert_eq!([save(60), save(70)], [Ok(()), Err("A TIFF file can have at most 4 GB.".into())]);
    }

    /// The kinds of JPG there are, each a picture of this size.
    fn all_kinds_of_jpg(width: u16, height: u16) -> Vec<(String, Vec<u8>)> {
        use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
        let profile = ColorProfile::new_display_p3().encode().unwrap();
        let exif =
            |turn: u8| [b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0", &[turn, 0, 0, 0, 0, 0, 0, 0][..]].concat();
        let kinds = [(ColorType::Luma, 1), (ColorType::Rgb, 3), (ColorType::Cmyk, 4), (ColorType::CmykAsYcck, 4)];
        let mut list = Vec::new();
        for (index, (kind, channels)) in kinds.into_iter().enumerate() {
            // soft, as in a photo
            let wave = |x: usize, y: usize, channel: usize| {
                let turns = x as f32 / 300.0 * (channel + 1) as f32 + y as f32 / 250.0;
                (128.0 + 100.0 * turns.sin()) as u8
            };
            let pixels: Vec<u8> = (0..height as usize)
                .flat_map(|y| {
                    (0..width as usize).flat_map(move |x| (0..channels).map(move |channel| wave(x, y, channel)))
                })
                .collect();
            for turn in 1..=8 {
                let mut data = Vec::new();
                let mut encoder = Encoder::new(&mut data, 90);
                encoder.set_progressive(turn % 2 == 0);
                encoder.set_sampling_factor(if turn % 3 == 0 { SamplingFactor::F_2_2 } else { SamplingFactor::F_1_1 });
                encoder.add_exif_metadata(&exif(turn)).unwrap();
                if turn > 4 {
                    encoder.add_icc_profile(&profile).unwrap();
                }
                encoder.encode(&pixels, width, height, kind).unwrap();
                list.push((format!("{index}, turn {turn}"), data));
            }
        }
        list
    }

    #[test]
    fn a_large_jpg_made_smaller_while_unpacking_looks_the_same() {
        let name = Path::new("x.jpg");
        // at 1601 the last column stands for one pixel and not for eight, which moves things by a third of a pixel
        let even = all_kinds_of_jpg(1600, 160).into_iter().map(|(what, data)| (what, data, 4));
        for (what, data, most) in
            even.chain(all_kinds_of_jpg(1601, 163).into_iter().map(|(what, data)| (what, data, 20)))
        {
            for rotate in [false, true] {
                let whole = decode(&data, name, 0, rotate).unwrap().frames.swap_remove(0).0;
                for side in [80, 140, 320] {
                    let (small, size) = small_jpeg(&data, name, side, rotate).unwrap();
                    let usual = shrink(&whole, side);
                    assert_eq!((size, small.dimensions()), (whole.dimensions(), usual.dimensions()), "{what}, {side}");
                    let far = small.iter().zip(usual.iter()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                    assert!(far <= most, "{what}, {side}: {far}");
                }
            }
            // one that is damaged is shown or refused as before
            for part in [2, 3, 5] {
                let cut = &data[..data.len() / part];
                let usual = decode(cut, name, 0, true).map(|doc| shrink(&doc.frames[0].0, 140).dimensions());
                let small = small_jpeg(cut, name, 140, true).map(|small| small.0.dimensions());
                assert_eq!(small, usual.ok(), "{what}, one part of {part}");
            }
        }
        // small ones stay as they are
        let data = encode(&[(Arc::new(sample(500, 300)), 0)], "jpg", &SaveOptions::default(), None).unwrap();
        assert!(small_jpeg(&data, name, 140, true).is_none());
        assert!(small_jpeg(&data, name, 125, true).is_some());
        assert!(small_jpeg(&data, Path::new("x.pdf"), 125, true).is_none());
    }

    #[test]
    fn the_beginning_of_a_jpg_tells_what_all_of_it_does() {
        let dir = tempfile::tempdir().unwrap();
        // the content counts, not the name
        let path = dir.path().join("x.png");
        for (what, data) in all_kinds_of_jpg(33, 20) {
            std::fs::write(&path, &data).unwrap();
            assert_eq!(size_in_file(&path), Some((33, 20)), "{what}");
            for rotate in [false, true] {
                let (header, doc) = (read_header(&path, rotate).unwrap(), load(&path, 0, rotate).unwrap());
                let size = doc.frames[0].0.dimensions();
                assert_eq!((header.size, header.bpp, header.format), (size, doc.bpp, doc.format), "{what}");
            }
        }
        std::fs::write(&path, b"\xff\xd8\xff\xe0\0\x02 nothing").unwrap();
        assert!(size_in_file(&path).is_none() && read_header(&path, true).is_none());
    }

    #[test]
    fn every_turn_is_the_one_of_the_library() {
        for turn in (1..=8).filter_map(Orientation::from_exif) {
            let mut usual = DynamicImage::ImageRgba8(sample(41, 33));
            usual.apply_orientation(turn);
            assert_eq!(turned(sample(41, 33), turn), usual.into_rgba8(), "{turn:?}");
        }
    }

    #[test]
    fn a_jpg_turns_without_loss() {
        use crate::ops::Op;
        // 31 x 20 does not fit the blocks of a JPG, and that must not matter
        let plain = encode(&[(Arc::new(sample(31, 20)), 0)], "jpg", &SaveOptions::default(), None).unwrap();
        // with camera data of both byte orders, but without the orientation
        let little = b"II*\0\x08\0\0\0\x01\0\x31\x01\x02\0\x03\0\0\0ab\0\0\0\0\0\0";
        let big = b"MM\0*\0\0\0\x08\0\x01\x01\x31\0\x02\0\0\0\x03ab\0\0\0\0\0\0";
        let with =
            |exif: &[u8]| encode(&[(Arc::new(sample(31, 20)), 0)], "jpg", &SaveOptions::default(), Some(exif)).unwrap();
        let packed = |data: &[u8]| data[data.windows(2).position(|pair| pair == [0xff, 0xdb]).unwrap()..].to_vec();
        for start in [plain, with(little), with(big)] {
            let (mut data, name) = (start.clone(), Path::new("x.jpg"));
            let mut want = (*decode(&start, name, 0, true).unwrap().frames[0].0).clone();
            for (turn, op) in [
                (JpegTurn::Right, Op::Right),
                (JpegTurn::FlipH, Op::FlipH),
                (JpegTurn::Right, Op::Right),
                (JpegTurn::FlipV, Op::FlipV),
                (JpegTurn::Left, Op::Left),
                (JpegTurn::Half, Op::Half),
                (JpegTurn::FlipV, Op::FlipV),
                (JpegTurn::Left, Op::Left),
                (JpegTurn::FlipH, Op::FlipH),
            ] {
                data = with_turn(&data, turn).unwrap();
                op.run(&mut want, None).unwrap();
                assert_eq!(*decode(&data, name, 0, true).unwrap().frames[0].0, want, "{turn:?}");
            }
            assert_eq!(packed(&data), packed(&start));
            let software = |data: &[u8]| {
                let exif = decode(data, name, 0, false).unwrap().exif.unwrap_or_default();
                exif_entries(&exif).into_iter().find(|entry| entry.0 == "Software")
            };
            assert_eq!(software(&data), software(&start));
        }
        assert!(with_turn(b"\x89PNG", JpegTurn::Left).is_none());
        assert!(with_turn(b"\xff\xd8\xff\xe1\0\x0eExif\0\0II*\0\xff\xff", JpegTurn::Left).is_none());
    }

    #[test]
    fn damaged_files_are_told() {
        for data in [
            &b""[..],
            b"hello",
            b"II*\0\x08\0\0\0",
            b"II*\0\xff\xff\xff\xff",
            b"\x89PNG\r\n\x1a\n",
            b"GIF89a",
            b"\xff\xd8\xff",
        ] {
            assert!(decode(data, Path::new("x.tif"), 0, true).is_err());
        }
    }

    #[test]
    fn saving_keeps_the_old_file_when_it_fails() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.xyz");
        std::fs::write(&path, "old").unwrap();
        assert!(save(&[(Arc::new(sample(2, 2)), 0)], &path, &SaveOptions::default(), None).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        let path = path.with_extension("png");
        save(&[(Arc::new(sample(2, 2)), 0)], &path, &SaveOptions::default(), None).unwrap();
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_link_stays_a_link() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("photos")).unwrap();
        let [file, link, gone] = ["photos/a.png", "link.png", "gone.png"].map(|name| dir.path().join(name));
        std::fs::write(&file, "old").unwrap();
        // Windows takes a slash in a link for a part of the name
        let inside = |name| Path::new("photos").join(name);
        if !crate::tests::link_file(&link, &inside("a.png")) {
            return;
        }
        let picture = [(Arc::new(sample(2, 2)), 0)];
        save(&picture, &link, &SaveOptions::default(), None).unwrap();
        assert!(link.is_symlink() && image::image_dimensions(&file).unwrap() == (2, 2));
        // one that leads nowhere is told and stays too
        assert!(crate::tests::link_file(&gone, &inside("b.png")));
        assert!(save(&picture, &gone, &SaveOptions::default(), None).is_err() && gone.is_symlink());
        assert_eq!(std::fs::read_dir(dir.path().join("photos")).unwrap().count(), 1);
    }
}
