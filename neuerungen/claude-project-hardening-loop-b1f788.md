## Neu

- **Rückfragen:** Enter drückt nur noch den Knopf mit dem Fokus. Steht er auf „Abbrechen“, wird nichts gelöscht.
- **Schneller:** PNG-Dateien sind mehr als dreimal so schnell gespeichert. Hochkant aufgenommene Fotos laden schneller, und `--info` ist bei vielen Dateien etwa viermal so schnell.
- **Große Ordner:** Löschen und Verschieben vieler Dateien hält das Fenster nicht mehr an. Unter Windows sind Tausende Dateien sofort nach Datum oder Größe sortiert.
- **Übersicht:** Große Fotos erscheinen schneller und brauchen viel weniger Arbeitsspeicher. Der Ordnerbaum bleibt auch bei Tausenden Ordnern flüssig und zeigt einen versteckten Ordner, solange er offen ist.
- **Kommandozeile, bitte Skripte prüfen:** Falsche Werte wie `/page=99` bei drei Seiten sind jetzt Fehler und werden nicht mehr stillschweigend umgedeutet. `/page=1` speichert nur diese eine Seite, ohne `/page` bleiben alle. Die Ausgabe lässt sich in der Eingabeaufforderung umleiten, die Hilfe ist vollständig und kommt auch mit `-h`.
- **Datenschutz:** Gespeicherte Fotos enthalten kein kleines Vorschaubild vom Stand vor der Änderung mehr.
- **Sicher speichern:** Ein ersetztes Bild übersteht einen Stromausfall, und Verknüpfungen (Symlinks) bleiben bestehen. Dateien im Stapel zu ersetzen, dauert dadurch etwas länger, bei großen Fotos etwa ein Sechstel.
- **Stapel:** Das Original bleibt, wenn nicht alle Seiten oder Einzelbilder gespeichert wurden.
- **Kopieren und Verschieben:** Auf einem anderen Laufwerk bleibt nach einem Abbruch keine halbe Datei unter dem richtigen Namen zurück.
- **Sicherheit:** Aus dem Ordner des Programms werden nur noch Plugins (`pixel_panel_….dll`) geladen und keine anderen DLLs, aus dem Ordner der Bilder gar keine. Viele präparierte PDF-Dateien werden abgelehnt, statt den Arbeitsspeicher zu füllen oder endlos zu rechnen, und zu aufwendige SVG-Zeichnungen erscheinen kleiner.
- **Kleine Fenster:** Die Knöpfe eines Dialogs sind immer zu sehen, und für das Bild bleibt mehr Platz.
- **Tastatur:** Tab bleibt im Dialog. Pfeile und andere Tasten gehen auch, wenn ein Knopf den Fokus hat, und Esc beendet das Programm dann nicht mehr gleich. Die Taste I öffnet wieder die Informationen.
- **Meldungen:** Sie schließen sich nicht mehr von selbst und nennen alle betroffenen Dateien. Fehlt eine Datei, steht das da, statt dass sie endlos lädt.
- **Vorlesen:** Miniaturen, Ordner und Meldungen haben einen Namen. Text auf eigener Hintergrundfarbe ist besser lesbar.

## New

- **Questions:** Enter only presses the button that has the focus. When that is “Cancel”, nothing is deleted.
- **Faster:** PNG files are saved more than three times as fast. Photos taken upright load faster, and `--info` is about four times as fast with many files.
- **Large folders:** Deleting and moving many files no longer freezes the window. On Windows, thousands of files are sorted by date or size at once.
- **Overview:** Large photos appear sooner and need far less memory. The folder tree stays smooth with thousands of folders and shows a hidden folder while it is open.
- **Command line, please check your scripts:** Wrong values such as `/page=99` with three pages are errors now and no longer silently changed. `/page=1` saves this one page only, without `/page` all of them stay. Output can be redirected in the command prompt, the help is complete and also comes with `-h`.
- **Privacy:** Saved photos no longer contain a small preview of the picture before the change.
- **Safe saving:** A replaced picture survives a power cut, and symbolic links stay links. Replacing files in a batch takes a little longer for it, about a sixth with large photos.
- **Batch:** The original stays when not all pages or frames were saved.
- **Copying and moving:** To another drive, an interruption no longer leaves half a file under the right name.
- **Security:** From the folder of the program only plugins (`pixel_panel_….dll`) are loaded and no other DLLs, from the folder of the pictures none at all. Many crafted PDF files are refused instead of filling the memory or calculating forever, and SVG drawings that take too much appear smaller.
- **Small windows:** The buttons of a dialog are always in sight, and more room is left for the picture.
- **Keyboard:** Tab stays in the dialog. The arrows and other keys also work while a button has the focus, and Esc no longer quits right away then. The I key opens the information again.
- **Messages:** They no longer close by themselves and name every file concerned. A missing file is reported instead of loading forever.
- **Reading aloud:** Thumbnails, folders and messages have a name. Text on your own background colour is easier to read.
