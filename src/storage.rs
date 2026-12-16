//! 보관 데이터 관리: 마지막 창 크기(WIN-9), 기록·이미지 용량과 모두 지우기(SET-4). GTK 없음.

use std::fs;
use std::io;
use std::path::Path;

/// 마지막 창 크기 파일 이름 (`$XDG_STATE_HOME/lmp/` 아래).
pub const WINDOW_SIZE_FILE: &str = "window-size";

/// `"640x360\n"` 형식. 못 읽거나 범위 밖이면 `None`.
pub fn read_window_size(path: &Path) -> Option<(i32, i32)> {
    let s = fs::read_to_string(path).ok()?;
    let (w, h) = s.trim().split_once('x')?;
    let (w, h): (i32, i32) = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    let ok_w = (crate::config::WIDTH_MIN..=crate::config::WIDTH_MAX).contains(&w);
    let ok_h = (crate::config::HEIGHT_MIN..=crate::config::HEIGHT_MAX).contains(&h);
    (ok_w && ok_h).then_some((w, h))
}

pub fn write_window_size(path: &Path, w: i32, h: i32) -> io::Result<()> {
    if let Some(d) = path.parent() {
        fs::create_dir_all(d)?;
    }
    let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
    fs::write(&tmp, format!("{w}x{h}\n"))?;
    fs::rename(&tmp, path)
}

/// 설정 창 보관 페이지에 보여줄 양.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Usage {
    pub entries: usize,
    pub images: usize,
    pub image_bytes: u64,
}

pub fn usage(history_dir: Option<&Path>, image_dir: Option<&Path>) -> Usage {
    let mut u = Usage::default();
    if let Some(d) = history_dir
        && let Ok(rd) = fs::read_dir(d)
    {
        u.entries = rd
            .filter_map(|e| e.ok())
            .filter(|e| {
                let n = e.file_name();
                let n = n.to_string_lossy();
                !n.starts_with('.') && n.ends_with(".entry")
            })
            .count();
    }
    if let Some(d) = image_dir
        && let Ok(rd) = fs::read_dir(d)
    {
        for e in rd.filter_map(|e| e.ok()) {
            if let Ok(m) = e.metadata()
                && m.is_file()
            {
                u.images += 1;
                u.image_bytes += m.len();
            }
        }
    }
    u
}

/// `3.1MB`, `120KB`, `0B`.
pub fn human_bytes(n: u64) -> String {
    const K: f64 = 1024.0;
    let f = n as f64;
    if f >= K * K * K {
        format!("{:.1}GB", f / (K * K * K))
    } else if f >= K * K {
        format!("{:.1}MB", f / (K * K))
    } else if f >= K {
        format!("{:.0}KB", f / K)
    } else {
        format!("{n}B")
    }
}

/// 기록과 이미지 모두 지우기 (HIST-7, SET-4). 기록 폴더 안의 파일을 모두 지우고(고정 항목 포함),
/// 이미지 폴더는 통째로 지운다. 폴더가 없으면 아무것도 하지 않는다.
pub fn clear_all(history_dir: Option<&Path>, image_dir: Option<&Path>) -> io::Result<()> {
    let mut first_err = None;
    if let Some(d) = history_dir {
        match fs::read_dir(d) {
            Ok(rd) => {
                for e in rd.filter_map(|e| e.ok()) {
                    let p = e.path();
                    let r = if e.file_type().is_ok_and(|t| t.is_dir()) {
                        fs::remove_dir_all(&p)
                    } else {
                        fs::remove_file(&p)
                    };
                    if let Err(e) = r {
                        first_err.get_or_insert(e);
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    if let Some(d) = image_dir {
        match fs::remove_dir_all(d) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => {
                first_err.get_or_insert(e);
            }
        }
    }
    match first_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("lmp-storage-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn window_size_roundtrip() {
        let d = tmp("size");
        let p = d.join("state").join(WINDOW_SIZE_FILE);
        assert_eq!(read_window_size(&p), None);
        write_window_size(&p, 700, 400).unwrap();
        assert_eq!(read_window_size(&p), Some((700, 400)));
        fs::write(&p, "5x5\n").unwrap();
        assert_eq!(read_window_size(&p), None);
        fs::write(&p, "garbage").unwrap();
        assert_eq!(read_window_size(&p), None);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn usage_and_clear() {
        let d = tmp("clear");
        let h = d.join("history");
        let i = d.join("images");
        fs::create_dir_all(&h).unwrap();
        fs::create_dir_all(&i).unwrap();
        fs::write(h.join("a.entry"), "x").unwrap();
        fs::write(h.join("b.entry"), "x").unwrap();
        fs::write(h.join(".c.tmp"), "x").unwrap();
        fs::write(i.join("1.png"), vec![0u8; 2048]).unwrap();
        let u = usage(Some(&h), Some(&i));
        assert_eq!(
            u,
            Usage {
                entries: 2,
                images: 1,
                image_bytes: 2048
            }
        );
        clear_all(Some(&h), Some(&i)).unwrap();
        assert_eq!(fs::read_dir(&h).unwrap().count(), 0);
        assert!(!i.exists());
        assert_eq!(usage(Some(&h), Some(&i)), Usage::default());
        // 없는 폴더도 오류 아님.
        clear_all(Some(&d.join("none")), Some(&d.join("none2"))).unwrap();
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn bytes_text() {
        assert_eq!(human_bytes(0), "0B");
        assert_eq!(human_bytes(2048), "2KB");
        assert_eq!(human_bytes(3_250_000), "3.1MB");
    }
}
