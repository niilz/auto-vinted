# Architektur & Modulübersicht (`vinted-draft`)

`vinted-draft` automatisiert die Erstellung von Vinted-Entwürfen auf `https://www.vinted.de/items/new` über eine lokale HTTP-DOM-Bridge (`127.0.0.1:4720`) und ein Violentmonkey-Userscript im normalen Firefox. Der vollständige Ablauf ist in [`../sequence-diagram.txt`](../sequence-diagram.txt) dokumentiert.

**Sicherheitsprinzipien:**
- Veröffentlichen (`upload-form-save-button` / `Hochladen`) ist in Rust und im Userscript hart blockiert.
- Unbekannte Pflichtfelder (Größe, Zustand, Marke, Materialien, fehlende Maße) werden nicht geraten, sondern bleiben offen und erscheinen als Prüfhinweis im JSON-Report.
- Keine stillen Retries bei bezahlten API-Aufrufen und kein automatisches Neuladen bei Vinted-Fehlern.

## Aktive Module unter `src/`

| Modul | Zuständigkeit |
| --- | --- |
| `main.rs` | CLI-Einstieg (`create`, `bridge`, `bridge-exec`, `analyze`, `crop`, `measure`, `materials`, `check-config`). Maschinenlesbares JSON auf `stdout`, strukturierte Diagnose auf `stderr`. |
| `lib.rs` | Öffentliche Bibliotheksschnittstelle des Cores. |
| `config.rs` | Lädt `.env` und Prozessvariablen (`TYPESAFE_API_KEY` / `JEV_API_KEY`, `RULER_LENGTH_CM`). |
| `images.rs` | EXIF-korrekte Dekodierung (JPEG/PNG/WebP/PNM), Metadaten-Entfernung, Upload-Skalierung und nicht-destruktiver lokaler Zollstock-Zuschnitt (`crop_from_analysis`). |
| `classification.rs` | Geschlossene Basis-Taxonomie und Konfidenzregeln (`>= 0.7`) für die Grobanalyse. |
| `analysis.rs` | Jev-SDK-Adapter (`typesafe-ai-sdk`, `jev-1.14.0`): erkennt `ruler_box`, `garment_box`, Kategorie und Untertyp. |
| `bridge.rs` | Lokaler HTTP-Server (`BridgeServer`, SOP-/Header-geschützt ohne manuelles Token) + `BridgeClient` zur Steuerung von `vinted-bridge/vinted-bridge.user.js`. |
| `category.rs` | Einzel-Schritt-Kategorienavigation und DOM-Verifikation (`bridge-exec category`). |
| `category_tree.rs` | Dynamische Live-Kategoriebaum-Navigation: Ebene 0 deterministisch (`Herren`, 0 Jev-Calls), ab Ebene 1 Jev (`Noul` + `Choice`) bis zur bestätigten Endkategorie, inkl. Radix-Auto-Reopen bei Fokusverlust. |
| `materials.rs` | 3-Schritt-Materialerkennung: Etikett-Foto finden (`Noul` + `Box`), lokal zuschneiden (`12 %` Rand), gebündelte `Noul`-Batches gegen die live ausgelesenen `material-*`-Checkboxen, inkl. Auto-Reopen und Verifikation. |
| `labels.rs` | Gebündelter Marken- & Größen-Etikett-Scan (1 Jev-Call je Foto), lokaler Zuschnitt und Abgleich gegen Vinteds Live-Dropdown/Größenraster. |
| `attributes.rs` | Verifizierte Auswahl von Marke, Größe, Zustand (`ConditionChooser` / `JevConditionChooser`) und bis zu 2 Farben (`ColorChooser` / `JevColorChooser`, inkl. Auto-Reopen). |
| `measure/mod.rs` | Deterministische Maßstab-Kalibrierung (`px_per_cm` aus zwei `ruler_marks`) und euklidische Umrechnung beliebiger `spans` in cm (Pixel oder normalisiert, ohne CV-Heuristiken). |
| `measure/overlay.rs` | Rendert Kalibrierungs- und Messlinien als PNG-Kontrollbild (ohne Überschreiben). |
| `measure/grid.rs` | Rendert in reinem Rust (ohne Python/ImageMagick) beschriftete Original-Pixel-Koordinatengitter-PNGs (`grid-ruler-left.png`, `grid-ruler-right.png`, `grid-garment.png`), damit `agy`/`Hermes` exakte Pixel-Koordinaten ablesen können. |
| `measure/bridge.rs` | Liest dynamisch freigeschaltete `measurement-*--input`-Felder sowie Vinteds „Ratgeber zum Ausmessen“ (`instructions` + `modal_images`) aus dem Live-DOM und trägt verifizierte cm-Werte ein. |
| `measure/provider.rs` | `MeasurementProvider`-Trait für späte Messung erst nach Kategoriewahl, inkl. generischem `CommandMeasurementProvider` (`--measure-cmd`) mit `measurement_guide`-Payload. |
| `workflow.rs` | End-to-End-Orchestrierung (`run_draft_workflow`, `WorkflowHooks`): Foto-Upload-Verifikation, Texte, Kategoriebaum, Materialien, Labels, Attribute, Mess-Ratgeber, späte Messung, Paketgröße und optionales `Entwurf speichern`. |

## Legacy / Fallback-Module

| Modul | Status |
| --- | --- |
| `geometry.rs` | Früher Offline-Geometrie-PoC (mit `examples/replay_crop.rs`); produktiv durch `measure/mod.rs` abgelöst. |
| `gui_probe.rs`, `gui_fill/` | Früher macOS-Computer-Use-PoC (Screenshot + Jev-Boxen + macOS-Klicks). Bewusst als Fallback behalten; der aktive Standardweg ist die Violentmonkey-DOM-Bridge (`bridge` / `create`). |

## Browser-Bridge (`../vinted-bridge/`)

- [`vinted-bridge.user.js`](../vinted-bridge/vinted-bridge.user.js) (`v0.7.2`): Läuft auf `https://www.vinted.de/items/new`, pollt die lokale Bridge, führt `inspect_dom`, `attach_photo`, `set_text`, `click` (inkl. Radix-Pointer-Events) und `press_key` aus und blockiert `upload-form-save-button`.
- Tests via `node --test vinted-bridge/*.test.js`.
