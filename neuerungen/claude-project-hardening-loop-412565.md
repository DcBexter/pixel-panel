## Neu

- **Plugins umziehen:** Das Programm lädt Plugins nur noch aus dem Ordner `Plugins`. Liegt bei dir eine Plugin-Datei direkt neben `Pixel-Panel.exe`, verschiebe sie in den Ordner `Plugins` daneben, sonst fehlt das Plugin nach dem Update. Die Plugins aus dem Setup liegen schon richtig.
- **Alle als einzelne Dateien speichern** ersetzt keine Dateien mehr, die es schon gibt.
- **Große PDF-Dateien** öffnen und blättern schneller und brauchen weniger Speicher.
- **TIFF:** Dateien mit vielen Seiten sind mehrfach so schnell gespeichert. Auch sehr viele Seiten füllen dabei nicht mehr den Speicher, egal ob du sie umwandelst oder nur eine Seite änderst.
- **Zu große Bilder** führen zu einer verständlichen Meldung statt zum Absturz.
- **Klare Meldungen:** Beim Umwandeln, beim Verbinden zu einer TIFF-Datei und auf der Kommandozeile steht da, was mit welcher Datei nicht stimmt. Eine fehlerhafte Datei hält die anderen beim Umwandeln nicht auf.
- **Ordner ohne Leserecht** sehen nicht mehr leer aus. Übersicht, Suche, Dateilisten und Kommandozeile nennen den Grund.
- **Kleine Fenster:** Alle Dialoge passen in jeder Sprache auch in ein sehr kleines Programmfenster. Ist es schmal, bekommt die Menüleiste eine zweite Zeile, so bleiben alle Menüs erreichbar.
- **Verständlichere Dialoge:** Auf den Knöpfen steht, was sie tun, statt „OK“. „Neues Bild“ beschriftet Breite, Höhe und Farbe, die Suche sagt „Nichts gefunden“, und unter „Plugins“ steht, in welchen Ordner sie gehören. „Alle Tasten zurücksetzen“ fragt vorher nach.
- **Lesen mit der Tastatur:** Die Hex-Ansicht und der Bericht nach dem Umwandeln lassen sich mit Bild auf, Bild ab und den Pfeiltasten lesen. Der Bericht steht in der Reihenfolge der Dateien.
- **Schneller** sind das Sortieren nach Aufnahmedatum und der Effekt „Regentropfen“ bei großer Stärke. Beim Sortieren eigener Listen bleibt das Fenster bedienbar.
- **Speichern ohne Umweg:** Bilder mit den Endungen jpe, jfif, dib und pnm speicherst du jetzt direkt.
- **Eingefügte Dateiadressen** mit Leerzeichen oder Umlauten öffnen die Datei.
- **Dateigrößen und Megapixel** haben das Dezimalzeichen der Sprache.
- **Kommandozeile:** `/noexif` speichert ohne Kameradaten, also auch ohne den Ort der Aufnahme. Falsche Optionen werden in der Sprache des Programms gemeldet, `-V` zeigt die Version, und ein Ordner ohne Leserecht führt zu einem Fehlercode.

## New

- **Move your plugins:** The program now loads plugins only from the `Plugins` folder. If you have a plugin file right beside `Pixel-Panel.exe`, move it into the `Plugins` folder next to it, or the plugin will be missing after the update. The plugins from the setup are in the right place already.
- **Save all as single files** no longer replaces files that are already there.
- **Large PDF files** open and turn pages faster and need less memory.
- **TIFF:** Files with many pages are saved several times as fast. Even very many pages no longer fill the memory, whether you convert them or change just one page.
- **Pictures that are too large** lead to a clear message instead of a crash.
- **Clear messages:** When converting, when joining into a TIFF file and on the command line you see what is wrong with which file. When converting, a faulty file does not hold up the others.
- **Folders you may not read** no longer look empty. The overview, the search, the lists of files and the command line say why.
- **Small windows:** All dialogs fit into a very small program window in every language. When it is narrow, the menu bar takes a second line, so every menu stays in reach.
- **Clearer dialogs:** Buttons say what they do instead of “OK”. “New picture” labels width, height and colour, the search says “Nothing found”, and “Plugins” shows which folder they belong in. “Reset all keys” asks first.
- **Reading with the keyboard:** The hex view and the report after converting can be read with Page Up, Page Down and the arrow keys. The report follows the order of the files.
- **Faster** are sorting by date taken and the effect “Rain drops” at high strength. While your own lists are sorted, the window still reacts.
- **Saving directly:** Pictures with the endings jpe, jfif, dib and pnm can now be saved without another name.
- **Pasted file addresses** with spaces or accented letters open the file.
- **File sizes and megapixels** use the decimal sign of the language.
- **Command line:** `/noexif` saves without the camera information, so also without the place where a photo was taken. Wrong options are reported in the language of the program, `-V` shows the version, and a folder that cannot be read leads to an error code.

## Für Entwickler

- `cargo run --release` lädt Plugins nur aus `target/release/Plugins`, siehe `plugins/README.md`. Entwicklungs-Builds finden sie weiter neben dem Programm.
- Jeder `unsafe`-Block braucht einen Kommentar `SAFETY`, Clippy prüft das (`undocumented_unsafe_blocks`).
- `SECURITY.md` beschreibt, wie man eine Datei eines Release mit der GitHub CLI prüft.
