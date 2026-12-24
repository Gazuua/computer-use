//! 창 하나만 찍는다. 화면 전체를 찍지 않으므로 다른 창은 담기지 않는다.
use crate::win::{Hwnd, h, rect};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};

pub struct Shot { pub png: Vec<u8>, pub w: u32, pub h: u32, pub scale: f64 }

fn grab(w: Hwnd) -> Result<(Vec<u8>, usize, usize), String> {
    let r = rect(w);
    let (cw, ch) = (r.right - r.left, r.bottom - r.top);
    if cw < 2 || ch < 2 { return Err("창이 최소화됐거나 너무 작음".into()); }
    if crate::win::hung(w) { return Err("앱이 응답하지 않아 찍을 수 없음".into()); }
    unsafe {
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cw, biHeight: -ch, biPlanes: 1, biBitCount: 32, ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let out = match bmp {
            Ok(b) => {
                let old = SelectObject(dc, b.into());
                // 2 = PW_RENDERFULLCONTENT. 크롬처럼 GPU로 그리는 창도 찍힌다
                let ok = PrintWindow(h(w), dc, PRINT_WINDOW_FLAGS(2)).as_bool();
                let _ = GdiFlush();
                let v = std::slice::from_raw_parts(bits as *const u8, (cw * ch * 4) as usize).to_vec();
                SelectObject(dc, old);
                let _ = DeleteObject(b.into());
                if ok { Ok(v) } else { Err("이 창은 찍을 수 없음".to_string()) }
            }
            Err(e) => Err(e.message().to_string()),
        };
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
        out.map(|v| (v, cw as usize, ch as usize))
    }
}

/// 창을 찍어 글을 읽을 수 있게.
pub fn picture(w: Hwnd) -> Result<crate::eye::Pic, String> { grab(w).map(|(px, cw, ch)| crate::eye::Pic::window(&px, cw, ch, crate::win::zoom(w))) }

/// 화면에서 이 자리에 보이는 그대로 (BGRA). 창 위에 뜬 목록까지 담긴다. 사용자가 폰에서 직접 볼 때만 쓴다.
pub fn screen(r: RECT) -> Result<Vec<u8>, String> {
    let (w, h) = (r.right - r.left, r.bottom - r.top);
    unsafe {
        let from = GetDC(None);
        let dc = CreateCompatibleDC(Some(from));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let out = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).map_err(|e| e.message().to_string()).and_then(|b| {
            let old = SelectObject(dc, b.into());
            let ok = BitBlt(dc, 0, 0, w, h, Some(from), r.left, r.top, SRCCOPY);
            let _ = GdiFlush();
            let v = std::slice::from_raw_parts(bits as *const u8, (w * h * 4) as usize).to_vec();
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
            ok.map(|_| v).map_err(|_| "화면을 찍을 수 없음".to_string())
        });
        let _ = DeleteDC(dc);
        ReleaseDC(None, from);
        out
    }
}

/// BGRA -> RGB. 줄일 때는 겹치는 칸의 평균을 쓴다.
pub fn shrink(src: &[u8], w: usize, h: usize, nw: usize, nh: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(nw * nh * 3);
    for y in 0..nh {
        let (y0, y1) = (y * h / nh, ((y + 1) * h / nh).max(y * h / nh + 1));
        for x in 0..nw {
            let (x0, x1) = (x * w / nw, ((x + 1) * w / nw).max(x * w / nw + 1));
            let mut s = [0u32; 3];
            for yy in y0..y1 {
                for px in src[(yy * w + x0) * 4..(yy * w + x1) * 4].as_chunks::<4>().0 {
                    s[0] += px[2] as u32; s[1] += px[1] as u32; s[2] += px[0] as u32;
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            out.extend(s.map(|c| (c / n) as u8));
        }
    }
    out
}

pub fn take(w: Hwnd, max: u32) -> Result<Shot, String> {
    let (px, cw, ch) = grab(w)?;
    let scale = (max as f64 / cw.max(ch) as f64).min(1.0);
    let (nw, nh) = (((cw as f64 * scale) as usize).max(1), ((ch as f64 * scale) as usize).max(1));
    let rgb = shrink(&px, cw, ch, nw, nh);
    let mut png = vec![];
    let mut e = png::Encoder::new(&mut png, nw as u32, nh as u32);
    e.set_color(png::ColorType::Rgb);
    e.set_compression(png::Compression::Fast);
    e.write_header().and_then(|mut wr| wr.write_image_data(&rgb)).map_err(|e| e.to_string())?;
    Ok(Shot { png, w: nw as u32, h: nh as u32, scale })
}

#[cfg(test)]
mod tests {
    #[test]
    fn shrink_averages_and_swaps_channels() {
        let src = [0, 0, 100, 255, 0, 0, 200, 255]; // BGRA 두 칸, 빨강 100과 200
        assert_eq!(super::shrink(&src, 2, 1, 1, 1), [150, 0, 0]);
        assert_eq!(super::shrink(&src, 2, 1, 2, 1), [100, 0, 0, 200, 0, 0]);
    }
}
