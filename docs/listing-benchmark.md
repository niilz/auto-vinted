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
