# Ein Vinted-Entwurf, zwei Wege: Computer Use oder Rust mit Vision-Modellen?

**Dasselbe Modell, dieselben zwei Fotos, dieselbe Aufgabe.** Auf dem Mac brauchte GPT-6.2 Sol 50 Modellanfragen, um einen Entwurf über die sichtbare Oberfläche anzulegen. In der Kombination mit Rust und Jev waren es in beiden Vergleichsläufen jeweils sieben Sol-Anfragen und elf Jev-Anfragen. Der größte Unterschied war, wie oft das Modell den nächsten Arbeitsschritt bestimmen musste.

## Die Kurzfassung für eine Folie

| Vom Auftrag bis zum Abschlussbericht | Computer Use auf dem Mac | Rust + Jev + Sol, Mittelwert |
| ------------------------------------ | -----------------------: | ---------------------------: |
| Laufzeit                             |                 7:08 min |                     2:03 min |
| Sol-Anfragen                         |                       50 |                            7 |
| Sol-Tokens einschließlich Cache      |                2.366.028 |                       91.929 |
| Rechnerischer Sol-Preis              |               0,4720 USD |                   0,0527 USD |
| Zusätzliche Jev-Anfragen             |                        0 |                           11 |

**In diesem Fall** dauerte Computer Use etwa **3,5-mal so lange**. Es verarbeitete **25,7-mal so viele Sol-Tokens** und hatte einen **8,95-mal so hohen rechnerischen Sol-Preis**. Das ist kein Vergleich der Gesamtkosten: Jev kommt auf der Rust-Seite hinzu (geschätzt 0,0021 USD), und der Host nutzte ein Abo. Die Zahlen stammen von **einem Kleidungsstück, einem Host-Lauf und zwei Rust-Läufen**.

## Was wurde verglichen?

Die Aufgabe war, in Firefox aus einem Übersichtsfoto eines dunkelgrünen COS-Oberteils mit Zollstock und einem Foto des Materialetiketts ein deutsches Vinted-Formular auszufüllen. Vorgegeben waren die Hauptkategorie Herren und ein Preis von 18 €. Das Titelbild sollte nach Möglichkeit ohne Zollstock erscheinen. Der Entwurf sollte geprüft, aber **weder gespeichert noch veröffentlicht** werden.

### Computer Use: Das Modell steuert die sichtbare Oberfläche

Der Host-Agent betrachtete den Bildschirm, entschied über den nächsten Schritt, bediente die Oberfläche und prüfte das Ergebnis mit weiteren Bildschirmaufnahmen. Er verwendete weder die Vinted-API noch den DOM-Zugriff unserer Bridge. Allerdings schrieb und verwendete er eigene lokale Hilfsprogramme. Es war also kein Test eines Modells ohne Werkzeuge.

| Werkzeug                 | Funktion im Versuch                               |
| ------------------------ | ------------------------------------------------- |
| `screencapture`          | Bildschirm aufnehmen und Ergebnisse kontrollieren |
| Swift mit CoreGraphics   | Maus bewegen, klicken, ziehen und scrollen        |
| `osascript` und `pbcopy` | Tastatureingaben und Einfügen von Text            |
| Vorschau und `sips`      | Kopie zuschneiden und Details vergrößern          |

Der Swift-Helfer enthielt keine Vinted-Regeln. Er multiplizierte die übergebenen Koordinaten mit dem festen Faktor `0.756`. Das funktionierte für dieses Bildschirm-Setup, ist aber keine allgemeine Kalibrierung für andere Auflösungen und Skalierungen.

Im ersten Auftrag stehen **55 sichtbare Werkzeugaufrufe**: 24-mal `bash`, 30-mal `read` und einmal `write`. Die 30 Bildlesevorgänge umfassen 26 Bildschirmaufnahmen, zwei Originalfotos und zwei Detailausschnitte. Ein Shell-Aufruf konnte mehrere Klicks oder Tastendrücke bündeln. Die 55 Aufrufe sind daher weder 55 einzelne Computeraktionen noch 55 Modellanfragen. Das Erstellen und Kompilieren des Swift-Helfers ist in der Laufzeit enthalten.

### Rust + Jev + Sol: Das Modell entscheidet, Rust führt aus

Sol beurteilt Fotos, formuliert den Text, liest Messpunkte ab und übernimmt offene Entscheidungen. Jev beantwortet gezielte Bildfragen, unter anderem zu Kategorie, Etikett, Material und Farbe. Rust bereitet Bilder auf, berechnet Maße aus den Messpunkten und bedient das Formular über die Firefox-Bridge. Die Auswahlmöglichkeiten werden aus dem aktuellen Formular gelesen, nicht aus einer festen Liste für dieses Kleidungsstück.

Beide Läufe verwendeten den Rust-Debug-Build, `--once --new-tab`, jeweils einen neuen Tab und eine eigene SQLite-Datei. In beiden Fällen wurden 73 Bridge-Kommandos ausgeführt, ohne dass Sol jedes einzeln planen musste. Die abschließende Formularprüfung erforderte keine weitere Korrekturrunde. Das bedeutet nicht, dass die vorausgegangenen Schritte fehlerfrei oder die eingetragenen Werte sachlich richtig waren.

## Was stand tatsächlich im Formular?

| Feld            | Computer Use                    | Rust + Jev + Sol              |
| --------------- | ------------------------------- | ----------------------------- |
| Fotos           | Zwei, Übersicht zugeschnitten   | Zwei, Übersicht zugeschnitten |
| Marke und Farbe | COS, Dunkelgrün                 | COS, Dunkelgrün               |
| Material        | Baumwolle und Elastan           | Baumwolle und Elastan         |
| Preis           | 18 € nach Korrektur der Eingabe | 18 €                          |
| Kategorie       | Pullover & Sweater → Sweater    | Tops & T-Shirts → T-Shirts    |
| Größe           | Offen                           | S, geschätzt                  |
| Zustand         | Offen                           | Gut, geschätzt                |
| Länge           | ca. 68 cm                       | 66 bzw. 69 cm                 |
| Schulterweite   | Offen                           | 41 cm                         |
| Paketgröße      | Mittel, Vorauswahl beibehalten  | Klein, geschätzt              |

**Die Verifikation prüft die Übertragung, nicht die Wahrheit.** Ein korrekt eingetragenes „S“ beweist nicht, dass das Oberteil Größe S hat. Auch die passende Kategorie ist durch diese drei Läufe nicht entschieden. Für Größe und Zustand hatte der Rust-Agent ausdrücklich die Erlaubnis zu schätzen. Der Host-Agent war zurückhaltender. Die Zahl ausgefüllter Felder ist deshalb kein fairer Qualitätsmaßstab für sich allein.

Bei der Schulterweite verwies der Host-Agent auf die von Vinted verlangte Rückansicht, die nicht vorlag. Der Rust-Workflow erlaubte unter bestimmten Voraussetzungen die Messung von vorne. Interessant ist auch die Länge: Die beiden Rust-Läufe ermittelten fast denselben Maßstab (27,78 bzw. 27,75 Pixel pro Zentimeter), aber unterschiedliche obere Messpunkte. Bei gleicher unterer Bildkoordinate ergaben sich **66,3 und 68,5 cm** vor dem Runden. Die deterministische Berechnung kann eine unsichere Wahl der Messpunkte nicht ausgleichen. Zur Beurteilung der Genauigkeit müsste man das Kleidungsstück nach derselben Anleitung real nachmessen.

## Woher kommen die Zahlen?

### Host: Pi-Sitzungsprotokoll und HTML-Export

Die Quelle ist der lokale Chat-Export `tmp/vinted-chatverlauf.html`. Er enthält die sichtbaren Werkzeugaufrufe und das Ergebnis einer nachträglichen Auswertung der ursprünglichen Pi-Sitzungsdatei (`PI_SESSION_FILE`). **Die Tokens wurden nicht aus der Länge des HTML-Textes, der Bildgröße oder der Zahl der Screenshots geschätzt.**

Die im Chat dokumentierte Auswertung gruppierte die Sitzungsnachrichten nach Nutzerauftrag. Für jede Assistentennachricht mit `usage` summierte sie die numerischen Nutzungsfelder und die Werte unter `usage.cost`. Außerdem zählte sie die Nachrichten mit `usage.cacheRead > 0`. Ausgewertet wurde nur die erste Gruppe: der eigentliche Vinted-Auftrag. Die späteren Fragen zu AppleScript und Kosten sowie der Chat-Export selbst sind nicht enthalten.

Der HTML-Export belegt das **aggregierte Ergebnis** dieser Abfrage. Er enthält nicht für jede einzelne Modellantwort das vollständige ursprüngliche `usage`-Objekt. Für eine unabhängige Neuberechnung auf Anfrageebene wäre die ursprüngliche Pi-Sitzungsdatei nötig.

Als Zeitgrenzen dienen die Zeitstempel des ersten Nutzerauftrags und des zugehörigen Abschlussberichts: `09:19:35.719` bis `09:26:44.197` UTC, also **428,478 Sekunden**. Der Agent selbst meldete 6:29 Minuten für ein engeres Zeitfenster seiner Bedienung. Für den Vergleich verwenden wir die Zeit bis zur Antwort, nicht nur bis zur letzten Browseraktion.

### Rust-Workflow: SQLite, Performance-Zusammenfassung und Ereignisprotokoll

Die Vergleichsläufe waren `draft-orbYS1` und `draft-xh3SZ3`. Für jeden Lauf wurden drei lokale Quellen abgeglichen:

1. **`agent.sqlite`** unter `tmp/draft-test-runs/`: In der Tabelle `entries` wurden aus dem JSON-Feld `record` die Assistentennachrichten mit `usage` ausgewertet. Daraus stammen die getrennten Werte für Eingabe, Cache und Ausgabe sowie die Anzahl der Antworten mit Cache-Nutzung.
2. **`performance.json`** unter `tmp/drafts/<draft-id>/`: Gesamtzeit, Modellgenerierungen, Sol-Tokens, Sol-Kosten, Bridge-Kommandos und Korrekturrunden. Die [CLI](../vinted-agent/src/cli.ts) liest beim Start den bisherigen Nutzungsstand. [DraftTrace](../vinted-agent/src/performance.ts) zieht diesen pro Modell vom Endstand ab. So zählen ältere Unterhaltungen einer wiederverwendeten SQLite-Datei nicht erneut. Die Summen stimmten hier mit den einzeln ausgewerteten Modellantworten überein.
3. **`events.jsonl`** im jeweiligen Draft-Ordner: Die separaten Jev-Werte sind die Summe von `input_tokens` und `output_tokens` der Ereignisse `jev.request`, siehe [Rust-Nutzungsprotokoll](../vinted-draft/src/usage.rs). Die ungerundeten Messwerte stammen aus `reading-*/report.json`.

Die Rust-Zeit ist die vom Agenten gemessene Zeit vom Start der Laufprotokollierung bis zur Abschlussprüfung. Die Zeitgrenzen sind mit denen des Host-Exports vergleichbar, aber nicht identisch instrumentiert. Die Gesamtzeiten wurden nicht aus Einzelzeiten addiert, da sich Arbeitsschritte überlappen können.

### Rohwerte pro Lauf

| Messwert                             |      Host |    Rust 1 |    Rust 2 |
| ------------------------------------ | --------: | --------: | --------: |
| Dauer in Sekunden                    |   428,478 |   121,745 |   123,387 |
| Sol-Anfragen                         |        50 |         7 |         7 |
| Davon mit `cacheRead > 0`            |        49 |         6 |         6 |
| `input` – ungecachte Eingabe         |    98.235 |    18.371 |    18.384 |
| `cacheRead` – gelesener Kontext      | 2.262.866 |    72.622 |    72.737 |
| `cacheWrite` – geschriebener Kontext |         0 |         0 |         0 |
| `output` – Ausgabe                   |     4.927 |       867 |       876 |
| `totalTokens` – Sol gesamt           | 2.366.028 |    91.860 |    91.997 |
| `cost.total` – Sol, USD              | 0,4720266 | 0,0526742 | 0,0528017 |
| Jev-Eingabetokens                    |         0 |    49.494 |    49.494 |
| Jev-Ausgabetokens                    |         0 |     2.070 |     2.070 |

Für die Vergleichsfaktoren wurden die beiden Rust-Werte jeweils **vor dem Runden** gemittelt. Die Zahl der Sol-Anfragen entspricht hier den protokollierten Modellantworten mit Nutzungsdaten, nicht einer unabhängigen Zählung aller HTTP-Versuche.

## Wie erkennt man einen Cache-Treffer?

`usage.cacheRead` gibt an, wie viele Tokens einer Anfrage laut Nutzungsprotokoll aus dem Kontext-Cache gelesen wurden. Es geht nicht um den lokalen Vinted-Kategoriecache, HTTP-Caching oder gespeicherte Bilder. Zwei Kennzahlen beantworten unterschiedliche Fragen:

- **Wie oft wurde der Cache genutzt?** 49 von 50 Host-Anfragen hatten `cacheRead > 0`, also **98 % der Anfragen**. Das ist keine Zählung interner Cache-Zugriffe.
- **Welcher Anteil der Eingabe kam aus dem Cache?** `2.262.866 / (98.235 + 2.262.866) = 95,84 %` der Eingabetokens. In den beiden Rust-Läufen waren es jeweils rund 79,8 %. `cacheWrite` war in allen drei Läufen null.

In der hier verwendeten Pi-Darstellung ist `input` bereits die **ungecachte** Eingabe. Die Kontrollrechnung lautet:

```text
Gesamttokens = input + cacheRead + cacheWrite + output
             = 98.235 + 2.262.866 + 0 + 4.927
             = 2.366.028
```

Das separat ausgewiesene Host-Feld `reasoning` mit 728 Tokens wird nicht noch einmal addiert. Die Rechnung stimmt bereits mit `totalTokens` überein. Dasselbe gilt für die verarbeiteten Bilder: Es wird kein zusätzlicher geschätzter Screenshot-Preis aufgeschlagen. Andere Anbieter können Eingabe und Cache anders aufschlüsseln; die Formel sollte nicht ungeprüft auf deren Rohdaten übertragen werden.

Die 2,37 Millionen Tokens sind **kumuliert über 50 Anfragen**, nicht die Größe eines einzelnen Kontextfensters. Derselbe Kontext kann bei vielen aufeinanderfolgenden Entscheidungen erneut zählen.

## Wie wurden die Kosten berechnet?

Die primäre Quelle ist die Summe der protokollierten `usage.cost.total`-Werte. Zur Kontrolle lassen sich aus den Teilbeträgen und Tokenzahlen die von Pi in diesen Läufen verwendeten Rechensätze ableiten. Das sind **keine behaupteten aktuellen Listenpreise** und keine Rechnung des Anbieters.

| Sol-Komponente     | USD je 1 Mio. Tokens | Host: Tokens × Satz / 1 Mio. | Rust: mittlerer Betrag |
| ------------------ | -------------------: | ---------------------------: | ---------------------: |
| Ungecachte Eingabe |                 2,00 |                0,1964700 USD |          0,0367550 USD |
| Cache-Lesen        |                 0,10 |                0,2262866 USD |         0,00726795 USD |
| Ausgabe            |                10,00 |                0,0492700 USD |          0,0087150 USD |
| **Summe**          |                      |            **0,4720266 USD** |     **0,05273795 USD** |

```text
Host = (98.235 × 2,00 + 2.262.866 × 0,10 + 4.927 × 10,00) / 1.000.000
     = 0,4720266 USD

Rust-Mittelwert = (0,0526742 + 0,0528017) / 2 = 0,05273795 USD
Verhältnis      = 0,4720266 / 0,05273795 ≈ 8,95
```

Für Cache-Schreibvorgänge fiel in diesen Läufen kein Betrag an. Ein Schreibpreis lässt sich daraus nicht ableiten. Trotz des niedrigen Lesepreises verursachte der gelesene Kontext rund **48 % des kalkulierten Host-Preises**. Das erklärt, warum eine hohe Cache-Quote und ein hoher Gesamtverbrauch gleichzeitig möglich sind.

**Was hat das Abo tatsächlich gekostet?** Der Host lief über eine Subscription. `totalFromProvider` war nicht als wahr ausgewiesen. Die Beträge sind rechnerische API-Äquivalente, weder nachgewiesene Zusatzkosten noch ein Maß für das verbrauchte Abo-Kontingent. Für einen vollständigen Preisvergleich bräuchten wir außerdem die tatsächliche Jev-Abrechnung. Die 51.564 Jev-Tokens pro Rust-Lauf dürfen nicht einfach mit Sol-Preisen multipliziert werden.

### Wie teuer sind die spezialisierten Jev-Entscheidungen?

Für `jev-1.14.0` nennt [TypeSafe](https://docs.typesafe.ai/models.md) einen Standardpreis von 0,042 USD je Million Eingabetokens, Ausgabe kostenlos. Die folgende Schätzung verwendet diesen Tarif ohne regionale Aufschläge oder Rabatte. Für jede Zeile: `jev.request` nach `purpose` gruppieren, Anfragen, `elapsed_ms` und `input_tokens` über beide Läufe summieren und jeweils durch zwei teilen. Preis = Eingabetokens × 0,042 / 1.000.000.

| Jev-Aufgabe pro COS-Lauf                             | Anfragen | Eingabetokens | Summe der Anfragezeiten |             USD |
| ---------------------------------------------------- | -------: | ------------: | ----------------------: | --------------: |
| `category`                                           |        3 |        12.428 |                1.026 ms |     0,000521976 |
| `materials`                                          |        3 |        14.239 |                1.285 ms |     0,000598038 |
| `color`                                              |        1 |         4.365 |                371,5 ms |     0,000183330 |
| **Diese drei Aufgaben**                              |    **7** |    **31.032** |          **2.682,5 ms** | **0,001303344** |
| **Alle inkl. `overview`, `label_scan`, `condition`** |   **11** |    **49.494** |            **4.189 ms** | **0,002078748** |

Die sieben Anfragen betreffen nur die genannten Entscheidungen. Der gemeinsam genutzte Etikettenscan steht in der Gesamtzeile. Lokale Bildverarbeitung, Menübedienung und Wartezeiten auf das Formular fehlen in beiden Zeitangaben. Die Summe ist keine garantierte Zeitersparnis bei einem Modellwechsel. Zusammen mit Sol ergeben sich rechnerisch 0,054816698 USD pro Rust-Lauf. Weniger Modellaufrufe allein sind deshalb kein gutes Optimierungsziel.

## Was folgt daraus für die Architektur?

Der Host-Agent konnte die Aufgabe mit wenig eigener Software bewältigen und sogar ein Problem beim Einfügen des Preises über die sichtbare Oberfläche korrigieren. Er musste dafür häufig auf den nächsten Bildschirm schauen. Bei der Rust-Variante brauchte Sol weniger Entscheidungen, weil Rust viele Eingaben und Kontrollen anhand des Formularzustands ausführte. Der Versuch isoliert allerdings nicht, wie viel dieses Unterschieds auf Rust, Jev, den Prompt oder die einmalige Einrichtung des Swift-Helfers entfällt.

**Die nächste prüfbare Frage:** Reichen wenige strukturierte Sol-Anfragen für die fachlichen Entscheidungen, wenn Rust weiterhin die Browseraktionen und die Verifikation übernimmt? Dafür lassen sich drei Varianten vergleichen:

1. **Rust + Jev + Sol:** heutige spezialisierte Bildfragen und Agent als Rückfalloption.
2. **Rust + Sol:** Sol erstellt einen strukturierten Entwurf und beurteilt dynamische Optionen. Rust führt aus und prüft.
3. **Computer Use:** Sol bedient die sichtbare Oberfläche mit lokalen Eingabewerkzeugen.

Für einen faireren Vergleich sollten alle Varianten dieselben Regeln für Schätzungen und offene Felder erhalten. Zuerst lassen sich die fachlichen Entscheidungen mit zwölf unterschiedlichen Bildserien aus dem lokalen Export blind vergleichen. Danach folgen wiederholte Browserläufe mit identischen Eingaben und getrennten Sitzungen. Neben Zeit und Preis zählen falsche Einträge, bewusst offene Felder, manuelle Eingriffe und die Streuung zwischen Wiederholungen. Die Messgenauigkeit braucht einen separaten Referenztest mit Zollstock und real nachgemessenen Werten.

Die privaten Chatverläufe, Screenshots, Fotos, Sitzungsspeicher und Inseratsdaten sind nicht Bestandteil dieses Dokuments und werden nicht mit eingecheckt.
