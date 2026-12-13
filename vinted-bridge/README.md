# Firefox-Bridge (nur Entwurfsformular)

1. `./scripts/setup.sh` und `./scripts/start-bridge.sh` im Devcontainer ausführen. In VS Code den Port **4720 privat auf 127.0.0.1:4720** weiterleiten. Kein öffentliches Port-Mapping verwenden.
2. In Firefox das aktuelle `vinted-bridge.user.js` in Violentmonkey installieren bzw. die alte Version ersetzen. Genau einen leeren Tab mit `https://www.vinted.de/items/new` öffnen.
3. Die beim Start genannte Datei `~/.local/state/auto-vinted/bridge.token` im Container lokal öffnen. Den Inhalt nur über das **Violentmonkey-Menü → Entwurfs-Bridge koppeln** im gewünschten Tab einfügen, niemals im Chat oder in Vinted. Die Zwischenablage anschließend leeren. Der Schlüssel bleibt im Userscript nur im Speicher. Bei jedem Bridge-Neustart ändert er sich.
4. Agent starten, in Firefox prüfen und selbst speichern. Für einen neuen Tab die Bridge neu starten und erneut koppeln. `Ctrl+C` beendet die Bridge.

Rust-CLI und Bridge müssen mit demselben Benutzer laufen. HTTP dient nur dem lokalen Transport; die Modellaufrufe benötigen weiterhin Internetzugriff. Die Bridge akzeptiert ausschließlich Loopback-Adressen, den lokalen Sitzungsschlüssel und den Bridge-Marker. Niemals Schlüssel, echte Fotos oder DOM-Snapshots einchecken.

Tests: `node --test vinted-bridge/*.test.js` und `cargo test --manifest-path vinted-draft/Cargo.toml --test bridge`.
