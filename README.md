# auto-vinted

Lokaler, kostensensitiver Workflow zur Erstellung von Vinted-Entwürfen (ohne automatische Veröffentlichung).

- **Rust-Core & CLI:** [`vinted-draft/`](vinted-draft/README.md) ([Architektur & Modulübersicht](vinted-draft/ARCHITEKTUR.md))
- **Persistenter Agent (`pi-durable`):** [`vinted-agent/`](vinted-agent/README.md)
- **Browser-Bridge (Firefox / Violentmonkey):** [`vinted-bridge/vinted-bridge.user.js`](vinted-bridge/vinted-bridge.user.js)
- **Ablaufdiagramm:** [`sequence-diagram.txt`](sequence-diagram.txt)

## Schnellstart (auch nach Devcontainer-Rebuild)

```sh
# 1. Deterministisches Setup (baut Rust-Core & installiert/baut vinted-agent aus package-lock.json):
./scripts/setup.sh

# 2. Terminal 1 – lokale Firefox-Bridge starten (gilt für jedes Kleidungsstück, kein --plan nötig):
./scripts/start-bridge.sh

# 3. Terminal 2 – persistenten Agent mit beliebigen Fotos starten (Firefox auf /items/new geladen):
./scripts/run-agent.sh --photo tmp/<uebersicht-mit-zollstock.jpg> --photo tmp/<etikett.jpg> --price 18
```

## Agent-Skills (Antigravity, Pi & `vinted-agent`)

- **[`vinted-draft`](.agents/skills/vinted-draft/SKILL.md):** Orchestriert den kompletten Entwurf-Workflow (Fotos → Titel/Beschreibung → `vinted-draft create` → Rust-Koordinatengitter ablesen → `measure` + `auto-measurements` → Rückfrage zu offenen Feldern).
- **[`vinted-beschreibungen`](.agents/skills/vinted-beschreibungen/SKILL.md):** Erstellt sachliche, übersichtlich strukturierte (`✅`) Vinted-Titel und -Beschreibungen aus Stichpunkten oder Fotos und weist auf fehlende Angaben hin. Stellt nichts online.

- **Pi:** im Projektverzeichnis `/skill:vinted-draft` oder `/skill:vinted-beschreibungen` (in einer laufenden Sitzung zuerst `/reload`).
- **Antigravity (`agy`) / `vinted-agent`:** laden die Skills unter `.agents/skills/` automatisch.
