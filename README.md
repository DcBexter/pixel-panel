<!-- en: Fast image viewer for Windows and Linux -->
<h1 align="center"><img src="packaging/logo.png" alt="Pixel Panel" width="800"></h1>

<p align="center">
<a href="../../releases/latest"><img src="https://img.shields.io/github/v/release/DcBexter/pixel-panel?label=Version" alt="Version"></a>
<a href="../../actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/DcBexter/pixel-panel/ci.yml?branch=main&amp;label=Build" alt="Build"></a>
<a href="../../actions/workflows/github-code-scanning/codeql"><img src="https://img.shields.io/github/actions/workflow/status/DcBexter/pixel-panel/github-code-scanning%2Fcodeql?label=Sicherheit" alt="Sicherheit"></a>
<a href="../../releases"><img src="https://img.shields.io/github/downloads/DcBexter/pixel-panel/total?label=Downloads" alt="Downloads"></a>
<a href="https://ko-fi.com/DcBexter"><img src="https://img.shields.io/badge/Ko--fi-unterst%C3%BCtzen-FF5E5B?logo=kofi&amp;logoColor=white" alt="Ko-fi"></a>
</p>

<p align="center"><b>Schneller Bildbetrachter für Windows und Linux</b><br>
Zwölf Sprachen, erweiterbar mit Plugins, kostenlos und ohne Anmeldung</p>

Bilder, PDF, Videos und Musik ansehen, in Bildern zeichnen, sie zuschneiden, verbessern, umwandeln und viele auf einmal umbenennen. Papier kommt vom Scanner dazu.

## Herunterladen

- **Windows 10/11:** [Pixel-Panel-Setup.exe](../../releases/latest/download/Pixel-Panel-Setup.exe) herunterladen, starten und auf **Installieren** klicken. Beim ersten Mal fragt das Setup, ob nur für dich oder für alle Benutzer dieses Computers. Danach liegt das Programm auf dem Desktop und im Startmenü, in der Sprache von Windows. Am Ende öffnet sich auf Wunsch die Windows-Seite, auf der du Pixel Panel als Standard wählst. Windows verlangt das für jeden Dateityp einzeln; meist genügen .jpg, .jpeg, .png, .gif und .webp, dazu nach Wunsch .pdf, .mp4, .mp3 und andere. Warnt Windows vorher: „Weitere Informationen“ → „Trotzdem ausführen“.
- **Windows ohne Installation:** [Pixel-Panel.exe](../../releases/latest/download/Pixel-Panel.exe) herunterladen und starten. Die Plugins sind nur im Setup dabei.
- **Ubuntu ab 22.04, Debian ab 12:** [Pixel-Panel-Linux-amd64.deb](../../releases/latest/download/Pixel-Panel-Linux-amd64.deb) herunterladen und mit `sudo apt install ./Pixel-Panel-Linux-amd64.deb` installieren.
- **Fedora, openSUSE, Red Hat Enterprise Linux, AlmaLinux und Rocky Linux ab 9:** [Pixel-Panel-Linux-x86_64.rpm](../../releases/latest/download/Pixel-Panel-Linux-x86_64.rpm) herunterladen und mit `sudo dnf install ./Pixel-Panel-Linux-x86_64.rpm` installieren, in openSUSE mit `sudo zypper install --allow-unsigned-rpm ./Pixel-Panel-Linux-x86_64.rpm`.
- **Anderes Linux:** [Pixel-Panel-Linux-x86_64.tar.gz](../../releases/latest/download/Pixel-Panel-Linux-x86_64.tar.gz) entpacken und `bin/pixel-panel` starten.

## So geht’s

| Taste | Wirkung |
|---|---|
| Pfeil rechts / links, Leertaste / Rücktaste oder Mausrad | Nächstes / voriges Bild im Ordner |
| Mausrad in PDF und mehrseitigem TIFF | Durch die Seiten scrollen; zoomt das Mausrad, dann mit Strg |
| Bild ab / Bild auf | Nächste / vorige Seite |
| Eingabe | Ganzer Bildschirm |
| + / − / Strg+H | Größer / kleiner / Originalgröße |
| T | Miniaturen |
| Maus ziehen, dann Strg+Y | Zuschneiden |
| L / R | Nach links / rechts drehen |
| Strg+Umschalt+L / R | JPG-Datei verlustfrei drehen |
| Strg+R | Größe ändern |
| Umschalt+G | Farben ändern |
| F12 | Zeichnen: Pinsel, Linie, Pfeil, Rechteck, Ellipse, Füllen, Radierer |
| F9 | Text im Bild erkennen |
| G | Video oder Ton anhalten / abspielen |
| B | Viele Bilder umwandeln oder umbenennen |
| W | Diashow |
| S | Speichern unter |
| F1 | Alle Tasten, ein Klick auf eine Taste ändert sie; auch unter **Optionen → Einstellungen → Tastenbelegung** |

**Formate:** JPG, PNG, GIF, WebP, BMP, TIFF (auch mehrseitig), ICO, TGA, QOI und PNM. Nur zum Öffnen: DDS, EXR, HDR, Farbfeld, PDF, mit dem mitgelieferten Plugin SVG, dazu Videos (MP4, MOV, MKV, WebM, AVI …) und Ton (MP3, M4A, FLAC, WAV …).

**Kommandozeile:** `pixel-panel *.png /resize_long=1600 /convert=klein/*.jpg` wandelt ohne Fenster um. Alle Optionen zeigt `pixel-panel --help`. Windows findet das Programm nur mit seinem Ordner, nach dem Setup in der Eingabeaufforderung mit `"%LOCALAPPDATA%\Programs\Pixel Panel\Pixel-Panel.exe" --help`. PowerShell wartet nur mit einem `| Out-Host` am Ende auf das Ergebnis: `& "$env:LOCALAPPDATA\Programs\Pixel Panel\Pixel-Panel.exe" --help | Out-Host`.

## Gut zu wissen

- **Updates:** Gibt es eine neue Version, zeigt nach dem Start einmal ein Fenster, was neu ist, und installiert sie auf Wunsch. Danach führt der blaue Knopf oben rechts dorthin. Macht sie Probleme, führt **Hilfe → Über Pixel Panel → Andere Version …** zu jeder früheren zurück.
- **Plugins:** Weitere Formate und Effekte sind einzelne Dateien im Ordner `Plugins`. [So entsteht ein eigenes](plugins/README.md).
- **Video und Ton** spielt das System ab. Kann Windows eine Datei nicht abspielen, etwa ein Handyvideo in HEVC, bietet das Programm an, das kostenlose `libmpv` vom [mpv-Projekt](https://github.com/mpv-player/mpv) zu laden (53 MB, liegt danach im Ordner der Einstellungen). Für HEVC, AV1, VP9, MPEG-2 und Ogg führt ein zweiter Knopf zur Erweiterung im Microsoft Store. Linux braucht `libmpv` aus der Paketverwaltung.
- **Scannen** steht unter **Datei → Scannen**, mehrere Seiten lassen sich als eine TIFF-Datei speichern. Vorschau, Ausschnitt, Auflösung und Einzug stehen im Fenster dafür. Linux braucht `scanimage` (SANE).
- **Texterkennung** liest das ganze Bild oder die Auswahl, in Windows in den Sprachen, die dort eingerichtet sind. Linux braucht `tesseract` mit der eigenen Sprache, für Deutsch zum Beispiel `tesseract-ocr-deu`.
- **Drucken und Bildschirmfoto** nutzen unter Linux die Fenster des Desktops (`xdg-desktop-portal`). Fehlt ein Druckfenster, geht das Bild an den Standarddrucker.
- **JPG verlustfrei drehen** ändert nur die Angabe in der Datei, wie herum das Foto gehört. Die Bilddaten bleiben unberührt. Sehr alte Programme beachten diese Angabe nicht.
- **Aufnahmeort in Fotos:** Speichern und Umwandeln übernimmt die Kameradaten (EXIF) in JPG, PNG und WebP, bei Handyfotos oft auch den Ort der Aufnahme (GPS). Bevor du ein Foto weitergibst, schalte unter **Speichern unter** „Kameradaten behalten (EXIF)“ aus. Die Kommandozeile lässt sie mit `/noexif` weg. Das kleine Vorschaubild vom Stand vor der Änderung wird nie übernommen.
- **Datenschutz:** Bilder bleiben auf dem eigenen Computer. Ins Internet geht das Programm von selbst nur, um bei GitHub nach Updates zu suchen: beim Start, höchstens alle sechs Stunden. Das lässt sich unter **Hilfe → Über Pixel Panel** abschalten. Updates und `libmpv` lädt es nur, wenn du es willst. Im Ordner der Einstellungen merkt es sich auch die zuletzt benutzten Dateien und Ordner (unter **Datei** zu leeren) und das zuletzt gesetzte Hintergrundbild samt dem Ort des vorherigen. Von jedem gedruckten Bild bleibt eine Kopie im temporären Ordner, unter Linux nur, wenn das Druckfenster fehlt. Sie wird beim nächsten Drucken gelöscht, wenn sie mindestens eine Stunde alt ist. Kopien aus Versionen bis 0.6.0 (`pixel-panel-` und sechs Zeichen) bleiben dort liegen, du kannst sie selbst löschen.
- **Entfernen:** in Windows unter **Einstellungen → Apps**, in Ubuntu und Debian mit `sudo apt remove pixel-panel`, in Fedora mit `sudo dnf remove pixel-panel`, in openSUSE mit `sudo zypper remove pixel-panel`. Ohne Installation: `Pixel-Panel.exe --unregister` in der Eingabeaufforderung, im Ordner des Programms, nimmt die Dateitypen zurück, danach die Programmdatei löschen.
- **Einstellungen:** Sie liegen alle in einem Ordner und bleiben beim Entfernen erhalten: `%APPDATA%\Pixel Panel`, unter Linux `~/.config/pixel-panel`. Liegt eine `settings.json` neben dem Programm, benutzt es stattdessen dessen Ordner.

Die Bedienung orientiert sich an IrfanView. Pixel Panel ist ein eigenständiges Programm und steht mit IrfanView und dessen Autor in keiner Verbindung.

## Einblicke

<p align="center"><img src="packaging/bildschirm.png" alt="Sechs Urlaubsfotos als Miniaturen, links die Ordner" width="800"><br>
<b>Miniaturen</b><br>
Die Taste T zeigt den ganzen Ordner auf einen Blick, so findest du das richtige Bild sofort.</p>

---

[English](README.en.md) · [MIT-Lizenz](LICENSE) · [Lizenzen der Bibliotheken](../../releases/latest/download/LIZENZEN.txt) · [Fehler melden](../../issues) · [Sicherheitslücke melden](SECURITY.md) · [Mitentwickeln](CONTRIBUTING.md) · [Weitere Programme](https://dcbexter.github.io)
