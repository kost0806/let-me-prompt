//! 이미지 디코딩 (IMG-5). 메인 스레드 밖(`gio::spawn_blocking`)에서 부른다.
//!
//! - PNG·JPEG·GIF(첫 프레임)는 gdk-pixbuf 로더로 읽는다 (Ubuntu 24.04: PNG·JPEG는 내장, GIF는 로더 파일).
//!   JPEG는 줄인 크기로 바로 디코딩한다 (`from_file_at_scale`). EXIF 방향을 적용한다.
//! - WebP는 gdk-pixbuf 로더(`webp-pixbuf-loader` 꾸러미)가 있으면 그것을, 없으면 GTK가 이미 끌어오는
//!   `libwebp.so.7`을 `dlopen`으로 직접 부른다 (빌드 의존성 없음). 움직이는 WebP는 로더가 없으면 읽지 못한다.
//! - 결과 텍스처는 썸네일에 필요한 크기(화면 배율 × 최대 높이)로 줄인 것이다.

use std::ffi::{c_int, c_void};
use std::path::Path;

use gtk::gdk;
use gtk::gdk_pixbuf::{Colorspace, InterpType, Pixbuf};
use gtk::glib;

use crate::images::{self, Format};

pub struct Decoded {
    pub texture: gdk::Texture,
    /// 원본 크기 (EXIF 방향 적용 뒤).
    pub width: u32,
    pub height: u32,
    pub format: Format,
}

/// `path`를 읽어 `max_w × max_h` 안에 드는 텍스처로 만든다 (비율 유지, 키우지 않음).
pub fn decode(path: &Path, max_w: u32, max_h: u32) -> Result<Decoded, String> {
    std::fs::metadata(path).map_err(|e| e.to_string())?;
    let format = images::sniff_file(path).ok_or("이미지 형식이 아님")?;
    let pixbuf_info = Pixbuf::file_info(path);
    let (pb, w, h) = match (pixbuf_info, format) {
        (Some((_, w, h)), _) if w > 0 && h > 0 => {
            let (w, h) = (w as u32, h as u32);
            let (tw, th) = images::thumb_size(w, h, max_w, max_h);
            let pb = if (tw, th) == (w, h) {
                Pixbuf::from_file(path)
            } else {
                Pixbuf::from_file_at_scale(path, tw as i32, th as i32, true)
            }
            .map_err(|e| e.to_string())?;
            (pb, w, h)
        }
        (_, Format::Webp) => webp(path, max_w, max_h)?,
        _ => return Err("gdk-pixbuf 로더가 읽지 못함".into()),
    };
    // EXIF 방향 (JPEG): 돌린 뒤 가로세로가 바뀌었으면 원본 크기도 바꾼다.
    let turned = pb
        .apply_embedded_orientation()
        .unwrap_or_else(|| pb.clone());
    let swapped = (turned.width() > turned.height()) != (pb.width() > pb.height());
    let (w, h) = if swapped { (h, w) } else { (w, h) };
    Ok(Decoded {
        texture: gdk::Texture::for_pixbuf(&turned),
        width: w,
        height: h,
        format,
    })
}

/// 가로×세로만 (머리만 읽는다). 저장 안내(IMG-6)용.
pub fn dimensions(path: &Path) -> Option<(u32, u32)> {
    if let Some((_, w, h)) = Pixbuf::file_info(path)
        && w > 0
        && h > 0
    {
        return Some((w as u32, h as u32));
    }
    if images::sniff_file(path)? != Format::Webp {
        return None;
    }
    let lib = webp_lib()?;
    let data = std::fs::read(path).ok()?;
    let (mut w, mut h): (c_int, c_int) = (0, 0);
    // SAFETY: data는 살아 있는 슬라이스, w·h는 지역 변수.
    let ok = unsafe { (lib.get_info)(data.as_ptr(), data.len(), &mut w, &mut h) };
    (ok != 0 && w > 0 && h > 0).then_some((w as u32, h as u32))
}

type WebPGetInfo = unsafe extern "C" fn(*const u8, usize, *mut c_int, *mut c_int) -> c_int;
type WebPDecodeRgba = unsafe extern "C" fn(*const u8, usize, *mut c_int, *mut c_int) -> *mut u8;
type WebPFree = unsafe extern "C" fn(*mut c_void);

struct WebpLib {
    get_info: WebPGetInfo,
    decode_rgba: WebPDecodeRgba,
    free: WebPFree,
}

fn webp_lib() -> Option<&'static WebpLib> {
    static LIB: std::sync::OnceLock<Option<WebpLib>> = std::sync::OnceLock::new();
    LIB.get_or_init(|| {
        // SAFETY: 이름이 맞는 심볼만 찾아 libwebp 문서의 함수 형식으로 바꾼다. 라이브러리는 내려놓지 않는다.
        unsafe {
            let mut h = std::ptr::null_mut();
            for name in [c"libwebp.so.7", c"libwebp.so"] {
                h = libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
                if !h.is_null() {
                    break;
                }
            }
            if h.is_null() {
                return None;
            }
            let sym = |n: &std::ffi::CStr| {
                let p = libc::dlsym(h, n.as_ptr());
                (!p.is_null()).then_some(p)
            };
            Some(WebpLib {
                get_info: std::mem::transmute::<*mut c_void, WebPGetInfo>(sym(c"WebPGetInfo")?),
                decode_rgba: std::mem::transmute::<*mut c_void, WebPDecodeRgba>(sym(
                    c"WebPDecodeRGBA",
                )?),
                free: std::mem::transmute::<*mut c_void, WebPFree>(sym(c"WebPFree")?),
            })
        }
    })
    .as_ref()
}

/// libwebp로 직접 디코딩 (gdk-pixbuf WebP 로더가 없을 때).
fn webp(path: &Path, max_w: u32, max_h: u32) -> Result<(Pixbuf, u32, u32), String> {
    let lib = webp_lib().ok_or("libwebp를 찾지 못함")?;
    let data = std::fs::read(path).map_err(|e| e.to_string())?;
    let (mut w, mut h): (c_int, c_int) = (0, 0);
    // SAFETY: data는 살아 있는 슬라이스, w·h는 지역 변수.
    let ok = unsafe { (lib.get_info)(data.as_ptr(), data.len(), &mut w, &mut h) };
    if ok == 0 || w <= 0 || h <= 0 {
        return Err("WebP 머리를 읽지 못함".into());
    }
    // SAFETY: 같은 버퍼. 돌려받은 메모리는 복사한 뒤 WebPFree로 돌려준다.
    let px = unsafe { (lib.decode_rgba)(data.as_ptr(), data.len(), &mut w, &mut h) };
    if px.is_null() {
        return Err("WebP를 디코딩하지 못함 (움직이는 WebP일 수 있음)".into());
    }
    let len = w as usize * h as usize * 4;
    let rgba = unsafe {
        let v = std::slice::from_raw_parts(px, len).to_vec();
        (lib.free)(px.cast());
        v
    };
    let full = Pixbuf::from_bytes(
        &glib::Bytes::from_owned(rgba),
        Colorspace::Rgb,
        true,
        8,
        w,
        h,
        w * 4,
    );
    let (w, h) = (w as u32, h as u32);
    let (tw, th) = images::thumb_size(w, h, max_w, max_h);
    let pb = if (tw, th) == (w, h) {
        full
    } else {
        full.scale_simple(tw as i32, th as i32, InterpType::Bilinear)
            .ok_or("WebP 줄이기 실패")?
    };
    Ok((pb, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::prelude::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("lmp-decode-{}-{name}", std::process::id()))
    }

    fn write_png(path: &Path, w: i32, h: i32) {
        let pb = Pixbuf::new(Colorspace::Rgb, true, 8, w, h).unwrap();
        pb.fill(0x3584e4ff);
        pb.savev(path, "png", &[]).unwrap();
    }

    #[test]
    fn png_scaled_to_thumbnail() {
        let p = tmp("a.png");
        write_png(&p, 1280, 720);
        let d = decode(&p, 4096, 216).unwrap();
        assert_eq!((d.width, d.height, d.format), (1280, 720, Format::Png));
        assert_eq!((d.texture.width(), d.texture.height()), (384, 216));
        // 작은 이미지는 그대로.
        write_png(&p, 40, 30);
        let d = decode(&p, 4096, 216).unwrap();
        assert_eq!((d.texture.width(), d.texture.height()), (40, 30));
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn jpeg_and_gif() {
        let p = tmp("b.jpg");
        let pb = Pixbuf::new(Colorspace::Rgb, false, 8, 800, 400).unwrap();
        pb.fill(0x808080ff);
        pb.savev(&p, "jpeg", &[("quality", "80")]).unwrap();
        let d = decode(&p, 4096, 216).unwrap();
        assert_eq!((d.width, d.height, d.format), (800, 400, Format::Jpeg));
        assert_eq!(d.texture.height(), 216);
        std::fs::remove_file(&p).unwrap();
        // 1×1 GIF (첫 프레임).
        let g = tmp("c.gif");
        std::fs::write(
            &g,
            b"GIF89a\x01\x00\x01\x00\x80\x00\x00\xff\x00\x00\x00\x00\x00!\xf9\x04\x00\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x02D\x01\x00;",
        )
        .unwrap();
        let d = decode(&g, 4096, 216).unwrap();
        assert_eq!((d.width, d.height, d.format), (1, 1, Format::Gif));
        std::fs::remove_file(&g).unwrap();
    }

    /// 3×2 무손실 WebP (PIL로 만든 바이트).
    const WEBP_3X2: [u8; 38] = [
        0x52, 0x49, 0x46, 0x46, 0x1e, 0x00, 0x00, 0x00, 0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38,
        0x4c, 0x11, 0x00, 0x00, 0x00, 0x2f, 0x02, 0x40, 0x00, 0x00, 0x07, 0x50, 0xc2, 0xd6, 0x94,
        0xbc, 0xff, 0x81, 0x88, 0xe8, 0x7f, 0x00, 0x00,
    ];

    #[test]
    fn webp_via_libwebp_or_loader() {
        let p = tmp("d.webp");
        std::fs::write(&p, WEBP_3X2).unwrap();
        match decode(&p, 4096, 216) {
            Ok(d) => {
                assert_eq!((d.width, d.height, d.format), (3, 2, Format::Webp));
                assert_eq!(dimensions(&p), Some((3, 2)));
            }
            Err(e) => panic!("WebP: {e} (libwebp {})", webp_lib().is_some()),
        }
        std::fs::remove_file(&p).unwrap();
    }

    /// gdk-pixbuf WebP 로더가 있든 없든, libwebp를 직접 불러와(dlopen) 머리 읽기·디코딩·해제까지 한다.
    #[test]
    fn libwebp_loaded_directly() {
        assert!(
            webp_lib().is_some(),
            "libwebp.so.7(또는 libwebp.so)을 불러오지 못함"
        );
        let p = tmp("direct.webp");
        std::fs::write(&p, WEBP_3X2).unwrap();
        let (pb, w, h) = webp(&p, 4096, 216).unwrap();
        assert_eq!((w, h, pb.width(), pb.height()), (3, 2, 3, 2));
        let (pb, _, _) = webp(&p, 2, 2).unwrap();
        assert_eq!(
            (pb.width() as u32, pb.height() as u32),
            images::thumb_size(3, 2, 2, 2)
        );
        std::fs::remove_file(&p).unwrap();
    }

    #[test]
    fn not_an_image() {
        let p = tmp("e.png");
        std::fs::write(&p, b"hello").unwrap();
        assert!(decode(&p, 4096, 216).is_err());
        std::fs::remove_file(&p).unwrap();
        assert!(decode(&tmp("없음.png"), 4096, 216).is_err());
    }
}
