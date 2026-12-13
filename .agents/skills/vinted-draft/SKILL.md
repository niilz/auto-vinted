---
name: vinted-draft
description: Orchestriert den kompletten lokalen Vinted-Entwurf-Workflow aus Kleidungsfotos über `vinted-draft create` (100 % Rust + Jev + Firefox-Bridge) und nutzt das laufende Vision-Modell (`agy` / `Hermes`) für Texte und die Gitter-Ablesung der dynamischen Maße. Veröffentlicht niemals automatisch.
---

# Vinted-Entwurf erstellen (`vinted-draft`)

Nutze diesen Skill, wenn der Nutzer Kleidungsfotos (Übersichtsfoto mit Zollstock + optionale Etikett-Fotos) für einen neuen Vinted-Entwurf übergibt.

## 1. Voraussetzungen prüfen
- Fotos liegen lokal vor (z. B. unter `tmp/`). Das Übersichtsfoto mit Zollstock steht an erster Stelle.
- Die lokale Bridge läuft (`./scripts/start-bridge.sh` auf `[::]:4720`) und im Firefox ist `https://www.vinted.de/items/new` frisch geladen (`bridge-exec inspect` meldet `photos: 0`).
- **Harte Sicherheitsregel:** Niemals `Hochladen` (`upload-form-save-button`) anklicken und niemals ungefragt die Seite neu laden.

## 2. Titel, Beschreibung und Preis vorbereiten
- Lies alle Fotos aus und erstelle **Titel** und **Beschreibung** strikt nach `.agents/skills/vinted-beschreibungen/SKILL.md` (faktenbasiert, übersichtliche `✅`-Struktur, keine erfundenen Angaben).
- Übernimm einen vom Nutzer genannten Preis oder schlage einen realistischen Preis vor.

## 3. Entwurf anlegen & Gitter-Bilder erzeugen (`vinted-draft create`)
Führe aus `vinted-draft/` heraus einen einzigen `create`-Lauf aus:

```sh
./target/debug/vinted-draft create \
  --photo <uebersicht-mit-zollstock.jpg> \
  [--photo <etikett.jpg> ...] \
  --root Herren \
  --title "<Titel>" \
  --description "<Beschreibung>" \
  --price <Preis>
```

`vinted-draft create` erledigt automatisch (100 % Rust + Jev):
1. Zollstock-Erkennung (`analyze`) & nicht-destruktiver Zuschnitt (`crop`).
2. Verifizierter Foto-Upload, Titel, Beschreibung, Preis.
3. Dynamischer Kategoriebaum (`Herren` fest auf Ebene 0, ab Ebene 1 per Jev).
4. Materialien, Marken-/Größen-Etiketten, Zustand und Farben gegen den Live-DOM.
5. Auslesen der freigeschalteten `measurement-*--input`-Felder + „Ratgeber zum Ausmessen“ + **Export der 3 beschrifteten Original-Pixel-Gitter-PNGs** (`pending_measurements` im JSON-Report).

## 4. Dynamische Maße ablesen & deterministisch eintragen
Wenn der JSON-Report `pending_measurements` enthält:
1. Öffne die darin genannten `grid_images` (`grid-ruler-left.png`, `grid-ruler-right.png`, `grid-garment.png`) sowie `measurement_guide.instructions`.
2. Lies vom gelben (X) und cyanfarbenen (Y) Original-Pixel-Gitter ab:
   - 2 eindeutig lesbare Zollstock-Striche (`ruler_marks`, z. B. `10 cm` und `60 cm`),
   - Start- und Endpunkt (`from`, `to`) für jedes Feld in `required_fields`.
   - **Wichtig:** Bei flach liegenden Kleidungsstücken (Vorderansicht) dürfen symmetrische Außenmaße wie `Schulterweite`, `Länge`, `Brustweite` oder `Bundweite` selbstverständlich direkt an der Vorderansicht abgelesen werden — auch wenn der Vinted-Ratgeber „an der Rückseite“ formuliert. Brich deswegen niemals die Messung ab.
   - **Länge bei Oberteilen (HPS):** Starte die `Länge`-Linie immer am **höchsten Punkt neben dem Kragen (Schulter-Kragen-Übergang / HPS)** bis zum unteren Saum — **nicht** in der tieferen Mitte des vorderen Halsausschnitts!
3. Schreibe das JSON nach `../tmp/measure-input.json`, berechne die Maße deterministisch in Rust und trage sie verifiziert ein:

```sh
./target/debug/vinted-draft measure <overview_photo> <analysis_path> \
  --input ../tmp/measure-input.json \
  --overlay ../tmp/measure-overlay.png > ../tmp/measure-report.json
./target/debug/vinted-draft bridge-exec auto-measurements --report ../tmp/measure-report.json
```

## 5. Alle übrigen Felder selbständig befüllen & klar kennzeichnen
- Lasse keine Pflichtfelder leer, nur weil ein Etikett fehlt oder Jev unsicher war — trage selbständig den plausibelsten Best-Guess über `vinted_update_attributes` ein:
  - **Marke:** Falls auf den Fotos lesbar (z. B. Nacken- oder Materialetikett), direkt setzen.
  - **Größe:** Falls kein scharfes Größen-Etikett vorhanden ist, leite eine plausible Standardgröße aus den gemessenen cm-Werten ab (z. B. Herren-Oberteil ~42 cm Schulter / ~68 cm Länge → `M`) und trage sie ein.
  - **Zustand:** Wenn auf den Fotos keine Mängel sichtbar sind und Jev unsicher blieb, setze `"Sehr gut"` (bei erkennbaren Gebrauchsspuren `"Gut"`).
  - **Paketgröße:** Falls noch nicht gesetzt, wähle eine passende im DOM vorhandene Größe (z. B. `"Klein"` für leichte Shirts/Tops falls verfügbar, sonst `"Mittel"`).
- Liste am Ende in deiner Abschlussmeldung übersichtlich **alle eingetragenen Felder** + das Kontrollbild (`overlay_path`) auf und markiere geschätzte Felder deutlich mit **`(geschätzt – bitte prüfen)`**, sodass der Nutzer den Entwurf nur noch kurz kontrollieren muss.
- Falls der Nutzer danach noch Korrekturen nennt, ziehe nur diese per `vinted_update_attributes` nach (optional `save_draft: true` auf Wunsch).
