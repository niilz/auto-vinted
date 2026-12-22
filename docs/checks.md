# Entwicklung und Prüfungen

## Lokal

Voraussetzungen: aktuelles Rust stable mit `rustfmt` und `clippy`, Node.js 24+. ShellCheck wird lokal bei Fehlen mit Warnung übersprungen, in CI ist es Pflicht. Vom Projektverzeichnis aus:

```sh
npm --prefix vinted-agent ci --ignore-scripts
./scripts/check.sh
```

Das Skript prüft den Git-Artefakt-Guard (Fotos, SQLite, Tokens, `.env`-Dateien), relative Dateiziele in versionierten Markdown-Dateien (keine Abschnittsanker oder externen Links), Shellskripte, Rust-Formatierung, Clippy, Rust-Tests einschließlich der Benchmark- und Recorder-Beispiele, Prettier, TypeScript-Tests und die Firefox-Bridge. Die Browser-Integration startet das echte Debug-Binary mit temporärem HOME und einem zufälligen Loopback-Port. Firefox, Seiteninhalte und Modellantworten werden simuliert. Für den ersten Build werden Paketquellen oder ein vorbefüllter Cache benötigt.

Vor einem Commit: `cargo fmt --manifest-path vinted-draft/Cargo.toml` und `npm --prefix vinted-agent run format`.

## Abhängigkeiten

```sh
cargo install cargo-audit --version 0.23.0 --locked
cargo install cargo-deny --version 0.22.3 --locked
./scripts/check-dependencies.sh
```

Die Audits benötigen Netzwerkzugriff. `cargo audit --deny warnings` prüft RustSec und zurückgezogene Versionen, `cargo deny check advisories bans licenses sources` prüft Advisories, Lizenzen, Quellen und Abhängigkeitsregeln anhand von `vinted-draft/deny.toml`. Mehrere Versionen transitiver Pakete können als Warnungen auftreten. `npm audit` prüft den Lockfile des Agenten. Diese Prüfungen liefern Momentaufnahmen, keinen Sicherheitsnachweis.

## CI aktivieren

Die Konfiguration in [ci.yml.example](ci.yml.example) ist **nicht aktiv**. Zur Aktivierung mit einem dafür berechtigten GitHub-Konto die Vorlage als `.github/workflows/ci.yml` einchecken. Sie definiert Prüfungen bei Push auf `main`, Pull Requests, wöchentlich sowie auf manuellen Abruf. Es sind keine Vinted- oder Modellzugangsdaten erforderlich.
