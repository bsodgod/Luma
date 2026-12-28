//! Drawing the sign: Wisp in the color of the taskbar's own signs, and a disc with a number while something works.

use crate::wisp::shape::{State, inside, outline, wisp};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

/// Red, green and blue.
type Color = [f32; 3];
const WHITE: Color = [255., 255., 255.];
const DARK: Color = [28., 28., 30.];
/// "It waits for you", as everywhere in Luma.
const WAIT: Color = [247., 185., 85.];

/// How much of each pixel a shape covers. The shape is asked about points, in pixels.
fn cover(size: usize, inside: impl Fn(f32, f32) -> bool) -> Vec<f32> {
    const FINE: usize = 8;
    let at = |i: usize, n: usize| i as f32 + (n as f32 + 0.5) / FINE as f32;
    let one = |i: usize| (0..FINE * FINE).filter(|n| inside(at(i % size, n % FINE), at(i / size, n / FINE))).count() as f32 / (FINE * FINE) as f32;
    (0..size * size).map(one).collect()
}

/// Signs the way Windows writes small letters, which is sharper than a scaled drawing: how much of each pixel they cover, with
/// their middle here.
fn letters(text: &str, size: usize, high: i32, middle: (f32, f32)) -> Vec<f32> {
    let (text, side): (Vec<u16>, _) = (text.encode_utf16().collect(), size as i32);
    let face: Vec<u16> = "Segoe UI\0".encode_utf16().collect();
    let head = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: side, biHeight: -side, biPlanes: 1, biBitCount: 32, ..Default::default() };
    let mut bits = null_mut();
    // SAFETY: all that is made here is given back here, and the picture is as large as said. Until it is given back it can be read.
    let drawn: Vec<f32> = unsafe {
        let dc = CreateCompatibleDC(null_mut());
        let map = CreateDIBSection(dc, &BITMAPINFO { bmiHeader: head, ..Default::default() }, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        let font = CreateFontW(-high, 0, 0, 0, FW_BOLD as i32, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_DEFAULT_PRECIS as u32, CLIP_DEFAULT_PRECIS as u32, ANTIALIASED_QUALITY as u32, 0, face.as_ptr());
        let (old_map, old_font) = (SelectObject(dc, map), SelectObject(dc, font));
        SetTextColor(dc, 0xffffff);
        SetBkColor(dc, 0);
        ExtTextOutW(dc, 1, 0, 0, null(), text.as_ptr(), text.len() as u32, null());
        GdiFlush();
        let drawn = if bits.is_null() { vec![0.; size * size] } else { std::slice::from_raw_parts(bits.cast::<u32>(), size * size).iter().map(|p| (p >> 8 & 255) as f32 / 255.).collect() };
        SelectObject(dc, old_font);
        SelectObject(dc, old_map);
        DeleteObject(font);
        DeleteObject(map);
        DeleteDC(dc);
        drawn
    };
    // Fonts leave room above and beside a sign, each its own, so the middle is that of what can be seen.
    let seen = |i: &usize| drawn[*i] > 0.3;
    let ends = |of: fn(usize, usize) -> usize| (0..size * size).filter(seen).map(|i| of(i, size)).fold((size, 0), |(a, b), v| (a.min(v), b.max(v)));
    // What cannot be in the middle is nearer to the left and the top.
    let shift = |(from, to): (usize, usize), middle: f32| (middle - (from + to + 1) as f32 / 2. - 0.1).round() as isize;
    let (x, y) = (shift(ends(|i, size| i % size), middle.0), shift(ends(|i, size| i / size), middle.1));
    let at = |i: usize| Some((usize::try_from((i % size) as isize - x).ok().filter(|x| *x < size)?, usize::try_from((i / size) as isize - y).ok().filter(|y| *y < size)?));
    (0..size * size).map(|i| at(i).map_or(0., |(x, y)| drawn[y * size + x])).collect()
}

/// The picture, a number for each pixel: how solid it is, red, green and blue.
pub fn draw(size: usize, count: usize, asks: bool, light: bool) -> Vec<u32> {
    let (s, ink) = (size as f32, if light { DARK } else { WHITE });
    // Its eyes are holes, so that they show on every taskbar. Its tail and brow reach the edges.
    let parts: Vec<_> = wisp(State::Ready, 0.).iter().map(outline).collect();
    let to = move |x: f32, y: f32| (x / s * 484. + 26., y / s * 484. + 38.);
    let face = cover(size, |x, y| inside(&parts[0], to(x, y)) && !parts[1..].iter().any(|eye| inside(eye, to(x, y))));
    let text = if count > 9 { "9+".to_string() } else { count.to_string() };
    let r = (s * 0.31).round().max(5.);
    let half = if count > 9 { (r * 1.3).round() } else { r };
    let middle = (s - half, s - r);
    // Round at both ends, and longer when there are two signs in it.
    let round = |grow: f32| move |x: f32, y: f32| ((x - middle.0).abs() - (half - r)).max(0.).hypot(y - middle.1) <= r + grow;
    let (disc, gap) = (cover(size, round(0.)), cover(size, round((s / 16.).round())));
    let words = letters(&text, size, (r * 1.7).round() as i32, middle);
    (0..size * size)
        .map(|i| {
            let (mut color, mut solid) = (ink, face[i]);
            if count > 0 {
                solid *= 1. - gap[i];
                let ground = if asks { WAIT } else { ink };
                let above = if asks || !light { DARK } else { WHITE };
                let over: Color = std::array::from_fn(|c| ground[c] + (above[c] - ground[c]) * words[i]);
                let all = solid + disc[i] * (1. - solid);
                if all > 0. {
                    color = std::array::from_fn(|c| (color[c] * solid + over[c] * (all - solid)) / all);
                }
                solid = all;
            }
            let part = |v: f32| v.round().clamp(0., 255.) as u32;
            part(solid * 255.) << 24 | part(color[0]) << 16 | part(color[1]) << 8 | part(color[2])
        })
        .collect()
}

/// The same as an icon of Windows. The caller gives it back with `DestroyIcon`.
pub fn icon(size: usize, count: usize, asks: bool, light: bool) -> HICON {
    let (pixels, side) = (draw(size, count, asks, light), size as i32);
    // SAFETY: the pictures are as large as said, and Windows copies them into the icon.
    unsafe {
        let color = CreateBitmap(side, side, 1, 32, pixels.as_ptr().cast());
        let mask = CreateBitmap(side, side, 1, 1, vec![0u8; size.div_ceil(16) * 2 * size].as_ptr().cast());
        let icon = CreateIconIndirect(&ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color });
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

#[cfg(test)]
mod tests {
    use super::draw;

    #[test]
    fn amber_shows_only_when_something_waits() {
        for size in [16, 20, 24, 32, 48] {
            let amber = |count, asks| draw(size, count, asks, false).iter().filter(|p| **p == 0xfff7b955).count();
            assert_eq!([amber(0, false), amber(3, false)], [0, 0]);
            assert!(amber(3, true) > size && amber(12, true) > size);
            assert_eq!(draw(size, 3, false, true).len(), size * size);
            // The number is there: dark on the light disc.
            assert!(draw(size, 3, false, false).iter().filter(|p| **p == 0xff1c1c1e).count() > 3);
        }
    }
}
