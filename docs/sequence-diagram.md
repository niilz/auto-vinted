# Ablaufdiagramm

```mermaid
sequenceDiagram
    actor User as Benutzer
    participant Agent as vinted-agent
    participant Vision as Vision-Modell
    participant Rust as vinted-draft
    participant Jev as TypeSafe
    participant Bridge as Lokale Bridge
    participant Firefox as Firefox / Userscript

    User->>Bridge: start-bridge.sh (konfigurierter oder neuer Schlüssel)
    opt Kein passender Schlüssel in Violentmonkey gespeichert
        User->>Firefox: Leeren Tab über Violentmonkey koppeln
    end
    Firefox->>Bridge: Authentifizierte Abfrage mit Tab-ID
    User->>Agent: Fotos freigeben, optional Preis
    opt Nur bei --once --new-tab
        Agent->>Rust: bridge-exec open-tab
        Rust->>Bridge: Neue Sitzung und Einmalkennung reservieren
        Bridge-->>Firefox: Testtab-Erweiterung holt Öffnungsauftrag ab
        Firefox->>Bridge: Neues Formular mit Kennung und Tab-ID melden
    end
    Agent->>Rust: bridge-exec inspect
    Rust->>Bridge: Formular prüfen, Agentenlauf binden
    Agent->>Rust: preview (lokal, metadatenfrei)
    Agent->>Vision: Freigegebene Vorschaubilder, Textauftrag
    Vision-->>Agent: Titel und Beschreibung, Tool-Argumente
    Agent->>Rust: create
    Rust->>Bridge: Leeres Formular prüfen
    Rust->>Jev: Übersichtsbild analysieren
    Rust->>Rust: Ggf. Zollstock entfernen
    loop Fotos, Text und Kategorie
        Rust->>Bridge: Ein Befehl pro Schritt
        Firefox->>Bridge: Befehl abholen
        Firefox->>Firefox: Live-Element prüfen und bedienen
        Firefox->>Bridge: Quittung und aktueller DOM-Zustand
        Bridge-->>Rust: Ergebnis
    end
    opt Kategorie unsicher
        Rust->>Bridge: Untermenüs erkunden, ggf. zum Elternpfad zurück
        Rust->>Jev: Vollständige Pfade vergleichen
        opt Weiterhin unsicher und Kandidaten vorhanden
            Rust-->>Agent: Kategoriepfade, abhängige Schritte blockiert
            Agent->>Vision: Nummerierte Pfade vorlegen
            Vision-->>Agent: vinted_choose_category bei eindeutiger Zuordnung
            Agent->>Rust: create --after-category ohne erneuten Upload
            Rust->>Bridge: Pfad live prüfen und Endkategorie bestätigen
        end
    end
    Rust->>Jev: Bei bestätigter Kategorie Material und Attribute ermitteln
    Rust->>Bridge: Bestätigte Attribute eintragen, Maßfelder neu auslesen
    Rust->>Bridge: Paketgröße prüfen, eindeutige Vorauswahl erhalten
    Rust-->>Agent: Bericht und ggf. Messgitter
    opt Dynamische Maße erforderlich
        Agent->>Vision: Freigegebene Gitter und Messanleitung
        Vision-->>Agent: Zollstockmarken und Endpunkte
        Agent->>Rust: measure, danach auto-measurements
        Rust->>Bridge: Berechnete Maße eintragen
    end
    opt Weitere Felder oder Korrekturen
        Agent->>Rust: Live-Feld prüfen und auswählen
        Rust->>Bridge: Aktuelle ID oder Handle
    end
    opt Sitzung mit Sollwerten gebunden
        Agent->>Rust: Live-Abschlussprüfung (inspect)
        Rust->>Bridge: Aktuellen Formularzustand ermitteln
        Rust-->>Agent: Werte, Fotoelemente, offene Felder
        Agent->>Agent: Mit Sollwerten vergleichen, ggf. begrenzte Korrekturrunden
        Agent-->>User: Formularprüfung des Hosts
    end
    Agent-->>User: Bericht mit Warnungen und Schätzungen
    opt Nur bei --once --new-tab
        Agent->>Rust: bridge-exec finish-tab (Tab bleibt offen)
    end
    User->>Firefox: Selbst prüfen und ggf. als Entwurf speichern
```
