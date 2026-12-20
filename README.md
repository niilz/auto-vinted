# auto-vinted

Bereitet aus lokalen Fotos ein Vinted-Formular vor. **Prüfen, als Entwurf speichern und veröffentlichen musst du selbst in Firefox.** Bilder werden schon beim Ausfüllen an Vinted und zur Analyse an die Modellanbieter übertragen.

## Start im Devcontainer

Benötigt werden aktuelles stabiles Rust, Node.js 24 oder neuer, Firefox mit Violentmonkey auf dem Host und eine Internetverbindung für Vinted und die Modelle.

1. `./scripts/setup.sh` aus dem Projektverzeichnis ausführen. Den Jev-Schlüssel in `vinted-draft/.env` nach `.env.example` konfigurieren und Pi einmal per OAuth anmelden. Für eine einmalige Browserkopplung optional [VINTED_BRIDGE_TOKEN konfigurieren](vinted-bridge/README.md). Keine Schlüssel in den Chat kopieren.
2. In einem Terminal `./scripts/start-bridge.sh` ausführen. **Port 4720 privat weiterleiten**, das aktuelle [Userscript](vinted-bridge/vinted-bridge.user.js) **ab Version 1.2.0** in Firefox installieren und einen leeren Tab [wie hier beschrieben koppeln](vinted-bridge/README.md). Eine alte Userscript-Version funktioniert nicht mehr.
3. In einem zweiten Terminal starten, Übersicht mit Zollstock zuerst, dann Detailbilder:

   ```sh
   ./scripts/run-agent.sh --photo tmp/shirt.jpg --photo tmp/etikett.jpg --price 18
   ```

4. Im Firefox-Tab alle Angaben und insbesondere Schätzungen prüfen. Korrekturen sind im laufenden Agenten möglich. Für denselben Artikel siehe [Wiederaufnahme mit `--resume` und automatische Prüfrunden](vinted-agent/README.md). Für den nächsten Artikel den Agenten beenden, den alten Tab schließen, die Bridge neu starten und ein neues leeres Formular öffnen. Bei unverändertem Schlüssel verbindet sich Violentmonkey automatisch. Kein automatisches Löschen: Arbeitsdateien liegen unter `tmp/drafts/`.

## Komponenten

- [TypeScript-Agent](vinted-agent/README.md): Artikeltexte, Bildbetrachtung und Rückfragen. Verwendet die Skills [Entwurf](.agents/skills/vinted-draft/SKILL.md) und [Beschreibung](.agents/skills/vinted-beschreibungen/SKILL.md).
- [Rust-CLI](vinted-draft/README.md): Bildaufbereitung, Jev, Kategorieauswahl, Maßberechnung und Formularsteuerung.
- [Architektur](vinted-draft/ARCHITEKTUR.md) · [Ablauf](docs/sequence-diagram.md) · [Sicherheit und Grenzen](docs/security.md) · [Prüfungen und Betrieb](docs/checks.md).

Für einen reinen Beschreibungstext in Pi reicht `/skill:vinted-beschreibungen` mit den Artikeldaten. Die eingeschränkten Tool-Rechte gelten nur im dedizierten `vinted-agent`, nicht in einem allgemeinen Coding-Agenten.
