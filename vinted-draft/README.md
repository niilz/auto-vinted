# vinted-draft

Rust-Bibliothek und CLI für das Vinted-Formular. [Gesamtstart](../README.md) · [Modulplan](ARCHITEKTUR.md) · [Browser koppeln](../vinted-bridge/README.md).

Die folgenden Beispiele laufen aus `vinted-draft/`. `cargo run --locked -- --help` und `cargo run --locked -- create --help` zeigen alle Optionen. CLI und Agent sind alternative Bedienwege: in derselben Bridge-Sitzung nicht abwechseln.

## Formular vorbereiten

Nach dem Koppeln des leeren Formulars, ohne gleichzeitig laufenden Agenten:

```sh
cargo run --locked -- bridge-exec inspect
cargo run --locked -- create \
  --photo ../tmp/shirt.jpg --photo ../tmp/etikett.jpg \
  --root Herren --title 'Grünes Langarmshirt' \
  --description 'Grünes Langarmshirt mit Rundhalsausschnitt.' --price 18
```

Das erste Foto dient als Übersicht. Der erkannte Zollstock wird nach Möglichkeit lokal entfernt, ohne das Original zu überschreiben. `--overview` ermöglicht eine separate Messvorlage. Jev benötigt `TYPESAFE_API_KEY` oder `JEV_API_KEY` in der Umgebung oder der lokalen `.env`. Preise sind positive Eurobeträge mit maximal zwei Nachkommastellen.

Der JSON-Bericht auf stdout enthält die angewandten Werte, Warnungen und `session_dir`. Bei `pending_measurements` müssen die aufgeführten Gitterbilder abgelesen werden. Die verwendeten Pixel beziehen sich auf das ausgerichtete Original, nicht die skalierte Vorschau. Die CLI speichert keinen Entwurf; `draft_saved` bleibt aus Kompatibilitätsgründen `false`.

## Einzelne Schritte

```sh
cargo run --locked -- analyze ../tmp/shirt.jpg > ../tmp/analysis.json
cargo run --locked -- crop ../tmp/shirt.jpg ../tmp/analysis.json --out ../tmp/cropped.jpg
cargo run --locked -- grid ../tmp/shirt.jpg ../tmp/analysis.json --out-dir ../tmp/grid
cargo run --locked -- measure ../tmp/shirt.jpg ../tmp/analysis.json \
  --input ../tmp/points.json --overlay ../tmp/overlay.png > ../tmp/measure-report.json
cargo run --locked -- bridge-exec auto-measurements --report ../tmp/measure-report.json
```

Beispiel für `points.json` (durch Ablesungen aus dem **eigenen** Foto ersetzen):

```json
{
  "ruler_marks": [{"cm":10,"at":[100,40]}, {"cm":60,"at":[1100,40]}],
  "spans": [{"label":"Schulterweite","from":[180,350],"to":[1020,350]}]
}
```

`preview`, `crop`, `grid` und `measure` benötigen keine Modellverbindung. `preview` schreibt binäres JPEG statt JSON. `bridge-exec` nutzt die lokale HTTP-Bridge. Die früheren macOS-Screenshot-, Shell-Mess- und Speicherbefehle sind entfallen.
