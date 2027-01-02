# Kern und Oberflächen

**Stand:** 2026-12-31. Richtung von Toni am 2026-12-28; die Stufen 0 bis 6 sind gebaut, Stufe 7, das reMarkable, läuft (§4.4).

## 1. Ziel

Alles, was Aperio entscheidet, steht im Kern. Eine Oberfläche zeichnet, liest Eingaben, führt den Fokus und spricht. Dann kann jede Oberfläche in einem eigenen Repository liegen: zuerst das Handy, dann der Desktop, danach kommt eine für das reMarkable dazu.

Tonis Entscheidungen (2026-12-28):

- Aus dem Mono-Repo wird ein Projekt aus mehreren Repositories, alle unter Tonis Kontrolle. Wie viele Pull Requests eine Änderung dann braucht, ist kein Argument.
- Desktop und Handy ziehen aus, sobald der Kern die ganze Logik hat.
- Das reMarkable beginnt erst, wenn alles im Kern ist.
- Die Repositories liegen unter `aperio-cal`: `aperio-cal/mobile`, `aperio-cal/desktop`, später `aperio-cal/remarkable`, und je eines für jeden Adapter (`aperio-cal/ews`, `aperio-cal/google` und so weiter) (2026-12-29).

Früher entschieden und weiter gültig: `cal-core` ist der Kern für alles, was eine Oberfläche ohne Warten fragt; `host-core` hält Datenbank, Abgleich, Adapter und Abläufe. Der Kern antwortet mit Textschlüsseln und Werten, nie mit fertigen Sätzen, und liest weder Uhr noch Gerätezone (DESIGN.md §4.5). Zeichen, Fokus, Sprache und Anordnung bleiben bei jeder Oberfläche.

## 2. Was heute draußen steht

Vermessen am 2026-12-28 (sechs Kartierungen, jede gegengeprüft):

- **Lesen:** das Ausrollen von Serien (`shared/recurrence.ts` mit rrule.js; seit 2-1 `cal_core::expansion`), das Kalenderfenster mit Gruppen und Dubletten (seit 2-2 `cal_core::calendar_window`), Farben, Sichtbarkeit und Auswahl, die Zeitpläne für Abgleich und Erinnerungen am Desktop (`desktop/src-tauri`), die Seitenleiste, die Stundenraster-Rechnung, die Gruppen (`cal_core::grouping`) und die Sätze zu ausstehenden Änderungen (`host_core::pending_words`).
- **Schreiben:** die Abläufe von Speichern, Teilen einer Serie, Verschieben, Kopieren, Löschen, Gruppen-Übertrag, Import und Tagesstart, samt ihren Rückfragen und Fehlersätzen. Desktop und Handy haben sie je einmal gebaut.
- **Formulare:** Aufgabe, Termin, Kontakt, Konto.
- **Der Host des Handys** steckte in `cal-ffi`, der des Desktops in `desktop/src-tauri/src/commands`. Beide riefen `host-core`, jeder mit eigener Verdrahtung.

## 3. Die Türen

### 3.1 Regeln ohne Warten (Stufe 1-1)

Ein Aufruf für alle Regeln: `cal_core::call_rule(name, argumente)` nimmt den Namen einer Regel und ihre Argumente als JSON-Liste und antwortet mit JSON. Die Tabelle in `cal_core::rule_call` nennt jede Regel mit Argumenten und Antwort; `cargo xtask ts-types` macht daraus `shared/generated/CoreRules.ts`. TypeScript fragt mit `coreRule('day_offers', …)`, und ein falscher Name oder ein falsches Argument ist ein Typfehler.

- WebAssembly (`cal-core-wasm`) und die Handy-Brücke (`cal-ffi`, Swift, Kotlin) haben dafür je eine Funktion. Daneben stehen nur `compareNames` und `compareTitles`: Eine Sortierung fragt sie sehr oft, da lohnt kein JSON.
- Jede Oberfläche setzt ihre Tür beim Start (`installCore` in `shared/core.ts`). Ohne Tür schlägt jede Frage laut fehl.
- Eine Oberfläche in Rust ruft die Funktionen selbst.

### 3.2 Aufrufe mit Warten (Stufe 1-2 und 1-4)

- Der `Host` steht in einer eigenen Kiste, `crates/aperio-host`, ohne UniFFI und ohne Tauri. Er läuft auf der Laufzeit, in der er geöffnet wird, und bekommt den Geräte-Kalender danach. Er linkt keine Adapter: Eine gefüllte Plugin-Verwaltung kommt von außen.
- Auch er wird mit Namen und JSON gerufen: ein Objekt mit benannten Argumenten hinein, die Antwort oder ein Fehler mit Code und Meldung heraus. Weil auch der Fehler eine Antwort ist, geht unterwegs keiner verloren (Expo verwirft auf dem iPhone den Code eines geworfenen Fehlers). Eine Tabelle je Bereich nennt jeden Aufruf unter dem Namen, den der Desktop schon benutzt, und dazu die Spur, in die er gehört (`CallLane`), damit das Handy ihn auf die richtige Warteschlange legt.
- Aus den Tabellen entsteht `shared/generated/HostCalls.ts`. TypeScript ruft mit `hostCall('get_tasks', { list_id })`; ein falscher Name oder ein falsches Argument ist ein Typfehler. Jede Oberfläche setzt ihre Tür beim Start (`installHost` in `shared/hostCall.ts`).
- Die beiden nativen Module des Handys haben dafür je eine Funktion, `hostCall`. Daneben steht nur, was das Handy selbst tut: Widget, Live-Aktivitäten, Mitteilungen, Dateien und Links, die die App öffnen, und die Zeit im Hintergrund.
- Der Desktop hat dafür einen einzigen Tauri-Befehl, `host_call`, und ein einziges Tauri-Ereignis, `host-event`. Eigene Befehle hat er nur für das, was nur er tut: Fenster, Infobereich, Töne, Dateien, Plugins und die Anmeldung im Browser. Von den Erinnerungen hat er nur die Glocke (3.17).

### 3.3 Ereignisse (Stufe 1-3)

Was sich ohne Frage ändert, erzählt der Host in einem Strom: `HostEvent` nennt die Art und was dazugehört, und eine Oberfläche gibt ihm einen einzigen Beobachter (`HostObserver`).

- `cargo xtask ts-types` macht daraus `shared/generated/HostEvent.ts`. In TypeScript reicht die Oberfläche jedes Ereignis einmal weiter (`hostTold` in `shared/hostEvents.ts`), und wer etwas davon zeigt, hört mit `onHostEvent('cache_updated', …)` nur auf seine Art.
- Die Uhr der Abgleichrunden steht im Host (3.22).
- Wer Erinnerungen plant, bekommt dazu `WriteNotice`: Es sagt, welche Aufgabe oder welcher Kalender geschrieben wurde. Was sich beim Anbieter geändert hat, steht nur im Strom (`cache_updated`).

### 3.4 Sätze (Stufe 1-5)

Eine Meldung (`cal_core::Message`) ist eine Folge von Sätzen: je ein Textschlüssel mit Werten oder Worte, die niemand übersetzt, etwa die eines Anbieters. Ein Wert ist Text, eine Anzahl, ein Tag, ein Zeitpunkt oder selbst eine Meldung, etwa der Grund in einem Satz.

- Welcher Fehler welchen Satz bekommt, entscheidet der Kern (`cal_core::failure_words`): beim Schreiben, beim Lesen, als Grund im Satz des Aufrufers und als Verlust, nach dem gefragt wird.
- TypeScript macht mit `say(meldung, t, sprache)` (`shared/say.ts`) Worte daraus, Rust mit `Texts::say` aus denselben Sprachdateien. So spricht der Desktop, wenn eine Erinnerung klingelt und das Fenster zu ist; so wird auch der reMarkable sprechen. Monatsnamen und Datumsformen, die TypeScript von `Intl` nimmt, stehen dafür unter `dates` in den Sprachdateien.
- Die Tests im Kern lesen die echten Sprachdateien. Ein Schlüssel ohne Text oder ein Wert ohne Platz im Satz fällt dort auf.

### 3.5 Rückfragen (Stufe 1-6)

Ein Ablauf antwortet mit einem von vieren: eine Frage, nichts mehr zu fragen, abgelehnt oder fertig (`Step` in `cal_core::question`). Eine Frage trägt ihren Namen, den Satz und ihre Antworten als Meldungen (§3.4), und welche davon löscht. Der Kern merkt sich nichts: Die Oberfläche zeigt die Frage und ruft denselben Aufruf noch einmal, mit einer Antwort mehr. Ist nichts mehr zu fragen (`ready`), nimmt sie die letzte Frage weg und ruft ein letztes Mal, mit `go`: Erst jetzt wird geschrieben, und das kann beim Anbieter dauern. Wer eine Frage abbricht, hat nichts geändert. Zwischen zwei Fragen bleibt die beantwortete stehen, sonst fiele der Fokus auf die Ansicht dahinter. In TypeScript macht das `through` (`shared/steps.ts`), der Desktop zeigt `QuestionDialog`, das Handy ein natives Fenster.

Das Löschen eines Termins ist der erste solche Ablauf (`remove_event`, `host_core::event_removal`). Es fragt, wie viel einer Serie gehen soll, ob die Gäste davon hören, ob das Online-Meeting mitgeht, und wo sonst nichts gefragt wurde, ob du sicher bist. Danach sagt es, was geworden ist, und nennt die Mail, die den Gästen angeboten wird.

Manche Frage entsteht erst aus der Ablehnung eines Schreibens; dann muss die Antwort auch tragen, was schon gespeichert ist. Das kommt mit dem Speichern in Stufe 3.

### 3.6 Das Kalenderfenster (Stufe 2-2)

Eine Ansicht fragt einmal für alle ihre Kalender: `calendar_window(calendar_ids, list_ids, start, end, device, language)`. Die Antwort nennt die gelesenen Termine, die daraus ausgerollten Vorkommen mit den Tagen, die sie belegen, die Gruppen und je Tag die fertigen Zeilen: was gezeigt wird, wofür eine Zeile steht, der wievielte Tag eines längeren Termins es ist und von welcher bis zu welcher Minute er an diesem Tag geht. In TypeScript macht `calendarView` (`shared/calendarWindow.ts`) daraus Zeilen; der Desktop liest sie über `useCalendarView`.

- Gefaltet und um doppelte Meetings bereinigt wird je Tag: Ein Meeting fehlt nur an dem Tag, an dem sein Termin steht.
- Minuten sind die der Uhr, nicht die seit Mitternacht vergangenen: Am Tag der Zeitumstellung steht ein Termin im Raster bei seiner Stunde.
- Ein Kalender, der sich nicht lesen lässt, hält die anderen nicht auf. Läuft sein Konto gerade nicht, zeigt er, was er zuletzt hatte.
- Was für die gezeigten Tage noch nie gelesen wurde, sagt ein Satz über der Ansicht (`unread`, 2027-01-01): Ein leerer Tag heißt sonst „keine Termine“, obwohl Aperio es nicht weiß, etwa ohne Verbindung oder in einer Wartezeit des Anbieters. Er erscheint erst nach einer Sekunde, denn meist ist das Lesen vorher fertig, und geht, sobald alle gelesen sind, auch wenn nichts darin steht.
- Ein Meeting und sein Termin werden beim Lesen gruppiert, einmal für alle Oberflächen (`host_core::meeting_groups`).
- Dieselbe Antwort nennt auch die Aufgaben der Tage aus den gefragten Listen (Stufe 2-21, `cal_core::tasks_in_view`): je Tag in ihrer Reihenfolge, mit Uhrzeit, ob sie an diesem Tag fällig sind, ob es ein kommender Turnus ist, und dazu einmal je Aufgabe, wie viele ihrer Teilaufgaben erledigt sind und wozu sie gehört. Agenda und Jahr zeigen keine Aufgaben und nennen keine Listen.
- Welche Listen ihre erledigten Aufgaben im Kalender behalten, ist eine Einstellung (`finishedInCalendar`), die mit abgeglichen wird.
- Aufgaben anderer zeigt der Kalender nicht. Wer du bei einem Konto bist, weiß der Host meist schon; sonst zeigt er erst alle Aufgaben, fragt dahinter nach und erzählt, dass die Liste jetzt anders aussieht.

### 3.7 Tage und Raster (Stufe 2-3)

Welche Tage eine Ansicht zeigt, welche danach kommen und welche Tage beim Planen mit Namen angeboten werden, sagt der Kern (`view_days`, `other_period`, `day_offers` in `cal_core::view_days`). Er sagt auch, wo ein Termin oder eine Aufgabe im Stundenraster steht und auf welche Minute etwas fällt, das dort losgelassen wird (`day_grid`, `drop_minute` in `cal_core::day_grid`).

- Plätze sind Anteile der gezeigten Stunden. Was ein Anteil in Punkten ist, wie hoch ein kurzer Termin mindestens wird und wie Spalten gezeichnet werden, bleibt bei der Oberfläche.
- Der Kern liest keine Uhr: „heute“ gibt ihm die Oberfläche.

### 3.8 Check-in (Stufe 2-4)

Was ein Tag an Check-in-Punkten hat, liest die Oberfläche als fertige Notiz: die Zeichen fürs Auge und den Satz für die Überschrift (`day_notes`, Regel `cal_core::day_note`). Sie schickt einzelne Häkchen (`mark_day`) und neue Plätze (`move_day_marker`), nie den ganzen Tag oder die ganze Liste. So überschreibt sie nichts, was inzwischen von einem anderen Gerät kam.

- Jede Änderung meldet der Gastgeber mit `HostEvent::DayMarkers`, auch eine von hier. Eigene Signale der Oberflächen gibt es dafür nicht mehr.
- `OpenDay` in `shared/dayMarkers.ts` zeigt ein Häkchen sofort und nimmt es zurück, wenn es nicht gespeichert werden konnte.

### 3.9 Was als Nächstes kommt (Stufe 2-5)

Für Flächen außerhalb der Ansichten antwortet der Kern fertig: `upcoming_items` nennt die nächsten Termine und Aufgaben (Widget), `left_today` zählt, was heute noch ansteht (Zahl am App-Symbol). Die Regel steht in `cal_core::upcoming`.

- Ein Widget zeichnet Stunden später, ohne Aperio zu fragen. Jeder Eintrag trägt deshalb, bis wann er gilt (`until`) und welchen Platz er unter gleichzeitigen hat (`rank`). Damit bleibt für Swift und Kotlin nur, was von der Uhr abhängt: Vergangenes weglassen; was läuft oder keine Uhrzeit hat, nach seinem Ende einreihen, alles andere nach seinem Beginn.
- Die Wörter legt das Handy dazu (`mobile/src/state/widgetFile.ts`), denn die Sprache ist die der App.
- Ein abgesagter Termin kommt nicht als Nächstes und zählt nicht.

### 3.10 Worte einer Erinnerung und was ein Tipp öffnet (Stufe 2-6 und 2-7)

- Was unter dem Titel einer Erinnerung steht, sagt `cal_core::reminder_words` als Meldung (`Message`).
- Eine Benachrichtigung trägt, was ein Tipp auf sie öffnet (`cal_core::reminder_tap::Tap`): einen Termin mit Beginn des Vorkommens, eine Aufgabe, den Tageswechsel oder die ausstehenden Änderungen. Jede Zeile der Erinnerungsliste trägt dasselbe.
- `tap_opens` liest den Eintrag und sagt, wie er aufgeht: als Vorkommen einer eigenen Serie, als Einzeländerung, nur zum Ansehen mit den Zeiten des Vorkommens, oder dass er nicht mehr da ist. Die Oberfläche öffnet nur noch.

### 3.11 Kleine Listen und Antworten (Stufe 2-8)

- `backlog` teilt die Backlog-Spalte in ihre drei Abschnitte, ordnet sie und nennt jeden beim Namen, sichtbar und gesprochen. Abgebrochene Aufgaben gehören nicht hinein.
- `shown_color` sagt, in welcher Farbe ein Termin, eine Aufgabe, ein Kalender oder eine Liste gezeichnet wird und ob ihr Name dazu gesprochen wird: eigenes Label, Farbe des Anbieters, Abschnitt, Kalender oder Liste. Das Widget fragt dieselbe Funktion. `shared/itemColor.ts` trägt nur zusammen, woraus gewählt wird.
- Ein Adressbuch, für das der Anbieter keinen Namen hat (ein Firmenverzeichnis, vorgeschlagene Personen), benennt der Adapter: `ContactList::name_key` zeigt in die Texte seines Manifests. `list_contact_lists` und `list_calendars` (für die Geburtstage daraus) antworten in der Sprache, die gefragt wird. Keine Oberfläche kennt die Id eines solchen Buchs.
- `contact_books` und `found_contacts(query)` antworten mit den Adressbüchern samt Überschrift und ihren Kontakten nach Namen: erst die auf diesem Gerät, dann die beschreibbaren, zuletzt die Verzeichnisse. Welche Bücher dieses Gerät ausblendet, weiß der Host selbst (3.16). Was eine Zeile neben dem Namen zeigt, bleibt bei der Oberfläche.
- `task_day_words` nennt den einen Tag einer Aufgabe, der heute zählt: erledigt am, taucht auf, geplant, fällig oder ohne Datum.
- `check_availability` sagt je Gast, ob er frei, beschäftigt oder unbekannt ist, und in einem Satz, wie es insgesamt steht. Konnte die Frage nicht beantwortet werden, ist das ein Fehler mit Grund, nie „alle frei“.
- Eine Kalenderwoche trägt ihren Namen (`CalendarWeek::name`) und ihr Kürzel (`label`) als Meldung.

### 3.12 Gruppen von Terminen

`grouping` beantwortet den ganzen Dialog zu einem Termin: seine Gruppe, was der Tag sonst zeigt und was davon dazugehören könnte. `group_with`, `leave_group` und `decline_group_suggestion` schreiben und sagen, was geworden ist. Ob zwei Termine gleich aussehen und zusammengelegt werden könnten, steht schon im Kalenderfenster (`WindowDay::look_alike`, höchstens ein Paar je Tag).

### 3.13 Ausstehende Änderungen

`pending_changes` liefert die ganze Liste fertig: nach Konten geordnet, je Eintrag Name, was er tut, wo er steht, was er ändert, und was du mit ihm tun kannst, samt den Namen der Knöpfe. Die Regel steht in `host_core::pending_words`; sie liest dafür auch, wie Listen, Abschnitte und Farben heißen.

- Ein Knopf bekommt als Antwort den Satz, der danach gesagt wird. Ist die Änderung inzwischen fort oder unterwegs, sagt er das.
- `pending_news` fasst zusammen, was seit dem letzten Mal neu ist, jede Änderung einmal. Was über Siri verlangt und abgelehnt wurde, kommt gesondert: Das Handy zeigt es in einem Fenster.
- Die Marken an Aufgaben, Kontakten und Terminen (Zeichen und Zusatz zum Namen) bleiben bei der Oberfläche.

### 3.14 Konten und ihre Listen

`source_tree` (`cal_core::sources`) ordnet Kalender, Aufgabenlisten und Adressbücher: das lokale Konto zuerst, die anderen nach Namen, Unterlisten unter ihrer Liste, und je Ebene, wie viel davon gezeigt wird. Der Desktop zeichnet daraus den Baum der Seitenleiste, das Handy seine drei Listen in derselben Reihenfolge. Ob ein Konto überhaupt Daten hält oder nur Ablage für den Abgleich ist, steht an der Kontozeile (`holds_data`).

### 3.15 Einstellungen

Was auf allen Geräten gleich eingestellt ist, ist ein Datensatz: `cal_core::settings::Settings`. Unter welchen Schlüsseln und in welcher Schreibweise er gespeichert ist, weiß nur Rust.

- `settings` liest ihn, `set_setting` ändert genau eine Einstellung und antwortet mit dem neuen Stand und dem Satz, was sich dabei mitverschoben hat (die andere Grenze der sichtbaren Stunden). Geschrieben wird nur, was danach anders ist, und ein Standardwert nie: Er würde beim Abgleich über den Wert eines anderen Geräts siegen.
- Beide Oberflächen halten den Datensatz an einer Stelle (`shared/settings.ts`). Eine Änderung zeigt sich sofort und springt zurück, wenn sie nicht gespeichert werden konnte; das wird gesagt. Ändert ein anderes Gerät etwas, zeigen es alle offenen Ansichten, und eine offene Einstellungsseite sagt es.
- `setting_choices` nennt, was zur Wahl steht. Was für die Aufgaben einer Liste gilt, fragt nur der Kern (`Settings::of_list`).
- Nicht darin: was nur ein Gerät betrifft (Design, Symbol im Infobereich, App-Sperre).
- Was zu einem Kalender gehört, ist ein eigener Datensatz: `CalendarSettings` (`host_core::calendar_settings`) mit den Standard-Erinnerungen, der Signatur, der Adresse für Antworten und dem Weg der Einladungen. `calendar_settings` und `set_calendar_setting` gehen wie oben. „Keine“ wird als Antwort gespeichert, nicht als fehlender Wert: Ein Geburtstagskalender, für den nie jemand gewählt hat, erinnert von selbst am Tag, und genau das zeigen die Einstellungen dann.
- Ein Ton hängt an allem, an einem Kalender, einer Liste oder einem Eintrag (`SoundOf`, `sound_of`, `set_sound`). Signaturen werden einzeln angelegt, geändert und gelöscht. Die Adressen für Antworten sammelt der Host selbst: die eigenen aller Konten, dann die früher benutzten.
- Was mehrere Stellen einer Oberfläche zugleich zeigen, hält `shared/kept.ts` unter einem Schlüssel: einmal gelesen, sofort geändert, zurückgenommen, was nicht gespeichert werden konnte, und neu gelesen, wenn ein anderes Gerät etwas geändert hat.

### 3.16 Was ein Gerät zeigt

Welche Kalender, Listen und Adressbücher du siehst, merkt sich jedes Gerät für sich, und zwar im Host (`cal_core::visibility::Visibility` unter `device.visibility`). Der Abgleich trägt es nicht.

- Gespeichert ist nur, was jemand gewählt hat. Alles andere zeigt sich, bis auf ein Adressbuch, das nur gelesen werden kann: Ein Verzeichnis hat Tausende Einträge und bleibt weg, bis du es anwählst. Durchsucht wird es immer.
- `visibility` liest, `show` wählt eines oder mehrere, und die Regel `shown_ids` sagt, was von einer Liste zu sehen ist. Eine Oberfläche übergibt nirgends mehr, was sie ausblendet: Widget, Kontaktliste, Gruppendialog und Erinnerungen fragen den Host.
- Ein Termin eines ausgeblendeten Kalenders erinnert nicht und hat keine Live-Aktivität. Eine Aufgabe einer ausgeblendeten Liste erinnert: Ausblenden räumt die Ansicht auf, und die Aufgabe ist noch zu tun.
- Was die Oberflächen vorher selbst gespeichert hatten, geben sie einmal ab (`handOverVisibility.ts`).

### 3.17 Die Uhr der Erinnerungen

Was wann erinnert, sagt `host_core::reminders`. Klingeln lässt es, wer dann läuft:

- Am Desktop die Uhr im Host (`aperio_host`, `reminder_clock.rs`). `Host::start_reminders` bekommt eine Klingel (`Bell`), und die ist alles, was dem Desktop bleibt: die Benachrichtigung, der Ton und was ein Klick öffnet.
- Am Handy das System. Es bekommt die nächsten Tage im Voraus (`upcoming_reminders`, `live_activity_plan`), und die Uhr läuft nicht.
- Von allem, was geschrieben wird oder vom Anbieter kommt, erfährt die Uhr im Host selbst. Eine Oberfläche muss ihr nichts sagen.
- Die Erinnerungs-Übersicht ist auf beiden derselbe Aufruf (`reminder_overview`).

### 3.18 Abschnitte einer Liste

Ein Aufruf für beide: `list_sections(list_id, language)`. Er antwortet mit den Abschnitten und, wo der Anbieter sie nicht hergab, mit dem Grund (`unread`).

- Sie kommen aus dem Zwischenspeicher, der sich im Hintergrund erneuert. Nur bei einer Liste, die noch nie gelesen wurde, wird der Anbieter gefragt und auf ihn gewartet.
- Was du hier angelegt hast, steht auch dann da, wenn der Anbieter nicht antwortet. Daneben steht, warum andere fehlen können.
- Geordnet sind sie nach dem Namen, Zahlen nach ihrem Wert („Büro 2“ vor „Büro 10“).
- In den Oberflächen gibt es sie einmal (`shared/sections.ts` auf `shared/kept.ts`): Wer sie zeigt, bekommt dieselben, und gelesen wird neu, wenn der Host sagt, dass es andere sind.

### 3.19 Was man mit einer Aufgabe tut

Abhaken, ändern, verschieben, kopieren, speichern, anlegen, löschen: Der Host fragt, was zu fragen ist, schreibt und sagt, was daraus wurde (`host_core::task_actions`). Eine Oberfläche ruft `shared/taskActions.ts`, zeigt die Fragen und spricht den Satz.

- Die Antwort ist immer ein Ergebnis (`TaskDone`), nie ein Fehler: `said` ist der fertige Satz, `stands` sagt, ob alles, ein Teil oder nichts davon steht.
- `change_task` nimmt eine Änderung an einer Stelle (`TaskChange`): Tag planen, auf einen Tag oder eine Uhrzeit legen, zurück ins Backlog, wieder hervorholen, Priorität.
- Vor dem Löschen wird überall gefragt; bei einer Wiederholung, die das Gerät selbst führt, nach „nur diese“ oder „diese und alle folgenden“. Ginge am Ziel eine Uhrzeit verloren, fragt der Kern auch das.
- Eine Liste, die nur zu lesen ist, lehnt jede Änderung ab und sagt warum, auch das Speichern im Editor.

### 3.20 Was eine Zeile anbietet

`cal_core::row_offers` sagt, was man mit einem Termin oder einer Aufgabe tun kann, in der Reihenfolge eines Menüs. Die Oberfläche benennt jeden Eintrag und tut ihn: der Desktop im nativen Kontextmenü, das Handy in den Aktionen des Screenreaders und im Menü nach langem Druck.

- Bei Terminen kommt es mit dem Kalenderfenster (`CalendarWindow::offers`), denn dafür braucht es den Kalender und die Gruppen. Bei Aufgaben ist es eine Regel (`task_offers`).
- Steht im Termin ein Online-Meeting, führt „Beitreten“ das Menü an.
- Ein Kalender, der nur zu lesen ist, lässt ansehen, kopieren, gruppieren und eine Farbe geben; eine solche Liste nur öffnen und kopieren.
- Ein Geburtstag bekommt keine Farbe: Aperio macht ihn aus dem Adressbuch und speichert ihn nirgends.
- Die Farbe gibt der Host (`colour_event`): einer Serie als Ganzes, einem geänderten Vorkommen dazu selbst, und nur auf diesem Gerät, wo der Anbieter keine Farben kennt.

### 3.21 Vorschläge unter einem Titel

Zu dem, was als Titel getippt wird, sucht der Host frühere Termine oder Aufgaben (`earlier_events`, `earlier_tasks`), ordnet sie und sagt zu jedem, woran man ihn erkennt (`cal_core::earlier`). Ab zwei Zeichen, höchstens sechs auf einmal; gefunden werden mehr, damit mit dem nächsten Buchstaben andere nachrücken, bevor neu gesucht ist (`titles_shown`); ein Treffer darf mit jedem Wort des Titels beginnen. Was ein angenommener Vorschlag ins Formular trägt, bleibt bis Stufe 4 in `shared/titleSuggestions.ts`.

### 3.22 Wann abgeglichen wird

Der Host führt die Runden der Synchronisation und die Durchgänge über die Konten selbst, auf beiden Plattformen gleich (`Host::keep_syncing`, `CacheRefresher`). Eine Oberfläche, die kommt und geht, sagt nur, ob jemand sie vor sich hat (`app_in_front`): Jeder Aufenthalt beginnt mit einer Runde, eine Änderung geht zwei Sekunden später hinaus, im Hintergrund wird nur noch gesendet. Auch wer nur kurz fort war, beginnt einen neuen Aufenthalt, selbst wenn die Runde von vorher noch läuft (`host_core::front`). Beim Verlassen ruft sie `send_before_leaving`, das iOS Zeit im Hintergrund gibt.

- Der Schreibende sagt nichts mehr: Kein Aufruf stößt von Hand einen Abgleich oder eine neue Planung an.
- `HostEvent::Upcoming` heißt: Was kommt, ist anders. Am Handy planen die Erinnerungen neu, und Widget und Zahl am App-Symbol werden neu geschrieben.
- Eine Runde, zu der das System das Handy weckt, bleibt im Handy (`backgroundSync.ts`).

### 3.23 Wie die Synchronisation steht

`host_core::sync_standing` sagt in einem Stück, was zu zeigen ist: das Wichtigste daran (`tone`), ob jemand etwas tun muss, die Beschriftung und den Grund des letzten Fehlschlags. Der Host erzählt es mit dem Beginn und dem Ende jeder Runde (`sync_status`).

- `said` ist, was es davon zu hören gibt: Beginn und Ausgang einer Runde, um die jemand gebeten hat, sonst nur, was seit der letzten anders ist. Das Handy spricht nur, was `urgent` ist, weil dort jede Ansage VoiceOver unterbricht. Was geschieht, während niemand die App vor sich hat, gilt nicht als gesagt und kommt mit der ersten Runde danach.
- Was eine Runde trotz Weiterlaufens nicht schaffte, steht in ihrem Bericht mit Grund (`not_sent`, `not_fetched`), und im Protokoll als Zeile mit Zahlen und Fehler. Ließ sich nicht lesen, was die anderen haben, ist die Runde gescheitert; gingen nur nicht alle eigenen Änderungen hoch, heißt der Stand „Nicht alles hochgeladen“, ohne die nächste Runde hinauszuzögern. „Zuletzt synchronisiert“ nennt die letzte Runde, in der beides vollständig war.
- Beide Oberflächen halten eine Kopie (`shared/syncStanding.ts`), aus dem Ereignis gefüllt.

### 3.24 Was zwei Geräte zugleich geändert haben

`sync_conflicts` antwortet eine Karte je Eintrag, darin je Feld seinen Namen und beide Fassungen in Worten (`host_core::pending_words::conflicts`): „Erledigt“ statt `completed`, ein Abschnitt mit seinem Namen, eine Zone mit ihrer Stadt.

- Läsen sich beide Fassungen gleich, oder fehlen für eine die Worte, stehen beide da, wie sie gespeichert sind. Sonst stünde jemand vor zwei gleichen Sätzen und müsste wählen.
- `resolve_sync_conflicts` entscheidet mehrere Felder nacheinander und sagt, wie viele. Schlägt eines fehl, bleibt, was vorher entschieden war.

### 3.25 Was sich bei den Konten nicht lesen lässt

`host_core::refresh_failures` macht aus den Fehlschlägen im Zwischenspeicher, was jede Fläche zeigt: die Zeile eines Kontos, die Überschrift, einen Satz zum ganzen Konto und je Liste einen Eintrag. `cause` entscheidet nur noch, welchen Knopf die Oberfläche daneben anbietet.

- Der Host erzählt davon (`refresh_failures`), wenn fünf Sekunden lang kein Durchgang lief, und sieht danach jede Minute nach. Vor dem ersten Lesen erzählt er nichts, weil eine Warnung sonst niemand hörte.
- Gewarnt wird je Konto einmal, und wieder, wenn der Grund schlimmer wird oder es zwischendurch gelesen werden konnte.
- `refresh_end` antwortet den Satz zum Ende eines Durchgangs und die Warnung, die noch aussteht. Wer das Ende ansagt, sagt beides in einem Atemzug: Die Ansagefläche des Desktops behält von zwei Sätzen nur den letzten.
- Wo es weitere Einzelheiten gibt, hängt jede Oberfläche selbst an.

### 3.26 Was man mit Kalendern, Listen und Abschnitten tut

Anlegen, umbenennen, einfärben, verschieben, löschen: Der Host fragt, schreibt und sagt, was daraus wurde (`host_core::container_actions`), für Kalender, Aufgabenlisten, Adressbücher und Abschnitte, dazu für Farb-Labels, Check-in-Punkte, Signaturen und den Namen eines Kontos. Eine Oberfläche ruft `shared/containerActions.ts`.

- Was eine Zeile anbietet, sagt `cal_core::container` (`container_offers`), auch wohin eine Liste ziehen kann (`places_for`). Das Kontextmenü am Desktop und die Bearbeiten-Seite am Handy zeigen dasselbe.
- Vor jedem Löschen wird gefragt, und die Frage sagt, was mitgeht: die Termine einer Liste, die beim Anbieter auch ein Kalender ist, die Listen darunter, die ein Anbieter mit löscht, oder die Aufgaben eines Abschnitts, wo der Anbieter sie mit löscht.
- Was der Anbieter angenommen hat, steht gleich da: Der Host ändert auch, was er von den Listen des Kontos aufgehoben hat, und liest sie danach neu. Eine CalDAV-Sammlung, die Kalender und Aufgabenliste zugleich ist, heißt danach an beiden Stellen so.
- Ein leerer Name gibt einem Kalender oder einer Liste eines Kontos den Namen beim Anbieter zurück. Alles andere braucht einen Namen.
- Ein Abschnitt und seine Farbe sind ein Schreiben. Steht danach nur der Abschnitt, sagt das Ergebnis es, und das Formular bietet nicht an, ihn noch einmal anzulegen.
- `shared/acting.ts` ist das Gemeinsame daran: Ein Aufruf wird zu einem Satz und dazu, ob etwas steht. Er wirft nie. Aufgaben laufen über dasselbe.

### 3.27 Wohin etwas Neues kommt

Ein neuer Termin kommt in einen Kalender, eine neue Aufgabe in eine Liste, ein neuer Kontakt in ein Adressbuch. Welches das ist, solange du nichts wählst, sagt eine Regel für alle Wege (`cal_core::home`): beide Editoren, das schnelle Hinzufügen, der Import, Siri.

- Die Reihenfolge: das, was der Weg verlangt (etwa der Kalender, auf dem du stehst), dann das zuletzt benutzte, dann das erste gezeigte, dann das erste überhaupt. Nie eines, das nur zu lesen ist.
- Das zuletzt benutzte zählt nur, wo die Auswahl es auch anbietet: Ausgeblendete bietet sie an, wenn du das eingestellt hast. Der Ort, an dem etwas schon steht, ist immer dabei.
- Jedes Gerät merkt sich sein zuletzt benutztes selbst (`device.lastUsed`), wie auch, was es zeigt. Der Sync trägt es nicht weiter.
- Das schnelle Hinzufügen eines Termins ist ein Aufruf (`add_event`): Titel, Tag und Uhrzeit. Der Host macht daraus einen Termin von einer Stunde in der Zeitzone dieses Geräts, mit den Standard-Erinnerungen des Kalenders, und sagt, was fehlt oder daraus wurde.

### 3.28 Eine Serie teilen

Wo eine Serie endet und die nächste beginnt, was von ihrer Regel, ihren Löschungen und ihren einzeln geänderten Terminen auf welche Seite fällt, rechnet der Kern (`cal_core::series_split`, `series_tail`, `series_times`). Der Host löscht damit „diesen und alle folgenden“, die Editoren speichern damit.

- `plan_series_split` sagt, ob es überhaupt einen vorderen Teil gibt: Ab dem ersten Termin ist es die ganze Serie.
- Der hintere Teil bekommt seinen neuen Beginn, seine Regel und die Löschungen, die darauf noch einen Platz haben (`tail_series`), auch wenn du ihn auf eine andere Zeitzone stellst (`answered_tail`).
- Dieselben Regeln verschieben eine Serie als Ganzes und zählen, welche geänderten Termine mitkommen (`changed_occurrences`).
- `cal_core::day_drag` sagt, wo ein gezogener Termin landet, `occurrence_pairs`, welche Termine zweier Serien zusammengehören.

Gerechnet wird auf der Uhr der Serie, nie auf der des Geräts; nur eine Serie ohne eigene Zeitzone läuft auf der des Geräts, und die nennt der Aufrufer.

### 3.29 Verschieben, kopieren, duplizieren

Ein Termin geht in einen anderen Kalender, als Kopie dorthin oder als Kopie neben sich selbst. Für alle drei gibt es einen Aufruf (`bring_event`, `host_core::event_anew`), aus dem Dialog, dem Menü, mit Strg+D und beim Ablegen in der Seitenleiste.

- Ein neuer Termin trägt nicht alles, was der alte hatte: geänderte Termine einer Serie, Erinnerungen, die der Kalender nicht kennt, Gäste, denen abgesagt wird, und Gäste, die der neue Kalender gleich einladen würde (iCloud, Microsoft 365) und die darum nicht mitkommen. Was verloren geht, zählt `cal_core::written_anew` und stellt es in einer Frage zusammen, zuerst die nach einer fremden Einladung.
- Nichts wird zwischen den Aufrufen gemerkt. Zum Schreiben liest der Host noch einmal; ist der Termin bis dahin ein anderer, wird neu gefragt.
- Eine Frage kann sagen, dass sie die letzte ist (`Question::then`), und dass es danach länger dauert (`in_steps`). Die Oberfläche nimmt sie dann weg, zeigt wenn nötig „Bitte warten“ und ruft nur noch einmal.
- Nach „nichts steht“ bleibt der Dialog offen, nach „ein Teil steht“ lässt er sich nur schließen: Noch einmal verschieben ergäbe einen zweiten Termin.
- Wird ein Termin woandershin gezogen, solange er noch unterwegs ist, geht er danach von dort weiter (`desktop/src/state/onTheirWay.ts`). Bei Aufgaben ist es dasselbe.

Wechselt ein Termin den Kalender im Editor, gehört das zum Speichern (3.31); gezählt und gefragt wird mit denselben Regeln.

### 3.30 Einen Termin auf einen Tag oder eine Uhrzeit ziehen

Die Oberfläche sagt nur, was losgelassen wurde und wo: der Tag und, im Stundenraster, die Minute (`drop_event`, `host_core::event_drop`). Wo der Termin damit steht, rechnet `cal_core::event_drop`.

- Bei einem Serientermin kommt die Frage nach „nur diesen“ oder „ganze Serie“. Ob die ganze Serie überhaupt dorthin kann, steht vorher fest: Kann sie es nicht, nennt schon diese Frage den Grund und bietet nur den einen Termin an.
- Hat der Termin Gäste, die du eingeladen hast, kommt danach die Frage nach ihnen, denn erst dann steht fest, um wessen Gäste es geht (`attendee_notice::tells_of_move`). Wo du wählen kannst (Google, Exchange), fragt sie, ob die Gäste von der neuen Zeit erfahren. Wo der Anbieter bei jeder Änderung von sich aus schreibt (iCloud, Microsoft 365), fragt sie, ob der Termin überhaupt verschoben werden soll, denn die Post lässt sich nicht zurückholen (Toni, 2027-01-01). Hält der Termin selbst den Server davon ab, fragt niemand; der Satz dazu steht nach dem Verschieben da. Gäste, die eine Datei bekommen, werden danach wie im Editor angeboten (3.43).
- Verlöre der Anbieter dabei geänderte Termine der Serie, weiß das nur er. Darum kommt diese Frage erst, nachdem er abgelehnt hat (Entscheidung 250), und danach geht derselbe Aufruf mit allen Antworten noch einmal los.
- Kommt ein Vorkommen dort seinem Nachbarn in die Quere und hält der Anbieter das nicht in einer Serie (Exchange), lehnt er ab, und Aperio fragt, ob der Termin seine Serie verlassen soll (`failure_words::ask_leave`). Erst mit dieser Antwort wird er herausgelöst. Der Editor fragt an derselben Stelle dasselbe.
- Gesagt wird erst, wo der Termin jetzt steht, dann, was sonst daraus wurde: gelöschte Termine, die wieder da sind, ein Original, das stehen blieb, eine Änderung, die wartet.
- Wo er schon war, wird nichts geschrieben und nichts gesagt.

### 3.31 Einen Termin speichern

Der Editor schickt, was er geöffnet hat und was jetzt in seinen Feldern steht (`save_event`, `host_core::event_edit`). Er sagt nicht, was zu schreiben ist. Das entscheidet der Kern: ein neuer Termin, der eine Termin einer Serie, dieser und alle folgenden oder die ganze Serie. Die Rechnungen stehen in `cal_core::event_edit` und den Modulen, die auch das Teilen (3.28) und das Ziehen (3.30) benutzen.

- Vor dem Schreiben gibt es höchstens eine Frage. Sie nennt alle Gründe zusammen: was eine Datei betrifft, was beim Kalenderwechsel oder Teilen verloren geht, eine Zeitzone, die der Kalender nicht speichern kann, Erinnerungen, die er nicht kennt (`cal_core::save_question`). Die Frage, ob der Anbieter Termine der Serie verlieren darf, kommt wie beim Ziehen erst nach seiner Absage.
- Ein fremder oder nur lesbarer Termin wird nicht geprüft. Geschrieben werden seine Erinnerungen und seine Farbe, sonst nichts.
- Die Antwort sagt, was gesprochen wird, ob es auch zu lesen ist, bevor der Editor schließt (`notice`), und ob nach einem Fehler trotzdem etwas stehen kann (`may_stand`). Entstünde beim zweiten Speichern ein zweiter Termin, nennt der Kern das Ergebnis einen Teilerfolg (`Stands::Partly`) mit einem Hinweis zum Nachsehen, und der Editor schließt nach diesem Hinweis.
- Die Antwort nennt auch, was wo geschrieben wurde, und welche Mails an die Gäste jetzt anstehen (3.43). Steht der Termin auch in anderen Kalendern, gibt die Antwort mit, was dorthin mitgehen kann (3.32).
- In den Oberflächen bleiben bis Stufe 4 die Prüfungen der Felder und die Fragen zur Zeitzone. Sie laufen vor dem Aufruf.

### 3.32 Die anderen Kopien einer Verabredung mitziehen

Nach dem Speichern reicht die Oberfläche weiter, was ihr der Kern mitgegeben hat (`carry_change`, `host_core::event_carry`), und fragt, was er zu fragen hat (`carryChange` in `shared/groupCarry.ts`). Was jede Kopie bekommt, entscheidet `cal_core::group_carry`; die Sätze dazu stehen in `cal_core::group_carry_words`.

- Die Frage kommt nach dem Speichern, nie davor. Sie nennt jede Kopie, die nicht einfach folgt, mit dem Grund: nur lesbar, von jemand anderem eingeladen, kein entsprechender Termin, eine Zeitzone, die ihr Kalender nicht nimmt, einzeln geänderte Termine, die verloren gingen. Was dort stand, wird danach nicht wiederholt.
- Stehen an einer Kopie Gäste, die du eingeladen hast, hat die Frage zwei Knöpfe zum Mitziehen, mit und ohne Nachricht an sie (Google, Exchange). Wo der Anbieter von sich aus schreibt, steht das in der Frage.
- Ist gar nichts mitzuziehen, fragt niemand. Kann keine Kopie die Änderung bekommen, steht das nur da, wo die Zeitzone geändert wurde: Dann findet diese Kopie jetzt zu einer anderen Zeit statt.
- Bevor geschrieben wird, liest der Kern jede Serie, die geteilt wird, bei ihrem Anbieter. Gingen dort mehr geänderte Termine verloren als angesagt, bleibt die Kopie stehen und wird danach genannt; sie noch einmal zu versuchen ist die Zustimmung.
- Lief alles wie angekündigt, wird nur ein kurzer Satz gesprochen. Sonst steht der Bericht zum Lesen da, mit dem Grund je Kopie, und mit „Rest erneut versuchen“, wo etwas übrig ist. Eine Kopie, die jetzt doppelt stehen kann, wird nicht noch einmal versucht.
- Der Kern merkt sich zwischen zwei Fragen nichts: Was noch fehlt, gibt er der Oberfläche mit, und die reicht es nur zurück.
- Eine Kopie, deren Serie an einem anderen Tag begann, wird um denselben Abstand verschoben und bekommt nicht den Beginn der anderen. Gezählt wird auf der Uhr jeder Kopie: Eine Uhrzeit bleibt dieselbe, auch wenn nur eine der beiden über eine Zeitumstellung wandert. Eine Kopie, die schon dort steht, wo die geänderte jetzt ist, wandert nicht weiter.
- Der Editor bleibt offen, bis das durch ist. Dann folgt die Frage nach der Datei für die Gäste.
- Auf dem Desktop steht eine Frage mit vielen Sätzen, oder eine, die nur zu lesen ist, Satz für Satz da, jeder einzeln mit Tab erreichbar. Das Handy zeigt alles als Hinweisfenster des Systems.

### 3.33 Termine aus einer Datei importieren

Drei Aufrufe: eine Datei öffnen (`open_calendar_file`), einen Kalender fragen, was er daraus macht (`look_into_calendar`), und die gewählten Termine anlegen (`import_events`). Beide Oberflächen halten ihre Liste in `shared/fileImport.ts` und zeichnen sie nur. Was ein Kalender aus einem Termin macht, entscheidet `cal_core::import_into`.

- Beim Öffnen trägt der Host auch die Antworten von Gästen ein, die in der Datei stehen. Der Satz danach nennt beides, Antworten und Termine. Gibt es keinen Kalender, in den Aperio schreiben kann, sagt er das statt der Termine.
- Für jeden Termin steht fest, was er in dem Kalender wird, bevor du importierst: neu, dein eigener ohne Teilnehmer, oder die Einladung eines anderen; ob er dort schon steht; und warum der Kalender ihn nicht nimmt.
- Hat Aperio den Zeitraum in diesem Kalender noch nie gelesen, liest es ihn dafür zuerst und wartet darauf. Sonst hielte es einen Termin für neu, der längst dort steht.
- Vor dem Anlegen kommt höchstens eine Frage. Sie nennt alles zusammen, was dabei verloren geht oder doppelt würde.
- Die Termine werden nacheinander angelegt. Ist der Anbieter nicht zu erreichen oder überlastet, hört Aperio beim ersten auf und nennt die übrigen mit demselben Grund.
- Ein Termin, der vielleicht nur zum Teil angekommen ist, wird nicht noch einmal angeboten: Ein zweiter Versuch könnte ihn doppelt anlegen.
- Ein einzelner Termin öffnet den Editor. Gespeichert wird er wie jeder andere (3.31); was der Kalender aus ihm macht, reicht der Editor mit.

### 3.34 Wie ein Tag beginnt

`day_start_due` sagt, ob der Tag auf diesem Gerät noch aussteht, `begin_day` beginnt ihn, `day_start_review` liest die Übersicht, `decide_in_review` entscheidet, was in ihr steht. Welche Aufgaben das sind, sagt `cal_core::day_start`; geschrieben wird in `host_core::day_start`. Die Oberfläche sagt nur, wann sie den Tag beginnen lassen kann, und zeigt die Übersicht (`shared/dayStart.ts`, auf beiden Geräten derselbe Ablauf).

- Zuerst lässt der Host die Konten lesen und wartet darauf, höchstens eine Minute. Ein Konto, das nicht antwortet, zählt so, wie es zuletzt gelesen wurde. Dauert es länger oder ließ sich eine Liste noch nie lesen, und kam nichts heraus, steht der Tag weiter aus. Versucht wird er erst wieder, wenn die Konten neu gelesen sind oder die App nach vorn kommt; von sich aus lässt er sie nicht jede Minute lesen. Auf eine Liste, die auch dann nicht gelesen werden konnte, wartet er nicht mehr: Sonst bliebe er mit einer, die sich nie lesen lässt, den ganzen Tag offen.
- Verlässt du die App, während er wartet, beginnt der Tag erst, wenn du zurück bist. Sonst hörte niemand, was er tat.
- Dann kommt auf heute, was heute fällig ist, und was liegen blieb, wandert dorthin, wohin seine Liste es von selbst schickt. Danach wird neu gelesen, was die Übersicht zeigt.
- Geschrieben wird eine Aufgabe nach der anderen, und jede wird vorher noch einmal angesehen: Hat jemand inzwischen über sie entschieden, bleibt sie, wie sie ist. Gesagt wird nur, was gelang. Was fehlschlug, steht unter „Ausstehende Änderungen“.
- Eine Aufgabe, die gerade in einem Editor offen ist, hält nichts mehr auf. Der Editor speichert nur, was du geändert hast; ein Tag, den der Tagesstart inzwischen setzte, bleibt stehen.
- Aufgaben einer Liste, die nur zu lesen ist, stehen nicht zur Entscheidung. Eine wiederkehrende Aufgabe, deren Anbieter einen einzelnen Termin nicht verlegen kann, wandert nicht von selbst, sondern wird erfragt; „Heute“ bringt sie zum ersten Termin ab heute. Endet die Serie vorher, wird auch erfragt, und „Heute“ meint den Tag selbst.
- Wer du bei einem Konto bist, gilt, wie es zuletzt notiert wurde. Ist nichts notiert, wartet der Tag auf die Antwort des Kontos, die Übersicht nicht: Sie wird nach jeder Entscheidung neu gelesen, und noch einmal, sobald die Antwort da ist.
- Was eine Entscheidung bewirkte, wird zusammen mit dem gesagt, was die Übersicht danach zeigt. Ist nichts mehr offen, sagt sie das und schließt. Ging etwas schief, bleibt der Satz stehen, bis du ihn schließt.
- „Später erinnern“ stellt die Übersicht um vier Stunden zurück. Was von selbst gewandert ist, wandert dann nicht noch einmal: Hast du es zurückgenommen, bleibt es dort, und die Übersicht fragt danach. Gehst du die Übersicht vorher durch, kommt sie nicht wieder. Der Desktop sieht jede Minute nach, ob der Tag oder diese Zeit gekommen ist. Das Handy lässt das System klingeln, auch wenn die App zu ist (`day_start_rings`), und zählt dafür, was an dem Tag ansteht.
- Welche Tage dieses Gerät begonnen hat, merkt es sich für sich (`device.dayStart`).

### 3.35 Das Formular einer Aufgabe

Der Editor hält ein `TaskForm` und gibt es dem Kern, wo mehr geschieht, als dass ein Feld etwas anderes enthält (`cal_core::task_form`, `shared/taskForm.ts`). Einfache Felder setzt er selbst.

- `task_form` macht das Formular aus einer Aufgabe, aus einem leeren Anfang oder aus einem Titel mit Tag. `task_form_with` ändert ein Feld, das andere mitnimmt: Eine andere Liste lässt den Abschnitt und die Personen zurück (und gibt sie wieder, wenn du zurückwechselst), ohne Uhrzeit gibt es kein Ende, ohne Deadline keine Erinnerung an sie, ein Ende „Bis Datum“ beginnt mit einem Datum.
- `task_form_shown` sagt, was der Editor zeigt: welche Felder die Liste behält, wie viele Personen eine Aufgabe haben kann, was am Rhythmus nicht geht, und warum sich die Liste nicht wechseln lässt. Der Desktop graut aus, was nicht geht, das Handy lässt es weg.
- Was der Editor nicht zeigt, bleibt in derselben Liste, wie es war. Google Tasks und Todoist speichern selbst keine Wiederholung, der Editor bietet dort keine an. Eine, die Aperio weiterführt („Ab dem Abschluss“, „Im Backlog auftauchen“, „Feste Termine“), steht in den Notizen der Aufgabe: Die zeigt er, damit sie sich ändern und beenden lässt. Ob eine Liste auch so eine nicht behält, sagt `recurrence.on_demand` im Manifest (nur die Erinnerungen-App des iPhones).
- Was eine andere Liste nicht behält, geht nicht still verloren: Speichern, Verschieben und Kopieren fragen einmal, für die Uhrzeiten und die Wiederholung der Aufgabe und ihrer Unteraufgaben zusammen (`cal_core::task_questions::ask_lost`). Bleibt von einer Wiederholung ein Teil, sagt die Frage, welcher. Nach einem Ja wird genau das geschrieben (`TaskListTakes::held`).
- Gespeichert wird mit einem Aufruf (`save_task`), für eine neue Aufgabe wie für eine geänderte. Der Kern prüft, was fehlt, vergleicht mit der Aufgabe, wie sie geöffnet wurde, und schreibt nur den Unterschied. Eine Aufgabe aus dem schnellen Hinzufügen (`add_task`) geht denselben Weg.
- Was jemand tippt, bleibt im Feld: Eine Zahl oder ein Datum zählt erst, wenn es ganz ist, und bis dahin gilt das vorige. Ein Jahr aus zwei Ziffern liest das Datumsfeld am Desktop als eines dieses Jahrhunderts, sobald man es verlässt.
- Das Formular merkt sich nichts im Kern. Auch wen eine Aufgabe in der Liste hatte, aus der du sie gerade nimmst, steht im Formular selbst.

### 3.36 Das Formular eines Kontakts

Wie bei einer Aufgabe hält der Editor ein Formular (`ContactForm`), und der Kern rechnet, wo ein Feld andere mitnimmt (`cal_core::contact_form`, `shared/contactForm.ts`).

- Der Anzeigename folgt Titel, Vorname, Nachname, Zusatz und Organisation, bis du ihn selbst schreibst. Eine neue Zeile für eine Mailadresse, eine Webseite oder eine Anschrift beginnt mit der Bezeichnung „Privat“, eine für eine Telefonnummer mit „Mobil“.
- Eine Verteilerliste behält Organisation und Notizen. Geburtstag, Nummern, Adressen und ein Foto hat sie nicht, und der Editor zeigt sie dann auch nicht. Eine neue Zeile ohne gültige Mailadresse weist das Speichern mit ihrem Namen ab, statt sie still wegzulassen; Mitglieder, die der Anbieter schon ohne Adresse führt, bleiben.
- Speichern und Löschen sind je ein Aufruf (`save_contact`, `delete_contact`, `host_core::contact_actions`). Der Kern prüft, fragt nach, was beim Wechsel des Adressbuchs verloren ginge, schreibt den Kontakt und danach sein Foto, und sagt alles in einem Satz.
- Das Foto geht mit dem Speichern. Bis dahin ist es nur ausgewählt, und „Abbrechen“ nimmt es zurück. Steht der Kontakt, aber das Foto hat sich nicht geändert, sagt der Kern genau das.
- Ein Kontakt aus einem Verzeichnis lässt sich nur ansehen. Das Handy zeigt ihn als Liste seiner Angaben, je ein Halt für den Screenreader, der Desktop in gesperrten Feldern.

### 3.37 Die Erinnerungen eines Formulars

Termin, Aufgabe und Kalender-Einstellungen haben denselben Editor für Erinnerungen. Was er zeigt und was eine Änderung daraus macht, rechnet `cal_core::reminder_rows` (`shared/reminders.ts`); die Oberfläche hält nur die Liste.

- `reminders_shown` gibt je Erinnerung eine Zeile: ihre Art, die Arten zur Wahl mit ihren Namen und die Felder dazu (Anzahl und Einheit, Tage, Uhrzeit, fester Zeitpunkt, wo sie gilt). Angeboten wird eine Art nur, wo sie ankommt; eine, die eine Erinnerung schon hat, bleibt immer in der Wahl.
- `reminders_with` nimmt eine Änderung und gibt die neue Liste. Dieselbe Art noch einmal zu wählen ändert nichts.
- Ein Kalender, den Aperio nicht beschreiben kann: Seine Erinnerungen kommen als Sätze zum Lesen, eigene lassen sich daneben anlegen. Ein Kalender des Telefons: ein Satz, warum es hier keine gibt, und sonst nichts, auch in seinen Einstellungen.
- Eine Erinnerung per E-Mail ist eine Art für sich und sagt, wann sie kommt. Vorher stand sie als „Vor Beginn“ da, ohne Zeit.
- Die Standard-Erinnerungen eines Kalenders schreibt `set_default_reminders`. Der Host fragt nach, bevor eine angehängt wird, die dort nicht ankäme.
- Bei der Oberfläche bleibt, was mit dem Tippen zu tun hat. „120 Minuten“ werden erst zu zwei Stunden, wenn du das Feld verlässt, und 00:00 als Uhrzeit, für den Kern der ganze Tag, lässt das Feld stehen, in dem du gerade tippst.
- Eine entfernte Zeile wird angesagt, und der Fokus bleibt im Formular.
- Bei einer Aufgabe gibt es jede Art in jeder Liste. Behält Aperio eine davon selbst, weil die Liste sie nicht speichert, sagt das ein Satz unter den Zeilen (`RemindersShown`); dafür nennt die Oberfläche, was die Liste behält (`RemindersOf::Task { keeps }`).

### 3.38 Das Formular eines Kontos

Was ein Konto braucht, erklärt sein Adapter in seinem Manifest. Der Kern macht daraus das Formular, prüft es, schreibt und sagt, was daraus wurde (`host_core::account_form`, `host_core::account_actions`; `shared/accountActions.ts`). Die Oberflächen zeichnen Felder und kennen keinen Anbieter.

- `account_form` gibt das Formular ausgefüllt: für ein neues Konto mit den Vorgaben des Adapters, für ein vorhandenes mit dem, was gespeichert ist, ohne Passwörter. Client-ID und Client-Secret stehen nur darin, wenn dieser Build keine eigenen hat. Auch der Ordner auf diesem Gerät als Sync-Ziel hat so ein Formular.
- Fehlt etwas oder steht bei einer Zahl keine, sagt der Kern es mit dem Namen des Feldes, bevor etwas geschrieben wird oder eine Anmeldeseite aufgeht (`account_refused`).
- Eine Anmeldung beim Anbieter öffnet die Oberfläche, weil jedes System das anders macht. Das Handy bekommt die Adresse vom Host und reicht die Antwort so zurück, wie sie kam (`begin_sign_in`, `finish_sign_in`). Der Desktop hat bis zum Umbau seiner Google- und Microsoft-Anmeldung eigene Befehle (`desktop/src/api/browserSignIn.ts`).
- Jede Zeile der Kontenliste sagt selbst, was man mit ihr machen kann (`offers`) und wie sie wieder Zugang bekommt (`repair`: etwas eingeben, mit dem Namen des Feldes, oder neu anmelden).
- Vor dem Entfernen fragt der Kern, und die Frage nennt, was dort noch nicht angekommen ist.
- Der Hinweis zu Kontakten kommt mit der Antwort auf das erste Konto, das welche mitbringt. Welche Datenschutzerklärung dazugehört, steht im Manifest des Adapters (`privacy_policy`).

### 3.39 Die Seite der Synchronisation

Wo dieses Gerät synchronisiert, welche Konten dafür taugen, wer teilnimmt und wie die letzten Läufe ausgingen, sagt der Kern in Worten (`host_core::sync_actions`; `shared/syncActions.ts`). Er fragt, schreibt und sagt auch, was daraus wurde. Die Oberflächen zeichnen und setzen den Fokus.

- `sync_page` gibt die Seite: ob dieses Gerät synchronisiert, über welches Konto, und die Konten, die einen Datensatz halten können, nach Art gruppiert. Jedes sagt, was es für die Synchronisation ist, wie der Knopf heißt, der es wählt, und welchen Fingerabdruck seines Servers du bestätigt hast.
- Einen Ort zu wählen ist ein Aufruf für beide Wege (`choose_sync_place`): ein vorhandenes Konto in den Einstellungen, ein ausgefülltes Formular beim ersten Start. Der Kern fragt der Reihe nach, was er wissen muss: ob du dem Server traust, und ob dieses Gerät einem Datensatz beitreten soll, der dort schon liegt. Fehlt eine Passphrase oder passt sie nicht, sagt er das, bevor er nach dem Beitreten fragt (`asks_passphrase`), und nichts hat sich geändert.
- Welche Orte der erste Start anbietet, sagt `new_sync_places`: die, zu denen ihr Formular alles sagt. Wo man sich im Browser anmeldet, braucht es erst ein Konto; ein Satz sagt, wie du dahin kommst. Der Kern kennt dafür keine Anbieter. Jeder Adapter sagt selbst, ob er nur Speicher ist, ob man sich anmeldet und wonach ein Konto heißt, dem niemand einen Namen gab (`named_after`).
- Trennen, einen Fingerabdruck verwerfen, die Verschlüsselung ein- oder ausschalten, ein Gerät von der Liste nehmen und das Protokoll leeren fragen vorher, auf beiden Oberflächen mit denselben Worten.
- Eine Änderung am Datensatz wartet auf einen laufenden Abgleich. Die Frage kommt trotzdem sofort, gewartet wird nach der Antwort.
- Leerzeichen um eine Passphrase zählen nie.
- Wie ein Gerät heißen könnte, weiß nur die Oberfläche (der Name des Rechners oder des Telefons). Sie schlägt ihn vor; gespeichert wird er erst, wenn du es willst.

### 3.40 Die Wiederholung eines Termins

Was die Felder der Wiederholung halten, rechnet der Kern (`cal_core::event_repeat`); sie gehören zum Formular des Termins (§3.42). Die Oberflächen zeichnen sie, und beide benutzen dieselben Regeln.

- `EventRepeat` hält die Auswahl und dazu die Regel, für die sie steht. Solange niemand etwas ändert, bleibt die Regel wörtlich, auch eine, die die Felder nicht ganz zeigen können. Dann sagt der Editor sie in Worten.
- Eine Änderung schreibt die Regel neu. Nennt sie keinen Tag im Monat oder im Jahr, bleibt es der des Beginns, bis du einen wählst. Ein Ende, das niemand angefasst hat, bleibt, wie es geschrieben war.
- „Wiederholen am“ bietet die Tage an, die der Beginn hergibt (der 24., der vierte Dienstag, in der letzten Woche auch der letzte), und den Tag der Regel, wenn er ein anderer ist. Die Worte sind dieselben, mit denen Aperio eine Wiederholung sonst beschreibt.
- Was der Kalender nicht speichern kann, steht in `EventRepeatShown`: am Desktop ausgegraut, am Handy weggelassen, die eigene Auswahl bleibt auf beiden zu sehen.
- Ein Intervall kommt zurück, wenn du auf dem Weg zu einer anderen Häufigkeit eine überspringst, die keines kennt.
- „Bis Datum“ beginnt mit dem Tag des zehnten Termins. Ein Datum, das noch nicht fertig getippt ist, ändert nichts.

### 3.41 Die Gäste eines Termins

Wen du einlädst, prüft der Kern schon beim Eintragen (`cal_core::guests`; `shared/guests.ts`), auf beiden Oberflächen gleich.

- Ein Gast hat eine Mailadresse, allein oder mit Namen davor. Alles andere wird abgewiesen und bleibt im Feld stehen.
- Niemand steht zweimal auf der Liste: Verglichen wird die Adresse, ohne Groß und Klein.
- Der Organisator wird abgewiesen, mit dem Satz, dass er ohnehin zum Termin gehört. Bei einem gespeicherten Termin ist es der, den er nennt, sonst deine Adresse bei dem Konto, wo Aperio sie kennt und der Kalender sagt, dass das Konto organisiert (`Calendar::organized_by_account`). Ein zweiter Kalender bei Google organisiert selbst: Dort kannst du Gast sein.
- `guest_offers` bietet höchstens acht passende Kontakte an, nur solche mit Adresse, und keinen, der schon eingeladen ist.
- Der erste Vorschlag ist der, mit dem es weitergeht. Hast du eine ganze Adresse getippt, ist es nur der mit genau dieser Adresse; sonst zählt, was du getippt hast.

### 3.42 Das Formular eines Termins

Der Editor hält ein Formular (`EventForm`), und der Kern rechnet, was ein Feld mitnimmt, was gezeigt wird und was ein Speichern schreibt (`cal_core::event_form`; `shared/eventForm.ts`). Die Oberflächen zeichnen Felder, setzen den Fokus und sagen an.

- **Öffnen** ist ein Aufruf an den Host (`open_event`), für einen neuen Termin, einen aus einer Datei und die Zeile einer Ansicht. Bei einer Serie fragt er zuerst, wie viel davon du meinst, und liest dann, was dazugehört. Wer aus einer Erinnerung kommt, wird nicht gefragt; das Formular zeigt dann „Anwenden auf“. Gibt es den Termin nicht mehr, sagt er das, und kein leerer Editor geht auf.
- **Ändern** ist eine Regel (`event_form_with`): Sie nimmt das Formular und eine Änderung und gibt das neue Formular mit dem, was dazu anzusagen ist. Wo sie erst etwas wissen muss, etwa welcher Wochentag nach einem Wechsel der Zeitzone gilt, fragt sie. Ändert dabei jede Antwort etwas, sagt die Frage das (`leaves_first`), und der Fokus steht zuerst auf dem Knopf, der alles lässt. Titel, Ort, Beschreibung, Farbe und „Teilnehmer benachrichtigen“ nehmen nichts mit; die setzt die Oberfläche selbst.
- **Zeigen**: `event_form_shown` sagt, welche Felder es gibt, wie sie heißen, was daneben steht und was nur zu lesen ist. Beide Oberflächen haben dieselben Hinweise in derselben Reihenfolge.
- **Datum und Uhrzeit** hält der Kern, wie sie getippt sind, je Rand auf seiner Uhr (`cal_core::typed_times`). Solange niemand tippt, bleibt der gespeicherte Zeitpunkt. Eine Uhrzeit, die es wegen der Zeitumstellung nicht gibt, steht als Satz am Feld, auf jeder Uhr.
- **Die Zeitzonen** wählst du aus einer Liste, die der Kern sucht, gruppiert und beschriftet (`zone_picker`).
- **Speichern** ist ein Aufruf (`save_event`) mit dem Formular. Der Kern prüft zuerst und sagt den ersten Grund, der dagegen spricht; dann kommen die Fragen zur Zeitzone und zu dem, was der Kalender nicht behalten kann.
- **Während der Editor offen ist**, kann der Termin einen Link zu einem Meeting bekommen. `event_form_linked` trägt ihn ein und lässt stehen, was du inzwischen getippt hast.
- Bei der Oberfläche bleibt: wann eine Änderung angesagt wird (die Pfeiltasten in der Wiederholung ändern jedes Mal etwas, gesagt wird es beim Verlassen), wohin der Fokus geht, wenn ein Feld ein anderes wird, und wie der offene Editor überlebt, wenn ein anderer Dialog darüber liegt.

### 3.43 Die Einladung als Datei

Welche Gäste nach einem Speichern oder Löschen was erfahren sollen, entscheidet der Kern (`host_core::invitation_send`): eine Einladung, eine Aktualisierung oder eine Absage, an alle oder nur an die, die jemand herausgenommen hat. Die Antworten von `save_event` und `remove_event` bringen diese Mails mit, jede mit ihrer Frage und ihren Knöpfen, in der Reihenfolge, in der sie angeboten werden. Bittest du selbst darum, gibt `invitation_of` sie.

- `invitation_files` schreibt die Dateien. Bekommt jemand eine eigene Mail, weil er nur zu einzelnen Terminen der Serie eingeladen ist, fragt der Kern vorher und nennt ihn.
- Übergeben wird auf jeder Oberfläche anders: am Desktop an das Mailprogramm, auf dem Handy an den Mail-Verfasser oder das Teilen-Menü. Sie sagt dem Kern, wie weit jede Mail kam (`invitation_handed`), und er macht daraus den Satz.
- Noch einmal verschicken lässt sich nur, was gar nicht hinausging. Kam ein Teil an, bekämen ihn die Gäste sonst doppelt; der Dialog schließt dann, und Aperio sagt, welche Mail fehlt.
- Eine Serie liest der Kern beim Verschicken neu. Was gelöscht wurde, geht so hinaus, wie es zuletzt stand.

### 3.44 Die Antworten auf eine Einladung

`event_answers` sagt zu einem geöffneten Termin, was die Gäste geantwortet haben oder was du selbst antworten kannst (`host_core::event_answers`). Wer du bist, nimmt der Kern aus der Adresse, die er zuletzt von dem Konto kannte, und fragt nur, wenn er noch keine kennt.

- Hast du eingeladen, stehen die Antworten der Gäste einmal da, je Gast eine Zeile, egal ob der Anbieter einlädt oder Aperio per Datei. Vorher standen sie bei einem per Datei eingeladenen Termin manchmal doppelt im Editor. Ein solcher Termin ist immer deiner, dafür wird kein Konto gefragt.
- Bist du eingeladen, gibt der Kern die drei Antworten mit ihren Knöpfen und die, die gerade gilt.
- `answer_invitation` bekommt den geöffneten Termin, seinen Platz in der Serie, wie viel von ihr gemeint ist, und deine Antwort. An wen sie geht, entscheidet der Kern, und nie bekommt die Serie die Antwort, die einem Termin galt. „Diesen und alle folgenden“ kann kein Anbieter beantworten; das sagt das Formular (`answer_note`), bevor jemand drückt.

### 3.45 Das Meeting eines Termins

Was der Editor zum Online-Meeting eines Termins zeigt und tut, kommt aus dem Kern (`host_core::event_meetings`, `offered.rs`; `shared/eventMeeting.ts`).

- **Beitreten**: `conference_shown` findet das Meeting in Ort und Beschreibung, wer immer es angelegt hat, und nennt den Knopf und die Angaben. Zuerst steht, was Aperio selbst ausliest, dann die Zeilen der Einladung; derselbe Wert steht nicht zweimal da.
- **Zeigen**: `event_meeting` antwortet gleich mit dem, was hier bekannt ist: noch keines möglich (und warum), eines zu machen oder eines, das da ist. Wissen die Konten mehr, fragt die Oberfläche danach (`look_for_meeting`). Solange das läuft, lässt sich keines anlegen, sonst stünde ein zweites daneben.
- **Tun** ist ein Aufruf (`change_meeting`) für alle drei: anlegen oder den eigenen Raum verlinken, übernehmen, entfernen. Vor dem Entfernen fragt er. Er antwortet mit dem Satz, dem gespeicherten Termin und dem, was der Editor danach zeigt.
- Bei einer Serie sagt die Oberfläche, wie viel davon gemeint ist. Zu welcher Zeile das Meeting dann gehört, entscheidet der Kern.
- Was erst zurückkommt, wenn der Editor zu ist oder etwas anderes zeigt, landet dort nie in den Feldern. Schlug es fehl, wird es eine Meldung.
- Bei der Oberfläche bleiben die Felder zum Anlegen (Konto, Sprache) und wohin der Fokus geht, wenn ein Knopf ein anderer wird.

### 3.46 Schließen, ohne zu speichern

Wer in einem Editor (Termin, Aufgabe, Kontakt) etwas getippt hat und ihn schließt, wird gefragt: „Änderungen verwerfen?“ (`Sure::to_discard`, `shared/unsaved.ts`). Der Fokus beginnt auf „Weiter bearbeiten“.

- Ob etwas verloren ginge, sagt der Kern (`event_form_changed`, `task_form_changed`, `contact_form_changed`). Verglichen wird mit dem Formular, wie es wäre, hätte niemand etwas getippt. Was das schnelle Hinzufügen mitgibt, gehört also dazu, ebenso, was von selbst kommt: der Status, der den Unteraufgaben folgt, ein Abschnitt, den es nicht mehr gibt.
- Was nicht zählt, zählt auch hier nicht: eine leere Zeile für eine Telefonnummer, eine Uhrzeit ohne Tag, das Intervall einer Aufgabe, die sich nicht wiederholt.
- Was du zurücknimmst, ist wieder, wie es war: Verglichen wird, was in den Feldern steht, nicht der Weg dorthin.
- Mit zählt, was noch in einem Feld steht und nicht eingetragen ist: ein Gast, eine Unteraufgabe, Name und Farbe eines Abschnitts. Beim Speichern geht eine getippte Unteraufgabe mit, wie der getippte Gast.
- Wessen Adresse ein Konto hat, wird hinter der Antwort gefragt, wenn es noch niemand weiß (`ReadHost::address_so_far`). Der nächste Editor kennt dann den Organisator.
- Am Handy gilt das für jeden Weg hinaus, auch die Geste und die Zurück-Taste (`useUnsaved`). Nach dem Speichern oder Löschen fragt nichts.

### 3.47 Reste der Ansichten

- **Wer du in einer Liste bist**, sagt der Host für alle Listen auf einmal (`own_people`, `shared/ownPeople.ts`). Er antwortet mit dem, was notiert ist. Ein Konto, das es nie gesagt hat, fragt er hinter der Antwort. Sobald es antwortet, gilt die Liste als neu gelesen, und die Ansichten lesen nach. Das gilt auch, wenn der Kern es bei etwas anderem erfährt, etwa beim Abhaken. Im Editor einer Aufgabe fragt `task_current_user`, auch bei einem Konto, das wartet.
- **Die Reihenfolge eines Tages** steht im Kalenderfenster (`WindowDay::in_order`): Termine und Aufgaben mit Uhrzeit, wie die Uhr geht. Beginnt beides zugleich, steht der Termin zuerst.
- **Die Überschriften der Aufgabenliste** nennt der Kern als Satz (`GroupHead::title`), mit der Anzahl.
- **Wann etwas Neues beginnt**, das nur nach Tag und Uhrzeit gefragt wird: `first_start`, dieselbe Regel wie im Formular (§3.42).
- **Ob ein gewählter Abschnitt noch da ist**: `section_is_gone`. Welche Abschnitte die Liste hatte, solange sie zu sehen war, merkt sich die Oberfläche.

Bei den Oberflächen bleibt, was sie zeichnet: Datum und Uhrzeit in der Sprache des Geräts, welcher Tag heute ist, womit ein Feld beginnt und was es zeigt, solange etwas lädt.

## 4. Stufen

| Stufe | Inhalt |
| --- | --- |
| 0 | Fehler, die die Vermessung gefunden hat |
| 1 | Fundament: 1-1 ein Regelaufruf, 1-2 Host-Kiste mit benanntem Aufruf und das Handy darauf, 1-3 Ereignisse, 1-4 der Desktop darauf, 1-5 Meldungen und Fehlersätze, 1-6 Frage und Antwort, 1-7 eigene Version des Kerns für den Abgleich, Linux-Prüfung für ARM |
| 2 | Lesen: Ausrollen (erst der Host, dann ohne Warten), Kalenderfenster, Farben, Einstellungen, Sichtbarkeit, Zeitpläne, Listen und Seitenleiste |
| 3 | Schreiben: Löschen, Speichern und Teilen, Verschieben und Kopieren, Aufgaben, Gruppen-Übertrag, Import, Tagesstart |
| 4 | Formulare: Aufgabe, Termin, Kontakt, Konto |
| 5 | Grenzen im Repository: `desktop/` und `mobile/` bauen je nur mit sich und dem Kern, Texte und Typen geteilt, CI je Ordner |
| 6 | Auszug: erst das Handy, dann der Desktop, je mit dem Kern als Submodul; dann Adapter, Website und dieses Repository |
| 7 | Das reMarkable |

Jeder Umzug löscht im selben Pull Request die alte Fassung mit ihren Tests.

Formulare im Kern merken sich nichts: Die Oberfläche hält die Felder, der Kern rechnet aus ihnen den nächsten Zustand. Frei getippter Text bleibt im Feld, der Kern ändert ihn nur, wenn eine Regel es verlangt; sonst bricht das Diktat auf dem iPhone ab.

### 4.1 Was wo liegt (Stufe 5)

Jeder Ordner baut, prüft und testet mit dem, was in ihm steht, und mit dem Kern. Was heute `..` heißt, ist nach dem Auszug das Submodul `core/`.

- **Der Kern** ist der Hauptordner: `crates/`, `locales/`, `shared/` und `xtask/`. Er baut keine App. Seine Pakete für TypeScript braucht er nur, um `shared/` zu prüfen.
- **Der Desktop** ist `desktop/` (bis zu seinem Auszug, §4.2) mit eigenem Cargo-Workspace, eigenen Paketen und eigenem `xtask`. Seine Crates nennen die des Kerns über den Pfad. Was `shared/` an Paketen braucht, findet es beim Desktop (`dedupe` in `vite.config.ts`, `paths` in `tsconfig.json`), auch wenn im Hauptordner nichts installiert ist.
- **Ein Adapter** ist ein eigenes Repository (§4.3). Was Aperio von jedem verlangt, prüft er selbst, mit einer Zeile in `tests/aperio.rs` (`crates/adapter-checks`). Die eigenen Kalender (`adapter-local`) und der Gerätekalender (`adapter-device-calendar`) sind keine Plugins und bleiben unter `crates/`.
- **Das Handy** ist `mobile/` (bis zu seinem Auszug, §4.2) mit eigenen Paketen, eigener Typprüfung und eigenem Lint. Seine Anbindung an den Kern ist `mobile/rust/` (Crate `cal-ffi`), ein eigener Cargo-Workspace; ihre Bibliothek und die daraus erzeugten Bindings landen wie bisher in `mobile/modules/cal-ffi/`. Die Pfade für die Typen dessen, was `shared/` braucht, stehen in `tsconfig.types.json` und nicht in `tsconfig.json`: Metro folgt den Pfaden dort und packte sonst Typen statt Code ein. Die zwei Vereinbarungen über den Gerätekalender (`shared/contracts/device*.json`) bleiben beim Kern, weil er liest, was die Brücken schreiben.
- **Im Release** baut Cargo Bibliotheken klein, die eigenen Crates schnell. Für den Workspace einer App sind die Crates des Kerns Bibliotheken; deshalb nennen `desktop/Cargo.toml` und `mobile/rust/Cargo.toml` jede einzeln, und je ein Test vergleicht die Liste mit der Lockfile.
- **Die Texte** des Kerns und die, die mehrere Apps sagen, stehen in `locales/`. Was nur eine App sagt (ihre Knöpfe, ihre Fenster), steht in `desktop/locales/` und `mobile/locales/`; i18next sieht dort nach denen des Kerns nach (`fallbackNS`). Ein Test je App vergleicht beide Sprachen, verbietet doppelte Schlüssel und nennt jeden Schlüssel, den der Code der App sagt und den niemand hat: Fällt im Kern ein Text weg, den eine App noch braucht, ist sie beim Nachziehen rot (`shared/testing/texts.ts`).
- **Ein Test** steht neben dem, was er prüft: die des Geteilten in `shared/`, die einer App bei ihr. Alle fragen den echten Kern als WebAssembly.
- **GitHub** prüft jede App in einem eigenen Ablauf (`desktop.yml`, `mobile.yml`) und baut nur in dem des Desktops Pakete. Der Ablauf des Kerns (`ci.yml`) kennt keine App.

### 4.2 Die Apps in eigenen Repositorys (Stufe 6)

Die Repositorys liegen unter `aperio-cal/`. Jede App hat ihre Geschichte mitgenommen: Was in ihrem Ordner lag, steht dort im Hauptordner, mit allen Commits davor.

- **Das Handy** ist `aperio-cal/mobile`. In seinem Hauptordner liegt, was hier `mobile/` war, die Anbindung in `rust/`. Der Kern ist dort das Submodul `core/` und zeigt auf genau einen Commit.
- **Der Desktop** ist `aperio-cal/desktop`: `src-tauri/`, `src/` und `xtask/` liegen in seinem Hauptordner, der Kern im Submodul `core/`. Sein Ablauf auf GitHub baut die Pakete zum Herunterladen, signiert den Mac-Bau und lässt ihn von Apple prüfen. Eine Version entsteht, wenn dort ein Tag gesetzt wird, der die Version aus `Cargo.toml` nennt.
- **Ein neuer Kern** kommt in eine App, indem sie das Submodul weiterstellt und ihre Prüfungen laufen lässt. Welche Fassung sie benutzt, bestimmt also sie. Eine Änderung im Kern macht keine App kaputt, sie zeigt sich erst beim Weiterstellen: an der Typprüfung, an den Tests der Texte und an der Lockfile, die vollständig sein muss.
- **Wer etwas ändert, das eine App benutzt**, probiert es dort mit dem Submodul auf dem eigenen Zweig, bevor es in den Kern kommt.
- **Fehlerberichte, TODO.md und die Entwürfe** bleiben beim Kern. Die Website mit der Hilfe ist `aperio-cal/website`; ein Pull Request mit einer sichtbaren Änderung nennt seinen für die Hilfe.
- **Zugangsdaten** für die Veröffentlichung liegen nur in dem Repository, das sie braucht.

### 4.3 Die Adapter in eigenen Repositorys (Stufe 6)

Jeder Adapter hat sein Repository, `aperio-cal/ews` und so weiter. Der Kern kennt keinen, und jede App holt sich die, die sie will.

- **Ein Repository** hat zwei Crates, den Adapter und sein Plugin, mit eigenem Cargo-Workspace und eigener Lockfile. Es baut und testet für sich. Die Crates des Kerns (`cal-core`, `plugin-sdk` und die wenigen anderen) holt es aus dessen Repository.
- **Eine App** nennt jeden Adapter mit einer Zeile in ihrer `Cargo.toml`, als Git-Abhängigkeit mit einem Tag. Dieselbe Datei lenkt mit `[patch]` alle Crates des Kerns auf ihr Submodul `core/` um. Adapter und App bauen so gegen denselben Kern, und es gibt jede seiner Crates genau einmal. Welchen Kern ein Adapter für seine eigenen Tests nimmt, spielt dabei keine Rolle.
- **Einen neuen Stand** eines Adapters holt eine App, indem sie den Tag ändert. Passt er nicht zu ihrem Kern, baut sie nicht.
- **Die Liste der Adapter** steht in der App: je eine Zeile, die `linked()` des Plugins an den `PluginManager` gibt. `adapter_checks::together` prüft dort, dass sich ihre Adapter vertragen.
- **Die ladbaren Bibliotheken** gehören zum Desktop, denn nur er lädt zur Laufzeit. Je Adapter liegt dort eine kleine Hülle, und `stage-plugins` und `pack-plugins` gibt es nur dort.
- **Der Kern** testet mit Muster-Plugins statt mit echten Adaptern (`crates/sample-plugins`): acht ganze Plugins von niemandem, jedes mit eigenem Manifest. Sie erreichen kein Netz und antworten nur, was ein Test braucht. Vier davon baut er als Bibliotheken, packt sie ein und lädt sie, denn ob sich ein Plugin laden lässt, muss der Kern selbst wissen.
- **Ein Konto ohne Adapter** bleibt auf dem Gerät und sagt, dass kein Adapter es bedient. Das kommt vor, sobald nicht mehr jede App jeden Adapter hat.

### 4.4 Das reMarkable (Stufe 7)

Die dritte Oberfläche ist `aperio-cal/remarkable`, für die Tablets von reMarkable. Erprobt ist sie auf dem Paper Pro Move im Entwicklermodus. Die Recherche dazu ist vom Juli 2026.

Entschieden:

- **Umfang** (Toni): Termine und Aufgaben ansehen, anlegen und bearbeiten, mit dem vollen Wiederholungs-Editor. Keine Erinnerungen zur Uhrzeit, weil dem Gerät dafür alles fehlt, und keine Vorgabe zur Barrierefreiheit, weil es keinen Screenreader hat.
- **Konten kommen über den Abgleich** (Toni, 2026-12-31): Das Tablet tritt dem verschlüsselten Abgleich bei und bekommt die Konten samt Zugang von dort. Auf dem Tablet gibst du nur den Abgleichort und das Passwort der Verschlüsselung ein. Anmelden im Browser gibt es dort vorerst nicht.
- **Konten und Abgleich auf dem Tablet** (Toni, 2027-01-01): In den Einstellungen lassen sich Konten anlegen, prüfen, ändern, umbenennen und entfernen, mit den Formularen, die die Adapter angeben. Konten, die sich im Browser anmelden (Google, Microsoft 365, Webex, Dropbox), kommen weiter über den Abgleich. Unter „Synchronisierung“ wählst du den Ort, schaltest die Verschlüsselung, benennst die Geräte und entscheidest Konflikte. Verdichten und das Protokoll des Abgleichs bleiben Desktop und Handy vorbehalten.
- **Aufbau:** ein eigenes Programm in Rust mit `aperio-host` darin und eine Oberfläche in QML, die im Fenster der Tablet-Software läuft. Dazwischen steht AppLoad, das beide startet und Nachrichten zwischen ihnen weiterreicht. Eine WebView gibt es auf dem Gerät nicht.
- **Eigene Anbindung an AppLoad:** AppLoad steht unter der GPL, Aperio unter MIT oder Apache 2.0. Darum schreibt Aperio die Gegenstelle zu dessen Protokoll selbst und übernimmt keinen Code von dort.
- **Adapter** sind fest eingebunden wie am Handy. Plugins lädt das Tablet keine.
- **Passwörter** liegen in einer Datei neben der Datenbank, die nur ihr Besitzer liest. Einen Schlüsselspeicher hat das Tablet nicht; die Partition, auf der beide liegen, verschlüsseln die Paper-Modelle selbst. Vom reMarkable 1 und 2 ist das nicht belegt: Dort fragt Aperio einmal mit Ja oder Nein, bevor es die ersten Zugangsdaten speichert (Toni, 2027-01-01).

- **Das Programm beschreibt jeden Bildschirm ganz**, die Oberfläche zeichnet ihn nur und schickt zurück, was getippt wurde. So lässt sich dieselbe App am Rechner in einem Terminal bedienen, auch mit Screenreader, und jeder Bildschirm ohne Tablet prüfen.
- **Zeitzone:** Das Tablet läuft auf UTC und kennt keine andere. Aperio fragt beim ersten Start danach, merkt sich die Antwort und läuft auf dieser Uhr (`TZ`). `ical_mapping::zone_definitions::device_zone` ist die eine Stelle im Kern, die nach der Zone des Geräts fragt, und richtet sich danach.
- **Jeder Bildschirm steht möglichst auf einer Seite** (Toni, 2026-12-31). Was etwas zu lang ist, wird kleiner gezeichnet, bis auf 78 %. Was auch dann nicht passt, etwa die Liste der Zeitzonen, behält die normale Größe und wird **in Seiten geblättert**, weil Rollen auf dieser Anzeige schmiert. Keine Zeile steht auf zwei Seiten.
- **Tag und Woche gibt es als Liste und im Stundenraster**. Vorgabe sind die Liste für den Tag und das Raster für die Woche. Das merkt sich das Tablet für sich. Welche Stunden das Raster zeigt, kommt mit dem Abgleich („Sichtbare Stunden“). Sind keine eingestellt, reicht es von 7 bis 22 Uhr, weil ein ganzer Tag dort zu klein würde. Was außerhalb liegt, steht darüber und darunter.
- **Andere Tablets** (Toni, 2027-01-01): Alle Maße in der Oberfläche sind die des Move. Die anderen haben gröbere Punkte, also zeichnet `ui/Sheet.qml` dort alles kleiner, und Schrift und Knöpfe sind in der Hand gleich groß. Welches Tablet es ist, sagt das System (`src/device.rs`); ein unbekanntes gilt als Move. Auf der größeren Fläche steht **eine breite Spalte**, keine zwei Seiten nebeneinander. Die Farbe ist nirgends das einzige Zeichen: Hat ein Termin oder eine Aufgabe eine eigene, steht ihr Name dabei, und im Raster steht der Kalender hinter dem Titel, wo Platz ist.
- **Zwei Programme:** `aperio-paper` für Paper Pro, Paper Pro Move und Paper Pure (64 Bit), `aperio-remarkable-1-2` für die beiden älteren (32 Bit). Das zweite startet in der CI in einem Emulator. Außer dem Move gilt jedes als nicht erprobt, bis es jemand getan hat.
- **Gedreht** wird das Bild vom Tablet selbst, so wie man es hält (Toni, 2026-12-31). Aperio ordnet nur neu an, was es zeigt. Ein eigenes Querformat hat es nicht.
- **„Ansicht“** in der Leiste sammelt, was du siehst: Liste oder Raster, welche Kalender und Aufgabenlisten. Das gilt nur für dieses Tablet.
- **„Einstellungen“** im Menü sind die des Kerns und gelten auf allen Geräten (Toni, 2026-12-31). Angeboten wird nur, was auf dem Tablet etwas bewirkt: also nichts zu Erinnerungen, Klängen, Tagesstart und Aussehen. Allein die Zeitzone gehört dem Tablet. Die Sprache folgt der Einstellung, „Systemsprache“ ist die des Tablets.
- **Die Oberfläche gehört zum Programm:** Qt behält eine einmal gelesene Oberfläche unter ihrem Pfad. Darum liegt sie in einem Ordner, den es nur in dieser Version gibt, und das Programm nennt ihn. Fest ist allein `ui/Main.qml`.
- **Formulare:** Termin und Aufgabe haben je eine Seite mit allen Feldern. Was nicht getippt wird (Tag, Uhrzeit, Zeitzone, Gäste, Wiederholung, Farbe), hat dort eine Zeile und dahinter eine eigene Seite. Ein neuer Termin lässt sich zur Aufgabe machen und zurück. Die Regeln dazu kommen aus `cal_core::event_form` und `cal_core::task_form`.
- **Fragen** des Kerns stehen auf einer eigenen Seite. Solange eine offen ist, zählt nur ein Tipp, der sie beantwortet: Die Anzeige ist langsam, und wer davor noch einmal tippt, meint die Seite von vorher.
- **Mails an die Gäste** kann das Tablet nicht anbieten. Wo der Kern eine nennt, sagt es, dass du ihnen selbst Bescheid geben musst.
- **Installiert** wird eine tar-Datei, die jede Veröffentlichung in `aperio-cal/remarkable` mitbringt. Zwei Befehle bringen sie auf das Tablet.

Grenze: AppLoad 0.6.0 läuft auf den Systemversionen 3.28 und 3.29. Mit jeder neuen muss es erst nachziehen, darum bleiben automatische Updates auf dem Tablet aus. Tonis Gerät hat 3.29.1.

Gemessen auf Tonis Gerät (2026-12-31): Datenbank und Netz laufen dort, und ein Abbruch mitten im Schreiben schadet der Datenbank nicht; ein Programm von Ubuntu 22.04 (ARM) startet ohne Anpassung.

## 5. Ein Verhalten statt zweier

Wo Desktop und Handy sich heute verschieden verhalten, gilt nach dem Umzug eines. Tonis Entscheidungen (2026-12-29):

- **Löschen** fragt überall, auch aus dem Kontextmenü des Desktops, bei Terminen wie bei Aufgaben. Bei einem Serientermin kommt die Auswahl: nur diesen Termin, diesen und alle folgenden, ganze Serie.
- **Schnelles Hinzufügen** eines Termins wählt den zuletzt benutzten Kalender vor. Gibt es ihn nicht mehr oder ist er ausgeblendet, den ersten beschreibbaren.
- **Gäste** eines Termins werden überall geprüft: Ein Eintrag ohne gültige Mailadresse wird gleich abgewiesen.
- **Die Ansicht** (ausgeblendete Kalender, gewählte Listen, Eingeklapptes, Gruppierung) merkt sich jedes Gerät für sich; der Abgleich trägt sie nicht.
- **„Nächste Woche“** beim Planen ist der erste Tag der nächsten Woche nach dem eingestellten Wochenbeginn.
- **Die Ansage nach dem Speichern** ist überall die kurze: „{{title}} hinzugefügt.“ und „{{title}} gespeichert.“

Und am 2026-12-30:

- **Ein geändertes Formular schließen** (Termin, Aufgabe, Kontakt) fragt: „Änderungen verwerfen?“, mit „Weiter bearbeiten“ und „Verwerfen“. Ohne Änderung schließt es sofort.
- **Sich selbst oder den Organisator einladen** geht nicht: Die Adresse bleibt im Feld, und Aperio sagt, dass der Organisator ohnehin zum Termin gehört.

Und zum Auszug, ebenfalls am 2026-12-30:

- **Die Repositories** `aperio-cal/mobile` und `aperio-cal/desktop` sind öffentlich, mit derselben Lizenz wie dieses, und nehmen die Geschichte ihrer Ordner mit.
- **Die Adapter** kommen nicht über den Kern in die Apps: Jede App holt sich ihre selbst und hat damit die Wahl (§4.3). Auch ihre zwölf Repositorys sind öffentlich, mit derselben Lizenz und ihrer Geschichte.
- **Dieses Repository** (Kern, Fehlerberichte, `TODO.md`, Entwürfe) ist seit dem 2026-12-31 `aperio-cal/aperio`, davor `Timtam/aperio`. GitHub leitet die alte Adresse weiter, solange unter `Timtam` kein neues `aperio` entsteht. Cargo unterscheidet Quellen nach dem Text ihrer Adresse: Adapter und Apps müssen den Kern gleich nennen, sonst greift das `[patch]` der App nicht, und der Kern ist zweimal da.
- **Jede App zählt ihre Versionen selbst.** Abgleich und Plugins vergleichen die Version des Kerns (`cal_core::VERSION`). Ist ein Gerät zu alt, sagt Aperio, dass du es dort aktualisieren sollst, und nennt die Version des Kerns als solche. Alle drei stehen im Hauptordner ihres Repositorys: die des Kerns und die des Desktops in `Cargo.toml`, die des Handys in `app.json`.

## 6. Später zu entscheiden

- Geburtstage: Der Host liefert den Namen des Kalenders als Schlüssel plus Listenname.
- Fürs reMarkable: ob sich Konten später auch dort anlegen lassen.
