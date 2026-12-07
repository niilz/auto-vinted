# vinted-draft

Lokaler Rust-Core für Vinted-Entwürfe. `check-config` und die Tests laufen offline. Kein Browserzugriff, keine Veröffentlichung.

Vom Repository-Stamm aus:

```sh
cd vinted-draft
test -e .env || cp .env.example .env
# Die CLI liest Prozessvariablen. Nur die eigene, vertrauenswürdige .env laden:
(set -a; . ./.env && cargo run -- check-config)
cargo test
```

Ohne `.env` funktioniert `cargo run -- check-config` ebenfalls. `RULER_LENGTH_CM` ist die sichtbare Referenzlänge in Zentimetern (Standard: 50). Die CLI prüft weder Schlüssel noch Erreichbarkeit von Diensten.

## Implementierungsstand

Der vollständige [Modulplan](ARCHITEKTUR.md) trennt die geplanten Verantwortlichkeiten. Heute ausführbar sind:

- `src/main.rs`: dünne CLI für Menschen und spätere Orchestratoren.
- `src/lib.rs`, `src/config.rs`: wiederverwendbarer Core mit validierter Konfiguration.
- `tests/config.rs`: isolierte CLI-Tests ohne lokale Schlüssel oder Netzwerk.

### Klassifikation eines Übersichtsbilds

`src/classification.rs` enthält die Taxonomie und die Entscheidungslogik als Rust-Bibliothek. Ein austauschbarer Anbieter liefert eine `Decision` je Auswahl: ausgewählte Bezeichnung, Wahrscheinlichkeit der Auswahl und Wahrscheinlichkeit, dass überhaupt eine Option passt. `classify` fragt nur bei bestätigter Gruppe nach passenden Untertypen und liefert bei Unsicherheit einen Prüfhinweis. Offline testen: `cargo test --test classification`.

Ein Live-Adapter und der CLI-Befehl `analyze FOTO` sind noch nicht verfügbar. Die Rust-Crate `typesafe-ai-sdk` 0.6.0 unterstützt Bilddaten, Choice und Noul. Die Anbindung an `classify` und der Test des tatsächlichen HTTP-Requests stehen noch aus.

### PoC 1a: Offline-Messung und Zuschnitt

Voraussetzung für Crop und Tests: ImageMagick 7 (`magick` im PATH). Im Paketordner lässt sich der Bildschritt ohne API und mit synthetischem Foto durchspielen:

```sh
mkdir -p ../tmp
magick -size 100x100 xc:white -fill gray -draw 'rectangle 0,0 99,9' -fill blue -draw 'rectangle 5,12 84,91' ../tmp/sample.png
cargo run --example replay_crop -- ../tmp/sample.png ../tmp/crop.png 0,0,100,10 5,12,85,92 10,5,10 70,5,40
```

Nach den Pfaden folgen Zollstock- und Kleidungsbox (`links,oben,rechts,unten`, Enden exklusiv), dann zwei Skalenstriche (`x,y,cm`). Alle Koordinaten beziehen sich auf das aufrecht orientierte Bild. Erwartung: ca. 40 × 40 cm Außenmaße und ein 100 × 90 px großes PNG. Bestehende Ausgaben werden nicht überschrieben. Die Skalenwerte sind hier **Testdaten**, keine OCR-Ergebnisse; `RULER_LENGTH_CM` wird nicht verwendet. Browser, Texterstellung und Orchestratoren sind noch nicht implementiert.
