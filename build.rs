//! 윈도우 실행 파일에 아이콘(`data/lmp.ico`)과 버전 정보를 넣는다 (D69). 다른 OS에서는 아무것도 하지 않는다.
//!
//! 창 아이콘도 여기서 나온다: GTK는 윈도우에서 실행 파일의 첫 아이콘을 창 아이콘으로 쓴다.
//! `data/lmp.ico`는 `data/lmp.svg`에서 만든 것이다 (docs/DEV.md "윈도우").

use std::path::Path;
use std::process::Command;
use std::{env, fs};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=data/lmp.ico");
    let var = |k: &str| env::var(k).unwrap_or_default();
    if var("CARGO_CFG_TARGET_OS") != "windows" {
        return;
    }
    let (out, version) = (var("OUT_DIR"), var("CARGO_PKG_VERSION"));
    let numbers = ["MAJOR", "MINOR", "PATCH"].map(|k| var(&format!("CARGO_PKG_VERSION_{k}")));
    let numbers = numbers.join(",") + ",0";
    let icon = Path::new(&var("CARGO_MANIFEST_DIR")).join("data/lmp.ico");
    let icon = icon.to_string_lossy().replace('\\', "/");
    let rc = format!(
        r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904b0"
    BEGIN
      VALUE "FileDescription", "Let Me Prompt"
      VALUE "ProductName", "Let Me Prompt"
      VALUE "OriginalFilename", "lmp.exe"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
    );
    let (src, obj) = (format!("{out}/lmp.rc"), format!("{out}/lmp-rc.o"));
    fs::write(&src, rc).expect("OUT_DIR에 쓰지 못함");
    // MSYS2에서는 windres, 리눅스에서 교차 빌드할 때는 접두사가 붙은 것.
    let made = ["x86_64-w64-mingw32-windres", "windres"]
        .iter()
        .any(|tool| {
            let mut c = Command::new(tool);
            c.args(["--codepage=65001", "-O", "coff", "-i", &src, "-o", &obj]);
            c.status().is_ok_and(|s| s.success())
        });
    if made {
        println!("cargo:rustc-link-arg-bins={obj}");
    } else {
        println!("cargo:warning=windres를 실행하지 못해 아이콘 없이 빌드합니다");
    }
}
