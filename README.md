# auto-vinted

Lokaler, kostensensitiver Workflow zur Erstellung von Vinted-Entwürfen (ohne automatische Veröffentlichung).

- **Rust-Core & CLI:** [`vinted-draft/`](vinted-draft/README.md) ([Architektur & Modulübersicht](vinted-draft/ARCHITEKTUR.md))
- **Browser-Bridge (Firefox / Violentmonkey):** [`vinted-bridge/vinted-bridge.user.js`](vinted-bridge/vinted-bridge.user.js)
- **Ablaufdiagramm:** [`sequence-diagram.txt`](sequence-diagram.txt)

Hermes, Pi, Antigravity oder n8n sind mögliche externe Aufrufer (Foto-Input-Agent), keine Voraussetzungen für das Rust-Tool.

## Agent-Skills (Antigravity, Pi & Hermes)

- **[`vinted-draft`](.agents/skills/vinted-draft/SKILL.md):** Orchestriert den kompletten Entwurf-Workflow (Fotos → Titel/Beschreibung → `vinted-draft create` → Rust-Koordinatengitter ablesen → `measure` + `auto-measurements` → Rückfrage zu offenen Feldern).
- **[`vinted-beschreibungen`](.agents/skills/vinted-beschreibungen/SKILL.md):** Erstellt sachliche, übersichtlich strukturierte (`✅`) Vinted-Titel und -Beschreibungen aus Stichpunkten oder Fotos und weist auf fehlende Angaben hin. Stellt nichts online.

- **Pi:** im Projektverzeichnis `/skill:vinted-draft` oder `/skill:vinted-beschreibungen` (in einer laufenden Sitzung zuerst `/reload`).
- **Antigravity (`agy`) / Hermes:** erkennen die Skills unter `.agents/skills/` automatisch.
