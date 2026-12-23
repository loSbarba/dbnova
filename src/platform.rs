//! Opening a folder, a file or a web address with the system's own program:
//! Explorer / the default browser on Windows, `open` on macOS, `xdg-open` on Linux.

use std::process::Command;

pub fn open(target: &str) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut cmd = {
        use std::os::windows::process::CommandExt;
        let mut c = if target.starts_with("http://") || target.starts_with("https://") {
            // the default browser, without a console window
            let mut c = Command::new("rundll32");
            c.args(["url.dll,FileProtocolHandler", target]);
            c
        } else {
            let mut c = Command::new("explorer");
            c.arg(target);
            c
        };
        c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        c
    };
    #[cfg(target_os = "macos")]
    let mut cmd = {
        let mut c = Command::new("open");
        c.arg(target);
        c
    };
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let mut cmd = {
        let mut c = Command::new("xdg-open");
        c.arg(target);
        c
    };
    cmd.spawn().map(|_| ()).map_err(|e| {
        crate::applog::write(&format!("Impossibile aprire {target}: {e}"));
        tf!("Impossibile aprire {indirizzo}: {errore}", indirizzo = target, errore = e)
    })
}

/// Two paths name the same file (after resolving `..`, links and, on Windows, letter case).
pub fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}
