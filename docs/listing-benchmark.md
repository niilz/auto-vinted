# Blindtest mit lokalen Inseratsfotos

`prepare` und `score` laufen offline. Nur `predict` übermittelt freigegebene Fotos an Sol. Diese drei Schritte öffnen keinen Browser. Der separate [Formular-Recorder](#live-optionen-für-den-modellvergleich-aufzeichnen) benötigt Firefox, aber weder Fotos noch Modellzugriff.

## Testfälle vorbereiten

Aus dem Projektverzeichnis:

```bash
cargo run --locked --manifest-path vinted-draft/Cargo.toml --example listing_benchmark -- prepare
```

Jeder Artikelordner unter `tmp/vinted-export/` enthält `inserat.json` und die dort unter `Bilder[].Datei` aufgeführten `bilder/*.jpeg`. Der Befehl erzeugt einen neuen privaten Ordner unter `tmp/listing-benchmark/` und gibt dessen Pfad aus. Originale bleiben unverändert. Identische Bildserien werden unabhängig von der Reihenfolge nur einmal gewertet. Bei widersprüchlichen Referenzen für dieselbe Serie bricht die Vorbereitung ab.

- **Modell:** Nur die neu kodierten Bilder eines einzelnen `inputs/case-NN/` freigeben. Pro Fall einen leeren Kontext verwenden. Keinen Zugriff auf Export, Projektdateien, Fallzuordnung oder Referenzen gewähren. Die Ordnertrennung allein ist keine Zugriffskontrolle.
- **Auswertung:** `references.json` enthält nur die sechs zu vergleichenden Felder. Bei der Kategorie entfällt der letzte Link, falls er lediglich Marke und vorangehende Kategorie wiederholt. Fallnummern beziehen sich immer auf den jeweiligen Testordner.

## Optional: Sol mit Fotos allein testen

Nur für freigegebene Fotos. `predict` nutzt den bestehenden Pi-OAuth-Zugang und erzeugt pro Bildserie einen eigenen Node-Prozess für `gpt-6.2-sol` mit `medium`. Die Teststeuerung erfolgt in Rust. Der TypeScript-Adapter erhält nur die Bilddaten über stdin, kein Inserat, keinen Fallnamen und keine Referenzwerte. Der einzige deklarierte Tool-Aufruf dient der strukturierten Rückgabe von sechs Feldern. Die Auswertung hat keinen Einfluss auf die nächsten Anfragen.

```bash
npm --prefix vinted-agent run build
# Namen aus der Ausgabe von prepare einsetzen, nicht den gesamten Pfad.
run=run-XXXXXX
bench=vinted-draft/target/debug/examples/listing_benchmark
"$bench" predict "$run" case-01 case-04 case-05
# Erst nach Prüfung des Probelaufs: alle verbleibenden Fälle.
"$bench" predict "$run" --all
dir="tmp/listing-benchmark/$run"
"$bench" score "$dir" "$dir/sol/predictions.json"
```

`sol/case-NN.json` enthält die Vorhersage, Modellkennung, Anfragedauer und Pi-Nutzungsdaten. `sol/predictions.json` fasst die abgeschlossenen Vorhersagen nach einem erfolgreichen Durchlauf zusammen. Angefangene Aufrufe werden vorab reserviert. Bei `pending` oder ungültiger Antwort stoppt der Lauf, statt ungeprüft erneut Tokens zu verbrauchen. Vor einem bewussten neuen Durchgang einen eigenen Testordner vorbereiten.

Dieser erste Versuch ist eine **Freitext-Baseline**. Sol erhält keine Vinted-Menüs und keinen festen Kategoriebaum. Ein abweichender Kategoriepfad kann daher ein anderer Name oder eine fachlich andere Zuordnung sein. Eine Etikettgröße wie `W31/L30` wird nicht automatisch in einen Buchstaben übersetzt. Für einen direkten Vergleich mit einer menügestützten Klassifikation müssen beide Varianten dieselben Optionen erhalten. Die Zeiten sind reine Modellaufrufe und nicht mit vollständigen Browserläufen vergleichbar.

## Live-Optionen für den Modellvergleich aufzeichnen

Der Rust-Recorder untersucht **einen ausdrücklich vorgegebenen Kategoriepfad** in einem frischen, leeren Firefox-Testtab. Er wählt die Kategorie im Formular aus, schreibt aber keine Attribute, lädt nichts hoch und speichert oder veröffentlicht kein Inserat. Der Tab bleibt offen. Voraussetzungen: laufende Bridge, gekoppeltes Userscript und [Erweiterung für neue Testtabs](../firefox-tab-test/README.md).

```bash
VINTED_RUN_ID="recorder-$(openssl rand -hex 16)" \
  cargo run --locked --manifest-path vinted-draft/Cargo.toml --example form_recorder -- \
  Herren Schuhe Sneaker
```

Jede Ebene ist ein eigenes Argument. Die Bezeichnung muss im aktuellen Menü eindeutig vorhanden sein. Ein veralteter Pfad, ein fremder Dialog, ein nicht bestätigter Wechsel oder ein unbekanntes Menüformat stoppen die Aufnahme. Keine automatische Wiederholung. Für gleiche Pfade reicht zunächst eine Aufnahme, nicht eine pro Inserat.

Die private Datei `tmp/form-snapshots/recorder-….json` enthält nach erfolgreichem Abschluss:

- `initial`, `selected`: Formularstruktur vor und nach der Kategorieauswahl mit offenen Feldern, Steuerelementen, dynamischen Maßfeldern und Paketoptionen.
- `categories`: pro Ebene nur bisheriger Pfad, beobachtete Optionen und Aufnahmezeit. `path` enthält separat die vollständige Route.
- `menus`: sichtbare Angebote für Material, Farbe, Größe, Zustand und Marke, sofern das Formular diese Menüs anbietet. Nach jedem Schließen per Escape wird die Struktur erneut erfasst (`after_close`). Neue unbekannte Eingaben werden erfasst, unbekannte Schaltflächen nicht ausprobiert.

Nicht erfasst werden etwa Suchergebnisse nach Markeneingabe, nicht gerenderte Optionen oder Felder, die erst nach Wahl eines weiteren Attributs erscheinen. Eine Aufnahme ist eine Beobachtung, **kein Katalog und keine Konfiguration für künftige Entwürfe**. Nur bei `--debug-snapshots` schreibt die Bridge zusätzlich private Rohdaten nach `tmp/vinted-dom/`. Weder diese noch die vollständige Recorder-Datei an ein Modell senden.

### Fairer Vergleich mit Jev

1. Kategorie separat prüfen: Jev und Sol erhalten dieselbe Bildgrundlage und nur das Menü der aktuellen Ebene mit bisherigem Pfad. Nie nach einer falschen Wahl einfach das nächste Referenzmenü zeigen. Fehlt der gewählte Zweig in der Aufnahme, ist seine Fortsetzung nicht testbar.
2. Attribute bei vorgegebener Kategorie separat auswerten. Nur die jeweiligen Optionslisten übergeben, keine Referenzwerte. Die Marke kann ohne Suche fehlen. Fehlende Menüabdeckung getrennt von Modellfehlern zählen.
3. Jev ist für Kategorie, Material und Farbe der bestehende Vergleichsmaßstab, nicht nur ein Fallback. Pro Aufgabe Treffer, offene Entscheidungen, Eskalationen, Modellzeit, Bildaufbereitung und Kosten vergleichen. Die [COS-Messwerte](computer-use-vergleich.md#wie-teuer-sind-die-spezialisierten-jev-entscheidungen) zeigen, warum weniger Anfragen nicht automatisch schneller oder günstiger sind. Der Recorder selbst führt keinen Modellvergleich aus.

### Menüvergleich ausführen und abrechnen

`compare` ist ein eigener, kostenpflichtiger Modelltest, ohne Browserzugriff. Er liest alle `recorder-*.json` aus `tmp/form-snapshots/`. Nur wenn Farbe, Material und Zustand jeweils als eindeutige Liste in derselben Reihenfolge vorliegen, werden diese drei Listen verwendet. Bei anderen Menüs oder fehlenden Feldern abbrechen, nicht künstlich durch Referenzwerte ergänzen. Kategorie, Größe und Marke sind nicht Teil dieses Tests.

```bash
umask 077
npm --prefix vinted-agent run build
cargo build --locked --manifest-path vinted-draft/Cargo.toml --example listing_benchmark
bench=vinted-draft/target/debug/examples/listing_benchmark
run=run-XXXXXX
dir="tmp/listing-benchmark/$run"
# Ausschließlich für Fotos mit Freigabe für beide Anbieter.
"$bench" compare "$run" jev case-01 case-04 case-05 2>>"$dir/jev.log"
"$bench" compare "$run" sol case-01 case-04 case-05 2>>"$dir/sol.log"
# Nach Prüfung: nur die noch fehlenden Fälle.
"$bench" compare "$run" jev --all 2>>"$dir/jev.log"
"$bench" compare "$run" sol --all 2>>"$dir/sol.log"
"$bench" report "$run" <"$dir/jev.log" >"$dir/report.json"
```

Die Ergebnisse liegen getrennt unter `jev-menu-<Hash>/` und `sol-menu-<Hash>/`. Der Hash kennzeichnet die drei Optionslisten, nicht Bilder, Modell- oder Promptversion. Veränderte Listen starten eine neue Ergebnisserie und können erneut Kosten verursachen. Für geänderte Prompts, Code oder Aufnahmen einen frischen Testordner und neue Protokolle nutzen. `report` läuft offline, prüft die Jev-Fallmarker samt Fotoanzahl und liest zur selben Menükennung die privaten Ergebnisdateien beider Varianten. Die stderr-Protokolle aufbewahren: Jev meldet seine Anfragezeiten und Tokens dort, nicht über die Feldantwort. Sol liefert Nutzungsdaten über Pi. Die Standardpreisrechnung für Jev 1.14 verwendet 42 USD je Milliarde Eingabetokens, Ausgabe kostenlos. Die Summen sind keine Rechnungsbeträge.

**Was wird verglichen?** Zwei Arbeitsabläufe mit identischen Ausgangsfotos, keine isolierte Messung der Modelle. Jev nutzt wie im Entwurfsprozess das erste Foto für Farbe und Zustand, sucht auf allen Fotos nach Etiketten und prüft beim besten bestätigten Materialetikett einen lokalen Ausschnitt. Die üblichen Konfidenzgrenzen bleiben erhalten. Sol erhält alle Fotos gemeinsam, die Optionen als Tool-Schema und einen Auftrag für alle drei Felder. Maximal zwei Farben und drei Materialien. Keine nachträgliche Korrektur oder Agentenhilfe. `wall_ms` umfasst pro Fall die Ausführung inklusive lokaler Bildarbeit bzw. Node-Start, aber nicht Speicherung, Browserbedienung oder die initiale Jev-Client-Erzeugung. `elapsed_ms` summiert nur die Modellaufrufe.

### Ergebnis: 12 Artikel, 105 Fotos, sieben Kategoriepfade

Ein Durchgang je Variante im Debug-Build, keine Wiederholungen zur Streuungsmessung. Pilot mit drei Artikeln, dann neun weitere ohne Änderung der Fragen. Menükennung `96b43bf323e6ca1a`: 29 Farben, 55 Materialien, fünf Zustände. Die beiden Anbieter liefen zeitweise parallel; die Zeiten sind Summen der je Fall gemessenen Intervalle, kein kontrollierter Durchsatztest.

| Feld     | Jev exakt / anders / offen | Sol exakt / anders / offen |
| -------- | -------------------------: | -------------------------: |
| Farbe    |                  5 / 4 / 3 |                  4 / 8 / 0 |
| Material |                  2 / 1 / 9 |                  3 / 3 / 6 |
| Zustand  |                 0 / 0 / 12 |                 2 / 10 / 0 |

| Gesamte Serie           |        Jev 1.14 | GPT-6.2 Sol, medium |
| ----------------------- | --------------: | ------------------: |
| Modellanfragen          |             146 |                  12 |
| Eingabetokens           |         709.634 |             238.977 |
| Ausgabetokens           |          22.079 |                 724 |
| Summe der Anfragezeiten |        60,511 s |            83,720 s |
| Summe der Fallzeiten    |       254,150 s |            86,390 s |
| Kalkulierter Preis      | 0,029804628 USD |        0,485194 USD |

Sol hatte keine Cache-Zugriffe. Von den Jev-Anfragen entfielen 105 auf den gemeinsamen Etikettenscan (42,888 s), 15 auf die Materialprüfung (5,632 s), 14 auf Farben (6,335 s) und zwölf auf den Zustand (5,656 s). Fünf Artikel hatten einen als lesbar bewerteten Materialausschnitt. Der Scan prüft auch andere Etiketten, obwohl Marke und Größe hier nicht bewertet werden.

**Kontrollmessung ohne Netzwerk:** Für die drei Pilotfälle mit 14, sieben und zehn Fotos jeweils `JevPhoto::new` für das erste Bild und anschließend für jedes Bild einschließlich des ersten aufrufen. Das bildet die Aufbereitung des Übersichtsbildes und des Etikettenscans nach, ohne Fragen zu senden. Gemessen: 6,504 + 14,005 + 20,292 = 40,801 s. Zum Vergleich: 59,197 s Fallzeit abzüglich 18,132 s Anfragezeit = 41,065 s. Die Bildaufbereitung erklärt damit im Pilot fast die gesamte Differenz. Die doppelte Aufbereitung des ersten Fotos kostete im Kontrolllauf 3,795 s. Das ist keine Messung der tatsächlich erzielbaren Einsparung.

Konsequenz: Die Jev-Farbentscheidung und die Kategorieauswahl nicht allein wegen der Zahl der Anfragen ersetzen. Kategorie war nicht Gegenstand dieses Tests. Beim Material zuerst die Bildaufbereitung optimieren; beim Zustand zwischen Enthaltung und einer abweichenden, subjektiven Bewertung unterscheiden. Aus den zwölf Inseraten ergibt sich keine objektive Zustandsbewertung.

### Kontrolllauf: vorbereitete Bilder und parallele Verarbeitung

Für einen reinen Zeitvergleich die geprüften `inputs/` und `references.json` in einen neuen privaten `run-…`-Ordner kopieren, die Bilddateien byteweise vergleichen und nur `compare … jev --all` ausführen. Die alten Ergebnisse nicht mitkopieren. Die folgenden Werte stammen aus dem Debug-Build, mit unveränderten Fragen, Modell, Schwellen und Menülisten. Keine Browseraktionen. Der Lauf erfolgte ohne parallelen Sol-Test; das erste Experiment war zeitweise mit Sol überlappt. Eine Wiederholung pro Artikel ist keine statistische Absicherung.

| Jev für dieselben 12 Artikel                              |    Vorher |   Nachher |
| --------------------------------------------------------- | --------: | --------: |
| Aufbereitung ganzer Fotos für Übersicht und Etikettenscan |       117 |       105 |
| Modellanfragen                                            |       146 |       146 |
| Summe der Anfragezeiten                                   |  60,511 s |  65,041 s |
| Summe der Fallzeiten                                      | 254,150 s | 133,455 s |
| Ø pro Artikel                                             |   21,18 s |   11,12 s |
| Eingabetokens                                             |   709.634 |   709.472 |
| Ausgabetokens                                             |    22.079 |    22.077 |

Die erste Ansicht wird wiederverwendet, bis zu zwei weitere Fotos werden lokal vorbereitet. Jev erhält die Fotos weiterhin einzeln und in ursprünglicher Reihenfolge. Die 93 `image.process`-Ereignisse der Phase `label_prepare` summieren sich auf 160,555 s. Diese Zeit überlappt mit anderen Bildarbeiten und Anfragen; sie darf nicht zur Laufzeit addiert werden. 35 von 36 Feldwerten einschließlich Enthaltungen blieben gleich. Bei einem Artikel fiel die zweite Farbe weg. Die Abweichung ist kein Beleg für eine Qualitätsverbesserung durch Parallelisierung.

**Separater Farbtest danach:** Jev beurteilt in der ersten Anfrage, ob die zweite Farbe ein relevantes Suchmerkmal ist. Kleine Logos, Nähte, Schatten und leichte Farbnuancen zählen nicht. Erst ab 70 % und bei bestätigter Hauptfarbe folgt eine zweite Auswahl aus den restlichen Optionen, ebenfalls mit 70 % Mindestkonfidenz. In zwölf Übersichten gab es zwei Folgeanfragen; alle zwölf Ausgaben entsprachen dem vorigen Kontrolllauf (sechs exakt, drei abweichend, drei offen). Das zeigt keinen zusätzlichen Qualitätsgewinn in dieser kleinen Stichprobe.

### Kategoriebenchmark: Jev, Sol und frühe Übergabe

`categories` spielt die aufgezeichneten Menüs ohne Browser nach, sendet aber echte Anfragen an beide Anbieter. Nur mit freigegebenen Bildern starten. Pro Fall wird ausschließlich das erste Foto verwendet. Jev nutzt die normale lokale Bildaufbereitung, Sol das metadatenfreie Benchmark-JPEG. Die Hauptkategorie `Herren` ist bei allen drei Varianten vorgegeben und zählt nicht als Modelltreffer. Der Test misst keine Erkennung der Zielgruppe.

```bash
# Nach dem Build aus dem Abschnitt „Menüvergleich“; frischer, vorbereiteter Testordner.
umask 077
run=run-XXXXXX
dir="tmp/listing-benchmark/$run"
bench=vinted-draft/target/debug/examples/listing_benchmark
"$bench" categories "$run" case-01 case-04 case-05 2>>"$dir/categories.log"
# Erst nach Prüfung des Piloten fortsetzen.
"$bench" categories "$run" --all 2>>"$dir/categories.log"
"$bench" category-report "$run" <"$dir/categories.log" >"$dir/category-report.json"
```

Die sieben Aufnahmen ergeben acht Menüs einschließlich des Startmenüs. Aus `categories` werden ausschließlich Elternpfade und sichtbare Optionen zusammengeführt. Bei abweichenden Optionen für denselben Pfad bricht der Test vor dem Modellstart ab. Kein Modell erhält `references.json`, den Zielpfad, andere Fotos oder die Information, welche Zweige weiter aufgezeichnet wurden. Erst `category-report` liest die Referenzen. Die Menükennung ist kein Hash der Bilder oder Modellfragen. Bei Änderungen einen neuen Testordner verwenden.

- **A – Jev:** `select_category_tree` läuft gegen eine simulierte `WorkflowBridge` mit den produktiven Schwellen, gezielter Pfadprüfung, Lookahead und Rücksprung, ohne Kategoriecache. Ein nicht aufgezeichnetes Untermenü stoppt den Versuch als `unrecorded`, auch wenn es lediglich zur Erkundung benötigt wurde. Das ist weder eine Modell-Enthaltung noch eine falsche Auswahl. Kein fehlender Zweig wird stillschweigend entfernt.
- **B – Sol:** Pro Ebene eine neue Anfrage mit bisherigem Pfad, Foto und erlaubten Bezeichnungen. Leere Antwort als explizite Enthaltung zulässig. Sol meldet subjektive Sicherheit, keine mit Jev vergleichbare kalibrierte Wahrscheinlichkeit.
- **C – frühe Übergabe:** Bis einschließlich der ersten nicht bestätigten Jev-Menüentscheidung wie A. Dann übernimmt Sol ab diesem Menü, **vor** Jevs gezielter Nachprüfung und weiterer Suche. Das ist nicht der heutige Produktionsfallback. Gleiche Sol-Fragen werden innerhalb des Artikels nur einmal gestellt, für den Vergleich aber jeder nutzenden Variante zugerechnet. `hybrid` ist daher keine dritte, unabhängig gelaufene Messung.

`prefix` zählt je Tiefe alle Artikel, deren Referenz mindestens so tief ist. Gezählt wird nur ein bis dahin vollständig passender Pfad. Bei einer fehlenden Probe bleibt der zuletzt bestätigte Pfad erhalten. Jev-Konfidenzen stehen in den `category.decision`-Zeilen, Sol-Selbsteinschätzungen bei den einzelnen `calls`. Die Laufzeiten sind Summen der Modellanfragen ohne lokale Bildarbeit, Browser und Prozessstart. `pending` nach Abbruch nicht löschen oder blind erneut starten. Für den Kategoriebenchmark ist das Jev-Zeitlimit nach Verbindungsproblemen auf 90 Sekunden erhöht, ohne automatische Wiederholungen oder Änderung der Produktionswerte.

**Erste Serie:** zwölf Artikel, Menükennung `080d34aacc12a6a5`. Ein Lauf je Fall, Preisannahmen wie beim Menüvergleich.

| Variante       | Exakt | Anders | Nicht aufgezeichnet | Anfragen Jev / Sol | Summe Modellzeit |      USD |
| -------------- | ----: | -----: | ------------------: | -----------------: | ---------------: | -------: |
| Jev            |     7 |      1 |                   4 |             33 / 0 |         61,572 s | 0,006724 |
| Sol            |     8 |      4 |                   0 |             0 / 35 |        184,840 s | 0,174312 |
| Frühe Übergabe |     7 |      5 |                   0 |             33 / 6 |         76,240 s | 0,034440 |

Alle Varianten trafen die zweite Ebene in 12/12 Fällen. Jev bestätigte acht Endkategorien, sieben davon entsprachen dem Inserat. Die vier offenen Suchläufe benötigen als nächste Probe je zweimal `Mäntel` bzw. `Jeans`. Sol wählte für die beiden als Daunenjacken inserierten Artikel `Steppjacken` und für beide Hosen mit enger Passform `Chinos`. Die Bezeichnungen sind nicht zwingend sachlich falsch. Ein weiterer Unterschied: Jev entschied mit 72 % Auswahlwahrscheinlichkeit für `Bootsschuhe, Loafer & Mokassins` statt `Elegante Schuhe`. Hier entsprach Sol der Referenz, die frühe Übergabe wurde aber nicht ausgelöst.

**Messgrenzen:** Nach einer Verbindungsunterbrechung wurde für Fall 11 die bereits bestätigte Jev-Route aus dem ursprünglichen Protokoll rekonstruiert und nur der fehlende Sol-Teil ergänzt. Zwei fehlgeschlagene Jev-Aufrufe ohne Tokenwerte und der unterbrochene Sol-Teil ohne vollständige Nutzungsdaten sind nicht eingepreist. Die Zahlen beziehen sich nur auf verwertbare Antworten; Variantenpreise nicht addieren. Die letzten zwei Fälle liefen unter stark veränderten Verbindungsbedingungen. Nur für die ersten zehn Fälle betrugen die Summen A/B/C 13,138 / 72,086 / 27,806 s. Aus dieser kleinen Serie keine allgemeine Rangfolge ableiten.

**Nachtest mit zehn Menüs (`e2e43a728ab638b7`).** Für die vier unvollständigen Suchen wurden nur die beiden fehlenden Untermenüs aufgezeichnet. `--submenu` öffnet in einem neuen Testtab ausschließlich Zweige, liest die sichtbaren Optionen und schließt das Menü ohne Endauswahl. Der Attributvergleich ignoriert diese Teilaufnahmen.

```bash
# Live, mit gekoppeltem Firefox; je Aufruf ein eigener Testtab.
VINTED_RUN_ID="recorder-$(openssl rand -hex 16)" cargo run --locked --manifest-path vinted-draft/Cargo.toml --example form_recorder -- --submenu Herren Kleidung Jeans
VINTED_RUN_ID="recorder-$(openssl rand -hex 16)" cargo run --locked --manifest-path vinted-draft/Cargo.toml --example form_recorder -- --submenu Herren Kleidung 'Jacken & Mäntel' Mäntel
# Ohne Browser, aber mit kostenpflichtigen Jev-Anfragen; Variablen wie oben.
"$bench" categories "$run" --jev-only case-01 case-03 case-04 case-09 2>>"$dir/jev-only.log"
```

`--jev-only` startet die Suche für explizite Fälle von vorn, da die alten Protokolle nicht die vollständige Rangfolge enthalten. Ergebnisse liegen separat in `categories-jev-<Menükennung>/`; sie gehören nicht in `category-report` für die drei vollständigen Varianten. 16 Jev-Anfragen, 73.868 Eingabetokens, 9,851 s summierte Anfragezeit, 0,003102456 USD, keine Sol-Anfragen.

- **Jacken:** Jev bestätigte `Jacken` mit 86 bzw. 87 % Auswahlwahrscheinlichkeit. Nach Unsicherheit bei der Unterkategorie verglich die Rückwärtssuche acht Pfade **ohne** die bisherigen Jacken. Beide Male wählte sie `Mäntel → Parkas` statt der Referenz `Jacken → Daunenjacken`. Die 91 bzw. 90 % für Parkas gelten nur innerhalb der eingeschränkten Auswahl.
- **Hosen:** Der Vergleich von zwölf Pfaden unter `Hosen` und `Jeans` blieb mit 56 bzw. 48 % unbestätigt. Trotz 100 % für `Kleidung` wollte die Suche anschließend `Taschen & Rucksäcke` öffnen. Dieser Zweig wurde nicht aufgenommen; beide Fälle bleiben `unrecorded`.

Zusammen mit den acht unveränderten Jev-Ergebnissen der ersten Serie sind das sieben Treffer, drei Abweichungen und zwei offene Fälle. Das ist kein neuer vollständiger Vergleichslauf. In diesem Stand (`6427685`) schloss `Explorer::compare` den verlassenen Zweig über `exclude` aus, auch wenn nur dessen Unterkategorie unsicher war.

**Nachtest der geänderten Rückwärtssuche.** Gleiche zehn Menüs, dieselben vier ersten Fotos (bytegleich), separater Testordner für `--jev-only`. Ein geänderter Algorithmus ändert den Menü-Hash nicht; im alten Ordner würden die bisherigen Fälle übersprungen. Die Bestätigung verlangt weiterhin mindestens 70 % für Passung und Auswahl. Zwei Änderungen betreffen nur die Suche nach einer unsicheren Unterkategorie:

- Ab 90 % Auswahlwahrscheinlichkeit für den bereits bestätigten Elternzweig und mindestens einer vollständigen Route bleibt die Suche dort (`keep_branch`). Ohne vollständige Route bleibt ein Rücksprung möglich. Beide Hosen blieben nach dem Vergleich der zwölf Pfade offen; die Suche benötigte kein Taschenmenü mehr.
- Bei einem Rücksprung wird der ursprüngliche Zweig nicht erneut erkundet, seine Kandidaten bleiben aber im Vergleich. Bei den Jacken konkurrierten 19 statt acht Pfade. Die höchste Auswahlwahrscheinlichkeit lag bei 50 bzw. 52 %. Jev enthielt sich, statt zweimal `Parkas` zu bestätigen.

Damit gingen zwei Abweichungen und zwei fehlende Menüs in vier Enthaltungen über, **ohne neue exakte Treffer**. Alle vier Fälle benötigen eine weitere Entscheidung. Der isolierte Nachtest misst weder die Qualität noch die Kosten des späteren Agenten-Fallbacks. 16 Jev-Anfragen, 74.384 Eingabetokens, 27,936 s summierte Anfragezeit, 0,003124128 USD. Keine Sol-Aufrufe. Die Suchänderung spart in diesen vier Fällen keinen Modellaufruf. Ein einzelner Durchlauf mit schwankenden Antwortzeiten belegt keinen Geschwindigkeitsvorteil.

### Maße ohne Formularfeld

Bei den sieben aufgezeichneten Pfaden erschienen direkt nach der Kategorieauswahl keine Maßfelder. Das ist keine dauerhafte Regel für Hosen, Jacken oder Schuhe. Nach weiteren Eingaben erneut das Formular prüfen. Fehlt dann ein passendes Feld, sind vom Verkäufer genannte oder zuverlässig gemessene Maße mit Messweise und Einheit in der Beschreibung sinnvoll, etwa „Flach gemessen ist der Bund 41 cm breit.“ Eine Etikettgröße ersetzt keine Messung. Ohne Maßstab oder bestätigte Angaben nichts ergänzen. Die historischen Fotos eignen sich nicht zur Überprüfung der Messgenauigkeit.

Die noch ausstehende formularunabhängige Messung ist unter [Offene Arbeiten](../README.md#offene-arbeiten) erfasst.

## Vorhersagen auswerten

Vorhersagen als eigene JSON-Datei unter `tmp/` ablegen. Beispiel mit fiktiven Daten:

```json
{
  "case-01": {
    "Kategorie": ["Damen", "Schuhe", "Stiefel"],
    "Marke": "Example",
    "Größe": "39",
    "Zustand": null,
    "Farbe": ["Braun"],
    "Material": ["Leder", "Gummi"]
  }
}
```

```bash
cargo run --locked --manifest-path vinted-draft/Cargo.toml --example listing_benchmark -- \
  score tmp/listing-benchmark/run-XXXXXX tmp/vorhersagen.json
```

Den Ordnernamen durch die Ausgabe von `prepare` ersetzen. `matched`, `different` und `missing` zählen pro Feld, `review` nennt die betroffenen Fälle. Fehlende Fälle zählen als fehlende Werte, unbekannte Fallnummern werden abgewiesen. Groß-/Kleinschreibung und äußere Leerzeichen werden ignoriert. Für Material und Farbe zählt die Menge, für Kategorien die Reihenfolge. Die Originalangaben sind Vergleichswerte, kein Beweis, dass z. B. Größe oder Zustand im Foto eindeutig erkennbar waren. Preise, Paketgröße, Maße und Freitexte werden nicht bewertet.
