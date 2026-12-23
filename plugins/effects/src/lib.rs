//! A few more effects, and the example to copy for your own plugin. See ../README.md.
use std::ffi::c_char;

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
    name: c"More effects".as_ptr(),
    version: concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast(),
    text: c"Vignette, film grain, posterize and solarize".as_ptr(),
    endings: c"".as_ptr(),
    effects: c"Vignette;Film grain;Posterize;Solarize".as_ptr(),
};

#[unsafe(no_mangle)]
pub extern "C" fn pp_info() -> *const Info {
    &INFO
}

/// Strength is 1 to 100.
fn apply(index: u32, strength: i32, w: usize, h: usize, px: &mut [u8]) -> bool {
    let s = strength.clamp(1, 100);
    let each = |px: &mut [u8], f: &mut dyn FnMut(usize, u8) -> i32| {
        for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            for v in &mut p[..3] {
                *v = f(i, *v).clamp(0, 255) as u8;
            }
        }
    };
    match index {
        0 => {
            let (cx, cy) = (w as f32 / 2.0, h as f32 / 2.0);
            each(px, &mut |i, v| {
                let (x, y) = ((i % w) as f32 + 0.5 - cx, (i / w) as f32 + 0.5 - cy);
                let d = (x * x / (cx * cx) + y * y / (cy * cy)) / 2.0;
                (v as f32 * (1.0 - d * d * s as f32 / 100.0)) as i32
            });
        }
        1 => {
            let (mut n, mut last) = (0x2545_F491u32, usize::MAX);
            each(px, &mut |i, v| {
                // one random number for each pixel, so that the grain stays grey
                if i != last {
                    n ^= n << 13;
                    n ^= n >> 17;
                    n ^= n << 5;
                    last = i;
                }
                v as i32 + ((n >> 8 & 255) as i32 - 128) * s / 150
            });
        }
        2 => {
            let steps = 2 + (100 - s) / 7;
            each(px, &mut |_, v| (v as i32 * steps / 256) * 255 / (steps - 1));
        }
        3 => each(px, &mut |_, v| if v as i32 > 255 - s * 2 { 255 - v as i32 } else { v as i32 }),
        _ => return false,
    }
    true
}

/// # Safety
/// `from` is a picture and `out` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pp_effect(index: u32, strength: i32, from: *const Picture, out: *mut Picture) -> i32 {
    let (from, out) = unsafe { (&*from, &mut *out) };
    let mut px = unsafe { std::slice::from_raw_parts(from.pixels, from.len) }.to_vec();
    if !apply(index, strength, from.width as usize, from.height as usize, &mut px) {
        return 1;
    }
    let px = Box::leak(px.into_boxed_slice());
    *out = Picture { width: from.width, height: from.height, pixels: px.as_mut_ptr(), len: px.len() };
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
    fn effects_keep_the_transparency() {
        for i in 0..4 {
            let mut px: Vec<u8> = (0..400).map(|n| (n % 251) as u8).collect();
            let before = px.clone();
            assert!(super::apply(i, 80, 10, 10, &mut px));
            assert_ne!(px, before);
            assert!(px.iter().zip(&before).skip(3).step_by(4).all(|(a, b)| a == b));
        }
        assert!(!super::apply(9, 1, 1, 1, &mut [0; 4]));
    }
}
