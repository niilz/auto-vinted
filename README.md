# auto-vinted

Bereitet aus lokalen Fotos ein Vinted-Formular vor. **Prüfen, als Entwurf speichern und veröffentlichen musst du selbst in Firefox.** Bilder werden schon beim Ausfüllen an Vinted und zur Analyse an die Modellanbieter übertragen.

## Start im Devcontainer

Benötigt werden aktuelles stabiles Rust, Node.js 24 oder neuer, Firefox mit Violentmonkey auf dem Host und eine Internetverbindung für Vinted und die Modelle.

1. `./scripts/setup.sh` aus dem Projektverzeichnis ausführen. Den Jev-Schlüssel in `vinted-draft/.env` nach `.env.example` konfigurieren und Pi einmal per OAuth anmelden. Für eine einmalige Browserkopplung optional [VINTED_BRIDGE_TOKEN konfigurieren](vinted-bridge/README.md). Keine Schlüssel in den Chat kopieren.
2. In einem Terminal `./scripts/start-bridge.sh` ausführen. **Port 4720 privat auf 127.0.0.1:4720 weiterleiten.** In Firefox auf dem Host `http://127.0.0.1:4720/vinted-bridge.user.js` öffnen. Das mitgelieferte Userscript **1.3.0** in Violentmonkey installieren und einen leeren Tab [wie hier beschrieben koppeln](vinted-bridge/README.md). Ein Seiten-Reload installiert kein Update.
3. In einem zweiten Terminal starten, Übersicht mit Zollstock zuerst, dann Detailbilder:

   ```sh
   ./scripts/run-agent.sh --photo tmp/shirt.jpg --photo tmp/etikett.jpg --price 18
   ```

4. Im Firefox-Tab alle Angaben und insbesondere Schätzungen prüfen. Korrekturen sind im laufenden Agenten möglich. Für denselben Artikel siehe [Wiederaufnahme mit `--resume` und automatische Prüfrunden](vinted-agent/README.md). Für den nächsten Artikel im manuellen Betrieb den Agenten beenden, den bisherigen Entwurf zuerst prüfen und ggf. selbst sichern, erst dann den Tab schließen, die Bridge neu starten und ein leeres Formular öffnen. Für getrennte Testtabs siehe unten. Bei unverändertem Schlüssel verbindet sich Violentmonkey automatisch. Kein automatisches Löschen: Arbeitsdateien liegen unter `tmp/drafts/`.

## Wegweiser

| Aufgabe               | Dokumentation                                                                                                                                                                                                                                                         |
| --------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Browser einrichten    | [Bridge, Port und Formularschlüssel](vinted-bridge/README.md) · [Separate Testtabs mit `--once --new-tab`](firefox-tab-test/README.md)                                                                                                                                |
| Entwürfe bearbeiten   | [Agent, Wiederaufnahme und Laufzeitdaten](vinted-agent/README.md) · [Rust-CLI und Einzelbefehle](vinted-draft/README.md)                                                                                                                                              |
| Ablauf verstehen      | [Sequenzdiagramm](docs/sequence-diagram.md) · [Rust-Module und Sitzungszustände](vinted-draft/ARCHITEKTUR.md)                                                                                                                                                         |
| Modelle vergleichen   | [Blindtest und Formularaufnahmen](docs/listing-benchmark.md) · [Computer-Use-Testanleitung](docs/computer-use-test.md) · [Messwerte und Kostenrechnung](docs/computer-use-vergleich.md)                                                                               |
| Verhalten des Agenten | [Entwurfsregeln](.agents/skills/vinted-draft/SKILL.md) · [Beschreibung](.agents/skills/vinted-beschreibungen/SKILL.md) · [Katalogauszug](.agents/skills/vinted-beschreibungen/katalogregeln.md) · [Manuelle Prüffälle](.agents/skills/vinted-beschreibungen/tests.md) |
| Code prüfen           | [Tests und Audits](docs/checks.md) · [Inaktive CI-Vorlage](docs/ci.yml.example)                                                                                                                                                                                       |
| Sicherheit            | [Vertrauensgrenzen und private Daten](docs/security.md) · [Schwachstellen melden](SECURITY.md)                                                                                                                                                                        |

## Offene Arbeiten

- **Modellvergleich:** Im [Kategoriebenchmark](docs/listing-benchmark.md#kategoriebenchmark-jev-sol-und-frühe-übergabe) fehlen für vier Jev-Suchläufe die Untermenüs „Mäntel“ und „Jeans“. Nur diese Zweige nacherfassen und die offenen Suchläufe prüfen. Zustand anhand sichtbarer Gebrauchsspuren bewerten und Enthaltungen getrennt zählen.
- **Maße:** Nach bestätigten Attributen erneut nach Maßfeldern suchen. Für fehlende Eingaben eine verlässliche Messung mit Maßstab unabhängig vom Formular ermöglichen. Bestätigte Werte mit Messweise und Einheit in die Beschreibung übernehmen, nicht aus Etikettgrößen ableiten.
- **Qualitätssicherung:** Über die Aktivierung der CI-Vorlage und zusätzliche Lint-Regeln separat entscheiden. Es läuft derzeit keine GitHub-Actions-Pipeline aus diesem Repository.

Laufende Aufgaben hier pflegen. Messwerte und Versuchsgrenzen gehören in die jeweilige Testdokumentation, abgeschlossene Änderungen in die Git-Historie. Private Laufdaten unter `tmp/` sind keine Aufgabenliste.

Für einen reinen Beschreibungstext in Pi reicht `/skill:vinted-beschreibungen` mit den Artikeldaten. Die eingeschränkten Tool-Rechte gelten nur im dedizierten `vinted-agent`, nicht in einem allgemeinen Coding-Agenten.
