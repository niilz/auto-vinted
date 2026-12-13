# vinted-agent (`@earendil-works/pi-durable`)

Persistenter, crash-resistenter TypeScript-Agent auf Basis von `@earendil-works/pi-durable` und SQLite (`node:sqlite`), der unser reines Rust-Binary [`../vinted-draft/`](../vinted-draft/README.md) steuert.

- **Kein Python, kein separater API-Key:** Liest die bestehenden OAuth-Credentials direkt aus `~/.pi/agent/auth.json` (z. B. ChatGPT-Subscription aus `pi`).
- **Reproduzierbar nach Container-Rebuild:** `package-lock.json` pinnt alle Pakete; `./scripts/setup.sh` installiert und baut deterministisch via `npm ci`.
- **Durable State & Resume:** Jede Konversation, jeder Tool-Aufruf und der Token-/Kostenverbrauch (`pi.usage`) werden in SQLite (`tmp/vinted-agent.sqlite`) gespeichert. Du kannst das Programm beenden und später exakt an der offenen Rückfrage („Größe & Zustand“) weitermachen.
- **Sichere Tools:** `vinted_inspect`, `vinted_create`, `vinted_measure_and_fill`, `vinted_update_attributes` + `vinted_read_photo` (nur freigegebene `photo-N` und erzeugte `grid-N`). Keine Shell, keine allgemeinen Dateitools. Speichern und Veröffentlichen erfolgen manuell in Firefox.

## Setup & Start (vom Repo-Stamm)

```sh
./scripts/setup.sh           # einmalig bzw. nach Devcontainer-Rebuild
./scripts/start-bridge.sh    # Terminal 1: Firefox-Bridge (gilt für jedes Kleidungsstück)
./scripts/run-agent.sh --photo tmp/<uebersicht.jpg> --photo tmp/<etikett.jpg> --price 18
```

## Offline-Tests

```sh
cd vinted-agent
npm run typecheck
npm test
```
