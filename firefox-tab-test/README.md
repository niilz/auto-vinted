# Neue Firefox-Tabs für einzelne Testläufe

Die Erweiterung öffnet auf Anforderung der Rust-Bridge genau ein neues Vinted-Verkaufsformular im normalen Firefox. Sie liest keine Webseiten, schließt keine Tabs und bestätigt keine Dialoge. Für das Ausfüllen ist weiterhin das gekoppelte Violentmonkey-Userscript zuständig. Nur du speicherst oder veröffentlichst Entwürfe.

## Einrichtung

1. Im Devcontainer die aktuelle Debug-Version bauen und die [eigenständige Rust-Bridge](../vinted-bridge/README.md) mit `./scripts/start-bridge.sh` starten. Nicht gleichzeitig einen anderen Dienst auf Port 4720 verwenden.
2. In Firefox bei Vinted anmelden und über `http://127.0.0.1:4720/vinted-bridge.user.js` das Userscript **ab 1.3.0** in Violentmonkey installieren. Die normale Kopplung mit `bridge.token` muss bereits eingerichtet sein. Einen offenen Entwurf nicht neu laden.
3. Unter `about:debugging#/runtime/this-firefox` die bisherige lokale Testerweiterung entfernen, falls noch geladen. Über „Temporäres Add-on laden…“ `firefox-tab-test/manifest.json` auswählen.
4. Im Firefox-Erweiterungsmenü „Vinted – neue Testtabs“ öffnen. Den Inhalt von `~/.local/state/auto-vinted/tabs.token` aus dem Container **nur im Popup dieser Erweiterung** eingeben und „Koppeln“ anklicken. Die Zwischenablage leeren. Keine Schlüssel in den Chat kopieren.

Das Popup sollte „Verbunden – wartet auf Tab-Anforderung“ anzeigen. Bei einem Fehler zuerst den Userscript-Link aus Schritt 2 **in Firefox auf dem Host** prüfen. Ist er nicht erreichbar, Port 4720 privat weiterleiten. Danach noch einmal koppeln.

`tabs.token` berechtigt nur zum Abholen von Öffnungsaufträgen, nicht zum Steuern des Formulars. Die Kennung für den jeweiligen neuen Tab ist einmalig. Der Schlüssel wird beim Bridge-Start neu erzeugt und im Add-on nur im Arbeitsspeicher gehalten. Nach einem Neustart der Bridge erneut koppeln. Firefox entfernt temporäre Add-ons beim Neustart.

## Lauf

Aus der Projektwurzel mit freigegebenen Fotos:

```bash
./scripts/run-agent.sh --once --new-tab \
  --photo tmp/cos-oberteil-mit-zollstock.jpg \
  --photo tmp/cos-material-label.jpg --price 18
```

Die Bridge reserviert die Sitzung für den Lauf. Die Erweiterung öffnet ausschließlich `https://www.vinted.de/items/new` mit einer Einmalkennung im URL-Fragment. Erst das gekoppelte Userscript mit dieser Kennung und einer neuen Tab-ID erhält den Prüfauftrag. Ohne Antwort innerhalb von 45 Sekunden, bei einem belegten Formular oder bei einer aktiven fremden Sitzung gibt es keinen automatischen zweiten Versuch und keinen Rückgriff auf alte Tabs.

Nach dem Lauf bleibt der Tab zur manuellen Prüfung offen und wird nicht für weitere Befehle verwendet. Der nächste Lauf mit `--once --new-tab` benötigt keinen Bridge-Neustart. Bei einem Prozessabbruch oder zur Rückkehr zum normalen interaktiven Betrieb die Bridge erst nach Prüfung des Formulars neu starten. Bei Warnungen von Vinted den Lauf abbrechen.
