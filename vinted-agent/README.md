# Vinted-Agent

Start und Kopplung: [Projektanleitung](../README.md). Der Agent nutzt `pi-durable` mit einem Vision-Modell. Die Modellkonfiguration erfolgt über `--provider`, `--model`, `--thinking` oder `VINTED_AGENT_PROVIDER`, `VINTED_AGENT_MODEL`, `VINTED_AGENT_THINKING`. `--prompt` ergänzt die Liste der Foto-IDs. Korrekturen können im laufenden Chat eingegeben werden; `exit` beendet ihn.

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
