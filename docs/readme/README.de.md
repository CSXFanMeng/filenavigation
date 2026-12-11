# FileNavigation

[Alle Sprachen](../../README.md) · [Neueste Version](https://github.com/CSXFanMeng/filenavigation/releases/latest)

FileNavigation ist eine mit Rust und Tauri entwickelte Desktop-Anwendung zum Suchen von Dateien und Ordnern in einem ausgewählten lokalen Verzeichnis. Die Suche läuft vollständig lokal; Dateinamen, Pfade und Inhalte werden nicht hochgeladen.

## Funktionen

- Lokale rotierende INFO/WARN/ERROR-Protokolle mit Quellcodes, Stacktraces und Ansicht in den Einstellungen ([DIAGNOSTICS.md](../DIAGNOSTICS.md))
- Dateibelegung mit detaillierten Programmdaten und bestätigter, identitätsgeprüfter Freigabe
- Lokale Datei- und Ordnersuche
- Einen lokalen Ordner ins Fenster ziehen, um ihn sofort mit den aktuellen Suchregeln zu durchsuchen
- Lokale SHA-256/SHA-512-Integritätsprüfung für einzelne Dateien, ganze Ordner und gefilterte Ergebnisse mit vergleichbarem Gesamtfingerabdruck
- Bereinigung doppelter Dateien in Ordnern, im aktuellen Suchordner oder in gefilterten Ergebnissen mit SHA-256-Bestätigung, einer geschützten Kopie je Gruppe und Wiederherstellung über den Papierkorb
- Wörtliche oder reguläre Dateinamen-Suche mit Steuerung der Groß-/Kleinschreibung
- Vollständig asynchrones Rust/Tauri-Backend mit Abbruch und Live-Fortschritt
- Filterung, Sortierung und schrittweises Rendern der Ergebnisse
- Relative mehrstufige Ergebnisstruktur mit standardmäßig eingeklappten Ordnern, Ordnern zuerst und summierten Größen
- Alle sichtbaren Ordnereinträge ohne Suchbegriff und ohne Ergebnislimit durchsuchen
- Moderne responsive Oberfläche mit Lucide-Symbolen und zugänglichem Fokus
- Rahmenloses, von der App gezeichnetes Fenster mit lokalisierten Bedienelementen
- Fester Arbeitsbereich mit unabhängig scrollender Ergebnisliste
- Oberfläche in 20 Sprachen mit getrennten Sprachdateien
- Update-Fenster in der Titelleiste mit scrollbaren lokalisierten GitHub-Hinweisen und signierter automatischer Installation
- Einstellungsfenster mit dauerhaft gespeicherten hellen und dunklen Designs
- Anzeige von Paketprüfsummen zur Integritätsprüfung

## Downloads

- Windows: `.exe` und `.msi`
- macOS: `.dmg` und `.app`
- Linux: `.deb`, `.rpm` und `.AppImage`

Pakete stehen unter [GitHub Releases](https://github.com/CSXFanMeng/filenavigation/releases/latest) bereit.

## Entwicklung Und Build

```bash
npm install
npm run tauri:dev
npm run tauri:build
```

Falls PowerShell `npm.ps1` blockiert, verwenden Sie `npm.cmd`. Die Ausgaben liegen unter `src-tauri/target/release/bundle/`.

## Sprachen Und Updates

Übersetzungen liegen in `src/i18n/locales`. [RELEASE_NOTES.md](../../RELEASE_NOTES.md) verwendet `<!-- lang:xx -->`-Blöcke. Die Updateprüfung nutzt zuerst die aktive Sprache, dann Englisch und zuletzt den vollständigen Release-Text.

## Entwickelt Mit OpenAI Codex Und GPT-5.6

OpenAI Codex und GPT-5.6 wurden als technische Entwicklungspartner für Architektur, abbrechbare asynchrone Suche, modulare Internationalisierung, Fehlerbehebung an der responsiven und rahmenlosen Oberfläche, plattformübergreifende CI- und Release-Automatisierung, mehrsprachige Dokumentation sowie fortlaufende Build- und Testprüfungen eingesetzt.

KI wird ausschließlich während der Entwicklung verwendet. FileNavigation ruft zur Laufzeit keine OpenAI-Dienste auf und sendet keine Dateinamen, Pfade, Suchanfragen oder Dateiinhalte an ein Modell.

## Lizenz

Das Projekt verwendet die [FileNavigation Non-Commercial Source License](../../LICENSE.md). Kommerzielle Nutzung, Weiterverkauf, SaaS-Hosting, bezahlte Dienste, geschlossene kommerzielle Integration und Einbindung in kommerzielle Produkte sind untersagt.
