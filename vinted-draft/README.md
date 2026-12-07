# vinted-draft

Lokaler Rust-Core für Vinted-Entwürfe. `check-config` und die Tests laufen offline. Kein Browserzugriff, keine Veröffentlichung.

Vom Repository-Stamm aus:

```sh
cd vinted-draft
test -e .env || cp .env.example .env
# Die CLI lädt eine lokale .env automatisch (Prozessvariablen haben Vorrang):
cargo run -- check-config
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
cargo run -- analyze ../tmp/item1/uebersicht.jpg > ../tmp/item1/analysis.pending && mv ../tmp/item1/analysis.pending ../tmp/item1/analysis.json
```

stdout enthält nur das Ergebnis-JSON, stderr die Diagnose. `image_size` ist `[Breite,Höhe]` des aufrecht orientierten Originals. `ruler_box` und `garment_box` sind `[links,oben,rechts,unten]` in dessen Pixeln (Enden exklusiv). Ohne bestätigte Präsenz wird keine Box weitergegeben. `warnings` enthält maschinenlesbare Gründe, etwa `ruler_not_detected`, `category_unconfirmed` oder `no_safe_top_crop`. Das Kommando verändert das Bild nicht und behauptet keine Maße; Messung und Zuschnitt sind separate Schritte. Ein technischer Fehler liefert einen Fehlerstatus statt einer leeren Klassifikation.

Offline-Vertragstest mit echtem SDK, synthetischem Foto und lokalem HTTP-Server: `cargo test --locked --test jev_http`. Er testet **nicht** die Erkennungsqualität des Modells.

### Deterministische Maßberechnung aus Zollstock-Marken & Messpunkten

`measure FOTO ANALYSIS.json --input INPUT.json [--overlay PFAD]` rechnet zwei vom Vision-LLM/Agenten abgelesene Zollstock-Marken (`ruler_marks`) und beliebige gewünschte Messpunkt-Paare (`spans`) deterministisch in Zentimeter um (`src/measure/`, kein API-Aufruf, keine Bildverarbeitungs-Schwellwerte):

```sh
cargo run -- measure ../tmp/item1/uebersicht.jpg ../tmp/item1/analysis.json --input ../tmp/item1/measure_input.json --overlay ../tmp/item1/overlay.png
```

- **Eingabe (`INPUT.json`):** `ruler_marks` (zwei Marken `{"at": [x, y], "cm": 10.0, "space": "pixels" | "normalized"}`) und `spans` (beliebige Punktpaare `{"label": "…", "from": [x1, y1], "to": [x2, y2], "space": "pixels" | "normalized"}`, `space` standardmäßig `pixels`).
- **Validierung & Umrechnung:** Prüft Bildgröße gegen `analysis.json`, lehnt ungültige Marken oder Punktpaare mit Warnungen (`invalid_ruler_marks`, `invalid_points:<label>`) ab statt zu raten und rechnet `px_per_cm` sowie jedes Maß exakt über den euklidischen Abstand.
- **`--overlay PFAD` (`measure::overlay`):** Zeichnet Kalibrierungslinie (Cyan) und alle gemessenen Linien in ein PNG-Kontrollbild (überschreibt keine bestehenden Dateien).
- Offline-Tests: `cargo test --locked --test measure`.

### Dry-Run Computer-Use-Probe (`gui-probe`)

`gui-probe` prüft in einem einzigen gebündelten Jev-Aufruf einen Screenshot der Vinted-Oberfläche (nur lesend, **keine Klicks oder Tastatureingaben**):

```sh
# Auf macOS: 3 s Countdown (Browserfenster in den Vordergrund holen), Screenshot + Jev-Boxen + Kontrollbild:
cargo run -- gui-probe --capture --delay 3 --targets Titel,Beschreibung,Kategorie,Preis --overlay ../tmp/gui-probe-overlay.png

# Plattformunabhängig auf vorhandenem Screenshot:
cargo run -- gui-probe --image ../tmp/vinted-screen.png --targets Titel,Beschreibung,Kategorie,Preis --overlay ../tmp/gui-probe-overlay.png
```

- Prüft per Jev-`Noul`, ob eine Sicherheitsprüfung/CAPTCHA (`challenge_blocked`), eine Login-Maske (`login_required`) oder das Vinted-Inseratsformular (`form_ready`) sichtbar ist. Bei Blockade oder fehlendem Formular werden keine Ziel-Boxen weitergegeben.
- Lokalisiert alle angeforderten Felder in demselben Request (`Noul` + `Box`) und gibt Pixel-Boxen sowie Klick-Zentren (`center`) als JSON aus; `--overlay` zeichnet Boxen + Fadenkreuze ins Kontrollbild.
- Offline-Tests: `cargo test --locked --test gui_probe`.

### macOS Computer-Use Ausfüll-PoC (`gui-fill`)

`gui-fill` aktiviert den lokalen Browser (Standard: `Firefox`), lokalisiert alle noch offenen Felder je Viewport gebündelt per Jev (`Noul` + `Box`), rechnet Retina-Pixel automatisch in logische macOS-Koordinaten um, füllt Textfelder per Clipboard (`pbcopy` + `Cmd+A` / `Cmd+V`) aus und scrollt für noch nicht sichtbare Felder kontrolliert nach unten — ohne jemals zu speichern oder zu veröffentlichen:

```sh
# Zuerst sicher testen (aktiviert Browser + scrollt + lokalisiert, klickt & tippt aber noch nichts):
cargo run -- gui-fill --plan ../tmp/cos-fill-plan.json --dry-run

# Danach Textfelder wirklich eintragen (benötigt macOS Bedienungshilfen/Accessibility für das Terminal):
cargo run -- gui-fill --plan ../tmp/cos-fill-plan.json
```

- Bricht bei erkannter Sicherheitsprüfung (`challenge_blocked`) oder Login-Wand (`login_required`) sofort ab, bevor geklickt oder gescrollt wird.
- Offline-Tests (inkl. Retina-Umrechnung & Scroll-State-Machine): `cargo test --locked --test gui_fill`.

### Lokale DOM-Brücke (auch aus dem Devcontainer: `bridge`)

`bridge` startet einen SOP-/Header-geschützten lokalen HTTP-Server (`src/bridge.rs`, ohne manuelles Token-Kopieren), der mit dem Violentmonkey-Userscript unter [`../vinted-bridge/vinted-bridge.user.js`](../vinted-bridge/vinted-bridge.user.js) im normalen macOS-Firefox spricht:

```sh
cargo run -- bridge --plan ../tmp/cos-fill-plan.json --addr 0.0.0.0:4720
```

- Liefert den Plan (`GET /plan`) zum direkten Ausfüllen von Textfeldern aus dem Devcontainer heraus und speichert Live-DOM-Snapshots inkl. offener Dropdown-/Material-Checkbox-Optionen (`POST /dom`) unter `../tmp/vinted-dom/`.
- Offline-Tests: `cargo test --locked --test bridge`.

### PoC 1a: Offline-Messung und Zuschnitt

Die Bildverarbeitung (EXIF-Ausrichtung, Zuschnitt und PNG-Ausgabe ohne Metadaten) läuft direkt in Rust über die Crate `image`, ohne externes Bildprogramm. Im Paketordner lässt sich der Bildschritt ohne API und mit synthetischem Foto durchspielen:

```sh
mkdir -p ../tmp
python3 -c 'open("../tmp/sample.ppm","wb").write(b"P6\n100 100\n255\n" + b"\x80\x80\x80"*1000 + b"\x00\x00\xff"*9000)'
cargo run --example replay_crop -- ../tmp/sample.ppm ../tmp/crop.png 0,0,100,10 5,12,85,92 10,5,10 70,5,40
```

Nach den Pfaden folgen Zollstock- und Kleidungsbox (`links,oben,rechts,unten`, Enden exklusiv), dann zwei Skalenstriche (`x,y,cm`). Alle Koordinaten beziehen sich auf das aufrecht orientierte Bild. Erwartung: ca. 40 × 40 cm Außenmaße und ein 100 × 90 px großes PNG. Bestehende Ausgaben werden nicht überschrieben. Die Skalenwerte sind hier **Testdaten**, keine OCR-Ergebnisse; `RULER_LENGTH_CM` wird nicht verwendet. Browser, Texterstellung und Orchestratoren sind noch nicht implementiert.
