//! Opens SVG drawings. See ../README.md for the interface.
use resvg::{tiny_skia, usvg};
use std::ffi::c_char;
use std::io::Read;
use std::sync::{Arc, LazyLock};

#[repr(C)]
pub struct Info {
    abi: u32,
    name: *const c_char,
    version: *const c_char,
    text: *const c_char,
    endings: *const c_char,
    effects: *const c_char,
}
// the texts never change
unsafe impl Sync for Info {}

#[repr(C)]
pub struct Picture {
    width: u32,
    height: u32,
    pixels: *mut u8,
    len: usize,
}

static INFO: Info = Info {
    abi: 1,
    name: c"SVG".as_ptr(),
    version: concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast(),
    text: c"Opens SVG drawings (resvg)".as_ptr(),
    endings: c"svg;svgz".as_ptr(),
    effects: c"".as_ptr(),
};

#[unsafe(no_mangle)]
pub extern "C" fn pp_info() -> *const Info {
    &INFO
}

/// The text of a drawing, unpacked when it is an .svgz. A small file can unpack to one that fills the memory.
fn unpacked(data: &[u8]) -> Option<Vec<u8>> {
    const MOST: u64 = 100 << 20;
    if !data.starts_with(&[0x1f, 0x8b]) {
        return Some(data.to_vec());
    }
    let mut text = Vec::new();
    flate2::read::GzDecoder::new(data).take(MOST + 1).read_to_end(&mut text).ok()?;
    (text.len() as u64 <= MOST).then_some(text)
}

/// Only pictures inside the drawing: one from the internet must not read other files of the person.
fn pictures() -> usvg::ImageHrefResolver<'static> {
    let inside = usvg::ImageHrefResolver::default_data_resolver();
    usvg::ImageHrefResolver {
        resolve_data: Box::new(move |mime, data, o, r| inside(mime, Arc::new(unpacked(&data)?), o, r)),
        resolve_string: Box::new(|_, _, _| None),
    }
}

fn draw(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    // the fonts of the system are looked for once, and only when a drawing has text
    static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(usvg::FontdbResolver::system);
    let from = usvg::Resolvers { font: &*FONTS, image_href: pictures() };
    let tree = usvg::Tree::from_data(&unpacked(data)?, &usvg::Options::default(), &from).ok()?;
    let long = tree.size().width().max(tree.size().height());
    // small icons get larger, so that they can be looked at; huge ones do not fill the memory
    let k = (1024.0 / long).max(1.0).min(8192.0 / long);
    let size = tree.size().to_int_size().scale_by(k)?;
    let mut map = tiny_skia::Pixmap::new(size.width(), size.height())?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(k, k), &mut map.as_mut());
    let px =
        map.pixels().iter().map(|p| p.demultiply()).flat_map(|c| [c.red(), c.green(), c.blue(), c.alpha()]).collect();
    Some((size.width(), size.height(), px))
}

/// # Safety
/// `data` has `len` bytes and `out` has room for a picture.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pp_load(data: *const u8, len: usize, out: *mut Picture) -> i32 {
    let data = unsafe { std::slice::from_raw_parts(data, len) };
    let Ok(Some((width, height, px))) = std::panic::catch_unwind(|| draw(data)) else { return 1 };
    let px = Box::leak(px.into_boxed_slice());
    unsafe { *out = Picture { width, height, pixels: px.as_mut_ptr(), len: px.len() } };
    0
}

/// # Safety
/// `p` was filled in by this plugin.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pp_free(p: *mut Picture) {
    unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut((*p).pixels, (*p).len))) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_drawing_is_drawn() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#;
        let (w, h, px) = super::draw(svg).unwrap();
        assert_eq!((w, h, &px[..4]), (1024, 512, &[255, 0, 0, 255][..]));
        assert!(super::draw(b"<svg").is_none());
    }

    #[test]
    fn other_files_stay_closed() {
        let icon = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/icon.png");
        assert!(std::path::Path::new(icon).exists());
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><image href="{icon}" width="64" height="64"/></svg>"#
        );
        let (.., px) = super::draw(svg.as_bytes()).unwrap();
        assert!(px.iter().all(|&b| b == 0));
    }

    #[test]
    fn packed_drawings_have_a_limit() {
        use std::io::Write;
        let pack = |data: &[u8]| {
            let mut e = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            e.write_all(data).unwrap();
            e.finish().unwrap()
        };
        assert_eq!(super::unpacked(&pack(b"<svg/>")).unwrap(), b"<svg/>");
        assert!(super::unpacked(&pack(&vec![b' '; (100 << 20) + 1])).is_none());
    }
}
