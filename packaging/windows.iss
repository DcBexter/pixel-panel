; ISCC /DVersion=0.1.0 packaging\windows.iss
; Der gemeinsame Teil liegt in https://github.com/DcBexter/rust-bausteine, hier steht nur, was Pixel Panel eigen ist.
; Auf dem eigenen Rechner vorher: git clone https://github.com/DcBexter/rust-bausteine .gemeinsam
#define Id "9C4E6B0F-2D7A-4C53-8E1B-6A5F0D93B7C2"
#define Name "Pixel Panel"
#define Programm "pixel-panel"
#define Exe "Pixel-Panel.exe"
#define StartFlags "unchecked"

[Run]
; das Programm kennt seine Dateitypen selbst und trägt sie im Konto der Person ein, auch wenn das Setup für alle mit einem
; anderen Konto läuft. Wer sonst noch am Computer arbeitet, wählt sie im Programm
Filename: "{app}\{#Exe}"; Parameters: "--register"; Flags: runhidden runasoriginaluser
; öffnet die Seite von Pixel Panel in den Windows-Einstellungen, dort wird jeder Dateityp einzeln gewählt
Filename: "{app}\{#Exe}"; Parameters: "--defaults"; Description: "{cm:Default}"; Flags: nowait postinstall skipifsilent runasoriginaluser

#include "..\.gemeinsam\installer\basis.iss"

[Setup]
; meldet Windows die neuen Dateitypen
ChangesAssociations=yes

[Languages]
Name: "cs"; MessagesFile: "compiler:Languages\Czech.isl"
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "nl"; MessagesFile: "compiler:Languages\Dutch.isl"
Name: "pl"; MessagesFile: "compiler:Languages\Polish.isl"
Name: "pt"; MessagesFile: "compiler:Languages\Portuguese.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"
Name: "uk"; MessagesFile: "compiler:Languages\Ukrainian.isl"

[CustomMessages]
en.Thumbs=Thumbnails
cs.Thumbs=Miniatury
de.Thumbs=Miniaturen
es.Thumbs=Miniaturas
fr.Thumbs=Miniatures
it.Thumbs=Miniature
nl.Thumbs=Miniaturen
pl.Thumbs=Miniatury
pt.Thumbs=Miniaturas
ru.Thumbs=Эскизы
tr.Thumbs=Küçük resimler
uk.Thumbs=Ескізи
en.ThumbsIcon=Create a desktop shortcut for the thumbnails too
cs.ThumbsIcon=Vytvořit na ploše také zástupce pro miniatury
de.ThumbsIcon=Auch für die Miniaturen eine Verknüpfung auf dem Desktop erstellen
es.ThumbsIcon=Crear también un acceso directo a las miniaturas en el escritorio
fr.ThumbsIcon=Créer aussi un raccourci vers les miniatures sur le Bureau
it.ThumbsIcon=Crea anche un collegamento alle miniature sul desktop
nl.ThumbsIcon=Ook voor de miniaturen een snelkoppeling op het bureaublad maken
pl.ThumbsIcon=Utwórz na pulpicie także skrót do miniatur
pt.ThumbsIcon=Criar também um atalho para as miniaturas no ambiente de trabalho
ru.ThumbsIcon=Создать на рабочем столе также ярлык для эскизов
tr.ThumbsIcon=Küçük resimler için de masaüstü kısayolu oluştur
uk.ThumbsIcon=Створити на робочому столі також ярлик для ескізів
en.Browse=Browse with Pixel Panel
cs.Browse=Procházet v Pixel Panel
de.Browse=Mit Pixel Panel durchsehen
es.Browse=Explorar con Pixel Panel
fr.Browse=Parcourir avec Pixel Panel
it.Browse=Sfoglia con Pixel Panel
nl.Browse=Bladeren met Pixel Panel
pl.Browse=Przeglądaj w Pixel Panel
pt.Browse=Explorar com o Pixel Panel
ru.Browse=Просмотреть в Pixel Panel
tr.Browse=Pixel Panel ile göz at
uk.Browse=Переглянути в Pixel Panel
en.BrowseTask=Add "Browse with Pixel Panel" to the menu of folders
cs.BrowseTask=Přidat „Procházet v Pixel Panel“ do nabídky složek
de.BrowseTask=„Mit Pixel Panel durchsehen“ in das Menü von Ordnern aufnehmen
es.BrowseTask=Añadir «Explorar con Pixel Panel» al menú de las carpetas
fr.BrowseTask=Ajouter « Parcourir avec Pixel Panel » au menu des dossiers
it.BrowseTask=Aggiungi "Sfoglia con Pixel Panel" al menu delle cartelle
nl.BrowseTask="Bladeren met Pixel Panel" toevoegen aan het menu van mappen
pl.BrowseTask=Dodaj „Przeglądaj w Pixel Panel” do menu folderów
pt.BrowseTask=Adicionar "Explorar com o Pixel Panel" ao menu das pastas
ru.BrowseTask=Добавить «Просмотреть в Pixel Panel» в меню папок
tr.BrowseTask=Klasör menüsüne "Pixel Panel ile göz at" ekle
uk.BrowseTask=Додати «Переглянути в Pixel Panel» до меню папок
en.Default=Open the Windows settings to choose Pixel Panel as the default for pictures (each file type separately)
cs.Default=Otevřít nastavení Windows a nastavit Pixel Panel jako výchozí pro obrázky (každý typ souboru zvlášť)
de.Default=Windows-Einstellungen öffnen, um Pixel Panel als Standard für Bilder zu wählen (jeder Dateityp einzeln)
es.Default=Abrir la configuración de Windows para elegir Pixel Panel como predeterminado para imágenes (cada tipo de archivo por separado)
fr.Default=Ouvrir les paramètres Windows pour choisir Pixel Panel par défaut pour les images (chaque type de fichier séparément)
it.Default=Apri le impostazioni di Windows per scegliere Pixel Panel come predefinito per le immagini (ogni tipo di file separatamente)
nl.Default=Windows-instellingen openen om Pixel Panel als standaard voor afbeeldingen te kiezen (elk bestandstype apart)
pl.Default=Otwórz ustawienia Windows, aby wybrać Pixel Panel jako domyślny dla obrazów (każdy typ pliku osobno)
pt.Default=Abrir as definições do Windows para escolher o Pixel Panel como predefinição para imagens (cada tipo de ficheiro em separado)
ru.Default=Открыть параметры Windows, чтобы выбрать Pixel Panel по умолчанию для изображений (каждый тип файлов отдельно)
tr.Default=Pixel Panel'i resimler için varsayılan seçmek üzere Windows ayarlarını aç (her dosya türü ayrı ayrı)
uk.Default=Відкрити параметри Windows, щоб вибрати Pixel Panel типовою програмою для зображень (кожен тип файлів окремо)

[Tasks]
Name: "thumbsicon"; Description: "{cm:ThumbsIcon}"; Flags: unchecked
Name: "browse"; Description: "{cm:BrowseTask}"

[Files]
Source: "..\target\release\pixel_panel_*.dll"; DestDir: "{app}\Plugins"; Flags: ignoreversion

[InstallDelete]
; bis 0.2.0 stand hier die im Setup gewählte Sprache
Type: files; Name: "{app}\setup.ini"

[Icons]
Name: "{autoprograms}\Pixel Panel – {cm:Thumbs}"; Filename: "{app}\{#Exe}"; Parameters: "--thumbs"
Name: "{autodesktop}\Pixel Panel – {cm:Thumbs}"; Filename: "{app}\{#Exe}"; Parameters: "--thumbs"; Tasks: thumbsicon

[Registry]
Root: HKA; Subkey: "Software\Classes\Directory\shell\PixelPanel"; ValueType: string; ValueData: "{cm:Browse}"; Flags: uninsdeletekey; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Directory\shell\PixelPanel"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#Exe}"",0"; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Directory\shell\PixelPanel\command"; ValueType: string; ValueData: """{app}\{#Exe}"" ""%1"" --thumbs"; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Drive\shell\PixelPanel"; ValueType: string; ValueData: "{cm:Browse}"; Flags: uninsdeletekey; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Drive\shell\PixelPanel"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#Exe}"",0"; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Drive\shell\PixelPanel\command"; ValueType: string; ValueData: """{app}\{#Exe}"" ""%1\"" --thumbs"; Tasks: browse

[UninstallRun]
Filename: "{app}\{#Exe}"; Parameters: "--unregister"; Flags: runhidden; RunOnceId: "Dateitypen"
