# Vinted-Agent

Start und Kopplung: [Projektanleitung](../README.md). Der Agent nutzt `pi-durable` mit einem Vision-Modell. Die Modellkonfiguration erfolgt über `--provider`, `--model`, `--thinking` oder `VINTED_AGENT_PROVIDER`, `VINTED_AGENT_MODEL`, `VINTED_AGENT_THINKING`. `--prompt` ergänzt die Liste der Foto-IDs. Korrekturen können im laufenden Chat eingegeben werden; `exit` beendet ihn.

## Ablauf und Wiederaufnahme

Ab Userscript **1.2.0** prüft der Agent vor dem Modellstart das Browserprotokoll. Ein expliziter `--price` hat Vorrang vor der Modellantwort. Bei einer abgelehnten Eingabe prüft Rust die Seite erneut und bearbeitet unabhängige Schritte weiter. Ein Verbindungsfehler, ein Seitenwechsel oder ein Vinted-Fehler stoppt den Lauf. Die Zeile `[Formularprüfung]` stammt vom Host, nicht vom Modell. Unklare Pflichtfelder werden vorsichtshalber aufgeführt.

Nach dem ersten Arbeitsgang kann der Host **bis zu zwei zusätzliche Modellrunden** für offene Felder anfordern. Die zweite setzt eine kleinere Zahl offener Punkte voraus. Diese Runden können Kosten verursachen. Es gibt keinen automatischen Neustart von `create` und keinen automatischen zweiten Upload.

Am Prompt `du>` kannst du direkt korrigieren. Wenn der Agent eine Kennung `draft-…` gemeldet hat, kannst du ihn auch mit `exit` beenden, **den Tab und die Bridge unverändert offen lassen** und mit derselben Fotofreigabe in derselben Reihenfolge fortsetzen:

```sh
./scripts/run-agent.sh --resume draft-ABC123 \
  --photo tmp/shirt.jpg --photo tmp/etikett.jpg
```

`draft-ABC123` durch die ausgegebene Kennung ersetzen. Für die Wiederaufnahme zählen die im ursprünglichen `create` verwendeten Fotos. Es wird kein `create` ausgeführt. Das ist unabhängig von der optionalen SQLite-Konversation. Die Wiederaufnahme funktioniert nur nach einem vollständigen Rust-Bericht (auch mit offenen Feldern) und bestätigten Fotos. Kein Übernehmen älterer Sitzungen, abgebrochener Uploads oder fremder Formulare. Ein Browser-Reload, neu gerenderte Fotoelemente oder ein Bridge-Neustart können den Nachweis ungültig machen. Bei einer Sperre nach Absturz nicht blind die Sperrdatei entfernen.

## Berechtigungen

| Tool | Zweck |
| --- | --- |
| `vinted_read_photo` | Vom Benutzer per `--photo` freigegebene Bilder und Rust-Gitter über `photo-N`/`grid-N` betrachten. |
| `vinted_inspect` | Aktuellen Formularzustand lesen. |
| `vinted_create` | Einmalig das Formular mit dem Rust-Workflow vorbereiten. |
| `vinted_form_field` | Nach der Kategoriewahl neu sichtbare Eingabefelder und Optionen anhand aktueller IDs oder Handles auswählen. Bei `<select>` den exakten Optionsnamen übergeben. |
| `vinted_measure_and_fill` | Messpunkte vom Gitter in cm umrechnen und Maße eintragen. |
| `vinted_update_attributes` | Marke, Größe, Zustand oder Paketgröße korrigieren. |

Keine allgemeine Shell, keine freien Dateizugriffe, kein Speichern oder Veröffentlichen. Schätzungen werden eingetragen und als Prüfhinweise ausgegeben. Angaben aus `confirmed` sind eine Zuordnung des Modells, kein unabhängiger Nachweis. Das tatsächliche Formular kontrollieren.

## Daten und Kosten

- Ohne `--db` verbleibt die Unterhaltung im RAM. Mit `--db tmp/agent.sqlite` können Chat, Bilddaten und Tool-Ergebnisse lokal persistieren. Die DB gibt nach einem Neustart keine früheren Dateiberechtigungen zurück und setzt keine Browseraktionen automatisch fort.
- Pi-OAuth wird aus `~/.pi/agent/auth.json` gelesen und bei Bedarf aktualisiert. Nur der Rust-Workflow `create` erhält Jev-Zugangsdaten aus der Umgebung. `.env` wird in `vinted-draft/` gesucht.
- Die Agent-Usage kommt aus dem Harness. Jev meldet separat Aufrufe, Laufzeit und verfügbare Ein-/Ausgabetokens. Für eine unverbindliche Kostenschätzung die eigenen Tarife in **Euro pro Million Tokens** als `JEV_INPUT_EUR_PER_MILLION` und `JEV_OUTPUT_EUR_PER_MILLION` in der Prozessumgebung setzen. Fehlende Usage wird nicht als kostenlos gerechnet.
