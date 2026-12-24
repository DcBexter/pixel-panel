# Entwickeln

Rust kommt über [rustup](https://rustup.rs), die Version steht in `rust-toolchain.toml`.

```
cargo run                 # starten
cargo test --workspace    # Tests, auch die der Plugins
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
```

Für Bilder der Oberfläche: `pixel-panel --screenshot bild.png`.

- **Übersetzen:** Jede Sprache ist eine Datei in `lang/`, Zeile für Zeile `Englisch=Übersetzung`. Fehlt ein Text oder passen die Platzhalter nicht, schlägt ein Test fehl. Eine Datei im Ordner `Languages` neben dem Programm ergänzt oder ersetzt Texte ohne neuen Build.
- **Plugins:** siehe [plugins/README.md](plugins/README.md).

## Prüfungen

- **CI** (`.github/workflows/ci.yml`): Format, Clippy und Tests auf Windows und Linux, bei jedem PR und Push auf `main`.
- **Gemeinsamer Ablauf**: Die Schritte von CI und Release stehen in [DcBexter/.github](https://github.com/DcBexter/.github/tree/main/rust), auch `linux.sh` und `lizenzen.py`. Hier steht nur, was Pixel Panel eigen ist, der Rest wird dort geändert.
- **SonarQube**: `pwsh tools/sonar.ps1`, braucht Docker und Node, läuft auf dem eigenen Rechner.
- **Renovate** sammelt Updates einmal im Monat. Sicherheitsupdates kommen sofort.

## Release

`version` in `Cargo.toml` erhöhen, `cargo check` ausführen (aktualisiert `Cargo.lock`), die Neuerungen in `packaging/neuerungen.md` unter „## Neu in X.Y.Z“ beschreiben und per PR nach `main` bringen. **Mit dem Merge geht die Version hinaus**, der Tag entsteht dabei von selbst.

`release.yml` testet, baut, installiert und entfernt jedes Paket (Windows, Ubuntu, Debian, Fedora, openSUSE) und veröffentlicht. Installierte Programme bieten die neue Version danach von selbst an. Von Hand gestartet macht der Workflow dasselbe ohne Veröffentlichung, sinnvoll nach Änderungen an `packaging/`: `gh workflow run release.yml --ref <Branch>`.

Neue Versionen der eigenen Bibliotheken ([egui-app-update](https://github.com/DcBexter/egui-app-update), [egui-look](https://github.com/DcBexter/egui-look)) bringt Renovate herein. Passt die Schnittstelle noch, erhöht es die Version des Programms gleich mit und merged nach grünen Prüfungen. Die Neuerungen kommen dann aus dem Release der Bibliothek.
