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
    Rust->>Jev: Auswahl aus aktuellen Formularoptionen
    Rust->>Bridge: Attribute und Paketgröße eintragen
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
    Agent-->>User: Bericht mit Warnungen und Schätzungen
    User->>Firefox: Selbst prüfen und ggf. als Entwurf speichern
```
