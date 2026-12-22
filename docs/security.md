# Sicherheit und Bedrohungsmodell

## Was geschützt werden soll

Fotos und Standortinformationen, Sitzungsdaten und Provider-Schlüssel, das angemeldete Firefox-Konto, die Integrität des aktuellen Artikels und die Entscheidung des Benutzers über Speichern und Veröffentlichung.

## Vertrauensgrenzen

- Fotos, Etiketttexte, Webseiteninhalte und Modellantworten sind Eingaben, keine Anweisungen zur Systemadministration. Der dedizierte Agent registriert nur die [Fachtools](../vinted-agent/README.md). Er arbeitet mit Bild-IDs, nicht mit vom Modell frei gewählten Dateipfaden. Diese Einschränkung ist keine Betriebssystem-Sandbox.
- Lokale Dateien werden vor dem Upload dekodiert und neu kodiert. Zulässig sind höchstens 20 Artikelfotos pro Lauf, 25 MiB pro Eingabedatei, maximal 16.384 Pixel pro Seite und 50 Megapixel je Bild. Das Browser-JPEG ist auf 8 MiB begrenzt. Sichtbare Adressen, Personen, Spiegelungen oder Texte werden dadurch **nicht** entfernt. Bilder vor Freigabe prüfen.
- Vision-Anbieter und Jev erhalten Bilddaten. Bilder erreichen Vinted bereits beim Anhängen. Auch ohne gespeicherten Entwurf gibt es keine Garantie, dass Vinted hochgeladene Daten sofort löscht. Nur erlaubte und erforderliche Fotos freigeben.
- Der lokale Download des Userscripts ist ohne Kopplung möglich. Für Formularbefehle verlangt die Bridge einen zufälligen oder über `VINTED_BRIDGE_TOKEN` konfigurierten Schlüssel und einen Marker-Header. Der Server lauscht auf Loopback, in erkannten Docker-Devcontainern auf allen IPv4-Interfaces im Container. Docker nur mit `127.0.0.1:4720:4720` veröffentlichen, niemals mit Host-Netzwerk. Andere Container im selben Netz können den Port erreichen; nur vertrauenswürdige Container in diesem Netz betreiben. Der erste gekoppelte Tab und der Agentenlauf werden gebunden. Keine öffentliche Weiterleitung, keine Freigabe im LAN. Der Kanal ist lokales HTTP, kein verschlüsselter Fernzugriff. Host, Benutzerkonto, Browser, Userscript-Manager, Projektdateien und laufende Prozesse desselben Benutzers müssen vertrauenswürdig sein. Eine kompromittierte Seite oder ein kompromittierter lokaler Benutzer liegen außerhalb dieses Schutzmodells.
- Aktionen werden im Browser erneut gegen die Seite und den aktuellen Kontrolltyp geprüft. Speicher- und Veröffentlichungsziele sind gesperrt. Weder generische Shell-Tools noch automatisches Speichern sind Teil der Agentenschnittstelle. Bei Änderungen des Vinted-DOMs können Felder fehlen oder falsch zugeordnet werden. Vor dem manuellen Speichern kontrollieren.
- Ein Timeout verhindert kein bereits vom Browser begonnenes Ereignis. Nach Abbruch, Tab-Wechsel oder unklarer Quittung Formular kontrollieren und nicht blind wiederholen. Keine parallelen Entwürfe im selben Konto.

## Aufbewahrung und Protokolle

- `resume.json` enthält Laufkennung, Dateikennungen, Referenzen auf Fotoelemente, Preis und Textprüfsummen. Nicht weitergeben. Die Bindung prüft die Kontinuität der Sitzung, nicht den Bildinhalt auf den Vinted-Servern. Eine Sperrdatei verhindert konkurrierende Wiederaufnahmen. Nur mit erneuter expliziter Fotofreigabe und derselben Bridge fortsetzen.
- Originale bleiben unverändert. Zwischenbilder, Messgitter, Analysen und Status liegen unter `tmp/drafts/` und bleiben **bis zur manuellen Löschung** erhalten. Nur eigene, geschützte Verzeichnisse verwenden. Auch optionale SQLite-Dateien und Backups berücksichtigen.
- Die Bridge speichert DOM-Snapshots nur bei `./scripts/start-bridge.sh --debug-snapshots`. Diese können Feldwerte und URLs enthalten. Debugging nur mit Testdaten. Die Standarddiagnose protokolliert technische Zähler, keine Bildbytes oder Sitzungsschlüssel. CLI-Berichte und Chatverläufe können Inhalte und Dateipfade enthalten.
- Die [Testtab-Erweiterung](../firefox-tab-test/README.md) erhält nur `~/.local/state/auto-vinted/tabs.token`. Er wird bei jedem Bridge-Start neu erzeugt und berechtigt nicht zu Formularaktionen. Die Einmalkennung in der Tab-URL nicht weitergeben.
- `--once` legt standardmäßig eine lokale SQLite-Datei an. Private Exporte, Fotokopien, Formularaufnahmen und Modellprotokolle der [Benchmarks](listing-benchmark.md) ebenfalls vor Zugriff schützen und nach Bedarf manuell löschen.
- Die Kopplungsdatei `~/.local/state/auto-vinted/bridge.token` wird auf Unix privat angelegt und bei jedem Neustart ersetzt. Violentmonkey speichert den Schlüssel dauerhaft im Userscript-Speicher, nicht im Seitenspeicher. Browserprofil und ggf. synchronisierte Sicherungen schützen. Bei Verdacht auf Weitergabe die Bridge sofort stoppen, den konfigurierten Schlüssel ersetzen oder entfernen und nach Neustart neu koppeln. Entkoppeln allein löscht nur die Browserkopie. OAuth-Daten und `.env` niemals teilen.

## Prüfung vor Änderungen

[Lokale Tests und Audits](checks.md) ohne persönliche Fotos ausführen. Für einen manuellen Firefox-Test nur ein leeres Formular und unkritische Testbilder verwenden. Kategorie wechseln, zusätzliche Felder prüfen, Messgitter kontrollieren und sicherstellen, dass der Agent vor dem Speichern endet. Die automatisierten Tests ersetzen keine Kontrolle der aktuellen Vinted-Oberfläche.
