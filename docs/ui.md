# Studio-Frontend (`pi-durable` Single-Port `4720`)

`./scripts/start-ui.sh` startet **Web-Frontend, `pi-durable`-Session und die Rust-Bridge gemeinsam hinter Port `4720`**. Es werden keine zusätzlichen weitergeleiteten Ports und kein Dateikopieren über die Devcontainer-Grenze benötigt.

## Start

1. Falls noch ein separates `./scripts/start-bridge.sh` auf Port `4720` läuft, dieses einmalig mit `Ctrl+C` beenden.
2. Im Projektverzeichnis starten:

   ```sh
   ./scripts/start-ui.sh
   ```

3. Die im Terminal ausgegebene URL `http://127.0.0.1:4720/?auth=<token>` in Firefox öffnen.
4. Im Studio oben auf **„↗ Vinted-Popup“** klicken, um `https://www.vinted.de/items/new` in einem **eigenen sichtbaren Fenster** neben Studio zu öffnen (verhindert die Firefox-Timer-Drosselung verdeckter Hintergrund-Tabs; einmalige Userscript-Installation und Kopplung siehe [Firefox-Bridge](../vinted-bridge/README.md)).
5. Fotos direkt per Drag & Drop (oder `Ctrl+V`) in die Dropzone ziehen (**Platz `01` = Übersicht mit aufgeklapptem Zollstock**), optional Wunschpreis und Zusatzinfos eintragen und **„▶ Entwurf starten“** klicken.
6. Angaben und insbesondere `(geschätzt – bitte prüfen)`-Felder sowie das eingebettete **Mess-Kontrollbild** prüfen. Speichern und Veröffentlichen erfolgen weiterhin ausschließlich manuell in Firefox.
7. Für den nächsten Artikel den alten Vinted-Tab schließen, ein neues `https://www.vinted.de/items/new` öffnen und oben rechts **„⟳ Neuer Artikel“** klicken (setzt Sitzung, Foto-Staging und interne Bridge automatisch zurück).

## Datenhaltung & Sicherheit

- **Single-Port-Trennung auf `:4720`:** Violentmonkey- und Tab-Routen (`/vinted-bridge.user.js`, `/health`, `/dom`, `/commands`, `/commands/*`, `/tabs/*`) werden unverändert an die intern auf `127.0.0.1:0` laufende Rust-Bridge weitergeleitet. Dort gelten alle Prüfungen aus [Sicherheit und Bedrohungsmodell](security.md) unverändert.
- **UI-Schutz:** Studio-Routen (`/` und `/api/*`) verlangen ein beim Start zufällig erzeugtes 256-Bit-Session-Cookie (`HttpOnly; SameSite=Strict`), strikte `Host`-Header-Prüfung (`127.0.0.1` / `localhost`), `X-Vinted-UI: 1` + Same-Origin-Prüfung auf allen Mutationen, strikte CSP per Nonce und lehnen `OPTIONS` ohne CORS-Header mit `403` ab.
- **Datensparsamkeit:**
  - Die `pi-durable`-Konversation läuft standardmäßig im RAM (`MemoryStorage`) und überlebt Browser-Reloads (`F5`), ohne zusätzliche Bildkopien in SQLite abzulegen (optional per `--db PFAD.sqlite` aktivierbar).
  - Gedroppte Fotos liegen temporär mit `0600` unter `tmp/ui-staging/` und werden bei **„⟳ Neuer Artikel“** sowie beim Beenden von `start-ui.sh` automatisch gelöscht.
  - Arbeitsdateien des Rust-Workflows unter `tmp/drafts/` bleiben wie in [Sicherheit und Bedrohungsmodell](security.md) beschrieben bis zur manuellen Löschung erhalten.
