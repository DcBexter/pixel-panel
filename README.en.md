<h1 align="center"><img src="packaging/logo.png" alt="Pixel Panel" width="800"></h1>

<p align="center">
<a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/DcBexter/pixel-panel?label=Version" alt="Version"></a>
<a href="../../actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/DcBexter/pixel-panel/ci.yml?branch=main&amp;label=Build" alt="Build"></a>
<a href="../../actions/workflows/github-code-scanning/codeql"><img src="https://img.shields.io/github/actions/workflow/status/DcBexter/pixel-panel/github-code-scanning%2Fcodeql?label=Security" alt="Security"></a>
<a href="../../releases"><img src="https://img.shields.io/github/downloads/DcBexter/pixel-panel/total?label=Downloads" alt="Downloads"></a>
<a href="https://ko-fi.com/DcBexter"><img src="https://img.shields.io/badge/Ko--fi-support-FF5E5B?logo=kofi&amp;logoColor=white" alt="Ko-fi"></a>
</p>

<p align="center"><b>Fast image viewer for Windows and Linux</b><br>
Twelve languages, extensible with plugins, free and without sign-in</p>

View pictures, PDFs, videos and music, draw on pictures, crop, improve and convert them, and rename many at once. Paper can be scanned in too.

## Download

- **Windows 10/11:** Download [Pixel-Panel-Setup.exe](../../releases/latest/download/Pixel-Panel-Setup.exe), start it and click **Install**. The first time, the setup asks whether to install just for you or for all users of this computer. Afterwards the program is on the desktop and in the Start menu, in the language of Windows. At the end you can open the Windows page where you choose Pixel Panel as the default. Windows requires this for each file type separately; usually .jpg, .jpeg, .png, .gif and .webp are enough, plus .pdf, .mp4, .mp3 and others if you like. If Windows warns first: "More info" → "Run anyway".
- **Windows without installation:** Download [Pixel-Panel.exe](../../releases/latest/download/Pixel-Panel.exe) and start it. The plugins are only included in the setup.
- **Ubuntu 22.04 and newer, Debian 12 and newer:** Download [Pixel-Panel-Linux-amd64.deb](../../releases/latest/download/Pixel-Panel-Linux-amd64.deb) and install it with `sudo apt install ./Pixel-Panel-Linux-amd64.deb`.
- **Fedora, openSUSE, Red Hat Enterprise Linux, AlmaLinux and Rocky Linux 9 and newer:** Download [Pixel-Panel-Linux-x86_64.rpm](../../releases/latest/download/Pixel-Panel-Linux-x86_64.rpm) and install it with `sudo dnf install ./Pixel-Panel-Linux-x86_64.rpm`; on openSUSE use `sudo zypper install --allow-unsigned-rpm ./Pixel-Panel-Linux-x86_64.rpm`.
- **Other Linux:** Download [Pixel-Panel-Linux-x86_64.tar.gz](../../releases/latest/download/Pixel-Panel-Linux-x86_64.tar.gz), unpack it and start `bin/pixel-panel`.

## How to use it

| Key | Effect |
|---|---|
| Right / left arrow, Space / Backspace or mouse wheel | Next / previous picture in the folder |
| Mouse wheel in PDF and TIFF with several pages | Scroll through the pages; if the wheel zooms, with Ctrl |
| PgDn / PgUp | Next / previous page |
| Enter | Full screen |
| + / − / Ctrl+H | Larger / smaller / original size |
| T | Thumbnails |
| Drag with the mouse, then Ctrl+Y | Crop |
| L / R | Rotate left / right |
| Ctrl+Shift+L / R | Rotate a JPG file without loss |
| Ctrl+R | Change size |
| Shift+G | Change colours |
| F12 | Draw: brush, line, arrow, rectangle, ellipse, fill, eraser |
| F9 | Recognise text in the picture |
| G | Pause / play video or sound |
| B | Convert or rename many pictures |
| W | Slideshow |
| S | Save as |
| F1 | All keys; one click on a key changes it; also under **Options → Settings → Key bindings** |

**Formats:** JPG, PNG, GIF, WebP, BMP, TIFF (also multi-page), ICO, TGA, QOI and PNM. Open only: DDS, EXR, HDR, Farbfeld, PDF, SVG with the bundled plugin, plus videos (MP4, MOV, MKV, WebM, AVI …) and sound (MP3, M4A, FLAC, WAV …).

**Command line:** `pixel-panel *.png /resize_long=1600 /convert=small/*.jpg` converts without a window. `pixel-panel --help` shows all options. Windows finds the program only with its folder, after the setup in the command prompt with `"%LOCALAPPDATA%\Programs\Pixel Panel\Pixel-Panel.exe" --help`. PowerShell waits for the result only with `| Out-Host` at the end: `& "$env:LOCALAPPDATA\Programs\Pixel Panel\Pixel-Panel.exe" --help | Out-Host`.

## Good to know

- **Updates:** When a new version is available, a window shows once after the start what is new and installs it if you wish. After that the blue button at the top right leads there. If it causes problems, **Help → About Pixel Panel → Another version …** takes you back to any earlier one.
- **Plugins:** Further formats and effects are single files in the `Plugins` folder. [How to make your own](plugins/README.md).
- **Video and sound** are played by the system. If Windows cannot play a file, such as a phone video in HEVC, the program offers to download the free `libmpv` from the [mpv project](https://github.com/mpv-player/mpv) (53 MB; it is then stored in the settings folder). For HEVC, AV1, VP9, MPEG-2 and Ogg a second button leads to the extension in the Microsoft Store. Linux needs `libmpv` from the package manager.
- **Scanning** is under **File → Scan**; several pages can be saved as one TIFF file. Its window has the preview, the part to scan, the resolution and the document feeder. Linux needs `scanimage` (SANE).
- **Text recognition** reads the whole picture or the selection; on Windows it uses the languages installed there. Linux needs `tesseract` with your language, for example `tesseract-ocr-deu` for German.
- **Printing and screenshots** use the windows of the desktop on Linux (`xdg-desktop-portal`). Without a print window the picture goes to the default printer.
- **Rotating a JPG without loss** only changes the information in the file about which way up the photo goes. The picture data stays untouched. Very old programs ignore this information.
- **Where a photo was taken:** Saving and converting keeps the camera information (EXIF) in JPG, PNG and WebP, which for phone photos often includes the place (GPS). Before you pass a photo on, switch off “Keep the camera information (EXIF)” under **Save as**. The command line leaves it out with `/noexif`. The small preview that shows the picture before the change is never kept.
- **Privacy:** Pictures stay on your computer. By itself the program goes online only to look for updates on GitHub: at start, at most every six hours. You can switch that off under **Help → About Pixel Panel**. It downloads updates and `libmpv` only if you want it to. In the settings folder it also remembers the recently used files and folders (you can clear them under **File**) and the wallpaper you set last, along with where the one before it is. A copy of every printed picture stays in the temporary folder, on Linux only if there is no print window. It is deleted the next time you print, once it is at least an hour old. Copies from versions up to 0.6.0 (`pixel-panel-` and six characters) stay there; you can delete them yourself.
- **Removing:** on Windows under **Settings → Apps**; on Ubuntu and Debian with `sudo apt remove pixel-panel`; on Fedora with `sudo dnf remove pixel-panel`; on openSUSE with `sudo zypper remove pixel-panel`. Without installation: `Pixel-Panel.exe --unregister` in the command prompt, in the folder of the program, removes the file types, then delete the program file.
- **Settings:** They are all in one folder and stay when you remove the program: `%APPDATA%\Pixel Panel`, on Linux `~/.config/pixel-panel`. If there is a `settings.json` next to the program, it uses that folder instead.

The controls are modelled on IrfanView. Pixel Panel is an independent program and has no connection to IrfanView or its author.

## A closer look

<p align="center"><img src="packaging/bildschirm.png" alt="Six holiday photos as thumbnails, folders on the left" width="800"><br>
<b>Thumbnails</b><br>
The T key shows the whole folder at a glance, so you find the right picture immediately.</p>

---

[Deutsch](README.md) · [MIT License](LICENSE) · [Licenses of the libraries](../../releases/latest/download/LIZENZEN.txt) · [Report a bug](../../issues) · [Report a security issue](SECURITY.md) · [Contribute](CONTRIBUTING.md) · [More software](https://dcbexter.github.io/en/)
