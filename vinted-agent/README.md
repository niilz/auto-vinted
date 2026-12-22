# Vinted-Agent

Start und Kopplung: [Projektanleitung](../README.md). Der Agent nutzt `pi-durable` mit einem Vision-Modell. Die Modellkonfiguration erfolgt über `--provider`, `--model`, `--thinking` oder `VINTED_AGENT_PROVIDER`, `VINTED_AGENT_MODEL`, `VINTED_AGENT_THINKING`. `--prompt` ergänzt die Liste der Foto-IDs. Korrekturen können im laufenden Chat eingegeben werden; `exit` beendet ihn.

## Ablauf und Wiederaufnahme

Das mitgelieferte Userscript **1.3.0** installieren. Es enthält die Erkennung vorausgewählter Paketgrößen und unterstützt `--new-tab`. Ohne ausdrückliche Größenangabe bleibt die vorhandene Vinted-Auswahl erhalten. Ein bloßes „Empfohlen“-Badge zählt nicht als Auswahl. Vor dem Modellstart prüft der Agent das Browserprotokoll `draft-v2`, nicht die Versionsnummer. Ein expliziter `--price` hat Vorrang vor der Modellantwort. Bei einer abgelehnten Eingabe prüft Rust die Seite erneut und bearbeitet unabhängige Schritte weiter. Ein Verbindungsfehler, ein Seitenwechsel oder ein Vinted-Fehler stoppt den Lauf. Die Zeile `[Formularprüfung]` stammt vom Host, nicht vom Modell. Unklare Pflichtfelder werden vorsichtshalber aufgeführt.

Nach dem ersten Arbeitsgang kann der Host **bis zu zwei zusätzliche Modellrunden** für offene Felder anfordern. Die zweite setzt eine kleinere Zahl offener Punkte voraus. Diese Runden können Kosten verursachen. Es gibt keinen automatischen Neustart von `create` und keinen automatischen zweiten Upload.

Am Prompt `du>` kannst du direkt korrigieren. Wenn der Agent eine Kennung `draft-…` gemeldet hat, kannst du ihn auch mit `exit` beenden, **den Tab und die Bridge unverändert offen lassen** und mit derselben Fotofreigabe in derselben Reihenfolge fortsetzen:

```sh
./scripts/run-agent.sh --resume draft-ABC123 \
  --photo tmp/shirt.jpg --photo tmp/etikett.jpg
```

`draft-ABC123` durch die ausgegebene Kennung ersetzen. Für die Wiederaufnahme zählen die im ursprünglichen `create` verwendeten Fotos. Es wird kein `create` ausgeführt. Das ist unabhängig von der optionalen SQLite-Konversation. Eine vom Agenten gebundene Teilsitzung kann auch nach einem `create`-Fehler fortsetzbar sein. Erforderlich sind die gespeicherte Bindung, dieselbe Bridge und die bestätigten Fotoelemente. Unvollständige Uploads, fremde Formulare und geparkte Testtabs nicht übernehmen. Ein Browser-Reload, neu gerenderte Fotoelemente oder ein Bridge-Neustart können den Nachweis ungültig machen. Bei einer Sperre nach Absturz nicht blind die Sperrdatei entfernen.

## Einmaliger Testlauf ohne Terminal-Eingabe

Mit der [Firefox-Erweiterung für Testtabs](../firefox-tab-test/README.md) öffnet `--once --new-tab` ein neues Formular und lässt vorherige Entwürfe offen. Ohne `--new-tab` ein leeres, gekoppeltes Vinted-Formular bereitstellen, dann beispielsweise:

```bash
./scripts/run-agent.sh --once --photo tmp/cos-oberteil-mit-zollstock.jpg \
  --photo tmp/cos-material-label.jpg --price 18
```

`--once` startet genau einen neuen Entwurf, wartet einschließlich möglicher Korrekturrunden auf die Host-Prüfung und beendet sich ohne `du>`-Prompt. Der Agent startet nicht in einem belegten oder nicht bereiten Formular. Es gibt keinen Browser-Reset. Nur der Benutzer speichert oder veröffentlicht den Entwurf.

Ein neuer Test bekommt automatisch eine eigene SQLite-Datei unter `tmp/draft-test-runs/` (mit `--db` überschreibbar). Das SQLite-Transkript kann Bilder enthalten. Nach dem Lauf enthält die Zeile `[Run]` JSON mit Status, Draft-ID und Pfaden zur SQLite-Datei und zur Performance-Zusammenfassung. Exit-Code `0` bedeutet vom Host bestätigt, `2` bedeutet manuell zu prüfen, `1` bedeutet Start- oder Laufzeitfehler. Bei `--new-tab` kann das abschließende Parken des Tabs auch nach einem bestätigten Formular noch fehlschlagen. Deshalb zusätzlich zu `[Run]` den Exit-Code beachten. Ein Abbruch vor dem Agent-Start gibt nur die Fehlermeldung aus.

## Berechtigungen

| Tool | Zweck |
| --- | --- |
| `vinted_read_photo` | Vom Benutzer per `--photo` freigegebene Bilder und Rust-Gitter über `photo-N`/`grid-N` betrachten. |
| `vinted_inspect` | Aktuellen Formularzustand lesen. |
| `vinted_create` | Einmalig das Formular mit dem Rust-Workflow vorbereiten. |
| `vinted_form_field` | Nach der Kategoriewahl neu sichtbare Eingabefelder und Optionen anhand aktueller IDs oder Handles auswählen. Bei `<select>` den exakten Optionsnamen übergeben. |
| `vinted_measure_and_fill` | Messpunkte vom Gitter in cm umrechnen und Maße eintragen. |
| `vinted_choose_category` | Einen nummerierten Kategoriepfad prüfen und bei Erfolg den blockierten Rust-Workflow ohne erneuten Upload fortsetzen. |
| `vinted_update_attributes` | Marke, Größe, Zustand oder Paketgröße korrigieren. Bestätigte Attribute bleiben erhalten, wenn die Paketgröße nicht verfügbar ist; das Tool meldet dann die aktuellen Optionen. |

Keine allgemeine Shell, keine freien Dateizugriffe, kein Speichern oder Veröffentlichen. Schätzungen werden eingetragen und als Prüfhinweise ausgegeben. Angaben aus `confirmed` sind eine Zuordnung des Modells, kein unabhängiger Nachweis. Das tatsächliche Formular kontrollieren.

## Daten und Kosten

- Auch ohne Datenbank schreibt der Agent lokale Laufzeitdaten (siehe unten).
- Im interaktiven Betrieb ohne `--db` verbleibt die Unterhaltung im RAM. `--once` verwendet dagegen standardmäßig SQLite. Mit `--db tmp/agent.sqlite` können Chat, Bilddaten und Tool-Ergebnisse lokal persistieren. Die DB gibt nach einem Neustart keine früheren Dateiberechtigungen zurück und setzt keine Browseraktionen automatisch fort.
- Pi-OAuth wird aus `~/.pi/agent/auth.json` gelesen und bei Bedarf aktualisiert. Nur der Rust-Workflow `create` erhält Jev-Zugangsdaten aus der Umgebung. `.env` wird in `vinted-draft/` gesucht.
- Die Agent-Usage kommt aus dem Harness. Jev meldet separat Aufrufe, Laufzeit und verfügbare Ein-/Ausgabetokens. Für eine unverbindliche Kostenschätzung die eigenen Tarife in **Euro pro Million Tokens** als `JEV_INPUT_EUR_PER_MILLION` und `JEV_OUTPUT_EUR_PER_MILLION` in der Prozessumgebung setzen. Fehlende Usage wird nicht als kostenlos gerechnet.

## Kategoriesuche und Laufzeiten

Jev bewertet zunächst das aktuelle Menü. Bei Unsicherheit erkundet Rust bis zu zwei Zweige und zwei Ebenen voraus, ohne probeweise Endkategorien auszuwählen. Bei einer Sackgasse kann die Suche eine Ebene zurückgehen. Wenn Jev eine Option klar bevorzugt, aber die Passung knapp unter der Schwelle liegt, prüft es bei einer Endkategorie einmal gezielt den vollständigen Pfad. Bei einem Zweig wird dessen Untermenü-Suche priorisiert. Insgesamt höchstens vier live erkundete Untermenüs und zwei zusätzliche Vergleiche neben der gezielten Pfadprüfung; nach fünf Sekunden startet die Suche keine weitere Live-Erkundung (laufende Aufrufe können länger dauern). Die Bestätigungsschwelle bleibt bei 70 % für Passung und Auswahl. `tmp/drafts/category-cache/` speichert nur Menüpfade für 24 Stunden, keine Fotos oder Entscheidungen. Der Cache kann gelöscht werden. Vor dem Auswählen wird der Pfad live geprüft.

Bei verbleibender Unsicherheit erhält der Agent nummerierte Pfade, sofern vorhanden. Die automatische Fortsetzung gilt nur für den laufenden Entwurf. Eine abgebrochene Fortsetzung nicht blind wiederholen: `--resume` dient weiterhin zur Live-Prüfung und Einzelkorrektur.

Ab der Bindung an einen Entwurf werden die bis dahin gepufferten und alle folgenden Ereignisse in `events.jsonl` protokolliert. Keine Eingabetexte, Foto- oder DOM-Inhalte. `performance.json` fasst den letzten Agent-Prozess bis zur letzten Antwort zusammen. `--resume` beginnt eine neue `invocation` im gleichen Ereignisprotokoll. Zeiten in Millisekunden; Modellzeiten sind Beobachtungen aus `pi.live`, keine reine API-Latenz. Parallel laufende Aktionen überlappen sich. `cost_usd` und `tokens` betreffen nur das Agent-Modell und nur diese Prozessinvokation. Frühere SQLite-Turns werden nicht erneut als Kosten gezählt; neu verarbeitete Cache-Tokens zählen weiterhin.

```bash
# Aus dem Repository-Stamm: Läufe vergleichen und Kategorieentscheidungen ansehen.
jq -s 'sort_by(.at) | map({at,elapsed_ms,generations,tools,jev_calls,bridge_commands,image_ms,corrections})' tmp/drafts/draft-*/performance.json
jq 'select(.event | startswith("category."))' tmp/drafts/draft-ABC123/events.jsonl
```
