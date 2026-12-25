# Was nur Pixel Panel im Setup hat. Ruft rust-pakete.yml aus DcBexter/rust-bausteine nach dem Installieren und nach dem Entfernen auf.
param([ValidateSet('installiert', 'entfernt')] $step, $dir)
$types = Test-Path 'HKCU:\Software\Classes\PixelPanel.jpg'
if ($step -eq 'installiert') {
  if (!(Test-Path "$dir\Plugins\pixel_panel_svg.dll")) { throw 'Plugin fehlt' }
  if (!$types -or !(Test-Path 'HKCU:\Software\Classes\PixelPanel.pdf') -or !(Test-Path 'HKCU:\Software\Classes\PixelPanel.mp4')) { throw 'Dateitypen nicht eingetragen' }
} elseif ($types) { throw 'Dateitypen nicht entfernt' }
