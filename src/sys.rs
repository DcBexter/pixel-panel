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

/// The endings of all files the program opens, and offers itself for.
pub fn file_types() -> Vec<String> {
    crate::img::endings().into_iter().chain(crate::media::endings().map(String::from)).collect()
}

pub use os::*;

/// The picture last set, kept as a file because the system reads it again at each start.
pub fn set_wallpaper(img: &RgbaImage, how: WallpaperMode) -> Result<(), String> {
    // with portable settings the folder also holds files of the person
    const OWN: &str = "pixel-panel-wallpaper-";
    let folder = crate::conf::settings_dir();
    let before = folder.join("wallpaper-before.txt");
    // the name has to be new each time, or the system keeps showing the one before
    let file = folder.join(format!("{OWN}{}.jpg", jiff::Timestamp::now().as_second()));
    if how == WallpaperMode::Previous {
        let old = std::fs::read_to_string(&before).map_err(|error| error.to_string())?;
        return apply_wallpaper(Path::new(old.trim()), WallpaperMode::Fill);
    }
    std::fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let now = current_wallpaper().filter(|path| path.parent() != Some(&folder));
    if let Some(path) = now {
        std::fs::write(&before, path.display().to_string()).map_err(|error| error.to_string())?;
    }
    let options = crate::img::SaveOptions { quality: 95, ..Default::default() };
    crate::img::save(&[(std::sync::Arc::new(img.clone()), 0)], &file, &options, None)?;
    apply_wallpaper(&file, how)?;
    for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
        if entry.path() != file && entry.file_name().to_string_lossy().starts_with(OWN) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    Ok(())
}

/// How the pictures for the printer begin, in the folder for temporary files.
const PRINTED: &str = "pixel-panel-printed-";

/// Prints with what the system has for it.
pub fn print(img: &RgbaImage) -> Result<(), String> {
    #[cfg(not(windows))]
    match crate::desktop::print(img) {
        Ok(_) => return Ok(()),
        Err(Some(error)) => return Err(error),
        // no window for it, so it goes to the usual printer
        Err(None) => {}
    }
    remove_printed(&std::env::temp_dir());
    let data = crate::img::encode(&[(std::sync::Arc::new(img.clone()), 0)], "png", &Default::default(), None)?;
    let mut file = printed_file(&std::env::temp_dir()).map_err(|error| error.to_string())?;
    std::io::Write::write_all(&mut file, &data).map_err(|error| error.to_string())?;
    // it stays, because printing goes on after this
    let (_, path) = file.keep().map_err(|error| error.to_string())?;
    print_file(&path)
}

/// A name nobody can guess, readable only for this person: on Linux all share the folder.
fn printed_file(folder: &Path) -> std::io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new().prefix(PRINTED).suffix(".png").tempfile_in(folder)
}

/// Pictures printed an hour ago and more are not needed any longer.
fn remove_printed(folder: &Path) {
    // Up to v0.6.0 the names began with "pixel-panel-" only, as those of other files can. Those copies stay.
    let own = |name: &str| name.starts_with(PRINTED) && name.ends_with(".png");
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let old = || {
            let changed = entry.metadata().and_then(|metadata| metadata.modified()).ok();
            changed.and_then(|time| time.elapsed().ok()).is_some_and(|age| age.as_secs() >= 3600)
        };
        if own(&entry.file_name().to_string_lossy()) && old() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The file an address such as file:///home/me/my%20photo.jpg or file:///C:/my%20photo.jpg stands for.
pub fn from_uri(uri: &str) -> Option<PathBuf> {
    let mut parts = uri.strip_prefix("file://")?.split('%');
    let mut path = parts.next()?.as_bytes().to_vec();
    for part in parts {
        path.push(u8::from_str_radix(part.get(..2)?, 16).ok()?);
        path.extend(&part.as_bytes()[2..]);
    }
    #[cfg(windows)]
    return String::from_utf8(path).ok()?.strip_prefix('/').map(PathBuf::from);
    #[cfg(not(windows))]
    Some(<std::ffi::OsString as std::os::unix::ffi::OsStringExt>::from_vec(path).into())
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
        HKEY, HKEY_CURRENT_USER, KEY_READ, REG_SZ, RegCloseKey, RegDeleteKeyValueW, RegDeleteTreeW, RegEnumKeyExW,
        RegOpenKeyExW, RegSetKeyValueW,
    };
    use windows_sys::Win32::UI::Shell::{
        ASSOCSTR_EXECUTABLE, AssocQueryStringW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHDeleteEmptyKeyW,
        ShellExecuteW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetCursorPos, GetForegroundWindow, GetSystemMetrics, GetWindowRect, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN,
        SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SPI_GETDESKWALLPAPER, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE,
        SPIF_UPDATEINIFILE, SW_SHOWNORMAL, SystemParametersInfoW,
    };

    fn to_wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain([0]).collect()
    }

    /// Everything written to the registry, below HKEY_CURRENT_USER: key, name, text.
    pub fn registry_entries(exe: &str, types: &[String]) -> Vec<(String, String, String)> {
        let mut list = Vec::new();
        let mut put =
            |key: &str, name: &str, text: &str| list.push((key.to_string(), name.to_string(), text.to_string()));
        let (command, icon) = (format!("\"{exe}\" \"%1\""), format!("\"{exe}\",0"));
        let file = Path::new(exe).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let app = format!(r"Software\Classes\Applications\{file}");
        let capabilities = format!(r"Software\{NAME}\Capabilities");
        put(&app, "FriendlyAppName", NAME);
        put(&format!(r"{app}\shell\open\command"), "", &command);
        put(&capabilities, "ApplicationName", NAME);
        put(&capabilities, "ApplicationDescription", env!("CARGO_PKG_DESCRIPTION"));
        put(&capabilities, "ApplicationIcon", &icon);
        for file_type in types {
            let id = format!("PixelPanel.{file_type}");
            put(&format!(r"Software\Classes\{id}"), "", &format!("{} – {NAME}", file_type.to_uppercase()));
            put(&format!(r"Software\Classes\{id}\DefaultIcon"), "", &icon);
            put(&format!(r"Software\Classes\{id}\shell\open\command"), "", &command);
            put(&format!(r"Software\Classes\.{file_type}\OpenWithProgids"), &id, "");
            put(&format!(r"{app}\SupportedTypes"), &format!(".{file_type}"), "");
            put(&format!(r"{capabilities}\FileAssociations"), &format!(".{file_type}"), &id);
        }
        // last, because from here on Windows reads what is above
        put(r"Software\RegisteredApplications", NAME, &capabilities);
        list
    }

    fn exe_path() -> Result<String, String> {
        Ok(std::env::current_exe().map_err(|error| error.to_string())?.display().to_string())
    }

    /// Offers the program for its file types. Windows lets only the person choose the default.
    pub fn register() -> Result<(), String> {
        write_entries(HKEY_CURRENT_USER, &registry_entries(&exe_path()?, &file_types()))?;
        announce_file_types();
        Ok(())
    }

    fn write_entries(root: HKEY, entries: &[(String, String, String)]) -> Result<(), String> {
        for (key, name, text) in entries {
            let (key_wide, name_wide, text_wide) = (to_wide(key), to_wide(name), to_wide(text));
            // SAFETY: all texts end with 0 and live during the call
            let status = unsafe {
                RegSetKeyValueW(
                    root,
                    key_wide.as_ptr(),
                    name_wide.as_ptr(),
                    REG_SZ,
                    text_wide.as_ptr().cast(),
                    text_wide.len() as u32 * 2,
                )
            };
            if status != 0 {
                return Err(format!("{key}: {}", std::io::Error::from_raw_os_error(status as i32)));
            }
        }
        Ok(())
    }

    pub fn unregister() -> Result<(), String> {
        let result = remove_entries(HKEY_CURRENT_USER, &exe_path()?);
        announce_file_types();
        result
    }

    /// Takes back what `registry_entries` lists, also for a file type whose plugin is gone or switched off by now.
    fn remove_entries(root: HKEY, exe: &str) -> Result<(), String> {
        let mut bad = None;
        let mut check = |key: &str, status: u32| {
            if status != 0 && status != ERROR_FILE_NOT_FOUND {
                bad = Some(format!("{key}: {}", std::io::Error::from_raw_os_error(status as i32)));
            }
        };
        let classes = keys_in(root, r"Software\Classes");
        let mut types: Vec<String> =
            classes.iter().filter_map(|key| key.strip_prefix("PixelPanel.")).map(String::from).collect();
        types.extend(file_types());
        let file = Path::new(exe).file_name().unwrap_or_default().to_string_lossy();
        let whole = [
            format!(r"Software\{NAME}"),
            format!(r"Software\Classes\Applications\{file}"),
            r"Software\Classes\Applications\pixel-panel.exe".to_string(),
        ];
        for key in
            whole.into_iter().chain(types.iter().map(|file_type| format!(r"Software\Classes\PixelPanel.{file_type}")))
        {
            // SAFETY: the name ends with 0 and lives during the call
            check(&key, unsafe { RegDeleteTreeW(root, to_wide(&key).as_ptr()) });
        }
        let single = types.iter().map(|file_type| {
            (format!(r"Software\Classes\.{file_type}\OpenWithProgids"), format!("PixelPanel.{file_type}"))
        });
        for (key, name) in single.chain([(r"Software\RegisteredApplications".to_string(), NAME.to_string())]) {
            // SAFETY: both names end with 0 and live during the call
            check(&key, unsafe { RegDeleteKeyValueW(root, to_wide(&key).as_ptr(), to_wide(&name).as_ptr()) });
        }
        for file_type in &types {
            for key in
                [format!(r"Software\Classes\.{file_type}\OpenWithProgids"), format!(r"Software\Classes\.{file_type}")]
            {
                // stays when another program has something in it
                // SAFETY: the name ends with 0 and lives during the call
                unsafe { SHDeleteEmptyKeyW(root, to_wide(&key).as_ptr()) };
            }
        }
        bad.map_or(Ok(()), Err)
    }

    /// The names of the keys in a key.
    fn keys_in(root: HKEY, key: &str) -> Vec<String> {
        let mut opened = null_mut();
        // SAFETY: the name ends with 0, and what is opened gets closed below
        if unsafe { RegOpenKeyExW(root, to_wide(key).as_ptr(), 0, KEY_READ, &mut opened) } != 0 {
            return Vec::new();
        }
        let name = |index: u32| {
            // a name has 255 characters at most
            let (mut name, mut length) = ([0u16; 256], 256);
            // SAFETY: the call is told how much room there is
            let status = unsafe {
                RegEnumKeyExW(opened, index, name.as_mut_ptr(), &mut length, null(), null_mut(), null_mut(), null_mut())
            };
            (status == 0).then(|| String::from_utf16_lossy(&name[..length as usize]))
        };
        let names = (0..).map_while(name).collect();
        // SAFETY: opened above, and the names have been read by now
        unsafe { RegCloseKey(opened) };
        names
    }

    fn announce_file_types() {
        // SAFETY: for this event the documentation wants nothing in both places
        unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, null(), null()) }
    }

    /// Whether a double click on such a file opens this program.
    pub fn is_default(ending: &str) -> bool {
        let (mut buffer, mut length) = ([0u16; 1024], 1024);
        // SAFETY: the ending ends with 0 and lives during the call, which is told how much room there is
        let status = unsafe {
            AssocQueryStringW(
                0,
                ASSOCSTR_EXECUTABLE,
                to_wide(&format!(".{ending}")).as_ptr(),
                null(),
                buffer.as_mut_ptr(),
                &mut length,
            )
        };
        let found = String::from_utf16_lossy(&buffer[..(length as usize).clamp(1, 1024) - 1]);
        status == 0 && exe_path().is_ok_and(|executable| executable.eq_ignore_ascii_case(&found))
    }

    /// The page of the settings for this program. Windows has a button for all types there only for browsers.
    pub fn choose_defaults() -> Result<(), String> {
        register()?;
        open::that_detached("ms-settings:defaultapps?registeredAppUser=Pixel%20Panel")
            .map_err(|error| error.to_string())
    }

    /// The same page: SHOpenWithDialog only tells the person to go there when it is to set a default.
    pub fn make_default(_ending: &str) -> Result<(), String> {
        choose_defaults()
    }

    pub fn current_wallpaper() -> Option<PathBuf> {
        let mut buffer = [0u16; 1024];
        // SAFETY: the call is told how much room there is, in characters as it wants it
        let ok =
            unsafe { SystemParametersInfoW(SPI_GETDESKWALLPAPER, buffer.len() as u32, buffer.as_mut_ptr().cast(), 0) };
        let end = buffer.iter().position(|&unit| unit == 0)?;
        Some(PathBuf::from(String::from_utf16_lossy(&buffer[..end]))).filter(|path| ok != 0 && path.is_absolute())
    }

    pub fn apply_wallpaper(file: &Path, how: WallpaperMode) -> Result<(), String> {
        let (style, tile) = match how {
            WallpaperMode::Center => ("0", "0"),
            WallpaperMode::Tile => ("0", "1"),
            WallpaperMode::Stretch => ("2", "0"),
            WallpaperMode::Fit => ("6", "0"),
            WallpaperMode::Fill | WallpaperMode::Previous => ("10", "0"),
        };
        for (name, value) in [("WallpaperStyle", style), ("TileWallpaper", tile)] {
            let wide_value = to_wide(value);
            // SAFETY: all texts end with 0 and live during the call; the size is the one of the value in bytes
            unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    to_wide(r"Control Panel\Desktop").as_ptr(),
                    to_wide(name).as_ptr(),
                    REG_SZ,
                    wide_value.as_ptr().cast(),
                    wide_value.len() as u32 * 2,
                )
            };
        }
        let mut path = to_wide(&file.display().to_string());
        // SAFETY: the path ends with 0 and lives during the call, which only reads it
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

    /// In bytes: also what Windows still promises to programs, which can be less than what is not used.
    pub fn free_memory() -> Option<u64> {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        // SAFETY: the structure tells its own size
        (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.ullAvailPhys.min(status.ullAvailPageFile))
    }

    pub fn print_file(file: &Path) -> Result<(), String> {
        let path = to_wide(&file.display().to_string());
        // SAFETY: both texts end with 0 and live during the call; the window, the arguments and the folder may be missing
        let status = unsafe {
            ShellExecuteW(null_mut(), to_wide("print").as_ptr(), path.as_ptr(), null(), null(), SW_SHOWNORMAL)
        };
        // more than 32 means that it worked
        if status as usize > 32 { Ok(()) } else { Err(format!("ShellExecute {}", status as usize)) }
    }

    /// From here on libraries that are named without a folder come from Windows only. Otherwise one with the right name
    /// in the folder of the pictures or of the downloads would run. What the program itself is linked with has been
    /// loaded by now, see build.rs for that.
    pub fn only_system_libraries() {
        use windows_sys::Win32::System::LibraryLoader::{LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories};
        // SAFETY: a plain setting of this process
        unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
    }

    /// The way to the program that started this one. What others in this process print from now on goes where errors go.
    pub fn take_stdout() -> std::io::Result<std::fs::File> {
        use std::os::windows::io::AsHandle;
        use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle};
        let own = std::io::stdout().as_handle().try_clone_to_owned()?;
        // SAFETY: the handles stay open until the process ends, and `_dup2` is declared as Microsoft describes it
        unsafe {
            SetStdHandle(STD_OUTPUT_HANDLE, GetStdHandle(STD_ERROR_HANDLE));
            // the C library that many plugins share has looked at the handles before
            if let Ok(shared) = libloading::os::windows::Library::open_already_loaded("ucrtbase.dll")
                && let Ok(dup2) = shared.get::<unsafe extern "C" fn(i32, i32) -> i32>(b"_dup2")
            {
                dup2(2, 1);
            }
        }
        Ok(own.into())
    }

    /// This process gets no more memory than this. When it breaks down over that, Windows shows no message.
    pub fn limit_memory(bytes: u64) -> std::io::Result<()> {
        use windows_sys::Win32::System::Diagnostics::Debug::{SEM_NOGPFAULTERRORBOX, SetErrorMode};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut limits =
            JOBOBJECT_EXTENDED_LIMIT_INFORMATION { ProcessMemoryLimit: bytes as usize, ..Default::default() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_PROCESS_MEMORY;
        // SAFETY: the call is told the size of the structure; the job stays open until the process ends
        let limited = unsafe {
            SetErrorMode(SEM_NOGPFAULTERRORBOX);
            let job = CreateJobObjectW(null(), null());
            let size = size_of_val(&limits) as u32;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size) != 0
                && AssignProcessToJobObject(job, GetCurrentProcess()) != 0
        };
        if limited { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }

    /// Usually `C:\Windows\System32`.
    pub fn system_folder() -> PathBuf {
        let mut buffer = [0u16; 260];
        // SAFETY: the call is told how much room there is
        let length = unsafe {
            windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32)
        };
        String::from_utf16_lossy(&buffer[..(length as usize).min(buffer.len())]).into()
    }

    pub fn show_in_folder(file: &Path) {
        use std::os::windows::process::CommandExt;
        // with its folder, or one beside the program would be started
        let explorer = system_folder().with_file_name("explorer.exe");
        let _ = std::process::Command::new(explorer).raw_arg(format!("/select,\"{}\"", file.display())).spawn();
    }

    pub fn root_folders() -> Vec<PathBuf> {
        // SAFETY: takes nothing and answers with a number
        let bits = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        (0..26u8)
            .filter(|index| bits >> index & 1 == 1)
            .map(|index| format!("{}:\\", (b'A' + index) as char).into())
            .collect()
    }

    /// Output of a program with a window goes to the console it was started from. What cmd has sent into a file or to
    /// another program stays there: attaching puts the console in its place.
    pub fn attach_console() {
        use windows_sys::Win32::Storage::FileSystem::{FILE_TYPE_UNKNOWN, GetFileType};
        use windows_sys::Win32::System::Console::{
            ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
            SetStdHandle,
        };
        let places = [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE];
        // SAFETY: the handles are only asked for and put back; one that leads nowhere is told as unknown
        unsafe {
            let before = places.map(|place| GetStdHandle(place));
            AttachConsole(ATTACH_PARENT_PROCESS);
            for (place, handle) in places.into_iter().zip(before) {
                if GetFileType(handle) != FILE_TYPE_UNKNOWN {
                    SetStdHandle(place, handle);
                }
            }
        }
    }

    /// 0 all screens, 1 the screen with the pointer, 2 the window in front, 3 all screens to choose from
    pub fn capture_screen(what: u8) -> Result<RgbaImage, String> {
        let mut rect = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        // SAFETY: plain GDI calls; everything made here is given back below
        unsafe {
            match what {
                1 => {
                    let mut point = POINT { x: 0, y: 0 };
                    GetCursorPos(&mut point);
                    let mut monitor_info = MONITORINFO {
                        cbSize: size_of::<MONITORINFO>() as u32,
                        rcMonitor: rect,
                        rcWork: rect,
                        dwFlags: 0,
                    };
                    GetMonitorInfoW(MonitorFromPoint(point, MONITOR_DEFAULTTONEAREST), &mut monitor_info);
                    rect = monitor_info.rcMonitor;
                }
                2 => {
                    let window: HWND = GetForegroundWindow();
                    // without the invisible border around it
                    let size = size_of::<RECT>() as u32;
                    if windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute(window, 9, (&raw mut rect).cast(), size)
                        != 0
                    {
                        GetWindowRect(window, &mut rect);
                    }
                }
                _ => {
                    (rect.left, rect.top) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
                    rect.right = rect.left + GetSystemMetrics(SM_CXVIRTUALSCREEN);
                    rect.bottom = rect.top + GetSystemMetrics(SM_CYVIRTUALSCREEN);
                }
            }
            let (width, height) = (rect.right - rect.left, rect.bottom - rect.top);
            if width <= 0 || height <= 0 {
                return Err("0 x 0".into());
            }
            let screen = GetDC(null_mut());
            let (dc, bmp) = (CreateCompatibleDC(screen), CreateCompatibleBitmap(screen, width, height));
            let before = SelectObject(dc, bmp);
            let ok = BitBlt(dc, 0, 0, width, height, screen, rect.left, rect.top, SRCCOPY);
            SelectObject(dc, before);
            let mut head: BITMAPINFO = std::mem::zeroed();
            head.bmiHeader = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // from the top to the bottom
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                ..std::mem::zeroed()
            };
            let mut pixels = vec![0u8; width as usize * height as usize * 4];
            let rows = GetDIBits(screen, bmp, 0, height as u32, pixels.as_mut_ptr().cast(), &mut head, DIB_RGB_COLORS);
            DeleteObject(bmp);
            DeleteDC(dc);
            ReleaseDC(null_mut(), screen);
            if ok == 0 || rows != height {
                return Err(std::io::Error::last_os_error().to_string());
            }
            for pixel in pixels.as_chunks_mut::<4>().0 {
                *pixel = [pixel[2], pixel[1], pixel[0], 255];
            }
            RgbaImage::from_raw(width as u32, height as u32, pixels).ok_or_else(|| "size".into())
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn windows_is_found() {
            assert!(system_folder().with_file_name("explorer.exe").exists());
        }

        #[test]
        fn registry_entries_belong_together() {
            let list = registry_entries(r"C:\Apps\pixel-panel.exe", &["jpg".into(), "png".into()]);
            let get = |key: &str, name: &str| {
                list.iter().find(|entry| entry.0 == key && entry.1 == name).map(|entry| entry.2.as_str())
            };
            let capabilities = get(r"Software\RegisteredApplications", "Pixel Panel").unwrap();
            let id = get(&format!(r"{capabilities}\FileAssociations"), ".jpg").unwrap();
            assert_eq!(
                get(&format!(r"Software\Classes\{id}\shell\open\command"), ""),
                Some(r#""C:\Apps\pixel-panel.exe" "%1""#)
            );
            assert_eq!(get(r"Software\Classes\.jpg\OpenWithProgids", id), Some(""));
            // the defaults of other programs stay as they are
            assert_eq!(get(r"Software\Classes\.jpg", ""), None);
        }

        /// In a registry of its own, a file that nobody else sees.
        #[test]
        fn nothing_of_the_program_stays_in_the_registry() {
            use windows_sys::Win32::System::Registry::{KEY_ALL_ACCESS, REG_PROCESS_APPKEY, RegLoadAppKeyW};
            let dir = tempfile::tempdir().unwrap();
            let (file, mut root) = (to_wide(&dir.path().join("own.dat").display().to_string()), null_mut());
            // SAFETY: the path ends with 0, and it and `root` are there during the call
            let status = unsafe { RegLoadAppKeyW(file.as_ptr(), &mut root, KEY_ALL_ACCESS, REG_PROCESS_APPKEY, 0) };
            assert_eq!(status, 0);
            // a renamed program, and a type whose plugin is not there any more
            let exe = r"C:\Apps\Pixel-Panel (1).exe";
            write_entries(root, &registry_entries(exe, &["jpg".into(), "gone".into()])).unwrap();
            let other = [(r"Software\Classes\.jpg\OpenWithProgids".into(), "Other.jpg".into(), String::new())];
            write_entries(root, &other).unwrap();
            assert_eq!(keys_in(root, r"Software\Classes\Applications"), ["Pixel-Panel (1).exe"]);
            remove_entries(root, exe).unwrap();
            assert_eq!(keys_in(root, "Software"), ["Classes", "RegisteredApplications"]);
            assert_eq!(keys_in(root, r"Software\Classes\Applications"), [""; 0]);
            assert_eq!(keys_in(root, r"Software\Classes"), [".jpg", "Applications"]);
            // SAFETY: opened above and not used after this
            unsafe { RegCloseKey(root) };
        }
    }
}

#[cfg(not(windows))]
mod os {
    use super::{Path, PathBuf, RgbaImage, WallpaperMode, file_types, from_uri};
    use std::process::Command;

    const DESKTOP: &str = "pixel-panel.desktop";

    fn run(program: &str, args: &[&str]) -> Result<String, String> {
        let output = Command::new(program).args(args).output().map_err(|error| format!("{program}: {error}"))?;
        if output.status.success() {
            return Ok(String::from_utf8_lossy(&output.stdout).trim().to_string());
        }
        Err(format!("{program}: {}", String::from_utf8_lossy(&output.stderr).trim()))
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
            "pdf" => "application/pdf",
            "mp4" | "m4v" => "video/mp4",
            "mov" => "video/quicktime",
            "mkv" => "video/x-matroska",
            "webm" => "video/webm",
            "avi" => "video/vnd.avi",
            "wmv" => "video/x-ms-wmv",
            "asf" => "application/vnd.ms-asf",
            "mpg" | "mpeg" => "video/mpeg",
            "mts" | "m2ts" => "video/mp2t",
            "3gp" => "video/3gpp",
            "3g2" => "video/3gpp2",
            "mp3" => "audio/mpeg",
            "m4a" => "audio/mp4",
            "aac" => "audio/aac",
            "wav" => "audio/vnd.wave",
            "flac" => "audio/flac",
            "ogg" | "oga" | "opus" => "audio/ogg",
            "wma" => "audio/x-ms-wma",
            _ => return None,
        })
    }

    fn home() -> PathBuf {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share"))
    }

    /// Makes the program known to the desktop. The package has done that already.
    pub fn register() -> Result<(), String> {
        if Path::new("/usr/share/applications").join(DESKTOP).exists() {
            return Ok(());
        }
        let exe = std::env::current_exe().map_err(|error| error.to_string())?;
        let text = include_str!("../packaging/pixel-panel.desktop")
            .replace("Exec=pixel-panel", &format!("Exec=\"{}\"", exe.display()));
        let (apps, icons) = (home().join("applications"), home().join("icons/hicolor/256x256/apps"));
        let write = || {
            std::fs::create_dir_all(&apps)?;
            std::fs::create_dir_all(&icons)?;
            std::fs::write(apps.join(DESKTOP), text)?;
            std::fs::write(icons.join("pixel-panel.png"), crate::ICON)
        };
        write().map_err(|error: std::io::Error| error.to_string())?;
        let _ = run("update-desktop-database", &[&apps.display().to_string()]);
        Ok(())
    }

    pub fn unregister() -> Result<(), String> {
        let apps = home().join("applications");
        for file in [apps.join(DESKTOP), home().join("icons/hicolor/256x256/apps/pixel-panel.png")] {
            match std::fs::remove_file(&file) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(format!("{}: {error}", file.display()));
                }
                _ => {}
            }
        }
        // the list of which program opens what
        let _ = run("update-desktop-database", &[&apps.display().to_string()]);
        Ok(())
    }

    pub fn is_default(ending: &str) -> bool {
        mime(ending).is_some_and(|mime_type| {
            run("xdg-mime", &["query", "default", mime_type]).is_ok_and(|default_app| default_app == DESKTOP)
        })
    }

    pub fn make_default(ending: &str) -> Result<(), String> {
        register()?;
        let mime_type = mime(ending).ok_or_else(|| format!(".{ending}?"))?;
        run("xdg-mime", &["default", DESKTOP, mime_type]).map(|_| ())
    }

    pub fn choose_defaults() -> Result<(), String> {
        register()?;
        let mut args = vec!["default".to_string(), DESKTOP.into()];
        args.extend(file_types().iter().filter_map(|file_type| mime(file_type)).map(String::from));
        args.dedup();
        run("xdg-mime", &args.iter().map(String::as_str).collect::<Vec<_>>()).map(|_| ())
    }

    /// The address of a file, with everything but letters, digits and `/-_.~` as `%20`.
    pub fn to_uri(file: &Path) -> String {
        use std::os::unix::ffi::OsStrExt;
        let sign = |&byte: &u8| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02X}"),
        };
        format!("file://{}", file.as_os_str().as_bytes().iter().map(sign).collect::<String>())
    }

    #[cfg(test)]
    #[test]
    fn the_desktop_knows_every_type() {
        let text = include_str!("../packaging/pixel-panel.desktop");
        let types = text.lines().find_map(|line| line.strip_prefix("MimeType=")).unwrap();
        for file_type in file_types() {
            // Farbfeld has no name there
            let known = mime(&file_type).map_or(file_type == "ff", |name| types.split(';').any(|known| known == name));
            assert!(known, "{file_type}");
        }
    }

    #[cfg(test)]
    #[test]
    fn addresses_of_files_come_back() {
        let path = Path::new("/home/me/50% größer #1 (a).jpg");
        assert_eq!(to_uri(path), "file:///home/me/50%25%20gr%C3%B6%C3%9Fer%20%231%20%28a%29.jpg");
        assert_eq!(from_uri(&to_uri(path)).as_deref(), Some(path));
    }

    /// The desktops that each have their own way to set the wallpaper.
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Desktop {
        Gnome,
        Cinnamon,
        Mate,
        Kde,
        Xfce,
        Other,
    }

    impl Desktop {
        /// `names` as in XDG_CURRENT_DESKTOP, such as "ubuntu:GNOME".
        fn of(names: &str) -> Self {
            let names = names.to_uppercase();
            let known = [
                ("KDE", Self::Kde),
                ("CINNAMON", Self::Cinnamon),
                ("MATE", Self::Mate),
                ("XFCE", Self::Xfce),
                ("GNOME", Self::Gnome),
                ("UNITY", Self::Gnome),
                ("BUDGIE", Self::Gnome),
                ("PANTHEON", Self::Gnome),
            ];
            known.into_iter().find(|(name, _)| names.contains(name)).map_or(Self::Other, |(_, desktop)| desktop)
        }

        fn now() -> Self {
            Self::of(&std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default())
        }

        /// Where the settings are and what the one with the picture is called.
        fn settings(self) -> Option<(&'static str, &'static str)> {
            match self {
                Self::Gnome => Some(("org.gnome.desktop.background", "picture-uri")),
                Self::Cinnamon => Some(("org.cinnamon.desktop.background", "picture-uri")),
                Self::Mate => Some(("org.mate.background", "picture-filename")),
                _ => None,
            }
        }
    }

    fn xfconf(args: &[&str]) -> Result<String, String> {
        run("xfconf-query", &[&["-c", "xfce4-desktop"], args].concat())
    }

    /// The names of the settings with the picture, one for each screen and workspace.
    fn xfce_pictures() -> Result<Vec<String>, String> {
        Ok(xfconf(&["-l"])?.lines().filter(|name| name.ends_with("/last-image")).map(String::from).collect())
    }

    /// The picture from the settings of KDE, which has no program to ask for it.
    fn kde_wallpaper(settings: &str) -> Option<PathBuf> {
        let part = settings.split("[Wallpaper][org.kde.image][General]").nth(1)?;
        let mut lines = part.lines().skip(1).take_while(|line| !line.starts_with('['));
        let picture = lines.find_map(|line| line.strip_prefix("Image="))?;
        from_uri(picture).or(Some(picture.into()))
    }

    pub fn current_wallpaper() -> Option<PathBuf> {
        let desktop = Desktop::now();
        let picture = match desktop {
            Desktop::Kde => {
                let config = std::env::var_os("XDG_CONFIG_HOME")
                    .map(PathBuf::from)
                    .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
                kde_wallpaper(&std::fs::read_to_string(config.join("plasma-org.kde.plasma.desktop-appletsrc")).ok()?)
            }
            Desktop::Xfce => xfconf(&["-p", xfce_pictures().ok()?.first()?]).ok().map(PathBuf::from),
            _ => {
                let (schema, key) = desktop.settings()?;
                let quoted = run("gsettings", &["get", schema, key]).ok()?;
                let picture = quoted.trim_matches('\'');
                if key == "picture-uri" { from_uri(picture) } else { Some(picture.into()) }
            }
        };
        picture.filter(|path| path.is_absolute())
    }

    pub fn apply_wallpaper(file: &Path, how: WallpaperMode) -> Result<(), String> {
        let path = file.display().to_string();
        let (gnome, kde, xfce) = match how {
            WallpaperMode::Center => ("centered", "pad", "1"),
            WallpaperMode::Tile => ("wallpaper", "tile", "2"),
            WallpaperMode::Stretch => ("stretched", "stretch", "3"),
            WallpaperMode::Fit => ("scaled", "preserveAspectFit", "4"),
            WallpaperMode::Fill | WallpaperMode::Previous => ("zoom", "preserveAspectCrop", "5"),
        };
        let desktop = Desktop::now();
        if let Some((schema, key)) = desktop.settings() {
            let uri = to_uri(file);
            let set = |key: &str, value: &str| run("gsettings", &["set", schema, key, value]);
            set("picture-options", gnome)?;
            set(key, if key == "picture-uri" { &uri } else { &path })?;
            if desktop == Desktop::Gnome {
                // the picture for the dark look came later and is missing in older versions
                let _ = set("picture-uri-dark", &uri);
            }
            return Ok(());
        }
        match desktop {
            Desktop::Kde => run("plasma-apply-wallpaperimage", &["--fill-mode", kde, &path]).map(|_| ()),
            Desktop::Xfce => {
                let pictures = xfce_pictures()?;
                if pictures.is_empty() {
                    return Err("xfconf-query: last-image?".into());
                }
                for picture in pictures {
                    let style = picture.replace("/last-image", "/image-style");
                    xfconf(&["-p", &style, "--create", "-t", "int", "-s", xfce])?;
                    xfconf(&["-p", &picture, "-s", &path])?;
                }
                Ok(())
            }
            // it decides itself how the picture fits
            _ => match crate::desktop::set_wallpaper(file) {
                Ok(_) => Ok(()),
                Err(error) => Err(error.unwrap_or_else(|| crate::scan::missing("xdg-desktop-portal"))),
            },
        }
    }

    /// In bytes.
    pub fn free_memory() -> Option<u64> {
        let info = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = info.lines().find_map(|line| line.strip_prefix("MemAvailable:"))?;
        Some(line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()? * 1024)
    }

    pub fn print_file(file: &Path) -> Result<(), String> {
        run("lp", &["-o", "fit-to-page", &file.display().to_string()]).map(|_| ())
    }

    pub fn show_in_folder(file: &Path) {
        let file = file.to_path_buf();
        // the file manager may have to start first
        std::thread::spawn(move || {
            if crate::desktop::show_in_folder(&file).is_err() {
                let _ = open::that_detached(file.parent().unwrap_or(Path::new("/")));
            }
        });
    }

    pub fn root_folders() -> Vec<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let mounted = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
        home.into_iter().chain(drives(&mounted)).chain([PathBuf::from("/")]).collect()
    }

    /// The drives, sticks and network folders the person has connected, from the list of the system.
    fn drives(mounted: &str) -> Vec<PathBuf> {
        let mut drives: Vec<PathBuf> = mounted
            .lines()
            .filter_map(|line| {
                let mut fields = line.split(' ');
                let (place, kind) = (fields.nth(1)?, fields.next()?);
                let own = matches!(kind, "tmpfs" | "overlay" | "squashfs" | "autofs" | "fuse.portal");
                // signs that would end the field are written like \\040
                let place = PathBuf::from(place.replace("\\040", " ").replace("\\011", "\t").replace("\\134", "\\"));
                let usual = ["/media", "/run/media", "/mnt"].iter().any(|folder| place.starts_with(folder));
                // what Linux inside Windows needs for itself
                let inner = ["/mnt/wsl", "/mnt/wslg"].iter().any(|folder| place.starts_with(folder));
                (usual && !own && !inner).then_some(place)
            })
            .collect();
        drives.sort();
        drives.dedup();
        drives
    }

    pub fn attach_console() {}

    /// Linux does not look for libraries in the folder the program is started in.
    pub fn only_system_libraries() {}

    /// The way to the program that started this one. What others in this process print from now on goes where errors go.
    pub fn take_stdout() -> std::io::Result<std::fs::File> {
        use std::os::fd::AsFd;
        let own = std::io::stdout().as_fd().try_clone_to_owned()?;
        // SAFETY: both are open all the time
        unsafe { libc::dup2(libc::STDERR_FILENO, libc::STDOUT_FILENO) };
        Ok(own.into())
    }

    /// This process gets no more memory than this. It is also the first to go when the computer runs out of it, and
    /// leaves no crash report.
    pub fn limit_memory(bytes: u64) -> std::io::Result<()> {
        // only a help, so it may fail
        let _ = std::fs::write("/proc/self/oom_score_adj", "1000");
        let limit = libc::rlimit { rlim_cur: bytes, rlim_max: bytes };
        // SAFETY: plain settings of this process
        let limited = unsafe {
            libc::prctl(libc::PR_SET_DUMPABLE, 0);
            libc::setrlimit(libc::RLIMIT_DATA, &limit) == 0
        };
        if limited { Ok(()) } else { Err(std::io::Error::last_os_error()) }
    }

    pub fn system_folder() -> PathBuf {
        "/usr/bin".into()
    }

    /// Uses a program of the desktop that can do just this, otherwise the desktop itself; with Wayland no other way is
    /// allowed. It cannot tell the desktop which screen or window is meant, so the person picks it there.
    pub fn capture_screen(what: u8) -> Result<RgbaImage, String> {
        // a folder of its own, because on Linux everybody can write into the one for temporary files
        let folder = tempfile::tempdir().map_err(|error| error.to_string())?;
        let file = folder.path().join("screen.png");
        let path = &*file.display().to_string();
        // with Wayland these two take a black picture
        let x11 = std::env::var_os("WAYLAND_DISPLAY").is_none();
        let tools: &[(&str, &[&str], bool)] = match what {
            1 => &[("spectacle", &["-b", "-n", "-m", "-o", path], true)],
            2 => &[
                ("spectacle", &["-b", "-n", "-a", "-o", path], true),
                ("gnome-screenshot", &["-w", "-f", path], true),
                ("xfce4-screenshooter", &["-w", "-s", path], true),
                ("scrot", &["-u", "-o", path], x11),
            ],
            _ => &[
                ("spectacle", &["-b", "-n", "-f", "-o", path], true),
                ("gnome-screenshot", &["-f", path], true),
                ("grim", &[path], true),
                ("xfce4-screenshooter", &["-f", "-s", path], true),
                ("scrot", &["-o", path], x11),
                ("import", &["-window", "root", path], x11),
            ],
        };
        for (program, args, _) in tools.iter().filter(|tool| tool.2) {
            if run(program, args).is_ok() && file.exists() {
                return crate::img::load(&file, 0, false).map(|loaded| (*loaded.frames[0].0).clone());
            }
        }
        let missing = || crate::scan::missing("xdg-desktop-portal / spectacle / gnome-screenshot / grim / scrot");
        crate::desktop::capture_screen(matches!(what, 1 | 2)).map_err(|error| error.unwrap_or_else(missing))
    }

    #[cfg(test)]
    #[test]
    fn desktops_are_known_by_their_names() {
        for (names, desktop) in [
            ("ubuntu:GNOME", Desktop::Gnome),
            ("X-Cinnamon", Desktop::Cinnamon),
            ("MATE", Desktop::Mate),
            ("KDE", Desktop::Kde),
            ("XFCE", Desktop::Xfce),
            ("Budgie:GNOME", Desktop::Gnome),
            ("sway", Desktop::Other),
        ] {
            assert_eq!(Desktop::of(names), desktop, "{names}");
        }
        let settings = "[Containments][1][Wallpaper][org.kde.image][General]\nFillMode=2\nImage=file:///home/me/a%20b.jpg\n\n[X]\n";
        assert_eq!(kde_wallpaper(settings).as_deref(), Some(Path::new("/home/me/a b.jpg")));
        assert_eq!(kde_wallpaper(&settings.replace("Image=", "Other=")), None);
    }

    #[cfg(test)]
    #[test]
    fn connected_drives_are_found() {
        let mounted = "/dev/sda2 / ext4 rw 0 0\n\
                       tmpfs /run/media tmpfs rw 0 0\n\
                       /dev/sdb1 /run/media/me/My\\040Stick vfat rw 0 0\n\
                       //nas/photos /mnt/nas cifs rw 0 0\n\
                       C:\\134 /mnt/c 9p rw 0 0\n\
                       none /mnt/wslg/doc ext4 rw 0 0\n\
                       /dev/sda1 /boot/efi vfat rw 0 0\n";
        assert_eq!(drives(mounted), ["/mnt/c", "/mnt/nas", "/run/media/me/My Stick"].map(PathBuf::from));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn printed_pictures_go_after_an_hour() {
        let dir = tempfile::tempdir().unwrap();
        let hours = |count: u64| std::time::SystemTime::now() - std::time::Duration::from_secs(count * 3600);
        let printed = || super::printed_file(dir.path()).unwrap().keep().unwrap().1;
        let (old, new) = (printed(), printed());
        let others = ["pixel-panel-banner.png", "pixel-panel-my picture 2026.png", "other.png"]
            .map(|name| dir.path().join(name));
        others.iter().for_each(|path| std::fs::write(path, "").unwrap());
        others.iter().chain([&old]).for_each(|path| crate::img::set_date(path, hours(2)));
        super::remove_printed(dir.path());
        assert!(!old.exists() && new.exists());
        assert!(others.iter().all(|path| path.exists()), "files of the person stay");
    }
}
