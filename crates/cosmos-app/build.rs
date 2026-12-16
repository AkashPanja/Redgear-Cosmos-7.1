//! Embeds the app icon (and version info) into cosmos.exe on Windows, so Explorer, the desktop
//! shortcut, the taskbar, the title bar and the tray all use the same multi-size icon.
//!
//! Resource 1 = icons/cosmos.ico (app), resource 2 = icons/cosmos-off.ico (tray, sound off).
//! Needs `windres` (MinGW binutils; set WINDRES to override). Without it the build still
//! works: the app then falls back to the PNG copies of the icon compiled into the binary.

use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo::rustc-check-cfg=cfg(cosmos_icon_res)");
    println!("cargo::rerun-if-changed=icons");
    println!("cargo::rerun-if-env-changed=WINDRES");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("icons");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let path = |name: &str| dir.join(name).to_string_lossy().replace('\\', "/");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let nums: Vec<u32> = version.split('.').map(|p| p.parse().unwrap_or(0)).chain([0, 0, 0, 0]).take(4).collect();
    let v = format!("{},{},{},{}", nums[0], nums[1], nums[2], nums[3]);
    let rc = format!(
        r#"1 ICON "{on}"
2 ICON "{off}"
1 VERSIONINFO
FILEVERSION {v}
PRODUCTVERSION {v}
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Cosmos 7.1 contributors"
      VALUE "FileDescription", "Cosmos 7.1"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "cosmos"
      VALUE "OriginalFilename", "cosmos.exe"
      VALUE "ProductName", "Cosmos 7.1"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#,
        on = path("cosmos.ico"),
        off = path("cosmos-off.ico"),
    );
    let rc_path = out.join("cosmos.rc");
    std::fs::write(&rc_path, rc).unwrap();
    let obj = out.join("cosmos-res.o");
    let windres = std::env::var("WINDRES").unwrap_or_else(|_| "windres".into());
    let ok = Command::new(&windres)
        .arg("--input")
        .arg(&rc_path)
        .args(["--input-format=rc", "--output-format=coff", "--output"])
        .arg(&obj)
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if ok {
        println!("cargo::rustc-link-arg-bins={}", obj.display());
        println!("cargo::rustc-cfg=cosmos_icon_res");
    } else {
        println!("cargo::warning=windres not found or failed: cosmos.exe will have no embedded icon (PNG fallback is used at run time)");
    }
}
