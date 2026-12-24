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

View pictures, PDFs, videos and music, draw on images, crop them, improve them, convert them and rename many at once. Paper comes in from the scanner.

## Download

- **Windows 10/11:** Download [Pixel-Panel-Setup.exe](../../releases/latest/download/Pixel-Panel-Setup.exe), start it and click **Install**. Afterwards the program is on the desktop and in the Start menu, in the language of Windows. At the end you can open the Windows page where you choose Pixel Panel as the default for images. Windows requires this for each file type separately; usually .jpg, .jpeg, .png, .gif and .webp are enough. If Windows warns first: "More info" → "Run anyway".
- **Windows without installation:** Download [Pixel-Panel.exe](../../releases/latest/download/Pixel-Panel.exe) and start it. The plugins are only included in the setup.
- **Ubuntu 22.04 and newer, Debian 12 and newer:** Download [Pixel-Panel-Linux-amd64.deb](../../releases/latest/download/Pixel-Panel-Linux-amd64.deb) and install it with `sudo apt install ./Pixel-Panel-Linux-amd64.deb`.
- **Fedora, openSUSE:** Download [Pixel-Panel-Linux-x86_64.rpm](../../releases/latest/download/Pixel-Panel-Linux-x86_64.rpm) and install it with `sudo dnf install ./Pixel-Panel-Linux-x86_64.rpm`; on openSUSE use `sudo zypper install --allow-unsigned-rpm ./Pixel-Panel-Linux-x86_64.rpm`.
- **Other Linux:** Download [Pixel-Panel-Linux-x86_64.tar.gz](../../releases/latest/download/Pixel-Panel-Linux-x86_64.tar.gz), unpack it and start `bin/pixel-panel`.

## Keys

| Key | Effect |
|---|---|
| Space / Backspace or mouse wheel | Next / previous picture in the folder |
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
| F1 | All keys; one click on a key changes it |

**Formats:** JPG, PNG, GIF, WebP, BMP, TIFF (also multi-page), ICO, TGA, DDS, EXR, HDR, QOI, PNM and Farbfeld, with the bundled plugin also SVG. View only: PDF, videos (MP4, MOV, MKV, WebM, AVI …) and sound (MP3, M4A, FLAC, WAV …).

**Command line:** `pixel-panel *.png /resize_long=1600 /convert=small\*.jpg` converts without a window. `pixel-panel --help` shows all options.

## Good to know

- **Updates:** When a new version is available, a blue button appears at the top right. One click shows what is new and installs it if you wish. If it causes problems, **Help → Install another version** takes you back to any earlier one.
- **Plugins:** Further formats and effects are single files in the `Plugins` folder. [How to make your own](plugins/README.md).
- **Video and sound** are played by the system. If Windows cannot play a file, such as a phone video in HEVC, the program offers to download the free `libmpv` from the [mpv project](https://github.com/mpv-player/mpv) (53 MB; it is then stored in the settings folder). For HEVC, AV1, VP9, MPEG-2 and Ogg a second button leads to the extension in the Microsoft Store. Linux needs `libmpv` from the package manager.
- **Scanning** is under **File → Scan**; several pages can be saved as one TIFF file. Linux needs `scanimage` (SANE) and uses the first scanner, one page at a time.
- **Text recognition** reads the whole picture or the selection; on Windows it uses the languages installed there. Linux needs `tesseract` with the language, for example `tesseract-ocr-deu` for German.
- **Rotating a JPG without loss** only changes the note in the file about which way the photo belongs up. The picture data stays untouched. Very old programs ignore this note.
- **Privacy:** Pictures stay on your computer. The program goes online only to look for updates on GitHub and, if you wish, to download `libmpv`. The update search can be switched off under **Help → About Pixel Panel**. Only the settings are stored. They also contain the recently opened files and folders, which can be cleared under **File**. Printed pictures are saved briefly as PNG in the temporary folder and are removed at the next print once they are an hour old.
- **Removing:** on Windows under **Settings → Apps**; on Ubuntu and Debian with `sudo apt remove pixel-panel`; on Fedora with `sudo dnf remove pixel-panel`; on openSUSE with `sudo zypper remove pixel-panel`. Without installation: `pixel-panel --unregister` removes the file types, then delete the program file.
- **Settings:** They are all in one folder and stay when you remove the program: `%APPDATA%\Pixel Panel`, on Linux `~/.config/pixel-panel`. If a `settings.json` lies next to the program, it uses that folder instead.

Pixel Panel follows the operation of IrfanView. It is an independent program and has no connection to IrfanView or its author.

## Insights

<p align="center"><img src="packaging/bildschirm.png" alt="Six holiday photos as thumbnails, folders on the left" width="800"><br>
<b>Thumbnails</b><br>
The T key shows the whole folder at a glance, so you find the right picture immediately.</p>

---

[English](README.en.md) · [MIT License](LICENSE) · [Licenses of the libraries](../../releases/latest/download/LIZENZEN.txt) · [Report a bug](../../issues) · [Report a security issue](SECURITY.md) · [Contribute](CONTRIBUTING.md) · [More programs](https://dcbexter.github.io)
