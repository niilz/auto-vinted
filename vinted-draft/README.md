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

`analyze FOTO` verwendet das Rust-SDK `typesafe-ai-sdk`. Der Aufruf dekodiert das Foto direkt in Rust (JPEG, PNG, WebP, PNM; kein externes Bildprogramm nötig) und sendet ein aufrecht orientiertes, verkleinertes JPEG ohne Metadaten an TypeSafe (Jev 1.14). Er benötigt `TYPESAFE_API_KEY` oder `JEV_API_KEY`. Kosten: eine Anfrage für Gruppe, Präsenz und Boxen; höchstens eine zweite für den Untertyp. Keine automatischen Wiederholungen und kein stiller Anbieterwechsel.

Bewusster **Live-Aufruf**, aus `vinted-draft/` (nicht Teil der Tests):

```sh
mkdir -p ../tmp/item1
(set -a; . ./.env && cargo run -- analyze ../tmp/item1/uebersicht.jpg) > ../tmp/item1/analysis.pending && mv ../tmp/item1/analysis.pending ../tmp/item1/analysis.json
```

stdout enthält nur das Ergebnis-JSON, stderr die Diagnose. `image_size` ist `[Breite,Höhe]` des aufrecht orientierten Originals. `ruler_box` und `garment_box` sind `[links,oben,rechts,unten]` in dessen Pixeln (Enden exklusiv). Ohne bestätigte Präsenz wird keine Box weitergegeben. `warnings` enthält maschinenlesbare Gründe, etwa `ruler_not_detected`, `category_unconfirmed` oder `no_safe_top_crop`. Das Kommando verändert das Bild nicht und behauptet keine Maße; Messung und Zuschnitt sind separate Schritte. Ein technischer Fehler liefert einen Fehlerstatus statt einer leeren Klassifikation.

Offline-Vertragstest mit echtem SDK, synthetischem Foto und lokalem HTTP-Server: `cargo test --locked --test jev_http`. Er testet **nicht** die Erkennungsqualität des Modells.

### PoC 1a: Offline-Messung und Zuschnitt

Die Bildverarbeitung (EXIF-Ausrichtung, Zuschnitt und PNG-Ausgabe ohne Metadaten) läuft direkt in Rust über die Crate `image`, ohne externes Bildprogramm. Im Paketordner lässt sich der Bildschritt ohne API und mit synthetischem Foto durchspielen:

```sh
mkdir -p ../tmp
python3 -c 'open("../tmp/sample.ppm","wb").write(b"P6\n100 100\n255\n" + b"\x80\x80\x80"*1000 + b"\x00\x00\xff"*9000)'
cargo run --example replay_crop -- ../tmp/sample.ppm ../tmp/crop.png 0,0,100,10 5,12,85,92 10,5,10 70,5,40
```

Nach den Pfaden folgen Zollstock- und Kleidungsbox (`links,oben,rechts,unten`, Enden exklusiv), dann zwei Skalenstriche (`x,y,cm`). Alle Koordinaten beziehen sich auf das aufrecht orientierte Bild. Erwartung: ca. 40 × 40 cm Außenmaße und ein 100 × 90 px großes PNG. Bestehende Ausgaben werden nicht überschrieben. Die Skalenwerte sind hier **Testdaten**, keine OCR-Ergebnisse; `RULER_LENGTH_CM` wird nicht verwendet. Browser, Texterstellung und Orchestratoren sind noch nicht implementiert.
