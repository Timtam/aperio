# Aperio — Offene Baustellen / Backlog

> Abgeleitet aus einem systematischen Abgleich von [`DESIGN.md`](DESIGN.md)
> (Spezifikation) gegen den tatsächlichen Code + Commit-Historie
> (Stand: 2026-06-08). Jede Lücke wurde **adversarial gegengeprüft** — ein
> zweiter Durchgang versuchte, sie durch Auffinden der Implementierung zu
> widerlegen. Mehrere zunächst vermutete Lücken wurden dabei als *doch
> umgesetzt* verworfen (siehe „Bestätigt umgesetzt" am Ende).
>
> Abschnittsnummern (§) verweisen auf `DESIGN.md`.
> Status: `[ ]` offen · `[~]` teilweise · `[x]` erledigt · `[-]` hinfällig.
> Diese Datei ist die laufende, code-abgeglichene Ergänzung zu DESIGN.md §25.
>
> **Nachgeführt am 2026-09-07** — nach 1199 Commits war die Liste erheblich
> veraltet. Derselbe Abgleich noch einmal, gegen den heutigen Code: von 49
> offenen bzw. teilweisen Punkten sind **16 längst erledigt**, 7 weiter
> teilweise (jetzt mit dem konkreten Rest), einer **hinfällig**, 25 wirklich
> offen. Wo ein Punkt kippte, steht unter ihm eine `↳`-Zeile mit dem Befund —
> vor allem, wie es gelöst wurde, damit der nächste Leser nicht dieselbe Suche
> wiederholt. Punkte, die weiter offen sind, wurden bewusst nicht kommentiert:
> ihre Beschreibung stimmt ja noch.
>
> **Geordnet am 2026-10-16** (Toni): oben steht alles Offene — auch Teilweises
> `[~]` und 🚩 —, unten unter „✔ Erledigt“ alles vollständig
> Erledigte, in derselben Ordnung. Ein langer Punkt mit offenen und erledigten
> Teilen steht oben mit seinen offenen Teilen; sein erledigter Verlauf steht
> unten unter demselben Titel. Neue Punkte kommen oben in ihren Abschnitt, und
> wer einen Punkt erledigt, verschiebt ihn nach unten.
>
> **Nachgeführt am 2026-10-31** (Toni): Testaufgaben gibt es hier nicht mehr.
> Was gebaut, geprüft und gemergt ist, gilt als erledigt und steht unten; läuft
> etwas nicht, sagt Toni es. „↻ im Test“ ist darum aufgelöst, ebenso „am Handy
> prüfen“, „ungeprüft“ und „Live prüfen“. Oben stehen nur noch echte Arbeit,
> Entscheidungen und Recherche (🚩). PR 7 (#128), #130, #131 und #132 sind
> gemergt.

---

## 🔴 A. Große fehlende Subsysteme

### A1 · Self-Update-System (§21, §22.1) — komplett nicht vorhanden
- [ ] `tauri-plugin-updater` als Dependency + `updater`-Feature in `src-tauri/Cargo.toml`
- [ ] Update-Check beim App-Start via GitHub Releases API (§21.1)
- [ ] Bestätigungsdialog „Version X verfügbar" — Jetzt installieren / Später / Überspringen (§21.1)
- [ ] Portable-Update-Flow: Binary + `plugins/bundled/` ersetzen, `data/` + `plugins/user/` erhalten, Neustart (§21.1)
- [ ] Update-Manifest generieren + bereitstellen (version / notes / pub_date / platforms+signature) (§21.2)
- [ ] Code-Signing in `release.yml`: macOS ad-hoc (`codesign --force --deep -s -`), Linux optional GPG (§21.3, §22.1)
- Einstieg: `src-tauri/Cargo.toml`, `.github/workflows/release.yml`, neues `src-tauri/src/commands/update.rs`.

### A2 · System-Integration: Datei-/URL-Verknüpfungen (§17) — nahezu vollständig offen
- [~] `.ics`-Dateiverknüpfung + Import-Dialog (Vorschau Titel/Datum/Beschreibung, Kalenderwahl, Batch- oder Einzelauswahl) (§17.1)
  ↳ Der Import selbst ist im Bau, ohne Verknüpfung (Toni, 2026-10-25):
  `DESIGN-file-import.md`, Branch `feat/ics-import`. Adapter melden ihre
  Formate an; ein Termin öffnet den Editor vorausgefüllt, mehrere eine
  Liste. Die Verknüpfung an Mac und Windows kommt später.
  ↳ Offen aus I4 (UID): Der Gerätekalender liest keine UID (iOS
  `calendarItemExternalIdentifier`, Android `UID_2445`), dort erkennt der
  Import keine Doppelten. Graph `uid` ist ungemessen (ohne sie hat eine
  Serie bei Graph keine UID). Ein Verschieben in einen anderen Kalender
  bekommt eine neue UID, weil ungemessen ist, ob iCloud oder Exchange
  dieselbe UID kurz zweimal annehmen.
  ↳ Prüfen (Toni, 2026-10-26): `calcard` (Stalwart, MIT/Apache) als
  Grundschicht statt `icalendar` unter `crates/ical-mapping` — gegen unsere
  Proben (Outlook-Einladung, Teams-Serie, Google, Apple-Export, iCloud),
  Windows-Zonennamen, eigene VTIMEZONE, fremde Teile ganz oder gar nicht.
  Die Abbildung auf Aperios Termine bleibt in jedem Fall unsere.
  ↳ Offen aus I6f (Google, nach Doku gebaut, ungemessen): live messen,
  sobald ein Google-Konto zum Testen da ist — bleibt der Organisator beim
  `events.import`, geht keine Mail hinaus, was tut ein Import mit einer
  schon vorhandenen UID, und klappt er wirklich nur im Hauptkalender?
  Danach entscheiden, ob gewöhnliche Importe bei Google auch über
  `events.import` gehen, damit ihre UID bleibt und Doppelte erkannt werden.
  ↳ Ungemessen: Eine fremde Einladung, in einen zweiten Exchange-Ordner
  importiert, verschiebt Aperio aus dem Standardkalender dorthin (ICS-6/7,
  Läufe 170846 und 172507). Wohin legt Exchange eine spätere Aktualisierung
  des Organisators — zum verschobenen Termin oder als neuen in den
  Standardkalender? Braucht einen echten Organisator (z. B. iCloud-Konto im
  iCloud-Testprogramm, das die Exchange-Adresse einlädt).
  ↳ Offen (Toni, 2026-10-26): Nach einem Import mit Strg+O aus der
  Kalenderansicht hing NVDA zwischen Fokus- und Lesemodus; im Code keine
  Ursache gefunden (der Editor schließt wie beim gewöhnlichen Anlegen, wry
  gibt WebView2 den Fokus beim Aktivieren zurück). Eine Fokus-Spur
  (`src/a11y/focusTrace.ts`, drei Minuten ab dem Import, `[focus import …]`
  im Protokoll) misst den nächsten Durchlauf. Danach beheben und die Spur
  wieder entfernen.
- [~] `.aperio`-Verknüpfung → startet automatisch die Plugin-Installation (§17.1, §20.7)  
  ↳ Der Installer (inspect → bestätigen → entpacken) ist FERTIG und über Einstellungen ▸ Plugins erreichbar. Offen ist nur die OS-Verknüpfung plus das Start-Argument in diesen bestehenden Flow zu geben.
- [ ] `webcal://` + `calendar://` URL-Handler (Feed-Abo vs. Einzeltermin unterscheiden) (§17.2)
- [ ] Plattform-Registrierung per-User ohne Admin: Windows-Registry (HKCU), macOS `CFBundleDocumentTypes`, Linux `.desktop` MimeType (§17.1/§17.2)
- [ ] Erst-Start-Assistent „Systemintegration einrichten" (Checkboxen .ics / webcal / .aperio; tastatur- + screenreader-bedienbar) (§17.3; eine Desktop-Verknüpfung gibt es nicht, nur den Startmenü-Eintrag für Benachrichtigungen, §17.5)
- [ ] CLI-Argument-/Deep-Link-Handling für „mit Datei/URL geöffnet"
- Einstieg: `src-tauri/tauri.conf.json` (fileAssociations / deep-link), `src-tauri/src/lib.rs` (argv + deep-link), neuer Import-Dialog im Frontend.

### A3 · Tastaturkürzel-Anpassung + Overlay (§15.8, §15.9, §15.10)
- [ ] `ShortcutOverride` / `KeyCombo` DB-Schema + CRUD-Commands
- [ ] Rebind-Dialog mit Capture, Konflikterkennung, „Alles zurücksetzen" (§15.10)
- [ ] Kürzel-Overlay (Ctrl+H / Ctrl+/): durchsuchbar, gruppiert, zeigt aktuelle Belegung, „Anpassen"-Button (§15.8)
- [ ] Plattform-Modifier-Substitution Ctrl ↔ Cmd bei Cross-Device-Sync (§15.9)
- [ ] `shortcut.set` / `shortcut.reset` / `shortcut.cleared`-Events tatsächlich **emittieren** (Applier-Handler existieren bereits als Forward-Compat-No-op) (§19.2)
- [ ] Fehlende Einzelkürzel implementieren: **Ctrl+R** (Sync), **Ctrl+E** (Fokussiertes bearbeiten), **Ctrl+H**, **Ctrl+Q** (§15.7)
- Einstieg: `src/state/useDialogShortcuts.ts`, `src-tauri/src/event_log/applier.rs` (shortcut.*), neue Settings-Sektion „Tastaturkürzel".

### A4 · Videokonferenz-Adapter (§11) — WebEx steht, der Rest ist offen
Die Rümpfe für Zoom / Teams / Meet wurden entfernt, statt sie als „geplant" zu
führen: drei leere Crates sind keine Roadmap. WebEx ist echt implementiert
(OAuth, Meetings anlegen/beitreten), die Join-Details stecken in
`cal-core::conferencing` und beide Frontends haben ihre `MeetingControls`.
- [ ] Zoom / Teams / Meet: je ein Adapter, wenn sie gebraucht werden (§11.1)
- [ ] (optional) Raumverwaltung als zusätzliche Capability (§11.2)
- Einstieg: `crates/adapter-webex/src/lib.rs`, `crates/vc-core`, `EventDialog.tsx`.

### A5 · Benachrichtigungs-Aktionen (§14.3)
- [ ] Action-Buttons in Toasts: **Öffnen** / **Snooze** (konfigurierbare Dauer) / **Erledigt** (nur Aufgaben)
- [ ] Handler: snooze (neu planen), mark-done, open-from-notification
- Einstieg: `src-tauri/src/toast.rs` (`show_toast`, der Toast mit Klick-Handler). Der Notification-Builder des Plugins hilft nicht: Sein `show()` liest am Desktop nur Titel, Text, Symbol und Ton. Knöpfe brauchen den COM-Aktivator aus Stufe 2 (unten), sonst kommen ihre Klicks aus dem Benachrichtigungscenter nicht an; die Beschriftungen setzt `tauri-winrt-notification` 0.7.2 unmaskiert in Attribute (ein Apostroph bricht den Toast).
- [ ] **macOS/Linux: Klick auf die Benachrichtigung öffnet nichts** (dort
  bleibt das Plugin ohne Klick-Haken; `tauri-plugin-notification` ab 2.6 hat
  `on_action`, bringt aber notify-rust 4.18 und tauri-winrt-notification 0.8
  mit, deren 0.8.0 die Töne brach; Plan
  `C:/scripts/aperio-livetest/a5-plan-2026-11-08.md`, Option A2).
- [ ] **Klick auf die Tageswechsel-Benachrichtigung am Desktop** (Prüfrunde 8
  von #324, älter als #324): Ist nichts mehr offen, schließt die Übersicht
  still, das Handy sagt „Alle Einträge bearbeitet.“; unter einem offenen
  Dialog sagt der Desktop „Die Erinnerung öffnet sich, …“ statt die
  Übersicht zu nennen wie das Handy (`tapWaitsTask`). In der Hilfe heißen
  Benachrichtigung und Übersicht noch „Tagesstart-…“ (07-notifications)
  oder „Tagesrückblick“ (06-views, DESIGN.md), und 07-notifications sagt
  nicht, dass die Übersicht am Handy auf eine offene Aufgabe wartet.
- [ ] **Beschäftigten Anbieter über Durchläufe hinweg pausieren** (bei 1
  Minute Intervall fragt Aperio einen Anbieter, der „zu viele Anfragen“
  meldet, jede Minute; heute pausiert nur innerhalb eines Durchlaufs). Erst
  angehen, wenn das wirklich auftritt.
- [ ] **Stufe 2: Klicks aus dem Benachrichtigungscenter und nach dem Beenden**
  (Win+N, Eingabe auf einem Aperio-Eintrag; Stufe 1 erreicht nur das Banner,
  solange Aperio läuft). Ohne COM-Aktivator stellt Windows diese Klicks nicht
  zu (Electron #24524, WinToast #35, Plan
  `C:/scripts/aperio-livetest/a5-plan-2026-11-08.md`). Bausteine:
  `INotificationActivationCallback` mit windows-rs `#[implement]` und
  Klassenfabrik, `CoRegisterClassObject` beim Start; `ToastActivatorCLSID` an
  der Startmenü-Verknüpfung und `HKCU\Software\Classes\CLSID\{…}\LocalServer32`,
  geschrieben beim Einrichten und von der Reparatur beim Start; der Toast
  trägt seine Daten im `launch`-Attribut (eigenes Toast-XML über die
  `windows`-Kiste, Features `UI_Notifications` und `Data_Xml_Dom`, denn
  `tauri-winrt-notification` 0.7.2 hat kein `launch`); Start mit
  `-Embedding`, wenn Aperio nicht läuft; doppelte Zustellung neben
  `Activated` abfangen. Danach die Knöpfe oben (Snooze, Erledigt),
  `scenario="reminder"` optional. Erst nach Tonis Live-Test von Stufe 1
  (Schritte 5 und 6 im Plan) entscheiden.

### A7 · Mobile Widgets (iOS zuerst) `[~]`
Termine und Aufgaben auf dem Home- und Sperrbildschirm, mit Abhaken. Drei
Widgets statt eines mit Umschalter — ein Widget mit Modi ist per Screenreader
schlechter zu erfassen als drei mit je einem Zweck:

1. **Als Nächstes** — kommende Termine und fällige Aufgaben gemischt, nur Anzeige.
2. **Heute** — die heutigen Aufgaben, mit Abhak-Schalter.
3. **Nächster Termin** — eine Zeile plus Countdown (Sperrbildschirm).

Ein Widget läuft in einem eigenen Prozess und kommt weder an die React-Native-
Schicht noch an die App-Sandbox. URSPRÜNGLICH geplanter Weg: der Rust-Kern wird
in die Extension mitgelinkt und liest die Datenbank direkt — dafür müsste sie aus
`applicationSupportDirectory` in einen App-Group-Container umziehen. Beides ist
in 2b/2c verworfen worden; was wirklich gebaut wurde, steht dort. (Das
`CalFfi.xcframework` liegt nicht im Repo; der iOS-Workflow baut es bei jedem
Lauf frisch.)

Reihenfolge nach RISIKO, nicht nach Interesse: jeder Schritt kostet einen
EAS-Durchlauf und ist blind, also kommen die Fragen zuerst, deren Antwort alles
Übrige trägt.

- [ ] **Widget-Galerie-Namen** („Als Nächstes“ / „Up Next“) können nicht aus dem
  Snapshot kommen — sie werden gelesen, bevor Daten existieren — und hängen
  deshalb an `Locale.preferredLanguages` statt an der App-Sprache.
- [ ] **Widget-Abhaken:** der Intent-Titel („Check off task“) ist unübersetzt, er
  taucht nur in der Kurzbefehle-App auf.

### A12 · Live-Aktivitäten für Termine (Handy) `[ ]`
Vom Auslösen der letzten Erinnerung bis zum Ende des Termins: Titel, Zeit, Ort
und Anschlusstermin, auf iOS als Live-Aktivität, auf Android als laufende (ab
Android 16 hervorgehobene) Benachrichtigung. Die letzte Erinnerung wird selbst
zur Aktivität. Entscheidungen, Plattformgrenzen und Begründungen:
[DESIGN-live-activities.md](DESIGN-live-activities.md) (Toni, 2026-11-06).

- [ ] **Folgepunkt:** Ein Tipp auf die Tageswechsel-Benachrichtigung, während
  ein Editor-Blatt offen ist: Die Übersicht ist ein Wurzel-Modal und kommt auf
  iOS vermutlich nicht über das Blatt (wie bei der Tagesprüfung selbst, siehe
  Gedächtnis „Wurzel-Modal nicht über Blatt“). Erst nach Tonis Gerätetest
  entscheiden.
- [ ] **Nach Tonis iOS-Test:** Überleben eingeplante Aktivitäten keinen
  Neustart, auf iOS nicht mehr weglassen (zwei Signale)? Tonis Entscheidung.
- [ ] **Folgepunkt:** Termine aus dem Gerätekalender (ihre Erinnerungen stellt
  das Betriebssystem, Aperio zählt sie nicht auf).
- [ ] 🚩 **Mitlaufende Zeiten in der Sprache des Geräts.** Seit #154 sprechen
  sie die Sprache des iPhones; läuft Aperio in einer anderen, stehen
  deutsche Wörter neben englischen Zeiten oder umgekehrt.
  `SystemFormatStyle.DateReference` nimmt keine Sprache, und die Sprache der
  Ansicht erreicht sie nicht. Ein Ausweg bräuchte eigene Zeittexte, die iOS
  ohne die App nicht mitlaufen lässt; erst entscheiden, ob es das wert ist.

### A6 · Offline-Queue für externe APIs (§18.2)
- Aufgegangen in „Ausstehende Änderungen: takten, anhalten, weitermachen“
  (2026-12-17, beim Bogen „Vorgänge mit Schritten“,
  `DESIGN-write-operations.md` §9). Der alte Stand hier war veraltet: Der
  Einstieg ist nicht nur der Desktop, und bedingte Schreibvorgänge schicken
  heute nur CalDAV, CardDAV und Google People.

### A10 · Adapter in eigene Repositories herauslösen (§20) `[~]`

Entscheidung vom 2026-09-07: Kern + UI bleiben ein Repo, die **Adapter** ziehen
aus — sie waren von Anfang an eigenständige Projekte, dafür gibt es das
Plugin-System. Ablösbar sind **12**: `adapter-local` und
`adapter-device-calendar` haben keine `-plugin`/`-cdylib`-Schicht, sie sind über
`host_core::builtin_adapters` fest eingebaut.

Erst entkoppeln, dann umziehen. Die ersten fünf Pakete sind für sich wertvoll,
auch falls nie ein Repo entsteht.

- [ ] Danach erst: Versionierung der fünf Vertragskisten, `adapter-caldav`s
  Zugriff auf `shared/contracts/` auflösen — und ein erster Umzug mit **einem**
  Adapter als Probe. **Vikunja, nicht webdav**: `host-core` greift an sechs
  Stellen in `adapter_webdav_plugin` hinein und die App kodiert webdavs
  Init-Config-Schema an drei lebenden Stellen (`sync_target/build.rs`); vikunja
  nennt `host-core` gar nicht. Beide Zugriffe von `adapter-caldav` sind für die
  Probe irrelevant — weder vikunja noch webdav haben einen.
- Offene Entscheidung: behält Mobile git-Abhängigkeiten auf alle zwölf
  `-plugin`-Kisten? iOS verbietet dlopen, „eigenständig" kann dort nie mehr
  heißen als „gepinnte Quell-Revision".

### A11 · Kern und Oberflächen trennen `[~]`

Vorbereitung dafür, dass die UIs (Desktop, Mobile, später reMarkable) in
eigenen Repositories liegen und ein Adapter **nur den Kern** anfordern kann.
Siehe DESIGN §4.2.

- [ ] **`birthdays` in den Kern** braucht einen Entwurf: der Host liefert
  den Namen eines Geburtstagskalenders als Schlüssel plus Listenname statt
  „Birthdays – “ (DESIGN §4.5 a), dann fallen die Schere und die
  Präfix-Zwillinge (vom Bogen der kleinen Doppelungen übrig).
- [~] **Termin-Wiederholung zieht in den Kern** — neuer Bogen (Toni,
  2026-09-14), mit Entwurfsrunde. Vermessen: ZWEI Ausroller —
  `shared/recurrence.ts` (`expandAll`, rrule.js) für alle Ansichten und das
  Widget, `host-core`s `expand_occurrences` (rrule-Kiste) für die
  Erinnerungen; UNTIL wird an neun Stellen gelesen, mindestens fünfmal
  verschieden. Entschieden: (1) der Zeitzonen-Fehler der lokalen Erinnerungen
  wird VORAB behoben — PR #66: `enumerate_local_triggers` las `rrule_tzid`
  nicht und rollte in UTC aus, ab der Zeitumstellung am 25.10. eine Stunde zu
  früh; (2) der Bogen beginnt mit dem Ausrollen, der Motor (rrule-Kiste oder
  eigene Regel) wird erst nach dem Pin mit gemessener WASM-Größe gewählt.
  - **Gelöst (2026-11-30):** CalDAV, die iCal-Abbildung und Microsoft 365
    fragen `cal_core::zone_of`; eine Serie mit „europe/berlin“ wird als Berlin
    gelesen und geschrieben. Siehe B14.

  ↳ **Aktualität der Zeitzonendaten** (32a): erledigt am 2026-11-21, jiff 1.0
  mit jiff-tzdb (tzdata 2026f), siehe B14 unter „✔ Erledigt“.
  - 🚩 Die Gästelisten-Regel (71a, `keep_attendees`) hat dieselbe Falle wie
    oben: Gast entfernt, gespeichert, vor der Aktualisierung wieder
    hinzugefügt — das Hinzufügen wird nicht geschrieben. Gegen den Grund von
    71a abzuwägen (die eigene Zeile des Organisators). Entscheidung offen.
  Eine Liste, die du selbst leerst, behält ihre Kennung: Sie muss dem Termin
  auf dem anderen Gerät folgen.

  🚩 **Folgen aus den Reviews von #92:**
  - 🚩 **Folge-PR „Ausnahmen beim Teilen“** (zweite Prüfung von #94, 132; alle
    älter als #94):
    - **Eine neue Google-Serie behält ihre gelöschten Termine** (PR 7) — gebaut,
      siehe „Erledigt“; offen daran:
      - [ ] **Eigene Kennung auch für einfache Google-Anlagen**: Eine
        verlorene Antwort aufs Anlegen eines einzelnen Termins ist dort
        heute ein Fehler, obwohl der Termin stehen kann.
      - [ ] **Verschieben innerhalb eines Google-Kontos per `events.move`**:
        nähme die Löschungen ohne Schritte mit; heute legt Aperio am Ziel an
        und löscht am Ursprung.
      - [x] **CardDAV: Kontakt löschen trifft nur das erste Adressbuch**
        (gefunden in PR 7; Stufe 6-2a der ausstehenden Änderungen,
        2026-12-23): Das Löschen nennt das Adressbuch, in dem du den Kontakt
        gesehen hast, und nur dort wird gesucht.
      - [x] **Automatische Schreibvorgänge sagen ihr Scheitern**
        (gefunden in PR 7, Entscheidung 273; Stufe 5-3 der ausstehenden
        Änderungen, 2026-12-23): Der Übertrag am Morgen, das Anheften einer
        Frist und der Haken im Widget stehen nach einer Ablehnung als
        fehlgeschlagen in der Liste der ausstehenden Änderungen. Eine Anfrage
        an Siri wartet, oder Aperio sagt, warum sie scheiterte
        (DESIGN-write-operations.md §9.5).
    - [~] **Vorgänge mit Schritten, Rücknahme und Weitermachen** (Toni,
      2026-10-19): Statt dass der Nutzer alles neu machen muss, wenn ein
      Schreiben hängen bleibt (Drosselung, Internetausfall, halb
      gespeichert), melden Adapter Vorgänge beim Kern an: Schritte mit
      Erfolg oder Misserfolg, eine Rücknahme, ein speicherbarer Zustand,
      damit der Kern später von selbst weitermacht. Jeder Vorgang trägt das
      Element im Zielzustand; die Oberfläche warnt, und weitere Änderungen
      hängen sich dahinter. Recherchiert 2026-10-19: machbar, etwa 25 bis 30
      PRs (Bogen O1-O13), Grenzen und 28 Korrekturen aus der Kritik in
      `DESIGN-write-operations.md`. Toni 2026-10-23: als eigener Bogen nach
      PR 7, 9 und 10; 2026-12-19 begonnen, die Fragen aus §8 sind
      beantwortet (§10). Die Stufen stehen im Eintrag darunter.
    - [~] **Ausstehende Änderungen: takten, anhalten, weitermachen** (Toni,
      2026-12-17): Viele Vorgänge brechen ab, wenn der Anbieter mittendrin
      nicht mehr antwortet. Eine haltbare Liste soll Aufrufe je Konto
      verzögern und staffeln, an der Fehlerstelle anhalten und später von
      selbst weitermachen. Wartezeiten richten sich nach dem Anbieter oder
      Plugin: Sagt Google „gib mir 10 Minuten“, wartet die Spur des Kontos
      10 Minuten; ein Plugin muss die Wartezeit über die Plugin-Schnittstelle
      melden können (seit Stufe 2-2c als Feld von `WriteError`). Die Liste ist auf Desktop und Handy sichtbar
      („Ausstehende Änderungen“, am Desktop nur über die Einstellungen,
      Zusatz an der Zeile, Ansagen), übersteht einen Neustart, und für den
      Geräteabgleich gilt: Das Journal bleibt auf dem Gerät, kein Vorgang
      reist über den Abgleich auf ein zweites Gerät (ein kopierter
      Datenordner kann ihn noch einmal senden, F8), kein später Schritt
      überschreibt still eine Änderung eines anderen Geräts. Das ergänzt den Bogen „Vorgänge mit
      Schritten“ (Eintrag darüber) und ist kein eigener Bau. Entwurf, Stufen
      0-10, betroffene TODO-Punkte und die Fragen E1-E15:
      `DESIGN-write-operations.md` §9 (Kartierung `wf_b492ad03-37b`).
      Ersetzt A6. Toni beantwortete am 2026-12-19 alle Fragen aus §8 und
      §9.6 (§10): Stufen 0 bis 2 jetzt, ab Stufe 4 nach PR 9 und 10; auch
      Lesen läuft über den Planer. Stufe 0 (Doku) ist gebaut.
      - [x] Stufe 1: Sammelaktionen schreiben nacheinander; die Wartezeit
        des Anbieters reist bis in den Kern und wird beim Lesen und in den
        Schrittläufen beachtet. 1a (nacheinander schreiben) und 1b-1a (die
        Wartezeit als `wait=` in der Marke, Google, Graph, Exchange, Webex)
        und 1b-2 (dieselbe Marke bei CalDAV, Vikunja, Todoist) sind gebaut;
        die iCal-Abos (G6: 429 und 503 mit `Retry-After` gelten als
        ausgelastet) sind es auch, ebenso 1b-1b (Sperre je Konto im Host,
        in neun PRs; Fragen G1-G8 beantwortet 2026-12-19, G12-G15 am
        2026-12-20; 1b-1b-1 gebaut 2026-12-20: das Zurücknehmen einer neuen
        Serie sitzt eine kurze genannte Wartezeit erst aus; 1b-1b-2 gebaut
        2026-12-20: die Regel des Tors im Kern und seine Tabelle auf dem
        Gerät, noch ohne Leser; 1b-1b-3 gebaut 2026-12-20: jeder Aufruf
        eines Adapters setzt das Tor oder hebt es auf; 1b-1b-3b gebaut
        2026-12-20: ein Schrittlauf bringt die Antwort mit, deren Zeit er
        trägt, damit Exchange das ganze Postfach hält, G7; 1b-1b-4 gebaut
        2026-12-20: der Abgleich und das Nachladen der Ansichten warten,
        ein Abgleich von Hand und eine Kontoänderung fragen trotzdem, eine
        zurückgehaltene Runde zählt als ausgelastet; 1b-1b-5b gebaut
        2026-12-20: am Desktop kommen die Abschnitte einer wartenden Liste
        aus dem Zwischenspeicher; 1b-1b-5c gebaut 2026-12-20: am Handy
        erzwingt eine erteilte Kalenderberechtigung nur die Gerätekonten, das
        Beitreten zu einem Datensatz keines; 1b-1b-5a-1 gebaut 2026-12-21:
        die eigene Person und die Adresse eines Kontos auf dem Gerät
        gemerkt, ohne gemerkte Person wartet eine Ansicht und nur der
        Aufgaben-Editor und eine Statusänderung bei eingeschalteter
        Selbstzuweisung fragen, die Vorschläge für
        Antwortadressen nehmen für ein wartendes Konto die gemerkte Adresse
        und fragen es nur ohne eine; 1b-1b-5a-2 gebaut 2026-12-21: die
        Erinnerungen eines wartenden Kontos kommen aus dem Zwischenspeicher,
        auch nach einem Lesefehler ohne genannte Zeit (alles Toni
        2026-12-21). Die Kontaktsuche über alle Konten fragt weiter, denn sie
        startet der Nutzer, G14).
      - [x] Stufe 2: Fehler als Daten (`WriteError`, ABI 6) und der erste
        Schreibweg in `host-core`, für `update_task`. Zwölf PRs
        (DESIGN-write-operations.md §9.5): 2-1 `update_task` in `host-core`
        (gebaut 2026-12-19, `host_core::task_write`), 2-2 `WriteError` im Kern
        und über die Plugin-Grenze in vier Teilen (2-2a gebaut 2026-12-19:
        die Geräte reichen den Fehler des Kerns, wie er ist; 2-2b gebaut
        2026-12-19: ABI 6 trägt jeden Plugin-Fehler als JSON-Objekt; 2-2c
        gebaut 2026-12-19: Ablehnungen, Auslastung mit ihrer Reichweite und
        Wartezeiten sind Daten; 2-2d gebaut 2026-12-20: „zum Teil
        gespeichert“ und „nie losgeschickt“ sind Daten), 2-3 die Oberflächen
        lesen ihn, in sieben Teilen (2-3a bis 2-3g gebaut 2026-12-20: das
        Handy reicht jeden Fehler des Kerns weiter, Anmeldung und Suche
        kommen mit ihren Tatsachen an, die Bildschirme nehmen die geteilten
        Helfer, der Fehler reist als sein Objekt, eine Antwort aus einer
        Antwortdatei sagt einen Fehler des Anbieters in Worten, verlorene
        Vorkommen, eine Zone und eine zu große Datei sind Felder, ein
        gespeicherter Abruffehler behält keine Wartezeit).
      - [x] Stufen 3 bis 5: Geänderte und gelöschte Aufgaben warten, mit
        Liste, Zeilen, Ansagen, Senden im Hintergrund am Handy und den
        Schritten nach dem Abhaken (#358 bis #369, gemergt 2026-12-24).
      - [~] Stufe 6: Termine und Kontakte ändern und löschen. Gebaut:
        ein Schreibweg für beide Geräte (6-1), Vorbedingungen (6-2),
        Kontakte warten (6-3), Termine ohne Gäste warten (6-4), einzelne
        Vorkommen warten (6-5a), Besprechungen warten und fragen vor der Post
        (6-5b), Antworten auf Einladungen (6-5c).
      - [ ] Stufen 7 bis 10: Anlagen, zusammengesetzte Abläufe im Kern,
        Schrittläufe der Plugins, Meetings und Markierungen.
      - [ ] Ein „ausgelastet“, das ein Plugin in sich schluckt, erreicht
        das Tor nicht (1b-1b-3), und das Konto wird bis zu seiner nächsten
        Antwort weiter gefragt: Graphs Löschen nach einem gelungenen
        `/cancel`, die Kontaktsuche von Google und Graph mit einer
        antwortenden Quelle, das Kontaktfoto nach dem Anlegen (Google,
        Graph, Exchange), die Eingeladenen einer Besprechung bei Webex
        (`invitees_for`), bei Google das Aufräumen geänderter Vorkommen nach
        dem Ändern einer Serie, ein Teil, den die Kopie beim Verschieben ohne
        sich anlegt (`LeftOut`), bei
        CalDAV die Suche in den Adressbüchern, die eigene Adresse (auch bei
        Google und Graph), die Probe auf Einladungen
        (`Discovery::apply_scheduling`) und beim Umstellen eines per Datei
        eingeladenen Termins ETag und Gäste, bei Exchange die Kontaktsuche
        (Ordner und globale Adressliste), die Zonen des Servers, das Lesen vor
        dem Ändern eines einzelnen Termins, das Wegräumen der Anfrage beim
        Übernehmen einer Einladung und nach dem Wiederherstellen von
        Löschungen beim Ändern das Nachlesen der Serie,
        die Proben, das erneute Löschen und der ChangeKey, bei Todoist die
        Namen der Zugewiesenen. Mit Stufe 4 sollen sie ihre Zeit melden
        (DESIGN-write-operations.md §9.4.5a, 1b-1b).
      - [ ] Je Schreibart eine Funktion in `host-core` (Voraussetzung des
        Planers, §9.4.1): Aufgaben und Termine anlegen. Beide haben heute
        einen Desktop-Befehl und eine eigene Kopie in `cal-ffi` (etwa
        `create_task`) und kommen mit Stufe 7. Aufgaben ändern (2-1) und
        löschen (4-2), Termine ändern und löschen und alles, was an einem
        Kontakt geschrieben wird (6-1), sind erledigt.
    - [ ] **Warten auch beim Ändern an Ort und Stelle** (aus 265): Ändert ein
      Speichern Beginn, Zone oder Muster einer ganzen Exchange-Serie, löscht
      `restore_deletions` (253) danach jede Löschung einzeln, ohne Uhr und ohne
      Warte-Dialog. Die Oberfläche weiß vorher nicht sicher, ob das passiert.
      Zu entscheiden: Dialog bei jeder solchen Änderung, oder der Adapter
      meldet die Schritte.
    - [ ] **Geänderte Vorkommen in die neue Serie mitnehmen** (D8 der
      PR-8-Planung, eigene PRs): Ein einzeln geänderter Termin kommt in der
      neuen Serie zu seiner üblichen Zeit zurück; seine Änderung bleibt in
      der alten (oder geht mit ihr beim Verschieben). Seit PR 10a fragt
      Aperio vor dem Verschieben, Kopieren und Duplizieren; seit PR 10b
      nehmen iCloud und andere CalDAV-Kalender sie dabei mit, seit PR 10c
      Exchange und Google (einzeln nach dem Anlegen, ab heute). Offen:
      Microsoft 365 (`Provider::change_occurrence` für Graph, erst mit einem
      Konto zum Messen), und das Teilen, wo sie weiter ohne Frage zurückgehen.
      Live ungemessen: `UpdateItem` auf einen Termin einer eben angelegten
      Serie bei Exchange (auch einer, der auf einen Nachbarn fiele) und das
      `null` bei Google für eine Beschreibung oder einen Ort, den nur die
      Serie hat.
    - [ ] **Was ein verschobener oder kopierter Termin still verliert**: Die
      Farbe, die Aperio selbst zu einem Termin führt (Kalender ohne eigene
      Farben: Google, Exchange, Microsoft 365, iCloud), und der gemerkte
      Videokonferenz-Link gehen beim Verschieben über Dialog oder Ziehen
      nicht mit; der Editor nimmt beides mit. Gefunden bei der Planung von
      PR 10a. Die Farbe fehlt ebenso nach Duplizieren und Kopieren und nach
      dem Übertragen auf eine Gruppe, wo dabei ein neuer Termin entsteht
      (Prüfrunde zu Stufe 3-2). Statt in jeder Oberfläche `setEventColor`
      nachzurufen, soll der Host sie nach einem gelungenen Anlegen oder
      Verschieben selbst dem neuen Termin geben (`calendar_facts::give_colour`
      in beiden `create_event`); die Nachrufe der Editoren fallen dann weg.
      Dazu die eigene Farbe eines geänderten Vorkommens: Zieht seine Serie in
      einen Kalender, der Farben speichert, kommt es ohne sie an
      (`ReadHost::whole_series` färbt nur den Kopf).
    - [ ] **Ein Vorkommen, das der CalDAV-Leser nicht versteht**, steht nur im
      Protokoll: Die Rückfrage zählt es nicht, und die neue Serie hat dort
      den üblichen Termin.
    - [ ] **„Abgesagt“ ist im Editor und im Verschiebe-Dialog nicht zu
      sehen**: Nur die Ansichten nennen es.
    - [ ] **Verlorene Antwort auf die Einladung selbst**: Geht beim Anlegen in
      Schritten die Antwort auf die Einladungs-Anfrage verloren, nimmt Aperio
      die Serie zurück, obwohl die Einladung meist draußen ist. Seit PR 10a
      bleibt eine Serie nur stehen, wenn erst der Blick danach fehlt.
    - [ ] **Abgebrochene App mitten in den Löschungen**: Wird die App beendet
      oder von iOS angehalten, bevor die Löschungen fertig sind, steht die
      halb fertige neue Serie neben der ungekürzten alten, und keine
      Oberfläche weiß davon. Braucht ein Schreib-Journal.
    - 🚩 Wechsel ganztägig/Uhrzeit bei einer Serie, deren Zone einen anderen Tag
      zeigt als das Gerät (New York 20 Uhr = Berlin 2 Uhr): Die Regel wird auf
      der alten Uhr gelesen, der ganztägige Beginn auf den Tagen des Geräts; die
      neue Serie kann neben ihrer Regel beginnen. Selten, nicht behandelt.
    - 🚩 Ganztägige Serien bei Google und CalDAV: das Kürzen räumt die
      geänderten Vorkommen nach dem Schnitt nicht weg (die Adapter überspringen
      das für Tage), ein geänderter Tag steht dann doppelt — die Zeile des
      Kopfs und das Vorkommen der neuen Serie. Seit #99 auch ein Tag mit
      EXDATE und RECURRENCE-ID zugleich, den die neue Serie früher ausließ. Zu
      beheben beim Kürzen, nicht in der Tail-Regel (Exchange bräuchte sonst
      wieder beide Hälften ohne sein geändertes Vorkommen).
  - 🚩 **Weckerberechnung bei einem Ende vor dem Beginn** (124: jetzt nicht).
    `expand_on` nimmt bei einer Regel, die vor ihrem Beginn endet, weiter den
    Serienbeginn. Aperio schreibt solche Regeln nicht mehr, aber ein Enddatum,
    das als 23:59:59 UTC gespeichert ist (Aperio, Exchange, Graph), endet bei
    einem Abendtermin westlich von UTC vor seinem Beginn: in den Ansichten
    unsichtbar, und der Ersatz-Wecker ist seine einzige Spur. Erst diese
    Verankerung reparieren, dann die Weckerberechnung (nur für Termine:
    Aufgaben mit Enddatum brauchen den Ersatz).
  - 🚩 **Nebenfunde aus dem Entwurf zu 118** (unbearbeitet):
    - iOS-Gerätekalender: jedes Schreiben und Löschen nutzt `span:
      .thisEvent` (`IosDeviceEventStore.swift`), trifft bei einer Serie also nur
      das erste Vorkommen. Ungemessen.
    - Exchange: `EndDate` ist inklusive (Live-Test 8a, 2026-10-10). Ein
      Kürzen mit Uhrzeit ließ den Schnitttag deshalb doppelt stehen; die
      Korrektur ist gebaut (254, unten „Schnitttag doppelt“). Graph:
      ungemessen.
    - Mitziehen „nur dieses Vorkommen“ an Kopien: erst der Platz in der
      Serie, dann die Kopie (dieselbe Reihenfolge, die #92 in den Editoren
      umgedreht hat).
    - Das Handy überspringt beim Mitziehen keine Kopie einer fremden
      Einladung (`invitationLocked`, am Desktop schon).
    - Die Ansichten sagen Fehler roh an (`code: message`), der Editor in
      Worten. Beim Löschen von Terminen sagen Tag, Woche, Monat und Agenda
      sie seit #125 in Worten; offen sind Aufgaben (MonthView beim Ziehen
      auf einen Tag, BacklogRail beim Ziehen in den Rückstand, TaskView) und
      Kontakte (ContactsView).
    - Das Löschen im Desktop-Editor fragt `event.recurrence` ab, das eine
      Einzeländerung des Anbieters nicht hat.
  - 🚩 **Exchange-Ids ohne Änderungsmarke?** (119: als Recherche
    vorgemerkt, Reviews von #92/#93). Die Id eines Exchange-Termins enthält
    den ChangeKey (`encode_event_id`, `S:{id}|{ck}`), wechselt also mit
    jeder Änderung, auch in Outlook. Daraus folgen die Neuvergaben hinter
    #92, dem 58a-Bogen und den veralteten Schlüsseln auf anderen Geräten.
    Zu prüfen: nur per ItemId schlüsseln und den ChangeKey beim Schreiben
    frisch holen (wie schon bei Kalender-Ids und Ausnahmen), mit Migration
    der gespeicherten Schlüssel (private Erinnerungen, Gruppen, Farben,
    Besprechungen, Cache). Erst messen und entwerfen, dann entscheiden.
  - **Liegengebliebene leere Zeilen aufräumen**: jedes Exchange-Speichern
    eines Termins mit privaten Erinnerungen hinterlässt eine leere Zeile
    ohne Kennung. Wirkungslos, aber sie wächst. Kandidat: der Compactor
    entfernt sie jenseits von `gc_horizon`, wenn jedes Gerät sie gesehen hat.
  - **Reparatur bei Zwillingen** (`cal_core::plan_repairs`): benennt ein
    anderes Gerät einen Termin um und die Id wechselt, bevor dieses Gerät
    den Sync gelesen hat, passt die alte Kennung nur noch auf den Zwilling,
    und die Erinnerungen wandern dorthin. Vorschlag der Review: solange zwei
    Termine dieselbe Kennung tragen, keine speichern. Trifft auch Gruppen,
    Farben und Besprechungen.

  🚩 **Klang eines geänderten Vorkommens: Desktop und Handy uneins.** Die
  Erinnerungen einer Ausnahme suchen ihren Klang unter der Id der Ausnahme
  (`host-core/src/reminders.rs`). Das Handy speichert ihn dort, der Desktop
  unter der Serie (`EventDialog.tsx`, `seriesIdOf`). Ein am Desktop gewählter
  Klang erreicht die Ausnahme also nicht. Eine Regel festlegen, am besten im
  Kern (`sound.rs`: erst die Ausnahme, dann die Serie).
  🚩 **Offen aus PR 2:**
  - `EXDATE` einer Zeit-Serie wird weiter als UTC geschrieben, nicht mit
    `TZID`; nur die Ganztagsform ist jetzt richtig.
  - `respond_to_event` kennt nur die eine Adresse aus der Discovery, keine
    Aliase, und gibt das neue ETag nicht zurück. Deshalb braucht ein Speichern
    direkt nach dem Antworten einen frischen Stand: sonst meldet der Adapter
    einen Konflikt, weil die Antwort das ETag schon weitergedreht hat.
  - Ein CalDAV-Server ohne Terminplanung bleibt wie in #84: Der Editor sperrt
    nicht, und `plan_block` lehnt eine geänderte Gästeliste ab.
  - Auf einem farbfähigen Server versteckt der Editor die Farbe einer fremden
    Einladung, statt sie geräte-lokal zu halten.
  - `WKST` zählt nur in der einen Form, in der es die Wochen verschiebt.
  - Die Wiederholungs-Zusammenfassung erscheint auch im normalen Editor, wenn
    die gespeicherte Regel nicht die ist, die der Picker zurückbauen würde
    (87b, gebaut: `pickerMisreadsRule`). Die Bedienelemente selbst halten
    solche Regeln weiter nicht; wer eines anfasst, speichert die Regel des
    Pickers.
  - iOS-Volltastatur erreicht die schreibgeschützten Zeilen des Handys nicht;
    VoiceOver und TalkBack erreichen sie.
  ✓ **89a erledigt (2026-11-08):** Die Kotlin-Bindings
  (`mobile/modules/cal-ffi/android/src/main/java/uniffi/`) liegen nicht mehr im
  Repo und sind ignoriert, wie die Swift-Bindings. `mobile/scripts/kotlin-bindings.mjs`
  erzeugt sie aus `crates/cal-ffi` (`npm run bindings:android`);
  `check-ffi-bridges.mjs` erzeugt sie vor jeder Prüfung selbst (Entscheidung
  Toni; der CI-Job „FFI bridges“ baut dafür cal-ffi mit eigenem Cache),
  `--use-existing` liest die schon erzeugten. Der Android-Lauf erzeugt sie
  neben der Release-`.so`, nimmt sie am Ignore-Filter vorbei ins EAS-Archiv
  und prüft dort, dass sie drin sind.
  🚩 **Offen nach 79b** („nur dieser Termin" bleibt in seiner Serie):
  - **Exchange kann es, darf aber noch nicht.** `UpdateItem` gegen eine
    `OccurrenceItemId` macht aus jedem Vorkommen eine Ausnahme, aber
    `resolve_override_target` sucht eine `::rid::`-Kennung NUR unter den
    `ModifiedOccurrences` — ein noch nie geändertes Vorkommen gilt dort als
    „keine Ausnahme mehr" und wird abgelehnt. Deshalb meldet der EWS-Adapter
    `stores_occurrence_exceptions: false`, und Exchange löst weiter heraus. Die
    Index-Maschinerie steht nebenan in `delete_series_occurrence` (Kandidat aus
    der Regel, dann pro Index am Server geprüft, 6 Stunden Toleranz); sie muss
    für den Schreibweg eine `OccurrenceItemId` statt einer `ItemId` erzeugen.
    Eigener PR — und dort fällt auch 94 an: der stille Rückfall
    `detach_exception` darf nur bei einer ECHTEN Server-Ausnahme bleiben.
  - Microsoft 365 hat für eine Ausnahme gar keine Kennung im Adapter
    (`::rid::` kommt dort nicht vor) und meldet die Fähigkeit deshalb nicht.
  - Lokale Serien lösen weiter heraus (91): der lokale Speicher hat keine
    Ausnahme-Zeile.
  - Der Kalenderwechsel eines einzelnen Vorkommens bleibt ein Herauslösen, auch
    wo der Anbieter eine Ausnahme hielte — die Serie zieht ja nicht mit.
  - Die Mitnahme in eine Gruppe (`groupCarry`) legt weiterhin für jede Kopie
    einen eigenständigen Termin an; eine Ausnahme im Takt einer ANDEREN Serie
    wäre geraten, nicht gelesen.
  🚩 **Offen nach #84:**
  - Verschieben einer iCloud-Besprechung in einen anderen Kalender bleibt
    Anlegen und Löschen: Die Gäste bekommen eine Absage, die Kopie hat keine
    Gäste (81b). Richtiges Verschieben (WebDAV MOVE) erst nach einer Messung.
  - Ein CalDAV-Server ohne Terminplanung speichert neue Gäste nicht als Daten.
  - Der VTODO-Neubau in `tasks.rs` verwirft `ORGANIZER` und `ATTENDEE` ebenso.
  - Microsoft 365: dass Graph bei jeder Änderung und beim Löschen mailt, steht
    in Microsofts Doku; gemessen ist es nicht.
  - `SCHEDULE-AGENT` an der Zeile EINES Gastes (statt am Organisator oder an
    der eigenen) wird nicht gelesen: dann mailt der Server den anderen Gästen
    weiterhin, und der Satz gilt für sie. Ungemessen, bisher nie gesehen.
  - Eigenschaften, die Aperio nicht kennt, gehen beim Neubau eines Termins
    verloren; das gehört zu 58a. Live-Runde 6 nennt sie beim Namen: Ein
    Speichern der eigenen iCloud-Besprechung ersetzte
    `DTSTART;TZID=Europe/Berlin:20261109T160000` durch
    `DTSTART:20261109T150000Z` (derselbe Zeitpunkt, aber die `VTIMEZONE` ist
    weg — das ist 18a) und verwarf `TRANSP`, `X-APPLE-CREATOR-IDENTITY` und
    `X-APPLE-CREATOR-TEAM-IDENTITY`. Die Zone bleibt seit Schritt 3b von
    `DESIGN-event-time-zone.md` (2026-12-05): CalDAV schreibt `DTSTART;TZID`
    und `DTEND;TZID` mit ihrer `VTIMEZONE` auch bei Einzelterminen. Die drei
    Eigenschaften gehen weiter verloren.
  🚩 **Den Organisator zeigen** (73a), eigene Aufgabe: eine Zeile
  „Organisiert von …“ im Editor, die Suche über `$.organizer` und der
  Organisator in der Verfügbarkeitsprüfung. Seit PR #83 fragt die Prüfung ihn
  nicht mehr ab, weil er kein Gast mehr ist.
  🚩 Offen: Exchange-Aufgaben lesen ihre Wiederholung mit demselben Leser, aber
  ihre zwischengespeicherten Zeilen gibt READ_RULE nicht neu aus. Eine vor dem
  Fix gelesene Aufgabe kann deshalb „endlos“ bleiben, bis sich in ihrer Liste
  etwas ändert, und das nächste Speichern aus Aperio schriebe sie endlos
  zurück. Das gilt nur, falls Exchange `task:Recurrence` beim Auflisten
  überhaupt liefert, und das ist ungeprüft (`tasks.rs`). Abhilfe wäre, jede
  Aufgabenliste einmal neu zu lesen, etwa über eine Version im Aufgaben-Token.
  🚩 **Serien mit falschem Starttag** (231): Was Aperio vor 8a geschrieben hat,
  bleibt so. Einmal verschieben und Wochentag oder Tag in der Wiederholung
  neu wählen; eine wöchentliche Serie ohne gewählten Wochentag trägt in der
  Regel den Wochentag davor (für Montag: Sonntag), eine zweiwöchentliche kann
  eine Woche verrutscht sein.
  🚩 **Microsoft 365: wie Graph das Enddatum zählt** (Toni, 2026-11-21:
  messen, sobald ein Microsoft-Konto zum Testen da ist). Aperio nimmt an, dass
  Graph es wie Exchange als ganzen Tag auf der Uhr der Serie zählt. 107b geht
  ungemessen hinein (Stufe 12, Teil 3): Graph schreibt das Ende mit
  `written_end_day` und liest es mit `until_through` zurück. Zu messen: ob
  Graph `endDate` ganz auf der Uhr der Serie zählt, und ob POST und PATCH in
  `start.timeZone` und `recurrenceTimeZone` den IANA-Namen oder einen
  Windows-Namen zurückgeben. Seit 3c-2 (DESIGN-event-time-zone.md) liest
  `map_event` einen Windows-Namen als seine Zone, auch in `start.timeZone`,
  und das Ende auf ihrer Uhr. Wichtig wird es erst ganz, wenn der Adapter
  Serienköpfe liest; bis dahin schneidet Aperio keine Microsoft-365-Serie.
  🚩 **Microsoft 365: Wiederholungen am Wochentag messen** (gebaut
  2026-12-22 nach der Dokumentation, `crates/microsoft-patterns`): „jeden 2.
  Sonntag“ geht als `relativeMonthly` hinaus, eine Regel ohne Muster wird
  abgelehnt. Zu messen, sobald ein Microsoft-Konto zum Testen da ist: ob
  Graph `daysOfWeek` mit mehreren Tagen und `index` so zählt wie
  dokumentiert (der letzte Werktag, der letzte Tag des Monats), und was
  `absoluteMonthly` am 29. bis 31. in kurzen Monaten tut.
  🚩 **Microsoft 365: eine neue Serie mit gelöschten Terminen messen** (PR 9,
  gebaut 2026-12-22 nach der Dokumentation, `series_create.rs` in
  crates/adapter-microsoft-graph). Zu messen, sobald ein Microsoft-Konto zum
  Testen da ist, privat und geschäftlich:
  - Behält die Einladung am Ende (PATCH nur mit `attendees`) die Löschungen,
    und was bekommen die Eingeladenen: eine Mail, und fehlen darin die
    gelöschten Tage? Das ist der einzige Schritt, den andere Menschen sehen.
  - Findet `/instances` eine eben angelegte Serie sofort, und wie lang darf
    das Fenster sein?
  - Was antwortet Graph auf dasselbe Anlegen mit derselben `transactionId`,
    auch bei einem privaten Konto?
  - Was antwortet ein zweites DELETE desselben Vorkommens, und ein GET der
    gelöschten Serie?
  - Eine Serie mit 60 Löschungen: reichen 15 s?
  🚩 **Exchange: „monatlich am 31.“ trifft auch die kurzen Monate.** Exchange
  nimmt dort den letzten Tag, eine RRULE lässt den Monat aus. Aperio schreibt
  das Muster trotzdem und zeigt danach andere Tage als Outlook; mit einer
  Anzahl endet die Serie auch früher. Zu entscheiden: solche Serien aus
  Exchange als „am letzten Tag“ lesen, beim Speichern fragen, oder so lassen.
  🚩 **Wiederholungsfeld nennt den Wochentag des Datums, nicht den der
  Regel.** Wer „am fünften Sonntag“ wählt und danach das Datum auf den
  zweiten Sonntag stellt, liest „am zweiten Sonntag“, gespeichert wird der
  fünfte. Das gilt für jeden Kalender und beide Editoren (`monthlyOptionKey`
  kennt nur „n-ter“ und „letzter“). Die gewählte Option sollte ihren Namen
  aus der Regel bekommen und die zum Datum passende daneben stehen.
  🚩 **Exchange-Aufgaben: „alle zwei Jahre“ wird „jedes Jahr“.** Das
  Jahresmuster von Exchange hat kein Intervall, und der Aufgaben-Editor
  bietet es dort nicht an. Eine Aufgabe, die mit so einer Wiederholung aus
  einer anderen Liste kommt, wiederholt sich danach still jedes Jahr
  (`ews_recurrence_xml` in crates/adapter-ews/src/tasks.rs). Entweder
  ablehnen wie bei Terminen (`rule-not-storable`, eigener Satz für
  Aufgaben) oder die Regel in den Aperio-Extras mitnehmen; dann muss auch
  Aperio die nächste Aufgabe anlegen.
  🚩 **Zonen-Picker und dieselbe Uhrzeit** (Stufen 11 und 12): Paris statt
  Berlin heißt bei Exchange „Romance Standard Time“ statt „W. Europe Standard
  Time“ und zählt deshalb als andere Uhr: Aperio schreibt Beginn und Ende
  neu und fragt an einer Serie mit einzeln geänderten Vorkommen vorher (247).
  Vor dem Picker messen, ob eine andere Windows-Zone allein die Ausnahmen
  behält; dann Uhren nach ihrem Versatz vergleichen statt nach ihrer Kennung.
  🚩 **Exchange: behaltene Einladung aus einer Datei** (Stufe 2g-2a): Der
  Kern prüft ihre Zone beim Anlegen gegen die Zonen, die der Kalender nennt
  (bei Exchange die mit einer Windows-Zone). Exchange legt sie aber als
  iCalendar mit eigener `VTIMEZONE` an (`kept_invitation::create`) und könnte
  jede Zone behalten. Prüfen, ob der Kalender für diesen Weg alle Zonen
  nennen soll, statt eine solche Einladung in einen anderen Kalender zu
  schicken.
  🚩 **Open-Source-Hinweise** in der Desktop- und der Handy-App (40a): CLDR und
  die eingebauten ICU4X-Bibliotheken nennen.
  🚩 **Wenn der EWS-Adapter das Repository verlässt,** müssen `cldr/`, die
  erzeugte Tabelle und `cargo xtask windows-zones` mitgehen. Sonst fällt die
  Prüfung still weg.
- [ ] Schritt 3: Darstellung (`dayGridLayout`, `titleSuggestions`,
  `eventDateTime`, `taskRecurrence`, `quickDates`, `eventKey`) bleibt pro
  Oberfläche und darf auseinanderlaufen.


---

## 🟠 B. Teilweise umgesetzt / kleinere Lücken

### B3 · Sync-Restpunkte (§19) `[~]` (Toggle-UI bewusst zurückgestellt)
- [ ] Per-Einstellung-Sync-Umschalter-UI im `SyncPanel` (§19.2.1; Backend hat eine feste `SYNC_WHITELIST`) — **bewusst zurückgestellt** (auf Wunsch).
- [~] Schnappschuss nennt seine Ereignisse, jedes Gerät holt einmal nach (DESIGN-sync-snapshot-coverage.md, Toni 2026-10-27/30, Laptop übersprang eine gewachsene Desktop-Sitzung). PR #130 gemergt (3e2db8cc, 2026-10-31, Version 0.2.0, Sync-Format 2), ohne Live-Test auf Tonis Wunsch. Offen:
  ↳ Sobald ein Gerät Tastenkürzel-Ereignisse schreibt (`shortcut.*`, noch ohne Anwender): Sie gelten als nicht gehalten, halten jede Datei mit ihnen fest und verhindern Kennungen im Schnappschuss. Dann Anwender bauen oder sie als gehalten zählen.
  ↳ Grenzen: Eine Löschung, deren Datei schon aufgeräumt ist, lässt sich nicht nachholen. Eine Zeile ohne bekannte Zeit (Uhr erst ab diesem Update, kein `updated_at`) nimmt eine nie angewendete ältere Änderung noch an — auch aus einer Datei, die ein 0.1.0-Build nach dem Aufräumen erneut hochgeladen hat (Prüfrunde 4: die Regel „älter als `gc_horizon` gilt als gehalten“ verwarf gewöhnliche Änderungen und entfiel).
  ↳ Mehr als 256 Dateien im Sync-Ordner: Die ältesten fallen aus den gemerkten Längen und werden jede Runde neu geholt (richtig, aber Bandbreite). Bei Bedarf Längen nach Auflistung statt nach Anzahl kappen.
  ↳ Eine einzige unlesbare Datei (Lesefehler, oder unter E2E eine nicht entschlüsselbare) lässt den ganzen Abruf scheitern: Beitritt und Wiederaufnahme schlagen fehl, das Nachholen versucht es stündlich. Adapter sollten so eine Datei mit Warnung überspringen und benennen (Prüfrunde 2, U5).
  ↳ Termine und Aufgaben schicken in `*.updated` die ganze Zeile. Ein Gerät mit veraltetem Stand, das eine Zeile bearbeitet, schreibt deren alte Felder als neuer zurück, überall (der Laptop seit dem 27.10. womöglich). Abhilfe: nur geänderte Felder senden (Prüfrunde 2, U9). Auf dem Laptop prüfen.
  ↳ Ein Ereignis, das nie angewendet werden kann (z. B. Aufgabe in einer inzwischen gelöschten Liste), wird nie als angewendet vermerkt: Seine Datei bleibt für immer, und das Gerät nennt keine Kennungen mehr (Prüfrunde 2, K4). Dauerhafte Fehler nach einigen Versuchen als gehalten führen?
  ↳ Version 0.2.0, Sync-Format 2: Schon der erste Eintrag eines 0.2.0-Geräts in meta.json sperrt 0.1.0 aus („Update nötig“). Ein ausgesperrter 0.1.0-Build kann aber noch von Hand kompaktieren und löscht dabei nach Namen; dort nicht mehr kompaktieren, alle Geräte aktualisieren.
  ↳ Prüfrunde 5, Grenzen: Fehlt die Datei der letzten Verschiebung einer fehlenden Aufgabe oder eines Termins, entscheidet beim Nachholen der Behälter einer älteren Änderung. Eine Aufgabe, selbst gelöscht, deren Liste danach gelöscht wurde, gilt als mitgenommen; eine nie angewendete Verschiebung legt sie wieder an.
  ↳ Verschlüsselung, Gegenrichtung (vor diesem PR schon so): Ein Gerät mit E2E in einem Datensatz, den ein anderes wieder unverschlüsselt gemacht hat, lädt Verschlüsseltes hinein, und während des Einschaltens kann ein unverschlüsseltes Gerät noch einen lesbaren Schnappschuss schreiben. Braucht eine eigene Meldung in beiden Oberflächen (neu beitreten oder E2E ausschalten).
  ↳ „Neu beginnen“ auf einem Gerät: Ein anderes, das weiterläuft, steht nicht im neuen Datensatz und lädt seine laufende Datei mit den alten Ereignissen hinein. Abhilfe: eine Datensatz-Kennung in meta.json, bei Abweichung nichts hochladen bis zum Neubeitritt.
  ↳ 0.1.0-Builds laden nach der Aussperrung über ihren schnellen Push weiter hoch (der prüft dort nichts), bis sie aktualisiert sind.
  ↳ Prüfrunde 6, Grenzen: Ein vergessenes Gerät (aus der Geräteliste entfernt), das zurückkommt, nennt seine ausstehenden Dateien erst wieder, wenn es sich meldet; was ein Compactor dazwischen löschte, lädt es ganz hoch. Ein Gerät, das als erste 0.2.0-Tat neu beitritt, ordnet seine 0.1.0-Reste nicht und lädt sie ganz hoch. 0.1.0 schrieb `sync.lastSuccessfulRound` auch nach einem einzelnen gescheiterten Push: Was dort nie hochging, gilt als oben. Das Umschalten der Verschlüsselung schreibt die Dateien neu, die es zu Beginn auflistete, auch eine, die ein Compactor inzwischen löschte.
  ↳ Prüfrunde 7, Grenzen: Ein 0.1.0-Verdichten, das beim Aussperren schon läuft, kann noch nach Namen löschen, was dieser Build danach ganz hochlädt. Die Reste-Prüfung listet den Sync-Speicher einmal; bei den meisten Speichern holt das jede Datei (die erste Runde nach dem Update dauert darum länger). Ein als veraltet markiertes Gerät pusht weiter wie bisher; nur seine Markierung bleibt, bis die Wiederaufnahme den Schnappschuss geholt hat (es verdichtet aber nicht).
  ↳ Prüfrunde 8, Grenze: Scheitert beim Ordnen eines 0.1.0-Rests das Löschen und auch das Leeren, kann jeder spätere App-Start seinen Rest noch einmal hochladen (dieselben Ereignisse doppelt, harmlos).
  ↳ Prüfrunde 14, Grenzen: Eine Datei, die ein früherer Build beschädigt hochlud (E2E an), liest ein Gerät, das ihre Länge schon kennt, nicht neu: Die ganzen Zeilen sind kürzer als sie. Eine fertige ausstehende Datei ohne eine ganze Zeile bleibt in `pending/`. „Fortfahren“ wartet bis zu zehn Minuten auf eine laufende Runde, sonst meldet es, dass schon synchronisiert wird.
  ↳ Prüfrunde 13: keine neuen Grenzen.
  ↳ Prüfrunde 12: keine neuen Grenzen; Zugänge werden beim Beitritt nach dem E2E des Datensatzes gewogen (von mir entschieden).
  ↳ Prüfrunde 11, Grenzen: Ist die eingefrorene Grenze der Reste beschädigt, gilt keine Runde von 0.1.0 als bekannt: Seine Reste gehen ganz hoch, auch Zeilen, die ein Aufräumen schon gelöscht hatte. Bei einer lesbaren, aber gekürzten eigenen Fernkopie gilt eine fehlende Zeile aus den letzten zehn Minuten vor der letzten 0.1.0-Runde als nie hochgeladen.
  ↳ Prüfrunde 10, Grenzen: Eine Änderung, die 0.1.0 in seiner letzten Runde nach deren Push schrieb, gilt beim Beitritt und bei der Wiederaufnahme als oben, wenn der Sync-Speicher die Datei nicht mehr hat (die anderen Geräte übernehmen sie mit dem Rest, dieses Gerät nicht). Eine ausstehende Datei, die sich dauerhaft nicht lesen lässt (Zugriffsrechte), hält Beitritt und Wiederaufnahme auf, bis sie lesbar ist oder entfernt wird; das Protokoll nennt sie.
  ↳ Prüfrunde 9, Grenze: Was 0.1.0 nach seiner letzten erfolgreichen Runde noch per Push hochschob (der Push beim Beenden, auf dem Handy der nach jeder Änderung), gilt beim Beitritt und bei der Wiederaufnahme nicht als oben: Auf einer Zeile ohne bekannte Zeit gewinnt es über den Schnappschuss, während die anderen Geräte es schon übernommen und überholt haben.
  ↳ Lokale Termine und Kalender werden beim Start nicht ins Protokoll nachgetragen (anders als Aufgaben, Konten, Einstellungen): Was vor dem Beitritt da war, erreicht die anderen Geräte nie. Eigener Befund, prüfen.
- [ ] Ersteinrichtung: Dropbox und Google als Sync-Ziel scheitern im Formular (gefunden bei Paket C der Aufräumrunde, 2026-12-17, schon vorher so). Die Liste bietet jede Art mit Sync-Fähigkeit an. Google lehnt `connect` als unbekannte Art ab, und Dropbox bekommt im Formular nie ein Anmelde-Token, sodass die Prüfung der Verbindung scheitert. Entweder beide aus der Liste nehmen oder über die Konto-Anmeldung führen und danach das Konto wählen (wie die Sync-Einstellungen).
- [ ] Ordner des eingebauten Speichers setzen oder ändern (gefunden bei Paket C der Aufräumrunde, 2026-12-17, schon vorher so): Den Ordner setzt nur der Ersteinrichtungs-Assistent. Wer ihn dort nicht gesetzt hat, bekommt in der Kontenauswahl beim eingebauten Speicher nur „kein Ordner“, und ändern lässt sich ein gesetzter Ordner nirgends; die Kontenliste bearbeitet den eingebauten Speicher nicht. Trennen behält den Ordner (seit Paket C). Ein Gerät, das die August-Übernahme auf eine eigene Ordner-Zeile zeigen ließ, verliert diesen Ordner aber beim Trennen mit der Zeile (wie vorher) und kann danach ebenfalls keinen setzen. Ein Ordner-Feld in der Kontenauswahl, beide Oberflächen.
### B4 · Mini-Kalender-Sidebar-Widget (§5.3) `[ ]`
- [ ] Optionales, ein-/ausblendbares Datums-Widget für schnelle Navigation in der Sidebar.

### B6 · Anhang-Suche (§13.1) `[ ]` — nur falls Anhänge überhaupt Feature werden
- [ ] `attachments`-Feld am Event-Model + `attachments`-Spalte in `events_fts` + Trigger.

### B7 · Erinnerungs-Feinheiten (§14) `[~]`
- [~] E-Mail-Reminder: UI-Option + (Adapter-)Versand — lokaler Scheduler überspringt sie derzeit bewusst.  
  ↳ Adapter-Hälfte für Google + CalDAV FERTIG (round-trippt als providereigener E-Mail-Alarm — Aperio verschickt selbst nie Mail, genau wie §14 es verlangt). Die UI-Option fehlt auf beiden Oberflächen.
- [ ] **Aus Dateien eingelesene iPhone-Termine tragen eine Erinnerung von
  1976.** Aus dem Code gelesen (2026-11-08), nicht ausprobiert. Bis zum Fix
  für Apples stummen Hinweis las der Datei-Import (I4)
  Apples `ACTION:NONE`-Hinweis als feste Erinnerung am 1. April 1976 und
  legte sie im Zielkalender an: in einem lokalen Kalender als Erinnerung
  der Zeile (kein Zwischenspeicher, Migration 0050 erreicht sie nicht), bei
  iCloud als echten Hinweis, den das iPhone „Zum Ereigniszeitpunkt“ zeigt
  (Letzteres heilt beim nächsten Speichern). Klingeln kann die Erinnerung in
  Aperio nicht, der Editor zeigt sie aber. Zu tun, falls es solche Termine
  gibt: lokale Erinnerungen genau zu diesem Zeitpunkt einmal entfernen.
- [ ] **Apples stummer Hinweis: was offen blieb** (Live-Test 2026-11-08,
  Entscheidungen Toni). Aperio schreibt ihn nur bei iCloud; ein iPhone an
  einem anderen CalDAV-Server legt seinen Standard weiter dazu. Ein
  gelöschter Einzeltermin und die Antwort auf eine Einladung schreiben ihn
  nicht dazu (sie ändern weder Hinweise noch Inhalt). Bestehende Termine
  heilen erst beim nächsten Speichern, eine einmalige Reparatur im
  Hintergrund gibt es nicht.
- [ ] **Editoren bieten an, was verloren geht.** Relative
  Aufgaben-Erinnerungen überleben nur bei lokalen Listen: Exchange schreibt
  nur die erste feste Erinnerung oder „Bei Fälligkeit“ (221, relativ 0; seit
  2026-11-08 als Erinnerung ohne eigenen Zeitpunkt), CalDAV-Aufgaben,
  Google Tasks, Vikunja, Todoist und die iPhone-Erinnerungen (Gerätekonto)
  gar keine. „Nach Fälligkeit“ (222) zeigen beide Editoren, bieten es
  aber nicht neu an, weil eine Aufgabenliste keine Fähigkeit dafür nennt; die
  lokale Liste könnte es speichern. Beide
  Aufgaben-Editoren bieten trotzdem jede Art an, auch „Beim nächsten
  App-Start nach Fälligkeit“ (`allowAppStart` gilt dort, weil nicht gesetzt).
  Der Termin-Editor folgt der Regel „nichts anbieten, was still bleibt“ bisher
  nur für diese Art (`allowAppStart={targetIsLocal}`), und auch das nur am
  Desktop: Das Handy bietet „Beim nächsten App-Start“ für jede Aufgabenliste
  an (seit 2026-11-08 löst es sie beim Öffnen auch aus). In
  einer externen Aufgabenliste klingelt sie nirgends: Kein Adapter schreibt
  diese Art, und der Desktop sammelt sie nur aus Aperios lokalem Speicher. Bei Google kommt eine feste Uhrzeit „An diesem Termin“ nicht an:
  Der Adapter verwirft sie, und bleibt keine Erinnerung übrig, hat der Termin
  bei Google keine (seit TODO B7 222; vorher galten dann die
  Standard-Erinnerungen des Google-Kalenders, eine Erinnerung, die niemand
  gesetzt hatte). Bei Exchange und Microsoft 365
  kommt ebenfalls keine feste Uhrzeit an und von mehreren Erinnerungen „Vor
  Beginn“ und „Zu Beginn“ nur die erste. Bei Gerätekalendern bietet das Handy Erinnerungen
  an, die der Adapter verwirft und der Planer überspringt. Beide Editoren
  sollten nach der Fähigkeit des Kalenders oder der Liste nur anbieten, was
  ankommt, oder es sagen.
- [ ] **macOS: „Systemsound“ ist dort ebenfalls stumm.** Aus dem Code
  gelesen: `notify-rust` reicht den Ton-Namen an `mac-notification-sys`
  weiter, und ohne Namen geht ein leerer Ton hinaus. Den Standardton spielt
  macOS nur für den exakten Namen `"NSUserNotificationDefaultSoundName"`.
  Aperio setzt einen Namen nur unter Windows (`SYSTEM_SOUND` in
  `src-tauri/src/os_notification.rs`); betroffen sind Erinnerungen,
  Tagesstart und Sync-Konflikte. Zu tun: `SYSTEM_SOUND` unter macOS auf diesen
  Namen setzen. Ohne Mac noch nicht geändert.

---

### B10 · iOS: VoiceOver tippte durch die Tab-Leiste (159) `[ ]`

🚩 **Offen:** Auf dem iPad ab iPadOS 18 sitzt die Leiste in normaler Breite
oben. Das untere Polster kostet dort jetzt auf jeder Tab-Seite einen festen
leeren Streifen von 56 bis 76 pt; das alte war nur Leerraum am Listenende.
Braucht die Lage der Leiste (oben oder unten), die die Bibliothek nicht meldet.

### B11 · Titel-Vorschlag: der Kalender, den er nennt (160, 161) `[ ]`

🚩 **Offen:** Fehlt der Behälter des Vorschlags nur in einer noch
unvollständigen Auswahl, bleibt die erste Ablehnung stehen (der Riegel
`prefillApplied`). Bei Toni nicht der Fall.

### B13 · Abhaken am Handy wartet auf den Erinnerungs-Durchlauf (218-220) `[ ]`

Gemeldet am 2026-10-06: Eine Vikunja-Aufgabe per Rotor-Aktion als erledigt zu
markieren, dauerte am iPhone über eine Sekunde bis zur Ansage, laut Toni beim
zweiten von zwei Abhaken, einer wiederkehrenden Aufgabe. Laut Protokoll dauert
das Schreiben selbst etwa 0,2 s bei einer einmaligen Aufgabe (PATCH,
`PUT assignees/bulk`, dann `GET /tasks/{id}`, mit dem `reconcile_parent` die
Eltern-Beziehung liest) und etwa 0,4 s bei einer wiederkehrenden (dazu die
nächste Runde anlegen und in ihre Kanban-Spalte legen). Auf dieses Schreiben
wartet die Ansage bewusst, sie ist nicht optimistisch.

Der Rest war Warten in der Schlange. `upcomingRemindersJson`, der
Erinnerungs-Durchlauf, läuft auf der gemeinsamen seriellen
Standard-Warteschlange von Expo (`CalFfiModule.swift` und `.kt`, ohne
`runOnQueue`). Er
liest live alle Konten, meist in 3,4 bis 4 s, einmal in 5,2 s. Solange er
läuft, warten `updateTaskJson` und die Einstellungs-Lesungen, die das Abhaken
vor dem Schreiben macht. Den Durchlauf, auf den das zweite Abhaken wartete
(09:33:57 bis 09:34:01 UTC, 4,0 s), hatte das erste Abhaken selbst ausgelöst:
Nach dem Schreiben lädt die Liste neu, `cacheObserver.ts` fasst die
Cache-Meldungen 700 ms zusammen und ruft dann `refreshRemindersSoon` auf. Das
startet seine 2,5 s bei jedem Aufruf neu und verschiebt so den früheren Aufruf
aus `scheduleBackgroundPush`; der Durchlauf begann etwa 3,8 s nach dem
Schreiben. Das PATCH des zweiten Abhakens kam 32 ms nach der letzten Antwort
dieses Durchlaufs. Die Aufteilung der Warteschlangen (49f7a9c) hatte diese
Funktion ausgelassen. Der Desktop ist nicht betroffen (eigener
tokio-Arbeiter). Die Lücke von etwa 0,9 s nach dem Nachladen der Liste ist
gewollt (dieselben 700 ms) und kommt nach der Ansage.

- [ ] **220 · Nur Geändertes senden.** `TasksFeature::update_task`
  (`cal-core`) bekommt die vorige Zeile als optionalen, allgemeinen Parameter;
  beide Hosts lesen sie vor jedem Schreiben aus dem Cache und geben sie mit.
  Der Host-Kern liest die Zeile vor jeder Änderung einer externen Aufgabe schon
  einzeln aus dem Cache (`Operations::brought_up`) und übernimmt von dort alles,
  was das Speichern nicht geändert hat, samt Id und Fassung. Den Weg für die
  mitgegebene Zeile gibt es dort schon (`TaskSave::before`), noch gibt sie keine
  Oberfläche mit. Beim Erledigen einer wiederkehrenden Aufgabe liest er die ganze
  Liste (`Operations::still_missing`).
  Jeder Adapter darf damit nur senden, was sich geändert hat.
  Vikunja spart so `PUT assignees/bulk` und den `GET /tasks/{id}` für
  `reconcile_parent`, wenn Zuweisungen und Eltern gleich bleiben: zwei
  Anfragen weniger je Änderung, auf Desktop und Handy, am iPhone gemessen
  etwa 90 ms. Gewollte Verhaltensänderung: Hat ein anderes Gerät Zuweisungen
  oder Eltern seit dem letzten Laden geändert, überschreibt Aperio das nicht
  mehr mit seinem alten Stand. Berührt `cal-core`, die Plugin-Schnittstelle,
  alle Adapter (Standard: den Parameter nicht beachten) und beide Hosts.

  Bis dahin liest der stille Tagesstart (Übertrag, Anheften) jede Aufgabe
  vor ihrem Schreiben frisch, am Desktop über das Backend (lokal aus der
  Datenbank, sonst aus der Kopie ihrer Liste), am Handy über die Brücke, und
  lässt sie liegen, wenn sich Tag, Frist oder Status seit dem
  Plan geändert haben (#324). Eine andere Änderung, die zwischen diesem
  Lesen und dem Schreiben gespeichert wird, kann er noch überschreiben. Bei
  einer Liste eines Anbieters stößt das frische Lesen nach jedem Schreiben
  ein Neuladen der ganzen Liste an, weil das Schreiben ihre Kopie ungültig
  macht: eine Anfrage mehr je Aufgabe. Liest der Kern selbst (Stufe 2,
  ein Schreibweg), liest er die Aufgabe aus der Kopie, ohne neu zu laden.
  Dabei liest er eine Exchange-Aufgabe über ihre Kennung ohne ChangeKey:
  Heute sucht das frische Lesen nach der ganzen Kennung (`item|ChangeKey`),
  und hat jemand die Aufgabe inzwischen anderswo geändert (Outlook, OWA, das
  Handy), hält die Kopie einen neuen ChangeKey; das Lesen findet sie nicht
  und der Tagesstart lässt sie wortlos liegen, auf beiden Geräten. Ebenso
  fragt das Rückgängig des Desktops nicht, ob ein Dialog die Aufgabe offen
  hat; ein Editor, der sie vor dem Rückgängig geöffnet hat, setzt beim
  Speichern den alten Tag wieder (wie bei jedem Schreiben im Hintergrund
  unter einem offenen Editor).

  Die Plugin-Schnittstelle ist der eigentliche Weg. Die Hosts rufen nur die
  beiden eingebauten Aufgaben-Adapter direkt auf, den lokalen Speicher
  (`adapter-local`) und den Geräte-Adapter. Jeder andere Aufgaben-Adapter,
  Vikunja eingeschlossen, wird nur über die Plugin-Schnittstelle erreicht, und
  heute geht dort ein nacktes `Task` hinüber (Shim in `plugin-core`,
  `ffi_update_task` der fünf Aufgaben-Plugins: CalDAV, EWS, Google, Todoist,
  Vikunja). Ohne neue Argumentform oder eigenen Eintrag in der
  Vtable käme die vorige Zeile dort nie an; dazu gehört die Frage nach der
  ABI-Version (`ABI_VERSION` und `ABI_VERSION_MIN` heute beide 7).

🚩 **Offen:** Ein späterer Durchlauf, nach dem zweiten Abhaken, stand 17 s
still („error decoding response body“, 09:34:25 UTC). In dieser Zeit schwieg
das Protokoll ganz; danach waren alle Verbindungen tot, auch die zu Servern,
die der Durchlauf gerade nicht nutzte, genau wie nach den Rückkehren aus dem
Hintergrund um 08:36:45, 09:05:04 und 09:33:22 UTC. Vermutlich war die App im
Hintergrund und iOS hat die Verbindungen geschlossen. Der Vikunja-Server hatte
nach 51 ms die Kopfzeilen geschickt; der Rumpf kam nicht mehr an, daher
„error decoding response body“. Offen ist nur, ob so ein Abbruch auch im
Vordergrund vorkommt. Nach einer Rückkehr läuft zuerst der unterbrochene
Durchlauf zu Ende (um 09:33:22 noch 4,2 s); bis 218 wartet ein Schreiben in
dieser Zeit darauf, danach nur noch der Durchlauf.

### B14 · Folgeaufgaben aus Prüfungen und Nebenbefunden `[ ]`

Folgeaufgaben aus Prüfungen und Nebenbefunden. Bis 2026-10-15 lagen sie als
Vorschläge in Claude Code, die mit dem Screenreader kaum erreichbar sind und
von denen der 21. aus der Liste fällt. Seitdem stehen alle hier (Toni,
2026-10-15). Jeder Punkt wurde am 2026-10-15 gegen main geprüft; erledigte
Vorschläge sind nicht aufgenommen.

- [ ] **Beim Verschieben abgehakt: keine nächste Runde** (Nebenbefund aus
      Stufe 5-1 der ausstehenden Änderungen, geprüft 2026-12-23): Hakst du im
      Editor eine wiederkehrende Aufgabe ab und wählst im selben Speichern eine
      andere Liste, und eine der beiden liegt bei einem Anbieter, kommt die
      Aufgabe dort erledigt an, aber die nächste Runde oder der Eintrag unter
      „Erledigt“ entsteht nicht (`move_across` in
      crates/host-core/src/task_write.rs). Zwischen zwei lokalen Listen geht es.
      Nach dem Anlegen der Kopie dasselbe anlegen wie nach einem Abhaken an Ort
      und Stelle (`cal_core::follows_completion`).

- [ ] **Google: Eine Kontaktgruppe zu speichern entfernt Mitglieder ohne
      E-Mail-Adresse** (Nebenbefund aus Stufe 6-2c der ausstehenden
      Änderungen, geprüft 2026-12-23): Aperio zeigt in einer Gruppe nur
      Personen mit Adresse. Beim Speichern vergleicht `update_contact_group`
      (crates/adapter-google/src/contacts.rs) die gezeigten Mitglieder mit
      denen bei Google und nimmt alle übrigen heraus, auch wenn du nur den
      Namen geändert hast. Haben zwei Kontakte dieselbe Adresse, kann statt
      des einen der andere in der Gruppe landen. Vorschlag: Mitglieder nur
      anfassen, wenn die Liste geändert wurde, und nur die herausnehmen, die
      Aperio gezeigt hatte.

- [ ] **Wiederkehrende Aufgabe: vom eigentlichen Tag aus weiterzählen**
      (Prüfrunden 2 und 3 der Stufe 5, geprüft 2026-12-23): Der nächste
      Durchgang zählt ab dem Tag, auf dem die Aufgabe gerade geplant ist, nicht
      ab dem, für den der Durchgang gedacht war (`next_turn` in
      crates/cal-core/src/spawn.rs). Den hält heute niemand fest, und aus Plan,
      Frist und Regel lässt er sich nicht immer erraten. Die Folgen, wenn der
      Tagesstart die Aufgabe überträgt, sie an ihre Frist heftet oder jemand sie
      zieht:
      - Alle zwei Wochen freitags, auf Montag übertragen und dort abgehakt:
        Sie kommt schon am Freitag darauf wieder und läuft danach in den
        anderen Wochen.
      - Monatlich am 28., auf den 1. übertragen: Ein Monat fällt aus.
      - Montags, auf den Sonntag davor gezogen und dort abgehakt: Sie kommt am
        Montag gleich wieder, nur eine Frist steht schon auf der nächsten
        Woche. Von da an liegt die Frist eine Woche zu weit hinter der
        Planung, und jedes weitere Mal legt eine Woche dazu.
      - Nennt die Regel keinen Wochentag oder Monatstag, läuft die ganze Serie
        ab dem neuen Tag weiter.
      - Nennt sie den Tag der Frist statt den der Planung (geplant Mittwoch,
        fällig jeden Freitag), kommt die nächste Planung zu früh.
      Vorschlag: den eigentlichen Tag des Durchgangs an der Aufgabe merken
      (gesetzt beim Anlegen der Runde, geändert nur im Editor) und von ihm aus
      rechnen, auch in `comes_to` (operation.rs) und in der Vorschau des
      Kalenders (task_occurrences.rs), sonst zeigen beide andere Tage.

- [ ] **Zweimal ohne Verbindung abgehakt und wieder geöffnet: Das letzte Öffnen
      geht verloren** (Prüfrunde 5 der Stufe 5, gelesen 2026-12-23): Kam ein
      Abhaken an, aber die Antwort ging verloren, und du öffnest die Aufgabe
      wieder, verwirfst in der Liste das unklare Abhaken, hakst noch einmal ab
      und öffnest noch einmal, bevor Aperio nachsehen konnte, bleibt die
      Aufgabe beim Anbieter erledigt und der nächste Durchgang entsteht
      (`keep` in crates/host-core/src/operations.rs verrechnet das zweite
      Abhaken mit dem Öffnen davor). Das Öffnen müsste bleiben, solange das
      verworfene Abhaken noch nachgesehen wird.

- [ ] **Serie, die woanders geändert wurde, seit die Ansicht sie las, über den
      Editor in einen anderen Kalender** (Prüfrunde 3 von #356, geprüft
      2026-12-23): Die Rückfrage liest die Serie frisch vom Anbieter, das
      Speichern rechnet zum Teil mit dem Stand, den der Editor geöffnet hat.
      Zwei seltene Folgen (`prepareSavedMove` in shared/writtenAnew.ts):
      Wurde die Serie woanders auf eine frühere Zeit verschoben und du wählst
      auf ihrem ersten Termin „Diesen und alle folgenden“, geht die ganze
      Serie ohne Rückfrage hinüber, und ihre einzeln geänderten Termine
      fehlen. Bekam sie woanders eine andere Regel, zählt die Rückfrage am
      Desktop nach der alten. Beide Male das Speichern und die Rückfrage aus
      derselben gelesenen Serie rechnen lassen.

- [ ] **Ganztägige Serie, die an einem Tag ohne Mitternacht beginnt**
      (Prüfrunde 2 von #356, geprüft 2026-12-23): In Kairo oder Santiago
      überspringt die Uhr an einem Tag im Jahr die Mitternacht; so ein Tag
      beginnt um 01:00. Beginnt eine ganztägige Serie genau dort, zeigen die
      Ansichten jeden ihrer Termine ab 01:00, und „nur dieser Termin“ wird auf
      CalDAV abgelehnt (`mint_recurrence_id` in
      crates/ical-mapping/src/mapping.rs verlangt den Anfang des Tages).
      Ganztägige Serien von der Mitternacht der Uhr aus ausrollen, in den
      Ansichten und bei den Erinnerungen. Bei Google und Microsoft 365 steht
      ein ganztägiger Termin an so einem Tag außerdem am Tag davor:
      `local_midnight` (crates/adapter-google/src/mapping.rs) und
      `to_all_day_boundary` (crates/adapter-microsoft-graph/src/mapping.rs)
      nehmen dort die Mitternacht von UTC, statt wie die anderen
      `WallPolicy::EarlierElseHourLater`. Und `add_time_to_date`
      (crates/rrule/src/iter/utils.rs) lässt einen Tag ganz aus, dessen
      Mitternacht es nicht oder zweimal gibt: Der Termin dieses Tages klingelt
      nicht, und eine Einladung dazu lässt sich nicht beantworten, obwohl die
      Ansichten ihn zeigen.

- [ ] **Selbstzuweisung: die Familie einer Aufgabe am Desktop ohne, am Handy
      mit** (Prüfrunde 4 von #347, geprüft 2026-12-21): Änderst du im
      Aufgaben-Editor den Status einer Aufgabe mit Unteraufgaben, oder ändert
      das Anlegen oder Löschen einer Unteraufgabe den Status ihrer Eltern,
      weist das Handy dich diesen Aufgaben zu, wenn „In geteilten Listen mir
      zuweisen“ an ist (`cascadeEditorStatus`, `recomputeAncestors` in
      mobile/src/state/taskToggle.ts). Der Desktop schreibt dort nur ihren
      Status (`applyAncestorWrites` in src/components/TaskDialog.tsx). Beim
      Abhaken in der Liste weisen beide die ganze Familie zu. Eine Regel für
      beide Geräte festlegen.

- [ ] **Handy: neue wiederkehrende Aufgabe in einer externen Liste ohne
      Serien-Kennung** (Kartierung zu Stufe 2 der ausstehenden Änderungen,
      geprüft 2026-12-19): Legst du am Handy in einer externen Liste eine
      Aufgabe an, die „bei Bedarf“ oder aus dem Backlog wiederkehrt, bekommt
      sie keine `series_id` (`Host::create_task_json` in
      crates/cal-ffi/src/host.rs); der Desktop vergibt eine
      (`create_task` in src-tauri/src/commands/tasks.rs). Ohne sie hat das
      Anlegen der nächsten Runde nichts, woran es eine schon angelegte erkennt:
      Hakt ein zweites Gerät dieselbe Aufgabe ab, kann sie doppelt
      wiederkommen. Erst beim nächsten Bearbeiten vergibt der gemeinsame
      Schreibweg (`host_core::task_write`) eine. Lösung: `create_task` wie
      `update_task` in `host-core` ziehen.
- [ ] **CalDAV: geänderte Termine nach einem Datumswechsel der ganzen Serie**
      (Zeitzonen-Bogen, Stufe 13, Teil 2, 2026-11-28): Verschiebt das
      Speichern der ganzen Serie sie auf ein anderes Datum oder eine andere
      Uhrzeit (198), bleiben ihre einzeln geänderten Termine in iCloud und
      CalDAV auf ihren alten RECURRENCE-IDs; ebenso der Datums-Teil von
      „Zone, dann Datum“, dessen Zonen-Teil seit 95a mitwandert. Für eine
      Regel mit einer Uhrzeit am Tag ist das eine gleichmäßige Verschiebung,
      die `occurrence_shift_minutes` mittragen könnte; Regeln mit mehreren
      Uhrzeiten am Tag brauchen eine eigene Zuordnung.
      ↳ 95a gegen iCloud gemessen (2026-11-28, `icloud-zones` 55/55 und
      Tonis iPhone-Blick): umgeschriebene RECURRENCE-IDs ohne doppelten Tag,
      auch in UTC neben einem DTSTART mit TZID (DESIGN, „Gemessen“).
      ↳ 🚩 Google ungemessen (246): Was der Server mit geänderten
      Einzelterminen macht, wenn sich die `timeZone` des Masters ändert. Der
      Google-Adapter übergeht `occurrence_shift_minutes`. Das trifft auch
      den Rest ab dem ersten Termin mit eigener Zone (K8, 3.7): Eine
      gelöschte Zeile vor dem Schnitt bleibt an ihrem Platz und kann auf
      den gerückten ersten Termin fallen und ihn verdecken.
      ↳ Rückt eine Antwort „wie die Regel sagt“ einen geänderten Termin vor
      den Beginn, der bleibt (werktags 18 Uhr New York nach Berlin), rückt
      CalDAV seine RECURRENCE-ID mit `occurrence_shift_minutes` vor
      DTSTART; Aperio zeigt ihn dann neben dem neuen ersten Termin
      (gefunden in Prüfrunde 3 von 3.7a, gilt für die ganze Serie und den
      Rest ab dem ersten Termin). Entscheiden, ob so eine Zeile gelöscht
      wird oder für den Beginn stehen bleibt.
- [ ] **Serien, die in der Frühjahrslücke enden: drei kleine Reste** (zweite
      Prüfrunde von Stufe 8, Schritt 6, 2026-11-22; keiner neu, alle selten):
      `occurrenceCount` antwortet `limit + 1`, wenn genau `limit` Termine
      zählen und einer hinter dem Ende liegt (nur `keepingLength` fragt so,
      dessen Rückweg stimmt); bei stündlichen oder minütlichen Regeln und bei
      mehr als drei Uhrzeiten in der Lücke liegen Termine hinter dem Ende nicht
      nur am Schluss, `occurrenceCount` und `nthOccurrence` zählen sie dann wie
      früher mit; das Verschieben einer ganzen Serie erreicht eine Regel nicht,
      deren Beginn nicht die Uhrzeit in der Lücke hat (`BYHOUR=2,10` ab 10:30).
- [ ] **Speichern prüft nicht, ob das Ende einer Wiederholung vor ihrem Beginn
      liegt** (Prüfung von Stufe 8, Schritt 4, 2026-11-22): Wer bei einer neuen
      Serie „bis Datum“ wählt und danach den Beginn hinter dieses Datum legt,
      speichert eine Serie ohne einen einzigen Termin; das vorgelegte Datum
      (110b) und ein getipptes wandern bei einer neuen Serie nicht mit dem
      Beginn. Gehört zur Speicherfunktion des Formular-Modells (Stufe 10):
      ablehnen mit Grund, oder das Ende mitnehmen wie bei einer gespeicherten
      Serie (`movedTailRule`).
- [ ] **Nach SDK 58 aufräumen, sobald es geht:** den React-Native-Patch und
      `buildReactNativeFromSource` mit SDK 59 (React Native 0.89) streichen;
      `modules/background-launch` streichen, sobald expo/expo#52878 behoben
      ist; @bacons/apple-targets heben, sobald es eine Fassung für SDK 58
      gibt.
- [ ] **Barrierefreiheit nach SDK 58, je einzeln mit Gerätetest** (Recherche
      2026-11-20): (1) `aria-hidden` statt des Paars
      `accessibilityElementsHidden` + `importantForAccessibility` auf View,
      Text, Pressable, Image und TextInput (setzt beide schon seit 0.85; nicht
      auf Switch und ActivityIndicator); (2) auf iOS echte
      Kopfzeilen-Knöpfe (`unstable_headerLeftItems`/`RightItems`) für
      Abbrechen und Sync statt Pressables, die VoiceOver per Mittelpunkt-Tipp
      auslöst; (3) `onAccessibilityTap` an Stellen, wo dieser Tipp danebengeht;
      (4) ein Versuch mit dem nativen Picker und Switch von @expo/ui (beide
      jetzt mit Namen), nur übernehmen, wenn VoiceOver sie per Wischen
      erreicht.
      ↳ Teil gebaut (Toni, 2026-11-21, nach Build 74): doppelte Stopps weg
      (sichtbare Beschriftung `aria-hidden`, wo das Feld denselben Namen
      trägt; fünf Stellen waren nur für Android versteckt), Segment-Umschalter
      auf iOS als benannter Container (`NamedSegmentedControl`), Blocktitel
      „Geplant für“/„Fällig“/„Teilnehmer“ als Überschriften, Speichern/Senden
      als Kopfzeilen-Knopf (noch Pressable, siehe (2)).
- [ ] **Magic Tap und waagerechtes Drei-Finger-Wischen nur, wo ein Bildschirm
      sie nutzt** (Recherche 2026-11-21, bestätigt): `A11yGesturesModule.swift`
      meldet beide am Fenster immer als erledigt, auch wo kein Bildschirm eine
      Aktion angemeldet hat. Das schluckt außerhalb des Kalenders das
      System-Magic-Tap (Musik Play/Pause) und die Rückmeldung am Rand. Braucht
      eine native Markierung „aktive Route hat eine Aktion, Sperre aus“, neu
      gesetzt bei Navigation, Sperre und An-/Abmelden.
- [ ] **SDK-58-Risiken beobachten:** die Farbe der Statusleiste bei fest
      hellem oder dunklem Design (react-native-screens #5137, offen); die
      Polsterung der Tab-Wurzeln auf größenveränderbaren iPhones (iPhone Duo,
      Leiste als Seitenschiene); Pressables in der Kopfzeile unter
      react-native-screens 4.30. (`BGTaskScheduler.submit` meldet Xcode 27.1
      nicht als veraltet: Build 73, 2026-11-20.)
- [ ] **Serien ohne Zeitzone reparierbar machen** (Toni, 2026-11-19): Eine
      iCloud-Serie steht seit der Zeitumstellung eine Stunde zu früh, auch im
      Kalender des iPhones. Sie ist also ohne Zone (in UTC) gespeichert.
      Woher, ist unbekannt; ein Weg war Aperios alter Fehler, der beim
      Bearbeiten einer ganzen Serie die Zone verlor (seit dem Wächter in
      `src/components/EventDialog.seriesZone.test.tsx` behoben). Eine Serie
      ohne Zone lässt Aperio absichtlich so (sie könnte in UTC gemeint sein).
      Abhilfe in Aperio gibt es erst mit der Zeitzonen-Auswahl im Editor
      (DESIGN-series-time-zone.md, Stufen 8 bis 14, noch nicht gebaut); bis
      dahin im Kalender des iPhones neu speichern. Vorher prüfen: wie viele
      Serien ohne Zone in Tonis Daten liegen.
      ↳ Geprüft 2026-11-21: drei von 89 Serien mit Uhrzeit, alle CalDAV, alle
      mit Kennungen im Apple-Stil; Aperios eigene Serien tragen alle eine Zone.
      Der Bogen läuft wieder, streng nach Stufenliste (93b bis 96a im Entwurf).

- [ ] **Google: was ein nicht gewährter Scope trägt, zeigen oder verbergen.**
      Seit Entscheidung 281 fragt eine Anmeldung mit Aperios eigener
      Registrierung nicht nach `directory.readonly`. Die Liste
      „Google-Verzeichnis“ steht trotzdem in der Seitenleiste und bleibt leer.
      Auch kann der
      Nutzer auf Googles Zustimmungsseite einzelne Scopes abwählen; dann
      scheitern etwa Umbenennen oder Zusagen als Anmeldefehler (seit Stufe 4-1
      des Warteschlangen-Bogens von anderen 403 getrennt: `api::lacks_scope`),
      ohne dass ein Satz sagt, welches Häkchen fehlt. Die Token-Antwort nennt
      die gewährten Scopes (`TokenSet.scope`), gelesen werden sie nie. Zu
      entscheiden: Listen und Aktionen nach dem gewährten Scope zeigen, und
      den fehlenden Scope im Satz nennen. Aus Schritt 1 der
      Vorbereitung auf Googles OAuth-Prüfung (2026-11-16).
- [ ] **Google: eine importierte Einladungsserie schickt ihre Löschungen als
      `EXDATE`.** Die Einladung eines anderen geht über `events.import` in
      einem Aufruf hinein, ihre gelöschten Termine als Löschzeilen. Ob Google
      die bei einem Import beachtet, ist so wenig gemessen wie bei einer neuen
      Serie, die darum ohne sie angelegt und Termin für Termin abgesagt wird
      (Entscheidungen 202-213, 263-269). Messen; beachtet Google sie nicht, die
      Löschungen der importierten Serie danach absagen wie `series_create`.
      Aus dem Merge von main in PR 7 (#128, Prüfrunde 15, 2026-10-31).
- [x] **Eine Zone, die nur die Datei kennt, wiederholt sich in UTC.** Gebaut
      mit F5 (DESIGN-event-time-zone.md, 2026-12-05): Der iCal-Leser benennt
      eine solche Zone nach der tzdata-Zone, die ihre Uhr fährt, die
      Gerätezone zuerst (`ZoneDefinitions::zone_with_clock`), für CalDAV,
      iCal-Abos und den Datei-Import. Die Sync-Marke der CalDAV-Termine nennt
      Gerätezone und Lesart. Aus I2b des Datei-Imports (2026-10-26).
- [ ] **iPhone: Deckblatt der App-Sperre über einem Blatt.** Ein RN-Modal
      erscheint auf iOS über dem Bildschirm, in dem es steht
      (`reactViewController`). Die Editoren, Verschieben/Kopieren und das
      Mitziehen sind Blätter (`presentation: 'modal'`), die die Wurzel
      bereits zeigt. Ein Modal an der Wurzel erscheint darüber vermutlich
      gar nicht: UIKit lehnt ein zweites Zeigen ab. Das Deckblatt der
      App-Sperre (`AppLockGate`) erscheint dann nicht über einem offenen
      Editor, sodass dessen Inhalt sichtbar bliebe. Zuerst am Gerät prüfen;
      wenn es fehlt, das Deckblatt vom obersten gezeigten Controller aus
      zeigen. Gefunden in der sechsten Prüfrunde von #127 (2026-10-18),
      älter als #127.
      ↳ Die andere betroffene Stelle, `EventScopeDialogHost` an der Wurzel,
      ist seit 2026-11-30 gelöst: Das Löschen im Editor eines Vorkommens
      übernimmt dessen Umfang und fragt ihn nicht mehr; seine Bestätigung
      oder die Benachrichtigen-Frage und die Verlust-Frage beim Teilen und
      Mitziehen sind Pop-ups des Systems (`Alert.alert`, `askNative`), die in
      einem eigenen Fenster über jedem Blatt stehen. Wo noch nach dem Umfang
      gefragt wird, ist das auf dem iPhone ebenfalls ein Pop-up
      (`showEventScopeDialog`). Der Host fragt nur noch auf Android, wo ein
      Modal ein eigenes Fenster ist.
      ↳ Seit 2026-12-01 ist auch der Wartedialog ein Pop-up des Systems
      über allem, auch über dem Deckblatt. Sperrt die App während des
      Wartens und wird Face ID abgebrochen, verdeckt er „Entsperren“, bis
      die App wieder in den Vordergrund kommt; vorher genauso (das Deckblatt
      kam über den Wartedialog gar nicht). Beim Lösen des Deckblatt-Punkts
      mitdenken: den Wartedialog unter dem Deckblatt ausblenden.
- [ ] **Verfügbarkeit: jeder andere Fehler heißt „alle frei“.** Seit PR 7
      sagt eine Verfügbarkeitsprüfung, die ein ausgelasteter Anbieter
      abweist, das in Worten (`host_core::free_busy::query_free_busy`, beide
      Geräte). Jeder andere Fehler (Netz, Rechte, ein Anbieter ohne
      Frei/Belegt) gibt weiter eine leere Antwort, und der Editor sagt „Alle
      Teilnehmer sind zu dieser Zeit frei.“ Zu entscheiden: welche Fehler
      einen Satz bekommen (ein Anbieter ohne Frei/Belegt ist keiner). Google
      meldet Fehler auch je Kalender in der Antwort (`calendars.<id>.errors`);
      die liest Aperio nicht, so dass eine unbekannte Adresse als frei
      erscheint. Aus der Planung von PR 7 (2026-10-23).
- [ ] **Google: eine Unteraufgabe lösen erreicht Google nicht.**
      `tasks::update_task` schickt `/move` nur mit einer neuen übergeordneten
      Aufgabe. Ist `parent_id` leer, die Aufgabe bei Google aber noch
      eingehängt, geht kein `/move` (ohne `parent`, also nach oben) hinaus;
      die Antwort des PATCH zeigt sie weiter eingehängt, und die Änderung
      verfällt stumm. Zuerst prüfen, ob eine Oberfläche das Lösen anbietet.
      Dazu: Das `/move` beim Einhängen schickt kein `previous`; laut Google
      steht die Aufgabe dann an erster Stelle ihrer Geschwister, der
      Kommentar in `update_task` sagt „ans Ende“. Gefunden beim Umbau der
      mehrstufigen Speicherungen in PR 7 (2026-10-19), älter.
- [ ] **Abgelehnte Aufgabe neben einer, die zum Teil steht.** Lehnt der
      Anbieter das Abhaken der Aufgabe selbst ab (oder beim Tagesstart eine
      der Aufgaben) und steht daneben eine andere nur zum Teil (ein früherer
      Teil ihres Speicherns kam an), sagt der Satz „nur zum Teil gespeichert“
      unter `cascade`, `batch` oder `undo` und nennt die Ablehnung nicht; war
      die andere ausgelastet, kommt „versuche den Rest später“ dazu, was der
      abgelehnten nicht hilft. Ehrlich ist es, weil sicher etwas steht; ein
      Satz, der beides nennt, fehlt. Aus der Kartierung der Folgeaufgaben von
      #307 bis #310 (2026-12-17).
- [ ] **Rat nach abgebrochenem Verschieben in eine Liste ohne
      Unteraufgaben.** Bricht das Verschieben in eine Liste ab, die keine
      Unteraufgaben kennt (Exchange, `task_capabilities.subtasks: false`),
      rät der Satz, die fehlenden „unter „Unteraufgaben““ neu anzulegen — den
      Bereich gibt es dort nicht. Der Aufrufer sollte die Fähigkeit des Ziels
      mitgeben und dann einen Satz ohne den Editor-Weg sagen. Aus dem Bau von
      `moveStoppedSentence` (2026-12-17).
- [ ] **Löscht ein Anbieter Unteraufgaben mit ihrer Mutter?** Ging das
      Original der Aufgabe, aber nicht alle Unteraufgaben, sagt der Satz nur
      „Steht sie danach noch in der alten Liste, lösche sie dort“, weil es
      nicht gemessen ist: Todoist löscht sie laut Doku mit, Google, Vikunja
      und CalDAV sind ungeprüft. Messen und den Satz danach genauer fassen.
      Dasselbe gilt eine Ebene tiefer: Kinder ziehen vor Enkeln um. Bricht es
      dazwischen ab, sagt der Satz nur „zum Teil gespeichert“
      (`stoppedFamily`, `detached`), weil offen ist, ob der Enkel mit dem
      Original seiner Mutter ging. Aus einer lokalen Liste geht er nicht
      verloren (`delete_moved_task_sync`). Stehen fehlende Enkel unter einem
      ebenfalls fehlenden Kind, rät die Anleitung, auch sie direkt unter
      „Unteraufgaben“ der Aufgabe neu anzulegen. Aus dem Bau von
      `moveStoppedSentence` (2026-12-17) und Prüfrunde 1 von #311.
- [ ] **Status-Mitziehen im Editor sagt die Auslastung zweimal.** Scheitert
      nach einem Listenwechsel mit behaltenem Original das Mitziehen des
      Status an der Auslastung (`partly-saved: cascade`), steht „Verschiebe
      es nicht noch einmal“ neben „versuche den Rest später noch einmal“ —
      derselbe Doppelsatz, den `moveStoppedSentence` für die Unteraufgaben
      behebt. Aus dem Bau (2026-12-17).
- [ ] **Unteraufgabe einzeln verschieben: Desktop und Handy uneins.** Das
      Kontextmenü am Desktop verbirgt „Verschieben“ für Unteraufgaben,
      Umschalt+M und Ziehen in der Aufgaben-Ansicht nicht; das Handy bietet es
      an jeder Zeile. Am Ziel kommt sie mit der Kennung ihrer alten Mutter
      an. Einheitlich entscheiden. Aus dem Bau von `moveStoppedSentence`
      (2026-12-17). Dazu gehört, was mit ihr geschieht, wenn die Mutter
      später umzieht: Steht sie in einer anderen Liste als diese, nimmt der
      Desktop sie mit, wenn ihre Liste in der Seitenleiste angehakt ist; das
      Handy lässt sie ohne ein Wort zurück. Bei Vikunja kann auch der Server
      solche Familien haben. Aus der Prüfung von E13 (2026-12-23).
- [ ] **Zwei Vikunja-Server: Aufgaben mit derselben Nummer.** Vikunja
      nummeriert seine Aufgaben je Server, und Aperio kennt sie nur unter
      dieser Nummer. Beim Verschieben zählt deshalb nur, was im selben Konto
      steht (`src/state/familyRows.ts`). Die Status-Kaskade, die
      Unteraufgaben im Editor und die Einrückung in den Ansichten vergleichen
      am Desktop weiter nur die Nummer. Aus der Prüfung von E13
      (2026-12-23).
- [ ] **Google Tasks: Unteraufgaben von Unteraufgaben messen.** Google nimmt
      laut Doku nur eine Ebene an (`max_subtask_depth: 1`, liest bisher
      niemand). Was beim Verschieben einer Familie mit Enkeln dorthin
      herauskommt, ist ungemessen. Aus der Prüfung von E13 (2026-12-23).
- [ ] **Vikunja: gewöhnliches Anlegen meldet Abschnitt und Eltern nicht.**
      Schnell-Hinzufügen, Anlegen im Editor, eine neue Unteraufgabe, die
      Kopie bei „Kopieren“ und die nächste Runde einer Wiederholung legen den
      Eimer-Umzug und die Eltern-Beziehung weiter nach bestem Können an: ein
      Fehler außer Auslastung kommt nur ins Protokoll. Beim Kopieren legt die
      Oberfläche die Eltern zuerst an und bräche sonst vor den Unteraufgaben
      ab; das braucht ein „Kopieren abschließen“ wie `keep_what_landed` beim
      Verschieben. Aus dem Bau der Vikunja-Folgeaufgabe (2026-12-17).
- [ ] **Abschnitts-Auswahl zeigt volle Spalten nicht an.** Vikunja liest die
      Höchstzahl eines Eimers (`limit`) schon, `cal_core::Section` trägt sie
      aber nicht. Eine volle Spalte könnte in der Auswahl vorher heißen
      „voll“, statt erst beim Speichern abgelehnt zu werden (vorhersagbar
      statt geraten). Ob Vikunjas Eimer eine Anzahl mitliefert, ist
      ungeprüft. Aus dem Bau (2026-12-17).
- [ ] **Exchange: eine schon geänderte Ausnahme über einen Nachbarn
      verschoben, Löschen ausgelastet.** Exchange lehnt das Verschieben
      eines Serientermins auf oder über einen Nachbarn ab
      (`ErrorOccurrenceCrossingBoundary`). Für eine Ausnahme, die schon
      geändert ist (sie geht an Ort und Stelle, `occurrenceWrite`), löst
      `update_event` sie dann ab (`detach_exception`,
      crates/adapter-ews/src/api.rs): Es legt einen Einzeltermin an und
      löscht die Ausnahme. Ist das Löschen ausgelastet, gibt PR 7
      `after_landed("delete")` zurück, und Ziehen in Woche, Tag und Monat
      (`moveEventToSlot`) sowie beide Editoren sagen den allgemeinen Satz
      „nur zum Teil gespeichert … versuche den Rest später noch einmal“. Wer
      das tut, zieht die Ausnahme noch einmal und bekommt einen zweiten
      Einzeltermin. Es ist derselbe Zustand wie ein Herauslösen, dessen
      Auslassen ausgelastet ist; das sagt seit der dritten und vierten
      Prüfrunde von #128 `occurrenceKept` („speichere nicht noch einmal“).
      Dazu verliert der neue Einzeltermin die Farbe, die Aperio für den
      Termin hält: Der Fehler überspringt das Nachtragen in
      `moveEventToSlot` und den Editoren (auf main kam der Einzeltermin
      zurück, nur geloggt). Abhilfe: Das Ablösen gibt den Einzeltermin mit
      dem Kalender zurück, in dem die Ausnahme blieb (wie
      `original_left_in` beim Verschieben), und die Oberflächen sagen
      `carvedOccurrenceKeptSentence` und tragen die Farbe nach. Gefunden in
      der fünften Prüfrunde von #128 (2026-10-24); auf Tonis Wunsch hier
      statt im PR.
- [x] **Handy: eine Berechtigung erzwingt alle Konten.** Erlaubt man Aperio
      den Zugriff auf die Kalender des Geräts, ruft `reloadAndSay`
      (mobile/src/state/deviceAccessGate.ts) `refreshExternalCache()` auf,
      also eine erzwungene Runde über alle Konten (`warm_all_queued(true)`,
      `Forcing::All`): beim Start-Check, beim Vordergrund-Check und bei
      „Zugriff erlauben …“ am Gerätekonto. Seit PR 7 erzwingt eine
      Kontoänderung nur ihr eigenes Konto (Toni, 2026-10-23); eine
      Berechtigung zählt dort nicht dazu. Folge: Ist ein anderes Konto
      gerade ausgelastet, steht seine Meldung nach dieser einen Öffnung
      schon da (ein erzwungener Fehler zählt sofort), statt erst nach einer
      zweiten automatischen Runde. Abhilfe: nur die Gerätekonten erzwingen
      (`refreshAccountCache(id)` je Gerätekonto; `OsAccessReport` trägt
      bisher nur Namen, also Ids ergänzen oder über `listAccounts` mit
      `adapter_kind` `device_calendar` suchen). Älter als PR 7, gefunden in
      der neunten Prüfrunde von #128 (2026-10-24); auf Tonis Wunsch hier.
      Seit 1b-1b-4 fragt die erzwungene Runde so auch Konten, die gerade
      eine genannte Wartezeit abwarten. Gebaut in 1b-1b-5c (2026-12-20):
      `refreshDeviceAccountCaches` erzwingt nur die Gerätekonten, ohne
      Gerätekonto läuft eine automatische Runde.
- [ ] **Zusagen fehlt, wenn die eigene Adresse ausgelastet ist.** Die
      Zu-/Absage im Termin (`EventRsvp`, beide Geräte) fragt zuerst die
      eigene Adresse des Kontos ab (`resolveCalendarUserEmail`). Scheitert
      das, auch an einem ausgelasteten Anbieter, verschwinden die Knöpfe
      ohne Wort. Besser: einen Satz zeigen und später neu fragen. Aus der
      Planung von PR 7 (2026-10-23).
- [ ] **Desktop: Lesen am Zwischenspeicher vorbei.** Abschnitte
      (`get_sections`) und Mitglieder einer Liste liest der Desktop direkt
      beim Anbieter, nicht über den Zwischenspeicher. Ein ausgelasteter
      Anbieter hält diese Lesevorgänge daher nicht an und zählt sie nicht.
      Gesagt wird es nur zum Teil: die Personen im Feld des Aufgaben-Editors,
      die Abschnitte in den Abschnittsauswahlen von Aufgaben-Editor und
      Verschieben/Kopieren. Aufgabenansicht, Rückstau und Kalenderansichten
      zeigen eine Liste, deren Abschnitte nie gelesen wurden, ohne Wort
      ungegliedert. Am Handy laufen sie über den Zwischenspeicher: Der letzte
      Stand bleibt, aber ein ausgelastetes Aktualisieren einer Ansicht zählt
      nicht als Warnung des Kontos. Angleichen. Aus der Planung von PR 7
      (2026-10-23), berichtigt in Prüfrunde 13 und 14. Seit 1b-1b-5b
      (2026-12-20) liest der Desktop die Abschnitte aus dem Zwischenspeicher,
      solange eine genannte Wartezeit das Konto hält; sonst weiter beim
      Anbieter. Die eigene Person einer Aufgabenliste lesen seit 1b-1b-5a-1
      (2026-12-21) beide Geräte gleich: gemerkt auf dem Gerät, beim Warten von
      dort.
- [ ] **Zwischenspeicher: ein Vorkommen, verschoben über den Rand des
      Zeitraums.** `CacheStore::read_events` nimmt jede Zeile nach ihrer
      eigenen Zeit. Wurde ein Vorkommen einer Serie über den Rand des
      gelesenen Zeitraums verschoben (etwa fünf Monate nach vorn), fehlt seine
      Ausnahme-Zeile, und die Serie zeigt es an der alten Stelle und klingelt
      dort. Live liest CalDAV jede Ausnahme einer Serie mit. Betrifft die
      Ansichten und seit 1b-1b-5a-2 auch die Erinnerungen eines wartenden oder
      nicht erreichbaren Kontos. Besser: zu jeder Serie im Zeitraum ihre
      Ausnahme-Zeilen mitlesen. Aus Prüfrunde 1 von #348 (2026-12-21).
- [ ] **Handy: Abschnittsauswahl ohne Wort, wenn nie Abschnitte kamen.**
      Wurden die Abschnitte einer Liste nie geladen (der Anbieter war
      ausgelastet), liefert der Zwischenspeicher am Handy keine, und die
      Abschnittsauswahl im Aufgaben-Editor und unter Verschieben/Kopieren
      zeigt nur „Kein Abschnitt“: kein Satz wie am Desktop, und der
      eigene Abschnitt einer Aufgabe steht nicht als „Bisheriger Abschnitt
      (nicht geladen)“ darin (Speichern behält ihn trotzdem). Dafür muss
      der Host sagen, dass das Lesen eines Behälters scheiterte. Aus
      Prüfrunde 14 von PR 7 (2026-10-25).
- [ ] **Ein Monat bleibt leer, wenn er sich mit einer Aktualisierung kreuzt.**
      Liest eine Aktualisierung gerade einen Kalender und öffnest du
      währenddessen einen Zeitraum, den Aperio noch nie geladen hat, fragt
      die Ansicht ihn nicht an (`RefreshCoordinator::try_claim`). Bringt die
      Aktualisierung für ihren eigenen Zeitraum nichts Neues, bleibt der
      Monat ohne Termine, bis du ihn verlässt und zurückkommst, und nichts
      sagt es. Nur bei Google mit Kalendern und Aufgaben, denn CalDAV und
      Exchange laden den ganzen Kalender. Besser: einen abgewiesenen
      Zeitraum merken und nach der Aktualisierung nachholen. Aus der
      Prüfrunde von Stufe 4-4 (2026-12-23).
- [ ] **iPhone: Expo verliert den Fehlercode.** Expo 56 lässt auf iOS bei
      jeder abgewiesenen `AsyncFunction` `error.code` fallen. Dann
      sind die Zweige, die nach einem eigenen Code des Hosts fragen, auf dem
      iPhone tot: `useSyncErrorMessage`, `EventGroupModal`,
      `client_secret_required` im `AccountsScreen`, `SyncTargetSchemaForm`,
      `invitation_no_uid` und `invitation_no_attendees` im
      `SendInvitationModal` (dort sagt das iPhone den englischen Text des
      Hosts im Satz), und in `shared` ein eigener Fehler des Hosts mit
      `conflict` oder `forbidden` (er liest dort als „ist vielleicht
      angekommen“, die sichere Seite). Ein Fehler des Kerns ist seit Stufe
      2-3d (2026-12-20) davon frei: Er reist als sein Objekt, und der Kern
      liest die Art daraus. Die achte Prüfrunde von #128 (2026-10-24) hat den Weg in den
      gesperrten Quellen gelesen (expo-modules-core 56.0.17, expo-modules-jsi
      56.0.10): `AsyncFunctionDefinition` gibt den Fehler an
      `JavaScriptPromise.reject`, und das baut `JavaScriptError` nur mit der
      Meldung; den Code hängt nur der Weg für synchrone Würfe an. Android
      gibt ihn mit. Abhilfe: entweder expo-modules-jsi per patch-package den
      Code mitgeben lassen oder einen eigenen Fehler des Hosts wie einen des
      Kerns als Objekt mit seinem Code in der Meldung schicken. Aus der
      Planung von PR 7 (2026-10-23).
- [ ] **Ein Lesen sagt seinen Grund mit Code.** `readFailureReason` (shared/errors.ts)
      füllt den Rahmen eines Lesens mit `errorMessage`: am Desktop `Code: Text`
      mitten im Satz („Die Verfügbarkeit ließ sich nicht prüfen: network:
      connection reset.“), am Handy der Text allein. Für das Schreiben gilt seit
      2-3c Tonis Regel (nie ein Code im Satz, eine Art in Worten); ein Lesen
      braucht dieselbe, mit Worten, die zu einem Lesen passen (der Anbieter
      erlaubt es nicht, die Verbindung ist gescheitert). Betroffen: Verfügbarkeit
      (EventDialog), Kontakte abgleichen (useContactSync), Abschnitte lesen
      (TaskDialog), Ziele beim Verschieben (MoveCopyDialog), Personen einer Liste
      (assigneePool). Aus Prüfrunde 1 von 2-3c (2026-12-20).
- [ ] **Einladung: ein Teil ging hinaus, dann scheiterte eine Mail.** Verschickt
      Aperio mehrere Mails einer Einladung und scheitert eine spätere, sagt es
      „Die Einladung konnte nicht verschickt werden“, obwohl die früheren schon
      beim Mailprogramm sind; noch einmal Verschicken schickt sie doppelt. Am
      Desktop verwirft `hand_one(...).await?` (src-tauri/src/commands/invitations.rs)
      die schon übergebenen, am Handy verliert die Schleife in
      `SendInvitationModal` ihre Liste `sent`. Der Host oder die Schleife soll
      sagen, was schon hinausging. Aus Prüfrunde 1 von 2-3c (2026-12-20).
- [ ] **Plugins: Abgleich liest „verboten“ als Anmeldung.** Der Abgleich
      eines Plugins (`plugin-core/src/shim/sync.rs`, `sync_error`)
      macht aus `FORBIDDEN` einen Anmeldefehler, auch wenn die Meldung eine
      Marke wie `provider-busy:` trägt; Kalender, Aufgaben und Kontakte
      behalten sie. Ebenso kommt „Zugriff nicht erteilt“ eines Plugins als
      `forbidden` mit der Marke an, und `host_core::cache::failure_kind`
      erkennt den Zugriff nur am Fehlertyp, nicht an der Marke. Aus der
      Planung von PR 7 (2026-10-23).
      ↳ Der Zugriff ist erledigt (Stufe 2-2c, 2026-12-19): „Zugriff nicht
      erteilt“ reist als Ablehnung im Fehlerobjekt, und `failure_kind` liest
      sie. Offen bleibt der Abgleich: `SyncError` kennt keine Auslastung, und
      `sync_error` liest `forbidden` weiter als Anmeldefehler.
- [ ] **Ein langsames Schreiben hält am Handy jedes andere auf.**
      `createEventJson` und `updateEventJson` laufen inzwischen auf der eigenen
      Schreib-Warteschlange (`writeQueue` in `CalFfiModule.swift`, `writeScope`
      in `CalFfiModule.kt`), Lesen wartet nicht mehr dahinter. Ein Anlegen bei
      Exchange (seit PR 8) oder Google (seit PR 7) kann sie aber bis zu etwa
      einer halben Minute belegen, mit vielen geänderten Terminen seit PR 10 bis
      zu einer Minute, und jedes andere Schreiben wartet so lange. Auf dem
      iPhone kann ein so langes Anlegen auch die halbe Minute überdauern, die
      iOS im Hintergrund gewährt; wird die App dann beendet, steht die Serie
      vielleicht halb fertig da. Beides geht im Bogen „Ausstehende Änderungen“
      auf: Der Planer läuft in Rust, nicht auf dieser Warteschlange
      (`DESIGN-write-operations.md` §9.7). Aus der Planung von PR 8
      (2026-10-18), berichtigt 2026-12-19.
- [ ] **Das Ablegen in der Seitenleiste hat keinen eigenen Test.** Es teilt
      den Warte-Dialog des Dialog-Stapels mit Strg+D und den Weg des
      Verschiebens einer ganzen Serie mit dem Verschieben-Dialog (beides
      getestet), aber das Ablegen selbst, seine Sperre gegen ein zweites
      Ablegen und sein Satz `moveMayStand` sind ungetestet. Aus PR 8
      (2026-10-18).

- [ ] **Neuer Beginn verliert die Löschung eines ersten Termins neben der
      Regel.** Eine Serie, deren Beginn nicht auf ihrer eigenen Regel liegt
      (an einem Montag angelegt, wiederholt mittwochs; Anbieter zeigen den
      Montag), deren erster Termin gelöscht ist, verliert diese Löschung,
      wenn der Editor sie mit neuem Beginn, neuer Ganztägig-Wahl oder einer
      Regel von einem anderen Beginn schreibt (198), mit oder ohne
      Kalenderwechsel: `tailSeriesFor` platziert die Löschungen über die
      Plätze, die `expandEvent` (rrule.js) erzeugt, und rrule.js erzeugt
      einen Beginn neben der Regel nicht; `cal_core::tail_exceptions` lässt
      eine Löschung ohne alten Platz fallen. Im neuen Kalender oder nach dem
      Speichern ist der gelöschte Montag wieder da. Abhilfe: beim Ganzen ab
      dem eigenen Beginn (`whole`) den Beginn als ersten Platz beider Serien
      mitgeben. Verschieben, Kopieren und Duplizieren betrifft es nicht
      (#126: dort bleibt jede Löschung, wo sie ist). Gefunden in der dritten
      Prüfrunde von #126 (2026-10-18), älter als #126.


- [ ] **Kopierknopf im Konflikt-Bildschirm des Handys.** Der
      Konflikt-Bildschirm auf dem Handy
      (mobile/src/screens/ConflictsScreen.tsx) hat keinen Knopf 'Konflikte in
      die Zwischenablage kopieren'. Der Desktop hat ihn
      (src/components/SyncConflictsDialog.tsx, conflictsToText über die
      gruppierten Konflikte). Zu tun: expo-clipboard aufnehmen (braucht einen
      neuen EAS-/Dev-Client-Build), den Knopf mit accessibilityRole=button
      einbauen, denselben Text wie conflictsToText erzeugen (über
      groupSyncConflicts) und Erfolg oder Fehler mit
      dialogs.syncConflicts.copied/copyFailed ansagen. Vorschlag vom
      2026-06-30, aus der Vorschlagsliste gefallen.
- [ ] **Teilzählung beim Abhaken auch am Handy.** Seit PR 7 sagen alle
      Aufgaben-Änderungen am Desktop, die eine Person auslöst, ihr Scheitern
      (Tagesstart, Ziehen, Abschnitte, Abschnitts- und Behälterfarbe, Liste
      umhängen und löschen) und lesen nach einem Teilerfolg neu. Offen ist
      nur, die Teilzählung des Desktops beim Abhaken
      (`views.tasks.cascadePartial`: „2 von 3 weiteren Aufgaben mit
      aktualisiert“) auch mobil nachzuziehen. Vorschlag vom 2026-09-09.
- [ ] **YYYY-MM-DD-Schlüssel überall über parseDayKey.** Mehrere Stellen
      zerlegen YYYY-MM-DD-Schlüssel noch von Hand mit split('-').map(Number)
      und prüfen nicht: shared/eventDateTime.ts, multiDay.ts, taskDay.ts,
      widgetSnapshot.ts, src/state/moveActions.ts,
      src/components/dayStart.contractSupport.ts und mobile
      (dayStartSchedule.ts, PlanTaskModal, QuickAddTaskModal,
      TaskEditorModal). Besonders src/components/BacklogRail.tsx:55 hat einen
      eigenen, nicht prüfenden parseDayKey für deadline_date aus gespeicherten
      Daten. Das ist derselbe latente Fehler, den shared/dateKey.ts
      parseDayKey behebt. Stelle für Stelle entscheiden: Kommt der Schlüssel
      aus Daten, auf parseDayKey umstellen und null behandeln; kommt er aus
      localDateKey, begründet so lassen. Außerdem prüfen, ob parseDayKey in
      shared überhaupt noch einen Aufrufer hat.
- [ ] **Seitenleiste und Strg+D sagen Ablehnungen nur dem Screenreader.**
      Wer einen Termin auf einen Kalender der Seitenleiste zieht oder ihn mit
      Strg+D dupliziert, hört eine Ablehnung (Kalender nur lesbar, Zeitzone
      nicht speicherbar, K2) nur als Ansage; wer sieht, sieht nichts, und
      nichts passiert. Sichtbar machen, für alle gleich
      (`src/components/Sidebar.tsx` `handleEventDrop`, Strg+D in
      `src/components/views/DayView.tsx` und `AgendaView.tsx`). Fund der
      Prüfrunde 1 von 3.4.
- [ ] **Termin duplizieren am Handy.** Der Desktop dupliziert einen Termin
      (Strg+D in Tag- und Agenda-Ansicht, `src/components/duplicateActions.ts`),
      das Handy nur Aufgaben (`mobile/src/screens/TasksScreen.tsx`). Fund der
      Kartierung zu Stufe 3 (wf_de5fcbe4-db8).
- [ ] **Ziehen fragt nie „Teilnehmer benachrichtigen“.** Ein gezogener
      Termin mit Gästen geht ohne die Fragen des Editors hinaus: Gäste bei
      Google und Exchange hören nichts, bei iCloud und Microsoft 365 bekommen
      sie Post (`src/state/moveActions.ts`). Fund der Kartierung zu Stufe 3.
- [ ] **Webex-Besprechungen gehen in UTC hinaus,** und ein verschobener
      Termin ändert seine Besprechung nicht (`crates/adapter-webex/src/meetings.rs`
      schreibt `timezone: "UTC"`; `vc-core` kennt kein Ändern). Fund der
      Kartierung zu Stufe 3.
- [ ] **`DESIGN.md` beschreibt „Unterkante ziehen“** (das Ende eines Termins
      in der Ansicht ziehen), das nicht gebaut ist: bauen oder aus DESIGN
      streichen. Fund der Kartierung zu Stufe 3.
- [ ] **CI lässt vitest aus, wenn ein PR nur `mobile/` ändert.** Der Filter
      `frontend` in `.github/workflows/ci.yml` kennt `mobile/**` nicht, und
      der Handy-Job prüft nur Typen. Die rund 30 `src/**/*.phone.test.ts`
      importieren aber Handy-Module oder lesen Handy-Quelltext
      (`queuedSpokenEvent.phone.test.ts`, `searchHitScope.phone.test.ts`):
      Eine Änderung nur dort bleibt grün, auch wenn sie den Test bricht.
      `mobile/src/**` in den Filter aufnehmen, wie schon
      `src-tauri/tauri.conf.json` für `csp.test.ts`; das kostet einen
      Frontend-Lauf pro Handy-PR. Fund der Prüfrunde 1 von R4.
- [ ] **Eine Serie ohne Wiederholung, am Handy an einem alten Vorkommen
      geöffnet: Löschen und „Nur diesen Termin“ fragen nicht nach.** Seit
      2g-3c lehnen Zonen-Knöpfe und Speichern unter „Diesen und alle
      folgenden“ ab (H15). Löschen löscht dort aber ohne Hinweis den ganzen
      einzelnen Termin, der die Serie jetzt ist, und „Nur diesen Termin“
      schreibt an eine Kennung für ein Vorkommen, das es nicht mehr gibt
      (Kartierung zu 2g-3c). Mit dem Desktop abgleichen und beide auf eine
      Regel stellen.
- [ ] **Die Serie lädt nicht: Handy und Desktop zeigen es verschieden.**
      Für „Diesen und alle folgenden“ (135a) lässt der Desktop die Datums-
      und Zeitfelder stehen und setzt „Die Serie konnte nicht geladen werden
      …“ an den Platz von **Zeitzone Beginn**; das Handy ersetzt alle
      Datums- und Zeitfelder durch diese eine Zeile und sagt es beim Öffnen
      als Fehler an. Beide lehnen das Speichern ab. Eine Form für beide
      wählen, auch für die ganze Serie aus einem Vorkommen und für den
      Umfang im Formular, wo der Desktop es seit 2g-2d bei jedem Wechsel
      sagt (2g, „Ohne Rückfrage festgelegt“).
- [ ] **„Ja“ auf „Ohne neue Zeitzone speichern?“ über Mitternacht.** Eine
      Serie, die ganztägig geöffnet wurde, nimmt beim Ausschalten von
      „Ganztägig“ die Zone, die der Kalender dann gibt; ein anderer Kalender
      (oder eine andere Gerätezone, während der Editor offen ist) gibt eine
      andere, und „Ja“ behält die Zeitpunkte auf der alten (`keep_rule_zone`,
      `KeepMode::Instants`). Liegt der Beginn auf den zwei Uhren an
      verschiedenen Tagen (etwa 00:00 in Berlin = 23:00 UTC am Vortag),
      steht er neben seiner Regel: Das Neuschreiben ab dem Beginn zählt die
      Tage beim Wechsel der Art auf den Tagen des Geräts und rückt die Regel
      nicht. Gesehen in der Prüfrunde von 2f-3 (Fund C2, dessen Test darum
      09:00 tippt); sehr schmal, weil das Gerät seine Zone in einem Kalender
      nicht speichern können muss. Zu klären: die Wochentag-Frage auch hier,
      oder die Tage auf der Uhr der Regel zählen.
- [ ] **Exchange: ein ganztägiger Termin mit zwei weit auseinander
      liegenden Zonen.** `plan_update_in`
      (crates/adapter-ews/src/mapping.rs) schreibt Beginn und Ende eines
      ganztägigen Termins als Mitternacht ihres Tages, jeden Rand in der
      Zone, in der Exchange ihn speichert (`all_day_boundary`, 47a, 233).
      Speichert Exchange den Beginn westlich und das Ende weit östlich (etwa
      UTC-12 und UTC+14, ein ganztägig gemachter Flug), liegt die
      Mitternacht des Endes vor der des Beginns, und Exchange lehnt das
      Speichern ab (`ErrorItemSavePropertyError`, F7, L-h); Aperio meldet
      es seit F7 als Ablehnung. Selten: Aperio schreibt einem ganztägigen
      Termin keine Zone (46a), und in Tonis Kalender hat kein Termin mit
      Uhrzeit zwei verschiedene Uhren (F7, V3; die ganztägigen zählte V3
      nicht). Weg, falls es vorkommt: das Ende eines
      ganztägigen Termins nie vor die Mitternacht des Beginns legen und
      vorher an einem solchen Termin messen, welchen Tag Outlook dann zeigt.
- [ ] **Zonen-Wechsel wie „Freitag ab dem 23.“ als Jahresregel schreiben.**
      `vtimezone_for` und `vtimezone_spanning`
      (crates/ical-mapping/src/vtimezone.rs) schreiben als Jahresregel nur
      einen festen n-ten Wochentag im Monat (`BYDAY=2SU`, `BYDAY=-1SU`).
      Jerusalem stellt die Uhr am Freitag ab dem 23. März, mal in der
      vierten, mal in der letzten Woche; der Test über alle Zonen nennt
      ebenso Santiago, Kairo, Nuuk und Scoresbysund. Für sie steht jeder
      Wechsel einzeln bis zehn Jahre nach dem spätesten Block, danach gilt
      der letzte Versatz: Eine offene Serie in Jerusalem steht danach jeden
      Sommer eine Stunde daneben. Weg: solche Wechsel als
      `BYMONTHDAY=23,24,25,26,27,28,29;BYDAY=FR` schreiben; vorher prüfen,
      ob `ZoneDefinitions` (crates/ical-mapping/src/zone_definitions.rs) und
      iCloud das lesen. Kairos Herbstwechsel (Freitag nach dem letzten
      Donnerstag im Oktober, manchmal am 1. November) passt auch so in keinen
      einzelnen Monat und braucht einen eigenen Weg. Gefunden mit dem Test
      über alle Zonen in 4e
      (`every_zone_reads_its_spanning_definition_as_tzdata_does`).
- [ ] **EWS-Ordnerzustand bei einem Fehler behalten.** In
      crates/adapter-ews/src/lib.rs nehmen `refresh_and_read_events` (~410)
      und `refresh_events_delta` (~610) den Ordnerzustand mit
      `guard.remove(calendar_id)` heraus. Bei einem Fehler (`Err(err) =>
      return Err(err)` oder `?` beim Neu-Drain) legen sie ihn nicht zurück.
      Der nächste Persist eines anderen Ordners überschreibt dann
      events_sync.json ohne diesen Ordner, und es folgt ein voller Neu-Drain
      mit GetItem für jedes Element. Auf jedem Fehlerpfad den vorigen Zustand
      wieder einsetzen (vor dem Drain klonen, weil `prior` in `seed`
      verschoben wird) und die Erholung bei ungültigem Cookie behalten. Dazu
      mockito-Tests: Ein Serverfehler lässt den Zustand stehen, und der
      folgende Delta ist inkrementell.
- [ ] **Microsoft 365 zeigt Serien nur als einzelne Vorkommen.** Der
      Graph-Adapter liest nur `/calendarView`, das jede Serie schon auf dem
      Server in Vorkommen auflöst, und nie den Serienkopf
      (`seriesMasterId`). In Aperio lässt sich eine Microsoft-365-Serie
      deshalb weder als Serie bearbeiten noch auf „wiederholt sich nicht“
      setzen. Der Graph-Teil von Entscheidung 280 ruht, bis der Adapter
      Serienköpfe liest. Erst klären, ob und wie das in den Cache passt. Bis
      dahin tragen die Vorkommen auch keine Zone (F1,
      DESIGN-event-time-zone.md 3c-2). Seit 2c sind die Vorkommen-Zeilen
      markiert (`zones_read_only`, H4); der Editor zeigt ihre Zonen ab 2f
      nur zum Lesen. Liest der Adapter Serienköpfe, fällt die Markierung,
      und Graphs `mapping::READING_RULE` steigt, damit jeder Kalender
      einmal neu gelesen wird. Dann muss `api::update_event` auch Beginn, Ende
      und Wiederholung weglassen, die sich nicht geändert haben, wie heute die
      Beschreibung: Eine neu gebaute Wiederholung bringt bei Graph gelöschte
      Termine zurück (so messen es andere Programme).
- [ ] **Gerätekalender: Serien wirklich speichern.** Die Kalender von
      „Dieses Gerät“ nehmen seit 2026-12-22 keinen Termin mit Wiederholung
      mehr an (`series-not-storable`, Entscheidung 138); vorher ging die
      Wiederholung auf Umwegen still verloren. Wer dort Serien will, braucht
      einen Schreiber auf beiden Plattformen (EventKit `EKRecurrenceRule`,
      Android `RRULE` mit `DURATION`), danach die Frequenzen im Manifest.
      Erst sinnvoll, wenn das Bearbeiten eines einzelnen Vorkommens dort das
      richtige Ziel trifft (eigener Punkt weiter unten). Bis dahin fragt die
      Import-Liste am Handy noch nach Doppelten und Erinnerungen, bevor sie
      eine Serie für „Dieses Gerät“ ablehnt; Editor und Verschieben sagen es
      vor jeder Frage (`takesNoSeries`).
- [ ] **iPhone-Erinnerungen: die Wiederholung einer Aufgabe geht verloren.**
      `reminder_write_create`/`reminder_write_update`
      (crates/adapter-device-calendar/src/lib.rs) schicken keine Regel,
      obwohl der Adapter sie liest, und das Manifest sagt nichts anderes: Der
      Aufgaben-Editor bietet für diese Listen eine Wiederholung an, und das
      Speichern lässt sie ohne Hinweis weg. Klären, ob das Bearbeiten einer
      Erinnerung mit Wiederholung die Regel in EventKit stehen lässt; dann
      entweder schreiben (`EKRecurrenceRule`) oder im Manifest
      `task_recurrence: false` und beim Verschieben fragen.
- [ ] **Android: ganztägige Gerätetermine vielleicht einen Tag daneben.**
      Aperio schickt Beginn und Ende eines ganztägigen Termins als
      Mitternacht des Geräts (in Berlin 22:00 oder 23:00 UTC am Vortag).
      CalendarProvider speichert ganztägige Termine auf UTC-Mitternacht und
      rundet eine andere Uhrzeit vermutlich ab (`fixAllDayTime` in AOSP), also
      östlich von Greenwich auf den Vortag. Gegen die AOSP-Quelle bestätigen,
      dann in AndroidDeviceCalendar.kt den Tag als UTC-Mitternacht schreiben
      und beim Lesen zurück auf die Mitternacht des Geräts legen.
- [ ] **Gerätekalender: ein einzelnes Vorkommen bearbeiten oder löschen.** Im
      Gerätekalender des Handys trifft das Bearbeiten oder Löschen eines
      einzelnen Vorkommens vermutlich das falsche Ziel. iOS
      (mobile/modules/cal-ffi/ios/IosDeviceEventStore.swift ~405-436) sucht
      per event(withIdentifier:) und bekommt damit das erste Vorkommen.
      Android (AndroidDeviceCalendar.kt ~243-263) ändert oder löscht die
      Basiszeile, also die ganze Serie; es schreibt dabei DTEND auf eine
      Zeile, die als Serie DURATION trägt, was der Kalenderdienst vermutlich
      ablehnt (`Cannot have both DTEND and DURATION`); dann scheitert das
      Speichern. Nimmt er es an, rückt die ganze Serie auf den Beginn des
      Vorkommens, und die Antwort stimmt mit dem Gesendeten überein, also
      meldet der Rust-Adapter nichts. Die Zone nimmt Android dabei seit 3e
      nicht mehr weg. Gegen Apple- und Android-Doku bestätigen, dann reparieren: iOS das
      Vorkommen
      über seinen Beginn suchen, Android eine Ausnahmezeile über
      CONTENT_EXCEPTION_URI mit ORIGINAL_INSTANCE_TIME bzw. STATUS_CANCELED.
      Toni muss auf dem Gerät testen.
- [ ] **CalDAV-Ausnahmen beim Verschieben einer Serie mitziehen.** Verschiebt
      Aperio den Beginn, das Ende oder den Ganztags-Status eines
      CalDAV-Serienmasters, werden alle RECURRENCE-ID-Overrides mit ihrer
      alten RECURRENCE-ID zurückgeschrieben. Das geschieht in update_master
      und merge_with_overrides in crates/adapter-caldav/src/events.rs
      (~323-404, ~944-967). Geänderte Vorkommen erscheinen dann doppelt,
      abgesagte verbergen ihren Platz nicht mehr. Die RECURRENCE-ID jedes
      Overrides um dieselbe Verschiebung neu setzen, die der Host auf EXDATEs
      anwendet (moveSeriesInstant / cal_core::tail_exceptions). Fremde
      iCal-Teile bleiben ganz. Ob auch DTSTART/DTEND mitwandern, mit Toni
      klären.
- [ ] **Eine nie gesetzte Aufgabenpriorität bleibt ungesetzt.** Zwei Adapter
      ändern eine nie gesetzte Aufgabenpriorität.
      crates/adapter-caldav/src/tasks.rs (~672-679) liest PRIORITY:0 (laut RFC
      „undefiniert“) als Hoch und schreibt immer eine PRIORITY.
      crates/adapter-device-calendar/src/lib.rs liest in map_priority (~487)
      EventKit 0 als Mittel und schreibt sie in priority_to_ek (~627) als 5
      zurück. Mit Toni klären, wie „keine Priorität“ dargestellt wird (z. B.
      Mittel anzeigen, aber nichts zurückschreiben, solange der Nutzer sie
      nicht ändert). Dann beide Adapter mit Lese- und Round-trip-Tests
      anpassen.
- [ ] **Was die Anleitung für iCloud-Aufgaben verspricht.** Das Tutorial
      verspricht für iCloud über CalDAV auch Aufgaben. Gemeint sind
      web/src/content/docs/de/guides/tutorial/02-connecting-accounts.md:19 und
      der englische Zwilling. Apple-Erinnerungen laufen seit iOS 13 aber über
      CloudKit und sind per CalDAV nicht erreichbar; auf dem iPhone kommen sie
      über das Gerätekonto. Den Text in beiden Sprachen korrigieren und auch
      Troubleshooting/FAQ sowie den Kontoformular-Text (plugin.json von
      adapter-caldav-plugin, Locales) prüfen. Danach Docs-Build und
      check:links.
- [ ] **Microsoft To Do gestrichen: Nacharbeiten außerhalb des Repos**
      (Toni, 2026-11-21; Microsoft stellt To Do ein, Apps enden am
      2027-06-30). Sobald ein Build ohne To Do ausgeliefert ist: in der
      Entra-App-Registrierung des eingebauten Microsoft-Clients unter „API
      permissions“ `Tasks.ReadWrite` entfernen (bestehende Konten melden
      sich ohne neue Zustimmung weiter an). Store-Einträge bei Google Play
      und App Store Connect (Beschreibung, Stichwörter, Neuigkeiten) sowie
      die GitHub-Beschreibung auf „To Do“ prüfen.
- [ ] **CalDAV: einem Vorkommen ohne eigenen Block antworten.** Seit
      2026-11-30 antwortet Aperio einem einzelnen Termin einer Serie nur noch
      diesem. CalDAV kann das nur, wenn der Server für das Vorkommen schon
      einen eigenen VEVENT-Block (RECURRENCE-ID) hält; sonst lehnt Aperio ab
      und sagt es. Für die anderen einen Block anlegen (Kopie des
      Serienkopfs an diesem Termin mit eigener PARTSTAT, wie `mint_override`
      bei einer Änderung) und bei iCloud messen, ob der REPLY nur für dieses
      Vorkommen ankommt.
- [ ] **Windows-Anmeldeinformationsspeicher verliert gleichzeitige
      Schreibvorgänge.** Beim Reparieren der Schlüsselbund-Tests gemessen
      (2026-11-30): Schreiben mehrere Prozesse zugleich, liest ein Prozess
      nach dem Schreiben noch den alten Wert, und gelöschte Einträge kommen
      zurück. `secrets::store` und `delete_all` (src-tauri/src/secrets.rs)
      prüfen das nicht. Selten (Release- und Entwicklungs-App frischen zur
      gleichen Zeit ein Token auf), aber dann ist ein neues Token verloren
      oder ein gelöschtes Konto lässt Geheimnisse zurück. Prüfen, ob `store`
      zurücklesen und einmal wiederholen soll; vorher klären, ob der Effekt
      auch ohne künstliche Last auftritt.
- [ ] **Handy-Brücke wartet in Tests geschätzt auf die Logdatei.**
      `wait_for_pending` in crates/cal-ffi/src/host.rs (17 Aufrufer) wartet,
      bis die Größe des Pending-Ordners einige Proben lang gleich bleibt; auf
      einem langsamen Rechner kann der Schreiber dazwischen stehen, und der
      Test schiebt ein halbes Log. Seit `EventLogWriter::flush` gibt es ein
      sicheres Signal: den Host-Tests darauf warten lassen (der Host hält den
      Schreiber in `writer`). Aus Prüfrunde 1 der wackligen Tests
      (2026-11-30).
- [ ] **Wiederholung bei „Ganztägig“ geändert, dann ausgeschaltet: rückt
      einen Tag** (älter als 2g-2d, Prüfrunde 8 von PR #271, 2026-12-12).
      Eine Serie auf einer Zone westlich des Geräts (Gerät Berlin, Serie
      New York, monatlich am 2.): „Ganztägig“ an, Intervall 2, „Ganztägig“
      aus. Der gemerkte Beginn (`RuleSetAt.at`) ist die Mitternacht des
      Geräts, die `movedTailRule` auf der Uhr der Serie als Vortag liest;
      das Feld und das Speichern schieben die Regel auf den 3., obwohl das
      Datum blieb. Die Art merkt `RuleSetAt` seit 2g-3d (`allDay`): Die
      Umrechnung in einen anderen Rahmen und das Umschreiben ab dem ersten
      Vorkommen nehmen den gemerkten Beginn in ihr (`cutRuleSetAt`). Gelesen
      wird er danach aber in der Art des Formulars jetzt, im selben Rahmen
      wie in einem anderen: „Diesen und alle folgenden“ mit „Ganztägig“ an,
      Regel setzen, „Ganztägig“ aus, auf „Alle Termine“ wechseln (Serie Los
      Angeles montags 09:00, Gerät Berlin): aus MO,TH wird TU,FR
      (Prüfrunde 3 von #275, ebenso älter). Weg für einen ganztägig
      gemerkten Beginn gegen ein Formular mit Uhrzeit: in `ruleFramesOf`
      (`shared/ruleSetAt.ts`) den Tag des Formulars vergleichen, also den
      Beginn des Rahmens (`written`) um die Tage zurückschieben, um die sich
      das Datum seither bewegt hat (`moveSeriesInstant`); `cutRuleSetAt`
      liest diesen Beginn dann in der Art des Formulars, nicht in der
      gemerkten, sonst rechnet es ihn ein zweites Mal um. Nicht für einen mit
      Uhrzeit gemerkten Beginn bei ganztägigem Formular: Ihn als
      Mitternacht des Geräts zu nehmen, ist genau der Fehler, den 2g-3d
      behob (Prüfrunde 4 von #275; der Test in Honolulu fängt ihn). Dort
      liest `movedTailRule` den gemerkten Beginn auf den Tagen des Geräts;
      östlich der Serie kann das der Folgetag sein (Gerät Auckland, Serie
      New York 09:00); der Weg dafür ist offen. Das Handy hat den Fehler
      auch, ebenso älter; seit 2g-3d liest es dasselbe Modul, ein Weg behebt
      ihn dort mit.
      Eine zweite Form (Prüfrunde 9: unter „Nur diesen Termin“ mit
      „Ganztägig“ an las das Feld Wiederholung den gemerkten Beginn auf den
      Tagen des Geräts) gibt es seit H14 (2g-3e-2) nicht mehr: Dort steht
      kein Feld Wiederholung mehr.
- [ ] **„Diesen und alle folgenden“ ab einem verschobenen ersten Termin:
      Monatstag aus dem falschen Tag** (älter als 2g-2d, Prüfrunde 10 von
      PR #271, 2026-12-12). Der Kalender hat den ersten Termin einer Serie
      auf einen anderen Tag gelegt (MO_TH: Montag 2. November auf Dienstag
      den 3.). Wer ihn öffnet, „Diesen und alle folgenden“ wählt und
      „Monatlich“ einstellt, sieht „am 3.“ (`ruleStartDay` = Datum des
      Formulars). Das Speichern hat nichts davor (`wholeFromCut`) und
      schreibt die ganze Serie ab ihrem Beginn am 2. neu, mit
      `FREQ=MONTHLY` ohne Tag: Sie läuft am 2. Ob es so kommt, entscheidet
      erst das Speichern (`planSeriesSplit` mit den Zeilen des Anbieters).
      Weg: denselben Plan schon beim Laden der Serie machen und dann wie
      bei der ganzen Serie den Tag am Beginn lesen, den das Speichern
      schreibt; oder beim Speichern den Tag, den das Feld zeigte, in die
      Regel schreiben. Am Handy ebenso prüfen.
- [ ] **Antwortdatei: zwei Lücken im Fehlersatz** (Prüfrunde 1 von 2-3e,
      2026-12-20): Scheitert das Eintragen einer Antwort in Aperio selbst
      (`ReplyResult::Failed`, etwa „sqlite error: database is locked“ beim
      Schreiben der Einstellungen), liest der Satz den englischen Text des
      Speichers roh vor. Weg: ihn wie jeden Fehler in Aperio sagen („in
      Aperio ist ein Fehler aufgetreten (…)“), etwa als Fehler des Kerns der
      Art `internal`. Und der Fehlersatz nennt das Vorkommen nicht, wie es
      „eingetragen“ und „ältere Antwort“ tun (`{{when}}`): scheitern die
      Antwort einer Person für die ganze Serie und ihre für ein Vorkommen
      beide, klingen die zwei Sätze gleich. Beides selten, beide Geräte
      gleich.
- [ ] **`writeErrorMessage` sagt `unsupported` und `forbidden` mit Code.**
      Die Termin-Fehlersätze (`eventWriteErrorMessage`) sagen beide Codes in
      Worten, mit der Erklärung des Anbieters. Die allgemeinen
      (`writeErrorMessage`, shared/errors.ts) enden in `errorMessage` und
      sagen „unsupported: <Englisch des Adapters>“, am Handy nur das
      Englisch: Aufgaben speichern, löschen und abhaken (TaskDialog,
      TaskView, am Handy TaskEditorModal und taskToggle), eine Aufgabenliste
      anlegen (CalDAV ohne Kalender-Home), Abschnitte, am Handy auch
      Schnell-Hinzufügen und Gruppen-Übertrag von Terminen. Beide
      Codes dort genauso übersetzen, ohne „Kalender“ zu nennen. Aus Prüfrunde
      2 der schreibgeschützten Kalender (2026-11-30).

### B15 · Gelöschte Termine einer Serie wiederherstellen `[ ]`

Toni, 2026-12-15, nach der Recherche wf_815a0fbc-3d5 (nur lesend). Heute
geht Löschen nur in eine Richtung: Es gibt keine Liste, kein Feld und kein
Rückgängig. Die Standards sehen das Wiederherstellen vor (die EXDATE
entfernen, RFC 5545; RFC 6638 §3.2.8 nennt es ausdrücklich). Bei den
Anbietern kann es nur Googles Weboberfläche (Papierkorb, 30 Tage); Exchange,
Graph und Apples Gerätekalender haben keine Schnittstelle dafür.

- [ ] **Liste der gelöschten Termine im Serien-Editor, je mit
      „Wiederherstellen“**, auf beiden Geräten. Die Liste kommt aus
      `deletedSlots` (`shared/seriesSplit.ts`), das Ausnahmen und abgesagte
      Zeilen schon zusammenführt. Je Anbieter:
  - Lokal: die Ausnahme aus `exceptions` nehmen (`update_event`).
  - CalDAV und iCloud: die EXDATE-Zeile entfernen, als Gegenstück zu
    `add_event_exdate`, mit If-Match. Live testen (iCloud, Nextcloud).
  - Google: die abgesagte Instanz wieder auf `confirmed` setzen. Das ist
    nicht dokumentiert, also zuerst live testen. Der Inhalt eines vorher
    geänderten Termins kann dabei verloren sein.
  - Exchange, Graph, Gerätekalender, iCal-Abos: den Knopf nicht anbieten.
    Bei Exchange käme nur mit einem neuen Muster alles auf einmal zurück,
    und die geänderten Termine gingen verloren.
  - Gäste: Für sie ist ein wiederhergestellter Termin eine neue Einladung,
    sie müssen neu zusagen (RFC 6638 §3.2.8). Vorher fragen, ob sie
    benachrichtigt werden, wie beim Speichern.
  - Falle: Ein herausgelöster Termin (lokal, Exchange, Gerätekalender)
    steht auch in den Ausnahmen, ohne Verweis auf den Termin, der an seiner
    Stelle steht. Ihn wiederherzustellen ergäbe ein Duplikat. Vorher
    unterscheiden: beim Herauslösen einen Verweis merken, oder einen
    passenden Einzeltermin suchen.
  - Kern: eine neue Methode im Adapter-Trait als Gegenstück zu
    `add_event_exdate`, mit `Unsupported` als Vorgabe, und eine Fähigkeit am
    Kalender, damit die Oberflächen den Knopf nur dort zeigen. Die
    Schutzgitter bleiben: CalDAV `mint_override` und Google `update_event`
    schreiben weiter nicht in einen gelöschten Platz.
  - Sync: Ein Wiederherstellen reist als ganze Zeile (`EventUpdated`), und
    das Zusammenführen nimmt die neuere ohne gemeinsamen Stand. Prüfen,
    dass eine ältere Zeile eines anderen Geräts es nicht still zurücknimmt.
  - Hilfe (Tutorial Termine, de und en): Sie schickt heute in die App des
    Anbieters (`web/src/content/docs/de/guides/tutorial/03-events.md` um
    Zeile 313).
- [ ] **Aperio erkennt sein Meeting an einem Exchange-Termin nicht wieder.**
      Der Link im Termin gibt ihm bei Exchange eine neue Kennung, gemerkt wird
      das Meeting unter der alten (`attach_meeting` in `videoconference.rs`,
      `attach_meeting_json` am Handy). Öffnest du den Termin neu, sagt der
      Editor, das Meeting sei nicht von Aperio, und bietet „Übernehmen“ statt
      „Meeting entfernen“ an. Unter der neuen Kennung merken, mit Kalender,
      Titel und Beginn, und wie bei Gruppen nach dem Element suchen. Gehört zu
      Stufe 10 des Warteschlangen-Bogens (O12), wie der nächste Punkt.
- [ ] **Nach „diesen und alle folgenden“ teilen sich zwei Serien ein Meeting.**
      Der Link steht in beiden, gemerkt ist das Meeting nur bei der alten.
      Entfernst du es dort, behält die neue einen toten Link, und nichts sagt
      es. Dasselbe beim Herauslösen eines Termins. Vor dem Löschen beim
      Anbieter nachsehen, wer das Meeting noch nutzt.
- [ ] **Entwickler-Doku zu CalDAV richtigstellen.**
      `web/src/content/docs/developers/adapters/caldav.md` (um Zeile 157)
      sagt, der Kopf einer Serie werde beim Überspringen eines Termins aus
      den Feldern des Kerns neu gebaut. Der Code fügt eine rohe EXDATE-Zeile
      ein (`crates/adapter-caldav/src/events.rs`, `add_event_exdate`).
      Nebenfund der Recherche.
- [ ] **iCloud: noch einmal speichern nach einer gescheiterten Umstellung.**
      Stellt eine Besprechung von der Datei-Einladung auf Einladungen des
      Servers um und scheitert der zweite Schritt, schreibt der Adapter die
      Gäste zurück (`write_in_two_steps`). Der Termin hat danach einen neuen
      ETag, der offene Editor den alten: Erneut speichern endet als „wurde
      anderswo geändert“. Nebenfund der Prüfrunde zu Stufe 4-1.
- [ ] **„Meeting erzeugen“ und „Meeting entfernen“ verwerfen Getipptes.** Beide
      Editoren setzen danach Ort und Beschreibung auf die gespeicherten Texte
      mit dem Link (`onEventChanged`). Was du dort getippt und noch nicht
      gespeichert hast, ist weg. Den Link stattdessen in das Getippte setzen
      und dort herausnehmen. Nebenfund der Prüfrunde 6 zu Stufe 6-2b.

### B16 · Aufräumrunde: alte Zöpfe abschneiden `[~]`

Toni, 2026-12-17: Nach vielen Umbauten soll weg, was niemand mehr braucht,
ohne Qualität oder Funktionen zu verlieren. Kartierung wf_4d5af00b-6e7
(sieben Kartierer, drei Prüfer, nur lesend): 80 Funde, keiner widerlegt, 13
von den Prüfern berichtigt, weil Teile doch noch gebraucht werden. Zusammen
etwa 11.000 bis 12.500 Zeilen, knapp 2 % des Projekts. Toni wählte: alle
Pakete, je ein PR, mit Prüfrunden nach der Abbruchregel; der Plan der Prüfer
gilt, nicht der erste Entwurf der Kartierer. Alle neun Pakete sind gebaut
(siehe Erledigt).

- [ ] **Aufräumen als Routine** (Toni: Skript und Termin). Nach jedem großen
      Bogen, spätestens alle zwei Monate: `npm run scout:unused -- --keep
      scripts/scout-unused.keep.json`, die neuen Kandidaten mit einem kleinen
      Prüf-Workflow widerlegen lassen, Bestätigtes als Paket bauen und, was
      bewusst bleibt, als Schlüssel in die Keep-Datei eintragen; Schlüssel,
      die nichts mehr treffen, dabei streichen. Dazu gilt
      ab jetzt: Wer einen Weg ersetzt, löscht den alten im selben PR oder
      trägt ihn mit Datum hier ein.
- [ ] **Kontaktfelder im alten Textformat** (niedrig). `ContactValue` liest
      noch blanke Texte von vor Migration 0040. Weg erst mit einer neuen
      Migration, die die Spalten umschreibt; sonst gingen E-Mail-Adressen und
      Nummern verloren.

Ohne Rückfrage festgelegt: Die ungenutzten Getter und Builder-Setter des
rrule-Forks bleiben (nah am Original, leichter abzugleichen). Die
`@available(iOS 16.0, *)` der Kurzbefehle bleiben, bis ein iOS-Build ihr Ziel
zeigt. Die LICENSE-Datei im cal-ffi-Modul bleibt.

### B17 · Todoist: auf API v1 umziehen `[ ]`

- [ ] **Kein Todoist-Konto funktioniert mehr.** Todoist hat REST v2 und
      Sync v9 abgeschaltet; beide antworten `410 Gone` (geprüft
      2026-12-19 bei der Kartierung von Stufe 1b-2, ohne Anmeldung), nur
      `/api/v1` antwortet noch. Der Adapter spricht fest REST v2 und
      Sync v9 (`crates/adapter-todoist/src/api.rs`, `PRODUCTION_BASE_URL`,
      `PRODUCTION_SYNC_URL`). Jeder Aufruf scheitert also als Protokollfehler
      („Todoist HTTP 410“), bis auf das Lesen der Freigaben einer Liste:
      `list_task_list_shares` verwirft jeden Fehler außer „ausgelastet“ und
      meldet niemanden (beim Umzug prüfen, ob das so bleiben soll). Umzug auf API v1: neue Basis-Adressen, Seiten
      über `next_cursor` (`{results, next_cursor}`), Kennungen aus Buchstaben
      und Ziffern (alte Zahlen-Kennungen über `id_mappings`), Fehler überall
      als JSON. Gecachte Aufgaben tragen die alten Kennungen; ob sie beim
      ersten Lesen neu angelegt oder umgeschrieben werden, ist beim Bau zu
      klären. Messbar erst mit einem Todoist-Testkonto.
- [ ] **Danach: eine abgehakte Aufgabe gilt in der Warteschlange als weg.**
      Todoists Liste nennt nur offene Aufgaben. Geht die Antwort auf ein
      Abhaken verloren, liest der Planer die Liste, findet die Aufgabe nicht
      und legt die Änderung als abgelehnt ab, obwohl sie ankam. Wo eine Liste
      Erledigtes weglässt, muss er vorher die einzelne Aufgabe erfragen
      (`Remaining::Gone` in `cal_core::operation`). Heute ohne Wirkung, weil
      kein Todoist-Aufruf durchkommt.

### B18 · Ein Kalender, den zwei Konten führen `[ ]`

- [ ] **Er steht zweimal da, unter demselben Konto.** Google vergibt für einen
      Feiertags- oder Teamkalender in jedem Konto dieselbe Kennung. Aperio
      zeigt dann zwei Zeilen, und beide nennen das Konto, über das Aperio ihn
      liest und schreibt; das andere fehlt. Welches das ist, kann nach jedem
      Start wechseln (die Registry kennt je Kennung ein Konto, das zuletzt
      gelistete gilt). Am Desktop war das schon so, am Handy seit Stufe 3-1
      des Vorgangs-Bogens (vorher nannte jede Zeile ihr eigenes Konto).
      Vorschlag: den Kalender einmal zeigen, mit fester Wahl des Kontos (eines
      mit Schreibrecht zuerst). Gefunden in der Prüfrunde von 3-1.

### B20 · Zwei Aperios auf einer Datenbank: eine Aktualisierung schreibt Altes zurück `[ ]`

- [ ] **Der Schutz gilt nur im eigenen Programm.** Begann eine Aktualisierung
      zu lesen, bevor eine Änderung ankam, wird sie verworfen. Woran Aperio
      das merkt (`refresh_generation` in `crates/host-core/src/cache/mod.rs`),
      steht nur im Arbeitsspeicher. Laufen zwei Aperios auf derselben
      Datenbank, schreibt das eine die alte Zeile über die neue des anderen
      und hält die Liste für frisch. Beide zeigen dann bis zur nächsten
      Aktualisierung das Alte. Vorschlag: den Zähler in `cache_sync_state`
      führen, in derselben Transaktion erhöhen und vergleichen; dabei auch
      `busy_generations` und den Nachweis für Termine (Entscheidung 106)
      umstellen, die sich beide auf ihn beziehen. Gefunden in der Prüfrunde
      von 4-2.

## 🟡 C. Bewusste Deferrals (dokumentiert, niedrigere Priorität)

### C1 · Task-Recurrence in EWS & Todoist (§9.1)
- [~] Todoist: `due_string` ↔ `TaskRecurrence` (aktuell out of scope)  
  ↳ Backlog-/On-Demand-Regeln round-trippen inzwischen verlustfrei über den §9.12-Extras-Block; es fehlt die einfache terminierte Regel — und ihr Fehlen ist als Capability deklariert, statt still zu scheitern.

### C2 · Task-Detailpunkte (§9 — geringere Konfidenz, in Agent-Notizen erwähnt)
- [~] TaskView-Filter-UI  
  ↳ Gruppierung (Status | Liste) steht auf beiden Oberflächen, Listen-Filter über Seitenleiste + Backlog-Dialog. Es fehlt der Filter nach Status / Priorität / Zeitraum.
- [~] Move/Copy-Prompts (Subtasks mitnehmen / Recurrence-Instanz vs. Regel / Reminder-Kompatibilität)  
  ↳ Geteiltes Urteil: Subtasks per ENTSCHEIDUNG gelöst (Kinder reisen immer, der Dialog sagt es) — der Prompt ist hinfällig. Recurrence-Scope für Termine gebaut. Offen bleibt die Reminder-Kompatibilität.
## ⚪ D. Geplant / Optional (DESIGN.md §25)

- [ ] 🚩 **Eigener Sync-Dienst über aperiocal.app, mit Push** (Toni,
  2026-12-01, noch zu planen): Toni hat jetzt einen eigenen Server. Nutzer,
  die sich nicht selbst um ein Sync-Ziel kümmern wollen, bekommen einen Sync
  über aperiocal.app: so unkompliziert wie möglich, Zero-Knowledge, stärkste
  Verschlüsselung (der Server sieht nie Klartext), vermutlich gegen eine
  kleine Gebühr. Offen: über eine Schnittstelle, die schon ein Adapter kann
  (etwa WebDAV), oder ein eigenes Protokoll; Konten, Bezahlung, Anmeldung in
  der App. Im selben Zug das Benachrichtigungs-Konzept über diesen Server
  neu denken (Push statt nur lokal geplanter Erinnerungen), damit
  Benachrichtigungen zuverlässiger ankommen. Die Nutzungsbedingungen sehen
  eigene, auch kostenpflichtige Dienste mit eigenen Bedingungen schon vor;
  Datenschutzerklärung und Store-Angaben (keine Server, kein Push) müssen
  dann mit.
- [ ] `.ics`-**Export** (§25, §17)
  ↳ In Arbeit als Einladung per Datei: `DESIGN-invitation-file.md`
  (Toni, 2026-11-28). M1 gemessen: iCloud bleibt still, wenn der Termin
  ohne Organisator-Zeile gespeichert ist.
- [ ] Einladung per Datei, Stufe 7, Lücken: „dieses und alle folgenden
  ändern“ teilt die Serie, der neue Teil ist ein neuer Termin mit neuer UID
  (braucht eine Einladung, der alte Teil eine Aktualisierung); ein Vorkommen,
  das Exchange als eigenen Termin herauslöst; Verschieben eines Vorkommens
  per Ziehen (`moveActions`). Heute bietet Aperio dort nichts an.
- [ ] Antwort auf eine Einladung per Datei findet ihren Termin nur im Cache
  und in lokalen Kalendern (Stufe 6): Ein Termin außerhalb jedes geladenen
  Zeitraums (Google hält nur ein Fenster) bleibt „kein Termin“. Lösung wäre
  eine Suche per UID beim Anbieter (CalDAV `calendar-query` auf UID, Google
  `iCalUID`, EWS über die UID-Eigenschaft) als neue Adapter-Methode.
- [ ] Antwortdatei ohne `DTSTART` gilt als unlesbar (der gemeinsame Leser
  verlangt ihn); RFC 5546 erlaubt ihn in einem `REPLY` wegzulassen. Outlook,
  Google und Apple schreiben ihn mit; erst bauen, wenn eine solche Datei
  auftaucht.
- [ ] 🚩 Google: Behält Google einen vom Organisator gesetzten
  `responseStatus` eines Gastes bei einem Termin mit `sendUpdates=none`?
  Bis gemessen hält Aperio die Antworten selbst (Stufe 6); behält Google
  sie, bekommt das Google-Plugin `record_guest_answer`.
- [ ] Einladung per Datei auf macOS: Mail.app mit Anhang öffnen; bis dahin
  speichert der Mac die Datei in „Downloads“ (`src-tauri/src/mail_handoff.rs`).
- [ ] Datei-Import: Ein geänderter Termin einer Serie kommt als eigener
  Termin ohne Kennung (`uid` leer, adapter-ical import.rs) und wird darum bei
  einem zweiten Import nirgends erkannt; er kommt doppelt, ohne dass Aperio
  fragt (Prüfrunde 7, 2026-11-30; die Anleitung sagt es). Erkennen über UID
  der Serie + RECURRENCE-ID, oder in der Import-Frage nennen.
- [ ] Sync-Konto wechseln, verschlüsselter Datensatz: Heute fragt Aperio
  „Zusammenführen?“ und lehnt nach dem Ja ab, wenn der Schlüssel fehlt
  (Toni, 2026-11-30: „Erst fragen, dann ablehnen“, bessere Lösung später).
  Besser: Die Vorschau (`preview_sync_account`, `preview_sync_account_json`)
  sagt, ob ein gespeicherter Schlüssel passt; fehlt er, fragt dieselbe
  Rückfrage gleich nach der Passphrase, statt nach dem Ja abzulehnen.
- [ ] 🚩 Einladung per Datei bei Google ungemessen: Sieht ein Gast mit
  Google-Konto den Termin trotz `sendUpdates=none` in seinem Kalender?
  (Dieselbe Frage gilt für Kopieren, Verschieben und Duplizieren eines
  Termins mit Teilnehmern nach Google: Aperio schreibt mit
  `sendUpdates=none` und behält die Teilnehmer; Prüfung 2026-11-30, kein
  Anbieter verschickt dabei Einladungen.) Lässt
  ein PATCH der privaten Eigenschaft `aperioInvitesByFile` andere private
  Schlüssel stehen? Bringt ein geändertes Vorkommen die Markierung der Serie
  mit? (`DESIGN-invitation-file.md`, Offen)
- [ ] 🚩 Einladung per Datei bei Google, Verschieben ungemessen (Prüfrunde 2,
  Funde 4, 5 und 8): Behält ein Termin beim Verschieben in einen anderen
  Kalender desselben Google-Kontos seine UID und die Markierung
  `aperioInvitesByFile`, und was tut Google mit einer UID, die im Konto schon
  vorkommt? Toni hat derzeit kein Google-Konto (2026-11-28); messen, sobald
  eines da ist. iCloud und Exchange verschieben solche Termine seit
  2026-11-29 beim Anbieter (`move_event`); für Google wäre es `events.move`
  im Google-Plugin, bis dahin bekommt der Termin dort eine neue UID.
  Ein Termin, der auch das Konto wechselt, nach Google hinein: Google nimmt
  beim gewöhnlichen Anlegen keine UID an, nur `events.import`; ebenfalls
  messen.
- [ ] Verschieben eines Termins, den iCloud selbst einlädt (mit Organisator),
  zwischen zwei iCloud-Kalendern: Aperio legt an und löscht, und das Löschen
  eines Termins mit Organisator sagt den Gästen ab (Runde 4); neu eingeladen
  wird niemand. Seit PR 10a fragt Aperio vorher. Mit WebDAV `MOVE` messen, ob
  iCloud dabei still bleibt, und dann alle Termine im selben Konto so
  verschieben.
- [ ] Druckfreundliche Kalenderansichten (§25)
- [ ] Visual Design / Farbpalette / Theming / Icon-Set — wird vom Auftraggeber nachgeliefert (§25)
- [ ] Mobile Companion App (Szenario A) — strategisch verschoben (§25.1)
- [ ] Thunderbird-Integration — optional, via CalDAV möglich (§25)
- [ ] 🚩 **iCloud-Erinnerungen als Aufgabenadapter** (Recherche 2026-10-15,
      Toni): Home Assistant 2026.10 (2026-10-07) zeigt iCloud-Kalender und
      -Erinnerungen, über die Python-Bibliothek pyicloud (timlaing/pyicloud;
      home-assistant/core#180735, #181058). Das ist keine neue offizielle
      Apple-Schnittstelle, sondern die private Webseite iCloud.com:
      Erinnerungen über CloudKit (Container `com.apple.reminders`, Zone
      „Reminders“, Titel und Notizen als protobuf-CRDT-Dokument), die
      Anmeldung wie im Browser (SRP-6a bei idmsa.apple.com mit dem
      Hauptpasswort der Apple-ID, kein app-spezifisches; dann ein 2FA-Code und
      ein Vertrauens-Token; mit erweitertem Datenschutz zusätzlich eine
      Freigabe auf einem Apple-Gerät). Die Kalender brächten nichts Neues,
      CalDAV geht.

      Gewinn: Erinnerungen auf Windows und Android — auf dem iPhone gehen sie
      schon über das Gerätekonto (EventKit) —, dazu Unteraufgaben,
      Markierungen, Tags und Abgleich per Sync-Token. Aufwand groß: ein
      SRP-Client, ein barrierefreier 2FA-Schritt auf Desktop und Handy (gibt
      es noch nicht; `interactive_auth` ist einmalig, die Formulare kennen
      keinen Code-Schritt), ein CloudKit-Client, der CRDT-Codec, die Sitzung
      als gerätelokales Geheimnis (die Windows-Anmeldeinformationen fassen nur
      rund 1.280 Zeichen). Vorlagen: pyicloud (Python) und kei (Rust, MIT) für
      die Anmeldung.

      Risiken: inoffiziell; Apples iCloud-Bedingungen nennen automatisierten
      Zugriff unter den verbotenen Störungen (V.B Nr. 10); die Anmeldung brach
      2023, 2024 (SRP-6a) und 2026 mehrfach; die Erinnerungen-Unterstützung
      gibt es in pyicloud erst seit 2.5.0 (April 2026) und ist noch unreif
      (Titeländerungen kommen nicht an, Fälligkeiten erscheinen in UTC).
      Nächster Schritt, wenn es dran ist: ein Spike mit Tonis Konto —
      anmelden, Listen und Erinnerungen lesen —, dann entscheiden.

---

## ✔ Erledigt

Alles vollständig Erledigte, in derselben Ordnung wie oben. Ein Punkt, der
oben noch Offenes hat, steht hier mit seinem erledigten Teil unter demselben
Titel.

### 🔴 A. Große fehlende Subsysteme — erledigt

#### A4 · Videokonferenz-Adapter (§11) — WebEx steht, der Rest ist offen — erledigte Punkte

- [x] Echte REST-/OAuth-Implementierung für WebEx statt `VcError::Unsupported` (§11.1)
- [x] Meeting-Link am Event; `create_meeting` erzeugt + speichert ihn (§11.2)
- [x] Frontend: „Meeting erstellen" + „Direkt beitreten"-Button (§11.2)
#### A7a · Wie oft die Daten hinter den Widgets frisch werden `[x]`
Gerätebefund: das Widget hing tagelang hinterher, geschätzt ein bis zwei
Aktualisierungen am Tag. ZWEI unabhängige Ursachen, beide behoben.

**Erstens holte die Hintergrundrunde die Kalender überhaupt nicht.** Sie rief
`syncNow` — das ist die GERÄT-ZU-GERÄT-Maschine, die die Änderungen eines Peers
über WebDAV trägt und von iCloud oder Google nichts weiß. `refreshExternalCache`
hing ausschließlich an manuellen Knöpfen. Eine Hintergrundrunde hat also nie
etwas von den Konten geholt und danach einen Widget-Snapshot aus einem
unberührten Cache geschrieben — sieht richtig aus, ist immer einen Warm-Durchlauf
alt. Jetzt: Warm-Durchlauf anstoßen, Peer-Sync währenddessen, dann höchstens
15 Sekunden auf den Durchlauf warten, dann erst Erinnerungen und Snapshot. Ein
BUDGET, kein Abwarten bis zum Ende: die kurze Task-Klasse hat rund 30 Sekunden
insgesamt, und ein abgelaufener Task zählt bei iOS als Fehlschlag und kostet
künftige Zeit. Was liegt, wird geschrieben; der Rest kommt in der nächsten Runde,
weil der Warm-Durchlauf je Container speichert und nicht erst am Ende.

**Zweitens war es die falsche Task-Klasse.** `expo-background-task` reicht einen
`BGProcessingTaskRequest` ein — im Quelltext nachgelesen, `BackgroundTaskScheduler.swift`,
Kennung `com.expo.modules.backgroundtask.processing`, Info.plist nur
`UIBackgroundModes: ["processing"]`. Das ist Apples Klasse für lange
Wartungsarbeit („can take minutes to complete"), die das System bei UNTÄTIGEM
Gerät ausführt, bevorzugt am Ladekabel, praktisch also nachts; nimmt man das
Telefon in die Hand, bricht sie ab. `BGAppRefreshTask` ist die andere Klasse —
rund 30 Sekunden, dafür über den Tag verteilt nach Nutzungsmuster, und von Apple
ausdrücklich für „fetching new content, updating widgets" vorgesehen.
Gebaut ist deshalb ein ZWEITER Wecker unter eigener Kennung
(`modules/cal-ffi/ios/BackgroundRefresh.swift`): der Processing-Task macht
weiter die schwere Nachtrunde, der neue ist die kurze Aufholrunde. Eine gemeinsame
Kennung ginge nicht — ein zweites `submit` ersetzt den offenen Request, die
beiden Klassen würden sich gegenseitig löschen.
Er führt DIESELBE Arbeit aus: `runTasks` startet jede registrierte
TaskManager-Aufgabe für diesen Launch-Grund, also unsere Hintergrund-Sync-Aufgabe.
Kein zweiter Codepfad.
`AperioTaskServiceHelper.h/.m` findet Expos `EXTaskService` per Namen zur
LAUFZEIT, damit dieses Modul nicht gegen ExpoTaskManager linken muss; fehlt es,
kommt nil zurück und der Wecker tut still nichts.
Alles scheitert weich: kein Task-Service, keine erlaubte Kennung, ein abgelehntes
`submit` — jeweils eine Logzeile, und die App ist wie vorher.
⚠️ Ungeprüft, und der native Teil ist hier nicht übersetzbar.
GRENZE, die zu kennen wichtig ist: auch BGAppRefreshTask ist keine Zusage. Apple
schreibt, eine selten benutzte App bekommt unter Umständen GAR KEINE Refresh-Zeit.
Realistisch mehrmals täglich statt ein- bis zweimal — nicht alle 15 Minuten.
Was NICHT geht: stille Push-Nachrichten bräuchten einen Server und sind auf
wenige pro Gerät und Tag gedrosselt; iOS 26 bringt mit `BGContinuedProcessingTask`
nur eine Klasse für vom Nutzer angestoßene Vordergrundarbeit.

#### A7 · Mobile Widgets (iOS zuerst) `[~]` — erledigte Punkte

- [x] **Schritt 0** — App-Group-Entitlement allein (`plugins/withAppGroup.js`),
      ohne Widget und ohne Datenbank-Umzug. Beantwortet: signiert die
      Capability überhaupt gegen unser Profil? Genau daran scheiterte Bau #5
      mit `aps-environment` (damals `withoutPushEntitlement.js`; seit SDK 58
      lässt expo-notifications mit `enableRemoteNotifications: false` die
      Push-Berechtigung weg).
- [x] **Schritt 1** — Widget-Target über `@bacons/apple-targets`  
  ↳ Erledigt: Target an drei Stellen verdrahtet; das Widget wurde seither AUF dem Telefon beobachtet, was nur eine installierte, signierte Extension kann.
      (`mobile/targets/widget/`), feste Zeile, keine Daten. Beweist, dass das
      Target angelegt, signiert und installiert wird.
      **Eine Extension ist eine ZWEITE App-ID** (`com.aperio.mobile.widget`)
      mit eigenem Profil und eigener App-Groups-Berechtigung. EAS kann sie
      nicht unbeaufsichtigt anlegen — einmal `eas credentials` interaktiv,
      sonst: „Credentials are not set up".
      Ohne `ios/`-Verzeichnis liest eas-cli die Targets NICHT per Prebuild,
      sondern aus `extra.eas.build.experimental.ios.appExtensions` — fehlt der
      Eintrag, kennt es nur die App. Eine Target-Auswahl gibt es dabei nicht:
      „All: Set up all the required credentials" läuft über ALLE Targets, die
      es kennt. Erkennbar an zwei „Setting up credentials for target …"-Blöcken.
- [x] **Schritt 2a — ZURÜCKGENOMMEN.** Die Datenbank zog in den
      App-Group-Container und ist inzwischen wieder heraus
      (`modules/cal-ffi/ios/DatabaseLocation.swift`).
      Gegenstandslos wurde der Umzug schon durch 2b/2c: das Widget liest den
      Snapshot, nicht die Datenbank. Er war aber nicht bloß überflüssig, sondern
      tödlich — iOS beendet eine App mit `0xdead10cc`, wenn sie beim
      Suspendieren eine Dateisperre auf etwas im GETEILTEN Container hält, und
      genau das tut eine offene WAL-Verbindung, prozesslebenslang. Dieselbe
      Verbindung im eigenen Sandbox-Container wird gar nicht beobachtet.
      Im Absturzbericht steht kein Code von uns: der Haupt-Thread wartet
      untätig in seiner Run-Loop. `RUNNINGBOARD`-Code `3735883980` =
      `0xdead10cc` ist der ganze Befund.
      Der Rückweg trägt dieselbe Beweislast wie der Hinweg: kopieren, Größen
      vergleichen, testweise öffnen, DANN die Marker-Datei löschen (der
      Umschaltpunkt), zuletzt die Container-Kopie. Die Marker-Datei — und nicht
      die Existenz einer Datei — entscheidet weiterhin, welche Kopie lebt.
      ⚠️ Weiterhin einseitig: eine App-Version VOR dem Umzug sucht in
      Application Support, findet dort aber jetzt wieder alles.
- [x] **Schritt 2b/2c** — Widget 1 mit echten Daten, über eine SNAPSHOT-Datei  
      NACHTRAG (Gerätebefund): ein laufender Termin verdeckte alles, was IN ihm
      lag. Ein Blocktermin „Arbeitszeit 10–16" gewann ab 10:00 gegen jede
      Besprechung darin, und je länger er lief, desto sicherer — die Sortierung
      nahm den START. Jetzt ordnet ein LAUFENDER Termin nach seinem ENDE, womit
      der innerste zuerst kommt; dieselbe Begründung wie bei ganztägigen, nur
      eine Stufe früher.
      Das musste an DREI Stellen: der Schlüssel hängt jetzt an der Uhr, und die
      App friert ihre Antwort Stunden vor dem Zeichnen ein. Also sortieren
      `Snapshot.swift` und `WidgetStore.kt` zur RENDERZEIT neu — beide Zeitachsen
      legen ohnehin je einen Eintrag auf jeden Start und jedes Ende, also genau
      auf die Momente, an denen sich die Reihenfolge ändern kann.
      `widgetSnapshotWire.test.ts` bewacht, dass beide es weiter tun.
  ↳ Erledigt inkl. der dreisprachigen Neusortierung zur Renderzeit. Was bleibt, sind benannte Randfälle, keine fehlende Implementierung.
      statt über den mitgelinkten Rust-Kern. Beim Ausarbeiten von 2b fiel die
      Annahme, auf der der Linking-Plan stand:
  Die Datenbank ändert sich NUR, wenn die App läuft oder ihr
  Hintergrund-Sync läuft — ein anderer Schreiber existiert nicht. Ein Widget,
  das die Datenbank selbst liest, sähe also exakt dieselben Bytes wie eine
  Datei, die die App beim Hinausgehen schreibt. Der Linking-Weg kaufte
  dieselbe Aktualität für 21 MB Bibliothek ein ZWEITES Mal im Bundle, plus
  SQLite-Migrationen in einem Prozess, den iOS jederzeit abschießt.
  Gebaut ist deshalb: `shared/widgetSnapshot.ts` leitet ab (getestet),
  `mobile/src/state/widgetSnapshot.ts` sammelt an denselben Auslösern wie
  Erinnerungen und App-Badge, `WidgetSnapshotStore.swift` legt die Datei
  atomar in die App Group und stößt WidgetKit an, `targets/widget/` decodiert
  nur noch.
  Die Texte reisen MIT dem Snapshot: die Sprache ist die in der App
  gewählte, und die kann eine Extension nicht lesen.

- [x] **Schritt 3** — Widget 3 „Nächster Termin" (`targets/widget/NextUp.swift`):  
  ↳ Erledigt. Zwei Stellen der Prosa sind ungenau statt unvollständig: der Countdown tickt NICHT sekündlich — NextUp.swift:107 baut pro Timeline-Eintrag einen String.
      eine Zeile plus Countdown, Familien `.accessoryRectangular` und
      `.accessoryInline` (Sperrbildschirm). `.accessoryCircular` bewusst NICHT —
      es fasst einen Glyph oder eine Zahl, und beides kann nicht sagen, WAS
      ansteht.
      Der sichtbare Countdown tickt, die Sprachausgabe nicht: die Zeile ist EIN
      Element mit festem Label, damit VoiceOver nicht im Sekundentakt
      dazwischenredet.
      Angefangene Termine kippen von „in 25 Minuten" auf „Läuft bis 11:00" — ein
      Countdown allein würde negativ und damit unsinnig, genau in dem Moment, in
      dem die Zeile am meisten zählt.
      `RelativeDateTimeFormatter` formatiert in der GERÄTE-Sprache, nicht in der
      App-Sprache. Bewusste Ausnahme auf derselben Grundlage wie Uhrzeiten: es
      ist Zeitformatierung mit Pluralregeln für jede Sprache, die iOS mitbringt,
      und selbstgebaut wäre es in beiden schlechter.
      NUR terminierte Einträge — ganztägige sind gefiltert. Gerätetest 2026-08-03:
      ein 42-Tage-Urlaub als ganztägiger Termin besetzte das Widget für 42 Tage.
      Ein Countdown auf etwas Ganztägiges hat keinen Moment, auf den er zählt.
      Der leere Zustand ist deshalb ein eigener Satz („Nichts mit Uhrzeit.") und
      nicht „Nichts geplant." — letzteres wäre schlicht falsch, während jemand
      im Urlaub ist.
      Widget 1 („Als Nächstes") liegt seit dem Gerätetest ebenfalls auf dem
      Sperrbildschirm: `.accessoryRectangular`, DREI EINZEILIGE Zeilen (Apples
      eigenes Beispiel für diese Familie sind „die drei obersten To-dos") — mit
      Abhak-Knopf (24pt statt 28pt). Interaktive Widgets laufen ab iOS 17 auch
      auf dem Sperrbildschirm; sie dort wegzulassen war eine Design-Entscheidung
      und keine Grenze, und sie war falsch: Apples eigene Erinnerungen können es.
      `containerBackground` hängt an der Familie und sitzt in der VIEW, nicht in
      der Configuration: ein Accessory wird im System-Material gezeichnet.
      „Nächster Termin" bleibt bewusst nur lesend — ein Countdown-Widget, das
      überwiegend Termine zeigt, braucht keinen Haken.
      ⚠️ Der Rest ungeprüft auf dem Gerät.
- [x] **Sprache der Widgets** — Gerätetest zeigte „in 17 hours" auf einem
      deutschen Telefon. URSACHE: `Locale.current` wird in einer Extension mit
      den Lokalisierungen ihres BUNDLES verschnitten, und ein Widget-Target ohne
      `.lproj`-Ordner deklariert keine — es fällt also auf die Entwicklersprache
      zurück, egal was das Telefon eingestellt hat.
      FIX: der Snapshot trägt Aperios Sprach-Tag; `localeFor` kombiniert die
      SPRACHE der App mit der REGION des Telefons und wird jedem Formatter
      explizit übergeben. Beides aus einem Tag zu ziehen würde die Wörter
      reparieren und die Zahlen kaputtmachen — ein Deutscher in den USA will
      12-Stunden-Zeiten.
      Betraf nicht nur den Countdown, sondern auch Wochentage und Monate im
      Listen-Widget.
- [x] **Sortierung: laufende Ganztagestermine sind nicht „als Nächstes"** —
      Gerätetest: auf dem Sperrbildschirm standen NUR ganztägige Termine, keine
      Aufgaben. Ursache: sortiert wurde nach `at`, und ein 42-Tage-Urlaub hat
      seinen Start Wochen in der Vergangenheit — also ganz vorn, sechs Wochen
      lang, und bei drei Zeilen verdrängt das alles Echte.
      FIX: unterminierte Einträge sortieren nach ihrem ENDE. Ein Ganztagestermin
      landet dort, wo er aufhört zu gelten: ein einzelner Tag bleibt bei den
      Terminen dieses Tages, ein sechswöchiger Urlaub rutscht sechs Wochen
      nach hinten. Dieselbe Lesart stellt eine unterminierte Aufgabe HINTER die
      Termine des Tages — ein Termin besitzt eine Stunde, die Aufgabe den Tag.
      Terminierte Einträge sortieren weiterhin nach Start, auch laufende: ein
      Termin, in dem man gerade sitzt, ist das Unmittelbarste, was es gibt.
      ⚠️ Ungeprüft auf dem Gerät.

- [x] **Schritt 4** — Abhaken aus dem Widget (`targets/widget/Actions.swift`,
      `mobile/src/state/widgetActions.ts`). Die Extension schreibt NICHT die
      Antwort, sondern die FRAGE: eine Datei pro Tipp in die App Group, die die
      App über `setTaskStatusTo` abarbeitet — denselben Aufruf, den die
      Tagesstart-Übersicht nutzt. Abschließen kaskadiert auf Eltern und Kinder,
      weist auf geteilten Listen zu, schaltet Wiederholungen weiter und stellt
      einen Sync-Push ein; nichts davon ist aus einem Extension-Prozess
      erreichbar, und es hier nachzubauen wäre der Weg, auf dem Widget und App
      auseinanderlaufen.
      EINE Datei pro Aktion, nie eine gemeinsame: zwei Prozesse schreiben da
      hinein, und ein read-modify-write verliert den Tipp, der das Rennen
      verliert.
      Das Widget blendet bereits eingereihte Zeilen aus, sonst wirkt der Knopf
      tot. Eine Aktion wird nach dem VERSUCH gelöscht, nicht erst nach Erfolg —
      sonst bliebe eine unausführbare Aktion für immer stehen und mit ihr die
      unsichtbare Zeile.
      A11y: die Aufgabenzeile IST das Kontrollkästchen — `Toggle(isOn:intent:)`
      mit der ganzen Zeile als Label, nicht Text plus Knopf daneben. Ein Element
      statt zwei, und VoiceOver liefert Inhalt, Rolle und Zustand in einem Wisch.
      `Toggle(isOn:intent:)` nimmt einen NORMALEN `AppIntent` — `SetValueIntent`
      braucht nur `ControlWidgetToggle` (Kontrollzentrum). Der gewünschte
      Zielzustand steckt in den Intent-Parametern, nicht im Toggle.
      Eigener `ToggleStyle` (Kreis statt Schalter): die Interaktion hängt am
      `Toggle`, nicht am Style, also ändert ein Style, der nur zeichnet, nichts
      am Verhalten.
      `isOn` ist IMMER false — eine erledigte Aufgabe steht nicht im Snapshot,
      eine gerade abgehakte blendet das Overlay aus. Es gibt hier keinen Zustand,
      der mit der App auseinanderlaufen könnte.
      Der Tipp läuft über `applyTaskToggle`, NICHT über `setTaskStatusTo(…,
      'completed')`. Der Abhak-MODUS ist eine gesynct Einstellung: unter „cycle"
      geht ein Tipp offen → in Arbeit → erledigt. Hart auf erledigt zu schreiben
      hätte das Widget zur einzigen Oberfläche gemacht, die die Einstellung des
      Nutzers ignoriert. Die eingereihte Aktion heißt darum `toggle`, nicht
      `complete` — das Widget bittet um dasselbe wie ein Tipp in der App, und die
      App entscheidet, was das heißt.
      Der Zustand steht an der Zeile: leerer Kreis = offen, halb gefüllt = in
      Arbeit, plus das Wort in der Ansage. Eine schreibgeschützte Projektion
      bekommt das Wiederholungs-Symbol statt eines Kreises — ein Kreis, den man
      nicht anhaken kann, ist ein lügendes Bedienelement.

#### A9 · Termingruppen `[x]` — Stufen 0 bis 3 stehen
Derselbe Termin liegt heute mehrfach in Aperio (Outlook für die Kollegen, Kopie
im Privatkalender für Alexas Erinnerungen, dazu die Kalender der Kollegen), und
Aperio weiß nichts davon: mehrfache Zeilen, mehrfaches Nachziehen bei jeder
Verschiebung, und ein Meeting-Link an einem zufällig gewählten davon.
Eine Gruppe ist eine Aussage von Aperio über fremde Daten — „diese Termine meinen
dieselbe Verabredung" —, lebt im eigenen Datensatz und erreicht keinen Anbieter.
Sie ersetzt die heutige Ja/Nein-Rückfrage beim Meeting-Verknüpfen ersatzlos.
Vollständiger Entwurf samt der schwierigen Teile (woher die Mitgliedschaft kommt,
wie eine Gruppe anbieterseitige Kennungswechsel überlebt, was bei fehlenden
Schreibrechten passiert) und einem Stufenplan: `DESIGN-event-groups.md`.

Gebaut sind die Stufen 0 bis 3: Modell und Synchronisation, das Falten in allen
sechs Ansichten, das Mitziehen einer Bearbeitung in allen drei Umfängen (ganze
Serie, nur dieses Vorkommen, dieses und alle folgenden), Erkennung samt
Vorschlagszeile mit endgültigem „Nein", das Meeting an der Gruppe und die
Selbstheilung nach Kennungswechseln. Nichts davon lief bisher auf einem Gerät.

↳ Behoben (2026-11-28, gefunden im Handtest): Nach dem Speichern einer
Exchange-Serie aus der Gruppen-Ansicht fand diese den Termin nicht mehr und
nannte ihn danach ungruppiert. Ursache: Exchange faltet den ChangeKey in die
Kennung, jedes Speichern vergibt also eine neue; die Mitgliedschaft folgte
nur einem Kalenderwechsel, und der Zwischenspeicher lieferte bis zum nächsten
Abruf die alte Kennung. Jetzt hängt der Host das Mitglied beim Speichern um,
still und lokal wie die Heilung (`EventGroupsRepo::follow_saved_event`), und
schreibt die gespeicherte Zeile unter der neuen Kennung in den
Zwischenspeicher (`write_through_renamed_series`), auf Desktop und Handy. Die
wartende Gruppen-Ansicht und die Mitzieh-Frage folgen der neuen Kennung
(`noteSavedEvent`), die Ansicht liest nach jeder Änderung neu. Exchange
vergibt nach dem Hinzufügen oder Entfernen einer Wiederholung jetzt die Art
von Kennung, die das nächste Lesen liefert (`saved_kind`).
↳ Auch behoben (2026-11-28): Die Heilung, die Mitglieder nach einem Abruf
wiederfindet, fragt zuerst nach dem Element und erst dann nach der Signatur
(`cal_core::plan_repairs_with` mit `host_core::cache::item_key`). Ein
Exchange-Termin, dessen Kennung eine Änderung erneuert hat, wird damit auf
jedem Gerät wiedergefunden, auch wenn dieselbe Änderung Titel oder Beginn
geändert hat: nach einer Einladungsantwort, „nur dieses Vorkommen löschen",
einer Änderung in Outlook oder auf einem anderen Gerät. Das gilt für Gruppen,
Farben, Meetings und private Erinnerungen. Die Gruppen-Ansicht fragt unter der
Kennung, die der Termin jetzt hat (`currentSeriesId`), Desktop und Handy. Ein
Kalenderwechsel aus einem Editor mit veralteter Kennung nimmt Gruppe und
private Erinnerungen auch von der Kennung des gehaltenen Stands mit
(`EventWriteTicket::held_id`).

- [ ] 🚩 Gruppen-Ansicht, verschobener Termin (Prüfrunde 3, 2026-11-28):
  Verschiebt jemand einen gruppierten Exchange-Termin auf einen anderen Tag,
  folgt die Ansicht der neuen Kennung, liest aber den alten Tag; dort heilt
  nichts, und das Mitglied bleibt bis zum nächsten passenden Abruf auf der
  alten Kennung. Die Ansicht findet die Gruppe trotzdem, weil sie sich alle
  Kennungen merkt. Auf dem Desktop vergisst sie diese aber, sobald ein
  Editor sie verdeckt (DialogHost zeigt nur den obersten Rahmen und baut sie
  danach neu). Weg: die früheren Kennungen am Rahmen halten, oder die
  Ansicht liest den Termin so, wie er jetzt ist (neuer Tag).

Als **Entwurf** liegt daneben Stufe 4: die Meeting-Kalender als echte Kalender
sichtbar machen und ihre Zeilen automatisch mit dem Termin gruppieren, zu dem
sie gehören — über die Beitritts-URL, also über eine Kennung statt über eine
Ähnlichkeit. Das ersetzt die einzige Heuristik im Projekt, die still Daten
unterdrückt (`withoutDuplicateMeetings`). Entscheidungsgrundlage im Entwurf.

**Stufe 0 und 1 sind gebaut**: Migration 0035/0036, `EventGroupsRepo`, Sync über
`event_group.updated`/`.dissolved` samt Snapshot und Auflösungs-Marken, die
Aktion „Gehört zusammen mit…" in beiden Oberflächen, und das Zusammenfalten auf
allen sechs Ansichten (Desktop Tag/Woche/Monat/Agenda, mobil Tagesliste und
Agenda). Offen bleiben Stufe 2 (Bearbeitungsumfang über die Mitglieder, mit
ehrlicher Meldung über das, was nicht ging), Stufe 3 (Erkennung + Vorschlag; das
Meeting wandert an die Gruppe) und die Selbstheilung über die gespeicherte
Signatur, wenn ein Anbieter eine Kennung neu vergibt.

#### A8 · Sprachbefehle (Siri / Kurzbefehle, iOS zuerst) `[x]` — code-vollstaendig — erledigte Punkte
Termine und Aufgaben per Sprache anlegen, mit Kalender- bzw. Listenwahl.

WARUM NUR iOS: Google bietet **keinen** Built-in Intent für Kalendertermine
(Referenz geprüft — Produktivität kennt nur Listen). Der Assistant schreibt in
Google Kalender, eine Drittanbieter-App kann sich dafür nicht anmelden. Unter
iOS löst Siri getippte `Date`-Parameter dagegen selbst auf — kein NL-Parser
nötig. Für Deutsch gäbe es auch keinen: die Rust-Crates sind Englisch-only,
`chrono-node` führt Deutsch nur als TEILWEISE unterstützt.

GRENZE, die die Form bestimmt: ein `Date` darf NICHT in der Kurzbefehl-Phrase
stehen. „Termin morgen um 11 in Aperio" in einem Satz geht nicht; Siri fragt die
Parameter nach. Für einen Screenreader-Nutzer ist der geführte Dialog eher ein
Vorteil.

- Live Activities: überholt durch A12. Ab iOS 26 plant Aperio sie ohne Push
  im Voraus ein (`Activity.request(..., start:)`).
- Einstieg: `mobile/plugins/`, `mobile/modules/cal-ffi/ios/CalFfiModule.swift`
  (Datenbankpfad), `crates/cal-ffi/src/host.rs` (Lesepfad).


- [x] **Schritt 1** — beweisen, dass App-Target-Swift Siri überhaupt erreicht:  
  ↳ Erledigt: zwei Config-Plugin-Mods (dangerous mod schreibt die Dateien, Xcode-Mod hängt sie in die Build-Phasen). Gerätetest bestätigt.
      `plugins/withAppShortcuts.js` kopiert `mobile/ios-app/AperioShortcuts.swift`
      ins generierte App-Target und trägt es ins Xcode-Projekt ein. Inhalt: EIN
      Kurzbefehl, der nur die App öffnet.
      Der `AppShortcutsProvider` MUSS im Haupt-App-Target liegen — Apples
      Framework-Ausweg (`AppIntentsPackage`) gilt nur für Frameworks, nicht für
      die statischen Bibliotheken, zu denen Expo-Module übersetzen. Ein Pod
      scheidet damit aus.
      ✅ Gerätetest: Kurzbefehl erscheint, „Hey Siri, öffne Aperio" startet die
      App. Der Weg trägt.
- [x] **Schritt 2** — `CreateEventIntent` mit Titel + `Date`. Siri löst die  
  ↳ Erledigt (feste 60 Minuten; Kalender fällt auf zuletzt genutzt → erster schreibbarer zurück). Durch den Gerätetest von Schritt 2b end-to-end belegt.
      gesprochene Zeit selbst auf; wir reihen die Anfrage in dieselbe
      Aktions-Warteschlange wie der Widget-Haken und die App legt sie beim
      Hereinkommen an.
      `openAppWhenRun = true`, und das ist der Unterschied zum Widget: ein Haken,
      der eine Zeile verschwinden lässt, darf Minuten später wirken; ein
      gesprochenes „neuer Termin" nicht — man sagt es, schaut nach und findet
      nichts.
      Dauer fest 60 Minuten (Siri gibt einen Moment, keine Spanne), Kalender =
      zuletzt genutzter, sonst der erste beschreibbare.
      `state/widgetActions.ts` → `queuedActions.ts` umbenannt: es bedient jetzt
      zwei Absender, der alte Name hätte gelogen.
      ⚠️ Ungeprüft. Das beim Gerätetest gemeldete „Aperio crashed" kam NICHT von
      hier — es war `0xdead10cc` (siehe Schritt 2a der Widgets). Der Kurzbefehl
      startet die App in den Hintergrund und lässt sie kurz darauf suspendieren,
      also traf er das Muster nur besonders zuverlässig.
- [x] **Schritt 2b** — deutsche Phrasen.  
  ↳ Erledigt: Phrasen in `de.lproj/AppShortcuts.strings`, geschlüsselt über den englischen Originalstring; ein vitest hält beide Dateien synchron.
      GERÄTEBEFUND, der die Notwendigkeit belegt: „erstelle einen neuen Termin
      mit Aperio" landete im APPLE-Kalender — erkennbar daran, dass dessen
      Rückfrage bei Terminüberschneidung kam.
      Zwei Ursachen, beide behoben. Erstens stand die deutsche Phrase als
      LITERAL im Swift-Array. Das ist die Entwicklungssprache; Siri sucht den
      Phrasensatz für SEINE Sprache in `<lang>.lproj/AppShortcuts.strings`,
      verschlüsselt nach der ENGLISCHEN Phrase. Ein deutscher String im Array
      wird als englischer registriert und einem deutschen Siri nie angeboten.
      Zweitens gab es je Intent nur EINE Formulierung. Siri muss den gesprochenen
      Satz fast wörtlich treffen; „mit" statt „in" genügt zum Verfehlen.
      Gebaut: `mobile/ios-app/de.lproj/AppShortcuts.strings` (nur Phrasen — der
      Dateiname ist fest, in `Localizable.strings` wirken sie nicht) und
      `de.lproj/Localizable.strings` (Titel, Beschreibungen, Parameternamen,
      Siris Rückfragen). Sechs Formulierungen für den Termin-Intent, „in"- UND
      „mit"-Formen. `withAppShortcuts.js` kopiert das `.lproj` und trägt es als
      Bundle-Ressource ein; das `.lproj` im PFAD macht die Lokalisierung, keine
      Variant-Group — dieselbe Form, die Expos eigenes `locales` benutzt.
      `${applicationName}` ist in JEDER Phrase Pflicht, sonst bricht der Bau ab.
      `src/intl/shortcutLocalization.test.ts` hält beide Seiten zusammen und
      schlägt nachweislich fehl, wenn eine Phrase ohne ihren Schlüssel wandert.
      ✅ Gerätetest: Termine per Sprache landen jetzt in Aperio statt im
      Apple-Kalender. `INAlternativeAppNames` wird also nicht gebraucht.
- [x] **Apple Intelligence (Assistant Schemas) — GESCHLOSSEN, mit Beleg.**
      Das wäre der Weg gewesen, der Siri FREIE Rede erlaubt statt einer festen
      Phrase: `@AssistantIntent(schema: .calendar.createEvent)`, und damit
      „erstelle einen Termin am Montag von 11 bis 13 mit dem Titel Essen kochen".
      **Es gibt im iOS-SDK keine Kalender-Domäne.** Nicht „falsch geschrieben",
      nicht „später dazugekommen" — sie ist nicht da.
      BEWEIS (Lauf 30996369787, Xcode 26.6 / iPhoneOS26.5.sdk):
      `.mail.createDraft` übersetzt im selben Lauf sauber durch — die Probe
      taugt also. `.calendar.createEvent` scheitert bei iOS-18- UND
      iOS-26-Ziel gleichermaßen an `type 'AssistantSchemas.Intent' has no
      member 'calendar'`. `AppSchema` existiert überhaupt nicht („cannot find
      'AppSchema' in scope"). Zählung im Modul-Interface: `calendar` 0,
      `CalendarIntent` 0, `AppSchema` 0, `createEvent` 0 — bei
      `AssistantSchemas` 422. Nur EIN Interface im ganzen SDK nennt die
      Namensräume; PrivateFrameworks: nichts.
      Apples Dokumentationsseite führt eine Kalender-Domäne (createEvent,
      deleteEvent, updateEvent, dazu Entitäten und Enums) und nennt sie
      `AppSchema.CalendarIntent`. Ausgeliefert ist davon nichts. Die Doku
      beschreibt hier etwas, das im SDK nicht steht.
      NEBENFUND: `@AssistantIntent(schema:)` ist VERALTET, umbenannt zu
      `@AppIntent`. Falls je eine Domäne benutzt wird, unter dem neuen Namen.
      Der Probe-Workflow BLEIBT liegen — nicht als offene Aufgabe, sondern als
      Nachprüfung: er beantwortet dieselbe Frage in zwei Minuten neu, sobald
      Apple ein SDK nachlegt. Ein Lauf ersetzt eine Rateschleife aus
      25-Minuten-Bauten.
      LEHRE, die über diesen Punkt hinausgeht: Runde 1 stellte EINE Frage in
      EINER Schreibweise bei EINEM Ziel-Betriebssystem und ohne Kontrollfall —
      und ihr Ergebnis war deshalb nicht auswertbar, weil „Domäne fehlt" und
      „Frage falsch gestellt" identisch aussahen. Erst der Kontrollfall machte
      die Antwort zu einem Befund.
      Für Toni ändert sich ohnehin nichts: sein Gerät meldet
      `deviceNotCapable`. Der geführte Dialog aus Schritt 2 ist der Weg, der
      bei ihm wirkt.
- [x] **Schritt 3** — Kalender und Aufgabenliste als `AppEntity` mit  
  ↳ Erledigt, jede Auflage wörtlich eingehalten (EntityStringQuery statt EntityQuery, Snapshot-Datei statt DB-Handle im Intent-Prozess, `__default__` zuerst).
      `EntityStringQuery` (nicht `EntityQuery`: nur die String-Variante kann
      einen GESPROCHENEN Namen auflösen, und genau darum geht es).
      AUSLÖSER war ein Gerätebefund: Termine per Sprache landeten immer im
      falschen Kalender. Kein Zufall — die App nahm den zuletzt im EDITOR
      benutzten. Für einen Knopf neben einer Kalenderauswahl ist das ein guter
      Standard, für einen quer durch den Raum gesprochenen Satz ein schlechter.
      Die Liste reist über dieselbe Snapshot-Mechanik wie beim Widget
      (`pickers.json` in der App Group, `VoicePickerStore.swift`) — der Intent
      kommt so wenig an die Datenbank wie die Widget-Extension, und das ist nach
      `0xdead10cc` kein Stilfrage mehr.
      ERSTER Eintrag ist immer „Standardkalender" / „Standardliste" mit der
      reservierten id `__default__`. Ein Pflichtparameter mit leerer Liste wäre
      eine Sackgasse — Siri fragt etwas, das nicht beantwortbar ist —, und leer
      IST sie auf einem Telefon, das noch keinen Durchlauf hatte. Die App liest
      eine fehlende id weiterhin als „such du aus".
      Nur beschreibbare und nicht ausgeblendete Kalender; bei Aufgabenlisten
      dagegen ALLE, weil die Listenauswahl in der Aufgabenansicht ein Fokus-
      Werkzeug ist und keine Aussage darüber, was existiert.
- [x] **Schritt 4** — tatsächlich anlegen, jetzt auch Aufgaben.  
  ↳ Code-vollständig inkl. der zwei feinen Regeln (Tag ohne Uhrzeit; nie den Rust-Kern im Intent-Prozess öffnen).
      `CreateTaskIntent`: Titel + Liste werden gefragt, der Tag NICHT — optionale
      Parameter fragt Siri nicht ab, und das ist richtig so: die meisten
      gesprochenen Aufgaben sind „merk dir das" und gehören ins Backlog, nicht
      auf einen Tag. Über die Kurzbefehle-App ist der Tag trotzdem setzbar.
      Gespeichert wird nur das DATUM, nie die Uhrzeit: ein iOS-Datumsparameter
      trägt immer eine mit, und eine per Tagesauswahl gebaute Aktion liefert
      Mitternacht — das würde „irgendwann am Dienstag" zu „fällig um 0:00".
      `openAppWhenRun` bleibt bei beiden: beim Haken ist Verzögerung unsichtbar,
      beim ANLEGEN nicht — man sagt etwas und findet minutenlang nichts.
      Den Rust-Kern direkt aus dem Intent zu öffnen ist bewusst KEINE Option:
      zweiter schreibender Prozess auf einer Datenbank, plus ein teurer
      Host-Start pro Sprachbefehl.

- [x] **Android** — „Als Nächstes" über **Glance**  
  ↳ Erledigt und im Baum nachprüfbar (Glance für die TalkBack-lesbare CheckBox, `filesDir/widget` statt App Group, Receiver mit exported=true).
      (`modules/cal-ffi/android/.../AperioWidget.kt`). Liest denselben Snapshot;
      kein App Group nötig, ein Android-Widget läuft im Prozess der App unter
      derselben uid, also reicht `filesDir/widget/`.
      GLANCE statt RemoteViews wegen EINER Sache: `CheckBox` trägt Rolle UND
      Zustand zu TalkBack. RemoteViews kann einen Kreis zeichnen und eine
      Beschreibung setzen, aber nicht sagen „das ist ein Kontrollkästchen, und
      es ist nicht angehakt".
      Der Compose-Compiler war KEINE neue Abhängigkeit: `expo-modules-core` legt
      `org.jetbrains.kotlin.plugin.compose` bereits in den buildscript-Klassenpfad
      und `expo-dev-launcher` zieht Compose ohnehin in den Baum. Angewendet im
      selben Muster wie expo-modules-core (`apply plugin:` nach einem
      buildscript-Block, nicht die `plugins {}`-DSL).
      Der Receiver steht im MODUL-Manifest, das der Build ins App-Manifest
      mergt — kein Config-Plugin nötig. `exported="true"`, sonst bindet der
      Launcher ihn nie.
      Sperrbildschirm-Widgets gibt es unter Android nicht (nach Android 11
      entfernt), das Countdown-Widget hat also kein Gegenstück.

#### A10 · Adapter in eigene Repositories herauslösen (§20) `[~]` — erledigte Punkte

- [x] **Paket 1 — Manifeste gehören ihrer Kiste.** Jede der 14 Kisten mit
  `plugin.json` exportiert `pub const MANIFEST: &[u8]`; alle 35 relativen
  `include_bytes!`-Zugriffe lesen jetzt diese Konstante. Fünf bis dahin gar
  nicht deklarierte cargo-Kanten sind nachgetragen. Zwei Wächter in
  `crates/host-plugins/tests/manifest_reach.rs`.
- [x] **Paket 2 — Tests über die Registry statt den Dateibaum.**  
  ↳ `manifests_parse.rs` fragt jetzt einen von `register_all_static` gefüllten
  `PluginManager` plus `builtin_adapters::builtin_manifests()`; die Tabellen
  schlüsseln nach Plugin-Id statt Verzeichnisname. Am simulierten
  Nach-Umzug-Baum gemessen: vorher fielen 4 der 7 Tests um, jetzt bleiben alle
  8 grün. Übrig bleiben zwei Baum-Fragen, beide in einem Test: kein
  `plugin.json`, das kein Build deklariert, und keine zwei Kisten mit derselben
  Plugin-Id — Letzteres kann die Registry gar nicht sehen, weil der Manager die
  zweite Registrierung ablehnt.
- [x] **Paket 3 — Ein Adapter kann sich selbst benennen.**  
  ↳ `kind_names` im Manifest (langer + kurzer Name, wörtlich + Katalog-Schlüssel),
  aufgelöst in `adapter_kinds(lang)` und `builtin_adapter_kinds(lang)`. Die 68
  Locale-Einträge sind weg, die Frontends lesen den Namen aus `AdapterKindInfo`.
  Der a11y-Fehler ist damit erledigt: keine Aufrufstelle kann mehr einen
  Punkt-Schlüssel vorlesen lassen. Der Name reitet auf der KONTOZEILE mit
  (`list_accounts` liefert `kind_name`), weil eine Zeile anders fragt als ein
  Picker: sie wird gezeichnet, auch wenn das Plugin deaktiviert ist, und ohne
  zweite Anfrage, die zu spät kommen oder scheitern kann. Wächter: jedes Kind in
  jeder Sprache seines Adapters benannt (Eigenschaft EINES Manifests), die App
  trägt keine Adapternamen mehr, und ein deaktiviertes Plugin behält den Namen
  seiner Konten.
- [x] **Paket 4 — Staging aus `build.rs` in ein xtask.**  
  ↳ `cargo xtask stage-plugins`, nach dem Workspace-Build statt während. Damit
  ist das Zwei-Build-Rennen weg (auch der zweite `cargo build -p aperio` in
  `tauri.conf.json`), eine fehlende cdylib ist ein Fehler statt einer
  `cargo:warning`, und die Plugin-Liste ist abgeleitet: ein Mitglied, das eine
  cdylib erzeugt und von einer `*-plugin`-Kiste abhängt. Vier Ableitungen
  derselben Zahl sind auf eine geschrumpft — die Tabelle in `build.rs`, drei
  `sed`/`grep`-Stellen in den Workflows und der
  `include_str!("../build.rs")`-Scrape sind alle weg.
- [x] **Paket 5 — `.aperio`-Packer.**  
  ↳ `plugin_core::pack_archive` liegt neben dem Leser, damit beide Hälften
  dieselbe Vorstellung vom Format haben: Packen ist „dieses Verzeichnis zippen",
  Installieren „dieses Zip auspacken", und die gestagete Ablage IST die Ablage
  im Archiv. `cargo xtask pack-plugins` erzeugt die zwölf; ein Test packt,
  inspiziert, installiert und **lädt** jeden echten Adapter. Verweigert werden
  ein Verzeichnis ohne Manifest und eines ohne Bibliothek. Die Autoren-Doku
  beschreibt jetzt das Format, statt „irgendwie in ein `.aperio` packen" zu
  sagen. OFFEN bleibt die Architektur-Dimension: das Archiv unterscheidet
  windows-x64 nicht von windows-arm64, der Triple steht nur im Dateinamen.
- [x] **Paket 6 — ABI-Vorwärtsfähigkeit (`struct_size`).**  
  ↳ ABI 4 hängt **nichts** an: jede der sechs Vtables bekommt ein `struct_size`
  in die vier Byte Padding, die auf 64-Bit ohnehin hinter `vtable_version`
  lagen. Kein Slot ist gewandert, keine Vtable gewachsen — der bestehende
  `vtable_sizes_match_c_header` beweist es, weil er unverändert grün bleibt.
  Der Host dereferenziert eine fremde Vtable nicht mehr, sondern kopiert über
  `read_vtable` genau die Bytes, die das Plugin nach eigener Angabe geschrieben
  hat, in eine genullte eigene Struktur; ein Slot, den das Plugin noch nicht
  kannte, kommt als `None` an. Damit lädt ein Plugin für ABI 3 weiter, und
  **Anhängen kostet ab jetzt keine ABI-Erhöhung mehr** — genau die Bremse, die
  einen ausgelagerten Adapter sonst bei jeder Methode am Kern festgenagelt
  hätte. Verifiziert nicht nur im Test: eine echte, aus `a6559338` gebaute
  ABI-3-cdylib lädt im ABI-4-Host (rot bewiesen per Sabotage).

  Der Review fand die Falle dabei: v3 trägt keine Länge, und die naheliegende
  Ersatzgröße — `size_of::<T>()` des Hosts — ist genau bis zum ersten
  angehängten Slot richtig. Danach läse der Host jedes v3-Plugin über sein Ende
  hinaus und riefe auf, was dahinter liegt; simuliert und reproduziert
  (`lock_meeting = Some(0x8000...)`). Die Größen von Revision 3 stehen jetzt
  je Vtable als Konstante da (`ForeignVtable::REVISION_3_SIZE`), sind eine
  historische Tatsache und wandern beim Anhängen nicht mit.
- [x] **Paket 7 — Wächter, die auch anschlagen können.**
  ↳ Drei Löcher, alle in der Kategorie „grün, weil nichts geprüft wurde“:
  (1) `stage-plugins` fragte allein den Workspace, also hätte ein Adapter, der
  ihn VERLÄSST, elf statt zwölf ergeben — gestaget, gemeldet, grün, Artefakt
  ohne Adapter. Geprüft wird jetzt gegen die Adapter-Features von
  `host-plugins`, die der Mobile-Host ohnehin trägt; nebenbei müssen Desktop
  und Mobile damit dieselben zwölf führen. (2) Der Reach-Wächter fragte
  `arg.contains("plugin.json")` und konnte deshalb nur bei einem Dateinamen
  anschlagen; er fragt jetzt, ob der Pfad die eigene Kiste verlässt, und fand
  sofort den Zugriff, der die ganze Zeit dalag. (3) `TASK_ASSIGNMENT` hörte
  still auf zu fragen, wenn ein Plugin nicht mehr da war. Dazu: `shared/contracts/**`
  löst jetzt die Rust-Jobs aus (beide Rust-Hälften des Wire-Contracts wurden
  bei genau dem Commit übersprungen, der ihn ändert), und die toten Features
  `dynamic-plugins`/`static-plugins` sind weg — kein `cfg` hat sie je gelesen,
  DESIGN §20.6 beschrieb sie trotzdem als den Desktop/Mobile-Schalter.

  Der Review des Branches fand danach drei weitere, zwei davon in genau dieser
  Arbeit: (a) der verbreiterte Reach-Wächter las nur nackte String-Literale,
  liess also `concat!(env!("CARGO_MANIFEST_DIR"), "/../../shared/…")` durch —
  ausgerechnet die Schreibweise, die dieses Repo 14-mal benutzt — und behauptete
  im Doc-Kommentar, sie koenne gar nicht entkommen; (b) `KNOWN_REACHES`
  entschuldigte eine DATEI statt eines Zugriffs, die drei genannten Leser
  durften also alles einbinden, und die Verschwinde-Pruefung war mit
  irgendeinem Zugriff zufrieden. (c) Und das Versprechen „Rust-Plugins bekommen
  das Panik-Fangen geschenkt" galt fuer sechs Dispatch-Helfer, waehrend Header
  und Doku „jeden Slot, jeden Export" sagten — 39 Eintrittspunkte, davon 17
  lebende Vtable-Slots, brachen weiter ab. Jetzt faengt jeder, und
  `panic_boundary.rs` laesst keinen neuen durch.
- [x] **Zwei blinde Flecken in CI geschlossen.**
  ↳ `locales/**` steht jetzt im `rust`- UND im `frontend`-Filter: der Wächter
  `the_app_no_longer_carries_names_for_adapters` LIEST
  `locales/{en,de}/translation.json` zur Laufzeit, und `src/i18n.ts` importiert
  dieselben Dateien ins ausgelieferte Bundle. Ein Commit, der nur eine
  Übersetzung ändert, kompilierte vorher gar nichts.
  ↳ Neuer `mobile`-Job mit `tsc --noEmit`. Der eigentliche Befund war schärfer
  als der Review-Vorwurf: das Root-`tsconfig.json` schließt `src`, `locales`,
  `shared` ein — **`mobile` nicht**. Mobiles TypeScript war also auf KEINEM
  Commit je typgeprüft, nicht bloß auf mobile-only-Commits. Der Job braucht
  BEIDE `npm ci` (Root für `shared/`s `rrule`/`linkify-it`, dann mobile), sonst
  meldet tsc vier Fehler in Dateien, die in Ordnung sind.
  ↳ Ehrlich dazu: gemessen hat **keines** der beiden Löcher je gefeuert — in
  der ganzen Historie gibt es null locales-only- und null mobile-only-Commits,
  weil die Desktop-Mobile-Parität dafür sorgt, dass nie eine Seite allein
  wandert. Es waren Löcher, keine Wunden. Der Mobile-Typcheck dagegen fehlte
  wirklich immer.
- [x] **Probe-Umzug einmal komplett durchgespielt** (vikunja, 2026-09-08,
  danach restlos abgebaut). Es geht, und es fällt überall LAUT aus: Pfad-Deps
  überleben keine git-Konsumtion; ohne `[patch]` zwei `plugin-core` und E0308 an
  `register_static`; mit `[patch]` vereinheitlicht cargo sauber (nachgemessen);
  die cdylib-Hülle muss im App-Repo bleiben. Der Wächter aus 6dabd91b hat den
  fehlenden Adapter namentlich gemeldet. Gefehlt hat genau eine Zeile — sie ist
  jetzt drin: `metadata()` fragt mit Abhängigkeiten, `discover` filtert die
  Hüllen über `workspace_members`. App 2213→2106 Tests, Adapter-Repo 107.
  OFFEN: ob der iOS-Build dieselbe Vereinheitlichung erreicht (nur CI kann das).
  Preis je Repo: ~40 Zeilen materialisiertes `[workspace.*]`; `reqwest`
  WÖRTLICH kopieren, sonst kippt die globale Feature-Vereinigung den TLS-Stack.
- [x] **Eine Tür statt vier.** `plugin-sdk` re-exportiert jetzt `cal_core`,
  `sync_core` und `vc_core` neben dem `plugin_core`, das es ohnehin schon
  weiterreichte; die zwölf `-plugin`- und zwölf `-cdylib`-Kisten gehen darüber
  (64 Ersetzungen in `src/`, 29 in `tests/`) und haben ihre Abhängigkeiten
  abgelegt. Ein Adapter-Tripel nennt damit **zwei** Aperio-Kisten statt drei,
  und die Plugin-Hälfte nur noch eine. Nebenbei repariert: die SDK-Makros
  expandierten zu `::cal_core::` — ein absoluter Pfad in die Kiste des
  AUFRUFERS —, jetzt `$crate::cal_core::`, also selbsttragend.
  `one_door.rs` fragt die Manifeste (ein `use` lässt sich umschreiben, eine
  Abhängigkeit muss deklariert werden), rot bewiesen. 2213 Tests unverändert.
  OFFEN, Tonis Entscheidung: die `adapter-X`-Logikkiste bleibt bei ihrer
  Domänen-Kiste — auf eins käme man nur, wenn auch der reine HTTP-Client das
  FFI-SDK einbindet.
#### A11 · Kern und Oberflächen trennen `[~]` — erledigte Punkte

- [x] **Gleichzeitige Schreibvorgänge drosseln den Anbieter selbst.** Die
      Sammelknöpfe des Tagesstarts (`writeAll`), sein automatischer Übertrag
      (`DayStartReviewChecker`) und das Anheften fälliger Fristen
      (`DeadlinePinChecker`) schrieben viele Aufgaben auf einmal; das konnte
      allein die Drosselung auslösen. Aus der Planung von PR 7 (2026-10-23).
      ↳ Erledigt mit Stufe 1a der ausstehenden Änderungen (2026-12-19):
      Alle drei schreiben nacheinander über `writeAll`, am Desktop wie am
      Handy; die Option `oneAtATime` gibt es nicht mehr. Meldet ein Anbieter
      Auslastung (auch als „zum Teil gespeichert“ ohne andere Ursache), hält
      er den Rest seines Kontos zurück, statt mit jedem weiteren Aufruf
      länger beschäftigt zu werden; andere Konten schreiben weiter, ein
      anderer Fehler hält nichts auf. Was zurückgehalten wurde, bleibt in
      der Liste, und der Satz nennt zuerst die Auslastung. Übertrag und
      Anheften von selbst sagen nur an, wenn kein Schreiben scheiterte, und
      zählen nur, was sie schrieben; ein Fehler steht im Protokoll, und am
      Handy öffnet die Übersicht trotzdem. Der Desktop heftet jetzt zuerst
      an und plant dann, wie das Handy (`DeadlinePinChecker` ist in
      `DayStartReviewChecker` aufgegangen): Vorher liefen beide gleichzeitig
      und schrieben eine Aufgabe mit Frist heute einmal auf heute, einmal
      ins Backlog. Eine Aufgabe, die das Anheften übernimmt, legt der
      Übertrag nie ins Backlog, er trägt sie auf heute
      (`cal_core::day_start`, DESIGN §9.2); eine Elternaufgabe mit offenen
      Unteraufgaben wandert wie sonst. Scheitert das Anheften bei einer
      liegengebliebenen Aufgabe, trägt der Übertrag sie auf heute, wo ihre
      Liste still überträgt, auch unter einer Elternaufgabe, die ins Backlog
      geht; eine Liste, die fragt, fragt nach ihr. Jedes stille Schreiben
      liest die Aufgabe vorher frisch und lässt sie liegen, wenn sie weg,
      verschoben, offen (Desktop: in irgendeinem Dialog; Handy: auf
      irgendeinem Bildschirm) oder seit dem Plan geändert ist, oder wenn
      ihr Tag schon stimmt. Am Desktop wartet der Durchgang, solange ein
      Dialog offen ist; am Handy wartet das Anheften, solange eine seiner
      Aufgaben auf einem Bildschirm offen ist, und die Übersicht, solange
      eine Aufgabe des Übertrags offen ist, bis der Bildschirm zu ist. Den
      Tag der Übersicht vermerken beide erst nach dem Anheften, und beide
      heften nur in den angezeigten Listen an. Anheften, Erinnerungen und
      Übertrag kommen in einer Ansage; öffnet der Durchgang die Übersicht,
      sagt sie diese mit ihrer eigenen ersten, einmal, sobald sie frisch
      gelesen hat (am Handy auch erst, wenn das Fenster steht, höchstens
      1,5 Sekunden), und schließt du sie vorher, mit dem Schließen. Ein
      Durchgang läuft als ein Tag, auch über Mitternacht (am Handy der Tag
      nach dem Einschwingen der Konten). Die Hinweise mit Rückgängig
      kommen am Desktop erst nach dem letzten Übertrag. Das Rückgängig des
      Desktops liest unter der Kennung, die das Schreiben ergab (Exchange
      vergibt bei jedem Speichern eine neue), lässt einen Tag stehen, den du
      seitdem gesetzt hast, und eine Aufgabe mit Frist heute auf heute. Am
      Handy sagt ein Tipp auf die Mitteilung, dass die Übersicht wartet,
      solange eine Aufgabe offen ist; unter der App-Sperre sagt und öffnet
      der Durchgang nichts, bis entsperrt ist. Die Kaskaden beim Abhaken
      einer Familie schrieben schon vorher nacheinander. Eine Aufgabe, die
      du am Handy aus der Übersicht öffnest, bekommt einen eigenen Editor,
      wie ein Tipp auf eine Erinnerung. Prüfrunden 1 bis 11 von #324.

- [x] **Ausstehende Änderungen, Stufe 0: Doku aufräumen und Fragen
      stellen.** Toni beantwortete am 2026-12-19 alle 30 Fragen
      (`DESIGN-write-operations.md` §10); die Liste heißt „Ausstehende
      Änderungen“. DESIGN.md kennzeichnet die versprochene Sync-Queue, den
      Offline-Puffer, das atomare Verschieben und die Ansage bei
      Verbindungsverlust als geplant; die eigene Google-Kennung gibt es nur
      bei Serien mit Löschungen; die ABI steht auf 5, die Vorgänge brauchen
      6; die Handy-Schreib-Warteschlange ist berichtigt.

- [x] **CalDAV: Ändern des Serienkopfs schreibt nur den Kopf.**
  `put_master_only` verließ sich darauf, dass der Server die übrigen
  Ausnahmen der Ressource wieder anhängt.
  ↳ Erledigt mit #84 (bb5b65ee, 2026-09-19): `put_master_only` gibt es
  nicht mehr. `update_master` liest die Ressource und legt jede Ausnahme
  Byte für Byte zurück (`merge_with_overrides`), statt auf den Server zu
  bauen. Das belegt `a_master_update_puts_every_override_back`. Der Punkt
  stand trotzdem noch oben, bemerkt am 2026-11-13.

- [x] **Nebenfunde aus dem Entwurf zu 118, erledigter Teil:** Tag, Woche,
  Monat und Agenda sagen eine abgelehnte Termin-Löschung in Worten an, wie die
  Editoren, nicht als `code: message` (#125, zweite Prüfrunde).

- [x] **Schritt 1: die Domänentypen werden erzeugt, nicht abgeschrieben.**
  ↳ `shared/types.ts` war 285 Zeilen Handschrift mit dem Satz „die Kiste
  `cal-core` ist die Quelle der Wahrheit; ändert sich dort ein Feld, spiegle es
  hier" im eigenen Kopf — geprüft hat das nichts, und sie war abgedriftet.
  Jetzt tragen 31 Typen in `cal-core`/`plugin-core`/`host-core` den ts-rs-Derive
  hinter einem standardmäßig **ausgeschalteten** `ts-export`-Feature (cargo
  vereinheitlicht Features global; zwölf Adapter-Repos übersetzen gegen diese
  Kisten), `cargo xtask ts-types` schreibt `shared/generated/`, und
  `shared/types.ts` ist nur noch die Tür. Kein Konsument musste seinen Import
  ändern.
  ↳ Nebenbei aufgelöst: `BackendRecurrence` in `shared/taskRecurrence.ts` (eine
  zweite Handkopie von `TaskRecurrence`) und `DEFAULT_CAPS` in
  `src/state/taskMoves.ts` (eine dritte von `TaskCapabilities::default()`, der
  zwei Felder fehlten). `Task.recurrence` war `unknown` und ist jetzt der echte
  Typ.
  ↳ Der Wächter (`cargo xtask ts-types --check` im Rust-Job) wurde an drei
  Sabotagen rot bewiesen: Handeditierung einer erzeugten Datei
  (`outdated: Section.ts`), gelöschte + verwaiste Datei (`missing:` / `stale:`),
  und ein umbenanntes `ts-export`-Feature. Er **nennt** die Dateien, er zählt
  sie nicht.
- [x] **Die Behälter-Zeilen liegen einmal, in `host_core::wire`.**
  ↳ `CalendarRow`, `TaskListRow` und `ContactListRow` waren je zweimal
  deklariert (Tauri-Befehle + cal-ffi), von Hand in Schritt gehalten. Die
  Task-Zeile war auseinandergelaufen: Mobile trug ein `recurrence_capabilities`,
  der Desktop nicht — also fragten die beiden Aufgaben-Editoren
  **verschiedene** Manifestfelder ab (`tasks.recurrence` gegen das top-level
  `recurrence`, das Termin-Wiederholungen beschreibt). Bei elf Adaptern sagen
  die dasselbe; **bei Vikunja nicht**, und Mobile bot deshalb Wiederholungen an,
  die Vikunja nicht speichern kann. Das Feld ist von der Aufgaben-Zeile weg (es
  gehörte nie dorthin), Mobile liest `caps?.recurrence` wie der Desktop, und
  `TaskListRow` wird jetzt mit nach TypeScript erzeugt — `shared/types.ts` setzt
  `TaskList` nicht mehr von Hand zusammen.
  ↳ Der Wächter für die Aufgaben-Zeile ist der Codegen-Check selbst: ein Feld
  mehr oder weniger an `TaskListRow` macht `cargo xtask ts-types --check` rot,
  bis es neu erzeugt ist, und die erzeugte TS-Datei steht dann im Diff.
  `CalendarRow` und `ContactListRow` haben den nicht — `cal_core::Calendar` und
  `ContactList` tragen noch keinen ts-rs-Derive. Sie mitzuerzeugen wäre der
  natürliche nächste Codegen-Schritt und würde nebenbei den handgeschriebenen
  `Calendar`-Typ in `src/api/types.ts` (559 Zeilen Handschrift, von Schritt 1
  nicht angefasst) ablösen.
  ↳ Nebenbei repariert: `ts-export` schaltete das Feature nicht in den Kisten
  an, deren Typen es nennt. `cargo build -p host-core --features ts-export`
  allein war eine Wand aus „trait bound `X: TS` is not satisfied"; nur weil die
  xtask immer alle drei Features zusammen übergab, fiel es nicht auf.
- [x] **Das Kontoformular wird einmal gebaut, in `host_core::account_form`.**
  ↳ Zweiter Fall desselben Musters wie die Behälter-Zeilen: der Desktop baute
  die Spec in `src-tauri/src/commands/accounts.rs`, `cal-ffi` baute sie
  daneben von Hand mit `serde_json::json!` — und die beiden waren **in beide
  Richtungen** auseinandergelaufen. Mobile fehlten `options`, `default_bool`,
  `default_text` und `device_local`; Mobile schickte umgekehrt ein
  `app_redirect_uri`, das der Desktop nie sendete und kein Frontend liest.
  ↳ **Das war ein Absturz, kein Schönheitsfehler.**
  `mobile/src/components/AccountSchemaForm.tsx:97` macht bei `kind === 'choice'`
  ein `field.options.map(…)`, und **FTP und SFTP deklarieren choice-Felder** —
  ein FTP-Konto auf dem Telefon anzulegen nahm das Formular mit. Gefunden von
  der Neumessung (siehe unten), selbst nachgeprüft.
  ↳ **Warum nichts es gefangen hat:** die mobile Seite parst die
  Brücken-Antwort mit einem nackten `as AccountFormSpec`-Cast. Der
  handgeschriebene TS-Typ sagte, der Schlüssel sei da, weil ein Mensch ihn dort
  hingetippt hatte. Jetzt sind die Typen erzeugt, der Cast beschreibt also
  etwas, das eine Maschine aus dem Rust abgeleitet hat.
  ↳ Nebenbei: `kind` war beidseitig ein handgetippter String-Union. Die Zeile
  trägt jetzt `plugin_core::AccountFieldKind` selbst; eine neue Feldart ist
  damit ein Übersetzungsfehler in beiden Frontends, bis sie behandelt ist.
  ↳ Wächter: `crates/host-plugins/tests/account_form_wire.rs`, rot bewiesen mit
  `#[serde(skip)]` auf `options` — „field String("transport") has no `options`".
  Das Fixture-Manifest steht IM Test, nicht in einer Nachbarkiste: der Test muss
  den Adapter-Auszug überleben.
- [x] **Die Eigentums-Regel liegt im Kern.** „Ist das meine Aufgabe?" — die
  einzige Regel im ganzen `shared/`-Satz, die schon zweimal geschrieben war:
  in `shared/taskAssignment.ts` und **privat** in `host_core::reminders`, wo
  Rust nicht einmal seine eigene Kopie wiederverwenden konnte. Jetzt
  `cal_core::is_mine_or_unassigned`.
  ↳ Die TypeScript-Hälfte bleibt (sie wird synchron im Render gebraucht), die
  beiden sind daher gegeneinander festgenagelt durch
  `shared/contracts/taskOwnership.json` — kein Wire-Format, sondern eine
  **Entscheidung**, die beide Seiten unabhängig auf denselben Daten treffen.
  Läuft sie auseinander, klingelt das Telefon für die Aufgabe einer Kollegin
  oder eine eigene bleibt stumm; nichts stürzt ab, nichts protokolliert.
  ↳ Vier Sabotagen rot bewiesen (Rust-Regel gebrochen, TS-Regel gebrochen,
  Fixture geleert → beide Anti-Stille-Wächter), und der Reach-Wächter meldete
  die neue `include_str!`-Zeile von sich aus, bevor sie in `KNOWN_REACHES`
  stand.
- [x] **Fehlersemantik einer Kaskade ENTSCHIEDEN** (Toni, 2026-09-09):
  **alles versuchen, dann berichten.** Kein Abbruch beim ersten Fehler; die
  Ansicht wird auch im Fehlerfall neu geladen; und es wird immer angesagt, was
  wirklich passiert ist. Gilt schon jetzt für die Frontend-Kaskade (siehe
  DESIGN §9.1) und ist damit auch die Vorgabe, falls die Kaskade später in
  `update_task` wandert.
- [x] **Die Bindungsfrage ist beantwortet — es geht** (Toni: „lass uns das mit
  wasm probieren", 2026-09-09). `crates/cal-core-wasm` ist gebaut und im echten
  Renderpfad: 26,7 KB, 1,5 s inkrementeller Bau, und der Härtefall läuft — ein
  `Array.sort`-Vergleicher ruft `priorityRank` synchron aus Rust.
  ↳ Die Frage war **nur** die des Desktops. Mobile kann es längst
  (`Function("parseAttendee")` statt `AsyncFunction`, ausgeliefert), eine
  native reMarkable-Oberfläche bekommt es geschenkt. Hermes' fehlendes WASM ist
  damit kein Blocker: eine Rust-Quelle, zwei Bindungen.
  ↳ Gewächter durch `src/wasm/coreRules.parity.test.ts` — Rust gegen
  TypeScript über den **vollständigen** Eingaberaum. Rot bewiesen: verdrehte
  zweistufige Rangfolge in Rust → `priorityRank(low, two): expected +0 to be 1`.
  ↳ Damit müssen die „large"-Schätzungen der Messung neu gemacht werden: sieben
  von acht waren derselbe eine Befund („async ist die falsche Form"), und der
  ist jetzt aufgelöst. Siehe DESIGN §4.3.
- [x] **Die drei offenen Fragen sind entschieden** (Toni, 2026-09-09):
  ↳ **Vorarbeit erledigt:** zehn der einundzwanzig `localeCompare`-Aufrufe
  verglichen Maschinen-Zeichenketten (ISO-Tage, RFC-3339-Zeitstempel) und
  brauchten nie eine Kollation; sie gehen jetzt über `compareMachineStrings`.
  Damit ist die ICU-Fläche EINE Kollationsfunktion für ~10 Textstellen, nicht
  „jede Liste".
  ↳ **GEMESSEN, und die Zahl ist unangenehm:** `icu_collator` mit
  eingebackenen Daten kostet im WASM-Modul **1.139,7 KB** statt 26,7 KB —
  Faktor 43 (die fertige Kiste mit beiden Vergleichsfunktionen:
  1.154,3 KB). Ein auf de+en gekürzter Datensatz ist NICHT gemessen; Erwartung
  (keine Messung): bringt wenig, weil die CLDR-Wurzeltabelle für jede Sprache
  gebraucht wird. Toni hat den Preis genommen („zieh icu in den kern, das
  wiegt nicht so schwer") — siehe den Eintrag unten.
  ↳ Unbeantwortet und relevant: honoriert Hermes `{ numeric: true }` auf iOS
  UND Android? Falls nicht, sortiert die mobile Aufgabenliste **heute schon**
  anders als der Desktop — dann repariert ICU im Kern etwas Bestehendes statt
  nur Zukunft abzusichern. Braucht einen Geräte-Test.
  ↳ **Sortierung: `icu_collator` in den Kern.** Damit verhält sich die Ordnung
  überall wie heute, auch bei Umlauten und gemischten Zahlen — und
  `taskGrouping`s untere Hälfte kann überhaupt erst umziehen, weil
  `naturalCompare` ihr Tiebreaker ist. Preis bewusst in Kauf genommen: die
  ICU-Daten wiegen auf Mobile. Beim Bauen prüfen, wie viel genau, und ob eine
  gekürzte Datensammlung reicht.
  ↳ **reMarkable bekommt den VOLLEN Wiederholungs-Editor.** Damit muss
  `shared/rrule.ts` (256 Zeilen, kein Rust-Gegenstück — `cal-core`s
  `recurrence.rs` lässt die relativen Wochentags-Achsen bewusst weg) in den
  Kern, und die synchrone Bindung ist dort Pflicht, weil `parseRRule` pro
  Tastendruck läuft. Das ist der größte Einzelposten der Trennung, und er ist
  jetzt eingeplant statt offen.
  ↳ **Die Glyphen bleiben vorne** (`○ ◐ ● ⊘`, `★`, `!!!`). Der Kern gibt einen
  ZUSTAND zurück, jede Oberfläche wählt ihr Zeichen — eine e-ink-Anzeige will
  plausibel andere. Damit ist auch klar, wie `taskStatus` zerfällt: die acht
  reinen Funktionen können in den Kern, die Marken-Funktionen nicht.
- [x] **Die Prioritäts-Regel liegt im Kern** (2026-09-09), erster Umzug unter
  der Linie „`cal-core` ist DER Kern". `cal_core::task_priority` hält
  `priority_rank`, `normal_priority`, `TaskPriority::is_important` und die
  erzeugte `PriorityScale`.
  ↳ **Der Ausgangszustand war schlechter als er aussah:** die Regel lag in
  `crates/cal-core-wasm` — der Kiste des DESKTOPS. Erreichbar von genau einer
  Oberfläche, während Mobile und `shared/taskGrouping.ts` die TypeScript-Kopie
  fuhren. Drei Implementierungen einer Reihenfolge, die sich nicht
  unterscheiden darf.
  ↳ Beide Türen gebaut: `#[wasm_bindgen]` für den Desktop (delegiert jetzt,
  statt selbst zu rechnen), drei `#[uniffi::export]`-freie Funktionen plus neu
  erzeugte Kotlin-Bindungen und beide Expo-Brücken für Mobile.
  `shared/taskStatus.ts` hält die Tür (`installTaskPriorityRules`), die
  TS-Kopie ist weg, und `src/intl/taskStatus.ts` ist wieder ein nacktes
  `export *`.
  ↳ **Der FFI-Wächter hat sich selbst bewährt:** kaum standen die drei freien
  Funktionen, meldete er von sich aus rot („the bindings are stale, and the
  Android build will fail on it") — genau die Lücke, die heute früh noch GRÜN
  gemeldet hätte. Er nennt jetzt acht freie Funktionen statt fünf.
  ↳ **Ein Test gelöscht statt angepasst:** `coreRules.parity.test.ts` fragte
  „antwortet Rust dasselbe wie TypeScript?". Mit einer Implementierung hätte er
  Rust gegen Rust verglichen. Ersetzt durch `src/intl/taskPriority.test.ts`,
  das die Ränge AUSGESCHRIEBEN prüft; rot bewiesen an der verdrehten
  Zwei-Stufen-Rangfolge (die wichtige Aufgabe landet hinten).
  ↳ Nebenbei: die TS-Fassung tolerierte eine Aufgabe OHNE Priorität still
  (`undefined - undefined` = NaN, `NaN || …` fällt durch); Rust wirft. Kein
  Produktionspfad kann das erzeugen — `priority` ist auf `Task` Pflicht —, aber
  ein Test-Fixture konnte es, und der lautere Fehler hat es gefunden.
- [x] **Die Textordnung liegt im Kern** (Toni: „zieh icu in den kern, das wiegt
  nicht so schwer", 2026-09-09). `cal_core::collation` bietet genau zwei
  Regeln — `compare_names` (Namen von Dingen: Konten, Behälter, Kontakte,
  Tagesmarkierungen; Groß-/Kleinschreibung und Akzente trennen nicht) und
  `compare_titles` (selbstgeschriebener Text; Ziffernläufe nach Wert, Fälle
  trennen). Beide Oberflächen gehen durch ihre eigene Tür: der Desktop über
  WebAssembly, Mobile über eine synchrone Expo-`Function`. In `shared/` ist
  kein `localeCompare` mehr. Siehe DESIGN §4.4.
  ↳ **Drei stille Fehler nebenbei behoben:** die Regel lag nur in JavaScript
  (reMarkable hätte eine dritte Ordnung gebraucht); jeder Aufruf übergab
  `undefined` als Locale und folgte damit dem BETRIEBSSYSTEM statt der in
  Aperio gewählten Sprache; und Webview, Hermes/iOS und Hermes/Android bringen
  je ihre eigene Kollation mit.
  ↳ **Installiert statt durchgereicht:** `installTextCollation` in
  `shared/ordering.ts`, von jeder Oberfläche beim Start gesetzt und beim
  Sprachwechsel neu gebunden. `taskOrder`/`sectionOrder` werden aus neun
  Schichten Ansichtscode gerufen — eine Sprache durchzufädeln hätte die Wahl
  vor jeden künftigen Aufrufer gestellt. Ohne Installation wird laut gefehlt,
  nicht auf Codepunkte zurückgefallen.
  ↳ **Preis, gemessen:** das WASM-Modul geht von 26,7 KB auf **1.154,3 KB**.
  `collation` ist wie `ts-export` ein standardmäßig AUSgeschaltetes Feature —
  `cargo tree -p adapter-vikunja -e normal` bestätigt, dass `icu_collator`
  im Adapter-Graphen nicht vorkommt (andere `icu_*` schon, die zieht
  `url`/`idna` seit jeher).
  ↳ **Beinahe-Unfall, der eine Prüflücke aufdeckte:** `pub mod collation;` stand
  ungeschützt in `lib.rs`, während seine Abhängigkeiten optional waren. Alles
  blieb grün, weil `cargo build --workspace` Features vereinheitlicht — die
  zwölf Adapter-Repos, die `cal-core` ALLEIN übersetzen, wären an
  `unresolved import icu_collator` gescheitert. Der Rust-Job prüft die
  Vertragskisten jetzt einzeln (`cargo check -p cal-core|plugin-core|plugin-sdk`),
  an genau diesem Fehler rot bewiesen.
  ↳ **Drei Wächter, jeder rot bewiesen:** die Regeln in `cal_core::collation`;
  die KETTE in `src/intl/collation.test.ts` (das Test-Setup installiert das
  echte WASM-Modul, also läuft dort der Kern — `numeric_ordering` in Rust
  abgeschaltet ⇒ „Übung 10" vor „Übung 2" im Desktop-Test); und die beiden
  Türen über den FFI-Wächter.
  ↳ **Wächter-Lücke gefunden und geschlossen:**
  `mobile/scripts/check-ffi-bridges.mjs` las nur `host.rs` und verfolgte nur
  `host.foo(…)`; `#[uniffi::export]`-**freie** Funktionen waren auf beiden
  Seiten unsichtbar (`parseAttendee` kreuzte seit jeher so). Er meldete GRÜN,
  während den eingecheckten Kotlin-Bindungen `compareNames`/`compareTitles`
  fehlten — das wäre erst als `:cal-ffi:compileReleaseKotlin`-Fehler minutentief
  in einem EAS-Bau aufgefallen. Erweitert und an genau diesem Fall rot
  bewiesen.
  ↳ **Zweite Wächter-Lücke (2026-09-14, #72):** Der Wächter folgte nur Aufrufen
  IN Rust hinein. Ob eine in `CalFfiModule.ts` erklärte Funktion in beiden
  nativen Modulen registriert ist, sah er nicht: Swift-`seriesShift` entfernt,
  und er meldete GRÜN. Auf dem iPhone wäre das erst beim Aufruf als „is not a
  function“ aufgefallen.
  Jetzt hält er jede erklärte Funktion an beide Module fest: Sie muss
  registriert sein, als dieselbe Art (`AsyncFunction` genau dann, wenn sie ein
  Promise liefert) und mit derselben Parameterzahl. Auskommentierte
  Registrierungen zählen nicht, und eine Erklärung, die er nicht lesen kann,
  nennt er mit ihrem Text. Die drei iOS-Funktionen stehen mit Grund in `ONLY_ON`.
  17 Proben: 13 Sabotagen rot und 4 frühere Fehlalarme grün.

- [x] **Die zwei Verträge stehen fest** (2026-09-09), siehe DESIGN §4.5.
  (a) Der Kern antwortet mit einem **Schlüssel plus Variablen** oder einem
  Zustand, nie mit fertigem Text (Vorbild `ConferenceProvider::i18n_key`).
  (b) Der Kern liest **nie** die Uhr und **nie** die Gerätezone — Tagesschlüssel
  und Offset sind immer Parameter.
  ↳ **(b) ist ein Wächter**, `crates/cal-core/tests/core_contracts.rs`: er liest
  die Quellen von `cal-core` und `plugin-core` und **nennt** Datei und Zeile.
  Vier Sabotagen rot bewiesen (falsche Wurzel, kaputte Nadel, wieder eingebaute
  Uhr, eingebundene Lokalisierungs-Kiste). Keine Ausnahme für Tests: ein Test,
  der die Wanduhr liest, fällt an einem Tag im Jahr um.
  ↳ **(a) ist NICHT maschinell prüfbar, und der Wächter tut auch nicht so.**
  Ein Schlüssel und ein Satz sind beide `String`, und `cal_core::Error` trägt
  legitim englische Sätze, die über die Container-Fehleranzeige einen Menschen
  erreichen. Geprüft wird nur die Abhängigkeitskante: keine
  Lokalisierungs-Kiste in `cal-core`/`plugin-core`. Der Rest ist Review-Sache,
  mit `i18n_key` als Vorlage.
  ↳ **Gefunden dabei:** genau EINE Verletzung, seit jeher da. `DayLog::empty`
  stempelte `Utc::now()` auf einen Tag, an dem nichts angehakt war — ein
  Zeitstempel, den niemand gesetzt hat, an einer Zeile, die zurück in den
  Speicher wandern kann. Jetzt Parameter; die Uhr liest der lokale Adapter.
  Der TS-Zwilling `emptyDayLog` behält seinen Vorgabewert (Oberflächen-Code,
  vier Dialog-Aufrufer) — die Abweichung steht an der Funktion.
- [x] **Die Konferenz-Erkennung hat wieder eine Implementierung** (2026-09-09).
  `shared/conferencing.ts` waren 384 Zeilen Regel, eine zweite Fassung von
  `cal_core::conferencing`, das die ganze Zeit in Produktion lief. Die beiden
  nebeneinander zu lesen förderte **sechs** auseinandergelaufene Stellen zutage;
  drei davon wurden zugunsten der TypeScript-Antwort im Kern korrigiert (bei
  gleichwertigen DTMF-Kandidaten gewinnt wieder der erste, nicht der letzte;
  `sip:` wird EINMAL und ohne Rücksicht auf Groß-/Kleinschreibung abgeschnitten
  statt wiederholt; die längere URL wird nach Zeichen gemessen, nicht nach
  Bytes — ein Umlaut zählte doppelt). Die Datei ist jetzt eine Tür.
  ↳ **Zuerst festgenagelt, dann gelöscht.** Der Vertrag
  (`crates/cal-core/tests/fixtures/conferencing.json`) kam in einem eigenen
  Commit VOR dem Löschen und hält pro Zeile fest, was die verschwundene
  TypeScript-Seite antwortete und warum die überlebende Antwort gewählt wurde —
  damit das Geänderte lesbar ist statt archäologisch.
  ↳ `ConferenceDetail` trägt jetzt `{ label, value }` statt eines `(String,
  String)`-Paares, und `src/intl/conferencing.test.ts` prüft die KETTE: das
  Test-Setup installiert das echte WASM-Modul, jede Zeile kreuzt also dieselbe
  JSON-Grenze wie die laufende App.
  ↳ Nebenbei: `conferenceDetailRows` zeigt jetzt **beide** Quellen — die
  hergeleiteten Zeilen zuerst, dann die Einladungszeilen ohne Dubletten,
  entdoppelt auf dem getrimmten WERT statt auf der Beschriftung (Toni).
- [x] **Die Termingruppen-Formen werden erzeugt** (2026-09-09). `EventGroup` und
  `EventGroupMember` tragen den ts-rs-Derive; `shared/eventGroups.ts` fiel von
  125 auf 87 Zeilen, und `groupForEvent`/`otherMemberCount` gingen ganz — sie
  hatten keinen Aufrufer.
- [x] **Die Titel-Regel liegt im Kern** (Toni: „mach das.", 2026-09-10).
  „Meinen diese zwei Titel denselben Termin?" stand **fünfmal**: dreimal in
  `shared/` (byte für byte gleich, in `groupSuggestions.ts`,
  `suggestGroupMate.ts` und `healEventGroups.ts`) und zweimal in `host-core`
  (`event_anchor::plan_repairs` und die Ankerreparatur des
  Erinnerungs-Planers). Jetzt `cal_core::normalized_title` plus **eine**
  TypeScript-Hälfte in `shared/eventTitle.ts`.
  ↳ **Die zwei Sprachen waren sich uneinig**, und zwar genau um die inneren
  Leerzeichen: TypeScript faltete Läufe zusammen, Rust trimmte nur die Enden.
  Jede Kopie war für sich stimmig — sie schickt ja BEIDE Titel eines Vergleichs
  durch sich selbst —, also bekam kein einzelner Vergleich je zwei Antworten.
  Der Schaden war eine KETTE über die Sprachgrenze: TypeScript bietet eine
  Gruppe an, weil es die Titel als gleich liest; ändern sich später die inneren
  Abstände, findet Rusts Reparatur das Mitglied nicht wieder und es fällt
  **still** aus der Gruppe. Gewählt hat die großzügigere Lesart, absichtlich:
  sie irrt Richtung „Mitglied bleibt drin" statt Richtung „verschwindet
  wortlos".
  ↳ **Beide Hälften mussten ausgeschrieben werden, weil die eingebauten
  Funktionen sich nicht einig sind** — siehe DESIGN §4.5 (c). „Leerraum" ist in
  JavaScript und Rust nicht dieselbe Menge (`\s` zählt U+FEFF mit und U+0085
  nicht, `char::is_whitespace` genau andersherum), und Kleinschreibung **pro
  Zeichen** beantwortet das griechische Schluss-Sigma anders als
  Kleinschreibung der ganzen Zeichenkette. Der erste Entwurf der Rust-Hälfte
  tat Letzteres und hätte eine frische Uneinigkeit in genau dem Commit
  ausgeliefert, der die alte abschafft.
  ↳ **Der Wächter** ist `crates/cal-core/tests/fixtures/normalizedTitle.json`,
  gelesen von Rust (`include_str!` aus der eigenen Kiste) und von
  `src/intl/eventTitle.test.ts` — dieselbe Tabelle, zwei unabhängige
  Implementierungen. Drei Sabotagen rot bewiesen: die alte trimm-nur-Fassung in
  Rust, die alte naive Fassung in TypeScript (fiel über NEL UND die BOM), und
  Kleinschreibung pro Zeichen (fiel über das Sigma).
  ↳ **Keine Tür, und das mit Absicht.** Die drei Aufrufer ziehen selbst noch in
  den Kern und nehmen die TypeScript-Hälfte dann mit; eine Tür nur für den
  Zwischenschritt wäre beim nächsten wieder wegzuwerfen.
- [x] **Die Anker-Entscheidung liegt im Kern** (Toni: „du kannst sie
  herunterziehen, ja", 2026-09-10), Teil 1 von 3.
  ↳ „Welche Zeile, die einen fremden Termin benennt, findet ihn wieder — und
  was tut man dagegen?" lag in `host-core`. Jetzt `cal_core::event_anchor` mit
  `Anchored`, `Repair`, `plan_repairs` und `series_master_id`. Der Umzug ist
  vertragsrein: keine Uhr, keine Gerätezone (`range` ist ein Parameter bis
  hinauf zum Tauri-Befehl und zum UniFFI-DTO), kein Menschentext, und **keine
  neue Abhängigkeit** in `cal-core` — chrono war längst da.
  ↳ **Es war eine SECHSTE Kopie, nicht die fünfte.**
  `reminders::heal_local_reminders_for_calendar` schrieb dieselbe Entscheidung
  noch einmal von Hand aus. Sie geht jetzt durch `plan_repairs`; die drei
  Unterschiede habe ich einzeln geprüft, zwei sind folgenlos (Kalender-Klausel
  im Refresh greift nie, weil vorgefiltert wird; der Bereichs-Vorabbruch ist
  eine Abkürzung, kein Sicherheitsnetz — ein Kandidat muss den Start ohnehin
  exakt treffen).
  ↳ **Der dritte war ein echter Fehler.** Die Handfassung nahm den ERSTEN
  Termin im Stapel, dessen Serien-Id passte. Schickt der Anbieter die Ausnahme
  eines Vorkommens vor ihrem Master, wurde die Zeile mit dem Start des
  VORKOMMENS gestempelt — obwohl sie auf die Serie lautet. Der nächste Scan
  sucht dann einen Master, der dann beginnt, findet nichts, und die Erinnerung
  verstummt endgültig. Rot bewiesen (`a_series_row_is_refreshed_from_the_master_
  not_an_override`, Sabotage: die alte „erster Treffer gewinnt"-Karte).
  ↳ **Ein Schreibvorgang, den niemand wollte, nebenbei abgestellt.** Refresh
  verglich Startzeiten als ZEICHENKETTE, und derselbe Zeitpunkt hat in diesem
  Code drei Schreibweisen: `to_rfc3339()` sagt `+00:00`, serde sagt `Z`, ein
  Frontend sagt `.000Z`. Eine Signatur schreibt aber, wer die Zeile zuletzt
  angefasst hat — der Desktop schickt `Event.start` über serde nach vorn und
  bekommt die `Z`-Form zurückgeschrieben. Jede so geschriebene Zeile las sich
  beim ersten Scan als veraltet und wurde einmal grundlos neu geschrieben, auf
  allen drei Tabellen. Jetzt wird der ZEITPUNKT verglichen; eine unlesbare
  Signatur zählt weiter als abweichend, weil eine lesbare darüber die Reparatur
  ist. Rot bewiesen mit vier Schreibweisen desselben Moments.
  ↳ **Ein Doc-Kommentar korrigiert**, weil er in die Irre führt: an
  `series_master_id` stand „Mirrors the frontend's `seriesIdOf`". Tut es nicht.
  `seriesIdOf` beantwortet ZWEI Fälle, `series_master_id` nur einen — die
  aufgefaltete Wiederholung trägt ein `series_id`-Feld, das `cal_core::Event`
  gar nicht hat, weil Kern und Host nie auffalten. Der Unterschied ist tragend
  und jetzt ausgeschrieben plus mit einem eigenen Test festgenagelt.
- [x] **Anker Teil 2: die Ganztags-Regel liegt jetzt auch im Kern** (2026-09-10).
  `plan_repairs` verglich Startzeiten immer als Zeitpunkt. Ein GANZTÄGIGER
  Termin beginnt aber um LOKALE Mitternacht, ausgedrückt als UTC-Zeitpunkt
  (`adapter-caldav`s Mapping sagt es im Kopf: „DTSTART VALUE=DATE ->
  all_day = true, LOCAL midnight as a UTC instant") — derselbe Geburtstag ist also diesseits und jenseits einer
  Zeitumstellung ein anderer Zeitpunkt, und nach einem Umzug in eine andere
  Zone erst recht. Als Zeitpunkt verglichen hörte so eine Zeile beim nächsten
  Neu-Vergeben der Id einfach auf, auffindbar zu sein — still, also genau das
  Versagen, gegen das die Signatur existiert. Ein ganztägiger Kandidat
  antwortet jetzt auf den TAG, ein getakteter weiter auf den Zeitpunkt.
  ↳ Portiert aus `shared/healEventGroups.ts`, wo die Regel als einzige der drei
  Anker-Anwendungen schon stand — die drei Rust-Tabellen (Farbe, Meeting,
  private Erinnerung) hatten sie NIE. Zwei mitgeschleppte Eigenheiten stehen
  jetzt ausgeschrieben statt als Zufall da: der Kandidat entscheidet für
  BEIDE Seiten (eine Signatur kann nicht sagen, ob SIE ganztägig war), und der
  Tag ist der UTC-Tag, also nicht immer der, den der Nutzer sieht — er taugt
  als SCHLÜSSEL, weil beide Seiten ihn gleich ableiten, und den echten
  Kalendertag auszurechnen bräuchte die Gerätezone, die der Kern nie lesen darf.
  ↳ Beide Richtungen rot bewiesen: ohne die Regel (der Zustand davor) findet
  die ganztägige Kopie sich nicht wieder; mit der Regel auf GETAKTETE Termine
  angewandt wird ein Termin eine Stunde später fälschlich derselbe.
- [x] **Anker Teil 3: die Gruppen werden im HOST geheilt** (Toni entschieden,
  2026-09-10: „Im Host, wie die drei Schwestern"). Damit ist der Umzug fertig.
  ↳ `host_core::event_groups::heal_event_group_anchors` steht jetzt neben
  `heal_event_color_anchors` und `heal_event_meeting_anchors` und wird aus
  denselben zwei Stellen gerufen (`src-tauri/.../calendars.rs` und
  `cal-ffi/src/host.rs`), wo die Termine des Kalenders ohnehin in der Hand
  sind. Der Modulkopf von `event_anchor` nannte `event_groups` seit jeher als
  vierte Tabelle dieser Art — sie war die einzige, die nicht über
  `plan_repairs` ging.
  ↳ **Keine Tür gebaut, keine gebraucht.** Alle drei Aufrufer waren schon
  asynchron. Und sie machten je EINE Host-Runde pro Befund — eine zum
  Auffrischen jeder veralteten Signatur, eine zum Umhängen jedes Mitglieds,
  danach noch eine zum Zurücklesen. Jetzt keine.
  ↳ **Was gelöscht ist:** `shared/healEventGroups.ts` (187 Zeilen Regel),
  `src/state/healEventGroups.test.ts`, die zwei Tauri-Befehle, die zwei
  UniFFI-Methoden und ihre vier API-Hüllen. Der FFI-Wächter zählt jetzt 153
  Brücken-Aufrufe statt 155 und hat die neu erzeugten Kotlin-Bindungen
  angenommen.
  ↳ **Der Kollisionsschutz ist mitgekommen**, sonst wäre er mit der Datei
  verschwunden. `EventGroupsRepo::heal_member` hatte keinen, und der
  UNIQUE-Index `event_group_members(calendar_id, event_id)` sagt „ein Termin
  gehört zu höchstens einer Gruppe" — trägt eine Gruppe die veraltete UND die
  schon geheilte Id, lief das UPDATE in den Index. Rot bewiesen, mit genau dem
  Constraint-Fehler. Der Schutz fragt jetzt tabellenweit, nicht nur innerhalb
  der Gruppe: der Index ist global, also kollidiert ein Mitglied einer ANDEREN
  Gruppe genauso hart, was die TypeScript-Fassung nicht abgedeckt hatte.
  ↳ **Bewusst NICHT übernommen:** `findStaleSignatures` verglich Titel
  normalisiert, `Repair::Refresh` vergleicht sie roh. Roh ist hier richtig —
  die Signatur soll buchstäblich beschreiben, was dasteht; gesucht wird ohnehin
  normalisiert. Und die calendar_id-Hälfte von `Refresh` läuft bei Gruppen ins
  Leere, weil `refresh_signature` nur Titel und Start schreibt; das steht an
  der Aufrufstelle, damit es nicht als Versehen gelesen wird.
  ↳ **Was sich sichtbar ändert:** die Signatur eines wiederkehrenden Mitglieds
  wandert vom Start des VORKOMMENS auf den der SERIE. `memberFromEvent`
  speichert die Serien-Id zusammen mit dem Start des Vorkommens, das der Nutzer
  offen hatte; das Mitglied ist auf die Serie gebucht, also beschreibt es
  künftig die Serie — dieselbe Entscheidung wie bei den privaten Erinnerungen.
- [x] **Das Erkennen einer Kopie liegt im Kern** (2026-09-10).
  `shared/groupSuggestions.ts` und `shared/suggestGroupMate.ts` waren zwei
  TypeScript-Fassungen einer Entscheidung, die der Kern auch treffen muss.
  Jetzt `cal_core::group_suggestion` mit `find_group_suggestions`,
  `suggest_group_mate` und `is_meeting_calendar`; die zwei Dateien sind zu
  EINER Tür geworden, `suggestGroupMate.ts` ist weg.
  ↳ **Zwei Türen, synchron, und das ist der Punkt.** Beide Aufrufer fragen in
  einem `useMemo` — die Vorschlags-Notiz und der Gruppierungs-Dialog, auf
  beiden Oberflächen. Da kann nichts warten, also `Function` statt
  `AsyncFunction`, wie bei der Kollation. Der FFI-Wächter meldete von sich aus
  rot, kaum standen die zwei freien Funktionen da, und nennt jetzt elf.
  ↳ **Die Signaturen sind unverändert.** Die Tür baut die Anfrage und bildet
  die Antwort auf die Zeilen des Aufrufers zurück, also musste keine
  Aufrufstelle etwas über JSON oder über Positionen lernen. Die Antwort sind
  POSITIONEN in der Eingabe: der Aufrufer hält die Termine ohnehin, und sie
  zurückzuschicken hätte die Nutzlast verdoppelt, um nichts Neues zu sagen.
  ↳ **Die Serien-Id reist als DATUM mit**, nicht als Rückruf. Der Kern kann sie
  nicht ausrechnen: eine aufgefaltete Wiederholung weiß als einzige, zu welcher
  Serie sie gehört, und `series_master_id` beantwortet nur den Override-Fall.
  Statt zu raten, fragt die Regel nach der Antwort.
  ↳ **Noch eine Doppelung mitgelöst:** das Suffix `::meetings` stand als
  Konstante in `host_core::vc_calendar` UND als Literal in
  `shared/meetingEvents.ts`. Es liegt jetzt einmal im Kern — zwei Leser, die
  es verschieden verstehen, hießen: eine Zeile, die der eine wegwirft und der
  andere nie paart.
  ↳ **Ein Fall, den TypeScript nie hatte:** ein Beginn, aus dem sich nichts
  machen lässt. Der alte Schlüssel war `new Date(wert).toISOString()`, was bei
  unlesbarer Eingabe WIRFT. Im Kern passt so ein Beginn jetzt auf NICHTS,
  auch nicht auf einen zweiten unlesbaren — zwei Zeilen, die Aperio nicht
  einordnen kann, sind kein Beleg dafür, dass sie dasselbe meinen.
  ↳ **Die zwei Testdateien blieben und prüfen jetzt die KETTE**, nicht mehr
  eine zweite Implementierung: `src/test-setup.ts` installiert das echte
  WASM-Modul. Rot bewiesen, indem ich die Kalender-Bedingung im RUST-Kern
  gestrichen habe — der Desktop-Test fiel um.
  ↳ **Zwei Zwillinge bleiben vorerst**, benannt statt stillschweigend:
  `isDeclineInForce` und `suggestionPairKey`. Ihr letzter Aufrufer ist
  `shared/meetingLinkGrouping.ts`, das synchron ist und noch nicht umgezogen
  ist; sie gehen mit ihm.
- [x] **Der Meeting-Dubletten-Filter liegt im Kern** (2026-09-10).
  `withoutDuplicateMeetings` entschied in `shared/meetingEvents.ts`, welche
  Zeilen eines Fensters übrig bleiben — eine Regel über eine MENGE, die eine
  reMarkable-Oberfläche sonst neu schreiben müsste. Jetzt
  `cal_core::meeting_events`.
  ↳ **Das ganze Fenster kreuzt auf einmal.** Vorher las der Filter den Link
  jeder Zeile durch die Erkennungs-Tür — einmal beim Sammeln, einmal beim
  Filtern. Eine Tagesansicht mit vierzig Zeilen kreuzte die Grenze achtzigmal,
  um eine Frage über vierzig Zeilen zu beantworten. Jetzt einmal, mit denselben
  Bytes.
  ↳ **Ein Test hat eine Eigenschaft gerettet, an die ich nicht gedacht hatte:**
  die alte Fassung gab DASSELBE Array zurück, wenn nichts zu tun war, und
  `toBe` hielt das fest. Die Aufrufer stecken das Ergebnis in ein `useMemo` —
  ein frisches Array bei jedem Durchlauf hätte dessen Identität für alles
  Nachgelagerte wertlos gemacht. Wiederhergestellt, und etwas großzügiger:
  dasselbe Array, wann immer nichts wegfällt.
  ↳ **Eine Lücke im Kettentest, aufgedeckt durch die Sabotage:** die
  Gruppen-Ausnahme (`isGrouped`) kam in keinem Desktop-Fall vor — der Kern
  wurde rot, die Kette blieb grün. Fall nachgetragen und selbst rot bewiesen.
  ↳ **Und eine Falle beim Prüfen:** `npx vitest run` benutzt das ZULETZT
  gebaute WASM-Modul. Wer Rust ändert und direkt vitest ruft, misst ein
  veraltetes Modul. `npm test` baut vorher — der Direktaufruf nicht.
  ↳ `isMeetingCalendarEvent` bleibt als benannter Zwilling: für einen
  Suffix-Test pro Zeile im Render eine Tür zu kreuzen wäre das Gegenteil
  dessen, was der Umzug gerade gebracht hat. Geht mit
  `meetingLinkGrouping.ts`.
- [x] **Die Meeting-Verknüpfung liegt im Kern** (2026-09-10), inklusive der
  URL-Faltung — Toni: „ich habe kein problem damit, wenn du hierfür ein
  url-crate importierst".
  ↳ `shared/meetingLinkGrouping.ts` waren 258 Zeilen sehr dicht begründeter
  Regel (Serien zählen einmal, Gruppen zählen einmal, ein Meeting pro Konto pro
  Termin, was eine Ablehnung abdeckt und was sie nicht überlebt). Jetzt
  `cal_core::meeting_link_grouping`; die Datei ist eine Tür von 144 Zeilen.
  ↳ **Erst gemessen, dann entschieden.** Ich wollte die Faltung draußen lassen,
  weil `cal-core` bewusst keinen URL-Parser hat. Also ließ ich die HEUTIGE
  JavaScript-Fassung über eine Tabelle echter Beitrittslinks laufen, statt zu
  raten — und sie tut drei Dinge, die eine Nachbildung nicht kann: `:443` fällt
  weg, `/a/./b/../c` wird zu `/a/c`, und `münchen.example.com` wird zu
  `xn--mnchen-3ya.example.com`. Toni hat das Crate freigegeben, also zog die
  Faltung mit.
  ↳ **Die gemessene Tabelle ist jetzt der Wächter**
  (`crates/cal-core/tests/fixtures/normalizeJoinUrl.json`): 21 Zeilen, deren
  Erwartungen aus der abgelösten Implementierung STAMMEN statt gewählt zu sein.
  Alle 21 stimmen.
  ↳ **Preis, ehrlich gemessen:** das WASM-Modul geht von 1.362.793 auf
  1.537.283 Bytes, also +170 KB (+12,8 %). Die erste Messung sagte +166 Bytes
  und war wertlos — die Tür fehlte noch, also warf der Linker den Code weg.
  ↳ **Ein Test, der eine falsche Eigenschaft behauptete, umgeschrieben statt
  grün gebogen.** Volle Idempotenz gilt NICHT: `mailto:someone@example.com`
  faltet zu `mailto://someone@example.com`, und ein zweiter Durchlauf liest
  `someone` als Benutzerinfo und wirft es weg. Die TypeScript-Fassung tat
  dasselbe. Gebraucht wird nur, dass ein Bucket-Schlüssel stabil ist — und der
  Detektor liefert ohnehin nur http(s). Genau das prüft der Test jetzt.
  ↳ **Drei Zwillinge sind damit frei geworden und gelöscht:**
  `isDeclineInForce`, `suggestionPairKey` und `meetingJoinUrl`.
  `isMeetingCalendarEvent` bleibt — `collapseEventGroups.ts` braucht es noch.
  ↳ Die 23 bestehenden Testfälle blieben und prüfen jetzt die KETTE. Rot
  bewiesen, indem ich im RUST-Kern die Regel strich, die ein bereits
  gruppiertes Meeting in Ruhe lässt.
- [x] **Die Faltung liegt im Kern** (2026-09-10). `collapseEventGroups` — was
  eine Tagesansicht überhaupt zeigt, wenn eine Gruppe im Spiel ist — ist
  `cal_core::event_group_fold`. Sieben Aufrufstellen, beide Oberflächen plus der
  Widget-Schnappschuss; keine musste geändert werden.
  ↳ **`groupBadge` bleibt vorn.** „3× ≠" ist Text fürs Auge, und der Kern
  antwortet mit einem Zustand, nie mit fertigem Text (DESIGN §4.5 (a)). Der Kern
  liefert `diverged` und `other_members`; die Marke baut die Oberfläche.
  ↳ **Der `actionable`-Haken hat den Umzug überlebt**, obwohl ihn keine
  Produktions-Aufrufstelle setzt — ein Test tut es. Ihn stillschweigend zu
  streichen hätte eine geprüfte Fähigkeit entfernt. Er reist jetzt als
  `Option<bool>` mit: fehlt er, antwortet der KERN (er erkennt die
  Meetings-Kalender selbst), was jede Aufrufstelle will.
  ↳ **Damit ist der letzte Zwilling weg.** `isMeetingCalendarEvent` hatte nur
  noch die Faltung als Aufrufer; jetzt kennt allein
  `cal_core::MEETINGS_CALENDAR_SUFFIX` das Suffix.
  ↳ Die 13 bestehenden Testfälle blieben und prüfen die KETTE — dazu die 31
  Widget-Schnappschuss-Fälle, die durch dieselbe Tür gehen. Rot bewiesen, indem
  ich im RUST-Kern die Startzeiten wieder als TEXT vergleichen liess: genau der
  Fehler, wegen dessen eine Serie früher dauerhaft „auseinandergelaufen" hiess.
  ↳ **Nebenbei geprüft, statt angenommen:** der Widget- und Hintergrund-Pfad
  hängt schon heute an einer installierten Tür (`buildWidgetSnapshot` ruft
  `compareTitles`), eine weitere fügt dort also keine neue
  Abhängigkeitsklasse hinzu.
- [x] **Der Übertrag liegt im Kern** (2026-09-10), in zwei Schritten — erst
  festnageln, dann umziehen, wie bei der Konferenzerkennung.
  ↳ **Schritt 1 (PR #35): neun Testfälle für `futureCarryRow`**, das als
  einzige Funktion im Modul gar keinen hatte — ausgerechnet die, deren Doc den
  Fehler beschreibt, gegen den sie geschrieben wurde. Kein Produktionscode
  angefasst; jede Erwartung GEMESSEN, nicht gewählt.
  ↳ **Der Fund, der den Umzug gerettet hat:** ganztägige Kopien schieben in
  ganzen Tagen, also muss eine Halbtags-Verschiebung gerundet werden.
  JavaScripts `Math.round` bricht den Gleichstand Richtung PLUS UNENDLICH
  (+12 h = +1 Tag, −12 h = 0 Tage, −36 h = −1 Tag); Rusts `f64::round` bricht
  ihn VON DER NULL WEG. Eine geradlinige Portierung hätte jede exakte
  Halbtags-Rückverschiebung einen Tag zu weit geschoben, lautlos. Im Kern steht
  dafür `round_half_up`, und der Gleichstand ist auf beiden Seiten festgenagelt
  und rot bewiesen.
  ↳ **Schritt 2 (dieser PR): `cal_core::group_carry`.** Der Kern antwortet mit
  FELDWERTEN, nie mit Zeilen — die Zeile einer Kopie trägt weit mehr als die
  sechs Felder, und was der Kern nicht kennt, kann er auch nicht
  überschreiben. Die Tür legt die Antwort über das, was der Aufrufer schon
  hält.
  ↳ **Der Wurf ist ENTSCHIEDEN worden statt geerbt.** Ein unlesbarer
  Schnittpunkt ließ `new Date(NaN).toISOString()` werfen, mitten in der
  Schleife — eine kaputte Zeile brach den ganzen Übertrag ab. Rust kann nicht
  werfen, also ist die Antwort `None`, und die zwei Aufrufer melden die Kopie
  über ihre `failed`-Liste. Genau das Muster stand dort schon für Kopien, die
  nach dem Schnitt nichts mehr haben.
  ↳ `worthCarrying` ist als Feld in den Plan gewandert statt als eigene Tür:
  zwei Vergleiche, für die eine Überfahrt albern wäre — aber sie draußen
  auszuschreiben wäre ein Zwilling gewesen.
  ↳ `CarryScope` bleibt vorn: der Aufrufer entscheidet damit, WELCHE Regel er
  fragt, das ist keine Regel.
- [x] **Tote FFI-Fläche abgetragen** (2026-09-10/11), bevor der nächste Bogen
  auf ihr aufsetzt. `LocalStore` (PR #38): 22 Methoden, drei DTOs, sieben
  Wert-Typen, zwölf Tests — elf davon Zeile für Zeile Doppelungen der Tests in
  `adapter-local` und am Host; die eine Behauptung, die nur er machte
  (kaputtes Aufgaben-JSON wird ein getippter Fehler, kein Absturz), lebt jetzt
  am Host. Die eingecheckten iOS-Artefakte (PR #39): `cal_ffi.swift` lag 40
  Symbole hinter dem Rust, und nichts merkte es, weil kein Bau sie las und der
  Wächter nur Rust und Kotlin liest. Jetzt gitignored; der eas-Job streift die
  Regel vor dem Archiv ab und schaut INS Archiv, bevor er zahlt — das
  Android-Muster, denn eas-cli liest nie den Index, sondern den Arbeitsbaum
  durch `.gitignore`. Das rrule-Paar (PR #40): exportiert, deklariert, von
  keiner Brücke gerufen; der Wächter duldet das mit Absicht.
- [x] **Die Aufgaben-Gruppierung zieht in den Kern** (Tonis Wahl 2026-09-10),
  in denselben zwei Schritten wie der Übertrag.
  ↳ **Schritt 1 (PR #41): die Tabelle.** `buildEntries` (611 Zeilen, auf
  BEIDEN Oberflächen aus `useMemo` gerufen — die Modul-Suche zeigte nur den
  Desktop, weil Mobile über das Barrel importiert) hatte 41 Desktop-Tests und
  keine Fixture, die Rust lesen könnte. Jetzt steht
  `crates/cal-core/tests/fixtures/taskGrouping.json`: 46 Fälle, GEMESSEN durch
  Ausführen des heutigen TypeScripts, dazu die Zeilen, die die 41 Tests nie
  hatten (Zwei-Stufen-Skala, Listenordnung nach Name, ein eingeklappter Task,
  eine eingeklappte Liste, eine Liste ohne Namen, „alles auf einmal").
  `taskGrouping.contract.test.ts` spielt sie zurück; rot bewiesen, indem
  „heute" für einen Lauf zu „überfällig" gemacht wurde.
  ↳ **Was die Fixture festnagelt, ist die ENTSCHEIDUNG, nicht die Wortwahl:**
  eine Kopfzeile trägt Art, Zähler und die Ids, auf die sie zeigt — nie den
  Titel. „Erledigt (3)" baut der Aufrufer; `mine`/`others` erscheinen nur beim
  Split. Genau der Schnitt, den der Kern braucht, weil er `t` nicht halten
  kann (DESIGN §4.5 a).
  ↳ **Die synthetischen Kopfzeilen-Ids sind Teil des Vertrags:**
  `grp:bl:list:L1`, `grp:sec:bl:L1:s1`, `__aperio_done_group__` … sind die
  Klapp-Schlüssel, die beide Oberflächen persistieren. Ein Umzug, der sie
  ändert, klappt beim Nutzer still alles wieder auf.
  ↳ **Schritt 2 (dieser PR): `cal_core::task_grouping`.** Antwortet mit dem Wald aus
  Schlüsseln, Zählern und Positionen; die Türen sind synchron (WASM,
  `Function`); die Hülle in `shared/taskGrouping.ts` hydratisiert die Zeilen
  aus dem, was sie hält, und wortet die Köpfe mit `t`. Die Portierung bestand
  alle 46 Fälle der Fixture beim ERSTEN Lauf — das ist, was die Tabelle
  vorher wert war. Die Sprache reist im Eingang mit (`languageTag()` am
  Installationsort, pro Aufruf gelesen); der Kern liest keine Gerätesprache.
  ↳ **Ein Unterschied mit Absicht, von drei Gegenlesern gefunden:** Erledigt und
  Abgebrochen ordnen nach dem ZEITPUNKT, nicht nach der Schreibweise des
  Zeitstempels. Das TypeScript verglich RFC-3339-Text; bei zwei Stempeln in
  derselben Sekunde (lokaler Adapter mit Bruchteil, Provider mit ganzen
  Sekunden) stand `…00Z` hinter `…00.250Z` — der frühere Zeitpunkt zuerst. Ein
  Artefakt, keine Entscheidung; die Fixture pinnt die Zeitpunkt-Ordnung als
  eigenen Fall mit `wasTypeScript`-Vermerk. Dazu ein Anti-Stille-Wächter:
  `cargo test -p cal-core` OHNE das Feature meldet jetzt laut, dass der
  Vertrag nicht lief, statt grün zu schweigen.
  ↳ **Die Wire-Typen sind ERZEUGT, nicht gespiegelt:** `GroupingInput`,
  `GroupableTask`, `GroupingRow`, `GroupHead`, `GroupKind`, `TaskGroupBy`
  kommen per `cargo xtask ts-types` aus Rust und werden von `shared/types.ts`
  exportiert; die Hülle importiert sie. Dafür liegen die Typen AUSSERHALB des
  `collation`-Gates (der xtask baut nur mit `ts-export`), gegatet ist nur die
  Gruppierung selbst.

- [x] **Nachzug für die älteren Türen (PR #43):** sechs Türen — Übertrag,
  Faltung, Vorschläge, Meeting-Filter, Meeting-Link-Paarung, Konferenz —
  bauten ihre Anfragen und parsten ihre Antworten mit handgeschriebenen
  Formen, während `shared/generated/CarryPlan.ts` & Co. ungenutzt daneben
  lagen; der `ts-types --check` prüfte dort ins Leere. Jetzt ist alles, was
  über die Leitung geht, mit dem erzeugten Typ typisiert. Wo der Name von
  der hydratisierten Hüllen-Form (`CollapsedRow<E>`, `GroupSuggestion<E>`,
  `MeetingLinkPair<E>`) oder vom Aufrufer-Minimum (`SuggestibleEvent`,
  `LinkableEvent`) belegt ist, trägt der Wire-Typ den Alias `…Wire`; kein
  öffentlicher Name bewegt sich. Reine Typänderung.
  Nebenbefund für danach: `useTasks.ts` hat auf Desktop
  UND Mobile je eine identische lokale `taskOrder` (Datums-Eimer → Datum →
  Erstellzeit, eine ANDERE Ordnung als die geteilte) — ein zweiter Zwilling.
- [x] **Die Kalendertag-Regeln ziehen in den Kern** (`taskDay`), in denselben
  zwei Schritten.
  ↳ **Schritt 1 (PR #44): die Tabelle.** `filterTasksOnDay` & Co. (362
  Zeilen, auf beiden Oberflächen aus `useMemo` gerufen) hatten 28 + 9 Tests
  und keine Fixture. Jetzt steht `crates/cal-core/tests/fixtures/taskDay.json`:
  24 Tages-, 7 Wochen- und 4 Aufteilungs-Fälle, GEMESSEN am heutigen
  TypeScript, dazu die Zeilen, die die Tests nie hatten — der
  Eigentümer-Filter `meFor` hatte GAR KEINEN Test, die Zwei-Stufen-Skala,
  mehrere Tage in einem Aufruf, ein Erledigt-Tag auf einer Liste, die
  Erledigtes verbirgt, eine Endzeit, eine Samstags-Woche.
  `taskDay.contract.test.ts` spielt zurück; rot bewiesen (geplanter Termin
  auch am Fälligkeitstag: 2 von 36 fallen).
  ↳ **Drei Dinge bleiben mit Absicht draußen,** die Fixture sagt es unter
  `notInThisTable`: `todayIsoKey` liest die Uhr; der LOKALE Erledigt-Tag wird
  vom Aufrufer aufgelöst (Gerätezone) und reist als `completed_day` — der Kern
  liest keine Zone (DESIGN §4.5 b); `mergeDayItems` baut Sortierschlüssel über
  das lokale `Date` gegen Epoch-Zeiten des Aufrufers — Darstellung.
  ↳ **Schritt 2 (dieser PR): `cal_core::task_day`.** Antwortet pro Tag mit
  Zeilen {task (Position), time, endTime, deadlineChip} — die vier Fragen
  einer Kachel in EINER Überfahrt pro Tag statt einem Aufruf pro Kachel; die
  Wochen-Grenzen und die Fälligkeits-Aufteilung gleich mit. Die zwei
  Rückrufe wertet die Hülle einmal pro Liste aus und schickt sie als Daten
  (`completedVisible`, `currentUserByList`); kein Aufrufer hat sich geändert.
  `task_order` ist jetzt feldbasiert und `pub(crate)`, von Gruppierung UND
  Kalendertag gefragt; der TypeScript-`taskOrder` ist weg, die zwei Tests, die
  ihn direkt riefen, beobachten die Ordnung durch `filterTasksOnDay`. Die
  drei Kachel-Helfer (`taskTimeOnDay`, `taskEndTimeOnDay`, `isDeadlineChip`)
  bleiben vorerst als TypeScript-Zwillinge der Antwort-Felder, von derselben
  Fixture auf beiden Seiten gepinnt — die Views rufen sie pro Kachel mit
  (task, day); auf die Antwort-Zeilen umstellen ist ein eigener Schritt.
  Wire-Typen erzeugt (7), Türen synchron auf beiden Oberflächen.
  ↳ **Von drei Gegenlesern gefunden, auf beiden Seiten behoben:** `parent_id: ""`
  hieß im TypeScript „kein Elternteil" (Wahrheitswert-Test), im Rust „Unter-
  aufgabe" (`is_some`) — eine undatierte Aufgabe mit leerer Eltern-Id
  verschwand vom Tag. Kein Erzeuger im Repo schreibt sie; ein Differenz-Lauf
  über Zufallszeilen traf sie neunmal in dreitausend. Der Kern liest die leere
  Id jetzt als kein Elternteil, die Hülle schickt `null`, die Fixture pinnt den
  Fall. Dazu: die Hülle bleibt TOTAL (leere Zeichenkette → `null` in fünf
  Datums-/Zeitfeldern, `weekStartsOn` geklemmt), statt in einem `useMemo` die
  ganze Ansicht zu werfen; und drei Aufrufer, die pro Tag eine Überfahrt
  machten (Monatsraster: 42-mal, jede mit ALLEN Aufgaben serialisiert; mobile
  Tagesliste über die native Brücke; Widget-Schnappschuss), fragen jetzt einmal
  mit allen Tagesschlüsseln (`groupTasksByDay`).
  ↳ **Schritt 3 (Folge-PR): die Views lesen die Antwort-Zeilen.**
  `filterTasksOnDay`/`groupTasksByDay` geben `DayTaskEntry {task, time,
  endTime, deadlineChip}` zurück — die Kern-Zeile über das eigene
  Aufgaben-Objekt gelegt — und `mergeDayItems` trägt den Eintrag an jedem
  Zeit-Item mit. Die drei TypeScript-Zwillinge (`taskTimeOnDay`,
  `taskEndTimeOnDay`, `isDeadlineChip`) sind gelöscht; Tages-, Wochen- und
  Monatsansicht, die mobile Tagesliste und der Widget-Schnappschuss lesen
  Zeit, Blockende und Frist-Marker aus dem Eintrag statt sie pro Kachel neu
  abzuleiten. Der Vertragstest spielt die Kachel-Fakten jetzt DURCH DIE TÜR
  zurück (vorher aus den Zwillingen); die Fixture ist unverändert. Die
  Unit-Tests der Zwillinge sind zu Tests über den Eintrag geworden — drei
  davon fragten nach einem Tag, an dem die Aufgabe gar nicht liegt, und
  prüfen jetzt genau das: kein Eintrag. Kein Verhalten hat sich geändert.

- [x] **Der Aufgaben-Zustand zieht in den Kern** (`taskStatus`), in denselben
  zwei Schritten — mit dem Schnitt vom 2026-09-09: Zustand rein, Zeichen vorn.
  ↳ **Schritt 1 (dieser PR): die Tabelle.** Von den 18 Exporten des Moduls
  sind drei schon Türen (`priorityRank`, `isImportantPriority`,
  `normalPriority`), zwei sind Glyphen (bleiben), fünf sind Wortwahl über `t`
  (bleiben), eines ein CSS-Token, eines ein Nachschlagen. Was umzieht: die drei
  SCHLÜSSEL-Abbildungen (`statusI18nKey`, `effortI18nKey`, `priorityI18nKey`)
  und `subtaskProgress`. `crates/cal-core/tests/fixtures/taskStatus.json` hält
  die Schlüssel als EINE Tabelle (jeder Zustand, jeder Aufwand, jede Priorität
  in beiden Skalen) und sechs Fortschritts-Fälle, gemessen am heutigen
  TypeScript; `taskStatus.contract.test.ts` spielt zurück.
  ↳ **Warum eine Tabelle und keine Tür pro Aufruf:** die Schlüssel werden pro
  Kachel gefragt, auf dem Telefon über die native Brücke — der Kern
  VERÖFFENTLICHT die Tabelle einmal beim Installieren, die Oberfläche schlägt
  nach (Muster `ConferenceProvider::i18n_key`, DESIGN §4.5 a). Der Fortschritt
  wird für alle Eltern einer Liste in EINER Überfahrt beantwortet; die Hülle
  merkt sich die Antwort pro Aufgaben-Array (WeakMap), weil die Views pro Zeile
  fragen.
  ↳ **Schritt 2 (Folge-PR auf #47): gebaut.** `cal_core::task_status` — ohne
  Feature-Gate, nichts darin kollationiert — veröffentlicht die Tabelle
  (`task_i18n_keys_json`) und zählt den Fortschritt (`subtask_progress_json`,
  Eltern-Id → `{done, total}` für jede Elternaufgabe mit zählenden Kindern).
  Zwei Türen auf beiden Oberflächen (`taskI18nKeys` ohne Eingabe,
  `subtaskProgress`), acht Wire-Typen erzeugt. Die Hülle liest die Tabelle
  beim ERSTEN Nachschlagen und behält sie; `subtaskProgress` schickt pro
  Aufgaben-Array einmal drei Felder je Zeile (`id`, `status`, `parent_id`)
  und merkt sich die Antwort in einer WeakMap — die Views fragen pro Zeile
  mit derselben Liste. Die drei Schlüssel-Zwillinge und die Zählschleife sind
  weg; der Rust-Vertragstest liest dieselbe Fixture, rot bewiesen (Regel
  „abgebrochen zählt nicht" entfernt → ein Fall fällt). Die leere Eltern-Id
  bleibt hier absichtlich, was sie im TypeScript war — eine Id wie jede
  andere, nach der niemand fragt; der Kern zählt nach Gleichheit, ohne
  Wahrheitswert-Test, also gibt es hier keine #46-Lücke.
  ↳ **Von zwei der drei Gegenleser gefunden, gegen das echte WASM belegt:** die
  Hülle las die Antwort als nacktes Objekt (`byParent[parentId]`), und eine
  kinderlose Elternaufgabe namens `constructor`, `toString` oder `__proto__`
  fand `Object.prototype` statt `null` — Ids sind Freitext (eine CalDAV-UID ist
  die Id), und der Screenreader hätte einen Fortschritt mit unaufgelöstem
  `{{done}}` gehört. Die Antwort liegt jetzt in einer `Map`; die Fixture pinnt
  drei der Namen, `__proto__` pinnt ein Unit-Test (als JSON-Literal-Schlüssel
  würde es den Prototyp setzen). Der dritte Gegenleser (Aufrufer, CI) fand
  nichts: jede Zeile fragt mit demselben Hook-Array, eine Überfahrt pro Liste.

- [x] **Die Status-Kopplung zieht in den Kern** (`taskCascade`), in denselben
  zwei Schritten. Vier Antworten: was ein Elternteil aus seinen Kindern ist
  (`deriveStatusFromChildren`), welche Schreibvorgänge ein Statuswechsel
  plant — Wurzel, Nachkommen, Vorfahren, IN DIESER REIHENFOLGE
  (`planStatusCascade`), dieselben nach Anlegen/Löschen einer Unteraufgabe
  (`planAncestorRecompute`), und das Begleitdatum „gestartet → heute"
  (`autoDateOnStart`). Der Kern liest keine Uhr: `todayKey` reist als
  Parameter; ob er überhaupt mitreist (Einstellung, Anbieter kann
  `in_progress` halten, Listen-Regel) entscheidet die Oberfläche, genauso das
  Anwenden und Ansagen der Schreibvorgänge.
  ↳ **Schritt 1 (dieser PR): die Tabelle.**
  `crates/cal-core/tests/fixtures/taskCascade.json`, gemessen am heutigen
  TypeScript: 8 Auto-Datum-Zeilen, 17 Ableitungen (JEDE Anwesenheitsmenge der
  vier Zustände), 34 Kaskaden, 11 Nachberechnungen — die 42 Desktop-Tests
  plus die Zeilen, die der Umzug braucht und die es nie gab: die exakte
  Schreib-Reihenfolge (Tiefensuche, LETZTES Kind zuerst), der Halt der
  Kaskade an der ersten unveränderten Ebene gegen das Durchsteigen der
  Nachberechnung (eine absichtliche Asymmetrie, jetzt gepinnt), eine Wurzel,
  die nicht in der Liste ist (bekommt ihren Schreibvorgang trotzdem), ein
  verwaister Elternteil, die leere Eltern-Id (Wahrheitswert-Test: kein
  Elternteil, in BEIDE Richtungen — der #46-Zwilling, diesmal vorab gepinnt),
  der leere Heute-Schlüssel, das leere geplante Datum (zählt als datiert).
  `taskCascade.contract.test.ts` spielt zurück (71 Tests); rot bewiesen (Regel
  „abgebrochen bleibt abgebrochen" entfernt → die Kaskaden-Zeilen fallen).
  ↳ **Schritt 2 (Folge-PR auf #49): gebaut.** `cal_core::task_cascade` — ohne
  Feature-Gate — plant die Schreibvorgänge (`plan_status_cascade_json`,
  `plan_ancestor_recompute_json`; Antwort = `StatusWrite {task_id, status,
  scheduled_date?}` in Anwendungsreihenfolge) und beantwortet das Begleitdatum
  (`auto_date_on_start_json`), weil der Aufgaben-Dialog das Datum der Wurzel
  selbst setzt. Drei Türen auf beiden Oberflächen, sechs Wire-Typen erzeugt.
  Die Ableitung (`deriveStatusFromChildren`) hat KEINE eigene Tür — kein
  Aufrufer braucht sie allein; die Fixture beobachtet sie durch die
  Nachberechnung (Elternteil zweimal gefragt, als `open` und als `cancelled`),
  ihre acht Desktop-Unit-Tests sind gestrichen (17 Anwesenheitsmengen liegen in
  der Tabelle). Die Hülle schickt vier Felder je Zeile (`id`, `status`,
  `parent_id`, `scheduled_date`) und gibt `StatusWrite`/`CascadeOptions` in der
  alten Gestalt zurück — kein Aufrufer geändert. Die drei Wahrheitswert-Regeln
  (leere Eltern-Id, leerer Heute-Schlüssel, leeres Datum) liest der Kern wie
  das TypeScript, die Hülle schickt für die ersten zwei ohnehin `null`. Rust
  5/5 beim ersten Lauf (70 Zeilen + Draht), rot bewiesen (Asymmetrie der
  Nachberechnung entfernt → eine Zeile fällt).

- [x] **Die Wiederholungs-Projektion zieht in den Kern**
  (`expandTaskOccurrences`), das letzte Aufgaben-Modul des Bogens, in denselben
  zwei Schritten. Drei Antworten: welche Vorkommen eine wiederkehrende
  eingeplante Aufgabe in einem Fenster zeigt — die echte Aufgabe an ihrem
  eigenen Tag, schreibgeschützte Projektionen an jedem anderen, alles andere
  unverändert durchgereicht (`expandScheduledRecurringTasks`); ein Schritt
  desselben Laufs (`nextTaskOccurrence`); was „auf diesen Tag verschieben" auf
  einer Quelle sein kann, der das Datum gehört (`occurrenceMoveTarget`). Der
  Kern antwortet mit POSITIONEN und TAGEN (welche Eingabe-Aufgabe, welcher Tag,
  echt oder projiziert); die Kopie und ihre Id (`<id> occ <tag>`) baut die
  Hülle, wie sie sie auch zurückliest.
  ↳ **Schritt 1 (dieser PR): die Tabelle.**
  `crates/cal-core/tests/fixtures/taskOccurrences.json`, gemessen am heutigen
  TypeScript: 41 Projektionen, 14 Schritte, 7 Verschiebungen — die 34
  Desktop-Tests plus die Zeilen, die der Umzug braucht und die es nie gab: eine
  Basis NACH dem Fenster (fehlt, wird nicht durchgereicht), ein leeres Fenster,
  die Standard-Obergrenze 400, die Schritt-Obergrenze 100 000 (Basis 1700 kommt
  nie an), Intervall 0 = 1, ein Zähl-Ende endet nicht, ungültige Feste Daten
  werden VERWORFEN (Tag 32, Monat 13, Tag 0) — der Spawner klemmt stattdessen,
  ein Unterschied zwischen Spawner und Projektor, gepinnt wie der Projektor
  heute antwortet; monatlich ohne Monatstag schreitet vom geklemmten Tag weiter
  (31. → 28. → 28.), eine Basis abseits ihres Wochentags zeigt sich trotzdem,
  zwei Serien bleiben in Eingabe-Reihenfolge, `in_progress` projiziert. Eine
  Zeile trägt `wasTypeScript`: ein leeres `scheduled_date` lässt die Aufgabe
  VERSCHWINDEN (JS-Artefakt: "" ist nicht null, parst zu Invalid Date) — kein
  Erzeuger schreibt es; der Port darf "" als undatiert lesen und ändert die
  Zeile dann absichtlich. `expandTaskOccurrences.contract.test.ts` spielt zurück
  (63 Tests); rot bewiesen (Regel „erledigt projiziert nicht" entfernt →
  zwei Zeilen fallen).
  ↳ **Schritt 2 (Folge-PR auf #51): gebaut.** `cal_core::task_occurrences` —
  ohne Feature-Gate — läuft auf den Schrittfunktionen des Spawners
  (`spawn::next_trigger`, `spawn::recurrence_ended`, jetzt `pub(crate)`) und
  liest die Regel vorher wie der Projektor: ungültige Feste Daten verworfen
  (keine übrig = keine), Monatstag außerhalb 1..31 = keiner. Drei Türen auf
  beiden Oberflächen (`expandTaskOccurrences` → Zeilen `{task, day,
  projection}`, `nextTaskOccurrence`, `occurrenceMoveTarget`), sechs Wire-Typen
  erzeugt. Die Hülle schickt drei Felder je Zeile (`status`, `scheduled_date`,
  `recurrence` im Wire-Format), legt die Antwort über die eigenen Zeilen
  (echte Aufgabe = das Objekt des Aufrufers, Projektion = Kopie mit
  `<id> occ <tag>`) und behält die Id-Kodierung; `nextTaskOccurrence` nimmt
  weiter den Formularwert und wandelt mit `toBackend`. Die
  `wasTypeScript`-Zeile ist absichtlich geändert: ein leeres `scheduled_date`
  liest die Hülle als undatiert, die Aufgabe wird durchgereicht statt zu
  verschwinden (Zeile jetzt `an-empty-scheduled-date-is-undated`, im Rust-Test
  dieselbe Normalisierung). Der Spawner selbst bleibt unverändert — sein Klemmen
  ungültiger Fester Daten ist ein eigener Punkt (unten). Rust 4/4 beim ersten
  Lauf (62 Zeilen + Draht), rot bewiesen (Verwerf-Regel entfernt → die
  Tag-32-Zeile und die Alle-ungültig-Zeile fallen).

- [x] **Spawner und Projektor lesen ungültige Feste Daten verschieden.** ENTSCHIEDEN
  UND ANGEGLICHEN (siehe unten).
  `spawn::next_fixed_date_after` KLEMMT Tag 32 auf den Monatsletzten und Tag 0
  auf den 1.; `fromBackend` (und jetzt `task_occurrences::projector_rule`)
  VERWIRFT solche Einträge. Dasselbe beim Monatstag: `spawn::advance` klemmt
  `day_of_month` ≥ 32 auf den Monatsletzten und liefert bei 0 gar KEIN Datum
  (`clamp_to_month(y, m, 0)` = None — es wird keine nächste Instanz erzeugt,
  obwohl der Kalender den 15. jedes Monats projiziert hat); `projector_rule`
  verwirft den Eintrag und geht in ganzen Monaten vom Ankertag weiter. Kein
  Editor schreibt solche Werte (`toBackend` bereinigt, EWS klemmt beim
  Abbilden), ein Sync-übertragener oder fremd geschriebener Datensatz könnte.
  Entscheiden: eine Lesart für beide — vermutlich das Verwerfen, weil ein
  Trigger, den niemand so gemeint hat, kein Datum erzeugen sollte; dann
  `spawn.rs` anpassen (`day_of_month.filter(1..=31)` auch dort, Feste Daten
  bereinigen statt klemmen) und die Fixture-Zeilen
  `a-fixed-date-with-day-32-is-dropped` und
  `monthly-day-of-month-clamps-to-short-months` bleiben, wie sie sind. (Vom
  dritten Gegenleser des Port-PRs gefunden: die Flagge nannte nur die Festen
  Daten.)
  ↳ **Angeglichen: das Verwerfen, auf beiden Seiten.** `spawn.rs` liest eine
  Regel jetzt wie der Projektor — `is_valid_month_day` (Monat 1..12, Tag 1..31)
  entscheidet, ob ein Fester Trigger überhaupt einen Kalendertag benennt;
  ungültige werden übersprungen, und nur eine Regel mit mindestens einem
  gültigen Trigger ist eine Feste-Daten-Regel (sonst läuft die Frequenz, auch
  im Backlog-Zweig). `advance` ignoriert einen Monatstag außerhalb 1..31 statt
  ihn zu klemmen (0 lieferte vorher gar kein Datum). Ein GÜLTIGER Tag über
  die Monatslänge hinaus klemmt weiter (30. Februar = Monatsende), beide
  Seiten. `task_occurrences::projector_rule` ist damit weg — der Projektor
  braucht keine eigene Lesart mehr, die Fixture-Zeilen laufen unverändert
  durch dieselben Schrittfunktionen. Sieben Spawner-Tests pinnen die Lesart
  (Tag 32/Monat 13/Tag 0 verworfen, ungültig neben gültig ignoriert, 30.
  Februar klemmt, Backlog mit nur ungültigen Triggern nimmt sein Intervall,
  Monatstag 0 und 40 schreiten in ganzen Monaten, Monatstag 31 klemmt).
- [x] **Die kleinen Doppelungen ziehen in den Kern** — der Bogen nach den
  Aufgaben-Regeln (entschieden 2026-09-13): `taskAssignment`, dann
  `eventGroups`, `signatures`, `birthdays`, `planTaskDates`,
  `syncConflictGroups`; ein PR-Paar pro Modul, vermessen, dann Port.
  ↳ **taskAssignment, Schritt 1 (dieser PR): die Tabelle.** Von den fünf
  Exporten ist `isMineOrUnassigned` längst der Kern (`is_mine_or_unassigned`,
  gepinnt durch `shared/contracts/taskOwnership.json`, das host-core liest);
  die TypeScript-Kopie dient noch `shared/dayStart.ts` und fällt mit dem
  Tagesstart. `classifyDoneByMe` hat seit der Gruppierung (#42) keinen
  Aufrufer mehr und fällt mit dem Port. Was umzieht: `selfAssignOnStatusChange`
  (wer eine Aufgabe nach dem Statuswechsel hält — nehmen beim Starten oder
  Erledigen, zurücktreten beim Wiederöffnen; vier Aufrufstellen auf beiden
  Oberflächen), `taskAssignmentMode` (wie viele Personen eine Liste halten
  kann; fehlende Fähigkeit = keine) und `clampAssignees` (auf das kürzen, was
  die Liste hält — die ERSTE bleibt, dieselbe wie bei Todoists Adapter).
  `crates/cal-core/tests/fixtures/taskAssignment.json`, gemessen am heutigen
  TypeScript: 15 Zuweisungs-, 6 Modus-, 5 Kürzungs-Zeilen — die Desktop-Tests
  plus die Zeilen, die der Umzug braucht: Reihenfolge bleibt, wenn ich in der
  Mitte stehe; JEDE Kopie von mir fällt beim Zurücktreten; Abbrechen einer
  Aufgabe, die ich halte; `in_progress` auf der Aufgabe eines Kollegen; leere
  Liste unter `single`; jeder deklarierte Modus. Der Kern wird POSITIONEN
  antworten (welche der gegebenen Zuweisungen bleiben) oder einen Zustand
  („nimm mich"), nie eine Nutzer-Zeile. `taskAssignment.contract.test.ts`
  spielt zurück (27 Tests); rot bewiesen (Zurücktreten leert alles → drei
  Zeilen fallen).
  ↳ **Schritt 2 (Folge-PR auf #55): gebaut.** `cal_core::task_assignment`
  beantwortet die drei Fragen: `self_assign_on_status_json` mit einem
  ZUSTAND (`unchanged` / `assign_me` / `keep {positions}` — welche der
  gegebenen Zuweisungen bleiben, in Reihenfolge), `task_assignment_mode_json`
  (liest nur `task_assignment` aus dem Fähigkeiten-Block, fehlend = keine),
  `clamp_assignees_json` (Positionen; `single` behält die erste). Ein Nutzer
  ist auf der Leitung seine Id — die Regeln vergleichen nur Ids —, und keine
  Nutzer-Zeile wird zurückgegeben. `TaskAssignment` ist statt einer
  Zeichenkette NACH UNTEN gezogen: die Aufzählung liegt jetzt in `cal-core`,
  `plugin-core` reexportiert sie unter dem alten Pfad (kein Aufrufer im
  Manifest geändert, das erzeugte `TaskAssignment.ts` ist dasselbe). Drei
  Türen auf beiden Oberflächen, fünf Wire-Typen erzeugt. Die Hülle schickt
  Ids und legt Positionen über die eigenen Nutzer-Objekte; Signaturen der drei
  Funktionen unverändert, kein Aufrufer geändert. `classifyDoneByMe` (tot seit
  #42) ist gelöscht; `isMineOrUnassigned` bleibt als TypeScript für
  `shared/dayStart.ts`, weiter durch `taskOwnership.json` gepinnt. Rust 4/4
  beim ersten Lauf, rot bewiesen (Zurücktreten behält mich statt der anderen
  → Zeilen-Test und Draht-Test fallen).

- [x] **Die Signaturen ziehen in den Kern** (`signatures`), das zweite Modul
  des Bogens der kleinen Doppelungen. Dazwischen geprüft und gestrichen:
  `eventGroups` (drei Helfer sind JavaScript-Kleber um erzeugte Typen —
  Map-Schlüssel als JSON, Map-Index, Wire-Objekt aus dem Termin; dieselbe
  Begründung wie `eventKey.ts`), `planTaskDates` (liest die Uhr, formatiert)
  und `syncConflictGroups` (Listen-Gruppierung; wenn, dann im Host).
  `birthdays` braucht einen Entwurf: der Host liefert den Namen eines
  Geburtstagskalenders als Schlüssel plus Listenname statt „Birthdays – "
  (DESIGN §4.5 a), dann fallen die Schere und die Präfix-Zwillinge.
  ↳ **Schritt 1 (dieser PR): die Tabelle.** Die Signatur-Regel hat KEINEN
  Rust-Zwilling; beide Editoren laufen sie: die LETZTE Zeile, die genau `-- `
  ist (nachlaufender Leerraum egal), eröffnet den Block; Auslesen, Abschneiden
  (samt Leerzeilen davor), Anwenden (ersetzt statt zu stapeln; leerer Körper
  entfernt; leere Beschreibung öffnet ohne Lücke).
  `crates/cal-core/tests/fixtures/signatures.json`, gemessen am heutigen
  TypeScript: 20 Texte (je Auslesen und Abschneiden) und 19 Anwendungen — die
  11 Desktop-Tests plus die Zeilen, die der Umzug braucht: Marker mit
  Tab/mehr Leerraum, eingerückter Marker (keiner), `---` (keiner), Marker als
  erste/letzte/einzige Zeile, mehrere Leerzeilen davor, ohne Leerzeile davor,
  CRLF (Split nur an LF, das CR bleibt an seiner Zeile), und die Zeichen, bei
  denen JavaScript und Rust auseinandergehen (DESIGN §4.5 c): NEL U+0085 ist
  für JavaScript KEIN Leerraum, BOM U+FEFF und NBSP SIND welcher — der Port
  darf nicht auf `is_whitespace` lehnen. Gemessen und gepinnt: nachlaufende
  Zeilenumbrüche des Textes bleiben erhalten und bekommen die Lücke obendrauf.
  `signatures.contract.test.ts` spielt zurück (60 Tests); rot bewiesen
  (erster statt letzter Marker → die Weiterleitungs-Zeilen fallen).
  ↳ **Schritt 2 (Folge-PR auf #57): gebaut.** `cal_core::signatures` — ohne
  Feature-Gate — mit `signature_in_json`, `strip_signature_json`,
  `apply_signature_json` und der Konstante `SIGNATURE_MARKER`. Der Leerraum ist
  AUSGESCHRIEBEN (`is_js_whitespace`: JavaScripts WhiteSpace + LineTerminator —
  BOM, NBSP und alle Zs zählen, NEL U+0085 nicht), statt auf `is_whitespace` zu
  lehnen; genau die Zeilen, die die Fixture dafür trägt, wären sonst rot. Split
  nur an LF, wie gemessen. Drei Türen auf beiden Oberflächen, zwei
  Wire-Typen erzeugt. Die Hülle behält ihre drei Funktionsnamen und die
  Marker-Konstante (für die Tests, die einen Block ausschreiben; der
  Vertragstest prüft, dass Hülle und Kern dieselbe Marke buchstabieren); kein
  Aufrufer geändert (Termin-Dialog, Signatur-Knopf, mobiler Editor). Rust
  beim ersten Lauf grün, rot bewiesen (erster statt letzter Marker).
  ↳ **Vom Review benannt, kein Befund dieses Ports:** ein einzelnes
  Surrogat-Halbzeichen (kaputtes UTF-16, etwa aus einer fremden Zwischenablage)
  wirft an JEDER JSON-Tür der App — serde lehnt `\ud83d` ohne Partner ab —,
  hier wie bei der Konferenz-Erkennung, die derselbe Editor in derselben
  Beschreibung längst fragt; ein Rust-Rand trägt UTF-8, eine byte-gleiche
  Antwort gäbe es also ohnehin nicht. Kein Erzeuger bekannt (Host-Zeilen sind
  gültiges UTF-8, Eingabefelder liefern wohlgeformte Paare). Wenn Toleranz
  gewünscht ist, gehört sie in die Tür-Konvention insgesamt, nicht in ein
  Modul. 5.000 Zufallstexte mit allen Leerraum- und Steuerzeichen, Emoji und
  Markern: Byte-gleich.

- [x] **Geburtstagskalender: der Kern nennt das Buch, die Oberfläche den Kalender**
  — das letzte Modul des Bogens der kleinen Doppelungen, nach einem Entwurf
  (entschieden 2026-09-13: Feld mit Buchname; Kalenderzeile als Typ erzeugt).
  `host_core::birthdays::synthesise_calendar` schrieb englisch „Birthdays – "
  in `Calendar.name`, und beide `listCalendars`-Hüllen schnitten es mit
  `birthdayCalendarListName` wieder ab. Jetzt ist der Name der Buchname, und
  `host_core::wire::CalendarRow` trägt auf einer Geburtstagszeile — und nur
  dort — `birthdays: {contact_list_id, list_name}`, gestempelt von
  `CalendarRow::new` aus der Id, so dass kein Host es vergessen kann (der
  Desktop-Befehl baute seine Zeilen bisher als Literale und geht jetzt auch
  durch `new`). Eine gemeinsame `localizeBirthdayCalendarName` in
  `shared/birthdays.ts` setzt „Geburtstage – Familie" aus dem Schlüssel; beide
  Hüllen rufen dieselbe. Gefunden und mit entfernt: der Zweig „ein
  umbenannter Geburtstagskalender bleibt, wie er ist" war tot — der Desktop
  hängt die Geburtstagszeilen NACH dem Stempeln der Umbenennungen an, Mobile
  wendet bewusst keine an —, und der Rust-Kommentar, man könne über eine
  Umbenennung neu übersetzen, war falsch. `cal_core::Calendar` und
  `CalendarRow` erzeugen jetzt ihre TypeScript-Typen; die zwei
  handgeschriebenen `Calendar`-Kopien (Desktop `src/api/types.ts`, Mobile
  `api/calendar.ts`) sind weg — dieselbe Anordnung, die bei den
  Aufgabenlisten-Zeilen schon einmal Schaden angerichtet hatte. Die Id-Präfixe
  bleiben (die mobile Erinnerungsübersicht kennt nur die Termin-Id), sind aber
  jetzt durch `shared/contracts/birthdayIds.json` gegen die Ids gepinnt, die
  die Synthese tatsächlich erzeugt; die Termin-Präfix-Zeichenkette ist dafür
  eine Konstante `BIRTHDAY_EVENT_PREFIX` geworden.
- [x] **Der Tagesstart zieht in den Kern** (`dayStart`), ein neuer Bogen nach
  den kleinen Doppelungen (gewählt 2026-09-13). `shared/dayStart.ts` hat außer
  `is_mine_or_unassigned` keinen Rust-Zwilling; Desktop-Prüfer und -Dialog,
  die mobilen Prüfungen, das Modal und der Vorplaner der OS-Benachrichtigungen
  laufen die Regeln jeden Morgen. Drei davon lesen die Uhr selbst
  (`movedToToday`, `filterDeadlinePinTargets`, und `shouldFireToday` über
  `now`); der Kern bekommt Tag und Uhrzeit hinein.
  ↳ **Schritt 1 (dieser PR): die Tabelle.**
  `crates/cal-core/tests/fixtures/dayStart.json`, gemessen am heutigen
  TypeScript in Europe/Berlin: 134 Zeilen über zwölf Regeln — überfällig,
  verschleppt (mit Kopplung), handlungsfähige Nachfahren (Liste und Ja/Nein),
  „auf heute", Frist-Anheften, Tage bis zur Frist, die drei Erinnerungen samt
  Gruppen, das Auslöse-Tor. Die Tests aus `dayStartReview.test.ts`,
  `DeadlinePinChecker.test.ts` und `useCurrentDayKey.test.ts`, plus die
  Zeilen, die der Umzug braucht: Eingabe-Reihenfolge; Zuständigkeit nur per Id
  und für eine Liste ohne Eintrag; ein Projekt-Elternteil mit abgelaufener
  Frist UND abgelaufenem Plan ist nie überfällig, landet deshalb bei
  „verschleppt" und versteckt seine verschleppte Unteraufgabe; die Kopplung
  fragt nur die Liste der Unteraufgabe (der Vorfahr darf in einer
  ungekoppelten liegen); der verschleppte Vorfahr eines Kollegen versteckt
  nichts; die Stapel-Reihenfolge der Nachfahren; beide Zeitumstellungen und
  ein Schalttag, ein Jahr unter 100 (JavaScript repariert es, der Rückweg
  lehnt ab); das Durchfallen in die nächste Gruppe bei ausgeschaltetem
  Schalter; die Ränder des Auslöse-Parsers (Sekunden, Leerzeichen, einstellige
  Minute, nicht-ASCII-Ziffern, Marke eines anderen Tages). Als
  `wasTypeScript` markiert: ungepolsterte und hexadezimale Tage, ein Anker,
  der kein Tag ist (Textvergleich), eine leere Uhrzeit, und eine doppelte Id,
  unter der der Weg zweimal läuft (der Enkel käme zweimal in den Stapel).
  Nicht messbar, weil es hängt: drei Baum-Wege ohne Besucht-Menge laufen bei
  einem Eltern-Zyklus endlos (`hasActionableDescendants` für jeden Kandidaten
  der Erinnerungen, `actionableDescendants`, die Kopplung beim Verschleppen);
  der Port muss enden. Außen vor und warum (`notInThisTable`): die
  Zusammensetzung um die Regeln — verschleppte Zeilen nach dem
  Übertrags-Standard der Liste teilen, die „aufgetaucht"-Zahl, die Ziele des
  stillen Stapels — liegt DREIMAL inline (Desktop-Prüfer, `useDayStartChecks`,
  `dayStartSchedule`) und ist der nächste Schritt; `effectiveForList` und
  `parseCountdownDays` gibt es je zweimal; `host_core::reminders` liest
  dieselbe Einstellung `tasks.dayStartTrigger` anders (Sekunden erlaubt,
  Unsinn heißt Mitternacht statt „sofort") — eine Entscheidung für den Port.
  `dayStart.contract.test.ts` spielt zurück (135 Tests); rot bewiesen (eine
  heute fällige Frist als überfällig → zwei Zeilen fallen). Kein
  Produktionscode geändert.
  ↳ **Schritt 2 (Folge-PR auf #60): gebaut.** `cal_core::day_start` — ohne
  Feature-Gate — mit EINER Tür `day_start_json`: eine `DayStartQuestion` nennt
  ihre Regel (`rule`: overdue, carried_over, actionable_descendants,
  has_actionable_descendants, moved_to_today, deadline_pin_targets,
  days_until_deadline, untimed_today, deadline_arrived, deadline_countdown,
  reminder_groups, should_fire) und trägt, was diese Regel liest; die Antwort
  sind Positionen, Tage oder Ja/Nein. Zwölf Türen wären zwölf Verdrahtungen je
  Oberfläche für dieselbe Überfahrt gewesen. Der Kern liest keine Uhr: die Hülle
  schickt den Tag und für das Auslöse-Tor Stunde und Minute. Ein Nutzer ist
  seine Id, die Identität und die Kopplung reisen je Liste. Tage werden wie im
  TypeScript als TEXT verglichen (nach UTF-16-Einheit, damit auch ein Anker,
  der kein Tag ist, gleich sortiert); nur die Tage bis zur Frist lesen einen
  Tag als Datum, und zwar streng (`YYYY-MM-DD`, ASCII-Ziffern, Jahr ab 100).
  Die Wege nach unten erweitern jede Id höchstens einmal, der Aufstieg hält an
  einer schon gesehenen Id — ein Eltern-Zyklus hängt den Tagesstart nicht mehr
  (Rust-Tests in `day_start::walks`). ABSICHTLICH geänderte Fixture-Zeilen: ein
  ungepolsterter und ein hexadezimaler Tag sind keine Tage mehr, und unter einer
  doppelten Id läuft der Weg einmal (der Enkel kommt einmal in den Stapel, beide
  Zeilen mit der Id bleiben — zwei Konten, zwei Aufgaben). Die Hülle behält alle
  zwölf Funktionsnamen und Signaturen; kein Aufrufer geändert. Die letzte
  TypeScript-Kopie von `isMineOrUnassigned` ist gelöscht; der Kern fragt
  `task_assignment::mine_or_unassigned` über Ids, und
  `shared/contracts/taskOwnership.json` wird auf der TypeScript-Seite jetzt
  durch die Tagesstart-Tür gelesen (DESIGN, Reichweiten-Wächter-Kommentar
  angepasst). Rust 19/19 beim ersten Lauf, rot bewiesen.
  ↳ **Vom Review gefunden und behoben:** die vier Übertrags-Schleifen
  (Desktop-Prüfer und -Dialog, mobile Prüfungen und Modal) fragten
  `actionableDescendants` je verschleppter Wurzel, und jede Frage schickte und
  indexierte die ganze Aufgabenliste — bei 2000 Aufgaben und 100 Wurzeln etwa
  0,4 s statt 6 ms, auf dem UI-Thread. Jetzt gibt es die Stapelform
  `actionable_descendants_of` (Shell: `actionableDescendantsOf`): eine Frage für
  alle gekoppelten Wurzeln, ein Index; die Schleifen bauen ihre Ziele in
  derselben Reihenfolge. In Rust und durch die Tür gegen den Einzelweg über jede
  Nachfahren-Zeile der Fixture gepinnt. Dazu vier veraltete Sätze (die
  taskAssignment-Fixture, der Rust-Leser des Besitz-Vertrags liegt in host-core,
  die `writtenBy`-Zeile nannte die umbenannte Zeile, der Kopf des
  TypeScript-Vertragstests). Acht weitere Befunde widerlegt, darunter die
  Rundung naher Fließkommazahlen (kein Aufrufer erzeugt sie: das Fenster ist
  1..30 geklemmt, die Aufgaben-Überschreibung ist i64) und Zeitzonen, die einen
  Kalendertag übersprangen (der Kern zählt Kalendertage, wie die Funktion es
  immer versprach; betroffen wären nur historische Tage vor dem Heute).

- [x] **Die Tagesstart-Zusammensetzung zieht in den Kern** — der zweite Teil des
  Tagesstart-Bogens, nach den Regeln (#60/#61). Entschieden 2026-09-13: EINE
  Planungs-Frage an den Kern; das Einlesen der Aufgaben-Einstellungen folgt als
  eigener Schritt ebenfalls in den Kern. Die Zusammensetzung steht dreimal
  inline — Desktop-`DayStartReviewChecker`, mobile `useDayStartChecks`, mobiler
  `dayStartSchedule` (für künftige Morgen, nur die Zahl): Überfällige,
  verschleppte Zeilen nach dem Übertrags-Standard der Liste in Fragen / Heute /
  Backlog geteilt, die Ziele der stillen Stapel (Wurzel plus, wo ihre Liste
  koppelt, die handlungsfähigen Nachfahren), die Erinnerungsgruppen und die
  Zahl, die den Rückblick öffnet.
  ↳ **Schritt 1 (dieser PR): die Tabelle.**
  `crates/cal-core/tests/fixtures/dayStartPlan.json`, gemessen am heutigen
  TypeScript: 19 Fälle. Gemessen wurde der Block des Desktop-Prüfers, wörtlich
  in die Testhilfe kopiert (samt Ziel-Sammlung aus `runAutoCarryOverBatch`);
  ein Textvergleich bestätigt Zeile für Zeile, dass Aufteilung und Ziel-Sammlung
  gleich sind und die mobilen Prüfungen denselben Code laufen. Der Vorplaner
  behält Zeilen mit genau `ask`, die Prüfer alles außer `today`/`backlog` — auf
  beiden Oberflächen ist der Wert beim Einlesen geprüft, also dieselbe Menge.
  Gepinnt: Aufteilung nach globalem Standard und Überschreibungen je Feld,
  Überfällige zählen in jeder Liste und sind nie stille Zeile, Erinnerungen
  allein öffnen den Rückblick, die Zahl ist Überfällige + Fragen + Erinnerungen,
  Ziele Wurzel für Wurzel mit Nachfahren nur bei koppelnder Liste, eine
  Unteraufgabe, die zugleich eigene Zeile ist, einmal. Gemessen und gepinnt, wie
  es ist: eine Unteraufgabe in einer ungekoppelten Backlog-Liste unter einer
  Heute-Wurzel steht in BEIDEN Stapeln (Heute läuft zuerst, Backlog danach),
  und die offene Unteraufgabe einer Kollegin unter meiner Wurzel wird
  mitgetragen (der Weg nach unten fragt keine Zuständigkeit).
  `dayStartPlan.contract.test.ts` spielt zurück (20 Tests); rot bewiesen
  (Backlog-Zeilen als Heute-Zeilen → drei Fälle fallen). Kein Produktionscode
  geändert.
  ↳ **Schritt 2 (Folge-PR auf #62): gebaut.** `cal_core::day_start::plan`,
  gefragt über dieselbe Tür (`rule: "plan"`): Überfällige, Fragen / Heute /
  Backlog, die Ziele beider Stapel, die Erinnerungsgruppen und die Zahl, in
  Positionen. Die Einstellungen reisen je Liste aufgelöst mit
  (`DayStartListSettings`, `CarryOverDefault`); eine Liste, die die Frage nicht
  nennt, koppelt nicht und fragt. Die Hülle `planDayStart` legt die Antwort
  über die eigenen Aufgaben; Desktop-Prüfer, mobile Prüfungen und mobiler
  Vorplaner fragen sie, die drei Inline-Kopien und die Ziel-Sammlung in beiden
  `runAutoCarryOverBatch` sind weg. ZWEI Antworten absichtlich geändert
  (Toni, 2026-09-13): **die Elternaufgabe entscheidet** — eine verschleppte
  Zeile, die eine still übertragene Wurzel mitbringt, ist keine eigene Zeile
  mehr (vorher zählte sie doppelt, wurde nach dem Verschieben noch gefragt und
  mit anderem Standard ihrer eigenen Liste von beiden Stapeln geschrieben, der
  spätere gewann); und **der Stapel bringt nur, was mir oder niemandem
  gehört** — dieselbe Zuständigkeit, nach der die Zeilen selbst gewählt werden
  (vorher auch die offene Unteraufgabe einer Kollegin; der Weg geht durch sie
  hindurch weiter). Die Sammel-Knöpfe in Dialog und Modal fragen
  die Stapelform jetzt mit `meFor`; die Einzel-Aktion je Zeile bleibt ohne
  Zuständigkeit. Fixture: drei Zeilen geändert, drei neu (je mit Notiz), 22
  Fälle. Rust 24/24 beim ersten Lauf; rot bewiesen (Mitnehmen ausgeschaltet →
  die Plan-Zeilen fallen).
  ↳ **Vom Review gefunden und behoben:** mit wiederholten Ids (zwei Konten)
  ging eine verschleppte Aufgabe verloren — nicht gefragt, von keinem Stapel
  geschrieben. Zwei Wege dahin: die Ziele waren nach Id gesammelt, so dass eine
  zweite Zeile mit derselben Id die genommene verdrängte; und Wurzeln konnten
  einander nehmen, weil der Weg nach unten jeder Zeile mit der Eltern-Id folgt,
  der Aufstieg aber nur der letzten Zeile mit einer Id. Jetzt werden Ziele je
  Zeile gesammelt (zwei Zeilen mit einer Id sind zwei Aufgaben und werden beide
  geschrieben — die JavaScript-`Map` behielt nur die spätere), und eine
  genommene Zeile, die kein verbleibender Stapel schriebe, bleibt in ihrem
  Teil. Mit eindeutigen Ids ändert sich nichts (200.000 Zufallsmorgen gegen eine
  unabhängige Nachbildung der Entscheidungen: keine unerklärte Abweichung).
  Dazu: die Begründungen im Moduldoc, hier und im PR waren zu stark („nie in
  beide Richtungen“, „in beiden Stapeln“, „wie jede andere Regel“), der
  Dialog-Kommentar nannte Sammel-Knöpfe und Einzel-Aktion gleich, der
  Besitz-Weg der Sammel-Knöpfe hatte keinen Test (jetzt in Rust durch die Tür
  und in TypeScript), die Namens-Wächter nannten die neuen Zeilen nicht, und
  zwei Fixture-Texte beschrieben den Stand vor dem Umzug.

- [x] **Die Aufgaben-Einstellungen ziehen in den Kern** — der dritte Teil des
  Tagesstart-Bogens, nach Regeln (#60/#61) und Zusammensetzung (#62/#63).
  Entschieden 2026-09-13. Beide Oberflächen lesen dieselben sechzehn
  gespeicherten Werte mit je eigener Kopie jeder Regel: die Aufgaben-Schalter,
  das Countdown-Fenster, das Tagesfenster des Kalenders, Ansicht, Abhaken,
  Übertrags-Standard, Auslöser und die Überschreibungen je Liste — Desktop im
  `TaskCascadeProvider` (private Helfer), Mobile in `taskBehaviour.ts`. Dazu die
  wirksamen Werte je Liste und was beim Schreiben geklemmt wird.
  ↳ **Schritt 1 (dieser PR): die Tabelle.**
  `crates/cal-core/tests/fixtures/taskSettings.json`, gemessen am ECHTEN Code
  beider Oberflächen: der Desktop-Provider gerendert, seine Lesungen aus der
  Tabelle beantwortet; das mobile Modul mit gemocktem Einstellungs-Modul. 88
  Zeilen: 54 Lesungen, 6 wirksame Werte, 12 Countdown-Schreibungen, 9
  Tagesfenster-Schreibungen, 7 Überschreibungs-Änderungen. Gepinnt: Schalter
  gehen nur bei genau `false` aus (die Zweistufen-Priorität nur bei genau
  `true` an); das Countdown-Fenster über `parseInt` (`12abc` ist 12, `1e2` ist
  1, `0x10` ist 0 und wird 1) und 1..30 geklemmt, beim Schreiben gerundet,
  nicht-endlich ist der Standard 3; das Tagesfenster auf halbe Stunden
  gerundet (halb nach oben), geklemmt, verdreht oder leer ist der ganze Tag;
  der Auslöser nur aus den fünf angebotenen Werten (`07:00` wird `00:00`); die
  Überschreibungen je Feld geprüft, leere Einträge fallen, die Reihenfolge der
  gespeicherten JSON-Schlüssel bleibt beim Ändern.
  **Wo die Oberflächen heute auseinandergehen** (Zeile trägt beide Antworten):
  eine fehlgeschlagene Lesung macht mobil ALLE Einstellungen zum Standard, am
  Desktop nur die eine; und eine Liste mit der Id `__proto__` wird am Desktop
  gespeichert, mobil nicht. JavaScript-Artefakte als `wasTypeScript`: die Liste
  `__proto__` geht beim Lesen als Feld verloren und wirkt über den Prototyp
  trotzdem. `taskSettings.contract.test.tsx` spielt beide Oberflächen zurück
  (89 Tests); rot bewiesen (mobile Klemme auf 29 → die fünf Zeilen, die auf 30
  klemmen, fallen für Mobile). Kein Produktionscode geändert.
  Nachgetragen: die Testhilfe lud die mobilen Module statisch, und die
  Desktop-Typprüfung folgte ihnen bis ins Expo-Brückenmodul — in der CI ohne
  mobile Pakete rot. Jetzt über einen Pfad in einer Variablen geladen, dem
  weder `tsc` noch der Bundler folgt.
  ↳ **Schritt 2 (Folge-PR auf #64): gebaut.** `cal_core::task_settings` mit
  EINER Tür `task_settings_json` und fünf Regeln: `read` (die gespeicherten
  Zeichenketten → die Einstellungen), `effective` (die wirksamen Werte einer
  Liste), `countdown_days_to_store`, `day_window_to_store` und
  `with_list_override`. Gelesen wie JavaScript: `parseInt` (führender
  JavaScript-Leerraum, Vorzeichen, ASCII-Ziffern), `Math.round` (halb nach
  oben), Aufzählungen nur mit ihren Gliedern, die Überschreibungen in der
  Schlüssel-Reihenfolge eines JavaScript-Objekts (Array-Index-Ids zuerst
  aufsteigend, wiederholter Schlüssel: erster Platz, letzter Wert) — ein eigener
  Deserializer, weil `serde_json` ohne `preserve_order` sortiert. Hülle
  `shared/taskSettings.ts`; der Desktop-`TaskCascadeProvider` und die mobile
  `taskBehaviour.ts` lesen und schreiben nur noch den Speicher, alle
  Parse-Helfer beider Seiten sind weg, die Standardwerte fragen beide beim
  Kern (mobil erst beim ersten Gebrauch, nie beim Import). ABSICHTLICH
  geändert (Toni, 2026-09-13): **ein Lesefehler lässt nur diesen Wert auf den
  Standard fallen** (mobil liest jetzt jeden Schlüssel mit eigenem `catch`);
  **eine Lesart des Auslösers** — `host_core::reminders::day_start_time` fragt
  `cal_core::day_start_trigger` (nur die fünf angebotenen Werte, sonst
  `00:00`; vorher jede Uhrzeit, auch mit Sekunden), mit eigenem Host-Test; und
  eine Liste `__proto__` ist eine gewöhnliche Liste. Fixture: vier Zeilen
  geändert, eine neu (numerische Listen-Ids zuerst), 89 Zeilen, keine trägt
  mehr eine Desktop-Antwort. Rust 12/12 und Host 1/1 beim ersten Lauf.
  Nebenbei nötig: `wasm-opt` erlaubt jetzt auch `nontrapping-float-to-int`
  (die Klemmen wandeln f64 in ganze Tage und Minuten, rustc erzeugt
  `i32.trunc_sat_f64_u`, der gebündelte Optimierer lehnte es ab — wie zuvor
  bulk-memory); und der TypeScript-Vertragstest liest seine Fixture mit
  `JSON.parse` statt per Import, weil ein JSON-Import den Schlüssel
  `__proto__` zum Prototyp macht.
  Nach der Prüfung (drei Linsen: 8 bestätigt, 3 widerlegt) behoben: ein
  Countdown, den `parseInt` als Unendlich liest (jenseits von 1,8e308, etwa
  eine 1 mit 309 Nullen), las 30
  statt des Standards 3 — jetzt wieder 3 wie im TypeScript; `serde_json` las
  manche JavaScript-Zahlen eine ULP daneben (104.99999999999999 als 105, also
  120 statt 90) — cal-core schaltet `float_roundtrip` ein. Je eine Zeile dazu
  (91 Zeilen), die geänderten und neuen Zeilen stehen in beiden
  Anti-Stille-Listen, vier veraltete Beschreibungen korrigiert (Notiz der
  Auslöser-Zeile, `dayStart.json`, Kopf des TypeScript-Vertragstests,
  Provider-Doku). Widerlegt: eine Override-Tabelle mit Zahlen jenseits von
  f64, 128 Ebenen Tiefe oder einzelnen Surrogaten fällt ganz auf leer — kein
  Aperio-Schreiber erzeugt so etwas.

- **Termin-Wiederholung zieht in den Kern** — der erledigte Teil; was daran offen ist, steht oben.
  ↳ **Schritt 1 (Pin): gebaut.** `shared/contracts/eventOccurrences.json`
  (dort, weil host-core die Tabelle liest und nur von dort einbetten darf),
  heute 88 Zeilen: Regeln (auch WKST, BYMONTH mit BYDAY, BYMONTHDAY=-1), Bereich
  (auch zonierte Serien genau an den Rändern), UNTIL (auch das `T235959Z` des
  Editors und ein zoniertes UNTIL über eine Zeitumstellung), Ausnahmen, Zonen,
  ganztägig, Einzeländerungen, Größe. `expect` ist die Antwort der Ansichten
  (`expandAll`); wo die Erinnerungen anders antworten — so wie
  `event_triggers` ausrollt, seit 214 jede Einzeländerung mit ihrem Platz aus
  ihrer Serie genommen —, trägt die Zeile `reminders`. Verglichen
  werden Zeitpunkte, sortiert nach Zeitpunkt und Position; die Reihenfolge von
  `expandAll` (nach dem Text des Starts) zählt nicht. Beim Pin wichen **22
  Zeilen** ab (heute 13, benannt in `DIFFERING` in `reminders.rs`; die Zonen
  seit 26a, das UNTIL einer Serie von Tagen seit 201 und die
  Einzeländerungen seit 214 sind einig), jede eine Entscheidung für den Port: UNTIL als reines Datum, ohne `Z` oder
  vor dem Start (die rrule-Kiste nimmt die Regel nicht an, die Erinnerungen
  behalten nur den Starttermin; rrule.js liest ohne Zone ein Datum als 00:00
  UTC und eine Uhrzeit ohne `Z` als UTC, bei einer zonierten Serie beides als
  Wanduhrzeit — eine ganztägige Serie westlich von UTC verliert so ihren
  letzten Tag, `wasTypeScript`); ein Start mit Millisekunden (die Erinnerungen
  verlieren sie und beginnen einen Tag später); ein abschließendes Semikolon
  (rrule.js scheitert, die Kiste liest es); eine Ausnahme eine Millisekunde
  daneben (die Erinnerungen löschen das Vorkommen trotzdem); ein Zonenname mit
  Leerzeichen (host-core trimmt, Intl nicht) oder in Kleinbuchstaben (Intl
  nimmt ihn, chrono-tz nicht); eine Zeitumstellung um Mitternacht (Santiago:
  die Ansichten schieben 00:30 auf 01:30, die Erinnerungen lassen den Tag aus
  und enden einen Tag später); eine abgesagte Serie (die Erinnerungen überspringen sie,
  gewollt); und die Kappe der Erinnerungen bei 500 Vorkommen. Auf beiden Seiten
  gleich und gepinnt: die Sommerzeit-Lücke (vorwärts um die Lückenlänge), die
  Überlappung (die frühere Lesung), Einzeländerungen, abgesagt oder verschoben,
  auch an einer zonierten Serie nach der Umstellung (seit 214 nehmen sie auch
  in den Erinnerungen ihren Platz aus der Serie), zonierte Serien an den
  Bereichsrändern, ein
  zoniertes UNTIL mit `Z` über eine Umstellung, WKST, ganztägige Serien ohne
  Zone (steppen in UTC, nach der Umstellung um 23:00 am Vortag), das
  `T235959Z` des Editors auf einer ganztägigen Serie östlich von UTC (behielt
  einen Tag zu viel — seit 201 entschieden: Ziffern auf der Tagesuhr) und ein
  Vorkommen, das vor dem Bereich
  begann (fehlt, gewählt wird nach dem Start). Verträge:
  `src/intl/eventOccurrences.contract.test.ts` (Ansichten) und
  `event_occurrence_contract` in `host-core/src/reminders.rs` (Erinnerungen,
  die abweichenden Zeilen namentlich). Die Prüfung von #67 fand die Lücken und
  das Reihenfolge-Artefakt; die Tabelle wurde danach neu gemessen.
  ↳ **Beifund, vorab behoben (Toni, 2026-09-14):** eine Serie verlor beim
  Bearbeiten als Ganzes ihre Zeitzone. Beide Editoren bauten
  `{rrule, exceptions}` aus dem Formular neu, ohne `tzid`, und jeder Schreiber
  speichert, was er bekommt: lokal blieb `rrule_tzid` leer, CalDAV, Google,
  Graph und EWS schrieben den Start in UTC. Ab der nächsten Zeitumstellung
  rutschte die Serie um eine Stunde, in den Ansichten, in ihren Erinnerungen
  und in jedem anderen Programm. Betroffen war jede Serie mit Zone, auch eine
  vom Anbieter (iPhone, Outlook, Google), die seit dem 23.06. als Ganzes
  bearbeitet wurde; ein Termin, der im Editor zur Serie wurde, bekam nie eine.
  Jetzt fragen beide Editoren
  `editedRecurrence` (`shared/recurrence.ts`): die Regel aus dem Formular, die
  Ausnahmen und die Zone der Serie. Ein Termin, der im Editor zur Serie wird,
  bekommt die Zone des Geräts wie eine neue Serie. Eine Serie, die schon ohne
  Zone wiederholt, bleibt unverändert: eine verlorene Zone und eine gewollte
  UTC-Serie sehen gleich aus, und das Stempeln verschöbe späte Termine auf einen
  anderen Wochentag (Nachprüfung von #68; die zuerst gebaute Reparatur beim
  Speichern ist deshalb zurückgenommen, Toni 2026-09-14). Die Hilfe beschreibt
  das Verrutschen unter „Fehlersuche & Protokolle".
  ↳ **Eine Zonen-Regel im Kern (Zeitzonen-Auswahl, Stufe 2, 2026-09-14):**
  Welche gespeicherten Zonennamen eine Zone sind, entschieden drei Stellen
  verschieden:
  - Die Ansichten nahmen jeden Namen außer `UTC`.
  - Die Erinnerungen trimmten den Namen und kannten ihn nur in exakter
    Schreibweise.
  - Eine neue Serie bekam, was das Gerät meldete.
  Jetzt antwortet `cal_core::series_clock` einmal für alle (Toni, 26a). Ein Name
  zählt, wenn tzdata ihn kennt und er keiner der 18 UTC-Namen ist.
  Groß-/Kleinschreibung (ASCII) spielt keine Rolle, getrimmt wird nichts.
  - **Namen:** `cargo xtask tz-list` erzeugt sie aus den tzdata-Dateien von
    chrono-tz. CI prüft das mit `--check`.
  - **Fixture:** `seriesClock.json` lesen Kern, WebAssembly-Tür und Handy-Tür.
  - **`eventOccurrences.json`:** Zwei Zeilen stimmen jetzt zwischen Ansichten und
    Erinnerungen überein. Neu sind vier Zeilen für UTC-Namen und einen Offset.
    Die Tabelle hat jetzt 82 Zeilen, 20 davon weichen ab. Ein Wächter
    (`AGREEING` in `reminders.rs`) hält die Zonen-Zeilen übereinstimmend.
  ↳ **Die Weltliste im Kern (Zeitzonen-Auswahl, Stufe 3, 2026-09-15):**
  `cal_core::zone_list` benennt die 312 Zonen (Stadt, Gebiet, Region), sucht
  darin und ordnet eine gespeicherte Zone oder die Gerätezone ein. Toni hat
  entschieden (29a bis 32a):
  - sortiert wird nach der Normalzeit ab heute, fest;
  - „+5“ findet nur die volle Stunde;
  - gebaut wird mit tzdata 2025b;
  - der Versatz lautet „UTC−04:00“ mit echtem Minuszeichen.
  Der Generator schreibt jetzt zu jedem Namen seine Art, gelesen aus den
  Abschnitten von tzdatas `backward`. Namen ohne Schrägstrich (`EST5EDT`) kommen
  nie in die Liste.
  Namen und Suche laufen im normalen Kern, auf dem Desktop über WebAssembly. Nur
  die Versätze brauchen chrono-tz (Feature `zones`): auf dem Desktop ein
  Tauri-Befehl, auf dem Handy eine synchrone Tür. CI prüft, dass chrono-tz nicht
  ins WebAssembly-Modul gerät. Die Fixture `timeZoneFilter.json` lesen Kern,
  Handy-Tür und WebAssembly-Tür.
  ↳ **Die Exchange-Zonentabelle aus CLDR (Zeitzonen-Auswahl, Stufe 4,
  2026-09-15):** `cargo xtask windows-zones` erzeugt die Windows-Zonennamen für
  Exchange aus der CLDR-Datei `windowsZones.xml` (release-48-2). Sie liegt mit
  Lizenz und Prüfsumme in `crates/adapter-ews/cldr/`. Die handgeschriebene
  Tabelle ist weg.
  - 311 der 312 Zonen haben einen Windows-Namen, Antarctica/Troll nicht.
  - Scoresbysund, Casey und Vostok stehen in CLDR unter einer Windows-Zone mit
    anderer Uhr. Ein Uhr-Wächter im Generator findet sie, und sie gelten wie
    Troll als nicht speicherbar (22a).
  - Geschrieben werden jetzt 308 gelistete Zonen, bisher waren es 138.
  - Die alte Tabelle hatte drei falsche Zeilen: Chihuahua, Almaty und Beirut
    mit dem erfundenen Namen „Lebanon Standard Time“. 31 Windows-Namen las sie
    gar nicht.
  - Der Sync-Token, den der Host speichert, trägt einen Fingerabdruck der
    Zonen-Übersetzung. Nach einem Update gibt der Adapter deshalb alle
    zwischengespeicherten Exchange-Termine einmal neu aus.
  Toni hat entschieden (38a, 39, 40a): Live-Test vor dem Merge an seinem eigenen
  Exchange-Server, Lizenzhinweis bei den Daten.
  Live-Test Runde 1 an Tonis Exchange 2019 (15.09.2026): Der Server kennt alle
  CLDR-Namen außer São Tomé, ein unbekannter Name lässt das Speichern scheitern,
  ein Update ohne Zone behält die Zone, eine Zone nach Beginn und Ende verschiebt
  die Zeitpunkte, eine Serie ohne Zone kommt als Greenwich mit der Endzone
  `tzone://Microsoft/Utc` zurück, und eine ganztägige Serie mit Zone landet auf
  zwei Tagen. Toni hat daraufhin entschieden:
  - 41a: Der Adapter fragt jeden Server einmal nach seinen Zonennamen und
    schreibt nur diese;
  - 42a: Für ganztägige Serien kommt erst ein zweiter Test;
  - 43b: Die Endzone `tzone://Microsoft/Utc` heißt keine Zone.
  41a und 43b sind gebaut: Der Adapter fragt vor dem ersten Speichern einer
  Serie mit Zone `GetServerTimeZones` und schickt einen unbekannten Namen ohne
  Zone. Er liest die Endzone mit. Weil sein Speicher die Endzone nicht kannte,
  liest er jeden Exchange-Kalender nach dem Update einmal von vorn.
  Live-Test Runde 2 (15.09.2026), Wochentage in Outlook und in Aperio
  abgelesen:
  - Ganztägige Serien ohne Zone und mit UTC speichert Exchange auf
    UTC-Mitternacht, und Outlook zeigt sie am richtigen Tag.
  - Eine Zone bei einer ganztägigen Serie verlängert sie: Mit Los Angeles
    werden es zwei Tage.
  - Eine kaputte Serie lässt sich mit UTC nur reparieren, wenn die Zone vor
    Beginn und Ende kommt. Kommt sie danach, werden es drei Tage.
  - Eine echte Greenwich-Serie behält die Endzone Greenwich (43b bestätigt).
  - Aperio selbst zeigt alle diese Serien einen Tag zu spät. Das ist ein
    Lesefehler in Aperio. Auch der „Dienstag“ aus Runde 1 war in Aperio
    abgelesen.
  Die Analyse danach hat gezeigt:
  - Der Lesefehler steckt in Aperios Kern, nicht nur bei Exchange. Aperio
    wiederholt ganztägige Serien in UTC statt an Kalendertagen. Östlich von
    UTC landet ein genannter Wochentag deshalb einen Tag zu spät. Das betrifft
    lokale Kalender, CalDAV, Google und Exchange, auf Desktop und Handy, und
    war schon auf main.
  - Ändert Aperio einen ganztägigen Exchange-Termin, der schon eine Zone trägt,
    schickt es UTC-Mitternacht ohne Zone. Exchange rundet dann in seiner Zone.
    Das ist abgeleitet, nicht gemessen.
  Toni hat entschieden (15.09.2026):
  - 46a: In PR #75 kommt nur der Schutz dazu: Eine ganztägige Serie schreibt
    nie eine Zone.
  - 47a: Ändert Aperio einen ganztägigen Exchange-Termin mit Zone, gehen Beginn
    und Ende auf Mitternacht in der gespeicherten Zone, und die Zone bleibt
    unberührt.
  - 48a: Der Lesefehler wird ein eigener PR mit einer Kern-Regel: Eine
    ganztägige Serie wiederholt sich an den Kalendertagen des Geräts.
  - 49a: Es gibt eine gezielte dritte Runde des Live-Tests.
  - 51a: Toni legt die Serien S1 bis S3 und die Termine T1 und T2 selbst in
    Outlook im Web an.
  - 52a: Toni macht das Vorkommen von S3 am 26.10. selbst in Outlook zur
    Ausnahme.
  - 53a: Toni meldet eine kurze Liste zurück: die letzte Zeile des Skripts,
    welches Outlook und welcher Aperio-Stand, den Tokio-Termin in Outlook, die
    Termine, die das Skript nennt, und vier Blicke in Aperio.
  Der Schutz aus 46a ist gebaut. Die Regel steht im Kern
  (`written_zone`, bis Dezember 2026 `written_series_zone`), und Exchange,
  Microsoft 365, Google und CalDAV fragen sie. Exchange fragt für eine
  ganztägige Serie auch keine Serverzonen mehr ab. Microsoft 365, Google und CalDAV schrieben ganztägige Tage schon
  vorher ohne Zone.
  ↳ **Kalender melden ihre Serien-Zonen (Zeitzonen-Auswahl, Stufe 6,
  2026-11-21, 97a):** Das Manifest sagt in `recurrence.time_zones`, welche
  Zonen eine Serie haben kann: `"all"`, `"none"` (Handy-Kalender) oder eine
  Liste. Die Exchange-Liste (334 Zonen) schreibt `cargo xtask windows-zones`
  aus der CLDR-Tabelle. Desktop und Handy fragen dieselbe Regel im Kern, die
  die eingebauten Manifeste zuerst liest. Die Editoren lesen es mit den
  Stufen 10 und 11. Seit PR 4 des Zonen-Bogens (2026-12-06, T8) steht die
  Angabe am Kalender selbst, und die Exchange-Liste berechnet der Adapter.
  ↳ **CalDAV und Google räumen nach einem Schnitt bis zum Ende auf der Uhr
  der Serie auf (116a, 2026-11-22):** über `cal_core::series_end_instant`,
  dieselbe Kern-Regel wie Ansichten und Erinnerungen.
  ↳ gebaut (Teil 3 von Stufe 12, 2026-11-23, 140a bis 142a): 107b, das
  Enddatum von Exchange und Microsoft 365 am toten Winkel von 105a (19:00 in
  New York) als ganzen Tag lesen (`until_through`, READ_RULE 7) und als Datum
  schreiben (`written_end_day`), mit dem Ende-Feld nach 108b auf der Uhr der
  Serie. Ein Ende, das nur die Schutzregel zum Schnitt macht, wird vor jedem
  Verschieben und Mitnehmen auf seinem Kalender festgelegt (`carriedEnd`,
  Manifest `recurrence.ends_by_date`).
  ↳ **Die Auswahl „Zeitzone der Serie“ (Stufe 11, Dialoge, 2026-11-22, 130a bis
  132a):** Desktop und Handy haben den Dialog: Suchfeld „Zeitzone suchen“ mit
  dem ersten Fokus, die Zählzeile, die Liste der Gruppen und Städte mit
  Markierungen, „dieser Kalender kann … nicht speichern“. Noch an keinen Knopf
  gebunden; das kommt mit den Editoren (Stufe 12). Die Handy-Teile sind ohne
  Build gebaut und warten auf die gesammelte Prüfung.
  🚩 Vor dem nächsten Handy-Build: die native Bibliothek neu vendoren (neu
  sind die Türen `zoneGroups`, `movedSlots` und `zoneCarry` sowie
  `untilThrough`, `cutBefore` und `SeriesEnd.guarded` an der Wanduhr-Tür),
  sonst scheitern die Zonen-Auswahl und das Ende-Feld beim Öffnen.
  ↳ **Kopien nehmen die Zone mit, Kern (Stufe 13, Teil 3, 2026-11-28, 143a
  bis 146a):** Die Kern-Regel `zone_carry` sagt für jede Kopie, ob sie bleibt,
  wie sie auf die neue Uhr kommt (Regel, Beginn, Ende, Löschungen, Zone, wie
  weit ihre Termine rücken) oder warum sie die Zone nicht bekommt; die
  Gruppen-Mitnahme kennt das Feld Zeitzone, und `zoneOffer` fasst das
  Angebot für beide Oberflächen zusammen.
  ↳ **Kopien nehmen die Zone mit, Dialoge (Stufe 13, Teil 4, 2026-11-28):**
  Nach dem Speichern der ganzen Serie nennt die Mitnahme-Frage die Zeitzone
  zuerst, sagt die Tagesrückung und wie viele Kopien die Zone nicht bekommen,
  nennt jede davon mit Grund und schreibt jede Kopie einmal; eine Serie ohne
  die Zone bekommt Titel, Ort und Beschreibung und eine Zeile im Bericht.
  137a gilt nur noch ohne Antwort des Kerns und für „dieser und alle
  folgenden“. Die Handy-Teile sind ohne Build gebaut. Ungeprüft mit NVDA und
  VoiceOver: die längere Beschreibung der Frage, der Fokus, wenn nur
  „Schließen“ bleibt, und die neuen Zeilen am Handy.
  Offen (gefunden beim Bau, älter als Stufe 13):
  - Die Mitnahme am Handy überspringt Kopien, die jemand anderes
    organisiert, nicht (77a), wie es der Desktop tut.
  - Scheitert am Handy das Lesen der Kalender, gilt jede Kopie als nur
    lesbar.
  - Das Handy bietet die Mitnahme nur aus dem Kalender-Stapel an, nicht aus
    Aufgaben oder Einstellungen.
  - Die Mitnahme ohne Zonenwechsel schreibt Beginn und Ende als Zeitpunkte
    auf eine Kopie mit anderem Beginn, auch wenn nur das Ende geändert wurde.
  - Scheitern mehrere Kopien, zeigt der Dialog nur den letzten Fehler.
  - Microsoft-365-Kopien sind Vorkommen-Zeilen: der Titel landet auf einem
    Vorkommen statt auf der Serie.
  🚩 Toni prüft mit dem Textstapel: Eine Kopie, deren Termine 12 Stunden
  oder mehr von den Terminen der Serie liegen (vorher und nachher), gilt als
  „nicht an den Tagen der Serie“ und bekommt die Zone nicht. Die 12 Stunden
  hat Claude gewählt (DESIGN, Stufe 13, Teil 3).
  🚩 Gefunden in Prüfrunde 2 von Stufe 13, Teil 3 (älter, aus Stufe 9): Bei
  einer Serie mit Intervall (jede zweite Woche), deren Beginn auf einer der
  beiden Uhren kein Vorkommen ist oder in eine andere Woche fällt, verankert
  die Antwort des Kerns die Wochen neu. Beispiel: jeden zweiten Montag 23:30
  UTC ab einem Sonntag, nach Berlin „wie die Regel sagt“: vorher Dienstag 10.
  und 24.11. um 0:30 Berlin, nachher Montag 2., 16. und 30.11. statt 9. und
  23.11. `movedMinutes` beschreibt dann nicht, wohin die Termine rücken; bei
  CalDAV fänden einzeln geänderte Termine ihre neuen Plätze nicht (95a). Die
  Mitnahme lehnt solche Kopien ab (außer der echten Kopie); die Serie selbst
  nimmt die Antwort an. Zu klären im Kern (`series_clock_change`): die
  Wochen-Parität halten (WKST oder Beginn auf das erste Vorkommen) oder die
  Antwort ablehnen.
  ↳ **Zeiten auf der Uhr der Serie (Stufe 12, Teil 1, 2026-11-22, 134a bis
  136a, 139a):** Beide Editoren zeigen und lesen Beginn und Ende einer Serie
  auf ihrer Uhr, mit „Startzeit (New York)“, dem Lesefeld „Auf diesem
  Gerät (Berlin)“, der Lücke am Feld und den Sätzen zur Zone nach der
  Endzeit. „Diesen und alle folgenden“ lädt die Serie beim Öffnen und sagt
  es, wenn das nicht gelingt. Die Handy-Teile sind ohne Build gebaut.
  ↳ **Die Zeitzone wählen, mit der Wochentag-Frage (Stufe 12, Teil 2,
  2026-11-22, 137a, 138a):** Beide Editoren haben den Knopf „Zeitzone der
  Serie“; die Wahl hält den Zeitpunkt (ein neuer Termin seine getippten
  Uhrzeiten), die Wochentag-Frage kommt, wo der Beginn auf der neuen Uhr auf
  einen anderen Tag fällt und die Regel Tage nennt. Wurde der Beginn einer
  gespeicherten Serie zuerst geändert, wartet die Wahl auf ein Speichern.
  Kein Mitnahme-Angebot nach einem Zonenwechsel bis Stufe 13 (seit Teil 4
  gebaut, siehe oben). Die Handy-Teile sind ohne Build gebaut.
  Offen: Eine Exchange-Serie nennt die Plätze einzeln geänderter Vorkommen
  unter ihren Ausnahmen. Nach „wie die Regel sagt“ und einem Kalenderwechsel
  wandert so ein Platz wie eine Löschung mit, und das Vorkommen ist im neuen
  Kalender gelöscht, statt zu seiner üblichen Zeit wiederzukommen (224). Die
  Frage an den Kern müsste nur echte Löschungen nennen (`plan.standing`).
  ↳ Gegenstandslos (3.7b, 2026-12-15): Ein vom Anbieter einzeln geänderter
  Termin kommt im Editor nie als „diesen und alle folgenden“ an. Beide
  Geräte öffnen dann die Serie an seinem Platz (126); eine Erinnerung
  öffnet ihn als „Nur diesen Termin“.
  ↳ **Die Zonenliste als Gruppen im Kern (Stufe 11, Kern, 2026-11-22, 118a bis
  129a):** Ohne Suche zeigt die Liste 62 Gruppen von Zonen mit denselben
  Regeln ab heute statt 313 Städte, jede mit ihrer Uhr zuerst und bis zu drei
  Städten; „+2“ findet Gruppen, ein Stadtname die Stadt. Gewählt speichert
  eine Gruppe die Zone der Serie, sonst die des Geräts, sonst ihre Hauptstadt.
  Die Auswahldialoge folgen nach den Messungen. Bestätigt (123a bis 129a):
  zwei Jahre, die Rangliste der Hauptstädte, drei Formen der Uhr, die
  Zählzeile einer Suche, Gruppen, die ein Kalender nur zum Teil nimmt, die
  Zeilen über der Liste, Versätze aus WebAssembly.
  ↳ **Das Formular-Modell für die Zone einer Serie (Stufe 10, 2026-11-22,
  117a):** Wo die Auswahl steht, auf welcher Uhr die Felder stehen, mit
  welcher Zone eine neue Serie beginnt (die Gerätezone, kanonisch), was eine
  Wahl mit Feldern und Regel tut und welche Zone gespeichert wird, als reine
  Funktionen (`shared/seriesZoneForm.ts`). Noch in keinem Editor.
  ↳ **Die Kern-Regel für den Zonenwechsel (Stufe 9, 2026-11-22, 15a, 20a,
  24a):** Der Kern sagt, ob nach einer neuen Zone gefragt wird, an welchem Tag
  der Beginn auf beiden Uhren liegt, zu welcher die Tage der Regel passen, und
  schreibt beide Antworten („wie sie jetzt fallen“, „wie in der Regel“) samt
  Ausnahmen und Ende, oder lehnt sie mit Grund ab. Vorher geprüft: Für
  gezählte Wochentage und Tage vom Monatsende nennt der Kern dieselben Tage
  wie rrule.js. Noch liest das kein Editor.
  ↳ **„Bis 5. November“ heißt überall bis zum 5. November (Stufe 8, Schritt 6,
  2026-11-22, 101b):** Ansichten, Erinnerungen, Schnitt, Verschieben und der
  Zwischenspeicher lesen ein Serienende über die Kern-Regel. Eine Berliner
  Serie um 00:30 zeigte einen Tag zu viel, eine New Yorker um 20:00 einen zu
  wenig; ein Schnitt am letzten Abend einer New Yorker Serie ließ ihn doppelt
  stehen. Ein Datum ohne Uhrzeit und eine Uhrzeit ohne Zone lesen Ansichten
  und Erinnerungen jetzt gleich, und ein Ende vor dem Beginn klingelt nicht
  mehr. Die Konten laden einmal neu.
  ↳ **Wie ein Serienende liest, steht im Kern (Stufe 8, Schritt 5, 2026-11-22,
  101b, 105a):** `…T235959Z` auf der Uhr einer Zone heißt „bis zu diesem
  Datum“, außer die Sekunde danach ist eine Uhrzeit der Regel (dann schrieb
  es ein Schnitt); ein Datum heißt bis zu diesem Tag, eine Uhrzeit ohne Zone
  gilt auf der Uhr der Serie, ganztägige Serien lesen die Ziffern. Noch
  liest niemand die Regel; Ansichten und Erinnerungen folgen.
  ↳ **Das Ende einer Wiederholung bleibt, wie es war (Stufe 8, Schritt 4,
  2026-11-22, 106a, 110b, 113a):** Wer an der Wiederholung etwas anderes
  ändert, behält das Ende auf die Sekunde; vorher wurde es als Ende seines
  UTC-Tages neu geschrieben, und ein Schnitt holte das Vorkommen zurück, vor
  dem er endete. „Bis Datum“ ließ sich bisher gar nicht wählen (die Auswahl
  sprang auf „nie“ zurück); jetzt steht der Tag des zehnten Termins darin.
  Auf dem Handy ist das Feld eine Datumsauswahl statt eines Textfelds, das
  halbe Daten als Ende schrieb. Aperios Schnitt schreibt nie mehr genau
  `…T235959Z`.
  ↳ **Formularfelder mit Uhr (Stufe 8, Schritt 3, 2026-11-22, 102a):**
  Beginn und Ende stehen als Felder auf der Uhr der Serie oder der des
  Geräts (`shared/clockFields.ts`). Ein Feld, in das niemand tippt, hält
  seinen gespeicherten Zeitpunkt auf die Sekunde, auch über einen Wechsel
  der Uhr hin und zurück; eine getippte Uhrzeit in der Frühjahrs-Lücke ist
  eine Antwort mit den Teilen der Meldung; der Beginn nimmt das Ende um die
  verstrichene Zeit mit. Noch nicht in den Editoren.
  ↳ **Vitest in drei Zonen (Stufe 8, #186, 2026-11-22):** Die CI lässt die
  Suite außer in UTC auch in New York und Auckland laufen, hinter einem
  Wächter, der prüft, dass die Zone greift. Vier Tests, die nur in UTC
  stimmten, sind berichtigt (ganztägige Grenzen, Erledigt-Tag, Tage im
  Editor, ein Fall nur für ein Gerät auf anderer Uhr).
  ↳ **Die Wanduhr-Regel (Stufe 8, Schritt 2, 2026-11-22, 100a, 104a):** Der
  Kern rechnet Datum und Uhrzeit auf der Uhr einer Serie in einen Zeitpunkt
  und zurück (`cal_core::wall_clock`): eine Uhrzeit in der Frühjahrs-Lücke
  hat keinen, in der Doppelstunde gilt die frühere, und ein Serienende ist
  die letzte Sekunde des Tages auf der Uhr. Das WebAssembly-Modul des Desktops trägt dafür die
  Zonendaten (+418 KB); der Desktop startet nicht, wenn Host und Modul
  verschiedene tzdata-Versionen melden.
  ↳ **Regelteile aus dem Tages-Schlüssel (Stufe 8, Schritt 1, 2026-11-22):**
  Wochentag, Tag im Monat, der wievielte Wochentag, letzte Woche und Monat
  einer Regel liest der Kern aus dem Tag des Beginns (`cal_core::day_parts`),
  nicht mehr ein `Date` auf der Uhr des Geräts; beide Editoren teilen sich
  die Regel. WKST bleibt beim Bearbeiten erhalten; vorher ging es verloren,
  sobald man die Wiederholung anfasste.
  ↳ **Android-Datumsdialog las den Tag in UTC (gefunden bei Stufe 8,
  2026-11-22, 103b):** Östlich von UTC stand der Vortag vorgewählt, und wer
  unverändert bestätigte, speicherte ihn; westlich kam jedes gewählte Datum
  einen Tag zu früh zurück, auch beim Springen zu einem Datum. Jetzt bekommt
  der Dialog Mitternacht UTC des Tages und liest den UTC-Tag zurück; eine
  Uhrzeit fährt auf einem Tag ohne Zeitumstellung. iOS war nicht betroffen.
  ↳ **Exchange sagt, was es nicht speichern kann (Zeitzonen-Auswahl, Stufe 7,
  2026-11-21, 98a, 99a):** Eine Zone, die Exchange oder dieser Server nicht
  speichern kann, lehnt das Speichern mit dem Namen der Stadt ab, statt die
  Serie still auf UTC zu legen; eine Änderung, die die Zone nicht schreibt,
  speichert weiter. Ein Wechsel einer Serie mit Zone auf UTC schreibt die
  Windows-Zone `UTC` ausdrücklich, weil ein Update ohne Zone die alte stehen
  lässt.
  ✅ **Ganztägige Serien wiederholen sich an Kalendertagen** (48a, erledigt
  2026-09-20). Welche Uhr eine Serie liest, sagt jetzt der Kern
  (`cal_core::expansion_clock`, Tabelle `seriesClock.json`): eine ganztägige
  Serie liest die Kalendertage des GERÄTS, egal welche Zone sie trägt, eine
  zonierte ihre Zone, alles andere UTC. WELCHE Zone das Gerät hat, reicht der
  Aufrufer herein — der Kern liest keine Uhr. Ansichten und Erinnerungen
  fragen dieselbe Regel (`expandEvent`, `expand_occurrences`), und ihre
  gemeinsame Tabelle `eventOccurrences.json` nennt die Uhr, auf der sie
  gemessen wurde, damit eine ganztägige Zeile auf jedem Rechner dasselbe
  bedeutet. Ausnahmen einer ganztägigen Serie vergleichen den TAG, nicht den
  Zeitpunkt (95), damit ein gestrichener Tag gestrichen bleibt, auch wenn ein
  Anbieter ihn anders schreibt.
  Offen geblieben:
  - Eine Ausnahme, die ein Aperio-Bau VOR 48a in einer Serie über eine
    Zeitumstellung geschrieben hat, nennt einen Zeitpunkt, der lokal auf den
    Vortag fällt. Weder Zeitpunkt- noch Tagesvergleich trifft ihn: der
    gestrichene Tag kommt einmal zurück, und ein erneutes Löschen schreibt ihn
    richtig. Eine Wanderung wurde bewusst nicht gebaut (95).
  - ✅ `plan_repairs` verglich ganztägige Zeilen über den UTC-Tag; in einer
    Zone, deren lokale Mitternacht über die Umstellung den UTC-Tag wechselt
    (etwa London), konnte ein Anker den Nachbartag nennen. Seit 217 liest
    `starts_the_same` den Tag 13:45 in den Zeitpunkt hinein (ohne Gerätezone):
    eigener Tag für jede Zone in (−10:15, +13:45], auch über Zonen hinweg und
    an jeder Umstellung; außerhalb (Niue, Pago Pago, Kiritimati, ohne
    Sommerzeit) stimmen Zeilen und Termine eines Geräts weiter überein.
  **Live-Test Runde 3** (49a), gelaufen am 18.09.2026:
  - eine ganztägige Serie und ein ganztägiger Termin aus Outlook, geändert
    nach der Regel aus 47a und nach der heutigen;
  - ein Termin in der Zone Tokio;
  - eine tägliche ganztägige Serie;
  - eine geänderte Ausnahme.
  Die Anfragen schrieb der ignorierte Test `live_test_requests_round_3` im
  EWS-Adapter aus Aperios eigenem Lese- und Schreibpfad (mit Paket E der
  Aufräumrunde entfernt, siehe Erledigt; in der git-Geschichte). Ein Skript außerhalb
  des Repositorys liest Tonis Outlook-Termine zuerst. Weicht ihre Form ab,
  stoppt es, bevor es schreibt. Toni legt die Termine in Outlook selbst an
  (51a und 52a) und meldet die kurze Liste (53a).
  Ergebnisse (Einzelheiten in DESIGN, Stufe 4, „Gemessen“):
  - Regel 47a lässt Outlook-Termine auf ihrem Tag. Das gilt für die Serie,
    für einen Einzeltermin und für eine Ausnahme.
  - Die heutige Regel macht aus einem ganztägigen Outlook-Termin zwei Tage,
    und Exchange ändert dabei die Zone. Das betrifft auch main.
  - Exchange rundet in der gespeicherten Zone. 47a bleibt deshalb so.
  - Eine tägliche ganztägige Serie beginnt wegen des Startdatums einen Tag
    früher, am Sonntag.
  ✅ **Ausnahmen zeigen ihren eigenen Betreff** (58a, Teil 1, erledigt
  2026-09-21). Aperio baute die Zeile einer geänderten Ausnahme aus dem MASTER
  (`lib.rs`, `let mut override_ev = ev.clone()`) und holte ihre eigene Fassung
  zwar vom Server, behielt davon aber ein einziges Bit (`cancelled`). Jetzt
  trägt `ModifiedOccurrence::own` das Element der Ausnahme, `override_event`
  baut die Zeile daraus — durch dasselbe `to_event` wie jede andere Zeile, also
  mit Ganztags-Anker, Organisator- und Gast-Regeln (67a, 70a) und den
  Zeitstempel-Rückfällen —, und die Abfrage fragt endlich nach Ort, Erinnerung,
  Ganztag und den Zeitstempeln. `ITEM_PARSER` 3 lässt einen alten Stand einmal
  neu einlesen.
  Offen geblieben:
  - Ist die eigene Fassung nicht lesbar (Server antwortet nicht, Element fehlt,
    Antwort gilt einem anderen Platz), erbt die Zeile weiter den Serieninhalt
    und es steht im Log (102). Sichtbar machen erst, wenn Live-Runde 7 zeigt,
    dass der Fall eintritt.
  ✅ **Ein Speichern schreibt nur, was sich vom Server unterscheidet** (58a,
  Teil 2, erledigt 2026-09-21). Ein `UpdateItem` setzte jedes Feld, das die
  Zeile gerade trug — eine um eine halbe Stunde verschobene Ausnahme schrieb
  auch Betreff, Text und Erinnerung zurück, und ein Speichern, das nichts
  änderte, ging trotzdem raus. Jetzt liest der Adapter vor dem Schreiben die
  Fassung des SERVERS (`api::read_before`, nach Id, nie nach Version) und
  schreibt nur die Felder, deren Wert sich von ihr unterscheidet
  (`cal_core::event_diff::changed_fields`). Ändert ein Speichern nichts, was
  der Server speichert, geht gar kein `UpdateItem` raus.
  Absichtlich anders als „so wenig wie möglich":
  - Der Zeitraum ist EINE Tatsache: Start, Ende und Ganztag gehen zusammen
    raus, sobald eines davon sich ändert. Exchange prüft einen Start gegen das
    gespeicherte Ende, und der Ganztags-Rand schreibt beide Grenzen neu.
  - Die Regel wird so verglichen, wie sie auf den Draht geht, nicht nur als
    Text: ihr Startdatum ist das Datum des Serienstarts, und ohne `BYDAY`
    wiederholt sie sich am Wochentag des Starts. Eine Serie, die auf einen
    anderen Tag gezogen wird, schreibt ihre Regel deshalb neu (gefunden in
    der Review von #89 — sonst behält Exchange den alten ersten Tag).
  - Die Gastliste entscheiden weiter die Gast-Regeln (71a, 74a), nicht der
    Vergleich: nur der Aufrufer weiß, ob der Bearbeiter die Liste angefasst
    hat.
  - Die Zone fährt an der REGEL mit, nicht an der Uhrzeit: von wöchentlich auf
    täglich, ohne die Serie zu verschieben, trägt sie trotzdem mit (41a).
  - Eine AUSNAHME wird nie ohne ihre eigene Fassung geschrieben — alle Felder
    zu schreiben wäre genau der gemessene Fehler. Antwortet der Server ohne
    sie, sagt Aperio „Dieser Termin lässt sich nicht einzeln ändern"
    (`occurrence-not-writable`). Scheitert die Anfrage selbst (Netz,
    Anmeldung, Server beschäftigt), bleibt es bei dieser Fehlermeldung, denn
    ein neuer Versuch kann klappen. Bei einem Einzeltermin oder einer Serie
    wird wie früher alles geschrieben und das Log sagt warum (102).
  - Was gebaut wurde entscheidet, ob überhaupt geschickt wird, nicht der
    Vergleich: ein `UpdateItem` mit leerem `<t:Updates>` ist ein Fehler.
  Kosten: eine zusätzliche Abfrage pro Speichern (bei einer Ausnahme die
  zweite, nach der Serie).
  Offen geblieben:
  - Der Vergleich ist ZWEISEITIG, Bearbeitung gegen Server. Er kann ein Feld,
    das der Bearbeiter geändert hat, nicht von einem unterscheiden, das
    Aperio veraltet hält: hat ein anderes Gerät den Titel geändert, nachdem
    Aperio ihn gelesen hat, geht der alte Titel zurück — wie vorher. Aus
    demselben Grund schreibt eine Ausnahme, deren Zeile noch den Serieninhalt
    erbt (Teil 1, die eigene Fassung war beim Lesen nicht lesbar), diesen
    Inhalt weiter zurück, wo er sich unterscheidet. Beides braucht die
    Fassung, die der Bearbeiter geöffnet hat. ✅ Mit 106 geschlossen, solange
    die geöffnete Fassung bewiesen ist; ohne Beweis bleibt es (siehe unten).
  - Auf dem Handy nicht getestet.
  ✅ **Dreiseitig: geschrieben wird, was der Bearbeiter geändert hat** (106,
  erledigt 2026-09-21). Der Host vergleicht vor jedem Speichern die
  Bearbeitung mit der Fassung aus seinem Cache und merkt sich die Felder, die
  der Bearbeiter nicht angefasst hat (`Event::keep_fields`, die Regel steht im
  Kern: `event_diff::kept_fields`). Der Exchange-Adapter schreibt sie nicht,
  auch wenn der Server dort etwas anderes hat — dann ist es die Änderung
  eines anderen Geräts, oder bei einer Ausnahme mit geerbter Zeile ihr eigener
  Inhalt. Die Cache-Fassung zählt nur, wenn sie beweisbar die geöffnete ist:
  - dieselbe Version (ETag) wie die Bearbeitung, und
  - der ganze Kalender wurde neu gelesen, und zwar von einer Aktualisierung,
    die NACH Aperios letztem Schreiben dort BEGONNEN hat, während gerade
    nichts geschrieben wird (`CacheStore::events_proven`). Ein Speichern
    markiert den Cache nur als veraltet; die Zeile bleibt die von VOR dem
    Speichern. Ohne diese Prüfung sähe die Wiederherstellung nach einer
    gescheiterten Serien-Teilung unberührt aus und würde nie geschrieben —
    die folgenden Termine wären still weg (gefunden in der Plan-Prüfung,
    zusammen mit dem Entfernen eines gerade angehängten Meetings).
    Der Nachweis ist ein Zählerstand, kein Zeitstempel (gefunden in der
    Review von #90): Jedes Speichern zählt ihn beim Beginn und beim Ende
    hoch, auch wenn es mit einem Fehler endet — ein Fehler kann trotzdem
    beim Server angekommen sein —, und jede Aktualisierung merkt sich den
    Stand, bei dem sie begonnen hat. Eine Aktualisierung, die vor oder während
    eines Speicherns gelesen hat, beweist darum nichts, egal wer von beiden
    zuletzt fertig wird. Ein Zeitstempel konnte genau das nicht: Eine
    laufende Aktualisierung konnte ihn kurz nach dem Speichern wieder setzen.
    Ohne Beweis gilt nichts als behalten, und es bleibt beim zweiseitigen
    Vergleich aus Teil 2.
  Dazu:
  - Eine Zeile, die den Serieninhalt erbt, hat eine eigene Version
    (`inherited:…`, `ITEM_PARSER` 4), damit sie nie für die eigene Fassung
    der Ausnahme gehalten wird. Sonst ginge ein Zurücksetzen auf den
    Serienwert still verloren.
  - Eine Ausnahme, die Exchange nicht verschiebt und die deshalb neu angelegt
    wird, nimmt Titel, Text, Ort, Erinnerung und Gäste, die nicht angefasst
    wurden, von ihrer eigenen Fassung.
  - Regel und Start gehören zusammen: Setzt ein Speichern einen anderen Start
    auf den Server, geht die Regel neu gebaut mit; ändert der Bearbeiter die
    Regel und der Server hat einen anderen Start, geht der Zeitraum mit. Eine
    behaltene Regel ist dabei die des SERVERS, auf den neuen Start gebaut,
    mit ihrer Zone — so überlebt das „endet nach 5 Terminen" oder die neue
    Zone eines anderen Geräts. Nur wenn Aperio die aktuelle Fassung nicht
    lesen konnte, geht die eigene mit, wie in Teil 2. Eine Serie, die ein anderes Gerät zum
    Einzeltermin gemacht hat, wird nicht wieder zur Serie.
  - Beim Mitnehmen in eine Termingruppe bietet Aperio an, was der Bearbeiter
    gespeichert hat, nicht was eine neu angelegte Ausnahme vom Server
    übernommen hat (Desktop und Handy). Und am Handy bietet „nur dieser
    Termin" nicht mehr an, die ganzen Serien der anderen Kopien zu verschieben:
    Es verglich mit dem Serienkopf statt mit dem Vorkommen (älterer Fehler,
    gefunden in der zweiten Review-Runde von #90).
  - Eine Aktualisierung schreibt nur noch, wenn seit ihrem Beginn nichts
    invalidiert wurde, gefragt unter der Schreibsperre der Datenbank; und ihre
    Sync-Marke nur zusammen mit den Zeilen, zu denen sie gehört.
  - Das Feld wird tolerant gelesen: Ein unbekannter Eintrag fällt weg, und das
    Feld wird geschrieben. Ein Plugin scheitert nie daran.
  Offen geblieben:
  - Wurde der Kalender aktualisiert, während der Editor offen war, gilt die
    neue Fassung nicht als geöffnet; die Änderung eines anderen Geräts kann
    dann wie in Teil 2 verloren gehen. Das schließt erst eine Fassung, die der
    Editor selbst mitschickt.
  - Nach einem Speichern gilt bis zur nächsten Aktualisierung für den ganzen
    Kalender nichts als behalten; nach einem Neustart bis zur ersten. Grob:
    dann wird eher zu viel geschrieben als zu wenig. Und zu diesem „zu viel"
    gehört der Runde-5-Fall: Eine Ausnahme, deren Zeile den Serieninhalt
    erbt, schreibt ohne Beweis Titel, Ort und Erinnerung der Serie über ihre
    eigenen, und eine abgelöste Ausnahme wird mit ihnen angelegt — wie in
    Teil 2, nur seltener.
  - Speichert Aperio anders als über das Bearbeiten (Zusage, Meeting
    anhängen, einen Termin überspringen) und scheitert das nach dem Server,
    zählt nur das erfolgreiche Ende den Stand hoch. Das betrifft nur ein
    Zurücknehmen genau so einer Änderung vor der nächsten Aktualisierung.
  - CalDAV und Graph lesen `keep_fields` noch nicht; Google nur für Beginn,
    Ende, „ganztägig“ und Wiederholung: sind alle vier behalten, bleiben sie
    gemeinsam aus dem PATCH (PR 6, 205). CalDAV folgt mit der Bewahrung (58a
    Teil 3).
  - Auf dem Handy nicht getestet.
  ✅ **Private Erinnerungen gingen beim Speichern verloren** (behoben
  2026-09-21 in #92, gefunden bei der Prüfung von 112/113 und in den zwei
  Reviews von #92). Die Editoren leerten beim Speichern den Schlüssel, unter
  dem sie den Termin geöffnet hatten, sobald der gespeicherte Termin einen
  anderen trug — mit Titel und Start als Kennung und als jüngster Eintrag.
  Das traf:
  - **Exchange**, bei jedem Speichern (neue Id): die Reparatur hielt den
    geleerten Eintrag für denselben Termin und leerte dessen Erinnerungen.
  - **„Nur dieses Vorkommen“** auf Exchange, Graph und lokalen Kalendern
    (das Vorkommen wird herausgetrennt): die Serie verlor ihre privaten
    Erinnerungen, jede andere Woche blieb stumm. Ebenso **„diesen und alle
    folgenden“** für die Wochen vor dem Teilungspunkt.
  - **„Nur dieses Vorkommen“ mit Kalenderwechsel**: ging als Ausnahme, die
    es im anderen Kalender nicht geben kann.
  Jetzt, in `shared/privateReminderWrites.ts` für beide Editoren: Lebt der
  Termin des alten Schlüssels weiter (Heraustrennen, Teilen, Ausnahme), bleibt
  der Schlüssel unangetastet. Hat der Termin ihn verlassen (neue Id oder
  anderer Kalender), wird er OHNE Kennung geleert
  (`EventRemindersRepo::retire`, 115): Die Reparatur fasst ihn nie an, auch
  nicht, wenn ein Zwilling mit gleichem Titel und Start im Kalender steht.
  Das Zusammenfalten unter der neuen Kennung (erste Überarbeitung) hat die
  zweite Review widerlegt: Bei einem Zwilling blieb der Eintrag liegen und
  leerte später den Zwilling. Außerdem:
  - Ein Vorkommen mit Kalenderwechsel wird herausgetrennt, und zwar Kopie
    ZUERST, dann der Platz in der Serie: scheitert das Anlegen, bleibt die
    Serie ganz (beide Editoren, wie das Verschieben).
  - Der Desktop speichert jetzt auch das Entfernen der letzten privaten
    Erinnerung (116); sie klingelte vorher weiter, überall.
  - Das Umziehen in einen anderen Kalender nimmt auch eine selbst geleerte
    Liste mit.
  - ✅ **Löschen erreicht die anderen Geräte** (116, eigener PR):
    `forget_event` löschte die private Zeile nur auf dem löschenden Gerät;
    die anderen behielten sie, signiert, und die Reparatur schob sie auf einen
    Termin mit gleichem Titel und Start. Jetzt leert es sie OHNE Kennung
    (`retire`) und sendet sie, auf beiden Hosts; ohne Zeile wird nichts
    geschrieben. Nicht abgedeckt: ein Termin, den ein anderes Programm löscht
    (Outlook, iPhone-Kalender) — das fängt erst die Reparatur bei
    Zwillingen unten. Und ein Exchange-Termin, den ein anderes Gerät noch
    unter einer älteren Id führt (die Id wechselt mit jeder Änderung,
    auch in Outlook, und jedes Gerät zieht seine Zeile still nach): Geleert
    wird nur der Schlüssel, den das löschende Gerät kennt. Siehe 119.
  - ✅ Das Mitziehen schnitt eine Exchange-Kopie ein Vorkommen zu spät, wenn
    ihr Vorkommen am Schnitttag in Outlook geändert wurde, und eine
    Google-Kopie auf einem gelöschten Vorkommen. `firstOccurrenceFrom` liest
    jetzt die Zeilen der Kopie und schneidet nach dem Platz in der Serie
    (141); beide Mitzieh-Dialoge lesen die Zeilen einmal, vor dem Anker.
  - ✅ **Tail-Regel bei Wechsel und neuer Regel** (PR 3b, 152, 186-191):
    Gelöschte Termine gehen mit der Änderung mit. Nach ihrem Platz in der
    Serie (152), wenn jedes Vorkommen mit dem Beginn wandert (gleiches Muster,
    ein neues Ende zählt nicht; Tage und Uhrzeiten aus dem Beginn; jedes bis
    zur letzten Löschung um denselben Schritt in Tagen, Monaten oder Jahren,
    was eine Monatsregel vom 31. auf den 30. ab dem nächsten kürzeren Monat
    nicht mehr tut):
    ein verschobenes Datum
    nimmt sie mit, aus dem gelöschten dritten Montag wird der gelöschte dritte
    Dienstag, und ein Wechsel zwischen ganztägig und mit Uhrzeit lässt eine
    Ausnahme um 18 Uhr auf ihrem Tag statt auf dem folgenden. Sonst nach ihrem
    Tag, auf der gemeinsamen Uhr beider Serien oder den Tagen des Geräts: bei
    neuer Regel nur, wo sie ihn noch trifft (188), die anderen fallen weg,
    statt dass EWS beim Löschen abbricht; bei einer Regel, die ihre Tage nennt
    (jeden Werktag, jeden 10.), bleiben sie, weil die übrigen Vorkommen nicht
    wandern (189); ein Vorkommen zum selben Zeitpunkt behält seine Löschung.
    Nie auf dem ersten Vorkommen der neuen Serie. Die Regel lebt im Kern (190,
    `cal_core::tail_exceptions`, Fixture `tailExceptions.json`, Türen per
    WebAssembly und UniFFI), die Shell expandiert beide Serien
    (`tailRecurrenceFor`). Gilt für beide Editoren, beide Mitzieh-Dialoge und
    „dieser und alle folgenden“ ohne Kopf, der die Serie ganz neu schreibt; die
    Zone wird ganztägig keine, aus ganztägig mit Uhrzeit die Gerätezone. Ein
    altes Handy-.so ohne die Tür scheitert, bevor etwas geschrieben wird.
    ✓ im Einsatz (Build vom 2026-10-04, von Toni getestet).
  - ✅ **Sichere Ablehnungen als Ablehnung gekennzeichnet** (147). EWS-
    Fehlerantworten, HTTP 400/429 bei Google und Microsoft und CalDAVs eigene
    Prüfungen „nothing was saved“ kamen als `protocol` an; beim Teilen
    blieben dann beide Serien mit Warnung stehen, obwohl sicher nichts
    gekürzt wurde. Jetzt meldet jeder Adapter beim Ändern eines Termins
    (`update_event`) eine Ablehnung als solche: ein HTTP-Status, mit dem der
    Server das Schreiben ganz abgelehnt hat
    (`WriteRefusal::refused_status`: 400, 413, 415, 422, 429, 507), samt dem
    Grund, den Google und Microsoft nennen, und bei EWS die bekannten Prüf-
    und Drosselungsfehler (`REFUSED_WRITE_CODES`, auch als SOAP-Fault mit
    HTTP 500), als `server-refused`; jeder andere EWS-Code bleibt unklar,
    weil eine Besprechung erst gespeichert und dann verschickt wird; die
    Konfliktcodes auch, denn Aperio schreibt mit `AlwaysOverwrite`. CalDAVs
    eigene Prüfungen kommen als neue Marke `unsafe-to-write` („Aperio kann
    diesen Termin nicht sicher ändern“). `server-refused` und
    `unsafe-to-write` reisen als `forbidden` und kommen so auch am Handy an.
    Antwortet der Server auf eine CalDAV-Wiederholung mit einem Fehler,
    bleibt es unklar (`network`, die Antwort steht im Protokoll): der erste
    Versuch kann angekommen sein. Scheitert bei Google oder Microsoft die
    Erneuerung des Tokens (400/401 am Token-Endpunkt), ist es ein
    Anmeldefehler (`auth`), keine Ablehnung des Kalenderservers; am Handy
    kommt er ohne Code an und bleibt dort unklar. Graph: ein DELETE, das nach erfolgreichem `/cancel`
    nichts mehr findet, gilt als erledigt (die Absage verschiebt das
    Ereignis nach „Gelöschte Elemente“, mit neuer Id). Nicht hier: Anlegen
    und Löschen melden solche Ablehnungen weiter als `protocol` (für das
    Teilen zählt nur das Kürzen). Seit PR 7 (270) sind HTTP 429 und
    Exchanges `ErrorServerBusy` keine Ablehnung mehr, sondern ein
    ausgelasteter Anbieter (`provider-busy`, über
    `WriteRefusal::turned_down_by_status` vor jeder Ablehnung geprüft);
    `server-refused` bleibt für 400, 413, 415, 422, 507 und die übrigen
    Prüfcodes von Exchange. Seit Stufe 4-1 des Warteschlangen-Bogens gilt das
    für jedes Schreiben jedes Adapters, auch fürs Anlegen und Löschen, und 403
    zählt dazu.
  - ✅ Die Editoren nutzten `seriesLeftTruncated` nicht: scheiterte beim
    Teilen auch das Zurücksetzen, hörte man nur den ersten Fehler. Das
    Zurücksetzen gibt es nicht mehr (136); scheitert das Zurücknehmen der
    neuen Serie, sagen es beide Editoren (`seriesMaybeShownTwice`, oben).
  Toni hat die Reihenfolge festgelegt (57a):
  1. der Ausnahme-Fehler als kleiner eigener PR;
  2. der Lesefehler im Kern (48a);
  3. der Exchange-Schreiber mit 47a und dem Datumsfehler zusammen;
  4. danach die weiteren Stufen des Entwurfs.
  Die Prüfung des Ausnahme-Fixes hat zwei ältere Fehler gefunden. Toni hat sie
  direkt danach eingereiht, noch vor 48a (61a):
  Wartet auf den Live-Test: Googles Schreibweise von `originalStart` für
  ganztägige Serien ist nicht dokumentiert; iCloud; die Exchange-Grenze.
  Die Prüfung von #83 fand sechs Lücken, alle im selben PR behoben:
  - iCloud erkannte nur die erste Adresse des Kontos als eigene. Jetzt zählt
    jede Adresse aus `calendar-user-address-set`.
  - Scheiterte die Adressabfrage an einem Netz- oder Serverfehler, blieben
    eigene iCloud-Besprechungen dauerhaft „fremd“. Jetzt wird die Abfrage
    wiederholt, und solange sie scheitert, scheitert das Lesen.
  - Sagte der Anbieter „nicht der Organisator“, nannte aber keine Adresse,
    galt der Termin als eigener. Jetzt zählt die Antwort des Anbieters zuerst.
  - Nach einem neuen Exchange-ChangeKey fand der Cache-Vergleich den Termin
    nicht mehr und schrieb die Liste doch. Jetzt findet er ihn.
  - Webex konnte die Gäste einer fremden Besprechung anschreiben. Jetzt lädt
    es dort niemanden ein.
  - Den letzten Gast zu entfernen kam beim Anbieter nicht an. Jetzt wird die
    Liste geleert, und „Teilnehmer benachrichtigen“ bleibt für die Absage
    stehen (74a).
  Gemessen in Live-Runde 5 (D10): Exchange nimmt die Absage an den letzten
  entfernten Gast an und verschickt sie.
  Auf dem Handy wirkt das mit dem nächsten Build. Die `.so` muss frisch
  erzeugt werden; neue FFI-Funktionen gibt es nicht, nur neue Felder im JSON.
  **Live-Test Runde 5**, gelaufen am 19.09.2026 auf dem Desktop (Build
  dd4c4440):
  - D7 bis D10 und H1b wie erwartet. D10: Exchange schickt dem letzten
    entfernten Gast die Absage.
  - D6 und H2: Speichern klappt, aber Aperio zeigt einzeln geänderte
    Exchange-Termine mit dem Titel der Serie, und jedes Speichern schreibt
    Titel, Ort, Text und Erinnerung der Serie zurück. Toni hat das live
    bestätigt. Das ist 58a, als Nächstes nach dem iCloud-Fix (78a).
    ✅ Die ANZEIGE ist behoben (58a Teil 1): die Ausnahme trägt ihren eigenen
    Betreff, Ort, Text und ihre eigene Erinnerung, und damit schreibt ein
    Speichern auch die eigenen Werte zurück.
    ✅ Teil 2: ein Speichern schreibt nur noch die Felder, deren Wert sich
    von der Fassung des Servers unterscheidet. Was ein anderes Gerät
    zwischen Öffnen und Speichern geändert hat, schützt das NICHT (siehe
    oben, „Offen geblieben").
  - E1: Toni speicherte versehentlich das iCloud-Original einer eigenen
    Besprechung; der Gast verschwand, und iCloud sagte ihm ab. E2 fiel damit
    aus.
  Wartet auf den Live-Test mit „Aperio R6 eigene“: Titel ändern, einen Gast
  hinzufügen und entfernen, den letzten entfernen, eine Serie ändern und ein
  Vorkommen löschen.
  - ✅ Eine Serie mit Zone wird in Wanduhr-Zeit ausgeklappt; ihr `UNTIL`
    verschieben die Ansichten in dieselbe Wanduhr (`shiftUntilToWall`), und
    seit PR 5 liest auch der Satz „letzter Termin am …“ genau diese Regel
    (`wallRule`). Vorher fiel ein Abendtermin am Tag der Grenze nur im Satz
    um den Zonen-Versatz heraus. Gefunden bei der Prüfung von #85.
  - ✅ `SEQUENCE` geht wörtlich zurück — **iCloud zählt ihn selbst hoch**
    (Live-Runde 6: 0 vor dem Speichern, 1 danach). Aperio rührt ihn nicht an.
  - ✅ `SCHEDULE-AGENT` ist **gemessen** (Live-Runde 6) und wird gelesen: Eine
    per `.ics` importierte Einladung trägt `SCHEDULE-AGENT=CLIENT` am
    `ORGANIZER` und `NONE` an der eigenen Zeile, und iCloud verschickt dann
    weder die Antwort noch die Absage. Der Termin trägt das als
    `scheduling_silenced` (Cache-Generation 5), und die Sätze sagen dann, dass
    niemand erfährt (98). Ein stilles Speichern bleibt trotzdem unmöglich,
    solange Aperio kein iTIP selbst verschickt.

- **Termin-Wiederholung zieht in den Kern** — weitere erledigte Teile, Stand 2026-10-31:
    ✅ **Eine Ausnahme in Exchange zu ändern scheiterte**, behoben in PR #77.
    Aperio schickte beim Ändern eines einzeln geänderten Termins
    `DeleteItemField calendar:Recurrence`. Exchange lehnt das an einer Ausnahme
    mit `ErrorInvalidPropertyDelete` ab, und die ganze Änderung scheiterte.
    Jetzt bleibt das Löschen bei einer Ausnahme weg. Die zurückgegebene Ausnahme
    behält ihre Override-Id.

    - ✅ **Gelöschte Serie klingelte weiter** (Review von #93; 118, behoben).
      „Dieses und alle folgenden löschen“ ab dem ERSTEN Vorkommen kürzte die
      Serie auf ein Ende eine Sekunde vor ihrem Beginn. Die Ansichten zeigten
      nichts mehr, aber die Weckerberechnung verwirft so eine Regel und nahm
      ersatzweise den Serienbeginn: alle Erinnerungen klingelten weiter,
      überall. Ebenso beim Ändern und beim Mitziehen an Kopien. Jetzt
      entscheidet `planSeriesSplit` einmal, ob vor dem Schnitt etwas zu sehen
      ist (`kind: 'cut'` oder `'whole'`); auch ein Beginn neben dem Muster und
      lauter gelöschte frühere Vorkommen zählen als „nichts davor“. Dazu
      liest es die Zeilen, die der Anbieter für einzelne Vorkommen führt
      (125, `readSeriesRows`): ein in Outlook geändertes Vorkommen steht bei
      Exchange unter den Ausnahmen, ist aber da; ein bei Google gelöschtes ist
      eine abgesagte Zeile ohne Ausnahme. Gezählt wird nach dem Platz in der
      Serie, nicht nach dem verschobenen Beginn. Schlägt das Lesen fehl, wird
      nichts geschrieben. Dann:
      Löschen löscht die Serie (und leert damit ihre privaten Erinnerungen
      überall, #93), Ändern schreibt die ganze Serie an Ort und Stelle
      (dieselbe Id, also bleiben private Erinnerungen, Gruppe, Farbe,
      Besprechung), eine Kopie ohne Kopf wird als Ganzes geändert, und die
      Ansage sagt warum (123). `writeSeriesSplit` nimmt nur noch Pläne mit
      Kopf, per Typ und zur Laufzeit. Mit dabei: Beim Teilen gilt eine im
      Formular geänderte Wiederholungsregel für die neue Serie (121) — ihr
      COUNT zählt wie im Feld ab Beginn der Serie, die neue Serie bekommt den
      Rest —, und ihre Ausnahmen folgen einer neuen Uhrzeit, auch beim
      Mitziehen an Kopien; eine Ausnahme genau auf dem Schnitt (bei Exchange ein
      geändertes Vorkommen) versteckt nicht mehr das erste Vorkommen der neuen
      Serie. Ein Teilen, das sich nicht planen lässt, wird am Desktop
      abgelehnt statt zur ganzen Serie zu werden (wie am Handy); wiederholt
      sich die Serie inzwischen nicht mehr, sagt er das. Vom Anbieter
      gespeicherte Einzeländerungen bleiben (122). „Diesen und alle folgenden“
      auf einer solchen Einzeländerung öffnet der Desktop jetzt wie das Handy
      als Serie an ihrer Stelle (126): Das Wiederholungsfeld zeigte „wiederholt
      sich nicht“, und ihr Titel landete auf der ganzen Serie.

    - ✅ **Eine neue Google-Serie behält ihre gelöschten Termine** (PR 7,
      Entscheidungen 202-213, 263-270): Ob Google eine Löschzeile mit einer
      neuen Serie beachtet, ist ungemessen (137), und Google selbst löscht
      einen Termin, indem es ihn absagt. Der Adapter legt die Serie ohne
      Löschzeile an, unter einer eigenen Kennung (268), mit dem
      Benachrichtigen-Schalter (204, 267: die Einladung kommt mit der Serie).
      Dann listet er Googles Termine im Fenster der Löschungen und sagt jede
      Löschung ab heute einzeln ab (263), per PATCH auf die Kennung, die
      Google listet; ein Termin zählt, wenn er dort beginnt oder höchstens
      eine Stunde daneben (veraltete Zeitzonendaten) und nie über die halbe
      Lücke zu den Nachbarn. Fehlt einer, liest er einmal nach; dann wird
      die Stelle übersprungen und geloggt (207, 266, 269). Die Antwort jeder
      Absage ist der Beweis (208), eine zweite Liste prüft, dass sonst alles
      steht. Eine verlorene Antwort aufs Anlegen wird über die Kennung
      nachgelesen, nie neu angelegt (268). Drosselung wird nach Retry-After
      oder 1-2-4 s ausgewartet, ein aufgebrauchtes Kontingent nicht. Scheitert
      ein Schritt, löscht er die Serie wieder (203), mit Absage, wo die
      Eingeladenen von ihr gehört haben (212). Das Manifest schaltet den
      Warte-Dialog an. Ohne Live-Test (Toni nutzt kein Google): Ein
      nachgebautes Google mit Fehlern je Anfrage und eine Fehlermatrix sichern
      ab, wie Aperio Googles Dokumentation liest.

    - ✅ **Listenwechsel im Editor fädelt Unteraufgaben nicht neu ein**
      (gefunden in PR 7): Wechselte eine Elternaufgabe im Editor in eine
      Liste eines anderen Kontos, bekam sie dort eine neue Kennung; ihre
      Unteraufgaben zogen mit, behielten aber die alte Eltern-Kennung.
      ↳ Gebaut 2026-12-16 (#308, Prüfrunde 1): Beide Editoren hängen jede
      Unteraufgabe unter die neue Kennung ihrer Eltern (`newIds`), Enkel
      eingeschlossen, wie `moveTaskToList`. Test
      `TaskDialog.assignees.test.tsx` („moving to another list“).

    - [ ] **Anlegen mit Folgeschritt, ehrlich abgeschlossen** (in PR 7,
      Toni 2026-10-23): Steht ein Anlegen, aber ein Folgeschritt scheitert,
      bietet kein Editor das Anlegen erneut an. Google-Gruppe ohne
      Mitglieder: Hinweis, der sich nur schließen lässt, Daten laden neu.
      Google-Foto: weiter verschluckt, der Editor sagt „ohne Foto
      gespeichert“. Unteraufgaben-Entwürfe: der Editor bearbeitet danach
      die angelegte Aufgabe, Speichern schreibt ihre Felder und legt die
      übrigen Entwürfe an (Toni, 2026-10-24). Vikunja (Zuständige),
      Todoist (Abschließen) und Exchange
      (Herauslösen, Kontaktfoto ersetzen) laufen über
      `Error::after_landed` denselben Weg; das Foto eines neuen Kontakts
      bleibt bei Graph und Exchange wie bei Google verschluckt. Der volle Wunsch („Editor
      bleibt auf dem Angelegten“ überall) kommt mit O1 des Bogens unten.
      ✅ Die Oberflächen beider Seiten sind gebaut: Aufgaben-Editor,
      Schnell-Anlegen, Einplanen, Verschieben/Kopieren und Kontakt-Editor
      zeigen den Hinweis, der sich nur schließen lässt (Desktop
      `CloseOnlyNotice`, Handy dasselbe); der Editor bearbeitet nach
      gescheiterten Entwürfen die angelegte Aufgabe; „ohne Foto angelegt“ über `has_photo`; ein beim
      Verschieben stehengebliebenes Original wird mit seiner Liste oder
      seinem Kalender benannt (277). Exchange, Graph, Vikunja und Todoist
      sind gebaut (Graphs Aufgaben-Schritt fiel 2026-11 mit To Do weg). Am Handy ohne Testläufer zu prüfen: eine Liste umbenennen, einen Kontakt speichern, ein Konto
      prüfen und die Verfügbarkeit abfragen, während der Anbieter ausgelastet
      ist (VoiceOver sagt den Satz an); eine zum Teil gespeicherte Aufgabe
      schließt den Editor; im Tagesstart behält ein Sammelknopf den Fokus,
      solange nach dem Neu-Lesen eine Zeile seines Stapels bleibt (auch
      wenn der Aufgaben-Reiter offen ist und seine Zeilen zuerst noch einmal
      aus dem Zwischenspeicher kommen), und ein
      Zeilenknopf, dessen Unteraufgabe scheiterte, gibt ihn an die nächste
      Zeile, wenn seine Zeile geht; ein Löschen in der Aufgabenliste, dessen
      Antwort verloren ging, das aber angekommen ist, gibt den Fokus an die
      nächste Zeile, sobald die Aktualisierung die Zeile nimmt (15 s
      Beobachtung; die nächste Aktion beendet sie, Einklappen zählt nicht
      als Löschen; dasselbe für eine Unteraufgabe im Editor; ein
      gescheitertes Abhaken oder Duplizieren spricht die Zeile nicht über
      den Fehlersatz); räumt im
      Tagesstart die letzte Aktion die letzten Zeilen ab und stand nur zum
      Teil, bleibt der Satz mit „Alle Einträge bearbeitet“ und Schließen
      stehen; die Fehlerzeile eines
      gescheiterten Löschens in Liste und Agenda bleibt stehen, wenn danach
      neu geladen wird, und geht, sobald etwas anderes gelingt oder du aus
      dem Editor zurückkommst; Erinnerungen und Suche sagen einen Ladefehler
      an; ein gescheitertes Löschen in den Kontakten lässt die Liste stehen
      (kein „Lädt…“, der Fokus bleibt auf dem Kontakt); Gruppieren, Listen,
      Suche oder ein anderer Reiter beenden die Beobachtung nach einem
      gescheiterten Löschen, im Editor auch jedes Feld und das Tippen einer
      neuen Unteraufgabe; ein unter Verschieben/Kopieren neu angelegter
      Abschnitt steht in der Auswahl und ist gewählt, sein Fehler steht am
      Feld und geht beim nächsten Versuch; scheitert beim Umbenennen eines
      Abschnitts nur die Farbe, sagt VoiceOver den Fehler ganz, nachdem der
      Fokus auf die Zeile zurückging; ein in der Listenbearbeitung einer
      Todoist- oder Vikunja-Liste angelegter, umbenannter oder gelöschter
      Abschnitt zeigt sich sofort und bleibt so, wenn die Aktualisierung
      kommt.
    - ✅ **Wie drosseln iCloud, Todoist und Vikunja?** (PR 7, Entscheidung
      274): CalDAV liest 429 und beim Lesen 503 mit `Retry-After` als
      ausgelasteten Anbieter, Todoist und Vikunja 429. Ob iCloud so
      antwortet oder anders (etwa 403 oder 503 ohne Wartezeit), ob Todoist
      auch innerhalb von `sync_status` drosselt und wie Vikunja es tut, ist
      ungemessen; je eine Live-Runde mit vielen schnellen Anfragen klärt es.
      Ebenso ungemessen: ob Googles Token-Endpunkt mit 429 drosselt und ob
      ein Anmeldecode einen gedrosselten Austausch übersteht.

    - ✅ **Eine neue Exchange-Serie behält ihre gelöschten Termine** (PR 8,
      Entscheidungen 202-213, 223-230, 263-266): Exchange nimmt eine Serie
      ohne ihre Löschungen an (140). Der Adapter legt sie still an, löscht
      jede Löschung ab dem heutigen Tag des Geräts einzeln wieder (263),
      gefunden über ihren Platz und nicht über die geschätzte Nummer; eine
      Stelle, an der Exchanges Regel keinen Termin erzeugt (vor Beginn, nach
      Ende, neben dem Muster), wird übersprungen (207, 266). Danach liest er
      die Serie nach: Ihre Löschungen müssen genau die gemachten sein (208,
      230). Mit Eingeladenen schickt er dann EINE Einladung (225; nur die
      Teilnehmer neu gesetzt) und liest noch einmal nach. 15 s ab dem
      bestätigten Anlegen, 15 s fürs Zurücknehmen (213, 226); „beschäftigt“
      wird ausgewartet. Scheitert ein Schritt, löscht er die Serie wieder
      (203), mit Absage, wo eine Einladung raus sein kann (212, 264):
      `deletions-not-kept`, „nichts geändert“. Gelingt auch das nicht:
      `created-may-stand`, ein Hinweis, der sich nur schließen lässt (210),
      mit dem Satz zu den Eingeladenen (228). Alle Wege, die eine Serie mit
      Löschungen anlegen (Teilen, Übertragen, Verschieben, Kopieren, Strg+D,
      Seitenleiste, Kalenderwechsel im Editor), zeigen solange „Vorgang
      läuft, bitte warten …“ (227, 265), gesteuert vom Manifest
      (`deletions_in_steps`), Desktop und Handy. Auch der bestehende Fall
      „weder gekürzt noch gelöscht“ lässt sich nur noch schließen (210). Ein
      gescheitertes Anlegen liest neu ein (beide Hosts), iOS gibt dem
      Schreiben Hintergrundzeit (229). Ein Anlegen, das Exchange ganz
      ablehnt, heißt jetzt auch bei einfachen Terminen „Server lehnt ab“.
      Live-Runde 11 bestanden (2026-10-18, zwei Läufe): T1 bis T6 wie
      gemeint; die Einladung trägt beide Löschungen als EXDATE, und GMX
      bekam genau eine Einladung und beim Aufräumen eine Absage (225 hält);
      60 Löschungen in 10,7 s. Handy offen.

    - ✅ **Verschieben, Kopieren und Duplizieren geben nur echte Löschungen
      weiter** (PR 8b, Entscheidungen 224, 259-262): Eine ganze Serie, in einen
      anderen Kalender verschoben, kopiert, mit Strg+D dupliziert oder im
      Editor in einen anderen Kalender gespeichert, bekommt genau ihre echten
      Löschungen mit (`newSeriesRecurrence`, dieselbe Regel wie beim Teilen).
      Ein einzeln geänderter Termin, etwa in Outlook, kommt zu seiner üblichen
      Zeit zurück, statt in der neuen Serie gelöscht zu sein. Jede Löschung
      bleibt an ihrem Platz, wie sie geschrieben war, weil sich Beginn und
      Regel nicht ändern; nur wenn der Editor zugleich Beginn, Ganztägig oder
      Regel ändert, gehen sie den Weg von 198. Auch vergangene Löschungen
      (259): Die Grenze „ab heute“ kommt mit PR 8, wo Exchange Löschungen
      einzeln schreibt. Strg+D auf einem Termin einer Serie dupliziert die
      ganze Serie ab ihrem Beginn und sagt das mit dem Titel der Serie an
      (260); die Ansicht liest danach neu ein, und ein Scheitern wird gesagt
      (261). Kopieren und Duplizieren behalten die Zone der Quelle (262).
      Exchange löscht sie seit PR 8 ab heute einzeln wieder, Google sagt sie
      seit PR 7 ab heute einzeln ab, Microsoft 365 löscht sie seit PR 9 ab
      heute einzeln. Aus einem Google-Kalender kennt Aperio gelöschte
      Termine etwa drei Monate zurück und ein Jahr voraus (150); für das
      Verschieben, Kopieren und Duplizieren liest es die Serie seit PR 10a
      ganz bei Google. Das Handy hat keinen
      Testläufer; ein Paritätstest am Desktop rechnet sein Modul mit — ↻ im
      Test.
    - ✅ Die neue Serie bekam nur die Ausnahmen des Masters. Bei Google ist ein
      gelöschtes Vorkommen aber eine abgesagte Zeile ohne Ausnahme, bei CalDAV
      ein abgesagtes RECURRENCE-ID: beim Teilen kam es in der neuen Serie
      zurück, mit Einladung. Und Exchange mischt gelöschte und geänderte
      Vorkommen in den Ausnahmen: ein anderer Kalender schrieb alle, dann
      fehlte ein geändertes Vorkommen in beiden Hälften. Jetzt bekommt die
      neue Serie genau die Plätze, für die der Kalender nichts zeigt
      (`deletedSlots`): eine Ausnahme ohne lebende Zeile, jede abgesagte
      Zeile; ein geändertes Vorkommen ist keine Löschung. Plätze gleichen wie
      in den Ansichten (`sameSlot`: genau bei Uhrzeit, nach Tag bei
      ganztägig). Offen beim Teilen (Verschieben und Kopieren lesen die
      Serie seit PR 10a ganz): Google kennt die Zeilen nur so weit, wie der
      Zwischenspeicher reicht (etwa ein Jahr voraus); weiter vorn gelöschte
      Vorkommen kommen zurück (150: benennen, später gezielt bei Google
      nachlesen, eigener PR). EWS löscht sie seit PR 8 nach dem Anlegen einzeln
      wieder, ab heute (202, 263); Google sagt sie seit PR 7 nach dem Anlegen
      einzeln ab, ab heute (202, 263, 267). Aperios eigene Absagen weiter als
      das Fenster voraus sieht es nach einem neuen Einlesen nicht mehr, ein
      späteres Teilen der Serie zeigt sie wieder (150). CalDAV schreibt sie
      seit PR 5 als Datum.
    - ✅ **Die Regel wandert mit dem Datum** (PR 3c, 189, 192-197): Verschiebt
      „dieser und alle folgenden“ das Datum, wandert eine Regel, die ihre Tage
      nennt, wie beim Ziehen einer ganzen Serie (jeden Montag → jeden Dienstag,
      jeden 10. → jeden 11.), und ihre Löschungen nach ihrem Platz; eine Regel,
      die ihre Tage aus dem Beginn nimmt, nimmt sie aus dem neuen. UNTIL rückt so,
      dass die neue Serie auf dem Vorkommen am Platz des alten letzten endet, auch
      bei neuer Uhrzeit, bei einer Monatsregel auf neuem Monatstag und beim Wechsel
      von ganztägig zu Uhrzeit (`keepingLength`); früher bewegte `ruleFromCut`
      UNTIL nicht, und das letzte Vorkommen fiel weg.
      Nur ein in dieser Bearbeitung geändertes Datum verschiebt die Tage (192).
      Eine Regel, die nicht um ganze Tage wandern kann, wird abgelehnt, bevor
      etwas geschrieben wird (193). Das Feld zeigt die verschobene Regel sofort
      (197). Eine selbst eingestellte Regel, die genau die verschobene ist, auch
      anders geschrieben, trägt die Löschungen wie das Verschieben (196). Kern:
      `series_shift::begin_series_anew` (Fragefeld `begins_anew`) und
      `tail_exceptions` erkennt die verschobene Regel selbst; Shell
      `movedTailRule`; beide Editoren, beide Mitzieh-Dialoge.

    - ✅ **Abgesagte und verschobene Einzeltermine klingeln richtig** (PR 7a,
      209, 214): Die Erinnerungen klappten jede Serie für sich aus und wandten
      ihre Einzeländerungen nicht an. Ein abgesagtes Vorkommen klingelte
      weiter (bei Google ist jede Löschung so eine Zeile; mit PR 7 hätte das
      jeden gelöschten Termin eines neuen Serienteils getroffen), ein
      verschobenes zweimal: am alten Platz und zur neuen Zeit, bei CalDAV und
      Google (Exchange trug den alten Platz schon in den Ausnahmen der Serie).
      Jetzt nimmt jede Zeile `{Serie}::rid::{Platz}` ihren
      Platz aus der Serie (`override_slots`), wie die Ansichten
      (`expandAll`): genau bei Uhrzeit, nach dem Tag bei ganztägig; ein
      Platz, der sich nicht lesen lässt, bleibt. Fünf Vertragszeilen in
      `eventOccurrences.json` sind jetzt einig; die ganze abgesagte Serie
      bleibt still (gewollt). Desktop und Handy gleich (host-core). Dazu 215:
      Exchange nannte den Platz einer ganztägigen Einzeländerung als
      Mitternacht in der Zone des Postfachs; lag das Gerät mehr als zwölf
      Stunden davon, lasen Ansichten (schon vorher) und nun auch Erinnerungen
      den Nachbartag. Der Adapter verankert den Platz jetzt wie die Ausnahme
      der Serie (`override_slot`, lokale Mitternacht des Tages), Schreiben
      findet beide Schreibweisen (`names_override`), Cache-Generation 7 lädt
      einmal neu. Die Folgen (216): Weil diese Plätze von der Zone des Geräts
      abhängen, liest Exchange nach einem Zonenwechsel alles einmal neu (das
      Token nennt die Zone); eine Farbe oder ein Meeting an einer
      Einzeländerung wandert bei einer neuen Kennung zu ihr, nie auf die ganze
      Serie (`plan_repairs`, hilft auch CalDAV und Google); ohne eigenen Ton
      klingelt eine Einzeländerung mit dem der Serie. Und 217: Exchange liest
      die Zeitpunkte einer ganztägigen Serie 13:45 in den Tag hinein in der
      Zone, die Exchange nennt (Startzone wie die Zone der Serie, UTC für eine
      ohne Zone, `all_day_zone`), statt 12 Stunden in UTC, was eine
      Mitternacht östlich von UTC+12 (Neuseelands Sommer) als den Vortag las;
      das fängt auch ein Etikett ab, das Exchange nach Aperios eigenem
      Schreiben auf UTC umstellt, während die Zeitpunkte Mitternacht der alten
      Zone bleiben (Live-Runde 3), für jede alte Zone in (−10:15, +13:45]
      (Niue, Pago Pago, Kiritimati liegen außerhalb). Ohne lesbare Zone wird
      in UTC gelesen, mit demselben Fenster. Fällt die Mitternacht des Geräts
      an einer Umstellung aus, gilt die erste Stunde danach, wie in den
      Ansichten. Offen: einen eigenen Ton für einen einzelnen Termin speichert
      nur das Handy, unter der Kennung des Termins (`sound.item.{id}`); eine
      neu geprägte Kennung (Exchange bei jeder ChangeKey-Änderung, seit 215/216
      ein ganztägiger Platz in anderer Zone) verliert ihn, die Reparatur kennt
      Töne nicht, und der Desktop speichert Töne nur je Serie. Die Kopie einer Ausnahme, mit der ein Bearbeiten vergleicht, wird
      in der Zone ihrer Serie gelesen wie ihre Zeile. Einen Tag einer
      ganztägigen Serie zu löschen vergleicht den Platz des Servers so
      gelesen; vorher scheiterte das über sechs Stunden Abstand zum Postfach,
      und mit der UTC-Lesart hätte es in Neuseelands Sommer den Folgetag
      gelöscht. Ohne Zone werden die rohen Zeitpunkte verglichen und im
      Zweifel abgebrochen. `plan_repairs` liest den Tag eines ganztägigen
      Termins 13:45 in den Zeitpunkt hinein und findet so eine Zeile auch aus
      einer anderen Zone (siehe oben).
    - ✅ **Google liest jede Schreibweise einer Löschung** (PR 6, 205): Andere
      Apps schreiben gelöschte Vorkommen als `EXDATE`-Zeilen in eine
      Google-Serie, meist als Wanduhr in der Zone (`EXDATE;TZID=…`), wie auch
      Googles eigener Export. Aperio las nur UTC und Datum, zeigte die anderen
      Vorkommen wieder, und jedes Speichern der Serie, auch ein neuer Titel,
      schrieb die Zeilen ohne sie neu: dann waren sie überall wieder da. Jetzt
      liest der Adapter Wanduhr mit und ohne Zone, UTC, Datum (ganztägig als
      lokale Mitternacht, wie ein Datums-Beginn), mehrere Werte je Zeile, jede
      Reihenfolge und Schreibweise der Namen und eine Regel mit Parametern;
      eine Wanduhr an einer Zeitumstellung landet dort, wo die Ansichten das
      Vorkommen hinsetzen. Was er nicht liest (`RDATE`, `EXRULE`, eine
      unbekannte Zone), nennt das Log einmal je Lauf. Er schreibt Löschungen
      wie Googles Export (Wanduhr mit `TZID`, ganztägig `VALUE=DATE`, sonst
      UTC). Fasst eine Änderung Beginn, Ende, „ganztägig“ und Wiederholung
      nicht an (`keep_fields`), bleiben alle vier aus dem PATCH, gemeinsam:
      Googles Zeilen hängen am Beginn, und ein behaltener Beginn kann die
      neuere Änderung eines anderen Geräts sein (106). Eine unbekannte Zone
      (per `TZID` oder als Zone der Serie) kostet nur eine Wanduhr; UTC und
      Datum braucht sie nicht. UTC-Mitternacht ist bei ganztägig ihr Datum
      (so schrieb Aperio Datums-Löschungen bisher). Bekannt: Aperios
      Zeitzonendaten (2025b, neuestes chrono-tz) kennen die neueren Regeln für
      Marokko/Westsahara (ab 20.9.2026), British Columbia/Alberta/Inuvik (ab
      1.11.2026) und Chișinău nicht; dort kann eine geschriebene Löschung mit
      Uhrzeit, die nicht als Wanduhr in der Zone der Serie gelesen wurde
      (etwa die UTC-Löschung einer anderen App oder eine Wanduhr in einer
      anderen Zone), eine Stunde neben Googles Vorkommen liegen, ebenso eine
      Wanduhr in einer Lücke, die nur 2025b kennt (02:30 geht als 03:30
      zurück); eine in der Zone der Serie gelesene Wanduhr außerhalb einer
      Lücke behält ihre Ziffern (eigene Aufgabe: Zeitzonendaten aktuell
      halten). Offen: das
      `UNTIL` einer ganztägigen Serie schreibt Google noch als Zeitpunkt (bei
      CalDAV seit PR 5 ein Datum); ungemessen.
    - ✅ **Ganztägige Serien: Löschungen und Ende als Datum** (PR 5, 200, 201):
      CalDAV schreibt die Ausnahmen einer ganztägigen Serie als
      `EXDATE;VALUE=DATE` (der Tag der nächsten lokalen Mitternacht, wie 95
      Tage liest) und ein UTC-Ende als Datum seiner Ziffern, beim Anlegen und
      Bearbeiten (`apply_common`, `all_day_date`, `all_day_rule`); vorher
      schlossen die UTC-Zeitpunkte bei iPhone und anderen Programmen nichts aus.
      Bestehende Serien heilen beim nächsten Speichern. Und überall liest eine
      Serie von Tagen ihr UNTIL nach seinen Ziffern auf der Tagesuhr, ein Datum
      als ganzen Tag (201): „bis 31.12.“ aus dem Feld (`…T235959Z`) zeigte in
      Berlin auch den 1.1., die Erinnerungen ebenso; ein Datums- oder
      schwebendes UNTIL wies die rrule-Kiste ab, und die Erinnerungen blieben
      beim ersten Termin. Ansichten (`untilOnClock`, auch `occurrenceCount`)
      und Erinnerungen (`until_on_day_clock`) lesen gleich, auch wenn eine
      Zeitumstellung die Grenze überspringt; vier Vertragszeilen in
      `eventOccurrences.json` sind jetzt einig. Mit ihnen der Satz „letzter
      Termin am …“ (`lastOccurrenceDayKey` liest die Regel der Ansichten) und
      das Ziehen der ganzen Serie (`movedSeriesUntil` verschiebt die Ziffern um
      ihre Tage; als Zeitpunkt verschoben, gewann sie über eine Zeitumstellung
      einen Tag).
    - ✅ **Ganze Serie, Wechsel ganztägig/Uhrzeit (191), und ihr Datum (195):**
      Der Editor liest eine Bearbeitung der ganzen Serie, deren Beginn wandert
      oder die zwischen ganztägig und Uhrzeit wechselt, wie „dieser und alle
      folgenden“ ab ihrem eigenen Beginn (198): Regel wandert mit, gelöschte
      Termine nach Platz oder Tag (die Ausnahme um 18 Uhr bleibt auf ihrem Tag),
      das Ende hält die Länge, die Zone folgt der Art (ganztägig keine, aus
      ganztägig die Gerätezone). Das Feld zeigt die verschobene Regel sofort
      (199). Eine Serie, die neben ihrer Regel beginnt, behält ihren Beginn und
      zählt ihre Plätze ab dem ersten Vorkommen (`old_start`); ihr gelöschtes
      erstes Vorkommen bleibt gelöscht. Unberührt bleibt die Wiederholung
      byte-genau. Feld und Speichern lesen denselben geschriebenen Beginn
      (`ruleFrame`). Die Mitzieh-Dialoge schreiben Kopien, die Serien sind,
      ebenso. Das Ziehen bleibt Ziehen. Beide Editoren.

    - ✅ `readSeriesRows` las über einen Datumsbereich bis einen Monat nach dem
      Schnitt und stieß bei langen Google-Serien ein volles Nachladen an. Jetzt
      liest es nach der Serie (135): jede Zeile `{Serie}::rid::…` aus dem
      Zwischenspeicher, gleich welches Datum, abgesagte mit, ohne Nachladen
      und ohne Reparaturen (Desktop `get_series_rows`, Handy `get_events_json`
      mit `series_id`, beide über `host_core::cache::series_rows`). Der Host
      meldet dazu, wie weit sein Zwischenspeicher reicht (139): ganz (Exchange,
      CalDAV, lokal), ein Fenster (Google, etwa ein Jahr voraus) oder
      unbekannt (nach einem Schreiben bis zum nächsten Abgleich). Das Fenster
      bürgt für Zeilen nach ihrer JETZIGEN Zeit: eine abgesagte Zeile steht an
      ihrem Platz, fehlt also nur, wenn der Platz draußen liegt; ein aus dem
      Fenster verschobenes Vorkommen fehlt, wo immer sein Platz liegt. Die
      Nachfrage vor dem Teilen kommt mit der gemeinsamen Regel für die
      Ausnahmen der neuen Serie, erst dann zählen die Zeilen dafür, und sie
      muss das berücksichtigen. Ein älteres Handy-.so ignoriert das Feld und
      liest wie bisher; dann gilt die Reichweite als unbekannt. Handy: braucht
      ein frisch erzeugtes `.so`, ohne Testläufer.
    - ✅ **Teilen kürzte zuerst** (136, 144). Scheiterte danach das Anlegen,
      stellte das Wiederherstellen nur die Regel zurück: die geänderten und
      gelöschten Vorkommen, die das Kürzen beim Anbieter verworfen hatte
      (Google löscht sie, CalDAV schreibt sie nicht mehr), waren still weg.
      Jetzt legt `writeSeriesSplit` erst die neue Serie an und kürzt dann; die
      Editoren und beide Mitzieh-Dialoge folgen. Scheitert das Kürzen sicher
      (`writeNeverLanded`: Ablehnungs-Token oder Code `conflict`, `forbidden`,
      `invalid_input`, `not_found`, `auth`, `unsupported`), wird die neue Serie
      mit derselben Benachrichtigung wieder gelöscht. Sonst (Netz, Protokoll,
      ohne Code) bleiben beide stehen (144), und das Teilen gilt als
      geschrieben (145, `headCut: 'unsure'`): Die neue Serie bekommt private
      Erinnerungen, Farbe und Gruppe, die Ansage sagt, ab welchem Tag die Serie
      möglicherweise doppelt steht, und nichts bietet an, sie noch einmal zu
      schreiben (der Mitzieh-Dialog bleibt mit dem Hinweis offen, ohne „erneut
      versuchen“). Scheitert nach einer Ablehnung auch das Löschen der neuen
      Serie, ist es ein Fehler mit demselben Hinweis (`seriesMaybeShownTwice`);
      der Editor bittet, vor dem erneuten Speichern zu prüfen. Beim unklaren
      Kürzen bleibt der Editor mit dem Hinweis offen, fokussiert, nur mit
      „Schließen“; erst danach geht es zum Mitziehen oder zu (146). Ein Anlegen
      behält den Nachweis aus 106 (`invalidate_after_create`), sonst schrieb das
      Kürzen danach auf Exchange alle Felder zurück. CalDAV liest die Antwort
      einer Wiederholung als das, was sie ist: 412 nach dem erneuten Senden
      eines bewachten PUT ist „unklar“; 404 nach dem erneuten DELETE ist
      „weg oder nie hier“, die Suche über die Kalender geht weiter und zählt
      es nur als gelöscht, wenn kein anderer Kalender den Termin hat
      (`DeleteWalk`). Nach einem gescheiterten Verbindungsaufbau gilt nichts
      davon: da ging nichts hinaus. Am Android-Handy kommen seit PR 7 alle
      Fehler mit dem Code des Desktops an (B9), am iPhone nur der Text (siehe
      „iPhone: Expo verliert den Fehlercode“); eine Ablehnung (`server-refused`,
      `unsafe-to-write`) wurde bis Stufe 2-3d an der Marke erkannt, seitdem
      liest der Kern auf beiden das Objekt des Fehlers, seine Art auch am
      iPhone.

    ✅ **A: Das Handy ändert eine Exchange-Ausnahme nicht direkt**, behoben in
    PR #78. Für „nur dieses Vorkommen“ öffnete es den Serienkopf. Dann löschte es
    die Ausnahme und legte einen neuen Einzeltermin an, oder das Speichern
    scheiterte. Jetzt öffnet es die Ausnahme selbst und ändert sie direkt, wie der
    Desktop (`isProviderOverride` in `shared/recurrence.ts`). Zu- und Absagen gehen
    wie auf dem Desktop an die Serie. Bei CalDAV und Google braucht das PR #80.
    Wirkt mit dem nächsten Handy-Build.

    ✅ **B: Verschieben „nur dieses Vorkommen“ hinterlässt ein Duplikat**, behoben
    in PR #79. Auf dem Desktop legte Verschieben oder Ziehen einer geänderten
    Ausnahme einen neuen Einzeltermin an und nahm den Platz aus der Serie heraus;
    die Ausnahme selbst änderte es nie (`moveActions.ts`). Die Suche nach dem
    Vorkommen in Exchange verglich dabei `Start` statt `OriginalStart`, sodass
    eine um mehr als sechs Stunden verschobene Ausnahme doppelt stehen blieb.
    Jetzt verschiebt Ziehen „nur dieses Vorkommen“ die Ausnahme selbst, wie der
    Dialog sie speichert, und die Exchange-Suche vergleicht `OriginalStart`. Das
    gilt auch für das Löschen einer weit verschobenen Ausnahme und für den Umzug
    in einen anderen Kalender, auf Desktop und Handy. Bei CalDAV und Google
    braucht das Ziehen PR #80; bei Exchange löst #80 eine Ausnahme, die nicht
    über ein Nachbar-Vorkommen darf, aus der Serie (64a).
    ✅ **Eine geänderte Ausnahme traf bei CalDAV und Google die ganze Serie**
    (Prüfung von #78; 62b, 63a), behoben in PR #80. Die Override-Id
    `{Serie}::rid::{Platz}` konnte nur Exchange adressieren. Bei CalDAV/iCloud
    überschrieb „nur dieses Vorkommen“ speichern die ganze Serie mit einem
    einzelnen Termin, und ein Kalenderwechsel löschte die Serie. Bei Google
    scheiterte das Speichern, und ein Kalenderwechsel ließ ein Duplikat zurück.
    Der Desktop hatte das seit 4179edfe. Jetzt:
    - CalDAV schreibt nur den Block der Ausnahme und legt den Rest der Ressource
      byte-genau zurück. Ein einzelnes Vorkommen löschen behält die übrigen
      Ausnahmen und ihre Zeitzonen und nimmt die Ausnahme im Platz mit.
    - Google sucht die Instanz über ihren Platz (`originalStart`). Dadurch findet
      das Löschen auch eine weit verschobene Ausnahme, und es trifft in einer
      täglichen Serie nie mehr das Nachbar-Vorkommen.
    - Löschen über eine Override-Id nimmt bei allen dreien nur dieses Vorkommen
      heraus.
    - Exchange löst eine Ausnahme, die es nicht über ein Nachbar-Vorkommen
      schieben will, selbst aus der Serie (64a).

    **Live-Test Runde 4** (65, 66b), gelaufen am 19.09.2026 auf dem Desktop mit
    iCloud und Exchange. Das Handy war nicht dabei, Toni hat Aperio dort noch nie
    benutzt (69).
    - ✅ Der Build startete nicht: Die CSP des Produktionsbuilds verbot das
      WebAssembly der Kernregeln. Behoben in PR #81.
    - D3: Das Folge-Vorkommen einer ganztägigen iCloud-Serie stand am 26. statt
      am 27.10. Das ist der Lesefehler aus 48a.
    - ✅ D6, D7 und H2: Ändern eines Outlook-Termins scheiterte mit
      `ErrorInvalidRecipients`. Aperio las den Organisator als Gast und wollte
      ihn benachrichtigen. Behoben in PR #83.
    - ✅ D8: Das gelöste Vorkommen öffnet Outlook als „Besprechung“. Vermutlich,
      weil es den Organisator als Gast mitnahm. PR #83 nimmt ihn heraus.
    - D9: Toni hat den Einzeltermin in Outlook gelöscht, und Aperio hat ihn
      richtig entfernt.
    - ✅ H1: „Anwenden auf“ stand da, aber nicht in der Tab-Reihenfolge. Behoben
      in PR #82 (68): Der Titel nennt den Umfang, und ein schreibgeschütztes Feld
      liegt in der Tab-Reihenfolge, auch für die ganze Serie.

    ✅ **Der Organisator galt als Gast** (67a, 70a bis 72a), behoben in PR #83.
    Die Regel steht einmal im Kern (`cal_core::attendee`, DESIGN §7.3):
    - Beim Lesen nimmt jeder Adapter die Zeile des Organisators aus den Gästen.
    - Benachrichtigen darf nur, wer den Termin organisiert. Das sagt ein
      ausdrückliches Merkmal des Anbieters, sonst gilt der Termin als fremd
      organisiert.
    - Beide Hosts schreiben die Gästeliste nur, wenn sie sich gegenüber dem
      Cache geändert hat (Exchange, Google, Microsoft 365).
    - Abgeleitete Termine tragen den Organisator ihrer Quelle mit.
    - `CACHE_GENERATION` 2: Der erste Start liest jedes externe Konto einmal neu
      ein, Exchange vollständig.
    ✅ **Ein iCloud-Termin verliert seine Gäste** (E1), behoben in PR #84.
    Aperio baute den VEVENT neu und schrieb `ORGANIZER` und `ATTENDEE` nur beim
    Benachrichtigen; ohne `ORGANIZER` sagt ein RFC-6638-Server die Besprechung
    allen ab. Zudem erkannte Aperio Toni nicht als Organisator, weil iCloud ihn
    per Principal-Pfad nennt (Messung M1), also fehlte der Schalter. Jetzt:
    - Aperio erkennt das Konto an allen Einträgen seiner
      `calendar-user-address-set` und am `EMAIL` einer Zeile.
    - Jedes Speichern liest zuerst die Kopie des Servers und trägt die Zeilen
      der Besprechung wörtlich weiter; nur eine geänderte Gästeliste ändert
      Zeilen. Eine Serie behält ihre Ausnahmen Byte für Byte, „nur diesen
      Termin löschen“ fügt eine einzige `EXDATE`-Zeile ein, und ein Speichern
      ohne Änderung schickt nichts.
    - Bei iCloud und Microsoft 365 zeigen Editor und Löschdialoge statt einer
      Wahl den Satz, wer die Teilnehmer informiert (76a, 80a, 82b), auf Desktop
      und Handy, auch nach der Entfernen-Taste in Woche, Tag, Monat und Agenda
      (ein gemeinsamer `DeleteEventConfirm`). Die Löschdialoge fragen
      „organisiert das Konto?“ jetzt über `organized_elsewhere` statt über einen
      Adressvergleich. Der Satz beim ersten Gast kommt zusammen mit „X
      hinzugefügt“ in einer Ansage.
    - `CACHE_GENERATION` 3.
    ✅ **Fremde Einladungen sind schreibgeschützt** (77a, 83b, 84a), gestapelt
    auf #84 und zusammen mit #83 zu mergen. Kalender auf einem Server mit
    Terminplanung tragen `invitations_reply_only`; beide Editoren zeigen so
    eine Besprechung schreibgeschützt (Antwort, eigene Erinnerungen, Klang,
    Farbe, Beitreten, Verfügbarkeit, Löschen bleiben), CalDAV schreibt in so
    einem Termin nur die VALARMs und lässt jede andere Zeile Byte für Byte
    stehen, der Löschdialog sagt „Der Organisator bekommt eine Absage“, die
    Wiederholung steht als Satz da (Kern-Regel mit Prüf-Datei, EN/DE), und
    jede Ablehnung des Servers wird in beiden Oberflächen zu einem Satz.
    `CACHE_GENERATION` 4. Offen bleibt „nur diesen Termin“ einer iCloud-Serie
    als echte Ausnahme (79b, PR 3).

    ✅ **Enddatum einer Exchange-Serie** (gefunden bei der Planung von PR 8a,
    2026-10-10): Exchange hängt an das Startdatum einer Serie eine Zone an.
    Gemessen ist zweimal `2026-10-19Z`, beide Male bei einer ganztägigen Serie:
    einer, die Aperio ohne Zone angelegt hat (Runde 2), und einer aus Outlook,
    deren Startzone Aperios Änderung auf Greenwich gesetzt hatte (Runde 3).
    Beide liegen bei Versatz 0; `Z` sagt dort nicht, ob es die UTC-Rechnung
    der Anfrage oder die Zone der Serie meint. Der Live-Test 8a (2026-10-10)
    hat für eine Serie in W. Europe ohne `TimeZoneContext` gemessen: Start- und
    Enddatum kommen mit Versatz zurück, `2026-11-04+01:00`. `Z` kommt also
    nicht bei jeder Serie; der Fehler traf Serien mit `Z` und mit einem Versatz
    westlich von UTC. Der Leser schnitt nur `T` und `+` ab. Bei `Z` und bei einem Versatz
    westlich von UTC wurde daraus eine Regel wie `UNTIL=20261105ZT235959Z`, die
    beide Ausroller ablehnten: Die Serie erschien nur am Beginn ihres Masters,
    dem ersten Termin der Regel, auch wenn dieses Vorkommen geändert oder
    gelöscht war, und nur dafür kam eine Erinnerung. Geänderte
    Vorkommen sind eigene Zeilen und erschienen weiter. Auch Aperios eigene
    Suche nach der Nummer eines Vorkommens (`nominal_occurrence_index`) las
    diese Regel; ein einzelnes Vorkommen einer solchen Serie auszulassen, wie
    es das Mitziehen einer Gruppe tut, scheiterte mit „could not compute the
    InstanceIndex“. Jetzt behält der Leser
    nur das Datum, beim Lesen und beim Ausgeben aus dem Zwischenspeicher
    (`range_date`). READ_RULE 3 gibt beim nächsten Abgleich alle gespeicherten
    Termine neu aus. Handy: `.so` und XCFramework frisch bauen.

    ✅ **Update-Regel für ganztägige Exchange-Termine** (47a) und
    **Datumsfehler** (Startdatum, Wochentag, Monatstag und Monat aus dem
    UTC-Datum): gebaut in PR 8a (2026-10-10, Entscheidungen 231-239). Eine
    Serie beginnt an ihrem ersten Tag auf der Uhr, auf der Exchange sie
    wiederholt; ein ganztägiger Tag geht beim Ändern auf Mitternacht in der
    gespeicherten Zone jeder Grenze; eigene Zonen-Definitionen werden gelesen;
    eine unlesbare Zone lehnt den Tag mit eigenem Satz ab (237). Live-Test 8a
    am 10.10.2026: Schritte 1 bis 5 und 7 bestanden. Schritt 6 (ein Termin vom
    iPhone) war nicht machbar; ein Testprogramm hat stattdessen eigene Termine
    per EWS angelegt, eine eigene Zone und „Europe/Berlin“, beide bestanden.
    Ungemessen bleiben ein Termin mit eigener Zone vom iPhone oder aus einer
    Einladung und die Ablehnung nach 237 am echten Server (Einzelheiten in
    DESIGN, Stufe 4, „Gemessen“).
    ✅ **Schnitttag doppelt** (235, Entscheidungen 254-258): Ein Schnitt „dieser
    und alle folgenden“ an einer Exchange-Serie mit Uhrzeit zeigte meist den
    Schnitttag in beiden Serien, und das Löschen ab einem Termin ließ ihn
    stehen: Aperio schrieb das UTC-Datum des `UNTIL` als Enddatum, und Exchange
    zählt es als ganzen Tag auf der Uhr der Serie (Live-Runde 10a). Richtig
    war das nur östlich von UTC für eine Uhrzeit bis zum Abstand zu UTC (M1).
    Jetzt endet die alte Serie am Tag vor dem Schnitttag, auf dieser Uhr; ein
    selbst gewähltes Ende bleibt, wie es ist. Aperios eigene Anzeige liest das
    zurückgelesene Enddatum weiter als Zeitpunkt und irrt in zwei Fenstern um
    einen Tag (255, Stufe 8). Gebaut im Exchange-Adapter, also für Desktop und
    Handy zugleich (#125); Live-Runde 10b bestanden (alle zehn Schritte, auch
    ein Schnitt am Tag der Umstellung auf Sommerzeit). Ungemessen: ein Schnitt
    am Tag der Umstellung auf Winterzeit.

    ✅ **Microsoft 365: derselbe Datumsfehler** (235, Stufe 5, 2026-11-21):
    Graph las Startdatum, Standard-Wochentag, Monatstag und Monat einer
    Serie aus dem UTC-Datum ihres Beginns. Eine Serie in Berlin um 00:30 und
    jede ganztägige Serie östlich von UTC bekamen so Startdatum und
    Wochentag einen Tag zu früh, eine Serie in New York um 20:00 einen Tag zu
    spät; Graph verlangt aber das Datum des Beginns. Jetzt beginnt die Regel an dem Tag, an dem Aperio den Beginn
    schreibt: ganztägig am Tag des Geräts, mit Zone am Tag dieser Zone, sonst
    am UTC-Tag. Ein Schnitt endet wie bei Exchange am letzten Tag, dessen
    Vorkommen spätestens zum `UNTIL` beginnt (`cal_core::last_day_through`);
    ein selbst gewähltes Ende bleibt. Der Schnitt ruht, bis der Adapter
    Serienköpfe liest. Wie Graph das Enddatum zählt, steht oben als 🚩.

    ✅ **Die Zone zuerst** (Zonen-PR, 2026-10-10, Entscheidungen 240-245): Eine
    neue Zone behält die gespeicherte Uhrzeit (Runde 1, B2), also wanderte jedes
    Ändern, das die Uhr eines Exchange-Termins wechselte, um den Versatz: ein
    in Aperio angelegter Einzeltermin, der zur Serie wird (Live-Test 8a: aus
    Montag 00:30 wurde Sonntag 23:30), eine ganztägige Serie, die Uhrzeiten
    bekommt, und der Zonenwechsel an einer gespeicherten Serie, den erst die
    Stufen 11 und 12 in den Editor bringen. Ein
    Ändern schreibt die Zone jetzt zuerst; nennt sie eine andere Uhr, folgen
    Beginn, Ende und Ganztägig mit den Werten des Servers (240), die Regel
    zuletzt auf der neuen Uhr und nur, wenn sich ihre gebaute Form ändert (241).
    Live-Test Zone (242, 2026-10-10): Einzeltermin zur Serie in Berlin und
    Tokio richtig (L1, L1b), Gegenproben richtig (L4a bis L4e). Beginn und Ende
    neu verwerfen die Ausnahmen einer Serie (L3a, L3b, M3, M6), Titel und
    Anzahl allein nicht (M4, M5): Vor einem Zonenwechsel, der sie nur
    deshalb schreibt, fragt Aperio, wenn dabei einzeln geänderte Vorkommen
    verloren gingen (245, seit 247 eine Frage). Ganztägig bekommt
    Uhrzeit: Beginn und Ende
    vor und nach der Zone, die Regel immer (244, M7, M8). Aperios eigene
    Anfrage danach, vierte Runde: ganztägig bekommt 10:00 und 00:30 richtig
    (N1, N1b); der Zonenwechsel wird abgelehnt, nichts geht raus, die
    Ausnahmen bleiben (N2); Wien statt Berlin schreibt nur die Zone und
    behält sie (N3). Fünfte Runde: ganztägige Outlook-Serien in W. Europe
    bekommen 10:00 richtig, täglich und samstags (O1, O2).
    ✅ **Warnen und fragen** (243, PR A, Entscheidungen 246-253): Schreibt ein
    Ändern Beginn und Ende, die Zone oder das Muster einer Exchange-Serie neu,
    fragt der Editor vorher, was dabei verloren ginge — einzeln geänderte
    Vorkommen und gelöschte, die Aperio nicht wieder zuordnen kann —, auf dem
    Desktop und auf dem Handy, mit der Zahl vom Server; die übrigen gelöschten
    löscht Aperio danach wieder, und was nicht klappt, nennt es mit dem Tag.
    Eine Serie ohne lesbaren Stand wird nicht geschrieben (248). Live-Test
    Runde 7 mit Aperios eigener Anfrage bestanden (Q1 bis Q6, 2026-10-11).
    ✅ **Warnen und fragen, PR B** (250, 251): Ziehen fragt nach der Umfang-Wahl
    in einem eigenen Bestätigen-Dialog und verschiebt bei Ja noch einmal, mit
    der Zustimmung nur am Schreiben der Serie; Übertragen an Kopien fragt
    einmal nach der Schleife, jede Kopie mit ihrem Kalender, und schickt nur die
    betroffenen noch einmal, auf dem Desktop und auf dem Handy.

- [x] **Schritt 2 vermessen (2026-09-09), und die Fragestellung war falsch.**
  Acht Module wurden einzeln durchgemessen (Reinheit, jede Aufrufstelle,
  Rust-Gegenstück, Kosten). Befund: **es gibt keine Einheit in Modulgröße, die
  umziehen könnte** — jedes der acht zerfällt in eine Domänen-Hälfte, die in den
  Kern gehört, und eine Ansichts-Hälfte, die nicht weg kann. Und der Blocker ist
  bei sechs von acht **nicht** die IPC-Runde, sondern das Fehlen einer
  **synchronen** Kern-Bindung; kein Umbau eines Befehls behebt das.
  Sieben von acht „large"-Schätzungen sind derselbe eine Befund.
  ↳ Nur EINE echte Doppelung existierte: `is_mine_or_unassigned`, in
  `host-core/src/reminders.rs` **privat** und in `shared/taskAssignment.ts`.
  Erledigt — siehe den Eintrag oben.
  ↳ Echte Divergenz, unabhängig vom Umzug: `shared/recurrence.ts` und
  `host-core`s `expand_occurrences` dokumentieren **verschiedenes**
  DST-Randverhalten, und Rust deckelt bei `RRULESET_LIMIT=500`, JS gar nicht.
  Braucht eine sprachübergreifende Fixture, bevor irgendetwas
  Wiederholungs-Förmiges umzieht — und die läuft mangels Test-Runner nicht auf
  Mobile.
  ↳ Gemessen 2026-09-14: `eventOccurrences.json`, siehe den Eintrag
  „Termin-Wiederholung zieht in den Kern".
  ↳ Messlücke, ehrlich benannt: `collapseEventGroups` (202), `dayGridLayout`
  (269), `taskRecurrence` (178) und `taskAssignment` (87) liegen INNERHALB der
  vermessenen Abhängigkeiten und wurden nicht vermessen.

- **Folge-PR „Ausnahmen beim Teilen“** (unter „Termin-Wiederholung zieht in den
  Kern“) — der erledigte Teil; was daran offen ist, steht oben.
  - ✅ CalDAV `create_task_list`: MKCALENDAR läuft seit PR 7 (7950e08b)
    über `send_write`. Eine Wiederholung, die 405 bekommt, ist die Liste des
    ersten Versuchs, jede andere Ablehnung einer Wiederholung unsicher
    (`a_replayed_mkcalendar_reads_its_answer_as_the_first_attempts`).

#### A5 · Benachrichtigungs-Aktionen (§14.3) — erledigte Punkte
- [x] **Tippen auf eine Erinnerung öffnet den Termin** (Wunsch Toni, 2026-10-05;
  DESIGN §14.3 „Antippen“ und „Klicken“). Handy: A12 Stufe 3. Desktop
  (Stufe 1, 2026-11-09): Unter Windows baut Aperio den Toast selbst
  (`src-tauri/src/toast.rs`, `tauri-winrt-notification` mit `on_activated`);
  ein Klick auf das Banner zeigt das Fenster und öffnet das Vorkommen, die
  Aufgabe oder die Tagesstart-Übersicht (`ReminderTapListener.tsx`,
  `resolveReminderTap`), mit denselben Daten wie das Handy
  (`shared/contracts/reminderTap.json`). Ist ein Editor oder anderer Dialog
  offen (oder ein Eingabefeld in Benutzung), wartet der Klick und sagt das an;
  über der Erinnerungs-Übersicht und der Tagesstart-Übersicht öffnet er
  sofort, darüber. Die Erinnerungs-Übersicht (`Strg+Umschalt+R`) öffnet auf
  demselben Weg: das Vorkommen statt der Serie, externe Termine und Aufgaben
  über Kalender und Liste, und nie mehr den Editor für einen neuen Eintrag,
  wenn nichts gefunden wird; ein gelöschtes Vorkommen gilt als nicht gefunden.
- [x] **Gelöschtes Vorkommen einer externen Serie klingelte bis zu 5 Minuten
  weiter** (Prüfrunde A5, 2026-11-09; DESIGN §14.1 „Externe Termine und
  Aufgaben“). Ebenso konnte eine eben gesetzte externe Erinnerung zu spät
  kommen. Jetzt liest der Desktop-Planer nach einem Schreiben in einen
  externen Kalender oder eine externe Liste nur diesen einen neu
  (`external_calendar_written` / `external_task_list_written`), eine
  gelöschte Liste verliert ihre Erinnerungen ohne Abfrage. Das Löschen
  eines Kalenders oder einer Liste weckt den Planer jetzt auch, lokal wie
  extern; eine Antwort auf eine Einladung liest den Kalender neu. Meldet die
  Aktualisierung externer Daten eine Änderung beim Anbieter, liest der
  Planer genau diesen Kalender oder diese Liste neu (Tonis Vorschlag,
  2026-11-09: an die regelmäßige Aktualisierung hängen).
- [x] **Ein Intervall für alles** (Toni, 2026-11-09; DESIGN §19.8): das
  **Aktualisierungs-Intervall** unter Einstellungen → Allgemein (Desktop und
  Handy; Schlüssel `sync.intervalMinutes`, synchronisiert, 1 bis 1440
  Minuten, Standard 5) steuert Synchronisation, die Aktualisierung externer
  Daten (Desktop vorher fest 30 Minuten), Kontakte (vorher eigene Auswahl,
  60 Minuten) und wie lange der Desktop-Planer seinen Stand hält. Einstellbar
  und wirksam auch ohne Sync-Ziel; das Handy aktualisiert jetzt auch ohne
  Sync-Ziel im Takt (vorher nur beim Start und beim Zurückkehren). Sync und
  Kontakte zeigen einen Satz mit Knopf nach Allgemein.
- [x] **Kontakt-Abgleich in die Aktualisierung gefaltet** (Toni, 2026-11-09,
  „gleich zusammenlegen“; DESIGN §10.5): Der eigene Kontakt-Durchlauf
  (`ContactSyncCore::run_sync`, Desktop-Schleife `ContactSyncScheduler`) ist
  weg; jeder Durchlauf der Aktualisierung externer Daten liest die
  Kontaktbücher und meldet „zuletzt abgeglichen“ und `contacts-synced`.
  „Jetzt synchronisieren“ ist ein Durchlauf nur für Kontakte, der hinter
  einem laufenden wartet. Durchläufe im Takt (am Handy auch Rückkehr in den
  Vordergrund und Hintergrund-Runde) lassen schreibgeschützte Verzeichnisse
  aus, außer der Schalter ist an; App-Start, Aktualisieren von Hand und
  Kontoänderungen lesen sie immer. Ein Takt während eines Kontakt-Durchlaufs
  folgt ihm, statt zu entfallen.
- [x] **Erinnerungen eines gelöschten Kontos oder abgeschalteten Adapters
  klingelten weiter** (Prüfrunde #162; behoben 2026-11-09, DESIGN §14.1):
  Löschen eines Kontos und Ab-, Ein- oder Ausschalten, Entfernen oder
  Ersetzen eines Plugins wecken den Desktop-Planer, der alles ohne die
  verschwundenen Konten neu liest (`accounts_changed`). Ein auf einem
  anderen Gerät gelöschtes Konto verliert nach der Sync-Runde, dem Beitreten
  oder der Wiederaufnahme seinen Adapter (`unregister_removed`, Desktop und
  Handy); vorher las es bis zum nächsten Start weiter. Kontakt-Änderungen
  lesen die Geburtstags-Erinnerungen sofort neu (Desktop `contacts_changed`,
  ein externes Adressbuch nach dem Neulesen im Hintergrund; Handy plant
  neu). Nebenbei: Das Löschen
  des Sync-Ziel-Kontos prüft jetzt zuerst; vorher löschte der Desktop die
  Zeile und das Handy die Zugangsdaten, bevor es ablehnte.
- [x] **Handy: Erinnerungsliste öffnete die Serie statt des Vorkommens**
  (2026-11-09): `RemindersScreen.openReminder` und der Tipp auf die
  Benachrichtigung teilen sich `eventEditorParams`
  (`mobile/src/reminders/tapParams.ts`).

#### A12 · Live-Aktivitäten für Termine (Handy) — erledigte Punkte
- [x] **1 · Regel im Kern:** `cal-core::live_activity` mit eigenen
  Eingabetypen: Vorkommens-Schlüssel, Kopien, Fenster, Ketten, Abschnitte,
  Anschluss, Hervorhebung ab 15 Minuten vor Beginn, Signal-Abschnitte mit den
  aufgegangenen Auslösern. Reine Funktion, Tests (Fälle im Entwurf).
  ↳ `live_activity_plan(&LiveActivityInput) -> LiveActivityPlan`, dazu
  `LiveActivityPlan::absorbed()` für die Mengen-Differenz. 18 Tests, zehn
  Gegenproben (Gleichstand, Signal nur am Fensterbeginn, feste Zeit an einer
  Serie, Anschluss je Abschnitt, Meeting-Paar, Hervorhebung, Ort ohne
  Beitreten-Adresse, gefaltete Kopien, beendete Fenster, höchstens 2 Stunden
  Vorlauf) trafen je ihren Test. Den Vorlauf hat Toni beim Bau entschieden.
  Die Ausgabetypen gehen als TypeScript nach `shared/generated/`; noch kein
  Aufrufer. Der Kern bekommt Ortstage statt einer Zone.
- [x] **2 · Tür:** EIN Lesevorgang liefert Benachrichtigungen und Plan
  (`liveActivityPlanJson`); Brücken iOS und Android; TS-Typ und Hülle.
  ↳ Anders als geplant keine neue öffentliche Aufklapp-Funktion: Der
  Erinnerungs-Durchlauf sammelt die Vorkommen selbst (`OccurrenceSink` in
  `host-core/reminders.rs`), mit derselben Aufklappung und denselben
  verdrängten Einzeländerungen wie seine Auslöser. Der Ort kommt über die
  Vorkommen statt über den Auslöser; der Auslöser bekam nur `absolute`. Jeder
  Listeneintrag trägt `absorbed`, damit keine Oberfläche Zeitpunkte als Text
  vergleicht. Rückblick ein Tag; Gerätekalender zählen als Anschluss und Kopie.
  Gegenproben trafen je ihren Test; der Gerätekalender-Zweig hat keinen Test,
  weil kein Schein-Adapter für ihn existiert. Noch kein Aufrufer.
- [x] **3 · Antippen öffnet den Termin** (Handy-Hälfte von A5): Kalender und
  Beginn des Vorkommens in der Benachrichtigung, Antwort-Hörer auch beim
  Kaltstart.
  ↳ Toni, 2026-11-07: ein Serientermin öffnet das Vorkommen ohne Vorab-Frage;
  die Tageswechsel-Benachrichtigung öffnet die Übersicht gleich mit. Schreiben
  und Lesen der Daten in `shared/reminderTap.ts` (vitest), geöffnet nach dem
  Entsperren (`ReminderTapRouter`). Die Live-Aktivität hängt sich später an
  dieselbe Route.
  ↳ Aus der Prüfrunde (11 Befunde): `navigateNested` mit `initial: false`
  (ein noch nicht gezeigter Tab hielt sonst nur den Editor, auch beim
  Datei-Import); Kalender vor dem Termin lesen (Kaltstart fand den externen
  Termin sonst nicht); eigene Route je Tipp; Sperre auch beim Weggehen (iOS
  liefert den Tipp vor dem erneuten Sperren); Tageswechsel-Tipp wartet auf die
  noch fällige Prüfung; fremde Einladung zeigt die Zeiten des Vorkommens.
- [x] **4 · iOS:** Ansichten und `ActivityConfiguration` in der Widget-
  Erweiterung, `NSSupportsLiveActivities`, Attribut-Struktur doppelt mit
  Wächter, Brücke, Abgleich (Vordergrund, Hintergrund, Kaltstart aus dem
  gemerkten Plan), iOS-26-Einplanung mit einem Signal, Wegwischen, Schalter
  und iOS-Hinweis, Texte en/de, Hilfe-Seite.
  ↳ Abgleich-Regeln als reine Funktion `shared/liveActivityIos.ts` (17 Tests),
  Swift nur ausführend. Swift lokal nicht übersetzbar: Fehler zeigt erst ein
  iOS-Build. Gegenproben trafen je ihren Test (Kopien verschieden, Feld fehlt,
  wartende nicht abgedeckt, nur erster Schlüssel, kein Wegwischen, stumme
  eingeplant, `+` als Leerzeichen).
- [x] **5 · Android:** Plan-Ablage, Signal- und Wegwisch-Datei, Alarm- und
  Neustart-Empfänger, Benachrichtigung (Countdown, Hervorhebung, neu oder
  still), genaue Alarme mit Rückfall, Antippen, ein Signal mit Rückfall auf
  Expo, Hervorhebungs-Hinweis, `POST_PROMOTED_NOTIFICATIONS`, Hilfe-Seite.
  ↳ `shared/liveActivityAndroid.ts` (Übergabe, vitest),
  `LiveActivityNotifier.kt` (lokal übersetzt), JS-Weiche
  `mobile/src/liveActivities/index.ts`. Toni hat Stufe 4 und 5 über Nacht
  freigegeben (2026-11-07: „baue es für iOS durch … mach sofort mit Android
  weiter und bringe dies auch zu Ende“).
- [x] **iOS: mitlaufende Zeiten englisch** (Gerätetest 2026-11-08, #154):
  „Beginn in 59 minutes“ auf deutschem iPhone. iOS zeichnet die mitlaufenden
  Zeiten selbst, in der Sprache der Erweiterung, und die erklärte keine.
  `mobile/targets/widget/Info.plist` erklärt jetzt en und de wie die App.
- [x] **iOS: nach einem Update der App blieb die laufende Aktivität weg**
  (Gerätetest 2026-11-08, #157). Der nächste Abgleich las die verschwundene
  Aktivität als Wegwischen. Jetzt merkt sich Aperio den Build, der das
  Gedächtnis schrieb; ein anderer heißt Update, kein Wegwischen.
- [x] **iOS: Aktivität blieb nach dem Termin stehen** (Toni, 2026-11-10:
  „Vorbei“ auf Sperrbildschirm und Dynamic Island den ganzen Abend, Aperio
  nicht geöffnet). So gebaut: Beenden kann nur ein laufendes Aperio, ein
  geplantes Ende ohne Push-Server kennt iOS nicht. Jetzt nennt der Abgleich
  das früheste Ende (`wakeAt`), und die kurze Hintergrundrunde wird dorthin
  vorgezogen; jeder Durchlauf schreibt eine Protokollzeile mit Zahlen. iOS
  kann die Runde weiter verschieben. (Seit 2026-11-17 übergibt jeder
  Durchlauf die Enden selbst, `activityEnds`, siehe unten.)
- [x] **iOS: Aktivität blieb wieder stehen** (Toni, 2026-11-17, Build 71,
  Feedback-Mail mit Protokollen). iOS weckte Aperio zehn Minuten nach dem
  Ende, die Runde starb nach acht Sekunden an hängenden Anfragen, bevor der
  Durchlauf kam. Ein Ende zur festen Zeit gibt es ohne Push-Server auch in iOS
  27 nicht. Jetzt beendet jedes Wecken zuerst: nativ vor allem anderen
  (`endOverdue` mit den übergebenen Enden), dann aus dem letzten Plan, dann
  erst das Netz; ein Einlesen statt drei je Runde; ein Sync-Fehler bricht die
  Runde nicht mehr ab; Wecken, Ende und Ablauf der Runde stehen in Aperios
  Protokoll. Ein Durchlauf aus dem letzten Plan lässt wartende Aktivitäten in
  Ruhe, ein Start in den Hintergrund startet keine. DESIGN-live-activities.md,
  „Beim Wecken zuerst beenden“.
- [x] **Versuch „vorab beenden“ ausgewertet** (Toni, 2026-11-19, Build 72):
  Es funktioniert. VoiceOver liest die vorab beendete Aktivität auf dem
  Sperrbildschirm mit weiterzählenden Zeiten, und iOS entfernt sie pünktlich
  zum Ende. Dafür verschwindet sie sofort aus der Dynamic Island. Toni hat
  entschieden: Schalter und Code wieder heraus, also aus wie bisher.
  Ergebnis und Weg stehen in DESIGN-live-activities.md („Versuch: vorab
  beenden“); der Code liegt in #174 (f347f295, 65904bb2), falls es später
  doch gewünscht wird.

### 🟠 B. Teilweise umgesetzt / kleinere Lücken — erledigt

#### B1 · Woche-Start konfigurierbar (§5.2) ✅ erledigt
`view.weekStart` lebt jetzt als synchronisierte Pref im ViewState-Context; Wochen-,
Monats- und Jahresansicht (Spalten + Home/End-Navigation) richten sich danach;
KW-Nummern bleiben ISO 8601. Auswahl in **Einstellungen → Allgemein → Ansichten**.
- [x] UI-Auswahl (lokalisierte Wochentage) + `view.weekStart` in `WeekView` / `MonthView` / `YearView` / `viewMath.ts` gelesen und angewandt.

#### B2 · Serien-Verschieben/Kopieren-Scope (§7.5) ✅ erledigt
Bei wiederkehrenden Vorkommen bietet der `MoveCopyDialog` jetzt „Nur diesen Termin /
Gesamte Serie". Einzel-Vorkommen → eigenständiger Termin am Ziel (ohne Serie); beim
Verschieben zusätzlich EXDATE auf die Quell-Serie (Create-then-exclude, kein Datenverlust).
- [x] „Nur dieser Termin / Gesamte Serie"-Auswahl im `MoveCopyDialog`; Logik in `moveOrCopyEvent` (`moveActions.ts`) mit Tests für alle vier Kombinationen.

#### B3 · Sync-Restpunkte (§19) `[~]` (Toggle-UI bewusst zurückgestellt) — erledigte Punkte

- [x] Schema-Versions-Nachlauf (§19.13): Der Compactor hebt `meta.json.schema_version` + `min_app_version` an, sobald diese App ein neueres **Sync-Wire-Format** schreibt (der frisch erzeugte Snapshot *ist* das migrierte Artefakt). **Klarstellung:** Der Audit hatte lokale SQLite-Migrationen (`db::CURRENT_SCHEMA_VERSION = 26`) mit dem Sync-Format (`sync_core::SCHEMA_VERSION = 1`) verwechselt — getrennte Dinge; die Versions-*Prüfung* (`ensure_compatible` beim Sync-Start) war bereits implementiert.
- [x] `plugin.updated`-Event wird beim Upgrade emittiert (vorher immer `plugin.installed`; der `is_upgrade`-Flag existierte bereits).

#### B5 · Fenster-Status-Persistenz (§15.3) ✅ erledigt
Fenstergröße + -position werden beim Schließen in `app_config.json` (im aufgelösten
Data-Dir via `resolve_data_dir()`, **gerätlokal — nicht** synchronisiert) gespeichert
und beim Start wiederhergestellt — inkl. Maximiert-Status und Schutz gegen
Off-Screen-Positionen (z. B. getrennter Zweitmonitor).
- [x] `window_state.rs` (Store + load/save/remember/flush/restore, mit Tests) in `lib.rs` verdrahtet: Move/Resize → merken, Close → schreiben, Setup → wiederherstellen.

#### B7 · Erinnerungs-Feinheiten (§14) `[~]` — erledigte Punkte

- [x] **Handy: „Beim nächsten App-Start“ löst jetzt aus** (2026-11-08). Das
  Handy bot die Art an und löste sie nie aus. Jetzt fragt es bei jedem Öffnen
  (Start und Rückkehr in den Vordergrund, Entscheidung Toni) den Kern
  (`app_start_reminders_json`, dieselbe Regel wie am Desktop), zeigt das
  Fällige sofort wie eine geplante Erinnerung und merkt sich, was es zeigte
  (`mark_app_start_rung`): einmal je Gerät. Ohne Erlaubnis für
  Mitteilungen wird nichts gemerkt.
- [x] **„Beim nächsten App-Start“ klingelte bei jedem Start** (2026-11-08).
  Nichts merkte sich, was schon geklungen hatte, kein Durchlauf fragte nach
  dem Status, und eine Serie klingelte für ihr allererstes Vorkommen. Jetzt
  merkt sich jedes Gerät, wofür es geklungen hat (Migration 0051
  `app_start_rung`, nicht synchronisiert, `mark_app_start_rung`); bei einer
  Serie zählt das letzte vergangene Vorkommen. Dabei gefunden und mit
  behoben: Auch der normale Durchlauf, lokal wie extern, ließ erledigte und
  abgebrochene Aufgaben klingeln (`task_is_finished`). Entscheidungen Toni:
  einmal je Gerät, bei Serien nach jedem Vorkommen. Prüfrunde (eine Runde,
  4 bestätigt, 5 widerlegt), alle behoben: gleiche 400-Tage-Grenze für jede
  Art, sonst hätte das Aufräumen alte Einträge alle 400 Tage wieder klingeln
  lassen; Aufgaben-Serien zählen ihr letztes Vorkommen; das letzte Vorkommen
  wird in wachsenden Fenstern gesucht, weil eine Aufklappung nach 500
  Vorkommen abbricht; Aufgaben und ganztägige Termine werden nach der
  Wanduhr gemerkt (Zonenwechsel).
- [x] **Exchange-Aufgaben: Speichern schaltete die Erinnerung aus**
  (2026-11-08). Live gemessen (`ews-tasks probe`, Exchange 2019 der
  Hochschule): Exchange nimmt und behält eine Erinnerung ohne eigenen
  Zeitpunkt (`ReminderIsSet` ohne `ReminderDueBy`); Aperio las sie als „Bei
  Fälligkeit“ und schrieb bei jedem Speichern `ReminderIsSet=false`, auch beim
  Abhaken, bei der Priorität oder beim stillen Deadline-Pin. Eine neue Aufgabe
  mit „Bei Fälligkeit“ kam ohne Erinnerung an. Jetzt schreibt der Adapter
  „Bei Fälligkeit“ genau in dieser Form (`task_reminder` in
  `adapter-ews/src/tasks.rs`), Anlegen wie Ändern; eine feste Uhrzeit geht vor.
  Tonis Konto hatte beim Zählen keine einzige Exchange-Aufgabe.
- [x] **Apples stummer Hinweis: das iPhone legt keinen Standard mehr dazu**
  (2026-11-08). Live gemessen (iOS 27.2, `icloud-reminders marker`): Das
  iPhone legt seinen Standardhinweis zu jedem Termin, dem ein VALARM
  `ACTION:NONE` mit `TRIGGER;VALUE=DATE-TIME:19760401T005545Z` fehlt, egal
  wie viele Hinweise er hat; in eigene Termine schreibt es ihn immer. Jeder
  Termin aus Aperio bekam so am iPhone einen zweiten Hinweis. Aperio las den
  stummen Hinweis außerdem als Erinnerung von 1976 und schrieb ihn beim
  Speichern als sichtbaren Hinweis zurück, den das iPhone „Zum
  Ereigniszeitpunkt“ zeigt. Jetzt: Lesen überspringt unbekannte `ACTION`s
  (RFC 5545 §3.8.6.1) und jeden Hinweis an diesem Zeitpunkt; ein Speichern
  gibt jeden nicht gezeigten Hinweis als Servertext zurück und den
  beschädigten wieder als stummen (`PriorAlarms`, `apple_alarm::restored`);
  bei iCloud bekommt jedes VEVENT jedes Schreibens den stummen Hinweis, außer
  neben Apples markiertem Standard (`apple_alarm::with_silent_alarm`).
  Entscheidungen Toni: nur iCloud, auch ohne Erinnerung (iPhone zeigt dann
  keinen Hinweis), bei jedem Speichern, Reparatur beim nächsten Speichern;
  ein iPhone-Termin „Ohne“ gilt als Termin ohne Erinnerung (Kalender-Standard
  greift). Migration 0050 lädt die zwischengespeicherten Termine einmal neu.
- [x] **Erinnerung nach dem Beginn (222).** CalDAV und iCloud kennen sie (ein
  positiver `TRIGGER`, den Aperio als negatives `minutes_before` liest),
  Vikunja auch (Aperio liest Vikunja-Erinnerungen aber noch gar nicht); der
  Kern erlaubt negative Werte. Heute zeigen beide Editoren sie als „Vor
  Beginn, Anzahl 0“ (`splitRelativeMinutes` in `shared/reminderKinds.ts`
  fasst alles unter 0 zusammen; „Zu Beginn“ gilt nur für genau 0), und wer
  Anzahl oder Einheit ändert, macht daraus eine Erinnerung davor. Ton oder
  „Gilt“ zu ändern lässt sie, wie sie ist. Am Desktop sperrt sie zudem das
  Speichern: Das Anzahl-Feld (`min={1}`) steht in einem Formular mit
  Absende-Knopf ohne `noValidate`, die Eingabeprüfung des Browsers verweigert
  dann vermutlich das Speichern (aus dem Code abgeleitet, nicht ausprobiert).
  Am Handy bleibt sie erhalten, solange niemand Anzahl oder Einheit
  anfasst. Entschieden: richtig zeigen („10
  Minuten nach Beginn“) und anlegbar machen, als eigene Art „Nach Beginn“, nur
  wo sie ankommt: bei Kalendern, deren Anbieter sie speichert (CalDAV), bei
  lokalen Kalendern und bei Erinnerungen „Nur in Aperio“. Google, Exchange und
  Graph kennen nur Minuten davor. In den Kalender des Telefons (iPhone wie
  Android) schreibt Aperio gar keine Erinnerung, und der Planer überspringt
  Gerätekonten ganz. Welcher Kalender das kann, sagt eine Fähigkeit im
  Manifest, nicht der Name des Adapters. Zu prüfen: ob der Planer eine
  Erinnerung nach dem Ende des Termins noch auslöst, und was „nach Beginn“ bei
  ganztägigen Terminen heißt. Vermutlich der häufigste Fall (Prüfrunde zu 221,
  nicht ausprobiert): Der iPhone-Hinweis „Am Tag des Ereignisses (9:00)“ an
  einem ganztägigen Termin ist `TRIGGER:PT9H`, also -540 Minuten. Der Desktop
  zeigt ihn als „Vor Beginn, Anzahl 0“ und speichert den Termin dann nicht,
  auch wenn man nur den Titel ändert; der Planer rundet ganztägige Erinnerungen
  auf ganze Tage (`round(-540/1440)` = 0) und klingelt dann zur
  Tagesstart-Uhrzeit statt um 9 Uhr.  
  ↳ Entschieden mit Toni am 2026-11-07: (1) ganztägig zählen Erinnerungen am
  Termin selbst genau ab Mitternacht (RFC, iPhone, Google), Kalender-Standards
  in ganzen Tagen zur Tagesstart-Uhrzeit (Juli-Regel), Geburtstagskalender
  genau (zweite Fassung: die erste, „Tag runden, Uhrzeit übernehmen“, schob
  „Am Tag selbst um 18:00“ auf den nächsten Tag); (2) der Editor zeigt und legt ganztägig „Am Tag selbst“ oder
  „N Tage vorher“ an, je zur Tagesstart-Uhrzeit oder zu einer eigenen
  (09:00); (3) nach dem Terminende klingelt sie, überall gleich; (4) Google,
  Exchange und Outlook lassen sie weg, der Editor bietet sie dort nicht an
  und sagt es bei einer vorhandenen Zeile. **Teil 1 (Kern) gebaut**, Branch
  `feat/reminder-after-start-core`: Ganztags-Regel (`AllDayReading`,
  `effective_reminders_by_origin`),
  Desktop holt nach am eigenen Zeitpunkt (`catchup_eligible`), Serien klappen
  jedes Vorkommen auf, dessen Erinnerung ins Fenster fällt (das Handy verlor
  sie bei einem laufenden Vorkommen), Google/EWS/Graph lassen sie weg und
  protokollieren es, Manifest-Fähigkeit `reminders.after_start` (CalDAV und
  lokal) auf `CalendarRow.reminder_capabilities`, Geburtstagskalender immer.
  DESIGN §14.1. Prüfrunde (12 Befunde): angehängte Standards gehen in
  ganztägige Termine auf ganze Tage gerundet; ein Standard klingelt neben einer
  eigenen Erinnerung gleichen Werts, wenn er zu einem anderen Zeitpunkt
  klingelt; Google schaltet seine eigenen Standards nicht mehr ein, wenn es
  gegebene Erinnerungen alle weglässt (auch eine feste Uhrzeit); bei Zwillingen
  einer festen Uhrzeit nennen beide Geräte das Vorkommen, das noch nicht vorbei
  ist; Plugin-Doku `reminders`. **Teil 1 nur zusammen mit Teil 2 ausliefern**:
  der Kern liest die eigenen Erinnerungen ganztägiger Termine schon genau, die
  alten Editoren legen dort aber noch „15 Minuten vorher“ an (klingelt am
  Vorabend um 23:45), und Geburtstags-Standards zählen genau, ohne
  Ganztags-Editor. Teil 2, die Editoren beider Apps, sollte bringen: Art „Nach
  Beginn“ mit Anzahl und Einheit, nur wo die Fähigkeit oder „Nur in Aperio“
  gilt; ganztägige Zeilen (auch der Geburtstagskalender) mit Tag und Uhrzeit;
  Hinweis bei einer Zeile, die nicht ankommt; die Vorbelegung angehängter
  Standards im Termin-Editor ganztägig auf ganze Tage runden wie
  `apply_default_reminder_policy`; Anleitung 07 (der Absatz „Ganztägige Termine
  haben keine Uhrzeit …“ in beiden Sprachen) und der Hinweis
  `mobile.birthdayCalendarRemindersHint`.  
  ↳ **Teil 2 (Editoren) gebaut**, Branch `feat/reminder-after-start-editors`,
  gestapelt auf Teil 1: beide Editoren mit der Art „Nach Beginn“ (Aufgaben:
  „Nach Fälligkeit“, gezeigt, nicht neu angeboten, weil eine Aufgabenliste
  keine Fähigkeit nennt), angeboten nach `afterStartOffered` (Fähigkeit des
  Kalenders oder „Nur in Aperio“), Hinweis bei einer Zeile, die nicht ankommt;
  ganztägige Zeilen (Termine und Geburtstagskalender) als Tag und Uhrzeit
  (`AllDayReminder`, `allDayReminderOf`, `minutesBeforeOfAllDay` in
  `shared/reminderKinds.ts`; Uhrzeit am Tag selbst und „Tage danach“ nur wo
  „nach Beginn“ ankommt); vorbelegte angehängte Standards ganztägig auf ganze
  Tage gerundet (`allDayDefaultKind`); Anleitung 07 und Geburtstags-Hinweis
  in beiden Sprachen; DESIGN §14.1. Aperio schreibt eine Erinnerung zum
  Beginn als `TRIGGER:P0D` (gültig nach RFC 5545; das iPhone schreibt
  `PT0S`).
- [x] **Erinnerung zum Beginn (221)** und **Desktop speichert eine
  Erinnerung zum Beginn nicht** (2026-11-07, Branch `feat/reminder-at-start`).
  Gewünscht von Toni am 2026-10-06. Beide Editoren bieten im Typ-Feld eine
  eigene Art „Zu Beginn“, bei Aufgaben „Bei Fälligkeit“, bei ganztägigen
  Terminen und im Geburtstagskalender „Am Tag selbst“; Anzahl und Einheit
  fallen dann weg. Gespeichert bleibt `Relative` mit 0, wie jeder Anbieter sie
  schreibt; zurück zu „Vor Beginn“ ergibt 15 Minuten. Damit erscheint eine 0
  vom iPhone, von Google oder Outlook, aus Titel-Vorschlägen, Kopien oder
  Kalender-Standards nicht mehr als „Anzahl 0“ im Feld mit `min={1}`, und der
  Desktop speichert sie. Das Anzahl-Feld kürzt erst auf eine ganze Zahl und
  prüft dann (eine eingefügte 0,5 wird 1 Minute, nicht 0). Am Handy ändert
  das erneute Wählen des schon gewählten Typs oder der Einheit nichts mehr
  (ein Wächter im Editor, nicht in `SelectFieldButton`: dort ist ein erneutes
  Wählen beim Schnell-Hinzufügen eine bewusste Tat).  
  ↳ Regel einmal in `shared/reminderKinds.ts` (welche Art eine Erinnerung
  zeigt, was eine gewählte Art wird, die Worte je Ort, Anzahl und Einheit),
  beide Editoren nur ausführend; Tests `src/intl/reminderKinds.test.ts` und
  `src/components/RemindersEditor.test.tsx`, Muster `relative-0-at-start` im
  Vertrag `shared/contracts/calendarDefaultReminders.json` (TypeScript und
  Rust lesen ihn). DESIGN §14.1, Anleitung 07 in beiden Sprachen.
- [-] Per-Vorkommen-Sound-Override, ohne das Vorkommen aus der Serie herauslösen zu müssen.  
  ↳ HINFÄLLIG: §14.4 wurde am 2026-06-04 (27459041) umgeschrieben — der Item-Override ist per Design serien-gebunden. Eine Vorkommen-Ebene wäre ein NEUER Wunsch, keine Lücke.
- [x] **Windows zeigt Erinnerungen, mit Ton** (2026-10-31, Branch
  `fix/windows-toast-identity`). Windows legte jeden Toast ab und zeigte
  keinen: Der portablen App fehlte ein Startmenü-Eintrag mit der App-Id
  `com.aperio.app`. Aperio legt ihn nur auf Wunsch an, an drei Stellen:
  Einstellungen → Allgemein → Windows-Benachrichtigungen (auch Entfernen),
  ein Hinweis einmal pro App-Start nach einer verborgenen Erinnerung, ein
  Schritt im Erststart-Assistenten. Zeigt der eigene Eintrag auf eine andere
  Kopie, richtet Aperio ihn beim Start auf sich; einen fehlenden legt es dort
  nie an, einen fremden fasst es nie an. Der Systemton klingt jetzt unter
  Windows (`"Default"`), bei Erinnerungen, Tagesstart und Sync-Konflikten
  (`notify_system`). Der tote Schlüssel `Aperio.Calendar` wird beim Start
  gelöscht, der Prozess trägt `com.aperio.app`. Am Handy sagt Einstellungen →
  Allgemein → Benachrichtigungstöne, ob Benachrichtigungen erlaubt sind, mit
  „Benachrichtigungen erlauben“ oder „Systemeinstellungen öffnen“. DESIGN
  §14.3, §14.4, §17.5.
- [x] **CalDAV liest Hinweise „zum Ende“ richtig, und „1 Woche vorher“**
  (Toni, 2026-11-09: „vor dem Ende modellieren“; DESIGN §14.1 „Erinnerungen
  ab dem Ende“). Neue Art `relative_to_end` im Kern, gelesen und geschrieben
  als `TRIGGER;RELATED=END`, im Planer vom Ende jedes Vorkommens gezählt,
  in beiden Editoren als „Vor dem Ende“ und „Zum Ende“ angeboten, wo der
  Kalender sie behält (Manifest `reminders.before_end`: CalDAV, iCloud,
  lokal) oder die Zeile nur in Aperio gilt. Google, Exchange und Outlook
  lassen sie benannt weg (der Gerätekalender behält gar keine
  Erinnerungen). Wochen (`-P1W`) liest CalDAV als 7 Tage. Ein Standard ab
  dem Ende klingelt bei ganztägigen Terminen am letzten Tag; Migration 0052
  liest die externen Termine einmal neu.
- [x] **Anleitung beschreibt, was es nicht gibt** (2026-11-09). Die
  Benachrichtigungs-Anleitung (`07-notifications.md`), die Startseite
  (`guides/index.md`) und die Handy-Anleitung (`guides/mobile.md`), je in
  beiden Sprachen, versprechen kein Schlummern mehr, keine Knöpfe in der
  Mitteilung und keine Ansage über eine Live-Region. Der Screenreader-Hinweis
  nennt stattdessen die Erinnerungs-Übersicht (`Strg+Umschalt+R`). Zum
  Gerätekalender sagt sie jetzt, was gilt: Seine Hinweise gehören der
  Kalender-App des Telefons, Aperio zeigt und schreibt sie nicht und klingelt
  für diese Termine nicht; Erinnerungszeilen im Editor werden dort nicht
  behalten (das Abschalten im Editor bleibt beim Punkt darüber). DESIGN
  §14.1, §14.3, §14.5 und §14.6 markieren globale Standard-Erinnerungen,
  Knöpfe und Schlummern als geplant (A5). Schon vorher richtig: Klick auf die
  Mitteilung (A5 Stufe 1) und „Beim nächsten App-Start“ auf beiden Geräten
  (#158).

#### B9 · Personen einer Liste: ein Fehler wird gesagt (130) `[x]` — erledigt

✅ Das Feld „Zugewiesen an“ verschwand bei Toni von jeder Vikunja-Aufgabe. Die
Personen kommen auf v2 aus `GET /api/v2/projects/{id}/users/search`, einem Weg mit
eigenem Token-Recht („users search“ unter Projects). Vikunja gibt einem
bestehenden Token nie ein neues Recht; sein Token von vor 2.4 bekam 401, und der
Adapter machte aus jedem Fehler eine leere Liste, die das Feld versteckte. Jetzt:
`cal_core::ReadRefusal::TokenRefused` nennt das Recht, jeder andere Fehler bleibt
einer (Vikunja und Todoist; bei Todoist heißt nur 403 „niemand“), beide Hosts
melden eine nicht routbare Liste, und `assigneeField` zeigt das Feld immer, wo die
Liste Zuweisungen kennt: lädt, Fehler mit Neu-Versuch, niemand, Auswahl. Das Handy
liest die Meldung hinter Expos Vorspann („Call to function … Caused by:“; gilt
auch für die Schreib-Ablehnungen) und lädt Personen und „ich“ getrennt. Der
Fokus bleibt nach „Erneut versuchen“ im Feld (Desktop), am Handy geht er auf die
Beschriftung und das Ergebnis wird angesagt.

✅ **Erledigt in PR 7 (2026-10-23):** Jeder Aufruf des Rust-Hosts aus der
Handy-Brücke läuft jetzt durch `hostCoded` (`CalFfiModule.swift`/`.kt`), das
jede Variante mit dem Code des Desktops nach JS gibt (`auth`, `forbidden`,
`not_found`, `conflict`, `network`, `protocol`, `invalid_input`,
`unsupported`, `internal`, beim Abgleich dessen eigener Code);
`check-ffi-bridges.mjs` lässt keine unumhüllte Registrierung durch. Kotlin
lokal gebaut; Swift baut erst der iOS-Bau — Das gilt so nur für
Android: Auf iOS kommt der Code nicht in JavaScript an (siehe „iPhone:
Expo verliert den Fehlercode“ unter B14); dort las bis Stufe 2-3d nur die
Marke im Text, seitdem liest der Kern die Art eines Fehlers des Kerns aus
seinem Objekt.

#### B10 · iOS: VoiceOver tippte durch die Tab-Leiste (159) `[~]` — erledigte Punkte

✅ Doppeltippen auf „Protokolle“, den letzten Eintrag der Einstellungen, öffnete
den Tab „Kalender“. Die Leiste liegt über der Szene; die Tab-Seiten polsterten nur
ihren Scroll-INHALT, die Scroll-Ansicht selbst lief weiter unter die Leiste.
VoiceOver hielt eine Zeile dort für sichtbar, scrollte sie nicht hoch und tippte
ihre Mitte an, also die Leiste. Seit dem zwölften Eintrag (Signaturen) lag
„Protokolle“ genau dort; latent galt es für jede Tab-Seite (Aufgaben mit der
Gruppe „Erledigt“, Tag, Woche, Monat, Agenda, Jahr, Kontakte). Jetzt endet die
Szene jeder Tab-Seite über der Leiste (`useStackScreenOptions` in `App.tsx`,
nur iOS; Android legt die Leiste unter die Szene). Sehende sehen den Inhalt nicht
mehr hinter der Glas-Leiste, und beim Öffnen und Schließen einer Unterseite
zeigt die Tab-Seite während der Animation unten einen leeren Streifen ohne
Leiste (die Leiste verschwindet beim Öffnen sofort und kommt beim Schließen erst
danach). Bewusst so: das Polster an der Sichtbarkeit der Leiste festzumachen,
hieße die Stapel bei jedem Wechsel neu zu rendern, und das setzt den
VoiceOver-Cursor zurück.

#### B11 · Titel-Vorschlag: der Kalender, den er nennt (160, 161) `[~]` — erledigte Punkte

✅ Im Schnell-Hinzufügen nannte der Vorschlag „Arbeit“, und der Editor landete
auf dem obersten Kalender. Zwei Wege, beide nachgestellt: Das Übernehmen suchte
nur nach der Kennung, und dieselbe Kennung kann in zwei Kalendern liegen
(Google behält sie über Kalender hinweg, eine Kopie behält ihre UID) — jetzt
per Behälter und Kennung (`offerKey`, `findOffer`), auch bei Aufgaben, wo zwei
Server von derselben 1 zählen. Und seit ba58411e galt jede Pfeiltaste in der
Kalenderauswahl als Wahl; jetzt zählt nur, was beim Übernehmen vom gezeigten
Standard abweicht (`pickedOverOffer`, 160). Dazu (161): eine beschreibbare
Kopie desselben Titels kommt vor einer neueren in einem nur lesbaren Kalender,
ein nur lesbarer Vorschlag sagt „nur lesbar“, und nimmt der Editor einen
anderen Kalender oder eine andere Liste, sagt er beide an — beim Übernehmen im
Editor mit der Ansage der Übernahme, nach dem Schnell-Hinzufügen beim Öffnen.
Die Vorschläge öffnen sich nur noch nach Tippen, nicht nach einer Übernahme.
Desktop, Handy, Termine und Aufgaben.

Auf eine noch leere Kalender- oder Listenauswahl warten beide Editoren jetzt,
statt jeden Behälter als unbekannt abzulehnen; ein Testaufbau mit derselben
Dauer wie die Grundform hatte das verdeckt.

✅ **Release-Build (Toni, 2026-10-31):** Der Editor landete nach einem
Vorschlag aus dem Schnell-Hinzufügen wieder auf dem ersten Kalender, obwohl
jeder Test der Übergabe grün war. Eine Spur im Log (`[prefill …]`, wieder
entfernt) zeigte die Ursache: Der Reset lief ein zweites Mal, bevor
die Aktualisierung des Prefills gerendert war. Ein Store, der synchron pusht,
rendert vor den Aktualisierungen der Effekte; das Formular sah darum noch
unberührt aus, und die Grundform landete hinter dem Prefill. Der Prefill lief
nicht wieder, weil sich keine seiner Abhängigkeiten änderte (in dev rettete
StrictMode). Jetzt zählt jeder Reset (`baselineResets`), und der Prefill läuft
danach noch einmal, im Termin- und im Aufgaben-Editor (#131, 944412de).
Bestätigen im Build von main.

#### B12 · Gerätekonto nach dem Telefonwechsel (162-173) `[x]` — erledigt

✅ **PR-A:** Nach dem Umzug per Schnellstart auf ein neues iPhone kamen Aperios
Daten mit, die iOS-Freigabe für Kalender und Erinnerungen nicht; Aperio fragte
nur beim Anlegen des Kontos, prüfte den Status nie und hielt den leeren Katalog
für „lädt noch“. Jetzt fragt Aperio beim Start, wenn es ein Gerätekonto gibt
und iOS auf diesem Telefon noch nie gefragt hat (`cal_core::os_access`, 166),
nach dem Entsperren und dem ersten Bild, auf einer eigenen Warteschlange. Nach
der Freigabe frischt die Brücke ihren `EKEventStore` auf (seit PR-G mit `reset()`
statt eines neuen Stores), das Konto lädt neu
(`warm_all_queued`: am Handy ging eine Anfrage während eines Durchlaufs bisher
verloren), und ein Satz sagt, was erteilt wurde. Das Protokoll nennt den
Zugriff vorher und nachher sowie, wie sich die Kalenderliste änderte (geblieben,
weggefallen, neu) oder dass sie nach einem Fehler unverändert wiederkam — daran
sieht man, ob iOS die Kennungen behalten hat. Konten, die über den Abgleich
ankommen, gehen einem laufenden Durchlauf ebenfalls nicht mehr verloren.
✓ im Einsatz (Feldtest am iPhone, 2026-10-03/04, Toni).

✅ **PR-B:** Ohne vollen Zugriff verweigert der Adapter jedes Lesen und
Schreiben (`cal_core::Error::AccessNotGranted`, Marke `access-not-granted`,
getragen als `forbidden`). Vorher meldete Löschen Erfolg, ohne etwas zu tun
(und vergaß Gruppierung und private Erinnerungen auf allen Geräten), und „nur
hinzufügen“ (171: zählt als kein Zugriff) hätte mit seinem einen virtuellen
Kalender die echten aus dem Zwischenspeicher verdrängt. Am Handy sagt jedes
Schreiben eine Ablehnung als Satz (`writeErrorMessage`), nicht nur der
Termin-Editor. ✓ im Einsatz (Feldtest am iPhone, 2026-10-03/04, Toni).

✅ **PR-C:** Der Cache merkt sich die Fehlerart (`failure_kind`: access, auth,
sonst nichts; Migration 46) statt sie aus Wörtern zu raten. Fehlt der Zugriff,
sperrt das die ganze Familie (Kalender oder Listen) für das Nachladen beim
Lesen (`access_withheld`); der Warm-Durchlauf fragt weiter, eine Freigabe hebt
die Sperre. Die Fehlerliste nennt eine gesperrte Familie einmal statt jede
Kennung, sagt `no_access` und `cause`, und ein Fehler steht nur noch einmal
im Protokoll, nicht bei jedem gleichen Versuch. „Neu synchronisieren“ behält
die letzte erfolgreiche Aktualisierung (`last_success_at`). ✓ im Einsatz (Feldtest am iPhone, 2026-10-03/04, Toni).

✅ **PR-D1:** Fehlt der Zugriff, trägt die Kontozeile ein Abzeichen, das den
fehlenden Speicher nennt („Kein Zugriff“, „Kalender ohne Zugriff“,
„Erinnerungen ohne Zugriff“), und die Aktion „Zugriff erlauben…“. Was sie tut, entscheidet der Kern
(`cal_core::os_access::repair_for`): fragen, solange das System fragt (unter
Android, bis es „nicht mehr fragen“ meldet), sonst ein Dialog, der sagt, was in
den Einstellungen fehlt, und sie öffnet; bei einer Einschränkung nur die
Erklärung. Kommt Aperio wieder nach vorn und der Zugriff ist da, während der
Cache das Konto noch sperrt (`restorable`), oder ist seit dem letzten Blick ein
Speicher lesbar geworden (beim Neustart der gemerkte Blick des letzten Laufs:
iOS beendet Apps womöglich bei geänderten Rechten), lädt es sofort neu und
sagt es an; nach einem Weg in die Einstellungen, der nichts änderte, sagt es,
wofür der Zugriff noch fehlt. Unter Android meldet ein ohne Antwort
geschlossener Dialog dasselbe wie „nicht mehr fragen“, und nichts trennt beides;
der Dialog behauptet deshalb nichts darüber. ✓ im Einsatz (Feldtest am iPhone, 2026-10-03/04, Toni).

✅ **PR-D2:** Der Satz am Ende eines Durchlaufs nennt, was nicht aktualisiert
wurde („Externe Daten aktualisiert, außer: …“; nichts gelesen: „konnten nicht
aktualisiert werden“, dann die Warnung mit Ursache; nichts gelesen und nichts
bestätigt (erster Netzaussetzer) oder kein Ergebnis: „Aktualisierung externer
Daten beendet“), aus dem Kern (`CacheRefreshStatus.outcome`, dieselbe
Menge wie die Fehleranzeige); Genanntes wird nicht noch einmal angesagt, die
Hinweise erscheinen mit dem Satz (180). Die Ursache ist ein Typ mit Rang im Kern
(`RefreshCause`, Zugriff vor Anmeldung vor Sonstigem, 181); Banner und Ansagen
lesen ihn ab, eine schwerere Ursache wird erneut angesagt (185). Fehlt einem
Konto der Zugriff, steht im Synchronisieren-Bereich eine Zeile mit Knopf „Zu
den Konten“ (184), am Desktop eine Zeile. „Neu verbinden“ nur bei Anmeldeproblem
und Kontoart mit Zugangsdaten. Höchstens ein Konto einer Art per
`single_instance` im Manifest, an allen Konto-Türen (183); „Dieses Gerät“ in der
Auswahl führt dann zur Reparatur oder zur Zeile (182). Ein Klick in den ersten
Sekunden am Desktop lässt den Start-Durchlauf erzwungen laufen; sein Satz nennt
Fehler sofort. Die Typen dafür sind erzeugt
statt von Hand gespiegelt. ✓ im Einsatz (Feldtest am iPhone, 2026-10-03/04, Toni).

✅ **PR-F entfällt:** Gemessen am 2026-10-03 auf Tonis iPhone: Nach der Freigabe
kamen alle 8 Kalender und alle 5 Erinnerungslisten mit ihren alten Kennungen
zurück (nichts weggefallen, nichts neu). Es gibt nichts zu übernehmen.

✅ **PR-G (186, 187):** Im selben Feldtest meldete iOS für die Erinnerungen eine
Sekunde nach der Zustimmung wieder „noch nie gefragt“ und blieb dabei, bis
Aperio neu startete; jede weitere Anfrage beantwortete iOS sofort mit
„erteilt“, ohne Dialog, und Aperio sagte trotzdem „nicht erteilt“ und schickte
in die Einstellungen. Zwei Änderungen: Die Brücke hält einen einzigen
`EKEventStore` für den ganzen Lauf und frischt ihn nach einer Zustimmung mit
`reset()` auf (186), statt ihn zu ersetzen — der Wechsel hatte binnen einer
Sekunde zwei neue Stores erzeugt (drei im Lauf) und gerade den mit der frischen
Zustimmung verworfen. Solange eine Anfrage läuft, setzt nichts den Store zurück;
kommt danach eine leere Liste, folgt einmal ein weiterer `reset()`. Und eine Zustimmung in diesem Lauf entscheidet ein späteres „noch
nie gefragt“ (`cal_core::os_access::settled_by_grant`, 187); „verweigert“,
„eingeschränkt“ und „nur hinzufügen“ gehen immer vor, nichts wird über den Lauf
hinaus gemerkt. Die Brücke meldet die Zustimmung als `granted_this_run`
(Vertrag: `shared/contracts/deviceAccessStatus.json`, den Rusts Test liest und
an dem `check-ffi-bridges.mjs` die Schlüssel beider Brücken prüft), das Protokoll
nennt, wann sie den Status entschieden hat. ✓ im Einsatz (Build vom 2026-10-04,
von Toni getestet).

✅ **PR-E:** Android fragt beim Start einmal selbst (172). Weil Android nicht
sagen kann, ob es je gefragt hat, merkt sich Aperio jede Anfrage auf dem Gerät
(`noBackupFilesDir`, nicht im Backup, also auf einem neuen Telefon wieder
leer); ohne Merker meldet die Brücke „noch nie gefragt“, und die Kernregel
(`ask_on_start`) fragt wie unter iOS. Danach liest sie „unbestimmt“, und
„Zugriff erlauben…“ fragt bzw. führt in die Einstellungen.

#### B13 · Abhaken am Handy wartet auf den Erinnerungs-Durchlauf (218-220) `[ ]` — erledigte Punkte

- [-] **219 · Kein 5-Minuten-Speicher am Handy.** Entschieden: Der
  Erinnerungs-Durchlauf am Handy liest die Konten weiter bei jedem Anlass live.
  Der Desktop dagegen bewahrt die Erinnerungen, die er aus den Konten gelesen
  hat, 5 Minuten auf. So sieht jeder Durchlauf am Handy den aktuellen Stand:
  Eine Änderung von einem anderen Gerät erreicht die Benachrichtigungen beim
  nächsten Anlass (Start, Rückkehr in den Vordergrund, Nachladen,
  Synchronisieren), ohne zusätzlich auf einen bis zu 5 Minuten alten Speicher
  zu warten. Der Preis: im Protokoll etwa 6 volle Durchläufe in einer Minute
  Benutzung; nach 218 halten sie nichts mehr auf.

- [x] **218 · Eigene Warteschlange für den Erinnerungs-Durchlauf (iOS und
  Android).** `upcomingRemindersJson` läuft auf `remindersQueue` (iOS) und
  `remindersScope` (Android), nicht mehr auf der Standard-Warteschlange und
  nicht auf `slow`. `rescheduleReminders` verwirft keinen Aufruf mehr, der
  während eines Durchlaufs kommt: Danach läuft genau einer nach
  (`withFollowUp`, `mobile/src/state/followUpRun.ts`). Während einer
  Aktualisierungsrunde wartet der Durchlauf bis zu ihrem Ende. Abhaken und
  Status setzen schreiben beim Start eine Protokollzeile („task check-off:
  started“), damit die Zeit vom Tippen bis zum PATCH direkt im Protokoll steht.

  Im selben PR, Anlass Toni am 2026-10-31: Während die Konten aktualisierten,
  waren gewischte Tage im Kalender leer. Die ganze Brücke hat jetzt ihre
  Schlangen, auf beiden Plattformen gleich. Cache-Lesen läuft nebeneinander
  (`readQueue`, unter Android vier eigene Threads; der Lese-Pool des Hosts hat
  vier Verbindungen). Alle Änderungen an Daten laufen der Reihe nach auf
  `writeQueue`. Live-Abfragen beim Anbieter (Kontaktsuche, Kontaktfotos,
  Mitglieder, Freigaben, angemeldeter Nutzer, Sync-Geräte) laufen auf
  `lookupQueue`. `forgetSyncDevice` und unter Android `testAccountJson` liegen
  jetzt auf `slow`, wie unter iOS. Auf der Standard-Warteschlange bleiben nur
  kurze Aufrufe. `check-ffi-bridges.mjs` hält jede Funktion auf beiden
  Plattformen auf derselben Schlange; die einzige Ausnahme ist
  `requestDeviceCalendarAccess` mit seinem Grund. Bei einem Cache-Schub lädt
  nur der sichtbare Bildschirm neu, ein verdeckter einmal bei seiner Rückkehr
  (`mobile/src/state/cacheReloadBus.ts`). Badge und Widget rechnen einmal am
  Ende der Runde, spätestens nach 30 s und sofort, wenn die App in den
  Hintergrund geht. Die Tagesliste füllt einen noch nicht geladenen Zeitraum
  aus einem größeren schon geladenen (der Tag aus seiner Woche, die Woche aus
  ihrem Monat) und behält beim Blättern die Aufgaben. Hält nichts den Zeitraum,
  sagt sie nach 0,5 s „Lädt …“.

#### B14 · Folgeaufgaben aus Prüfungen und Nebenbefunden — erledigte Punkte

- [x] **Die Wartezeit des Anbieters bleibt ungenutzt.** Nennt ein
      ausgelasteter Anbieter, wie lange zu warten ist (`Retry-After`), steht
      das nur im Protokoll. Die Aktualisierung im Hintergrund hält an, bis
      ein eigenes Schreiben sie freigibt, und die Runden fragen im üblichen
      Takt neu. Sie könnten bis zur genannten Zeit warten. Aus der Planung
      von PR 7 (2026-10-23).
      ↳ Teil 1 gebaut (Stufe 1b-1a der ausstehenden Änderungen,
      2026-12-19): Google, Microsoft Graph, Exchange und Webex hängen die
      genannte Zeit als `wait=<Sekunden>` an die Marke, und die
      Schrittläufe beim Anlegen einer Serie beachten sie (DESIGN.md,
      „Ein ausgelasteter Anbieter“). Teil 2 gebaut (Stufe 1b-2,
      2026-12-19): CalDAV, Vikunja und Todoist hängen sie ebenso an, die
      iCal-Abos auch (G6). Teil 3 gebaut (1b-1b-1 bis 1b-1b-4,
      2026-12-20): Das Konto wartet bis dahin, der Abgleich und das
      Nachladen der Ansichten fragen es nicht. Teil 4 (1b-1b-5 und
      Stufe 4-4, bis 2026-12-23): Auch die Erinnerungen und alles übrige,
      was Aperio von selbst liest, warten.
- [x] **Tagesfenster am Handy einstellen.** Am Desktop stellst du unter
      Einstellungen → Kalender ein, welche Stunden das Stundenraster zeigt;
      das Handy zeigte nur das Fenster, das von dort synchronisiert kam. Aus
      den behaltenen Funden der Aufräumrunde (2026-12-19).
      ↳ Gebaut 2026-12-19: zwei Halbstunden-Auswahlen (Anfang, Ende) unter
      Einstellungen → Allgemein am Handy, nach der Tagesansicht. Welcher
      Rand nachgibt, wenn ein gewählter Rand den anderen überholt, sagt der
      Kern (`day_window_edit` in cal-core task_settings.rs, Zeilen in
      `taskSettings.json`): der gewählte bleibt, der andere rückt eine halbe
      Stunde dahinter bzw. davor, die Oberfläche sagt die neue Uhrzeit an.
      Der Desktop fragt dieselbe Regel (vorher rechnete CalendarsPanel sie
      selbst); beide bieten die Zeiten aus `DAY_WINDOW_STARTS`/`_ENDS` und
      sagen denselben Satz (`dayWindowMovedSentence`). Das Handy liest das
      Fenster vor jeder Änderung neu aus dem Speicher (`editDayWindow`).
      Welche Schlüssel beide Geräte schreiben und in welcher Reihenfolge,
      sagt ebenfalls der Kern (`day_window_writes`, eigene Tabelle
      `dayWindowWrites`): nur einen Rand, der sich ändert, damit keine
      Änderung eines anderen Geräts mit dem alten Wert überschrieben wird;
      nie den Standardwert eines nicht gespeicherten Rands; gar nichts,
      solange das Lesen eines Rands scheitert. Ein Paar, das zwei Geräte
      Schlüssel für Schlüssel vertauscht zusammengeführt haben (liest sich
      als ganzer Tag), heilt die nächste Änderung. Der erweiternde Rand
      kommt zuerst, nach einem gescheiterten Schreiben hören beide auf. Der
      Desktop schreibt das Paar nach der üblichen Ruhezeit gegen frisch
      gelesene Schlüssel (`setDayWindow` in TaskCascadeProvider), so heilt
      auch eine Wahl, die innerhalb der Ruhezeit zurückgenommen wird, und
      eine Abgleich-Runde in der Ruhezeit verwirft die Wahl ganz statt halb.
      Am Handy zeigt der Bildschirm nur die Antwort der letzten Wahl; was
      der Speicher nicht nahm, zeigt er so, wie der Speicher es hält, ohne
      Ansage; und er sagt die neue Uhrzeit des anderen Rands, wenn dieser
      anders steht als vorher angezeigt.
      Der Hinweistext unter „Sichtbare Stunden“ sagte noch, ein Beginn nach
      dem Ende zeige den ganzen Tag; er nennt jetzt die Regel. Der Eintrag
      zu `writeDayWindow` in `scripts/scout-unused.keep.json` ist weg.

- [x] **„Zur aktuellen Aufgabe“ wählt in Woche und Monat nur den Tag.**
      In der Tagesansicht stand die Auswahl nach dem Sprung auf der echten
      Aufgabe, in Wochen- und Monatsansicht nur auf ihrem Tag; `Entf` und das
      Kontextmenü wirkten erst nach `Tab`-Suchen auf ihr. Am Telefon landete
      der Fokus gar nicht auf ihr. Aus #310 (2026-12-16).
      ↳ Gebaut 2026-12-17 (Desktop: `selectOnDay` in
      `useEventTabNavigation` wartet auf die Zeile, die Tagesansicht auf
      Tag und Ladeende; Telefon: `jumpFocus.ts`, Fokus des Screenreaders auf
      die Zeile, sie rollt ins Bild, der Pager schweigt einmal; die Woche wird
      genannt, wenn der Sprung in einer anderen landet und Kalenderwochen
      angezeigt werden. DESIGN §15.7.)
- [x] **Vikunja: Abschnitt und übergeordnete Aufgabe scheitern beim
      Bearbeiten stumm.** Nach den Feldern verschiebt Vikunja die Aufgabe in
      ihren Eimer und setzt ihre Eltern-Beziehung nach bestem Können: Scheitert
      das aus anderem Grund als Auslastung (eine volle Spalte, 412, oder ein
      Fehler des Servers), wird es nur protokolliert, und die Zeile zeigt den
      alten Stand ohne ein Wort. Zu entscheiden: ob auch das „nur zum Teil
      gespeichert, ohne den Abschnitt“ sagt. Dabei: Eine volle Spalte (412)
      liest sich heute als Konflikt („der Stand auf dem Server hat sich
      inzwischen geändert“). Aus Prüfrunde 2 von #308 (2026-12-16).
      ↳ Gebaut 2026-12-17 (`update_task` verschiebt den Eimer jetzt
      `strict`: jeder gescheiterte Umzug steht zum Teil, mit Grund;
      `reconcile_parent` gibt den ersten Fehler zurück, wenn danach eine
      andere Eltern-Aufgabe gilt als gewünscht, eine alte zweite hinter der
      richtigen bleibt im Protokoll. Eine volle Spalte ist am Vikunja-Code
      10004 erkannt (`VikunjaError::BucketFull`) und heißt
      `WriteRefusal::SectionFull` („der Abschnitt ist voll, der Anbieter
      lässt dort keine weitere Aufgabe zu“), nicht mehr Konflikt. Tests in
      `tasks.rs`, `api.rs`, `write_refusal.rs`, `writeOutcome.json`,
      `eventWriteError.test.ts`, `movedOriginals.test.ts`,
      `TaskDialog.writeError.test.tsx`; DESIGN, Vikunja-Entwicklerseite,
      Hilfe „Eine Änderung wurde nur zum Teil gespeichert“ und Tutorial
      Abschnitte.)
- [x] **Verschieben, das an einer Unteraufgabe wegen Auslastung abbricht,
      sagt die Auslastung zweimal.** Hielt der Anbieter auch das Original
      fest, sagt der Satz „weil der Anbieter gerade ausgelastet ist“ zweimal,
      und „Verschiebe es nicht noch einmal“ steht neben „versuche den Rest
      später noch einmal“. Gemeint ist zweierlei: das Original nicht noch
      einmal verschieben, die übrigen Unteraufgaben später nachholen; wie,
      sagt der Satz nicht. Aus Prüfrunde 2 von #308 (2026-12-16).
      ↳ Gebaut 2026-12-17 (`moveStoppedSentence` in
      `shared/movedOriginals.ts`: ein Satz sagt die Auslastung einmal, nennt
      die fehlenden Unteraufgaben mit Titel und sagt, was zu tun ist — die
      Aufgabe in der Zielliste öffnen, die fehlenden unter „Unteraufgaben“
      neu anlegen, erst danach das Original löschen; Toni: „Anleitung im
      Satz“. Der Fehler trägt die Titel (`withMovedRows(…, missing)`), beide
      Editoren zählen sie in `subtasksLeft` mit. Tests in
      `movedOriginals.test.ts`, `moveActions.parity.test.ts`,
      `TaskDialog.assignees.test.tsx`; DESIGN „Verschieben abschließen“,
      Hilfe „Nach dem Verschieben steht das Original noch da“.)
- [x] **Abhaken: abgelehnte Aufgabe neben verlorener Antwort verliert den
      Ablehnungsgrund.** Lehnt der Anbieter das Abhaken einer Aufgabe ab
      (etwa fehlende Rechte) und geht bei einer mitgeschriebenen Aufgabe der
      Familie die Antwort verloren, sagt `failureOfWrites` den verlorenen
      Fehler („die Verbindung zum Anbieter ist gescheitert“), nicht die
      Ablehnung: „nichts geändert“ darf es nicht heißen, weil die andere
      Aufgabe angekommen sein kann. Ein Satz, der beides nennt, fehlt.
      Gefunden in Prüfrunde 2 von #309.
      ↳ Gebaut 2026-12-17: `failureOfWrites` gibt für eine Ablehnung neben
      einem Schreiben, das angekommen sein kann, beides zurück
      (`refusedBesideMayStand`); Code und Text sind die des verlorenen, so
      liest jeder Leser „kann angekommen sein“, und die Sätze nennen beides
      („Diese Änderung ist nicht angekommen, denn … Ob eine andere Aufgabe
      darüber oder darunter den neuen Status übernommen hat, ist unklar,
      denn … Prüfe, was angekommen ist.“). Beim Abhaken nur die Ablehnung
      der Aufgabe selbst, beim Tagesstart (`batch`, `undo`) jede. Desktop
      und Handy über shared/. Tests `eventWriteError.test.ts`,
      `errors.test.ts`, `useTaskStatusToggle.sentence.test.tsx`,
      `taskToggle.phone.test.ts`, `DayStartReviewDialog.writeError.test.tsx`,
      `DayStartReviewChecker.test.tsx`; DESIGN „Jeder spätere Fehler zählt
      als zum Teil gespeichert“, Hilfe Fehlerbehebung.
- [x] **Neue Aufgabe aus dem Kalender auf dem gewählten Tag; `Entf` auf
      Aufgaben in den Kalenderansichten.** Toni-Wunsch: `Alt+N`,
      `Alt+Umschalt+N` und der Knopf „Neue Aufgabe“ sollen aus der
      Kalenderansicht den dort gewählten Tag als geplantes Datum eintragen,
      und `Entf` soll dort auch Aufgaben löschen.
      ↳ Gebaut 2026-12-16 (Toni-Wunsch): `selectedCalendarDay` (Tages-,
      Wochen-, Monats-, Agendaansicht; Agenda nach dem gewählten Eintrag;
      Jahresansicht und Backlog-Leiste ohne Tag, Prüfrunde 1),
      `useTaskDeleteRequest` für Aufgaben-, Tages-, Wochen-, Monatsansicht
      und Backlog-Liste (Rückfrage; schreibgeschützte Liste und künftiges
      Vorkommen werden angesagt; geht die letzte Aufgabe der Leiste, bleibt
      der Fokus in ihr, Prüfrunde 2, und kommt eine dazu oder geht die Liste
      mit offener Löschfrage, ebenso, Prüfrunde 3; ist der Auslöser eines
      Dialogs weg, nimmt der Fokus, was sein F6-Bereich markiert,
      Schlussprüfung). DESIGN §15.7, Hilfe Kapitel Aufgaben und
      Tastaturkürzel.
- [x] **Ein späterer Schritt, der aus anderem Grund scheitert, sagt nicht,
      dass ein Teil steht.** Scheitert ein späterer Schritt eines Speicherns
      an etwas anderem als Auslastung (Netz, Rechte, eine Ablehnung),
      nachdem ein früherer angekommen ist, macht `Error::after_landed` daraus
      einen Netzwerkfehler mit dem Namen des Schritts davor; die Oberflächen
      zeigen dessen Text. Zu entscheiden: ob `partly-saved:` für jede Ursache
      gilt oder ein eigener Satz kommt. Aus der Planung von PR 7
      (2026-10-23). Seit #308 hängt daran auch ein Verschieben (Prüfrunde 2
      von #308): Scheitert es an einer Unteraufgabe aus anderem Grund, bleiben
      Editor und Dialog offen, obwohl die Aufgabe schon umgezogen ist; der
      Editor sagt dann „Setze das im Editor erneut“, und erneutes Speichern
      legt eine zweite Kopie an. Scheitert es an Auslastung, sagt der Satz
      die Auslastung zweimal, und „Verschiebe es nicht noch einmal“ steht
      neben „versuche den Rest später noch einmal“. Der Grund im Satz zu
      einer Kopie ohne einen Teil liest sich wie jeder Schreibfehler: eine
      Ablehnung von Vikunja oder Todoist als „auth: …“, eine volle
      Vikunja-Spalte (412) als „der Stand auf dem Server hat sich inzwischen
      geändert“. Und bricht im Editor das Anlegen noch offener Entwürfe ab
      (`makeDrafts`), fehlt der Satz zum Verschieben; am Handy auch, wenn ein
      Entwurf schon angelegt war.
      ↳ Gebaut 2026-12-16 (Toni: „Wie Auslastung“): Jeder Fehler nach dem
      Anlegen zählt als „nur zum Teil gespeichert“, mit der Ursache hinter
      dem Schritt (`partly-saved: assignees auth: …`). Der Satz nennt, bei
      welchem Schritt das Speichern abbrach, wo der Schritt einen Namen hat
      (Personen, Abschnitt, übergeordnete Aufgabe, Mitglieder, übrige
      Unteraufgaben, Farbe), und den Grund in Worten; der Editor schließt,
      nichts bietet ein zweites Speichern an. Jeder Code hat jetzt einen
      Grund in Worten, auch in „Grund: …“ anderer Sätze. Ein fehlgeschlagener
      Entwurf nach einem Verschieben sagt den Satz zum Verschieben zuerst,
      und ein Entwurf, der aus anderem Grund nur zum Teil steht, nennt diesen
      Grund. Prüfrunde 1: Sammel-Schreiben, von denen keines sicher ankam,
      sagen den Fehler, der angekommen sein kann, selbst (nur ein
      ausgelasteter erster Fehler daneben bleibt wie seit 277 „zum Teil
      gespeichert“); Ziehen eines Termins sagt „vielleicht in beiden
      Kalendern“ nur, wo das sein kann. Prüfrunde 2: Was ein anderes Element
      (Familie, Unteraufgaben) nur zum Teil speicherte, steht unter dem
      eigenen Schritt; `status` nennt keinen Teil mehr; Teilnamen als ganze
      Wendungen; keine Klammern in Klammern; ein Lesefehler nach dem
      Verschieben nennt seinen Text. Prüfrunde 3 (Schluss nach der
      Abbruchregel): dasselbe auch, wenn sonst nichts sicher ankam, und für
      die Sammel-Schritte des Tagesstarts (`batch`, `undo`); ein Lesefehler
      nach dem Verschieben kommt mit Code an und sagt sich in Worten,
      Auslastung wieder als Auslastung; „bei der Zuordnung zum Abschnitt“
      statt „beim Einordnen“; die zwei Sätze zu „dieser und folgende“ ohne
      Klammern in Klammern. Offen davon:
      Auslastung doppelt beim Verschieben, Vikunjas stumme Schritte beim
      Bearbeiten (eigene Punkte oben). Tests `eventWriteError.test.ts`,
      `TaskDialog.assignees.test.tsx`, Rust `error.rs`, Vikunja; DESIGN
      „Jeder spätere Fehler zählt als „zum Teil gespeichert““, Hilfe
      „Eine Änderung wurde nur zum Teil gespeichert“.
- [x] **Aufgabe verschieben: das gebliebene Original geht verloren, wenn eine
      Unteraufgabe danach scheitert.** `moveTaskToList` und beide Editoren
      verloren mit dem Fehler einer Unteraufgabe die Zeilen, die schon
      zurückgekommen waren: Ein vom ausgelasteten Anbieter behaltenes
      Original (277) und seit #308 eine Kopie ohne einen Teil blieben
      ungesagt, und erneutes Verschieben legte eine zweite Kopie an. Gefunden
      in der fünften Prüfrunde von #128 (2026-10-24), in Prüfrunde 1 von #308
      wieder.
      ↳ Gebaut 2026-12-16 (#308, Prüfrunde 1): Der Fehler trägt die Zeilen
      (`withMovedRows`), die Oberflächen sagen sie zuerst
      (`movedThenFailedSentence`, Editoren über `movedSoFar`), und das
      behaltene Original heißt dann nur „Verschiebe es nicht noch einmal“,
      weil es die übrigen Unteraufgaben noch hält. Tests
      `moveActions.parity.test.ts` (beide Geräte), `movedOriginals.test.ts`,
      `TaskDialog.assignees.test.tsx`.
- [x] **Verschieben in einen Abschnitt einer anderen Liste landet ohne
      Abschnitt.** Ziehen auf den Kopf eines Abschnitts einer anderen Liste
      und „Verschieben“ mit gewähltem Abschnitt schickten ihn mit, aber wo
      eine Seite bei einem Anbieter liegt, legte der Kern die Kopie immer
      ohne Abschnitt an; die Editoren schickten nach einem Listenwechsel gar
      keinen, auch zwischen zwei lokalen Listen. Aus den Prüfrunden 1 und 2
      von #307 (2026-12-16).
      ↳ Gebaut 2026-12-16: `moved_task` nimmt den Abschnitt mit, beide
      Editoren schicken den gewählten Abschnitt des Ziels, mitgehende
      Unteraufgaben kommen in denselben. Tests `TaskDialog.assignees.test.tsx`
      („moving to another list“), Rust `moves.rs`; DESIGN „Verschieben
      abschließen“, Hilfe Kapitel Aufgaben.
- [x] **Verschieben mit Personen: scheitert der Personen-Schritt, bleibt das
      Original stehen.** Die Kopie stand ohne Personen, Original und
      Unteraufgaben blieben in der alten Liste, und erneutes Speichern legte
      eine zweite Kopie an. Aus Prüfrunde 1 von #307 (2026-12-16).
      ↳ Gebaut 2026-12-16 (Toni: „Verschieben abschließen“): Ein Verschieben
      bittet mit `NewTask::keep_what_landed` um die Kopie, sobald sie steht;
      Vikunja (Personen, Abschnitt, Unteraufgaben-Beziehung) und Todoist
      (Status) geben sie mit `Task::left_out` zurück, das Original geht, und
      `movedSentence` sagt, was fehlt. Tests Vikunja und Todoist
      (`a_moves_copy_…`), `cal-ffi` (Verschieben ohne Personen),
      `movedOriginals.test.ts`, `TaskDialog.assignees.test.tsx`; DESIGN
      „Verschieben abschließen“, Hilfe Kapitel Aufgaben.
- [x] **Verschoben mit Personen, angekommen ohne sie.** (Toni, 2026-12-16)
      Eine Aufgabe aus der lokalen Liste im Editor in eine Vikunja-Liste
      verschoben und im selben Speichern Personen der Vikunja-Liste
      zugewiesen: Gespeichert wurde nur die Verschiebung. Beide Kerne legten
      die Kopie am Ziel mit leerer Personenliste an; der Desktop behielt
      zudem beim Listenwechsel die Personen der alten Liste im Formular.
      ↳ Gebaut 2026-12-16: `host_core::moves::moved_task` baut die Kopie für
      Desktop und Handy und nimmt die Personen mit; der Desktop leert sie
      beim Listenwechsel wie das Handy (Toni: „Leeren wie am Handy“), zurück
      auf einer verlassenen Liste hält das Formular wieder, wen es dort
      hielt (`assigneesLeftOn`, beide Editoren); Unteraufgaben, Ziehen und „Verschieben“ schicken keine
      (`assigneesAfterMove`). Tests `TaskDialog.assignees.test.tsx`,
      `moveActions.parity.test.ts`, `assigneePool.test.ts`, Rust
      `moves.rs` und `cal-ffi` (Verschieben aus der lokalen Liste); DESIGN „Verschieben in eine andere Liste“, Hilfe Kapitel
      Aufgaben.
- [x] **Die Suche am Handy öffnet ein geändertes Vorkommen ohne Frage.**
      Der Desktop fragt für eine Zeile, die der Anbieter für ein einzeln
      geändertes Vorkommen hält (`::rid::`), auch aus der Suche nach dem
      Umfang (`isSeriesOccurrence`). Das Handy öffnet sie aus der Suche
      direkt (`SearchScreen`, nur `eventId`): Zonen, Speichern und
      Einladungswege behandeln sie seit 2g-3b als „Nur diesen Termin“, aber
      der Titel sagt nur „Termin bearbeiten“, und die Zeile „Anwenden auf:
      Nur diesen Termin“ fehlt. Das Feld Wiederholung, das dort bearbeitbar
      stand, ist seit 2g-3e-2 weg (H14 prüft `onlyTheOccurrence`; eine
      Zeile steht für so einen Termin nicht, H18). Die Suche über
      `eventEditScope` öffnen wie der Kalender (2g-3b, Prüfrunde 2).
      ↳ Gebaut 2026-12-16 (R4): `SearchScreen` öffnet über
      `editEventWithScope` mit dem Kalender des Treffers; Test
      `src/state/searchHitScope.phone.test.ts`, Hilfe Kapitel Suche.
- [x] **Zwei Meldungen schicken zu „Zeitzone Beginn“, der dann wartet.**
      (1) Kann das Gerät die Zeitzone einer gespeicherten Serie nicht
      verwenden und ist der Beginn geändert, sagt das Speichern „Wähle eine
      andere Zeitzone“ (`unusableSave`), der Knopf **Zeitzone Beginn** aber
      „Speichere zuerst den geänderten Beginn“. Heraus kommt nur, wer den
      Beginn zurücksetzt; die Hilfe sagt das seit 2f-5, die Meldung noch
      nicht. Wie bei `keepRuleZone.undo` „Setze zuerst den Beginn zurück.“
      anhängen, wo der Beginn wartet (Kern-Refusal `Unusable` + `wait` des
      Beginns). (2) Bekommt eine gespeicherte ganztägige Serie Uhrzeiten in
      einem Kalender, der die Zeitzone des Geräts nicht speichert, fragt das
      Speichern „Trotzdem speichern?“, und **Abbrechen** setzt den Fokus auf
      **Zeitzone Beginn**, der bis zum Speichern wartet (`start_wait`, die
      Serie öffnete ganztägig). Dort sollte die Frage sagen, was hilft
      (auf UTC speichern und danach wählen, oder ein anderer Kalender), und
      Abbrechen nicht auf den wartenden Knopf führen.
      ↳ Gebaut 2026-12-16 (R3): Die Absage sagt „Setze zuerst den Beginn
      zurück, wähle dann eine andere Zeitzone und ändere den Beginn
      danach.“, wo der Beginn wartet, und der wartende Knopf sagt dasselbe;
      „Trotzdem speichern?“ nennt den Weg über **Ganztägig** zu einem
      anderen Kalender, und Abbrechen lässt den Fokus, wo er war
      (DESIGN-event-time-zone.md, „Nach Stufe 3: kleine Reste“).
- [x] **Ganztägige Serien lesen nach einem Zonenwechsel die alte Zone.**
      `localTimeZone` in `shared/recurrence.ts` hält seinen Formatierer für
      die ganze Sitzung, und ein Formatierer legt seine Zone beim Bauen fest.
      Wechselt das Gerät die Zone, während Aperio läuft, liest es Serien von
      ganzen Tagen bis zum Neustart in der alten Zone, und ein Tag kann um
      einen verrutschen. Seit 3.1 liest Aperio die Zone, die ein neuer
      Termin mit Uhrzeit bekommt, frisch (`deviceZoneName`); eine neue
      ganztägige Serie liest sich wie jede andere in der alten Zone. Den
      Formatierer bei einem Zonenwechsel neu bauen, ohne jede Serie auf dem
      Schirm einen bauen zu lassen (48a).
      Fund der Prüfrunde 2 von 3.1 (wf_b46385e4-f37).
      ↳ Gebaut 2026-12-16 (R2): `localTimeZone` baut den Formatierer neu,
      wenn `Date` eine andere Uhr liest, und sonst spätestens nach einer
      Sekunde; diese Neuprüfung nimmt die neue Zone nur, wenn `Date` sie
      auch liest (DESIGN-event-time-zone.md, „Nach Stufe 3: kleine Reste“).
- [x] **Schnell-Hinzufügen lehnt eine übersprungene Uhrzeit nicht ab.**
      Der Editor lehnt 02:30 am Tag der Umstellung auf Sommerzeit ab (H5,
      100a); Schnell-Hinzufügen auf beiden Geräten liest sie über `toIso`
      vorwärts (03:30) und gibt dem Termin seit 3.1 dazu die Zone des Geräts.
      Gleich ablehnen wie der Editor, mit dessen Satz
      (`src/components/QuickAddDialog.tsx`,
      `mobile/src/screens/QuickAddEventModal.tsx`). Fund der Prüfrunde 1 von
      3.1 (wf_5022fb84-be6).
      ↳ Gebaut 2026-12-16 (R1): Beide Schnell-Dialoge lesen die Uhrzeit auf
      der Uhr des neuen Termins (`newEventStart`) und sagen bei einer
      übersprungenen den Satz des Editors (DESIGN-event-time-zone.md, „Nach
      Stufe 3: kleine Reste“).
- [x] **Die Zonen-Definition einer Serie für ihre späteren Jahre bauen.**
      `with_vtimezone` (crates/ical-mapping/src/mapping.rs) baut die
      VTIMEZONE einer Serie für ihr Startjahr (`vtimezone_for`). Hielt die
      Regel der Zone die sechs Jahre danach, schreibt sie diese Jahresregel
      für immer, auch wenn die Zone sie später ändert. Beispiel: Eine
      jährliche Vancouver-Serie ab 2018 steht ab Ende 2026 in jedem
      Kalender, der die Definition liest, eine Stunde daneben, weil Vancouver
      seit 2026 auf -07 bleibt. Das betrifft jedes Speichern einer Serie
      über CalDAV und iCloud, auch mit geänderten Vorkommen in späteren
      Jahren: `update_master` (crates/adapter-caldav/src/events.rs) schreibt
      die Definition aus `with_vtimezone`, und `with_missing_vtimezones`
      behält sie statt der des Servers; das Schreiben eines Vorkommens lässt
      eine Definition, die die Ressource schon hat, stehen. Nur die
      Einladungsdatei spannt die Definition der Serie seit 4e über die Jahre
      aller Blöcke (`with_definitions_spanning`), bis zu dem Jahr, ab dem die
      Wechsel der Zone gleich bleiben (`lasting_rule`). Ebenso schreibt
      `vtimezone_for` einen festen Versatz, wo weder das Startjahr noch das
      Jahr davor die Uhr stellt, auch wenn spätere Jahre es tun: Eine Serie
      in Karachi ab 2000 steht in der Sommerzeit 2002, 2008 und 2009 eine
      Stunde daneben. Weg: die Definition einer Serie in `with_vtimezone`
      wie `vtimezone_spanning` bauen, über die Jahre der Serie, in
      `update_master` über die Jahre aller Blöcke der Ressource
      (`resource_years`); bei einer Serie mit Ende (UNTIL, COUNT) reicht ihr
      letztes Jahr. Gefunden in Prüfrunde 1 von 4e und mit dem Test über
      alle Zonen (DESIGN-event-time-zone.md, „4e ist gebaut“).
      ↳ Gebaut 2026-12-16 (L4): `with_vtimezone` baut die Definition einer
      Serie über `series_years` (Startjahr bis `UNTIL`, höchstens 2100,
      mindestens bis zum Jahr nach dem Start) mit `vtimezone_spanning`;
      `update_master` baut sie über diese
      und die Jahre aller Blöcke (`resource_years`), die Einladungsdatei
      ebenso.

- [x] **Ein Vorkommen einer Serie in einer Zone, die nur der Server
      definiert, lässt sich nicht zum ersten Mal einzeln ändern.** Ein schon
      geändertes Vorkommen geht. `mint_recurrence_id`
      (ical-mapping `mapping.rs`) kennt nur tzdata-Namen und Windows-Ids und
      lehnt mit `unknown-zone` ab, solange der Kopf der Serie beim Server
      noch `DTSTART;TZID=Customized Time Zone` trägt. Seit F5 liest Aperio
      die Serie unter einer tzdata-Zone, und sobald der Kopf einmal
      gespeichert ist, geht es. Abhilfe: die `RECURRENCE-ID` über die
      `VTIMEZONE` derselben Ressource auflösen, wie der Leser es tut. Aus der
      F5-Kartierung (wf_c88c7d40-9db).
      ↳ Gebaut 2026-12-16 (L3): `mint_recurrence_id` bekommt die
      Definitionen der Ressource und liest eine Zone, die nur sie kennen,
      über `ZoneDefinitions::wall_alone`; die doppelte Stunde im Herbst
      lehnt es ab wie bei einer tzdata-Zone. Es prägt nur, wo Aperio die
      Serie wie die Definition legt (`expands_alike`): Eine Definition, die
      keine bekannte Zone fährt, geht nur, wo sie beim ersten Beginn und am
      Vorkommen auf UTC steht; sonst bleibt es bei `unknown-zone`
      (Prüfrunden 1 bis 3).

- [x] **VTIMEZONE-Definitionen: drei Lesefehler** (`zone_definitions.rs`).
      Ein `UNTIL` in der Regel einer Definition steht in UTC, wird aber als
      Ortszeit verglichen; eine Regel wird nur im Jahr davor und im selben
      Jahr gesucht, sodass eine Definition, deren Regel mit `UNTIL` vor Jahren
      endete, den falschen Stand liest; und eine Uhrzeit in der Lücke der
      Frühjahrsumstellung liest mit dem Versatz danach statt davor (RFC 5545
      §3.3.5). Seit F5 entscheidet dieselbe Lesung auch den Namen der Zone.
      Aus der F5-Kartierung.
      ↳ Gebaut 2026-12-16 (L2, `zone_definitions.rs`): `UNTIL` in UTC
      steht auf der Uhr vor dem Wechsel, eine beendete Regel gibt ihren
      letzten Wechsel auch Jahre danach, eine übersprungene Uhrzeit liest
      den Versatz davor; Leseregel 4, jedes CalDAV-Konto liest einmal neu.

- [x] **iCal: `DURATION` statt `DTEND` wird als Länge null gelesen.** RFC 5545
      §3.6.1 erlaubt einem VEVENT `DURATION` an Stelle von `DTEND`. Der
      iCal-Leser (crates/ical-mapping/src/mapping.rs, `resolve_range`) fragt
      nur `get_end()`, das nur `DTEND` liest; ohne `DTEND` endet ein Termin
      mit Uhrzeit bei seinem Beginn. Ein Speichern aus Aperio schreibt dann
      `DTEND` gleich `DTSTART` und verwirft `DURATION`: Die Dauer ist beim
      Server für alle weg. Betrifft CalDAV, iCal-Abos und den Datei-Import.
      Abhilfe: Ende = Beginn + Dauer, Tage und Wochen auf der Uhr der Zone des
      Beginns, Stunden, Minuten und Sekunden als feste Zeit; Test für Lesen
      und Speichern. Gefunden in Prüfrunde 1 von Schritt 3b
      (DESIGN-event-time-zone.md), auf main schon so.
      ↳ Gebaut 2026-12-16 (`end_after` in
      crates/ical-mapping/src/mapping.rs): Tage auf der Uhr der Zone des
      Beginns, der Rest als feste Zeit; ein ganztägiger Termin dauert ganze
      Tage. Speichern schreibt `DTEND` für dieselbe Spanne. Leseregel 3:
      Jedes CalDAV-Konto liest einmal neu.

- [x] **„Diesen und alle folgenden“ an einem einzeln geänderten Termin
      öffnet auf Handy und Desktop verschieden.** Hat ein anderes Programm
      ein Vorkommen einzeln geändert, öffnet das Handy den Rest am Platz der
      Serie mit der Länge der Serie, der Desktop an den Zeiten des geänderten
      Termins. Eine Regel für beide finden (im Kern oder in `shared`), dann
      beide Editoren darauf stellen (Kartierung zu 2g, wf_345daecf-c06).
      Gegenstandslos (Prüfrunde 5 von 3.7b, 2026-12-15): Der Desktop öffnet
      den Rest seit 126 ebenfalls an der Stelle der Serie mit ihrer Länge
      (`occurrenceOfSeries` in `chooseEventEditScope`); nur ein Test, der den
      Editor direkt mit der Zeile öffnete, sah die Zeiten des Termins.
- [x] **Eigene Zone eines Einzeltermins beim Speichern behalten.**
      ↳ Seit 2026-12-01 Stufe 1 von `DESIGN-event-time-zone.md` (Toni: Zone
      jedes Termins, mit Auswahl; die Zone wandert an den Termin). Seit
      2026-12-04 liegt die Zone am Termin (`Event::tzid`, `end_tzid`,
      Migration 0053), vorerst nur bei Serien; die Leser je Anbieter folgen
      (T3, T4, T7). Seit 2026-12-05 reichen die Editoren die Zonen durch (3a),
      und CalDAV, iCal-Abos, Datei-Import und Einladungsdatei lesen und
      schreiben sie für jeden Termin mit Uhrzeit außer geänderten Vorkommen
      (3b, F1); Google und Microsoft 365 ebenso (3c-2), deren geänderte
      Vorkommen (bei Microsoft 365 alle Vorkommen) weiter in `Etc/UTC` bzw.
      `UTC` hinausgehen (F1; bei Google nur bis 4d); Exchange ebenso (3d, `READ_RULE` 9, seit
      2026-12-06); die Gerätekalender auf iPhone und Android ebenso, jedes
      Vorkommen wie einen Einzeltermin (3e, seit 2026-12-06; Android setzt
      nicht mehr bei jedem Speichern `UTC` und nimmt ohne Beweis keine Zone
      weg, A1). Seit 4b reichen die Editoren, das Verschieben, Kopieren
      und Ziehen eines Vorkommens und das Mitziehen bei Gruppen die Zonen
      eines Vorkommens durch, und ein herausgelöstes behält die seiner Serie
      (T9, E6). Seit 4c liest und schreibt CalDAV (mit iCloud, iCal-Abos,
      Datei-Import und Einladungsdatei) die Zonen eines geänderten
      Vorkommens, seit 4d auch Google (eigene Lesemarke, P4). Seit 4e trägt
      es bei Exchange die Zonen seiner Serie, nur zum Lesen (`READ_RULE`
      10); der Schreiber bleibt gesperrt (E11, P3), und eine Ausnahme, die
      Exchange nicht verschieben will, geht in diesen Zonen als Einzeltermin
      hinaus (E6). Die Fehlersuche (de, en) erklärt es je Anbieter. Bei
      Microsoft 365 trägt jedes Vorkommen erst eine Zone, wenn der
      Graph-Adapter Serienköpfe liest („Microsoft 365 zeigt Serien nur als
      einzelne Vorkommen“). Damit war Stufe 1 gebaut; offen blieben die
      Auswahl in den Editoren (Stufe 2) und die übrigen Wege (Stufe 3).
      ↳ Live-Runde F7 bei Exchange gemessen (2026-12-07, `ews-zones` `f7`
      bis `f7d`, vier Läufe, alles bestanden; Ergebnisse in
      DESIGN-event-time-zone.md nach der F7-Liste). Seither fragt Aperio
      vor einem Wechsel nur der Endzone einer Serie nicht mehr, wo
      Exchange beide Ränder unter einer benannten Zone speichert, und
      `ErrorItemSavePropertyError` gilt als Ablehnung des Servers.
      ↳ Stufe 2 entschieden (H1 bis H7, 2026-12-07) und in sieben
      Schritten geplant (DESIGN-event-time-zone.md, „Stufe 2 in sieben
      Schritten“). 2a gebaut: Die Felder eines Formulars tragen eine Uhr
      je Rand; sichtbar ändert sich nichts. 2b gebaut: Die Gerätekalender
      nennen die Zonen ihrer Plattform und sagen, dass ein Speichern dort
      keine Zone nehmen kann; sichtbar nur auf Umwegen (P1 dort). 2c
      gebaut: Microsoft 365 markiert jede Vorkommen-Zeile
      (`zones_read_only`, H4), mit eigener Lesart in seiner Sync-Marke;
      sichtbar ändert sich nichts. 2d in vier Teilen geplant; 2d-1 gebaut:
      Der Kern liest einen gespeicherten Namen an einer Stelle als Uhr und
      urteilt je Rand, ob ein Kalender eine Zone behält; sichtbar ändert
      sich nichts. 2d-2 gebaut: Der Kern beantwortet, wie die Ränder eines
      Formulars öffnen, was es je Rand zeigt und was ein Speichern schreibt;
      noch ohne Tür, sichtbar ändert sich nichts. 2d-3 gebaut: Der Kern
      beantwortet auch, was eine Wahl und ein Umschalten tun (Mitziehen,
      Umzug der Felder, Frage nach der Serie). 2d-4 gebaut: Die Frage hat
      ihre Türen zu WebAssembly und UniFFI, festgenagelt durch
      `eventZoneForm.json`; noch fragt sie niemand. Für 2e und 2f
      entschied Toni H8 bis H10 (2026-12-08): Ein Umschalten geht immer
      durch, Warten und Wochentag-Frage kommen erst beim Speichern. 2e-1
      gebaut: Der Kern antwortet danach (das Speichern nennt die
      ausstehende Uhränderung, „Zeitzone nicht ändern“ ist eine eigene
      Operation, die Liste markiert nach dem Kern). 2e-2 gebaut:
      `shared/eventZoneForm.ts` ist die Hülle um die Tür (auf dem Desktop,
      im Handy und in vitest eingehängt), `shared/zoneEdgeText.ts` hat die
      Wörter je Rand, deutsch und englisch; noch ruft sie kein Editor.
      2f in fünf Teilen; 2f-1 gebaut: Ein Ändern im Gerätekalender schickt
      eine neu genannte Zone in der Schreibweise der Plattform, eine
      gelesene wie gelesen (der Host markiert die Ränder); sichtbar ändert
      sich nichts. 2f-2 gebaut: beide Editoren unsichtbar umgebaut (Felder
      je Rand, ein Zonenwähler mit Titel vom Aufrufer, der Fokus kehrt zum
      auslösenden Knopf zurück, der Rest einer Serie nimmt die Vorgabe des
      Kerns). 2f-3 gebaut: Der Desktop-Editor fragt den Kern; hinter der
      Startzeit steht „Zeitzone Beginn“, hinter der Endzeit „Zeitzone
      Ende“, Umschalten geht durch, das Speichern fragt (H8 bis H10), und
      der Konfliktdialog sagt „Zeitzone Beginn“ und „Zeitzone Ende“. 2f-4
      gebaut: Das Handy ebenso, die Wochentag-Frage beim Speichern auf
      Android im App-Dialog (vier Knöpfe), auf iOS nativ. 2f-5 gebaut: die
      Hilfe „Die Zeitzone eines Termins“, der tote Code der alten Wege ist
      weg; damit ist 2f fertig. In 2g fallen mit `zoneFormView` auch die
      Felder seiner Ansicht, die nur noch Tests lesen, und
      `SeriesZoneForm.chosen`. 2g-2c gebaut: Die ganze Serie aus einem
      Vorkommen gibt der Hülle ihren eigenen Beginn und ob das Vorkommen
      geändert ist, erst wenn die Serie geladen ist, und liest die Serie,
      wie die Antwort sie lässt, auch in `ruleFrame` (Feld Wiederholung,
      sein Satz, das Ende) gemessen an `baselineStart`. Ein geändertes
      Vorkommen erreicht kein Weg bearbeitbar als ganze Serie, auch nach
      2g-2d nicht; käme einer dazu, muss das Formular die Regel der Serie
      halten (DESIGN, Absatz 2g-2c). 2g-2d gebaut: Der Umfang im Feld
      „Anwenden auf“ ist am Desktop ein Umschalten durch den Kern; wer die
      ganze Serie nach einer Antwort verlässt, bekommt Zeiten, Regel und
      Maß von vor der ersten Antwort zurück (`switchEdgeZones`,
      `unanswered`, `timesBack`), ein Satz sagt es (`zoneScopeAnnouncement`).
      Der Desktop liest die alten Wege nicht mehr, außer
      `HELD_BACK_ZONE_VIEW` als Rückfall für unlesbare Zeiten; 2g-4 löscht
      sie nach 2g-3 und gibt diesem Rückfall einen eigenen Platz. 2g-3a bis
      2g-3e-1 gebaut: Das Handy fragt den Kern für jedes Formular, auch für
      den Umfang im Feld „Anwenden auf“ (ein Umschalten wie am Desktop),
      und liest die alten Wege nicht mehr, außer `HELD_BACK_ZONE_VIEW` als
      Rückfall wie der Desktop. 2g-3e-2 gebaut: Unter „Nur diesen Termin“
      ist die Wiederholung auf beiden Geräten eine Zeile zum Lesen (H14,
      H17-H19). 2g-4 gebaut: Die alten Wege in `shared` sind weg, der
      Rückfall heißt `DEVICE_CLOCK_ZONE_VIEW` und steht in
      `eventZoneForm.ts`, die vorläufigen Sätze in Code, Entwickler-Doku und
      Hilfe sind weg. Damit ist Stufe 2 gebaut. Stufe 3 (die übrigen Wege)
      ist entschieden (K1-K7, 2026-12-14; K8 und K9, 2026-12-15) und in
      zehn Schritten geplant („Stufe 3 in zehn Schritten“ in
      DESIGN-event-time-zone.md). 3.1
      gebaut: Schnell-Hinzufügen auf beiden Geräten (auch Magic Tap und
      „+ Neuer Termin“ am Handy) und Siri geben die Zone des Geräts, wie der
      Kern sie für den Kalender nennt; `withCreatedSeriesZone` ist weg.
      3.2 gebaut: Ein auf einen Tag gezogener Termin behält seine Uhrzeit
      in seiner Zone und landet auf dem gezogenen Tag, wo das Gerät ihn dort
      zeigt (K1); eine ganze Serie rückt um die gezogenen Tage auf ihrer Uhr
      (K6), und die Ansage nennt eine auf dem Gerät gewanderte Uhrzeit.
      3.3 gebaut: Der Kern urteilt, welche Zonen eine Zeile in einen
      Kalender mitnimmt und warum er sie ablehnt (`intoCalendar`), nach der
      Regel des Editors. 3.4 gebaut: Kopieren und Verschieben (auf beiden
      Geräten) und Duplizieren (am Desktop) fragen es vor dem Schreiben; ein
      abgelehnter Termin schreibt nichts, der Dialog bleibt offen und sagt
      Zone und Ausweg, Seitenleiste und Strg+D sagen es an (K2); ein Kalender
      ohne Zonen nimmt einen Termin mit Uhrzeit ohne sie (K7). 3.5 gebaut:
      Die Importliste wählt eine Zeile ab, deren Zone der Kalender nicht
      speichern kann, nennt den Grund und importiert den Rest; danach bleibt
      sie offen und nennt die gewählten, die ausblieben, mit den Auswegen
      anderer Kalender oder Zeitzone im Editor (K3). 3.6 gebaut: Der Kern
      nennt beim Mitziehen die Zone jedes Randes eigens, das Ende einer
      Serie zieht als eigene Zone mit (E7), und er urteilt für jede Kopie,
      ob sie die Zonen eines Einzeltermins nehmen kann, wie ihr Editor eine
      Wahl nähme (E12, K4); die Dialoge fragen es seit 3.9a.
      3.7 gebaut: Bei „Diesen und alle folgenden“ ist die Zone wählbar
      (K8, 2026-12-15). 3.7a: `answeredTail` liest den Rest wie
      gespeichert, rückt ihn mit seinen eigenen Löschungen und Zeilen auf
      die gewählte Uhr und plant ihn als ganze Serie. 3.7b: Der Kern gibt
      dem Rest die Wähler der ganzen Serie, beide Editoren fragen am ersten
      Termin des Rests und schreiben ihn als eigene Serie auf der gewählten
      Uhr (ab dem ersten Termin der Serie: die ganze Serie), die 21a-Texte
      sind weg, Hilfe und DESIGN sagen es.
      K10 bis K13 entschieden (2026-12-15): Einzeltermin wie der Termin,
      Serie ohne Termin dort bekommt nichts, ganztägig zu Uhrzeiten auf der
      Zone eines neuen Termins, wo der Kalender die Zone nicht nehmen kann,
      Einzeltermin beim Rest mit deiner Verschiebung. 3.8a gebaut: Der Kern
      urteilt über ein Vorkommen einer Kopie (in der Serie oder
      herausgelöst, K9, E11) und gibt einem Einzeltermin mit neuen
      Uhrzeiten, dessen Kalender die Zone nicht nehmen kann oder der
      herausgelöst wird, die Zone eines neuen Termins (K12).
      3.8b gebaut: `pairedOccurrence` findet das Vorkommen einer Kopie
      (weniger als 12 Stunden daneben), `occurrenceCarryFor` sagt je Kopie,
      was „Nur diesen Termin“ schreibt (an Ort und Stelle, herausgelöst,
      Einzeltermin, nichts).
      3.8c gebaut: `futureCarryFor` sagt je Kopie, was „Diesen und alle
      folgenden“ schreibt; der Rest jeder Kopie wird wie eine ganze Serie
      gefragt (K5, K8), ein Einzeltermin bekommt deine Verschiebung (K13).
      Seit Prüfrunde 1 bekommt eine Kopie, die mit dem Termin ganztägig wird
      oder Uhrzeiten bekommt, dessen neue Zeitpunkte statt eines Tages ab
      Mitternacht, auch im heutigen Dialog.
      3.9a gebaut: Bei „Ganze Serie“ (und einem Einzeltermin) fragen beide
      Editoren jede Kopie vor dem Angebot, wie sie die Zonen des Termins
      nähme; die Dialoge schreiben sie mit und nennen eine Kopie der
      anderen Art einmal (K4), eine, die die Zonen nicht bekommt, mit dem
      Grund, und einen Einzeltermin mit Uhrzeiten auf der Zone eines neuen
      Termins mit dieser Zone (K12).
      3.9b gebaut: Bei „Nur diesen Termin“ bekommt jede Kopie die Änderung
      an ihrem eigenen Vorkommen, in ihrer Serie, wo ihr Kalender geänderte
      Vorkommen hält, sonst herausgelöst; ein Einzeltermin in der Nähe als
      dieser (K10); eine Serie ohne Termin dort wird einmal genannt (K11).
      3.9c gebaut: Eine bei „Nur diesen Termin“ gewählte Zone zieht mit, an
      das Vorkommen jeder Kopie, wo ihr Kalender sie halten kann (K5, E11);
      eine Kopie, die sie nicht bekommt, wird mit dem Grund genannt und
      bekommt die übrigen Änderungen; bekommt der Termin Uhrzeiten, die
      eine herausgelöste oder einzelne Kopie nicht auf seinen Zonen nehmen
      kann, stehen ihre auf der Zone eines neuen Termins (K12).
      3.9d-1 gebaut: Bei „Diesen und alle folgenden“ fragen beide Editoren
      jede Kopie vor dem Angebot, was der Schnitt mit ihr macht; das Angebot
      schneidet jede Kopie mit einem Termin ab dort, nennt eine ohne Termin
      ab dort oder mit einer Regel, die nicht mitwandern kann, einmal und
      ohne Wiederholen, und eine allein geänderte Zone am Ende (E7) oder die
      Zonen eines Rests mit neuen Uhrzeiten (T10, K12) ziehen mit.
      3.9d-2 gebaut: Eine am Rest gewählte Zone am Beginn zieht mit; jede
      Serie als Kopie wechselt ab ihrem eigenen Schnitt auf die neue Zone
      (K5, K8, 143a), eine, deren Kalender sie nicht halten kann, behält
      ihre Zeiten und bekommt nur die Texte, und ein Einzeltermin bekommt
      deine eigene Verschiebung und die übrigen Änderungen, aber nicht die
      Zone (K13).
      3.10 gebaut: Kein vorläufiger Verweis auf Stufe 3 mehr in Code,
      Entwickler-Doku und Hilfe; damit ist Stufe 3 gebaut. Die
      Live-Messungen je Anbieter stehen im Stufenplan von
      DESIGN-event-time-zone.md; Toni startet sie (E8).
- [x] **Wischen bei offener Tastatur: Diagnose-Build auswerten** (Toni,
      2026-11-21, zurückgestellt). Mit offener Tastatur springt VoiceOver nach
      dem letzten sichtbaren Feld in die Tastatur; drei Flächen-Varianten
      halfen nicht. Ursache laut Recherche (wf_4b33d7c5-1ce, dekompiliertes
      UIKit iOS 18.2/26.1): VoiceOver wirft bei offener Tastatur alles
      dahinter Liegende aus der Reihenfolge; Tabellen (Apples Kontakte)
      entgehen dem, weil sie ihre Zeilen selbst aufzählen. Der Diagnose-Build
      (6c79223f, Schalter unter Einstellungen → Protokolle) liegt bereit:
      geordneter Container, Fokus folgt, Tastatur schließt, Drei-Finger aus.
      Gebaut wurde er nicht: das EAS-Kontingent für iOS ist bis 2026-12-01
      verbraucht. Danach bauen (oder auf GitHubs Mac mit `eas build
      --local`), Toni vergleicht, Gewinner fest einbauen, Labor wieder raus.
      ↳ Erledigt (2026-12-01): Build 78 trug das Labor; Toni verglich die
      Schalter mit offener Tastatur. Nur „Fokus folgt“ brachte VoiceOver durch
      das ganze Aufgabenformular, Segment-Umschalter eingeschlossen; der
      geordnete Container scrollte, übersprang aber die nativen
      Segment-Umschalter. „Fokus folgt“ ist jetzt fest eingebaut
      (`modules/a11y-gestures/ios/KeyboardFocusFollower.swift`): Solange
      VoiceOver läuft und die Tastatur offen ist, scrollt die Fläche des
      fokussierten Elements so, dass das nächste über der Tastatur liegt. Das
      Labor ist wieder raus.
- [x] **Feedback-Formular am Handy: bei offener Tastatur nicht bis „Senden“
      wischbar** (Toni, 2026-11-19, Build 72, VoiceOver): Steht der Fokus in
      einem Textfeld und die Tastatur ist offen, erreicht Wischen nach rechts
      den Senden-Knopf nicht; nur Drei-Finger-Blättern hilft. Toni hat es nur
      im Feedback-Formular bemerkt. Es nutzt `FormScrollView`
      (KeyboardAvoidingView mit Polster und ScrollView) wie die Editoren,
      liegt aber als geschobener Bildschirm im Einstellungs-Stapel statt als
      Blatt. Erst am Gerät eingrenzen: dieselbe Probe auf „Signaturen“ und
      „Synchronisation“ (gleicher Stapel, gleiche Hülle) und in einem Editor;
      dann die Ursache (Polsterhöhe, Rahmen der ScrollView unter der
      Tastatur) beheben, nicht nur den Knopf versetzen.
      ↳ Gebaut (2026-11-21): Mit Build 74 traf es auch den Aufgaben-Editor
      (Priorität/Aufwand bei neuer Aufgabe, nur mit offener Tastatur). In
      Blättern rechnete `FormScrollView` den Tastaturabstand ohne den
      Abstand des Blatts vom Bildschirmrand, ein Streifen lag hinter der
      Tastatur; jetzt vom Fensterrand aus. Speichern und Senden sitzen in der
      Kopfzeile (`useActionHeader`).
      ↳ Build 75 (Toni): der Streifen-Fix allein half nicht; hinter dem
      letzten sichtbaren Feld springt VoiceOver in die Tastatur, Apples
      Kontakte scrollt dagegen weiter. Ursache: die verkürzte Fläche legt die
      nächsten Felder auf dem Bildschirm unter das Tastaturfenster. Jetzt wie
      in UIKit: volle Höhe, React Native setzt den verdeckten Teil als
      Einzug (`automaticallyAdjustKeyboardInsets`).
- [x] **iOS mit Xcode 27 bauen, bis April 2027** (Apple-Mail zu Build 72,
      2026-11-17, ITMS-90725): Ab April 2027 nimmt App Store Connect nur
      noch Builds mit dem iOS-27-SDK an. Aperio baut mit dem iOS-26.4-SDK,
      weil EAS für Expo SDK 56 das Bild `sdk-56` (Xcode 26.4) nimmt. Laut
      Expo starten Apps aus einem Xcode-27-Bild auf iOS 27 nur mit dem
      UIKit-Szenen-Lebenszyklus: Unter Expo SDK 57 per
      `ios.enableSceneSupport` in `expo-build-properties`, ab SDK 58 ist
      Xcode 27 der Standard. Also erst Expo SDK heben (57 oder 58), dann
      das Bild. Prüfen, was der Szenen-Lebenszyklus für die eigenen
      App-Delegate-Teile heißt (`AperioBackgroundRefreshSubscriber`,
      Widget-Aktionen, Live-Aktivitäten) und ob `BGTaskScheduler.submit`
      (in iOS 27 veraltet) ersetzt werden muss. Quelle:
      docs.expo.dev/build-reference/infrastructure.
      ↳ Gebaut (Toni, 2026-11-20: direkt auf SDK 58): Expo SDK 58, React
      Native 0.88.1, eigenes Modul für Hintergrundstarts ohne Szene, Links
      einer verbindenden Szene über expo-linking (`getLinkingURL`), der
      0.89-Schutz gegen unterbrochene VoiceOver-Ansagen als Patch, R8 aus,
      Push-Berechtigung über expo-notifications.
      Einzelheiten in mobile/README.md („What the move to SDK 58 brought“).
- [x] **Zonennamen in CalDAV und Microsoft 365 über den Kern auflösen.**
      CalDAV und Microsoft 365 geben gespeicherte Zonennamen weiter direkt an
      `cal_core::Zone::named`, das wie zuvor chrono-tz Groß- und
      Kleinschreibung unterscheidet. Betroffen sind
      crates/ical-mapping/src/mapping.rs (resolve_with_tzid,
      mint_recurrence_id, zoned_datetime über `vtimezone::writable_zone`),
      crates/adapter-caldav/src/tasks.rs (resolve_in_zone),
      crates/ical-mapping/src/vtimezone.rs (writable_zone) und
      crates/adapter-microsoft-graph/src/mapping.rs (to_utc, write_datetime).
      Eine Serie mit „europe/berlin“ wiederholt sich in Aperio nach Berlin,
      wird aber als UTC gelesen bzw. geschrieben. Wie bei Google und EWS über
      `cal_core::zone_of` (bzw. `series_clock_zone`/`canonical_zone`)
      auflösen, mit der kanonischen Zone rechnen und die gespeicherte
      Schreibweise senden; zoned_datetime und vtimezone_for müssen dabei EINE
      Regel behalten. Nie jiffs eigene Suche nehmen: sie kennt `Factory` und
      `Etc/Unknown`. Dazu Tests mit Kleinschreibung, dann
      DESIGN-series-time-zone.md („Risiken“) nachziehen.
- [x] **iCal: RECURRENCE-ID mit Windows-TZID wird abgelehnt.**
      `mint_recurrence_id` (crates/ical-mapping/src/mapping.rs) verlangt einen
      tzdata-Namen und lehnt eine Windows-Kennung mit `UnknownZone` ab,
      obwohl der Leser sie über die CLDR-Tabelle auflöst. Beim Wechsel auf
      jiff bewusst so gelassen (Parität).
- [x] **Microsoft 365: eine Zeit in einer Umstellungslücke lässt den ganzen
      Termin scheitern.** `GraphDateTime::to_utc`
      (crates/adapter-microsoft-graph/src/mapping.rs) meldet für eine Wanduhr
      in einer Lücke oder Überlappung einen Protokollfehler („ambiguous local
      time“), und der ganze Termin fällt aus dem Abruf. Beim Wechsel auf jiff
      bewusst so gelassen (Parität).
- [x] **EWS: Zonenkennung einmal getrimmt, einmal nicht.** `boundary_zone`
      (crates/adapter-ews/src/mapping.rs) gibt die ungetrimmte Kennung an die
      CLDR-Tabelle (`read_windows_zone`), die getrimmte an tzdata
      (`tzdata_own_zone`); `id_names_a_clock` trimmt für beide. Eine Kennung
      mit Leerzeichen kann so die Definition daneben verlieren, ohne dass der
      Leser sie über die Tabelle findet. Beim Wechsel auf jiff bewusst so
      gelassen (Parität).
      ↳ Erledigt (2026-11-30, alle vier): iCal-Abbildung (`named_zone` für
      Leser und `mint_recurrence_id`, `writable_zone`), CalDAV-Aufgaben und
      Microsoft 365 fragen `cal_core::zone_of`; gesendet wird die
      gespeicherte Schreibweise, an Microsoft 365 die von tzdata
      (`cal_core::tzdata_spelling`). `mint_recurrence_id` nimmt
      Windows-Kennungen wie der Leser. Microsoft 365 liest Lücke und
      Überlappung nach RFC 5545. `boundary_zone` und der Serienleser
      (`read_series_zone`, Lese-Regel 8) trimmen die Kennung wie die übrigen;
      an den Grenzen bleibt Exchange bei exakter Schreibweise (236), der
      Serienleser nimmt jede. Je ein
      Test mit Gegenprobe; DESIGN-series-time-zone.md („Risiken“) nachgezogen.
- [x] **iPhone: Fehlerzeilen, die nur Android ansagt.** Das Handy zeigt
      viele Fehler in einer Zeile mit `accessibilityLiveRegion="assertive"`.
      Das gibt es nur auf Android; auf iOS sagt VoiceOver die Zeile nie an,
      wenn nicht daneben `announceForAccessibility` steht (so schon in
      EventGroupModal und EventRsvp). In PR 7 nachgezogen: die
      Verfügbarkeitsprüfung, Erinnerungen und Suche. Offen: die übrigen 28
      Dateien mit einer solchen Zeile (`git grep accessibilityLiveRegion`)
      einzeln prüfen, ob jeder Weg, der die Zeile setzt, auf iOS auch
      ansagt; am besten ein gemeinsamer Baustein (Zeile + iOS-Ansage), den
      jede Fehlerzeile nimmt. Gefunden in der sechsten Prüfrunde von #128
      (2026-10-24), älter als #128.
      ↳ Erledigt (2026-11-30): Zwei Bausteine. `showSaid` (mobile/src/a11y/
      said.ts) setzt eine Zeile und sagt sie auf iOS, jedes Mal; 33 Wege
      gingen bisher still: Ladefehler beim Öffnen (Konten, Kalender, Farben,
      Konflikte, Kontakt, Tagesmarken, Gruppe, Abschnitte, Verschieben,
      Sync, Aufgabe, Mitglieder, Tageslog, Unteraufgaben), Tagesmarken
      anlegen, umbenennen und löschen, einen Klang entfernen und die
      Eingabeprüfungen im Termin-Editor (Titel, Kalender, Datum, Ende vor
      Beginn, Import prüft noch). Folgt ein Fokuswechsel (Aufgaben-Editor
      lädt nicht, Mitglied nach unsicherem Schreiben, Tageslog lädt nicht),
      kommt der Satz 400 ms danach in die Warteschlange (`sayAfterFocusMove`). Suchzeilen sagen nur Ergebnisse für die Eingabe,
      für die gesucht wurde. Die fünf iOS-Ansagen aus PR 7 nehmen ihn
      auch. `SaidText` (mobile/src/components/SaidText.tsx) für abgeleitete
      Zeilen: Trefferzahl der Suche und der Kontakte-Suche, „keine Treffer“,
      Anzahl der Erinnerungen, Mitglieder-Suche, die beiden Sync-Warnungen;
      „Suche läuft …“ bleibt still. Die Regel steht in
      mobile/src/a11y/saidLine.ts mit Test. Statuszeilen, die sich im
      Hintergrund ändern, bleiben auf iOS still (DESIGN 3.6).
- [x] **Antwort auf einen einzelnen Termin einer Serie traf die ganze Serie.**
      Toni öffnete am 2026-11-30 einen Termin einer Exchange-Serie als „nur
      diesen Termin“ und sagte ab; Aperio schickte `DeclineItem` an den
      Serienkopf (die Antwort-Knöpfe nahmen immer `seriesIdOf(event)`),
      Exchange sagte die ganze Serie ab und nahm sie aus dem Kalender.
      ↳ Erledigt (2026-11-30): Die Antwort folgt dem Umfang beim Öffnen
      (`answerTargetId`, `host_core::rsvp::respond`, neuer Plugin-Eintrag
      `respond_to_occurrence`, Standard „nicht unterstützt“, nie die Serie).
      Exchange, Google und CalDAV (mit eigenem Block) antworten dem einen
      Vorkommen; „Diesen und alle folgenden“ zeigt einen Hinweis statt der
      Knöpfe. Desktop und Handy.
- [x] **Ein Schnell-Hinzufügen-Test wackelt unter Last.** Der erste Test in
      `src/components/quickAddOfferCalendar.test.tsx` lief in einem vollen
      vitest-Lauf in seine 15 s, die übrigen neun scheiterten als Folge (die
      Ansicht des ersten blieb stehen); allein und beim nächsten vollen Lauf
      grün. Gesehen in der ersten Prüfrunde von #127 (2026-10-18), älter.
      Wieder in der sechsten Prüfrunde von #128 (2026-10-24), als `cargo test
      --workspace` gleichzeitig lief; dazu lief „says a busy provider in
      words“ in `TaskDialog.writeError.test.tsx` in seine 20 s, und der
      nächste Test fand zwei Titelfelder. Ohne Last beide grün. Abhilfe:
      eine Ansicht, die ein abgebrochener Test stehen lässt, vor dem nächsten
      abräumen, oder die Zeitgrenze an der Last ausrichten.
- [x] **quickAddOfferCalendar-Test wackelt unter Last.** Der Test
      src/components/quickAddOfferCalendar.test.tsx ist seit 15ebdff2
      (2026-10-02) unverändert, ein Fix fehlt. Am 2026-10-03 schlugen 9 Tests
      im Block „quick-add → accept an offer → the editor“ in zwei von drei
      vollen vitest-Läufen fehl, einzeln liefen sie immer durch. Die Tests
      warten nur mit findByRole (Standard-Timeout 1 s). Ursache unter Volllast
      suchen (Timeouts, Timer, geteilter Mock- oder i18n-Zustand aus anderen
      Dateien) und den Test deterministisch machen, ohne die Aussagen
      abzuschwächen. Am 2026-10-11 wieder: neben einem laufenden cargo test 11
      Fehlschläge in quickAddOfferCalendar, EventDialog.prefillRelease und
      TaskDialog.assignees, einzeln alle grün.
      ↳ Erledigt (2026-11-30): Ursache war der erste Test jeder Datei. Er
      lud den ganzen Dialog per `await import()` und zahlte dabei 1 bis 3 s
      Kaltstart innerhalb seiner Zeitgrenze; unter Last lief er hinein, und
      sein verspätetes Rendern landete im nächsten Test (zwei Titelfelder,
      die übrigen neun rot). Gegenprobe: `DialogHost` 16 s langsamer
      geladen, alte Datei „10 failed (10)“, neue grün. Jetzt laden
      quickAddOfferCalendar, EventDialog.prefillRelease, TaskDialog.assignees,
      TaskDialog.writeError, quickAddOfferAnnounce, quickAddToEditor.e2e und
      .release sowie DialogHost.carryFollowUp und .sendChain ihren Dialog oben
      in der Datei, in der Sammelphase ohne Zeitgrenze; der erste Test
      braucht 0,5 statt 3,2 s. Gut 50 weitere Testdateien laden noch im Test;
      wackelt eine davon, dort ebenso vorziehen.
- [x] **Schlüsselbund-Test gelegentlich rot (Ursache unklar).** Der Test
      secrets::tests::round_trip_when_keychain_is_reachable
      (src-tauri/src/secrets.rs:155-177) ist laut Meldung gelegentlich rot:
      Nach dem Überschreiben liest er wieder 'hunter2' statt 'hunter3'. Die
      vermutete Ursache (zwei Tests teilen einen Schlüssel) stimmt nicht:
      Jeder Test nutzt schon eine eigene UUID. Prüfen, ob der Fehler noch
      auftritt (cargo test -p aperio --lib secrets mehrfach unter Last). Wenn
      ja, die echte Ursache in keyring 2.3.3 bzw. im Windows Credential
      Manager suchen, also ein Lesen unmittelbar nach dem Schreiben, das noch
      den alten Wert liefert. Vorschlag vom 2026-09-08; am 2026-10-15 als
      erster aus der vollen Vorschlagsliste gefallen.
      ↳ Erledigt (2026-11-30): Gemessen: Ein Prozess allein 0 von 80 Läufen
      rot, auch unter voller CPU-Last; schreiben mehrere Prozesse zugleich in
      den Windows-Anmeldeinformationsspeicher, gehen Schreibvorgänge
      verloren oder gelöschte Einträge kommen zurück (12 Ströme: 216 von 300
      rot, dazu „Windows error code 8“). Im Gate ist der zweite Schreiber
      vermutlich die laufende Aperio-App. Die Tests wiederholen jetzt jeden
      Schritt, bis er wirkt (höchstens 10-mal), laufen nacheinander und
      räumen ihr Testkonto auch beim Scheitern weg; vorher blieben aus jedem
      roten Lauf Einträge im Speicher liegen (554 gefunden und entfernt).
      Danach 0 von 180 rot; Gegenprobe mit kaputtem `store` rot.
- [x] **Sync-Engine-Tests warten nur eine Sekunde auf die Logdatei.** Der Test
      filename_matches_sync_core_log_file_name_format in
      crates/sync-engine/src/writer.rs:339 wartet nur 1 s (50 x 20 ms) auf die
      Logdatei und war auf windows-latest in CI schon einmal rot. Dieselbe
      1-s-Schleife steht in writer.rs:311, 389, 429 und compactor.rs:1224. Am
      besten ein deterministisches Signal einbauen (EventLogWriter bekommt ein
      awaitbares flush oder shutdown). Sonst die Frist auf mehrere Sekunden
      anheben und den frühen Ausstieg behalten, an allen Stellen gleich. Am
      2026-10-11 schlug compactor.rs:1230
      (compact_now_rotates_writer_and_drops_the_pre_compaction_log) auf
      windows-latest für #123 fehl (Lauf 38102479699).
      ↳ Erledigt (2026-11-30): `EventLogWriter::flush` antwortet über dieselbe
      Warteschlange, sobald alles davor Eingereihte geschrieben ist (`false`,
      wenn der Schreiber stand). Die Tests in writer.rs und compactor.rs und
      `flush_and_read` in host-core (credential_sync, settings_backfill)
      warten darauf statt auf eine Frist; der Merker-Eintrag dort entfällt.
      Gegenprobe: ein `flush`, das nicht wartet, macht 8 Tests rot.
- [x] **Schreibgeschützte Kalender: Entf-Taste und Ziehen in den Ansichten.**
      Editor und Kontextmenü bieten bei einem Kalender, den Aperio nicht
      beschreiben kann, kein Löschen und kein Verschieben mehr. Die Entf-Taste
      auf einem Termin (`requestDelete` in src/components/views/DayView.tsx,
      WeekView.tsx, MonthView.tsx, AgendaView.tsx) und das Verschieben durch
      Ziehen prüfen `read_only` nicht: Der Adapter lehnt ab, und
      `eventWriteErrorMessage` sagt dann unübersetzt „unsupported: iCal feed
      accounts are read-only“. Vorher sagen, dass sich der Kalender nicht
      bearbeiten lässt, und nichts schreiben; dazu dem Fehlercode
      `unsupported` einen übersetzten Satz geben. Handy prüfen (Zeilen haben
      dort schon kein Löschen). Aus Prüfrunde 2 der Leseansicht (2026-11-29).
      ↳ Erledigt (2026-11-30): Entf-Taste in Tag, Woche, Monat und Agenda,
      Strg+D, Ziehen im Raster und auf einen anderen Kalender in der
      Seitenleiste sagen es und schreiben nichts, ebenso das Ablegen auf
      einem solchen Kalender; „Verschieben oder kopieren“ bietet nur Kopieren
      an, in einen beschreibbaren Kalender. Am Handy haben die Zeilen weder
      Löschen noch Verschieben, bieten jetzt aber „Kopieren nach …“ wie der
      Desktop; gibt es keinen beschreibbaren Kalender, sagt der Dialog das.
      `unsupported` sagt in den Termin-Fehlersätzen „Der Anbieter unterstützt
      … nicht“ mit der Erklärung des Anbieters, ebenso bei Meetings (Webex)
      und wo Aufgaben diese Sätze nutzen (Rückgängig, Entwürfe); der Rest
      steht als eigener Punkt offen.
- [x] **rustdoc-Linkwarnungen in host-core.** Öffentliche Doku in
      crates/host-core verlinkt weiter auf private Elemente:
      account_setup.rs:237 → `resolve_oauth_client`, cache/swr.rs:48 →
      `COVERAGE_REFRESH_COOLDOWN_SECS`, logging.rs:40 → `log_files`, db.rs:131
      → `ReadPool` und settings_backfill.rs:14 → `SETTINGS_BACKFILL_VERSION`.
      Dazu kommen ungeklärte Links wie wire.rs:20
      (`PluginManifest::recurrence`) und registry.rs:8 (`Adapter`). Zuletzt
      meldete `cargo doc -p host-core --no-deps` 18 Warnungen. Links auf
      private Ziele zu Codetext machen und ungeklärte Pfade qualifizieren,
      danach die übrigen Crates einzeln mit `cargo doc` prüfen.
      ↳ Erledigt (2026-11-29): `cargo doc --workspace --no-deps` meldet
      0 Warnungen, vorher 158 in 30 Crates. Links auf private Ziele sind
      Codetext, ungeklärte Pfade nennen ihren Crate, veraltete Ziele sind
      berichtigt (etwa `SyncStore::set_pref` statt eines nie vorhandenen
      `set_setting`, `StoreError::InvalidField` statt `RecurrenceError`),
      URLs und spitze Klammern stehen in Codetext. Die CI baut die Doku
      nicht, neue Warnungen fallen also erst beim nächsten `cargo doc` auf.
- [x] **Veraltete Kopien der erzeugten Typen.** `crates/cal-core/bindings`,
      `crates/host-core/bindings` und `crates/plugin-core/bindings` liegen im
      Repo, werden von `cargo xtask ts-types` nicht geschrieben und von der CI
      nicht geprüft; 14 Typen fehlen dort schon. Entfernen oder in die Prüfung
      nehmen. Gefunden bei der Planung von PR 8 (2026-10-18).
      ↳ Erledigt (2026-11-29): die drei Ordner sind gelöscht und in
      .gitignore eingetragen, damit ein lokaler ts-rs-Lauf sie nicht
      zurückbringt. Die geprüften Typen liegen nur in
      shared/generated.
- [x] **act()-Warnungen in Dialogtests.** Der volle Desktop-Lauf (npx vitest
      run) gab auf d92649c1 sechs Warnungen 'not wrapped in act(...)' aus (5x
      EventDialog, 1x QuickAddDialog), und seither hat sie niemand behoben.
      Wahrscheinliche Quelle sind nackte .click()-Aufrufe in
      src/components/EventDialog.reminderDefaults.test.tsx (inzwischen 12) und
      QuickAddDialog.defaults.test.tsx:67. Durch fireEvent.click ersetzen und
      asynchrone Updates mit findBy oder waitFor abwarten, ohne das Verhalten
      der Komponenten zu ändern. Danach mit 'npx vitest run 2>&1 | grep -c
      "not wrapped in act"' belegen, dass die Zahl 0 ist.
      ↳ Erledigt (2026-11-29): der volle Lauf meldet 0. Die meisten
      Warnungen kamen aus TitleSuggestBox: jede neue (oft leere)
      Vorschlagsliste setzte die Markierung auf -1, auch wenn sie dort
      schon stand, und React plante dafür ein Update. Jetzt setzt der
      Effekt sie nur, wenn etwas markiert ist. Dazu drei Tests, die nach
      dem Ende noch warteten (SendInvitationDialog, zweimal
      EventDialog.inviteByFile), warten jetzt in act.
- [x] **Veraltete Verweise auf coreRules.parity.test.ts.** Vier Stellen
      verweisen noch auf das gelöschte `src/wasm/coreRules.parity.test.ts`:
      crates/cal-core-wasm/src/lib.rs:39,
      crates/cal-core-wasm/src/rules.rs:366, .gitignore:69 und DESIGN.md:538.
      Ersetzt wurde der Test durch src/intl/taskPriority.test.ts,
      src/intl/collation.test.ts und die src/intl/*.contract.test.ts. Jeden
      Kommentar so umschreiben, dass er den echten Wächter nennt, oder den
      veralteten Satz streichen. Die Verlaufseinträge in TODO.md bleiben
      stehen.
      ↳ Erledigt (2026-11-29): alle vier Stellen nennen jetzt
      src/test-setup.ts und die Tests in src/intl.
- [x] **Undefiniertes --color-bg-subtle in styles.css.** `--color-bg-subtle`
      ist in src/styles.css weder im hellen noch im dunklen Themenblock
      definiert. Ohne Fallback benutzt wird es in den Zeilen 573 und 577
      (.settings__tab Hover/aktiv), 812 (Log-Block) und 5253
      (.contacts-list__group-badge), mit `transparent` in 2305 und 2462. Diese
      Flächen haben deshalb keinen Hintergrund. Das Token in beiden Themen
      definieren (eine Stufe neben --color-bg, passend zu elevated/panel) oder
      die Stellen auf `--color-bg-elevated` umstellen.
      ↳ Erledigt (2026-11-29): das Token ist in beiden Themen definiert
      (hell #eef0f3, dunkel #262a30) und unter forced-colors `Canvas`.
- [x] **iPhone: schreibgeschützte Termine lassen sich nicht öffnen** (Toni,
      2026-11-23): Ein Termin aus einem nur lesbaren Kalender, etwa einem
      iCal-Abo, öffnet am iPhone beim Antippen nichts; es passiert gar
      nichts, auch keine Ansage. Er sollte sich zum Ansehen öffnen,
      schreibgeschützt, wie eine fremde Einladung (77a). Android noch
      prüfen.
      ↳ Gebaut (2026-11-29): Die Zeilen in Tagesliste und Agenda öffnen
      den Termin (auch Android, dort war es dasselbe), am Desktop ohne Frage
      nach dem Umfang. Beide Editoren zeigen ihn wie eine fremde Einladung:
      Felder nur lesbar, ein Hinweis als erster Halt, kein Löschen; eigene
      Erinnerungen und Farbe bleiben änderbar, Speichern schreibt nichts zum
      Anbieter. Ein Vorkommen öffnet die Serie mit seinen Zeiten.
      ↳ Nach der Prüfung (2026-11-29, Toni: Kalender-Erinnerungen „Nur
      lesbar zeigen“, Gerätekalender „Keine Erinnerungen anbieten“): Die
      Erinnerungen des Kalenders stehen nur lesbar da, eigene sind
      änderbar und dürfen „nach Beginn“ und „vor dem Ende“ sein. Speichern
      prüft keinen Inhalt mehr (Termin ohne Titel), schreibt die Farbe nur
      bei einer Änderung und unter der Id der Zeile, am Handy nie als leere
      Id. Antworten, „Teilnehmer benachrichtigen“, der Einladungsweg und die
      Umfangswahl fehlen. Aus einer Erinnerung und aus der Gruppe (Handy)
      öffnet ein Vorkommen ebenfalls die Serie mit seinen Zeiten. Ein
      Gerätekalender am Handy bietet keine eigenen Erinnerungen an.
- [x] **Farbmenü am Termin-Chip bei einem Vorkommen.** Das Farbmenü am
      Termin-Chip (src/state/useChipContextMenu.ts ~319-336) schreibt bei
      einem Serienvorkommen dessen Zeile samt Beginn und Ende unter der Id des
      Masters. Bei lokalen und farbfähigen CalDAV-Kalendern verschiebt eine
      Farbwahl so die ganze Serie auf das Vorkommen. Korrigieren, sodass nur
      die Farbe geschrieben wird: den Master laden und dessen eigenen Platz
      senden, oder Start/End/AllDay/Recurrence als behalten markieren. Dazu
      ein Vitest, dass eine Farbänderung am Vorkommen den Beginn des Masters
      sendet.
      ↳ Gebaut (2026-11-29): Das Menü lädt die Serie und schreibt sie mit
      nur der neuen Farbe; ist sie nicht lesbar, schreibt es nichts und sagt
      es. Test in useChipContextMenu.writeError.test.tsx.
      ↳ Nach der Prüfung (2026-11-29, Toni: „Serie und dieses Vorkommen“):
      Ein einzeln geändertes Vorkommen bekommt die Farbe zusätzlich selbst,
      damit der benutzte Chip sie zeigt.
- [x] **Zeitzonendaten (tzdata) aktuell halten.** Erledigt am 2026-11-21
      (Toni: „Gleich auf jiff“, „Nur mitgeliefert“, „rrule abzweigen“, POSIX
      „Wie tzdata“, CLDR 49 „Ja, mit Live-Test“). Alle Zonen kommen aus
      crates/cal-zone: jiff 1.0 über die von jiff-tzdb =1.0.0 mitgelieferte
      tzdata 2026f, nie aus dem Betriebssystem; rrule ist als crates/rrule
      abgezweigt, chrono-tz ganz aus dem Build. `cargo xtask tz-list` liest
      die Namen aus jiff-tzdb und `backward`/`etcetera` aus
      crates/cal-core/tzdata (mit sha256 in SOURCE); die Exchange-Tabelle
      kommt aus CLDR release-49 (British Columbia, Alberta, Manitoba Standard
      Time). CI prüft, dass chrono-tz nicht zurückkommt, dass jiff keine
      System-Datenbank liest und nur cal-zone jiff kennt;
      .github/workflows/zone-data-watch.yml meldet wöchentlich neue IANA-,
      jiff-tzdb-, CLDR- und rrule-Stände in einem Issue (IANA vor
      jiff-tzdb als „warten oder Notweg“, ohne roten Lauf).
- [x] **iCal: eine Zeit in einer Umstellungslücke wurde als UTC gelesen.**
      crates/ical-mapping/src/mapping.rs `resolve_with_tzid` las ein
      DTSTART/DTEND/RECURRENCE-ID oder EXDATE mit bekannter TZID in einer
      Lücke oder Überlappung als UTC-Wanduhr (Berlin 25.10.2026 02:30 wurde
      02:30Z). Behoben 2026-11-21 im jiff-Zweig nach der Prüfrunde: die
      Leser nehmen `WallPolicy::Rfc5545` (erste Lesung, Lücke mit dem
      Versatz davor), `mint_recurrence_id` prüft weiter streng.

- [x] **Desktop-Mitzieh-Dialog: Ein Durchlauf nach dem Schließen schließt
      den nächsten Dialog.** In src/components/EventGroupCarryDialog.tsx
      wurde `open.current` nur aus `isOpen` gesetzt, DialogHost entfernt den
      Dialog aber beim Schließen, ohne `isOpen` auf false zu setzen. Ein
      weiterlaufender Durchlauf schrieb weiter Kopien und rief am Ende
      `onClose()` auf, das den inzwischen obersten Dialog schloss. Behoben in
      #127 (dritte Prüfrunde, 34edc8fb): `open.current` wird beim Aushängen
      false, der Durchlauf hört nach der laufenden Kopie auf, sagt eine
      womöglich doppelte Kopie noch an und ruft `onClose` nicht. Ein Test
      schließt den Dialog mitten im Durchlauf.

- [x] **Test: der Mitzieh-Dialog sagt eine Ablehnung als Satz.** Mit #123
      sagt der Desktop-Mitzieh-Dialog eine Schreib-Ablehnung über
      eventWriteErrorMessage als Satz; #124 prüft es: Lehnt Exchange das
      Kürzen beim Teilen einer Kopie ab, weil Vorkommen verloren gingen
      ('exceptions-would-be-lost'), steht der deutsche Satz im Fehlerhinweis,
      nicht das Token, und Aperio fragt nicht. Ein zweiter Test sichert ab,
      dass eine Ablehnung nach dem Ja ein Satz bleibt und nicht noch einmal
      fragt. Das Handy übersetzt über writeErrorMessage.
- [x] **Exchange-Serien mit Zonen-Id „Europe/Berlin“ oder eigener Zone laufen
      in Aperio auf UTC.** Erledigt: „Europe/Berlin“ mit `READ_RULE` 5 (236,
      I6e); eine eigene Zone mit Definition seit 2026-11-09 als die Zone mit
      derselben Uhr, die Gerätezone zuerst, und beim Speichern bleibt die
      Definition, solange die Uhr gleich bleibt (Entscheidung 279,
      `cal_core::zone_with_clock`, `READ_RULE` 6). Eine Kennung ohne
      Definition, die nur die Registry eines Servers kennt, bleibt auf UTC.
      Ursprünglich: Kennt die Windows-Zonentabelle die
      StartTimeZone-Id nicht (eine tzdata-Id wie „Europe/Berlin“, 236, oder
      „Customized Time Zone“ mit Definition, 232), liest Aperio die Serie ohne
      Zone (`recurrence.tzid = None`, mapping.rs, `WindowsZoneRead::Unknown`)
      und zeigt sie auf UTC, im Sommer also eine Stunde daneben. Exchange
      wiederholt sie auf der gespeicherten Zone. Ein Schnitt dort (254) zählt
      das Ende auf dieser Zone, den Schnitt aber aus Aperios UTC-Ansicht: Im
      Sommer bleibt der Schnitttag dann doppelt, wie vor #125. Abhilfe: solche
      Serien beim Lesen auf ihrer gespeicherten Uhr führen (eine tzdata-Id als
      tzid, eine eigene Zone über ihre Definition), dazu ein Adaptertest
      (tzid ohne Zone, gespeichert Berlin oder `w_europe()`, im Winter
      angelegt, im Sommer geschnitten). Gefunden in der ersten Prüfrunde von
      #125 (2026-10-17), älter als #125.
- [x] **Schnitt ab einem geänderten letzten Termin westlich von UTC schreibt
      nichts.** Erledigt mit Stufe 8, Schritt 6 (2026-11-22, 101b): Das
      Ende liest auf der Uhr der Serie, der Schnitt am 5.11. endet davor und
      schreibt sein Ende. Eine Serie täglich 20:00 New York mit Ende 5.11. liest Aperio
      als `UNTIL=20261105T235959Z` zurück und zeigt den 5.11. nicht (255).
      Wurde der 5.11. in Outlook geändert, steht er als eigene Zeile; ein
      Schnitt oder Löschen ab dieser Zeile behält das frühere `UNTIL`
      (`truncateRRuleBefore`), die Regel gilt als unverändert, und der Adapter
      schickt nichts: Der 5.11. bleibt in der alten Serie, ein Teilen legt ihn
      in der neuen ein zweites Mal an. Löst sich mit Stufe 8 (das
      zurückgelesene Enddatum auf der Uhr der Serie lesen); sonst den Schnitt
      sein Ende auch bei behaltener Regel schreiben lassen. Gefunden in der
      ersten Prüfrunde von #125 (2026-10-17), älter als #125.
- [x] **Ältere „ab hier“-Tests zonenunabhängig machen.** Einige ältere
      Editor-Tests schlagen auf Rechnern westlich von UTC-8 fehl (Anchorage,
      Honolulu). Sie tippen feste Daten ('2026-07-07') oder erwarten Tage, die
      in Berlin berechnet sind. Betroffen sind
      src/components/EventDialog.thisAndFuture.test.tsx (Tests in den Zeilen
      250, 425, 535, 579) und
      src/components/EventGroupCarryDialog.future.test.tsx:290. Sie sollen wie
      die neueren Tests auf dayOn() bzw. die Uhr der Maschine umgestellt und
      per PowerShell in sechs Zonen grün geprüft werden. Produktcode bleibt
      unverändert.
      ↳ Erledigt 2026-11-21: fünf Tests in EventDialog.thisAndFuture, zwei in
      EventGroupCarryDialog.future; alle waren Testfehler (sie nahmen an, dass
      07:00Z auf dem Rechner derselbe Tag ist). Grün in acht Zonen von
      Honolulu bis Kiritimati.
- [x] **Tests zum Verschieben ganzer Serien zonenunabhängig machen.** Zwei
      Tests in src/state/moveActions.test.ts schlagen je nach Zeitzone fehl,
      auch auf main: 'a new time of day keeps the days…' (Anchorage, Honolulu,
      Auckland) und 'moves a UTC end bound with a new time of day'
      (Anchorage). Ihre Erwartungen an BYDAY und UNTIL gehen davon aus, dass
      der lokale Tag von 07:00Z gleich dem UTC-Tag ist. Erst mit moveSeries
      (src/state/moveActions.ts) und moveSeriesInstant/movedSeriesUntil
      (shared/recurrence.ts) klären, ob Test oder Code falsch ist. Dann die
      Erwartungen auf die Geräte- bzw. Serienuhr umstellen und die Datei per
      PowerShell in sieben Zonen prüfen.
      ↳ Erledigt 2026-11-21: der Test war falsch, nicht der Code. Eine Serie
      ohne Zone wiederholt sich auf UTC, und moveSeries liest das Verschieben
      auf derselben Uhr; die Erwartungen stehen jetzt auf der Serien-Uhr und
      dem Ablegezeitpunkt. Grün in acht Zonen.
- [x] **„Wiederholt sich nicht“ erreicht Google und Microsoft 365 nicht.**
      Setzt man eine Google- oder Microsoft-365-Serie auf „wiederholt sich
      nicht“, erreicht das den Server nie. Die Serie kommt beim nächsten
      Abgleich zurück, obwohl „aktualisiert“ angesagt wurde. Ursache:
      event_to_body in crates/adapter-google/src/mapping.rs und
      crates/adapter-microsoft-graph/src/mapping.rs lässt recurrence bei None
      weg (skip_serializing_if). Erst recherchieren, welchen Löschwert jede
      API braucht (Google: [] oder null? Graph: null?). Diesen Wert dann nur
      auf Master/Einzeltermin senden (nie beim PATCH eines Vorkommens), wie
      clear_attendees, mit mockito-Tests und Doku.
      ↳ Entscheidung 280 (DESIGN.md): Beide APIs löschen mit `null`
      (dokumentiert, nicht gemessen). `guard_update` setzt
      `clear_recurrence` nur, wenn der gelesene Stand sich wiederholt, die
      Änderung nicht, und dasselbe ETag trägt (Toni, 2026-11-13). Der
      Google-Adapter entfernt danach die geänderten Vorkommen der Serie
      selbst, gefunden über die iCalendar-UID, sobald Googles Antwort keine
      Regel mehr trägt. CalDAV schreibt den Einzeltermin ohne sie (Toni,
      2026-11-13). Der Graph-Teil ruht: Microsoft 365 liest nur einzelne
      Vorkommen, eine Serie steht dort nie als Serie da (Toni, 2026-11-13).

#### Kalenderwoche für Screenreader, Desktop und Handy (früher B15, im Code „calendar-week TODO“) — erledigte Punkte
Gemeldet von Toni am 2026-11-01: Screenreader hören die Kalenderwoche nirgends.
Am Desktop steht sie nur in der Überschrift der Wochenansicht und in den
Zeilenköpfen der Monatsansicht; beide bekommen nie den Fokus, und NVDA liest
die Zeilenköpfe auch beim Zeilenwechsel nicht (Tonis Test: Pfeil runter sagt in
Woche und Monat nur „Samstag, 31. Oktober 2026, 5 Einträge“). Blättern mit
Zurück, Heute, Vor oder Strg+Pfeil ist stumm, solange der Fokus nicht im Raster
liegt. Am Handy hat nur die Wochenansicht die KW; Tag, Monat und Agenda zeigen
sie auch Sehenden nicht.

Entschieden (Toni, 2026-11-01):
- Gesprochen „Kalenderwoche 45“, sichtbar „KW 45“. Englisch „Week 45“.
- In Rastern und Listen nur, wenn die Woche wechselt: Der Name der Tageszelle
  trägt die KW nur, wenn der neue Tag in einer anderen Woche liegt als der
  vorige, nicht bei jedem Termin und nicht bei jedem Tag. Er bleibt bis zum
  nächsten Schritt, damit NVDA die Zelle nach dem Laden nicht neu vorliest.
  Reihenfolge im Namen: Datum, Kalenderwoche, Anzahl, dann die
  Zusammenfassung; auf die Zahl folgt nie ein Punkt, sonst liest die
  Sprachausgabe „sechsundvierzigste“.
- Ein Schalter „Kalenderwochen anzeigen und ansagen“ neben dem Wochenanfang,
  überall gültig, Standard an, auf dem schon synchronisierten
  `view.weekNumbers`. Sichtbares und Gesprochenes schaltet er gemeinsam.
- Abruf am Desktop mit der Taste K („Kalenderwoche 45, 2. bis 8. November
  2026“) und die KW im Datum der Symbolleiste, in jeder Ansicht.
- Jahr nur, wenn die Woche zwei Kalenderjahre berührt: „Kalenderwoche 53 des
  Jahres 2026“, sichtbar „KW 53 (2026)“. Bereiche mit „bis“, nie mit Strich;
  den Satz baut `shared/calendarWeek.ts` einmal für beide Geräte aus der
  Antwort des Kerns.
- Nicht jetzt: Tagesstart-Rückblick, Schnellwahl, Jahresansicht, Widgets.
  Sprung zu KW n später als eigener Bogen.

- [x] **Schritt 0:** Monatsansicht lädt mit Sonntag oder Samstag als
  Wochenanfang die Randtage (#136).
- [x] **Schritt 1:** Die Regel liegt im Kern (`cal_core::calendar_week`),
  Desktop über WebAssembly, Handy über UniFFI, eine Tür in `shared/`, eine
  gemeinsame Vorlage. Die drei Kopien in TypeScript sind weg; sichtbar ändert
  sich nichts.
- [x] **Schritt 2:** Wochenansicht auf beiden Geräten: Rastername und
  Überschrift mit dem ganzen Satz, KW im Zellnamen beim Wochenwechsel
  (`useDayStepCue`), Taste K in Tag, Woche, Monat, Jahr und Agenda, KW im
  Datum der Symbolleiste, der Schalter auf beiden Geräten. Ausgeschaltet fällt
  auch die KW-Spalte der Monatsansicht weg. Am Handy spricht `CalendarPager`
  den Satz über `periodSpoken`, die Überschrift trägt ihn als Namen; Wochenanfang
  und Schalter liest die App beim Start mit, damit der Pager keine korrigierte
  Überschrift ansagt; der Pager sagt in der Woche nur noch an, wenn der Anker
  in eine andere Woche wechselt, nicht, wenn eine Einstellung die Überschrift
  ändert. In der Agenda sagt K die Woche des fokussierten Eintrags. Der
  Desktop übernimmt per Sync geänderte Ansichts-Einstellungen ohne Neustart.
  Tastenliste, Tutorial-Kapitel 10 und `06-views` (beide Sprachen)
  berichtigt; der Abschnitt „Anpassen“ ist aus beiden verschwunden, weil es
  die Einstellung „Tastaturkürzel“ nicht gibt (DESIGN §15.10 plant sie).
- [x] **Schritt 5:** Der Hinweis des Schalters verspricht die Ansage beim
  Wochenwechsel bisher für Tag, Woche und Monat; mit Schritt 5 um die Agenda
  und den Backlog erweitern (beide Sprachen, Desktop und Handy).
- [x] **Schritt 3:** Ansage beim Blättern am Desktop (Symbolleiste, Strg+Pfeil,
  Strg+T), wenn der Fokus nicht im Raster liegt: „Kalenderwoche 46, 9. bis 15.
  November 2026“, in der Tagesansicht das Datum und die KW nur beim
  Wochenwechsel. Am Handy die Tagesansicht. DESIGN Zeile ~239 an das
  tatsächliche Verhalten anpassen. Entschieden (Toni, 2026-11-01):
  - In **allen** Kalenderansichten, nicht nur Woche und Tag: Monat „Dezember
    2026“, Jahr „2027“, Agenda ihr erster Tag. Blättern ist nie stumm.
  - Tagesansicht am Desktop: Liegt der Fokus in der Liste, trägt nach einem
    Tageswechsel der aktive Eintrag vorn das Datum, beim Wochenwechsel auch
    die KW (wie die Wochenzelle, keine zweite Ansage). Ist der Tag leer oder
    liegt der Fokus außerhalb, kommt eine Ansage.
  - Tagesansicht am Handy: die KW nur beim Wochenwechsel in der Ansage beim
    Blättern („Montag, 9. November 2026, Kalenderwoche 46“); die Überschrift
    bleibt das Datum.
  Gebaut: `pageTurn` im Ansichtszustand, `usePageTurnAnnouncement` in allen
  fünf Kalenderansichten (schweigt nur, wenn der Seitenwechsel das
  Fokussierte umbenannt hat, am Bildschirm beurteilt), `useDayStepCue` (aus
  `useWeekChangeCue`) für Woche und Tag, `periodAnnouncement` am
  `CalendarPager`, der Ladehinweis beginnt seine Frist bei jedem neuen
  Zeitraum neu; der Hinweis des Schalters nennt jetzt Woche und Tag.
- [x] **Schritt 4:** Monat: am Desktop Zeilen- und Spaltenköpfe für
  Screenreader ausblenden (der Spaltenkopf hat fest das deutsche
  `aria-label="KW"`), KW im Zellnamen beim Wochenwechsel; am Handy der erste
  Tag jeder Woche in der Monatsliste mit KW. Die Handy-Bildschirme Tag, Monat
  und Agenda lesen dafür den Wochenanfang (heute nur `WeekScreen`).
  Gebaut: Köpfe `aria-hidden`, `useDayStepCue` auch im Monat (Zelle mit KW
  bei ↓, am Zeilenrand und beim Seitenwechsel im Raster), `dayKey` an der
  Tab-Navigation; am Handy `headerWeeks` an `CalendarDayList` aus
  `weekOpenings` (gemeinsame Regel, auch für Schritt 5). Tag und Monat lesen
  den Wochenanfang; die Agenda am Handy folgt mit Schritt 5. Tab in eine
  andere Woche nennt sie in der Tab-Ansage; die Auswahl eines Eintrags fällt
  beim Tageswechsel schon beim Rendern weg (`useEventTabNavigation`), sonst
  hörte man nach einem Seitenwechsel von einem Eintrag aus Monat und Zelle.
  Blättern von außerhalb des Monatsrasters sagt den Monat, nicht die Woche;
  der Hinweis des Schalters sagt es so.
- [x] **Schritt 5:** Agenda auf beiden Geräten (Desktop: bewegliche Regel wie
  im Raster, auch rückwärts; Handy: fester Platz am ersten Kopf einer Woche)
  und die Backlog-Überschriften am Desktop („Diese Woche, Kalenderwoche 45, 3
  Aufgaben“, mit Pluralformen).
  Gebaut: am Desktop hängt der Hinweis am Eintrag (`useDayStepCue` mit dem
  Schlüssel des Termins), die Trenner zeigen die KW, wo eine Woche beginnt;
  am Handy trägt die Überschrift des ersten Tages jeder Woche sie
  (`weekOpenings`); der Backlog über `src/intl/backlogSections.ts`, sichtbar
  „Diese Woche (3) · KW 45“.

#### B16 · Aufräumrunde: alte Zöpfe abschneiden — erledigte Punkte

- [x] **A · Tote Befehle und Brücken.**
  ↳ Gebaut 2026-12-17 (chore/cleanup-a-dead-commands). Weg sind die
  Desktop-Befehle, die keine Oberfläche mehr aufrief: die fünf
  „Verbindung testen“ je Anbieter samt ihren Probe-Helfern (ersetzt durch
  `test_account`), `discover_ews_endpoint` (ersetzt durch die Formular-Aktion
  „discover“), `set_container_name_override` (ersetzt durch
  `rename_container`), `event_meeting` (ersetzt durch
  `inspect_event_meeting`), die vier dünnen Videokonferenz-Befehle,
  `app_info` und das Heilen und Nachziehen privater Erinnerungen (das macht
  der Erinnerungs-Durchlauf selbst). Am Handy acht Brücken ohne Aufrufer
  und ihre Host-Methoden in cal-ffi (`test_account_json`, `discover_json`,
  `get_or_create_ad_hoc_color_label_json`, `event_meeting_json`,
  `logs_dir_path`, `pinned_sftp_host_key` und die zwei Erinnerungs-Türen).
  Die zwei Tests von `discover_json` prüfen jetzt denselben Weg über
  `run_account_action_json`, den das Formular nimmt. Neu:
  `scripts/scout-unused.mjs` (`npm run scout:unused`), die Suche hinter der
  Kartierung, ohne neue Pakete; sie sucht zusätzlich Brücken, die kein JS
  ruft.
- [x] **B · Alter Weg für Sync-Ziele.**
  ↳ Gebaut 2026-12-17 (chore/cleanup-b-typed-sync-path, auf A gestapelt).
  Der Desktop trennt jetzt über `disconnect_sync`, wie das Handy; weg sind
  die getippte `SyncAdapterConfig` mit `build_adapter`, die drei getippten
  Einrichtungs-Befehle (`preview_sync_target`, `accept_remote_dataset`,
  `adopt_local_dataset`), die Dropbox- und Drive-Anmeldung von früher und
  `get_pinned_sftp_host_key`. Am Handy weg: `SyncAdapterConfig`,
  `configureSyncAdapter`, die getippten Einrichtungs-Hüllen, `beginOauth`,
  sechs Brücken und in cal-ffi `preview_sync_target_json`,
  `accept_remote_dataset_json`, `adopt_local_dataset_json`,
  `begin_oauth_json` und `complete_sync_oauth_json`. Ihre Tests prüfen
  jetzt dasselbe über die Formular-Wege (verschlüsselter Beitritt,
  Passwortwechsel, leeres und volles Ziel) und rufen die Anmeldeseite der
  Plugins direkt. Die CSRF-Prüfung der Anmeldung (falscher `state` im
  Rücksprung) prüft jetzt ein Test über `connect_account_json`, den Weg,
  den die Konto-Anmeldung am Handy wirklich nimmt; der Test „kein OAuth-Plugin“
  ging mit seiner Methode. Geblieben, wie die Prüfer sagten:
  `open_sync_plugin`, `HostSyncPlugins`, `connect_err`,
  `probe_activate_and_persist`.
- [x] **C · Übernahme der Sync-Einstellungen von vor August.**
  ↳ Gebaut 2026-12-17 (chore/cleanup-c-legacy-sync-prefs, auf B gestapelt).
  Nichts liest mehr die `sync.adapter.*`-Einstellungen und die sieben alten
  Schlüsselbund-Adressen. Ein Gerät, das seit August nicht lief, verbindet
  sein Sync-Ziel neu; seine Daten bleiben. Die Reste bleiben auf den
  Geräten liegen (Toni: „Liegen lassen“); `dev-secret-export` liest die
  alten Adressen weiter, weil sie auf so einem Gerät die einzige Kopie der
  Zugangsdaten sind. Weg sind `migrate.rs` und `persist.rs`, der alte
  Bauweg (`build`, `build_configured`, `build_for_device`), die alten
  Konstanten, `stored_secret`, das Mitnehmen alter Zugangsdaten in
  `connect` und am Handy `configure_sync_adapter_json` mit
  `ConfigureSyncRequest`, `build_plain_sync_adapter` und
  `persist_sync_config`. Die Formulare schicken die Feldnamen der Plugins,
  das Umbenennen entfiel. Die erlaubten Arten und die Namen neuer Konten
  stehen jetzt in `sync_target/kinds.rs`. `is_fresh_instance` fragt den
  Zeiger. 16 Handy-Tests, die das alte Einrichten nutzten, zeigen jetzt
  über `sync_into_folder` auf den eingebauten Speicher (derselbe Zustand
  wie vorher, darum ohne neue Gegenproben); die 10 Prüftests des alten
  Einstiegs gingen mit ihm, der SFTP-Pin-Test prüft jetzt die Vorschau.
  ↳ Zwei Fehler, die die Prüfer dabei fanden, sind mit behoben. Trennen
  löschte jede Zeile, auf die der Zeiger zeigte: Bei einem Google-Konto als
  Sync-Ziel wären dessen Kalender, Aufgaben und Kontakte mitgegangen; nur
  die fehlende Karte verhinderte es. Und beim eingebauten Speicher scheiterte
  Trennen ganz, sodass der nächste Start wieder synchronisierte. Jetzt
  löscht Trennen (und ein Wechsel im Einrichtungsformular) nur Zeilen,
  die das Ziel und sonst nichts halten: WebDAV, SFTP, FTP, Dropbox und die
  Ordner-Zeilen, die die August-Übernahme neben den eingebauten Speicher
  legte. Der
  eingebaute Speicher bleibt samt Ordner, wer ihn wieder wählt,
  synchronisiert in denselben Ordner. Jedes andere Konto bleibt, auch eine
  `googledrive`-Zeile, die der Google-Adapter als Google-Konto führt. Die
  Sync-Karte zeigt jedes gewählte Konto, auch Google, und die Rückfrage vor
  dem Trennen sagt, ob das Konto bleibt (`removes_account`, die Wahl des
  Textes in `shared/syncDisconnect.ts` für beide Oberflächen).
- [x] **E · EWS-Altlasten.**
  ↳ Gebaut 2026-12-17 (chore/cleanup-e-ews-leftovers, auf C gestapelt).
  Weg ist der alte Leseweg über FindItem und CalendarView (`api::get_events`,
  `soap::find_items_in_range`, `mapping::parse_find_item_response` mit ihren
  vier Tests), den nur seine Tests erreichten; Aperio liest Exchange-Termine
  seit Langem über `SyncFolderItems`. Weg sind auch die zwei abgeschalteten
  Testgeneratoren `live_test_requests` und `live_test_requests_round_3`, die
  die Anfragen fertiger Live-Runden schrieben und sich selbst historisch
  nannten; gemessen wird mit dem eigenen Programm außerhalb des Repos, das
  keine der Funktionen nutzt (geprüft). Die Kommentare, die den alten Weg
  als heutigen beschrieben, und die Entwicklerdoku sind angepasst.
- [x] **F · Code nur für Tests, Zwillinge, Umleitungen.**
  ↳ Gebaut 2026-12-18 (chore/cleanup-f-ts-test-only, auf E gestapelt).
  Weg sind `useGridNavigation` (nie eingebaut), `taskListForest` (seine
  zwei Fälle für verwaiste Listen und Zyklen prüft jetzt `sidebarTree`) und
  `shared/eventTitle.ts`, der TypeScript-Zwilling von `normalized_title`;
  die Tabelle `normalizedTitle.json` bleibt als Beleg der Regel im Kern.
  Weg sind die vier Tagesstart-Hüllen, die niemand rief
  (`hasActionableDescendants`, `filterUntimedToday`,
  `filterDeadlineArrived`, `filterDeadlineCountdown`), und mit ihnen ihre
  vier Fragen im Kern; die Apps fragen die Erinnerungsgruppen nur zusammen
  ab. Die Regeln selbst prüft der Kern weiter Zeile für Zeile, der Test
  der Tagesstart-Prüfung am Desktop fragt jetzt die Gruppen. Weg ist
  `spelledZone` mit der Kern-Frage „spell“; die Schreibweisen-Regel prüfen
  zwei Zeilen über den Standard des Geräts. Weg sind tote Exporte in shared
  (`anyGranted`, `weekdayToken`, `recurrenceSentence`, `sameSlot`,
  `offsetsAreFor`, drei Gruppen-Ids, vier Typ-Aliase, `dayLogIsEmpty`,
  `DEFAULT_REMINDER_CAPABILITIES`, die TypeScript-Kopie von
  `SIGNATURE_MARKER`), drei generierte Typen, die kein TypeScript liest
  (`Calendar`, `TaskList`, `EventZoneAnswer`), und neun Umleitungsdateien
  nach `@aperio/shared` (`rrule`, `taskRecurrence`, `views/taskGrouping`,
  `intl/taskStatus`, `state/taskCascade`, `deadlinePinTargets`,
  `intl/dateKey`, `util/links`, `intl/recurrence`) samt den
  Weiterreichungen in `dayStartReview.ts` und `multiDay.ts`; ihre Importe
  zeigen direkt auf das Paket. Am Desktop und am Handy gingen Kleinigkeiten
  ohne Aufrufer (`resolveContainerColor`, `openColorLabels`, die
  Adapter-Konstanten, `navigateRoot`, `chromeTouch`, das Handy-
  `canSetTaskSpan`, zwei Cache-Rücksetzer und ein ungenutzter Parameter).
  Der offene Punkt, dass `reparent_task_list` die nackte Liste liefert, war
  schon erledigt (beide Oberflächen antworten mit nichts) und ist raus.
  Geblieben, wie die Prüfer sagten: `intl/taskDay.ts`, die
  `shouldFireToday`-Umleitung, `useTaskStatusToggle` und `writeDayWindow`
  am Handy, weil Tests über diese Wege steuern.
- [x] **G · Rust-Kleinkram.**
  ↳ Gebaut 2026-12-18 (chore/cleanup-g-rust-small, auf F gestapelt). Im
  Kern sind der Typ `AdapterSource` und die Traits `Reminderable` und
  `Container` weg, drei ungenutzte Fehler-Konstruktoren und
  `SeriesRewrite::parse_detail`; die Leseregel `read_series_zone` lebt nur
  noch im Test. In den Adaptern gingen Konto-Strukturen, die niemand
  speichert (Google, Graph, Todoist, EWS, Vikunja), Konstruktoren und
  Abfragen ohne Aufrufer (`with_listing_ttl` bis auf CalDAV,
  `current_tokens`, `smoke_test`, `refresh_discovery`, `server_root`,
  `with_client`, die FTPS-Port-Hilfen, die SFTP-Vorschau samt `peek` und
  `forget`) und die `#[allow(dead_code)]`-Platzhalter. Doppeltes ist
  zusammengelegt: ein URL-Kodierer je Crate, ein Zerleger für CalDAV-Ids,
  die XML-Escaper kommen aus quick-xml, die fünf Token-Anfragen nutzen
  `reqwest`s `.form()` statt eigener Kodierer, und die OAuth-Prüfung des
  `state` steht einmal in `plugin_sdk`. In Sync-Engine und Host sind die
  drei leeren Plattform-Traits weg (`SyncBlobStore`, `Clock`,
  `SyncProgressReporter`), drei Listen-Abfragen der Registry, vier
  Cache-Schreiber für Kontakte, `stale_device_latch` und `apply_log_file`.
  Das Sync-Ereignis `credential.cleared` ist weg; es wurde seit seiner
  Einführung im Juni nie gesendet. Die Whitelist verliert vier Schlüssel
  ohne Einstellung (`appearance.darkMode`, `appearance.colorScheme`,
  `view.preferred`, `snooze.options`). Der Desktop löscht den alten
  Registry-Schlüssel `Aperio.Calendar` nicht mehr. Ungenutzte Pakete sind
  raus: cal-ffi `aperio-db` und `rusqlite`, Desktop `anyhow` und `winreg`,
  webdav `tokio` und `serde_json`, ftp und sftp `serde`, webex
  `serde_urlencoded`. Geblieben, wie die Prüfer sagten:
  `step_detail_invited` und `step_detail_why` (Tests anderer Crates),
  `ContainerColor::custom`, `MeetingRemoval::silent` und
  `OwnIdentity::mail_addresses`.
- [x] **H · Reste für ältere Versionen.**
  ↳ Gebaut 2026-12-18 (chore/cleanup-h-compat, auf G gestapelt). Der
  Desktop-Start läuft ohne die vier einmaligen Cache-Reparaturen vom Sommer
  (EWS-Cursor, EWS-Teilnehmer, EWS-Absagen, CardDAV-Kontakte) und ohne die
  zwei Nachhol-Läufe für Konten und lokale Aufgaben; mit ihnen gingen
  `reset_event_sync` und `reset_contacts_sync`. Anders als geplant ist auch
  das Nachschicken der lokalen Listen und Aufgaben beim Anlegen eines neuen
  Datenbestands weg: Seit dem 30. Oktober trägt der Schnappschuss alle
  Listen und Aufgaben, das Handy kam immer ohne aus, und am Desktop brach
  der Schritt mit einer Panik ab („Cannot start a runtime from within a
  runtime“), weil er aus dem asynchronen Befehl heraus `block_on` rief. Ein
  Kern-Test sichert jetzt, dass der Schnappschuss jede lokale Liste und
  Aufgabe trägt. Der Konfliktdialog liest keine Wiederholungen von vor 0.3.0
  mehr, die eine Zone in der Regel trugen. Das Serien-Lesen am Handy kennt
  keine native Bibliothek mehr, die älter ist als die App: Die Anfrage
  trägt nur Kalender und Serie, `readSeriesRows` nimmt keinen Stichtag
  mehr. Das Handy löscht den alten Navigationsschlüssel nicht mehr, und der
  Tagesstart liest die zwei alten Schlummer-Schlüssel nicht mehr.
- [x] **I · Texte, Stile, Doku, Kommentare.**
  ↳ Gebaut 2026-12-18 (chore/cleanup-i-texts, auf H gestapelt). Weg sind 39
  ungenutzte Übersetzungsschlüssel (nicht 54: die Funde zweier Kartierer
  überschnitten sich), 139 Zeilen tote CSS-Regeln, der Platzhalter-Test
  `src/smoke.test.ts`, zehn Windows-Store-Symbole und `64x64.png`, die nichts
  liest, die Startkonfiguration aus der Astro-Vorlage und am Handy alles für
  die Web-Ausgabe (Modul-Stub, Favicon, Skript, Vorlagen-Kommentare). Die
  Handy-README beschreibt die App statt des Piloten, die Hilfe hat keinen
  Abschnitt zu Microsoft To Do mehr, die Entwicklerdoku nennt die heutigen
  Pfade (Datenbank in `crates/aperio-db`, Cache und Ereignisprotokoll in
  `crates/host-core`, das Sync-Werk in `crates/sync-engine`) und Rust 1.90. 89
  wirkungslose `no-console`-Hinweise sind gestrichen (die Regel ist nirgends
  an). Die 21 Kommentare „TODO B15“ heißen jetzt „calendar-week TODO“, weil
  B15 seit dem 15. Dezember das Wiederherstellen ist; der erledigte Abschnitt
  zur Kalenderwoche trägt die Nummer nicht mehr. Überall stehen 12 Plugins
  statt 13, 14 oder 17. Die Vertragstests sagen, dass ihre Regeln im Kern
  antworten, statt dass sie dorthin umziehen werden. `addEventExdate` verlangt
  auf beiden Oberflächen die Kalender-Id, die jeder Aufrufer schon mitgab;
  Desktop-Befehl und Kern raten nicht mehr „lokal“, wenn sie fehlt. Bewusst
  geblieben sind die CI-Filter für `.clippy.toml`, `rust-toolchain*` und
  `public/**`: Es gibt die Dateien nicht, aber wer eine anlegt, soll die
  Prüfungen auslösen.
- [x] **D · Plugin-Schnittstelle in einem Schnitt.**
  ↳ Gebaut 2026-12-18 (chore/cleanup-d-plugin-abi, auf I gestapelt). Die
  Plugin-Schnittstelle ist jetzt Version 5, und nur 5 lädt. Weg sind das
  Basis-Trait `Adapter` mit `authenticate` und `capabilities` (samt
  `AuthToken`, `Credentials` und `Capability` in `cal-core`),
  `CalendarFeature::calendar_color`, `VcAdapter::test_connection` und ihre
  Plätze in den Tabellen; die drei Feature-Traits stehen für sich. Mit ihnen
  gingen 41 `impl Adapter`-Blöcke, 27 `calendar_color`-Methoden, die
  FFI-Hüllen in den Plugins und `call_method_sync`. Weil ein entfernter Platz
  jeden dahinter verschiebt, lädt kein Plugin der Version 3 oder 4 mehr; mit
  Version 3 gingen die aufgeschriebenen Tabellengrößen
  (`ForeignVtable::REVISION_3_SIZE`) und `ABI_VERSION_STRUCT_SIZE`. Die
  Helfer, die nur Tests brauchten, sind wie geplant weg (H8/H9);
  `StringCatalogue::has_fallback` blieb, und ein neuer Test hält jetzt jedes
  mitgelieferte Plugin daran, einen englischen Katalog mitzubringen;
  `HOST_CHANNEL_THROTTLED` blieb als reservierter Wert. Die Webex-Tests prüfen die
  fehlende Anmeldung jetzt über `get_meeting`, und Webex' eigenes
  `meetings::test_connection` heißt `default_site`: Es holt nur noch die
  Standard-Seite für das erste Anlegen. C-Header, Plugin-Doku, DESIGN (samt
  dem Plan für Schreib-Vorgänge, der jetzt Revision 6 braucht) und die 14
  `plugin.json` sagen 5.
- [x] **Behaltene Funde festhalten.**
  ↳ Erledigt 2026-12-19 (chore/cleanup-scout-keep, auf D gestapelt). Nach
  Paket D meldete die Suche 85 Kandidaten; ein Prüf-Workflow
  (wf_c1f39fd5-ad5, vier Prüfer und Gegenprüfer für jeden „tot“) befand 74
  davon für bewusst zu behalten oder nur scheinbar ungenutzt, etwa
  Schlüssel, die der Code zusammensetzt, Pakete, die als Werkzeug, Typen oder
  ESLint-Regeln laufen, die Getter und Builder-Setter des rrule-Forks,
  Test-Hilfen, die nur das Modul selbst anbieten kann, reservierte ABI-Werte
  und begründete `#[allow(dead_code)]`. Elf nannte er tot. Zehn davon sind weg:
  im Cache des Kerns `event_window`, `upsert_event`, `upsert_task_list`,
  `remove_task_list`, `set_sync_state` und `prune_events_outside`, die drei
  einzelnen Webex-Scope-Konstanten (`SCOPES` nennt sie) und `sharp` in der
  Webseite, das Astro selbst als optionale Abhängigkeit mitbringt. Dazu
  gingen `remove_event`, das die Suche wegen `removeEvent` am Handy nicht
  meldete, und das Feld `SyncState::ctag`, das ohne `set_sync_state` niemand
  mehr schrieb. Die Tests füllen den Cache jetzt über eigene Helfer oder die
  echten Schreibwege. `writeDayWindow` am Handy bleibt: Es ist die
  Schreib-Hälfte der fehlenden Handy-Auswahl fürs Tagesfenster (B14). Die
  Suche prüft Übersetzungsschlüssel jetzt auch mit ihrer Pluralendung und
  liest die eingecheckte Liste nie als Code; so bleiben 71 Einträge in
  `scripts/scout-unused.keep.json`, und mit ihr meldet die Suche nichts.

#### B8 · Das macOS-Artefakt ist ein Entwicklungs-Build `[x]` — erledigt
Erledigt 2026-11-09 (#167), wie unten vorgeschlagen: Feature
`custom-protocol` in `src-tauri/Cargo.toml`, beide macOS-`cargo build` mit
`--features aperio/custom-protocol`, und nach jedem Artefakt-Build prüft
`cargo xtask ui-embedded`, dass jede Datei aus `dist/` in der Binärdatei
steckt (Windows, Linux und beide macOS-Architekturen). Der Rot-Beweis in der
CI: Ohne Feature fehlten der macOS-Binärdatei drei der vier Dateien.
Ungetestet bleibt, ob das macOS-Artefakt auf einem Mac startet (kein Mac).

Gefunden bei der Prüfung von #81. `build-artifacts.yml` baut macOS mit
`cargo build --workspace --release` für beide Architekturen und fügt sie mit
`lipo` zusammen, am Tauri-CLI vorbei. Nur das CLI schaltet das Tauri-Feature
`custom-protocol` ein. Ohne es kompiliert Tauri im Entwicklungsmodus: Die
Oberfläche aus `dist/` wird nicht eingebettet, und das Fenster zeigt auf die
`devUrl`. So ein Build zeigt nichts an und prüft auch nie die CSP.
Vorschlag aus der Prüfung:
- In `src-tauri/Cargo.toml` ein Feature `custom-protocol = ["tauri/custom-protocol"]`
  anlegen.
- Beide `cargo build` in `build-artifacts.yml` mit `--features
  aperio/custom-protocol` aufrufen.
- Den Kommentar dort korrigieren.
- Eine CI-Probe ergänzen, dass die Binärdatei die Oberfläche enthält.
Windows und Linux laufen über `npm run tauri -- build` und sind nicht
betroffen.

### 🟡 C. Bewusste Deferrals (dokumentiert, niedrigere Priorität) — erledigt

#### C1 · Task-Recurrence in EWS & Todoist (§9.1) — erledigte Punkte

- [x] EWS: Recurrence lesen/schreiben (aktuell beim Schreiben verworfen, „Phase 6f.2-Follow-up")  
  ↳ Erledigt über die geteilte `<t:Recurrence>`-Maschinerie der Kalenderseite; EWS' fehlendes Jahres-INTERVAL ist als eingeschränkte Recurrence-Capability deklariert, der Editor graut es aus.
#### C2 · Task-Detailpunkte (§9 — geringere Konfidenz, in Agent-Notizen erwähnt) — erledigte Punkte

- [x] Recurrence-Template nach Abschluss generieren (für alle Adapter out of scope)  
  ↳ Ins Gegenteil gedreht: der Spawner läuft für JEDEN Adapter. Zwei Spiegelzweige — Provider kann die Regel nicht → die nächste Instanz wird erzeugt; Provider wiederholt selbst → terminaler Completion-Record, damit die erledigte Runde sichtbar bleibt.
- [x] `role="group"` + `aria-label` an Subtask-Eltern (a11y)  
  ↳ Als echter W3C-Baum gelöst statt als angeklebte Gruppe: role=tree / treeitem / verschachtelte role=group, eingeklappt komplett ausgeblendet statt nur per CSS.

#### C3 · All-Day-Datumsbehandlung in Google / Graph / EWS ✅ erledigt
Alle drei Adapter hatten den UTC-Kalendertag-Bug des CalDAV-Adapters; gefixt auf
die Referenz-Konvention (intern = `[lokale Mitternacht Start, lokale Mitternacht
Tag-nach-Ende)`), mit TZ-agnostischen Tests:
- [x] Google: Schreiben über lokalen Tag (`with_timezone(&Local).date_naive()`), Lesen verankert `date` auf lokale Mitternacht; Read→Write-Round-Trip-Test.
- [x] Microsoft Graph: Schreiben formatiert den lokalen Tag; Lesen nimmt den **Datums-Teil des Wire-Strings** (tz-unabhängig) und verankert lokal; Round-Trip-Test.
- [x] EWS: Schreiben pinnt All-Day-Grenzen auf UTC-Mitternacht des lokalen Tages (Create + Update); Lesen rekonstruiert den gemeinten Tag per **+12 h-Sampling** (robust für jede Zonen-Offset-Quelle in (−12 h, +12 h]) und verankert lokal; Schreib- + Round-Trip-Tests.

### ⚪ D. Geplant / Optional (DESIGN.md §25) — erledigt

- [x] Handy: Entscheidungsdialoge als native System-Pop-ups (`Alert.alert`,
  iOS `UIAlertController` mit eigenem VoiceOver-Ton) statt eigener Modals
  (Toni, 2026-11-28).
  ↳ Erledigt (2026-11-30): Die Frage nach dem Teil einer Serie
  (`showEventScopeDialog`) ist auf dem iPhone ein Pop-up des Systems; Android
  behält den Dialog der App, weil das System dort höchstens drei Knöpfe
  zeigt. Die Benachrichtigen-Auswahl ist aus ihr heraus: Löscht ein
  Organisator ein Vorkommen, fragt Aperio erst den Umfang, dann „Ohne
  Benachrichtigung entfernen“ oder „… absagen & benachrichtigen“ (drei
  Knöpfe, auf beiden Geräten nativ). Das Löschen im Editor eines Vorkommens
  übernimmt dessen Umfang und fragt ihn nicht noch einmal. Auf beiden Geräten
  nativ (`askNative`, `showNativeChoice`): der Umfang beim Löschen einer
  wiederkehrenden Geräte-Erinnerung, der Verlust geänderter Vorkommen
  (Editor, Mitziehen), die Wochentag-Frage einer Zone („Zeitzone nicht
  ändern“ als Abbrechen), der Server-Fingerabdruck (ein geänderter als
  destruktive Frage, `askHostKeyTrust`), Gerät entfernen und den
  gespeicherten Fingerabdruck eines Sync-Ziels verwerfen, der
  Zugriff auf den Gerätekalender (erteilen, Einstellungen öffnen, gesperrt)
  und der Hinweis nach dem Datei-Import. Die Mitzieh-Frage stellt der Editor
  als Pop-up (`carryQuestion`); der Mitzieh-Bildschirm beginnt danach sofort
  und ist nur noch Bericht (DESIGN-event-groups.md, Stufe 2). Eine Aktion aus
  dem Aktionsmenü läuft erst, wenn das Menü zu ist (`ActionsMenu`), damit ihr
  Pop-up nicht mit ihm verschwindet. Formulare und Menüs bleiben eigene
  Dialoge: Einplanen, Einladung verschicken, Sync-Konflikte, Langdruck-Menü,
  Kontoart, Gruppenvorschlag.
  ↳ Nachtrag (2026-12-01, Toni nach Build 78): auch Warten und Hinweise.
  Der „bitte warten“-Dialog (Serie in Schritten, Feedback senden) ist ein
  Pop-up des Systems ohne Knopf in einem eigenen Fenster
  (`modules/wait-alert`, ein Host an der App-Wurzel statt einem je
  Bildschirm; `nativeWaitHost` entscheidet, wann). Der Hinweis nach einem
  Speichern, das nur zum Teil ankam (`CloseOnlyNotice`, sieben Bildschirme),
  ist ein Pop-up mit dem Titel des Bildschirms und „Schließen“; dahinter
  steht nur ein eigenes „Schließen“. Der Datenschutz-Hinweis beim ersten
  Kontakte-Konto hat „Datenschutzerklärung öffnen“ und „Verstanden“, beides
  gilt als gelesen. Beide Hinweise öffnen erst mit der App im Vordergrund
  und entsperrt (`whenAlertCanShow`): Ein Pop-up des Systems liegt über dem
  Deckblatt der App-Sperre. Weiter eigene Dialoge, weil sie Inhalt oder Auswahl
  sind: die Auswahlfelder (Datum, Uhrzeit, Listen, Zeitzone, Signatur,
  Kanal-Bezeichnung, Zu Datum springen), Tagesprotokoll, Tagesstart, der
  Einrichtungs-Assistent und das Deckblatt der App-Sperre.

- [x] Einladung per Datei: Die Frage „Aktualisierung an N Teilnehmer“ nach
  der Änderung eines Vorkommens zählt bei einem Vorkommen mit eigener
  Gästeliste (beim Anbieter gespeichert) dessen Gäste; die Mail geht an die
  der Serie (Prüfrunde 8, niedrig).
- [x] Einladung per Datei: Die Absage einer gelöschten Serie erreicht Gäste
  nur einzelner Vorkommen nicht, die seit 2026-11-29 eine eigene Einladung
  bekommen (DESIGN-invitation-file.md, „Dateien für einzelne Vorkommen“): Die Serie ist nach dem Löschen nicht mehr lesbar, das Angebot
  liest vorher nur den Serienkopf. Vor dem Löschen auch die geänderten
  Vorkommen lesen (wie `invitation_plan`) und ihre Gäste in die Absage
  nehmen.
- [x] Einladung per Datei: „Dieses und alle folgenden löschen“ bietet nur
  die Aktualisierung der Serie an (`deleteThisAndFuture`); Gäste nur eines
  geänderten Vorkommens im abgeschnittenen Teil erfahren nichts, und ihr
  Termin bleibt in ihrem Kalender. Vor dem Schnitt die Vorkommen des Rests
  lesen und ihren Gästen je eine Absage dieses Vorkommens anbieten
  (`MailSend::CancelOccurrence`, über `then`). Aus Prüfrunde 1 der Dateien
  für einzelne Vorkommen (2026-11-29).
- [x] Einladung per Datei: Wer nur aus einem geänderten Vorkommen entfernt
  wird, bekommt keine Absage (`removedGuests` vergleicht nur die Gäste der
  Serie). Eine Absage dieses Vorkommens an ihn anbieten.
  ↳ Erledigt (2026-11-30, alle vier): Die Frage zählt die Gäste der Serie,
  die der Sende-Dialog mit dem Plan liest; hat sich die Zahl seit dem Öffnen
  geändert, sagt der erste Druck die Frage neu, erst der zweite verschickt.
  Löschen einer Serie und „Dieses und alle folgenden“ lesen vorher die
  geänderten Vorkommen wie der Versand (`series_for_invitation`, beim
  Anbieter, wo der Zwischenspeicher nicht ganz ist) und geben sie als
  `gone` mit; scheitert das, sagt der Dialog es (`goneUnread`). Der Kern
  (`MailSend::Cancel/Invite { gone }`) schickt ihren eigenen Gästen im
  selben Versand je eine Absage dieses Vorkommens. Wer nur aus einem
  Vorkommen entfernt wird, bekommt zuerst dessen Absage
  (`occurrenceUpdateOffer` mit Termin), dann die Aktualisierung als eigene
  Fassung der Serie ohne dieses Vorkommen (Toni: „Eigene Serienfassung“,
  `Invitation::leave_out`). Desktop und Handy.
- [x] Einladung per Datei: ein Gast nur eines geänderten Vorkommens bekommt
  heute keine Mail (Prüfrunde 7; die Serien-Datei hätte ihm die ganze Serie
  eingetragen). Ihm gehört eine eigene Datei nur mit diesem Vorkommen
  (`REQUEST` mit `RECURRENCE-ID`, ohne Serienkopf), und der Sende-Dialog
  sollte ihn nennen.
  ↳ Erledigt (2026-11-29, Toni: „Zweite Mail im selben Versand“): je
  Vorkommen eine eigene Datei und Mail nach der an die Serie; der
  Sende-Dialog nennt ihn vorher. Siehe „Dateien für einzelne Vorkommen“ in
  DESIGN-invitation-file.md.
- [x] Einladung per Datei: Absage nur eines Vorkommens als eigene Datei
  (`CANCEL` mit `RECURRENCE-ID`), falls Outlook-Gäste den eigenen Hinweis
  „Vorkommen abgesagt“ vermissen; heute geht die Aktualisierung der Serie
  mit dem `EXDATE`.
  ↳ Erledigt (2026-11-29, Toni: „Absage nur dieses Vorkommens“): statt der
  Aktualisierung der Serie die Absage dieses Vorkommens an seine Gäste.
- [x] Einladung per Datei: Anleitung für Nutzer (deutsch und englisch, als
  Starlight-Paar), sobald Antworten (Stufe 6) und Absagen (Stufe 7) stehen.
  ↳ Erledigt (2026-11-29): „Einladungen selbst verschicken“ im Abschnitt
  Termine der Anleitung (web/src/content/docs, de und en): die Wahl, das
  Verschicken, Ändern und Löschen, die Antworten und ihre Reihenfolge, dazu
  die Fälle, für die Aperio noch nichts anbietet. Der Import-Abschnitt sagt
  nicht mehr, Antworten würden nur genannt.
- [x] Antworten auf Einladungen per Datei zählen in der Lesereihenfolge
  (Prüfrunde 6): Eine ältere Antwortdatei, nach einer neueren geöffnet, oder
  eine Antwort auf eine frühere Fassung (kleinere `SEQUENCE`) überschreibt
  die aktuelle. Lösung: `DTSTAMP` und `SEQUENCE` in `InvitationReply`
  mitführen, je Gast und Vorkommen den zuletzt eingetragenen Stempel halten
  und Älteres als „ältere Antwort, nicht eingetragen“ ablehnen.
  ↳ Erledigt (2026-11-29): wie vorgeschlagen; siehe „Reihenfolge der
  Antworten“ in DESIGN-invitation-file.md. Ohne beide Stempel zählt wie
  bisher die zuletzt geöffnete Antwort.
- [x] Warnsätze vor Sonderfällen durch Ja/Nein-Rückfragen ersetzen (Toni,
  2026-11-28: "solche sätze übersieht man schnell"). Bestandsaufnahme auf
  Desktop und Handy: jeder Hinweissatz, der vor einem Sonderfall warnt (nicht
  reine Auskunft wie „iCloud informiert die Teilnehmer“), wird eine Frage im
  Moment der Handlung.
  ↳ Erledigt (2026-11-30, Toni wählte alle Fälle der Bestandsaufnahme): Je
  Fall eine reine Regel in `shared/` (Frage oder `null`), am Desktop ein
  `ConfirmDialog` mit Fokus auf „Abbrechen“, am Handy ein natives Pop-up
  (`askNative`). Fragen jetzt: Kalender oder Adressbuch löschen (Desktop),
  Meeting entfernen, das auch beim Anbieter gelöscht wird, fremde Einladung
  in einen anderen Kalender verschieben, fremden Startmenü-Eintrag ersetzen,
  einem Sync-Datensatz beitreten, beim Wechsel des Sync-Kontos
  zusammenführen (neu: `preview_sync_account`), Aufgabenzeit in einer Liste
  ohne Uhrzeiten (auch beim Verschieben und Kopieren, ob über den Dialog
  oder durch Ziehen, samt mitwandernder Unteraufgaben; Toni: „gleich mit ins
  Paket“), Speichern mit Erinnerungen, die nicht ankommen, oder einer
  Serie in UTC („Trotzdem speichern?“; Erinnerungen auch beim Verschieben,
  Kopieren, Ziehen und Listen-Import, Toni: „gleich mit ins Paket“),
  Standard-Erinnerungen, die der
  Kalender nicht behält (neu: Fähigkeit `reminders.one_before_start` für
  Exchange und Outlook), Import einer fremden Einladung ohne Teilnehmer,
  eines vorhandenen Termins als Kopie und in einen Kalender, der Doppelte
  nicht erkennt. Die Warnsätze dazu sind entfernt. Kopieren, Verschieben und
  Duplizieren verschicken bei keinem Anbieter Einladungen
  (`send_invitations` aus), darum dort keine Frage; Tests halten das fest.
- [x] iCloud sagt beim Löschen eigener Termine mit Teilnehmern ab:
  Runde 4 von `icloud-invite` (2026-11-28) brachte die Absage für V2 binnen
  Sekunden; in M1 kam sie vermutlich nur verspätet an (eM Client holte das
  Exchange-Konto verzögert ab).

---

## ✅ Bestätigt umgesetzt (keine Lücke — vom Audit adversarial verifiziert)

Damit klar ist, was *nicht* offen ist und nicht erneut untersucht werden muss:
Views day/week/month/year/agenda + Task-View · Event-Formular, Teilnehmer,
Free/Busy, RSVP, Quick-Add · Farb-Labels inkl. Per-Event-Color-Capability-Gate ·
Aufgaben-Datenmodell, Backlog, verpasste-Aufgaben-Review, Subtasks, Sektionen ·
Kontakte/CardDAV inkl. Geburtstagskalender · Feiertage (iCal-Abo) · Volltextsuche
(FTS5) + Filter · Adapter-Matrix (CalDAV, iCal, Google, Microsoft Graph, EWS,
Vikunja, Todoist, lokal) · Sync-Kern: Event-Log, Snapshot, Kompaktierung, E2E
(+ Credential-Sync), Konfliktauflösung, Sync-Trigger, Statusanzeige, Stale-Device-
Recovery, Onboarding, feldweises Merge · Plugin-System (ABI, Manager, SDK,
bundled/community, enable/disable/uninstall) · Build/Release (CI, Portable-Binary,
17 Plugins, universal macOS) · Doku (vier mdBooks).

---

*Erzeugt aus einem Multi-Agent-Audit (DESIGN.md ↔ Code ↔ Commits). Beim Abhaken
bitte den jeweiligen DESIGN.md-Abschnitt mitpflegen, falls sich die Spezifikation
ändert.*
