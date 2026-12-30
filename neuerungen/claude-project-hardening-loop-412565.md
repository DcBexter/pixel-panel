## Neu

- **Plugins umziehen:** Das Programm lädt Plugins nur noch aus dem Ordner `Plugins`. Liegt bei dir eine Plugin-Datei direkt neben `Pixel-Panel.exe`, verschiebe sie in den Ordner `Plugins` daneben, sonst fehlt das Plugin nach dem Update. Die Plugins aus dem Setup liegen schon richtig.
- **Alle als einzelne Dateien speichern** ersetzt keine Dateien mehr, die es schon gibt.
- **Große PDF-Dateien** öffnen und blättern schneller und brauchen weniger Speicher.
- **TIFF:** Dateien mit vielen Seiten sind mehrfach so schnell gespeichert. Auch sehr viele Seiten füllen dabei nicht mehr den Speicher, egal ob du sie umwandelst oder nur eine Seite änderst.
- **Riesige Bilder und Animationen:** Reicht der Speicher nicht, kommt jetzt in den meisten Fällen eine verständliche Meldung. Von einer zu langen Animation siehst du den Anfang, ein übergroßes Farbprofil lässt das Programm weg.
- **Klare Meldungen:** Beim Umwandeln, beim Verbinden zu einer TIFF-Datei und auf der Kommandozeile steht da, was mit welcher Datei nicht stimmt.
- **Ordner ohne Leserecht** sehen nicht mehr leer aus: Übersicht, Suche und Kommandozeile nennen den Grund, ebenso die Dateilisten in den Dialogen.
- **Kleine Fenster:** Die Dialoge passen in jeder Sprache auch in ein sehr kleines Programmfenster, und in einem schmalen bleiben alle Menüs erreichbar.
- **Verständlichere Dialoge:** Auf den Knöpfen steht, was sie tun, zum Beispiel „Erstellen“ statt „OK“. Die Suche sagt „Nichts gefunden“, und unter „Plugins“ steht, in welchen Ordner sie gehören. „Alle Tasten zurücksetzen“ fragt vorher nach, und die Eingabetaste bricht es ab.
- **Lesen mit der Tastatur:** Durch die Hex-Ansicht und den Bericht nach dem Umwandeln kommst du mit Bild auf, Bild ab und den Pfeiltasten. Der Bericht steht in der Reihenfolge der Dateien.
- **Schneller** sind das Sortieren nach Aufnahmedatum und der Effekt „Regentropfen“ bei großer Stärke. Eine eigene Liste, etwa aus der Suche, hält beim Sortieren das Fenster nicht mehr an.
- **Speichern ohne Umweg:** Bilder mit den Endungen jpe, jfif, dib und pnm speicherst du jetzt direkt.
- **Eingefügte Dateiadressen** mit Leerzeichen oder Umlauten öffnen die Datei.
- **Dateigrößen und Megapixel** haben das Dezimalzeichen der Sprache, auch im Vollbild.
- **Kommandozeile:** `/noexif` speichert ohne Kameradaten, also auch ohne den Ort der Aufnahme. `/info` kommt auch mit vielen großen Dateien zurecht. Animationen mit beschädigten Bilddaten zeigt es an und endet mit 0; war schon das erste Bild beschädigt, kamen bisher ein Fehler und 1. Falsche Optionen werden in der Sprache des Programms gemeldet, und ein Ordner ohne Leserecht führt zu einem Fehlercode. Eine unbekannte Option mit einem Strich, etwa `-x`, gilt nicht mehr als Dateiname, sondern als Fehler. Lässt sich die Liste von `/info` nicht schreiben, endet das Programm mit 2.

## New

- **Move your plugins:** The program now loads plugins only from the `Plugins` folder. If you have a plugin file right beside `Pixel-Panel.exe`, move it into the `Plugins` folder next to it, or the plugin will be missing after the update. The plugins from the setup are in the right place already.
- **Save all as single files** no longer replaces files that are already there.
- **Large PDF files** open and turn pages faster and need less memory.
- **TIFF:** Files with many pages are saved several times as fast. Even very many pages no longer fill the memory, whether you convert them or change just one page.
- **Huge pictures and animations:** When there is not enough memory, you now get a clear message in most cases. Of an animation that is too long you see the beginning, and an oversized colour profile is left out.
- **Clear messages:** When converting, when joining into a TIFF file and on the command line you see what is wrong with which file.
- **Folders you may not read** no longer look empty: The overview, the search and the command line say why, and so do the lists of files in the dialogs.
- **Small windows:** The dialogs fit into a very small program window in every language, and in a narrow one every menu stays in reach.
- **Clearer dialogs:** Buttons say what they do, for example “Create” instead of “OK”. The search says “Nothing found”, and “Plugins” shows which folder they belong in. “Reset all keys” asks first, and Enter cancels it.
- **Reading with the keyboard:** Page Up, Page Down and the arrow keys lead through the hex view and the report after converting. The report follows the order of the files.
- **Faster** are sorting by date taken and the effect “Rain drops” at high strength. Sorting a list of your own, such as one from the search, no longer freezes the window.
- **Saving directly:** Pictures with the endings jpe, jfif, dib and pnm can now be saved without another name.
- **Pasted file addresses** with spaces or accented letters open the file.
- **File sizes and megapixels** use the decimal sign of the language, in full screen too.
- **Command line:** `/noexif` saves without the camera information, so also without the place where a photo was taken. `/info` copes with many large files too. It lists animations with damaged picture data and ends with 0; until now, damage in the first picture led to an error and 1. Wrong options are reported in the language of the program, and a folder that cannot be read leads to an error code. An unknown option with one dash, such as `-x`, is no longer taken for a file name but is an error. If the list of `/info` cannot be written, the program ends with 2.

## Für Entwickler

- `cargo run --release` lädt Plugins nur aus `target/release/Plugins`, siehe `plugins/README.md`. Entwicklungs-Builds finden sie weiter neben dem Programm.
- Jeder `unsafe`-Block braucht einen Kommentar `SAFETY`, Clippy prüft das (`undocumented_unsafe_blocks`).
- `SECURITY.md` beschreibt, wie man eine Datei eines Release mit der GitHub CLI prüft.
