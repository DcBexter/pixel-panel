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

- **CI** (`.github/workflows/ci.yml`): Format, Clippy und Tests auf Windows und Linux, bei jedem PR und bei Pushes auf `main`, die nicht nur Doku ändern.
- **Gemeinsamer Ablauf**: Die Schritte von CI und Release stehen in [rust-bausteine](https://github.com/DcBexter/rust-bausteine/tree/main/ablauf), auch der gemeinsame Teil des Setups. Hier steht nur, was Pixel Panel eigen ist, der Rest wird dort geändert.
- **SonarQube**: `pwsh tools/sonar.ps1`, braucht Docker und Node, läuft auf dem eigenen Rechner.
- **Renovate** sammelt Updates einmal im Monat. Sicherheitsupdates und neue Versionen von rust-bausteine kommen sofort oder nach einem Tag.

## Release

Änderungen sammeln sich auf `main`. Ein Release entsteht nur auf Zuruf, dabei vergibt der Ablauf die Nummer und den Tag:

```
gh workflow run release.yml -f veroeffentlichen=true
```

Was in einen PR gehört, steht in [AGENTS.md](AGENTS.md) und gilt für alle, nicht nur für Agenten. Nach dem Release wandern die Texte aus `neuerungen` nach `NEUERUNGEN.md`.

`release.yml` testet, baut, installiert und entfernt jedes Paket und veröffentlicht. Ohne `veroeffentlichen` macht der Workflow dasselbe zur Probe: `gh workflow run release.yml --ref <Branch>`.
