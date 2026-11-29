# vinted-draft

Lokaler Rust-Core für Vinted-Entwürfe. Der erste Meilenstein prüft nur die Konfiguration: keine Bildübertragung, kein Browserzugriff, keine Veröffentlichung.

Vom Repository-Stamm aus:

```sh
cd vinted-draft
cp .env.example .env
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

Im nächsten PoC soll ein Vision-Adapter Boxen liefern; ein separater Geometrie-/Crop-Schritt soll ohne Anbieter testbar bleiben. Box-Breite und -Höhe sind Außenmaße, keine Brustweite oder Innenbeinlänge. Browser, Texterstellung und Orchestratoren sind bewusst noch nicht implementiert.
