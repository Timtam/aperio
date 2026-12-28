# Aperio – Design-Dokument

Eine barrierefreie, plattformübergreifende Kalender- und Aufgaben-App.

**Version:** 0.1 (Entwurf)
**Status:** In Bearbeitung – Design/Layout-Spezifikation ausstehend
**Letzte Aktualisierung:** Mai 2026

---

## Inhaltsverzeichnis

1. [Projektziel & Vision](#1-projektziel--vision)
2. [Technologie-Stack](#2-technologie-stack)
3. [Barrierefreiheit](#3-barrierefreiheit)
4. [Architektur-Übersicht](#4-architektur-übersicht)
5. [Ansichten](#5-ansichten)
6. [Adapter-Architektur](#6-adapter-architektur)
7. [Terminerstellung & -verwaltung](#7-terminerstellung---verwaltung)
8. [Farb-Labels](#8-farb-labels)
9. [Aufgaben-Management](#9-aufgaben-management)
10. [Kontakte & CardDAV-Integration](#10-kontakte--carddav-integration)
11. [Videokonferenz-Integration](#11-videokonferenz-integration)
12. [Feiertage (per iCal-Abonnement)](#12-feiertage-per-ical-abonnement)
13. [Suche](#13-suche)
14. [Erinnerungen & Benachrichtigungen](#14-erinnerungen--benachrichtigungen)
15. [Native Desktop-Erfahrung & Tastaturkürzel](#15-native-desktop-erfahrung--tastaturkürzel)
16. [Lokalisierung (i18n)](#16-lokalisierung-i18n)
17. [Systemintegration](#17-systemintegration)
18. [Offline-Fähigkeit & Datensynchronisation](#18-offline-fähigkeit--datensynchronisation)
19. [Geräteübergreifende Datenbanksynchronisation](#19-geräteübergreifende-datenbanksynchronisation)
20. [Plugin-System](#20-plugin-system)
21. [Self-Update-System](#21-self-update-system)
22. [Build- & Release-Workflow](#22-build---release-workflow)
23. [Dateistruktur (Projektlayout)](#23-dateistruktur-projektlayout)
24. [Dokumentation](#24-dokumentation)
25. [Offene Punkte & Ausstehend](#25-offene-punkte--ausstehend)

---

## 1. Projektziel & Vision

Entwicklung einer modernen, vollständig barrierefreien Desktop-App für **Kalender und Aufgaben**, die folgende Kernprinzipien erfüllt:

- **Barrierefreiheit als erste Priorität:** Vollständige Kompatibilität mit allen gängigen Screen Readern (NVDA, JAWS, Narrator, VoiceOver, Orca)
- **Keyboard-first:** Jede Funktion ohne Maus bedienbar; gleichzeitig exzellente Maus-Unterstützung für sehende Nutzer
- **Kalender und Aufgaben gleichrangig:** Beide sind Kern-Features mit eigenem Datenmodell, eigener Sync-Logik und eigener UI – Aufgabenlisten existieren auch unabhängig von Kalendern (z.B. Vikunja, Todoist)
- **Leichtgewichtig & portabel:** Keine feste Installation erforderlich, einzelne ausführbare Datei
- **Plattformübergreifend:** Windows, macOS, Linux
- **Offene Erweiterbarkeit:** Plugin-System für Daten-Adapter (Kalender, Aufgaben, Kontakte), Sync-Adapter, Videokonferenz-Anbieter und zukünftige Erweiterungen

---

## 2. Technologie-Stack

### 2.1 Empfehlung: Tauri (v2)

Nach Abwägung der Alternativen wird **Tauri** als Technologiebasis empfohlen:

| Kriterium | Tauri | Electron | Reines Rust (egui/iced) |
|---|---|---|---|
| Barrierefreiheit (ARIA) | ✅ Sehr gut (Web-Frontend) | ✅ Sehr gut | ⚠️ Unreif |
| Gewicht / Portabilität | ✅ ~5–15 MB Binary | ❌ ~80–150 MB | ✅ Sehr klein |
| Kalender-Bibliotheken | ✅ Gut (JS-Ökosystem) | ✅ Gut | ⚠️ Lücken |
| Rust-Backend | ✅ Nativ | ❌ Node.js | ✅ Nativ |
| Screen-Reader-Reife | ✅ Hoch | ✅ Hoch | ❌ Niedrig |

**Begründung:** Tauri kombiniert ein performantes Rust-Backend mit einem Web-Frontend, das ARIA-Barrierefreiheit vollständig unterstützt. Die portable Einzelbinary-Anforderung wird durch Tauris Build-System erfüllt.

### 2.2 Stack-Komponenten

| Schicht | Technologie | Zweck |
|---|---|---|
| Backend (Core) | Rust + Tauri v2 | Datenhaltung, Sync, Geschäftslogik |
| Frontend (UI) | TypeScript + React | Kalender-, Aufgaben- und Kontakt-UI, Barrierefreiheit |
| Styling | CSS + Tailwind | Design-System |
| Lokale Datenbank | SQLite (via `rusqlite`) | Offline-Datenhaltung |
| Datenprotokolle | CalDAV / CardDAV / iCalendar / REST | Google, Outlook, iCloud, Vikunja, Todoist etc. |
| HTTP-Client | `reqwest` (Rust) | API-Kommunikation |
| i18n | `i18next` (Frontend) | Mehrsprachigkeit |

### 2.3 Wichtige Rust-Crates

```toml
[dependencies]
tauri = { version = "2", features = ["updater"] }
rusqlite = { version = "0.31", features = ["bundled"] }
reqwest = { version = "0.12", features = ["json", "rustls-tls"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["full"] }
async-trait = "0.1"         # Async-Traits für Adapter
icalendar = "0.16"          # iCal-Parsing (VEVENT, VTODO, VALARM)
oauth2 = "4"                # OAuth2 für Daten-, Sync- und Videokonferenz-Adapter
keyring = "2"               # Sichere Speicherung von Zugangsdaten
chrono = { version = "0.4", features = ["serde"] }
jiff = "1.0.2"              # liest TZif-Daten für cal-zone; ohne Datenbank-Features, fragt nie das Betriebssystem
jiff-tzdb = "=1.0.0"        # die mitgelieferte IANA-tzdata (2026f); `cargo xtask tz-list` liest ihre Namen, `windows-zones` vergleicht damit die Uhren der Exchange-Zonen
rrule = { path = "crates/rrule" }  # RFC-5545-Wiederholung, Aperios Abzweig von rrule 0.14.0 auf cal-zones Zonen
libloading = "0.8"          # Dynamisches Laden von Plugin-Bibliotheken
aes-gcm = "0.10"            # AES-256-GCM für E2E-Verschlüsselung
argon2 = "0.5"              # Schlüsselableitung aus Passwort
dirs = "5"                  # Plattformspezifische Systemverzeichnisse (Fallback-Datenpfad)
```

### 2.4 Wichtige JS/TS-Bibliotheken (Frontend)

```json
{
  "dependencies": {
    "react": "^18",
    "@tauri-apps/api": "^2",
    "i18next": "^23",
    "react-i18next": "^14",
    "date-fns": "^3",
    "date-fns-tz": "^3"
  }
}
```

### 2.5 Windows-Portabilität & WebView2

Tauri erzeugt unter Windows standardmäßig NSIS-Installer (`.exe`) und MSI-Pakete. Für die angestrebte portable Einzelbinary wird der Bundle-Schritt deaktiviert (`"bundle": {"active": false}` in `tauri.conf.json`), wodurch `tauri build` direkt eine standalone `.exe` ohne Installer-Wrapper erzeugt (siehe Abschnitt 22.2).

#### WebView2-Abhängigkeit

Tauri nutzt unter Windows **WebView2** (Microsoft Edge Chromium) als Rendering-Engine. WebView2 wird standardmäßig **nicht** in die Binary gebündelt, sondern als systemseitige Installation vorausgesetzt. Das hat folgende Implikationen:

| Szenario | Verhalten |
|---|---|
| Windows 11 | ✅ WebView2 immer vorinstalliert |
| Windows 10 (aktuell, ab 2021) | ✅ WebView2 via Windows Update vorinstalliert |
| Windows 10 (älter, ohne Updates) | ⚠️ WebView2 fehlt möglicherweise |
| Windows Server | ⚠️ WebView2 nicht immer vorhanden |

#### Gewählte Strategie: Evergreen mit Bootstrap-Fallback

Die App nutzt die systemseitige WebView2-Installation ("Evergreen"). Falls WebView2 beim Start fehlt, lädt die App automatisch einen schlanken Bootstrap-Installer herunter und führt ihn aus:

```json
// tauri.conf.json (Auszug – WebView2-relevanter Teil; vollständige Konfiguration siehe Abschnitt 22.2)
{
  "bundle": {
    "windows": {
      "webviewInstallMode": {
        "type": "downloadBootstrapper"
      }
    }
  }
}
```

Der Bootstrap-Prozess ist einmalig, erfordert keine Admin-Rechte (benutzerspezifische WebView2-Installation) und ist für den Nutzer transparent mit einem Fortschrittsdialog versehen.

#### Verworfene Alternative: Fixed WebView2

Eine vollständig portable Variante ohne jegliche Systemabhängigkeit wäre durch Mitbündeln der WebView2-Runtime als "Fixed Version Distribution" möglich. Dies wurde verworfen, da die Binary damit auf ~150–200 MB anwächst – unvereinbar mit dem Leichtgewichts-Anspruch der App. Der Bootstrap-Fallback deckt den Sonderfall älterer Systeme hinreichend ab.

---

## 3. Barrierefreiheit

Barrierefreiheit ist keine nachträgliche Ergänzung, sondern ein Kernprinzip, das alle Architektur- und UI-Entscheidungen beeinflusst.

### 3.1 Unterstützte Screen Reader

| Screen Reader | Plattform | Priorität |
|---|---|---|
| NVDA | Windows | Hoch |
| JAWS | Windows | Hoch |
| Narrator | Windows | Hoch |
| VoiceOver | macOS | Hoch |
| Orca | Linux | Mittel |

### 3.2 ARIA-Anforderungen

- Alle interaktiven Elemente haben semantisch korrekte ARIA-Rollen (`role="grid"`, `role="listbox"`, `role="dialog"`, etc.)
- Dynamische Inhalte werden über `aria-live`-Regionen angekündigt (z.B. beim Navigieren zum nächsten Tag)
- Modale Dialoge implementieren korrekte Fokus-Fallen (`aria-modal="true"`, Fokus-Rückgabe beim Schließen)
- Alle Bilder/Icons haben `aria-label` oder `aria-hidden="true"` falls dekorativ
- Formularfelder haben explizite `<label>`-Elemente, nicht nur `placeholder`

#### 3.2.1 `role="application"` – Dauerhafter Fokus-Modus

Die wichtigste einzelne ARIA-Entscheidung für das native Gefühl ist die Verwendung von `role="application"` auf dem Root-Element der App:

```html
<div id="app-root" role="application" aria-label="Aperio">
  <!-- Gesamte App-UI -->
</div>
```

**Warum das entscheidend ist:** NVDA (und andere Screen Reader) unterscheiden zwischen Browse-Modus und Fokus-Modus. Im Browse-Modus behandelt NVDA den Inhalt wie eine Webseite – Buchstaben werden als Schnellnavigationstasten interpretiert, Pfeiltasten lesen Text linear. Das fühlt sich für eine Desktop-Anwendung wie Aperio falsch an.

`role="application"` signalisiert dem Screen Reader: "Das ist eine Anwendung, keine Webseite." NVDA startet direkt im Fokus-Modus und bleibt dort – Tasten werden direkt an die App durchgereicht, genau wie bei einer nativen Desktop-Anwendung. Synology DSM 7 nutzt exakt dieses Muster.

**Wichtige Einschränkung:** `role="application"` deaktiviert die automatische Lesbarkeit von statischem Text. Deshalb müssen alle informativen Inhalte explizit per `aria-label`, `aria-describedby` oder `aria-live` zugänglich gemacht werden – es gibt keinen Fallback auf lineares Lesen mehr.

**Mehrzeiliger Text zum Lesen, nicht zum Ändern** (die Beschreibung einer gesperrten Einladung, Notizen eines schreibgeschützten Adressbuchs): kein `role="document"`. Ein fokussierbares Dokument mitten in der Anwendung lässt NVDA einen eigenen kleinen Lesemodus aufbauen, im Hintergrund und meist ohne Moduston, und nach `NVDA+Space` bleibt das Feld im Fokusmodus hängen; Toni (2026-11-02): „manchmal klappt es, meistens wechselt er nicht korrekt zwischen Lese- und Fokusmodus“. Auch kein `<textarea readonly>`: NVDA folgt darin keinem Cursor und liest nur die erste Zeile, ebenso mit dem Cursor, den Chromium 157 schreibgeschützten Feldern gibt (Test 2026-11-06). Sondern ein bearbeitbares `<textarea aria-readonly="true">`, das jede Änderung selbst zurücknimmt (`src/components/ReadOnlyText.tsx`): NVDA bleibt im Fokusmodus wie in jedem anderen Feld, sagt „schreibgeschützt“ und liest mit den Pfeiltasten Zeile, Wort und Zeichen. Abgefangen wird über `beforeinput`; eine Komposition (Tottaste, Diktat, Emoji-Feld) lässt sich nicht abfangen, darum werden Text und Cursor danach zurückgesetzt, und Einfügen, Ausschneiden und Ablegen sind gesperrt.

### 3.3 Navigationsmuster je Ansicht

#### Grundprinzip: Zwei-Ebenen-Navigation (Outlook-Modell)

Die Kalendernavigation folgt dem bewährten Muster aus Microsoft Outlook, das zwei konzeptuelle Ebenen sauber trennt:

| Ebene | Tasten | Zweck |
|---|---|---|
| **Raumnavigation** | Pfeiltasten | Zwischen Tagen / Wochen / Zeitslots wechseln |
| **Inhaltsnavigation** | `Tab` / `Shift+Tab` | Zwischen Terminen und Aufgaben am aktuell fokussierten Tag wechseln |

Das verhindert, dass man beim Durchblättern von Terminen unbeabsichtigt den Tag wechselt – ein häufiges Problem bei naiveren Implementierungen.

#### Wochenansicht (Grid-Navigation)

Die Wochenansicht zeigt 7 Tage. Die KW-Nummer wird im Header direkt neben dem Datumsbereich angezeigt.

```
KW 20    Mo        Di        Mi        Do        Fr        Sa        So
       [12. Mai] [13. Mai] [14. Mai] [15. Mai] [16. Mai] [17. Mai] [18. Mai]
```

| Taste | Aktion |
|---|---|
| `←` / `→` | Vorheriger / nächster Tag |
| `↑` / `↓` | Vorherige / nächste Woche |
| `Page Up` / `Page Down` | Vorherige / nächste Woche (alternative Navigation) |
| `Tab` | Nächster Eintrag (Termin oder Aufgabe) am fokussierten Tag |
| `Shift+Tab` | Vorheriger Eintrag am fokussierten Tag |
| `Enter` / `Space` | Fokussierten Eintrag öffnen |
| `Escape` | Zurück zur Tag-Navigation (Fokus vom Eintrag auf den Tag) |

ARIA-Umsetzung: `role="grid"` auf dem Kalender-Container, `role="gridcell"` pro Tag, `aria-selected="true"` auf dem fokussierten Tag. Beim Wechsel zu einem neuen Tag zeigt `aria-activedescendant` auf dessen Zelle, und NVDA liest ihren Namen: "Mittwoch, 14. Mai 2025, 3 Einträge", nach einem Wochenwechsel mit der Kalenderwoche (§5.2). Eine eigene Ansage gibt es nur beim Blättern, und nur wenn der Seitenwechsel nichts Fokussiertes umbenannt hat (§5.2).

Beim Wechsel auf einen Tag mit Einträgen per `Tab`: "Eintrag 1 von 3: Teammeeting, 10:00 bis 11:00 Uhr."

#### Tagesansicht (Zeitraster-Navigation)

```
08:00  ────────────────────────────
09:00  [Standup, 09:00–09:15]
10:00  [Teammeeting, 10:00–11:00]
11:00  ────────────────────────────
```

| Taste | Aktion |
|---|---|
| `↑` / `↓` | Vorheriger / nächster Zeitslot (15-Minuten-Schritte, konfigurierbar) |
| `Tab` | Nächster Termin im Tagesraster |
| `Shift+Tab` | Vorheriger Termin im Tagesraster |
| `←` / `→` | Vorheriger / nächster Tag (bei leerem Zeitslot) |
| `Enter` / `Space` | Fokussierten Termin öffnen |
| `N` | Neuen Termin am fokussierten Zeitslot erstellen |

ARIA-Umsetzung: `role="listbox"` auf dem Zeitraster, Zeitslots als `role="option"`, Termine als `role="option"` mit `aria-label="Teammeeting, 10:00 bis 11:00 Uhr, Kalender: Arbeit"`.

#### Agenda-Ansicht (Listen-Navigation)

| Taste | Aktion |
|---|---|
| `↑` / `↓` | Vorheriger / nächster Termin in der Liste |
| `Enter` / `Space` | Termin öffnen |
| `←` / `→` | Zum vorherigen / nächsten Tag springen (Datumsgruppe) |

ARIA-Umsetzung: `role="list"`, Datumsgruppen als `role="listitem"` mit `aria-label` (Datum + Anzahl Termine), Termine als verschachtelte `role="listitem"`.

#### Monatsansicht (Grid-Navigation)

Identisches Muster wie Wochenansicht, aber auf Monatsebene:

| Taste | Aktion |
|---|---|
| `←` / `→` | Vorheriger / nächster Tag |
| `↑` / `↓` | Vorherige / nächste Woche |
| `Tab` | Nächster Eintrag (Termin oder Aufgabe) am fokussierten Tag |
| `Shift+Tab` | Vorheriger Eintrag am fokussierten Tag |
| `Enter` / `Space` | Eintrag öffnen oder Tagesansicht für diesen Tag öffnen |
| `Page Up` / `Page Down` | Vorheriger / nächster Monat |

Ankündigung beim Tageswechsel: "Donnerstag, 15. Mai 2025, 1 Termin, 2 Aufgaben."

#### Jahresansicht

| Taste | Aktion |
|---|---|
| `←` / `→` | Vorheriger / nächster Monat |
| `↑` / `↓` | Selber Monat im Vorjahr / Folgejahr |
| `Enter` | Monat in Monatsansicht öffnen |

### 3.4 Tastaturnavigation

Alle Ansichten müssen vollständig per Tastatur navigierbar sein. Die vollständige Tastaturkürzel-Referenz befindet sich in Abschnitt 15.7. Kernprinzipien:

| Tastenkombination | Aktion |
|---|---|
| `Tab` / `Shift+Tab` | Fokus zwischen Hauptbereichen |
| `Pfeiltasten` | Navigation innerhalb einer Ansicht (Tage, Wochen, etc.) |
| `Enter` / `Space` | Eintrag öffnen / Aktion auslösen (Space: Aufgabe abhaken in der Aufgaben-Ansicht) |
| `Ctrl+N` | Termin schnell anlegen (Quick-Add) |
| `Ctrl+Shift+N` | Neuer Termin (vollständiges Formular) |
| `Alt+N` | Aufgabe schnell anlegen (Quick-Add) |
| `Alt+Shift+N` | Neue Aufgabe (vollständiges Formular) |
| `Escape` | Dialog schließen / Aktion abbrechen |
| `Ctrl+←` / `Ctrl+→` | Vorherige / nächste Periode |
| `Ctrl+1–6` | Ansicht wechseln (6 = Aufgaben-Ansicht) |
| `Ctrl+T` | Zur heutigen Ansicht springen |
| `F6` / `Ctrl+Tab` | Zwischen Haupt-Navigationsbereichen wechseln: Seitenleiste → aktive Ansicht in der Toolbar → Backlog → Ansicht (ihr Raster, ihre Liste, ihr Baum); mit Shift rückwärts (Toni, 2026-10-31) |
| `Ctrl+H` / `Ctrl+/` (macOS) | Tastaturkürzel-Overlay öffnen |

### 3.5 Farbe & Kontrast

- Mindest-Kontrastverhältnis: **4.5:1** (WCAG AA) für normalen Text, **3:1** für großen Text
- Niemals Farbe als einziges Unterscheidungsmerkmal verwenden (z.B. Kalender-Farben müssen zusätzlich durch Muster oder Labels unterscheidbar sein)
- Dark Mode und High-Contrast-Mode werden unterstützt

### 3.6 Ankündigungen & Live-Regionen

```html
<!-- Beispiel: Ankündigung beim Navigieren -->
<div aria-live="polite" aria-atomic="true" class="sr-only">
  Montag, 12. Mai 2025 – 3 Termine, 2 Aufgaben
</div>
```

Am Handy gibt es Live-Regionen nur unter Android (`accessibilityLiveRegion`);
VoiceOver hört eine solche Zeile nur über eine Ansage. Eine Zeile, die gesetzt
wird, wenn etwas geschieht (ein Fehler nach einem Tippen, ein Ladefehler), geht
über `showSaid` (mobile/src/a11y/said.ts) und wird auf iOS jedes Mal gesagt,
auch mit denselben Worten wie zuvor. Eine Zeile, die aus dem Bildschirm folgt
(eine Anzahl, ein Suchergebnis, eine Warnung), ist ein `SaidText`
(mobile/src/components/SaidText.tsx): gesagt, wenn sich ihre Worte ändern;
Zwischenstände wie „Suche läuft …“ bleiben still, und eine Suchzeile sagt nur
das Ergebnis für die Eingabe, für die gesucht wurde. Bewegt der Bildschirm
danach den Fokus, kommt der Satz 400 ms später in die Warteschlange
(`sayAfterFocusMove`, wie beim Zonen-Dialog): `setAccessibilityFocus` bewegt
den Fokus erst in einem späteren Durchlauf, und ein Satz im selben Takt wurde
vom Vorlesen des Feldes abgeschnitten. Wege, die ihre Zeile schon
auf beiden Plattformen selbst ansagen, bleiben dabei. Statuszeilen, die sich im
Hintergrund ändern (zuletzt synchronisiert, Stand der externen Daten), sagt iOS
nicht an (2026-11-30).

---

## 4. Architektur-Übersicht

```
┌────────────────────────────────────────────────────────────────────┐
│                          Tauri App Shell                           │
│                                                                    │
│  ┌─────────────────────┐    ┌───────────────────────────────────┐  │
│  │   React Frontend    │    │         Rust Backend Core         │  │
│  │  ┌───────────────┐  │    │  ┌─────────────────────────────┐  │  │
│  │  │  Kalender-UI  │  │    │  │ SQLite (lokaler Cache)      │  │  │
│  │  │  (ARIA/i18n)  │◄─┼────┼─►│ Ausstehende Änderungen      │  │  │
│  │  └───────────────┘  │    │  └─────────────────────────────┘  │  │
│  │  ┌───────────────┐  │    │  ┌─────────────────────────────┐  │  │
│  │  │  Aufgaben-UI  │  │    │  │ Plugin-Manager              │  │  │
│  │  └───────────────┘  │    │  │ ┌────────┐ ┌────────────┐   │  │  │
│  │  ┌───────────────┐  │    │  │ │Kalend.-│ │   Sync-    │   │  │  │
│  │  │ Einstellungen │  │    │  │ │Adapter │ │  Adapter   │   │  │  │
│  │  └───────────────┘  │    │  │ └────────┘ └────────────┘   │  │  │
│  │                     │    │  │ ┌────────┐ ┌────────────┐   │  │  │
│  │                     │    │  │ │  VC-   │ │Notification│   │  │  │
│  │                     │    │  │ │Adapter │ │            │   │  │  │
│  │                     │    │  │ └────────┘ └────────────┘   │  │  │
│  │                     │    │  └─────────────────────────────┘  │  │
│  │                     │    │  ┌─────────────────────────────┐  │  │
│  │                     │    │  │ Event Log (Append-Only)     │  │  │
│  │                     │    │  │ Self-Update-Manager         │  │  │
│  │                     │    │  └─────────────────────────────┘  │  │
│  └─────────────────────┘    └───────────────────────────────────┘  │
└────────────────────────────────────────────────────────────────────┘
         │ Kalender-Adapter         │ Sync-Adapter       │ VC-Adapter
         ▼                          ▼                    ▼
 Google / MS / CalDAV    WebDAV / Dropbox / SFTP   WebEx
 EWS / iCal / Lokal      Google Drive / Lokal
 Vikunja / Todoist
```

### 4.1 Kommunikation Frontend ↔ Backend

Tauri-Commands werden typisiert über eine gemeinsame API-Schicht definiert:

```rust
// Rust Backend
#[tauri::command]
async fn get_events(start: DateTime<Utc>, end: DateTime<Utc>) -> Result<Vec<Event>, String> { ... }

#[tauri::command]
async fn create_event(event: CreateEventRequest) -> Result<Event, String> { ... }
```

```typescript
// TypeScript Frontend
import { invoke } from '@tauri-apps/api/core';
const events = await invoke<Event[]>('get_events', { start, end });
```

---

### 4.2 Die Domänentypen werden erzeugt, nicht abgeschrieben

Beide Frontends parsen dieselbe JSON-Form — der Desktop die Antworten der
Tauri-Commands, Mobile die Rückgaben der `CalFfi.*Json`-Brücke. Beschrieben hat
diese Form lange eine **Handschrift**: `shared/types.ts`, 285 Zeilen, mit dem
eigenen Satz im Kopf „die Kiste `cal-core` ist die Quelle der Wahrheit; ändert
sich dort ein Feld, spiegle es hier". Geprüft hat das nichts.

Sie war abgedriftet, und zwar so, wie eine ungeprüfte Spiegelung abdriftet:

- `Task.recurrence` stand als `unknown` — die Regel dahinter existierte
  vollständig in Rust und war im Frontend aufgegeben worden.
- `minutes_before` einer Erinnerung stand als `number`, während die Kiste `i64`
  schickt (hier stimmt `number`, aber niemand hatte das entschieden).
- Die Hälfte von `TaskCapabilities` war als optional markiert, obwohl der Host
  jedes Feld immer mitschickt.
- `shared/taskRecurrence.ts` führte still eine **zweite** Handkopie derselben
  Struktur (`BackendRecurrence`), und `src/state/taskMoves.ts` eine dritte von
  `TaskCapabilities::default()`.

Erzeugt wird jetzt statt gespiegelt. Die Typen tragen in Rust
`#[cfg_attr(feature = "ts-export", derive(ts_rs::TS), ts(export))]`;
`cargo xtask ts-types` schreibt daraus `shared/generated/`, und
`shared/types.ts` ist nur noch die **Tür**: es entscheidet, welche der erzeugten
Deklarationen zur öffentlichen Fläche von `@aperio/shared` gehören. Kein
Konsument musste seinen Import ändern.

**Das Feature ist absichtlich standardmäßig aus.** cargo vereinheitlicht
Features über den ganzen Graphen — wäre `ts-export` an, zöge jede Adapter-Kiste
`ts-rs` mit, auch die zwölf, die künftig in eigenen Repositories liegen. Aus
demselben Grund ist die Kistenliste in der xtask **keine Liste**: erzeugt wird
aus jedem Workspace-Mitglied, das ein `ts-export`-Feature deklariert. Deklariert
es niemand mehr, ist das ein Fehler und kein stiller Erfolg über einem
eingefrorenen Verzeichnis.

**CI prüft es** (`cargo xtask ts-types --check`, im Rust-Job): erzeugt in ein
Wegwerf-Verzeichnis und vergleicht. Ein Feld, das in Rust dazukommt und die
Frontends nie erreicht, ist ein roter Build — kein Wert, der über die Leitung
kommt und den nie jemand liest. Der Bericht **nennt** die Dateien
(`missing:` / `outdated:` / `stale:`), er zählt sie nicht.

**Die Zeilen, die der Host anstempelt, sind auch nur EINE Deklaration.** Was
die Frontends beim Auflisten bekommen, ist nicht der nackte `cal_core`-Typ,
sondern er plus das, was nur der Host weiß: welches Konto den Behälter besitzt
und was der zuständige Adapter laut Manifest speichern kann. Diese Zeilen lagen
zweimal da — einmal in `src-tauri/src/commands/` für die Tauri-Befehle, einmal
in `crates/cal-ffi/src/host.rs` für die Mobile-Brücke —, von Hand in Schritt
gehalten und mit Kommentaren „spiegelt den Desktop".

Sie waren auseinandergelaufen, und es hat etwas gekostet. Die mobile
`TaskListRow` trug ein `recurrence_capabilities`, das die des Desktops nicht
hatte, also fragten die zwei Aufgaben-Editoren **verschiedene Manifestfelder**
ab: der Desktop `tasks.recurrence`, Mobile das top-level `recurrence` — das
Kalender-**Termin**-Wiederholungen beschreibt. Bei elf von zwölf Adaptern sagen
die beiden dasselbe. Bei Vikunja nicht: es deklariert nur `tasks.recurrence`
(kein Wochentagsraster, kein Monatstag, kein count, kein until), Mobile fiel auf
volles RFC 5545 zurück und bot Wiederholungsformen an, die Vikunja nicht
speichern kann — Speichern meldete Erfolg, der Server verwarf den Wert.

`host_core::wire` hält jetzt `CalendarRow`, `TaskListRow` und `ContactListRow`
je einmal; beide Oberflächen benutzen dieselbe Struktur. **Eine Deklaration kann
sich nicht mit sich selbst uneinig sein** — das ist der Grund für das Modul, die
entfernte Doppelung ist die Nebenwirkung. `TaskListRow` trägt den ts-rs-Derive
und ist damit der erzeugte `TaskList`-Typ der Frontends; `recurrence_capabilities`
gibt es dort bewusst nicht mehr, denn die Wiederholung einer Aufgabe steht in
den `task_capabilities`.

Zwei Felder tragen aus einem echten Grund eine Ausnahme-Annotation:

- `minutes_before` und `deadline_reminder_days` sind `i64`; ts-rs schriebe
  dafür `bigint`, was `JSON.parse` niemals liefert. `#[ts(as = "i32")]` sagt,
  was tatsächlich ankommt. Ein neues `i64`-Feld ohne diese Annotation erzeugt
  `bigint` und **bricht** die TypeScript-Prüfung — laut, an genau dem Feld.
- `DefaultReminder.attach` ist in TypeScript optional, als einziges erzeugtes
  Feld. Der Desktop liest diese Liste per `JSON.parse` **direkt** aus der
  gespeicherten Einstellung `calendar.<id>.defaultReminders`, ohne serde
  dazwischen — und eine vor der Wahl gespeicherte Liste hat den Schlüssel gar
  nicht.

**Warum das mehr ist als Aufräumen.** Eine reMarkable-Oberfläche wird kein
JavaScript sein und kann `shared/*.ts` nicht benutzen. Die Regel einmal in Rust
zu deklarieren und die Sprachfassung daraus zu erzeugen, ist derselbe Schnitt,
der Kern und Oberflächen trennt — nur von der Frontend-Seite aus.

---

### 4.3 Der Desktop ruft den Kern synchron — über WebAssembly

Die Typen sind erzeugt (§4.2). Die **Regeln** sind die schwierigere Hälfte, und
woran es hängt, ist nicht die Sprache, sondern **wann** eine Regel gebraucht
wird.

**Jede andere Oberfläche kann den Kern synchron rufen.** Mobile tut es schon:
`Function("parseAttendee")` im Expo-Modul (statt `AsyncFunction`) ist ein
direkter Aufruf, der einen Wert zurückgibt, kein Promise, und er ist
ausgeliefert. Eine native Oberfläche — der geplante reMarkable-Port — bekommt
dasselbe geschenkt, weil nativer Code Rust linkt und aufruft.

**Der Desktop ist die einzige, die es nicht kann.** Sein UI läuft in einem
Webview, und der einzige Weg vom Webview in den Tauri-Prozess ist `invoke` —
Interprozesskommunikation, also immer asynchron.

Das ist keine Geschwindigkeitsfrage. Eine React-Render-Funktion muss die
fertige Oberfläche **in einem Zug** zurückgeben; `await` darin ist nicht
langsam, sondern unmöglich (die Funktion gäbe ein Promise zurück statt
Elementen). Wer trotzdem asynchron rechnet, rendert **zweimal**: einmal ohne
Ergebnis, dann mit. Für einen Screenreader-Nutzer ist genau dieser
Zwischenzustand das Problem, nicht die Millisekunden — die erste Runde sagt den
bloßen Titel an, die zweite ändert den zugänglichen Namen unter dem Fokus.

Und manche Aufrufe können prinzipiell nicht warten: `priorityRank` steckt in
`Array.prototype.sort`-Vergleichern (`src/components/BacklogRail.tsx`). Ein
asynchroner Vergleicher liefert Promises, und Promises sind für `<` alle
gleich — die Liste käme in beliebiger Reihenfolge heraus.

**WebAssembly ist der fehlende Draht:** dasselbe Rust, in den Webview
kompiliert statt in einem anderen Prozess. `crates/cal-core-wasm` ist diese Tür.

- **Instanziieren ist einmalig asynchron**, beim App-Start (`main.tsx` wartet
  auf `initCoreRules()`, bevor irgendetwas rendert). Danach ist **jeder** Aufruf
  ein gewöhnlicher Funktionsaufruf. Browser verweigern synchrones Kompilieren
  eines Moduls dieser Größe im Haupt-Thread — deshalb das eine `await`, und es
  fällt nicht auf, weil die App ohnehin gerade startet.
- **Ein Fehlschlag ist tödlich und wird gesagt**, nicht verschluckt: eine
  stille Rückfallebene wäre eine zweite Implementierung der Regel, also genau
  das, was hier abgeschafft werden soll.
- **Die Content Security Policy muss es erlauben.** Ein Webview übersetzt
  WebAssembly nur mit `'wasm-unsafe-eval'` in `script-src`
  (`src-tauri/tauri.conf.json`). Das erlaubt WebAssembly und nichts sonst,
  anders als `'unsafe-eval'`. Es fehlte vom 9. bis zum 18. September 2026: Jeder
  Desktop-Build startete mit „Aperio konnte seine Kernregeln nicht laden“.
  Weder `tauri dev` (ohne diese Policy) noch die Tests (Node) sahen es.
  `src/wasm/csp.test.ts` wacht jetzt darüber.
- **Die Kiste ist reines Marshalling.** Strings rein, Werte raus, jeder Rumpf
  ein `match`. Das ist eine Regel, keine Vorliebe: die Kiste zieht später ins
  **Desktop-Repo** um (eine Tauri-App ist ohnehin eine Rust-Binärdatei), und
  dabei darf **keine Domänenregel** den Kern verlassen. `cal-ffi` ist der
  Gegenpol und der Grund für die Strenge — es heißt „mobile Bindung", enthält
  aber den mobilen `Host` mit über 11.000 Zeilen Orchestrierung; es muss beim
  Umzug **geteilt** werden, nicht verschoben.
- **Das Modul wird gebaut, nicht eingecheckt** (`npm run build:wasm`, in CI im
  Frontend-Job). Anders als die erzeugten TypeScript-Typen, die als **Text**
  eingecheckt sind und im Diff lesbar bleiben, wären die `.wasm`-Bytes je
  Plattform verschieden — eine eingecheckte Kopie liesse sich nicht gegen ihre
  Quelle prüfen und könnte still veralten.

**Der Wächter ist deshalb ein anderer als bei §4.2.** Nicht „ist das Artefakt
aktuell?", sondern: **antwortet der Kern, was die Regel sagt?** Zuerst verglich
ein Paritätstest Rust und TypeScript über den **vollständigen** Eingaberaum
(drei Prioritäten × zwei Skalen, plus der ausgelassene Default und „nichts
vorher"). Seit es nur noch die Rust-Regel gibt, ist er gelöscht:
`src/test-setup.ts` setzt das frisch gebaute Modul ein, und
`src/intl/taskPriority.test.ts` geht dieselbe ganze Domäne mit ausgeschriebenen
Werten durch — keine Stichprobe, und das ist nur möglich, weil die drei Regeln
bewusst ohne Politik gewählt wurden — samt der Ablehnung eines unbekannten
Werts. `src/intl/collation.test.ts` prüft an Beispielen, dass die Sortierung
des Desktops durch den Kern geht; ihre Regeln selbst stehen in
`crates/cal-core/src/collation.rs` fest.

**Und eine Vorarbeit, die die Frage kleiner macht: Maschinen-Zeichenketten
sind kein Text.** Von einundzwanzig `localeCompare`-Aufrufen in dieser App
verglichen **zehn** gar keinen Menschentext, sondern ISO-Tagesschlüssel,
RFC-3339-Zeitstempel und `created_at`. Dort ist eine sprachabhängige Kollation
falsch — nicht sichtbar falsch, weil sie für feste Ziffernformate dasselbe
liefert, aber sie macht die Reihenfolge einer Aufgabenliste von der Sprache des
Lesers abhängig und kostet einen Kollations-Nachschlag pro Vergleich in Code,
der in `Array.sort` während des Renders läuft. Sie gehen jetzt über
`compareMachineStrings` (`shared/ordering.ts`).

Der Unterschied entscheidet mit, wie viel der Ordnungsregel überhaupt umziehen
muss. Wo Kollation und Codepunkt-Ordnung **auseinandergehen**, ist gemessen und
nicht vermutet: nicht bei Interpunktion (`a-b` vor `ab` sagen beide), sondern
bei der Groß-/Kleinschreibung — Codepunkte stellen jeden Großbuchstaben vor
jeden Kleinbuchstaben, eine Kollation verzahnt sie. Deshalb behält die
menschenlesbare Liste im Plugin-Bereich ihr `localeCompare`: heutige Plugin-Ids
sind zufällig alle klein, aber ein Fremd-Plugin mit einem Großbuchstaben würde
sonst über allem anderen einsortiert.

**Was zuerst umgestellt wurde:** `priorityRank`, `isImportantPriority` und
`normalPriority` — keine i18n-Schlüssel, keine Glyphen, weil beides offene
Fragen waren und ein Prototyp sie nicht nebenbei beantworten sollte.

Der Übergangszustand ist inzwischen aufgelöst, und die Auflösung ist lehrreich
genug, um sie aufzuschreiben. Die drei Regeln lagen zunächst in
`crates/cal-core-wasm` — der Kiste des **Desktops**. Sie waren damit von genau
EINER Oberfläche erreichbar, während Mobile und `shared/taskGrouping.ts` weiter
die TypeScript-Kopie fuhren: drei Implementierungen einer Reihenfolge, die sich
nicht unterscheiden darf. Zwei Geräte, die dieselbe Aufgabenliste zeigen, müssen
dieselbe Aufgabe zuerst zeigen.

Jetzt liegen sie in `cal_core::task_priority`, und beide Oberflächen kommen
durch ihre eigene Tür — genau wie bei der Kollation (§4.4). `shared/taskStatus.ts`
hält die Tür (`installTaskPriorityRules`) für die zwei, die beide fragen; die
Reihenfolge braucht nur der Desktop und fragt sie direkt. Die TypeScript-Kopie
ist weg.

**Die offene Frage nach den i18n-Schlüsseln ist inzwischen beantwortet,**
und die Antwort folgt §4.5 (a): der Kern nennt den **Schlüssel**, nie das
Wort und nie das Zeichen. `cal_core::task_status` veröffentlicht die Schlüssel
für jeden Zustand, jeden Aufwand und jede Priorität in beiden Skalen als EINE
Tabelle (`TaskI18nKeys`), die eine Oberfläche einmal liest — die Views fragen
pro Kachel, und auf dem Telefon wäre jede Frage eine Überfahrt über die native
Brücke für ein Wort, das sich zur Laufzeit nie ändert. Dazu zählt der Kern den
Fortschritt der Unteraufgaben für alle Eltern einer Liste in einer Überfahrt.
Ebenso die Wiederholung in Worten (84a): `cal_core::recurrence_summary`
antwortet mit Schlüsseln und Werten — „jeden“ plus eine Wochentagsliste, ein
Ende als Anzahl oder als Tag —, und `shared/recurrenceSummary.ts` setzt daraus
den Satz in der Sprache des Lesers, mit den Wochentags- und Monatsnamen der
Plattform. Eine Regel, die der Kern nicht in Worte fassen kann, sagt das
(`Undescribed` mit dem Grund und der Häufigkeit); geraten wird nichts.

Die Glyphen (○ ◐ ● ⊘, `!`/`★`) bleiben pro Oberfläche, genauso jede mit `t`
gebaute Endung: das ist die Entscheidung vom 2026-09-09, ein E-Ink-Gerät will
plausibel andere Zeichen. `shared/taskStatus.ts` hält beide Türen.

**Der Paritätstest wurde gelöscht, nicht angepasst.** Er fragte „antwortet Rust
dasselbe wie TypeScript?" — die richtige Frage, solange es beide gab. Mit einer
Implementierung hätte er Rust gegen Rust verglichen und wäre aus dem falschen
Grund grün geblieben. An seiner Stelle steht `src/intl/taskPriority.test.ts`,
das die Ränge **ausgeschrieben** prüft: eine Änderung an der Rust-Regel meldet
sich dort als falsche Zahl, nicht als zwei Seiten, die sich auf etwas Neues
geeinigt haben. Rot bewiesen an der verdrehten Zwei-Stufen-Rangfolge — die
wichtige Aufgabe landet dann hinten.

**Nebenbei aufgedeckt:** die TypeScript-Fassung tolerierte eine Aufgabe **ohne**
Priorität still — ein `switch` ohne passenden Fall gibt `undefined`,
`undefined - undefined` ist NaN, und `NaN || …` fällt auf den Titelvergleich
durch. Die Rust-Regel wirft. Kein Produktionspfad kann das erzeugen (`priority`
ist auf `Task` Pflicht und der Host schickt es immer), aber ein Test-Fixture
konnte es, und der lautere Fehler hat es gefunden. Ein Vergleicher, der
stillschweigend umsortiert, ist die Fehlerklasse, um die es hier die ganze Zeit
geht.

### 4.4 Textordnung liegt im Kern — eine Kollation für alle Oberflächen

§4.3 hat die **Tür** gebaut. Die Sortierung von Text ist die erste echte
Regel, die durch sie geht — und die erste, die durch **beide** Türen geht,
denn Mobile hat seine eigene (`Function("compareNames")` im Expo-Modul).

**Was vorher galt und was daran falsch war.** Namen und Titel wurden mit
`localeCompare` verglichen. Drei Probleme, jedes für sich still:

1. **Es lag nur in JavaScript.** Eine reMarkable-Oberfläche kann es nicht
   ausleihen, hätte also eine dritte Ordnung implementiert. Eine Liste, die auf
   einem Gerät anders sortiert, meldet niemand — man verliert nur, wo eine
   Aufgabe hingekommen ist.
2. **Es folgte der Sprache des SYSTEMS, nicht der App.** Jeder Aufruf übergab
   `undefined` als Locale. Wer Aperio auf Deutsch liest, auf einem englischen
   Windows, bekam englische Kollation. Jetzt entscheidet die Sprache, die in
   Aperio gewählt ist, und die Oberfläche bindet sie beim Sprachwechsel neu.
3. **Es war nicht dieselbe Kollation je Oberfläche.** Das Desktop-Webview,
   Hermes auf iOS und Hermes auf Android bringen jeweils ihre eigene mit,
   unterschiedlichen Alters — und ob Hermes `{ numeric: true }` überhaupt
   honoriert, ist bis heute nicht auf einem Gerät nachgemessen. Ein einziger
   in den Kern kompilierter Kollator ist überall derselbe.

**Zwei Regeln, nicht ein Sack Optionen.** `cal_core::collation` bietet genau
zwei, weil die Aufrufstellen genau zwei Fragen stellen:

- `compare_names` für **Namen von Dingen** — Konten, Behälter, Kontakte,
  Tagesmarkierungen. Groß-/Kleinschreibung und Akzente trennen nicht: „Arbeit"
  und „arbeit" sind für einen Menschen ein Name, und eine Liste, die beide
  enthält, darf nicht in zwei Blöcke zerfallen. (Das war
  `sensitivity: 'base'`.)
- `compare_titles` für **selbstgeschriebenen Text** — Aufgabentitel,
  Abschnittsnamen. Ziffernfolgen ordnen nach Wert, „Kapitel 2" vor
  „Kapitel 10"; Groß-/Kleinschreibung trennt hier sehr wohl, sonst hinge die
  Reihenfolge zweier Titel davon ab, welcher zuerst gelesen wurde.

Sie zu benennen ist der Punkt: sonst entscheidet die nächste Person, die einen
Vergleicher schreibt, das pro Aufrufstelle neu — und genau so ist es
auseinandergelaufen.

**Installiert, nicht durchgereicht.** `shared/ordering.ts` hält eine
`TextCollation`, die jede Oberfläche beim Start setzt (`installTextCollation`);
`sectionOrder` ruft sie über `compareTitles`; die Aufgaben-Ordnung selbst
(`task_order`: Prioritätsband, dann Titel) liegt im Kern.
Der Grund ist praktisch: diese beiden werden aus neun Schichten Ansichtscode
gerufen und aus `buildEntries`, das schon neun Parameter trägt. Eine Sprache
durch all das zu fädeln hieße, die Wahl vor jeden künftigen Aufrufer zu
stellen — und das ist, wie sie überhaupt erst gedriftet ist. (Seit die
Gruppierung im Kern liegt, sortiert `buildEntries` selbst nicht mehr: es
reicht die Sprache als `languageTag()` seines Installationsortes in
`cal_core::task_grouping` hinein, und der Kern kollationiert; die
Kalendertage fragen `cal_core::task_day` genauso. Über die installierte Tür
geht noch `sectionOrder`, das die Stores zum Anzeigen rufen.)

Ist **nichts** installiert, wird laut gefehlt statt auf Codepunkte
zurückzufallen. Eine Rückfallebene wäre eine zweite Ordnungsregel, die sich nur
als „die Liste sieht auf einem Gerät komisch aus" zeigt — also genau das, was
eine gemeinsame Regel abschaffen soll.

**Der Preis, offen genannt.** `icu_collator` mit eingebackenen Daten macht das
WASM-Modul des Desktops von **26,7 KB auf 1.154,3 KB** — Faktor 43. Das trägt
die CLDR-Wurzeltabelle; eine auf de+en gekürzte Sammlung würde wenig helfen,
weil jede Sprache die Wurzel braucht (nicht gemessen, aber der Grund ist
strukturell). Auf Mobile landet dieselbe Datensammlung in der nativen
Bibliothek — dort ist sie **nicht** nachgemessen, der Aufschlag ist also
geschätzt, nicht belegt. Toni hat den Preis bewusst genommen: „zieh icu in den
kern, das wiegt nicht so schwer."

`collation` ist deshalb — wie `ts-export` in §4.2 — ein **standardmäßig
ausgeschaltetes** Feature. Cargo vereinheitlicht Features global, und zwölf
Adapter-Repositories übersetzen gegen `cal-core`, ohne je eine Liste zu
sortieren; nur die beiden Frontend-Bindungen schalten es an. `cargo tree -p
adapter-vikunja -e normal` bestätigt es: **`icu_collator` steht dort nicht**.
(Andere `icu_*`-Kisten schon — die zieht `url`/`idna` seit jeher; es geht um
den Kollator und seine eingebackenen Daten, nicht um ICU überhaupt.)

**Und ein Fallstrick, der genau hier zugeschnappt ist:** `pub mod collation;`
stand zuerst **ungeschützt** in `lib.rs`, während seine Abhängigkeiten optional
waren. Jede Prüfung in diesem Repo blieb grün — weil `cargo build --workspace`
die Features über alles vereinheitlicht und die Frontend-Bindung `collation`
für den ganzen Workspace anschaltet. Die zwölf Adapter-Repositories, die
`cal-core` **allein** übersetzen, wären an `unresolved import icu_collator`
gescheitert. Der Rust-Job prüft die Vertragskisten deshalb jetzt zusätzlich
einzeln (`cargo check -p cal-core`, `-p plugin-core`, `-p plugin-sdk`); an
genau diesem Fehler rot bewiesen.

**Was nicht durch diese Tür geht.** Maschinen-Zeichenketten — ISO-Tagesschlüssel,
RFC-3339-Zeitstempel, `created_at`. Zehn der einundzwanzig `localeCompare`-Aufrufe
waren solche und gehen über `compareMachineStrings` (§4.3). Und die
Plugin-Liste behält ihr `localeCompare`, weil Codepunkt- und
Kollationsordnung sich bei der Groß-/Kleinschreibung unterscheiden.

**Der Wächter ist hier ein anderer als bei §4.2 und §4.3.** Ein Paritätstest
gegen TypeScript ginge nicht — die TypeScript-Seite ist ja das, was ersetzt
wurde, und ihre Antwort hängt von der Laufzeit ab; Rust an `localeCompare`
festzunageln hieße, die App an die Kollation zu binden, die das Node der CI
zufällig mitbringt. Stattdessen greifen drei:

1. **Die Regeln selbst**, in `cal_core::collation` — Umlaute, Ziffernläufe,
   Groß-/Kleinschreibung, und dass die Vergleichsfunktion ein sauberes
   Ordnungsverhältnis ist.
2. **Die Kette**, in `src/intl/collation.test.ts`: `src/test-setup.ts`
   installiert das echte WebAssembly-Modul als `TextCollation`, also läuft dort
   der Kern, keine Attrappe — und die zwei Listen, die ein Nutzer am meisten
   liest (Aufgaben, Tagesmarkierungen) kommen in der Reihenfolge heraus, die
   der Kern entschieden hat. Rot bewiesen: `numeric_ordering` in Rust
   abgeschaltet → „Übung 10" vor „Übung 2" im Desktop-Test.
3. **Die Türen**, durch `mobile/scripts/check-ffi-bridges.mjs`, das beide an
   derselben Rust-Signatur festhält.

Damit der zweite überhaupt läuft, musste der Frontend-Job der CI zusätzlich
`crates/cal-core/**` beobachten: die Regel liegt im **Kern**, nicht in der
Marshalling-Hülle, und eine Änderung nur an ihr hätte sonst gar keinen
Frontend-Job ausgelöst.

Dieser Wächter hatte dabei eine **Lücke, die diese Änderung aufgedeckt hat**: er
las nur `host.rs` und verfolgte nur Methodenaufrufe am Host-Objekt
(`host.foo(…)`). `#[uniffi::export]`-**freie** Funktionen waren auf beiden
Seiten unsichtbar — `parseAttendee` kreuzte seit jeher so, und die neuen
Kollationsfunktionen kreuzen genauso. Er meldete GRÜN, während den
eingecheckten Kotlin-Bindungen `compareNames`/`compareTitles` schlicht fehlten;
das wäre erst Minuten in einen EAS-Bau hinein als
`:cal-ffi:compileReleaseKotlin`-Fehler aufgefallen. Er ist erweitert und **an
genau diesem Fall rot bewiesen**.

### 4.5 Drei Verträge, die vor jedem weiteren Umzug gelten

§4.2 hat die Typen erzeugt, §4.3 die synchrone Tür gebaut, §4.4 die erste Regel
hindurchgeschickt. Bevor mehr folgt, stehen hier die Zusagen, die der Kern
seinen Oberflächen macht — (a) und (b) von Anfang an, (c) nachgetragen, als der
erste Zwilling sie brauchte. Sie sind aufgeschrieben, weil sie sich **nachträglich
nicht durchsetzen lassen**: hat erst eine Regel fertigen Text geliefert oder die
Uhr gelesen, hängen Aufrufstellen daran, und der Rückbau ist teurer als die
Regel.

#### (a) Der Kern antwortet mit einem SCHLÜSSEL, nie mit fertigem Text

Vorbild sind die `TaskI18nKeys` in `crates/cal-core/src/task_status.rs`: der Kern
nennt den Schlüssel, und jede Oberfläche schlägt daraus ihre Beschriftung nach. Was der Kern liefert, ist ein
**Zustand** oder ein **Schlüssel plus Variablen** — nie ein Satz.

Der Grund ist derselbe wie bei den Glyphen (§4.4): der Kern weiß nicht, wer ihn
fragt. Er wird heute in fünf verschiedene Umgebungen übersetzt, und eine
reMarkable-Oberfläche wird eine sechste sein. Fertiger Text hätte dort die
falsche Sprache, die falsche Länge, und im Zweifel die falsche Ansage.

**Diese Zusage ist nicht maschinell prüfbar, und der Wächter behauptet es auch
nicht.** Ein Schlüssel und ein Satz sind beide `String`. Dazu kommt eine echte
Ausnahme: `cal_core::Error` trägt englische Sätze in `#[error(...)]`, und die
erreichen über die Container-Fehleranzeige tatsächlich einen Menschen. Ein
Wächter, der beides auseinanderhalten wollte, müsste **raten** — und ein
ratender Wächter ist schlechter als keiner, weil er Sicherheit vortäuscht.

Prüfbar ist die Abhängigkeitskante, und die wird geprüft: `cal-core` und
`plugin-core` dürfen keine Lokalisierungs-Kiste einbinden. Wer in den Kern
greift, um dort Text zu erzeugen, stolpert über den Test statt über einen
Review. Alles Weitere entscheidet der Review, mit `TaskI18nKeys` als Vorlage.

#### (b) Der Kern liest weder die Uhr noch die Zeitzone des Geräts

Tagesschlüssel und UTC-Versätze sind **immer Parameter**. Wer den Kern ruft,
weiß, welche Uhr und welche Zone er meint; der Kern weiß es nicht.

Das wiegt hier schwerer, als es aussieht. `cal-core` wird in fünf Umgebungen
übersetzt, die sich über „jetzt" nicht einig sind: den Desktop-Host-Prozess,
die mobile App über `cal-ffi`, das Desktop-Webview über WebAssembly, eine
iOS-Widget-Erweiterung — und zwölf Adapter-Repositories. Der Widget-Fall zeigt
es am deutlichsten: die Erweiterung zeichnet aus einer **Stunden vorher**
geschriebenen Momentaufnahme neu. Eine Kernfunktion, die dort `Utc::now()`
liest, meint stillschweigend „jetzt, beim Zeichnen" statt „jetzt, beim
Schreiben".

Die Gerätezone ist der schlimmere Fall, weil sie unsichtbar ist.
`chrono::Local` liest eine Umgebungseinstellung; im WASM-Bau gibt es keine
sinnvolle, und auf dem Telefon ist es, worauf das Telefon eingestellt ist — was
nicht die Zone sein muss, in der der betrachtete Kalender geschrieben ist.
Aperios Tagesschlüssel sind **lokale** Tage (§9.x, `DayLog::day`), und auf
welchen lokalen Tag ein UTC-Zeitpunkt fällt, ist genau die Frage, die eine
Gerätezone falsch beantwortet.

**Der Wächter:** `crates/cal-core/tests/core_contracts.rs` liest die Quellen von
`cal-core` und `plugin-core` und nennt jede Stelle mit Datei und Zeile. Kein
Zählwerk — er besteht darauf, benannte Dateien **gefunden** zu haben, und prüft
zusätzlich an einer Probe, dass seine Nadeln überhaupt noch greifen. Vier
Sabotagen rot bewiesen: falsche Wurzel, kaputte Nadel, wieder eingebaute
Uhr, eingebundene Lokalisierungs-Kiste.

Es gibt **keine Ausnahme für Tests.** Ein Test, der die Wanduhr liest, ist ein
Test, der an einem Tag im Jahr fehlschlägt, und den Zeitpunkt festzunageln ist
dieselbe eine Zeile.

**Was der Wächter beim Aufschreiben gefunden hat:** genau eine Verletzung, und
sie stand seit jeher da. `DayLog::empty` stempelte `Utc::now()` auf einen Tag,
an dem **nichts** angehakt war — ein Zeitstempel, den niemand gesetzt hat, an
einer Zeile, die zurück in den Speicher wandern kann. Der Zeitpunkt ist jetzt
ein Parameter, und die Uhr liest die Schicht, die weiß, dass sie gerade eine
Live-Anfrage beantwortet: der lokale Adapter.

Der TypeScript-Zwilling `emptyDayLog` behält seinen Vorgabewert. Er ist heute
Oberflächen-Code, seine vier Aufrufer sind Dialoge, die auf einem laufenden
Bildschirm aufgehen — und der Vorgabewert fällt an dem Tag, an dem
`shared/dayMarkers.ts` hinter die Grenze zieht. Die Abweichung steht an der
Funktion, damit sie nicht als Versehen gelesen wird.

#### (c) Ein Zwilling lehnt sich an keine eingebaute Funktion

Manche Regeln behalten für eine Weile zwei Implementierungen — eine im Kern und
eine in `shared/` —, weil ihre Aufrufer noch nicht umgezogen sind. Solange das
so ist, gilt: **was die Regel bedeutet, wird ausgeschrieben, nicht von der
Sprache geliehen.**

Der Grund ist gemessen, nicht befürchtet. „Leerraum" und „Kleinschreibung"
klingen wie eine Frage mit einer Antwort, sind aber je nach Sprache zwei:

- JavaScripts `\s` zählt **U+FEFF** (die Bytereihenfolge-Marke) mit und
  **U+0085** (NEL) nicht. Rusts `char::is_whitespace` macht es genau
  andersherum, und `String::trim` folgt ihm. Wer auf beiden Seiten „das
  eingebaute Leerzeichen" nimmt, hat zwei verschiedene Mengen.
- Kleinschreibung **pro Zeichen** beantwortet ein griechisches Schluss-Sigma
  anders als Kleinschreibung der ganzen Zeichenkette: `"ΤΕΛΟΣ"` wird als Ganzes
  zu `"τελος"` mit ς, Zeichen für Zeichen zu σ. Das gilt in **beiden** Sprachen
  gleichermaßen — der Fehler entsteht erst, wenn die eine Hälfte das eine und
  die andere das andere tut.

`cal_core::normalized_title` und `shared/eventTitle.ts` schrieben deshalb beide
aus, was eine Lücke ist (Unicode `White_Space`) und dass die Kleinschreibung die
**ganze** zusammengefaltete Zeichenkette trifft. Die TypeScript-Hälfte formulierte
die Menge als Korrektur an `\s` statt als `\p{White_Space}`, weil dieses
Regex-Escape nicht auf jeder mobilen Laufzeit vorausgesetzt werden kann. (Sie ist
seit der Aufräumrunde im Dezember 2026 weg; ihre Aufrufer sind im Kern.)

**Der Wächter ist eine geteilte Tabelle**, nach dem Muster von
`shared/contracts/taskOwnership.json`: eine Fixture-Datei, von beiden Seiten
gelesen (`normalizedTitle.json` liest seit der Aufräumrunde nur noch der Kern), mit einer Zeile pro Entscheidung und einer Notiz, warum die Zeile da
ist. Nicht gezählt wird — benannt. Und die Zeilen, die eine Sprache
allein nie hervorgebracht hätte, sind genau die wertvollen: NEL, die BOM und
das Sigma haben in dieser Runde je eine echte Abweichung gefangen, zwei davon
in Code, den dieselbe Änderung gerade erst geschrieben hatte.
---

## 5. Ansichten

### 5.1 Übersicht aller Ansichten

| Ansicht | Beschreibung | Screen-Reader-Muster |
|---|---|---|
| **Tagesansicht** | Detaillierte Stundenraster-Ansicht eines Tages | Listen-basiert |
| **Wochenansicht** | 7 Tage (konfigurierbarer Wochenanfang) mit KW-Anzeige | Tabellen-basiert |
| **Monatsansicht** | Klassisches Kalender-Grid | Tabellen-basiert |
| **Jahresansicht** | 12 Monate als Mini-Grids | Tabellen-basiert |
| **Agenda-Ansicht** | Chronologische Terminliste | Listen-basiert |
| **Aufgaben-Ansicht** | Dedizierte Aufgaben-Verwaltung – siehe Abschnitt 9.8 | Listen-basiert |

### 5.2 Wochenstart & Kalenderwochen-Anzeige

- Wochenanfang ist frei konfigurierbar (Montag / Sonntag / beliebig)
- Kalenderwochen werden nach **ISO 8601** berechnet, in jeder Sprache gleich. Eine angezeigte Woche trägt die Nummer der ISO-Woche, in die ihr vierter Tag fällt, also die ISO-Woche mit den meisten ihrer sieben Tage. Bei Montag als Wochenanfang ist das genau die ISO-Woche jedes Tags; bei einem anderen Anfang trägt jeder Tag der angezeigten Woche dieselbe Nummer, sodass ein Tag in der App nie zwei Nummern hat. Ein Beispiel: Sonntag, 1. November 2026, liegt bei Montag als Anfang in KW 44, bei Sonntag als Anfang in KW 45.
- Die Regel liegt einmal im Kern (`cal_core::calendar_week`, `calendar_weeks_json`); der Desktop fragt sie über WebAssembly, das Handy über UniFFI, beide über die Tür `shared/calendarWeek.ts`. Die Antwort nennt außer Nummer und Wochenjahr den ersten und letzten Tag der angezeigten Woche, ob beide im selben Monat liegen (wie der Bereich geschrieben wird) und ob die Woche zwei Kalenderjahre berührt (dann nennen die Texte das Wochenjahr), im Stapel je Tag auch, ob er eine Woche beginnt. Festgehalten in `crates/cal-core/tests/fixtures/calendarWeek.json`, unabhängig vom Code berechnet; Rust und TypeScript lesen dieselbe Datei.
- In der Wochenansicht steht die KW im Ansichts-Header, zusammen mit dem Datumsbereich: `KW 20 · 12. Mai 2025 – 18. Mai 2025`. In der Monatsansicht steht sie am Anfang jeder Zeile, im Datum der Symbolleiste hinter dem Tag (`Sonntag, 1. November 2026 · KW 44`), am Handy im Kopf der Wochenansicht und in der Monatsliste neben dem ersten Tag jeder Woche (`Montag, 2. November 2026 · KW 45`).
- **Monat.** Zeilen- und Spaltenköpfe des Monatsrasters sind nur fürs Auge (`aria-hidden`): NVDA liest im Raster ohnehin nur die Zelle, und der feste deutsche Name „KW“ des Spaltenkopfs ist weg. Die Zelle, auf der ein Schritt landet, nennt ihre Woche, wenn der Schritt in eine andere führte (↓ immer, ← und → am Zeilenrand, ein Seitenwechsel mit dem Fokus im Raster): „Samstag, 7. November 2026, Kalenderwoche 45, 5 Einträge“, mit derselben Regel wie die Wochenzelle (`useDayStepCue`). Tab landet auf einem Eintrag, nicht auf der Zelle; führt Tab in eine andere Woche, nennt die Tab-Ansage sie („Montag, 25. Mai 2026, Kalenderwoche 22: Planung“), und der Hinweis in der Zelle fällt weg, damit Escape ihn nicht wiederholt. Blättert man von außerhalb des Rasters, sagt der Monat seinen Namen („Juni 2026“, Schritt 3), nicht die Woche. Die Auswahl eines Eintrags fällt beim Tageswechsel schon beim Rendern weg (`useEventTabNavigation`), damit das Bild, in dem der Tag wechselt, gleich auf die Zelle zeigt. Am Handy nennt in der Monatsliste der erste Tag jeder Woche sie in seiner Überschrift, und der erste Tag der Liste die Woche, in der sie beginnt (`weekOpenings` in `shared/calendarWeek.ts`, für Listen, die Tage überspringen, ebenso).
- **Gesehen und gesprochen getrennt.** Sichtbar `KW 45`, gesprochen „Kalenderwoche 45“: Eine Sprachausgabe buchstabiert die Abkürzung. Bereiche sagen „bis“, nie einen Strich („2. bis 8. November 2026“, „26. Oktober bis 1. November 2026“, „28. Dezember 2026 bis 3. Januar 2027“), und auf die Nummer der Woche folgt nie ein Punkt, sonst liest die Sprachausgabe eine Ordnungszahl („46.“ als „sechsundvierzigste“); die Tage eines deutschen Bereichs sind Ordnungszahlen und behalten ihren. Das Jahr kommt nur dazu, wenn die Woche zwei Kalenderjahre berührt, und ist dann das Wochenjahr: „Kalenderwoche 53 des Jahres 2026“, sichtbar `KW 53 (2026)`. Die Texte baut `shared/calendarWeek.ts` einmal für beide Geräte aus der Antwort des Kerns (`calendarWeekName`, `calendarWeekLabel`, `calendarWeekRange`, `calendarWeekSentence`).
- **Was der Screenreader hört.** Überschrift und Rastername der Wochenansicht tragen den ganzen Satz („Wochenraster, Kalenderwoche 45, 2. bis 8. November 2026“), also hört man die Woche beim Betreten. Der Name einer Tageszelle trägt sie nur, wenn ein Schritt im Raster in eine andere Woche führte (↓ springt in der Wochenansicht eine Woche weiter, Strg+→ und Strg+T mit dem Fokus im Raster ebenso): „Donnerstag, 12. November 2026, Kalenderwoche 46, 3 Einträge“. Auch von einem Termin aus: Ein Wochenschritt lässt die Auswahl des Eintrags fallen und landet auf der Tageszelle (`useEventTabNavigation` beobachtet dafür auch den Tag, nicht nur seine Spalte). Blättert man über die Knöpfe der Symbolleiste, wird die Woche angesagt (siehe Blättern), und beim Zurückkehren nennt sie der Rastername, nicht ein zweites Mal die Zelle; ebenso nach dem Verlassen des Rasters (Dialog, F6), denn dann fällt der Hinweis in der Zelle weg. Sonst bleibt der Name bis zum nächsten Schritt, damit NVDA die Zelle nach einem Neuladen der Einträge nicht noch einmal liest (`useDayStepCue`, das auch die Tagesansicht nutzt). Am Handy trägt die Überschrift der Wochenansicht den Satz als Bedienungshilfe-Namen, und der VoiceOver-Pager sagt ihn beim Blättern an.
- **Blättern ist nie stumm.** Zurück, Heute und Vor (Symbolleiste, Strg+←/→, Strg+T, auch ↑/↓ im Wochenraster) zählen als Seitenwechsel (`pageTurn` im Ansichtszustand). Jede Kalenderansicht sagt danach ihren Zeitraum an, wenn nichts Fokussiertes es sagt (`usePageTurnAnnouncement`): die Woche als Satz, den Tag mit Datum und der KW nur beim Wochenwechsel, den Monat („Dezember 2026“), das Jahr, die Agenda mit ihrem ersten Tag („Ab Montag, 9. November 2026“). NVDA liest den Namen des Fokussierten, wenn er sich ändert; die Ansicht schweigt darum genau dann, wenn der Seitenwechsel die aktive Zelle oder den aktiven Eintrag umbenannt hat. Beurteilt wird das am Bildschirm, nicht am Anker: In der Agenda kann nach ein paar Tagen derselbe Termin vorn bleiben, eine Liste ohne Eintrag hat nichts zu lesen, Heute auf heute benennt nichts um, und in allen drei Fällen kommt die Ansage. Ein umbenannter Check-in-Knopf in Monat und Agenda nennt den Tag und damit den Zeitraum und genügt; in der Woche nennt er die Woche nicht, also kommt die Ansage auch dort. Heute auf heute sagt den Tag ohne die KW eines älteren Schritts. Der Ladehinweis „Lädt …“ beginnt seine 200 ms bei jedem neuen Zeitraum neu, damit er nie im selben Bild wie die Ansage landet, wo nur die spätere gesprochen würde. In der Tagesansicht behält der aktive Eintrag beim Tageswechsel seinen Platz, also trägt er vorn das neue Datum, beim Wochenwechsel auch die KW („Montag, 9. November 2026, Kalenderwoche 46, Termin: …“), bis man zu einem anderen Eintrag geht oder die Liste verlässt; ist der neue Tag leer, kommt die Ansage, und lud er noch, einmal, sobald seine Liste steht; eine Taste, die nichts bewegt (↑ auf dem ersten Eintrag), lässt das Datum stehen. Am Handy nennt die Tagesansicht die KW beim Blättern in eine andere Woche in ihrer Ansage; die Überschrift bleibt das Datum (`periodAnnouncement` am `CalendarPager`).
- **Agenda.** Am Desktop ist der Schritt ein Eintrag, nicht ein Tag: Der Eintrag, auf dem ein Schritt landet, nennt seine Woche, wenn er in einer anderen liegt als der vorige, vorwärts wie rückwärts („Mittwoch, 18. November 2026, Kalenderwoche 47, Review, …“), der nächste Termin desselben Tages nicht noch einmal (`useDayStepCue`, am Eintrag festgemacht). Eine Liste, die beim Laden oder nach einem Löschen kurz leer ist oder unter dem Fokus schrumpft, ist kein Schritt: Der nächste Eintrag wird mit dem letzten verglichen, den es gab, und die Agenda klemmt ihren Index schon beim Rendern, damit kein Bild auf einen Eintrag zeigt, den es nicht mehr gibt. Die Trenner der Tage sind nur fürs Auge und zeigen die KW am ersten Tag, den die Liste in einer Woche erreicht. Am Handy trägt die Überschrift dieses Tages die Woche, gesprochen und sichtbar (`weekOpenings`, dieselbe Regel wie die Monatsliste).
- **Backlog.** Die Abschnitte „Diese Woche“ und „Nächste Woche“ nennen ihre Woche: sichtbar „Diese Woche (3) · KW 45“, gesprochen als Name der Gruppe „Diese Woche, Kalenderwoche 45, 3 Aufgaben“ (mit Pluralformen, ohne Zahl in Klammern); „Weiteres“ umfasst keine einzelne Woche und nennt keine („Weiteres, 3 Aufgaben“). Gebaut in `src/intl/backlogSections.ts`.
- **Taste K** in Tages-, Wochen-, Monats-, Jahres- und Agendaansicht: sagt die Woche des Tages, auf dem die Ansicht steht, mit ihren Tagen („Kalenderwoche 45, 2. bis 8. November 2026“). Das ist der Anker; die Agenda bewegt ihren Fokus ohne ihn und nennt den Tag des fokussierten Eintrags darum in `data-active-day` an ihrer Liste. Eine Anfrage, darum auch bei abgeschaltetem Schalter. Nur im Ansichtsbereich selbst: In der Seitenleiste findet die Tippsuche Einträge über ihre Anfangsbuchstaben, in Textfeldern ist K ein Buchstabe, und der Backlog steht auf keinem Tag.
- **Schalter** „Kalenderwochen anzeigen und ansagen“ unter Einstellungen → Allgemein, am Desktop im Abschnitt Ansichten, am Handy unter dem Wochenanfang; synchronisiert über `view.weekNumbers`, Standard an. Er schaltet Sichtbares und Gesprochenes gemeinsam; ausgeschaltet fällt in der Monatsansicht die KW-Spalte ganz weg. Der Desktop liest ihn und die übrigen Ansichts-Einstellungen neu, wenn eine Sync-Runde sie ändert (`useUserPrefsChanged`). Das Handy liest diesen Schalter und den Wochenanfang einmal beim Start mit, damit die Wochenansicht gleich mit der gespeicherten Wahl öffnet; und der VoiceOver-Pager sagt in der Wochenansicht nur an, wenn der Anker in eine andere Woche gewechselt ist (`announceKey`), nicht, wenn sich die Überschrift durch eine Einstellung ändert.

### 5.3 Heute-Markierung & Navigation

- Der aktuelle Tag ist in allen Ansichten visuell **und per ARIA** (`aria-current="date"`) markiert
- Schnellnavigation: `Ctrl+T` springt immer zur heutigen Ansicht
- "Mini-Kalender" als Sidebar-Widget für schnelle Datumsauswahl (optional ein-/ausblendbar)

---

## 6. Adapter-Architektur

### 6.1 Crate-Struktur & Traits

#### Cargo-Workspace

Jeder Adapter wird als **eigenständiges Crate** in einem Cargo-Workspace entwickelt. Das ermöglicht unabhängige Versionierung, separate Tests und spätere Auskopplung als öffentliche Crates auf crates.io oder in separate Repositories – ohne Änderung an der Aperio-Architektur.

```
Aperio/
├── Cargo.toml                        # Workspace-Root
├── crates/
│   ├── cal-core/                     # Gemeinsame Typen & Traits
│   ├── plugin-core/                  # Plugin-ABI (C-Header), Plugin-Manager
│   ├── plugin-sdk/                   # Rust-SDK für Plugin-Entwickler
│   ├── sync-core/                    # Sync-Adapter-Trait & Event-Log-Typen
│   ├── adapter-google/           # Google Calendar + Tasks + Contacts (nativ gebundelt)
│   ├── adapter-microsoft-graph/  # Outlook-Kalender + Contacts (nativ gebundelt)
│   ├── adapter-ews/              # Exchange on-premise (Kalender + Tasks + Contacts, nativ gebundelt)
│   ├── adapter-caldav/           # CalDAV + CardDAV, inkl. iCloud (nativ gebundelt)
│   ├── adapter-ical/             # .ics-Dateien (nativ gebundelt)
│   ├── adapter-local/            # Lokaler Kalender (host-intern, kein Plugin — siehe §20.2)
│   ├── adapter-vikunja/          # Vikunja REST API (nativ gebundelt)
│   ├── adapter-todoist/          # Todoist REST API (nativ gebundelt)
│   ├── adapter-webdav/          # WebDAV (nativ gebundelt)
│   ├── adapter-ftp/             # FTPS (nativ gebundelt)
│   ├── adapter-sftp/            # SFTP (nativ gebundelt)
│   ├── adapter-dropbox/         # Dropbox API v2 (nativ gebundelt)
│   └── adapter-webex/           # Cisco WebEx (nativ gebundelt)
└── src-tauri/                        # Tauri-App
```

> **Vollständige Projektstruktur** inkl. Frontend-Komponenten, Plugin-Erweiterungen und Dokumentation: siehe Abschnitt 23.

#### Bundling-Strategie und Auskopplungsfähigkeit

Alle Adapter, die in diesem Dokument spezifiziert sind, werden **mit der Haupt-App zusammen entwickelt und ausgeliefert** ("nativ gebundelt"). Das gilt für alle Kalender-, Aufgaben-, Kontakt-, Sync- und Videokonferenz-Adapter – einschließlich Vikunja, Todoist, EWS, FTP, SFTP, iCloud usw.

Damit gilt:

- **Einheitliche Wartung:** Adapter-Updates erfolgen mit App-Releases; kein Drift zwischen Aperio-Version und Adapter-Version
- **Mobile-tauglich:** Für eine spätere Mobile-Portierung (Abschnitt 25.1) werden alle gebundelten Adapter statisch in die App einkompiliert (über die Adapter-Features von `host-plugins`, siehe Abschnitt 20.6) – dynamisches Plugin-Laden ist auf Mobile nicht möglich. Da alle relevanten Adapter gebundelt sind, fehlt auf Mobile keine Funktionalität
- **Crates.io-Wiederverwendbarkeit:** Jeder Adapter ist eine reine Rust-Crate und kann unabhängig auf crates.io veröffentlicht werden
- **Auskopplung ohne Architektur-Bruch:** Soll ein Adapter später aus dem Workspace in ein eigenes Repository wandern (z.B. weil die Wartung an einen externen Maintainer übergeht), genügt:
  1. Crate-Verzeichnis in das neue Repo verschieben
  2. Eintrag in `Cargo.toml` (Workspace) entfernen
  3. Im Haupt-Repo eine Git-Submodul- oder Pfad-Referenz hinterlassen, falls weiter gebundelt werden soll – andernfalls verschwindet der Adapter aus zukünftigen Aperio-Builds und wird zum Community-Plugin

Damit das ohne Reibung funktioniert, gelten zwei strikte Regeln:

- **Keine Cross-Adapter-Abhängigkeiten:** Adapter dürfen nur von `cal-core` (bzw. `sync-core` / `plugin-sdk`) abhängen, niemals voneinander. Gemeinsame Anbieter-Bibliotheken sind keine Adapter und dürfen geteilt werden: `ical-mapping` (iCalendar für CalDAV, iCal-Abos, Datei-Import und Exchanges Einladungen), `microsoft-zones` (Windows-Zonennamen für Exchange und Microsoft 365, DESIGN-event-time-zone.md, Schritt 3c), `series-steps` (eine neue Serie mit gelöschten Vorkommen in Schritten anlegen; Google und Microsoft 365, Exchange nimmt daraus nur Takt und Fehler), `oauth-loopback` (die Anmeldung im Browser: PKCE, `state` und der Lauscher auf diesem Rechner; Google, Microsoft 365, Dropbox und Webex) und `microsoft-patterns` (welche Wiederholungsregeln Exchange und Microsoft 365 speichern können). Ein ausgekoppelter Adapter braucht dafür eine Pfad-Zeile mehr
- **Stabile Trait-Schnittstelle:** Die in `cal-core` definierten Traits werden semantisch versioniert; Breaking Changes nur in Major-Releases

#### Plugin-System bleibt als Erweiterungspunkt erhalten

Der Plugin-Mechanismus (Abschnitt 20) ist **weiterhin** Bestandteil der Architektur – nicht weil Aperio-eigene Adapter ihn brauchen (sie sind alle gebundelt), sondern damit Drittentwickler ohne Patch der Aperio-Quellen eigene Adapter für proprietäre oder Nischen-Systeme bauen können. Konkrete Beispiele: ein Adapter für eine firmeninterne Kalenderlösung, ein neuer Aufgaben-Dienst, eine Sync-Backend-Anbindung an ein NAS mit proprietärem Protokoll.

#### Das `cal-core`-Crate

`cal-core` definiert ausschließlich die gemeinsamen Datentypen und die Feature-Traits (`CalendarFeature`, `TasksFeature`, `ContactsFeature`). Es hat **keine Abhängigkeit** zu einem konkreten Adapter – alle Adapter hängen von `cal-core` ab, nicht umgekehrt.

```rust
// crates/cal-core/src/lib.rs

/// Implementiert von Adaptern mit `"capabilities": ["calendar"]`.
#[async_trait]
pub trait CalendarFeature: Send + Sync {
    async fn list_calendars(&self) -> Result<Vec<Calendar>>;
    async fn get_events(&self, calendar_id: &str, range: DateRange) -> Result<Vec<Event>>;
    async fn create_event(&self, calendar_id: &str, event: NewEvent) -> Result<Event>;
    async fn update_event(&self, event: Event) -> Result<Event>;
    async fn delete_event(&self, event_id: &str) -> Result<()>;
    async fn get_free_busy(&self, emails: &[&str], range: DateRange) -> Result<FreeBusy>;
}

/// Implementiert von Adaptern mit `"capabilities": ["tasks"]`.
#[async_trait]
pub trait TasksFeature: Send + Sync {
    async fn list_task_lists(&self) -> Result<Vec<TaskList>>;
    async fn get_tasks(&self, list_id: &str) -> Result<Vec<Task>>;
    async fn create_task(&self, list_id: &str, task: NewTask) -> Result<Task>;
    async fn update_task(&self, task: Task) -> Result<Task>;
    async fn delete_task(&self, task: &ItemRef) -> Result<()>;
}

/// Implementiert von Adaptern mit `"capabilities": ["contacts"]`.
#[async_trait]
pub trait ContactsFeature: Send + Sync {
    async fn list_contacts(&self) -> Result<Vec<Contact>>;
    async fn search_contacts(&self, query: &str) -> Result<Vec<Contact>>;
}

pub struct ContainerColor {
    pub hex: String,          // z.B. "#4285f4"
    pub source: ColorSource,  // Native (vom Anbieter) oder Custom (vom Nutzer überschrieben)
}

pub enum ColorSource { Native, Custom }
```

`ContainerColor` wird sowohl für Kalender (als Feld `Calendar.color`) als auch für Aufgabenlisten (als Feld `TaskList.color`) verwendet – die Source-Information (Native vom Anbieter oder Custom vom Nutzer überschrieben) ist in beiden Fällen relevant.

> **Token-Verwaltung:** Der Adapter bekommt seine Zugangsdaten beim Öffnen der Instanz (`open_instance`, Abschnitt 20.3) und hält das Token intern. Token-Refresh und Re-Authentifizierung sind damit ein Implementierungsdetail des jeweiligen Adapters und Teil seiner internen Logik. Aufrufer der Feature-Traits müssen das Token nicht selbst durchreichen. Ein eigenes `authenticate()` gibt es nicht mehr (bis ABI 4 gab es eins, aufgerufen hat es niemand).

Ein Adapter implementiert eine beliebige Kombination der drei Feature-Traits. `capabilities` im Manifest nennt die Familien, die er bedient: die drei Feature-Traits und, wo es sie gibt, den Sync-Adapter (`sync`, Trait `SyncAdapter` aus `sync-core`) und die Videokonferenz (`videoconference`, Trait `VcAdapter` aus `vc-core`). Beispiele:

| Adapter | Implementierte Traits | Capabilities |
|---|---|---|
| `adapter-caldav` | `CalendarFeature`, `TasksFeature`, `ContactsFeature` | `["calendar", "tasks", "contacts"]` |
| `adapter-google` | `CalendarFeature`, `TasksFeature`, `ContactsFeature`, `SyncAdapter` | `["calendar", "tasks", "contacts", "sync"]` |
| `adapter-microsoft-graph` | `CalendarFeature`, `ContactsFeature` | `["calendar", "contacts"]` |
| `adapter-ews` | `CalendarFeature`, `TasksFeature`, `ContactsFeature` | `["calendar", "tasks", "contacts"]` |
| `adapter-ical` | `CalendarFeature` | `["calendar"]` |
| `adapter-local` | `CalendarFeature`, `TasksFeature`, `ContactsFeature`, `SyncAdapter` | `["calendar", "tasks", "contacts", "sync"]` |
| `adapter-vikunja` | `TasksFeature` | `["tasks"]` |
| `adapter-todoist` | `TasksFeature` | `["tasks"]` |

#### Abhängigkeiten je Adapter-Crate

> **Hinweis:** Die Videokonferenz-Adapter sind eigenständige Plugin-Crates im Workspace. Sie sind hier der Vollständigkeit halber aufgeführt; inhaltlich gehören sie zu Abschnitt 11.

| Crate | Externe Abhängigkeiten |
|---|---|
| `adapter-google` | `google-apis-rs`, `oauth2` |
| `adapter-microsoft-graph` | `graph-rs-sdk`, `oauth2` |
| `adapter-ews` | `reqwest`, `quick-xml` (keine externen SDKs) |
| `adapter-caldav` | `reqwest`, `quick-xml`, `icalendar` (CalDAV + CardDAV) |
| `adapter-ical` | `icalendar` |
| `adapter-local` | Keine (nur SQLite via `rusqlite`) |
| `adapter-vikunja` | `reqwest`, `oauth2` |
| `adapter-todoist` | `reqwest`, `oauth2` |
| `adapter-webex` | `reqwest`, `oauth2` |

### 6.2 Geplante Adapter (v1.0)

| Adapter | Protokoll | Auth |
|---|---|---|
| **Google Calendar** | Google Calendar API v3 | OAuth2 |
| **Microsoft Outlook / Exchange Online** | Microsoft Graph API | OAuth2 (MSAL) |
| **Exchange on-premise (EWS)** | Exchange Web Services (SOAP) | Basic / NTLM / OAuth2 |
| **Apple iCloud** | CalDAV | Apple-spezifisches Auth |
| **Generisch iCal (.ics)** | Datei / URL | Keine / Basic |
| **CalDAV / CardDAV (generisch)** | CalDAV RFC 4791 + CardDAV RFC 6352 | Basic / OAuth2 |
| **Vikunja** (nur Aufgaben) | Vikunja REST API | API-Token / OAuth2 |
| **Todoist** (nur Aufgaben) | Todoist REST API v2 | OAuth2 / API-Token |
| **Lokal** | Kein externes Protokoll | Keine |

> **Lokaler Kalender:** Termine und Aufgaben werden ausschließlich in der lokalen SQLite-Datenbank gespeichert und haben kein API-Gegenstück. Geräteübergreifende Synchronisation erfolgt vollständig über das Event Log (Abschnitt 19) – `event.*`-, `task.*`- und `task_list.*`-Ereignisse werden wie bei externen Kalendern ins Log geschrieben, jedoch nie an eine externe API weitergeleitet. Lokale Kalender sind beliebig oft anlegbar (siehe Abschnitt 6.4) und immer aufgabenfähig. Sie eignen sich für private Termine und Aufgaben, die bewusst keinem Cloud-Dienst anvertraut werden sollen.

> **Hinweis EWS:** Exchange Web Services ist ein älteres SOAP-basiertes Protokoll für on-premise Exchange-Server (2010–2019). Da kein ausgereiftes Rust-Crate existiert, wird `adapter-ews` als native Eigenimplementierung auf Basis von `reqwest` + `quick-xml` entwickelt. Auf eine externe Brücke (z.B. DavMail) wird bewusst verzichtet, um die portable Einzelbinary-Anforderung zu wahren.

### 6.3 Hinweis: Bereits abgedeckte Dienste

Viele bekannte Kalenderdienste sind über die v1.0-Adapter bereits vollständig unterstützt, ohne dass ein eigener Adapter nötig ist:

| Dienst | Abgedeckt durch |
|---|---|
| **Nextcloud Calendar** | `adapter-caldav` (CalDAV) |
| **Fastmail** | `adapter-caldav` (CalDAV) |
| **Radicale / Baikal** | `adapter-caldav` (CalDAV) |
| **Exchange Online (Microsoft 365)** | `adapter-microsoft-graph` (Graph API) |
| **Zoho Calendar** | `adapter-caldav` (CalDAV, sofern Zoho CalDAV-Zugang aktiviert) |

Eigene Adapter für v2.0+ sind daher nur dann sinnvoll, wenn ein Dienst proprietäre Funktionen hat, die über die v1.0-Adapter (CalDAV/Graph/REST) nicht erreichbar sind.

### 6.4 Mehrere Konten & Aggregation

- Jeder Adapter kann **beliebig oft** mit unterschiedlichen Konten oder Servern instanziiert werden – mehrere Google-Accounts, mehrere iCloud-Accounts, mehrere EWS-Quellen, mehrere CalDAV-Server, mehrere Vikunja-Instanzen, mehrere Todoist-Konten etc. sind alle gleichzeitig verbindbar
- Jede Verbindung erscheint im Filter-Panel als eigenständiger Eintrag mit eigenem Namen und eigener Farbe (konfigurierbar)
- Alle Verbindungen werden in einer aggregierten Ansicht zusammengeführt
- Pro Container (Kalender oder Aufgabenliste) innerhalb einer Verbindung: einzeln ein-/ausblendbar
- Filter-Panel (zugänglich per Tastatur): schnelles Ein-/Ausblenden per `Space`

#### Lokale Kalender

Der lokale Kalender-Adapter (`adapter-local`) ist die einzige Datenquelle ohne externes Backend. Für ihn gilt:

- **Unbegrenzte Anzahl:** Der Nutzer kann beliebig viele lokale Kalender anlegen, umbenennen, einfärben und löschen
- **Aufgabenfähig:** Jeder lokale Kalender enthält automatisch eine Aufgabenliste mit derselben ID – Termine und Aufgaben können in demselben lokalen Container abgelegt werden
- **Kein automatisches Anlegen:** Beim ersten App-Start wird kein lokaler Kalender erzeugt – die App startet komplett leer, bis der Nutzer ein Konto verbindet oder einen lokalen Kalender erstellt
- **Synchronisation nur über Event Log:** Lokale Kalender und ihre Aufgabenlisten werden ausschließlich über die geräteübergreifende Synchronisation (Abschnitt 19) zwischen den eigenen Geräten geteilt, nicht an externe Anbieter weitergegeben

### 6.5 Kalender- und Aufgabenlisten-Farbgebung

Termine werden in der Farbe des zugehörigen Kalenders, Aufgaben in der Farbe der zugehörigen Aufgabenliste dargestellt. Damit erkennen Nutzer auf einen Blick, aus welcher Quelle ein Eintrag stammt.

#### Farb-Quellen je Adapter (Kalender)

| Adapter | Native Farb-API | Verhalten |
|---|---|---|
| **Google Calendar** | ✅ Ja – `calendar.backgroundColor` (Hex) via API | Farbe wird direkt übernommen; in der App überschreibbar |
| **Microsoft Graph (Outlook)** | ✅ Ja – `calendar.color` (Enum: `auto`, `lightBlue`, `lightGreen`, etc.) | Enum wird auf Hex-Wert gemappt; in der App überschreibbar |
| **Apple iCloud (CalDAV)** | ✅ Ja – `calendar-color`-Property im CalDAV-Response (`#RRGGBBAA`) | Farbe wird direkt übernommen; in der App überschreibbar |
| **Exchange EWS** | ⚠️ Eingeschränkt – keine standardisierte Farb-API | Farbe wird manuell in der App vergeben |
| **CalDAV / CardDAV (generisch)** | ⚠️ Optional – `calendar-color` per RFC nicht standardisiert, aber verbreitet (z.B. Nextcloud) | Farbe wird gelesen wenn vorhanden, sonst manuell vergeben |
| **iCal (.ics)** | ❌ Nein | Farbe wird manuell in der App vergeben |
| **Lokal** | ❌ Keine API | Farbe wird manuell in der App vergeben; über Event Log synchronisiert |

#### Farb-Quellen je Adapter (Aufgabenlisten)

| Adapter | Native Farb-API | Verhalten |
|---|---|---|
| **Google Tasks** | ❌ Nein | Farbe wird manuell in der App vergeben |
| **CalDAV/VTODO** | Wie der zugehörige Kalender | Aufgabenliste teilt den Container mit dem Kalender |
| **EWS Tasks** | ❌ Nein | Farbe wird manuell in der App vergeben |
| **Vikunja** | ✅ Ja – `hex_color` pro Projekt | Farbe wird direkt übernommen; in der App überschreibbar |
| **Todoist** | ✅ Ja – `color`-Feld (Enum mit definierten Farbnamen) | Enum wird auf Hex-Wert gemappt; in der App überschreibbar |
| **Lokal** | ❌ Keine API | Farbe wird manuell in der App vergeben; über Event Log synchronisiert |

#### Farbänderungen zurückschreiben

Wo die API es erlaubt, wird eine in der App geänderte Container-Farbe auch zurück zum Anbieter synchronisiert:

- **Google Calendar:** `PATCH /calendars/{calendarId}` mit `backgroundColor`
- **Outlook (Graph):** `PATCH /me/calendars/{id}` mit `color`
- **iCloud (CalDAV):** `PROPPATCH` mit `apple:calendar-color`
- **Vikunja:** `POST /projects/{id}` mit `hex_color`
- **Todoist:** `POST /projects/{id}` mit `color`

#### Container-Farbe als Farb-Label-Bindung

Eine in der App gesetzte Container-Farbe ist **kein eingefrorener Hex-Wert**, sondern eine **Bindung an ein Farb-Label** (Abschnitt 8) — dasselbe vereinheitlichte Palette-System wie bei Terminen/Aufgaben. `Calendar`/`TaskList`/`ContactList` tragen dazu ein optionales `color_label: Option<ColorLabelId>`; der gerenderte Hex wird im Frontend live aus dem Label aufgelöst (zentral im `CalendarStore`), sodass das Umfärben eines Labels **alle gebundenen Container** mitfärbt.

Zwei Speicherorte, an der Auflösungsschicht vereinheitlicht:

- **Lokale Container:** die Bindung liegt auf der Zeile (`calendars`/`task_lists`/`contact_lists.color_label_id`, Migration 0022) und **synchronisiert** mit den übrigen Container-Feldern über das Event-Log.
- **Externe Container** (Google/CalDAV/…): der Provider kennt nur Hex; die Bindung ist ein **host-lokales Override** in `container_color_overrides` (gleiche Form wie `container_name_overrides`), das der Lese-Pfad oben drauf stempelt. Die Provider-Farbe bleibt Fallback, solange der Nutzer nichts bindet.

Gesetzt wird über den Command `set_container_color_label(container_id, kind, color_label_id)` (lokal → Zeile + Sync-Event; extern → Override) bzw. den Farb-Picker im „Neu"-Dialog. Ein gelöschtes Label räumt die Bindung per FK (`ON DELETE SET NULL` / `CASCADE`) ab; das Frontend fällt ohnehin sanft auf die Native-Farbe zurück. Das ältere Zurückschreiben zum Provider (oben) bleibt für reine Hex-Quellen bestehen, ist aber für die Label-Bindung nicht nötig.

#### Barrierefreiheit & Farbe

Da Farbe niemals das **einzige** Unterscheidungsmerkmal sein darf (WCAG 1.4.1), wird jeder Termin und jede Aufgabe zusätzlich zur Farbe mit dem Container-Namen als ARIA-Label versehen:

```html
<div
  class="event"
  style="--event-color: #4285f4;"
  aria-label="Termin: Teammeeting, 10:00–11:00 Uhr, Kalender: Arbeit (Google)"
>
  Teammeeting
</div>
```

Screen Reader lesen damit den Container-Namen vor, ohne dass Farbe für die Zuordnung nötig ist. In der Agenda- und Aufgaben-Ansicht wird der Container-Name zusätzlich als sichtbarer Text-Badge angezeigt.

### 6.6 Sichere Token-Speicherung

Alle Zugangsdaten der Adapter (OAuth2-Tokens, API-Tokens, Basic-Auth-Zugangsdaten) werden über die plattformeigene Keychain gespeichert:
- Windows: Windows Credential Manager
- macOS: Keychain
- Linux: libsecret / GNOME Keyring

Verwendetes Crate: `keyring`

---

## 7. Terminerstellung & -verwaltung

### 7.1 Termintypen

| Typ | Beschreibung |
|---|---|
| **Einmaliger Termin** | Standard-Termin mit Start- und Endzeit |
| **Ganztages-Termin** | Ohne Uhrzeit, erstreckt sich über einen oder mehrere Tage |
| **Wiederkehrender Termin** | Täglich, wöchentlich, monatlich, jährlich (RRULE nach RFC 5545) |

> **Hinweis:** Aufgaben sind eine **eigenständige Entität** mit eigenem Datenmodell, eigener Sync-Logik und eigener Ansicht – vollständig in Abschnitt 9 spezifiziert. Sie sind kein Termintyp und werden nicht über das Terminformular erstellt. Erinnerungen sind kein eigener Termintyp, sondern ein Feature von Terminen und Aufgaben – siehe Abschnitt 14.

### 7.2 Terminformular-Felder

- Titel (Pflichtfeld)
- Datum & Uhrzeit (Start / Ende)
- Ganztages-Option
- Ort (Freitext + optional Karten-Link)
- Beschreibung (Rich-Text oder Markdown)
- Kalender (Auswahl aus verbundenen Konten)
- Farb-Label (optional; siehe Abschnitt 8)
- Teilnehmer (E-Mail-Adressen)
- Wiederholung (Typ + Endbedingung)
- Erinnerungen (Anzahl, Zeitpunkt und Typ – siehe Abschnitt 14 für vollständige Spezifikation)
- Sound-Override (optional, siehe Abschnitt 14.4)
- Videokonferenz-Link (automatisch generierbar, siehe Abschnitt 11)
- Anhänge (verlinkt, keine lokale Kopie)

### 7.3 Teilnehmer-Verwaltung

**Organizer-seitiger Versand (implementiert).** Teilnehmer werden als flache
Liste (`"Name <email>"` oder reine E-Mail) gepflegt. Beim Anlegen/Ändern/Löschen
eines Termins kann Aperio den Anbieter **serverseitig** Einladungen / Updates /
Absagen verschicken lassen — **ohne eigenes SMTP**. Gesteuert über den Schalter
„Teilnehmer benachrichtigen" im Termin-Dialog (Standard: an), der nur erscheint,
wenn der Zielkalender `supports_scheduling` meldet und Teilnehmer vorhanden sind.

| Anbieter | Mechanismus | „nicht benachrichtigen" |
|---|---|---|
| **Exchange / EWS** | `SendMeetingInvitations*="SendToAllAndSaveCopy"` | `SendToNone`; Teilnehmer werden trotzdem gespeichert |
| **iCloud / CalDAV** | RFC 6638 Auto-Scheduling: `ORGANIZER`+`ATTENDEE` in der .ics (erkannt via `schedule-outbox-URL`; Organizer aus `calendar-user-address-set`) | `ORGANIZER`/`ATTENDEE` weglassen — kein Versand, Termin ohne Teilnehmer gespeichert |
| **Google** | `?sendUpdates=all` | `none`; Teilnehmer werden trotzdem gespeichert |
| **Microsoft Graph** | Teilnehmer im Body ⇒ Graph mailt automatisch | Teilnehmer weglassen — Graph kann sie nicht ohne Versand speichern |

`supports_scheduling` ist statisch true für EWS/Google/Graph und für CalDAV
**laufzeit-erkannt** (nur RFC-6638-fähige Server wie iCloud). Bei iCloud/Graph gilt
„Teilnehmer im Datensatz = es wird gemailt" (keine stille Speicherung).

**Der Organisator ist nie Teilnehmer (67a, 70a bis 72a, Live-Runde 4).** Die
Anbieter führen den Organisator in der Teilnehmerliste. Ein in Outlook angelegter
Termin führt dort nur den Organisator selbst. Aperio las ihn als Gast, bot
„Teilnehmer benachrichtigen“ an, und Exchange lehnte das Speichern mit
`ErrorInvalidRecipients` ab, weil der einzige Empfänger der Absender war. Die
Regel steht einmal im Kern, in `cal_core::attendee`:

- **Lesen (67a):** `people_from_read` nimmt die Zeile des Organisators aus
  `attendees` und `attendee_responses`. Erkannt wird sie am ausdrücklichen
  Merkmal des Anbieters (EWS `ResponseType` „Organizer“, Graph „organizer“,
  Google `attendees[].organizer`). Wo es keines gibt (CalDAV), zählt die
  normalisierte Adresse gleich dem Organisator. Ist der Organisator unbekannt,
  wird nichts entfernt.
- **Benachrichtigen darf nur, wer organisiert (70a):** Der Adapter sagt, ob das
  Konto den Termin organisiert (EWS `MyResponseType`, Graph `isOrganizer`,
  Google `organizer.self`, CalDAV `ORGANIZER` gleich einem der Einträge aus
  `calendar-user-address-set`, auch einem Principal-Pfad oder einer `urn:`,
  oder dessen `EMAIL` gleich einer der Adressen; iCloud schreibt den
  Organisator als Principal-Pfad mit `EMAIL`, Messung M1). Die Antwort des Anbieters zählt zuerst, auch
  wenn er keine Adresse des Organisators nennt. Ohne Antwort ist ein Termin
  mit Organisator `organized_elsewhere`, einer ohne Organisator gehört dem
  Konto (ein einfacher Termin). Bei `organized_elsewhere` erscheint der
  Schalter nicht, und der Host löscht die Absicht. Auch der
  Videokonferenz-Anbieter lädt dann niemanden ein
  (`host_core::meetings::meeting_guests`). Kann CalDAV die eigenen Adressen
  nicht lesen, weil die Abfrage an einem Netz- oder Serverfehler scheitert,
  scheitert das Lesen der Termine. Der Host behält dann seinen Stand, statt
  eine Vermutung zu speichern, die ein Delta nie wieder anfasst.
- **Liste nur schreiben, wenn sie sich geändert hat (71a):** Beide Hosts rufen
  vor jedem Schreiben `host_core::event_write::guard_update` auf. Der
  vergleicht mit dem zuletzt gelesenen Stand aus dem Cache (bei Exchange auch
  dann, wenn ein neuer ChangeKey die Id inzwischen geändert hat) und setzt
  `keep_attendees`, wenn dieselben Leute eingeladen sind. EWS, Google und Graph
  lassen die Liste beim Anbieter dann unberührt, mit der Zeile des Organisators.
  CalDAV liest vor jedem Schreiben die Kopie des Servers und trägt
  `ORGANIZER`, `ATTENDEE`, `SEQUENCE` und `STATUS` wörtlich weiter; nur eine
  geänderte Gästeliste ändert Zeilen (siehe unten, „Ein iCloud-Termin behält
  seine Leute“).
- **Den letzten Gast entfernen (74a):** Eine leere Liste allein löscht beim
  Anbieter nichts, damit ein Termin, der ohne seine Gäste gelesen wurde,
  niemanden ausladen kann. Zeigt der Cache aber Gäste und sind nach der
  Änderung keine mehr da, setzt `guard_update` `clear_attendees`. EWS löscht
  dann `RequiredAttendees` und `OptionalAttendees`, Google schickt ein leeres
  `attendees`, Graph ebenso, aber nur beim Benachrichtigen, weil Graph
  Teilnehmer nie still schreibt. „Teilnehmer benachrichtigen“ bleibt dabei
  stehen, damit die Entfernten eine Absage bekommen können
  (`attendeeNotice` in `@aperio/shared`, auf beiden Oberflächen). Exchange
  nimmt die Absage an den letzten entfernten Gast an und verschickt sie
  (gemessen in Live-Runde 5, D10).
- **Abgeleitete Termine (72a):** Wer aus einem bestehenden Termin einen neuen
  anlegt (Carve-out, Folge-Serie, Kopie, Mitnahme, Lösen bei Exchange), gibt
  dessen `organizer` und `organized_elsewhere` mit (`organizerOf` in
  `@aperio/shared`, nie verschickt). `guard_create` nimmt den Organisator dort
  ebenso heraus.
- **Cache (67a):** `CACHE_GENERATION` 2 liest jedes externe Konto einmal neu
  ein. Exchange liest seine Ordner dabei vollständig neu. Generation 3 liest
  noch einmal neu, weil CalDAV das Konto jetzt an allen Adressen erkennt.
- **Später (73a):** Name des Organisators in Suche, Verfügbarkeit und einer
  Zeile „Organisiert von …“ im Editor (TODO).

**Ein iCloud-Termin behält seine Leute (Live-Runde 5, E1).** Auf einem
RFC-6638-Server ist die Kopie des Organisators die Einladung selbst: Jede
Änderung daran mailt der Server den Gästen, und ein PUT ohne `ORGANIZER` gilt
als „Besprechung entfernt“ und sagt allen ab (§3.2.3.1). Aperio baute den
VEVENT bei jedem Speichern neu und schrieb `ORGANIZER` und `ATTENDEE` nur beim
Benachrichtigen. In Runde 5 hielt es Toni zudem für fremd (iCloud nennt ihn
per Principal-Pfad), der Schalter fehlte, und das Umbenennen einer eigenen
Besprechung sagte sie dem Gast ab. Jetzt:

- **Erkennen:** Das Konto sind alle Einträge seiner
  `calendar-user-address-set` (`identity::OwnIdentity`), je nach ihrer Form
  genau verglichen, dazu das `EMAIL` einer Zeile. Das Lesen zeigt einen
  Principal-Pfad über sein `EMAIL` und nimmt die eigene CHAIR-Zeile aus den
  Gästen.
- **Schreiben:** Jede Änderung liest zuerst die Kopie des Servers und scheitert,
  wenn das nicht geht. `ORGANIZER`, `ATTENDEE`, `SEQUENCE` und `STATUS` gehen
  wörtlich zurück, samt Faltung und Parameter-Reihenfolge
  (`scheduling::plan_block`). Nur eine geänderte Gästeliste ändert Zeilen:
  bleibende wörtlich, entfernte weg, neue erzeugt, alle weg bei bestätigtem
  Leeren (74a), und das auch in den Ausnahmen der Serie. Bei einer fremden
  Besprechung lehnt Aperio eine geänderte Gästeliste ab. Das Speichern einer
  Serie legt jede Ausnahme Byte für Byte zurück; „nur diesen Termin löschen“
  fügt eine einzige `EXDATE`-Zeile ein. Ändert ein Speichern nichts, was der
  Server speichert (etwa nur den Klang einer Erinnerung), oder ist das
  Vorkommen schon übersprungen, schickt Aperio nichts, denn jeder PUT einer
  Besprechung mailt den Gästen. Ein 403 beim Schreiben, Löschen oder
  Antworten ist die Absage des Servers, keine Anmeldefrage.
- **Sagen, was passiert (76a, 80a, 82b):** Kalender auf einem solchen Server
  und bei Microsoft 365 tragen `always_notifies_attendees` (und
  `notifier_name`). Der Editor zeigt dann statt „Teilnehmer benachrichtigen“
  den Satz „iCloud informiert die Teilnehmer über jede Änderung“, als
  Tab-Halt und beim Erscheinen angesagt; die Löschdialoge sagen, wer die
  Teilnehmer über die Absage informiert, statt „Ohne Benachrichtigung
  entfernen“ anzubieten. Die Regeln stehen einmal in `@aperio/shared`
  (`attendeeNotice`, `cancellationNotice`, `notifierSentence`), auch das
  „Organisiert das Konto?“ der Löschdialoge: Es folgt jetzt
  `organized_elsewhere` statt eines eigenen Adressvergleichs.
- **Ein Termin kann dem widersprechen (98).** `always_notifies_attendees` ist
  eine Eigenschaft des KALENDERS; ein einzelner Termin kann dem Server
  trotzdem verbieten, für ihn zu verschicken (`SCHEDULE-AGENT=CLIENT` oder
  `NONE`, RFC 6638 §7.1, am `ORGANIZER` oder an der eigenen Gastzeile). In
  Live-Runde 6 trug eine per `.ics` importierte Einladung genau das, und
  iCloud verschickte weder die Antwort noch die Absage. Der Adapter liest es
  und der Termin trägt es als `scheduling_silenced`; die Sätze sagen dann, was
  wirklich geschieht — „Dieser Termin wird nicht über iCloud verschickt — die
  Teilnehmer erfahren von Änderungen nichts“, „Die Teilnehmer erfahren von der
  Absage nichts“, und bei einer fremden Einladung „Der Organisator erfährt
  davon nichts“ statt „bekommt eine Absage“. Ein Schalter wird dort nie
  angeboten: Er würde um etwas bitten, das niemand tut.
- **Eine Ausnahme gehört sich selbst (58a).** Ein einzeln geänderter Termin
  einer Exchange-Serie ist auf dem Server ein eigenes Element mit eigenem
  Betreff, Ort, Text und eigener Erinnerung. Aperio baute seine Zeile trotzdem
  aus der SERIE und holte die eigene Fassung zwar ab, behielt davon aber nur
  „abgesagt oder nicht" — der Termin erschien unter dem Serientitel, und jedes
  Speichern schrieb diesen Titel zurück (Live-Runde 5, von Toni bestätigt).
  Jetzt trägt die Ausnahme ihr eigenes Element, und ihre Zeile entsteht daraus
  durch dieselbe Abbildung wie jede andere. Was die SERIE besitzt — der
  Kalender, die Farbe, der Platz im Takt — kommt weiter von ihr. Ist die eigene
  Fassung nicht lesbar, erbt die Zeile wie früher den Serieninhalt und es steht
  im Log: eine geerbte Angabe ist falsch, eine geratene wäre schlimmer.
- **Ein Speichern schreibt nur, was sich vom Anbieter unterscheidet (58a).**
  Wer einen Termin um eine halbe Stunde verschiebt, ändert seine Uhrzeit —
  nicht seinen Titel, nicht seinen Ort, nicht seine Erinnerung. Ein
  Schreibweg, der trotzdem jedes Feld setzt, das die Zeile gerade trägt, macht
  aus jeder Falschanzeige einen Datenverlust. Deshalb liest ein Adapter, der es
  kann, vor dem Schreiben die Fassung des ANBIETERS und schreibt nur die
  Felder, deren Wert sich von ihr unterscheidet; der Vergleich steht einmal im
  Kern (`cal_core::event_diff::changed_fields`), damit jeder Adapter dieselbe
  Grenze zieht. Drei Dinge bleiben dabei bewusst grob: der Zeitraum ist eine
  Tatsache und geht ganz raus (Start, Ende, Ganztag), die Gastliste
  entscheiden die Gast-Regeln und nicht der Vergleich, und eine Zone fährt an
  der Wiederholungsregel mit. Die Regel selbst wird verglichen, wie sie
  geschrieben würde, denn ihr erster Tag hängt am Start und steht nicht im
  Regeltext. Und was gebaut wurde entscheidet, ob überhaupt geschrieben wird:
  ändert ein Speichern nichts, was der Anbieter speichert, unterbleibt es —
  bei einem Anbieter, der jeder Änderung eine Mail an alle Gäste folgen
  lässt, ist ein Schreiben ohne Inhalt keine Kleinigkeit (76a).
  Zweiseitig allein reicht nicht: Ein Feld, das der Bearbeiter nicht angefasst
  hat, das Aperio aber veraltet hält, unterscheidet sich vom Anbieter und
  würde geschrieben — die Änderung eines anderen Geräts ginge verloren. Die
  dritte Seite ist die Fassung, die der Bearbeiter geöffnet hat (106): Was die
  Bearbeitung davon unverändert lässt, gehört dem Anbieter. Diese Fassung ist
  die des Host-Caches, und sie zählt nur mit Beweis — dieselbe Version wie die
  Bearbeitung, und der Kalender ganz neu gelesen von einer Aktualisierung, die
  nach Aperios letztem Schreiben dort begonnen hat. Ohne Beweis gilt nichts als
  behalten. Denn ein Cache, der nach dem Speichern nur als veraltet markiert
  ist, hält noch die Zeile von vorher, und eine Bearbeitung, die daraus neu
  gebaut wird (eine Wiederherstellung, ein Zurücksetzen), sähe unberührt aus
  und würde nie geschrieben. Der Beweis ist ein Zählerstand, den jedes
  Speichern vor und nach dem Schreiben erhöht, auch wenn es scheitert, und den
  jede Aktualisierung bei ihrem Beginn festhält; so beweist eine
  Aktualisierung, die mit einem Speichern um die Wette lief, nie etwas. Im
  Zweifel schreibt Aperio lieber einen veralteten Wert als gar keinen
  gewollten. Eine behaltene Wiederholungsregel ist die des Anbieters: Muss sie
  mit einem verschobenen Start neu geschrieben werden, dann seine, auf den
  neuen Start gebaut — sofern Aperio seine aktuelle Fassung lesen konnte;
  sonst geht die eigene mit.
- **„Wiederholt sich nicht“ erreicht den Anbieter (280).** Google und
  Microsoft 365 schreiben Feld für Feld und lassen weg, wozu sie keinen Wert
  bekommen. Eine Serie, die man auf „wiederholt sich nicht“ setzte, behielt
  dort deshalb ihre Wiederholung: Die Änderung war als „aktualisiert“
  angesagt, und beim nächsten Abgleich stand die Serie wieder da. Eine fehlende
  Regel allein darf aber nichts löschen, denn auch eine Serie, deren Regel
  Aperio nicht lesen kann, steht in Aperio ohne Regel da und verlöre sie bei
  jedem späteren Speichern. Deshalb setzt `guard_update` (beide Geräte)
  `clear_recurrence` nur, wenn der zuletzt gelesene Stand eine Wiederholung
  hat, die Änderung keine mehr, und die Änderung aus genau dieser Fassung
  stammt (dasselbe bekannte ETag; Toni, 2026-11-13). Nie bei einem Vorkommen.
  Ein Editor auf älterem Stand, etwa nachdem ein anderes Gerät den Termin
  inzwischen zur Serie gemacht hat, löscht nichts; dann kommt die Serie wieder
  wie bisher. Mit dem Signal schickt Google `"recurrence": null` und Graph
  ebenso. Beide Werte sind dokumentiert, gemessen ist keiner: Google löscht
  laut seiner Patch-Anleitung ein Feld mit `null`, und Microsoft zeigt
  `"recurrence": null` als Beispiel im PATCH. Graph lässt das Feld weg, wenn
  der Server ohnehin kein Muster hält (ein Vorkommen, oder ein anderes
  Programm hat die Serie schon aufgelöst). Der Graph-Teil ruht vorerst: Der
  Adapter liest nur `/calendarView`, also nur einzelne Vorkommen, nie den
  Serienkopf. Eine Microsoft-365-Serie steht in Aperio deshalb nie als Serie
  da, und `guard_update` setzt das Signal dort nie. Er greift, sobald der
  Adapter Serienköpfe liest (Toni, 2026-11-13). Die geänderten Vorkommen
  gehen mit der Wiederholung, sonst stünden sie als Geister neben dem
  Einzeltermin (Toni, 2026-11-13). Google hält sie als
  eigene Termine; ob es sie mit der Wiederholung entfernt, ist nicht
  gemessen. Der Google-Adapter entfernt sie danach selbst, gefunden über die
  iCalendar-UID der Serie, still und ohne die Speicherung scheitern zu lassen,
  wie beim Kürzen einer Serie. Das geschieht nur, wenn Googles Antwort keine
  Regel mehr trägt: Ein Vorkommen einer Serie zu löschen, die sich weiter
  wiederholt, sagte es endgültig ab. CalDAV (auch iCloud) schreibt den ganzen
  Termin neu und hält die geänderten Vorkommen als eigene Blöcke in derselben
  Datei. Mit dem Signal schreibt es den Einzeltermin ohne sie, ohne das
  Signal bleiben sie wie bisher. EWS vergleicht mit seiner eigenen Kopie und
  braucht das Signal nicht.
- **Die entfernte Zone eines Einzeltermins erreicht Exchange nur bewiesen
  (3d, D1 in DESIGN-event-time-zone.md);** eine Serie, die Serie bleibt,
  braucht den Beweis nicht (99a). Nach derselben Regel setzt `guard_update`
  `clear_zone` und `clear_end_zone` (`event_diff::clears_zones`): Die Kopie,
  aus der die Änderung stammt, trug an diesem Rand eine Zone, die Änderung
  trägt keine, dasselbe bekannte ETag, kein Vorkommen, kein ganztägiger
  Termin (Toni, 2026-12-06). Exchange schreibt das Entfernen der Zone eines
  Einzeltermins nur mit dem Signal; ohne es behält der Rand die Zone des
  Servers, weil eine Zeile von vor dem Neulesen keine Zone trägt und
  Exchange den ChangeKey nicht prüft.
- **Ein Gerätekalender nimmt ohne Beweis keine Zone weg (3e, A1 in
  DESIGN-event-time-zone.md).** Gerätetermine tragen kein ETag, also setzt
  `guard_update` dort nie `clear_zone` oder `keep_fields`. Eine Zone, die
  Aperio nicht kennt, geht als `null` hinaus, und das Gerät lässt seine
  gespeicherte stehen; nur ein neuer Android-Termin ohne Zone bekommt `UTC`
  (Toni, 2026-12-06). Eine Zone, die ein Ändern neu nennt, markiert
  `guard_update` dagegen ohne Beweis (`zone_changed`, `end_zone_changed`,
  `event_diff::changed_zones`, 2f-1): Der Rand nennt eine Zone, die die
  zuletzt gelesene Kopie dort nicht so nannte, als Text verglichen. Ein
  Umschreiben nimmt nichts weg; der Gerätekalender schickt nur diese Ränder
  in der Schreibweise seiner Plattform, jeden anderen wie gelesen.
- **„Nur dieser Termin" bleibt in seiner Serie (79b).** Bisher schnitt jede
  Oberfläche ein geändertes Vorkommen aus seiner Serie heraus: eine `EXDATE`
  auf die Serie und ein eigenständiger Termin daneben. Damit verliert es, was
  es zu einem Vorkommen macht — die Serie kennt es nicht mehr, eine spätere
  Änderung der Serie lässt es stehen, und bei einem Anbieter, der seinen Gästen
  mailt, ist das Herauslösen eine Absage plus eine neue Einladung. Kann der
  Anbieter das geänderte Vorkommen IN der Serie halten, schreiben die
  Oberflächen jetzt genau das: eine echte Ausnahme (`RECURRENCE-ID` bei CalDAV,
  eine Instanz bei Google). Ob er es kann, sagt der Kalender selbst
  (`stores_occurrence_exceptions`); wo er es nicht kann, bleibt es beim
  Herauslösen, und niemand rät. Die Entscheidung trifft EINE Regel in
  `@aperio/shared` (`occurrenceWrite`), die beide Editoren und das Ziehen
  fragen — ein Umfang, der die Serie meint, kommt dort nie an, und ein Zug in
  einen ANDEREN Kalender ist immer ein Herauslösen, weil eine Ausnahme nur in
  der Ressource ihrer eigenen Serie existiert. Die `RECURRENCE-ID` selbst
  schreibt CalDAV in der Form, die der `DTSTART` des Masters hat (RFC 5545
  §3.8.4.4), mit dessen eigener Zonen-Schreibweise — die einzige, die gegen
  eine `VTIMEZONE` in derselben Ressource auflöst — und liest sie zur Probe
  zurück, bevor sie geschrieben wird. Lehnt der Anbieter ab, sagt Aperio es
  (92) und löst nicht heimlich heraus. Seit 3.9b der Zeitzonen-Arbeit gilt
  das auch für die Kopien einer Gruppe, wenn „Nur diesen Termin“ mitgezogen
  wird (`occurrenceCarryFor`, DESIGN-event-time-zone.md).
- **Fremde Einladungen sind schreibgeschützt (77a, 83b, 84a):** Auf einem
  Server mit Terminplanung nimmt der Anbieter von einem Gast nur dessen
  eigene Antwort und dessen eigene Wecker an (RFC 6638 §3.2.2.1); alles
  andere lehnt er mit `allowed-attendee-scheduling-object-change` ab. Solche
  Kalender tragen `invitations_reply_only` (CalDAV setzt es mit der
  Terminplanung; Microsoft Graph nicht, denn Graph übernimmt die Änderung
  eines Gastes). Beide Editoren zeigen so eine Besprechung schreibgeschützt:
  jedes Feld bleibt ein Halt mit derselben Beschriftung wie sonst, nichts ist
  `disabled` (das nähme den Wert aus der Leserreihenfolge), und die
  Wiederholung steht als Satz da, weil es keine Bedienelemente zu lesen gibt.
  Erlaubt bleiben Antworten, eigene Erinnerungen, Klang, Farbe (wo Aperio sie
  hält), Beitreten, Verfügbarkeit prüfen und Löschen.
- **Kalender, die Aperio nicht beschreiben kann (`read_only`, Toni
  2026-11-23 und 2026-11-29):** Ein iCal-Abo oder eine Freigabe nur zum Lesen
  öffnet ihre Termine wie 77a zum Ansehen (`viewOnly`, mit 77a zusammen
  `asReceived`), auf beiden Plattformen. Ein Vorkommen öffnet die Serie mit
  `shownOccurrence`, auch aus einer Erinnerung (`eventTapParams`) und aus der
  Gruppe. Speichern schreibt nichts zum Anbieter, nur Aperios eigene
  Erinnerungen und die Farbe, und prüft deshalb keinen Inhalt (ein leerer
  Titel einer Frei/Belegt-Freigabe hält es nicht auf). Die Farbe geht nur bei
  einer Änderung und unter der Id der Zeile selbst: Farben werden nach
  genauer Id gefunden, ein einzeln geändertes Vorkommen trägt seine eigene.
  Die Erinnerungen des Kalenders stehen nur lesbar da (`reminderPhrase`),
  weil eine Änderung dort nie gespeichert würde; was dort neu entsteht, ist
  Aperios eigenes und darf auch „nach Beginn“ und „vor dem Ende“ sein.
  Antworten, „Teilnehmer benachrichtigen“, der Weg der Einladungen, Löschen
  und die Umfangswahl fehlen, im Editor wie im Kontextmenü des Termins
  (dort auch Verschieben). In den Ansichten sagen die Entf-Taste, Strg+D und
  das Ziehen (auch auf einen anderen Kalender in der Seitenleiste), dass sich
  der Kalender nicht bearbeiten lässt, und schreiben nichts; ebenso ein
  Termin, der in der Seitenleiste auf einem solchen Kalender abgelegt wird.
  „Verschieben oder kopieren“ bietet nur Kopieren an, in einen Kalender, den
  Aperio beschreiben kann; der erste davon ist vorgewählt, und gibt es
  keinen, sagt der Dialog das. Am Handy bietet
  die Zeile „Kopieren nach …“ mit derselben Maske. Lehnt ein Anbieter eine
  Änderung doch ab (`unsupported`), sagt Aperio das in Worten und mit der
  Erklärung des Anbieters, wie bei `forbidden` (2026-11-30). Am Handy bietet ein Kalender des Telefons selbst
  keine Erinnerungen und keinen Klang an: Aperio erinnert an Gerätekalender
  nicht, das stellt man in der Kalender-App des Telefons ein.
  - Das Schreiben ersetzt im Text des Servers nur die VALARMs
    (`adapter-caldav::write_attendee_copy`): Zone, `SEQUENCE`, `STATUS`, die
    Personen, Apples eigene Eigenschaften und jede Zeile, die Aperio nicht
    kennt, gehen Byte für Byte zurück. Ein Wecker, den der Nutzer behält,
    behält seinen eigenen Text samt Apple-Marke; einen, den Aperio nie
    angezeigt hat, löscht eine Aperio-Bearbeitung nie.
  - Jedes andere geänderte Feld wird vor dem PUT abgelehnt
    (`cal_core::invitation::reply_only_change`). Weicht es dagegen von einer
    Fassung ab, die dieses Gerät nie gesehen hat, ist das die Änderung des
    Organisators: ein Konflikt, keine Ablehnung — sonst bekäme der Nutzer
    gesagt, er habe etwas getan, was er nicht getan hat.
  - Löschen bleibt möglich, und der Dialog sagt vorher „Der Organisator
    bekommt eine Absage“ (83b, noch nicht gemessen). „Diesen und alle
    folgenden“ wird nicht angeboten: Das schriebe die Regel um, die nur der
    Organisator ändern darf.
  - Eine Ablehnung ist eine Tatsache des Fehlers (`cal_core::WriteRefusal`:
    `reply-only-invitation`, `server-refused`, `identity-unknown`,
    `occurrence-not-writable`, `unsafe-to-write`, `access-not-granted`,
    `day-zone-unreadable`, `copy-unreadable`, `exceptions-would-be-lost`,
    `deletions-not-kept`, `provider-busy`, `uid-taken`,
    `series-zone-not-storable`, `section-full`, `series-not-storable`,
    `rule-not-storable`; bis Stufe 2-3d reiste sie als Marke vor dem Text,
    seitdem als Feld `refusal` des Fehlerobjekts), und beide Oberflächen
    sagen daraus einen Satz in der Sprache des Nutzers (`shared/eventWriteError.ts`, am Handy bei jedem
    Schreiben über `writeErrorMessage`). `access-not-granted` kommt vom
    Gerätekonto ohne vollen Zugriff (`cal_core::Error::AccessNotGranted`) und
    reist als `forbidden`. Eine Ablehnung heißt auch: Es wurde sicher
    nichts geschrieben (`writeNeverLanded`); beim Ändern eines Termins melden
    alle Adapter eine Ablehnung des Servers so (147), beim Anlegen Exchange,
    Google und Microsoft 365. `deletions-not-kept` heißt: geschrieben und wieder entfernt — es
    steht nichts, der Anbieter hat die Serie gelöscht wie jede andere (bei
    Exchange liegt sie in den gelöschten Elementen), und mit `invited` im
    Detail können Eingeladene von ihr gehört und ihre Absage bekommen haben
    (202-213); bei Google mit Benachrichtigen auch je abgesagtem Termin eine
    Absage (204, 267). `CACHE_GENERATION` 4,
    damit eine gespeicherte Kalenderliste ohne das Merkmal
    `invitations_reply_only` neu gelesen wird.
  - Das Gegenteil einer Ablehnung ist ein Rest (`cal_core::WriteLeftover`:
    `created-may-stand:`, `partly-saved:`, `meeting-may-stand:`): Es wurde etwas
    geschrieben, das sich nicht zurücknehmen ließ, und steht möglicherweise. Er
    reist immer als
    `network`, nie als ablehnender Code, und `writeNeverLanded` ist für ihn
    falsch, welcher Code ihn auch trägt: Ein Teilen nähme sonst seinen neuen
    Teil zurück, der steht. Die Oberflächen sagen ihn mit einem Hinweis, der
    sich nur schließen lässt (210). Steht die neue Serie dagegen richtig da
    und sind ihre Eingeladenen benachrichtigt, nur der letzte Blick auf sie
    blieb ohne Antwort, ist sie kein Rest, sondern ein Erfolg (Toni,
    2026-12-22): Zurückgenommen bekämen alle eine Absage für einen Blick, der
    fehlte. Das Ereignis trägt den Grund (`Event::last_look_error`), Teilen
    und Anlegen gehen weiter, und der Hinweis bittet, kurz nachzusehen; ein
    Warten, das der Anbieter dabei nannte, gilt für das Konto. Das gilt nur
    mit Eingeladenen; ohne sie wird zurückgenommen. Google lädt schon mit dem
    Anlegen ein, dort zählt die eine Prüfung nach den Absagen als letzter
    Blick, weil jede Absage einzeln bewiesen ist (`PROVES_EACH_DELETION`).
    Eine Serie, die weg ist oder deren gelöschter Termin noch steht, wird
    zurückgenommen wie bisher, auch wenn das schon die erste Seite des
    letzten Blicks zeigt und erst die nächste ohne Antwort bleibt. Was ein
    Schreiben in Schritten darf —
    15 s + 15 s, je geändertem Termin eine Sekunde mehr, höchstens 30,
    `may_send`, „ab heute“ — steht einmal in
    `cal_core::step_write` (213, 263). Ob ein Kalender eine neue Serie so
    schreibt, sagt sein Manifest (`recurrence.deletions_in_steps`); es wird
    beim Lesen der Kalenderliste gestempelt und braucht keinen neuen
    `CACHE_GENERATION`. Eine fremde Einladung aus einer Datei, die der
    Kalender als ihre behält, geht mit ihren Löschungen hinein: bei Exchange
    als Anfrage (danach Antwort, Ordner, Zurücklesen; scheitert davon etwas,
    steht sie zum Teil, 277 — außer ein Verschieben, dessen Aufräumen gelang:
    Dann steht nichts, eine Ablehnung oder, bei ausgelastetem Exchange,
    ausgelastet, und die Liste bietet sie wieder an, `EwsError::TakenBack`,
    Prüfrunde 19), bei Google in einem Import. Kein Schritt
    entfernt Termine einzeln, darum zeigt keine Oberfläche für sie den
    Wartedialog (`createRunsInSteps`, Prüfrunde 21 von #128) — außer die
    Oberfläche kannte die Adresse des Kontos nicht: Dann kann es dessen eigene
    sein, die der Adapter in Schritten schreibt (Prüfrunde 22).
  - **Ein ausgelasteter Anbieter (270-278, PR 7).** Weist ein Anbieter eine
    Anfrage ab, weil in kurzer Zeit zu viele kamen (429, Googles
    `rateLimitExceeded`, Exchanges `ErrorServerBusy`, ein 503 mit
    `Retry-After` bei einer Anfrage, die nichts schreibt), ist das die Ablehnung
    `provider-busy` mit einem Wort aus `cal_core::BusyDetail` (`busy`), als
    `forbidden` (`Error::provider_busy`, 270). Es wurde nichts getan:
    `never_landed` gilt, ein Teilen nimmt seinen neuen Teil zurück. Ein
    Schreiben, dessen Antwort verloren ging und das noch einmal gesendet
    wurde, ist nie ausgelastet, sondern unsicher (CalDAVs
    `WriteAnswer::settled`); ein Kontingent, das für Stunden aufgebraucht
    ist, ist keine Auslastung (275), außer der Anbieter nennt, wann es wieder
    gefüllt ist: Dann wartet das Konto bis dahin (E5, `quota-used-up`). Die Sätze sagen „Der Anbieter ist
    gerade ausgelastet. Versuche es später noch einmal.“, beim Schreiben mit
    „Es wurde nichts geändert“, beim Lesen nie, und nie, wie lange (272,
    278). Seit Stufe 1b-1a der ausstehenden Änderungen (2026-12-19) reist
    eine Wartezeit, die der Anbieter nennt, im Fehler mit: Google,
    Microsoft Graph, Exchange und Webex (`Retry-After` als Sekunden oder
    HTTP-Datum, Exchanges `BackOffMilliseconds`), seit Stufe 1b-2 auch
    CalDAV (`Retry-After` bei 429 und bei der 503 eines Lesens), Vikunja
    (bei 429 die spätere von `Retry-After` und `x-ratelimit-reset`) und
    Todoist (bei 429 die längere von `Retry-After` und
    `error_extra.retry_after`) und die iCal-Abos (`Retry-After` bei 429
    und bei einer 503, G6). Seit Stufe 2-2c (2026-12-19) ist sie eine
    Tatsache des Fehlers (`WriteError::wait_ms`, ganze Sekunden,
    aufgerundet), wie die Ablehnung selbst, das Auslastungswort mit seiner
    Reichweite (`BusyReach`: das ganze Konto, bei CalDAV und Googles APIs
    nur die Datenart des Aufrufs, G7) und Grund und Eingeladene eines
    Schrittlaufs; der Kern liest sie dort (`Error::provider_wait`,
    `is_provider_busy`, `refusal`), nie am Text. Den Text fürs Protokoll
    schreibt allein der Kern daraus (`WriteError::text`): die Zeit als
    letztes Wort `wait=<Sekunden>` hinter `provider-busy:`,
    `deletions-not-kept:` und `created-may-stand:`, nie als Wartezeit eines
    `partly-saved:` (eine ausgelastete Ursache verliert ihre; eine Ursache
    aus einem Schrittlauf behält ihre eigene in ihren Worten). Ein
    Schrittlauf behält neben seiner Zeit auch das „ausgelastet“, das sie
    nannte (`WriteError::wait_busy`, seit 1b-1b-3b), damit das Tor so weit
    hält, wie es reichte; der Text nennt es nicht. Seit Stufe
    2-2d sind auch „zum Teil gespeichert“ (Schritt und Ursache) und „nie
    losgeschickt“ (`ErrorClass::Unreached`) Daten. Seit Stufe 2-3d liest
    keine Oberfläche mehr Marken aus Text, seit Stufe 2-3f auch keine
    Einzelheit mehr (ein zu großer Import, verlorene Ausnahmen einer Serie
    und eine Zone sind Felder des Fehlers): Ein Fehler des Kerns reist über
    beide Geräte als sein Objekt (`WriteError` als JSON in der Meldung,
    `Error::shell_message`), und beide Oberflächen fragen den Kern, was es
    sagt (`cal_core::shell_error`, am Desktop über WASM, am Handy über
    UniFFI). Ein Wächtertest
    (`crates/host-plugins/tests/no_marker_text.rs`) schlägt an, wo eine
    Zeichenkette im Produktionscode außerhalb des Kerns (auch in
    Attributen wie `#[error("…")]`) mit einer Marke beginnt oder eine
    Wartezeit nennt; aus Stücken zusammengesetzten Text sieht er nicht.
    Sein Gegenstück für TypeScript (`src/state/noMarkerText.test.ts`) prüft
    jede Zeichenkette, jedes Stück einer Vorlage und jeden JSX-Text in
    `shared/`, `src/` und `mobile/src`, Tests eingeschlossen: am Anfang,
    hinter Expos Satz und hinter einem Code. Ein gespeicherter Abruffehler
    behält die Wartezeit nicht (`Error::text_without_wait`, Stufe 2-3g):
    Eine andere Zeit macht ihn nicht neu, und ihre Sekunden (etwa
    `wait=401`) gelten nie als Anmeldefehler (`is_auth_shaped`). Die Sätze
    nennen die Zeit weiter nicht (E4: sie gehört in die Liste „Ausstehende
    Änderungen“). Die Schrittläufe beim Anlegen einer Serie (Google,
    Exchange) merken sich von den genannten Zeiten die, die am spätesten
    endet: Googles Nachlesen wartet eine kurze ab und liest eine lange
    nicht durch, und was davon übrig ist, reist mit dem Ergebnis, beim
    Zurücknehmen wie nach einer verlorenen Antwort aufs Anlegen; das
    Zurücknehmen sitzt eine kurze, die samt der langsamsten Anfrage bis
    dahin, mindestens aber der Zeit, die seine erste Anfrage immer bekommt
    (226), in seine Zeit passt, vor dieser Anfrage aus (G4,
    `cal_core::take_back_wait`). Ein Teil,
    den eine Kopie beim Verschieben ohne sich anlegt, nennt seine Ursache
    ohne Zeit: die Kopie steht (`LeftOut::new`). Bis dahin fragt Aperio
    das Konto nicht von sich aus (1b-1b), über ein Tor: seine Regeln im
    Kern (`cal_core::account_gate`), seine Einträge in der Tabelle
    `account_gates`, je Konto eine Zeile fürs ganze Konto und eine je
    Datenart, nur auf dem Gerät (nie abgeglichen, mit dem Konto gelöscht);
    eine genannte Zeit gilt höchstens eine Stunde (G12), die eines
    aufgebrauchten Kontingents höchstens 31 Tage (E5). Jeder Aufruf eines
    Adapters eines Kontos an der Registry setzt es oder hebt es auf, an
    beiden Geräten (`host_core::gate_observer`); aufheben nur Aufrufe, die
    immer beim Anbieter fragen (Termine, Aufgaben und Änderungen lesen,
    Besprechungen auflisten, schreiben), nicht die Listen, die Plugins
    einige Minuten halten. Solange es eine Datenart hält, fragen der
    Abgleich und das Nachladen der Ansichten sie nicht, auch keinen nie
    geladenen Bereich (G1, 1b-1b-4, `CacheStore::held`). Die Erinnerungen
    kommen dann aus dem Zwischenspeicher, ebenso nach einem gescheiterten
    Lesen (1b-1b-5a-2, §14.1). Wer du bei einem Konto bist, deine eigene
    Person in seinen Aufgabenlisten und deine Adresse, merkt sich Aperio
    auf dem Gerät und antwortet damit, solange das Tor hält oder ein
    Nachschlagen scheitert; wo nichts gemerkt ist, wartet eine Ansicht,
    und nur was du öffnest oder drückst fragt: der Aufgaben-Editor, das
    Abhaken oder Setzen des Status einer Aufgabe, wo auch immer, bei
    eingeschalteter Selbstzuweisung (nicht „Alle erledigt“ im Tagesstart
    und nicht das Zurücklegen in den Backlog, die nicht zuweisen; am Handy
    auch eine Unteraufgabe, die den Status ihrer Eltern ändert) und die
    Vorschläge für Antwortadressen. Ein bearbeitetes oder umbenanntes
    Konto gilt als nie gefragt
    (1b-1b-5a-1, `cache::own_person`, `own_address`, `Lookup`).
    Die Abschnitte einer Liste liest der Desktop dann aus dem
    Zwischenspeicher statt beim Anbieter; eine Liste, deren Abschnitte er
    nie las, sagt, was das Tor behielt, und das Lesen nach dem Schreiben
    eines Abschnitts beim Anbieter fragt trotzdem (1b-1b-5b,
    `swr::sections_unless_held`). Dafür behält der Zwischenspeicher, was
    der Desktop sonst beim Anbieter liest, und einen neu angelegten,
    umbenannten oder gelöschten Abschnitt an beiden Geräten
    (`CacheStore::write_through_section`).
    Ein Abgleich von Hand, „Kontakte jetzt abgleichen“ für die Kontakte und
    eine Kontoänderung für ihr Konto fragen trotzdem (G5, G13, `Forcing`),
    eine erteilte Kalenderberechtigung am Handy nur für die Gerätekonten
    (1b-1b-5c, `refreshDeviceAccountCaches`; das Beitreten zu einem
    Datensatz erzwingt keines), und was du selbst öffnest, auch (G14); die
    Vorschläge für Antwortadressen nehmen bei einem wartenden Konto die
    gemerkte Adresse und fragen es nur ohne eine. Eine Runde,
    die das Tor zurückhielt, zählt wie eine, die auf Auslastung traf, mit
    dem Wort, das das Tor behielt (G15, `CacheStore::held_round`), auch auf
    einem Behälter, den eine mitten im Durchlauf genannte Zeit zurückhielt:
    Die Zeile sagt es ab der zweiten automatischen Runde. Was diese Zeit
    sonst erreicht, spart der Durchlauf dann, nur nicht, was er von Hand
    liest (G5). Ein Durchlauf, der jedes Konto zurückhielt, endet wie einer,
    den der Anbieter abwies, nie als „aktualisiert“; einer, der nichts
    fragte und nichts zurückhielt, ist nicht „nichts konnte aktualisiert
    werden“. Ist die Zeit um, fragt das
    nächste Lesen, auch wenn sein Behälter seit einer Auslastung angehalten
    war: Wo der Anbieter eine Zeit nannte, entscheidet das Tor statt der
    Pause aus 271, bis eine Antwort ohne Zeit einen abgelaufenen Eintrag
    fallen lässt (`AccountGates::unnamed`). Eine Auslastung mit genannter
    Zeit und eine zurückgehaltene Runde halten nach 271 nichts an: Ist der
    Eintrag weg, abgelaufen und geräumt oder von einem Erfolg aufgehoben,
    fragt das nächste Lesen jedes solchen Behälters
    (`CacheStore::busy_paused`). Einen Behälter, den 271 schon vor der Zeit
    anhielt, lässt eine zurückgehaltene Runde der Pause: Sie gilt wieder,
    sobald das Tor loslässt. Dass das Tor einen Behälter regelt, steht nur
    im Speicher (`gate_marks`): Nach einem Neustart hält 271 ihn wieder an,
    bis der Abgleich ihn liest.
  - Das Aktualisieren zählt Auslastung wie andere Fehler, nur anders
    (271): Die Hintergrund-Aktualisierung eines Lesevorgangs zählt sie
    nicht und hält die weiteren Lesevorgänge des Behälters an, bis ein
    eigenes Schreiben die Generation weiterzählt (`busy_paused`); ein nie
    geladener Bereich, auch ein ganzer Behälter ohne Stand (eine Liste, deren
    erstes Lesen schon auf Auslastung traf), wird je Pause einmal gefragt
    (`ReadRefresh::Uncovered`, `CacheStore::ask_uncovered`), nur nicht,
    solange eine genannte Zeit hält (oben). Weil ein gescheitertes Fragen kein
    Fenster schreibt, fragte sonst jedes Lesen erneut, auch nach einem
    eigenen Schreiben, das das Fenster leert. Automatische Runden zählen, aber weniger als eine Minute auseinander nur
    einmal (`ROUND_SPAN`); eine Runde, die jemand startet, zeigt ihr
    Ergebnis sofort, und eine Kontoänderung erzwingt nur dieses Konto
    (`Forcing`). Ein Durchlauf fragt eine Familie, die ausgelastet war,
    nicht weiter; eine Antwort fürs ganze Konto spart auch seine anderen
    Familien samt ihren Listen. Die Zeile sagt „Der Anbieter ist ausgelastet.“, mit Rang
    zwischen „anderes“ und „Anmeldung“ (`RefreshCause::Busy`).
  - Schritte, die zu lange dauerten, und Schritte, die der Anbieter immer
    wieder warten ließ, sagen verschiedene Gründe: `time` und `busy`
    (`out_of_time_reason`, 276). Wer warten ließ, war ausgelastet, nicht zu
    langsam.
  - Speichert ein Adapter in mehreren Anfragen und scheitert eine spätere,
    nachdem eine frühere angekommen ist, liest der Kern den Fehler über
    `Error::after_landed` (277): Die Änderung steht zum Teil
    (`partly-saved:`), bei Auslastung ohne, bei jeder anderen Ursache mit
    dieser Ursache hinter dem Schritt (seit 2026-12-16, „Jeder spätere
    Fehler zählt als zum Teil gespeichert“ unten) — nie eine Ablehnung, die
    „Es wurde nichts geändert“ sagte. Die
    Oberflächen tun dasselbe für Speichern in mehreren Aufrufen
    (`afterLanded`, `writeAfterLanded`, `writeAll`); seit Stufe 2-3d fragen
    sie dafür den Kern (`cal_core::shell_error::after_landed`), an denselben
    Zeilen von `writeOutcome.json` festgemacht. Mehrere Schreibvorgänge einer Aktion
    (Sammelknöpfe, Kaskaden) lesen ihren ersten Fehler so, sobald einer
    angekommen ist oder angekommen sein kann (`failureOfWrites`), wie die
    Gänge im Kern eine Antwort behalten, die angekommen sein kann. Ein
    Editor, dessen Speichern zum Teil
    steht, zeigt den Satz in einem Hinweis, der sich nur schließen lässt
    (`CloseOnlyNotice`; am Handy seit 2026-12-01 ein Pop-up des Systems mit
    dem Titel des Bildschirms und „Schließen“, erst mit der App im
    Vordergrund und entsperrt), und lädt neu; scheitern
    Entwürfe von
    Unteraufgaben, bearbeitet der Editor die angelegte Aufgabe weiter, und
    Speichern schreibt ihre Felder und legt die übrigen Entwürfe an (Toni,
    2026-10-24). Ein Verschieben, dessen
    Original stehen blieb, steht und nennt die Liste oder den Kalender des
    Originals (`original_left_in`). Bei einem Termin löscht Aperio es selbst,
    sobald das möglich ist, und sagt das (Stufe 8-1 der ausstehenden
    Änderungen); bei einer Aufgabe nennt es das Original nur, wenn der
    Anbieter ausgelastet war.
    Scheitert das Löschen des Originals einer Aufgabe aus einem anderen
    Grund, steht das Verschieben ebenso, ohne Satz; die Liste des Originals
    wird neu gelesen, statt seine Zeile zu entfernen, denn es kann noch
    stehen, und ein lokales Original gilt für die anderen Geräte nicht als
    gelöscht (`host_core::task_write`, Stufe 2-1).
    Das Lesen nach einem Abschnitt, der angelegt, umbenannt oder gelöscht
    wurde, ist ein Lesen: Scheitert es, zeigt die Auswahl, was geschrieben
    wurde — bei einer Liste, deren Abschnitte nie gelesen wurden, neben dem
    Lesestand (`sectionsWritten`), damit die Ansichten sie weiter als
    ungelesen fragen —, und am Desktop sagt die Abschnittsauswahl, warum die
    übrigen fehlen (`sectionsReadFailure`). Am Handy legt der Speicher das
    Geschriebene über die Zeilen, die der Host bis zur Aktualisierung noch
    liefert; deren Push `sections` liest die gehaltenen Listen neu. Die Farbe
    eines Abschnitts ist ein eigener, lokaler Schritt nach ihm
    (`sectionColorAfterLanded`).
  - Jede Oberfläche liest Fehler nur über die geteilten Helfer (273):
    `writeErrorMessage` und `eventWriteErrorMessage` beim Schreiben,
    `readErrorMessage` und `readFailureSentence` beim Lesen,
    `writeFailureSentence` für ein Schreiben im Rahmen des Aufrufers (das
    Rückgängig im Hinweis, Meetings über `meetingFailureSentence`, das
    Verschicken einer Einladung), `errorMessage`, wo ein Fehler allein steht
    (Tagesmarken, Tagesprotokoll, Antwortadresse eines Kalenders, am Handy
    auch Einstellungen und Protokoll). Farben und Signaturen sind
    Schreibvorgänge und nehmen auf beiden Geräten `writeErrorMessage`. Am
    Handy reicht `hostCoded` jeden
    Fehler des Rust-Hosts mit dem Code des Desktops weiter, einen Fehler des
    Kerns seit 2-3a ganz, seit 2-3d als sein Objekt wie am Desktop
    (`StoreError::Core`); auf iOS kommt in Expo nur die Meldung in
    JavaScript an, und der Kern liest die Art eines Fehlers des Kerns aus
    dem Objekt darin. Die eigenen Codes des Hosts fehlen dort weiter (TODO).

**Free/Busy-Abfrage (implementiert).** Im Termin-Dialog prüft „Verfügbarkeit
prüfen" — sichtbar bei scheduling-fähigem Kalender und vorhandenen
Teilnehmern, auch bei einer Besprechung, die jemand anderes organisiert; der
Benachrichtigen-Schalter verlangt zusätzlich, dass das Konto organisiert
(70a) — die Belegung aller
Teilnehmer im aktuell eingegebenen Zeitfenster. Pro Teilnehmer wird frei/belegt
angezeigt plus eine Zusammenfassung; das Ergebnis wird über die Live-Region
angekündigt. Best-Effort: Ein Anbieter, der nicht antworten darf (fehlende
Berechtigung, kein Outbox), liefert leere Slots ⇒ „frei/unbekannt" statt Fehler;
ein ausgelasteter Anbieter wird gesagt, nie als „alle frei“ gelesen (270).
Die Abfrage läuft über `CalendarFeature::get_free_busy(emails, range)` und den
Host-Befehl `query_free_busy`.

| Anbieter | Mechanismus |
|---|---|
| **Exchange / EWS** | SOAP `GetUserAvailability` (`RequestedView=Detailed`, ein `MailboxData` je Adresse; Antworten in Anfrage-Reihenfolge) |
| **iCloud / CalDAV** | RFC 6638: iTIP `VFREEBUSY` (`METHOD:REQUEST`) per POST an die `schedule-outbox-URL`; Belegung aus dem `schedule-response` je Empfänger |
| **Google** | `POST /freeBusy` (`items[].id`); Belegung aus `calendars[email].busy[]` |
| **Microsoft Graph** | `POST /me/calendar/getSchedule` (`scheduleItems`, Status ≠ `free`) |

**RSVP (implementiert).** Beim Öffnen eines bestehenden Meetings zeigt der
Termin-Dialog eine RSVP-Leiste, sobald der Termin Antwortdaten trägt
(externe Anbieter): Ist der verbundene Account ein **Teilnehmer** (nicht der
Organisator), erscheinen **Zusagen / Vorläufig / Absagen** mit der aktuellen
Antwort hervorgehoben; ist er der **Organisator**, erscheinen schreibgeschützte
Status-Chips je Teilnehmer. Das Modell trägt `Event.organizer` +
`attendee_responses[{email,name,status}]` (read-only, `AttendeeStatus` =
NeedsAction/Accepted/Declined/Tentative), beim Lesen aus jedem Anbieter
befüllt. „Wer bin ich" liefert `CalendarFeature::current_user_email()`
(CalDAV: `calendar-user-address`; Graph: `/me`; Google: primärer Kalender =
E-Mail; EWS: Login). Antworten läuft über
`CalendarFeature::respond_to_event(event, status, send_response)` + den
Host-Befehl `respond_to_event` (`host_core::event_save::answer_event`). Geht sie
nicht sofort hinaus, wartet sie wie eine Änderung am Termin, als eigener Eintrag
(DESIGN-write-operations.md, Stufe 6-5c).

**Die Antwort folgt dem Umfang, mit dem der Termin geöffnet wurde**
(2026-11-30, nachdem „Nur diesen Termin“ abgesagt die ganze Exchange-Serie
abgesagt hatte): Geöffnet als „Nur diesen Termin“ (oder ein Vorkommen ohne
Umfang) schickt die Oberfläche `{Serie}::rid::{Termin}` (`answerTargetId`), der
Host (`host_core::rsvp::respond`) ruft dann
`respond_to_occurrence(series, occurrence, status, send_response)`. Kann ein
Anbieter dem einen Termin nicht antworten, lehnt er ab, und die Oberfläche sagt
das in Worten; nie geht die Antwort stattdessen an die Serie. Geöffnet als
„Ganze Serie“ antwortet die Serie. „Diesen und alle folgenden“ zeigt statt der
Knöpfe einen Hinweis: Kein Anbieter antwortet einer Reihe ab einem Datum.
Exchange sucht das Vorkommen wie beim Löschen über `OccurrenceItemId` (Position
aus der Regel, gegen den Server geprüft) und antwortet dessen eigener Kennung;
Google patcht die Instanz (`instances?originalStart=`); CalDAV setzt `PARTSTAT`
nur im eigenen Block des Vorkommens (ohne eigenen Block: abgelehnt, siehe
TODO); Microsoft 365 liest ohnehin nur Einzelvorkommen.

| Anbieter | Antwort-Mechanismus |
|---|---|
| **Exchange / EWS** | `AcceptItem` / `DeclineItem` / `TentativelyAcceptItem` (CreateItem, `SendAndSaveCopy` vs. `SaveOnly`) |
| **iCloud / CalDAV** | `ATTENDEE;PARTSTAT` im `.ics` per PUT setzen; RFC-6638-Server senden den iTIP-`REPLY` automatisch (`Schedule-Reply: F` unterdrückt) |
| **Google** | Self-`responseStatus` im `attendees[]` patchen, `sendUpdates=all/none` |
| **Microsoft Graph** | `POST /me/events/{id}/accept\|decline\|tentativelyAccept` (`sendResponse`) |

### 7.4 Schnellerstellungs-Dialog

Ein barrierefreier Quick-Add-Dialog (aufrufbar per `N` von jeder Ansicht aus) ermöglicht die schnelle Terminerstellung mit minimalem Formular (Titel, Datum/Zeit, Kalender). Erweitertes Formular per "Weitere Details"-Button.

### 7.5 Termine zwischen Kalendern verschieben oder kopieren

Termine können jederzeit in einen anderen Kalender – auch kalender- und kontoübergreifend – verschoben oder kopiert werden.

**Verschieben vs. Kopieren:**
- **Verschieben:** Termin wird im Ziel-Kalender erstellt und im Quell-Kalender gelöscht. Endergebnis: ein Termin im Ziel-Kalender.
- **Kopieren:** Termin wird im Ziel-Kalender erstellt; das Original bleibt im Quell-Kalender erhalten. Endergebnis: zwei unabhängige Termine.

#### Bedienung

| Methode | Beschreibung |
|---|---|
| **Terminformular** | Kalender-Dropdown im Bearbeitungsdialog ändern (verschiebt) |
| **Kontextmenü** | Rechtsklick / Kontextmenü-Taste → "In Kalender verschieben" oder "In Kalender kopieren" → Untermenü mit allen verfügbaren Kalendern |
| **Tastatur** | Im Termin-Fokus: `Shift+M` öffnet Kalender-Auswahl-Dialog mit Verschieben/Kopieren-Wahl; `Ctrl+D` dupliziert in denselben Kalender (Schnellkopie) |
| **Drag & Drop** | Termin-Chip auf einen Kalender in der Sidebar ziehen (verschiebt in diesen Kalender) oder auf einen anderen Tag in der Wochen-/Monatsansicht (verschiebt den Tag; Uhrzeit + Dauer bleiben). Serientermine fragen nach dem Umfang („Nur diesen Termin" / „Ganze Serie"). Reine Maus-Affordanz — Tastatur-/Screenreader-Weg bleiben Dialog + `Shift+M` |

#### Technischer Ablauf

Das Verschieben zwischen Kalendern – besonders über Kontogrenzen hinweg (z.B. von Google nach Outlook) – ist technisch kein einfaches "Umbenennen", sondern ein zweistufiger Vorgang:

```
Verschieben:
1. Neuen Termin im Ziel-Kalender anlegen (CREATE)
2. Alten Termin im Quell-Kalender löschen (DELETE)

Kopieren:
1. Neuen Termin im Ziel-Kalender anlegen (CREATE)
   – das Original bleibt unangetastet
```

Geht schon das Anlegen gerade nicht hinaus, warten beide Schritte als ein Eintrag und gehen später weiter (`DESIGN-write-operations.md`, 8-14). Steht der neue Termin schon und nur das Löschen des Originals nicht, wartet das allein (8-1).

#### Sonderfälle

| Fall | Verhalten |
|---|---|
| **Innerhalb desselben Kontos (Verschieben)** | Anlegen am Ziel, dann Löschen am Ursprung, wie zwischen Konten; eine Serie mit Löschungen schreibt Google dabei in Schritten (202). Googles eigenes `events.move` würde die Löschungen mitnehmen, ist aber nicht gebaut (TODO). |
| **Zwischen verschiedenen Konten (Verschieben)** | Zweistufig: CREATE + DELETE (siehe oben) |
| **Kopieren** | Immer CREATE im Ziel; keine native API-Optimierung |
| **Wiederkehrende Terminserie** | Nutzer wird gefragt: "Nur diesen Termin" oder "Gesamte Serie" (gilt für Verschieben und Kopieren) |
| **Gelöschte und geänderte Termine der Serie** | Die ganze Serie wird im Ziel als neue Serie geschrieben und bekommt nur ihre echten Löschungen mit (Entscheidungen 224, 259; `newSeriesRecurrence`, dieselbe Regel wie beim Teilen). Einzeln geänderte Termine gehen mit, wo der Adapter sie beim Anlegen einer Serie mitschreibt (Manifest `recurrence.takes_changed_occurrences`, heute CalDAV samt iCloud, Exchange und Google): alle oder die Serie gar nicht (`NewEvent::changed_occurrences`; ihre Farbe behalten sie, wo der Kalender Farben speichert). CalDAV schreibt sie in demselben Schreiben, Exchange und Google einzeln in denselben Schritten wie die Löschungen; dort bleiben die zurück, die vor heute vorbei waren, und die, für die die neue Serie keinen Termin hat, und werden mitgezählt. Lässt Exchange einen nicht zu, weil er auf oder über einem Nachbarn stünde, wird er ein eigener Termin. Der Host lehnt sie an jedem anderen Ziel ab, statt sie wegzulassen (`guard_changed_occurrences`). Sonst erscheint ein einzeln geänderter Termin zu seiner üblichen Zeit wieder, nach Rückfrage (nächste Zeile); so auch, wenn der Editor im selben Schritt Beginn, Ende, Ganztägig oder Zone der Serie ändert oder sie beim Anbieter seit dem Öffnen verschoben wurde. Gilt auch für den Kalenderwechsel im Editor. Kopieren behält die Zone der Quelle (262) |
| **Was der neue Termin nicht mitbekommt** | Aperio fragt vorher, einmal und mit allen Gründen zusammen („Trotzdem verschieben?“, Toni, 2026-12-22): einzeln geänderte Termine der Serie, die das Ziel nicht mitnimmt, mit ihrer Zahl, und getrennt davon die, für die die neue Serie keinen Termin mehr hat (gezählt nach der Regel, die geschrieben wird; zieht der Editor die ganze Serie auf einen anderen Beginn oder eine andere Uhr um, nach der, auf der sie noch steht); ein abgesagter Termin oder eine abgesagte Serie, die im Ziel wie eine gültige steht; die eigene Besprechung, deren Kalender den Gästen beim Löschen selbst absagt, ohne dass das Ziel jemanden neu einlädt. Gilt für Dialog, Ziehen, `Strg+D` und den Kalenderwechsel im Editor (`prepareAnew`, `prepareSavedMove`, `shared/writtenAnew.ts`). Vor dem Verschieben kommt die Serie immer vom Anbieter, denn ihr Original wird danach gelöscht; Kopie und Duplikat nehmen den Zwischenspeicher, wo er die ganze Serie kennt (`host_core::series_read::whole_series`). Dauert das Lesen länger als einen Moment, steht ein „Bitte warten“-Dialog davor, damit nichts anderes aufgeht, auf dem die Frage landen würde (`ReadWait`). Scheitert das Lesen, wird nichts geschrieben, und nach einem Ziehen oder `Strg+D` steht der Grund in demselben Dialog, wenn er schon offen war. Geschrieben wird genau das, wonach gefragt wurde, ohne neues Lesen; hat sich im Editor inzwischen etwas geändert, wovon die Frage abhängt, liest und fragt Aperio noch einmal. Verschiebt das Konto den Termin selbst (`moves_events`, heute nur mit Einladung per Datei), geht nichts verloren und niemand wird gefragt |
| **Duplizieren (Strg+D, am Handy als Aktion des Termins)** | Auf einem Termin einer Serie die ganze Serie ab ihrem Beginn, im selben Kalender (260), wie Kopieren; ein Scheitern wird angesagt (261) |
| **Termin mit Teilnehmern** | Das Ziel lädt niemanden ein: Verschieben, Kopieren und Duplizieren schreiben still. Sagt der alte Kalender den Gästen beim Löschen selbst ab, fragt Aperio vorher (oben); eine fremde Einladung hat ihre eigene Frage („Einladung verschieben?“) |
| **Termin mit Videokonferenz-Link** | Hinweis-Dialog: Bestehender Link bleibt erhalten, ist aber ggf. an das alte Konto gebunden |

#### Barrierefreiheit

- Kontextmenü ist per `Kontextmenü-Taste` oder `Shift+F10` erreichbar
- Alle Untermenü-Einträge sind per Pfeiltasten navigierbar
- Nach erfolgreichem Verschieben: `aria-live`-Ankündigung ("Termin 'Teammeeting' wurde in Kalender 'Privat' verschoben")
- Nach erfolgreichem Kopieren: `aria-live`-Ankündigung ("Termin 'Teammeeting' wurde in Kalender 'Privat' kopiert")

---

## 8. Farb-Labels

Farb-Labels ermöglichen farbliche Kennzeichnung einzelner Termine und Aufgaben – unabhängig von der Container-Farbe (Kalender bzw. Aufgabenliste).

### 8.1 Label-Verwaltung

Unter `Einstellungen → Farb-Labels`:

```
┌─────────────────────────────────────────────────┐
│  Farb-Labels                                    │
│                                                 │
│  ● Arbeit        #E53935   [Bearbeiten]         │
│  ● Privat        #43A047   [Bearbeiten]         │
│  ● Dringend      #FB8C00   [Bearbeiten]         │
│  ● Familie       #8E24AA   [Bearbeiten]         │
│                                                 │
│  [+ Neues Label]                                │
└─────────────────────────────────────────────────┘
```

### 8.2 Hierarchie

| Ebene | Priorität |
|---|---|
| Globale Labels (app-weit) | Basis |
| Container-Labels (Kalender / Aufgabenliste, überschreiben Global) | Mittel |
| Termin-/Aufgaben-Label | Höchste Priorität |

Ein Termin oder eine Aufgabe ohne Label erbt die Farbe seines bzw. ihres Containers (Kalender oder Aufgabenliste). Mit Label: Label-Farbe. Container-Overrides überschreiben globale Labels lokal.

**Abschnittsfarbe (nur Aufgaben):** Aufgaben-Abschnitte (Sections) tragen ein optionales `color_label` und liegen in der Kette **zwischen** Aufgabe und Aufgabenliste: Eine Aufgabe **ohne** eigene Farbe erbt die Farbe ihres Abschnitts; hat der Abschnitt keine, gilt die Aufgabenlisten-Farbe. Auflösungszeit-Kaskade (kein eingefrorener Wert): Verschiebt man eine farblose Aufgabe in einen anderen Abschnitt, übernimmt sie automatisch dessen Farbe; das Umfärben des Abschnitts-Labels färbt alle seine farblosen Aufgaben mit. Die Abschnittsfarbe ist – wie der Abschnitt selbst – ein lokal-eigenes, event-log-synchronisiertes Feld (kein Provider-Roundtrip).

Effektive Kette einer Aufgabe: `Aufgaben-Label → Abschnitts-Label → Aufgabenlisten-Farbe → neutral`.

Die Abschnittsfarbe wird an zwei Stellen gesetzt — im Abschnitt-Anlegen/Bearbeiten-Dialog **und** über ein Kontextmenü am Abschnitts-Kopf in der Aufgaben-Ansicht (Rechtsklick bzw. die „⋮"-Schaltfläche; analog zu den Sidebar-Containern), inkl. „Andere Farbe…" für Ad-hoc-Farben.

**Lokal vs. extern (Farbquelle).** Die Abschnittsfarbe ist **immer ein lokales Konzept** — kein Anbieter (Todoist/Vikunja) hat ein Section-Farbfeld. Sie wird über `set_section_color` gesetzt, das host-seitig verzweigt, exakt wie `set_container_color_label` (Container-Farben, §6.5):

- **Lokale Abschnitte:** Bindung direkt am `sections.color_label_id` (Migration 0024) + `SectionUpdated`-Event (cross-device-synchronisiert).
- **Externe Abschnitte:** lokales Override in `section_color_overrides` (Migration 0025; gespiegelt von `container_color_overrides`, nur `section_id`, kein `kind`). `get_sections` stempelt das Override beim Lesen auf `Section.color_label`, sodass die Kaskade einheitlich auflöst. Kein Event-Log (host-lokal).

Ein Abschnitt ist sein Leben lang lokal **oder** extern (das Konto seiner Liste ändert sich nie), also kollidieren die beiden Farbquellen für eine `section_id` nie.

**Zwei Capability-Achsen.** Farbe (Override) ist immer lokal und wird überall angeboten, wo Abschnitte existieren (`sections`). Das **Anlegen/Umbenennen/Löschen** von Abschnitten am Anbieter wird separat über `manageable_sections` (Manifest) gegated — lokal, Todoist und Vikunja deklarieren es; flache Anbieter nicht. Die Mutations-Commands routen nach Konto: lokal → Store + `section.*`-Event; extern → Provider-Adapter (kein Event-Log). Endpunkte: Todoist `POST/DELETE /sections[/{id}]`; Vikunja `PUT/POST/DELETE /projects/{p}/views/{v}/buckets[/{id}]` (Kanban-View wie beim Verschieben).

**Abschnitts-Zuordnung (Schreiben):** Eine Aufgabe lässt sich zwischen Abschnitten verschieben oder aus einem Abschnitt herausnehmen (`section_id → null`), soweit der Adapter es zulässt:

- **Lokal:** direkt (`section_id`-Spalte).
- **Todoist:** über die Sync-API (`item_move` — REST v2 ignoriert Abschnittswechsel im Update; nur bei tatsächlicher Änderung gefeuert, sonst keine Umsortierung).
- **Vikunja (≥0.24):** Buckets hängen an einer per-Projekt-Kanban-*View*, nicht mehr am Task. **Lesen:** `?expand=buckets` liefert die per-View-Bucket-Mitgliedschaft, die wir auf die Kanban-View des Projekts matchen (`bucket_id` am Task ist seit 0.24 leer). **Schreiben:** der dedizierte Endpunkt `POST /projects/{p}/views/{v}/buckets/{bucket}/tasks`; vorher wird der aktuelle Bucket gelesen und **nur bei echter Änderung** verschoben (kein Reordering bei unbeteiligten Edits; kann der aktuelle Bucket nicht gelesen werden, wird gar nicht verschoben). „Kein Abschnitt" → `default_bucket_id` der View (sonst linkester Bucket), da Vikunja-Kanban keinen bucket-losen Zustand kennt. Still übersprungen wird der Move nur, wo der Kern den Bucket nicht bestimmen kann: ältere Server ohne View-Endpunkte oder ein unlesbarer aktueller Bucket. Scheitert der Move selbst, steht der Edit beim Bearbeiten zum Teil, mit Grund (siehe „Jeder spätere Fehler zählt als „zum Teil gespeichert““); eine volle Spalte (Vikunja-Code 10004) heißt `section-full`. Nur ein gewöhnliches Anlegen legt einen gescheiterten Move weiter bloß ins Protokoll.

### 8.3 Anwendung & Barrierefreiheit

Im Formular: Label-Dropdown mit Autocomplete ("Arb" → "Arbeit"). Da Farbe allein nicht WCAG-konform ist, wird der Label-Name immer im `aria-label` angegeben:

```html
aria-label="Teammeeting, 10:00–11:00, Label: Arbeit, Kalender: Google"
```

Labels werden über das Event Log zwischen Geräten synchronisiert – mit eigenen Ereignistypen `color_label.created`, `color_label.updated` und `color_label.deleted` (siehe Abschnitt 19.2).

### 8.4 Eigene Farben (ad-hoc)

Neben der benannten Palette kann an jeder Stelle, an der eine Farbe gesetzt wird (Termin-/Aufgaben-Dialog, Sidebar-Kontextmenü `Farbe → Andere…`), über den barrierefreien Farb-Picker (`ColorComposer`: Hex-Textfeld + Farbfeld) **eine beliebige Farbe spontan komponiert** werden. Das vermeidet den Umweg über die Einstellungen.

### 8.5 Termin-Farben (pro Termin)

Ein einzelner Termin lässt sich umfärben — per Rechtsklick auf den Termin-Chip (`Farbe`-Untermenü) oder über das Label-Feld im Termin-Dialog. Wohin die Bindung geht, hängt davon ab, ob der Anbieter eine **native Pro-Termin-Farbe** speichern kann. Das entscheidet ein Capability-Flag `Calendar.supports_event_color` (`#[serde(default)]`):

- **Lokal:** immer `true` (Farbe liegt auf der Termin-Zeile, `color_label`).
- **CalDAV:** `true`, **außer iCloud**. Gesetzt im `CalendarFeature`-Impl des CalDAV-Adapters (`server_url.contains("icloud.com")`). iCloud terminiert serverseitig (RFC 6638) — ein `COLOR`-tragendes PUT auf einen Termin mit Teilnehmern würde diese **anmailen**, deshalb bleibt iCloud beim Override.
- **Google / Microsoft Graph / EWS / iCal / Geburtstage:** `false` (keine in Aperios Farbmodell gemappte Pro-Termin-Farbe).

**Single Source of Truth pro Kalender.** Farbfähig → nativ am Provider (kein Override); nicht farbfähig → host-lokales Override (wie Stage 1).

**Nicht-farbfähig (Override, Stage 1).** Für externe Termine ohne native Farbe lebt die Label-Bindung host-lokal in `event_color_overrides` (Migration 0026, kein `kind`; `event_id` = genau die Id des Termins, für ein geändertes Vorkommen also seine eigene, `…::rid::…`, seit Migration 0065 bei jedem Anbieter gleich geschrieben; ein unverändertes trägt die Farbe seiner Serie). `apply_color_to_events` stempelt das Override beim Lesen auf `Event.color_label`. Gesetzt über `set_event_color(event_id, calendar_id, color_label_id)`, das nach Konto verzweigt: lokal **und** farbfähig-extern → No-op (die Farbe reist über `update_event`); nur nicht-farbfähig-extern schreibt das Override. Kein Provider-PUT, also nichts, das iCloud & Co. ablehnen könnten. Beim Speichern führt der Kern das Override selbst (`calendar_facts::keep_colour`, gerufen aus `event_save`): Anlegen, Kopieren, Duplizieren, Übertragen auf Gruppen, Verschieben, Herauslösen und Teilen geben dem Termin die Farbe, die sie nennen (`color_label`), unter der Id, unter der er danach steht; die geänderten Vorkommen einer Serie nehmen ihre eigene mit. Ein Speichern, das die Farbe lässt, wie sie im geöffneten Stand war, ändert am Override nichts. `set_event_color` bleibt für das Umfärben allein: Farbmenü und das Speichern eines Termins, von dem nur dein Teil dir gehört.

**Farbfähig (nativ, Stage 2).** Round-trip über RFC 7986 `COLOR`. Transportfeld `Event`/`NewEvent.color_hex: Option<String>` (`#[serde(default, skip…)]`, ein `#RRGGBB`):

- **Schreiben:** `create_event` / `update_event` fragen auf beiden Geräten für einen farbfähigen externen Zielkalender `host_core::calendar_facts::send_colour`, bevor der Adapter gerufen wird: Ein genanntes Label wird zu seinem `color_hex`; ohne Label bleibt der `color_hex`, der mitkommt. Der Kern rät nicht, ob jemand die Farbe weggenommen hat, denn eine Zeile aus dem Zwischenspeicher kommt auch ohne ihr Label: Die Oberfläche sagt es, mit weder Label noch `color_hex` (`colourSent` in `shared/eventColour.ts`). Kopie, Verschieben, Duplizieren, Übertragen auf Gruppen und der neue Teil einer geteilten Serie nehmen beides mit (`colourOf`), auch eine Farbe, zu der hier kein Label passt. Ein Kalender, der keine Farben speichert, bekommt keinen `color_hex`; kennt Aperio den Kalender noch nicht, geht der Termin hinaus, wie er kam. `apply_common` schreibt dann `COLOR:<hex>`. Zur Sicherheit löscht der CalDAV-Adapter `color_hex` für iCloud nochmals am Schreibrand. Ein farbfähiges `update_event` räumt zusätzlich ein evtl. veraltetes Stage-1-Override desselben Termins ab (sonst käme es wieder zum Vorschein, sobald die native Farbe weg ist).
- **Lesen:** `map_event` parst `COLOR` → `color_hex` (akzeptiert `#RRGGBB` und bekannte CSS3-Namen, sonst `None`). `host_core::reads` mappt `color_hex` → `color_label` (`match_hex_to_label`, nur gegen **bestehende** Labels, bevorzugt benannte), in den Ansichten wie bei Suchtreffern. Trägt ein Termin beides, gewinnt die Farbe des Anbieters: `apply_color_to_events` überspringt ihn.

Capability-Lookup im Host: aus dem gecachten Kalender-Listing (`host_core::calendar_facts`); unbekannt → `false` (sichere Voreinstellung: Override).

**Ungemappte Native-Farben (read-only).** Trägt ein Termin ein `color_hex`, das der Host **keinem** bestehenden Label zuordnen kann (kein Ad-hoc-Label beim Lesen, s. o.), bleibt der Hex am Event und wird im Frontend **direkt** gerendert — die Auflösung in `resolveEventColor` ist `color_label` (benannt) → `color_hex` (roh, namenlos) → Kalenderfarbe. Das betrifft v. a. **abonnierte iCal-Feeds** (deren Adapter sich mit CalDAV `ical_mapping::mapping` teilt und so `COLOR` mitliest) sowie **fremde** Farben auf farbfähigen CalDAV-Kalendern (ein anderer Client hat den Termin gefärbt). Reine Anzeige: ein Feed ist nicht schreibbar; eine fremde CalDAV-Farbe bleibt beim Speichern und Teilen stehen, beim Verschieben und Kopieren in einen Kalender, der Farben am Anbieter speichert, ebenso, solange niemand ein Label wählt (ein lokaler Kalender kennt nur Labels, dort geht sie verloren), und „Keine Farbe“ im Farbmenü des Desktops nimmt sie weg. Bewusst **kein** Ad-hoc-Label beim Lesen (sonst DB-Writes + `color_label.created`-Events bei jedem Refresh, geflutete Palette).

Eine Custom-Farbe wird als `ColorLabel` realisiert — dadurch greift die gesamte bestehende Mechanik (Binding über `color_label`, Auflösung im `CalendarStore`, Sync via `color_label.*`, Container-Override-Tabelle) unverändert. `ColorLabel` trägt dazu ein Flag `ad_hoc: bool`:

- **`ad_hoc = false`** — normales, benanntes Label (sichtbar in Palette + Pickern).
- **`ad_hoc = true`** — verstecktes Einmalfarben-Label (`name == hex`). **Nach Hex dedupliziert** (`get_or_create_ad_hoc_color_label`: gleiche Farbe ⇒ gleiches Label, nur bei Neuanlage ein `color_label.created`-Ereignis). Aus der Label-Verwaltung und den Auswahl-Dropdowns **ausgeblendet**, wird aber zur Auflösung normal geladen.

Im Picker lässt sich eine komponierte Farbe optional benennen und damit als reguläres (sichtbares) Label in die Palette übernehmen. Migration `0023` ergänzt die Spalte `ad_hoc`; das Sync-Feld ist `#[serde(default)]`, sodass ältere Peers es ignorieren (Farbe erscheint dort als normales Label).

---

## 9. Aufgaben-Management

Aufgaben sind ein Kern-Feature der App, gleichwertig mit Kalendern. Aufgabenlisten sind eigenständige Container mit eigener Synchronisations-Logik und eigener Ansicht; sie können – je nach Adapter – mit oder ohne zugehörigen Kalender existieren.

### 9.1 Datenmodell: Aufgaben und Aufgabenlisten

#### Aufgabenliste als eigenständiger Container

Aufgaben gehören nicht zu Kalendern, sondern zu **Aufgabenlisten**. Eine Aufgabenliste ist ein eigenständiger Container mit eigener ID, eigenem Namen und einer Quelle (Adapter). Das hat einen klaren Vorteil: Adapter, die nur Aufgaben anbieten (z.B. Todoist, ein reiner Vikunja-Server), passen ohne konzeptionelle Verrenkung ins Modell.

```rust
pub struct TaskList {
    pub id: String,
    pub name: String,
    pub color: Option<ContainerColor>,

    /// Standard-Sound für Erinnerungen aller Aufgaben dieser Liste.
    /// Überschreibt den globalen Standard, kann pro Aufgabe weiter überschrieben werden.
    /// Siehe Abschnitt 14.4 für die vollständige Vererbungshierarchie.
    pub default_sound: Option<SoundConfig>,

    /// Wenn die Liste in einem aufgabenfähigen Kalender lebt (CalDAV/VTODO,
    /// lokaler Kalender), zeigt dieser Hinweis auf den Kalender. Bei
    /// eigenständigen Aufgabenlisten (Google Tasks, Vikunja, Todoist) ist das
    /// Feld `None`.
    pub embedded_in_calendar: Option<String>,
}
```

Das Verhältnis Kalender ↔ Aufgabenliste ist je nach Anbieter unterschiedlich:

| Anbieter | Kalender und Aufgabenliste sind … |
|---|---|
| **Google** | Getrennte Entitäten – jede mit eigener ID |
| **CalDAV / iCloud** | Eine VTODO-Aufgabenliste lebt **in einem Kalender** (gleicher Container, geteilte URL) |
| **EWS** | Getrennte Entitäten |
| **Vikunja** | Kein Kalender vorhanden – nur Aufgabenlisten (= Vikunja-Projekte) |
| **Todoist** | Kein Kalender vorhanden – nur Aufgabenlisten (= Todoist-Projekte) |
| **Lokal** | Jeder lokale Kalender ist automatisch aufgabenfähig – Kalender und zugehörige Aufgabenliste teilen sich die ID |

#### Aufgaben-Datenmodell

```rust
pub struct Task {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub status: TaskStatus,
    pub priority: TaskPriority,

    // Zeitliche Zuordnung
    pub scheduled_date: Option<NaiveDate>,    // Manuell zugeordneter Tag
    pub deadline_type: Option<DeadlineType>,
    pub deadline_date: Option<NaiveDate>,
    pub deadline_time: Option<NaiveTime>,     // Nur bei DeadlineType::On

    // Wiederholung
    pub recurrence: Option<TaskRecurrence>,

    // Struktur
    pub parent_id: Option<String>,            // Unteraufgaben
    pub list_id: String,                      // Referenziert eine TaskList
    pub color_label: Option<ColorLabelId>,    // Abschnitt 8

    // Erinnerungen (analog Abschnitt 14)
    pub reminders: Vec<Reminder>,

    /// Sound-Override auf Aufgaben-Ebene. Überschreibt den Default der
    /// zugehörigen Aufgabenliste (siehe Abschnitt 14.4).
    pub sound: Option<SoundConfig>,

    // Metadaten
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    pub completed_at: Option<DateTime<Utc>>,
}

pub enum DeadlineType {
    /// Konkreter Tag + opt. Uhrzeit: erscheint nur am Deadline-Tag
    On,
    /// "Muss bis zum": erscheint als Fälligkeitsmarker am Deadline-Tag
    /// (Auto-Einplanung verschiebt überfällige Aufgaben dorthin)
    By,
}

pub enum TaskStatus { Open, InProgress, Completed, Cancelled }
pub enum TaskPriority { Low, Medium, High }
```

### 9.2 Deadline-Typen & Verhalten

| Zustand | Kalenderansicht |
|---|---|
| **Kein Datum (Backlog)** | Nur im Backlog sichtbar |
| **Geplanter Tag** (`scheduled_date`) | Erscheint am zugeordneten Tag |
| **Konkrete Deadline** (`On`) | Erscheint am Deadline-Tag; ohne geplanten Tag zusätzlich im Backlog |
| **"Muss bis zum"** (`By`) | Fälligkeitsmarker am Deadline-Tag; ohne geplanten Tag zusätzlich im Backlog |

**Automatische Einplanung:** Aufgaben mit `DeadlineType::By`, die bis zum Deadline-Tag nicht erledigt wurden, werden automatisch auf den Deadline-Tag gesetzt – letzter möglicher Tag.

Kein stiller Übertrag des Tagesstarts schreibt eine Aufgabe, die das Anheften übernimmt (Frist heute, nicht erledigt, keine offene Unteraufgabe, deine oder niemandes), ins Backlog (`cal_core::day_start::plan`, seit 2026-12-19): Eine Liste, die ins Backlog überträgt, trägt sie auf heute; unter einer Elternaufgabe, die ins Backlog wandert, kommt sie auf heute, wenn sie nicht schon dort steht, auch wenn sonst nichts auf heute geht (`silentCarryBatches`). Eine Aufgabe mit offenen Unteraufgaben heftet auch das Anheften nicht an; sie wandert wie jede andere, auch ins Backlog. Beide Geräte heften zuerst an und planen danach aus dem, was das Anheften geschrieben hat; der Desktop ließ beides bis Runde 3 von Stufe 1a zugleich laufen und schrieb eine solche Aufgabe dann einmal auf heute und einmal ins Backlog. Scheitert das Anheften bei einer liegengebliebenen Aufgabe, ist sie beim Planen noch liegengeblieben: Eine Liste, die still überträgt, trägt sie auf heute, eine Liste, die fragt, fragt nach ihr. Eine Aufgabe ohne Tag oder mit einem späteren Tag berührt kein Übertrag, außer eine Elternaufgabe, die still übertragen wird, nimmt sie mit (unter einer, die ins Backlog wandert, kommt sie wie oben auf heute); das Anheften versucht es an diesem Tag nicht noch einmal. Beide Geräte heften nur in den angezeigten Listen an, wie die Übersicht plant. Wer in der Übersicht selbst „Backlog“ wählt, entscheidet selbst; was darunter mitwandert, bestimmt wie immer die Kopplung der Liste.

Anheften und stiller Übertrag schreiben eine Aufgabe nach der anderen (Stufe 1a der ausstehenden Änderungen): Ein Fehler hält die übrigen nicht auf, und was ein ausgelasteter Anbieter gerade nicht annimmt, wartet auf diesem Gerät. Jedes Schreiben liest die Aufgabe vorher frisch (Desktop: eine lokale aus der Datenbank, eine andere aus der Kopie ihrer Liste, die jedes Schreiben nachführt; Handy über die Brücke) und lässt sie liegen, wenn sie weg ist, in einer anderen Liste steht, gerade offen ist (gefragt nach dem Lesen, direkt vor dem Schreiben; Desktop: in irgendeinem Dialog, auch unter einem Warte-Dialog; Handy: auf irgendeinem Bildschirm) oder sich seit dem Plan geändert hat (Tag, Frist oder Status, `standsAsPlanned`); ebenso, wenn ihr Tag schon der ist, den das Schreiben setzen würde. Was ein Schreiben liegen lässt, zählt weder als geschrieben noch als gescheitert (`LEFT_ALONE`). Bei einer Liste eines Anbieters stößt das frische Lesen nach jedem Schreiben ein Neuladen der Liste an (das Schreiben macht ihre Kopie ungültig); das hebt Stufe 2 auf, wenn der Kern selbst liest. Nach jedem Schreiben liest der Desktop seine Aufgaben neu, damit ein Dialog, der währenddessen aufgeht, mit dem geschriebenen Stand beginnt. Vor dem Durchgang wartet der Desktop, solange ein Dialog offen ist; das Handy wartet, solange eine Aufgabe, die es schreiben würde, auf einem Bildschirm offen ist, auch in einem anderen Tab, und läuft, sobald der Bildschirm zu ist (zuerst das Anheften, dann die Übersicht: wartet nur eine Aufgabe des Übertrags, heftet es schon an). Ein Tipp auf die Mitteilung des Tagesstarts öffnet die Übersicht am Handy erst danach, auch wenn nur noch das Anheften wartet; solange der Durchgang wartet, sagt es das („öffnet sich, sobald du die offene Aufgabe schließt“), wie der Desktop für einen offenen Dialog, auch wenn der Tipp kam, während der Durchgang noch lief (dann mit dessen Satz in einer Ansage). Den Tag der Übersicht vermerken beide Geräte erst nach dem Anheften: Bricht der Durchgang währenddessen ab, kommt die Übersicht beim nächsten Start. Ein Durchgang läuft als ein Tag, am Desktop als der, an dem er beginnt (hinkt der Tag der App der Uhr nach, etwa nach dem Ruhezustand, wartet er auf ihn), am Handy als der, sobald die Daten der Konten eingeschwungen sind (das kann Minuten dauern): An ihm planen, schreiben und vermerken beide, auch wenn das Schreiben über Mitternacht läuft; den neuen Tag übernimmt der nächste Durchgang, sobald er fällig ist. Die Ansage zählt die übertragenen Zeilen, die wirklich geschrieben wurden; hat der Übertrag keine geschrieben, zählt sie, was er geschrieben hat (`carriedCount`). Der Satz des Anheftens, die Erinnerungen der Übersicht und die Sätze der stillen Überträge kommen in einer Ansage, nach den Überträgen: Eine zweite schnitte die erste ab. Öffnet der Durchgang die Übersicht, sagt sie diese Ansage mit ihrer eigenen ersten (etwa dem Hinweis „nur Erinnerungen“), sonst schnitte ihr Hinweis sie ab. Diese erste Ansage wartet, bis die Übersicht ihre Aufgaben seit dem Öffnen neu gelesen hat (die zwischengespeicherten zeigen das letzte Schreiben des Durchgangs noch nicht), am Handy außerdem, bis das Fenster steht und sein Titel den Fokus hat (danach eingereiht, sonst schnitte das Vorlesen des Titels sie ab), oder höchstens 1,5 Sekunden, wenn das Fenster nicht kommt (iOS kann es über einem offenen Blatt nicht zeigen). Der Satz des Durchgangs kommt einmal: Geht über der Übersicht ein anderer Dialog auf und wieder zu, sagt der Desktop ihn nicht noch einmal (ihren eigenen Hinweis schon); sind die letzten Zeilen erledigt, bevor er gesagt ist, kommt er mit „Alle Einträge bearbeitet.“ (nach einem Teilfehler mit dessen Satz dazwischen), ob die Übersicht dann schließt oder für Erinnerungen offen bleibt; schließt du sie vorher selbst („Später erinnern“, „OK“, am Handy auch, indem du eine Aufgabe aus ihr öffnest), kommt er mit diesem Schließen; ist die Übersicht am Handy schon offen, sagt das Handy den Satz eines späteren Durchgangs selbst. Die Hinweise mit Rückgängig zeigt der Desktop erst nach dem letzten Übertrag, damit ein Rückgängig nie neben einem Übertrag schreibt. Ausnahme am Handy: Wartet nur der Übertrag auf einen offenen Bildschirm, kommt der Satz des Anheftens gleich, allein. Solange die App-Sperre die App verdeckt, sagt das Handy nichts und öffnet nichts; was der Durchgang noch zu sagen und zu öffnen hatte, kommt nach dem Entsperren (nur am selben Tag: ein späterer hat seinen eigenen Satz), und kam die Sperre schon beim Anheften, läuft auch die Übersicht erst danach. Das Rückgängig des Desktops setzt nur den Tag zurück, liest die Aufgabe dafür unter der Kennung, die ihr Schreiben ergab (Exchange vergibt bei jedem Speichern eine neue), lässt einen Tag stehen, den du seitdem selbst gesetzt hast, und lässt eine Aufgabe mit Frist heute auf heute, die der Übertrag anstelle des Anheftens dorthin trug; seine Ansage nennt, was es zurückgenommen hat, oder dass es nichts zurückzunehmen gab.

**Konfigurierbar:** In welchen Ansichten `By`-Aufgaben erscheinen (Wochen-, Tages-, Monatsansicht etc.) ist unter `Einstellungen → Aufgaben → Ansichten` pro Ansichtstyp ein-/ausschaltbar.

**Wenn eine Kaskade nur teilweise durchgeht.** Eine Status-Kaskade sind N
einzelne Schreibvorgänge beim Anbieter, ohne Transaktion dahinter — der dritte
kann scheitern, während die ersten zwei schon liegen. Ein „Rollback" wären zwei
weitere Schreibvorgänge, die ihrerseits scheitern können. Deshalb gilt:
**alles versuchen, dann berichten.**

Kein Abbruch beim ersten Fehler — der ließ ein beliebiges Anfangsstück
angewandt zurück, und WELCHES hing von nichts ab, das der Nutzer sehen konnte.
Die Ansicht wird auch im Fehlerfall neu geladen, denn was gelandet ist, ist
echt.

Und es wird **immer** angesagt, weil die aria-live-Ansage auf dem Desktop die
Rückmeldung IST:

- Alles gelandet → wie bisher („Erledigt: X." plus „N weitere Aufgaben wurden
  mit aktualisiert.").
- Die fokussierte Zeile selbst abgelehnt → „„X" konnte nicht geändert werden:
  {Grund}". Der Status hat sich nicht geändert, also darf die Ansage das auch
  nicht behaupten.
- Nur Teile der Familie abgelehnt → „Erledigt: X. 3 von 5 weiteren Aufgaben mit
  aktualisiert, 2 fehlgeschlagen."

Vorher antwortete der Desktop auf jeden Fehlschlag mit einem `console.warn` und
sonst nichts: die Zeile war abgehakt, ein Teil der Familie im Speicher
geändert, und die App schwieg. Auf der Oberfläche, auf der die Ansage die
einzige Rückmeldung ist, ist Schweigen das schlechteste mögliche Ergebnis.
Mobile hat den Fehler immer angesagt; seit derselben Änderung versucht es
ebenfalls jeden Schreibvorgang und wirft den ersten Fehler erst am Ende.

**Auto-Datum beim Start:** Wird eine Aufgabe auf `in_progress` („in Bearbeitung") gesetzt und hat noch keinen geplanten Tag (`scheduled_date`), wird sie automatisch auf **heute** eingeplant – die Arbeit hat begonnen, also gehört die Aufgabe in den heutigen Tag (und der Carry-over-/Verpasste-Aufgaben-Ablauf findet sie später wieder). Ein in derselben Bearbeitung explizit gesetztes Datum hat Vorrang. Pro Liste unter `Einstellungen → Aufgaben` ein-/ausschaltbar (Standard: an). Die Regel gilt einheitlich für den Status-Wechsel über das Kontextmenü **und** über den Aufgaben-Dialog sowie für Eltern-Aufgaben, die durch die Status-Kopplung (§9.1) auf `in_progress` abgeleitet werden. Implementiert als `auto_date_on_start` in `cal_core::task_cascade` — zusammen mit der Status-Kopplung selbst: der Kern plant die Schreibvorgänge eines Statuswechsels (Wurzel, Nachkommen, Vorfahren, in Anwendungsreihenfolge) und liest dabei keine Uhr; `today` reist als Parameter. OB er reist (Einstellung, Anbieter-Fähigkeit, Listen-Regel), entscheidet `host_core::task_status`; den heutigen Tag nennt die Oberfläche.

### 9.3 Backlog

Aufgaben ohne **geplanten Tag** (`scheduled_date`) sammeln sich im Backlog – der ungeordneten Warteschlange noch nicht auf einen Arbeitstag eingeplanter Aufgaben. Das schließt Aufgaben mit Deadline, aber ohne festen Bearbeitungstag mit ein: Sie erscheinen als Fälligkeitsmarker am Deadline-Tag **und** im Backlog, damit man sie von dort auf einen konkreten Arbeitstag ziehen kann. (Maßgeblich ist `scheduled_date`, nicht `deadline_date`.)

**Sichtbarkeit:**
- **Sidebar im Kalender** (ein-/ausblendbar, Standard: eingeblendet in Wochen- und Tagesansicht)
- **Separate Aufgaben-Ansicht** (Abschnitt 9.8)

**Einplanen aus dem Backlog:**

| Methode | Beschreibung |
|---|---|
| **Drag & Drop** | Aufgabe aus Backlog-Sidebar auf Tag in Kalenderansicht ziehen |
| **Kontextmenü** | "Für Tag einplanen" → Datumsauswahl |
| **Tastatur** | Aufgabe fokussieren → `Shift+D` → Datumsauswahl-Dialog |

Auf einen Tag eingeplante Aufgaben (`scheduled_date`) verschwinden aus dem Backlog. Wird der geplante Tag entfernt, wandern sie zurück – eine reine Deadline allein hält eine Aufgabe nicht aus dem Backlog fern.

### 9.4 Wochenplanung

Die Wochenansicht bietet eine dedizierte Planungsebene: Backlog als Sidebar, Aufgaben per Drag & Drop auf Wochentage verteilen. Eine Aufgabe mit Deadline erscheint als **Fälligkeitsmarker** („fällig bis …") an ihrem Deadline-Tag im Tagesraster – als Punkt, **nicht** als durchgehender Balken über alle Tage bis dahin (das wuchs bei weit entfernten Deadlines unbegrenzt und überfrachtete die Planung). Eine an einem anderen Tag eingeplante Aufgabe erscheint zusätzlich als normaler Chip an ihrem Plan-Tag; fallen Plan- und Deadline-Tag zusammen, bleibt es ein Chip. Die Tages-Ansicht folgt demselben Punkt-Modell.

### 9.5 Verpasste Aufgaben & Rückfrage

Aufgaben, deren Deadline verstrichen ist und die noch nicht erledigt wurden, lösen zum konfigurierbaren Zeitpunkt eine Rückfrage aus (Standard: nächster Morgen, z.B. 08:00 Uhr – konfigurierbar auf Morgen / Abend / App-Start):

```
┌─────────────────────────────────────────────────────┐
│  Nicht erledigte Aufgaben                           │
│                                                     │
│  Deadline war gestern:                              │
│                                                     │
│  • Steuererklärung einreichen                       │
│    [✓ Erledigt]  [↩ Zurück in Backlog]              │
│                                                     │
│  • Arzttermin absagen                               │
│    [✓ Erledigt]  [↩ Zurück in Backlog]              │
│                                                     │
│  [Alle erledigt]          [Später erinnern]         │
└─────────────────────────────────────────────────────┘
```

"Zurück in Backlog" entfernt das Datum und setzt Status auf `Open`.

### 9.6 Wiederkehrende Aufgaben (Vorlagen)

Wiederkehrende Aufgaben funktionieren als Vorlagen: Nach Abschluss einer Instanz wird automatisch die nächste erzeugt – nicht im Voraus, immer nachgelagert.

```rust
pub struct TaskRecurrence {
    pub frequency: RecurrenceFrequency,
    pub interval: u32,                          // z.B. 3 = "alle 3 Wochen"
    pub day_of_week: Option<Vec<Weekday>>,      // z.B. [Sa, So]
    pub day_of_month: Option<u8>,
    pub end: Option<RecurrenceEnd>,
}
pub enum RecurrenceFrequency { Daily, Weekly, Monthly, Yearly }
```

Beispiel "Bettwäsche wechseln – jedes dritte Wochenende":
```
frequency: Weekly, interval: 3, day_of_week: [Saturday]
```

### 9.7 Kollaborative Aufgaben: Adapter

#### CalDAV/VTODO (Standard, im `adapter-caldav` enthalten)

Aufgaben als VTODO über CalDAV – kompatibel mit Nextcloud Tasks, Radicale, Baikal. Capability: `tasks`.

#### Vikunja (`adapter-vikunja`, nativ gebundelt)

Vikunja ist eine selbst-hostbare Open-Source-Aufgabenverwaltung (AGPLv3) mit REST-API, Multi-User-Support, CalDAV-Sync, wiederkehrenden Aufgaben, Unteraufgaben und Farb-Labels. Capability: `tasks`.

| Feature | CalDAV/VTODO | Vikunja |
|---|---|---|
| Standardprotokoll | ✅ RFC 5545 | ❌ REST |
| Kollaboration | ⚠️ Serverabhängig | ✅ Nativ |
| Unteraufgaben | ⚠️ Via RELATED-TO | ✅ Nativ |
| Selbst-hostbar | ✅ | ✅ |
| Lizenz | – | AGPLv3 |

> **Hinweis Lizenz:** Da Vikunja AGPLv3 ist, wird die Anbindung als reiner REST-Client implementiert – kein Vikunja-Code wird verlinkt oder mitausgeliefert. Die HTTP-Aufrufe bleiben in einem isolierten Crate (`adapter-vikunja`), das nur Aperios eigene Lizenz benötigt. Diese Trennung erlaubt zudem, das Crate problemlos auszukoppeln, falls die enge Verzahnung mit dem Aperio-Release-Zyklus später unerwünscht wird.

#### Todoist (`adapter-todoist`, nativ gebundelt)

Todoist ist ein kommerzieller, weit verbreiteter Aufgabendienst mit REST-API. Capability: `tasks`. Authentifizierung per OAuth2 oder API-Token.

#### API-Integration bestehender Adapter

| Adapter | Aufgaben-API | Unteraufgaben | Sync |
|---|---|---|---|
| **Google** | Google Tasks API | ✅ (eine Ebene, `parent`) | Bidirektional |
| **CalDAV / iCloud** | VTODO RFC 5545 | ⚠️ RELATED-TO | Bidirektional |
| **EWS** | EWS Task-Items | ❌ | Bidirektional |
| **iCal (.ics)** | VTODO lesend | – | Nur lesend |
| **Vikunja** | Vikunja REST API | ✅ Nativ | Bidirektional |
| **Todoist** | Todoist REST API v2 | ✅ (`parent_id`) | Bidirektional |
| **Lokal** | Keine externe API | ✅ Via `parent_id` | – (Event Log) |

Microsoft Graph liefert seit 2026-11 keine Aufgaben mehr: Microsoft hat To Do
abgekündigt (Apps enden am 2027-06-30, die Graph-API folgt später), und Aperio
hat die Anbindung gestrichen (Toni, 2026-11-21). Ein Microsoft-Konto bringt
Kalender und Kontakte.

#### Datums-Felder-Mapping je Adapter

Aperio hält zwei unabhängige Datums-Slots pro Aufgabe: `scheduled_date` (+ optional `scheduled_time`) und `deadline_date` (+ optional `deadline_time`). Beide sind unabhängig (de-)setzbar. Wie die je nach Adapter auf die externe API abgebildet werden, ist nicht einheitlich — einige Dienste haben beide Felder nativ, andere nur eins.

| Adapter | Externe Felder | Mapping |
|---|---|---|
| **CalDAV / VTODO** | `DTSTART`, `DUE` | `DTSTART` ↔ `scheduled_*`, `DUE` ↔ `deadline_*`. Beide Richtungen mit optionalem UTC-DATE-TIME. Round-trip ist verlustfrei. |
| **EWS Tasks** | `StartDate`, `DueDate` | `StartDate` ↔ `scheduled_*`, `DueDate` ↔ `deadline_*`. |
| **Google Tasks** | nur `due` | **One-Way-Drift möglich.** Schreiben: zuerst `scheduled_date` → `due`; ist nur `deadline_date` gesetzt, geht das stattdessen raus. Lesen: Google's `due` landet immer in `scheduled_date`. Folge: eine Aperio-Aufgabe mit `deadline_date` (ohne `scheduled_date`) landet in Google als `due` und kommt beim nächsten Sync als `scheduled_date` zurück — die "by"-Semantik geht beim Round-trip verloren. Akzeptiert als Trade-off, weil Google Tasks keine zwei Slots kennt. |
| **iCal (.ics)** | `DTSTART`, `DUE` (lesend) | Wie CalDAV, aber read-only. |
| **Vikunja / Todoist** | jeweiliges Schema | TBD beim Implementierungs-Commit; vermutlich analog Google (ein einziges Datums-Feld → `scheduled_date`). |
| **Lokal** | direkt aus / in DB | Spalten 1:1; keine Übersetzung nötig. |

#### Aufgaben-Zuweisung an andere Nutzer (Assignees)

Über die reine „für mich einplanen"-Sicht hinaus sollen Aufgaben **anderen Nutzern derselben Provider-Instanz zugewiesen** werden können (zuweisen, für andere einplanen). Was die Anbieter dabei können, ist sehr unterschiedlich:

| Provider | Zuweisen an andere | Feld / Endpoint | Pool (zuweisbar) | Mehrere? |
|---|---|---|---|---|
| **Vikunja** | ✅ Ja | `…/tasks/{id}/assignees` (PUT / `bulk` / DELETE / GET), Schlüssel `user_id` | v1 `GET /projects/{id}/projectusers?s=`, v2 `GET /projects/{id}/users/search?q=` (Token-Recht „users search“ unter Projects, 130) | Ja |
| **Todoist** | ✅ Begrenzt | `assignee_id` (nur geteilte Projekte) | `GET /projects/{id}/collaborators` | **Nein, nur 1** |
| **MS Planner** | ✅ Ja (eigener Adapter) | `assignments` (AAD-GUID), Scope `Tasks.ReadWrite` — **kein** Admin-Consent | `GET /groups/{id}/members` (Group-Scope, Admin-Consent) | Ja |

**Wichtig:** Microsofts Aufgaben mit Zuweisung liegen in **Planner** (eigener Adapter; hier zunächst _out of scope_).

> **Korrektur (2026-09-06, gegen Microsofts eigene Docs-Quelle geprüft).** Die
> Zeile oben nannte lange `Group.ReadWrite.All` als Consent für Planner, und
> daraus wurde „schwergewichtiger Adapter". Das stimmt so nicht: der delegierte
> Scope für die **gesamte** Planner-CRUD-Fläche in Graph **v1.0** ist
> `Tasks.ReadWrite` — und er ist `AdminConsentRequired: No`. Den hatte
> `adapter-microsoft-graph` für To Do angefordert; mit To Do ist er 2026-11
> weggefallen. Ein Planner-Adapter müsste ihn wieder anfordern, und jedes
> Microsoft-Konto müsste dann neu zustimmen.
> `Group.*.All` steht nur in der Spalte „higher privileged".
>
> Ein Group-Scope (Admin-Consent: **ja**) wird erst für den **beliebigen
> Mitglieder-Pool** gebraucht (`GET /groups/{id}/members`). Umgehbar: den Picker
> aus den bereits am Plan zugewiesenen Personen speisen und die GUIDs über
> `User.ReadBasic.All` (delegiert, **kein** Admin-Consent) auflösen. Plan-Discovery
> läuft über `/me/memberOf` (`User.Read`) + `/groups/{id}/planner/plans`
> (`Tasks.ReadWrite`) — also ebenfalls ohne Admin.
>
> Die echten Hürden liegen woanders: **nur Arbeits-/Schulkonten** (private
> Microsoft-Konten sind auf jedem Planner-Endpunkt „Not supported"), **nur
> Basic-Pläne** (Premium liegt in Dataverse), **kein Delta in v1.0** (Polling),
> und `plannerTask` nimmt **keine open extensions** — ein `com.aperio.extras`-
> Beutel, wie ihn die To-Do-Anbindung als Open Extension schrieb, hätte dort kein
> Zuhause. Details siehe Recherche-Notiz.

**Datenmodell.** Ein einheitlicher, mehrwertiger Typ:

- `TaskUser { id, name, email: Option }` — `id` ist die provider-native User-ID, `name` der Anzeigename. Wird für `assignees`, den Mitglieder-Pool **und** die Eigen-Identität verwendet.
- `assignees: Vec<TaskUser>` an `Task` **und** `NewTask`, mit `#[serde(default)]` → reist über die bestehende serde-Grenze der Plugin-FFI mit, ohne vtable-Änderung fürs Lesen/Schreiben.
- **Adapter clampt:** Mehrwert-Provider (Vikunja) setzen die ganze Liste; Einzelwert-Provider (Todoist) nehmen `assignees[0]` und **warnen** bei >1.

**Mitglieder-Pool.** Zuweisbar sind die Mitglieder der jeweiligen **Liste / des Projekts** (Vikunja `projectusers`, Todoist `collaborators`) — _nicht_ die globalen Kontakte. Dafür eine neue, optionale `TasksFeature`-Methode `list_task_list_members(list_id) -> Vec<TaskUser>` (default leer). Sie speist den Personen-Picker, auf Anfrage geladen und pro Liste gecacht.

**Eigen-Identität („ich").** Um „mir / anderen / niemandem zugewiesen" zu unterscheiden, liefert jeder Adapter `current_user() -> Option<TaskUser>` (Vikunja `GET /user`); die Identität wird beim Verbinden einmal geholt und am Account abgelegt.

**Capability.** ✅ Pro Adapter im Plugin-Manifest deklariert (`task_assignment: none | single | multiple`, `plugin-core/src/manifest.rs`); das UI blendet den Picker aus, wo nicht unterstützt (lokal, Google), und schaltet bei Todoist auf Einfach-Auswahl. Default ist `none` — ein Manifest, das schweigt, wird nicht mit einer Fähigkeit beliehen, deren Scheitern unsichtbar ist (dieselbe Regel wie `task_span`). `single` ist ein **eigenes** Control, kein kleineres: Desktop eine Auswahl mit „Niemand" als erster Möglichkeit, Mobile eine Radiogruppe; eine neue Wahl **ersetzt** die alte. Hält eine Liste nur eine Person, kappen beide Editoren auf die **erste** — dieselbe, die auch der Adapter behält (`clamp_assignees` im Kern, über `shared/taskAssignment.ts`). Wechselt man im Feld Liste, leeren beide Editoren die Personen (siehe „Verschieben in eine andere Liste“). Bis dahin hing der Picker an `members.length > 0`, also an einer Netzwerkantwort statt an dem, was die Quelle halten kann: Todoist bot Mehrfachauswahl an, der Adapter verwarf die zweite Person beim Schreiben, und das Speichern meldete Erfolg (d5ab891e).

**Wem eine Aufgabe gehört — die Regel liegt im Kern.** „Ist das meine Aufgabe?"
beantworten drei Stellen: der Erinnerungs-Planer (klingelt sie?), der
Tagesrückblick (wird sie mir angeboten?) und die Erledigt-Aufteilung („N von
mir, M von anderen"). Die Antwort ist dieselbe — keine Identität, oder niemand
zugewiesen, oder ich bin einer der Zugewiesenen; **falsch nur**, wenn sie
konkret anderen und nicht mir gehört.

Sie lag zweimal: in `shared/taskAssignment.ts` und **privat** in
`host_core::reminders`. Privat heißt, Rust konnte nicht einmal seine eigene
Kopie wiederverwenden — ein zweiter Rust-Aufrufer hätte eine dritte
geschrieben. Jetzt steht sie als `cal_core::is_mine_or_unassigned` im Kern.

Die TypeScript-Hälfte gibt es nicht mehr: sie diente zuletzt dem Tagesstart,
und der fragt seit seinem Umzug (`cal_core::day_start`) den Kern. Die Regel
bleibt **festgenagelt** durch `shared/contracts/taskOwnership.json`, das der
Erinnerungsplaner in Rust und die TypeScript-Suite lesen — diese durch die
Tagesstart-Tür, weil die Hülle davor noch die Identität je Liste und die Ids
baut. Das ist kein Wire-Format, sondern eine **Entscheidung** — und ein
Auseinanderlaufen wäre still in beide Richtungen: ein Telefon, das für die
Aufgabe einer Kollegin klingelt, oder eine eigene, die nie klingelt. Nichts
stürzt ab, nichts protokolliert.

**Verschieben in eine andere Liste (Toni, 2026-12-16).** Eine Aufgabe aus der
lokalen Liste kam im Editor in eine Vikunja-Liste, im selben Speichern mit
Personen aus der Vikunja-Liste — angekommen ist sie ohne sie. Beide
Programmkerne legten beim Verschieben, wo eine Seite bei einem Anbieter liegt,
die Kopie am Ziel mit leerer Personenliste an (`assignees: Vec::new()`, beim Einführen des Feldes
mechanisch gesetzt). Jetzt baut `cal_core::NewTask::copy_of` diese Kopie für
Desktop und Handy und nimmt mit, wen die gespeicherte Zeile nennt.

Entschieden (Toni, „Leeren wie am Handy“): Beim Listenwechsel im Editor leert
auch der Desktop die Personen, wie das Handy (`changeList`) es schon tat; der
Picker bietet die Mitglieder der neuen Liste an. Vorher behielt der Desktop die
Personen der alten Liste im Formular und schickte sie mit.

Ohne Rückfrage festgelegt:

- Unteraufgaben, die beim Listenwechsel mitgehen, und Ziehen oder „Verschieben“
  im Dialog schicken keine Personen mit (`FamilyTarget::holds` in
  `crates/host-core/src/task_family.rs`): Die Personen der alten Liste sind
  nicht die der neuen. Bleibt eine Aufgabe in ihrer Liste, behält sie ihre
  Personen.
- Kehrt das Feld Liste zu einer Liste zurück, die es in dieser Bearbeitung
  schon verlassen hat, hält das Formular wieder, wen es dort hielt —
  gespeichert oder gerade erst gewählt, auch bei einer neuen Aufgabe (beide
  Editoren, `assigneesLeftOn`). Am Desktop ändern die Pfeiltasten auf der
  Listenauswahl die Liste bei jedem Schritt; wer an einer anderen Liste
  vorbeiläuft, verliert dabei niemanden. Angesagt wird das Leeren nicht: Es
  käme bei jedem Pfeilschritt.
- Nur das Feld Liste leert die Personen. Ein angenommener Titelvorschlag, der
  eine neue Aufgabe in eine andere Liste legt, lässt sie stehen, wie bisher
  (nur beim Anlegen, und die Personen wählt man meist nach dem Titel). Er
  verlässt aber die Liste: Eine Rückkehr über das Feld Liste gibt zurück, wen
  das Formular beim Verlassen hielt, nie einen älteren Stand.
- Scheitert beim Verschieben in eine Vikunja-Liste der Schritt, der die
  Personen setzt, ist das Verschieben trotzdem fertig (siehe „Verschieben
  abschließen“ unten).
- Eine Person, die in beiden Listen Mitglied ist, wird nicht von selbst
  übernommen: Dafür müsste der Editor die Mitglieder beider Listen vergleichen.
  Man wählt sie in der neuen Liste neu.

**Verschieben abschließen (Toni, 2026-12-16).** Steht die Kopie am Ziel, ist
das Verschieben fertig, auch wenn ein späterer Schritt des Anlegens scheitert:
die Personen, der Abschnitt (Vikunja-Eimer), die übergeordnete Aufgabe
(Vikunja-Beziehung) oder der Status „erledigt“ (Todoist `close`). Das Original
wird gelöscht, die Unteraufgaben gehen mit, und der Editor schließt mit einem
Satz, was fehlt und warum („„Einkaufen“ wurde verschoben, aber ohne die
Personen. Grund: der Anbieter ist gerade ausgelastet. Setze das später im
Editor erneut.“).
Vorher gab der Kern den Fehler zurück, bevor er das Original löschte: Zwei
Aufgaben standen, die Unteraufgaben blieben zurück, und erneutes Speichern
legte eine dritte an.

Dazu der Abschnitt: Der Editor nach einem Listenwechsel, Ziehen auf einen
Abschnitts-Kopf und „Verschieben“ schicken den gewählten Abschnitt des Ziels,
und `copy_of` nimmt ihn mit. Vorher legte der Kern die Kopie immer ohne
Abschnitt an, und der Editor schickte nach einem Listenwechsel keinen, auch
zwischen zwei lokalen Listen. Unteraufgaben, die im Editor mitgehen, kommen in
den Abschnitt ihrer Eltern, wie schon beim Ziehen und im Dialog, und hängen
unter der neuen Kennung ihrer Eltern (`move_family` in
`crates/host-core/src/task_family.rs`, ein Weg für beide Editoren, das Ziehen
und den Dialog, mit jeder Ebene): Vorher behielten sie die alte, und eine Unteraufgabe kam am
Ziel flach an (TODO, gefunden in PR 7).

Scheitert nach der verschobenen Aufgabe eine Unteraufgabe, nennt die Antwort
des Kerns neben dem Fehler die Zeilen, die schon stehen (`FamilyThere`).
Gesagt wird zuerst, was diese Zeilen brauchen — ein behaltenes
Original, eine Kopie ohne einen Teil —, dann der Fehler. Vorher gingen sie mit
dem Fehler verloren (B14, Prüfrunde 5 von #128). Ein behaltenes Original hält
dann noch die Unteraufgaben, die nicht mitkamen; der Satz sagt darum nur
„Verschiebe es nicht noch einmal“, nie „Lösche es dort selbst“. Das gilt
für jedes behaltene Original dieses Verschiebens, auch das einer
Unteraufgabe, deren eigene Unteraufgaben schon alle mitkamen: Welches
Original noch etwas hält, weiß die Oberfläche nicht, und ein überzähliges
Original ist harmloser als gelöschte Unteraufgaben.

Bricht das Verschieben bei den Unteraufgaben ab, weil der Anbieter ausgelastet
ist (zum Teil gespeichert beim Schritt `subtasks`, mit Auslastung oder ohne
Ursache), sagt ein eigener Satz das einmal
(`moveStoppedSentence`, Toni 2026-12-17: „Anleitung im Satz“): welche
Unteraufgaben fehlen (`FamilyStopped.missing` trägt ihre Titel), welche Originale
„deshalb“ blieben (weiter nie „Lösche es dort selbst“), dass die fehlenden
noch unter dem Original der Aufgabe stehen, wenn es blieb, und was zu tun ist:
die Aufgabe in der Zielliste öffnen, die fehlenden unter „Unteraufgaben“ neu
anlegen und erst danach das Original mit allem darunter löschen. Blieb das
Original der Aufgabe nicht, heißt es „Steht sie danach noch in der alten
Liste, lösche sie dort“: Ob ein Anbieter Unteraufgaben mit ihrer Mutter
löscht, ist nicht bei allen gemessen. Kein anderer Weg bringt sie unter die
Kopie: Eine Unteraufgabe allein zu verschieben nimmt die Kennung ihrer alten
Mutter mit (`copy_of`), und keine Oberfläche hängt eine Aufgabe unter eine
andere. Vorher stand die Auslastung zweimal da, einmal im Satz zum Original und
einmal in „nur zum Teil gespeichert … versuche den Rest später noch einmal“,
ohne einen Weg dorthin (Prüfrunde 2 von #308). Jede andere Ursache bleibt beim
bisherigen Satz mit „Grund: …“.

Ohne Rückfrage festgelegt:

- Beim Abbruch an den Unteraufgaben nennt der Satz die fehlenden mit Titel,
  wie schon die Entwürfe, die nicht angelegt wurden (`draftsFailed`), und die
  Zielliste mit Namen statt „Zielliste“, denn Original und Kopie heißen
  gleich. Die Auslastung steht im ersten Satz; die folgenden verweisen mit
  „deshalb“ darauf, und eine Kopie ohne einen Teil sagt sie nicht noch
  einmal. Keine Rückfrage: Es ist ein Ergebnis, und der Hinweis lässt sich
  nur schließen.
- Die Anleitung gilt nur, wenn jede fehlende Unteraufgabe noch unter der
  Aufgabe oder unter einer ebenfalls fehlenden steht (sonst
  `FamilyStopped.detached`, Prüfrunde 1 von #311). Kinder gehen vor
  Enkeln: Bricht
  es bei einem späteren Kind ab, ist ein Enkel unter einem schon
  verschobenen Kind übrig, dessen Original vielleicht schon fort ist. Dann
  bleibt es beim bisherigen Satz „nur zum Teil gespeichert“, statt den Enkel
  falsch unter die Aufgabe zu schicken.
- Sollten die Unteraufgaben einen neuen Status übernehmen (die Aufgabe wurde
  erledigt oder abgesagt, die Kopplung ist an, Prüfrunde 2), sagt der Satz,
  dass sie ihn deshalb nicht übernommen haben: Der Abgleich der Familie
  läuft erst nach den Unteraufgaben, und der alte Satz „versuche den Rest
  später“ deckte das ab. Er steht gleich nach dem Satz zur Auslastung, auf
  die sein „deshalb“ zeigt (Prüfrunde 3). Eine Aufgabe über der
  verschobenen gibt es nie, denn nur eine Aufgabe ohne Mutter zieht mit
  ihrer Familie um. Eine Kopie ohne einen Teil heißt „die Kopie
  außerdem“ nur, wenn ihr eigenes Original blieb, sonst steht ihr Titel da.

- Nur ein Verschieben bittet darum: `NewTask::keep_what_landed`, gesetzt
  allein von `copy_of`. Ein gewöhnliches Anlegen meldet einen späteren
  Schritt weiter als „zum Teil gespeichert“ (Entscheidung 277). Die Kopie
  kommt mit `Task::left_out` zurück (der Teil und, wo es einen gab, der
  Fehler als sein Objekt, `WriteError` ohne Wartezeit). Die
  Kerne brauchen sonst nichts Neues: Sie löschen das Original wie nach jedem
  gelungenen Anlegen, und das Ziel wird ohnehin neu gelesen, sodass
  `left_out` nie in den Zwischenspeicher kommt.
- Vikunja nennt beim Verschieben auch eine Unteraufgaben-Beziehung, die aus
  anderem Grund als Auslastung scheitert oder deren Kennung es nicht lesen
  kann; sonst käme die Unteraufgabe wortlos flach an. Ebenso den Abschnitt:
  Beim Verschieben gibt der Eimer-Umzug jeden Fehler zurück (`strict`), und
  landet die Kopie ohne Fehler in einem anderen Eimer (Eimer unlesbar), heißt
  der Abschnitt fehlend ohne Grund (`LeftOut::unexplained`). Das gilt auch,
  wenn die Kopie zufällig im Standard-Eimer liegt und der gewünschte
  Abschnitt eben dieser ist: Ohne lesbaren Eimer weiß der Kern das nicht, und
  ein unnötiger Satz ist harmloser als ein stumm verlorener Abschnitt. Ein
  gewöhnliches Anlegen bleibt dabei wie bisher: flach abgelegt, Eimer nach
  bestem Können, nur protokolliert.
- `LeftOut` trägt den Fehler, wie er kam (`cause`: sein Objekt, `WriteError`
  ohne Wartezeit, seit Stufe 2-3d), nie als
  späterer Schritt verpackt: Der Teil nennt den Schritt schon, und ein
  Fehler mit dem Code `forbidden` bleibt so „der Anbieter erlaubt es nicht
  (…)“ statt eines Netzwerkfehlers. Jeder andere Code liest sich seit
  „Jeder spätere Fehler zählt als zum Teil gespeichert“ (unten) in Worten,
  etwa ein abgelaufener Zugang bei Vikunja oder Todoist (401, `auth`) als „der
  Anbieter hat den Zugang abgelehnt (…)“. Fehlende Rechte (403) sind seit
  Stufe 4-1 des Warteschlangen-Bogens eine Ablehnung des Servers: „der Server
  hat es abgelehnt (HTTP 403: …)“.
- Die Sätze: „… wurde verschoben, aber ohne …“ (eine Aufgabe) oder
  „Verschoben, aber nicht vollständig: …“ (mehrere), dann „Grund: …“ mit dem
  Grund des ersten Teils, der einen hat. Danach „Setze das im Editor erneut“,
  nur für Teile, die ein Editor setzen kann, und „später“ nur, wenn für
  einen davon der Anbieter ausgelastet war; die
  übergeordnete Aufgabe kann keiner, darum heißt es dort „… steht jetzt als
  eigene Aufgabe in der Liste“. Trifft auch ein behaltenes Original zu (277),
  folgt der Satz dessen Satz als „Die Kopie steht außerdem ohne …“ bzw.
  „Außerdem nicht vollständig: …“, und eine Auslastung, die jener schon
  nannte, sagt er nicht noch einmal (`movedSentence`). So sagen es alle
  Stellen, die Aufgaben verschieben: beide Editoren, Verschieben/Kopieren auf
  beiden Oberflächen, Ziehen in der Seitenleiste und in der Aufgaben-Ansicht.
- Google, CalDAV, Exchange und der Gerätekalender legen eine Aufgabe in einem
  Schritt an (Google die Eltern als Abfrage-Parameter); dort ändert sich
  nichts.
- Eine erledigte Aufgabe, die Todoist nach dem Anlegen nicht schließen
  konnte, kommt offen an; der Satz sagt „ohne den Status „erledigt““.

**Jeder spätere Fehler zählt als „zum Teil gespeichert“ (Toni, 2026-12-16).**
Scheitert ein späterer Schritt eines Speicherns, nachdem ein früherer
angekommen ist, steht die Änderung zum Teil, aus welchem Grund auch immer:
Auslastung, Netz, Rechte, eine Ablehnung. Der Editor schließt mit einem Satz,
die Daten laden neu, und nichts bietet ein zweites Speichern an. Der Satz
nennt, wo das Speichern abbrach, wo Aperio den Schritt benennen kann, und den
Grund in Worten („Die Änderung ist nur zum Teil gespeichert: Sie brach beim
Speichern der Personen ab. Grund: der Server hat es abgelehnt (HTTP 403:
Forbidden). Prüfe, was angekommen ist.“). Vorher galt das nur bei Auslastung: Jeder
andere Grund kam als technischer Fehler („auth: …“), der Editor blieb offen,
und erneutes Speichern legte das Element doppelt an — nach einem Verschieben
eine zweite Kopie.

Ohne Rückfrage festgelegt:

- Die Ursache steht hinter dem Schritt, mit ihrer Art, im Protokoll als
  `partly-saved: assignees auth: …` (`Error::after_landed`, in
  shared/ `afterLanded`; seit Stufe 2-2d sind Schritt und Ursache Daten des
  Fehlers, `WriteError::step` und `cause`, aus denen der Kern den Text
  schreibt). Bis Stufe 2-3d stand sie im Text, den die Oberflächen lasen,
  weil iOS den Code eines Fehlers auf dem Weg zu JavaScript verliert;
  seitdem reist der ganze Fehler als sein Objekt, und der Kern liest die
  Art daraus. Ohne Ursache heißt wie seit 277: ausgelastet.
  Ein Fehler, der schon sagt, dass etwas steht (`created-may-stand`,
  `partly-saved`, `meeting-may-stand`), bleibt, wie er ist, auch wenn ihn ein
  anderer Code trug.
  Die Ursache ist der Fehler, wie er ist: Eine Ablehnung des
  Betriebssystems bleibt eine (`access-not-granted`); ein eigener Fehler
  einer Oberfläche ist eine Ursache seiner Art, einer ohne Code (oder mit
  einem Code, den der Kern nicht kennt) eine der Art `internal`, mit seinen
  Worten (Stufe 2-3d). Die Besprechungs-Befehle lesen den
  Fehler des Termins, nachdem ihre Besprechung steht oder schon weg ist,
  als Fehler des Kerns (Stufe 2-2a; seit 10-1 laufen sie ganz im Kern,
  `host_core::event_meetings`); bis dahin baute
  jedes Gerät ihn aus Code und Text zurück, und das Handy sagte dabei eigene
  Worte („storage error: …“, „input: …“).
  Ausnahme in shared/ (Prüfrunde 2): Schreibt eine Oberfläche nach dem
  Speichern ANDERE Elemente mit — die Familie beim Abhaken (`cascade`), die
  Unteraufgaben nach ihrer Mutter (`subtasks`), mehrere Aufgaben beim
  Tagesstart (`batch`, `undo`) —, nennt ein `partly-saved` eines dieser
  Elemente dessen eigenen Schritt (etwa die Personen einer Unteraufgabe).
  Das läse sich, als sei die ganze Aktion dort stecken geblieben;
  `afterLanded` und `failureOfWrites` sagen es darum unter dem eigenen
  Schritt, mit der Ursache, auch wenn sonst nichts sicher ankam
  (Prüfrunde 3). Beim Abhaken steht der eigene Fehler der Aufgabe vorn und
  wird mit umbenannt; ob ihr Status ankam (`writeStatusLanded`), lesen beide
  Wege darum vorher an ihrem eigenen Fehler. Der Kern umhüllt nie das
  Speichern eines anderen Elements und behält den Schritt.
  Ein Netzwerkfehler, der angekommen sein kann, zählt jetzt auch als zum
  Teil gespeichert: Auch dann steht das Element schon. Schreibt eine Aktion
  mehrere Elemente nacheinander (`failureOfWrites`, über `writeAll` beim
  Tagesstart, direkt beim Abhaken einer Familie), gilt das nur, wenn eines davon sicher ankam; kam keines sicher
  an, sagt sich der Fehler selbst, und zwar der erste, der angekommen sein
  kann (`failureOfWrites`, Prüfrunde 1 von #309): Ein einzelnes Abhaken,
  dessen Antwort verloren ging, ist nicht „zum Teil gespeichert“. Nur ein
  ausgelasteter erster Fehler neben einem, der angekommen sein kann, heißt
  wie seit 277 „zum Teil gespeichert … später“, nie „nichts geändert“.
  Wurde dabei ein Schreiben sicher abgelehnt (nicht wegen Auslastung) und
  kann ein anderes angekommen sein, nennt der Satz beides
  (`refusedBesideMayStand`, Folgeaufgabe aus Prüfrunde 2 von #309,
  2026-12-17): den Grund der Ablehnung und dass offen ist, ob das andere
  ankam, nie „nichts geändert“. Beim Abhaken zählt nur die Ablehnung der
  Aufgabe selbst (die Kaskade schreibt sie zuerst); ist ihre eigene Antwort
  die verlorene, bleibt es bei Prüfrunde 1. Beim Tagesstart (`batch`,
  `undo`), wo keine Aufgabe vorn steht, zählt jede Ablehnung. Wickelt ein
  Speichern, dessen erster Teil ankam, das Ergebnis ein (`afterLanded`), ist
  die Ablehnung der Grund. Am iPhone geht der Code verloren; seit Stufe
  2-3d liest der Kern die Art eines Fehlers des Kerns aus seinem Objekt.
  Nur ein eigener Fehler des Hosts ohne Code liest sich dort als „kann
  angekommen sein“, und der Satz nennt ihn nicht als Ablehnung mit.
- Der Schritt ist das erste Wort des Protokolltextes, im Kern seit Stufe
  2-2d eine Tatsache (`Error::partly_saved_step`); daran liest
  `status_landed`, ob der Status mit den Feldern ankam, seit Stufe 2-3d
  auch für die Oberflächen (`writeStatusLanded` fragt den Kern). Ein Abhaken, dessen Personen danach aus anderem Grund
  scheitern, zählt damit jetzt auch als erledigt, wie bisher nur bei
  Auslastung.
- Benannt werden die Schritte `assignees` („Sie brach beim Speichern der
  Personen ab“), `section` (bei der Zuordnung zum Abschnitt), `parent` (bei
  der Zuordnung zur übergeordneten Aufgabe) und `members` (beim Speichern
  der Mitglieder), als Konstanten im Kern (`PARTLY_SAVED_PARTS`, dieselbe
  Liste in `writeOutcome.json`, gegen beide Seiten geprüft), dazu die
  Schritte der Oberflächen `subtasks` (bei den übrigen Unteraufgaben) und
  `section-color` (beim Speichern der Farbe). Ganze Wendungen statt
  Hauptwörtern, weil „beim Speichern der übergeordneten Aufgabe“ klang, als
  sei die Mutter gespeichert worden (Prüfrunde 2). „Zuordnung“ statt
  „Einordnen“, weil derselbe Schritt auch ein Herausnehmen ist (Todoist
  verschiebt dann in die Wurzel des Projekts) und Vikunja ihn bei jedem
  Bearbeiten prüft, auch ohne Abschnitt oder Mutter (Prüfrunde 3); im
  Englischen „while updating the task's section“, ohne zweites „it“. Der
  Satz sagt, wo es
  abbrach, nie, dass nur dieser Teil fehle: Was nach dem Schritt kam, fehlt
  auch (Vikunja schreibt die Personen bei jedem Bearbeiten vor Abschnitt und
  Eltern; Prüfrunde 1). `status` nennt keinen Teil: Todoist meldet unter
  ihm auch ein gescheitertes Verschieben in einen Abschnitt, solange der
  Status noch aussteht, und dann fehlt der Abschnitt mit (Prüfrunde 2).
  Vikunja und
  Todoist nennen den Abschnitts-Schritt dafür `section` statt `move`, Google
  den Eltern-Schritt `parent` statt `move`. Alle anderen Schritte sagen nur
  „nur zum Teil gespeichert“: `photo` etwa kann beim Entfernen halb
  gegangen sein, und Exchanges Schritte für Einladungen und Ausnahmen haben
  kein Wort, das ein Leser versteht.
- Jeder Code hat einen Grund in Worten, mit dem Text des Anbieters in
  Klammern (`eventWriteFailureReason`): `auth` „der Anbieter hat den Zugang
  abgelehnt“, `not_found` „der Anbieter fand es nicht“, `network` „die
  Verbindung zum Anbieter ist gescheitert“, `protocol` „die Antwort des
  Anbieters war unerwartet“, `invalid_input` „der Anbieter hat einen Wert
  nicht angenommen“, `internal` „in Aperio ist ein Fehler aufgetreten“. Das
  gilt für jedes „Grund: …“ eines Schreibens, auch in den Sätzen zu
  Familien, Verschieben, Meetings und Einladungen. Ein Code des Hosts selbst
  (`invitation_file`, eine Datei, die der Desktop nicht speichern konnte; am
  Handy der Code eines Sync-Schritts wie `invitation_no_reply_address`) hat
  keine Worte: Dort steht sein Text allein, ohne den Code davor, und nur ohne
  Text sein Code (2-3c). Ein Lesen sagt seinen Grund noch als `Code: Text`
  (`readFailureReason`, TODO).
- Bei Auslastung rät der Satz, den Rest später noch einmal zu versuchen;
  sonst sagt er nur „Prüfe, was angekommen ist“: Nach einer Ablehnung hilft
  Wiederholen nicht, und „sie“ hatte kein klares Bezugswort (Prüfrunde 1).
  Bettet ein Rahmen den Grund ein („… konnte nicht …: Grund“), heißt er „die
  Änderung ist nur zum Teil gespeichert, denn …“, ohne Klammern in
  Klammern. Aus demselben Grund setzen die älteren Rahmen, die einen Grund
  in Klammern einbetteten, ihn jetzt mit „denn“ (eine Unteraufgabe, die
  vielleicht steht; ein neuer Serienteil oder eine Einzelkopie, die
  vielleicht doppelt steht; eine alte Serie, die sich nicht kürzen ließ oder
  deren Kürzen unklar ist, Prüfrunde 3) bzw. mit Gedankenstrich (die Liste nicht
  importierter Termine): Die Gründe in Worten tragen den Text des Anbieters
  selbst in Klammern (Prüfrunde 2).
- Ein Entwurf einer Unteraufgabe, der aus anderem Grund als Auslastung nur
  zum Teil steht, nennt diesen Grund („… die Unteraufgabe „Milch“ aber nur
  zum Teil, denn der Anbieter hat den Zugang abgelehnt (…). Prüfe die
  Unteraufgabe. …“, `draftPartlyWhyThenRest`); nur ein ausgelasteter sagt
  „ausgelastet“. „Prüfe die Unteraufgabe“ statt „prüfe sie“: Nach dem Grund
  läge „die Verbindung“ näher (Prüfrunde 2).
- Ziehen eines Termins in einen anderen Kalender sagt „vielleicht in beiden
  Kalendern“ (`moveMayStand`) nur bei `created-may-stand`; ein verschobener
  Termin, dessen Bearbeiten danach nur zum Teil ankam, sagt seinen eigenen
  Satz (Prüfrunde 1). Ließ sich der verschobene Termin danach nicht zurück
  lesen, sagt der Fehler den Grund dieses Lesefehlers in Worten, statt
  immer als Auslastung zu klingen (Prüfrunde 2): Der Adapter legt ihn als
  Fehlerobjekt ab (`MovedEvent::read_error` als `WriteError`,
  `Error::to_write_error`, seit Stufe 2-2b), der Host liest ihn zurück und
  reicht ihn durch `after_landed` (`Error::read_back_failed`). Ein ausgelastetes Lesen heißt
  so wieder „ausgelastet … später“, jedes andere sagt seinen Grund, nie den
  englischen Text des Adapters (Prüfrunde 3).
- Scheitert in einem Editor nach einem Verschieben ein Entwurf einer
  Unteraufgabe, sagt er zuerst den Satz zum Verschieben (`makeDrafts`
  bekommt ihn mit); am Handy auch, wenn nach dem Speichern ein späterer
  Schritt scheitert.
- Vikunjas Abschnitt und übergeordnete Aufgabe beim Bearbeiten
  (2026-12-17, TODO B14): Scheitert der Umzug in den Abschnitt, aus welchem
  Grund auch immer, steht das Speichern zum Teil (`after_landed(section)`),
  wie bei den Personen; vorher sagte der Editor „gespeichert“, und die
  Aufgabe blieb im alten Abschnitt. Die übergeordnete Aufgabe ebenso, aber
  nur, wenn danach eine andere gilt als die gewünschte
  (`after_landed(parent)`); eine alte zweite Eltern-Beziehung hinter der
  gewünschten, die sich nicht lösen lässt, bleibt im Protokoll, denn die
  Zeile zeigt das Richtige. Still bleiben Lesungen, die Vikunja beantwortet
  hat, ohne dass sie etwas entscheiden können: keine Kanban-Ansicht, ein
  Eimer oder Eltern, die das Konto nicht lesen darf. Bekam eine solche Lesung
  keine Antwort (ausgelastet, keine Verbindung, 502 bis 504), steht das
  Speichern zum Teil (seit 2026-12-23). Nach einem gescheiterten Abschnitt läuft der Eltern-Schritt nicht
  mehr („was nach dem Schritt kam, fehlt auch“).
- Eine volle Spalte ist eine eigene Ablehnung: `section-full`
  (`WriteRefusal::SectionFull`), am Vikunja-Code 10004
  (`ErrCodeBucketLimitExceeded`, HTTP 412) erkannt, nicht am Status, und als
  `forbidden` getragen. Vorher hieß sie „der Stand auf dem Server hat sich
  inzwischen geändert“. Beim Bearbeiten: „… Sie brach bei der Zuordnung zum
  Abschnitt ab. Grund: der Abschnitt ist voll, der Anbieter lässt dort keine
  weitere Aufgabe zu.“; beim ersten Schreiben (Anlegen in einen vollen
  Standard-Eimer) „… Es wurde nichts geändert.“ Ohne Rückfrage festgelegt:
  eine Marke im Kern statt eines Vikunja-Worts (keine Adapter-Details im
  Kern), und der allgemeine Satz statt eines eigenen für das Ziehen auf einen
  vollen Abschnitt, wie seit #309 bei Auslastung. Ein gewöhnliches Anlegen
  (Schnell-Hinzufügen, Kopieren, Unteraufgabe) bleibt beim Abschnitt und den
  Eltern nach bestem Können (offen in TODO B14). Jeder andere 412/422 ist
  seit 2026-12-23 eine Ablehnung des Servers mit seinem Grund, kein Konflikt
  mehr: Vikunja prüft keine Vorbedingung von Aperio.

**UI.** Im Aufgaben-Dialog ein „Zugewiesen an"-Picker (Suche über die Listen-Mitglieder, Multi-Chips, capability-gated). „Für andere einplanen" ist damit Datum **+** Assignee im selben Dialog — beides sind Aufgaben-Felder. In der Aufgaben-Ansicht ein Assignee-Badge je Zeile plus Filter „mir / anderen / niemandem".

**Phasen.** (0) Fundament: Modell + Trait-Methoden + FFI-vtable für `list_task_list_members`/`current_user` + Account-Identität. ✅ (1) Vikunja end-to-end. ✅ (2) UI (Picker + Badge). ✅ (3) Todoist (single, geteilte Projekte). ✅ — `assignee_id` lesen/schreiben (REST v2), `assignees[0]` mit Warnung bei >1, Update sendet `assignee_id: null` zum Entfernen; `collaborators` als Mitglieder-Pool und zum Auflösen des Anzeigenamens (nur geholt, wenn überhaupt zugewiesen). `current_user` bleibt `None` (Todoist REST hat kein `/user` — „mir zugewiesen"-Hervorhebung wäre ein Sync-API-Nachzug). _Out of scope:_ MS To Do/Planner; Cross-Account-Zuweisung (Task in Konto A an Nutzer aus Konto B).

#### Mitglieder-/Freigabe-Verwaltung einer Liste

Ergänzend zur Zuweisung: Mitglieder einer Liste / eines Projekts direkt aus Aperio **auflisten, hinzufügen/einladen, entfernen** und (wo unterstützt) ihre **Rechte** setzen. Die Anbieter unterscheiden sich grundlegend:

| Operation | Vikunja | Todoist |
|---|---|---|
| Auflisten | `GET /projects/{id}/users` (direkte Shares **mit Recht**) — anders als `projectusers` (effektiver Pool ohne editierbare Rechte) | `GET /projects/{id}/collaborators` (REST, read-only) |
| Hinzufügen | `PUT /projects/{id}/users` `{user_id=Username, right}` — **sofort** | Sync-Command `share_project {email}` — **E-Mail-Einladung, Annahme nötig** (Status `invited`) |
| Entfernen | `DELETE /projects/{id}/users/{userID}` | Sync-Command `delete_collaborator {email}` |
| Recht setzen | `POST /projects/{id}/users/{userID}` `{right}` — **0/1/2 = Lesen/Schreiben/Admin** | ❌ keine per-Projekt-Rolle |
| Person finden | `GET /users?s=` (existierendes Konto; add per **Username**) | keine Suche — Einladung per **roher E-Mail** |
| Teams | ✅ `/projects/{id}/teams` (gleiche Verben) | — |

**Kernunterschied:** Vikunja = sofortige Freigabe an **bestehende Nutzer** mit **Rechtestufen** (+ Teams); Todoist = **E-Mail-Einladung mit Annahme-Flow**, ohne Rollen. (Vikunja-Eigenheit: **PUT = anlegen, POST = ändern**.) MS Planner bleibt _out of scope_.

**Datenmodell.**
- `MemberRight`: `Read | Write | Admin` (Vikunja 0/1/2).
- `TaskListShare { user: TaskUser, right: Option<MemberRight>, pending: bool }` — `right = None` bei Anbietern ohne Rollen (Todoist); `pending = true` für noch nicht angenommene Einladungen (Todoist).
- Adapter-Capabilities (Manifest / Capability): `manageable`, `roles` (Rechte editierbar?), `add_by: user_search | email`, `invitations` (Pending-Zustand?).

**Trait-Methoden** (`TasksFeature`, je FFI-vtable-Slot wie bei der Zuweisung):
- `list_task_list_shares(list_id) -> Vec<TaskListShare>` (default leer)
- `search_users(query) -> Vec<TaskUser>` (default leer) — Personensuche zum Hinzufügen (Vikunja)
- `add_task_list_member(list_id, member_ref, right) -> ()` (default Unsupported) — `member_ref` = Username (Vikunja) bzw. E-Mail (Todoist)
- `remove_task_list_member(list_id, member_ref) -> ()` (default Unsupported)
- `set_task_list_member_right(list_id, member_ref, right) -> ()` (default Unsupported)

**UI.** Ein „Mitglieder / Freigabe"-Dialog pro Liste (aus dem Sidebar-Kontextmenü), capability-gated:
- Vikunja: Mitgliederliste mit Rechte-Dropdown + Entfernen; Hinzufügen via **User-Suche**.
- Todoist: Kollaboratoren + **ausstehende Einladungen**; Hinzufügen via **E-Mail-Feld**; keine Rollen-Dropdowns.

Sichtbar nur, wenn der Adapter der Liste Mitgliederverwaltung kann (lokale Listen / nicht verwaltbare Backends blenden ihn aus).

**Capability.** Pro Adapter im Manifest (`tasks.manageable` + `tasks.member_add_by: search | email`). `manageable` gated das Sidebar-„Mitglieder"-Menü (Vikunja + Todoist = true; lokal/Google = false), `member_add_by` schaltet den Dialog zwischen User-Suche (Vikunja) und E-Mail-Einladung (Todoist). Rollen + Pending sind datengetrieben (`right = null` ⇒ kein Dropdown, `pending` ⇒ Badge).

**Phasen.** ✅ (1) Vikunja end-to-end: Modell + Trait/FFI + Adapter (Shares lesen, add/remove/set_right, User-Suche) + Mitglieder-Dialog mit Rechten. (1b) Teams. ✅ (2) Todoist: `collaborators` + `collaborator_states`, `share_project`/`delete_collaborator` (Sync-API v9), Pending-Zustand; UI auf E-Mail-Einladung ohne Rollen. Mitgliedschaft schlüsselt auf der **E-Mail** (was `delete_collaborator` braucht), `right = None`. _Out of scope:_ MS; instanzweite Nutzer-/Team-Administration (nur projekt-/listenbezogene Freigabe).

### 9.8 Separate Aufgaben-Ansicht (`Ctrl+6`)

- Gruppierung nach: Fälligkeitsdatum / Priorität / Status / Aufgabenliste
- Filterung nach Status, Priorität, Aufgabenliste, Zeitraum
- Backlog als eigener Bereich oben
- Unteraufgaben eingerückt, ein-/ausklappbar (`aria-expanded`)
- `Space` auf fokussierter Aufgabe: als erledigt markieren

### 9.9 Aufgaben erstellen & bearbeiten

Schnellerstellung per `Ctrl+Shift+N`. Formular:

- Titel (Pflichtfeld)
- Status & Priorität
- Deadline-Typ: Kein Datum / Geplanter Tag / Konkrete Deadline / "Muss bis zum"
- Datum + optionale Uhrzeit
- Beschreibung
- Aufgabenliste (Pflichtfeld – Auswahl aus verbundenen Aufgabenlisten)
- Farb-Label
- Unteraufgaben (inline)
- Wiederholung
- Erinnerungen (Abschnitt 14)
- Sound-Override (optional, siehe Abschnitt 14.4)

### 9.10 Aufgaben zwischen Aufgabenlisten verschieben oder kopieren

Aufgaben können jederzeit in eine andere Aufgabenliste – auch listen- und kontoübergreifend – verschoben oder kopiert werden. Das ist nützlich, um eine Aufgabe z.B. von einer privaten lokalen Liste in eine geteilte Vikunja-Projektliste zu übertragen.

**Verschieben vs. Kopieren:**
- **Verschieben:** Aufgabe wird in der Ziel-Liste erstellt und in der Quell-Liste gelöscht. Endergebnis: eine Aufgabe in der Ziel-Liste.
- **Kopieren:** Aufgabe wird in der Ziel-Liste erstellt; das Original bleibt in der Quell-Liste erhalten. Endergebnis: zwei unabhängige Aufgaben.

#### Bedienung

| Methode | Beschreibung |
|---|---|
| **Aufgabenformular** | Aufgabenlisten-Dropdown im Bearbeitungsdialog ändern (verschiebt) |
| **Kontextmenü** | Rechtsklick / Kontextmenü-Taste → "In Liste verschieben" oder "In Liste kopieren" → Untermenü mit allen verfügbaren Aufgabenlisten |
| **Tastatur** | Im Aufgaben-Fokus: `Shift+M` öffnet Listen-Auswahl-Dialog mit Verschieben/Kopieren-Wahl; `Ctrl+D` dupliziert in dieselbe Liste (Schnellkopie) |

#### Technischer Ablauf

Analog zum Verschieben/Kopieren von Terminen (Abschnitt 7.5): über Kontogrenzen hinweg (z.B. von Google Tasks nach Vikunja) ist beides ein CREATE im Ziel, beim Verschieben gefolgt von einem DELETE im Quell-Container.

```
Verschieben:
1. Neue Aufgabe in der Ziel-Liste anlegen (CREATE)
2. Alte Aufgabe in der Quell-Liste löschen (DELETE)

Kopieren:
1. Neue Aufgabe in der Ziel-Liste anlegen (CREATE)
   – das Original bleibt unangetastet
```

Geplant wie beim Verschieben von Terminen (Abschnitt 7.5): ein Vorgang, der an der Fehlerstelle anhält und weitermacht. Heute laufen die Schritte nacheinander ohne Journal.

#### Sonderfälle

| Fall | Verhalten |
|---|---|
| **Innerhalb desselben Kontos (Verschieben)** | Direktes Verschieben via API, wo unterstützt (z.B. Google Tasks `move`-Endpunkt) |
| **Zwischen verschiedenen Konten (Verschieben)** | Zweistufig: CREATE + DELETE |
| **Kopieren** | Immer CREATE im Ziel; keine native API-Optimierung |
| **Aufgabe mit Unteraufgaben** | Alle Unteraufgaben gehen mit, auf jeder Ebene (E13), außer denen, die gerade gelöscht werden; der Dialog nennt die Zahl. Gilt für Verschieben und Kopieren |
| **Wiederkehrende Aufgabe (Vorlage)** | Nutzer wird gefragt: "Nur die aktuelle Instanz" oder "Mit Wiederholungsregel" |
| **Aufgabe mit Erinnerungen** | Erinnerungen werden mitkopiert/mitverschoben, sofern der Ziel-Adapter sie unterstützt; sonst Hinweis-Dialog |

#### Barrierefreiheit

- Kontextmenü ist per `Kontextmenü-Taste` oder `Shift+F10` erreichbar
- Alle Untermenü-Einträge sind per Pfeiltasten navigierbar
- Nach erfolgreichem Verschieben: `aria-live`-Ankündigung ("Aufgabe 'Bericht schreiben' wurde in Liste 'Projekte' verschoben")
- Nach erfolgreichem Kopieren: `aria-live`-Ankündigung ("Aufgabe 'Bericht schreiben' wurde in Liste 'Projekte' kopiert")

### 9.11 Tastaturkürzel & Barrierefreiheit

Die vollständige Kürzel-Referenz befindet sich in Abschnitt 15.7. Aufgaben-spezifische Kürzel im Überblick:

| Kürzel | Aktion |
|---|---|
| `Ctrl+6` | Aufgaben-Ansicht öffnen |
| `Alt+N` | Aufgabe schnell anlegen (Quick-Add) |
| `Alt+Shift+N` | Neue Aufgabe (vollständiges Formular) |
| `Space` | Fokussierte Aufgabe erledigen / rückgängig |
| `Shift+D` | Datum für fokussierte Aufgabe setzen |
| `Shift+M` | Aufgabe in andere Liste verschieben/kopieren |
| `Ctrl+D` | Aufgabe in dieselbe Liste duplizieren |

- Checkboxen: `role="checkbox"` mit `aria-checked`
- Unteraufgaben-Listen: `role="group"` mit `aria-label` der Eltern-Aufgabe
- Status-Änderung: `aria-live="polite"`-Ankündigung

---

### 9.12 Bedarfs-Wiederholung & Aperio-Extras

Manche wiederkehrenden Aufgaben haben **kein festes Intervall**, sondern kommen **bei Bedarf** zurück — und sollen im **Backlog** als Erinnerung auftauchen, statt auf einen Kalendertag gelegt zu werden. Beispiele:

- **Geschirrspüler einräumen** — sobald genug Geschirr da ist; nach Erledigung sofort wieder im Backlog.
- **Schuhe Sommer↔Winter tauschen** — soll ab dem 1. April bzw. 1. Oktober im Backlog auftauchen (wetterabhängig, kein konkreter Tag).

Erweitert das Vorlagen-Modell (§9.6) um zwei Achsen plus ein Transport-Konzept für geteilte Listen mit getrennten Sync-Quellen.

#### Datenmodell

```rust
pub struct TaskRecurrence {
    // … bestehend: frequency, interval, day_of_week, day_of_month, end …
    pub anchor: RecurrenceAnchor,           // ab wann zählt das Intervall?
    pub placement: RecurrencePlacement,     // wohin geht die nächste Instanz?
    pub fixed_dates: Option<Vec<MonthDay>>, // gesetzt ⇒ Trigger statt freq/interval
}
pub enum RecurrenceAnchor { FromDate, FromCompletion }  // Default FromDate (heutiges Verhalten)
pub enum RecurrencePlacement { Schedule, Backlog }      // Default Schedule (heutiges Verhalten)
pub struct MonthDay { pub month: u8, pub day: u8 }      // z.B. {4,1}, {10,1}

pub struct Task {
    // … bestehend …
    pub resurface_date: Option<NaiveDate>,  // im Backlog erst ab diesem Datum sichtbar; None = sofort
    pub series_id: Option<String>,          // identifiziert die Serie für idempotentes Spawnen
}
```

- `anchor=FromDate, placement=Schedule, fixed_dates=None` = bisheriges Verhalten → RRULE-Round-Trip (§9.7) unverändert.
- Geschirrspüler: `{ anchor: FromCompletion, interval: 0, placement: Backlog }`
- Schuhe: `{ fixed_dates: [{4,1},{10,1}], placement: Backlog }`

#### Spawner-Verhalten

Bei `open→completed` einer Instanz mit Wiederholung wird die nächste Instanz erzeugt (§9.6). Neu:

- **`placement=Backlog`** → nächste Instanz `scheduled_date=None`, `resurface_date` =
  - `FromCompletion`: Abschlussdatum + Intervall (sofort, wenn Intervall 0/leer)
  - `fixed_dates`: nächstes der Daten nach dem Abschluss
- Die Instanz erbt die `series_id` der Vorlage.
- **Eine Lesart der Regel, für Spawner und Projektor.** Der Kalender zeigt eine
  wiederkehrende Aufgabe an den Tagen, die der Abschluss erzeugen wird
  (`cal_core::task_occurrences` läuft auf denselben Schrittfunktionen wie der
  Spawner). Das hält nur, wenn beide eine Regel gleich lesen: ein Fester
  Trigger, der keinen Kalendertag benennt (Tag 0 oder 32, Monat 13), wird
  VERWORFEN, nicht geklemmt — ein Trigger, den niemand so gemeint haben kann,
  erzeugt kein geratenes Datum; bleibt kein gültiger übrig, läuft die Frequenz.
  Ein Monatstag außerhalb 1..31 benennt keinen Tag und wird ignoriert. Ein
  GÜLTIGER Tag über die Monatslänge hinaus klemmt weiterhin (30. Februar =
  Monatsende). Kein Editor schreibt solche Werte (`toBackend` bereinigt); ein
  Sync-übertragener oder fremd geschriebener Datensatz könnte, und vorher
  zeigte der Kalender dann den 15. jedes Monats, während der Abschluss den 28.
  erzeugte — oder gar nichts (Monatstag 0).
- **Aufholen statt nachholen.** Liegt der berechnete nächste Termin bereits in der
  Vergangenheit (die Aufgabe blieb liegen), rückt der Spawner weiter – bis zum **letzten
  Termin, der nicht nach dem Abschlusstag liegt**. Eine Serie trägt höchstens eine offene
  Instanz (Idempotenz unten), die Durchgänge dazwischen sind also keine wartende Arbeit:
  sonst erzeugt jeder Haken den nächsten versäumten Tag – wieder überfällig – und der
  Nutzer hakt einmal pro verstrichenem Tag ab.
  Warum der **letzte** fällige und nicht der erste künftige: Letzterer wäre einfacher und
  für tägliche Regeln identisch, verwirft aber den Durchgang der laufenden Periode. Miete
  zum 1., die Juli-Miete am 2. August abgehakt, ließe die August-Miete lautlos ausfallen.
  So landet eine tägliche Regel weiterhin auf dem Abhaktag selbst, eine monatliche auf dem
  Ersten dieses Monats – einen Tag überfällig und sichtbar. Das kostet höchstens **einen**
  weiteren Haken, nie einen pro verstrichener Periode. `FromCompletion` zählt ohnehin ab
  dem Abschluss und ist davon nicht berührt.
- **Ein Ende nach einer Anzahl** zählt herunter: Die Zahl in der Regel ist, was von ihr bleibt, den Durchgang eingerechnet, auf dem die Aufgabe steht. Jeder nächste Durchgang trägt eins weniger, übersprungene zählen mit, nach dem letzten kommt keiner. Der Kalender zeigt genau diese Durchgänge.
- **Planung und Frist** behalten ihren Abstand. Gezählt wird er ab dem Tag, den die Regel nennt (Wochentag, Monatstag, feste Daten), nicht ab dem Tag, auf den ein Übertrag, das Anheften einer Frist oder ein Ziehen den Durchgang gelegt hat (`day_of_its_turn`): meist der letzte genannte Tag davor, der nächste nur, wo er näher liegt und nicht nach der Frist. Die Frist rückt mit jedem Abhaken einen Durchgang weiter, auch wo die Aufgabe vor ihrem Tag erledigt wurde und für genau diesen Tag noch einmal geplant wird; sonst wäre sie sofort wieder fällig. Einen Übertrag auf einen Tag kurz vor dem nächsten Durchgang kann Aperio davon nicht unterscheiden; nach einem Abhaken vor dem Tag liegt die Frist deshalb einen Durchgang weiter von der Planung weg als vorher, und das bleibt so (offen, `TODO.md`). Zählt die Regel ab dem Abschluss, steht die Frist immer im alten Abstand zum neuen Tag. Nennt die Regel keinen Tag, folgt die Serie dem geplanten Tag. Welcher Durchgang als nächster kommt, zählt immer ab dem geplanten Tag (offen, `TODO.md`).
- **Eine Regel aus einem anderen CalDAV-Programm** kann mehr sagen, als Aperio liest (jeden zweiten Montag im Monat). Dann rechnet der Adapter den nächsten Tag aus dem Text der Regel, und der Text bleibt beim Speichern stehen (`rule_beyond`); nur ein geändertes Ende ersetzt Aperio darin.
- **Läuft auch für externe Listen.** Wer die Regel hält, rückt die Aufgabe weiter. Eine einfache Regel (`recurrence_needs_extras` sagt nein) hält der Provider: Vikunja und (laut Microsoft, noch nicht gemessen) Exchange rücken beim Abhaken selbst weiter; ein CalDAV-Server speichert nur, dort rückt der Adapter sie weiter (`cal_core::moved_on`, wie Nextcloud Tasks). Bedarfs-/Backlog-Wiederholungen kennt kein Provider → **Aperio spawnt selbst**, für alle Listen. Kommt das Anlegen beim Provider nicht an, wartet es wie jede andere Änderung (`DESIGN-write-operations.md` §9.5, Stufe 5-1).

##### Idempotenz bei geteilten Listen

Zwei Aperio-Clients gegen denselben Provider dürfen beim Abhaken **nicht beide** eine Folge-Instanz erzeugen:

- Jede Serie trägt eine stabile **`series_id`** (im Extras-Beutel transportiert).
- **Spawn-Regel:** neue Instanz nur, wenn **keine offene Instanz dieser `series_id`** im gesyncten Bestand existiert. Wer zuerst synct, erzeugt sie; der andere sieht sie schon.
- **Sicherheitsnetz:** Dedup-on-read — gibt es doch zwei offene Instanzen einer `series_id` (Race), wird die kanonische (älteste) behalten.

#### Aperio-Extras: Transport nicht-nativer Felder

Die obigen Felder kennt kein externer Provider nativ. Für **geteilte Listen** ist der einzige gemeinsame Kanal der Provider selbst → Aperio bettet sie als **generischen, versionierten Beutel** ein:

```jsonc
{ "v": 1, "extras": { "recurrence": { … }, "resurface_date": "2026-10-01", "series_id": "…" } }
```

**Kanal pro Adapter** (unsichtbar wo möglich):

| Adapter | Kanal |
|---|---|
| local | native DB-Spalten — **kein** Codec |
| Vikunja, Todoist, Google | **sichtbarer „managed block"** im Beschreibungsfeld |
| CalDAV | `X-APERIO-EXTRAS`-Property (unsichtbar) |
| EWS | Extended MAPI Property (unsichtbar) |

**Sichtbarer Block** (nur Plaintext-Provider ohne Custom-Property-Kanal) — am Ende der Beschreibung, mit zweisprachiger Warnung und base64-Payload (HTML-sicher gegen Vikunjas Rich-Text-Editor):

```
<Beschreibung des Nutzers>

— ⚙ Aperio · bitte nicht bearbeiten / please don't edit —
aperio:1:<base64(json)>
```

- **Lesen:** Block/Property extrahieren → `Task.description` bleibt sauber, Felder landen in echten Task-Feldern. Fehlt/kaputt ⇒ als normale Aufgabe behandeln (sauberes Degradieren, nie Datenverlust).
- **Schreiben (defensiver Merge):** vor dem Schreiben die aktuelle Beschreibung **neu lesen**, **nur den Block ersetzen**, restlichen Text erhalten. Nur schreiben, wenn sich die Extras tatsächlich ändern.
- Codec liegt in `cal-core` (`extras::{embed, extract, …}`); jeder Adapter wählt seinen Kanal.

#### Frontend

- **„Zukünftig (N)"-Gruppe** in der Aufgaben-Ansicht — analog zur „Erledigt (N)"-Gruppe: navigierbare, einklappbare Baum-Zeile (`DEFERRED_GROUP_ID`) mit allen Aufgaben `resurface_date > heute`; zeigt je Aufgabe das Auftauch-Datum; Kontextmenü „ins Backlog holen" (löscht `resurface_date`). Standard eingeklappt, Zustand gemerkt.
- **Backlog-Filter** (§9.3) blendet `resurface_date > heute` aus dem aktiven Backlog aus.
- **Recurrence-Selector**: `anchor` (ab Datum / ab Abschluss), `placement` (einplanen / im Backlog auftauchen), Fixed-Dates-Eingabe — gegated über die `recurrence`-Capability (§9.7).
- `resurface_date` löst **nicht** den „Verpasste Aufgaben"-Flow (§9.5) aus — weicher Auftauch-Trigger, keine Deadline.

#### Phasen

1. `cal-core::extras` — Beutel + sichtbarer-Block-Codec (embed/extract/defensiver Merge) + Round-Trip-/Degradier-Tests.
2. Datenmodell — `anchor`/`placement`/`fixed_dates`/`resurface_date`/`series_id` durch alle Schichten (DB-Migration, Event-Log, TS).
3. Spawner — Backlog-Placement, resurface, Fixed-Dates, `series_id`-Idempotenz, Lauf für externe Listen.
4. Frontend — „Zukünftig"-Gruppe, Backlog-Filter, Recurrence-Selector-Knöpfe.
5. Kanäle — Vikunja (sichtbar) zuerst; dann CalDAV X-Props, EWS Extended Props (die Graph Open Extension für To-Do-Aufgaben fiel 2026-11 mit To Do weg).

---

## 10. Kontakte & CardDAV-Integration

### 10.1 Designprinzip: Kontakte als Teil bestehender Adapter

Kontaktzugriff wird direkt in die bestehenden Kalender-Adapter integriert. Der `adapter-caldav`-Adapter vereint CalDAV (Kalender und Aufgaben) und CardDAV (Kontakte) in einem Plugin – beide Protokolle sind WebDAV-Erweiterungen, laufen typischerweise auf demselben Server und teilen dieselbe Authentifizierung. CalDAV und CardDAV können im Plugin unabhängig voneinander aktiviert werden:

```
┌─────────────────────────────────────────────────┐
│  Server hinzufügen: Nextcloud                   │
│                                                 │
│  URL:      https://cloud.example.com            │
│  Benutzer: max@example.com                      │
│  Passwort: ••••••••                             │
│                                                 │
│  Protokolle:                                    │
│  [x] CalDAV  – Kalender und Aufgaben (VTODO)    │
│  [x] CardDAV – Kontakte & Geburtstage           │
│                                                 │
│  [Verbinden]                [Abbrechen]         │
└─────────────────────────────────────────────────┘
```

> **Hinweis:** Bei CalDAV werden Aufgaben (VTODO) immer zusammen mit Kalendern aktiviert – auf Protokollebene sind sie nicht trennbar, da VTODO-Aufgaben im selben Kalender-Container leben. Das CalDAV-Toggle steuert also gleichzeitig die `calendar`- und `tasks`-Capability des Adapters. CardDAV steuert die `contacts`-Capability.

Jede Verbindung wird **separat und unabhängig** konfiguriert. Derselbe Adapter kann beliebig oft mit unterschiedlichen Servern und unterschiedlichen Protokoll-Kombinationen instanziiert werden:

| Verbindung | CalDAV | CardDAV | Beispiel |
|---|---|---|---|
| Nextcloud Arbeit | ✅ | ✅ | Gleicher Server für beides |
| Nextcloud Privat | ✅ | ❌ | Nur Kalender, kein Kontaktbuch |
| Fastmail | ❌ | ✅ | Nur Kontakte, kein Kalender |
| iCloud Familie | ✅ | ✅ | Zweiter iCloud-Account |

Das gilt analog für alle anderen Adapter – mehrere Google-Accounts, mehrere iCloud-Accounts, mehrere EWS-Quellen, mehrere CalDAV-Server, mehrere Vikunja-Instanzen, mehrere Todoist-Konten etc. sind alle gleichzeitig verbindbar. Jede Verbindung erscheint im Filter-Panel als eigenständiger Eintrag mit eigenem Namen und eigener Farbe.

Für Google, Microsoft und iCloud gilt dasselbe Prinzip – Kalender, Aufgaben (wo vorhanden) und Kontakte teilen das OAuth2-Token:

| Adapter | Kalender-API | Aufgaben-API | Kontakte-API | Authentifizierung |
|---|---|---|---|---|
| `adapter-google` | Google Calendar API | Google Tasks API | Google People API | Selbes OAuth2-Token |
| `adapter-microsoft-graph` | Microsoft Graph Calendar | — (To Do 2026-11 gestrichen) | Microsoft Graph Contacts | Selbes OAuth2-Token |
| `adapter-caldav` | CalDAV RFC 4791 | VTODO via CalDAV | CardDAV RFC 6352 | Selbe Zugangsdaten |
| `adapter-ews` | EWS Calendar | EWS Tasks | EWS Contacts | Selbe Zugangsdaten |

Auch bei diesen Adaptern sind Kalender-, Aufgaben- und Kontakt-Sync unabhängig voneinander aktivierbar – ein Nutzer kann z.B. Google Kalender synchronisieren, aber Google Contacts deaktivieren.

### 10.2 Erweiterung des Plugin-Manifests

Das Plugin-Manifest (Abschnitt 20.4) deklariert, welche Features ein Adapter unterstützt und welche davon der Nutzer aktivieren kann:

```json
{
  "id": "com.aperio.app.adapter.caldav",
  "plugin_type": "adapter",
  "capabilities": ["calendar", "tasks", "contacts"]
}
```

```json
{
  "id": "com.aperio.app.adapter.google",
  "plugin_type": "adapter",
  "capabilities": ["calendar", "tasks", "contacts"]
}
```

```json
{
  "id": "com.aperio.app.adapter.vikunja",
  "plugin_type": "adapter",
  "capabilities": ["tasks"]
}
```

Capabilities benennen **Features**, nicht Protokolle. Die möglichen Werte sind: `calendar`, `tasks`, `contacts`, `sync`, `videoconference` (und können in zukünftigen Versionen erweitert werden). Welches Protokoll der Adapter intern nutzt (CalDAV, CardDAV, Graph API, REST etc.) ist Implementierungsdetail des Adapters und in den Capabilities nicht sichtbar.

Ein Adapter kann jede beliebige Kombination deklarieren – auch nur eine einzelne. Reine Aufgabenlisten-Adapter wie Todoist oder Vikunja deklarieren `["tasks"]` und stellen keine Kalender oder Kontakte bereit. Der Plugin-Typ ist einheitlich `adapter`; was ein Plugin tatsächlich kann, sagen ausschließlich die `capabilities`, und der Host prüft sie beim Laden gegen die tatsächlich gefüllten Vtable-Zeiger. Ein Anbieter, der Kalender **und** Sync-Ziel ist, ist damit ein einziges Plugin mit einer einzigen Anmeldung — vorher waren es zwei Bibliotheken mit zwei Kopien derselben Zugangsdaten.

Der Plugin-Manager zeigt im Einrichtungsdialog nur die Capabilities an, die der jeweilige Adapter unterstützt. Der Nutzer aktiviert nur, was er benötigt.

### 10.3 Geburtstags-Kalender

Geburtstage aus verbundenen Kontaktbüchern werden als **eigener, nicht-editierbarer Kalender-Layer** angezeigt – analog zu abonnierten Feiertags-iCals (Abschnitt 12).

- Pro verbundenem Kontaktbuch gibt es einen eigenen Geburtstags-Layer (z.B. "Geburtstage – Google", "Geburtstage – iCloud")
- **Der Name kommt aus der Oberfläche, nicht aus dem Kern.** Der Host nennt den
  Kalender nach dem Kontaktbuch allein und hängt an die Kalenderzeile die Ebene
  (`birthdays: {list_name}`); die Oberfläche setzt „Geburtstage –
  Familie" aus dem Schlüssel `birthdays.calendarName` in ihrer Sprache zusammen
  (§4.5 a). Vorher stempelte der Kern englisch „Birthdays – " in den Namen, und
  beide Oberflächen schnitten es wieder ab. Erkannt wird ein Geburtstagskalender
  oder -termin dort, wo nur eine Id vorliegt, weiter am Präfix — beide Seiten
  buchstabieren es aus `shared/contracts/birthdayIds.json`.
- Layer sind einzeln ein-/ausblendbar
- Geburtstage erscheinen als Ganztages-Termine mit dem Namen des Kontakts
- Nicht editierbar in der App – Änderungen am Geburtsdatum erfolgen im jeweiligen Kontaktbuch
- Erinnerungen für Geburtstage sind konfigurierbar (z.B. 1 Tag vorher), analog zu normalen Terminen
- ARIA-Label: "Geburtstag: Max Mustermann, Kalender: Google Kontakte"

#### Datenhaltung

Geburtstagsdaten werden lokal in SQLite gecacht und bei jedem Kontakt-Sync aktualisiert. Da Geburtstage rein aus den Kontaktdaten abgeleitet werden, gibt es kein eigenes API-Ereignis – sie werden beim Start und im Aktualisierungs-Intervall (`sync.intervalMinutes`, Einstellungen → Allgemein) neu berechnet.

### 10.4 Teilnehmer-Auswahl

Bei der Terminerstellung und -bearbeitung können Teilnehmer aus verbundenen Kontaktbüchern ausgewählt werden.

#### Autocomplete-Suche

Das Teilnehmer-Eingabefeld bietet eine Live-Autocomplete-Suche über alle verbundenen Kontaktbücher:

```
Teilnehmer hinzufügen: [max_________]
                        ┌──────────────────────────────┐
                        │ Max Mustermann               │
                        │ max@example.com              │
                        │ ── Google Contacts ──        │
                        │                              │
                        │ Maximilian Muster            │
                        │ m.muster@firma.de            │
                        │ ── iCloud ──                 │
                        └──────────────────────────────┘
```

- Suche erfolgt lokal gegen den SQLite-Kontakt-Cache (keine API-Anfrage pro Tastendruck)
- Ergebnisse zeigen Name, primäre E-Mail-Adresse und Kontaktbuch-Quelle
- Mehrere E-Mail-Adressen eines Kontakts werden als separate Einträge angeboten
- Freie Eingabe einer E-Mail-Adresse bleibt möglich (für Kontakte, die nicht im Kontaktbuch sind)

#### Barrierefreiheit

- Eingabefeld hat `role="combobox"` mit `aria-autocomplete="list"`
- Vorschlagsliste hat `role="listbox"`, jeder Eintrag `role="option"` mit vollständigem `aria-label` (Name + E-Mail + Quelle)
- Auswahl per `Enter`, Navigation per Pfeiltasten, Schließen per `Escape`
- Ausgewählte Teilnehmer erscheinen als entfernbare Tags in einem `role="list"`-Container; jeder Tag hat `role="listitem"` mit einem Button (`aria-label="Max Mustermann entfernen"`) zum Entfernen

### 10.5 Kontakt-Sync

Der Kontakt-Abgleich ist die Aktualisierung externer Daten (Toni, 2026-11-09, „gleich zusammenlegen“): Jeder Durchlauf des `CacheRefresher` liest neben Kalendern und Aufgabenlisten auch die Kontaktbücher; einen eigenen Kontakt-Durchlauf gibt es nicht mehr. Am Ende jedes Durchlaufs schreibt `ContactSyncCore` „zuletzt abgeglichen“ (`contacts.lastSyncedAt`) und meldet `contacts-synced` mit diesem Zeitpunkt.

| Auslöser | Verhalten |
|---|---|
| App-Start | Erster Durchlauf: alle Kontaktbücher, schreibgeschützte Verzeichnisse eingeschlossen |
| Aktualisierungs-Intervall | Das eine Intervall unter `Einstellungen → Allgemein` (`sync.intervalMinutes`, synchronisiert, Standard 5 Minuten); keine eigene Kontakt-Einstellung. Schreibgeschützte Verzeichnisse (GAL, Google-Verzeichnis und „Weitere Kontakte“, Vorgeschlagene Personen) liest ein Durchlauf im Takt nur, wenn der Schalter „Schreibgeschützte Verzeichnisse einschließen“ an ist (`contacts.includeReadOnlyOnSync`, gerätelokal). Am Handy zählen Zeitgeber, Rückkehr in den Vordergrund und die Hintergrund-Runde als Durchläufe im Takt |
| Manuelles Aktualisieren, Kontoänderung | Alles, Verzeichnisse eingeschlossen |
| „Jetzt synchronisieren“ (`Einstellungen → Kontakte`) | Ein Durchlauf nur für Kontakte, Verzeichnisse nach Schalter, nur in seinen Kontakt-Lesungen erzwungen (Fehler sofort sichtbar); läuft ein Durchlauf, wartet er dahinter. Solange ein Durchlauf die Kontakte liest, zeigt der Knopf „Wird synchronisiert …“ und tut nichts (am Desktop `aria-disabled`, der Fokus bleibt) |

Ein Wunsch, der während eines laufenden Durchlaufs eintrifft, entfällt, wenn der laufende alles liest, was er verlangt (`PassScope::covers`); sonst folgt nur, was der laufende auslässt (`PassScope::remainder`: die Verzeichnisse, oder alles außer den Kontakten). Ein Takt während eines Kontakt-Durchlaufs folgt ihm also; ein voller Wunsch während eines Takts ohne Verzeichnisse liest danach nur die Verzeichnisse. Ein Weckruf des Desktop-Arbeiters (Kontoänderung, Aktualisieren von Hand) wird immer eingereiht, nie verworfen. „Jetzt synchronisieren“ wartet nur auf seinen eigenen Durchlauf; was andere inzwischen einreihten, läuft danach für sich weiter. Folgt ein Durchlauf sofort, meldet `contacts-synced` `in_flight: true`, der Abgleich gilt dann weiter als laufend. Ein Durchlauf nur für Kontakte setzt „zuletzt aktualisiert“ der externen Daten nicht.

Kontaktdaten werden **nicht** über das Event Log zwischen Geräten synchronisiert – sie kommen auf jedem Gerät direkt vom jeweiligen Anbieter, analog zur externen Kalender- und Aufgaben-Synchronisation (Abschnitt 18.2).

### 10.6 Datenschutz-Hinweis

Beim ersten Verbinden eines Kontaktbuchs wird der Nutzer darauf hingewiesen, dass Kontaktdaten (Namen, E-Mail-Adressen, Geburtstage) lokal in SQLite gecacht werden. Ein Link zu den Datenschutzrichtlinien des jeweiligen Anbieters wird angezeigt. Der Cache kann unter `Einstellungen → Kontakte → Cache leeren` jederzeit gelöscht werden (`ReadHost::clear_contacts`): Es gehen die gespeicherten Kontakte aller externen Kontaktbücher und was ein Adapter im Arbeitsspeicher hält; es bleiben die Bücher in der Liste, die lokalen Kontakte und jeder Kontakt, dessen Änderung noch aussteht. Am Handy ist der Hinweis seit 2026-12-01 ein Pop-up des Systems (Toni): „{Anbieter}-Datenschutzerklärung öffnen“ und „Verstanden“ gelten beide als gelesen, ebenso Tippen daneben und Androids Zurück; der Satz, der zum Link führt, steht zuletzt, direkt über seinem Knopf.

---

## 11. Videokonferenz-Integration

### 11.1 Unterstützte Anbieter (v1.0)

| Anbieter | Funktion | Auth |
|---|---|---|
| **Cisco WebEx** | Link generieren + Raum buchen | WebEx OAuth2 |
| **Zoom** | geplant — Adapter ist ein Rumpf und wird nicht gebundelt | Zoom OAuth2 |
| **Microsoft Teams** | geplant, als Capability von `adapter-microsoft-graph` | dasselbe Konto |
| **Google Meet** | geplant, als Capability von `adapter-google` | dasselbe Konto |

### 11.2 Funktionsumfang

- **Link-Generierung:** Beim Erstellen eines Termins kann ein Videokonferenz-Link automatisch erstellt und in die Beschreibung eingefügt werden
- **Raumverwaltung:** Auswahl verfügbarer Konferenzräume nach Verfügbarkeit und Kapazität
- **Direkt beitreten:** In der Terminansicht ist ein "Meeting beitreten"-Button vorhanden (öffnet den Anbieter im Browser oder der nativen App)
- **Barrierefreiheit:** Der "Beitreten"-Button ist per Tastatur erreichbar und hat ein aussagekräftiges `aria-label`

### 11.3 Technische Umsetzung

Jeder Anbieter wird als Plugin mit der Capability `videoconference` implementiert (Plugin-Typ siehe Abschnitt 20.2):

| Crate | API-Basis | Besonderheit |
|---|---|---|
| `adapter-microsoft-graph` (Capability `videoconference`) | Microsoft Graph API (Online Meetings) | Dasselbe Konto, dasselbe Token — kein eigener Adapter |
| `adapter-google` (Capability `videoconference`) | Google Calendar API (conferenceData) | Dasselbe Konto, dasselbe Token — kein eigener Adapter |
| `adapter-webex` | Cisco WebEx Meetings REST API | Eigener OAuth2-Flow |

Teams und Meet teilen das OAuth2-Token des jeweiligen Kalender-Adapters – es ist keine separate Anmeldung nötig, wenn der Nutzer bereits Google Calendar oder Outlook verbunden hat.

---

## 12. Feiertage (per iCal-Abonnement)

Eine eigene Feiertags-API ist nicht vorgesehen. Der `adapter-ical` deckt den Use Case vollständig ab: die User abonnieren einen öffentlichen Feiertags-Feed ihrer Wahl als read-only Kalender und sehen Feiertage in allen Ansichten wie jeden anderen Kalender. Beispiele:

- `https://www.feiertage-deutschland.de/feiertage-de.ics` (alle deutschen Bundesländer)
- `https://www.officeholidays.com/ics/germany` (offizielle Feiertage Deutschland)
- Apple/Google bieten regionale Feiertags-iCals für ~100 Länder

Vorteile gegenüber einer eingebauten API:

- **Keine externe Abhängigkeit** in der Aperio-Binary — der iCal-Adapter ist sowieso vorhanden
- **Frei wählbare Quelle** — User entscheiden selbst, welchen Feed sie vertrauen
- **Mehrere Länder gleichzeitig** funktioniert genauso: ein iCal-Abo pro Land
- **Bundesland-spezifische Feiertage** werden von den meisten Feed-Anbietern bereits getrennt angeboten
- **Caching** geschieht über den existierenden 30-Sekunden-TTL des iCal-Adapters; lokale SQLite-Persistenz pro Abo

Aperio empfiehlt im Account-Dialog optional einen kuratierten Default-Feed pro User-Locale beim ersten Start, der dann nach Wunsch ergänzt oder ersetzt werden kann.

---

## 13. Suche

### 13.1 Suchumfang

Die Suche durchsucht alle lokal gecachten Termine und Aufgaben über alle Konten und Container hinweg. Durchsuchte Felder:

| Feld | Termine | Aufgaben |
|---|---|---|
| Titel | ✅ | ✅ |
| Beschreibung | ✅ | ✅ |
| Ort | ✅ | – |
| Teilnehmer (Name / E-Mail) | ✅ | – |
| Kalender-Name | ✅ | – |
| Aufgabenlisten-Name | – | ✅ |
| Anhänge (Dateiname) | ✅ | – |
| Farb-Label | ✅ | ✅ |

### 13.2 Technische Umsetzung

Die Volltextsuche wird direkt über SQLites eingebaute **FTS5-Engine** (Full-Text Search) realisiert – ohne externe Abhängigkeiten. Separate FTS5-Tabellen für Termine und Aufgaben ermöglichen typenspezifische Suche und Filterung. Felder, die in anderen Tabellen liegen (Kalender-Name, Aufgabenlisten-Name, Farb-Label), werden als denormalisierte Spalten in die FTS-Tabellen gespiegelt und bei Änderungen über Trigger oder Anwendungslogik synchronisiert:

```sql
CREATE VIRTUAL TABLE events_fts USING fts5(
    title,
    description,
    location,
    attendees,
    attachments,    -- Komma-getrennte Dateinamen
    calendar_name,  -- Denormalisiert aus calendars-Tabelle
    color_label,    -- Denormalisiert aus color_labels-Tabelle
    content='events',
    content_rowid='id'
);

CREATE VIRTUAL TABLE tasks_fts USING fts5(
    title,
    description,
    list_name,      -- Denormalisiert aus task_lists-Tabelle
    color_label,    -- Denormalisiert aus color_labels-Tabelle
    content='tasks',
    content_rowid='id'
);
```

Suchanfragen werden als Tauri-Command an das Rust-Backend übergeben und dort gegen beide FTS5-Indizes ausgeführt. Ergebnisse werden zusammengeführt, nach Relevanz (FTS5-Ranking) und Datum sortiert und mit einem Typ-Kennzeichen (Termin / Aufgabe) zurückgegeben.

**Externe Konten (Snapshot-Cache).** Termine und Aufgaben externer Anbieter liegen nicht in den lokalen `events`/`tasks`-Tabellen, sondern im Snapshot-Cache (`cache_events` / `cache_tasks`, Abschnitt CACHE-1). Damit der Suchumfang aus 13.1 („alle lokal gecachten … über alle Konten hinweg") tatsächlich gilt, führen Trigger-gepflegte FTS5-Spiegel (`cache_events_fts` / `cache_tasks_fts`) die Textfelder der Cache-Payloads nach (per `json_extract` beim Schreiben). Der Such-Command fragt beide Hälften mit demselben präparierten Präfix-Query ab und mergt die Treffer; Filter (Kalender/Liste, Zeitraum, Termin-Typ, Aufgaben-Status) wirken auf beiden Seiten identisch.

### 13.3 Bedienung

- Suche aufrufbar per `Ctrl+F` aus jeder Ansicht heraus
- Sucheingabe erscheint als fokussiertes Eingabefeld (kein Seitenwechsel)
- Ergebnisse erscheinen live während der Eingabe (Debounce: 200 ms)
- Ergebnisliste ist per Pfeiltasten navigierbar; `Enter` öffnet das fokussierte Ergebnis (Termin oder Aufgabe), `Escape` schließt die Suche

### 13.4 Filteroptionen

Zusätzlich zur Freitextsuche können Ergebnisse gefiltert werden:

| Filter | Optionen |
|---|---|
| **Zeitraum** | Vergangenheit / Zukunft / Benutzerdefiniert (Von–Bis) |
| **Kalender** | Einzelne oder mehrere Kalender auswählbar (nur bei Filter "Termine" oder "Beide") |
| **Aufgabenliste** | Einzelne oder mehrere Aufgabenlisten auswählbar (nur bei Filter "Aufgaben" oder "Beide") |
| **Typ** | Termine / Aufgaben / Beide |
| **Termintyp** | Einmalig / Wiederkehrend / Ganztags (nur bei Filter "Termine" oder "Beide") |
| **Aufgabenstatus** | Offen / In Bearbeitung / Erledigt (nur bei Filter "Aufgaben" oder "Beide") |

Filter sind per Tastatur erreichbar (`Tab` nach der Sucheingabe) und als `role="group"` mit `aria-label` beschriftet.

### 13.5 Barrierefreiheit

- Sucheingabefeld hat `aria-label="Termine und Aufgaben durchsuchen"` und `role="searchbox"`
- Ergebnisliste hat `role="listbox"`, jeder Treffer `role="option"` mit vollständigem `aria-label` (Typ, Titel, Datum, Container) – z.B. "Termin: Teammeeting, 14. Mai 2025, Kalender: Arbeit" oder "Aufgabe: Bericht schreiben, fällig 15. Mai 2025, Aufgabenliste: Projekte"
- Anzahl der Ergebnisse wird per `aria-live="polite"` angekündigt ("12 Ergebnisse gefunden")
- Keine Ergebnisse: Meldung "Keine Ergebnisse gefunden" wird per `aria-live` angekündigt

---

## 14. Erinnerungen & Benachrichtigungen

### 14.1 Erinnerungstypen

Erinnerungen können sowohl für **Termine** als auch für **Aufgaben** konfiguriert werden. Pro Termin/Aufgabe sind mehrere Erinnerungen möglich:

| Typ | Beschreibung |
|---|---|
| **Zeitbasiert (relativ, Termin)** | X Minuten / Stunden / Tage vor Terminbeginn |
| **Zeitbasiert (relativ, Aufgabe)** | X Minuten / Stunden / Tage vor der Deadline bzw. dem geplanten Tag |
| **Zu Beginn / Bei Fälligkeit** | Genau zum Terminbeginn bzw. zur Fälligkeit (Aufgabe ohne Uhrzeit: 09:00); bei ganztägigen Terminen „Am Tag selbst“ zur Tagesstart-Uhrzeit (`tasks.dayStartTrigger`, standardmäßig 00:00; „Nur beim App-Start“ zählt als 00:00). Gespeichert als relativ mit 0 Minuten, wie jeder Anbieter sie schreibt (RFC 5545 `TRIGGER:PT0S`, Google und Outlook 0 Minuten; Aperio selbst schreibt die gleichwertige Dauer `P0D`); die Editoren zeigen sie als eigene Art (Regel `shared/reminderKinds.ts`) |
| **Nach Beginn / Nach Fälligkeit** | X Minuten / Stunden / Tage nach Terminbeginn; gespeichert als relativ mit negativen Minuten (RFC 5545 ein positiver `TRIGGER`). Angeboten nur, wo es ankommt (unten); bei Aufgaben gezeigt, aber nicht neu angeboten |
| **Vor dem Ende / Zum Ende / Nach dem Ende** | X Minuten / Stunden / Tage vor (oder nach) dem Terminende; eigene Art `relative_to_end` (RFC 5545 `TRIGGER;RELATED=END`). Nur bei Terminen; angeboten werden „Vor dem Ende“ und „Zum Ende“, nur wo es ankommt (unten) |
| **Zeitbasiert (absolut)** | Fester Zeitpunkt (z.B. "12. Mai, 09:00 Uhr") |
| **Beim Öffnen der App** | Erinnerung beim nächsten App-Start nach dem Fälligkeitszeitpunkt, am Handy bei jedem Öffnen (Start und Rückkehr in den Vordergrund; Toni, 2026-11-08), einmal je Gerät (gemerkt in `app_start_rung`, nicht synchronisiert; Aufgaben und ganztägige Termine nach der Wanduhr, damit ein Zonenwechsel nicht noch einmal klingelt). Bei einer Serie, auch einer Aufgaben-Serie, zählt das letzte vergangene Vorkommen: einmal nach jedem, mehrere verpasste ergeben eine. Was länger als 400 Tage zurückliegt, klingelt bei keinem Start mehr. Erledigte und abgebrochene Aufgaben klingeln nicht, auch bei keiner anderen Art (Entscheidungen Toni, 2026-11-08) |
| **E-Mail** | Erinnerung per E-Mail (wo vom jeweiligen Adapter unterstützt) |

Standardwerte für neue Termine und Aufgaben sind global und unabhängig voneinander konfigurierbar (z.B. "Termine: 15 Minuten vorher", "Aufgaben: am Vorabend um 18:00 Uhr"). **Nicht gebaut (Stand 2026-11-09):** Standard-Erinnerungen gibt es nur je Kalender (Einstellungen → Kalender, „Nur in Aperio“ oder „Neuen Terminen angehängt“). Für Aufgaben gibt es keine Standard-Erinnerung am Eintrag, weder global noch je Liste, nur die globalen Tagesstart-Erinnerungen an Fristen (Einstellungen → Aufgaben, je Aufgabe überschreibbar als „Frühe Erinnerung“).

#### Erinnerungen ab dem Ende (2026-11-09)

Eine Erinnerung kann vom **Ende** eines Termins zählen („5 Minuten vor dem Ende“; RFC 5545 `TRIGGER;RELATED=END`, so schreiben sie Thunderbird und Nextcloud). Entschieden mit Toni am 2026-11-09, als eigene Art statt sie auf den Beginn umzurechnen oder unangetastet zu lassen:

- **Gespeichert** als `ReminderKind::RelativeToEnd { minutes_before }`, positiv vor dem Ende, 0 zum Ende, negativ danach. CalDAV liest und schreibt sie als `TRIGGER;RELATED=END`; ein `ACTION:EMAIL` ab dem Ende liest Aperio nicht (seine E-Mail-Erinnerung zählt vom Beginn), er bleibt beim Speichern, wie der Server ihn schrieb. Vorher las CalDAV „5 Minuten vor dem Ende“ als „5 Minuten vor Beginn“ und klingelte dann. Apples „1 Woche vorher“ (`-P1W`) liest CalDAV seither als 7 Tage vorher; vorher zeigte Aperio sie nicht an.
- **Wo sie ankommt**, sagt das Manifest (`reminders.before_end`): CalDAV und iCloud ja, Aperios eigener Speicher ja, Geburtstagskalender nein (ganztägig). Google, Exchange und Outlook zählen nur vom Beginn; ihre Adapter lassen sie weg und schreiben das ins Protokoll. Der Gerätekalender behält gar keine Erinnerungen.
- **Ganztägige Termine:** Das Ende ist die Mitternacht nach dem letzten Tag; ein Termin, dessen Ende gleich dem Beginn gespeichert ist, deckt trotzdem seinen Tag. Ein **Kalender-Standard** ab dem Ende zählt dort in ganzen Tagen, aufgerundet und mindestens einem (`end_default_days`, in den Editoren `allDayEndDefaultMinutes`): „15 Minuten vor dem Ende“ und „Zum Ende“ klingeln am letzten Tag zur Tagesstart-Uhrzeit, nicht am Morgen danach; in einen neuen ganztägigen Termin geschrieben wird daraus „1 Tag vor dem Ende“. Die Editoren zeigen eine ganztägige Zeile ab dem Ende als das, was sie ist („Vor dem Ende“ mit Anzahl, „Zum Ende“, „Nach dem Ende“ mit Anzahl), bieten sie aber nicht neu an.
- **Zwischenspeicher:** Migration 0052 verwirft die gespeicherten externen Termine einmal, weil der Leser `RELATED=END` und Wochen jetzt anders liest; ein Speichern aus dem alten Stand hätte Apples Wochen-Hinweis gelöscht und einen Hinweis vor dem Ende in einen vor Beginn verwandelt.
- **Die Editoren** bieten „Vor dem Ende“ (mit Anzahl und Einheit) und „Zum Ende“ nur bei Terminen mit Uhrzeit an, und nur wo sie ankommen oder die Zeile „Nur in Aperio“ gilt (`beforeEndOffered`). Hat eine angehängte Zeile sie dort trotzdem, fragt das Speichern, ebenso das Verschieben, Kopieren und der Listen-Import (Prüfrunde 5) („Trotzdem speichern?“, `shared/saveAnyway.ts`; Toni, 2026-11-30: Rückfragen statt Hinweissätzen). „Nach dem Ende“ und eine ganztägige Zeile ab dem Ende zeigen sie, wenn ein Termin eine hat, bieten sie aber nicht neu an.
- **Der Planer** rechnet vom Ende jedes Vorkommens und klappt eine Serie weit genug auf, dass ein langes Vorkommen, das vor dem Fenster begann, seine Erinnerung im Fenster behält. Bei einem ganztägigen Termin ist das Ende die Mitternacht nach dem letzten Tag: „1 Stunde vor dem Ende“ klingelt dort um 23:00, „1 Tag vor dem Ende“ am letzten Tag zur Tagesstart-Uhrzeit. Eine Aufgabe hat kein Ende; eine solche Erinnerung klingelt dort nicht.

#### Erinnerungen nach dem Beginn und ganztägige Uhrzeiten (TODO B7 222)

Eine relative Erinnerung mit negativen Minuten liegt **nach** dem Beginn („10 Minuten nach Beginn“; RFC 5545 ein positiver `TRIGGER`). Entschieden mit Toni am 2026-11-07:

- **Die Editoren** (beide Apps, Regeln in `shared/reminderKinds.ts`) bieten „Nach Beginn“ nur, wo es ankommt: der Kalender speichert es, oder die Zeile gilt „Nur in Aperio“ (`afterStartOffered`). Hat eine angehängte Zeile es woanders, etwa aus einem kopierten Termin, fragt das Speichern (ebenso das Verschieben und Kopieren eines Termins, im Dialog wie durch Ziehen, und der Import mehrerer aus einer Datei, je mit „Trotzdem verschieben/kopieren/importieren?“; `eventMoveQuestion`, `remindersQuestion`, Prüfrunde 5), ob der Termin trotzdem so gespeichert werden soll („Trotzdem speichern?“; die Frage nennt, dass „Nur in Aperio“ sie behielte). Ebenso, wo ein Kalender nur eine Erinnerung vor oder zu Beginn behält (`reminders.one_before_start`, Exchange und Outlook): Eine zweite fragt beim Speichern, Verschieben, Kopieren und Listen-Import, ein solcher Standard in den Kalender-Einstellungen vor dem Anhängen. „Nur in Aperio“ nennt nur die Frage des Editors; die anderen Wege haben keine Zeile, an der es sich wählen ließe. Eine ganztägige Zeile (auch eines Geburtstagskalenders) ist ein Tag („Am Tag selbst“, „Tage vorher“, „Tage danach“) und eine Uhrzeit (Tagesstart-Uhrzeit oder eigene), so wie der Planer sie liest (`AllDayReminder`); eine Uhrzeit am Tag selbst und „Tage danach“ liegen nach Mitternacht und gelten wie „Nach Beginn“. Eine neue ganztägige Zeile beginnt mit „Am Tag selbst“ zur Tagesstart-Uhrzeit. Angehängte Standards stehen in einem ganztägigen Termin schon auf ganze Tage gerundet im Editor, wie der Kern sie beim Speichern schreibt.
- **Wo sie ankommt**, sagt das Manifest des Adapters (`reminders.after_start`, standardmäßig `false`): CalDAV und iCloud ja, Aperios eigener Speicher ja, Geburtstagskalender immer (ihre Erinnerungen bleiben in Aperio). Google zählt nur 0 bis 40320 Minuten davor, Exchange und Outlook nichts unter 0; deren Adapter lassen eine solche Erinnerung weg und schreiben das ins Protokoll, statt den ganzen Schreibvorgang scheitern zu lassen. Die Kalenderzeile trägt die Fähigkeit (`CalendarRow.reminder_capabilities`), beide Hosts fragen dieselbe Funktion (`host_core::builtin_adapters::reminder_capabilities_for_account`).
- **Nach dem Terminende** klingelt sie trotzdem, auf beiden Geräten gleich. Das Handy plant sie ohnehin beim System ein; der Desktop holt eine verpasste Erinnerung nach, solange ihr eigener Zeitpunkt (oder das Terminende, wenn es später liegt) höchstens 5 Minuten zurückliegt (`catchup_eligible`).
- **Serien** klappt der Planer über jedes Vorkommen auf, dessen Erinnerung ins Fenster fällt, nicht nur über die, die darin beginnen: Ein schon laufendes Vorkommen behält seine Erinnerung nach Beginn, auch wenn das Handy während des Termins neu plant.
- **Externe Termine und Aufgaben** liest der Desktop-Planer für alle Konten auf einmal vom Server (ein wartendes oder nicht erreichbares Konto aus dem Zwischenspeicher, siehe unten) und hält das Ergebnis ein Aktualisierungs-Intervall lang (siehe §19.8), damit nicht jede Änderung jeden Kalender jedes Kontos neu holt. Gelesen wird nur, wenn der Planer aufwacht, und er schläft bis zu seiner nächsten Erinnerung. Was sich danach ändert, kommt auf zwei Wegen, jeweils als ein Kalender oder eine Liste, die allein neu gelesen und deren Einträge ersetzt werden (`external_calendar_triggers`, `external_task_list_triggers` im Kern, mit derselben Regel wie der volle Durchlauf):
  - **Aperio schreibt selbst** in einen externen Kalender oder eine externe Liste: anlegen, ändern, abhaken, verschieben (beide Seiten), löschen, ein Vorkommen auslassen, auf eine Einladung antworten (eine Absage nimmt den Exchange-Termin aus dem Kalender); auch wenn das Schreiben scheiterte, denn es kann trotzdem angekommen sein. Eine gelöschte Liste verliert ihre Einträge ohne Abfrage, ebenso der Kalender, wenn die gelöschte CalDAV-Sammlung beides war.
  - **Die Aktualisierung externer Daten meldet eine Änderung** beim Anbieter oder von einem anderen Gerät (`cache-updated`, nur bei wirklich geänderten Daten; `external_container_changed`): Sie läuft im Hintergrund im Aktualisierungs-Intervall und wenn eine Ansicht einen Kalender lädt. Geänderte Kontakte machen die Geburtstagskalender neu (ohne Server), eine geänderte Liste der Kalender oder Listen eines Kontos liest alles neu.

  Ein Kalender oder eine Liste, die mehrere Konten mit derselben Id führen (ein geteilter Google-Kalender), wird ganz neu gelesen: Jedes Konto hat dort eigene Erinnerungen, und ein einzelner Weg liest nur eines. Nur der Planer selbst übernimmt, was sich geändert hat; die Erinnerungs-Übersicht liest es für sich und lässt es ihm. Vorher klingelte ein eben gelöschtes Vorkommen weiter, eine eben gesetzte Erinnerung konnte zu spät kommen, und eine beim Anbieter eingetragene erst, wenn der Planer zufällig aufwachte (2026-11-09). Das Löschen eines Kalenders oder einer Liste weckt den Planer, damit keine vorher geplante Erinnerung daraus noch klingelt. Ebenso eine Änderung der Konten mit Adapter (`accounts_changed`, alles neu ohne die verschwundenen): ein gelöschtes Konto, hier oder auf einem anderen Gerät (nach der Sync-Runde und nach Beitreten oder Wiederaufnahme meldet `unregister_removed` dessen Adapter ab; vorher blieb er bis zum nächsten Start, las weiter und klingelte), und ein Plugin, das ab-, ein- oder ausgeschaltet, entfernt oder ersetzt wird (auch ein Update, dessen neue Version scheitert). Ein voller Lesedurchgang, der vor einer solchen Änderung begann (etwa der der Erinnerungs-Übersicht), wird nicht mehr gespeichert, er könnte das verschwundene Konto enthalten. Eine Kontakt-Änderung und ein gelöschtes Adressbuch lesen die Geburtstage neu (`contacts_changed`); lokale Kontakte meldet keine Aktualisierung. Ein externes Adressbuch wird nach dem Schreiben im Hintergrund neu gelesen, seine neuen Geburtstage kommen dann über die Meldung der Aktualisierung. Das Handy hat diesen Speicher nicht: Es liest bei jeder Planung live (außer wartenden und nicht erreichbaren Konten, siehe unten) und plant nach einem gelöschten Konto, einer Kontakt-Änderung und einer Sync-Runde, die Konten entfernte, neu (2026-11-09).
- **Wartende und nicht erreichbare Konten** (1b-1b-5a-2, Toni 2026-12-21): Solange das Tor eine Datenart eines Kontos hält (G1), liest der Planer ihre Kalender oder Listen aus dem Zwischenspeicher statt beim Anbieter, an beiden Geräten, im vollen Durchgang wie beim Neulesen eines einzelnen Kalenders oder einer Liste (`FamilyRead` in `host_core::reminders`). Scheitert ein Lesen, ohne Netz, mit einem Serverfehler oder ausgelastet mit oder ohne Zeit, kommt diese Datenart des Kontos für den Rest des Durchgangs ebenfalls aus dem Zwischenspeicher (Q2). Vorher fielen seine Erinnerungen bis zum nächsten guten Durchgang weg, und das Handy nahm seine geplanten Benachrichtigungen zurück. Was der Zwischenspeicher nie las, klingelt nicht, und ein einzeln neu gelesener Kalender behält dann, was der Planer hat. Welche Aufgaben deine sind, sagt die gemerkte eigene Person (1b-1b-5a-1); ist keine gemerkt, filtert nichts, wie nach einem gescheiterten Nachschlagen. Das Nachschlagen der eigenen Person zählt als Lesen der Aufgaben, und eine gescheiterte Liste der Kalender oder Listen ebenso. Der Planer zählt dabei keine Runde; was er beim Anbieter fragt, sieht der Beobachter des Tors wie jeden Aufruf (1b-1b-3).
- **Ganztägige Termine:** Eine Zahl kann nicht zugleich „1 Stunde vorher“ und „am Vortag um 23:00“ heißen, darum entscheidet die Herkunft (`AllDayReading`, zweite Entscheidung vom 2026-11-07, nachdem die erste „Am Tag selbst um 18:00“ auf den nächsten Tag schob):
  - **Erinnerungen am Termin selbst** (vom iPhone, von Google, aus einem Editor, auch die nur in Aperio gemerkten) zählen genau ab 00:00 des Tages, wie RFC 5545 und jeder andere Kalender sie lesen: „Am Tag des Ereignisses (9:00)“ (`PT9H`) um 9:00, „1 Tag vorher (9:00)“ (`-PT15H`) am Vortag um 9:00, Googles „Am Vortag um 17:00“ um 17:00, „Am Tag selbst um 18:00“ um 18:00, „1 Stunde vorher“ am Vorabend um 23:00.
  - **Kalender-Standards**, die der Planer ergänzt (eine Liste für Termine mit Uhrzeit und ganztägige), zählen in ganzen Tagen, gerundet (12 Stunden → 1 Tag), zur Tagesstart-Uhrzeit: „15 Minuten vorher“ klingelt am Tag selbst, nicht am Vorabend um 23:45 (die Regel vom Juli 2026). Ausnahme Geburtstagskalender: Ihre Standards sind die einzigen Erinnerungen ihrer Termine und werden in Ganztags-Form bearbeitet, sie zählen genau.
  - **Ganze Tage** („1 Tag vorher“, „Am Tag selbst“) klingeln in beiden Fällen zur Tagesstart-Uhrzeit.
  - Die genaue Uhrzeit ist Wanduhrzeit, auch an einem Tag der Zeitumstellung.

> **Hinweis Aufgaben ohne Datum:** Aufgaben im Backlog ohne Deadline oder geplanten Tag erhalten keine zeitbasierten Erinnerungen. Sie erscheinen ausschließlich in der Aufgaben-Ansicht und im Backlog-Panel.

### 14.2 API-Integration: Native Erinnerungen

Wo die Kalender-API eigene Erinnerungsdaten mitliefert, werden diese direkt übernommen und bidirektional synchronisiert:

| Adapter | Native Erinnerungen | Synchronisation |
|---|---|---|
| **Google Calendar** | ✅ Ja – `reminders.overrides` (Popup, E-Mail) + `reminders.useDefault` | Bidirektional |
| **Microsoft Graph (Outlook)** | ✅ Ja – `reminderMinutesBeforeStart` | Bidirektional |
| **Apple iCloud (CalDAV)** | ✅ Ja – `VALARM`-Komponenten im iCal-Standard (RFC 5545) | Bidirektional |
| **Exchange EWS** | ✅ Ja – `ReminderMinutesBeforeStart` | Bidirektional |
| **CalDAV (generisch)** | ✅ Ja – `VALARM` per RFC 5545 | Bidirektional |
| **iCal (.ics)** | ✅ Ja – `VALARM` (lesend) | Nur lesend |

**Apples stummer Hinweis (iCloud, gemessen 2026-11-08 mit iOS 27.2):** Ein iPhone legt den Standardhinweis des Kontos („Standardhinweise“) zu jedem Termin dazu, dem ein VALARM mit `ACTION:NONE` und `TRIGGER;VALUE=DATE-TIME:19760401T005545Z` fehlt, egal wie viele Hinweise er schon hat; der zusätzliche Hinweis lebt nur auf dem Gerät. In eigene Termine schreibt das iPhone diesen stummen Hinweis immer. Daraus folgt:

- **Lesen:** Ein Hinweis mit einer anderen `ACTION` als DISPLAY, AUDIO oder EMAIL (RFC 5545 §3.8.6.1) und jeder an diesem Zeitpunkt (RFC 9074 §8: „zu ignorieren“) ist keine Erinnerung.
- **Speichern:** Ein neu gebautes VEVENT gibt jeden Hinweis, den das Lesen nicht zeigte, als Text des Servers zurück, wie es Einladungen schon taten. Einen sichtbaren Hinweis an diesem Zeitpunkt ohne Ort (so schrieb Aperio den stummen bis 2026-11 zurück, das iPhone zeigte ihn „Zum Ereigniszeitpunkt“) schreibt es wieder als stummen.
- **iCloud:** Jedes Schreiben, das den Inhalt eines Termins sendet, setzt den stummen Hinweis in jedes VEVENT, das weder ihn noch einen von Apple als Standard markierten Hinweis trägt. Das iPhone zeigt dann genau die Erinnerungen aus Aperio, bei einem Termin ohne Erinnerung keine (Entscheidung Toni, 2026-11-08: nur iCloud, auch ohne Erinnerung, bei jedem Speichern; bestehende Termine heilen beim nächsten Speichern). Andere CalDAV-Server bekommen ihn nicht.

Analog dazu werden Aufgaben-Erinnerungen mit den jeweiligen Aufgaben-APIs synchronisiert, wo sie unterstützt werden (Google Tasks, VTODO mit `VALARM`, Vikunja `reminders`, Todoist `due.datetime` – siehe Abschnitt 9.7 für Adapter-Details).

> **Hinweis:** API-seitige Erinnerungen steuern in der Regel den Versand von E-Mail-Benachrichtigungen durch den Anbieter (z.B. Google sendet eine E-Mail). Die lokalen Push-Benachrichtigungen (Abschnitt 14.3) werden davon unabhängig durch die App selbst ausgelöst.

### 14.3 Lokale Push-Benachrichtigungen

Erinnerungen werden als native Systembenachrichtigungen zugestellt – unabhängig davon, ob die App im Vordergrund ist. Unter Windows baut Aperio den Toast seit 2026-11 selbst mit `tauri-winrt-notification` (`src-tauri/src/toast.rs`, wegen des Klicks, siehe „Klicken“ unten); macOS und Linux nutzen `tauri-plugin-notification`.

#### Plattformverhalten

| Plattform | Benachrichtigungs-API | Besonderheiten |
|---|---|---|
| **Windows** | Windows Toast Notifications (WinRT) | Erscheinen nur, wenn eine Startmenü-Verknüpfung die App-Id `com.aperio.app` trägt (siehe unten); dann als Banner und im Benachrichtigungscenter, wo sie bei Nichtbeachtung erhalten bleiben. Keine Erlaubnis-Abfrage |
| **macOS** | `UNUserNotificationCenter` | Erfordert Nutzer-Erlaubnis beim ersten Start |
| **Linux** | `libnotify` / D-Bus | Verhalten abhängig vom Desktop-Environment (GNOME, KDE, etc.) |

#### Windows: Absender-Identität und Startmenü-Eintrag

Gemessen am 2026-10-31 mit Toni auf Windows 11 Insider 26220 (NVDA):

- Jeder Toast geht unter dem Tauri-Identifier `com.aperio.app` hinaus (früher übergab ihn das Plugin 2.3.3 an `CreateToastNotifierWithId`, heute `toast.rs` nach derselben Regel). Liegt die exe in einem Cargo-Ordner `target\debug` oder `target\release`, nimmt Aperio stattdessen die Id von PowerShell: Entwicklungs-Builds erscheinen als „Windows PowerShell“.
- Ohne Registrierung legt Windows jeden Toast ab und zeigt keinen: kein Banner, nichts im Benachrichtigungscenter. Ein Schlüssel `HKCU\Software\Classes\AppUserModelId\<id>` hilft auf diesem Build **nicht**.
- Eine Verknüpfung `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Aperio.lnk` mit `System.AppUserModel.ID = com.aperio.app` ließ den nächsten Toast sofort erscheinen, ohne Neustart. Das ist dieselbe Verknüpfung, die Tauris NSIS-Installer schreibt; eine `ToastActivatorCLSID` trägt sie nicht. An dieser Stelle würden Klicks aus dem Benachrichtigungscenter andocken („Öffnen“, TODO A5).
- Bis 2026-10 registrierte Aperio die Id `Aperio.Calendar` in HKCU und heftete sie an den Prozess (`platform.rs`), in der Annahme, Toasts erbten die Prozess-Id. Sie tun es nicht. Von 2026-10 bis 2026-12 löschte Aperio den alten Schlüssel `HKCU\Software\Classes\AppUserModelId\Aperio.Calendar` beim Start (sein `ShowInSettings` konnte in den Windows-Einstellungen ein zweites „Aperio“ zeigen); die Aufräumrunde 2026-12 hat das entfernt, weil jede Installation, die seither einmal lief, ihn los ist. Aperio heftet den Prozess an `com.aperio.app`, also an dieselbe Id wie der Toast. Das gruppiert nur das Fenster in der Taskleiste mit der Verknüpfung; über den Absender eines Toasts entscheidet es nicht. Entwicklungs-Builds heften nichts an.

**Portabel zuerst** (Entscheidung Toni): Aperio legt die Verknüpfung **nie von selbst** an. Drei Wege führen hinein, alle drei nur unter Windows:

1. **Einstellungen → Allgemein → Windows-Benachrichtigungen**, zwischen Darstellung und Systemstart (§17.5): Erklärung, Zustand, „Benachrichtigungen einrichten“ und „Startmenü-Eintrag entfernen“.
2. **Ein einmaliger Hinweis** „Erinnerungen werden nicht angezeigt“ mit „Benachrichtigungen einrichten“ und „Nicht jetzt“ (Regeln unten).
3. **Der Erststart-Assistent**: Auf einer frischen Instanz, auf der Einrichten nötig ist, steht nach der Sprache und vor dem ersten Konto der Schritt „Erinnerungen unter Windows“; die Schrittanzeige sagt dann „von 4“. Er bietet nur „Benachrichtigungen einrichten“ an, „Weiter“ geht ohne Einrichten weiter. Lässt sich der Zustand beim Start des Assistenten nicht lesen, fehlt der Schritt.

„Einrichten nötig“ heißt: keine Verknüpfung, oder eine namens Aperio ohne unsere Id (fremd). Nur in diesen beiden Zuständen verbirgt Windows die Erinnerungen, und nur dort erscheinen Hinweis und Assistenten-Schritt.

**Reparatur beim Start**: Zeigt unsere Verknüpfung auf eine andere exe (Ordner verschoben, oder zuletzt lief eine andere Kopie), richtet Aperio sie beim Start auf sich selbst, auf einem eigenen Thread (COM). Eine fehlende Verknüpfung legt der Start **nie** an, eine fremde fasst er nie an, Entwicklungs-Builds ändern nichts. Ein gescheitertes Umschreiben wird protokolliert, der Zustand bleibt. Zwei Pfade gelten als dieselbe exe, wenn das Dateisystem sie gleich auflöst; existiert einer nicht mehr, werden sie als Windows-Text verglichen (Trenner vereinheitlicht, ohne Groß- und Kleinschreibung).

**Schreiben**: Eine vorhandene eigene Verknüpfung wird geöffnet statt ersetzt, sodass ein Tastenkürzel, das der Nutzer darauf gesetzt hat, erhalten bleibt. Eine fremde wird beim Einrichten ganz neu geschrieben, ohne ihre Argumente und ihr Symbol; eine Datei, die die Shell nicht als Verknüpfung lesen kann, gilt als fremd. Gesetzt werden Ziel, Arbeitsordner und `System.AppUserModel.ID` (als `VT_LPWSTR`); danach wird zurückgelesen, und alles außer „eingerichtet“ ist ein Fehler.

**Der Hinweis**:

- Die erste Erinnerung eines App-Starts, die feuert, während Einrichten nötig ist, löst ihn aus. Feuert sie, bevor der Zustand bekannt ist (eine Erinnerung gleich beim Start), zählt sie, sobald der Zustand da ist.
- **Einmal pro App-Start**, nur im Speicher; gespeichert wird nichts. Nach einem Neustart kann er wiederkommen. Entfernen in den Einstellungen und Überspringen im Assistenten bringen ihn **nicht** zum Schweigen.
- Er öffnet erst, wenn Aperios Fenster den Fokus hat (nach einem Autostart liegt Aperio verborgen im Infobereich, und NVDA liest einen Dialog nur im fokussierten Fenster), kein anderer Dialog offen ist (der Stapel zeigt nur seinen obersten Rahmen; ein Dialog über einem Editor würde dessen Eingaben verwerfen), auch kein eigener Dialog einer Ansicht und kein Eingabefeld in Benutzung (das Umbenennen in der Seitenleiste speichert beim Verlassen; geprüft bei jedem Fokuswechsel), und der Zustand, unmittelbar vorher neu von der Platte gelesen, das Einrichten noch verlangt. Sonst wartet er.
- Wird eingerichtet, während er wartet, entfällt er. „Nicht jetzt“ schließt ihn. Während das Einrichten läuft, tun Escape und „Nicht jetzt“ nichts; Erfolg schließt ihn, ein Fehler lässt ihn mit der Meldung offen.
- Ersatz für die verlorene Erinnerung selbst gibt es in der App **nicht**.

**Code**: `src-tauri/src/notification_shortcut.rs` (Zustände, Befehle `notification_shortcut_*`, Reparatur beim Start, Regeln des Hinweises in `HintGate`), `src-tauri/src/notification_shortcut/win.rs` (die `.lnk` lesen und schreiben über `IShellLinkW`, `IPersistFile` und `IPropertyStore`), `src-tauri/src/platform.rs` (Prozess-Id, die Regel für Entwicklungs-Builds `toasts_use_powershell_id`). Oberfläche: `NotificationShortcutSection.tsx`, `NotificationShortcutHintChecker.tsx`, `NotificationShortcutHintDialog.tsx`, `FirstLaunchWizardDialog.tsx`.

**Handy**: Dort entscheidet die Berechtigung des Betriebssystems. `Einstellungen → Allgemein → Benachrichtigungstöne` zeigt, ob sie erteilt ist (erlaubt; noch nicht erlaubt; nicht erlaubt, nur die Systemeinstellungen können es erlauben; nicht prüfbar), mit „Benachrichtigungen erlauben“ (fragt das Betriebssystem; ein Ja plant die Erinnerungen sofort ein) oder sonst „Systemeinstellungen öffnen“. Neu gelesen, wenn der Bildschirm sichtbar wird und wenn die App in den Vordergrund zurückkehrt (`mobile/src/state/notificationPermission.ts`).

**Antippen (Handy, gebaut).** Ein Tipp auf eine Erinnerung öffnet ihren Termin oder ihre Aufgabe, ein Tipp auf die Tageswechsel-Benachrichtigung die Tageswechsel-Übersicht, auch wenn sie heute schon lief. Ein Serientermin öffnet das Vorkommen der Erinnerung ohne Vorab-Frage (Toni, 2026-11-07); der Umfang bleibt im Editor wählbar. Eine Einzeländerung öffnet sich selbst, die Einladung eines anderen als Serie, wie aus dem Kalender, aber mit den Zeiten des Vorkommens (`shownOccurrence`; nur angezeigt, denn ihr Speichern schreibt nur die Erinnerungen). Jeder Tipp öffnet einen eigenen Editor, auch wenn schon einer offen ist, und schließt eine offene Tageswechsel-Übersicht vorher. Was die Benachrichtigung trägt und was ein Tipp daraus liest, steht an einer Stelle (`shared/reminderTap.ts`); geöffnet wird erst nach dem Entsperren, weil Editor und Übersicht über der Sperre lägen (`mobile/src/reminders/ReminderTapRouter.tsx`).

**Klicken (Desktop, Stufe 1 gebaut, 2026-11-09).** Dieselbe Regel, dieselben Daten: Unter Windows baut Aperio den Toast selbst mit `tauri-winrt-notification` (die Kiste unter dem Plugin; das Plugin 2.3.3 hat am Desktop keinen Klick-Haken) und hängt einen `Activated`-Handler an (`src-tauri/src/toast.rs`). Er zeigt das Fenster, legt die Daten ab (`ReminderTapState`, einmal abholbar, damit ein Neuladen nichts erneut öffnet) und meldet `reminder-tap`; Rust schreibt dieselben Schlüssel wie das Handy (`Trigger::tap_data`, festgehalten in `shared/contracts/reminderTap.json` für beide Sprachen). Die Seite (`ReminderTapListener.tsx`) öffnet erst, wenn das Fenster den Fokus hat und die Kalender gelistet sind, und nur, wenn nichts den Nutzer hält: Der Stapel zeigt nur seinen obersten Rahmen, ein Editor darunter verlöre seine Eingaben. Dann wartet der Klick, sagt das einmal an und öffnet nach dem Schließen; hält ihn ein Eingabefeld (das Umbenennen in der Seitenleiste speichert beim Verlassen), nennt die Ansage das Feld statt eines Dialogs, den es nicht gibt. Über der Erinnerungs-Übersicht und der Tageswechsel-Übersicht öffnet er sofort, darüber; beide kommen nach dem Schließen zurück. Anders als am Handy wird die Tageswechsel-Übersicht nicht ersetzt: Sie kann im verborgenen Fenster aufgegangen sein oder während der Klick wartete, ungehört, und wäre dann für den Tag verloren. Öffnet ein Klick die Übersicht, während der stille Übertrag noch schreibt, ist dessen eigenes Öffnen damit verbraucht (`DayStartReviewChecker`), sonst käme sie nach dem Schließen ein zweites Mal. Was öffnet, entscheidet `resolveReminderTap` (`src/state/reminderTapTarget.ts`) mit `eventTapParams`: das Vorkommen einer eigenen Serie ohne Vorab-Frage (der Umfang als Feld im Editor), eine Einzeländerung mit Umfang „dieses Vorkommen“, die Einladung eines anderen als Serie mit den Zeiten des Vorkommens (`shownOccurrence` im `EventDialog`, nur solange sie gesperrt ist), ein Geburtstag aus seinem Kalender (er hat keine Zeile, die man per Id liest), eine Aufgabe einer externen Liste aus ihrer Liste. Ein Vorkommen, das die Serie nicht mehr hat (gelöscht, abgeschnitten; `seriesHasOccurrence`, wie die Ansichten es ausdehnen), gilt als nicht gefunden: Die Erinnerung kann es überleben, und gespeichert käme es zurück. Am Handy ebenso. Was nicht gefunden wird, wird angesagt; nie öffnet an seiner Stelle ein Editor für einen neuen Eintrag, wie es die Erinnerungs-Übersicht früher tat. Eingabe in der Übersicht geht denselben Weg, am Handy ebenso (`mobile/src/reminders/tapParams.ts`). Ton, Dauer (kurz) und Id (PowerShells bei einem Entwicklungs-Build) entsprechen dem, was notify-rust vorher tat; ein stummer Toast muss `None` ausdrücklich setzen, sonst spielt Windows seinen Standardton. macOS und Linux behalten das Plugin; ein Klick dort öffnet noch nichts.

Stufe 1 erreicht nur Klicks auf das Banner, solange Aperio läuft. Ein Klick im Benachrichtigungscenter (Win+N), nachdem das Banner verschwunden ist, und jeder Klick nach dem Beenden kommen ohne COM-Aktivator nicht an (Stufe 2, TODO A5): `ToastActivatorCLSID` an der Verknüpfung, `HKCU\Software\Classes\CLSID\{…}\LocalServer32`, `launch`-Daten im Toast.

#### Benachrichtigungsinhalt (Beispiel Termin)

```
┌─────────────────────────────────────┐
│ 🔔  Aperio                          │
│ Teammeeting in 15 Minuten           │
│ 10:00–11:00 Uhr · Raum 3.12         │
│ [Öffnen]  [Snooze: 5 Min]           │
└─────────────────────────────────────┘
```

#### Benachrichtigungsinhalt (Beispiel Aufgabe)

```
┌─────────────────────────────────────┐
│ ✅  Aperio – Aufgabe                │
│ Bericht schreiben                   │
│ Fällig morgen, 17:00 Uhr            │
│ [Öffnen]  [Erledigt]  [Snooze]      │
└─────────────────────────────────────┘
```

- **Titel:** Termin- oder Aufgabenname
- **Untertitel:** Bei Terminen Zeitangabe + Ort; bei Aufgaben Fälligkeitsangabe (z.B. "Fällig morgen, 17:00 Uhr" oder "Geplant für heute")
- **Aktionen:** "Öffnen" (springt zum Termin/zur Aufgabe in der App), "Snooze" (konfigurierbare Snooze-Dauer); bei Aufgaben zusätzlich "Erledigt" (markiert die Aufgabe direkt als abgeschlossen). **Geplant, nicht gebaut** (TODO A5): Die Mitteilungen haben noch keine Knöpfe. Gebaut ist der Klick auf die Mitteilung selbst (oben; Windows-Banner und Handy), der öffnet, worum es geht.
- Screen Reader lesen den Benachrichtigungsinhalt vollständig vor (plattformseitig gewährleistet)

#### Ganztägige Termine sagen keine Uhrzeit — und wie der Host an Wörter kommt

Ein ganztägiger Termin beginnt um **lokale Mitternacht**. Der Untertitel wurde
aber für jeden Termin als `%H:%M` gebaut, also sagte der Desktop bei einem
Geburtstag „00:00" — eine Uhrzeit, die niemand gesetzt hat und die der Termin
nicht besitzt. Für einen Screenreader-Nutzer ist das keine Kleinigkeit: die
Benachrichtigung ist der ganze Kanal. Mobile sagt seit jeher „Ganztägig", und
sein `notificationBody` benennt den Desktop-Fehler im eigenen Kommentar.

Die Daten lagen bereit: `Trigger` trägt `all_day`, `start` und
`relevant_until`, und der Doc-Kommentar an `start` sagt wörtlich, dass sie
existieren, damit eine Benachrichtigung „Ganztägig · 24. Juni bis 26. Juni"
sagen kann. Es fehlten nur die **Wörter**.

**Der Host hat kein i18n**, und Erinnerungen feuern aus Rust — nach Zeitplan,
auch bei geschlossenem Fenster. Die Oberfläche kann also nicht selbst
übersetzen. Deshalb wird nach unten geschoben, genau wie bei den
Tray-Beschriftungen (`set_tray_labels`) und wie bei den ausgeblendeten
Kalendern im selben Scheduler (`set_hidden_calendars`): `set_reminder_labels`
reicht die Formulierungen hinunter, sobald i18n bereit ist, und bei jedem
Sprachwechsel erneut.

Mitgeschickt werden auch die **Monatsnamen** — aus `Intl`, derselben Quelle,
die der mobile Scheduler benutzt, damit beide Oberflächen den Juni gleich
buchstabieren — und die **Reihenfolge** von Tag und Monat als eigener
Schlüssel: „24. Juni" gegen „June 24" ist dieselbe Angabe in zwei Anordnungen,
und sie im Host abzuleiten hieße, dort eine Datums-Bibliothek und eine zweite
Antwort auf „welche Sprache ist das" zu halten.

Solange nichts heruntergeschoben wurde — die ersten Sekunden nach dem Start —
bekommt eine ganztägige Erinnerung **gar keinen Untertitel**. Weniger sagen ist
besser als etwas Falsches sagen. Die Uhrzeit eines **getakteten** Termins
braucht keine Wörter und wird deshalb weiterhin im Host gebaut, ohne auf
irgendetwas zu warten.

### 14.4 Sound-Konfiguration

Benachrichtigungssounds sind **hierarchisch konfigurierbar** – von der globalen Ebene bis zum einzelnen Termin bzw. zur einzelnen Aufgabe:

```
Globale Einstellung (App-Standard)
        │
        ▼
Container-Ebene: Kalender oder Aufgabenliste (überschreibt Global)
        │
        ▼
Termin- oder Aufgaben-Ebene (überschreibt Container)
        │
        ▼
Erinnerungs-Ebene: einzelner Alarm (überschreibt alle obigen)
```

> **Hinweis zu wiederkehrenden Terminen/Aufgaben:** Es gibt keine separate Serien-Ebene. Der Termin-/Aufgaben-Override ist auf die **Serien-ID** geschlüsselt (`sound.item.{seriesId}`) und gilt damit für alle Instanzen. Eine wiederkehrende Aufgabe ist eine **Task-Vorlage** (`Task` mit `recurrence`-Feld); ihr Override gilt für alle daraus erzeugten Instanzen.

> **Status:** Implementiert — Auflösung, Wiedergabe (inkl. eigener Dateien) und die komplette UI (global, Container, Termin/Aufgabe, Erinnerung) sind vorhanden.

#### Ebenen im Detail

| Ebene | Konfigurierbar? | Sync mit API | Speicherort |
|---|---|---|---|
| **Global (App-Standard)** | ✅ Ja | ❌ Nein (keine API) | `user_prefs` → `sound.global` → Event Log Sync |
| **Container (Kalender / Aufgabenliste)** | ✅ Ja | ❌ Nein (nicht in APIs vorgesehen) | `user_prefs` → `sound.calendar.{id}` / `sound.tasklist.{id}` → Event Log Sync |
| **Termin / Aufgabe** | ✅ Ja | ❌ Nein | `user_prefs` → `sound.item.{id}` (Serien-ID bei Serien) → Event Log Sync |
| **Erinnerung** (einzelner Alarm) | ✅ Ja | ❌ Nein | im `Reminder`-Objekt (`Reminder.sound`) → Event Log Sync |

Da keiner der Adapter (Kalender, Aufgaben, Kontakte) Sound-Konfigurationen in seinen APIs unterstützt, werden Sound-Einstellungen **nicht** mit externen Diensten synchronisiert. Sie werden jedoch über das **Event Log (Abschnitt 19)** zwischen den eigenen Geräten synchronisiert – inklusive der zugehörigen Audiodateien (Abschnitt 19.2.2). Jedes Gerät hat damit dieselbe Sound-Konfiguration, ohne dass externe Anbieter davon wissen.

#### Speicher-Modell (einheitlich)

Alle Override-Ebenen außer der Erinnerungs-Ebene liegen einheitlich in `user_prefs` unter dem Prefix `sound.` (steht in der Sync-Whitelist, Abschnitt 19.2.1). Das funktioniert identisch für **lokale und externe** Kalender/Items und überlebt einen Cache-Refresh. Die Erinnerungs-Ebene steckt im jeweiligen `Reminder`-Objekt. Die cal-core-Felder `Event.sound`/`Task.sound` bleiben für lokale Adapter und Vorwärtskompatibilität erhalten, sind aber **nicht** die Auflösungsquelle. (Die Traits `Reminderable`/`Container`, die sie einst lasen, rief niemand; die Aufräumrunde 2026-12 hat sie entfernt.)

#### Vererbungslogik

Der Reminder-Scheduler lädt einmal pro Scan einen `SoundPrefs`-Snapshot aller `sound.*`-Prefs (vor dem Sperren der DB-Verbindung — `std::sync::Mutex` ist nicht reentrant) und löst pro ausgelöster Erinnerung auf, spezifischste Ebene zuerst:

```
reminder.sound
  ?? prefs["sound.item.{itemId}"]
  ?? prefs["sound.item.{seriesId}"]    // Einzeländerung {seriesId}::rid::{slot} ohne eigenen Ton (216)
  ?? prefs["sound.{calendar|tasklist}.{containerId}"]
  ?? prefs["sound.global"]
  ?? System            // SoundConfig::default()
```

#### Sound-Optionen

- **Systemsound** (Standard): Plattformeigener Benachrichtigungssound (das OS spielt ihn)
- **Kein Sound:** Stille Benachrichtigung (nur visuell)
- **Benutzerdefiniert:** Eigene Audiodatei (`.mp3`, `.ogg`, `.wav`, `.m4a`, `.aac`, `.flac`, ≤ 5 MB), inhaltsadressiert per SHA-256

> **Lautstärke:** Eine app-eigene Lautstärkeregelung gibt es bewusst **nicht** — Windows und macOS bieten einen System-Mixer pro Anwendung. Das `volume`-Feld bleibt im Modell erhalten (Vorwärtskompatibilität), wird aber nicht angezeigt oder angewandt.

#### Wiedergabe

Ein Toast kann nur einen **benannten System-Ton** oder Stille auslösen, keine beliebige Datei. Unter Windows reicht `toast.rs` den Namen so an `tauri-winrt-notification` weiter, wie es vorher `notify-rust` tat: ohne Namen `<audio silent="true"/>`, **ohne Namen ist der Toast stumm**. Ein neuer `Toast` ohne `.sound(…)` spielte dagegen den Standardton, darum setzt `toast.rs` den Ton immer ausdrücklich. Nur der exakte Name `"Default"` wird zu `Sound::Default` (`tauri-winrt-notification`), der das Audio-Element weglässt, sodass Windows seinen eigenen Benachrichtigungston spielt. Bis 2026-10 war deshalb jede Aperio-Benachrichtigung unter Windows stumm, „Systemsound“ eingeschlossen. Die Regel steht einmal in `src-tauri/src/os_notification.rs` (`reminder_sound_name`):

| Quelle | Verhalten |
|---|---|
| Systemsound | OS-Standardton + visuell; unter Windows mit `.sound("Default")` |
| Kein Sound | stille Benachrichtigung, nur visuell (kein Ton-Name) |
| Benutzerdefiniert | stille Benachrichtigung (kein Ton-Name) **+** Datei wird selbst per `rodio` auf einem dauerhaften, dedizierten Audio-Thread abgespielt |

`.silent()` des Plugins wird nicht benutzt: Es wirkt nur unter iOS. Den Namen `"Default"` setzt Aperio nur unter Windows, denn macOS liest einen Namen als Ton-Datei (`mac-notification-sys`); dort ist das Verhalten unverändert. Nach dem Code ist „Systemsound“ auch unter macOS stumm, weil dort ohne Namen ein leerer Ton hinausgeht und nur der exakte Name `"NSUserNotificationDefaultSoundName"` den Standardton spielt (offen, TODO B7). Die Benachrichtigungen, die die Oberfläche selbst schickt (Tagesstart-Übersicht, Sync-Konflikte, `src/state/notify.ts`), laufen über den Backend-Befehl `notify_system` statt über den JavaScript-Aufruf des Plugins und bekommen so denselben Systemton. Die Kommentare in `src-tauri/src/os_notification.rs` und `src-tauri/src/platform.rs` nennen die Versionen, deren Code gelesen wurde (tauri-plugin-notification 2.3.3, notify-rust 4.17, tauri-winrt-notification 0.7.2); nach einem Update ist er neu zu lesen. Ein Test prüft den exakten Namen `"Default"` gegen den Parser von `tauri-winrt-notification`.

Fehlt eine referenzierte Custom-Datei lokal, fällt die Wiedergabe auf den Systemsound zurück (kein Absturz, keine stille Erinnerung; unter Windows ebenfalls `"Default"`). Custom-Dateien liegen unter `<data_dir>/assets/sounds/<hash>.<ext>` und werden über den Asset-Store (Abschnitt 19.2.2 / 19.11.7) zwischen Geräten synchronisiert; der Asset-Push erfasst dabei auch nur über `user_prefs` referenzierte Hashes.

#### Sonderfälle

- **Nicht stören / Fokus-Modus:** Die App respektiert die plattformseitigen "Nicht stören"-Einstellungen (Windows Fokus-Assistent, macOS Fokus-Modi)
- **Terminserie / wiederkehrende Aufgabe:** Bei Terminserien gilt die Sound-Einstellung für die gesamte Serie, kann aber für einzelne Instanzen überschrieben werden. Bei wiederkehrenden Aufgaben (Vorlagen-Modell, siehe Abschnitt 9.6) gilt die Sound-Einstellung der Vorlage für alle daraus erzeugten Instanzen
- **Mehrere Erinnerungen pro Termin oder Aufgabe:** Jede Erinnerung kann einen eigenen Sound haben

### 14.5 Snooze-Funktion

**Geplant, nicht gebaut** (TODO A5): Eine ausgelöste Erinnerung lässt sich noch nicht schlummern. Gebaut ist nur „Später erinnern“ der Tagesstart-Übersicht, das sie für vier Stunden zurückstellt.

- Snooze-Optionen: 5 Min, 10 Min, 15 Min, 30 Min, 1 Std (konfigurierbar)
- Snooze ist ausschließlich lokal – es wird kein neuer API-seitiger Alarm gesetzt
- Maximale Snooze-Anzahl pro Erinnerung konfigurierbar (Standard: unbegrenzt)

### 14.6 Barrierefreiheit

- Alle Benachrichtigungen werden von Screen Readern plattformseitig vorgelesen, unter Windows aber erst, wenn Windows den Toast auch zeigt: Ohne Startmenü-Eintrag (§14.3) liest NVDA nichts, weil nichts erscheint
- Der Hinweis „Erinnerungen werden nicht angezeigt“ (§14.3) öffnet mit dem Fokus auf seiner Erklärung, damit NVDA den Grund vor den Knöpfen liest; `Tab` führt zu „Benachrichtigungen einrichten“, dann zu „Nicht jetzt“. Er öffnet nur im fokussierten Fenster und auf leerem Dialog-Stapel. Erfolg und Entfernen in den Einstellungen werden einmal angesagt, ein Fehler steht als eine Alert-Zeile da
- Die Snooze- und Öffnen-Aktionen sind per Tastatur erreichbar (plattformseitig), sobald es sie gibt (§14.5, TODO A5). In Aperios Fenster wird eine ausgelöste Erinnerung nicht noch einmal angesagt; sie kommt nur als Mitteilung des Betriebssystems
- In der App selbst gibt es eine **Erinnerungs-Übersicht** (zugänglich per `Ctrl+Shift+R`): eine chronologische Liste aller anstehenden und vergangenen Erinnerungen, vollständig tastaturnavigierbar

### 14.7 Live-Aktivitäten (Handy, gebaut)

Vom Auslösen der letzten Erinnerung eines Termins bis zu seinem Ende zeigt das Handy Titel, Zeit, Ort und Anschlusstermin dauerhaft: auf iOS als Live-Aktivität (Sperrbildschirm, Dynamic Island), auf Android als laufende Benachrichtigung, ab Android 16 hervorgehoben. Die letzte Erinnerung wird dabei selbst zur Aktivität. Die Regel liegt im Kern. Entwurf, Entscheidungen und Stufen: [DESIGN-live-activities.md](DESIGN-live-activities.md).

---

## 15. Native Desktop-Erfahrung & Tastaturkürzel

### 15.1 Designprinzip: "Native First"

Das Ziel ist, dass sich die App trotz WebView-Basis **nicht wie eine Webseite anfühlt** – sondern wie eine native Desktop-Anwendung. Synology DSM 7 ist hierfür ein treffendes Referenzbeispiel: konsequente Fenster-Metaphern, sofortige Reaktionen, kein sichtbares Browser-Verhalten, und – besonders wichtig für Screen-Reader-Nutzer – dauerhafter Fokus-Modus ohne unerwünschte Moduswechsel.

Die beiden Kernmaßnahmen für das native Gefühl sind:

1. **`role="application"` auf dem Root-Element** (Abschnitt 3.2.1): NVDA und andere Screen Reader bleiben dauerhaft im Fokus-Modus – kein Wechsel in den Browse-Modus, kein Buchstaben-als-Schnellnavigation-Verhalten
2. **Konsequente Unterdrückung von Browser-Verhalten** (Abschnitt 15.2): Kein Kontextmenü des Browsers, keine Textauswahl auf nicht-editierbaren Elementen, keine Überscroll-Effekte

Die folgenden Maßnahmen werden systematisch umgesetzt:

### 15.2 Unterdrückung von Browser-Verhalten

Alle typischen "das ist eine Webseite"-Signale werden aktiv deaktiviert:

| Verhalten | Maßnahme |
|---|---|
| Textauswahl per Maus | Deaktiviert via `user-select: none` auf allen nicht-editierbaren Elementen |
| Kontextmenü des Browsers | Deaktiviert (`contextmenu`-Event abgefangen); stattdessen eigenes natives Kontextmenü |
| Drag-to-scroll (Browser-nativ) | Deaktiviert; eigenes Drag-Verhalten für Termine und Aufgaben implementiert |
| `Ctrl+R` / `F5` (Seitenreload) | Browser-Reload abgefangen, auch in Textfeldern; `F5` aktualisiert stattdessen die externen Daten (siehe Abschnitt 15.7), `Ctrl+R` ist ohne Funktion |
| `Ctrl+U` (Seitenquelltext) | Abgefangen und deaktiviert |
| Eingabe-Caret in nicht-editierbaren Bereichen | Unterdrückt via `cursor: default` |
| Überscroll-Effekte (Bounce/Glow) | Deaktiviert via `overscroll-behavior: none` |
| Linkfarben / Unterstreichungen | Nur wo semantisch korrekt, kein Browser-Standard-Styling |

### 15.3 Natives Fenstermanagement

Tauri ermöglicht vollständige Kontrolle über die Titelleiste und das Fensterverhalten:

- **Benutzerdefinierte Titelleiste:** Native Fensterdekorationen werden durch eine eigene, plattformkonsistente Titelleiste ersetzt (Tauri `decorations: false` + eigene Titelleisten-Komponente)
- **Fenster verschieben:** Titelleiste ist per `data-tauri-drag-region` als Drag-Bereich registriert
- **Minimieren / Maximieren / Schließen:** Eigene Schaltflächen, die plattformspezifisch positioniert sind (rechts unter Windows/Linux, links unter macOS)
- **Fensterstatus merken:** Größe und Position werden beim Schließen gespeichert und beim nächsten Start wiederhergestellt (lokal in `app_config.json`)

### 15.4 Interaktionsqualität

Diese Maßnahmen sorgen für unmittelbares, "schnappiges" Feedback:

| Aspekt | Umsetzung |
|---|---|
| **Animationen** | Kurz und zweckorientiert (max. 150 ms); keine langen Fade-Ins; `prefers-reduced-motion` wird respektiert (Animationen dann deaktiviert) |
| **Hover-Zustände** | Sofortig (kein Delay), konsistent auf allen interaktiven Elementen |
| **Fokus-Indikatoren** | Gut sichtbarer Fokusring (kein Browser-Standard, sondern eigenes Design), nie deaktiviert |
| **Ladezeiten** | UI-Elemente werden sofort aus dem lokalen Cache gerendert; kein Warten auf Netzwerkantworten beim Start |
| **Scrollverhalten** | `scroll-behavior: auto` (kein "smooth scroll" außer bei expliziter Nutzeraktion) |
| **Cursor** | Kontextsensitiv: `default`, `pointer`, `text`, `grab`, `grabbing`, `not-allowed` je nach Element und Zustand |

### 15.5 Natives Kontextmenü

Rechtsklick (oder `Shift+F10` / `Kontextmenü-Taste`) öffnet ein kontextsensitives Menü, das über Tauris `tauri-plugin-menu` als echtes natives Betriebssystem-Menü gerendert wird – nicht als HTML-Dropdown:

| Kontext | Menüeinträge |
|---|---|
| **Klick auf Termin** | Öffnen, Bearbeiten, Duplizieren, In Kalender verschieben, In Kalender kopieren, Löschen |
| **Klick auf Aufgabe** | Öffnen, Bearbeiten, Als erledigt markieren, Datum ändern, In Liste verschieben, In Liste kopieren, In Backlog zurück, Löschen |
| **Klick auf leeren Zeitslot** | Neuer Termin um diese Zeit, Neue Aufgabe für diesen Tag |
| **Klick auf Kalender (Sidebar)** | Kalender bearbeiten, Farbe ändern, Ein-/Ausblenden, Abonnement aktualisieren |
| **Klick auf Aufgabenliste (Sidebar)** | Liste bearbeiten, Farbe ändern, Ein-/Ausblenden, Sync aktualisieren |
| **Klick auf Titelleiste** | Minimieren, Maximieren, Schließen |

### 15.6 Drag & Drop

Termine und Aufgaben können per Maus verschoben und in ihren Eigenschaften angepasst werden:

#### Termine

| Aktion | Verhalten |
|---|---|
| **Termin ziehen** | Termin auf neuen Zeitslot oder neuen Tag ziehen; Zielzeit wird als Tooltip angezeigt |
| **Unterkante ziehen** | Endzeitpunkt des Termins anpassen |
| **Auf anderen Kalender ziehen** (Sidebar) | Termin in anderen Kalender verschieben (löst Bestätigungs-Dialog aus); mit gedrückter `Strg`/`Cmd`-Taste: kopieren |
| **Abbrechen** | `Escape` während des Ziehens bricht die Aktion ab |

#### Aufgaben

| Aktion | Verhalten |
|---|---|
| **Aufgabe auf Tag ziehen** | Setzt das geplante Datum der Aufgabe (aus dem Backlog auf einen Kalendertag) |
| **Aufgabe auf andere Aufgabenliste ziehen** (Sidebar) | Aufgabe in andere Liste verschieben; mit gedrückter `Strg`/`Cmd`-Taste: kopieren |
| **Aufgabe in der Aufgaben-Ansicht ziehen** | Neu-Sortieren innerhalb einer Liste (manuelle Reihenfolge) |
| **Abbrechen** | `Escape` während des Ziehens bricht die Aktion ab |

Für Tastatur- und Screen-Reader-Nutzer stehen Verschieben, Kopieren und Sortieren alternativ über Kontextmenü und Bearbeitungsdialog zur Verfügung (Drag & Drop ist keine Pflicht-Interaktion).

### 15.7 Vollständige Tastaturkürzel-Referenz

Alle Kürzel sind individuell umbelegbar (siehe Abschnitt 15.10), um Konflikte mit Screen-Reader-Belegungen zu vermeiden. Die folgende Tabelle zeigt die Standardbelegung:

#### Navigation

| Kürzel | Aktion |
|---|---|
| `Ctrl+T` | Zur heutigen Ansicht springen |
| `Ctrl+←` | Vorherige Periode (Tag / Woche / Monat je nach Ansicht) |
| `Ctrl+→` | Nächste Periode |
| `Ctrl+1` | Tagesansicht |
| `Ctrl+2` | Wochenansicht |
| `Ctrl+3` | Monatsansicht |
| `Ctrl+4` | Jahresansicht |
| `Ctrl+5` | Agenda-Ansicht |
| `Ctrl+6` | Aufgaben-Ansicht |
| `Ctrl+7` | Kontakte-Ansicht |
| `K` | Kalenderwoche mit ihren Tagen ansagen (Tages-, Wochen-, Monats-, Jahres- und Agendaansicht, §5.2) |
| `F6` / `Ctrl+Tab` | Zwischen Hauptbereichen wechseln (Sidebar → aktive Ansicht → Backlog → Ansicht), mit Shift rückwärts |

#### Termine

| Kürzel | Aktion |
|---|---|
| `Ctrl+N` | Termin schnell anlegen (Quick-Add-Dialog) |
| `Ctrl+Shift+N` | Neuer Termin (vollständiges Formular) |
| `Enter` / `Space` | Fokussierten Termin öffnen |
| `Ctrl+E` | Fokussierten Termin bearbeiten |
| `Ctrl+D` | Fokussierten Termin duplizieren |
| `Delete` / `Backspace` | Fokussierten Termin löschen (mit Bestätigungs-Dialog) |
| `Shift+M` | Fokussierten Termin in anderen Kalender verschieben/kopieren |
| `Escape` | Dialog schließen / Aktion abbrechen |

#### App-Funktionen

| Kürzel | Aktion |
|---|---|
| `Ctrl+F` | Suche öffnen |
| `F5` | Externe Daten aktualisieren (Kalender, Aufgaben, Kontakte), wie der Knopf in der Symbolleiste (Toni, 2026-12-27) |
| `Ctrl+Shift+R` | Erinnerungs-Übersicht öffnen |
| `Ctrl+,` | Einstellungen öffnen |
| `Ctrl+H` | Tastaturkürzel-Übersicht anzeigen (`Ctrl+/` auf macOS, da `Cmd+H` Fenster versteckt) |
| `Ctrl+Q` | App beenden |

#### Aufgaben

| Kürzel | Aktion |
|---|---|
| `Alt+N` | Aufgabe schnell anlegen (Quick-Add-Dialog); aus Tages-, Wochen-, Monats- oder Agendaansicht auf dem dort gewählten Tag |
| `Alt+Shift+N` | Neue Aufgabe (vollständiges Formular); aus Tages-, Wochen-, Monats- oder Agendaansicht auf dem dort gewählten Tag |
| `Space` | Fokussierte Aufgabe als erledigt markieren / rückgängig |
| `Delete` / `Backspace` | Fokussierte Aufgabe löschen (mit Rückfrage), in der Aufgaben-, Tages-, Wochen- und Monatsansicht und in der Backlog-Liste |
| `Shift+D` | Datum für fokussierte Aufgabe setzen |
| `Shift+M` | Aufgabe in andere Aufgabenliste verschieben/kopieren |
| `Ctrl+D` | Aufgabe in dieselbe Liste duplizieren |

**Neue Aufgabe aus dem Kalender, `Entf` auf Aufgaben (Toni, 2026-12-16).**
`Alt+N`, `Alt+Shift+N` und der Knopf „Neue Aufgabe“ in der Symbolleiste
tragen in der Tages-, Wochen-, Monats- und Agendaansicht den dort
gewählten Tag als geplanten Tag ein (`selectedCalendarDay`), wie es
`Eingabe` auf einem leeren Tag (die Anlege-Auswahl) schon tat. Vorher begann die Aufgabe immer ohne Tag
im Backlog. `Entf` löscht in der Tages-, Wochen- und Monatsansicht und in der
Backlog-Liste jetzt auch eine Aufgabe, mit derselben Rückfrage wie in der
Aufgabenansicht (`useTaskDeleteRequest`, ein Baustein für alle Stellen).
Vorher reagierte die Taste dort nur auf Termine.

Ohne Rückfrage festgelegt:

- In der Aufgaben- und der Kontaktansicht bleibt der Tag leer; die Aufgabe
  landet wie bisher im Backlog.
- Ebenso in der Jahresansicht: Sie wählt nur Monate, und der Tag des Ankers
  in diesem Monat ist keiner, den man gewählt oder gehört hat (er wandert
  beim Blättern sogar, 31. → 28.; Prüfrunde 1 von #310). Und ebenso mit dem
  Fokus in der Backlog-Leiste neben Wochen- und Monatsansicht: ein eigener
  Bereich, der auf keinem Tag steht (wie für `K`); eine dort erfasste
  Aufgabe gehört in diese Liste (Prüfrunde 1). Aus der Seitenleiste zählt
  der Tag der Ansicht, wie für `Strg+N`.
- In der Agenda zählt der Tag ihres gewählten Eintrags (`data-active-day`),
  auch wenn der Fokus in der Symbolleiste steht; nur eine leere Agenda steht
  auf ihrem Ankertag. Tages-, Wochen- und Monatsansicht ziehen den Ankertag
  mit dem Fokus mit.
- `Entf` fragt vorher, wie in der Aufgabenansicht. Eine Aufgabe in einer
  Liste, die Aperio nicht bearbeiten kann, und ein künftiges Vorkommen einer
  wiederkehrenden Aufgabe (Vorschau) werden angesagt; es wird nichts gefragt
  und nichts gelöscht. Die schreibgeschützte Liste zuerst, weil auch kein
  anderer Weg die Aufgabe löscht; das Vorkommen nennt den Editor und „Zur
  aktuellen Aufgabe“ (Prüfrunde 1).
  Das gilt jetzt auch in der Aufgabenansicht, die bei einer
  schreibgeschützten Liste bisher erst fragte und dann am Anbieter scheiterte.
- Die Backlog-Liste neben Wochen- und Monatsansicht bekommt `Entf` ebenfalls.
  Geht so ihre letzte Aufgabe, verschwindet die Liste; stand der Fokus in
  ihr, landet er auf der Zeile „Keine Aufgaben im Backlog.“ der Leiste,
  nie außerhalb der App, wo NVDA nichts sagt (Prüfrunde 2). Das gilt in
  beide Richtungen (`FocusHandoff`, Prüfrunde 3): Kommt eine Aufgabe dazu,
  während die leere Zeile den Fokus hat (etwa durch Synchronisation), nimmt
  die Liste ihn. Verschwindet die Liste, während ihre Löschfrage offen ist,
  gilt der Fokus als ihrer; die Frage geht mit, der Fokus landet auf der
  leeren Zeile. Stand der Fokus anderswo, bleibt er dort.
- `Alt+N` von der leeren Zeile: Der Schnell-Dialog gibt den Fokus beim
  Schließen selbst zurück, über zwei Bildschirm-Takte, und die neue Aufgabe
  kann davor, dazwischen oder danach ankommen. Ist sein Auslöser (die leere
  Zeile) dann weg, ging der Fokus bisher immer in die Ansicht, und kam die
  Aufgabe zwischen den Takten, sprang er erst in die Liste und dann weiter
  (Schlussprüfung). Jetzt merkt sich `DialogState` zu jedem Auslöser seinen
  F6-Bereich: Ist der Auslöser weg, nimmt der Fokus, was dieser Bereich mit
  `data-region-target` markiert (hier die Liste), sonst wie bisher die
  Ansicht. Nur Markiertes: Ein Bereich ohne Markierung (die leere Leiste,
  die Seitenleiste) gibt an die Ansicht ab wie bisher, statt auf seinem
  ersten Knopf zu landen.
- Das Handy übergibt den Tag aus dem Kalender schon (`useNewTaskOnDay`);
  nur der Desktop zieht nach.

**„Zur aktuellen Aufgabe“ wählt die Aufgabe aus (Toni, 2026-12-17).**
Der Sprung von der Vorschau einer wiederkehrenden Aufgabe landet jetzt in
jeder Ansicht auf der echten Aufgabe, nicht nur auf ihrem Tag. Vorher stand
nur die Tagesansicht auf ihr; in Wochen- und Monatsansicht musste man mit
`Tab` suchen, bevor `Entf` oder das Kontextmenü auf ihr wirkten. Am Desktop
wartet die Auswahl auf die Zeile (`selectOnDay`: Tag und Treffer, bis die
Zeile geladen ist), am Telefon wandert der Fokus des Screenreaders auf die
Zeile und sie rollt ins Bild (`jumpFocus.ts`).

Ohne Rückfrage festgelegt:

- Die Woche wird nur genannt, wenn der Sprung in einer anderen Woche landet
  und die Ansicht Kalenderwochen zeigt („Zeigt jetzt <Tag>,
  Kalenderwoche 52“); sonst nur der Tag, wie bisher.
- Am Telefon sagt beim Sprung in einen anderen Zeitraum einmal nichts, wer
  sonst den Zeitraum ansagt (`skipNextPeriodAnnounce`): unter VoiceOver der
  Pager, sonst der Bildschirm selbst (Prüfrunde 1 von #311). Die Ansage käme
  unterbrechend und schnitte das Vorlesen der Zeile ab, und der Satz zum
  Sprung nennt den Tag schon. Der Satz kommt nach dem Vorlesen der Zeile.
- Der Fokus geht erst auf die Zeile, wenn die Termine des neuen Zeitraums da
  sind (`jumpStep`, Prüfrunde 1): Die Aufgabenzeile steht schon vorher, doch
  die Termine darüber kämen erst danach und schöben sie aus dem Bild.
- Die Auswahl hält in allen drei Ansichten, bis du dich bewegst, der Tag
  wechselt oder die gefundene Aufgabe den Tag verlässt: Ein Tag aus dem
  Zwischenspeicher gilt sofort als geladen, und das Nachladen dahinter kann
  noch einen Termin über der Aufgabe einfügen. Am Telefon endet der Sprung,
  wenn du vom Tag wegblätterst, bevor er landete, und nach zehn Sekunden
  läuft er ein letztes Mal (Prüfrunde 2).
- Kommt die Zeile nicht (die Aufgabe ist inzwischen woanders, der Tag ist
  geladen), sagt der Sprung nur den Tag; nach zehn Sekunden gibt er auf
  (`JUMP_GIVE_UP_MS`). Blättert man vorher weg, verfällt er still.

#### Plattform-Anpassungen

Unter macOS wird `Ctrl` durch `Cmd` ersetzt, entsprechend der macOS-Konvention (`Cmd+N`, `Cmd+F` etc.). Dies wird automatisch anhand der Plattform zur Laufzeit gesetzt.

### 15.8 Tastaturkürzel-Overlay

Per `Ctrl+H` (bzw. `Ctrl+/` auf macOS – `Cmd+H` ist auf macOS systemseitig für "Fenster verstecken" reserviert und kann nicht überschrieben werden) öffnet sich ein barrierefreies Overlay mit der vollständigen Kürzel-Referenz, durchsuchbar und gruppiert nach Kategorie – analog zu Overlays in Apps wie VS Code oder Figma. Das Overlay zeigt die aktuell wirksamen Belegungen, also inklusive aller individuellen Anpassungen aus Abschnitt 15.10. Eine Schaltfläche "Kürzel anpassen" öffnet direkt den Einstellungs-Dialog.

### 15.9 Plattformkonsistenz

Die App passt sich an plattformspezifische Konventionen an:

| Aspekt | Windows / Linux | macOS |
|---|---|---|
| Modifier-Taste | `Ctrl` | `Cmd` |
| Fenster-Schaltflächen | Rechts (Min / Max / Close) | Links (Close / Min / Max) |
| Titelleisten-Stil | Flach, Windows-typisch | Integriert in macOS-Stil |
| Schriftglättung | ClearType / keine | Subpixel-Antialiasing |
| Systemschrift als Basis | Segoe UI (Windows), System-UI (Linux) | SF Pro (macOS) |

### 15.10 Tastaturkürzel anpassen

Alle Tastaturkürzel sind individuell umbelegbar – essentiell für Nutzer, deren Screen Reader oder Hilfstechnologie bestimmte Tastenkombinationen abfängt, oder die schlicht eigene Belegungen bevorzugen.

#### Dialog

Erreichbar über `Einstellungen → Tastaturkürzel` oder per `Ctrl+,` → Reiter "Tastaturkürzel":

```
┌─────────────────────────────────────────────────────────────┐
│  Tastaturkürzel                                             │
│                                                             │
│  Suche: [______________________________]                    │
│                                                             │
│  ▼ Navigation                                               │
│    Tagesansicht                          [Ctrl+1]     [⟳]   │
│    Wochenansicht                         [Ctrl+2]     [⟳]   │
│    Heutige Ansicht                       [Ctrl+T]     [⟳]   │
│    ...                                                      │
│                                                             │
│  ▼ Termine                                                  │
│    Termin schnell anlegen                [Ctrl+N]     [⟳]   │
│    Neuer Termin                          [Ctrl+Shift+N][⟳]  │
│    ...                                                      │
│                                                             │
│  ▼ Aufgaben                                                 │
│    Aufgabe schnell anlegen               [Alt+N]      [⟳]   │
│    Neue Aufgabe                          [Alt+Shift+N][⟳]   │
│    ...                                                      │
│                                                             │
│  [Alle zurücksetzen]   [Schließen]                          │
└─────────────────────────────────────────────────────────────┘
```

Klick (oder `Enter`/`Space` bei Tastaturfokus) auf eine Kürzel-Belegung öffnet einen Aufnahme-Dialog:

```
┌──────────────────────────────────────────────────┐
│  Neue Tastenkombination für "Neuer Termin"       │
│                                                  │
│  Drücke die gewünschte Tastenkombination …       │
│                                                  │
│  ┌────────────────────────────────────────────┐  │
│  │  Ctrl + Alt + N                            │  │
│  └────────────────────────────────────────────┘  │
│                                                  │
│  [Übernehmen]   [Auf Standard zurücksetzen]      │
│  [Abbrechen]                                     │
└──────────────────────────────────────────────────┘
```

Das `[⟳]`-Symbol in der Liste setzt eine einzelne Belegung auf den Standardwert zurück.

#### Konflikt-Erkennung

Wenn die neu gedrückte Kombination bereits einer anderen Aktion zugewiesen ist, erscheint sofort ein Hinweis:

```
┌──────────────────────────────────────────────────┐
│  Konflikt                                        │
│                                                  │
│  Ctrl + F ist bereits belegt mit:                │
│  "Suche öffnen"                                  │
│                                                  │
│  Möchtest du die bisherige Belegung ersetzen?    │
│  Die alte Aktion hat dann kein Kürzel mehr.      │
│                                                  │
│  [Ersetzen]   [Anderes Kürzel wählen]            │
│  [Abbrechen]                                     │
└──────────────────────────────────────────────────┘
```

Bestimmte Kombinationen können vom Nutzer nicht neu belegt werden und werden im Aufnahme-Dialog abgelehnt:

- Einzelne Buchstaben/Zahlen ohne Modifier (`A`, `1`, …) – Konflikt mit Texteingabe wahrscheinlich
- System-reservierte Kombinationen je Plattform (`Alt+F4` unter Windows, `Cmd+Tab` auf macOS, `Cmd+H` auf macOS für Fenster verstecken)
- `Tab`, `Shift+Tab` (Fokus-Navigation, darf nicht überschrieben werden)
- `Escape` allein (universelle Abbrechen-Taste)

> **Hinweis zur Standardbelegung:** Wenige App-Standardkürzel verwenden bewusst einzelne Tasten ohne Modifier – `N` für die Schnellerstellung, `Space` zum Öffnen fokussierter Termine bzw. zum Erledigen/Rückgängigmachen fokussierter Aufgaben. Diese Kürzel sind als Standardwerte sicher, weil sie nur in nicht-editierbaren Bereichen wirken (in Eingabefeldern werden sie nicht abgefangen). Der Nutzer kann diese Standardbelegungen **entfernen** oder durch eine andere zulässige Kombination ersetzen – sie aber nicht selbst neu auf einzelne Tasten setzen.

#### Datenmodell

```rust
pub struct ShortcutOverride {
    pub action_id: String,         // z.B. "event.new", "view.day"
    pub keys: Option<KeyCombo>,    // None = bewusst entfernt (kein Kürzel)
    pub modified_at: DateTime<Utc>,
}

pub struct KeyCombo {
    pub modifiers: Modifiers,      // Ctrl, Shift, Alt, Meta
    pub key: String,               // Plattform-neutrale Tastenbezeichnung ("KeyN", "Digit1")
}
```

Aktionen werden über stabile **action_ids** identifiziert (z.B. `event.new`, `task.new`, `view.day`), nicht über die Anzeigenamen – damit Lokalisierung und spätere Umbenennungen die Belegungen nicht brechen.

Die App führt intern eine Standardbelegungs-Tabelle. Der `ShortcutOverride`-Eintrag pro `action_id` überschreibt den Standardwert. Nicht überschriebene Aktionen verwenden die Standardbelegung der jeweiligen Plattform.

#### Synchronisation

Angepasste Tastaturkürzel werden über das Event Log geräteübergreifend synchronisiert. Sie gehören zur Kategorie der **geräteübergreifend sinnvollen Einstellungen** (Abschnitt 19.2.1) – ein Nutzer, der zwei Geräte verwendet, möchte typischerweise auf beiden dieselben Kürzel haben.

Plattformspezifische Belegungen werden korrekt umgesetzt: Wenn ein Nutzer auf Windows `Ctrl+Alt+N` für "Neuer Termin" festlegt, übernimmt sein macOS-Gerät automatisch `Cmd+Alt+N` (Modifier-Substitution). Konflikte mit plattformspezifischen System-Tastenkombinationen werden beim Empfangen geprüft – wenn ein synchronisiertes Kürzel auf der Empfangsplattform nicht zulässig ist (z.B. `Cmd+H` auf macOS), bleibt dort die Standardbelegung erhalten und der Nutzer wird per Hinweis informiert.

Im Event Log:

| Ereignis | Beschreibung |
|---|---|
| `shortcut.set` | Tastaturkürzel für eine `action_id` gesetzt oder geändert |
| `shortcut.reset` | Tastaturkürzel auf Standard zurückgesetzt |
| `shortcut.cleared` | Tastaturkürzel bewusst ohne Ersatz entfernt |

#### Barrierefreiheit

- Aufnahme-Dialog hat `role="dialog"` mit `aria-modal="true"`
- Fokus springt beim Öffnen direkt in das Aufnahmefeld
- Aktuelle Belegung wird per `aria-live="polite"` angekündigt, sobald Tasten gedrückt werden
- Konflikt-Warnung wird per `aria-live="assertive"` angekündigt
- Liste der Kürzel ist als `role="list"` strukturiert, jede Zeile als `role="listitem"`
- Schaltfläche `[⟳]` hat ein klares `aria-label` ("Auf Standard zurücksetzen: Neuer Termin")

---

## 16. Lokalisierung (i18n)

### 16.1 Architektur

- **i18next** als i18n-Framework im Frontend
- Übersetzungsdateien als JSON unter `locales/{lang}/`
- Datumsformatierung über `date-fns` mit Locale-Unterstützung
- Zahlen- und Zeitformate folgen den Systemeinstellungen (`Intl`-API)

### 16.2 Startsprachen

| Code | Sprache |
|---|---|
| `de` | Deutsch (Standard) |
| `en` | Englisch |

Weitere Sprachen können durch Hinzufügen einer JSON-Datei ergänzt werden. Community-Übersetzungen via Crowdin oder ähnliches geplant.

### 16.3 Datumsformate & Kalenderwochen

- Datumsformate richten sich nach der gewählten Sprache/Locale
- KW-Berechnung nach **ISO 8601** (Wochenbeginn Montag, erste Woche mit mind. 4 Tagen im Jahr)
- Anzeige konfigurierbar: `KW 20` (DE) / `Week 20` (EN)

---

## 17. Systemintegration

### 17.1 Standard-App für `.ics`-Dateien und Plugin-Dateien

Die App registriert sich als Standard-Anwendung für zwei Dateitypen:

**`.ics`-Dateien (iCalendar):** Doppelklick öffnet einen Import-Dialog (siehe unten).

**`.aperio`-Dateien (App-Plugins):** Doppelklick startet den Plugin-Installations-Ablauf (Abschnitt 20.7) direkt, ohne dass der Nutzer die Datei manuell in die Einstellungen ziehen muss.

#### Registrierung je Plattform

| Plattform | `.ics` | `.aperio` |
|---|---|---|
| **Windows** | `HKEY_CURRENT_USER\Software\Classes\.ics` | `HKEY_CURRENT_USER\Software\Classes\.aperio` |
| **macOS** | `CFBundleDocumentTypes` für `public.calendar` | `CFBundleDocumentTypes` für eigenen UTI `com.aperio.app.plugin` |
| **Linux** | `MimeType=text/calendar;` in `.desktop`-Datei | `MimeType=application/x-aperio-plugin;` in `.desktop`-Datei |

Alle Registrierungen erfolgen benutzerspezifisch (kein Admin-Recht nötig) und werden beim ersten Start per Dialog angeboten.

#### Import-Verhalten

Wenn die App eine `.ics`-Datei öffnet:

1. Datei wird geparst (`adapter-ical`)
2. Enthaltene Termine werden in einer **Vorschau** angezeigt (Titel, Datum, Beschreibung)
3. Nutzer wählt den **Ziel-Kalender** aus einem Dropdown
4. Bestätigung → Termine werden importiert und synchronisiert
5. Bei mehreren Terminen: Option "Alle importieren" oder individuelle Auswahl per Checkbox-Liste

### 17.2 URL-Schema-Handler (`webcal://` und `calendar://`)

Browser und Webseiten verwenden das `webcal://`-Schema, um Kalender-Abonnements oder einzelne Termine direkt in eine Kalender-App zu übergeben. Die App registriert sich als Handler für beide Schemata.

#### Unterstützte Schemata

| Schema | Verwendung |
|---|---|
| `webcal://` | Abonnement eines externen Kalenders (iCal-Feed-URL) oder einzelner Termin |
| `calendar://` | Plattformspezifisch (macOS); Öffnen/Erstellen eines Termins |

#### Registrierung je Plattform

| Plattform | Mechanismus |
|---|---|
| **Windows** | Registry: `HKEY_CURRENT_USER\Software\Classes\webcal` mit `shell\open\command` → Pfad zur Binary + `"%1"` |
| **macOS** | `Info.plist`: `CFBundleURLTypes` mit `webcal` und `calendar` als `CFBundleURLSchemes` |
| **Linux** | `.desktop`-Datei: `MimeType=x-scheme-handler/webcal;`; Registrierung per `xdg-mime default Aperio.desktop x-scheme-handler/webcal` |

#### Verarbeitungslogik

**Kalender-Abonnement** (iCal-Feed):
```
webcal://example.com/calendar.ics
        │
        ▼
1. URL wird als iCal-Feed erkannt (enthält mehrere VEVENTs oder VCALENDAR)
2. Vorschau-Dialog: "Kalender abonnieren?"
   - Name des Feeds (aus X-WR-CALNAME falls vorhanden, sonst Hostname)
   - Aktualisierungsintervall konfigurierbar (stündlich / täglich / manuell)
3. Bestätigung → Feed wird als schreibgeschützter Kalender hinzugefügt
```

**Einzelner Termin** (z.B. Klick auf "Zum Kalender hinzufügen"-Link einer Webseite):
```
1. URL wird geparst → einzelnes VEVENT erkannt
2. Quick-Add-Dialog öffnet sich mit vorausgefüllten Feldern
3. Nutzer wählt Ziel-Kalender und bestätigt
```

#### Verhalten wenn App nicht läuft

- **Windows / Linux:** Binary wird mit der URL als Kommandozeilenargument gestartet (`Aperio "webcal://..."`), verarbeitet die URL und öffnet den entsprechenden Dialog
- **macOS:** Das System startet die App automatisch über den `NSWorkspace`-URL-Handler-Mechanismus

### 17.3 Registrierungs-Assistent (Erststart)

Beim ersten Start erscheint ein barrierefreier Einrichtungsdialog, der alle Systemintegrationen gebündelt anbietet:

```
┌──────────────────────────────────────────────────────┐
│  Systemintegration einrichten                        │
│                                                      │
│  [x] Als Standard-App für .ics-Dateien festlegen     │
│  [x] Als Handler für webcal://-Links registrieren    │
│  [x] Als Standard-App für .aperio-Dateien festlegen  │
│                                                      │
│  Diese Einstellungen können jederzeit unter          │
│  Einstellungen → Systemintegration geändert werden.  │
│                                                      │
│  [Übernehmen]                    [Überspringen]      │
└──────────────────────────────────────────────────────┘
```

- Alle Checkboxen per Tastatur bedienbar (`Space` zum Umschalten)
- Dialog ist vollständig mit Screen Readern nutzbar (`role="dialog"`, Fokus-Falle)
- Einstellungen nachträglich unter `Einstellungen → Systemintegration` änderbar, inkl. Rückgängig-Machen aller Registrierungen
- Eine Desktop-Verknüpfung bietet der Assistent nicht an. Die einzige Verknüpfung, die Aperio anlegt, ist der Startmenü-Eintrag für Benachrichtigungen unter Windows (§17.5); der gebaute Erststart-Assistent (Sprache, Konto, Synchronisierung) fragt danach in einem eigenen Schritt (§14.3)

### 17.4 Autostart (Start bei der Anmeldung)

Aperio kann sich so registrieren, dass es **automatisch beim Anmelden** an diesem Computer startet. Da Aperio Erinnerungen als native Systembenachrichtigungen zustellt (Abschnitt 14.3), sorgt Autostart dafür, dass der Erinnerungs-Scheduler nach jedem Neustart wieder läuft, ohne dass die App von Hand geöffnet werden muss.

Umgesetzt über `tauri-plugin-autostart`. Die Betriebssystem-Registrierung ist die **alleinige Quelle der Wahrheit** – es gibt keine separate, synchronisierte Einstellung; der Schalter liest und schreibt direkt den OS-Zustand und spiegelt ihn daher auch dann korrekt, wenn der Eintrag außerhalb der App geändert wird.

| Plattform | Mechanismus |
|---|---|
| **Windows** | Registry-Wert unter `HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run` |
| **macOS** | LaunchAgent (`~/Library/LaunchAgents`) |
| **Linux** | `.desktop`-Autostart-Datei unter `~/.config/autostart` |

- **Geräte-lokal:** Autostart gilt nur für das Gerät, auf dem er aktiviert wird – wie die Tray- und Darstellungs-Einstellungen wird er **nicht** über das Event Log synchronisiert.
- **Bedienung:** Zwei Häkchen unter `Einstellungen → Allgemein → Systemstart`:
  1. **„Aperio bei der Anmeldung starten"** – schaltet die OS-Registrierung an/aus (Abhaken entfernt den Eintrag wieder vollständig).
  2. **„Minimiert im Infobereich starten"** – nur sichtbar, solange Autostart an ist; steuert das Startverhalten (siehe unten). Geräte-lokale Einstellung `window.autostartMinimized`, Standard **an**; ohne nutzbaren Infobereich deaktiviert.
  Beide vollständig per Tastatur bedienbar und mit Screen Readern nutzbar; ist der Start bei der Anmeldung in der Laufzeitumgebung nicht verfügbar, bleibt der erste Schalter deaktiviert mit erklärendem Hinweis.
- **Startverhalten:** Der beim Autostart registrierte Aufruf trägt das Argument `--autostart` (markiert nur die Startquelle). Beim Start entscheidet die App: Ist es ein Autostart-Aufruf, existiert ein Infobereich (Abschnitt 15.3) **und** ist die Pref „minimiert starten" an, startet Aperio direkt **minimiert im Infobereich** (das Fenster wird mit `visible: false` erzeugt und gar nicht erst eingeblendet – kein Aufblitzen); ein Klick auf das Infobereich-Symbol holt es hervor. Sonst – kein Infobereich, Pref aus, oder manueller Start (ohne `--autostart`) – wird das Fenster normal angezeigt, sodass die App nie unsichtbar-und-unerreichbar startet.
- Registrierung erfolgt benutzerspezifisch (kein Admin-Recht nötig).

Optional lässt sich Autostart auch im Erststart-Assistenten (17.3) als weitere Checkbox anbieten:

```
[ ] Aperio bei der Anmeldung automatisch starten
```

### 17.5 Startmenü-Eintrag für Benachrichtigungen (Windows)

Windows zeigt Aperios Erinnerungen nur, wenn eine Startmenü-Verknüpfung die App-Id `com.aperio.app` trägt (Befund und Regeln in §14.3). Aperio ist portabel und legt sie **nur auf Wunsch** an: eine Verknüpfung `Aperio.lnk` im Startmenü-Ordner `Programme` des Nutzers (`FOLDERID_Programs`), mit Ziel und Arbeitsordner der laufenden exe.

Der Zustand auf der Platte ist die **alleinige Quelle der Wahrheit**, wie beim Autostart (§17.4): Es gibt keine gespeicherte Einstellung. Der Abschnitt liest den Zustand bei jedem Öffnen neu, denn die Verknüpfung kann außerhalb von Aperio gelöscht oder verändert werden; nach einem Fehler liest er ihn ebenfalls neu.

- **Bedienung:** Abschnitt „Windows-Benachrichtigungen“ unter `Einstellungen → Allgemein`, zwischen Darstellung und Systemstart. Nur unter Windows; sonst erscheint er nicht. Er erklärt, wozu der Eintrag nötig ist, nennt den Zustand und hat zwei feste Knöpfe, „Benachrichtigungen einrichten“ und „Startmenü-Eintrag entfernen“. Zwei Knöpfe statt eines mit wechselnder Beschriftung: Ein zweites Enter gleich nach dem Einrichten darf den Eintrag nicht wieder entfernen. Ein Knopf, der nicht passt, ist `aria-disabled`, nie nativ `disabled`, damit der Fokus nicht von ihm fällt. Unter „Entfernen“ steht (per `aria-describedby`): vor dem Löschen des Ordners entfernen, sonst bleibt ein Eintrag, der ins Leere führt.
- **Benutzerspezifisch:** gilt je Windows-Benutzer, kein Admin-Recht nötig. **Geräte-lokal**, wird nicht synchronisiert (§19.2.1).
- **Nebenwirkung:** Mit dem Eintrag steht Aperio im Startmenü und lässt sich von dort starten.

| Zustand | Bedeutung | Einrichten | Entfernen |
|---|---|---|---|
| Nicht eingerichtet | keine Verknüpfung | aktiv | inaktiv |
| Fremd | eine Verknüpfung namens Aperio ohne unsere Id | aktiv (fragt erst, ob sie ersetzt werden soll; Ja ersetzt sie, Nein lässt sie stehen; Toni, 2026-11-30) | inaktiv (die fremde bleibt; der Befehl antwortet `conflict`) |
| Eingerichtet | unsere, zeigt auf diese exe | inaktiv | aktiv |
| Zeigt woanders hin | unsere, zeigt auf eine andere Kopie (Pfad wird genannt) | aktiv (richtet sie auf diese Kopie) | aktiv |
| Entwicklungs-Build | exe in `target\debug` oder `target\release`; Toasts erscheinen als „Windows PowerShell“ | keine Knöpfe | keine Knöpfe |
| Nicht lesbar | Zustand konnte nicht gelesen werden (Fehler wird genannt) | keine Knöpfe | keine Knöpfe |

Erfolg wird einmal angesagt (der Fokus bleibt auf dem Knopf, dessen Namen NVDA nicht noch einmal liest); ein Fehler steht als eine Alert-Zeile da. Die Reparatur beim Start (eine verschobene oder andere Kopie wird umgerichtet, nie etwas angelegt) und der einmalige Hinweis stehen in §14.3.

### 17.6 Feedback und Protokolle senden (282)

Nutzer schreiben direkt aus der App an den Entwickler, auf Wunsch mit den Protokollen. Aperio verschickt dafür keine E-Mails und betreibt keinen Server: Die Nachricht geht an ein Formular bei **Static Forms**, das sie per Mail zustellt und im Posteingang aufbewahrt (Toni, 2026-11-16).

- **Ort.** `Einstellungen → Feedback` auf beiden Plattformen. Im Bereich Protokolle öffnet „Protokolle senden …“ dasselbe Formular mit angehakten Protokollen: am Desktop derselbe Dialog, der Fokus landet auf dem Reiter; am Telefon ein Bildschirm im Einstellungs-Stapel. Wer den Reiter über die Reiterliste erreicht, bekommt das Formular ohne Haken.
- **Was mitgeht, und nur auf Knopfdruck.** Die Nachricht; die E-Mail-Adresse, wenn der Nutzer eine angibt, als Antwortadresse (`replyTo`); die Systemzeile (`Aperio 0.2.0 (app 1.0.0, build 70) · iOS 18.1 · aarch64`), die das Formular zeigt; auf Wunsch die Protokolle. Die Systemzeile setzt der Kern zusammen. Der Desktop liest das Betriebssystem selbst, ohne Crate dafür (`os_info` und `sysinfo` nennen weder den Versionsstand noch den Patch-Stand und Windows Server 2025 „Windows 11“). Windows: Edition, Versionsstand (`DisplayVersion`, vor 20H2 `ReleaseId`) und Patch-Stand (`UBR`) aus der Registry, 64-Bit-Ansicht, die Build-Nummer vom Kernel; Windows 11 ist ein Arbeitsplatz ab Build 22000, denn Kernel und `ProductName` sagen dort weiter „10“, und ein Server wird nie umbenannt (er teilt Build 26100 mit Windows 11 24H2). Unter einem Kompatibilitätsmodus, der Kernel-Version und `ProductName` fälscht, zählt `CurrentBuild` aus der Registry, und die Zeile sagt es. Ob ein Rechner ein Insider-Build fährt, steht nicht da, nur seine Build-Nummer: Windows nennt es nur in undokumentierten Werten (Toni, 2026-11-16). macOS: Name, Version und Build aus `sw_vers`; Linux: `PRETTY_NAME` aus os-release. Beispiel: `Windows 11 Pro 25H2 (build 26220.9836)`. Das Telefon reicht Store-Version, Build-Nummer, Systemversion und unter Android das Modell als `HostDetails` herein. Die Build-Nummer liest das native Modul aus dem installierten Paket, denn EAS vergibt sie erst beim Bauen.
- **Protokolle: so viel, wie gepackt passt; gelesen ist gesendet.** Der Haken liest die Protokolle einmal: alle Dateien, geschwärzt wie beim Export, dann so viele der neuesten ganzen Zeilen, wie als ZIP in `LOGS_ZIP_BUDGET` (4 000 000 Bytes) passen. Der Rest der Anfrage bleibt für Nachricht und Rahmen. Protokolle packen sich auf ein Fünftel oder weniger, das sind rund 20 MB Text und meist alle 14 Tage (Toni, 2026-11-16; vorher eine feste Grenze von 2 MB). Bessere Verfahren als Deflate (xz, zstd, bzip2) brachten gemessen nur 30 bis 45 % mehr, und ZIP öffnet sich überall mit Bordmitteln. Gelesen werden höchstens `LOGS_TEXT_CEILING` (32 MB Text), denn der Text wird gehalten, geschwärzt, gepackt und ganz gezeigt, auch auf dem Telefon. Erst wird geschwärzt, dann gekürzt (Schwärzen verlängert Zeilen), und gekürzt wird an Zeilengrenzen mit einer Zeile, die das sagt. Jede Runde verkleinert um die zuletzt gemessene Packrate. Das Einlesen dauert auf dem Telefon Sekunden: am Desktop ein asynchroner Befehl auf einem Blocking-Thread, am Telefon die Warteschlange für lange Aufrufe. Das Formular zeigt genau diesen Text, am Desktop als Lesefeld (`ReadOnlyText`, nur bei neuem Text neu gezeichnet), am Telefon auf einem eigenen Bildschirm mit einer Zeile je Listeneintrag, der dem Formular folgt (auch nach einem Neustart aus dem gespeicherten Navigationszustand). Der Entwurf trägt denselben Text zurück; der Kern schwärzt, kürzt und passt ihn noch einmal ein, und für den Text, den er gezeigt hat, ändert das nichts, denn er traut dem Host nicht. Gesendet wird er als `aperio-logs.zip`. Ohne Anhang geht die Nachricht als JSON, mit Anhang als `multipart/form-data`.
- **Captcha ohne Rätsel.** Das Formular verlangt ALTCHA, ein Proof-of-Work-Verfahren: Der Kern holt eine Aufgabe, sucht die Zahl, deren SHA-256 mit dem Salz der Aufgabe übereinstimmt, und schickt die Lösung mit. Nichts zu sehen, nichts anzuklicken, keine Web-Ansicht; für Sehende und Blinde gleich. Verlangt eine Aufgabe mehr als 10 Millionen Versuche, gibt der Kern auf, damit ein fehlerhafter Server kein Telefon minutenlang rechnen lässt. Eine abgelaufene Lösung (`captcha_expired_or_reused`) bekommt genau einen zweiten Versuch mit neuer Aufgabe.
- **Jedes Ende ist ein Satz.** `send` gibt nie einen Fehler zurück, sondern ein `FeedbackOutcome`: gesendet, oder einer von acht Gründen (kein Schlüssel, leere Nachricht, Adresse unvollständig, zu groß, nicht erreichbar, ausgelastet, Fehler beim Dienst, abgelehnt). Die Sätze dazu stehen einmal in `shared/feedback.ts`; ein neuer Grund in Rust ist dort ein Übersetzungsfehler, bis er einen Satz hat. Betrifft der Grund ein Feld, setzt der Desktop den Fokus darauf. Der Dank steht sichtbar da und wird angesagt. Während des Sendens steht der „bitte warten“-Dialog der Serien in Schritten da, mit eigenen Worten („Feedback wird gesendet, bitte warten …“, mit Protokollen „bis zu einer Minute“; Toni, 2026-11-18): Der Wechsel des Knopfs auf „Wird gesendet …“ allein wird nicht angesagt. Er hat keinen Knopf (ein Versand, der schon hochlädt, lässt sich nicht sicher zurückholen), nimmt den Fokus und ist weg, mit dem Fokus zurück, bevor das Ergebnis gezeigt und gesagt wird; am Telefon seit 2026-12-01 ein Pop-up des Systems in einem eigenen Fenster über jedem Blatt, von einem Host an der App-Wurzel (`modules/wait-alert`, `StepWriteWaitHost`, `waitWithDialog`; Toni). Was der Versand sofort ablehnen würde (kein Schlüssel, leere Nachricht, unvollständige Adresse), fragt das Formular vorher beim Kern ab (`feedback::check`, dieselben Prüfungen wie in `send`) und sagt es ohne den Dialog: Ein Entwurf, der nie losgeht, wird nicht als unterwegs angesagt. Der Knopf heißt wieder „Senden“, bevor der Dialog schließt und der Fokus auf ihn zurückkehrt. Der Dialog nennt die Protokolle nur, wenn sie gelesen wurden und mitgehen. Weil er aus dem Einstellungsdialog heraus geöffnet wird, lässt dessen Fokusnetz einen Fokus in einem anderen offenen Dialog in Ruhe (`Modal`), sonst holte ein Fensterwechsel den Fokus auf das Schließen der Einstellungen hinter ihm. Die eingebaute Prüfung des Browsers für das E-Mail-Feld ist aus (`noValidate`), sonst stoppte sie das Senden mit einer eigenen Blase in eigenen Worten.
- **Der Schlüssel gehört dem Build.** `APERIO_STATICFORMS_API_KEY` wird wie die OAuth-Clients eingebacken (`builtin-oauth`, aus dem Repository-Secret oder `oauth-clients.local.env`); alle fünf Build-Workflows reichen ihn weiter. Static Forms nennt den Schlüssel öffentlich: Er kann nur an dieses Formular senden. Er steht in der Adresse der Captcha-Aufgabe, deshalb druckt kein Fehlerweg die Adresse (`without_url`). Ein Build ohne Schlüssel zeigt statt des Formulars einen Hinweis.
- **Grenzen des Dienstes.** Höchstens 4,5 MB je Anfrage (der Kern prüft vorher); 20 Einsendungen pro Minute und 100 pro Stunde je Schlüssel, Captcha-Aufgaben 10 pro Minute, geteilt von allen Aperio-Nutzern. Eine Überschreitung heißt im Formular „ausgelastet“. Im Dashboard muss das Formular auf ALTCHA stehen, und die Domain-Beschränkung bleibt aus, denn eine Anfrage aus der App hat keinen Origin.

---

## 18. Offline-Fähigkeit & Datensynchronisation

### 18.1 Lokale Datenhaltung

Alle App-Daten (Termine, Aufgaben, Aufgabenlisten, Kontakt-Cache, Kalender-/Listen-Metadaten, Einstellungen) werden in einer lokalen **SQLite-Datenbank** gespeichert. SQLite dient als schneller lokaler Lese-/Schreib-Cache; die geräteübergreifende Synchronisation zwischen mehreren Instanzen der App erfolgt über das in Abschnitt 19 beschriebene Append-Only Event Log – SQLite ist dabei nicht das Sync-Artefakt.

Der Datenbankpfad folgt der portablen Datenpfad-Logik aus Abschnitt 22.2:

```
Portabel:   ./data/db.sqlite                                    (neben der Binary)
Fallback:   %APPDATA%\Aperio\db.sqlite                      (Windows)
            ~/Library/Application Support/Aperio/db.sqlite  (macOS)
            ~/.config/Aperio/db.sqlite                      (Linux)
```

### 18.2 Sync-Architektur: Externe Kalender-, Aufgaben- und Kontakt-APIs

Jede App-Instanz kommuniziert **direkt** mit den externen APIs – es gibt kein koordinierendes "Primary Device". Das ist der natürliche Ansatz, da die APIs (Google Calendar, CalDAV, Microsoft Graph, Vikunja, Todoist etc.) von Natur aus Multi-Writer-Systeme sind und externe Änderungen (z.B. durch Sprachassistenten wie Alexa, Web-Interfaces oder andere Apps) jederzeit auftreten können.

```
Google / CalDAV / EWS / Vikunja / Todoist / ...
        ▲              ▲              ▲
        │              │              │  (jede Instanz direkt)
     Gerät A        Gerät B        Gerät C
  (Lokale SQLite) (Lokale SQLite) (Lokale SQLite)
```

#### Änderungs-Tokens & ETags

Jede API liefert Mechanismen, um nur tatsächlich geänderte Daten abzurufen und Schreibkonflikte zu erkennen:

| API | Pull-Mechanismus | Push-Konfliktschutz |
|---|---|---|
| **Google Calendar** | `syncToken` – nur Änderungen seit letztem Sync | `ETag` – `412 Precondition Failed` bei Konflikt (Ändern und Löschen eines Termins) |
| **Google Tasks** | `updatedMin`; Aperio liest heute jede Liste ganz (`adapter-google/src/tasks.rs`) | heute keine Vorbedingung; geplant: `ETag` – `412 Precondition Failed` bei Konflikt |
| **Google People** | `syncToken` – nur Änderungen seit letztem Sync | `etag` im Körper – `400 FAILED_PRECONDITION` bei Konflikt; das Löschen kennt keine |
| **Microsoft Graph (Calendar, Contacts)** | `deltaToken` – nur Änderungen seit letztem Sync | heute keine Vorbedingung; geplant: `ETag` – `412 Precondition Failed` bei Konflikt |
| **CalDAV / CardDAV / iCloud** | `CTag` (Kollektion) + `ETag` (Eintrag) | `ETag` – `412 Precondition Failed` bei Konflikt |
| **EWS (Calendar, Tasks, Contacts)** | `SyncFolderItems` mit `SyncState` | Termine und Kontakte: der `ChangeKey` der Basis (`ConflictResolution="NeverOverwrite"`; vor dem Löschen gelesen und verglichen, denn `DeleteItem` kennt keine Vorbedingung). Aufgaben: heute keine (`AlwaysOverwrite`), geplant ebenso |
| **Vikunja** | Polling mit `updated`-Timestamp pro Liste; Aperio liest heute jede Seite ganz (`adapter-vikunja/src/tasks.rs`) | heute keine Vorbedingung; nur ein `409` liest als Konflikt |
| **Todoist** | `sync_token` (Todoist Sync API); Aperio liest heute jedes Projekt ganz über REST (`adapter-todoist/src/tasks.rs`) | heute keine Vorbedingung; ein `409`/`412` liest als Konflikt |

Sync-Tokens und ETags werden pro Gerät lokal in SQLite gespeichert und **nicht** über das Event Log zwischen Geräten ausgetauscht – jedes Gerät führt seinen eigenen Sync-Zustand mit der API.

#### Konfliktauflösung beim Push

Für jeden Anbieter mit einer Vorbedingung (`ETag`, bei Exchange der `ChangeKey` der Basis); wo es keine gibt (Vikunja, Todoist), liest Aperio vor einem fortgesetzten Schreiben und vergleicht (`DESIGN-write-operations.md` §9.4.8): Wenn zwei Geräte dasselbe Objekt (Termin, Aufgabe oder Kontakt) gleichzeitig ändern und zur API pushen wollen, läuft es so. Heute senden CalDAV, CardDAV und Google People eine Vorbedingung, für Termine auch Google Calendar, für Termine und Kontakte Exchange. Bei beiden macht Aperio die Schritte 3 und 4 schon: Es liest neu und legt die Änderung über den jetzigen Stand; wurde dasselbe geändert, sagt es das und schreibt nichts (`host_core::event_versions`, `contact_versions`).

```
1. Gerät A pusht Änderung → API akzeptiert, vergibt neue ETag
2. Gerät B pusht Änderung mit veralteter ETag
   → API antwortet: 412 Precondition Failed
3. Gerät B lädt aktuelle Version von der API
4. Automatische Zusammenführung (unterschiedliche Felder)
   oder Nutzer-Dialog (gleiches Feld) – siehe Abschnitt 19.3
5. Gerät B pusht erneut mit aktueller ETag → Erfolg
```

#### Offline-Puffer

Eine Änderung, die nicht ankommt, bleibt in einer Liste auf dem Gerät und geht später zum Anbieter, mit Vorbedingung, wo er eine kennt, sonst nach Lesen und Vergleichen. Aperio versucht es sofort, außer das Konto ist angehalten oder ausgelastet oder eine frühere Änderung am selben Element wartet noch; was nicht warten kann, nennt `DESIGN-write-operations.md` (§9 und §10). Eine Vorbedingung senden heute CalDAV, CardDAV und Google People, für Termine auch Google Calendar, für Termine und Kontakte Exchange.

#### Verhältnis zum Event Log (Abschnitt 19)

Das Event Log synchronisiert ausschließlich Daten, die **außerhalb der externen APIs** liegen:

| Datentyp | Sync via API | Sync via Event Log |
|---|---|---|
| Termine aus externen Kalendern | ✅ Direkt via API | ❌ |
| Aufgaben aus externen Aufgabenlisten | ✅ Direkt via API | ❌ |
| Kontakte aus externen Quellen | ✅ Direkt via API | ❌ |
| Lokale Kalender und ihre Termine | ❌ | ✅ |
| Lokale Aufgabenlisten und ihre Aufgaben | ❌ | ✅ |
| Lokale Einstellungen | ❌ | ✅ |
| Sound-Konfiguration & Audiodateien | ❌ | ✅ |
| Kalender- und Aufgabenlisten-Farben (lokal überschrieben) | ❌ | ✅ |
| Farb-Labels | ❌ | ✅ |
| Plugin-Installationen (Metadaten) | ❌ | ✅ |
| Tastaturkürzel-Belegungen | ❌ | ✅ |
| Ausstehende API-Änderungen | ❌ (bis sie ankommen) | ❌ (bleiben auf dem Gerät, auf dem sie entstanden) |

### 18.3 Verbindungsstatus-Anzeige

- Aktueller Sync-Status ist jederzeit sichtbar und per Screen Reader abrufbar
- `aria-live`-Ankündigung bei Verbindungsverlust und Wiederverbindung (geplant: Heute erkennt Aperio den Verbindungsverlust nicht eigens, ein Lesen oder Schreiben scheitert mit seinem Satz)

---

## 19. Geräteübergreifende Datenbanksynchronisation

### 19.1 Warum nicht SQLite als Sync-Artefakt

SQLite als einzelne Binärdatei ist für echte Parallelnutzung von mehreren Systemen **nicht geeignet**: Laden zwei Geräte dieselbe Datei herunter, schreiben lokal und laden hoch, überschreibt eine Version unweigerlich die andere. Ein dateibasiertes Locking-Protokoll ist über Cloud-Speicher nicht zuverlässig realisierbar.

SQLite bleibt jedoch als **lokaler Lese-/Schreib-Cache** erhalten – es ist weiterhin die schnelle lokale Datenquelle für die App. Es ist nur nicht mehr das Artefakt, das zwischen Geräten übertragen wird.

### 19.2 Architektur: Append-Only Event Log

Die Synchronisation basiert auf einem **Append-Only Event Log**: Jede Änderung (Termin erstellt, Termin bearbeitet, Aufgabe erledigt etc.) wird als unveränderliches, kleines JSON-Ereignis an eine fortlaufende Log-Datei angehängt. Kein Gerät überschreibt je eine bestehende Zeile – es schreibt nur neue ans Ende.

```
sync/
├── log/
│   ├── 2025-05-12T09-14-22Z_device-a.jsonl   # Ereignisse von Gerät A
│   ├── 2025-05-12T11-03-41Z_device-b.jsonl   # Ereignisse von Gerät B
│   └── ...
└── meta.json                                  # Geräteliste, Sync-Versionen
```

Jedes Gerät hat eine eindeutige `device_id` (UUID, beim ersten Start generiert). Log-Dateien sind pro Gerät und Zeitstempel benannt – dadurch können zwei Geräte niemals dieselbe Datei gleichzeitig beschreiben.

#### Ereignisformat

```json
{
  "id": "evt_01jf3k...",
  "device_id": "device-a",
  "timestamp": "2025-05-12T09:14:22.341Z",
  "type": "event.updated",
  "payload": {
    "event_id": "cal_evt_abc123",
    "fields": {
      "title": "Teammeeting",
      "start": "2025-05-15T10:00:00Z"
    }
  }
}
```

#### Ereignistypen

| Typ | Beschreibung |
|---|---|
| `event.created` | Neuer Termin |
| `event.updated` | Termin bearbeitet (nur geänderte Felder) |
| `event.deleted` | Termin gelöscht |
| `task.created` | Neue Aufgabe |
| `task.updated` | Aufgabe bearbeitet |
| `task.deleted` | Aufgabe gelöscht |
| `task_list.created` | Neue Aufgabenliste angelegt |
| `task_list.updated` | Aufgabenliste umbenannt, eingefärbt etc. |
| `task_list.deleted` | Aufgabenliste entfernt |
| `calendar.created` | Neuer Kalender hinzugefügt |
| `calendar.updated` | Kalender-Einstellungen geändert (Farbe, Name etc.) |
| `calendar.deleted` | Kalender entfernt |
| `color_label.created` | Neues Farb-Label angelegt |
| `color_label.updated` | Farb-Label bearbeitet (Name, Farbe) |
| `color_label.deleted` | Farb-Label gelöscht |
| `event_group.updated` | Termingruppe angelegt/geändert — trägt **immer die vollständige Mitgliedschaft**, nie einen Diff (siehe unten) |
| `event_group.dissolved` | Termingruppe aufgelöst; die Termine selbst bleiben unberührt |
| `plugin.installed` | Community-Plugin auf einem Gerät installiert (nur Metadaten, keine Binary) |
| `plugin.updated` | Community-Plugin aktualisiert |
| `plugin.uninstalled` | Community-Plugin entfernt (andere Geräte erhalten Hinweis und entfernen die "Plugin fehlt"-Markierung) |
| `shortcut.set` | Tastaturkürzel für eine Aktion gesetzt oder geändert (siehe 15.10) |
| `shortcut.reset` | Tastaturkürzel auf Standardbelegung zurückgesetzt |
| `shortcut.cleared` | Tastaturkürzel bewusst ohne Ersatz entfernt |
| `settings.updated` | App-Einstellungen geändert (nur synchronisierbare Einstellungen, siehe 19.2.1) |
| `credential.set` | Account-Zugangsdaten gesetzt/geändert — **nur bei aktivem E2E** (§19.7); trägt das Secret und existiert daher ausschließlich im verschlüsselten Log |

#### 19.2.0 Termingruppen: warum die ganze Mitgliedschaft reist

Eine Termingruppe (Migration 0035, `DESIGN-event-groups.md`) ist eine Aussage von
Aperio über fremde Daten: **diese Termine meinen dieselbe Verabredung.** Sie wird
synchronisiert — anders als die Meeting-Bindung daneben —, weil sie **nirgendwo
sonst existiert**: ein Gerät, dem niemand davon erzählt hat, bleibt überzeugt, vier
unabhängige Termine vor sich zu haben. Für die Meeting-Id gilt das Gegenteil; sie
ist Buchhaltung über ein Anbieter-Objekt, das jedes Gerät über den Termin selbst
erreicht.

Beim Anwenden entscheidet nicht die Reihenfolge des Eintreffens, sondern der
**Zeitstempel**. Das ist keine Feinheit: der Applier spielt die *eigenen*
Umschläge eines Geräts nie erneut ab, also wenden zwei Geräte in
entgegengesetzter Reihenfolge an — „nimm, was ankommt" hieße, dass jedes auf der
Behauptung des anderen landet und dort bleibt. Ein älterer Anspruch auf eine
Gruppe, die schon vorliegt, wird verworfen; ein umstrittenes Mitglied geht an den
neueren Anspruch; die Gruppen-Id bricht den Gleichstand. Jedes Gerät rechnet
dasselbe und kommt ohne weitere Runde auf dieselbe Antwort.

Eine Gruppe, die Mitglieder an einen neueren Anspruch verliert, wird **nicht
gelöscht**, sondern behält, was ihr bleibt — und wird ab weniger als zwei
Mitgliedern nur nicht mehr *angezeigt* (die Lesepfade in host-core überspringen
sie). Das Löschen war das letzte Stück Reihenfolgen-Abhängigkeit: eine
ausgehungerte Gruppe vergisst, was sie gewonnen hatte, und damit hing die Antwort
davon ab, ob sie vor oder nach dem nächsten Anspruch starb. Bei drei
überlappenden Ansprüchen (a+b Montag, b+c Dienstag, c+d Mittwoch) endete eine
Reihenfolge mit intaktem a+b und eine andere mit losem a und b — beide dauerhaft.
So bleibt jedes Ereignis bei der neuesten Gruppe, die es je beansprucht hat, und
das ist ein laufendes Maximum, also überall dasselbe.

Eine **aufgelöste**-Marke (Migration 0036, `event_group_tombstones`) überlebt die
Zeile. Sonst wird eine Auflösung still rückgängig gemacht: das auflösende Gerät
hört sein eigenes Ereignis nie wieder, während eine Aktualisierung, die ein
anderes Gerät vor der Nachricht geschrieben hat, danach noch eintrifft — und ohne
Zeile, gegen die man sie vergleichen könnte, legt sie die Gruppe wieder an, nur
dort. Die Marke reist auch im Snapshot mit, aus demselben Grund wie die Gruppen
selbst.

`event_group.updated` trägt die **komplette** Mitgliederliste, nicht die Änderung
daran. Eine Gruppe ist klein, nur als Ganzes sinnvoll — und zwei Geräte, die
dieselben Termine unabhängig voneinander gruppieren, sollen **konvergieren** statt
ihre Zutritte und Austritte zu einer Menge zu verschränken, die keines von beiden
gemeint hat. Es gewinnt der letzte Schreiber, und zwar auf einem Wert, den der
Nutzer sieht und notfalls neu setzt.

Beim Anwenden wird die Mitgliedschaft deshalb **ersetzt**, nicht zusammengeführt,
und ein ankommendes Mitglied wird seiner bisherigen lokalen Gruppe entrissen (der
eindeutige Index `event_group_members_event_uidx` erzwingt genau das). Bleibt jene
mit weniger als zwei Mitgliedern zurück, wird sie in derselben Transaktion
gelöscht — eine „Gruppe" aus einem Termin ist keine.

#### 19.2.1 Einstellungs-Synchronisation: Granularität

Nicht alle Einstellungen sind geräteübergreifend sinnvoll. Sie werden in drei Kategorien unterteilt:

| Einstellung | Standardverhalten | Konfigurierbar? |
|---|---|---|
| **Immer synchronisiert** | | |
| Kalenderfarben | ✅ Sync | ❌ Nein |
| Bevorzugte Ansicht (Tag/Woche/Monat etc.) | ✅ Sync | ✅ Ja |
| Wochenanfang (Mo/So) | ✅ Sync | ✅ Ja |
| KW-Anzeige (Monatsansicht, optional) | ✅ Sync | ✅ Ja |
| Sprache / Locale | ✅ Sync | ✅ Ja |
| Sound-Konfiguration (Container-, Termin- & Aufgaben-Ebene) | ✅ Sync | ✅ Ja |
| Benutzerdefinierte Sound-Dateien (Audiodaten) | ✅ Sync | ✅ Ja |
| Standard-Erinnerungszeiten (Termine & Aufgaben getrennt) | ✅ Sync | ✅ Ja |
| Erledigte Aufgaben anzeigen | ✅ Sync | ✅ Ja |
| **Nie synchronisiert (immer gerätespezifisch)** | | |
| Fenstergröße & -position | ❌ Lokal | ❌ Nein |
| Systemintegration (.ics, webcal://) | ❌ Lokal | ❌ Nein |
| Startmenü-Eintrag für Benachrichtigungen (Windows, §17.5) – eine Datei je Rechner und Windows-Benutzer, keine Einstellung | ❌ Lokal | ❌ Nein |
| Geräte-ID | ❌ Lokal | ❌ Nein |
| Darstellung Hell / Dunkel / System – bewusst je Gerät (`aperio.ui.themeMode` in `localStorage` bzw. AsyncStorage) | ❌ Lokal | ❌ Nein |
| Adapter-Zugangsdaten (Sync-, Daten-, Videokonferenz-Adapter) | Lokal (Keychain); **bei aktivem E2E** zusätzlich Ende-zu-Ende-verschlüsselt synchronisiert (§19.7) | ❌ Fest an E2E gekoppelt |
| **Konfigurierbar durch Nutzer** | | |
| Sync-Adapter-Auswahl (welcher Adapter aktiv) | Standard: ✅ Sync | ✅ Ja |
| Tastaturkürzel-Belegung | Standard: ✅ Sync (via `shortcut.*`-Ereignisse) | ✅ Ja |
| Snooze-Optionen | Standard: ✅ Sync | ✅ Ja |

Bevorzugte Ansicht und Snooze-Optionen gibt es als Einstellung noch nicht. Ihre Schlüssel (`view.preferred`, `snooze.options`) kommen erst in die Whitelist (`crates/sync-engine/src/whitelist.rs`), wenn es die Einstellung gibt. Die Darstellung Hell / Dunkel / System gibt es, sie bleibt aber bewusst auf dem Gerät (ein helles Büro und ein OLED-Laptop wollen Verschiedenes), also kommt `appearance.*` nicht in die Whitelist. Die Aufräumrunde 2026-12 hat die vorab eingetragenen Schlüssel entfernt.

Konfigurierbare Einstellungen können unter `Einstellungen → Synchronisation → Einstellungen synchronisieren` individuell ein- oder ausgeschaltet werden. Das ermöglicht z.B. unterschiedliche Spracheinstellungen pro Gerät bei sonst vollständiger Synchronisation.

Das `settings.updated`-Ereignis trägt immer den Einstellungsschlüssel und den neuen Wert – niemals die gesamte Einstellungsdatei – damit feldweise Zusammenführung (Abschnitt 19.3) auch für Einstellungen funktioniert.

> **Hinweis zur Tabelle:** Die Tabelle deklariert, **ob** etwas synchronisiert wird – nicht über welchen Ereignistyp. Tastaturkürzel-Belegungen werden zwar wie Einstellungen behandelt (inklusive Toggle), nutzen aber eigene Ereignistypen (`shortcut.set`, `shortcut.reset`, `shortcut.cleared`) statt `settings.updated`. Farb-Labels und Plugin-Metadaten sind hingegen **keine Einstellungen** und tauchen in dieser Tabelle nicht auf – sie werden über `color_label.*` bzw. `plugin.*` synchronisiert (siehe Ereignistypen in Abschnitt 19.2).

#### 19.2.2 Synchronisation benutzerdefinierter Sound-Dateien

Die Sound-Konfiguration (welche Datei für welchen Container bzw. welchen Termin/welche Aufgabe) ist nur dann auf anderen Geräten nutzbar, wenn die referenzierten Audiodateien dort ebenfalls vorhanden sind. Deshalb werden benutzerdefinierte Sound-Dateien **zusammen mit der Konfiguration synchronisiert**.

**Ablagestruktur im Sync-Speicher:**

```
sync/
├── log/                        # Ereignis-Logs (wie bisher)
├── assets/
│   └── sounds/
│       ├── <sha256-hash>.mp3   # Datei, benannt nach ihrem Inhalt-Hash
│       ├── <sha256-hash>.wav
│       └── ...
└── meta.json
```

Audiodateien werden **inhaltsbasiert benannt** (SHA-256-Hash des Dateiinhalts). Das hat drei Vorteile:

- Keine Duplikate: Dieselbe Datei wird nur einmal hochgeladen, egal unter welchem Namen der Nutzer sie gespeichert hat
- Kein Überschreiben: Eine Datei mit demselben Hash existiert bereits → kein Upload nötig
- Integritätsprüfung: Beim Download wird der Hash verifiziert

Die Sound-Konfiguration referenziert Dateien über ihren Hash. Lokal legt die App die Datei unter dem ursprünglichen Nutzernamen ab; die Hash-Zuordnung wird in SQLite gespeichert.

**Upload-Verhalten:**

Beim Hinzufügen einer neuen Sound-Datei prüft die App, ob der Hash bereits im Sync-Speicher existiert (`assets/sounds/<hash>.mp3`). Nur wenn nicht, wird die Datei hochgeladen. Das `settings.updated`-Ereignis für die Sound-Konfiguration enthält den Hash, nicht den lokalen Dateipfad.

**Größenbeschränkung:**

Benutzerdefinierte Sound-Dateien sind auf **5 MB pro Datei** begrenzt, um den Sync-Speicher nicht unnötig zu belasten. Bei Überschreitung wird der Nutzer beim Hinzufügen der Datei informiert.

### 19.3 Konfliktauflösung

Da zwei Geräte dasselbe Objekt gleichzeitig ändern können, wird folgende Strategie angewendet:

**Automatische Zusammenführung** (wo möglich): Wenn zwei Geräte unterschiedliche Felder desselben Objekts (Termin, Aufgabe, Aufgabenliste, Kalender etc.) ändern – z.B. Gerät A ändert den Titel eines Termins, Gerät B ändert den Ort – werden beide Änderungen zusammengeführt; kein Konflikt.

**Nutzer-Entscheidung** (bei echtem Konflikt): Wenn zwei Geräte dasselbe Feld unterschiedlich ändern, wird ein Konflikt-Dialog angezeigt (Beispiel: Termin-Titel):

```
┌─────────────────────────────────────────────────────┐
│  Konflikt: "Teammeeting"                            │
│                                                     │
│  Dieses Gerät:      "Teammeeting Q2"                │
│  Anderes Gerät:     "Teammeeting Q3"                │
│  (vor 3 Minuten auf MacBook geändert)               │
│                                                     │
│  [Meine Version behalten]  [Andere Version nehmen]  │
└─────────────────────────────────────────────────────┘
```

Konflikte werden per `aria-live` angekündigt und sind vollständig per Tastatur auflösbar.

**Neuer gewinnt** (DESIGN-sync-snapshot-coverage.md, Abschnitt E): Jede Zeile hat eine Uhr (`sync_row_clock`), die jede eigene und jede übernommene Änderung stempelt. Eine Änderung, die älter ist als ihre Zeile, gewinnt nicht, auch wenn sie spät ankommt (offline geschrieben, gewachsene Datei): Eine Schreibung der ganzen Zeile wird übersprungen, eine Feld-Zusammenführung wägt die Uhr wie `updated_at`. Ein Löschen verliert nur gegen eine neuere Schreibung der ganzen Zeile, nie gegen eine Feldänderung, sonst liefen löschendes und bearbeitendes Gerät auseinander.

### 19.4 Lokaler SQLite-Cache & Zustandsrekonstruktion

Beim Start liest die App alle noch nicht lokal angewandten Log-Ereignisse vom Sync-Speicher, wendet sie auf den lokalen SQLite-Cache an und hat damit den aktuellen Stand. Das Log ist die **Quelle der Wahrheit** (Source of Truth); SQLite ist der schnelle lokale Spiegel.

```
Sync-Speicher (Log-Dateien)
        │
        ▼ neue Ereignisse lesen & anwenden
Local SQLite Cache ──► App UI
        │
        ▼ neue lokale Änderungen als Ereignisse schreiben
Sync-Speicher (neues .jsonl hochladen)
```

Log-Kompaktierung: Alte Log-Dateien werden periodisch zu einem Snapshot zusammengefasst. Die vollständige Spezifikation der Kompaktierungs-Trigger und des Algorithmus findet sich in Abschnitt 19.10.

### 19.5 Sync-Adapter-Architektur

Analog zu den Daten-Adaptern (Abschnitt 6.1) wird jeder Sync-Adapter als **eigenständiges Crate** im Cargo-Workspace entwickelt. Die vollständige Workspace-Struktur inkl. aller Sync-Adapter-Crates ist in Abschnitt 6.1 und 23 dokumentiert.

```
crates/
├── sync-core/                  # Gemeinsames Trait & Ereignisformat
├── adapter-webdav/        # WebDAV (verschlüsselt & unverschlüsselt)
├── adapter-ftp/           # FTPS
├── adapter-sftp/          # SFTP
└── adapter-dropbox/       # Dropbox API v2
```

Google Drive und der Ordner-Spiegel stehen nicht in dieser Liste: Drive ist
`adapter-google::drive`, der Spiegel ist `adapter-local::mirror`. Ein Adapter
je Anbieter, und beide Anbieter tragen zwei Rollen.

#### Das `sync-core`-Crate

```rust
#[async_trait]
pub trait SyncAdapter: Send + Sync {
    /// Neue Log-Dateien vom Sync-Speicher herunterladen
    async fn fetch_new_logs(&self, since: &DeviceTimestamp) -> Result<Vec<LogFile>>;
    /// Lokale Log-Datei hochladen
    async fn push_log(&self, log: &LogFile) -> Result<()>;
    /// Snapshot hochladen (nach Kompaktierung)
    async fn push_snapshot(&self, snapshot: &Snapshot) -> Result<()>;
    /// Aktuellen Snapshot herunterladen
    async fn fetch_snapshot(&self) -> Result<Option<Snapshot>>;
    /// Verbindung testen
    async fn test_connection(&self) -> Result<()>;
}
```

### 19.6 Geplante Sync-Adapter (v1.0)

| Adapter | Protokoll | Auth | Verschlüsselung (Transport) | Implementierung |
|---|---|---|---|---|
| **WebDAV** | WebDAV (RFC 4918) | Basic / Digest / OAuth2 | TLS (HTTPS) optional | `reqwest` + `quick-xml` |
| **FTPS** | FTP über TLS | Benutzername / Passwort | TLS | `suppaftp` (pure Rust, mit `rustls`) |
| **SFTP** | SSH File Transfer Protocol | Passwort / SSH-Key | SSH (immer verschlüsselt) | `russh` + `russh-sftp` (pure Rust, mobile-tauglich) |
| **Dropbox** | Dropbox API v2 | OAuth2 | TLS (immer) | `reqwest` + Dropbox API |
| **Google Drive** | Google Drive API v3 | OAuth2 | TLS (immer) | `google-apis-rs` |
| **Lokales Dateisystem** | Dateisystem | Keine | Keine (Nutzer verantwortlich) | `std::fs` |

> **Plattform-Hinweis:** Alle Sync-Adapter sind als reine Rust-Crates implementiert und nutzen keine plattformspezifischen System-APIs für die Protokollabwicklung. Das bedeutet: Auch wenn iOS/Android FTP/SFTP nicht "nativ" unterstützen, funktionieren die Adapter auf Mobile-Plattformen genauso wie auf Desktop – wir implementieren das Wire-Protokoll selbst und brauchen nur TCP/TLS, was überall verfügbar ist. Für SFTP wurde bewusst `russh` (pure Rust) statt `ssh2` (libssh2-Bindings) gewählt, um die Cross-Compilation für Mobile-Targets zu vereinfachen.

### 19.7 Ende-zu-Ende-Verschlüsselung (optional)

Konfigurierbar pro Sync-Adapter: Der Nutzer kann ein Passwort (oder einen Schlüssel) festlegen, mit dem alle Log-Dateien und Snapshots **vor dem Hochladen** verschlüsselt werden. Der Sync-Speicher sieht nur verschlüsselte Blobs.

- Algorithmus: **AES-256-GCM** (authentifizierte Verschlüsselung)
- Schlüsselableitung: **Argon2id** aus dem Nutzer-Passwort
- Implementierung: `aes-gcm` + `argon2` Rust-Crates
- Der Schlüssel wird **niemals** auf dem Sync-Speicher abgelegt; er muss auf jedem Gerät separat eingegeben werden

> **Hinweis:** Bei aktivierter E2E-Verschlüsselung ist eine Schlüsselwiederherstellung ohne das Passwort nicht möglich. Ein Hinweis darauf wird bei der Einrichtung prominent angezeigt.

**Account-Zugangsdaten (nur bei E2E).** Adapter-Zugangsdaten (CalDAV-/WebDAV-Passwörter, OAuth-Refresh-Tokens, API-Tokens) liegen normalerweise ausschließlich lokal im OS-Keyring (§6.6). **Ist E2E aktiv, werden sie zusätzlich Ende-zu-Ende-verschlüsselt synchronisiert** — als `credential.set`-Ereignisse im (dann verschlüsselten) Event-Log und im `credentials`-Block des (verschlüsselten) Snapshots —, damit Accounts auf allen Geräten ohne erneute Eingabe funktionieren. (Ein Gegenstück `credential.cleared` für einen einzeln entfernten Slot war vorgesehen, wurde aber nie gesendet; die Aufräumrunde 2026-12 hat es entfernt.) Die Kopplung ist **fest**: kein E2E → kein Credential-Sync; bei E2E-aus bleiben Zugangsdaten strikt lokal.

- **Single Chokepoint:** Genau eine Stelle (`credential_sync.rs`) verwandelt ein Secret in ein Ereignis, doppelt gegated (E2E muss an sein **und** der Slot muss syncbar sein).
- **Syncbare Slots:** nur `password`, `refresh_token`, `api_token`. Kurzlebige Access-Tokens (pro Gerät aus dem Refresh-Token neu ableitbar) und der E2E-Schlüssel selbst werden **nie** synchronisiert — sowohl beim Senden als auch beim Anwenden per Allowlist erzwungen.
- **Übergänge:** E2E nachträglich aktivieren → alle bestehenden lokalen Zugangsdaten werden in den jetzt verschlüsselten Log gepusht. E2E deaktivieren → der lokale E2E-Pref wird **zuerst** gelöscht (das stoppt weitere Credential-Emits, gated die Kompaktierung, und der für den Downgrade gebaute Adapter ist dadurch echt unverschlüsselt), dann werden die Credential-Ereignisse aus den Logs **und** der `credentials`-Block aus dem Snapshot entfernt (Strip/Purge); lokal bleiben die Zugangsdaten im Keyring erhalten. Die lokalen, noch ausstehenden Dateien (`pending/`) tragen ihre Credential-Ereignisse weiter: Der Push lässt sie weg, solange E2E aus ist (`outgoing_log`, der eine Weg nach draußen), und der Compactor misst gegen dieselbe ausgehende Form (DESIGN-sync-snapshot-coverage.md, Prüfrunde 2).

**Robustheit der Übergänge.** Der Deaktivieren-Vorgang ist **idempotent**: Wird er unterbrochen (z. B. Netzwerkabbruch, nachdem ein Teil der Logs bereits als Klartext neu geschrieben wurde), kann er gefahrlos erneut ausgeführt werden — bereits als Klartext vorliegende Logs werden beim erneuten Lauf toleriert (AES-GCM authentifiziert; ein Klartext-Blob scheitert an der Entschlüsselung und wird unverändert übernommen) statt einen Entschlüsselungsfehler auszulösen, der den Datensatz halb-konvertiert blockieren würde. Gleichzeitige, **gegenläufige** Übergänge auf zwei Geräten (eines aktiviert, eines deaktiviert) werden nur über `meta.json` koordiniert (Last-Write-Wins); da der Sync-Speicher keine atomare Vergleichs-und-Setze-Operation bietet, ist dieser seltene Fall nicht vollständig ausschließbar — das unterlegene Gerät erkennt die Diskrepanz beim nächsten Abgleich und richtet sich neu ein (kein Datenverlust und kein Klartext-Leak von Credentials, da deren Emit fest an den lokalen E2E-Pref gekoppelt ist).

### 19.8 Sync-Auslöser

| Auslöser | Verhalten |
|---|---|
| **Bei jeder Änderung** | Neue Log-Einträge werden sofort hochgeladen (sofern Verbindung vorhanden); bei fehlender Verbindung gepuffert |
| **Aktualisierungs-Intervall** | Vollständiger Abgleich (fetch + push) im einen Aktualisierungs-Intervall (Standard: 5 Minuten; siehe unten) |
| **Manuell** | Per Button in der Statusleiste |
| **App-Start** | Automatischer Abgleich beim Start |
| **App-Beenden** | Ausstehende lokale Änderungen werden vor dem Beenden hochgeladen |

**Das eine Aktualisierungs-Intervall** (Toni, 2026-11-09). `Einstellungen → Allgemein → Aktualisierungs-Intervall` (Schlüssel `sync.intervalMinutes`, synchronisiert, 1 bis 1440 Minuten, Standard 5, Auswahl 1/5/15/30/60/240) bestimmt, wie oft Aperio, solange es geöffnet ist:

- mit den anderen Geräten synchronisiert (nur mit Sync-Ziel; am Desktop mit Rückfall-Verzögerung nach Fehlschlägen),
- externe Kalender, Aufgabenlisten und Kontakte neu holt (Desktop: `CacheRefresher`, vorher fest 30 Minuten ohne Einstellung; Handy: eine Runde je Intervall im Vordergrund, `mobile/src/api/periodicRound.ts`, vorher nur mit Sync-Ziel),
- Kontakte abgleicht (vorher eigene Auswahl `contacts.syncIntervalMinutes`, Standard 60),
- und wie lange der Desktop-Planer seinen Stand externer Erinnerungen hält (vorher fest 5 Minuten).

Es gilt mit und ohne Sync-Ziel und ist auch ohne einstellbar. Unter `Synchronisation` und `Kontakte` steht ein Satz mit einem Knopf nach Allgemein. Eine Änderung hier misst jede Wartezeit sofort neu (`interval_changed`), ohne zusätzlichen Durchlauf der Synchronisation, der Aktualisierung externer Daten und der Kontakte. Nur der Erinnerungs-Planer am Desktop plant sofort neu: Ist sein Stand externer Erinnerungen älter als ein verkürztes Intervall, liest er ihn dabei neu. Ein Wert von einem anderen Gerät wirkt ebenso, am Desktop nach dem Durchlauf, der ihn brachte, auch wenn er in einem Schnappschuss kam (Beitreten, Wiederaufnahme), am Handy ab der nächsten Wartezeit; die Hintergrund-Synchronisation des Handys meldet sich dann mit dem neuen Takt neu an. Der Resolver steht einmal in `sync_engine::resolve_sync_interval_minutes`, gelesen über `host_core::user_prefs::sync_interval_minutes`. Die Hintergrund-Synchronisation des Handys wünscht sich das Intervall, mindestens 15 Minuten. Kosten: am Desktop werden externe Server standardmäßig alle 5 statt alle 30 Minuten gefragt.

### 19.9 Statusanzeige & Barrierefreiheit

- Sync-Status dauerhaft in der Statusleiste sichtbar: `✓ Synchronisiert`, `↑ Wird hochgeladen…`, `⚠ Konflikt`, `✗ Keine Verbindung`
- Per `aria-live="polite"` werden Statusänderungen angekündigt
- Konflikte werden zusätzlich als Systembenachrichtigung gemeldet
- Detailliertes Sync-Protokoll unter `Einstellungen → Synchronisation → Protokoll` einsehbar

### 19.10 Snapshot-Generierung & Log-Kompaktierung

#### Was ist ein Snapshot?

Ein Snapshot ist eine vollständige Momentaufnahme des gesamten App-Zustands zu einem bestimmten Zeitpunkt – alle Termine, Aufgaben, Kalender- und Aufgabenlisten-Konfigurationen, Einstellungen und Sound-Referenzen, serialisiert als JSON (bzw. verschlüsselter Blob bei aktivierter E2E-Verschlüsselung). Er ersetzt konzeptionell alle Log-Ereignisse bis zu seinem Zeitstempel und dient neuen Geräten als Ausgangspunkt.

```
sync/
├── log/
│   ├── 2025-05-01T08-00-00Z_device-a.jsonl
│   ├── 2025-05-10T14-22-11Z_device-b.jsonl
│   └── 2025-05-12T09-14-22Z_device-a.jsonl
├── snapshot.json          # Aktueller Snapshot (ersetzt alle Logs vor snapshot_timestamp)
└── meta.json
```

#### `meta.json` – Geräteregister

`meta.json` ist die zentrale Koordinationsdatei. Sie ist bewusst **immer unverschlüsselt** (auch bei aktivierter E2E-Verschlüsselung), damit Versionsfelder und der E2E-Status ohne Passwort lesbar sind. Sie enthält:

```json
{
  "schema_version": 1,
  "min_app_version": "1.0.0",
  "e2e_enabled": false,
  "snapshot_timestamp": "2025-05-01T00:00:00Z",
  "gc_horizon": "2025-04-17T00:00:00Z",
  "devices": {
    "device-a": {
      "name": "Desktop-PC",
      "last_seen_log": "2025-05-12T09:14:22Z",
      "last_seen": "2025-05-12T09:14:25Z",
      "app_version": "1.2.0",
      "stale": false
    },
    "device-b": {
      "name": "MacBook",
      "last_seen_log": "2025-05-10T14:22:11Z",
      "last_seen": "2025-05-12T07:03:40Z",
      "app_version": "1.1.3",
      "stale": false
    }
  }
}
```

Nach jedem erfolgreichen Sync-Durchlauf aktualisiert ein Gerät seinen eigenen `last_seen_log`- und `app_version`-Eintrag, dazu ob es genau ist (`exact`), welche Dateien es nicht lesen kann (`unreadable`) und welche in seinem `pending/` liegen (`pending`; DESIGN-sync-snapshot-coverage.md). `last_seen_log` ist der **„held horizon"** des Geräts — `max(Fetch-Cursor, eigenes neuestes Log)`, also der Zeitpunkt, bis zu dem es jedes Ereignis hält (angewendete fremde + selbst geschriebene). `stale: true` wird gesetzt, wenn der `last_seen_log` eines Geräts unter den `gc_horizon` fällt — die Logs, die es zum inkrementellen Aufholen bräuchte, sind bereits gelöscht (Schritt 6 des Kompaktierungs-Algorithmus). Zurück nimmt es nur die Wiederaufnahme, nachdem sie den Snapshot geholt hat; Herzschlag und Compactor übernehmen es, und ein so markiertes Gerät verdichtet nicht, auch nicht von Hand. `gc_horizon` ist die (monoton steigende) **GC-Obergrenze**: jede Log-Datei mit `timestamp < gc_horizon` wurde gelöscht und kann nicht mehr inkrementell nachgeladen werden — abwesend (`null`) bedeutet, dass noch nie ein Log gelöscht wurde (frischer ODER Alt-Datensatz), sodass die Stale-Prüfung niemandem auslöst. `min_app_version` wird bei einem Schema-Upgrade auf die aktuelle App-Version gesetzt (Abschnitt 19.13).

#### `last_seen` — die Wanduhr neben dem Horizont

`last_seen_log` klingt wie ein Lebenszeichen und ist keins: es ist ein **Inhalts**-Horizont. Auf einem Datensatz, auf dem gerade nichts passiert, bewegt es sich nicht, egal wie oft ein Gerät synchronisiert — ein Laptop, der alle 15 Minuten einen Durchlauf macht, und einer, der zuletzt im März geöffnet wurde, veröffentlichen denselben unveränderten Zeitstempel. Die Frage „ist dieser Eintrag noch ein Gerät oder ein Überbleibsel" kann `last_seen_log` also nicht beantworten.

`last_seen` beantwortet genau sie: die Wanduhr des letzten abgeschlossenen Durchlaufs, geschrieben vom Heartbeat und vom Compactor. Das Feld ist **additiv und optional** — kein `SCHEMA_VERSION`-Bump, ältere Aperio-Versionen ignorieren den Schlüssel. Fehlt es, ist die Antwort „unbekannt" und ausdrücklich **nicht** der Inhalts-Horizont ersatzweise: genau diese Verwechslung soll das Feld beenden.

Der Heartbeat vergleicht den Stempel **grob** — nur wenn er älter als das Auffrischungsfenster (12 Stunden) ist, gilt der Eintrag als veraltet. Jede andere Bedingung dort ist eine Gleichheit; eine Wanduhr gleich zu behandeln würde den Push-Skip unerreichbar machen (der Stempel unterscheidet sich per Definition in jedem Durchlauf), und ein ruhiger Datensatz wäre wieder bei einem GET plus PUT je Gerät und Durchlauf.

#### Ein Gerät aus der Registry entfernen

Einträge von Neuinstallationen und Testgeräten bleiben stehen. Das ist nicht nur unordentlich: der Compactor deckelt seinen GC-Schnitt auf den **niedrigsten** held horizon über alle **registrierten** Geräte, ein toter Eintrag hält also Logdateien am Leben, die nie jemand liest.

`MetaJson::remove_device` / `OnboardingService::forget_device` nehmen den Eintrag und sonst nichts:

- Die **Logdateien bleiben**. Sie sind Datensatz-Inhalt, nicht Gerätezustand — der Compactor löscht jede, sobald der Snapshot sie abdeckt. Sie hier von Hand zu entfernen würde Ereignisse löschen, die noch kein Gerät eingearbeitet hat.
- Es ist **kein Entzug**. Ein noch laufendes Gerät trägt sich beim nächsten Durchlauf wieder ein. Schlimmster Fall eines Irrtums: es lädt den Snapshot statt Logs nachzuspielen — langsamer, nicht verlustbehaftet.
- Das **eigene** Gerät wird abgelehnt. Der nächste Heartbeat würde den Eintrag sofort zurückschreiben, die Geste läse sich also als kaputter Knopf statt als abgelehnte Entscheidung. Wer sie sucht, meint „nicht mehr synchronisieren" — das ist Trennen.

Beide Oberflächen zeigen das unter Einstellungen → Synchronisation → Geräte, zusammen mit dem Namen, unter dem **dieses** Gerät auftaucht (`sync.deviceName`, gerätelokal, absichtlich **nicht** in der `SYNC_WHITELIST` — ein synchronisierter Gerätename gäbe allen Geräten denselben). Der Desktop schlägt den Rechnernamen vor, Mobil `Constants.deviceName`; beides nur ein Vorschlag, gespeichert wird erst beim Speichern.

#### Kompaktierungs-Trigger

Kompaktierung wird ausgelöst, wenn **einer** der folgenden Schwellwerte überschritten wird (konfigurierbar):

| Schwellwert | Standard |
|---|---|
| Anzahl Log-Ereignisse seit letztem Snapshot | 1.000 Ereignisse |
| Zeit seit letztem Snapshot | 30 Tage |
| Gesamtgröße aller Log-Dateien | 50 MB |

Die Prüfung erfolgt bei jedem Sync-Durchlauf. Auslösendes Gerät ist dasjenige, das den Schwellwert zuerst erkennt.

#### Kompaktierungs-Algorithmus

```
1. Alle Log-Dateien seit dem letzten Snapshot herunterladen
2. Log-Ereignisse chronologisch sortieren und auf den letzten
   Snapshot-Zustand anwenden → neuer Gesamtzustand
3. Neuen Snapshot generieren und hochladen (snapshot.json),
   gestempelt mit snapshot_ts = max(eigenes neuestes Log,
   Fetch-Cursor) — dem tatsächlich gehaltenen Inhalt, nicht
   Utc::now(). Ein beitretendes Gerät übernimmt diesen Wert als
   Start-Cursor.
4. meta.json aktualisieren: snapshot_timestamp = snapshot_ts.

5. GC-Schnitt berechnen:
   safe_cutoff = max(niedrigster held_horizon aller Geräte,
                     snapshot_ts − Aufbewahrungsfenster)   [Default 14 Tage]
   → Der erste Term (konservativ) löscht NIE ein Log, das ein noch
     bekanntes Gerät — auch ein parallel kompaktierendes mit
     niedrigerem Horizont — noch nicht hat (Datenverlust-Schutz bei
     gleichzeitiger Kompaktierung ohne ETag-Sperre).
   → Der zweite Term begrenzt, wie weit EIN zurückliegendes Gerät den
     Schnitt zurückhält: ein länger als das Fenster offline gewesenes
     Gerät wird aufgegeben (seine alten Logs werden gelöscht, es
     übernimmt bei Rückkehr den Snapshot) — so wachsen die Logs nicht
     unbegrenzt hinter einem dauerhaft offline Gerät (der ursprüngliche
     Report).
   gc_horizon = max(bisheriger gc_horizon, safe_cutoff) — MONOTON
   (Löschungen sind endgültig), in meta.json veröffentlicht.

6. Geräte, deren held_horizon (last_seen_log) < gc_horizon ist,
   als "stale" markieren: die Logs zum inkrementellen Aufholen sind
   gelöscht. Ein Gerät nur HINTER dem Snapshot, aber ≥ gc_horizon,
   bleibt unmarkiert (es holt über die aufbewahrten Logs auf).

7. Nichts löschen, solange ein aktives Gerät (nicht "stale", Horizont
   im Aufbewahrungsfenster) in meta.json nicht als "genau" eingetragen
   ist, dieses eingeschlossen: Es muss erst über alle Dateien
   nachholen (DESIGN-sync-snapshot-coverage.md). Dann auch gc_horizon
   nicht anheben und niemanden als "stale" markieren (Schritte 5 und 6
   entfallen), denn es wurde nichts gelöscht.

8. Sonst die Logs NEU auflisten (ein Gerät kann während der
   Kompaktierung angehängt haben) und jede Log-Datei mit Zeitstempel
   STRIKT < safe_cutoff löschen, deren JEDES Ereignis, wie es jetzt
   dasteht, eigenes ist oder beim Bau des Snapshots angewendet war, deren
   jüngstes Ereignis älter ist als das Aufbewahrungsfenster, und die dieser
   Compactor so lange unverändert gesehen hat (das Fenster zählt ab dem
   Eintreffen und neu ab jedem Wachstum). Nicht
   nach dem Namen gegen den Cursor: Eine Sitzungsdatei mit altem Namen
   kann gestern gewachsen sein. Eine leere oder unlesbare Datei wird nie
   gelöscht, und keine, die ein aktives Gerät in meta.json als für seinen
   Build unlesbar nennt (`unreadable`): Ein Update dort liest sie wieder.

Die eigenen ausstehenden Dateien (pending/, Stempel vor dem Schnitt)
räumt der Compactor nur weg, wenn ihre Kopie im Sync-Speicher
mindestens so lang ist. Eine längere bleibt für den Push der nächsten
Runde, und ihre entfernte Kopie wird in Schritt 8 nicht gelöscht: Die
anderen Geräte lesen Logs, nicht den Snapshot.

Jedes Gerät nennt in meta.json die Dateien in seinem pending/
(`pending`), bevor eine davon hochgeht, und Schritt 8 löscht keine Datei,
die ein Gerät so nennt: Es lädt sie vielleicht noch einmal ganz hoch, und
eine gelöschte käme so zurück. Genannt wird zu Beginn jeder Runde und vor
jedem Push; eine leere Datei nicht, sie geht nie hoch. Was ein Build vor 0.2.0
dort hinterließ, wird einmal geordnet (DESIGN-sync-snapshot-coverage.md, C).
```

#### Umgang mit veralteten Geräten ("stale")

Wenn ein Gerät länger offline war als der Kompaktierungszeitraum, fehlen ihm Logs, die bereits gelöscht wurden. Beim nächsten Start erkennt es seinen `stale`-Status in `meta.json` und lädt automatisch den aktuellen Snapshot als neuen Ausgangspunkt:

```
┌─────────────────────────────────────────────────────┐
│  Dieses Gerät war lange offline                     │
│                                                     │
│  Einige Änderungen wurden kompaktiert. Der          │
│  aktuelle Datenstand wird jetzt vollständig         │
│  heruntergeladen (Snapshot vom 01.05.2025).         │
│                                                     │
│  Lokale Änderungen seit dem letzten Sync            │
│  dieses Geräts werden zusammengeführt.              │
│                                                     │
│  [Fortfahren]                                       │
└─────────────────────────────────────────────────────┘
```

Danach wendet es alle noch vorhandenen Log-Dateien, seine eigenen eingeschlossen, und seine noch nicht hochgeladenen Änderungen in einem Durchgang nach Zeit an (DESIGN-sync-snapshot-coverage.md): Eine Änderung gilt nur, wo sie neuer ist als ihre Zeile (Abschnitt 19.3), ohne Konfliktmeldung. So kommen lokale Änderungen und schon übernommene zurück, die der Snapshot überschrieben hat. Dasselbe Nachholen läuft einmal in der Runde auf jedem Gerät, dessen Anwendungsprotokoll nicht als genau gilt (beigetreten oder wiederaufgenommen vor dieser Regel).

### 19.11 Onboarding: Neue Instanz verbindet sich mit bestehendem Datensatz

Der folgende Ablauf beschreibt, was passiert, wenn die App auf einem neuen Gerät zum ersten Mal gestartet und mit einem bereits befüllten Sync-Speicher verbunden wird.

#### Schritt 1 – Geräte-Registrierung

Beim allerersten Start generiert die neue Instanz eine eindeutige `device_id` (UUID v4) und speichert diese dauerhaft lokal. Der Nutzer vergibt optional einen Gerätenamen ("Laptop", "Büro-PC").

#### Schritt 2 – Sync-Adapter einrichten

Der Nutzer wählt den Sync-Adapter und gibt Zugangsdaten ein. Die App prüft die Verbindung sofort per `test_connection()`. Zugangsdaten werden ausschließlich in der lokalen Keychain gespeichert.

#### Schritt 3 – Bestehenden Datensatz erkennen

Die App prüft, ob `meta.json` im Sync-Speicher existiert. Ist dies der Fall, zeigt sie einen Auswahl-Dialog:

```
┌─────────────────────────────────────────────────────┐
│  Bestehender Datensatz gefunden                     │
│                                                     │
│  Snapshot vom: 01. Mai 2025                         │
│  Bekannte Geräte: Desktop-PC, MacBook               │
│                                                     │
│  [Datensatz übernehmen]      [Neu beginnen]         │
└─────────────────────────────────────────────────────┘
```

"Neu beginnen" legt einen frischen Datensatz an und überschreibt den bestehenden – mit expliziter Warnung und Bestätigung. Dabei löscht es die Log-Dateien des alten Datensatzes (nur nach Namen, auch unter einem anderen Schlüssel) und ersetzt seinen Snapshot durch den Stand dieses Geräts; sonst holte das Nachholen sie wieder herein, hier oder auf einem später beitretenden Gerät (DESIGN-sync-snapshot-coverage.md).

#### Schritt 4 – E2E-Passwort (falls aktiv)

Ist E2E-Verschlüsselung aktiviert (erkennbar an einem Flag in `meta.json`, das selbst unverschlüsselt ist), fragt die App nach dem Passwort und leitet daraus den Entschlüsselungsschlüssel ab. Ohne korrektes Passwort ist kein Zugriff auf Snapshot oder Logs möglich.

#### Schritt 5 – Snapshot herunterladen & anwenden

Die App lädt `snapshot.json` herunter, entschlüsselt ihn falls nötig, und befüllt damit den lokalen SQLite-Cache. Der Nutzer sieht einen Fortschrittsbalken mit Statusmeldung ("Daten werden geladen…"), der auch per `aria-live` angekündigt wird.

#### Schritt 6 – Neuere Log-Ereignisse anwenden

Alle vorhandenen Log-Dateien werden heruntergeladen, auch solche mit einem Namen vor `snapshot_timestamp`: Eine Sitzung kann nach dem Snapshot weitergewachsen sein. Ihre Ereignisse werden gemeinsam nach Zeit angewendet. Was der Snapshot als enthalten nennt (`covered_event_ids`), gilt als angewendet; sonst gilt eine Änderung nur, wo sie neuer ist als ihre Zeile (Abschnitt 19.3). Das Gerät ist damit vollständig auf dem aktuellen Stand, und sein Anwendungsprotokoll ist genau (DESIGN-sync-snapshot-coverage.md).

#### Schritt 7 – Sound-Dateien nachladen

Die App ermittelt alle Sound-Hashes, die in der synchronisierten Konfiguration referenziert werden, prüft welche lokal fehlen und lädt diese aus `sync/assets/sounds/` nach.

#### Schritt 8 – Konten verbinden

Zugangsdaten (OAuth2-Tokens, API-Tokens, Basic-Auth) sind nicht im Sync-Speicher enthalten und müssen pro Gerät neu eingerichtet werden. Die App zeigt eine Liste aller bekannten Konten (Name, Typ und Capabilities kommen aus dem Snapshot) und fordert für jedes zur Anmeldung auf:

```
┌─────────────────────────────────────────────────────┐
│  Konten verbinden                                   │
│                                                     │
│  Arbeit (Google – Kalender, Aufgaben)  [Anmelden]   │
│  Privat (iCloud – Kalender, Kontakte)  [Anmelden]   │
│  Firma (Exchange EWS – Kalender)       [Anmelden]   │
│  Projekte (Vikunja – Aufgaben)         [Anmelden]   │
│                                                     │
│  [Jetzt verbinden]      [Später erledigen]          │
└─────────────────────────────────────────────────────┘
```

Nicht verbundene Konten werden in der App als "getrennt" markiert und zeigen keine Daten der jeweiligen Capability – der Rest der App ist sofort nutzbar.

#### Schritt 9 – Fehlende Plugins identifizieren

Die App vergleicht die im Snapshot referenzierten Plugin-IDs (aus `plugin.installed`-Ereignissen) mit den lokal verfügbaren Plugins (gebundelt + Community). Für jedes fehlende Community-Plugin wird der Hinweis-Dialog aus Abschnitt 20.8 angezeigt. Nativ gebundelte Plugins sind bereits Teil der App und werden hier ignoriert.

Alle Datenquellen (Kalender, Aufgabenlisten, Kontaktbücher), die ein fehlendes Plugin benötigen, werden in der App als "Plugin fehlt" markiert und ausgegraut angezeigt – bis der Nutzer das Plugin nachinstalliert.

#### Schritt 10 – Geräteregistrierung abschließen

Die neue `device_id` wird mit dem gewählten Gerätenamen in `meta.json` eingetragen (`last_seen_log` wird auf den aktuellen Zeitstempel gesetzt). Ab sofort schreibt das Gerät eigene Log-Ereignisse und wird bei der Kompaktierung berücksichtigt (Abschnitt 19.10).

#### Gesamtübersicht des Ablaufs

```
Neues Gerät startet
        │
        ▼
device_id generieren (lokal)
        │
        ▼
Sync-Adapter einrichten & Verbindung testen
        │
        ▼
meta.json vorhanden?
   │              │
  Ja             Nein → Neuen Datensatz anlegen
   │
   ▼
E2E-Passwort abfragen (falls aktiv)
        │
        ▼
Snapshot herunterladen & SQLite befüllen
        │
        ▼
Neuere Logs herunterladen & anwenden
        │
        ▼
Fehlende Sound-Dateien nachladen
        │
        ▼
Konten verbinden (Kalender, Aufgaben, Kontakte – optional: später)
        │
        ▼
Fehlende Community-Plugins identifizieren (optional: später nachinstallieren)
        │
        ▼
device_id in meta.json eintragen → Fertig
```

### 19.12 Designentscheid: Direkte API-Synchronisation statt Primary Device

#### Verworfener Ansatz: Primary Device

Ein früherer Entwurf sah vor, für jede externe Datenquelle ein "Primary Device" zu designieren – das einzige Gerät, das aktiv zur API pusht. Alle anderen Geräte hätten Änderungen über das Event Log weitergeleitet bekommen.

Dieser Ansatz wurde verworfen, weil er ein Problem löst, das bereits gelöst ist: Externe Datenquellen (Kalender, Aufgabenlisten, Kontaktbücher) sind von Natur aus Multi-Writer-Systeme. Alexa, Google-Webinterface, Outlook-Web, Todoist-Webapp, andere Kalender-/Aufgaben-Apps – all das schreibt jederzeit in dieselben Container, ohne Koordination. Ein künstliches Primary-Device-Konzept schützt nicht vor diesen externen Änderungen und fügt gleichzeitig erhebliche Komplexität hinzu (Koordination, Failover wenn Primary offline).

#### Gewählter Ansatz: Direkte API-Synchronisation mit ETag-Konfliktschutz

Jede App-Instanz kommuniziert direkt mit den externen APIs. Konflikte sollen durch den in den APIs eingebauten ETag-Mechanismus (`412 Precondition Failed`) erkannt und durch die in Abschnitt 19.3 beschriebene Konfliktauflösung behandelt werden. Heute senden nur CalDAV, CardDAV und Google People eine Vorbedingung (Abschnitt 18.2). Geplant ist sie für Google Kalender und Aufgaben und für Graph (`ETag`) sowie für Exchange (der `ChangeKey` der Basis); Vikunja und Todoist kennen keine, dort liest Aperio vor einem fortgesetzten Schreiben über die Kennung und vergleicht (Bogen „Ausstehende Änderungen“, `DESIGN-write-operations.md` §9.4.8).

**Vorteile:**
- Kein Single Point of Failure (Primary offline = kein Push)
- Natürliche Behandlung externer Änderungen (Alexa etc.)
- Geringere Architektur-Komplexität
- APIs sind genau für diesen Multi-Writer-Fall designed

**Einziger Nachteil:** Mehrere Geräte pollen dieselbe API parallel → höherer API-Kontingentverbrauch. Entschärfung durch das Aktualisierungs-Intervall (Standard: 5 Minuten; bei vielen Geräten empfohlen: 10–15 Minuten). Es wird synchronisiert und gilt daher auf allen Geräten gleich (§19.8).

#### Klare Zuständigkeitstrennung

| Sync-System | Zuständig für |
|---|---|
| **Direkte API-Sync** | Termine & Kalender, Aufgaben & Aufgabenlisten, Kontakte – jeweils aus externen Quellen |
| **Event Log (Abschnitt 19)** | Lokale Einstellungen, lokale Termine/Aufgaben, Aufgabenlisten-Metadaten, Sound-Dateien, Container-Farb-Overrides (Kalender und Aufgabenlisten), Farb-Labels, Plugin-Metadaten, Tastaturkürzel-Belegungen |

### 19.13 Schema-Versionierung & Versionsabsicherung

#### Warum Schema-Versionierung notwendig ist

Wenn die App weiterentwickelt wird, können sich das Format von Log-Ereignissen, Snapshots oder `meta.json` ändern. Eine ältere App-Version, die ein neueres Schema vorfindet, könnte Daten falsch interpretieren oder korrumpieren. Deshalb wird das Schema explizit versioniert und bei jedem Sync geprüft.

#### `schema_version` in `meta.json`

`meta.json` enthält ein `schema_version`-Feld (Integer), das die aktuelle Format-Version des gesamten Sync-Datenbestands angibt. Es wird nur erhöht, wenn eine **breaking change** im Log- oder Snapshot-Format vorgenommen wird – nicht bei rückwärtskompatiblen Ergänzungen.

```json
{
  "schema_version": 1,
  "min_app_version": "1.2.0",
  ...
}
```

Zusätzlich zu `schema_version` enthält `meta.json` ein `min_app_version`-Feld: die minimale App-Version, die diesen Datensatz lesen kann. Dieses Feld wird beim Schema-Upgrade automatisch auf die aktuelle App-Version gesetzt.

#### Prüfablauf beim Sync-Start

Beim Verbinden mit dem Sync-Speicher liest die App zunächst `meta.json` – diese Datei bleibt bewusst **immer unverschlüsselt**, auch bei aktivierter E2E-Verschlüsselung, damit die Versionsfelder ohne Passwort lesbar sind.

```
App liest meta.json
        │
        ▼
app_version < min_app_version?
   │                    │
  Ja                  Nein
   │                    │
   ▼                    ▼
Update-Dialog     schema_version < bekannte Version?
anzeigen             │                    │
                    Ja                  Nein
                     │                    │
                     ▼                    ▼
             Weiter (App kann       Weiter (normaler
             ältere Schemata         Sync-Start)
             rückwärtskompatibel
             lesen)
```

#### Update-Pflicht-Dialog

Erkennt die App, dass ihre Version kleiner als `min_app_version` ist, wird der Sync blockiert und ein nicht schließbarer Dialog angezeigt:

```
┌─────────────────────────────────────────────────────┐
│  Update erforderlich                                │
│                                                     │
│  Der vorhandene Datensatz wurde mit einer neueren   │
│  Version dieser App erstellt und ist nicht          │
│  kompatibel.                                        │
│                                                     │
│  Mindest-Version:  1.2.0                            │
│  Deine Version:    1.0.4                            │
│                                                     │
│  Bitte aktualisiere die App, um fortzufahren.       │
│                                                     │
│  [Jetzt aktualisieren]      [Offline fortfahren]    │
└─────────────────────────────────────────────────────┘
```

- "Jetzt aktualisieren" öffnet den Update-Dialog (Abschnitt 21)
- "Offline fortfahren" erlaubt die Nutzung der App ohne Sync – lokale Daten bleiben lesbar, kein Schreiben in den Sync-Speicher bis zum Update
- Der Dialog ist vollständig per Tastatur und Screen Reader bedienbar
- Auch „Jetzt kompaktieren“ und der schnelle Push nach einer Änderung (`push_now`) prüfen die Mindestversion und die Verschlüsselung des Datensatzes, bevor sie etwas hochladen oder löschen (ab 0.2.0; ein 0.1.0-Build prüft dort noch nicht, siehe `DESIGN-sync-snapshot-coverage.md`)

#### Schema-Migration

Wird die App auf eine Version aktualisiert, die ein neues Schema einführt, führt sie beim ersten Start eine **automatische Migration** durch:

1. Lokale SQLite-Datenbank wird auf das neue Schema migriert
2. Ein neuer Snapshot im neuen Format wird generiert und hochgeladen
3. `meta.json` wird mit der neuen `schema_version` und `min_app_version` aktualisiert
4. Alle anderen Geräte erkennen beim nächsten Sync, dass ein Update erforderlich ist

#### Rückwärtskompatible Änderungen

Nicht jede Änderung erfordert eine Schema-Versionserhöhung. Neue optionale Felder in Log-Ereignissen sind rückwärtskompatibel: ältere App-Versionen ignorieren unbekannte Felder (`#[serde(flatten)]` / `serde(deny_unknown_fields)` wird bewusst **nicht** verwendet). Nur strukturelle Brüche (umbenannte Pflichtfelder, geänderter Ereignistyp-Katalog, neues Snapshot-Format) erhöhen `schema_version`.

---

## 20. Plugin-System

### 20.1 Designprinzip

Das Plugin-System ist die architektonische Grundlage für alle Adapter (Kalender, Aufgaben, Kontakte, Sync, Videokonferenz) und Erweiterungen durch Drittentwickler. Alle Aperio-eigenen Adapter sind Teil dieses Workspace ("nativ gebundelt", siehe Abschnitt 6.1) und folgen derselben Trait- und Plugin-Architektur wie Drittentwickler-Plugins. Der Unterschied liegt ausschließlich im Auslieferungsweg: gebundelte Adapter werden mit der App mitgeliefert (auf Desktop dynamisch als shared library geladen oder auf Mobile statisch einkompiliert), während Community-Plugins vom Nutzer manuell als `.aperio`-Archiv installiert werden (siehe Abschnitt 20.7).

**Kernprinzipien:**
- Einheitliche Plugin-ABI für alle Plugin-Typen
- Nativ kompiliert pro Plattform (`.dll` / `.dylib` / `.so`)
- Auf Desktop dynamisch zur Laufzeit geladen; auf Mobile statisch einkompiliert (über die Adapter-Features von `host-plugins`, siehe Abschnitt 20.6)
- Sprach-agnostisch über stabiles C-ABI
- Erweiterbar um neue Plugin-Typen ohne Änderung am Core

### 20.2 Plugin-Typen

| Typ | Beschreibung | Beispiele |
|---|---|---|
| `adapter` | Jede Anbieter-Oberfläche. **Welche**, sagen die `capabilities`: `calendar`, `tasks`, `contacts`, `sync`, `videoconference` — beliebig kombinierbar | Google (Kalender + Kontakte + Aufgaben), CalDAV, WebDAV (Sync), Cisco WebEx (Videokonferenz) |

Neue Plugin-Typen können in zukünftigen Versionen hinzugefügt werden, ohne bestehende Plugins zu brechen; ein eigener Typ für Benachrichtigungs-Kanäle (E-Mail, Webhook) ist eine Idee, keine Zusage.

> **Hinweis:** Es gibt **keine** Plugin-Typen pro Oberfläche. Reine Aufgabenlisten-Anbieter (Vikunja, Todoist, Google Tasks etc.) sind ein `adapter` mit `"capabilities": ["tasks"]`, ein Sync-Backend eines mit `["sync"]` – siehe Abschnitt 10.2. Die früheren Tags `calendar-adapter`, `sync-adapter` und `videoconference-adapter` sind entfallen: sie beantworteten eine Frage, die den `capabilities` gehört, und ließen pro Plugin genau **eine** Oberfläche zu.

> **Hinweis:** Der **lokale Kalender-Adapter** (`adapter-local`) ist bewusst **kein** Plugin. Er teilt sich die SQLite-Datenbank des Hosts (Termine, Aufgaben, Kontakte, Einstellungen) und gehört damit zur Identität der App selbst, nicht zur austauschbaren Plugin-Schicht. Ein Plugin lebt in einer separaten shared library und kann die `Arc<Mutex<Connection>>` des Hosts nicht über die FFI-Grenze hinweg teilen; gleichzeitig ergäben "Lokal deaktivieren" / "Lokal deinstallieren" im Plugin-Manager-UI keinen sinnvollen Use Case (es ist die Heimat der lokal angelegten Daten des Nutzers). Der `LocalAdapter` wird daher direkt von src-tauri als gewöhnlicher Rust-Trait-Impl konstruiert und über alle Stellen gereicht, die ihn brauchen. Das Plugin-System (`PluginManager`, `plugins/bundled/`, Settings → Plugins) bedient ausschließlich **externe Datenquellen**.

### 20.3 Plugin-ABI: Stabiles C-Interface

Da Rust kein stabiles ABI hat, wird die Schnittstelle als **C-ABI** definiert. Jede Sprache, die eine shared library mit C-ABI produzieren kann (Rust, C, C++, Zig, Go, Swift etc.), kann Plugins implementieren.

Das `plugin-core`-Crate stellt bereit:
- Einen C-Header (`aperio_plugin.h`) als offiziellen Schnittstellenvertrag
- Rust-seitige `unsafe`-Wrapper für sicheres Laden
- Ein Rust-SDK-Crate (`plugin-sdk`) mit ergonomischen Abstraktionen für Rust-Plugin-Autoren

> **Verbindlich ist der Header, nicht dieser Abschnitt.** Der Vertrag steht in
> `crates/plugin-core/include/aperio_plugin.h` (Deskriptor, Exporte, Speicher-
> und Threading-Regeln) und `aperio_plugin_vtables.h` (Vtable-Layouts je Typ).
> Was hier steht, ist die Zusammenfassung dazu und wird bei jeder ABI-Änderung
> mitgezogen.

**Aktuelle ABI-Version: 7.** Geladen wird jedes Plugin, dessen Version im
Bereich `ABI_VERSION_MIN..=ABI_VERSION` liegt, derzeit **nur 7**; alles Ältere
wird abgewiesen. Geprüft wird zweimal: gegen `abi_version` im Manifest und gegen
`abi_version` im Deskriptor, und beide müssen auch untereinander
übereinstimmen.

v1 kannte genau eine Instanz je geladener Bibliothek und trug `init`/`destroy`
am Deskriptor; v2 führte Instanz-Handles ein, ersetzte die beiden durch
`open_instance`/`close_instance` und stellte jeder Vtable-Methode das
Instanz-Handle als erstes Argument voran; v3 legte alle Oberflächen in **eine**
äußere Vtable zusammen (`AperioAdapterVtable`, siehe 20.3) und begann,
`vtable_version` tatsächlich zu lesen; v4 hängt **nichts** an, sondern gibt
jeder Vtable ein `struct_size` — und damit endet die strikte Gleichheit; v5
entfernt Slots, die der Host nie aufgerufen hat (`authenticate` und
`capabilities` aus Kalender-, Aufgaben- und Kontakte-Vtable, `calendar_color`
aus der Kalender-Vtable, `test_connection` aus `AperioVcVtable`). Ein
entfernter Slot verschiebt jeden dahinter, darum hob v5 `ABI_VERSION_MIN` mit
an: ein v4-Plugin würde sonst über fast jeden Slot die falsche Methode
aufrufen. v6 verschiebt keinen Slot, ändert aber, was ein Fehlschlag
zurückgibt: statt blanken Texts **ein** JSON-Fehlerobjekt
(`{"class": "not_found", "detail": "…"}`, `cal_core::WriteError`), auch im
Fehlerpuffer von `open_instance` (DESIGN-write-operations.md §9.5, Stufe
2-2b), und ebenso das `read_error` in der Antwort von `move_event`, vorher ein
Text `code: text`. Die Fehlschläge eines v5-Plugins läse ein Host noch, als
Text der Art, die ihr Status nennt; sein `read_error` als Text aber ließe die
ganze Antwort eines Verschiebens scheitern, das gelandet ist. Darum hob v6
`ABI_VERSION_MIN` mit an. v7 nennt bei jedem Aufruf, der einen Termin oder
Kontakt ändert oder löscht, ohne ihn ganz mitzuschicken, auch seinen Kalender
oder sein Adressbuch (`cal_core::ItemRef`, `{"id": …, "container_id": …}`
statt der blanken Kennung), beim Löschen auch die Fassung, die man gesehen
hat (`version`). Ein v6-Plugin fände darin keines seiner
Argumente, darum gilt auch hier nur noch die neue Version.

Bis v4 musste der Host exakt vergleichen, weil er die Länge einer fremden
Vtable nicht kannte: eine kürzere Struktur ist von einer längeren nicht zu
unterscheiden, und raten heißt aufrufen, was zufällig dahinter liegt. Ein
einziger angehängter Slot zwang deshalb jedes existierende Plugin zum Neubau —
für eine Methode, die es gar nicht implementiert. Mit der Größe kopiert der
Host genau die Bytes, die das Plugin nach eigener Angabe geschrieben hat, in
eine genullte eigene Struktur; was das Plugin nicht hatte, liest sich als
`None` und wird als „nicht unterstützt“ gemeldet.

Das gilt in **einer** Richtung, und mehr ist nicht möglich: neuer Host liest
altes Plugin. Umgekehrt weist ein Host jede Revision oberhalb der eigenen
weiterhin ab, und zwar am Manifest, bevor er überhaupt eine Vtable ansieht. Eine
Versionsnummer allein kann „Revision 6 hat eine Methode angehängt“ (überlebt
einen Präfix-Lesevorgang) nicht von „Revision 6 hat die Bedeutung eines
bestehenden Slots geändert“ (überlebt ihn nicht) unterscheiden — und ein Host,
der Revision 6 nie gesehen hat, weiß nicht, welche der beiden er in der Hand
hält. Für ein Plugin, das ein neueres Aperio braucht, ist `min_app_version` der
Hebel: die Ablehnung sagt dann „Aperio aktualisieren“ statt „falsche ABI“.

```c
// aperio_plugin.h (vereinfacht — Feldreihenfolge ist verbindlich)

typedef struct AperioPlugin {
    uint32_t abi_version;     // == APERIO_PLUGIN_ABI_VERSION (7)
    const char* id;           // z.B. "com.example.myplugin"
    const char* name;         // Anzeigename
    const char* version;      // SemVer
    const char* plugin_type;  // "adapter"

    // Lebenszyklus je KONTO. Ein Plugin bedient beliebig viele Instanzen.
    OpenInstanceResult (*open_instance)(const char* config_json);
    void               (*close_instance)(void* instance);

    // Typ-spezifische Vtable (als void*, gecastet je nach plugin_type)
    void* vtable;
} AperioPlugin;

// Jede shared library exportiert diese beiden Funktionen — sonst nichts Pflicht:
AperioPlugin* aperio_plugin_create(void);
void          aperio_plugin_destroy(AperioPlugin*);
```

Alle Zeichenketten im Deskriptor gehören dem Plugin und bleiben bis zur
Rückkehr von `aperio_plugin_destroy` gültig; der Host gibt sie nie frei.

Daneben gibt es **optionale** benannte Exporte, die der Host beim Laden
best-effort auflöst — fehlt einer, wird das Plugin trotzdem geladen:

| Export | Zweck |
|---|---|
| `aperio_plugin_set_log` | Log-Brücke; wird einmal direkt nach `create` aufgerufen und leitet `tracing` des Plugins in den Host-Log um |
| `aperio_plugin_interactive_auth` | Interaktiver OAuth-Flow außerhalb einer Konto-Instanz |
| `aperio_plugin_discover` | Autodiscover (EWS) |
| `aperio_plugin_probe_host_key` | Host-Key-Abfrage vor dem ersten Verbinden (SFTP, TOFU) |

Jede Vtable ist eine `#[repr(C)]`-Struktur aus zwei `uint32_t` —
`vtable_version` und `struct_size`, die einzigen beiden Felder, die der Host
liest, bevor er das Layout kennt — plus Funktionszeigern desselben Typs:

```c
typedef PluginCallResult (*AperioVtableMethodFn)(
    void* instance, const uint8_t* args_ptr, size_t args_len);
```

Alle Fachdaten queren die Grenze als **JSON**; die Argumentschlüssel spiegeln
die Rust-Parameternamen. Ein NULL-Slot bedeutet „nicht unterstützt“ und wird
vom Host in den `Unsupported`-Fehler der jeweiligen Domäne übersetzt.

**Über diese Grenze darf nichts abwickeln (unwinden), in keiner Richtung.** Eine
Panik, die aus einer `extern "C"`-Funktion entkommt, beendet den Prozess — nicht
den Adapter, sondern Aperio, samt jedem anderen Konto, das der Nutzer offen hat.
Ein `unwrap` auf ein Feld, das ein Server nicht mehr schickt, genügt. Gemeldet
wird stattdessen ein Statuscode, den der Host ohnehin überall behandelt: das
Konto zeigt einen Fehler, der Rest läuft weiter.

Rust-Adapter bekommen das geschenkt, und zwar an **jedem** Eintrittspunkt, den
`plugin-sdk` erzeugt oder umschließt: die asynchronen Vtable-Slots über die
Dispatch-Helfer, Slots, die ihr Ergebnis selbst verpacken (etwa
`fetch_sound_asset`), über `plugin_sdk::guarded`, dazu
`open_instance`, `close_instance`, `discover`, `interactive_auth`,
`probe_host_key`, `strings` und die vier Makro-Exporte. Aus einer Panik wird
`PLUGIN_CALL_ERR_INTERNAL` mit ihrer eigenen Meldung, die Instanz bleibt
benutzbar. `crates/host-plugins/tests/panic_boundary.rs` lässt keinen neuen
Eintrittspunkt durch, der das nicht tut — die erste Fassung dieser Absicherung
umschloss sechs Helfer, während Header und Doku „jeden Slot“ versprachen, und
17 handgeschriebene Slots brachen weiterhin ab.

C-Adapter fangen selbst, an jedem dieser Punkte.

**Ein Vorbehalt, und er läuft anders herum als man denkt:** Aperios eigene
Plugins werden mit `panic = "abort"` gebaut, es gibt dort also gar kein
Abwickeln zu fangen — der Abbruch kommt zuerst, und der Schutz oben ist im
ausgelieferten Build **nicht** wirksam. Wirksam ist er im Debug-Build und in
jedem Plugin, das außerhalb dieses Workspaces gebaut wird, denn ein
cargo-Profil gehört dem Workspace, der es deklariert, und reist nicht mit. Ergebnis-
puffer allokiert das Plugin und liefert seinen eigenen `free`-Funktionszeiger
mit, sodass kein Allokator geteilt wird. Fehler reisen als `int32`-Status aus
einer festen Tabelle (`APERIO_PLUGIN_CALL_ERR_*`) plus ein JSON-Fehlerobjekt
(seit v6): `class` nennt die Art und ist, was der Host liest (`ffi::status_of`
ist die eine Tabelle zwischen Art und Status; widersprechen sich beide, gilt
die Art, und das Log sagt es), `detail` den Text, unbekannte Felder werden
überlesen. Eine Nutzlast ohne solches Objekt liest der Host als Text eines
Fehlers der Art, die der Status nennt (`ffi::decode_error`). Es gibt
**kein Timeout und keinen Abbruch** — der Host wartet unbegrenzt.

Jedes Plugin zeigt auf **dieselbe** äußere Vtable, `AperioAdapterVtable` — ein
Zeiger je Feature-Familie, null für jede nicht bediente:

- `calendar` (nicht-null, wenn `"calendar"` in `capabilities`)
- `tasks` (nicht-null, wenn `"tasks"` in `capabilities`)
- `contacts` (nicht-null, wenn `"contacts"` in `capabilities`)
- `sync` (nicht-null, wenn `"sync"` in `capabilities`)
- `videoconference` (nicht-null, wenn `"videoconference"` in `capabilities`)

Vorher hing der Cast am `plugin_type` — womit der Tag für die
Speichersicherheit tragend war und ein Plugin genau eine Oberfläche haben
konnte. Der Host prüft die deklarierten Capabilities beim Laden gegen die
tatsächlich gefüllten Zeiger und lehnt ein Plugin ab, das mehr verspricht als
es mitbringt.

`AperioVcVtable` hinter dem `videoconference`-Zeiger trägt die Slots
`create_meeting`, `get_meeting`, `update_meeting`, `delete_meeting` (Spiegel von
`vc_core::VcAdapter`, siehe Abschnitt 11). `update_meeting` gibt einem Meeting
Titel und Zeit seines Termins, sobald der gespeichert ist; fehlt der Slot, behält
das Meeting, womit es angelegt wurde. Seit **ABI 3** kommen
`resolve_meeting` und `list_meetings` hinzu:

- `resolve_meeting(join_url)` löst den Beitrittslink exakt zu seinem Meeting auf.
  Der Link ist die einzige Kennung, die im Kalendertermin ankommt — die
  Meeting-ID des Anbieters reist nirgendwohin. Ohne diesen Slot kann der Host
  nur Meetings verwalten, die er selbst angelegt hat und lokal noch erinnert:
  nicht eines aus der Weboberfläche des Anbieters, nicht eines vom Zweitgerät,
  nicht eines aus einer Einladung.
- `list_meetings(start, end)` zählt die geplanten Meetings eines Zeitraums auf,
  **einen Eintrag je Termin**. Erst das macht Meetings **ohne Kalendereintrag**
  überhaupt sichtbar; der Host baut daraus einen schreibgeschützten Kalender
  (`host_core::vc_calendar`). Bei Webex heißt das `meetingType=scheduledMeeting`:
  ohne den Typ liefert Webex die Serien (`meetingSeries`), jede nur einmal mit
  ihrem nächsten Termin und zu einer Zeit, die der Zone der Serie nicht folgte,
  sodass eine im Sommer begonnene Serie nach der Zeitumstellung eine Stunde
  daneben stand (Toni, 2026-11-06).

Ebenfalls seit ABI 3 nimmt `delete_meeting` ein **Objekt** statt einer nackten
Meeting-ID: `{id, notify_attendees}` (`vc_core::MeetingRemoval`). Ein Meeting
abzuräumen ist auch eine Frage nach den Eingeladenen — auf einem Kalender, der
nicht serverseitig absagen kann, ist die Mail des Anbieters das einzige Wort,
das sie bekommen. `notify_attendees` trägt `#[serde(default)]`, fehlt es, gilt
Schweigen.

Beide Slots dürfen NULL sein — nicht jeder Anbieter kann das, und wer es nicht
kann, ist nicht kaputt: der Host lässt die jeweilige Möglichkeit dann einfach
weg. Das Anhängen dieser beiden Slots war der Grund für die ABI-Erhöhung von 2
auf 3 (siehe den Kasten unten) — und der letzte seiner Art.

> **Slots anhängen kostet seit ABI 4 keine ABI-Erhöhung mehr.** Der Host
> kopiert `struct_size` Bytes der fremden Vtable in eine genullte eigene; ein
> Slot, den das Plugin noch nicht kannte, kommt dort als NULL an und wird als
> „nicht unterstützt“ gemeldet — genau wie ein Slot, den das Plugin absichtlich
> leer lässt. Bis dahin galt das Gegenteil: `vtable_version` wurde bis v3 gar
> nicht ausgewertet, und danach nur auf Gleichheit, weil dem Host die Länge
> fehlte; ein angehängter Slot hätte den Host bei einem älteren Plugin über
> dessen Struktur hinaus lesen lassen. Ohne neue Revision bleibt verboten, was
> eine Länge nicht beschreiben kann: umordnen, entfernen, ein bestehendes Feld
> in seiner Größe ändern; eine solche Revision hebt `ABI_VERSION_MIN` mit an,
> wie v5. Eine **neue** Vtable für einen **neuen** Plugin-Typ anzulegen war und
> ist unkritisch: sie wird nur gelesen, wenn dieser Typ überhaupt existiert.
>
> Wer anhängt, muss **nichts** weiter tun — insbesondere `ABI_VERSION_MIN`
> nicht anfassen. Anhängen an den **Deskriptor**
> (`AperioPlugin`) bleibt dagegen eine ABI-Erhöhung: der trägt keine eigene
> Größe.

### 20.4 Plugin-Manifest (`plugin.json`)

Jedes Plugin wird als Verzeichnis oder Archiv mit einem Manifest ausgeliefert:

```
myplugin/
├── plugin.json           # Manifest
├── myplugin.dll          # Windows
├── myplugin.dylib        # macOS
└── myplugin.so           # Linux
```

```json
{
  "id": "com.example.myplugin",
  "name": "Mein Kalender-Plugin",
  "version": "1.0.0",
  "plugin_type": "adapter",
  "capabilities": ["calendar"],
  "abi_version": 7,
  "min_app_version": "1.0.0",
  "author": "Max Mustermann",
  "description": "Verbindet sich mit XY-Kalender"
}
```

`abi_version` im Manifest muss in dem vom Plugin-Manager unterstützten Bereich liegen (derzeit nur 7), sonst wird das Plugin abgelehnt (siehe Abschnitt 20.3). `min_app_version` ist der Hebel für Vorwärtskompatibilität: ein Plugin, das eine erst später eingeführte Fähigkeit oder einen neuen Plugin-Typ voraussetzt, trägt hier die einführende Release-Version ein, damit ältere Aperio-Versionen mit „Aperio aktualisieren“ scheitern statt mit einer irreführenden Manifest-Fehlermeldung. `capabilities` deklariert die unterstützten Features (`calendar`, `tasks`, `contacts` – siehe Abschnitt 10.2 für Details).

#### 20.4.1 Konto-Schema (`account`)

Ein Adapter, der Konten hat, beschreibt sie **selbst** — im Manifest, nicht im
Kern. Der Host führt diese Beschreibung nur aus: er zeichnet das Formular, sammelt
die Werte, führt die Anmeldung durch, trennt Geheimnisse von Nicht-Geheimnissen
und reicht dem Plugin beim Öffnen genau die Init-Config, die es benannt hat. In
keiner dieser Stufen steht ein Adaptername im Kern-Code. Ein Adapter, den Aperios
Autoren nie gesehen haben, wird darum genauso eingerichtet wie ein mitgelieferter.

Der Block ist optional. Fehlt er, hat der Host keinen generischen Weg, dieses
Plugin zu verbinden.

```json
"account": {
  "fields": [
    { "key": "client_id", "kind": "text", "label": "Client ID",
      "label_key": "dialogs.accounts.webexClientIdLabel", "required": true },
    { "key": "client_secret", "kind": "secret",
      "secret_slot": "oauth_client_secret", "label": "Client secret",
      "required": true },
    { "key": "use_personal_room", "kind": "bool",
      "label": "Persönlichen Raum verwenden", "default": false }
  ],
  "oauth": {
    "builtin_provider": "webex",
    "client_id_field": "client_id",
    "client_secret_field": "client_secret",
    "refresh_token_field": "refresh_token"
  },
  "host_channel": true
}
```

**`adapter_kind`.** Daneben (auf der obersten Manifest-Ebene, nicht im
`account`-Block) deklariert ein kontoführender Adapter, welchen Wert seine Konten
in der Spalte `accounts.adapter_kind` tragen — der kurze, stabile Routing-
Schlüssel (`"caldav"`, `"webex"`, …). Genau diese Zuordnung war früher im Kern
aufgezählt und zwang zu einer Änderung an der Kernanwendung, bevor irgendein
Adapter existieren konnte; jetzt baut der Host die Rückrichtung aus den geladenen
Manifesten (`PluginManager::plugin_for_adapter_kind`).

Der Schlüssel ist **nicht** die Plugin-ID. Er steht in jeder Kontozeile und
reist in jeder Sync-Nutzlast, muss also für die Lebensdauer der Daten
byte-stabil bleiben; die Plugin-ID darf sich ändern, wenn ein Plugin umbenannt
oder verschoben wird. Ein neuer Adapter darf seine ID als Art verwenden — nichts
hindert ihn daran —, aber es sind zwei verschiedene Zusagen.

Für den Host ist die Art seit dieser Runde eine **undurchsichtige Zeichenkette**.
Nur zwei Werte kennt er beim Namen, weil sie keine Plugins sind und nie welche
sein werden: `local` (der eingebaute Speicher) und `device_calendar` (der
Gerätekalender über eine native Brücke). Eine Art, für die dieser Build kein
Plugin hat, ist damit kein Parse-Fehler mehr, sondern schlicht ein fehlendes
Plugin: die Zeile wird gelistet, behält ihre Art unverändert und registriert sich
nicht — was die Kontenverwaltung ohnehin schon als „Plugin fehlt" anzeigt. Das
ist die Sync-Verträglichkeit: ein Gerät mit älterem Stand verliert die Konten
eines neueren nicht mehr aus der Anzeige.

**`single_instance`.** Ein Adapter, dessen Konto für etwas steht, das es dort,
wo Aperio läuft, nur einmal gibt, erlaubt höchstens ein Konto seiner Art pro
Datenbank (Entscheidung 183). Der einzige Nutzer im Baum ist `device_calendar`:
zwei Konten „Dieses Gerät“ zeigten jeden Gerätekalender doppelt, und ein
Schreiben landete in dem Konto, das den Kalender zuletzt beansprucht hatte. Die
Regel steht einmal im Kern (`builtin_adapters::single_instance`, gefragt über
`accounts::create_account` bzw. `accounts::kind_taken`); jede Tür, die Konten
anlegt, fragt sie — `AccountHost::connect` für beide Apps,
`add_device_calendar_json` am Handy, die älteren Google-/Microsoft-Befehle am
Desktop, das
Sync-Ziel-Formular über `SyncPlugins::single_instance` —, und das Einfügen ist in
SQL bedingt (`AccountsRepo::create_sole`), sodass zwei gleichzeitige Versuche
nicht beide durchkommen. Die generischen Verbinden-Wege fragen schon vor einer
Anbieter-Anmeldung (`kind_taken`); die OAuth-Anmeldung am Handy und die älteren
Google-/Microsoft-Befehle werden erst beim Einfügen abgewiesen — keine Art mit
Anbieter-Anmeldung setzt das Feld. Sie gilt nur fürs Anlegen: vorhandene oder per Sync
ankommende Zeilen werden weder zusammengeführt noch abgewiesen. Die Kontenauswahl am
Handy führt bei vorhandenem Gerätekonto zu dessen Reparatur bzw. zur Zeile
(Entscheidung 182).

**`min_call_gap_ms`.** So viele Millisekunden liegen mindestens zwischen dem
Beginn zweier Aufrufe für ein Konto, höchstens 5000; ohne das Feld keine. Der
Kern kennt keine Grenzen einzelner Anbieter, also nennt sie der Adapter. Wer
zuerst an die Reihe kommt und wie der Abstand nach „ausgelastet“ wächst, steht in
`DESIGN-write-operations.md` bei Stufe 4-4 (`cal_core::pace`,
`host_core::account_traffic`).

**Felder.** `key` ist zugleich der Schlüssel, unter dem der Wert in der
Init-Config des Plugins auftaucht — ein Nicht-Geheimnis wird unter demselben
Namen in `config_json` abgelegt, die Rückreise braucht also keine Zuordnungs-
tabelle. `kind` ist `text`, `url`, `secret` oder `bool` und steuert das
Eingabefeld auf beiden Plattformen (auf Mobil auch die Bildschirmtastatur, was
`url` von `text` unterscheidet). `label` ist die Zeichenkette des Plugin-Autors;
`label_key` benennt zusätzlich einen Übersetzungsschlüssel, den die App in der
Sprache des Nutzers auflöst und der Vorrang hat. Mitgelieferte Adapter setzen
den Schlüssel — so liegen die Texte in den Sprachdateien, wo Übersetzungen
hingehören, und die Struktur im Manifest, wo das Wissen des Adapters hingehört.
Ein Fremd-Plugin ohne Übersetzung fällt auf sein Literal zurück, was ehrlicher
ist als ein fehlender Schlüssel. `hint`/`hint_key` funktionieren genauso.

**Geheimnisse.** Ein Feld ist genau dann ein Geheimnis, wenn es `secret_slot`
nennt, und ein Geheimnis erreicht **niemals** `config_json`: diese Spalte ist als
nicht-geheim dokumentiert und wird bei ausgeschalteter Ende-zu-Ende-Verschlüsse-
lung unverschlüsselt an das Sync-Log angehängt, träfe also im Klartext beim
eigenen Sync-Ziel des Nutzers ein. Beide Richtungen werden beim Laden geprüft:
ein `secret` ohne Slot und ein Slot an einem Nicht-Geheimnis lassen das Manifest
scheitern. Erlaubt sind `access_token`, `refresh_token`, `password`, `api_token`
und `oauth_client_secret`. Der Ende-zu-Ende-Schlüssel ist **nicht benennbar** —
es gibt für ihn keine Variante in diesem Enum, er wird also nicht etwa abgelehnt,
sondern kann gar nicht erst erfragt werden.

**OAuth.** Der Host führt den *Ablauf* (Browser bzw. native Auth-Session, die
beiden Mobil-Phasen, das Verwahren des Ergebnisses) und weiß nichts über den
Anbieter; Endpunkte, Scopes und Tausch gehören dem Plugin und laufen über dessen
`aperio_plugin_interactive_auth`. `client_id_field` und `client_secret_field`
benennen die beiden Felder; `refresh_token_field` und `access_token_field`
sagen, unter welchem Namen die Token beim Öffnen in die Init-Config gehören —
fehlt eins, will das Plugin es nicht haben.

`builtin_provider` benennt den Satz Zugangsdaten, den ein Build für diesen
Anbieter mitbringen kann (siehe `crates/builtin-oauth`). Trägt der Build ihn,
werden die beiden Zugangsdaten-Felder optional: bleiben beide leer, meldet sich
Aperio mit der eigenen Registrierung an, und das Konto merkt sich nur, *welche*
das war (`client_source` + ein zwölfstelliger Fingerabdruck), nicht die Zugangs-
daten selbst. Das ist Absicht: Aperios Client-Secret gehört dem Build und nicht
dem Nutzer, es in dessen Schlüsselbund zu kopieren würde es auf jedes Gerät
tragen, auf das das Konto synchronisiert, und auf dem Wert einfrieren, den es am
Anlegetag hatte — genau die beiden Eigenschaften, die etwas Rotierbares nicht
haben darf. Ein Build mit einer *anderen* Registrierung wird beim Registrieren
am Fingerabdruck erkannt und sagt das, statt Wochen später als unerklärliches
`invalid_grant` zu enden.

Eine *halbe* Angabe — Client-ID getippt, Secret leer — ist ein Fehler und keine
stille Rückfallebene auf die eingebauten Zugangsdaten: wer die eigene ID einträgt,
will die eigene Integration, und eine stille Anmeldung als Aperio bände das Konto
an Zugangsdaten, die der Nutzer nicht gewählt hat und nicht rotieren kann, ohne
dass es von außen sichtbar wäre.

- **Google fragt nach schmalen Scopes, mit Aperios Registrierung ohne
  Verzeichnis (281).** Statt des vollen Kalender-Scopes fragt die
  Google-Anmeldung nach vier schmalen: `calendar.events`,
  `calendar.calendarlist.readonly`, `calendar.calendars` (Adresse des
  Hauptkalenders, Umbenennen) und `calendar.events.freebusy` (Verfügbarkeit,
  die `calendar.events` nicht abdeckt). Dazu wie bisher `tasks`, `contacts`,
  `contacts.other.readonly` und `drive.file`. Nach `directory.readonly`, dem
  Workspace-Verzeichnis, fragt sie nur, wenn der Nutzer einen eigenen
  Google-Cloud-Client mitbringt; das ist ihm zugesagt. Mit der eingebauten
  Registrierung fehlt es, denn Google prüft jeden Scope, den die veröffentlichte
  App erfragt. Das Verzeichnis bleibt dann leer wie bei einem privaten Konto,
  und Googles 403 für den nicht erfragten Scope gilt bei den beiden
  Verzeichnis-Methoden als erwartet: Es steht nur im Debug-Protokoll, nicht als
  Warnung. Scope-Namen kennt der Host nicht: Er sagt jeder Anmelde-Phase nur, ob sie
  die Registrierung des Builds nutzt (`client_source: "builtin"`, dieselbe
  Angabe wie in der Kontozeile), und der Adapter wählt danach; ohne die Angabe
  ist es der Client des Nutzers. Token mit dem vollen Kalender-Scope arbeiten
  weiter, erst eine erneute Anmeldung bekommt die schmale Liste (Toni,
  2026-11-16; erster Schritt zur OAuth-Prüfung bei Google).

**`host_channel`.** Setzt das Plugin es, bekommt jede Instanz ein Capability-Token
und kann darüber ein rotiertes Zugangsdatum zurückmelden (Abschnitt 20.10). Aus,
solange es nicht verlangt wird: das Token ist Vollmacht, und Vollmacht, die
niemand angefordert hat, hat auch niemand geprüft.

#### Wie der Host an die Bytes kommt

Jede Kiste, die ein `plugin.json` mitbringt, exportiert es selbst:

```rust
pub const MANIFEST: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/plugin.json"));
```

Wer das Manifest braucht — `host-plugins` beim statischen Registrieren,
`host-core::builtin_adapters` für die eingebauten Adapter, jeder Test, der gegen
ein echtes Schema prüft — liest diese Konstante. **Nicht** den Pfad in das
Verzeichnis der Nachbarkiste. Ein `include_bytes!("../../adapter-x-plugin/plugin.json")`
funktioniert nur, solange beide Kisten in demselben Checkout nebeneinander
liegen; eine cargo-Abhängigkeit liefert die *Kiste*, nicht das Verzeichnis, aus
dem sie gebaut wurde. Zehn dieser Zugriffe, auf fünf verschiedene Kisten, hatten
nicht einmal eine Abhängigkeitskante — nichts als das Verzeichnislayout verband
die beiden Kisten.

**Bytes, kein geparstes `PluginManifest`.** Der geparste Typ gehört derjenigen
`plugin-core`-Auflösung, die der *Leser* gewählt hat; gäbe die Kiste einen Wert
ihrer eigenen Kopie heraus, wären beide auf dieselbe Auflösung festgelegt —
genau die Kopplung, die die Konstante auflöst.

#### Eine Tür: `plugin-sdk`

Eine Plugin-Kiste nennt **eine** Aperio-Kiste, das SDK. Es re-exportiert
`plugin_core`, `cal_core`, `sync_core` und `vc_core`, also ist alles über
`plugin_sdk::` erreichbar. In diesem Repo ist das Bequemlichkeit; sobald ein
Adapter in einem eigenen Repository liegt, ist es mehr: **jede Kiste, die er
NENNT, ist eine Version, die er nachführen muss** — per git-Tag, per `[patch]`,
per Submodul-Pfad, welcher Mechanismus auch gewinnt. Vier Namen sind vier
Dinge, die zueinander passen müssen; einer ist einer.

Es ist ein Re-Export, kein Umzug, und das ist Absicht. `cal-core` ist das
gemeinsame **Vokabular** — was ein Termin oder eine Aufgabe IST —, und
`host-core`, `cal-ffi`, `sync-engine` und die Desktop-App sprechen es ebenfalls,
von denen keines ein Plugin ist. Es nach `plugin-core` zu falten hieße, dass der
Host den Plugin-LADER mitzieht, samt `libloading` und dem `.aperio`-Installer,
nur um zu wissen, was eine Aufgabe ist. Die Abhängigkeit läuft ohnehin
andersherum: `plugin-core` hängt an allen dreien.

Die `adapter-X`-Logikkiste darunter bleibt bei ihrer Domänen-Kiste. Sie
implementiert cal-cores Traits und spricht HTTP — ein Anbieter-Client, der
zufällig als Plugin verpackt wird. `adapter-local` und
`adapter-device-calendar` sind Teil der App-Binary und werden nie als Plugin
geladen; sie hätten für ein FFI-SDK erst recht keinen Grund.

`crates/host-plugins/tests/one_door.rs` fragt die **Manifeste**, nicht die
Quellen: ein `use` lässt sich umschreiben, eine Abhängigkeit muss deklariert
werden — und genau die wird beim Umzug zum zusätzlichen Pin.

Zwei Tests halten das fest (`crates/host-plugins/tests/manifest_reach.rs`):
keine Quelle bindet eine Datei **außerhalb ihrer eigenen Kiste** ein, und keine
Kiste mit `plugin.json` vergisst, es zu exportieren.

Die erste fragte lange nur nach Manifesten — ihre Regel war
`arg.contains("plugin.json")`, sie konnte also bei genau einem Dateinamen
anschlagen und bei keinem anderen. Der Zugriff, den sie deshalb nie sehen
konnte, war real und lag die ganze Zeit da: `adapter-caldav` bindet die
Wire-Contract-Fixture der App ein (`shared/contracts/`). Die Frage ist nicht,
welche Datei gelesen wird, sondern ob eine cargo-Abhängigkeit sie erreichen
könnte. Die drei bestehenden Zugriffe stehen namentlich in `KNOWN_REACHES`, mit
Begründung — zwei davon liest die App ihre eigene Datei, der dritte ist Schuld
und wartet auf die Entscheidung, wie ein ausgelagerter Adapter eingebunden wird
(Submodul behält den Pfad, cargo-git-Abhängigkeit nicht).

#### Wie ein Adapter heißt

Den Anzeigenamen einer `adapter_kind` deklariert **der Adapter**, in seinem
Manifest, pro Kind das er beansprucht — eigenes wie adoptiertes:

```json
"kind_names": {
  "caldav": {
    "name": "CalDAV (iCloud, Nextcloud, …)",
    "name_key": "kind.caldav.name",
    "short_name": "CalDAV",
    "short_name_key": "kind.caldav.short"
  }
}
```

Dieselbe Form wie jedes andere Label im Manifest: wörtlicher Text plus ein
optionaler Schlüssel in `strings`, aufgelöst von `resolve_label`. Zwei Namen,
weil die App immer zwei hatte und sie sich nicht auseinander herleiten lassen —
der lange beschreibt (Kontozeile, Konto-hinzufügen-Auswahl), der kurze
identifiziert (dichte Listen). „Exchange on-premise (EWS)" gegen „Exchange
(EWS)" ist der Fall, an dem jede Herleitung scheitert.

Der `PluginManager` löst beide auf: Den langen lesen die Frontends aus
`AdapterKindInfo` (`adapter_kinds(lang)`), beide stehen an jeder Kontozeile. Eine
Tabelle von Anbieternamen halten sie **nicht** mehr.

**Eine Kontozeile fragt anders als ein Picker.** Ein Picker baut sich aus einer
Liste, die einmal geholt wird und gefiltert ist — was nicht angeboten werden
kann, fehlt darin zu Recht. Eine Zeile wird gezeichnet, ob ihr Plugin gerade
ladbar ist oder nicht, und sie wird für jemanden gezeichnet, der sie *hört*.
Darum trägt jede Kontozeile ihren Namen selbst: `list_accounts` liefert
`kind_name` + `kind_short_name`, aufgelöst von
`host_core::builtin_adapters::kind_name_for`. Das ist bewusst eine andere
Auflösung als die Liste:

- eingebaute Adapter zuerst — ihre Manifeste sind einkompiliert und können nicht
  fehlen;
- dann `any_plugin_for_adapter_kind`, **nicht** `plugin_for_adapter_kind`: das
  zweite verbirgt DEAKTIVIERTE Plugins, und genau deren Konten sind die Zeilen,
  die stehen bleiben und „Plugin fehlt" sagen. Der Manager hält das Manifest
  weiter; den Namen daraus nicht zu lesen hieße, dem Leser ausgerechnet dort
  eine Maschinenzeichenkette vorzusetzen, wo er ein Wort braucht.

- zuletzt die **fehlgeschlagenen Ladevorgänge**: ein Plugin, dessen Bibliothek
  sich nicht öffnen ließ, hat sein Manifest unterwegs trotzdem gelesen, und der
  Manager hebt es auf. Mehr braucht ein Name nicht. Das ist der gewöhnliche
  Desktop-Schaden — eine in Quarantäne verschobene DLL, eine ABI-Absage nach
  einem Update, ein leeres `plugins/bundled/`.

Letzte Station ist der kind selbst — erreicht, wenn das Plugin wirklich
deinstalliert ist und sein Manifest mit ihm. Dann weiß nirgends jemand, wie
dieser Adapter hieß, und die Zeile sagt das mit eigenen Worten.

Dieselbe Anreicherung trägt `list_accounts_missing_credentials`: seine Zeilen
gehen unverändert in den Wiederverbinden-Dialog, den die Wiederherstellung beim
ersten Start öffnet — je Konto eine.

**Warum das nicht in `locales/` bleiben konnte.** Dort lag es, unter
`dialogs.accounts.kindName.<kind>`. Damit konnte nur Aperio einen Adapter
benennen: ein fremder Adapter ließ sich installieren, laden, verbinden und
synchronisieren — und seine Kontozeilen hätten trotzdem auf einen Eintrag
gewartet, den jemand in Aperios Übersetzungsdateien nachträgt. Ein Kind ohne
Eintrag war nicht bloß namenlos: i18next gibt einen fehlenden Schlüssel als den
Schlüssel zurück, ein Screenreader las also „dialogs Punkt accounts Punkt kind
name Punkt googledrive" vor, einmal pro Konto, ohne dass auf dem Bildschirm
etwas falsch aussah.

Zwei Wächter halten das: jedes Kind hat in jeder Sprache, die sein Adapter
spricht, einen eigenen Namen — eine Eigenschaft EINES Manifests, die ein Adapter
in einem eigenen Repository über sich selbst behaupten kann — und die App
trägt keine Adapternamen mehr.

#### Wonach die Tests fragen

Was ein Adapter *verspricht* — welche Kind-Zeichenkette er beansprucht, ob er
ein Konten-Schema deklariert, wie viele Personen er einer Aufgabe zuweisen kann
— wird gegen die **Registry** geprüft, nicht gegen den Verzeichnisbaum
(`crates/host-plugins/tests/manifests_parse.rs`). Quelle ist ein
`PluginManager`, den `register_all_static` gefüllt hat, plus
`host_core::builtin_adapters::builtin_manifests()` für die beiden Adapter, die
der Host einbindet statt sie zu laden. Beide Listen werden dort gepflegt, wo sie
ohnehin stehen; der Test führt keine dritte.

Ein `read_dir` über `crates/` beantwortete die Frage „welche Kisten liegen
zufällig neben dieser" — genau die Tatsache, die ein Umzug ändert. Die Tabellen
schlüsseln deshalb auch nach **Plugin-Id** statt nach Verzeichnisnamen: die Id
deklariert das Manifest und darauf schlüsselt der Loader.

Zwei Fragen bleiben Fragen über den Baum. **Kein `plugin.json` in diesem Repo,
das kein Build deklariert:** ein Manifest, das niemand lädt, erreicht keinen
Nutzer — es ist aber eine Kiste, die jemand anschließen wollte und nicht
angeschlossen hat. Und **keine zwei Kisten mit derselben Plugin-Id** — das kann
die Registry gar nicht sehen, weil der Manager die zweite Registrierung ablehnt
und das Paar nie als Paar ankommt. Beide Fragen haben nur dann eine Antwort,
wenn der Build alle Adapter einbindet; der Test trägt genau diese **Bedingung**
und nicht den Namen des Sammel-Features, denn `cal-ffi` schaltet die zwölf
einzeln ein und nennt `static` nie.

### 20.5 Plugin-Manager (Laufzeit)

Der Plugin-Manager im Rust-Backend ist zuständig für:

- Laden und Entladen von Plugins zur Laufzeit (`libloading`-Crate)
- ABI-Versionscheck vor dem Laden
- Sicherheits-Dialog bei unsignierten Plugins
- Plugin-Registrierung und Lebenszyklusverwaltung

```rust
// Pseudocode Plugin-Ladevorgang
fn load_plugin(path: &Path) -> Result<LoadedPlugin> {
    let manifest = read_manifest(path)?;

    // ABI-Versionscheck
    if !(ABI_VERSION_MIN..=ABI_VERSION).contains(&manifest.abi_version) {
        return Err(PluginError::AbiMismatch);
    }

    // Sicherheits-Dialog, denn geprüfte Signaturen gibt es noch nicht (siehe 20.7)
    await_user_confirmation(&manifest)?;

    // Shared library laden
    let lib = libloading::Library::new(platform_lib_path(path, &manifest))?;
    let create_fn: Symbol<unsafe extern "C" fn() -> *mut AperioPlugin>
        = lib.get(b"aperio_plugin_create")?;

    Ok(LoadedPlugin { lib, plugin: unsafe { &*create_fn() }, manifest })
}
```

### 20.6 Nativ gebundelte Plugins

Nativ gebundelte Plugins (alle in diesem Dokument spezifizierten Adapter) werden als shared libraries mit der App ausgeliefert und beim Start automatisch geladen – kein Nutzereingriff nötig. Sie landen in einem `plugins/bundled/`-Verzeichnis relativ zur App-Binary.

#### Wie sie dorthin kommen

`cargo xtask stage-plugins --build`: Der xtask baut genau die cdylibs der
gebündelten Plugins (`cargo build -p <Hülle>` für jede) und kopiert danach jede
samt ihrer `plugin.json` nach `target/<profile>/plugins/bundled/<plugin-id>/`.
Ohne `--build` kopiert er, was ein früherer Build hinterlassen hat, etwa
`cargo build --workspace` in der CI.

Nicht `--workspace` im Desktop-Build: Der baute auch die UniFFI-Bindung des
Handys (`cal-ffi`, drei Crate-Typen, jeder mit allen Adaptern), die
WebAssembly-Tür als native Bibliothek, die niemand lädt, zwei
Entwicklerwerkzeuge und die App selbst ohne `custom-protocol`, sodass
`tauri build` sie danach ein zweites Mal baute. Im Release ist jedes davon ein
voller LTO-Link.

Zwei Schritte, und zwar aus einem Grund: Kopieren kann erst, wenn die
Bibliotheken existieren. Vorher stand das Kopieren im Build-Skript von
`src-tauri` — also *während* des Builds, in dem cargo die Workspace-Mitglieder
parallel übersetzt. Die cdylibs waren oft noch nicht da. Umgangen wurde das,
indem `tauri.conf.json` die App **zweimal** baute, den zweiten Durchlauf allein
dafür, das Skript erneut laufen zu lassen. Eine fehlende cdylib war eine
`cargo:warning` und der Build lief weiter — eine Release-Binary, die startet und
sich mit nichts verbinden kann. Jetzt ist eine fehlende cdylib ein Fehler.

**Welche Plugins gebundelt werden, steht nirgends geschrieben.** Es war eine
Tabelle aus zwölf Tripeln in `build.rs`, gelesen von vier weiteren Stellen —
zwei `sed`/`grep`-Schritten im Release-Workflow und einem Rust-Test, der
`build.rs` per `include_str!` abgriff. Der xtask fragt stattdessen
`cargo metadata`: ein gebundeltes Plugin ist genau ein Workspace-Mitglied, das
eine `cdylib` erzeugt und von einer `*-plugin`-Kiste abhängt. `cal-ffi` ist
ebenfalls eine cdylib, hängt aber von keinem Adapter direkt ab und ist deshalb
korrekt keines.

**Die Hülle muss Mitglied sein, die `*-plugin`-Kiste dahinter nicht.** Zwei
Fragen, zwei Antworten, sobald ein Adapter in ein eigenes Repository zieht: Auf
eine cdylib kann nichts zeigen, sie ist ein Blatt, das cargo allein wegen der
Mitgliedschaft baut — zöge sie mit um, würde sie in *keinem* Repository je
gebaut. Die rlib dahinter darf dagegen von überall kommen, und ihre
`plugin.json` kommt mit: eine git-Abhängigkeit landet samt Manifest unter
`~/.cargo/git/checkouts/…`, und cargo nennt diesen Pfad wie jeden anderen.
Deshalb wird die Verzeichniskarte aus **allen** Paketen des Graphen gebaut, der
Hüllen-Scan aber nur über `workspace_members` — sonst würde eine fremde cdylib
aus dem Abhängigkeitsbaum als Plugin gestaget.

**Eine blinde Stelle hat diese Frage aber**, und ausgerechnet die, auf die es
zuläuft: Ein Adapter, der den Workspace *verlässt*, existiert für
`cargo metadata` nicht mehr. Der xtask fände elf statt zwölf, stagete elf und
meldete Erfolg — das Release-Artefakt käme ohne diesen Adapter heraus, mit
grünen Toren. Deshalb wird die Antwort gegen eine Liste geprüft, die **nicht**
aus der Workspace-Mitgliedschaft stammt: die `static`-Feature-Liste von
`host-plugins` (§20.6). Sie ist keine Zählung für diese Prüfung, sondern der
Schirm, unter dem die Einzel-Features des Crates zusammenlaufen, kann also
nicht still veralten.

Sie sagt „dieser Adapter existiert“, nicht „beide Plattformen liefern ihn aus“ —
Letzteres wäre falsch, weil Mobile einen Adapter bewusst weglassen darf. Für
`pack-plugins` gilt dieselbe Prüfung aus demselben Grund: auch das fragt den
Workspace.

Auf mobilen Plattformen (iOS, Android) ist dynamisches Nachladen nicht erlaubt,
also werden die gebundelten Adapter dort **statisch einkompiliert**.

**Es gibt dafür kein Feature-Flag an der App.** Der Unterschied ist nicht ein
Modus, den ein Host umschaltet, sondern *welcher Host es ist*:

- **Desktop.** `src-tauri` hängt gar nicht von `host-plugins` ab. Es lädt, was
  gestaget wurde, über `PluginManager::scan_dir` — ein Adapter ist dort eine
  **Datei, die die App findet**.
- **Mobile.** `cal-ffi` hängt von `host-plugins` ab und schaltet dessen
  Adapter-Features einzeln ein (`caldav`, `ical`, `google`, …, je ein
  `dep:adapter-X-plugin`); `register_all_static` übergibt jedes an
  `PluginManager::register_static`. Ein Adapter ist dort **Quelltext, den die
  App mitkompiliert**.

Die Feature-Liste `static` in `crates/host-plugins/Cargo.toml` ist damit die
geschriebene Aufzählung der zwölf Adapter, die **existieren**, und
`cargo xtask stage-plugins` prüft dagegen: verschwindet ein Adapter aus dem
Workspace, fällt das namentlich auf, statt dass elf gestaget und als Erfolg
gemeldet werden.

Was diese Prüfung ausdrücklich **nicht** sagt, ist, ob Mobile alle zwölf
ausliefert. `cal-ffi` schaltet die Features einzeln ein, gerade **damit** es
einen Adapter weglassen kann, den es nicht anbietet — das ist eine gewollte
Möglichkeit, kein Fehler. Die Liste beantwortet also „gibt es diesen Adapter
noch“, nicht „führen ihn beide Plattformen“.

`adapter-local` taucht in dieser Liste bewusst nicht auf — er ist host-intern (siehe Hinweis in §20.2) und wird direkt von src-tauri als gewöhnliche Bibliothek genutzt, nicht über den Plugin-Manager. Auf Mobile gilt dasselbe wie auf Desktop: der `LocalAdapter` ist Teil der App-Binary, nicht ein zu ladendes Artefakt.

Die Plugin-API bleibt für den Rest der App in beiden Fällen identisch.

### 20.7 Community-Plugins: Installation & Sicherheit

Community-Plugins werden manuell als Datei (Archiv oder Verzeichnis) installiert. Der Nutzer zieht die Datei in das Plugin-Management-Fenster oder wählt sie über einen Dateiauswahl-Dialog.

#### Das Archiv hat auch einen Erzeuger

Ein `.aperio` ist ein flaches Zip: `plugin.json` plus `<plugin-id>.{dll,dylib,so}`
— dieselbe Ablage, die `install_archive` wieder auslegt, und dieselbe, in der ein
gebündeltes Plugin gestaget wird. Deshalb ist Packen „dieses Verzeichnis zippen"
(`plugin_core::pack_archive`) und Installieren „dieses Zip auspacken", und die
beiden Hälften können nicht auseinanderlaufen.

Der Leser war lange vollständig — `inspect_archive`, `install_archive`, der
Pfad-Traversal-Schutz, der Bestätigungsdialog — und es gab **nichts**, was je ein
solches Archiv erzeugt hätte. Das einzige `.aperio`, das je existierte, baute ein
Test-Helfer mit einer Attrappe als Bibliothek. Das erste echte hätte ein fremder
Adapter-Autor gebaut, und der hätte herausgefunden, was am Format nicht stimmt.

Jetzt packt `cargo xtask pack-plugins` die zwölf gebündelten Adapter, und ein
Test packt sie, inspiziert sie, installiert sie und **lädt** sie — ein Archiv,
das sich in ein Verzeichnis auspacken lässt, das der Host nicht öffnen kann, hat
nichts bewiesen.

Zwei Verweigerungen beim Packen, beide gegen ein Archiv, das sauber installiert
und nutzlos ist: ein Verzeichnis ohne `plugin.json` und eines ohne Bibliothek.

**Ein Archiv pro Plattform, und das Archiv sagt es nicht.** `locate_library`
findet die Bibliothek über die Dateiendung, ein Windows-arm64- und ein
Windows-x64-Build sehen also gleich aus und sind nicht austauschbar. Der
Ziel-Triple steht deshalb im Dateinamen — die einzige Stelle, an der ihn jemand
sehen kann. Eine Architektur-Dimension im Format selbst wäre die richtige
Lösung; sie fehlt und ist notiert.

#### Installations-Ablauf

```
1. Nutzer wählt Plugin-Archiv (`.aperio`)
2. App entpackt und liest plugin.json
3. ABI-Versionscheck
4. Plugin ist unsigniert → Sicherheits-Dialog:

┌─────────────────────────────────────────────────────┐
│  Plugin installieren                                │
│                                                     │
│  Name:     Mein Kalender-Plugin                     │
│  Autor:    Max Mustermann                           │
│  Version:  1.0.0                                    │
│                                                     │
│  ⚠ Dieses Plugin ist nicht signiert. Installiere    │
│  nur Plugins aus vertrauenswürdigen Quellen.        │
│                                                     │
│  [Trotzdem installieren]        [Abbrechen]         │
└─────────────────────────────────────────────────────┘

5. Nach Bestätigung: Plugin in plugins/user/ kopieren
6. Plugin laden und registrieren
7. plugin.installed-Ereignis ins Event Log schreiben
```

#### Dateiendung

Plugins werden als `.aperio`-Archiv (ZIP-basiert) verteilt, das `plugin.json` und die plattformspezifischen shared libraries enthält. Doppelklick auf eine `.aperio`-Datei startet dank der Systemintegration (Abschnitt 17.1) direkt den Installations-Ablauf.

### 20.8 Plugin-Synchronisation zwischen Geräten

Wenn ein Gerät ein neues Plugin installiert, wird dies über das Event Log an andere Geräte kommuniziert:

```json
{
  "type": "plugin.installed",
  "payload": {
    "id": "com.example.myplugin",
    "name": "Mein Kalender-Plugin",
    "version": "1.0.0",
    "plugin_type": "adapter"
  }
}
```

**Wichtig:** Die Plugin-Binärdatei selbst wird **nicht** über das Event Log synchronisiert – nur der Name und die Metadaten. Andere Geräte erhalten beim nächsten Start einen Hinweis-Dialog:

```
┌─────────────────────────────────────────────────────┐
│  Plugin benötigt                                    │
│                                                     │
│  Ein anderes Gerät nutzt das Plugin:                │
│  "Mein Kalender-Plugin" (v1.0.0)                    │
│                                                     │
│  Ohne dieses Plugin sind zugehörige Datenquellen    │
│  (Kalender, Aufgabenlisten, Kontakte) auf diesem    │
│  Gerät nicht verfügbar.                             │
│                                                     │
│  [Plugin installieren]      [Ignorieren]            │
└─────────────────────────────────────────────────────┘
```

"Plugin installieren" öffnet den Dateiauswahl-Dialog, damit der Nutzer die Plugin-Datei manuell bereitstellt. Die Datenquelle, die das Plugin benötigt, wird bis zur Installation als "Plugin fehlt" markiert und ausgegraut angezeigt.

Nativ gebundelte Plugins werden nie über das Event Log kommuniziert – sie sind auf allen Instanzen immer vorhanden.

**Wenn ein geladener Adapter eine Familie nicht mehr anbietet** (Toni,
2026-11-21). Beim Start fragt der Kern für jedes Konto, dessen Adapter geladen
ist, welche Familien der Adapter anbietet (Kalender, Aufgaben, Kontakte).
Bietet er eine nicht mehr an, etwa weil eine neue Fassung seines Plugins sie
nicht mehr deklariert, verwirft der Kern deren zwischengespeicherte Zeilen
samt Suchzeilen und ihren Sync-Zustand mit Tokens und Fehlern. Sonst blieben
sie für immer stehen: nie mehr gelistet, also nie ersetzt, als Suchtreffer
ohne Ziel und als Konto, das nach jeder Aktualisierung als fehlerhaft
angesagt wird. Fehlt der Adapter ganz (Plugin entfernt, abgeschaltet oder
nicht ladbar, Zugangsdaten auf diesem Gerät nicht vorhanden, Registrierung
unterwegs gescheitert), bleibt alles erhalten, wie bei „Plugin fehlt“ oben.
Geräte-interne Konten (lokaler Speicher, Gerätekalender) sind ausgenommen:
ihre Hosts registrieren sie zu einem eigenen Zeitpunkt. Was der Nutzer für
einen Container festgelegt hat (Namen, Farben, Einstellungen), ist kein
Zwischenspeicher und bleibt, wie beim Löschen eines Kontos. Die Regel ist
adapter-neutral: keine Migration pro Adapter. Code:
`host_core::cache::drop_unserved_caches`, von beiden Hosts nach dem
Bootstrap der Registry aufgerufen.

### 20.9 Plugin-Updates

Plugin-Updates werden manuell eingespielt (analog zur Installation). Der Plugin-Manager erkennt anhand der `id`, dass es sich um ein Update handelt, und bietet einen Bestätigungs-Dialog:

```
┌─────────────────────────────────────────────────────┐
│  Plugin aktualisieren                               │
│                                                     │
│  "Mein Kalender-Plugin"                             │
│  Installiert:   1.0.0                               │
│  Neu:           1.1.0                               │
│                                                     │
│  [Aktualisieren]            [Abbrechen]             │
└─────────────────────────────────────────────────────┘
```

Nach dem Update wird ein `plugin.updated`-Ereignis ins Event Log geschrieben, damit andere Geräte informiert werden.

### 20.10 Plugin-Management in den Einstellungen

Unter `Einstellungen → Plugins` gibt es eine vollständige Plugin-Verwaltung:

| Bereich | Inhalt |
|---|---|
| **Installierte Plugins** | Liste aller aktiven Plugins (gebundelt + Community), mit Status, Version und Herkunft |
| **Deaktivieren / Aktivieren** | Plugin temporär deaktivieren ohne Deinstallation |
| **Deinstallieren** | Community-Plugins entfernen (gebundelte nicht deinstallierbar); schreibt `plugin.uninstalled`-Ereignis ins Event Log |
| **Plugin installieren** | Dateiauswahl-Dialog für neue Plugins |
| **Details** | Plugin-Manifest, Autor, ABI-Version |

Die gesamte Plugin-Verwaltung ist vollständig per Tastatur navigierbar und Screen-Reader-kompatibel (`role="list"`, `aria-label` pro Plugin-Eintrag).

### 20.11 Plugin-SDK für Entwickler

Für Entwickler, die Plugins in Rust schreiben möchten, wird ein `plugin-sdk`-Crate veröffentlicht, das die unsicheren C-ABI-Details kapselt:

```rust
// Beispiel: Minimales Adapter-Plugin mit Kalender-Capability in Rust
use aperio_plugin_sdk::prelude::*;

#[aperio_plugin(
    type = "adapter",
    capabilities = ["calendar"]
)]
struct MyCalendarPlugin;

#[async_trait]
impl CalendarFeature for MyCalendarPlugin {
    async fn list_calendars(&self) -> Result<Vec<Calendar>> {
        // Implementierung
    }
    // ... weitere Methoden
}

aperio_plugin_export!(MyCalendarPlugin);
```

Plugins, die mehrere Capabilities anbieten, implementieren mehrere Feature-Traits parallel (z.B. `CalendarFeature` + `TasksFeature` + `ContactsFeature`). Das Makro `aperio_plugin_export!` generiert automatisch die C-ABI-Exports (`aperio_plugin_create`, `aperio_plugin_destroy`) und die korrekte `AperioPlugin`-Struktur basierend auf den deklarierten Capabilities.

Für andere Sprachen wird `aperio_plugin.h` als offizieller Schnittstellenvertrag veröffentlicht.

---

## 21. Self-Update-System

### 21.1 Mechanismus

Tauris integriertes **Updater-Plugin** (`tauri-plugin-updater`) wird verwendet:

- Prüft beim App-Start auf neue Version via GitHub Releases API
- Download des neuen Releases im Hintergrund
- **Immer mit Nutzer-Bestätigung** vor der Installation:
  - Dialog: "Version X.Y.Z ist verfügbar – Jetzt installieren?"
  - Optionen: Jetzt installieren / Später erinnern / Diese Version überspringen
- Der Dialog ist vollständig per Tastatur und Screen Reader bedienbar

#### Update-Ablauf für portable App

Da keine feste Installation vorhanden ist, ersetzt das Update die Binary und die Plugin-Bibliotheken direkt im App-Verzeichnis:

1. Neues ZIP-Paket wird in ein temporäres Verzeichnis heruntergeladen
2. App-Binary und `plugins/bundled/`-Inhalte werden ersetzt
3. Das `data/`-Verzeichnis (Nutzerdaten) und `plugins/user/` (Community-Plugins) werden **nicht** berührt
4. App startet automatisch mit der neuen Version neu

Dieser Ablauf stellt sicher, dass bei einem Update keine Nutzerdaten verloren gehen.

### 21.2 Update-Manifest

```json
{
  "version": "1.2.0",
  "notes": "Fehlerbehebungen und Verbesserungen (Beispieltext – wird bei jedem Release aktualisiert)",
  "pub_date": "2025-05-12T00:00:00Z",
  "platforms": {
    "windows-x86_64": { "url": "...", "signature": "..." },
    "darwin-aarch64": { "url": "...", "signature": "..." },
    "darwin-x86_64":  { "url": "...", "signature": "..." },
    "linux-x86_64":   { "url": "...", "signature": "..." }
  }
}
```

### 21.3 Code-Signing

| Plattform | Signing-Methode |
|---|---|
| macOS | Ad-hoc-Signing (`codesign --force --deep -s -`) – kein Developer Account nötig |
| Windows | Vorerst unsigniert; Workflow dokumentiert für spätere Zertifikat-Integration |
| Linux | GPG-Signatur der Binary (optional) |

> **Hinweis:** Unter macOS wird Gatekeeper bei ad-hoc-signierten Apps beim ersten Start einen Warnhinweis anzeigen. Nutzer müssen die App einmalig über "Systemeinstellungen → Datenschutz & Sicherheit → Trotzdem öffnen" freigeben. Dieser Hinweis wird in der README dokumentiert.

---

## 22. Build- & Release-Workflow

### 22.1 GitHub Actions CI/CD

#### Dokumentations-Workflow (bei Änderungen unter `docs/`)

Separater Workflow – siehe Abschnitt 24.5 für vollständige Konfiguration. Baut die Astro-Starlight-Site (`web/`) und deployt sie auf GitHub Pages.

#### Continuous Integration (bei jedem Push/PR)

```yaml
# .github/workflows/ci.yml
jobs:
  test:
    strategy:
      matrix:
        os: [ubuntu-latest, windows-latest, macos-latest]
    steps:
      - cargo test
      - cargo clippy
      - npm run test
      - npm run lint
```

#### Neustart bei fehlendem Runner (`ci-rerun.yml`)

Bekommt ein CI-Job von GitHub keinen Runner, bricht GitHub ihn nach der
Wartezeit ab: „cancelled“, kein Runner, kein Schritt gelaufen (am 2026-11-30
zweimal hintereinander beim macOS-arm64-Job, „The job was not acquired by
Runner of type hosted even after multiple attempts“). Das sagt nichts über
den Code. `ci-rerun.yml` startet nach jedem roten CI-Lauf (`workflow_run`)
die gescheiterten Jobs neu, wenn **nur** solche Jobs ohne Runner rot sind,
höchstens fünfmal je Lauf (Toni, 2026-11-30), und verfolgt jeden Neustart
bis zum Ende. Ein echter Fehler (gescheitert, Zeit überschritten, nach dem
Start abgebrochen) bleibt rot. Wirkt erst von `main` aus, weil GitHub
`workflow_run` immer aus dem Standard-Branch startet.

#### Release-Workflow (bei neuem Tag `v*.*.*`)

```yaml
# .github/workflows/release.yml
jobs:
  build:
    strategy:
      matrix:
        include:
          - os: ubuntu-latest   → Linux x86_64 portable binary
          - os: windows-latest  → Windows x86_64 portable .exe
          - os: macos-latest    → macOS universal binary (x86_64 + aarch64)
    steps:
      - tauri build --no-bundle   # Keine Installer, nur standalone Binary
      - Ad-hoc-Signing (macOS)
      - Portable Paket schnüren (siehe 22.2)
      - Upload zu GitHub Releases
      - Update-Manifest aktualisieren
```

### 22.2 Portable Binary-Konfiguration

#### Tauri: Installer deaktivieren

Tauris Standard-Build erzeugt NSIS-Installer und MSI-Pakete. Für die portable Einzelbinary wird der Bundle-Schritt übersprungen:

```json
// tauri.conf.json
{
  "bundle": {
    "active": false,
    "windows": {
      "webviewInstallMode": {
        "type": "downloadBootstrapper"
      }
    }
  }
}
```

`"active": false` deaktiviert alle Installer-Artefakte. `downloadBootstrapper` stellt sicher, dass WebView2 bei Bedarf automatisch nachgeladen wird (siehe Abschnitt 2.5).

#### Portable Paketstruktur

Das Release-Artefakt ist ein ZIP-Archiv mit folgender Struktur:

```
Aperio-[VERSION]-[PLATFORM].zip
├── Aperio.exe          # Windows
├── Aperio              # Linux / macOS
├── plugins/
│   └── bundled/            # Nativ gebundelte Plugins (.dll / .dylib / .so)
│       ├── adapter-google.[ext]
│       ├── adapter-microsoft-graph.[ext]
│       ├── adapter-ews.[ext]
│       ├── adapter-caldav.[ext]
│       ├── adapter-ical.[ext]
│       ├── adapter-local.[ext]
│       ├── adapter-vikunja.[ext]
│       ├── adapter-todoist.[ext]
│       ├── adapter-webdav.[ext]
│       ├── adapter-ftp.[ext]
│       ├── adapter-sftp.[ext]
│       ├── adapter-dropbox.[ext]
│       └── adapter-webex.[ext]
└── README.txt              # Kurzanleitung, WebView2-Hinweis (Windows)
```

> **Hinweis:** Die Plugin-Bibliotheken liegen neben der Binary, da dynamisch ladbare shared libraries (.dll etc.) nicht in eine einzelne `.exe` eingebettet werden können. Das ZIP-Archiv als Ganzes ist das portable Artefakt – der Nutzer entpackt es in ein beliebiges Verzeichnis.

#### App-Daten: Portabel neben der Binary

Alle Nutzerdaten und Einstellungen werden **relativ zur Binary** gespeichert – im selben Verzeichnis wie die `.exe` bzw. das ausführbare Binary. Das gesamte ZIP-Verzeichnis kann auf einen anderen Rechner kopiert werden und die App läuft dort mit allen Einstellungen sofort:

```
Aperio-[VERSION]-[PLATFORM]/
├── Aperio.exe
├── plugins/
│   ├── bundled/            # Nativ gebundelte Plugins (App-Bestandteil)
│   └── user/               # Community-Plugins (nach manueller Installation)
├── data/
│   ├── db.sqlite           # Lokale Datenbank
│   ├── config.json         # App-Einstellungen
│   ├── app_config.json     # Fenstergröße, -position (gerätespezifisch)
│   └── sounds/             # Benutzerdefinierte Sound-Dateien
└── README.txt
```

> **Hinweis:** `app_config.json` enthält gerätespezifische Einstellungen (Fenstergröße, -position) und wird beim Kopieren auf ein anderes System einfach ignoriert bzw. neu angelegt – das ist unproblematisch.

#### Erkennung des Daten-Verzeichnisses

Die App erkennt beim Start automatisch, ob sie portabel läuft: Sie prüft, ob ein `data/`-Verzeichnis neben der Binary existiert (oder angelegt werden kann). Ist das der Fall, werden alle Daten dort gespeichert. Andernfalls – z.B. wenn das Binary-Verzeichnis schreibgeschützt ist – fällt die App auf die plattformspezifischen Nutzerprofil-Verzeichnisse zurück:

```rust
fn resolve_data_dir() -> PathBuf {
    let binary_dir = std::env::current_exe()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf();
    let portable_data = binary_dir.join("data");

    // Portabler Modus: data/ neben der Binary beschreibbar?
    if portable_data.exists() || std::fs::create_dir(&portable_data).is_ok() {
        return portable_data;
    }

    // Fallback: Systemverzeichnis
    dirs::data_local_dir()
        .unwrap()
        .join("Aperio")
}
```

| Szenario | Datenpfad |
|---|---|
| Portabel (USB-Stick, beliebiges Verzeichnis) | `./data/` neben der Binary |
| Schreibgeschütztes Binary-Verzeichnis | `%APPDATA%\Aperio\` (Windows) / `~/Library/Application Support/Aperio/` (macOS) / `~/.config/Aperio/` (Linux) |

Registry und Startmenü berührt Aperio nur benutzerspezifisch, ohne Admin-Recht (Abschnitt 17):

- **Startmenü-Eintrag** für Benachrichtigungen unter Windows (§17.5): eine Datei `Aperio.lnk`, kein Registry-Eintrag, nur auf Anfrage angelegt. Beim Start richtet Aperio einen vorhandenen eigenen Eintrag auf sich selbst, legt aber keinen an. Vor dem Löschen des Ordners entfernt man ihn unter `Einstellungen → Allgemein → Windows-Benachrichtigungen`.
- **Autostart** (§17.4): unter Windows ein Wert `Aperio` unter `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, solange der Schalter an ist. Gibt es `HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run` (unter Windows 10 und 11 üblich), schreibt das Einschalten dort zusätzlich einen Binärwert `Aperio`; das Ausschalten löscht nur den Run-Wert, der Binärwert bleibt (`auto-launch` über `tauri-plugin-autostart`).
- **Alter Schlüssel:** Versionen bis 2026-10 schrieben `HKCU\Software\Classes\AppUserModelId\Aperio.Calendar`, Versionen von 2026-10 bis 2026-12 löschten ihn beim Start (§14.3). Wer nach einer Version bis 2026-10 keine Version von 2026-10 bis 2026-12 mehr gestartet hat, löscht ihn von Hand.
- Die übrigen Systemintegrations-Einträge (§17.1, §17.2) kommen erst mit ihnen dazu, auf Wunsch des Nutzers.

Außerhalb des Ordners liegen außerdem das WebView-Profil und die Zugangsdaten im Schlüsselbund des Betriebssystems.

### 22.3 Versionierung

Semantische Versionierung (SemVer): `MAJOR.MINOR.PATCH`

---

## 23. Dateistruktur (Projektlayout)

```
Aperio/
├── Cargo.toml                             # Workspace-Root
├── crates/
│   │
│   │── # Kern-Bibliotheken
│   ├── cal-core/                          # Gemeinsame Typen, Traits, Fehlertypen
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── adapter.rs                 # Feature-Traits (CalendarFeature, TasksFeature, ContactsFeature)
│   │       ├── types.rs                   # Event, Calendar, DateRange, Task, TaskList, Contact, etc.
│   │       └── color.rs                   # ContainerColor, ColorLabelId
│   ├── plugin-core/                       # Plugin-ABI (C-Header), Plugin-Manager
│   │   ├── src/lib.rs
│   │   └── aperio_plugin.h              # C-ABI-Schnittstellenvertrag
│   ├── plugin-sdk/                        # Rust-SDK für Plugin-Entwickler
│   │   └── src/lib.rs
│   ├── sync-core/                         # Sync-Adapter-Trait & Event-Log-Typen
│   │   └── src/lib.rs
│   │
│   │── # Kalender- und Aufgaben-Adapter (nativ gebundelt)
│   ├── adapter-google/                # Google Calendar API v3 + Google Tasks
│   │   └── src/lib.rs
│   ├── adapter-microsoft-graph/       # Outlook / Exchange Online (Kalender + Kontakte)
│   │   └── src/lib.rs
│   ├── adapter-ews/                   # Exchange on-premise (SOAP/EWS)
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── soap.rs                    # SOAP-Envelope-Builder
│   │       └── xml.rs                     # XML-Parsing via quick-xml
│   ├── adapter-caldav/                # CalDAV + CardDAV (inkl. iCloud, Nextcloud)
│   │   └── src/lib.rs
│   ├── adapter-ical/                  # Lokale / URL-basierte .ics-Dateien
│   │   └── src/lib.rs
│   ├── adapter-local/                 # Lokaler Kalender (kein externes Protokoll)
│   │   └── src/lib.rs
│   ├── adapter-vikunja/               # Vikunja (REST API, nur tasks)
│   │   └── src/lib.rs
│   ├── adapter-todoist/               # Todoist (REST API, nur tasks)
│   │   └── src/lib.rs
│   │
│   │── # Sync-Adapter (nativ gebundelt)
│   ├── adapter-webdav/               # WebDAV (verschlüsselt & unverschlüsselt)
│   │   └── src/lib.rs
│   ├── adapter-ftp/                  # FTPS
│   │   └── src/lib.rs
│   ├── adapter-sftp/                 # SFTP
│   │   └── src/lib.rs
│   ├── adapter-dropbox/              # Dropbox API v2
│   │   └── src/lib.rs
│   │   └── src/lib.rs
│   │   └── src/lib.rs
│   │
│   │── # Videokonferenz-Adapter (nativ gebundelt)
│   │   └── src/lib.rs
│   │   └── src/lib.rs
│   │   └── src/lib.rs
│   └── adapter-webex/                  # Cisco WebEx API
│       └── src/lib.rs
│
├── src-tauri/                             # Tauri-App (Rust Backend)
│   ├── src/
│   │   ├── main.rs
│   │   ├── commands/                      # Tauri-Commands (API zu Frontend)
│   │   ├── db/                            # SQLite-Datenbankschicht
│   │   ├── sync/                          # Sync Engine, Queue & Event Log
│   │   └── updater/                       # Self-Update-Logik
│   └── Cargo.toml
├── src/                                   # React Frontend (TypeScript)
│   ├── components/
│   │   ├── views/                         # Kalenderansichten
│   │   │   ├── DayView.tsx
│   │   │   ├── WeekView.tsx
│   │   │   ├── MonthView.tsx
│   │   │   ├── YearView.tsx
│   │   │   └── AgendaView.tsx
│   │   ├── tasks/
│   │   │   ├── TaskView.tsx               # Dedizierte Aufgaben-Ansicht
│   │   │   └── Backlog.tsx                # Backlog-Sidebar
│   │   ├── EventDialog.tsx                # Termin erstellen/bearbeiten
│   │   ├── TaskDialog.tsx                 # Aufgabe erstellen/bearbeiten
│   │   ├── QuickAdd.tsx                   # Schnellerstellungs-Dialog
│   │   ├── Sidebar.tsx                    # Mini-Kalender, Kalender- und Aufgabenlisten-Filter
│   │   ├── PluginManager.tsx              # Plugin-Verwaltung (Einstellungen)
│   │   └── Settings.tsx                   # Einstellungen
│   ├── locales/
│   │   ├── de/translation.json
│   │   └── en/translation.json
│   └── App.tsx
├── .github/
│   └── workflows/
│       ├── ci.yml
│       ├── release.yml
│       └── docs.yml                           # Dokumentation → GitHub Pages
├── docs/
│   ├── dev/                               # Entwickler-Dokumentation (Englisch)
│   ├── plugin-dev/                        # Plugin-Entwickler-Dokumentation (Englisch)
│   └── user/                              # Nutzer-Dokumentation (Deutsch)
└── README.md
```

> **Community-Plugins** (Drittentwickler-Erweiterungen für proprietäre oder Nischen-Systeme, die nicht im Aperio-Kern enthalten sind) liegen in **separaten Repositories** außerhalb dieses Workspace und werden vom Nutzer als `.aperio`-Archiv manuell installiert (siehe Abschnitt 20.7). Alle in diesem Dokument spezifizierten Adapter sind hingegen **Aperio-eigene, gebundelte Adapter** – sie sind Teil dieses Workspaces und werden mit jeder App-Version mitgeliefert.

---

## 24. Dokumentation

Die App erfordert drei eigenständige Dokumentations-Bereiche, die von Anfang an parallel zur Entwicklung gepflegt werden – nicht nachgelagert.

### 24.1 Übersicht & Ablageort

Alle Dokumentationen liegen im Repository unter `web/` – eine Astro-Starlight-Site (Landing + Docs), siehe Abschnitt 24.5:

```
web/src/content/docs/
├── index.mdx                   # Splash-Landing (Englisch); de/index.mdx (Deutsch)
├── privacy.md / terms.md / impressum.md   # Rechtsseiten (Englisch; de/ darunter)
├── guides/                     # Benutzerhandbuch (Englisch, Root-Locale)
│   ├── index.md                # Einstieg (Willkommen)
│   ├── tutorial/               # 01-installation … 09-tastaturkuerzel
│   ├── tastaturkuerzel.md      # Vollständige Kürzel-Referenz
│   ├── barrierefreiheit.md     # Tipps für Screen-Reader-Nutzer
│   └── google-oauth.md         # OAuth-Anleitung (Übergangslösung)
├── developers/                 # Entwickler-Dokumentation (Englisch)
│   ├── getting-started.md / architecture.md / contributing.md / testing.md
│   └── adapters/               # overview, local, caldav, google, microsoft, ews, vikunja, todoist
├── plugins/                    # Plugin-Entwicklung (Englisch)
│   ├── getting-started.md / abi-reference.md / rust-sdk.md / manifest.md
│   └── examples/               # hello-world, calendar-adapter-template
└── de/guides/                  # Benutzerhandbuch (Deutsch, gespiegelte Struktur)
```

> **Hinweis:** Inhalte sind Markdown/MDX mit `title`-Frontmatter; Navigation (Sidebar, Reihenfolge, Gruppen) steuert `web/astro.config.mjs`. Zweisprachigkeit, Volltextsuche und Theming liefert Starlight (Abschnitt 24.5).

### 24.2 Entwickler-Dokumentation (Englisch)

Zielgruppe: Entwickler, die an der App mitentwickeln möchten.

#### `dev/src/getting-started.md`

Schnellstart für neue Mitwirkende:

- Voraussetzungen (Rust, Node.js, Tauri CLI)
- Repository klonen und Workspace aufsetzen
- Entwicklungs-Build starten (`cargo tauri dev`)
- Übersicht der wichtigsten `cargo`-Befehle
- Wo fange ich an? (Wegweiser zu relevanten Crates je nach Interesse)

#### `dev/src/architecture.md`

- Architektur-Diagramm (Tauri Backend ↔ Frontend ↔ Plugin-System)
- Erklärung des Cargo-Workspace-Aufbaus
- Kommunikationsfluss: Tauri-Commands, Event-System
- Datenpfad-Logik (portabel vs. Fallback)
- Event-Log-Architektur (Abschnitt 19) in Kurzform

#### `dev/src/contributing.md`

- Branching-Strategie (z.B. `feature/`, `fix/`, `docs/`)
- Commit-Konventionen (Conventional Commits empfohlen)
- PR-Prozess & Review-Erwartungen
- Barrierefreiheit als Pflicht-Kriterium bei jedem PR
- Code-Style (rustfmt, clippy, ESLint)

#### `dev/src/testing.md`

- Unit-Tests je Crate (`cargo test`)
- Integration-Tests für Adapter (Mock-Server)
- Barrierefreiheits-Tests (welche Screen-Reader-Kombinationen müssen getestet werden)
- CI-Matrix (welche Plattformen, welche Tests)

#### `dev/src/adapters/`

Pro Adapter eine Datei mit:
- Protokoll-Übersicht
- Authentifizierungsablauf
- Besonderheiten / bekannte Eigenheiten des Anbieters
- Testanleitung (Sandbox-Zugänge, Mock-Server)

### 24.3 Plugin-Entwickler-Dokumentation (Englisch)

Zielgruppe: Entwickler, die ein eigenes Plugin schreiben möchten.

#### `plugin-dev/src/getting-started.md`

Ziel: Ein funktionierendes Minimal-Plugin in unter 15 Minuten.

1. Voraussetzungen (Rust empfohlen, C/C++/Zig möglich)
2. Rust-SDK einbinden (`plugin-sdk` als Dependency)
3. Plugin-Typ-spezifisches Trait implementieren (z.B. `CalendarAdapterPlugin`, `SyncAdapterPlugin` etc. – je nach gewähltem Plugin-Typ)
4. `plugin.json`-Manifest erstellen
5. Build & Test
6. Als `.aperio`-Archiv paketieren
7. In der App installieren und ausprobieren

#### `plugin-dev/src/abi-reference.md`

Vollständige Spezifikation des C-ABI:
- Haupt-Plugin-Struktur (`AperioPlugin`)
- Lifecycle-Funktionen (`init`, `destroy`)
- Vtable-Layout je Plugin-Typ
- Fehlerbehandlung & Rückgabewerte
- Speicherverwaltung (wer alloziert, wer gibt frei)
- ABI-Versionsgarantien

#### `plugin-dev/src/manifest.md`

Alle Felder von `plugin.json` mit Typen, Pflichtfeldern und Beispielen.

#### `plugin-dev/src/examples/`

- `hello-world/`: Minimales Plugin, das nur `list_calendars` implementiert und eine leere Liste zurückgibt – perfekter Ausgangspunkt
- `calendar-adapter-template/`: Vollständiges Template für einen Kalender-Adapter mit allen Methoden als Stubs und inline-Kommentaren

### 24.4 Nutzer-Dokumentation (Deutsch)

Zielgruppe: Endnutzer, insbesondere auch Screen-Reader-Nutzer. Geschrieben in einfacher, klarer Sprache ohne Entwickler-Jargon.

#### Schritt-für-Schritt-Tutorial

Das Tutorial führt neue Nutzer linear durch alle Kernfunktionen der App. Jedes Kapitel baut auf dem vorherigen auf:

| Kapitel | Inhalt |
|---|---|
| **01 – Installation & Start** | ZIP entpacken, App starten, Erststart-Assistent durchlaufen, Systemintegration einrichten |
| **02 – Kalender und Aufgabenlisten verbinden** | Google-Konto verbinden, iCloud einrichten, lokalen Kalender anlegen, reine Aufgabenlisten anbinden (Vikunja, Todoist), mehrere Konten verwalten |
| **03 – Termine** | Termin erstellen (Schnellerstellung & vollständiges Formular), bearbeiten, löschen, verschieben, wiederkehrende Termine |
| **04 – Aufgaben** | Aufgabe erstellen, Aufgabenliste wählen, Backlog verstehen, Aufgabe einplanen, Wochenplanung, wiederkehrende Aufgaben |
| **05 – Ansichten** | Alle Ansichten im Überblick: Tages-, Wochen-, Monats-, Jahres-, Agenda- und Aufgaben-Ansicht; Ansicht wechseln, KW-Anzeige, Wochenplanung nutzen |
| **06 – Benachrichtigungen** | Erinnerungen konfigurieren, Sounds einstellen, Snooze nutzen |
| **07 – Suche** | Termine und Aufgaben suchen, Filter verwenden |
| **08 – Synchronisation** | Geräteübergreifende Sync einrichten (WebDAV, Dropbox etc.), Konfliktauflösung verstehen |
| **09 – Tastaturkürzel** | Übersicht der wichtigsten Kürzel, Kürzel anpassen |

Jedes Kapitel enthält:
- Eine kurze Einleitung was in diesem Kapitel gelernt wird
- Schritt-für-Schritt-Anleitungen mit konkreten Tastenkombinationen
- Einen Screen-Reader-Hinweis-Kasten, wo das Verhalten für NVDA/JAWS/VoiceOver explizit beschrieben wird
- Eine Zusammenfassung am Ende

#### `user/src/barrierefreiheit.md`

Dedizierte Seite für Screen-Reader-Nutzer:
- Welche Screen Reader werden unterstützt und wie gut
- Warum kein Wechsel in den Browse-Modus nötig ist (`role="application"`)
- Navigationsmuster (Outlook-Modell) erklärt
- Tipps für NVDA, JAWS, VoiceOver und Narrator jeweils separat
- Bekannte Einschränkungen und Workarounds

### 24.5 Hosting: GitHub Pages mit Astro Starlight

Landing Page **und** Dokumentation liegen als **eine** Astro-Starlight-Site im Verzeichnis `web/` und werden über GitHub Pages ausgeliefert. Das ersetzt die früheren vier separaten mdBooks.

**Warum Starlight:** barrierefreies, tastatur- und screenreaderfreundliches Standard-Theme; native Zweisprachigkeit (i18n) mit Sprachumschalter und Fallback; eingebaute Volltextsuche (Pagefind, läuft im Browser); Markdown/MDX-Inhalte; zusätzlich freie Landing-/Rechtsseiten im selben Projekt. Ein Build und ein Deploy decken so Marketing-Landing (für die OAuth-Verifizierung nötig), Rechtsseiten und alle Docs ab.

**Struktur (`web/src/content/docs/`):**

```
web/
├── astro.config.mjs            # Starlight-Konfiguration (i18n, Sidebar, Base)
└── src/content/docs/
    ├── index.mdx               # Splash-Landing (en); de unter de/index.mdx
    ├── privacy.md / terms.md / impressum.md   # Rechtsseiten (en; de unter de/)
    ├── guides/                 # Benutzerhandbuch (Englisch, Root-Locale)
    ├── developers/             # Entwickler-Doku (Englisch)
    ├── plugins/                # Plugin-Entwicklung (Englisch)
    └── de/guides/              # Benutzerhandbuch (Deutsch)
```

**i18n:** `en` ist die Root-Locale (Auslieferung ohne Präfix), `de` die zweite (`/de/…`). Nur das Benutzerhandbuch ist zweisprachig; Entwickler-/Plugin-Doku sind Englisch und fallen für `de`-Besucher automatisch auf Englisch zurück.

**Deployment:** `.github/workflows/docs.yml` baut bei jedem Push auf `web/**` die Site (`npm ci && npm run build`) und deployt `web/dist` nach GitHub Pages, seit 2026-11-17 an die Wurzel der eigenen Domain `https://aperiocal.app/` (`base: '/'`; für die OAuth-Verifizierung nötig, `github.io` lehnt Google ab). Ein „Diese Seite bearbeiten"-Link je Seite zeigt direkt auf GitHub. Die Domain steht in den Pages-Einstellungen des Repositorys, HTTPS ist erzwungen; DNS und alte Links: `web/README.md`.

**Erreichbare URLs:**

```
https://aperiocal.app/              → Landing
https://aperiocal.app/guides/       → Benutzerhandbuch (Englisch)
https://aperiocal.app/de/guides/    → Benutzerhandbuch (Deutsch)
https://aperiocal.app/developers/   → Entwickler-Doku
https://aperiocal.app/plugins/      → Plugin-Entwicklung
https://aperiocal.app/privacy/      → Datenschutz (Englisch; Deutsch unter /de/privacy/)
```

Alte Links auf `timtam.github.io/aperio/…` leitet GitHub auf die Domain um; das verbliebene Präfix `/aperio` nimmt ein kleines Skript auf jeder Seite ab (`OLD_BASE_REDIRECT` in `web/astro.config.mjs`).

### 24.6 Pflege & Aktualität

- Dokumentation liegt im selben Repository wie der Code – kein separates Wiki
- PRs, die neue Features einführen, müssen die zugehörige Dokumentation mitliefern (wird im PR-Template als Checkliste vermerkt)
- Nutzer-Dokumentation wird bei jedem Release auf Aktualität geprüft
- "Diese Seite bearbeiten"-Links auf jeder Doku-Seite senken die Hürde für Community-Beiträge
- Versionierung: Dokumentation wird gemeinsam mit dem Code im selben Repository (`web/`) gepflegt und mitversioniert

---

## 25. Offene Punkte & Ausstehend

> **Hinweis:** Eine laufende, gegen den Code abgeglichene Aufgabenliste der noch
> offenen *Implementierungs*-Baustellen liegt in [`TODO.md`](TODO.md). Die Tabelle
> hier verfolgt den **Spezifikations**-Status; `TODO.md` verfolgt, was davon im
> Code tatsächlich umgesetzt ist.

Die folgenden Punkte sind noch nicht vollständig spezifiziert und werden in zukünftigen Iterationen ergänzt:

| Punkt | Status | Notiz |
|---|---|---|
| **Visuelles Design / Layout** | ⏳ Ausstehend | Wird vom Auftraggeber nachgeliefert |
| **Farbpalette & Theming** | ⏳ Ausstehend | Abhängig von Design-Spezifikation |
| **Icon-Set** | ⏳ Ausstehend | Barrierefreie Icons (alle mit `aria-label` oder `aria-hidden`) |
| **App-Name & Plugin-Dateiendung** | ✅ Festgelegt | App heißt **Aperio**, Plugin-Endung `.aperio` |
| **Barrierefreiheit** | ✅ Spezifiziert | Siehe Abschnitt 3 |
| **Architektur & Tech-Stack** | ✅ Spezifiziert | Siehe Abschnitte 2 & 4 |
| **Adapter-Architektur** | ✅ Spezifiziert | Siehe Abschnitt 6 – Kalender-, Aufgaben-, Kontakt-Adapter |
| **Videokonferenz-Integration** | ✅ Spezifiziert | Siehe Abschnitt 11 |
| **Feiertage** | ✅ Spezifiziert | Über iCal-Abonnement abgedeckt — siehe Abschnitt 12 |
| **Self-Update** | ✅ Spezifiziert | Siehe Abschnitt 21 |
| **Benachrichtigungs-System** | ✅ Spezifiziert | Siehe Abschnitt 14 |
| **Systemintegration (.ics, webcal://, .aperio)** | ✅ Spezifiziert | Siehe Abschnitt 17 |
| **Suchfunktion** | ✅ Spezifiziert | Siehe Abschnitt 13 |
| **Aufgaben-Management** | ✅ Spezifiziert | Siehe Abschnitt 9 – Kern-Feature gleichrangig mit Kalendern |
| **Geräteübergreifende Synchronisation** | ✅ Spezifiziert | Siehe Abschnitt 19 |
| **Plugin-System** | ✅ Spezifiziert | Siehe Abschnitt 20 |
| **Kontakte & CardDAV** | ✅ Spezifiziert | Siehe Abschnitt 10 |
| **Tastaturkürzel & Anpassung** | ✅ Spezifiziert | Siehe Abschnitt 15.7 (Referenz) und 15.10 (Anpassung) |
| **Dokumentation** | ✅ Spezifiziert | Siehe Abschnitt 24 |
| **Import / Export (.ics)** | 🔲 Geplant | Import: Abschnitt 17.1; Export noch auszuarbeiten |
| **Drucken** | 🔲 Geplant | Druckfreundliche Kalenderansichten |
| **Mobile Companion App** | ❓ Optional | Siehe Abschnitt 25.1 – strategische Abwägung dokumentiert |
| **Thunderbird-Integration** | ❓ Optional | Via CalDAV möglich |

### 25.1 Mobile-Strategie (strategische Abwägung)

Eine spätere Portierung auf iOS und/oder Android ist denkbar, aber noch nicht Teil des aktuellen Scopes. Die folgende Abwägung hält den Stand der Evaluierung fest.

#### Tauri Mobile (Stand Mai 2026)

Tauri 2.x ist seit Ende 2024 stabil und unterstützt iOS und Android als reguläre Build-Targets. Damit wäre eine Wiederverwendung von Rust-Backend und Web-Frontend grundsätzlich möglich. Folgende Einschränkungen sind jedoch zu beachten:

- Nicht alle offiziellen Tauri-Plugins sind vollumfänglich auf Mobile portiert; Funktionsumfang sollte vor einer Mobile-Portierung pro genutztem Plugin verifiziert werden
- Barrierefreiheit über VoiceOver (iOS) und TalkBack (Android) ist mit Tauri-Apps noch wenig in der Breite erprobt – für die Kernanforderung dieses Projekts ein kritischer Punkt
- Die Mobile-spezifischen UI-Anpassungen (Touch-Bedienung, Bildschirmgrößen) müssen vollständig neu entwickelt werden – das Web-Frontend ist auf Desktop-Tastatur und -Maus optimiert
- `tauri-action` (offizielle CI/CD-Integration) unterstützt mittlerweile auch Mobile-Builds

#### Szenarien für eine spätere Mobile-Portierung

| Szenario | Ansatz | Aufwand | Bewertung |
|---|---|---|---|
| **A – Tauri Mobile abwarten** | Mobile-Plugin-Reife für relevante Funktionen abwarten; Rust-Backend vollständig wiederverwendbar, UI für Mobile neu entwickeln | Gering (wenn Plugins stabil) | Bevorzugt, falls Mobile kein kurzfristiges Ziel |
| **B – Flutter-Frontend** | Flutter ersetzt das Web-Frontend; Rust-Backend bleibt via FFI/IPC erhalten | Hoch (Frontend-Neuentwicklung) | Sinnvoll bei ernsthafter Mobile-Priorisierung |
| **C – Separate Mobile-App** | Desktop bleibt Tauri; Mobile wird als eigenständige React-Native- oder Flutter-App gebaut, die dasselbe Rust-Backend über eine gemeinsame API nutzt | Sehr hoch | Sauberste Trennung, größter Aufwand |

#### Entscheidung (aktuell)

Es wird vorerst **Szenario A** verfolgt: Die Desktop-App wird mit Tauri entwickelt, ohne Kompromisse für Mobile einzugehen. Die saubere Workspace-Architektur mit unabhängigen Crates stellt sicher, dass das gesamte Rust-Backend unabhängig vom gewählten Mobile-Ansatz wiederverwendet werden kann.

Diese Entscheidung wird mit dem Reifegrad der Mobile-Tauri-Plugins für die für dieses Projekt relevanten Funktionen (Barrierefreiheit, Updater, Filesystem) regelmäßig neu bewertet.

---
