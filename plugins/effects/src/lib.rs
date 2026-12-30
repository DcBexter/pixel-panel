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
// SAFETY: the texts are part of the library and never change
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
fn apply(index: u32, strength: i32, width: usize, height: usize, pixels: &mut [u8]) -> bool {
    let clamped_strength = strength.clamp(1, 100);
    let each = |pixels: &mut [u8], change_channel: &mut dyn FnMut(usize, u8) -> i32| {
        for (pixel_index, pixel) in pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            for value in &mut pixel[..3] {
                *value = change_channel(pixel_index, *value).clamp(0, 255) as u8;
            }
        }
    };
    match index {
        0 => {
            let (cx, cy) = (width as f32 / 2.0, height as f32 / 2.0);
            each(pixels, &mut |pixel_index, value| {
                let (x, y) = ((pixel_index % width) as f32 + 0.5 - cx, (pixel_index / width) as f32 + 0.5 - cy);
                let distance = (x * x / (cx * cx) + y * y / (cy * cy)) / 2.0;
                (value as f32 * (1.0 - distance * distance * clamped_strength as f32 / 100.0)) as i32
            });
        }
        1 => {
            let (mut state, mut last) = (0x2545_F491u32, usize::MAX);
            each(pixels, &mut |pixel_index, value| {
                // one random number for each pixel, so that the grain stays grey
                if pixel_index != last {
                    state ^= state << 13;
                    state ^= state >> 17;
                    state ^= state << 5;
                    last = pixel_index;
                }
                value as i32 + ((state >> 8 & 255) as i32 - 128) * clamped_strength / 150
            });
        }
        2 => {
            let steps = 2 + (100 - clamped_strength) / 7;
            each(pixels, &mut |_, value| (value as i32 * steps / 256) * 255 / (steps - 1));
        }
        3 => each(pixels, &mut |_, value| {
            if value as i32 > 255 - clamped_strength * 2 { 255 - value as i32 } else { value as i32 }
        }),
        _ => return false,
    }
    true
}

/// # Safety
/// `from` is a picture and `out` has room for one.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pp_effect(index: u32, strength: i32, from: *const Picture, out: *mut Picture) -> i32 {
    // SAFETY: as promised above, and they are two different pictures
    let (from, out) = unsafe { (&*from, &mut *out) };
    // SAFETY: a picture has `len` bytes at `pixels`; they are only read, and copied right away
    let mut pixels = unsafe { std::slice::from_raw_parts(from.pixels, from.len) }.to_vec();
    if !apply(index, strength, from.width as usize, from.height as usize, &mut pixels) {
        return 1;
    }
    let leaked_pixels = Box::leak(pixels.into_boxed_slice());
    *out = Picture {
        width: from.width,
        height: from.height,
        pixels: leaked_pixels.as_mut_ptr(),
        len: leaked_pixels.len(),
    };
    0
}

/// # Safety
/// `picture` was filled in by this plugin.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pp_free(picture: *mut Picture) {
    // SAFETY: as promised above it is the slice that `pp_effect` leaked, and nobody uses it after this
    unsafe { drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut((*picture).pixels, (*picture).len))) }
}

#[cfg(test)]
mod tests {
    #[test]
    fn effects_keep_the_transparency() {
        for index in 0..4 {
            let mut pixels: Vec<u8> = (0..400).map(|number| (number % 251) as u8).collect();
            let before = pixels.clone();
            assert!(super::apply(index, 80, 10, 10, &mut pixels));
            assert_ne!(pixels, before);
            assert!(pixels.iter().zip(&before).skip(3).step_by(4).all(|(a, b)| a == b));
        }
        assert!(!super::apply(9, 1, 1, 1, &mut [0; 4]));
    }
}
