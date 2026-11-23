//! Draws the app icon (own design: a rounded indigo square with a white database cylinder),
//! writes it as PNG and ICO, and on Windows embeds it with version information in the program.

use image::codecs::ico::{IcoEncoder, IcoFrame};
use image::{ExtendedColorType, Rgba, RgbaImage, imageops};
use std::path::{Path, PathBuf};

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Colour of the icon at (x, y) in 0..1, or None when outside.
fn pixel(x: f32, y: f32) -> Option<[f32; 4]> {
    // rounded square
    let r = 0.22;
    let (cx, cy) = (x.clamp(r, 1.0 - r), y.clamp(r, 1.0 - r));
    if ((x - cx).powi(2) + (y - cy).powi(2)).sqrt() > r || !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
        return None;
    }
    let bg = mix([79.0, 70.0, 229.0], [139.0, 92.0, 246.0], (x + y) / 2.0);
    // database cylinder
    let (mx, rx, ry, top, bottom) = (0.5, 0.27, 0.085, 0.30, 0.70);
    let dx = (x - mx) / rx;
    let in_x = dx.abs() <= 1.0;
    let curve = if in_x { ry * (1.0 - dx * dx).sqrt() } else { 0.0 };
    let in_top_ellipse = in_x && (y - top).abs() <= curve;
    let in_body = in_x && y >= top && y <= bottom + curve;
    if in_top_ellipse {
        let lav = [224.0, 231.0, 255.0];
        return Some([lav[0], lav[1], lav[2], 255.0]);
    }
    if in_body {
        // two bands following the cylinder's curve
        for band in [0.435, 0.57] {
            let by = band + curve;
            if (y - by).abs() < 0.018 {
                let c = mix(bg, [255.0, 255.0, 255.0], 0.15);
                return Some([c[0], c[1], c[2], 255.0]);
            }
        }
        return Some([255.0, 255.0, 255.0, 255.0]);
    }
    // small green "connected" dot
    let (gx, gy, gr) = (0.77, 0.77, 0.09);
    let d = ((x - gx).powi(2) + (y - gy).powi(2)).sqrt();
    if d < gr {
        return Some([34.0, 197.0, 94.0, 255.0]);
    }
    if d < gr + 0.03 {
        return Some([255.0, 255.0, 255.0, 255.0]);
    }
    Some([bg[0], bg[1], bg[2], 255.0])
}

fn draw(size: u32) -> RgbaImage {
    let ss = 4;
    let big = size * ss;
    let mut img = RgbaImage::new(big, big);
    for py in 0..big {
        for px in 0..big {
            let (x, y) = ((px as f32 + 0.5) / big as f32, (py as f32 + 0.5) / big as f32);
            if let Some(c) = pixel(x, y) {
                img.put_pixel(px, py, Rgba([c[0] as u8, c[1] as u8, c[2] as u8, c[3] as u8]));
            }
        }
    }
    imageops::resize(&img, size, size, imageops::FilterType::Triangle)
}

/// The resource compiler: WINDRES if set, else next to the C compiler the build uses
/// (build-installer.ps1 sets CC_x86_64_pc_windows_gnu), else `windres` on the PATH.
fn find_windres() -> PathBuf {
    if let Ok(p) = std::env::var("WINDRES") {
        return PathBuf::from(p);
    }
    if let Ok(cc) = std::env::var("CC_x86_64_pc_windows_gnu") {
        let p = Path::new(&cc).with_file_name("windres.exe");
        if p.exists() {
            return p;
        }
    }
    PathBuf::from("windres")
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=WINDRES");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    // the target being built (not the computer building it)
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    // window icon, every system (main.rs includes it)
    draw(256).save(out.join("icon.png")).expect("icon png");
    let inst = manifest.join("installer");
    let _ = std::fs::create_dir_all(&inst);
    // macOS (.icns is made from it by build-macos.sh, up to 1024 px) and Linux packages
    if target_os != "windows" && !inst.join("app.png").exists() {
        let _ = draw(1024).save(inst.join("app.png"));
    }
    if target_os != "windows" {
        return;
    }

    // Windows only: .ico for the program and the installer, then version info
    let frames: Vec<IcoFrame> = [256u32, 64, 48, 32, 24, 16]
        .iter()
        .map(|&s| {
            let img = draw(s);
            IcoFrame::as_png(img.as_raw(), s, s, ExtendedColorType::Rgba8).expect("ico frame")
        })
        .collect();
    let ico_path = out.join("app.ico");
    IcoEncoder::new(std::fs::File::create(&ico_path).unwrap()).encode_images(&frames).expect("ico");
    let _ = std::fs::copy(&ico_path, inst.join("app.ico"));
    if target_env != "gnu" {
        // the MSVC toolchain would need its own resource step; the program builds anyway
        return;
    }
    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let nums: Vec<&str> = version.split('.').collect();
    let v = |i: usize| nums.get(i).copied().unwrap_or("0");
    let rc = format!(
        r#"1 ICON "app.ico"
1 VERSIONINFO
FILEVERSION {a},{b},{c},0
PRODUCTVERSION {a},{b},{c},0
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "041004B0"
    BEGIN
      VALUE "FileDescription", "Dbnova - client per database"
      VALUE "ProductName", "Dbnova"
      VALUE "FileVersion", "{version}"
      VALUE "ProductVersion", "{version}"
      VALUE "OriginalFilename", "dbnova.exe"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0410, 1200
  END
END
"#,
        a = v(0),
        b = v(1),
        c = v(2)
    );
    std::fs::write(out.join("app.rc"), rc).unwrap();
    let obj = out.join("app_res.o");
    let status = std::process::Command::new(find_windres()).current_dir(&out).args(["-i", "app.rc", "-O", "coff", "-o"]).arg(&obj).status().ok();
    match status {
        Some(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", obj.display()),
        _ => println!("cargo:warning=icon not embedded (windres not found); the program still builds"),
    }
}
