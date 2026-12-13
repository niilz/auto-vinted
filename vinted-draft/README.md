# vinted-draft

Lokaler Rust-Core und CLI für automatisierte Vinted-Entwürfe auf `https://www.vinted.de/items/new` — gesteuert über eine lokale HTTP-DOM-Bridge (`vinted-bridge/vinted-bridge.user.js`) und Jev (`typesafe-ai-sdk`, `jev-1.14.0`). **Veröffentlicht niemals automatisch** (`Hochladen` ist hart blockiert).

Siehe auch: [Architektur & Modulübersicht](ARCHITEKTUR.md) und [Sequenzdiagramm](../sequence-diagram.txt).

## Setup & Offline-Tests

```sh
cd vinted-draft
test -e .env || cp .env.example .env
# .env wird automatisch geladen (Prozessvariablen haben Vorrang):
cargo run -- check-config
cargo test --offline --locked --all-targets
cd .. && node --test vinted-bridge/*.test.js
```

Für Live-Jev-Aufrufe wird `TYPESAFE_API_KEY` (oder `JEV_API_KEY`) in `.env` oder der Umgebung benötigt.

## Standard-Workflow (End-to-End mit Firefox-Bridge)

### 1. Lokale Bridge starten
In einem Terminal (auch aus dem Devcontainer heraus mit freigegebenem Port `4720`):

```sh
cd vinted-draft
cargo run -- bridge --plan ../tmp/cos-fill-plan.json --addr [::]:4720 --out-dir ../tmp/vinted-dom
```

Im macOS-Firefox muss [`../vinted-bridge/vinted-bridge.user.js`](../vinted-bridge/vinted-bridge.user.js) (`v0.7.2`) in Violentmonkey aktiv und `https://www.vinted.de/items/new` geöffnet sein.

### 2. Kompletten Entwurf erstellen (`create`)
Ein einziger Befehl übernimmt Zollstock-Erkennung + lokalen Zuschnitt (`analyze` + `crop`), verifizierten Foto-Upload, Texte, dynamischen Kategoriebaum (`Herren` fest auf Ebene 0), Materialien, Marken-/Größen-Etiketten, Zustand, Farben, Auslesen von „Ratgeber zum Ausmessen“, späte Messung via `--measure-cmd` und optionales `Entwurf speichern`:

```sh
cd vinted-draft
cargo run -- create \
  --photo ../tmp/cos-oberteil-mit-zollstock.jpg \
  --photo ../tmp/cos-material-label.jpg \
  --root Herren \
  --title "COS Herren Langarmshirt in Dunkelgrün" \
  --description "…" \
  --price 18
```

- **Späte Messung via Rust-Koordinatengitter (`pending_measurements`):** Wenn kein `--measure-cmd` übergeben wird, liest `create` nach der Kategoriewahl alle freigeschalteten `measurement-*--input`-Felder + Vinteds „Ratgeber zum Ausmessen“ aus und rendert in reinem Rust (`src/measure/grid.rs`) 3 beschriftete Original-Pixel-Gitter-PNGs (`grid-ruler-left.png`, `grid-ruler-right.png`, `grid-garment.png`). Der laufende Agent (`agy` / `Hermes`) liest `{ ruler_marks, spans }` direkt ab und ruft `measure` + `bridge-exec auto-measurements` auf.
- **Optional `--measure-cmd`:** Für externe/automatisierte Mess-Provider weiterhin unterstützt (`{ photo, image_size, ruler_box, required_fields, measurement_guide }` auf `stdin` → `{ ruler_marks, spans }` auf `stdout`).
- **`--save-draft`:** Speichert optional als Entwurf (`upload-form-save-draft-button`). Ohne Flag bleibt das Formular ungespeichert zur Prüfung im Browser offen.
- **JSON-Report (`stdout`):** Enthält alle verifizierten Felder sowie `warnings` für bewusst offen gelassene Angaben (z. B. fehlendes Größen-Etikett).

## Atomare Einzelbefehle (für Debugging & Agent-Nachbesserung)

Alle Schritte sind auch einzeln aufrufbar, ohne einen ganzen Lauf neu starten zu müssen:

```sh
# Bildanalyse, lokaler Zuschnitt & deterministische Messung (ohne Browser):
cargo run -- analyze ../tmp/foto.jpg > ../tmp/analysis.json
cargo run -- crop ../tmp/foto.jpg ../tmp/analysis.json --out ../tmp/cropped.jpg
cargo run -- measure ../tmp/foto.jpg ../tmp/analysis.json --input ../tmp/measure_input.json --overlay ../tmp/overlay.png

# Live-DOM-Einzelschritte gegen die laufende Bridge:
cargo run -- bridge-exec inspect [NOTE]
cargo run -- bridge-exec auto-category ../tmp/cropped.jpg --root Herren
cargo run -- bridge-exec auto-materials ../tmp/cropped.jpg ../tmp/label.jpg
cargo run -- bridge-exec auto-labels ../tmp/cropped.jpg ../tmp/label.jpg
cargo run -- bridge-exec auto-attributes ../tmp/cropped.jpg [--brand …] [--size …] [--condition …]
cargo run -- bridge-exec auto-measurements --report ../tmp/measure-report.json
cargo run -- bridge-exec package-size Mittel
cargo run -- bridge-exec save-draft
```

## Legacy / Fallback (macOS Computer-Use)

`gui-probe` und `gui-fill` stammen aus dem früheren macOS-Screenshot-/Klick-Ansatz und bleiben als Fallback im Code erhalten (`cargo test --locked --test gui_probe --test gui_fill`). Für den normalen Betrieb wird stattdessen die Violentmonkey-DOM-Bridge (`bridge` + `create`) verwendet.
