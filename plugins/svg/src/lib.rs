//! Opens SVG drawings. See ../README.md for the interface.
use resvg::{tiny_skia, usvg};
use std::collections::HashMap;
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
        resolve_data: Box::new(move |mime, data, options, resolvers| {
            inside(mime, Arc::new(unpacked(&data)?), options, resolvers)
        }),
        resolve_string: Box::new(|_, _, _| None),
    }
}

/// What a group takes to be drawn once.
#[derive(Clone, Copy, Default)]
struct Cost {
    /// the pixels of the layers and filters, one after the other
    work: f32,
    /// the most of them that are kept at once
    kept: f32,
    /// everything that is drawn, each time it is; what a pattern, a clip or a mask shows needs a picture of its own
    parts: f32,
}

/// How much smaller to draw so that layers and filters neither fill the memory nor take minutes: 1 for nearly every
/// drawing. None: too much in any size.
fn affordable(tree: &usvg::Tree, scale: f32) -> Option<f32> {
    // about ten seconds each, and two gigabytes
    const MOST: Cost = Cost { work: 4e9, kept: 5e8, parts: 4e6 };
    let (width, height) = (tree.size().width(), tree.size().height());
    let cost = cost_of(tree.root(), width * height, &mut HashMap::new());
    let larger = scale * scale;
    let less = (MOST.work / (cost.work * larger)).min(MOST.kept / (cost.kept * larger)).min(1.0).sqrt();
    (cost.parts <= MOST.parts && width.max(height) * scale * less >= 64.0).then_some(less)
}

/// `known`: masks and patterns are shared, and a few that show each other are a million when each use counts.
fn cost_of(group: &usvg::Group, area: f32, known: &mut HashMap<*const usvg::Group, Cost>) -> Cost {
    use usvg::filtra_types::Primitive;
    if let Some(&cost) = known.get(&std::ptr::from_ref(group)) {
        return cost;
    }
    let mut cost = Cost { parts: group.children().len() as f32, ..Cost::default() };
    let mut add = |inner: &usvg::Group, own_picture: f32| {
        let inside = cost_of(inner, area, known);
        cost.work += inside.work;
        cost.kept = cost.kept.max(inside.kept);
        cost.parts += inside.parts + own_picture;
    };
    for node in group.children() {
        if let usvg::Node::Group(inner) = node {
            add(inner, 0.0);
        }
        // measured: one of them takes as long as fifty lines
        node.subroots(|inner| add(inner, 50.0));
    }
    if group.should_isolate() {
        let size = group.abs_layer_bounding_box().map_or(0.0, |place| place.width() * place.height()).min(area);
        let steps = group.filters().iter().flat_map(|filter| filter.nodes()).map(|node| match &node.primitive {
            Primitive::Turbulence(noise) => 10.0 * noise.num_octaves.clamp(1, 24) as f32,
            Primitive::ConvolveMatrix(matrix) => 1.0 + matrix.kernel.len() as f32,
            _ => 4.0,
        });
        cost.work += size * (1.0 + steps.sum::<f32>());
        cost.kept += size;
    }
    known.insert(group, cost);
    cost
}

fn draw(data: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    // the fonts of the system are looked for once, and only when a drawing has text
    static FONTS: LazyLock<usvg::FontdbResolver> = LazyLock::new(usvg::FontdbResolver::system);
    let from = usvg::Resolvers { font: &*FONTS, image_href: pictures() };
    let tree = usvg::Tree::from_data(&unpacked(data)?, &usvg::Options::default(), &from).ok()?;
    let long = tree.size().width().max(tree.size().height());
    // small icons get larger, so that they can be looked at; huge ones do not fill the memory
    let scale = (1024.0 / long).max(1.0).min(8192.0 / long);
    let scale = scale * affordable(&tree, scale)?;
    let size = tree.size().to_int_size().scale_by(scale)?;
    let mut pixmap = tiny_skia::Pixmap::new(size.width(), size.height())?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let pixels = pixmap
        .pixels()
        .iter()
        .map(|pixel| pixel.demultiply())
        .flat_map(|color| [color.red(), color.green(), color.blue(), color.alpha()])
        .collect();
    Some((size.width(), size.height(), pixels))
}

/// # Safety
/// `data` has `len` bytes and `out` has room for a picture.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pp_load(data: *const u8, len: usize, out: *mut Picture) -> i32 {
    let data = unsafe { std::slice::from_raw_parts(data, len) };
    let Ok(Some((width, height, pixels))) = std::panic::catch_unwind(|| draw(data)) else { return 1 };
    let leaked_pixels = Box::leak(pixels.into_boxed_slice());
    unsafe { *out = Picture { width, height, pixels: leaked_pixels.as_mut_ptr(), len: leaked_pixels.len() } };
    0
}

/// # Safety
/// `picture` was filled in by this plugin.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pp_free(picture: *mut Picture) {
    unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut((*picture).pixels, (*picture).len))) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_drawing_is_drawn() {
        let svg = br#"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="red"/></svg>"#;
        let (width, height, pixels) = super::draw(svg).unwrap();
        assert_eq!((width, height, &pixels[..4]), (1024, 512, &[255, 0, 0, 255][..]));
        assert!(super::draw(b"<svg").is_none());
    }

    #[test]
    fn layers_and_filters_have_a_limit() {
        let drawing = |inside: &str| {
            let svg = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="8000" height="8000">{inside}</svg>"#);
            let from = super::usvg::Resolvers::default();
            super::usvg::Tree::from_str(&svg, &super::usvg::Options::default(), &from).unwrap()
        };
        let all = r#"<rect width="8000" height="8000"/>"#;
        let layers = |count| [&r#"<g opacity="0.5">"#.repeat(count), all, &"</g>".repeat(count)].concat();
        let less = |inside: &str| super::affordable(&drawing(inside), 1.0);
        assert_eq!([less(all), less(&layers(5))], [Some(1.0); 2]);
        // 200 layers of 256 MB would be 51 GB
        assert!(less(&layers(200)).is_some_and(|less| (0.1..0.3).contains(&less)));
        let noise = r#"<filter id="f"><feTurbulence baseFrequency="0.1" numOctaves="99"/></filter>"#;
        let filtered = r#"<rect width="8000" height="8000" filter="url(#f)"/>"#;
        assert!(less(&[noise, filtered].concat()).is_some_and(|less| (0.4..0.6).contains(&less)));
        assert_eq!(less(&[noise, &filtered.repeat(20_000)].concat()), None);
        // each pattern shows the next one twice, and so does each clip
        let pattern = |inside: &str, name| {
            format!(r#"<pattern id="{name}" width="9" height="9" patternUnits="userSpaceOnUse">{inside}</pattern>"#)
        };
        let clip = |inside: &str, name| format!(r#"<clipPath id="{name}">{inside}</clipPath>"#);
        for (wrap, how) in [(&pattern as &dyn Fn(&str, String) -> String, "fill"), (&clip, "clip-path")] {
            let used = |index: usize| format!(r#"<rect width="9" height="9" {how}="url(#n{index})"/>"#);
            let shared = |count: usize| -> String {
                let last = wrap(r#"<rect width="9" height="9"/>"#, format!("n{count}"));
                (0..count)
                    .map(|index| wrap(&used(index + 1).repeat(2), format!("n{index}")))
                    .chain([last, used(0)])
                    .collect()
            };
            assert_eq!([less(&shared(5)), less(&shared(20))], [Some(1.0), None], "{how}");
        }
    }

    #[test]
    fn other_files_stay_closed() {
        let icon = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/icon.png");
        assert!(std::path::Path::new(icon).exists());
        let svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64"><image href="{icon}" width="64" height="64"/></svg>"#
        );
        let (.., pixels) = super::draw(svg.as_bytes()).unwrap();
        assert!(pixels.iter().all(|&byte| byte == 0));
    }

    #[test]
    fn packed_drawings_have_a_limit() {
        use std::io::Write;
        let pack = |data: &[u8]| {
            let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
            encoder.write_all(data).unwrap();
            encoder.finish().unwrap()
        };
        assert_eq!(super::unpacked(&pack(b"<svg/>")).unwrap(), b"<svg/>");
        assert!(super::unpacked(&pack(&vec![b' '; (100 << 20) + 1])).is_none());
    }
}
