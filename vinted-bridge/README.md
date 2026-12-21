# Firefox-Bridge (nur Entwurfsformular)

## Optional: nur einmal koppeln

Vor dem ersten Start im Devcontainer einmal `openssl rand -hex 32` ausführen. Die Ausgabe als `VINTED_BRIDGE_TOKEN=<Ausgabe>` in `vinted-draft/.env` eintragen (ohne spitze Klammern). Datei mit `chmod 600 vinted-draft/.env` schützen. Eine gleichnamige Prozessvariable hat Vorrang. Genau 64 Hex-Zeichen sind erforderlich; leere oder ungültige Werte verhindern den Start.

Ohne Variable erzeugt die Bridge wie bisher bei jedem Start einen neuen Schlüssel. Dann Schritt 3 nach jedem Neustart wiederholen.

## Start und Kopplung

1. Für den eigenständigen Betrieb `./scripts/setup.sh` und `./scripts/start-bridge.sh` im Devcontainer ausführen. Falls Studio die Bridge bereits betreibt, **keine zweite Bridge starten**. In VS Code Port `4720` privat auf den lokalen Port `4720` weiterleiten. Alternativ mit der Devcontainer-CLI das Docker-Portmapping **`127.0.0.1:4720:4720`** verwenden. Bei `docker ps` muss `127.0.0.1:4720->4720/tcp` stehen, nicht `0.0.0.0:4720->4720/tcp`. Kein Host-Netzwerk verwenden.
2. Bei laufender Bridge **auf dem Host** in Firefox `http://127.0.0.1:4720/vinted-bridge.user.js` öffnen und in Violentmonkey installieren bzw. aktualisieren. Der Download ist ohne Schlüssel möglich: Er bestätigt die Erreichbarkeit, nicht die Kopplung. Für automatische Live-Updates während der Entwicklung im Violentmonkey-Installationsdialog **Track external edits** aktivieren; später reicht ein Klick auf **Violentmonkey-Menü → Userscript aktualisieren** (der gespeicherte Schlüssel bleibt erhalten). Genau einen leeren Tab mit `https://www.vinted.de/items/new` öffnen.
3. Die beim Start genannte Datei `~/.local/state/auto-vinted/bridge.token` im Container lokal öffnen. Den Inhalt nur über das **Violentmonkey-Menü → Entwurfs-Bridge koppeln** im gewünschten Tab einfügen, niemals im Chat oder in Vinted. Die Zwischenablage anschließend leeren. Violentmonkey speichert den Schlüssel dauerhaft im Userscript-Speicher. Bei unverändertem Schlüssel verbinden sich neue Formulartabs automatisch.
4. Agent starten, in Firefox prüfen und selbst speichern. Für einen neuen Artikel den alten Tab **nach der manuellen Prüfung und Speicherung schließen**, die Bridge mit `Ctrl+C` stoppen und neu starten. Im normalen Betrieb bleibt der erste verbundene Tab bis zum Neustart gebunden. Für aufeinanderfolgende Tests kann `--once --new-tab` mit der [Firefox-Erweiterung für Testtabs](../firefox-tab-test/README.md) stattdessen pro Lauf ein neues Formular anfordern. Die bisherigen Tabs bleiben offen.

## Fehler eingrenzen

- Download nicht erreichbar: lokalen Port und Weiterleitung prüfen. Ein erfolgreicher Test im Container allein reicht nicht aus.
- Formular antwortet nicht: `bridge.token` im Violentmonkey-Menü des gewünschten Formulars prüfen. Bei einem neuen zufälligen Schlüssel erneut koppeln. Keine echten Entwürfe neu laden.
- Nur der neue Testtab fehlt: `tabs.token` im separaten Add-on prüfen. Nach jedem Bridge-Neustart ist dieser Schlüssel neu, auch bei festem `VINTED_BRIDGE_TOKEN`.

**Bridge entkoppeln** entfernt den gespeicherten Schlüssel aus Violentmonkey, sperrt ihn aber nicht serverseitig. Zum Widerrufen die Bridge stoppen, den konfigurierten Schlüssel ersetzen oder entfernen, die Bridge neu starten und neu koppeln.

Rust-CLI und Bridge müssen mit demselben Benutzer laufen. HTTP dient nur dem lokalen Transport; die Modellaufrufe benötigen weiterhin Internetzugriff. Docker leitet an die Container-Netzwerkkarte weiter, nicht an das Container-Loopback. Deshalb lauscht der Server in erkannten Docker-Devcontainern (`/.dockerenv` und `/usr/local/etc/vscode-dev-containers`) auf `0.0.0.0:4720`, sonst nur auf Loopback. Für reines Loopback auch im Container `BRIDGE_ADDR=127.0.0.1:4720 ./scripts/start-bridge.sh` verwenden. Der Rust-Client und Firefox nutzen stets Loopback. Ohne Schlüssel ist `HTTP 403` unter `http://127.0.0.1:4720/health` das erwartete Ergebnis. Niemals Schlüssel, echte Fotos oder DOM-Snapshots einchecken.

Tests: `node --test vinted-bridge/*.test.js` und `cargo test --manifest-path vinted-draft/Cargo.toml --test bridge`.
