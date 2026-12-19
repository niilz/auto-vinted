# Architektur und Zuständigkeiten

Der [Agent](../vinted-agent/README.md) koordiniert das Vision-Modell. Der Rust-Prozess validiert Eingaben, führt Fachlogik aus und kommuniziert über die lokale HTTP-Bridge mit dem Userscript. Das Userscript ist die einzige Komponente, die das Firefox-Formular verändert. [Sequenzdiagramm](../sequence-diagram.txt).

| Modul unter `src/` | Verantwortung |
| --- | --- |
| `main.rs`, `cli/{mod,args,create,execute}.rs` | Einstieg, Clap-Parsing, Verdrahtung des Workflows, Einzelbefehle und Ausgabe. |
| `config.rs`, `values.rs` | Konfiguration, Eurobeträge in Cent und endliche positive Maße. |
| `images.rs` | Begrenztes Dekodieren, EXIF-Ausrichtung, Skalieren, Zuschnitt und metadatenfreies JPEG. `JevPhoto` teilt das vorbereitete Bild zwischen Kategorie, Farben, Zustand und Paketgröße. |
| `analysis.rs`, `classification.rs`, `usage.rs` | Übersicht, Klassifikation, einmalige Modellanfragen ohne stille Wiederholung, datensparsame Metriken. |
| `category.rs`, `category_tree.rs` | Kategoriepfad über die aktuell sichtbaren Optionen bestimmen und prüfen. |
| `attributes.rs`, `materials.rs`, `labels.rs` | Etiketten, Materialien und Attribute anhand live verfügbarer Felder auswählen. |
| `workflow/mod.rs`, `workflow/browser.rs` | Ablauf, leeres Formular prüfen, Upload anhand der Thumbnail-Anzahl kontrollieren, spezialisierte Traits über einen gemeinsamen Live-Adapter bedienen. |
| `workflow/discovery.rs` | Offene Live-Felder anhand von Typ, sichtbarem Wert, Auswahl, HTML- und ARIA-Validierung erkennen. Keine feste Liste pro Kleidungsstück. |
| `session.rs` | Privates Arbeitsverzeichnis, atomare Phase und separates Schrittprotokoll. |
| `measure/{mod,grid,overlay,provider,bridge}.rs` | Abhängig von der gewählten Kategorie Maße ermitteln. Gitter exportieren, Maßstab kalibrieren, cm berechnen, Kontrollbild und Formulareinträge erzeugen. |
| `bridge.rs`, `bridge/{auth,queue,plan}.rs` | Lokaler Transport, Authentifizierung, Browserbefehle, Tab- und Laufbindung, Ablaufzeiten und optionale Textpläne. |

## Sitzungen

`created → prepared → uploading → filling → awaiting_measurements / awaiting_review`

Der letzte Zustand liegt unter `tmp/drafts/draft-…/state.json`. Bei ausstehender Messung liest der Agent die erzeugten Gitter und lässt die Punkte durch Rust umrechnen. Nach bestätigter Befüllung ohne fehlende Maße setzt der Agent den Zustand auf `awaiting_review`. Das ist **keine Vollständigkeitsgarantie**: Warnungen, Schätzungen und weitere Pflichtfelder müssen im Browser überprüft werden.

`steps.json` hält pro Schritt `running`, `verified`, `needs_review`, `failed`, `blocked` oder `skipped` fest. Eine unbestätigte Kategorie blockiert abhängige Felder. Bei einer lokalen Ablehnung wird zuerst geprüft, ob das Formular noch sicher bedienbar ist. Eine fehlende Browserquittung ist dagegen kein lokaler Fehler. Die Browser-Bridge wartet auf stabile Zustände und meldet das Ergebnis, ohne eine Aktion blind zu wiederholen.

Der [Agent](../vinted-agent/README.md) prüft zusätzlich nach jeder Antwort den aktuellen Formularinhalt. Er vergleicht Titel und Beschreibung mit Prüfsummen, den Preis in Cent und die Fotos mit den beim Erstellen beobachteten Elementen. Unbekannte oder nicht bestätigte Angaben erfordern weiterhin eine menschliche Prüfung. `resume.json` ermöglicht die explizite Fortsetzung einer bestätigten Sitzung.

Die Statusdatei allein dient der Diagnose. Ein unterbrochener Lauf darf nicht automatisch noch einmal ausgeführt werden, da bereits einzelne Fotos oder Formularänderungen übernommen worden sein können. Pro Bridge ist nur ein Befehl gleichzeitig ausstehend; nach Verbindungsverlust keine automatische Wiederholung. Die Bindung an Tab und Agentenlauf beginnt mit jedem Bridge-Start neu. Ist `VINTED_BRIDGE_TOKEN` konfiguriert, kann Violentmonkey den gespeicherten Schlüssel wiederverwenden.
