## Neu in 0.19.0

- **Lange Animationen als GIF speichern** braucht viel weniger Speicher. Reicht er trotzdem nicht, kommt eine verständliche Meldung, statt dass das Programm abstürzt.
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
- **Setup für alle Benutzer (Windows):** Es fragt nicht mehr nach dem Ordner, das Programm kommt immer in den Programmordner von Windows. Bestehende Installationen bleiben, wo sie sind. Wer nur für das eigene Konto installiert, wählt den Ordner weiter selbst.
- **Updates:** Suchen und Laden enden sofort mit „Abbrechen“ oder Esc. In kleinen Fenstern bleiben alle Knöpfe sichtbar, nur der Text rollt.
- **Alles sortieren:** Bei Ordnern, Dateien, Dateitypen und Duplikaten sortiert jetzt jede Spalte. Im Terminal wechselt die Taste t die Spalte, und ein großes T dreht die Reihenfolge um.
- **Esc bricht ab:** Einlesen, Vergleichen und Löschen enden damit wie mit dem Knopf „Abbrechen“.
- **Duplikate sicherer löschen:** Kurz vor dem Löschen sieht das Programm nach, ob die Datei, die bleiben soll, noch da und unverändert ist. Sonst bleiben auch die anderen.
- **Duplikate suchen:** Das braucht weniger Speicher, und das Fenster stockt nicht mehr, wenn ein Ordner neu eingelesen wurde.
- **Bildschirmleser und Tastatur:** Fenster, Fortschritt und Spaltenköpfe haben einen Namen, Ergebnisse werden angesagt. Ein Rahmen oder eine farbige Linie zeigt, welcher Spaltenkopf oder welche Trennlinie gerade gewählt ist. Auf farbigen Knöpfen ist der Rahmen deutlicher.
- **Schmale Terminals:** Namen von Laufwerken und Ordnern bleiben lesbar, Meldungen enden nicht mehr mitten im Wort.
- **Cloud-Dateien und Verknüpfungen (Windows):** Das Programm erkennt sie jetzt auch dann immer, wenn es mit Administratorrechten ein ganzes Laufwerk einliest.
- **Kein endloses Warten:** Geht im Hintergrund etwas schief, sagt die Ansicht das und bleibt bedienbar.
- **Ungewöhnliche Namen:** Zeilenumbrüche und unsichtbare Zeichen für die Schreibrichtung erscheinen im Fenster als Ersatzzeichen.
- **Pakete installieren (Linux):** Wer die Frage nach dem Passwort schließt, bekommt keine Fehlermeldung mehr.
- **Einstellungen:** Sind sie ein Link auf eine Datei, die gerade fehlt, bleibt der Link beim Speichern erhalten.
- **Bildschirmleser:** Bei Kästchen, Knöpfen und Auswahlpunkten neben einer Beschriftung wird jetzt beides vorgelesen, die Beschriftung und der eigene Text. Ein Knopf, der ein Tastenkürzel zeigt, nennt also auch das Kürzel.

## New in 0.19.0

- **Saving long animations as GIF** needs much less memory. If there still is not enough, you get a clear message instead of a crash.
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
- **Setup for all users (Windows):** It no longer asks for the folder, the program always goes into the program folder of Windows. Existing installations stay where they are. If you install only for your own account, you still choose the folder.
- **Updates:** Searching and downloading stop at once with “Cancel” or Esc. In small windows all buttons stay visible, only the text scrolls.
- **Sort everything:** For folders, files, file types and duplicates every column can now be sorted. In the terminal the key t changes the column, and a capital T reverses the order.
- **Esc cancels:** It stops reading, comparing and deleting, just like the “Cancel” button.
- **Delete duplicates more safely:** Right before deleting, the program checks that the file you keep is still there and unchanged. If not, the others stay as well.
- **Look for duplicates:** This needs less memory, and the window no longer stalls after a folder was read again.
- **Screen readers and keyboard:** Windows, progress and column titles have a name, results are announced. A frame or a coloured line shows which column title or dividing line is chosen at the moment. On coloured buttons the frame is easier to see.
- **Narrow terminals:** Names of drives and folders stay readable, messages no longer end in the middle of a word.
- **Cloud files and links (Windows):** The program now always recognises them, also when it reads a whole drive with administrator rights.
- **No endless waiting:** If something goes wrong in the background, the view says so and still reacts.
- **Unusual names:** Line breaks and invisible characters for the writing direction appear as a substitute character in the window.
- **Installing packages (Linux):** Closing the question for the password no longer leads to an error message.
- **Settings:** If they are a link to a file that is missing at the moment, the link is kept when saving.
- **Screen readers:** For checkboxes, buttons and options beside a label, both are now read aloud: the label and their own text. So a button that shows a shortcut also says which one it is.

## Für Entwickler

- `cargo run --release` lädt Plugins nur aus `target/release/Plugins`, siehe `plugins/README.md`. Entwicklungs-Builds finden sie weiter neben dem Programm.
- Jeder `unsafe`-Block braucht einen Kommentar `SAFETY`, Clippy prüft das (`undocumented_unsafe_blocks`).
- `SECURITY.md` beschreibt, wie man eine Datei eines Release mit der GitHub CLI prüft.
- rust-bausteine v0.5.0.

## Neu in 0.18.2

- **Vorlesen unter Linux:** Fehlerhafte Nachrichten anderer Programme trennen nicht mehr die Verbindung zum Bildschirmvorleser und belegen nicht mehr übermäßig viel Speicher.
- Kleine Verbesserungen im Hintergrund

## New in 0.18.2

- **Screen readers on Linux:** Faulty messages from other programs no longer cut the connection to the screen reader or use up large amounts of memory.
- Small improvements behind the scenes

## Für Entwickler

- rust-bausteine v0.4.19.
- `zbus` 5.19.2 und `zvariant` 5.15.2 gegen RUSTSEC-2026-0740 und RUSTSEC-2026-0741.

## Neu in 0.18.1

- **Verbindung zum Desktop unter Linux:** Eine ungewöhnliche Nachricht eines anderen Programms stört Drucken, Bildschirmfotos, Hintergrundbild, „Im Ordner anzeigen“ und Bildschirmvorleser nicht mehr.
- **Gesperrte Ordner in Linux:** Verrät ein Ordner nur die Namen seiner Dateien, gilt er selbst als nicht lesbar. Bisher zählte jede Datei darin als eigener Ordner.
- **Duplikate gezielter suchen:** Die Suche lässt sich auf den gewählten Ordner beschränken, und die Funde lassen sich nach jeder Spalte sortieren.
- **Duplikate schneller markieren:** Im Fenster gibt es dafür ein Menü: alle bis auf die neueste oder die älteste, oder alle in einem bestimmten Ordner. Von jeder Datei bleibt eine übrig. Darüber steht, wie viele Dateien zu viel sind.
- **Gesperrte Ordner:** Die Ansicht sagt, wie viele Ordner sich nicht lesen ließen.
- **Löschfrage im Terminal:** Ein Ja zählt erst, wenn die ganze Frage zu sehen war. Ist das Terminal dafür zu klein, steht das da.
- **Netzlaufwerke:** Antwortet eines nicht, bleibt das Programm beim Einlesen trotzdem bedienbar.
- Wird beim Löschen inzwischen bekannt, dass von weiteren Duplikaten keines übrig bliebe, kommt die Frage noch einmal.

## New in 0.18.1

- **Connection to the desktop on Linux:** An unusual message from another program no longer disturbs printing, screenshots, the wallpaper, “Show in folder” and screen readers.
- **Locked folders on Linux:** If a folder only tells the names of its files, the folder itself counts as not readable. So far every file in it counted as a folder of its own.
- **Look for duplicates where it matters:** The search can be limited to the chosen folder, and what it finds can be sorted by every column.
- **Mark duplicates faster:** The window has a menu for it: all but the newest or the oldest, or all in a certain folder. One of each file stays. Above the list you see how many files are superfluous.
- **Locked folders:** The view says how many folders could not be read.
- **Question before deleting in the terminal:** A yes only counts once the whole question was on the screen. If the terminal is too small for that, it says so.
- **Network drives:** If one does not answer, the program still reacts while reading it.
- If it turns out in the meantime that none would be left of further duplicates, the question comes once more.

## Für Entwickler

- `zbus` 5.19.1 gegen RUSTSEC-2026-0724.

## Neu in 0.18.0

- **PDF und mehrseitiges TIFF:** Die Seiten stehen jetzt untereinander, und das Mausrad scrollt sanft hindurch. Zur nächsten Datei führt weiter die Leertaste. Zoomt dein Mausrad, dann scrollt es mit Strg.
- **Seitenvorschau und Scrollleiste:** Links zeigen kleine Seiten, wo du gerade bist, ein Klick führt zu jeder. Unter „Ansicht“ oder mit Alt+Umschalt+P blendest du sie aus. Rechts ist eine Scrollleiste für alle Seiten.
- **Bild auf und Bild ab:** Die Tasten wechseln jetzt die Seite statt der Datei. Zur nächsten Datei führen die Pfeiltasten und die Leertaste. Wer es anders will, ändert das in den Einstellungen unter „Tastenbelegung“.
- **Seiten einzeln:** Wer lieber eine Seite nach der anderen sieht, stellt das in den Einstellungen unter „Blättern“ ein. Das Mausrad geht dann am Rand einer Seite zur nächsten.
- **Änderungen bleiben:** Wechselst du die Seite, fragt das Programm vorher, ob du Änderungen speichern willst. Bisher gingen sie ohne Nachfrage verloren.
- **Schneller blättern:** Die Seiten vor und nach der gezeigten werden im Voraus geladen.

## New in 0.18.0

- **PDF and TIFF with several pages:** The pages are now one below the other, and the mouse wheel scrolls through them smoothly. The space bar still goes to the next file. If your wheel zooms, it scrolls with Ctrl.
- **Page previews and scroll bar:** Small pages at the left show where you are, and a click leads to any of them. Hide them under “View” or with Alt+Shift+P. A scroll bar at the right covers all pages.
- **PgUp and PgDn:** These keys now change the page and no longer the file. The arrow keys and the space bar go to the next file. If you prefer it differently, change it in the settings under “Key bindings”.
- **One page at a time:** If you prefer to see single pages, choose that in the settings under “Browsing”. The wheel then goes to the next page at the edge of a page.
- **Changes are kept:** When you go to another page, the program first asks whether to save your changes. So far they were lost without a question.
- **Faster pages:** The pages before and after the one shown are loaded in advance.

## Neu in 0.17.1

- **Alte Dateien:** In Windows stimmt die Uhrzeit von Dateien aus Sommern vor 1996 jetzt auch dann, wenn die Sommerzeit damals anders geregelt war.

## New in 0.17.1

- **Old files:** On Windows, the time of files from summers before 1996 is now right even where daylight saving time had other rules back then.

## Für Entwickler

- `jiff` statt `chrono`, das nicht mehr gepflegt wird (RUSTSEC-2026-0543).
- In `$T(…)` und `$U(…)` gelten die Formatzeichen von `jiff`: `%v` und `%+` gibt es nicht mehr, sie bleiben stehen.

## Neu in 0.17.0

- Kleine Verbesserungen im Hintergrund
- **Updates über das Setup:** Wurde das Programm in Windows mit dem Setup installiert, bringt ein Update jetzt alles mit, auch neue Menüpunkte und Verknüpfungen, und in den Windows-Einstellungen steht die richtige Version. Ihre Antworten von der ersten Installation gelten weiter. Gefragt wird nur, wenn eine Option neu dazukommt.
- **Für alle Benutzer:** Das Setup fragt beim ersten Mal, ob es nur für Sie oder für alle Benutzer dieses Computers installiert. Für alle braucht es Administratorrechte, auch bei jedem Update.

## New in 0.17.0

- Small improvements behind the scenes
- **Updates through the setup:** If the program was installed with the setup on Windows, an update now brings everything along, including new menu items and shortcuts, and the Windows settings show the right version. Your answers from the first installation still apply. You are only asked when there is a new option.
- **For all users:** The first time, the setup asks whether to install just for you or for all users of this computer. For all users it needs administrator rights, also for every update.

## Für Entwickler

- rust-bausteine v0.4.15.
- Das Setup trägt die Dateitypen auch dann im Konto der Person ein, wenn es für alle Benutzer installiert.

## Neu in 0.16.0

- **Symbolleiste:** Die Miniaturen haben jetzt einen eigenen Knopf. Ein zweiter Klick führt zurück zum Bild.

## New in 0.16.0

- **Toolbar:** The thumbnails now have a button of their own. A second click leads back to the picture.

## Neu in 0.15.1

- **Zoomen mit Strg und Mausrad:** Eine Raste zoomt jetzt genau eine Stufe, wie ohne Strg. Bisher zoomte das Bild danach noch ein Stück weiter.

## New in 0.15.1

- **Zoom with Ctrl and the wheel:** One notch now zooms exactly one step, as it does without Ctrl. So far the picture went on zooming a little.

## Neu in 0.15.0

- **Tastenbelegung:** Die Einstellungen (P) haben jetzt einen eigenen Tab „Tastenbelegung“. Dort stehen alle Befehle mit ihren Tasten, und ein Klick auf eine Taste ändert sie. Bisher ging das nur unter **Hilfe → Tasten und Maus** (F1), dort geht es weiterhin.
- **Mausbelegung:** Im selben Tab lässt sich jetzt wählen, was die Maus tut: Mausrad mit und ohne Strg, Ziehen mit der linken und rechten Taste, Klick in die Auswahl und Doppelklick.

## New in 0.15.0

- **Key bindings:** The settings (P) now have a tab of their own, “Key bindings”. It shows all commands with their keys, and a click on a key changes it. So far this was only possible under **Help → Keys and mouse** (F1), where it still works.
- **Mouse:** On the same tab you can now choose what the mouse does: the wheel with and without Ctrl, dragging with the left and the right button, a click into the selection and a double click.

## Neu in 0.14.0

- **Mausrad:** Das Mausrad kann jetzt auch ohne Strg zoomen. Einschalten lässt sich das in den Einstellungen unter „Blättern“, dann blättert es nicht mehr.

## New in 0.14.0

- **Mouse wheel:** The mouse wheel can now zoom without Ctrl too. It is switched on in the settings under “Browsing”; the wheel then no longer goes to the next picture.

## Neu in 0.13.0

- **Scannen unter Linux:** Vor dem Scannen öffnet sich jetzt ein Fenster wie unter Windows. Dort wählst du Scanner, Quelle, Farben, Auflösung und Papiergröße. Nach **Vorschau** ziehst du im Bild eine Auswahl auf und scannst nur diesen Teil. Aus dem Einzug kommen alle Seiten auf einmal.
- **Drucken unter Linux:** Es öffnet sich das Druckfenster des Desktops mit Drucker, Papier und Anzahl.
- **Bildschirmfoto unter Linux:** Es geht jetzt auch ohne ein zusätzliches Programm. Bildschirm oder Fenster wählst du bei Bedarf im Fenster des Desktops, statt dass immer alles aufgenommen wird.
- **Im Ordner zeigen unter Linux:** Die Datei ist im Dateimanager gleich markiert.
- **Hintergrundbild unter Linux:** Es geht jetzt auch mit Cinnamon, MATE und Xfce. Das vorherige Bild kommt auch in KDE zurück.
- **Übersicht unter Linux:** Links stehen auch USB-Sticks und andere verbundene Laufwerke.

## New in 0.13.0

- **Scanning on Linux:** A window like the one on Windows now opens before scanning. There you choose the scanner, source, colours, resolution and paper size. After **Preview** you draw a selection in the picture and scan only this part. The document feeder delivers all pages at once.
- **Printing on Linux:** The print window of the desktop opens, with the printer, paper and number of copies.
- **Screenshots on Linux:** They now work without an additional program. If needed, you choose the screen or window in the window of the desktop; before, everything was captured.
- **Show in folder on Linux:** The file is now marked in the file manager.
- **Wallpaper on Linux:** It now also works with Cinnamon, MATE and Xfce. The previous picture also comes back in KDE.
- **Overview on Linux:** USB sticks and other connected drives are listed at the left too.

## Neu in 0.12.0

- **Linux:** Das Programm läuft jetzt auch auf Red Hat Enterprise Linux, AlmaLinux und Rocky Linux ab Version 9.
- Kleine Verbesserungen im Hintergrund

## New in 0.12.0

- **Linux:** The program now also runs on Red Hat Enterprise Linux, AlmaLinux and Rocky Linux from version 9 on.
- Small improvements behind the scenes

## Neu in 0.11.0

- **Standardprogramm:** Pixel Panel lässt sich jetzt auch für PDF, Videos und Ton als Standard wählen und steht bei diesen Dateien unter „Öffnen mit“. Windows verlangt die Wahl weiter für jeden Dateityp einzeln. Unter Linux gilt „Als Standard für alle festlegen“ auch für die neuen Typen.
- **SVG:** Eine beschädigte oder bösartige SVG-Zeichnung beendet das Programm nicht mehr und beschäftigt es nicht mehr endlos, auch nicht in der Übersicht. Wie bei PDF zeichnen eigene Prozesse mit begrenztem Arbeitsspeicher und etwa einer Minute Zeit. Reicht das nicht, sagt eine Meldung das. Das gilt für alle Plugins, die Dateien öffnen.

## New in 0.11.0

- **Default program:** Pixel Panel can now be chosen as the default for PDF, videos and sound too, and is listed for these files under “Open with”. Windows still wants the choice for each file type separately. On Linux, “Make it the default for all” includes the new types.
- **SVG:** A damaged or malicious SVG drawing no longer ends the program or keeps it busy forever, not even in the overview. As with PDF, processes of their own draw it, with limited memory and about a minute of time. When that is not enough, a message says so. This holds for all plugins that open files.

## Neu in 0.10.0

- **PDF:** Eine beschädigte oder bösartige PDF zu öffnen, beendet das Programm nicht mehr, auch nicht in der Übersicht. Eigene Prozesse zeichnen die Seiten. Jeder bekommt höchstens 4 GB Arbeitsspeicher, weniger, wenn weniger frei ist, und für jede Seite etwa eine Minute. Reicht das nicht, sagt eine Meldung das, und alles andere läuft weiter.
- **Rückfragen:** Enter drückt nur noch den Knopf mit dem Fokus. Steht er auf „Abbrechen“, wird nichts gelöscht.
- **Schneller:** PNG-Dateien sind mehr als dreimal so schnell gespeichert. Hochkant aufgenommene Fotos laden schneller, und `--info` ist bei vielen Dateien etwa viermal so schnell.
- **Große Ordner:** Löschen und Verschieben vieler Dateien hält das Fenster nicht mehr an. Unter Windows sind Tausende Dateien sofort nach Datum oder Größe sortiert.
- **Übersicht:** Große Fotos erscheinen schneller und brauchen viel weniger Arbeitsspeicher. Der Ordnerbaum bleibt auch bei Tausenden Ordnern flüssig und zeigt einen versteckten Ordner, solange er offen ist.
- **Kommandozeile, bitte Skripte prüfen:** Falsche Werte wie `/page=99` bei drei Seiten sind jetzt Fehler und werden nicht mehr stillschweigend umgedeutet. `/page=1` speichert nur diese eine Seite, ohne `/page` bleiben alle. Die Ausgabe lässt sich in der Eingabeaufforderung umleiten, die Hilfe ist vollständig und kommt auch mit `-h`.
- **Datenschutz:** Gespeicherte Fotos enthalten kein kleines Vorschaubild vom Stand vor der Änderung mehr.
- **Sicher speichern:** Ein ersetztes Bild übersteht einen Stromausfall, und Verknüpfungen (Symlinks) bleiben bestehen. Dateien im Stapel zu ersetzen, dauert dadurch etwas länger, bei großen Fotos etwa ein Sechstel.
- **Stapel:** Das Original bleibt, wenn nicht alle Seiten oder Einzelbilder gespeichert wurden.
- **Kopieren und Verschieben:** Auf einem anderen Laufwerk bleibt nach einem Abbruch keine halbe Datei unter dem richtigen Namen zurück.
- **Sicherheit:** Aus dem Ordner des Programms werden nur noch Plugins (`pixel_panel_….dll`) geladen und keine anderen DLLs, aus dem Ordner der Bilder gar keine. SVG-Zeichnungen mit sehr vielen großen Ebenen oder Filtern erscheinen kleiner, statt den Arbeitsspeicher zu füllen.
- **Kleine Fenster:** Die Knöpfe eines Dialogs sind immer zu sehen, und für das Bild bleibt mehr Platz.
- **Tastatur:** Tab bleibt im Dialog. Pfeile und andere Tasten gehen auch, wenn ein Knopf den Fokus hat, und Esc beendet das Programm dann nicht mehr gleich. Die Taste I öffnet wieder die Informationen.
- **Meldungen:** Sie schließen sich nicht mehr von selbst und nennen alle betroffenen Dateien. Fehlt eine Datei, steht das da, statt dass sie endlos lädt.
- **Vorlesen:** Miniaturen, Ordner und Meldungen haben einen Namen. Text auf eigener Hintergrundfarbe ist besser lesbar.

## New in 0.10.0

- **PDF:** Opening a damaged or malicious PDF no longer ends the program, not even in the overview. Processes of their own draw the pages. Each gets at most 4 GB of memory, less when less is free, and about a minute for each page. When that is not enough, a message says so, and everything else goes on working.
- **Questions:** Enter only presses the button that has the focus. When that is “Cancel”, nothing is deleted.
- **Faster:** PNG files are saved more than three times as fast. Photos taken upright load faster, and `--info` is about four times as fast with many files.
- **Large folders:** Deleting and moving many files no longer freezes the window. On Windows, thousands of files are sorted by date or size at once.
- **Overview:** Large photos appear sooner and need far less memory. The folder tree stays smooth with thousands of folders and shows a hidden folder while it is open.
- **Command line, please check your scripts:** Wrong values such as `/page=99` with three pages are errors now and no longer silently changed. `/page=1` saves this one page only, without `/page` all of them stay. Output can be redirected in the command prompt, the help is complete and also comes with `-h`.
- **Privacy:** Saved photos no longer contain a small preview of the picture before the change.
- **Safe saving:** A replaced picture survives a power cut, and symbolic links stay links. Replacing files in a batch takes a little longer for it, about a sixth with large photos.
- **Batch:** The original stays when not all pages or frames were saved.
- **Copying and moving:** To another drive, an interruption no longer leaves half a file under the right name.
- **Security:** From the folder of the program only plugins (`pixel_panel_….dll`) are loaded and no other DLLs, from the folder of the pictures none at all. SVG drawings with a great many large layers or filters appear smaller instead of filling the memory.
- **Small windows:** The buttons of a dialog are always in sight, and more room is left for the picture.
- **Keyboard:** Tab stays in the dialog. The arrows and other keys also work while a button has the focus, and Esc no longer quits right away then. The I key opens the information again.
- **Messages:** They no longer close by themselves and name every file concerned. A missing file is reported instead of loading forever.
- **Reading aloud:** Thumbnails, folders and messages have a name. Text on your own background colour is easier to read.

## Neu in 0.9.0

- **Menüs:** Was eingeschaltet ist, hat jetzt ein farbig gefülltes Kästchen oder einen farbigen Punkt. Was ausgeschaltet ist, ist leer. Screenreader lesen den Zustand mit vor.
- **Fenster „Über“:** In kleinen Programmfenstern stehen die Knöpfe zum Schließen und zum Suchen nach Updates immer unten im Blick. Nur der Text darüber wird gescrollt.
- **Menüs:** Häkchen und Punkte sind deutlich zu erkennen. Was eingeschaltet ist, ist farbig gefüllt.

## New in 0.9.0

- **Menus:** What is on now has a box or a dot filled with colour, what is off an empty one. Screen readers say which it is.
- **The window "About":** In small program windows the buttons to close it and to look for updates always stay in sight at the bottom. Only the text above them scrolls.
- **Menus:** Check marks and dots are easy to see. What is on is filled with colour.

## Für Entwickler

- Release: Der PR mit den gesammelten Neuerungen wird wieder von selbst gemergt, und jede Datei bekommt einen signierten Nachweis, aus welchem Lauf sie stammt.

## Neu in 0.8.1

- **Dialoge mit der Tastatur:** Ein Dialog öffnet im ersten Eingabefeld oder auf seinem Hauptknopf, und die Eingabetaste drückt ihn. Fragt er, ob etwas endgültig gelöscht werden soll, liegt sie auf „Abbrechen“. Danach ist man wieder bei dem Knopf, von dem man kam.
- **Menüs mit der Tastatur:** Nach Eingabetaste oder Esc geht es mit Tab beim Menü weiter statt oben im Fenster.
- **Besser zu sehen und zu hören:** Eine geöffnete Auswahl behält ihren Rand, in Menüs ist Ausgewähltes deutlich hervorgehoben, der Balken beim Herunterladen zeigt auch, wie weit es noch ist, und Bildschirmleser nennen auch Kästchen in Zeilen ohne Beschriftung.
- **Klarere Hinweise beim Update:** Ist die Seite gestört, von der die Updates kommen, steht das jetzt da, statt nach der Internetverbindung zu fragen. Bricht eine Suche oder ein Update unerwartet ab, sagt das Fenster es verständlich.
- **Fenster „Über“, „Was ist neu?“ und „Andere Version installieren“:** Sie zeigen immer einen Scrollbalken, wenn es noch mehr zu sehen gibt, und ragen in sehr kleinen Programmfenstern nicht mehr über den Rand.
- **Einstellungen:** Sie werden auch dann gespeichert, wenn mehrere Fenster zugleich speichern und der Rechner stark ausgelastet ist.
- **Update bei mehreren Fenstern:** Lässt es sich nicht einspielen, weil noch ein anderes Fenster des Programms offen ist, steht das jetzt da, mit dem nächsten Schritt. Installieren zwei Fenster gleichzeitig, kommen sie sich nicht mehr in die Quere.
- **Update und Virenscanner:** Hält ein Virenscanner die neue Version kurz fest, wartet das Update, statt abzubrechen. Klappt es am Ende nicht, kommt die bisherige Version zurück, und wenn selbst das nicht geht, sagt das Fenster, dass man das Programm neu herunterladen muss.
- **„Über“ und „Was ist neu?“:** Sie bleiben offen, wenn man sie mit gehaltener Eingabetaste aus dem Menü öffnet. Schließt man sie mit der Tastatur, geht es dort weiter, wo man vorher war.
- **Update-Fenster mit der Tastatur:** Wer „Was ist neu?“ mit der Eingabetaste schließt und sie noch einmal drückt, installiert nicht mehr versehentlich die neue Version, deren Fenster gerade erschienen ist. Geht dieses Fenster nach dem Start auf, während man noch tippt, löst das ebenfalls nichts mehr aus: Außer Esc wirkt darin erst dann eine Taste, wenn man eine Sekunde lang nichts gedrückt hat.
- **Tastatur besser zu sehen:** Knöpfe und Kästchen, die man mit Tab oder den Pfeiltasten erreicht hat, haben jetzt einen deutlichen Rand, ebenso Einträge in aufgeklappten Auswahllisten und „Lizenztext anzeigen“ im Fenster „Über“. Links werden wie bisher unterstrichen.

## New in 0.8.1

- **Dialogs with the keyboard:** A dialog opens in its first field or on its main button, and Enter presses that button. When it asks whether to delete something for good, Enter means "Cancel". Afterwards you are back at the button you came from.
- **Menus with the keyboard:** After Enter or Esc, Tab goes on from the menu instead of from the top of the window.
- **Easier to see and hear:** An open choice keeps its border, what is selected in a menu stands out clearly, the bar of a download also shows how far it still has to go, and screen readers also name checkboxes in rows without a label.
- **Clearer messages when updating:** When the site the updates come from has a problem, the notice now says so instead of asking about the internet connection. If a search or an update breaks off unexpectedly, the window says so in plain words.
- **The windows "About", "What is new?" and "Install another version":** They always show a scroll bar when there is more to see, and in very small program windows they no longer reach beyond the edge.
- **Settings:** They are saved even when several windows save at once on a very busy computer.
- **Updating with several windows:** If an update cannot be installed because another window of the program is still open, the message now says so and names the next step. Two windows installing at the same time no longer get in each other's way.
- **Updates and virus scanners:** If a virus scanner holds the new version for a moment, the update waits instead of giving up. If it does not work out in the end, the version before comes back, and if even that fails, the window says that the program has to be downloaded again.
- **"About" and "What is new?":** They stay open when opened from the menu with Enter held down. Closed with the keyboard, they take you back to where you were.
- **Update windows with the keyboard:** Closing "What is new?" with Enter and pressing it once more no longer installs by accident the new version whose window has just appeared. If that window comes up after the start while you are still typing, this no longer sets anything off either: apart from Esc, no key works in it until you have pressed nothing for a second.
- **Keyboard easier to follow:** Buttons and checkboxes you reach with Tab or the arrow keys now have a clear border, and so do entries in open choice lists and "Show the licence text" in the window "About". Links are underlined as before.

## Für Entwickler

- rust-bausteine 0.4.11, dazu die zwei neuen Meldungen beim Update in allen elf Sprachen.

## Neu in 0.8.0

- Kleine Verbesserungen im Hintergrund

## New in 0.8.0

- Small improvements behind the scenes

## Für Entwickler

- Neuer Menüpunkt „Was ist neu?“ unter Hilfe. Er öffnet das Fenster aus `rust_bausteine::update` und lässt sich auch auf eine Taste legen.

## Neu in 0.7.2

- **Kleine Fenster:** Passt ein Menü nicht ins Fenster, verdeckt es die Menüleiste nicht mehr. Mausrad und Pfeiltasten rollen bis zum letzten Eintrag.
- Kleine Verbesserungen im Hintergrund

## New in 0.7.2

- **Small windows:** A menu that does not fit into the window no longer covers the menu bar. The mouse wheel and the arrow keys scroll to its last entry.
- Small improvements behind the scenes

## Neu in 0.7.1

- **Titelleiste:** Sie behält unter Windows ihre Farbe, auch wenn sich in Windows eine Einstellung ändert.
- **Updates:** Reißt die Verbindung ab, meldet das Programm es nach 15 Sekunden, statt bis zu einer halben Stunde zu warten.
- **Kleine Fenster:** Die Knöpfe im Über-Fenster werden nicht mehr abgeschnitten.
- **Ränder:** Leere Kästchen, Felder und Knöpfe heben sich deutlicher vom Hintergrund ab.
- **Schneller da, weniger Arbeitsspeicher:** Das Fenster öffnet sich schneller, und das Programm braucht deutlich weniger Arbeitsspeicher.
- Kleine Verbesserungen im Hintergrund
- **Neuerungen:** Die Stichworte im Update-Fenster sind fett und so schneller zu finden.
- **Vorlesen:** Wird das Fenster mit allen Versionen vorgelesen, nennt jeder Knopf seine Version.
- **Kleine Fenster:** Die Knöpfe im Über-Fenster werden nicht mehr abgeschnitten, und die Tabulatortaste rollt dort zu allem, was sie erreicht.
- **Fedora, openSUSE und Arch:** Dateinamen in weiteren Schriften, etwa Georgisch, erscheinen auch dort, wenn DejaVu installiert ist.

## New in 0.7.1

- **Title bar:** On Windows it keeps its colour, even when a setting changes in Windows.
- **Updates:** When the connection breaks off, the program says so after 15 seconds instead of waiting for up to half an hour.
- **Small windows:** The buttons of the About window are no longer cut off.
- **Borders:** Empty checkboxes, fields and buttons stand out more clearly from the background.
- **Opens faster, less memory:** The window opens faster, and the program needs much less memory.
- Small improvements behind the scenes
- **What is new:** The key words in the update window are bold and quicker to find.
- **Screen readers:** In the window with all versions, every button says which version it installs.
- **Small windows:** The buttons of the About window are no longer cut off, and the Tab key scrolls to everything it reaches there.
- **Fedora, openSUSE and Arch:** File names in further scripts such as Georgian show there too when DejaVu is installed.

## Neu in 0.7.0

- **Schneller:** große Bilder zoomen, viele Bilder nach ihrer Größe umbenennen, Füllen und Texthintergrund.
- **Das Fenster hängt nicht mehr**, wenn ein großer Ordner gelesen oder sortiert wird. Dauert das Laden länger, siehst du es.
- **Klare Meldungen** bei kaputten Bildern, ungültigen Namen und fehlenden Angaben. Die Statuszeile nennt jetzt auch eine kaputte Datei.
- **Schmales Fenster:** Die Werkzeugleiste ist jetzt ganz zu sehen.
- **Animierte Bilder** werden mit Strg+S nicht mehr durch ein Standbild ersetzt.
- **Nichts geht verloren:** Vor dem Verschieben fragt das Programm nach ungespeicherten Änderungen, und ein Bildschirmfoto bleibt da, wenn das Speichern fehlschlägt. Umbenennen und „Speichern unter“ ersetzen keine andere Datei ungefragt.
- **Mehrseitige TIFF-Dateien** behalten alle Seiten, wenn du sie wieder als TIFF speicherst oder umwandelst.
- **Videos und Musik** können nicht mehr von selbst Webadressen öffnen, die in der Datei stehen.
- **Dateien, die du während einer längeren Arbeit ins Fenster ziehst**, öffnen sich danach.
- **Kommandozeile:** `pixel-panel --version` zeigt die Version, falsche Angaben werden gemeldet.

## New in 0.7.0

- **Faster:** zooming large pictures, renaming many pictures by their size, filling and text background.
- **The window no longer freezes** when a large folder is read or sorted. If loading takes longer, you can see it.
- **Clear messages** for damaged pictures, invalid names and missing details. The status bar now names a damaged file too.
- **Narrow window:** the whole toolbar is now visible.
- **Animated pictures** are no longer replaced by a still picture when you press Ctrl+S.
- **Nothing gets lost:** before moving files the program asks about unsaved changes, and a screenshot stays when saving it fails. Renaming and "Save as" replace no other file without asking.
- **Multi-page TIFF files** keep all their pages when you save or convert them as TIFF again.
- **Videos and music** can no longer open web addresses named in the file by themselves.
- **Files you drop on the window during longer work** open afterwards.
- **Command line:** `pixel-panel --version` shows the version, and wrong input is reported.

## Neu in 0.6.0

- **Hinweis auf neue Versionen:** Gibt es eine neue Version, öffnet sich nach dem Start einmal ein Fenster dazu. Mit „Später“ schließt es sich, der blaue Knopf bleibt.
- **Einstellungen gehen nicht mehr verloren:** Ist die Datei beschädigt oder gesperrt, sagt das Programm Bescheid und überschreibt sie nicht.
- **Kästchen in Menüs:** Leere Kästchen und Auswahlpunkte sind in Menüs wieder zu sehen.
- Kleine Verbesserungen im Hintergrund

## New in 0.6.0

- **Notice about new versions:** When there is a new version, a window about it opens once after the start. “Later” closes it, and the blue button stays.
- **Settings no longer get lost:** If the file is damaged or locked, the program tells you and does not replace it.
- **Checkboxes in menus:** Empty checkboxes and option buttons can be seen in menus again.
- Small improvements behind the scenes

## Neu in 0.5.1

- **Tasten ändern:** **Hilfe → Tasten und Maus** (F1) zeigt jetzt alle Befehle mit ihren Tasten. Ein Klick auf eine Taste ändert sie, ein Befehl kann auch mehrere haben.
- **Schon vergeben?** Die Taste wechselt zum neuen Befehl, und das Fenster sagt, zu welchem sie bisher gehörte. Alles lässt sich zurücksetzen.

## New in 0.5.1

- **Change the keys:** **Help → Keys and mouse** (F1) now shows all commands with their keys. A click on a key changes it, and a command can have several.
- **Already in use?** The key moves to the new command, and the window says which one had it before. Everything can be reset.
