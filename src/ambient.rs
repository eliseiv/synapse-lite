//! Screen sampling for the Ambient effect: GDI shrinks the primary screen into
//! a small DIB. COLORONCOLOR (point sampling) is cheap but picks single
//! pixels, so we grab 4x the wanted size and box-average down, which keeps
//! small bright spots from flickering in and out.
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crate::devices::Rgb;
use crate::effects::Grid;
use windows_sys::Win32::Graphics::Gdi::*;

/// Grab rate; screen colour changes faster than this read as flicker anyway.
pub const RATE_HZ: u32 = 15;
const OVERSAMPLE: usize = 4;

pub struct Sampler {
    screen: HDC,
    mem: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    /// Output grid size, and the size of the DIB grabbed (OVERSAMPLE times larger).
    width: usize,
    height: usize,
}

// The GDI handles are used from one thread at a time only.
unsafe impl Send for Sampler {}

impl Sampler {
    /// `width` x `height` is the grid returned by `grab`, e.g. 16 x 9.
    pub fn new(width: usize, height: usize) -> Option<Self> {
        let (dw, dh) = (width * OVERSAMPLE, height * OVERSAMPLE);
        unsafe {
            let screen = GetDC(std::ptr::null_mut());
            if screen.is_null() {
                return None;
            }
            let mem = CreateCompatibleDC(screen);
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: dw as i32,
                biHeight: -(dh as i32), // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(mem, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(mem);
                ReleaseDC(std::ptr::null_mut(), screen);
                return None;
            }
            let old = SelectObject(mem, bitmap);
            SetStretchBltMode(mem, COLORONCOLOR);
            Some(Sampler { screen, mem, bitmap, old, bits: bits as *const u8, width, height })
        }
    }

    /// One picture of the primary screen.
    pub fn grab(&mut self) -> Option<Grid> {
        let (dw, dh) = (self.width * OVERSAMPLE, self.height * OVERSAMPLE);
        let ok = unsafe {
            let (sw, sh) = (GetDeviceCaps(self.screen, HORZRES as i32), GetDeviceCaps(self.screen, VERTRES as i32));
            StretchBlt(self.mem, 0, 0, dw as i32, dh as i32, self.screen, 0, 0, sw, sh, SRCCOPY) != 0
        };
        if !ok {
            return None; // e.g. the secure desktop (UAC, lock screen)
        }
        let raw = unsafe { std::slice::from_raw_parts(self.bits, dw * dh * 4) };
        Some(downsample(raw, dw, self.width, self.height))
    }
}

/// Box-averages a BGRA image `dw` pixels wide into `width` x `height`.
fn downsample(bgra: &[u8], dw: usize, width: usize, height: usize) -> Grid {
    let f = dw / width;
    let mut pixels = Vec::with_capacity(width * height);
    for gy in 0..height {
        for gx in 0..width {
            let mut s = [0u32; 3];
            for y in gy * f..(gy + 1) * f {
                for x in gx * f..(gx + 1) * f {
                    let p = &bgra[(y * dw + x) * 4..];
                    s[0] += p[2] as u32;
                    s[1] += p[1] as u32;
                    s[2] += p[0] as u32;
                }
            }
            let n = (f * f) as u32;
            pixels.push(Rgb((s[0] / n) as u8, (s[1] / n) as u8, (s[2] / n) as u8));
        }
    }
    Grid { width, height, pixels }
}

impl Drop for Sampler {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.mem, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.mem);
            ReleaseDC(std::ptr::null_mut(), self.screen);
        }
    }
}

/// Grabs at RATE_HZ until `stop` is set, handing each grid to `f`. Runs on
/// the caller's thread; failed grabs are skipped.
pub fn run(width: usize, height: usize, stop: Arc<AtomicBool>, mut f: impl FnMut(Grid)) {
    let Some(mut s) = Sampler::new(width, height) else { return };
    let period = Duration::from_secs(1) / RATE_HZ;
    while !stop.load(Ordering::Relaxed) {
        let t = Instant::now();
        if let Some(g) = s.grab() {
            f(g);
        }
        std::thread::sleep(period.saturating_sub(t.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsample_averages_blocks() {
        // 4x2 BGRA image to 2x1: left block red and black, right block blue.
        let px = |r: u8, g: u8, b: u8| [b, g, r, 0];
        let row = [px(200, 0, 0), px(0, 0, 0), px(0, 0, 100), px(0, 0, 100)];
        let img: Vec<u8> = [row, row].iter().flatten().flatten().copied().collect();
        let g = downsample(&img, 4, 2, 1);
        assert_eq!(g.pixels, vec![Rgb(100, 0, 0), Rgb(0, 0, 100)]);
    }
}
