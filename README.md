# auto-vinted

Lokaler, kostensensitiver Workflow zur Erstellung von Vinted-Entwürfen (ohne automatische Veröffentlichung).

- **Rust-Core & CLI:** [`vinted-draft/`](vinted-draft/README.md) ([Architektur & Modulübersicht](vinted-draft/ARCHITEKTUR.md))
- **Browser-Bridge (Firefox / Violentmonkey):** [`vinted-bridge/vinted-bridge.user.js`](vinted-bridge/vinted-bridge.user.js)
- **Ablaufdiagramm:** [`sequence-diagram.txt`](sequence-diagram.txt)

Hermes, Pi, Antigravity oder n8n sind mögliche externe Aufrufer (Foto-Input-Agent), keine Voraussetzungen für das Rust-Tool.

## Vinted-Titel und -Beschreibungen (Pi & Antigravity)

Der [Vinted-Skill](.agents/skills/vinted-beschreibungen/SKILL.md) erstellt aus Stichpunkten oder Fotos einen Titel und eine Artikelbeschreibung und weist auf fehlende Angaben hin. Er stellt nichts online.

- **Pi:** im Projektverzeichnis `/skill:vinted-beschreibungen` gefolgt von den Artikeldaten (in einer laufenden Sitzung zuerst `/reload`, falls der Skill neu hinzugekommen ist).
- **Antigravity (`agy`):** erkennt den Skill unter `.agents/skills/vinted-beschreibungen/` automatisch und nutzt ihn beim Erstellen oder Prüfen von Vinted-Titeln und -Beschreibungen.
