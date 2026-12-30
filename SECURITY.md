# Sicherheit

Sicherheitslücken bitte nicht als Issue melden, sondern vertraulich über
[Report a vulnerability](https://github.com/DcBexter/pixel-panel/security/advisories/new).
Hilfreich sind die Version, das Betriebssystem und die Schritte zum Nachstellen.

Korrekturen gibt es nur für die neueste Version.

## Eine heruntergeladene Datei prüfen

Zu jeder Datei eines Release gibt es einen signierten Nachweis, aus welchem Ablauf und Commit sie stammt. Die
[GitHub CLI](https://cli.github.com) prüft ihn, angemeldet mit `gh auth login`:

```
gh attestation verify Pixel-Panel-Setup.exe --repo DcBexter/pixel-panel --signer-repo DcBexter/rust-bausteine
```

`--signer-repo` ist nötig, weil der gemeinsame Release-Ablauf in
[rust-bausteine](https://github.com/DcBexter/rust-bausteine) liegt. Passt die Datei nicht, endet der Befehl mit einem Fehler.

---

Please report vulnerabilities privately through
[Report a vulnerability](https://github.com/DcBexter/pixel-panel/security/advisories/new),
not as a public issue. Only the latest version receives fixes.

## Check a downloaded file

Every file of a release has a signed record of the workflow and the commit it comes from. The
[GitHub CLI](https://cli.github.com) checks it, signed in with `gh auth login`:

```
gh attestation verify Pixel-Panel-Setup.exe --repo DcBexter/pixel-panel --signer-repo DcBexter/rust-bausteine
```

`--signer-repo` is needed because the shared release workflow is in
[rust-bausteine](https://github.com/DcBexter/rust-bausteine). When the file does not match, the command ends with an error.
