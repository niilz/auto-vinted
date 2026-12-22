# Architektur und Zuständigkeiten

Der [Agent](../vinted-agent/README.md) koordiniert das Vision-Modell. Der Rust-Prozess validiert Eingaben, führt Fachlogik aus und kommuniziert über die lokale HTTP-Bridge mit dem Userscript. Das Userscript ist die einzige Komponente, die das Firefox-Formular verändert. [Sequenzdiagramm](../docs/sequence-diagram.md).

| Modul unter `src/` | Verantwortung |
| --- | --- |
| `main.rs`, `cli/{mod,args,create,execute}.rs` | Einstieg, Clap-Parsing, Verdrahtung des Workflows, Einzelbefehle und Ausgabe. |
| `config.rs`, `values.rs` | `.env`-Laden (mit Prozess-Vorrang), Eurobeträge in Cent und endliche positive Maße. |
| `images.rs` | Begrenztes Dekodieren, EXIF-Ausrichtung, Skalieren, Zuschnitt (inkl. Etikett-Crop) und metadatenfreies JPEG. `JevPhoto` teilt das vorbereitete Bild zwischen Kategorie, Farben, Zustand und Paketgröße. |
| `analysis.rs`, `usage.rs` | Übersichtsbild-Lokalisierung (`ruler_box`, `garment_box`), einmalige Modellanfragen ohne stille Wiederholung, datensparsame Metriken. |
| `category.rs`, `category_tree.rs`, `category_tree/search.rs` | Jev bewertet Live-Optionen. Bei Unsicherheit erkundet Rust Untermenüs, prüft alternative Pfade und nutzt den lokalen Cache nur als Hinweis. |
| `attributes.rs`, `materials.rs`, `labels.rs` | Gebündelter 6-Fragen-Etiketten-Scan (`PhotoTagScan`), Materialien und Attribute anhand live verfügbarer Felder auswählen. |
| `workflow/mod.rs`, `workflow/browser.rs` | Ablauf, leeres Formular prüfen, Upload anhand der Thumbnail-Anzahl kontrollieren, gemeinsamer `WorkflowBridge`-Trait mit `LiveWorkflowBridge` (`BridgeState`). |
| `workflow/discovery.rs` | Offene Live-Felder anhand von Typ, sichtbarem Wert, Auswahl, HTML- und ARIA-Validierung erkennen. Keine feste Liste pro Kleidungsstück. |
| `session.rs` | Privates Arbeitsverzeichnis, atomare Phase und separates Schrittprotokoll. |
| `measure/{mod,grid,overlay,provider,bridge,properties}.rs` | Abhängig von der gewählten Kategorie Maße ermitteln. Gitter exportieren, Maßstab kalibrieren, cm berechnen, Kontrollbild, Property-Tests und Formulareinträge erzeugen. |
| `bridge.rs`, `bridge/{auth,queue}.rs` | Lokaler Transport, Authentifizierung, Browserbefehle, Tab- und Laufbindung sowie Ablaufzeiten. |

## Sitzungen

`created → prepared → uploading → filling → awaiting_measurements / awaiting_review`

Der letzte Zustand liegt unter `tmp/drafts/draft-…/state.json`. Bei ausstehender Messung liest der Agent die erzeugten Gitter und lässt die Punkte durch Rust umrechnen. Rust kann auch bei anderen offenen Feldern `awaiting_review` setzen. Das ist eine Workflow-Phase, **keine erfolgreiche Host-Prüfung**: Warnungen, Schätzungen und weitere Pflichtfelder müssen im Browser überprüft werden.

`steps.json` hält pro Schritt `running`, `verified`, `needs_review`, `failed`, `blocked` oder `skipped` fest. Eine unbestätigte Kategorie blockiert abhängige Felder. Bei `vinted_choose_category` prüft `create --after-category` die Sitzung und den vorgeschlagenen Pfad im aktuellen Menü. Erst unmittelbar vor dem Klick auf die Endkategorie wird `category.claim` exklusiv angelegt. Bei einer bereits manuell gewählten Kategorie erfolgt diese Sperre nach dem Live-Abgleich. Danach laufen nur die abhängigen Schritte, kein Upload und keine erneute Texteingabe. Bei einer lokalen Ablehnung wird zuerst geprüft, ob das Formular noch sicher bedienbar ist. Eine fehlende Browserquittung ist dagegen kein lokaler Fehler. Die Browser-Bridge wartet auf stabile Zustände und meldet das Ergebnis, ohne eine Aktion blind zu wiederholen.

Der [Agent](../vinted-agent/README.md) prüft nach einer Antwort zusätzlich das Live-Formular, sofern eine Sitzung mit Sollwerten gebunden ist. Er vergleicht Titel und Beschreibung mit Prüfsummen, den Preis in Cent und die Fotos mit den beim Erstellen beobachteten Elementen. Unbekannte oder nicht bestätigte Angaben erfordern weiterhin eine menschliche Prüfung. `resume.json` ermöglicht die explizite Fortsetzung einer gebundenen Sitzung nach erneutem Live-Abgleich.

Die Statusdatei allein dient der Diagnose. Ein unterbrochener Lauf darf nicht automatisch noch einmal ausgeführt werden, da bereits einzelne Fotos oder Formularänderungen übernommen worden sein können. Pro Bridge ist nur ein Befehl gleichzeitig ausstehend; nach Verbindungsverlust keine automatische Wiederholung. Die Bindung an Tab und Agentenlauf beginnt mit jedem Bridge-Start neu. Ist `VINTED_BRIDGE_TOKEN` konfiguriert, kann Violentmonkey den gespeicherten Schlüssel wiederverwenden.
