# Modulplan für `vinted-draft`

**Implementiert:** `analyze FOTO` verbindet `classification.rs` mit dem Rust-SDK-Adapter in `analysis.rs` und gibt Klassifikation und Lokalisierung als JSON aus. `measure FOTO ANALYSIS.json --input INPUT.json [--overlay PFAD]` kalibriert in `src/measure/` (`mod.rs`, `overlay.rs`) deterministisch `px_per_cm` aus zwei extern gelesenen Zollstock-Marken und rechnet beliebige, vom Vision-LLM passend zum Vinted-Formular gelieferte Punktpaare in Zentimeter um — komplett ohne Bildverarbeitungs-Schwellwerte oder kleidungsspezifische Heuristiken. `gui-probe` (`src/gui_probe.rs`) und `gui-fill` (`src/gui_fill/`) setzen den Jev-gestützten Computer-Use-Ablauf für den normalen macOS-Browser um. `bridge` (`src/bridge.rs` + `vinted-bridge/vinted-bridge.user.js`) stellt zusätzlich eine SOP-/Header-geschützte lokale HTTP-Brücke bereit, die direkt aus dem Devcontainer heraus Textfelder im normalen Firefox ausfüllt und den dynamischen Live-DOM (inkl. nachgeladener Kategorien/Material-Checkboxen) ausliest. `geometry.rs` und `images.rs` verarbeiten vorgegebene Messpunkte und den Zuschnitt weiterhin separat. Weitere Pfade unten sind Entwurfsentscheidungen, keine implementierten Features. Sie werden mit ihrem jeweiligen PoC angelegt; insbesondere gibt es noch kein `create`.

| Modul unter `src/` | Eingang → Ergebnis und Zuständigkeit |
| --- | --- |
| `main.rs` (CLI) | Argumente → Core-Aufruf. Heute `check-config`; später `create --dir … [--price …] [--notes …]` mit maschinenlesbarem Ergebnis auf stdout und Diagnose auf stderr. |
| `config.rs` | Prozessumgebung → validierte Einstellungen. Später Schlüssel nur für den tatsächlich gewählten Anbieter verlangen. |
| `input.rs` | Artikelordner, Preis und Notizen → geprüfte Fotoliste mit Rollen (Messbild, Etikett, Galerie). Bei unklarem Messbild Rückfrage statt stiller Auswahl. |
| `vision.rs` | Messbild → Kategorie, Kleidungs- und Zollstockbox sowie, wenn lesbar, Position und Wert zweier Skalenstriche. Prüft Ergebnisse der Adapter; bei unbrauchbaren Koordinaten oder unzureichender Sicherheit höchstens einmal den konfigurierten Fallback versuchen. Protokolliert Anbieter und Auswahlgrund, keine Bilddaten oder Schlüssel. |
| `providers/jev.rs` | Kapselt die experimentelle `box`-Antwort und gibt Boxen im Pixelsystem des orientierten Originalbildes zurück. `choice` wählt aus vorgegebenen Optionen, sowohl für die Bildklassifikation als auch für das Formular. Keine erfundene Konfidenz, falls die API keinen Wert liefert. |
| `providers/multimodal.rs` | Adapter für das konfigurierbare Vision-/Textmodell. Getrennte Aufträge für optionale Vision-Ersatzanalyse und für den Copy/OCR-Call; die Textgenerierung löst keine erneute Geometrieanalyse aus. |
| `geometry.rs` | Zwei Skalenstriche → cm pro Pixel; Kleidungsbox → ungefähre Außenbreite und -länge. Ohne lesbare Marken nur mit **expliziter** sichtbarer Referenzlänge und erkannten Endpunkten rechnen. Sonst keine Maßangabe. Kein Netz-/Dateizugriff. |
| `images.rs` | Original + geprüfte Boxen → lokale Bildkopie ohne oberen Zollstockstreifen. Würde der Schnitt das Kleidungsstück treffen, zur Prüfung markieren statt automatisch zu schneiden. Originale und Etikettfotos bleiben unverändert. |
| `listing.rs` | Fotos einschließlich Etiketten, Kategorie, optionale Maße, Preis und Notizen → ein strukturierter Copy/OCR-Aufruf. Validiert Titel, Beschreibung, Größe, Marke, Material, Farbe, Zustand und Preis. Unlesbare Angaben bleiben offen; ein vorgegebener Preis hat Vorrang. |
| `browser.rs` | Geprüfte Inseratdaten und Bildpfade → lokales Playwright-Backend mit angemeldeter Sitzung. Liest sichtbare Dropdown-Optionen, lässt Jev aus genau diesen wählen und prüft die Auswahl. Liefert erst nach Bestätigung durch die Seite einen Entwurfsnachweis. Bei Login-Prüfung, Challenge oder unklarem Speicherbutton abbrechen. Keine Aktion zum Veröffentlichen. |
| `workflow.rs` | Verbindet die Schritte hinter `create`. Übergibt nur geprüfte Ergebnisse; meldet fehlende Angaben oder einen unbestätigten Speicherstatus an den Aufrufer. Bei unklarem Status nicht blind erneut hochladen. |

`lib.rs` ist der Einstieg in den Core. CLI und ein optionaler späterer HTTP-Wrapper benutzen denselben Workflow. Hermes/n8n kümmern sich um Trigger, Dateieingang und Rückmeldungen, nicht um Bildkalibrierung oder Browserlogik.

## Nachweis pro Ausbaustufe

1. **Vision/Crop:** Mit festen Anbieterantworten Fallback, Maßstab, unlesbare Marken und einen überlappenden Schnitt offline testen. Einen bewusst gestarteten Live-Lauf am Referenzfoto mit bekannten Maßen vergleichen.
2. **Browser-Smoke-Test:** Separater manueller Start mit lokalem Profil und Testbild; nur Session und Upload prüfen, weder speichern noch veröffentlichen.
3. **Formular:** Auswahl und Abbruchpfade an lokalem Testformular prüfen; separat auf Vinted ausschließlich das Speichern als Entwurf bestätigen.
4. **Integration:** `create` mit Testadaptern vom Artikelordner bis zur Entwurfsbestätigung testen, bevor ein Orchestrator angebunden wird.
