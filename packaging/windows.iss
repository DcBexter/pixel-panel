; ISCC /DVersion=0.1.0 packaging\windows.iss
; Ein Setup für alle Sprachen. Ohne Fragen: /SILENT oder /VERYSILENT, dazu /DIR="…", /LANG=de, /TASKS="desktopicon,…"
#ifndef Version
  #error Version fehlt: ISCC /DVersion=x.y.z
#endif
#define Exe "Pixel-Panel.exe"

[Setup]
AppId={{9C4E6B0F-2D7A-4C53-8E1B-6A5F0D93B7C2}
AppName=Pixel Panel
AppVersion={#Version}
AppPublisher=DcBexter
AppPublisherURL=https://github.com/DcBexter/pixel-panel
DefaultDirName={autopf}\Pixel Panel
DisableProgramGroupPage=yes
; ohne Administratorrechte in das eigene Konto, dort kann sich das Programm selbst aktualisieren
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=icon.ico
UninstallDisplayIcon={app}\{#Exe}
OutputDir=..\dist
OutputBaseFilename=Pixel-Panel-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
; meldet Windows die neuen Dateitypen
ChangesAssociations=yes
CloseApplications=yes
; die Sprache des Systems ist vorgewählt
ShowLanguageDialog=yes
UsePreviousLanguage=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "cs"; MessagesFile: "compiler:Languages\Czech.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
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
en.Default=Open pictures with Pixel Panel by default (Windows asks for one click)
cs.Default=Otevírat obrázky v Pixel Panel jako výchozí (Windows chce jedno kliknutí)
de.Default=Bilder standardmäßig mit Pixel Panel öffnen (Windows verlangt dafür einen Klick)
es.Default=Abrir las imágenes con Pixel Panel de forma predeterminada (Windows pide un clic)
fr.Default=Ouvrir les images avec Pixel Panel par défaut (Windows demande un clic)
it.Default=Apri le immagini con Pixel Panel per impostazione predefinita (Windows chiede un clic)
nl.Default=Afbeeldingen standaard met Pixel Panel openen (Windows vraagt om één klik)
pl.Default=Otwieraj obrazy domyślnie w Pixel Panel (Windows prosi o jedno kliknięcie)
pt.Default=Abrir imagens com o Pixel Panel por predefinição (o Windows pede um clique)
ru.Default=Открывать изображения в Pixel Panel по умолчанию (Windows попросит один щелчок)
tr.Default=Resimleri varsayılan olarak Pixel Panel ile aç (Windows tek tıklama ister)
uk.Default=Відкривати зображення в Pixel Panel за замовчуванням (Windows попросить одне клацання)

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"
Name: "thumbsicon"; Description: "{cm:ThumbsIcon}"; Flags: unchecked
Name: "browse"; Description: "{cm:BrowseTask}"

[Files]
Source: "..\target\release\pixel-panel.exe"; DestDir: "{app}"; DestName: "{#Exe}"; Flags: ignoreversion
Source: "..\target\release\pixel_panel_*.dll"; DestDir: "{app}\Plugins"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\target\LIZENZEN.txt"; DestDir: "{app}"; Flags: ignoreversion

[INI]
; das Programm beginnt in der Sprache, die hier gewählt wurde
Filename: "{app}\setup.ini"; Section: "Setup"; Key: "Language"; String: "{language}"

[Icons]
Name: "{autoprograms}\Pixel Panel"; Filename: "{app}\{#Exe}"
Name: "{autoprograms}\Pixel Panel – {cm:Thumbs}"; Filename: "{app}\{#Exe}"; Parameters: "--thumbs"
Name: "{autodesktop}\Pixel Panel"; Filename: "{app}\{#Exe}"; Tasks: desktopicon
Name: "{autodesktop}\Pixel Panel – {cm:Thumbs}"; Filename: "{app}\{#Exe}"; Parameters: "--thumbs"; Tasks: thumbsicon

[Registry]
Root: HKA; Subkey: "Software\Classes\Directory\shell\PixelPanel"; ValueType: string; ValueData: "{cm:Browse}"; Flags: uninsdeletekey; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Directory\shell\PixelPanel"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#Exe}"",0"; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Directory\shell\PixelPanel\command"; ValueType: string; ValueData: """{app}\{#Exe}"" ""%1"" --thumbs"; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Drive\shell\PixelPanel"; ValueType: string; ValueData: "{cm:Browse}"; Flags: uninsdeletekey; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Drive\shell\PixelPanel"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\{#Exe}"",0"; Tasks: browse
Root: HKA; Subkey: "Software\Classes\Drive\shell\PixelPanel\command"; ValueType: string; ValueData: """{app}\{#Exe}"" ""%1\"" --thumbs"; Tasks: browse

[Run]
; das Programm kennt seine Dateitypen selbst und trägt sie ein
Filename: "{app}\{#Exe}"; Parameters: "--register"; Flags: runhidden
; öffnet die Seite von Pixel Panel in den Windows-Einstellungen, dort steht „Als Standard festlegen“
Filename: "{app}\{#Exe}"; Parameters: "--defaults"; Description: "{cm:Default}"; Flags: nowait postinstall skipifsilent runasoriginaluser
Filename: "{app}\{#Exe}"; Description: "{cm:LaunchProgram,Pixel Panel}"; Flags: nowait postinstall skipifsilent unchecked

[UninstallRun]
Filename: "{app}\{#Exe}"; Parameters: "--unregister"; Flags: runhidden; RunOnceId: "Dateitypen"

[UninstallDelete]
Type: files; Name: "{app}\{#Exe}.alt"
Type: files; Name: "{app}\setup.ini"
