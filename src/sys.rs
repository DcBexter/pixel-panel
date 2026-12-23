//! What each system does in its own way: file types, wallpaper, screenshots, printing.
use image::RgbaImage;
use std::path::{Path, PathBuf};

pub const NAME: &str = "Pixel Panel";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum WallpaperMode {
    Center,
    Tile,
    Stretch,
    Fit,
    Fill,
    Previous,
}

/// The endings the program offers itself for.
pub fn file_types() -> Vec<String> {
    crate::img::endings()
}

pub use os::*;

/// The picture last set, kept as a file because the system reads it again at each start.
pub fn set_wallpaper(img: &RgbaImage, how: WallpaperMode) -> Result<(), String> {
    // with portable settings the folder also holds files of the person
    const OWN: &str = "pixel-panel-wallpaper-";
    let dir = crate::conf::settings_dir();
    let before = dir.join("wallpaper-before.txt");
    // the name has to be new each time, or the system keeps showing the one before
    let file = dir.join(format!("{OWN}{}.jpg", chrono::Utc::now().timestamp()));
    if how == WallpaperMode::Previous {
        let old = std::fs::read_to_string(&before).map_err(|e| e.to_string())?;
        return apply_wallpaper(Path::new(old.trim()), WallpaperMode::Fill);
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let now = current_wallpaper().filter(|p| p.parent() != Some(&dir));
    if let Some(p) = now {
        std::fs::write(&before, p.display().to_string()).map_err(|e| e.to_string())?;
    }
    let opt = crate::img::SaveOptions { quality: 95, ..Default::default() };
    crate::img::save(&[(std::sync::Arc::new(img.clone()), 0)], &file, &opt, None)?;
    apply_wallpaper(&file, how)?;
    for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
        if e.path() != file && e.file_name().to_string_lossy().starts_with(OWN) {
            let _ = std::fs::remove_file(e.path());
        }
    }
    Ok(())
}

/// Prints with what the system has for it.
pub fn print(img: &RgbaImage) -> Result<(), String> {
    let data = crate::img::encode(&[(std::sync::Arc::new(img.clone()), 0)], "png", &Default::default(), None)?;
    // a name nobody can guess, readable only for this person: on Linux all share the folder
    let mut file =
        tempfile::Builder::new().prefix("pixel-panel-").suffix(".png").tempfile().map_err(|e| e.to_string())?;
    std::io::Write::write_all(&mut file, &data).map_err(|e| e.to_string())?;
    // it stays, because printing goes on after this
    let (_, path) = file.keep().map_err(|e| e.to_string())?;
    print_file(&path)
}

#[cfg(windows)]
mod os {
    use super::{NAME, Path, PathBuf, RgbaImage, WallpaperMode, file_types};
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, HWND, POINT, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDC, GetDIBits, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
        ReleaseDC, SRCCOPY, SelectObject,
    };
    use windows_sys::Win32::System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegSetKeyValueW,
    };
    use windows_sys::Win32::UI::Shell::{
        ASSOCSTR_EXECUTABLE, AssocQueryStringW, OAIF_ALLOW_REGISTRATION, OAIF_FORCE_REGISTRATION, OAIF_REGISTER_EXT,
        OPENASINFO, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHOpenWithDialog, ShellExecuteW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE,
        SPIF_UPDATEINIFILE, SW_SHOWNORMAL, SystemParametersInfoW,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    /// Everything written to the registry, below HKEY_CURRENT_USER: key, name, text.
    pub fn registry_entries(exe: &str, types: &[String]) -> Vec<(String, String, String)> {
        let mut list = Vec::new();
        let mut put =
            |key: &str, name: &str, text: &str| list.push((key.to_string(), name.to_string(), text.to_string()));
        let (command, icon) = (format!("\"{exe}\" \"%1\""), format!("\"{exe}\",0"));
        let file = Path::new(exe).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let app = format!(r"Software\Classes\Applications\{file}");
        let can = format!(r"Software\{NAME}\Capabilities");
        put(&app, "FriendlyAppName", NAME);
        put(&format!(r"{app}\shell\open\command"), "", &command);
        put(&can, "ApplicationName", NAME);
        put(&can, "ApplicationDescription", env!("CARGO_PKG_DESCRIPTION"));
        put(&can, "ApplicationIcon", &icon);
        for t in types {
            let id = format!("PixelPanel.{t}");
            put(&format!(r"Software\Classes\{id}"), "", &format!("{} – {NAME}", t.to_uppercase()));
            put(&format!(r"Software\Classes\{id}\DefaultIcon"), "", &icon);
            put(&format!(r"Software\Classes\{id}\shell\open\command"), "", &command);
            put(&format!(r"Software\Classes\.{t}\OpenWithProgids"), &id, "");
            put(&format!(r"{app}\SupportedTypes"), &format!(".{t}"), "");
            put(&format!(r"{can}\FileAssociations"), &format!(".{t}"), &id);
        }
        // last, because from here on Windows reads what is above
        put(r"Software\RegisteredApplications", NAME, &can);
        list
    }

    fn exe_path() -> Result<String, String> {
        Ok(std::env::current_exe().map_err(|e| e.to_string())?.display().to_string())
    }

    /// Offers the program for its file types. Windows lets only the person choose the default.
    pub fn register() -> Result<(), String> {
        for (key, name, text) in registry_entries(&exe_path()?, &file_types()) {
            let (k, n, t) = (to_wide(&key), to_wide(&name), to_wide(&text));
            // SAFETY: all texts end with 0 and live during the call
            let r = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    k.as_ptr(),
                    n.as_ptr(),
                    REG_SZ,
                    t.as_ptr().cast(),
                    t.len() as u32 * 2,
                )
            };
            if r != 0 {
                return Err(format!("{key}: {}", std::io::Error::from_raw_os_error(r as i32)));
            }
        }
        announce_file_types();
        Ok(())
    }

    pub fn unregister() -> Result<(), String> {
        let mut bad = None;
        let mut check = |key: &str, r: u32| {
            if r != 0 && r != ERROR_FILE_NOT_FOUND {
                bad = Some(format!("{key}: {}", std::io::Error::from_raw_os_error(r as i32)));
            }
        };
        let whole = [format!(r"Software\{NAME}"), r"Software\Classes\Applications\pixel-panel.exe".to_string()];
        let types = file_types();
        for key in whole.into_iter().chain(types.iter().map(|t| format!(r"Software\Classes\PixelPanel.{t}"))) {
            check(&key, unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, to_wide(&key).as_ptr()) });
        }
        let single =
            types.iter().map(|t| (format!(r"Software\Classes\.{t}\OpenWithProgids"), format!("PixelPanel.{t}")));
        for (key, name) in single.chain([(r"Software\RegisteredApplications".to_string(), NAME.to_string())]) {
            check(&key, unsafe {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, to_wide(&key).as_ptr(), to_wide(&name).as_ptr())
            });
        }
        announce_file_types();
        bad.map_or(Ok(()), Err)
    }

    fn announce_file_types() {
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) }
    }

    /// Whether a double click on such a file opens this program.
    pub fn is_default(ending: &str) -> bool {
        let (mut b, mut n) = ([0u16; 1024], 1024);
        let r = unsafe {
            AssocQueryStringW(
                0,
                ASSOCSTR_EXECUTABLE,
                to_wide(&format!(".{ending}")).as_ptr(),
                null(),
                b.as_mut_ptr(),
                &mut n,
            )
        };
        let found = String::from_utf16_lossy(&b[..(n as usize).clamp(1, 1024) - 1]);
        r == 0 && exe_path().is_ok_and(|e| e.eq_ignore_ascii_case(&found))
    }

    /// The page of the settings for this program: Windows 11 has one button there for all types.
    pub fn choose_defaults() -> Result<(), String> {
        register()?;
        open::that_detached("ms-settings:defaultapps?registeredAppUser=Pixel%20Panel").map_err(|e| e.to_string())
    }

    /// The window "How do you want to open this file?", which can also set the default for one type.
    pub fn make_default(ending: &str) -> Result<(), String> {
        register()?;
        let file = std::env::temp_dir().join(format!("{NAME}.{ending}"));
        let dot = [(std::sync::Arc::new(RgbaImage::new(1, 1)), 0)];
        let data = crate::img::encode(&dot, ending, &Default::default(), None).unwrap_or_default();
        std::fs::write(&file, data).map_err(|e| e.to_string())?;
        let path = to_wide(&file.display().to_string());
        let info = OPENASINFO {
            pcszFile: path.as_ptr(),
            pcszClass: null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_FORCE_REGISTRATION,
        };
        let r = unsafe { SHOpenWithDialog(null_mut(), &info) };
        // closing the window without a choice is no error
        if r < 0 && r != 0x8007_04C7_u32 as i32 { Err(format!("SHOpenWithDialog {r:#x}")) } else { Ok(()) }
    }

    pub fn current_wallpaper() -> Option<PathBuf> {
        let mut b = [0u16; 1024];
        let ok = unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, b.len() as u32, b.as_mut_ptr().cast(), 0) };
        let end = b.iter().position(|&c| c == 0)?;
        Some(PathBuf::from(String::from_utf16_lossy(&b[..end]))).filter(|p| ok != 0 && p.is_absolute())
    }

    pub fn apply_wallpaper(file: &Path, how: WallpaperMode) -> Result<(), String> {
        let (style, tile) = match how {
            WallpaperMode::Center => ("0", "0"),
            WallpaperMode::Tile => ("0", "1"),
            WallpaperMode::Stretch => ("2", "0"),
            WallpaperMode::Fit => ("6", "0"),
            WallpaperMode::Fill | WallpaperMode::Previous => ("10", "0"),
        };
        for (name, v) in [("WallpaperStyle", style), ("TileWallpaper", tile)] {
            let v = to_wide(v);
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    to_wide(r"Control Panel\Desktop").as_ptr(),
                    to_wide(name).as_ptr(),
                    REG_SZ,
                    v.as_ptr().cast(),
                    v.len() as u32 * 2,
                )
            };
        }
        let mut path = to_wide(&file.display().to_string());
        let ok = unsafe {
            SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                path.as_mut_ptr().cast(),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            )
        };
        if ok == 0 { Err(std::io::Error::last_os_error().to_string()) } else { Ok(()) }
    }

    pub fn print_file(file: &Path) -> Result<(), String> {
        let path = to_wide(&file.display().to_string());
        let r = unsafe {
            ShellExecuteW(null_mut(), to_wide("print").as_ptr(), path.as_ptr(), null(), null(), SW_SHOWNORMAL)
        };
        // more than 32 means that it worked
        if r as usize > 32 { Ok(()) } else { Err(format!("ShellExecute {}", r as usize)) }
    }

    pub fn show_in_folder(file: &Path) {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("explorer").raw_arg(format!("/select,\"{}\"", file.display())).spawn();
    }

    pub fn root_folders() -> Vec<PathBuf> {
        let bits = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        (0..26u8).filter(|i| bits >> i & 1 == 1).map(|i| format!("{}:\\", (b'A' + i) as char).into()).collect()
    }

    /// Output of a program with a window goes to the console it was started from.
    pub fn attach_console() {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }

    /// 0 all screens, 1 the screen with the pointer, 2 the window in front, 3 all screens to choose from
    pub fn capture_screen(what: u8) -> Result<RgbaImage, String> {
        let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: plain GDI calls; everything made here is given back below
        unsafe {
            match what {
                1 => {
                    let mut p = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut p);
                    let mut i =
                        MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, rcMonitor: r, rcWork: r, dwFlags: 0 };
                    GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut i);
                    r = i.rcMonitor;
                }
                2 => {
                    let w: HWND = GetForegroundWindow();
                    // without the invisible border around it
                    let size = size_of::<RECT>() as u32;
                    if windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(w, 9, (&raw mut r).cast(), size) != 0 {
                        GetWindowRect(w, &mut r);
                    }
                }
                _ => {
                    (r.left, r.top) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
                    r.right = r.left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
                    r.bottom = r.top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
                }
            }
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            if w <= 0 || h <= 0 {
                return Err("0 x 0".into());
            }
            let screen = GetDC(null_mut());
            let (dc, bmp) = (CreateCompatibleDC(screen), CreateCompatibleBitmap(screen, w, h));
            let before = SelectObject(dc, bmp);
            let ok = BitBlt(dc, 0, 0, w, h, screen, r.left, r.top, SRCCOPY);
            SelectObject(dc, before);
            let mut head: BITMAPINFO = std::mem::zeroed();
            head.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                // from the top to the bottom
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..std::mem::zeroed()
            };
            let mut px = vec![0u8; w as usize * h as usize * 4];
            let rows = GetDIBits(screen, bmp, 0, h as u32, px.as_mut_ptr().cast(), &mut head, DIB_RGB_COLORS);
            DeleteObject(bmp);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
            if ok == 0 || rows != h {
                return Err(std::io::Error::last_os_error().to_string());
            }
            for p in px.as_chunks_mut::<4>().0 {
                *p = [p[2], p[1], p[0], 255];
            }
            RgbaImage::from_raw(w as u32, h as u32, px).ok_or_else(|| "size".into())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn registry_entries_belong_together() {
            let list = registry_entries(r"C:\Apps\pixel-panel.exe", &["jpg".into(), "png".into()]);
            let get = |k: &str, n: &str| list.iter().find(|e| e.0 == k && e.1 == n).map(|e| e.2.as_str());
            let can = get(r"Software\RegisteredApplications", "Pixel Panel").unwrap();
            let id = get(&format!(r"{can}\FileAssociations"), ".jpg").unwrap();
            assert_eq!(
                get(&format!(r"Software\Classes\{id}\shell\open\command"), ""),
                Some(r#""C:\Apps\pixel-panel.exe" "%1""#)
            );
            assert_eq!(get(r"Software\Classes\.jpg\OpenWithProgids", id), Some(""));
            // the defaults of other programs stay as they are
            assert_eq!(get(r"Software\Classes\.jpg", ""), None);
        }
    }
}

#[cfg(not(windows))]
mod os {
    use super::{Path, PathBuf, RgbaImage, WallpaperMode, file_types};
    use std::process::Command;

    const DESKTOP: &str = "pixel-panel.desktop";

    fn run(program: &str, args: &[&str]) -> Result<String, String> {
        let o = Command::new(program).args(args).output().map_err(|e| format!("{program}: {e}"))?;
        if o.status.success() {
            return Ok(String::from_utf8_lossy(&o.stdout).trim().to_string());
        }
        Err(format!("{program}: {}", String::from_utf8_lossy(&o.stderr).trim()))
    }

    fn mime(ending: &str) -> Option<&'static str> {
        Some(match ending {
            "jpg" | "jpeg" | "jpe" | "jfif" => "image/jpeg",
            "png" => "image/png",
            "apng" => "image/apng",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "bmp" | "dib" => "image/bmp",
            "tif" | "tiff" => "image/tiff",
            "ico" => "image/vnd.microsoft.icon",
            "tga" => "image/x-tga",
            "dds" => "image/x-dds",
            "exr" => "image/x-exr",
            "hdr" => "image/vnd.radiance",
            "qoi" => "image/qoi",
            "pnm" | "pam" => "image/x-portable-anymap",
            "pbm" => "image/x-portable-bitmap",
            "pgm" => "image/x-portable-graymap",
            "ppm" => "image/x-portable-pixmap",
            "svg" | "svgz" => "image/svg+xml",
            _ => return None,
        })
    }

    fn home() -> PathBuf {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
    }

    /// Makes the program known to the desktop. The package has done that already.
    pub fn register() -> Result<(), String> {
        if Path::new("/usr/share/applications").join(DESKTOP).exists() {
            return Ok(());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let text = include_str!("../packaging/pixel-panel.desktop")
            .replace("Exec=pixel-panel", &format!("Exec=\"{}\"", exe.display()));
        let (apps, icons) = (home().join("applications"), home().join("icons/hicolor/256x256/apps"));
        let write = || {
            std::fs::create_dir_all(&apps)?;
            std::fs::create_dir_all(&icons)?;
            std::fs::write(apps.join(DESKTOP), text)?;
            std::fs::write(icons.join("pixel-panel.png"), crate::ICON)
        };
        write().map_err(|e: std::io::Error| e.to_string())?;
        let _ = run("update-desktop-database", &[&apps.display().to_string()]);
        Ok(())
    }

    pub fn unregister() -> Result<(), String> {
        let _ = std::fs::remove_file(home().join("applications").join(DESKTOP));
        let _ = std::fs::remove_file(home().join("icons/hicolor/256x256/apps/pixel-panel.png"));
        Ok(())
    }

    pub fn is_default(ending: &str) -> bool {
        mime(ending).is_some_and(|m| run("xdg-mime", &["query", "default", m]).is_ok_and(|d| d == DESKTOP))
    }

    pub fn make_default(ending: &str) -> Result<(), String> {
        register()?;
        let m = mime(ending).ok_or_else(|| format!(".{ending}?"))?;
        run("xdg-mime", &["default", DESKTOP, m]).map(|_| ())
    }

    pub fn choose_defaults() -> Result<(), String> {
        register()?;
        let mut args = vec!["default".to_string(), DESKTOP.into()];
        args.extend(file_types().iter().filter_map(|t| mime(t)).map(String::from));
        args.dedup();
        run("xdg-mime", &args.iter().map(String::as_str).collect::<Vec<_>>()).map(|_| ())
    }

    /// The address of a file, with everything but letters, digits and `/-_.~` as `%20`.
    fn to_uri(file: &Path) -> String {
        use std::os::unix::ffi::OsStrExt;
        let sign = |&b: &u8| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        };
        format!("file://{}", file.as_os_str().as_bytes().iter().map(sign).collect::<String>())
    }

    fn from_uri(uri: &str) -> Option<PathBuf> {
        use std::os::unix::ffi::OsStringExt;
        let mut parts = uri.strip_prefix("file://")?.split('%');
        let mut path = parts.next()?.as_bytes().to_vec();
        for part in parts {
            path.push(u8::from_str_radix(part.get(..2)?, 16).ok()?);
            path.extend(&part.as_bytes()[2..]);
        }
        Some(std::ffi::OsString::from_vec(path).into())
    }

    #[cfg(test)]
    #[test]
    fn addresses_of_files_come_back() {
        let path = Path::new("/home/me/50% größer #1 (a).jpg");
        assert_eq!(to_uri(path), "file:///home/me/50%25%20gr%C3%B6%C3%9Fer%20%231%20%28a%29.jpg");
        assert_eq!(from_uri(&to_uri(path)).as_deref(), Some(path));
    }

    pub fn current_wallpaper() -> Option<PathBuf> {
        let t = run("gsettings", &["get", "org.gnome.desktop.background", "picture-uri"]).ok()?;
        from_uri(t.trim_matches('\''))
    }

    pub fn apply_wallpaper(file: &Path, how: WallpaperMode) -> Result<(), String> {
        let path = file.display().to_string();
        let (gnome, kde) = match how {
            WallpaperMode::Center => ("centered", "pad"),
            WallpaperMode::Tile => ("wallpaper", "tile"),
            WallpaperMode::Stretch => ("stretched", "stretch"),
            WallpaperMode::Fit => ("scaled", "preserveAspectFit"),
            WallpaperMode::Fill | WallpaperMode::Previous => ("zoom", "preserveAspectCrop"),
        };
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().to_uppercase();
        if desktop.contains("KDE") {
            return run("plasma-apply-wallpaperimage", &["--fill-mode", kde, &path]).map(|_| ());
        }
        let schema = "org.gnome.desktop.background";
        let uri = to_uri(file);
        let set = |k: &str, v: &str| run("gsettings", &["set", schema, k, v]);
        set("picture-options", gnome)?;
        set("picture-uri", &uri)?;
        // the picture for the dark look came later and is missing in older versions
        let _ = set("picture-uri-dark", &uri);
        Ok(())
    }

    pub fn print_file(file: &Path) -> Result<(), String> {
        run("lp", &["-o", "fit-to-page", &file.display().to_string()]).map(|_| ())
    }

    pub fn show_in_folder(file: &Path) {
        let _ = open::that_detached(file.parent().unwrap_or(Path::new("/")));
    }

    pub fn root_folders() -> Vec<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        home.into_iter().chain([PathBuf::from("/")]).collect()
    }

    pub fn attach_console() {}

    /// Uses the program of the desktop; with Wayland no other way is allowed.
    pub fn capture_screen(what: u8) -> Result<RgbaImage, String> {
        // a folder of its own, because on Linux everybody can write into the one for temporary files
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let file = dir.path().join("screen.png");
        let f = file.display().to_string();
        let window = what == 2;
        let tools: [(&str, Vec<&str>); 5] = [
            (
                "spectacle",
                vec![
                    "-b",
                    "-n",
                    if window {
                        "-a"
                    } else if what == 1 {
                        "-m"
                    } else {
                        "-f"
                    },
                    "-o",
                    &f,
                ],
            ),
            ("gnome-screenshot", if window { vec!["-w", "-f", &f] } else { vec!["-f", &f] }),
            ("grim", vec![&f]),
            ("scrot", if window { vec!["-u", "-o", &f] } else { vec!["-o", &f] }),
            ("import", vec!["-window", "root", &f]),
        ];
        for (program, args) in tools {
            if run(program, &args).is_ok() && file.exists() {
                return crate::img::load(&file, 0, false).map(|d| (*d.frames[0].0).clone());
            }
        }
        Err("spectacle / gnome-screenshot / grim / scrot?".into())
    }
}
