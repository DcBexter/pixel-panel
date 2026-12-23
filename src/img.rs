//! Reading and writing pictures. Everything is worked on as 8 bit RGBA.
use crate::lang::{tf, tr};
use crate::ops::Palette;
use image::codecs::{bmp, gif, ico, png, webp};
use image::{
    AnimationDecoder, DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageFormat, ImageReader, RgbaImage,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::{Instant, SystemTime};

/// The most memory a picture, a decoder and the frames of an animation may take: 536 megapixels.
const LIMIT: u64 = 2 << 30;

/// Fails when a picture of this size would not fit; a small file can claim to be a huge one.
pub fn check_size(width: u32, height: u32) -> image::ImageResult<()> {
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(LIMIT);
    limits.reserve_buffer(width, height, image::ColorType::Rgba8)
}

const ENDINGS: &[&str] = &[
    "jpg", "jpeg", "jpe", "jfif", "png", "apng", "gif", "webp", "bmp", "dib", "tif", "tiff", "ico", "tga", "dds",
    "exr", "hdr", "ff", "qoi", "pnm", "pbm", "pgm", "ppm", "pam",
];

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

pub fn endings() -> Vec<String> {
    let mut list: Vec<String> = ENDINGS.iter().map(|extension| extension.to_string()).collect();
    list.extend(crate::plugin::endings());
    list
}

pub fn is_picture(path: &Path) -> bool {
    let extension = ending(path);
    ENDINGS.contains(&extension.as_str()) || crate::plugin::endings().any(|plugin_ending| plugin_ending == extension)
}

pub fn load(path: &Path, page: usize, rotate: bool) -> Result<Doc, String> {
    let start = Instant::now();
    let data = std::fs::read(path).map_err(|error| error.to_string())?;
    let mut doc = decode(&data, path, page, rotate)?;
    doc.bytes = data.len() as u64;
    doc.modified = std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok();
    doc.load_ms = start.elapsed().as_millis() as u32;
    Ok(doc)
}

pub fn decode(data: &[u8], path: &Path, page: usize, rotate: bool) -> Result<Doc, String> {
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
    };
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
    doc.format = match format {
        ImageFormat::Jpeg => "JPEG".into(),
        ImageFormat::WebP => "WebP".into(),
        other_format => format!("{other_format:?}").to_uppercase(),
    };
    let text = |error: image::ImageError| error.to_string();
    if let Some(frames) = animation(data, format).map_err(text)? {
        doc.pages = 1;
        doc.frames = frames;
        return Ok(doc);
    }
    let mut patched = Vec::new();
    let mut bytes = data;
    if format == ImageFormat::Tiff {
        let page_offsets = tiff_page_offsets(data);
        doc.pages = page_offsets.len().max(1);
        doc.page = page.min(doc.pages - 1);
        if doc.page > 0 {
            patched = with_page_first(data, page_offsets[doc.page]);
            bytes = &patched;
        }
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::no_limits();
    limits.max_alloc = Some(LIMIT);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(text)?;
    let (width, height) = decoder.dimensions();
    check_size(width, height).map_err(text)?;
    doc.bpp = decoder.original_color_type().bits_per_pixel() as u32;
    doc.exif = decoder.exif_metadata().ok().flatten();
    let icc = decoder.icc_profile().ok().flatten();
    let turn = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).map_err(text)?;
    drop(patched);
    if let Some(turn) = turn.filter(|_| rotate) {
        img.apply_orientation(turn);
        if let Some(exif) = &mut doc.exif {
            let _ = image::metadata::Orientation::remove_from_exif_chunk(exif);
        }
    }
    let mut img = match img {
        DynamicImage::ImageRgb8(img) => with_alpha(&img),
        img => img.into_rgba8(),
    };
    if let Some(icc) = icc {
        to_srgb(&mut img, &icc);
    }
    doc.frames.push((Arc::new(img), 0));
    Ok(doc)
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

fn check_decoder_size<D: ImageDecoder>(decoder: D) -> image::ImageResult<D> {
    let (width, height) = decoder.dimensions();
    check_size(width, height).map(|()| decoder)
}

/// The frames of an animated file, None for a picture that stands still.
fn animation(data: &[u8], format: ImageFormat) -> image::ImageResult<Option<crate::Frames>> {
    let cursor = Cursor::new(data);
    let frames = match format {
        ImageFormat::Gif => check_decoder_size(gif::GifDecoder::new(cursor)?)?.into_frames(),
        ImageFormat::WebP => {
            let decoder = webp::WebPDecoder::new(cursor)?;
            if !decoder.has_animation() {
                return Ok(None);
            }
            check_decoder_size(decoder)?.into_frames()
        }
        ImageFormat::Png => {
            let decoder = png::PngDecoder::new(cursor)?;
            if !decoder.is_apng()? {
                return Ok(None);
            }
            check_decoder_size(decoder)?.apng()?.into_frames()
        }
        _ => return Ok(None),
    };
    let (mut list, mut size) = (Vec::new(), 0);
    for frame in frames {
        let frame = match frame {
            Ok(frame) => frame,
            // a damaged end still leaves the frames before
            Err(_) if !list.is_empty() => break,
            Err(error) => return Err(error),
        };
        let (numer, denom) = frame.delay().numer_denom_ms();
        let millis = numer / denom.max(1);
        let img = frame.into_buffer();
        size += img.len() as u64;
        // browsers show 0 and 10 ms as 100 ms, and files are made for that
        list.push((Arc::new(img), if millis <= 10 { 100 } else { millis }));
        if size > LIMIT {
            break;
        }
    }
    Ok(Some(list).filter(|list| !list.is_empty()))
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

/// Where the pages of a TIFF file begin.
fn tiff_page_offsets(data: &[u8]) -> Vec<u64> {
    let (little, big) = (data.starts_with(b"II"), read_number(data, 2, 2, data.starts_with(b"II")) == Some(43));
    // BigTIFF has wider numbers: first page, count of entries, entry, next page
    let (first, count, entry, next) = if big { (8, 8, 20, 8) } else { (4, 2, 12, 4) };
    let mut pages = Vec::new();
    let mut at = read_number(data, first, next, little);
    while let Some(page_offset) = at.filter(|&offset| offset != 0 && !pages.contains(&offset) && pages.len() < 10_000) {
        let Some(entry_count) = read_number(data, page_offset, count, little) else { break };
        pages.push(page_offset);
        at = entry_count
            .checked_mul(entry)
            .and_then(|table_size| table_size.checked_add(page_offset)?.checked_add(count as u64))
            .and_then(|position| read_number(data, position, next, little));
    }
    pages
}

/// The file with another page as its first one, which is the one decoders read.
fn with_page_first(data: &[u8], page_offset: u64) -> Vec<u8> {
    let mut copy = data.to_vec();
    let little = copy.starts_with(b"II");
    let (at, len) = if read_number(&copy, 2, 2, little) == Some(43) { (8, 8) } else { (4, 4) };
    for i in 0..len {
        let shift = if little { i } else { len - 1 - i };
        copy[at + i] = (page_offset >> (8 * shift)) as u8;
    }
    copy
}

pub fn is_opaque(img: &RgbaImage) -> bool {
    img.par_chunks(1 << 20).all(|chunk| chunk.iter().skip(3).step_by(4).all(|&a| a == 255))
}

/// The picture without transparency, on white.
fn rgb_on_white(img: &RgbaImage) -> Vec<u8> {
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
    let data = encode(frames, &ending(path), opt, exif)?;
    let date = std::fs::metadata(path).and_then(|metadata| metadata.modified()).ok().filter(|_| opt.keep_date);
    write_file(path, &data).map_err(|error| format!("{}: {error}", path.display()))?;
    if let Some(modified) = date {
        set_date(path, modified);
    }
    Ok(())
}

pub fn set_date(path: &Path, date: SystemTime) {
    let _ = std::fs::File::options().write(true).open(path).and_then(|file| file.set_modified(date));
}

/// First beside the file and then in its place, so that a full disk does not cost the picture that was there.
fn write_file(path: &Path, data: &[u8]) -> std::io::Result<()> {
    // a number of its own, because several files can be written at once
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let mut part = path.as_os_str().to_owned();
    part.push(format!(".{}-{}.part", std::process::id(), COUNT.fetch_add(1, Relaxed)));
    let done = std::fs::write(&part, data).and_then(|()| {
        if let Ok(metadata) = std::fs::metadata(path) {
            std::fs::set_permissions(&part, metadata.permissions())?;
        }
        std::fs::rename(&part, path)
    });
    done.inspect_err(|_| _ = std::fs::remove_file(&part))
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
            (rgb_on_white(img), ExtendedColorType::Rgb8)
        } else {
            (img.as_raw().clone(), ExtendedColorType::Rgba8)
        }
    };
    let exif = exif.filter(|_| opt.keep_exif).map(<[u8]>::to_vec);
    match ending {
        "jpg" | "jpeg" | "jpe" | "jfif" => return jpeg_file(img, opt, exif),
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
        "gif" => return gif_file(frames),
        "tif" | "tiff" => return tiff_file(frames, opt),
        "bmp" | "dib" => {
            bmp::BmpEncoder::new(&mut out).write_image(&rgb_on_white(img), width, height, ExtendedColorType::Rgb8)
        }
        "ico" => icon_sizes(img).and_then(|list| ico::IcoEncoder::new(&mut out).encode_images(&list)),
        "tga" | "qoi" => {
            let format = if ending == "tga" { ImageFormat::Tga } else { ImageFormat::Qoi };
            img.write_to(&mut out, format)
        }
        "ppm" | "pnm" => {
            let img = image::RgbImage::from_raw(width, height, rgb_on_white(img)).ok_or("size")?;
            img.write_to(&mut out, ImageFormat::Pnm)
        }
        _ => return Err(tf("The program cannot save {} files.", &[&ending.to_uppercase()])),
    }
    .map_err(|error| error.to_string())?;
    Ok(out.into_inner())
}

fn jpeg_file(img: &RgbaImage, opt: &SaveOptions, exif: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    use jpeg_encoder::{ColorType, Encoder, PixelDensity, SamplingFactor};
    let (Ok(width), Ok(height)) = (u16::try_from(img.width()), u16::try_from(img.height())) else {
        return Err("a JPEG can be 65535 × 65535 pixels at most".into());
    };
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

fn gif_file(frames: &[(Arc<RgbaImage>, u32)]) -> Result<Vec<u8>, String> {
    let (width, height) = frames[0].0.dimensions();
    let (Ok(width), Ok(height)) = (u16::try_from(width), u16::try_from(height)) else {
        return Err("a GIF can be 65535 × 65535 pixels at most".into());
    };
    // where a frame can be seen through, the one before it must be gone
    let see_through = frames.iter().any(|(img, _)| !is_opaque(img));
    let write = || -> Result<Vec<u8>, ::gif::EncodingError> {
        let mut encoder = ::gif::Encoder::new(Vec::new(), width, height, &[])?;
        if frames.len() > 1 {
            encoder.set_repeat(::gif::Repeat::Infinite)?;
        }
        // as many at once as there are cores, so that a long animation does not lie in memory twice
        for batch in frames.chunks(rayon::current_num_threads()) {
            let packed: Vec<_> = batch.par_iter().map(|(img, millis)| gif_frame(img, *millis, see_through)).collect();
            for frame in &packed {
                encoder.write_lzw_pre_encoded_frame(frame)?;
            }
        }
        encoder.into_inner()
    };
    write().map_err(|error| error.to_string())
}

fn gif_frame(img: &RgbaImage, millis: u32, see_through: bool) -> ::gif::Frame<'static> {
    // the last place is for pixels that cannot be seen
    let most = 256 - see_through as usize;
    let palette = few_colors(img, most).map_or_else(|| Palette::of_picture(img, most), Palette::new);
    let clear = palette.colors.len() as u8;
    let mut places = vec![0; img.len() / 4];
    places.par_chunks_mut(1 << 16).zip(img.par_chunks(4 << 16)).for_each(|(places, source)| {
        for (place, [r, g, b, a]) in places.iter_mut().zip(source.as_chunks::<4>().0) {
            *place = if *a == 0 { clear } else { palette.nearest([*r, *g, *b]) };
        }
    });
    let mut colors = palette.colors.concat();
    if see_through {
        colors.extend([0; 3]);
    }
    let mut frame = ::gif::Frame {
        width: img.width() as u16,
        height: img.height() as u16,
        delay: (millis / 10).min(u16::MAX as u32) as u16,
        dispose: if see_through { ::gif::DisposalMethod::Background } else { ::gif::DisposalMethod::Keep },
        transparent: see_through.then_some(clear),
        palette: Some(colors),
        buffer: places.into(),
        ..Default::default()
    };
    frame.make_lzw_pre_encoded();
    frame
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

fn tiff_file(frames: &[(Arc<RgbaImage>, u32)], opt: &SaveOptions) -> Result<Vec<u8>, String> {
    use tiff::encoder::{Compression, TiffEncoder, colortype};
    let mut out = Cursor::new(Vec::new());
    let packing = match opt.tiff_packing {
        0 => Compression::Uncompressed,
        2 => Compression::Deflate(Default::default()),
        3 => Compression::Packbits,
        _ => Compression::Lzw,
    };
    let mut write = || -> tiff::TiffResult<()> {
        let mut encoder = TiffEncoder::new(&mut out)?.with_compression(packing);
        for (frame, _) in frames {
            let (width, height) = frame.dimensions();
            if is_opaque(frame) {
                encoder.write_image::<colortype::RGB8>(width, height, &rgb_on_white(frame))?;
            } else {
                encoder.write_image::<colortype::RGBA8>(width, height, frame)?;
            }
        }
        Ok(())
    };
    write().map_err(|error| error.to_string())?;
    Ok(out.into_inner())
}

/// A small version for the overview, from the preview inside the file when there is one large enough.
pub fn thumbnail(path: &Path, side: u32, rotate: bool) -> Result<(RgbaImage, (u32, u32)), String> {
    if matches!(ending(path).as_str(), "jpg" | "jpeg" | "jpe" | "jfif")
        && let Some(r) = exif_thumbnail(path, side, rotate)
    {
        return Ok(r);
    }
    let doc = load(path, 0, rotate)?;
    let img = &doc.frames[0].0;
    Ok((crate::ops::shrink(img, side), img.dimensions()))
}

fn exif_thumbnail(path: &Path, side: u32, rotate: bool) -> Option<(RgbaImage, (u32, u32))> {
    use exif::{In, Tag};
    let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let exif_data = exif::Reader::new().read_from_container(&mut file).ok()?;
    let num = |tag, section| exif_data.get_field(tag, section).and_then(|field| field.value.get_uint(0));
    let (at, len) = (
        num(Tag::JPEGInterchangeFormat, In::THUMBNAIL)? as usize,
        num(Tag::JPEGInterchangeFormatLength, In::THUMBNAIL)? as usize,
    );
    let small = image::load_from_memory_with_format(exif_data.buf().get(at..)?.get(..len)?, ImageFormat::Jpeg).ok()?;
    let (width, height) = image::image_dimensions(path).ok()?;
    // cameras put black bars around small pictures, and edited files keep the old one: then the proportions differ
    let differ = |a: f32, b: f32| (a / b - 1.0).abs() > 0.02;
    if small.width().max(small.height()) < side * 3 / 4
        || differ(width as f32 / height as f32, small.width() as f32 / small.height() as f32)
    {
        return None;
    }
    let mut small = small;
    let turn = image::metadata::Orientation::from_exif(num(Tag::Orientation, In::PRIMARY).unwrap_or(1) as u8)?;
    if rotate {
        small.apply_orientation(turn);
    }
    let turned = rotate && num(Tag::Orientation, In::PRIMARY).is_some_and(|orientation| orientation > 4);
    Some((crate::ops::shrink(&small.into_rgba8(), side), if turned { (height, width) } else { (width, height) }))
}

/// All EXIF entries as text: name and value.
pub fn exif_entries(raw: &[u8]) -> Vec<(String, String)> {
    let Ok(exif_data) = exif::Reader::new().read_raw(raw.to_vec()) else { return Vec::new() };
    exif_data
        .fields()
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

/// The date the picture was taken, "2026-12-23 10:00:00".
pub fn date_taken(path: &Path) -> Option<String> {
    let mut file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let exif_data = exif::Reader::new().read_from_container(&mut file).ok()?;
    let field = exif_data.get_field(exif::Tag::DateTimeOriginal, exif::In::PRIMARY)?;
    Some(field.display_value().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
