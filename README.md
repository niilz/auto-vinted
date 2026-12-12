# auto-vinted

Das eigenständige Rust-Tool liegt in [`vinted-draft/`](vinted-draft/README.md). Dort stehen die Startbefehle und der [Modulplan](vinted-draft/ARCHITEKTUR.md). Hermes und n8n sind mögliche externe Aufrufer, keine Voraussetzungen für das Tool.

## Vinted-Titel und -Beschreibungen (Pi & Antigravity)

Der [Vinted-Skill](.agents/skills/vinted-beschreibungen/SKILL.md) erstellt aus Stichpunkten oder Fotos einen Titel und eine Artikelbeschreibung und weist auf fehlende Angaben hin. Er stellt nichts online.

- **Pi:** im Projektverzeichnis `/skill:vinted-beschreibungen` gefolgt von den Artikeldaten (in einer laufenden Sitzung zuerst `/reload`, falls der Skill neu hinzugekommen ist).
- **Antigravity (`agy`):** erkennt den Skill unter `.agents/skills/vinted-beschreibungen/` automatisch und nutzt ihn beim Erstellen oder Prüfen von Vinted-Titeln und -Beschreibungen.
