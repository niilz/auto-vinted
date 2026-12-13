---
name: vinted-draft
description: Orchestriert den kompletten lokalen Vinted-Entwurf-Workflow aus Kleidungsfotos über `vinted-draft create` (100 % Rust + Jev + Firefox-Bridge) und nutzt das laufende Vision-Modell (`agy` / `Hermes`) für Texte und die Gitter-Ablesung der dynamischen Maße. Veröffentlicht niemals automatisch.
---

# Vinted-Entwurf erstellen (`vinted-draft`)

Nutze diesen Skill, wenn der Nutzer Kleidungsfotos (Übersichtsfoto mit Zollstock + optionale Etikett-Fotos) für einen neuen Vinted-Entwurf übergibt.

## 1. Voraussetzungen prüfen
- Fotos liegen lokal vor (z. B. unter `tmp/`). Das Übersichtsfoto mit Zollstock steht an erster Stelle.
- Die lokale Bridge läuft (`vinted-draft bridge --plan ../tmp/cos-fill-plan.json --addr [::]:4720 --out-dir ../tmp/vinted-dom`) und im Firefox ist `https://www.vinted.de/items/new` frisch geladen (`bridge-exec inspect` meldet `photos: 0`).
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
3. Schreibe das JSON nach `../tmp/measure-input.json`, berechne die Maße deterministisch in Rust und trage sie verifiziert ein:

```sh
./target/debug/vinted-draft measure <overview_photo> <analysis_path> \
  --input ../tmp/measure-input.json \
  --overlay ../tmp/measure-overlay.png > ../tmp/measure-report.json
./target/debug/vinted-draft bridge-exec auto-measurements --report ../tmp/measure-report.json
```

## 5. Offene Felder melden & gezielt nachziehen
- Melde dem Nutzer die eingetragenen Felder, das Kontrollbild (`../tmp/measure-overlay.png`) und alle `warnings` (z. B. fehlende Größe oder unsicherer Zustand).
- Nachgereichte Angaben gezielt per atomarem Befehl ergänzen (ohne Neustart):
  - `bridge-exec auto-attributes --size <Größe> --condition "<Zustand>"`
  - `bridge-exec package-size <Klein|Mittel|Groß>`
  - optional auf Wunsch: `bridge-exec save-draft`
