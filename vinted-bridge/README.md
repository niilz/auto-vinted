# vinted-bridge (Violentmonkey Userscript `v0.7.0`)

Autonome lokale DOM-Brücke zwischen deinem normalen Firefox (`https://www.vinted.de/items/new*`) und `vinted-draft bridge` (im Devcontainer oder auf dem Host).

- **Kein Playwright:** nutzt den bereits geöffneten Firefox-Tab. Das garantiert nicht, dass Vinted Automatisierung akzeptiert.
- **Keine manuellen Klicks & kein Token-Kopieren:** Das Userscript pollt automatisch `GET /commands/next` (`127.0.0.1:4720`) und führt Foto-Uploads (`DataTransfer`), Texteingaben, Kategorie-Drilldowns und Dropdown-/Checkbox-Klicks direkt im offenen Tab aus.
- **Sicherheit:** `X-Vinted-Bridge: 1` + strikte `OPTIONS`-/Origin-Ablehnung schützen gegen normale fremde Webseiten, sind aber keine Authentifizierung gegenüber anderen lokalen Prozessen. Den Port am Host nur an Loopback binden, nicht öffentlich freigeben. Klicks auf Vinteds Veröffentlichen-Button (`upload-form-save-button` / `Hochladen`) sind sowohl in Rust als auch im Userscript hart gesperrt.

## Einmaliges Setup / Update in Firefox (~20 Sekunden)

1. Auf das **Violentmonkey**-Icon klicken → Skript **„Vinted Draft Local Bridge“** bearbeiten (oder per **„+“** neu anlegen).
2. Den kompletten Inhalt von [`vinted-bridge.user.js`](vinted-bridge.user.js) (`v0.7.0`) einfügen und speichern (`Cmd+S`).
3. `https://www.vinted.de/items/new` einmal neu laden — unten rechts zeigt ein grüner Punkt die aktive Verbindung.

## Automatisches Öffnen und Optionen

Ab v0.6.0 erzeugt `bridge-exec click` vor `click()` auch Pointer-/Maus-Ereignisse. Damit können auf `pointerdown` reagierende Radix-Trigger geöffnet werden. Deaktivierte Ziele und die bekannten Veröffentlichungs-Buttons werden abgelehnt. Die Ereignisse bleiben synthetisch; ob Vinted sie verarbeitet, muss anhand des zurückgelieferten DOM geprüft werden. Keine automatische Klick-Wiederholung, die ein geöffnetes Menü wieder schließen könnte.

Ab v0.7.0 wird `aria-expanded` vor und nach den Pointer-Ereignissen geprüft. Wenn sich der Zustand bereits geändert hat, unterbleibt das zusätzliche `click()`. Bei einem Menü ohne Zustandsänderung meldet die Bridge einen Fehler statt einen vermeintlichen Erfolg. Die Rückmeldung enthält Skriptversion und Zwischenzustände; sie ersetzt keine Prüfung der geladenen Optionen.

Menücontainer wie `category-list`, die Texte mehrerer Einträge zusammenfassen, werden aus `open_options` entfernt. Der vollständige Text bleibt als Diagnose unter `overlays` verfügbar. Nach Auswahl einer Kategorie muss der DOM erneut ausgelesen werden, weil Unterkategorien und Formularfelder dynamisch nachgeladen werden.

## Automatische Menü-Snapshots

Ab v0.5.0 beobachtet das Userscript sichtbare `[data-radix-popper-content-wrapper]` direkt unter `body`. Beim Öffnen oder Wechseln einer Kategorieebene sendet es automatisch den aktuellen DOM an `/dom`. Der Snapshot wird vor einem möglichen Fokusverlust erfasst: Du kannst das Menü öffnen und anschließend zum Terminal wechseln. Die Datei landet unter `tmp/vinted-dom/*-radix-menu-auto.json`.

`open_options` enthält erkannte Bedienelemente; `overlays` enthält zusätzlich begrenzten Menütext zur Diagnose. Dieser Text ist **keine auswählbare Option**. Virtuell erst beim Scrollen erzeugte Einträge sind erst nach ihrer Darstellung erfassbar. Der Beobachter klickt nichts, führt keine Jev-Anfragen aus und speichert keinen Vinted-Entwurf. Tests: `node --test vinted-bridge/*.test.js` vom Repository-Stamm.

## Steuerung aus dem Devcontainer (ohne Klicks im Browser)

1. Bridge starten:
   ```sh
   ./vinted-draft/target/debug/vinted-draft bridge \
     --plan tmp/cos-fill-plan.json \
     --addr '[::]:4720' \
     --out-dir tmp/vinted-dom
   ```
2. Beliebige Schritte direkt aus dem Container fernsteuern:
   ```sh
   # Textfelder aus dem beim Serverstart angegebenen Plan ausfüllen.
   # Kein Klick im Violentmonkey-Panel nötig. locate_only bleibt ohne Aktion.
   ./vinted-draft/target/debug/vinted-draft bridge-exec fill
   ./vinted-draft/target/debug/vinted-draft bridge-exec photo tmp/cos-cropped.jpg
   ./vinted-draft/target/debug/vinted-draft bridge-exec text Titel "COS Longsleeve Olivgrün"
   ./vinted-draft/target/debug/vinted-draft bridge-exec click catalog-select-dropdown-input --exact
   ./vinted-draft/target/debug/vinted-draft bridge-exec click Herren --exact
   ./vinted-draft/target/debug/vinted-draft bridge-exec inspect nach-kategorie
   ```
