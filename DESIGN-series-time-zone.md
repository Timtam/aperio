# Zeitzone einer Serie — Entwurf

Status: **entschieden; Stufen 1 bis 4 gebaut (#72 bis #74, Exchange-Zonen bis #169), Stufe 5 (Exchange mit PR 8a, Microsoft 365 #182), Stufe 6 (#183), Stufe 7 (#184), Stufe 8 (#185 bis #192, 116a #195), Stufe 9 (#194), Stufe 10 (#196) und der Kern von Stufe 11 (#198); die Auswahldialoge (Stufe 11) und die Editoren (Stufe 12) folgen nach Tonis Messungen, die Stufen 13 und 14 danach, in der Reihenfolge der Stufenliste (93b).**
Toni hat die Form am 14. und 15. September 2026 festgelegt (Entscheidungen 13b,
14a, 15a, 16b, 17b, 18a, 20a, 21a, 22a, 23b, 24a, 25b, 26a, 29a bis 32a, 38a
bis 43b, 46a bis 49a, 51a bis 53a, 57a, 58a, 61a, 62b, 63a und 64a, dazu die Vorlese-Form F). Die Planung lief in zwei
Runden: drei Varianten mit je einer Gegenprüfung, dann zwei Planer (Bedienung,
Unterbau) mit je einem Kritiker und einer Zusammenführung. Danach wurde dieses
Dokument selbst gegen die Entscheidungen, den Code und die Planung geprüft. Die
Stufenliste am Ende sagt, was in welcher Reihenfolge gebaut wird. Nichts davon
lief bisher auf einem Gerät.

## Der Anlass

Eine Terminserie ohne Zeitzone wiederholt sich in Aperio nach UTC, in den
Ansichten wie in den Erinnerungen. Sie hält dieselbe UTC-Uhrzeit das ganze Jahr
und steht deshalb in Berlin im anderen Sommerzeit-Halbjahr eine Stunde daneben.

Ob so eine Serie UTC wirklich meint oder ihre Zone unterwegs verloren hat, lässt
sich aus den Daten nicht erkennen. Aperio liest `Etc/UTC` von Google und `UTC`
von Microsoft 365, wie jeden der 18 UTC-Namen, als „keine Zone“, und eine
CalDAV-Zeit mit `Z` hat nie eine Zone. Aperio selbst hat Google bisher für jede zonenlose Serie `Etc/UTC`
geschickt.

Toni wollte deshalb eine Auswahl im Editor, statt Aperio raten zu lassen.

## Was eine Zone entscheidet

Ein Einzeltermin ist in Aperio ein fester Zeitpunkt. Seine Zone ändert weder,
wann er stattfindet, noch wann seine Erinnerung kommt.

Bei einer Serie entscheidet die Zone zweierlei:

- ob sie über die Zeitumstellung ihre Uhrzeit hält;
- auf welchen Wochentag sie nahe Mitternacht fällt. Sonntag 23:30 UTC ist im
  Winter Montag 00:30 in Berlin.

Nahe Mitternacht gibt es den einzigen echten Hinweis in den Daten: Die Tage einer
Regel passen nur zu einer der beiden Uhren. Abseits von Mitternacht gibt es
keinen, dort ist die Wahl Tonis Sache.

## Die Entscheidungen

- **13b — nur Serien, Zeiten auf ihrer Uhr.** Die Auswahl gibt es nur bei Serien
  mit Uhrzeit, beim Anlegen und beim Bearbeiten der ganzen Serie. Beginn und Ende
  werden auf der Uhr der gewählten Zone getippt und gezeigt. Eine Serie ohne
  Zone öffnet mit UTC-Zeiten. Einzeltermine bleiben, wie sie sind.
- **14a — „keine Zone“ ist UTC.** Beides ist eine einzige Wahl, angesagt als
  „UTC (ohne Sommerzeit)“. An keinen Anbieter gehen dafür neue Werte.
- **15a — nachfragen, wenn Tage wandern würden.** Aperio nennt, welcher Tag sich
  jeweils ergibt und zu welcher Uhr die Wiederholungstage passen. Eine Regel, die
  sich nicht umschreiben lässt, wird mit Grund abgelehnt.
- **16b — beim Anbieter geänderte Einzeltermine.** Der Zonenwechsel ist erlaubt;
  die Hilfe warnt, wie schon beim Verschieben ganzer Serien (11c).
- **17b — die volle Liste.** Rund 313 Weltzonen von Anfang an, durchsuchbar,
  erzeugt in Rust aus chrono-tz. Für die Liste ohne Suche gekippt durch 118a
  (Regel-Gruppen); die Suche findet weiter jede Zone.
- **18a — Einzeltermine behalten die Anbieter-Zone.** Ein eigener, späterer Fix
  ohne Auswahl. Nicht Teil dieses Entwurfs.
  ↳ Erweitert am 2026-12-01 (Toni): Jeder Termin mit Uhrzeit bekommt eine
  Zone am Beginn und eine am Ende mit Auswahl, die Zonen liegen am Termin
  statt in der Regel, und jeder Knopf steht direkt nach seiner Zeit
  (`DESIGN-event-time-zone.md`, E1 bis E14).
- **20a — was eine Ablehnung entfernt.** Nur die Antwort, die sich nicht umsetzen
  lässt, fällt weg, mit Grund. Der ganze Wechsel wird nur abgelehnt, wenn gar
  keine Antwort geht.
- **21a — „diesen und alle folgenden“** zeigt die Uhr der Serie, mit einem
  Hinweis auf ihre Zone, die dort nicht änderbar ist. (Der zweite Teil ist seit
  K8 aufgehoben, 2026-12-15 in DESIGN-event-time-zone.md: Der Rest bekommt die
  Zonenwahl der ganzen Serie und fragt an seinem ersten Termin; er steht weiter
  auf der Uhr der Serie, bis eine andere Zone gewählt ist.)
- **22a — Zonen, die Exchange nicht speichern kann,** stehen markiert in der
  Liste und sind in Exchange-Kalendern nicht wählbar.
- **23b — Kopien in anderen Kalendern.** Aperio bietet an, die Zone auf die
  Kopien einer Termingruppe mitzunehmen.
- **24a — Serien, deren Tage am Beginn hängen,** werden nicht gefragt, außer sie
  können ihre Tage nicht halten. Die Ansage nach der Wahl nennt den neuen Tag des
  Beginns.
- **25b — zusammengelegte Orte.** Die Liste bleibt bei 312 Zonen. Einen Ort, den
  tzdata mit einer anderen Stadt zusammengelegt hat (Oslo mit Berlin), findet
  die Suche als „Berlin (auch Oslo)“. Gespeichert wird die Zone, auf die er
  verweist.
- **26a — eine Regel für gespeicherte Zonen und die Gerätezone.**
  1. Eine Zone gilt nur, wenn tzdata den Namen kennt und er kein UTC-Name ist.
     Sonst wiederholt sich die Serie nach UTC, auch bei einem Versatz wie
     `+05:30` und bei einer Gerätezone, die tzdata nicht kennt.
  2. Alle 18 UTC-Namen gelten als keine Zone.
  3. Die Erinnerungen fragen dieselbe Regel wie die Ansichten.
  4. Bis Stufe 10 bekommt eine neue Serie die Gerätezone in der Schreibweise des
     Geräts, etwa `Asia/Calcutta`.
- **29a — Normalzeit ab heute.** Die Liste sortiert nach dem kleinsten Versatz
  einer Zone im Jahr ab heute. Dublin und Casablanca stehen damit bei UTC+00:00
  neben London, und jede Serie sieht dieselbe Reihenfolge, auch eine alte.
- **30a — feste Reihenfolge.** Normalzeit, dann Stadt, wie oben. Im Sommer hört
  man dadurch manchmal einen kleineren Versatz nach einem größeren („Adak,
  Amerika, UTC−09:00“ vor „Honolulu, Pazifik, UTC−10:00“).
- **31a — „+5“ ist die volle Stunde.** Ein Versatz ohne Minuten findet nur
  UTC+05:00; für Indien tippt man „+5:30“.
- **32a — tzdata 2025b.** Stufe 3 wird mit den Zeitzonendaten aus chrono-tz
  gebaut. Die Aktualität der Daten ist eine eigene Aufgabe (siehe „Risiken“).
- **Abgelöst am 2026-11-21: jiff und die mitgelieferte tzdata 2026f.**
  chrono-tz ist nicht mehr gepflegt und blieb bei 2025b. Toni hat entschieden:
  - Alle Zonen kommen aus der neuen Kiste `cal-zone`: jiff 1.0 liest die
    tzdata, die jiff-tzdb mitliefert (genau `=1.0.0`, tzdata 2026f). Nur diese
    Daten, nie die Zonendatenbank des Betriebssystems; jiff hat dafür kein
    Feature an. `cal_core::Zone` ist ein Copy-Griff auf einen tzdata-Namen in
    exakter Schreibweise und eine chrono-Zone.
  - rrule ist als `crates/rrule` abgezweigt (0.14.0-aperio.1) und wiederholt
    auf diesen Zonen; chrono-tz ist ganz aus dem Abhängigkeitsgraphen.
  - Die vier POSIX-Namen EST5EDT, CST6CDT, MST7MDT und PST8PDT folgen tzdata:
    seit 2026d eigene Zonen, nie in der Liste, und ohne Windows-Kennung (eine
    Serie unter einem davon geht ohne Zone an Exchange).
  - `cargo xtask tz-list` liest die Namen aus jiff-tzdb und Verweise samt Art
    aus `backward` und `etcetera`, die mit `version`, `LICENSE` und `SOURCE`
    (sha256) in `crates/cal-core/tzdata/` festgehalten sind.
  - Die Exchange-Tabelle kommt aus CLDR release-49: British Columbia, Alberta
    und Manitoba Standard Time für Vancouver, Edmonton/Inuvik und Winnipeg.
    Tonis Exchange-Server kennt sie noch nicht (Live-Test Zonen, 21. November
    2026, Programm `ews-zones`): von seinen 140 Kennungen ist keine der drei
    dabei, und eine Testserie mit einer davon lehnt er mit `ErrorTimeZone`
    ab. Aperio fragt die Liste des Servers (`GetServerTimeZones`) und lehnt
    eine Serie in diesen Zonen dort mit Grund ab (98a, Stufe 7); bis dahin
    ging sie still ohne Zone hinaus. Pacific, Mountain und
    Central Standard Time laufen auf dem Server bis Oktober 2031 wie Los
    Angeles, Denver und Chicago, so wie Aperio sie liest.
  - chrono-Typen bleiben überall; `chrono::Local` liest für die Geräte-Uhr
    weiter die Daten des Betriebssystems.
  - Ein wöchentlicher Lauf (`zone-data-watch.yml`) meldet in einem Issue, wenn
    IANA, jiff-tzdb/jiff, CLDRs windowsZones oder rrule weiterziehen. Eine
    neue IANA-Version, die jiff-tzdb noch nicht mitliefert, steht dort als
    „jiff-tzdb noch nicht da: warten oder Notweg“, ohne roten Lauf. Notweg,
    wenn eine Umstellung zu nah ist: jiff-tzdb aus der neuen Version selbst
    bauen und per `[patch.crates-io]` einsetzen, dann `tz-list` und
    `windows-zones`. Einen geprüften rrule-Stand trägt man in
    crates/rrule/SOURCE unter `reviewed` ein. GitHub schaltet den Zeitplan
    nach 60 Tagen ohne Aktivität im Repository ab; dann läuft er nur von
    Hand wieder an.
  - Eine Zone, die Exchange selbst definiert (232), muss die Uhr auch zum
    ersten Beginn der Serie lesen, nicht nur im Prüffenster: eine feste
    -06:00 seit Dezember 2025 ist Regina, nicht Edmonton.
  - Ganztägige Erinnerungen lesen den Tag als Datum der nächsten
    Mitternacht (±12 h), weil die Vorkommen aus der mitgelieferten tzdata
    kommen und `chrono::Local` die des Betriebssystems liest.
- **Vorlese-Form F.** Der Versatz lautet „UTC−04:00“ mit echtem Minuszeichen
  (U+2212); Toni hat die Formen mit NVDA und VoiceOver verglichen.
- **38a — Live-Test vor dem Merge von Stufe 4.** Stufe 4 schreibt für 170
  gelistete Zonen, die bisher ohne Zone an Exchange gingen, zum ersten Mal eine
  Zone, darunter 31 Windows-Namen, die Aperio nie geschickt hat. Toni schickt
  die Testanfragen, die aus Aperios Code erzeugt sind, vor dem Merge an seinen
  Exchange-Server.
- **39 — der Testserver** ist ein eigener Exchange-Server (on-premises). Die
  Abschaltung von EWS in Exchange Online ab Oktober 2026 betrifft ihn nicht.
- **40a — Lizenzhinweis bei den Daten.** Die CLDR-Datei liegt mit ihrer
  Unicode-Lizenz V3 und einer Herkunftsdatei in `crates/cal-core/cldr/` (bis
  zum Datei-Import in `adapters/ews/adapter-ews/cldr/`), und der Kopf der erzeugten
  Tabelle nennt sie. Eine Seite mit Open-Source-Hinweisen
  in beiden Apps ist eine eigene Aufgabe.
- **41a — der Server wird gefragt.** Ein Exchange-Server lehnt einen
  Windows-Namen, den er nicht kennt, mit `ErrorTimeZone` ab, und das ganze
  Speichern scheitert. Der Adapter fragt deshalb pro Konto einmal, welche Namen
  der Server kennt (`GetServerTimeZones`), und schreibt nur diese. Eine Zone,
  deren Name der Server nicht kennt, ging ohne Zone hinaus; seit Stufe 7
  lehnt Aperio das Speichern mit Grund ab (98a).
- **42a — ganztägige Serien erst nach einem zweiten Test.** Eine ganztägige
  Serie mit Zone verschiebt Exchange auf die Tagesgrenzen der Zone. Welche Regel
  eine ganztägige Serie auf ihrem Tag lässt, klärt ein zweiter kurzer
  Live-Test; bestehende kaputte Serien repariert Stufe 5.
- **43b — die Endzone wird gelesen.** Eine Serie ohne Zone speichert Exchange
  mit der Startzone `Greenwich Standard Time` und der Endzone
  `tzone://Microsoft/Utc`. Diese Endzone heißt: keine Zone.
- **46a — eine ganztägige Serie schreibt nie eine Zone.** Die zweite Runde hat
  gezeigt: Eine Zone macht eine ganztägige Exchange-Serie länger. Stufe 4 bekommt
  deshalb nur diesen Schutz. Die Regel steht einmal im Kern, und die Adapter
  fragen sie. Lesefehler, Update-Regel und Datumsfehler werden eigene Stufen
  nach der dritten Runde.
- **47a — Änderungen behalten die gespeicherte Zone.** *(gebaut, PR 8a)*
  Ändert Aperio einen ganztägigen Exchange-Termin, der schon eine Zone trägt,
  etwa aus Outlook, gehen Beginn und Ende auf Mitternacht in dieser Zone. Die
  Zone selbst bleibt unberührt. Das passt zu 18a und dazu, dass Unberührtes
  wörtlich bleibt. Die dritte Runde hat es bestätigt (R3-1, R3-3, R3-7b). Mit
  PR 8a kam dazu: jede Grenze in ihrer eigenen gespeicherten Zone (233), auch
  in einer Zone, deren Kennung tzdatas eigener Name ist (236), oder einer, die
  Exchange vollständig definiert (232, 239); eine Ausnahme in den Zonen ihrer
  Serie; ist eine Zone nicht lesbar, wird der Tag nicht geschrieben und die
  Person hört den Satz aus 237. Der Titel geht trotzdem durch.
- **48a — ganztägige Serien wiederholen sich an Kalendertagen.** *(gebaut)*
  Aperio wiederholte ganztägige Serien in UTC. Östlich von UTC landete ein
  genannter Wochentag deshalb einen Tag zu spät, bei jedem Anbieter außer
  Microsoft 365 und dem Gerätekalender. Jetzt sagt der Kern, welche Uhr eine
  Serie liest (`cal_core::expansion_clock`): eine ganztägige die Kalendertage
  des Geräts, egal welche Zone sie trägt; eine zonierte ihre Zone; alles andere
  UTC. WELCHE Zone das Gerät hat, gibt der Aufrufer dazu — der Kern liest keine
  Uhr (`event_anchor`). Ansichten, Erinnerungen, Widget und Badge fragen
  dieselbe Regel, und die Ausnahmen einer ganztägigen Serie vergleichen den Tag
  statt den Zeitpunkt, damit ein gestrichener Tag gestrichen bleibt (95).
- **49a — eine gezielte dritte Runde.** Siehe Stufe 4, „Gemessen“.
- **51a bis 53a — wie die dritte Runde läuft.** Toni legt die ganztägigen
  Serien und Termine selbst in Outlook im Web an (51a) und macht die Ausnahme
  selbst (52a). Er meldet eine kurze Liste zurück (53a). Die übrigen
  gespeicherten Werte liest das Skript selbst nach.
- **57a — die Reihenfolge nach der dritten Runde.** Zuerst kommt ein eigener
  kleiner PR für den Ausnahme-Fehler, den die dritte Runde gefunden hat. Danach
  folgt der Lesefehler im Kern (48a). Dann kommt der Exchange-Schreiber mit 47a
  und dem Datumsfehler, danach die weiteren Stufen.
- **58a — der Betreff einer Ausnahme** war eine eigene Aufgabe außerhalb
  dieses Entwurfs und ist seit 2026-09-21 gebaut: eine Ausnahme trägt ihren
  eigenen Betreff, Ort, Text und ihre eigene Erinnerung, weil der Adapter ihr
  eigenes Element jetzt behält, statt es zu lesen und wegzuwerfen.
- **61a — zwei ältere Ausnahme-Fehler vor 48a.** Die Prüfung des
  Ausnahme-Fixes hat zwei ältere Fehler gefunden (siehe TODO): Das Handy ändert
  eine Exchange-Ausnahme nicht direkt, und Verschieben „nur dieses Vorkommen“
  kann ein Duplikat hinterlassen. Beide kommen direkt danach, noch vor 48a.
- **62b — keine Notbremse.** Die Prüfung der Handy-Korrektur (#78) fand: Eine
  geänderte Ausnahme ließ sich nur bei Exchange über ihre Override-Id schreiben.
  Bei CalDAV traf das Speichern die ganze Serie, bei Google scheiterte es. Toni
  wollte dafür keinen schnellen Zwischenstand, der solche Schreibvorgänge nur
  ablehnt, sondern gleich die richtige Lösung.
- **63a — die Adapter lernen es.** CalDAV und Google adressieren eine
  Override-Id wie Exchange: Ändern schreibt nur dieses Vorkommen, Löschen nimmt
  nur dieses Vorkommen heraus, und wer das Vorkommen nicht findet, schreibt
  nichts. Die Handy-Korrektur (#78) und das Ziehen (#79) bleiben, wie sie sind,
  und kommen nach dem Adapter-PR (#80), noch vor 48a.
- **64a — Exchange: lösen wie ein Vorkommen.** Exchange lässt eine Ausnahme
  nicht auf oder über ein Nachbar-Vorkommen ihrer Serie rücken. Der Adapter
  legt sie dann als eigenen Termin zur neuen Zeit an und löscht die Ausnahme
  aus der Serie, so wie Aperio jedes unveränderte Vorkommen einzeln verschiebt.
- **240 bis 242 — die Zone zuerst.** *(gebaut, Zonen-PR, 2026-10-10)* Eine
  neue Zone behält die gespeicherte Uhrzeit, also verschob jedes Ändern, das
  die Uhr eines Exchange-Termins wechselte, ihn um den Versatz: ein
  Einzeltermin aus Aperio, der zur Serie wird; eine ganztägige Serie, die
  Uhrzeiten bekommt; der Zonenwechsel im Editor an einer gespeicherten Serie
  (Stufen 11 und 12, noch nicht gebaut; der Schreibweg ist dafür bereit).
  Ein Ändern schreibt die Zone deshalb zuerst. Nennt sie eine andere Uhr als
  die gespeicherte, folgen Beginn, Ende und Ganztägig, auch unverändert (240),
  und zwar mit den Werten des Servers, wo die Bearbeitung sie festhält (106).
  Dieselbe Uhr unter anderem Namen („W. Europe“ und „Europe/Berlin“) zählt
  nicht als Wechsel. Die Regel kommt zuletzt, auf der Uhr der neuen Zone, und
  nur, wenn sich ihre gebaute Form ändert (241): Ein Zonenwechsel schreibt
  keine Regel, solange erster Tag und Wochentag auf der neuen Uhr gleich
  bleiben, und schreibt sie neu, wo der Wechsel sie verschiebt, etwa nahe
  Mitternacht. Der Live-Test hat alle drei Fälle und Gegenproben gemessen
  (242, Live-Test Zone, 2026-10-10); was er fand, steht in 243 bis 245.
  Aperios eigene Anfrage nach 244 und 245 bestand die vierte und die fünfte
  Runde (N1, N1b, N2, N3; O1, O2).
- **243 — warnen und fragen.** *(PR A gebaut: Kern, Exchange-Adapter, beide
  Editoren; PR B gebaut: Ziehen und Übertragen)* Exchange verwirft alle
  geänderten und gelöschten Vorkommen einer Serie, sobald ein Ändern die
  Uhrzeit ihres Beginns auf der Zone des Beginns oder ihre Dauer ändert: beim
  Zonenwechsel des Beginns (L3a, L3b), auch mit der Regel dazu (M6), und beim
  Verschieben ohne Zone (M3); ebenso ein neues Muster, andere Wochentage oder
  ein anderer Abstand, bei gleichem Beginn (Runde 6, P1, P2). Eine andere
  Zone nur am Ende, mit Beginn und Ende zu denselben Zeitpunkten neu
  geschrieben, behält sie (DESIGN-event-time-zone.md, Live-Runde F7: B8, C1
  bis C4, f7d-D3; ohne eine solche Zone schrieb kein Schritt Beginn und Ende
  neu). Nur den Titel (M4), die Anzahl (M5) oder das Ende
  (ein Enddatum statt der Anzahl, kein Ende; Runde 8, U1 bis U3), auch so,
  dass Vorkommen wegfallen (ein früheres Ende oder eine kleinere Anzahl; Runde
  9, V1, V2), zu ändern, behält sie. Bevor Aperio so schreibt, sagt es das und
  fragt; wie, steht in 246 bis 253.
- **244 — ganztägig bekommt Uhrzeit.** *(gebaut, Zonen-PR)* Die Zone zuerst
  lehnt Exchange an einer ganztägigen täglichen Serie ab
  (`ErrorOccurrenceTimeSpanTooBig`, L2): Es legt deren Tage auf die
  Mitternächte der neuen Zone, zwei Tage lang. Ganztägig aus, Beginn und Ende
  vor der Zone und danach noch einmal nimmt es an, die Serie beginnt dann aber
  einen Tag später (M1, M2): Exchange liest das Startdatum der Regel aus dem
  ganztägigen Tag in UTC neu. Eine wöchentliche nahm die Zone zuerst an
  (Runde 2, B4); Aperio schreibt trotzdem jede ganztägige Serie so. Mit der
  Regel am Ende, auf dem Tag der neuen Zone, landet sie richtig, in einer
  Anfrage wie in zweien (M7, M8). So
  schreibt Aperio es jetzt: Ganztägig aus, Beginn, Ende, Zone, Beginn, Ende,
  Regel, die Regel immer. Auch eine ganztägige Serie, die Outlook schon in
  W. Europe gespeichert hat, wo die Zone also bleibt, landet so richtig,
  täglich und samstags (O1, O2).
- **245 — kein Zonenwechsel, der Vorkommen verwirft.** *(gebaut, Zonen-PR;
  seit 247 eine Frage)* Schreibt ein Ändern Beginn und Ende nur, weil die neue
  Zone eine andere Uhr nennt (240), und hat die Serie geänderte oder gelöschte
  Vorkommen, lehnte Aperio es im Zonen-PR ab und schickte nichts. Seit 247
  fragt es wie bei jedem anderen Neuschreiben (243). Eine Zone, die Exchange
  unter derselben Windows-Zone speichert (Wien statt Berlin: beide „W. Europe
  Standard Time“), schreibt nur die Zone, fragt nicht, und Exchange behält die
  Vorkommen (N3). Paris statt Berlin heißt „Romance Standard Time“ und zählt
  als andere Uhr (240), obwohl beide heute dieselbe Uhrzeit zeigen: An einer
  Serie mit einzeln geänderten Vorkommen fragt Aperio (gelöschte löscht es
  danach wieder). Kein Editor wählt in diesem Stand die Zone einer Serie
  (Stufen 11 und 12). Die Frage nach der Zone trifft deshalb nur ein Ändern
  der Regel, bei dem Aperio selbst eine andere Zone schreiben würde, etwa aus
  einer Kopie mit veralteter Zone. Eine Serie, deren gespeicherte Endzone eine
  andere als ihre Startzone ist, fragt seit 3d von
  DESIGN-event-time-zone.md nicht mehr, wenn Aperio beide Zonen lesen kann:
  Jeder Rand behält seine eigene Zone. Wechselt nur die Uhr des Endes, fragt
  Aperio seit der Live-Runde F7 nicht mehr (Exchange behält die Vorkommen,
  B8, C1 bis C4, f7d-D3), wo Exchange beide Ränder unter einer benannten
  Zone speichert und das Ende unter einer eigenen Id. Ein Rand in einer Zone,
  die niemand kennt, eine Definition an einem Rand, ein Rand als UTC
  (unter jedem Namen dafür oder der 43b-Marke) und ein Ende ohne eigene Zone
  fragen weiter (ungemessen). Eine Kopie, die sich vom Server
  nur in den Ausnahmen unterscheidet, ändert keine Regel: Ein Update schreibt
  sie nie, deshalb schreibt sie weder Zone noch Beginn und Ende (sechste
  Prüfung des Zonen-PRs). Gemessen mit Aperios Anfrage: Die Ablehnung schickt
  nichts, und die Serie bleibt mit ihren Vorkommen, wie sie war (N2). Eine
  ganztägige Serie bekommt 10:00 und 00:30 richtig, ab ihrem ersten Tag (N1,
  N1b).
- **246 — der Adapter erkennt, der Editor fragt.** *(gebaut, PR A)* Nur der
  Adapter sieht am frischen Stand vom Server, ob die Serie geänderte oder
  gelöschte Vorkommen hat und ob die Zone die Uhr wechselt. Er plant, was
  ein Ändern neu schreibt (Beginn und Ende, die Zone, das Muster), zählt,
  was verloren ginge, und schickt ohne Zustimmung nichts:
  `exceptions-would-be-lost` mit Neuschreiben, geändert und gelöscht (seit
  Stufe 2-3f das Feld `loss` des Fehlers, vorher sein Detail
  `{Neuschreiben}:{geändert}:{gelöscht}`). Die
  Editoren fragen damit und schicken dasselbe Speichern noch einmal, mit
  `accepts_exception_loss` auf genau diesem einen Aufruf. Kein
  Kalender-Merkmal: Ob Google Ausnahmen verwirft, verschiebt oder behält, ist
  ungemessen.
- **247 — 245 wird zur Frage.** *(gebaut, PR A)* Der reine Zonenwechsel
  fragt wie jedes andere Neuschreiben, mit dem Satz über die Zeitzone. Wo ein
  Weg noch nicht fragt, sagt er denselben Satz als Ablehnung.
- **248 — keine Serie blind.** *(gebaut, PR A)* Kann Aperio den Stand einer
  Serie nicht lesen, schickt es nichts (`copy-unreadable`): Was sie hält, und
  damit was ein Neuschreiben verwirft, ist sonst unbekannt.
- **249 — das Muster gemessen.** *(gebaut, PR A)* Ein neues Muster bei
  gleichem Beginn, montags und mittwochs statt montags (P1) oder alle zwei
  Wochen (P2), verwirft alle Ausnahmen (Runde 6). Aperio fragt deshalb auch
  dort; Anzahl und Ende fragen nicht, denn Exchange behält dabei beide Arten
  (M5; Runde 8, U1 bis U3; Runde 9, V1, V2).
- **250 — Ziehen fragt in einem eigenen Dialog.** *(gebaut, PR B)* Nach der
  Umfang-Wahl ein zweiter Bestätigen-Dialog mit den Worten der Editoren; ein
  Ja verschiebt noch einmal, die Zustimmung nur am Schreiben der Serie.
  Abbrechen lässt die Serie, wo sie war. Hat der Nutzer die Ansicht schon
  verlassen, kann sie nicht fragen und sagt den Satz. Ein Teilen „ab hier“
  fragt nicht: Ein Ja schriebe die neue Serie ein zweites Mal; lehnt Exchange
  das Kürzen der alten ab, sagt Aperio den Satz und nimmt die neue zurück.
- **251 — Übertragen fragt einmal danach.** *(gebaut, PR B, Desktop und
  Handy)* Die übrigen Kopien werden übertragen, die betroffenen gesammelt und
  nach einer Frage, jede mit ihrem Kalender und dem, was sie verlöre, noch
  einmal geschickt: nur sie, mit der Zustimmung. Abbrechen lässt sie bei den
  nicht geänderten, und die Ergebniszeile bekommt den Fokus. Der Bericht des
  fragenden Durchlaufs wartet auf die Antwort: Abbrechen sagt ihn; ein Ja sagt
  mit dem nächsten Durchlauf, warum die übrigen Kopien nicht geändert wurden,
  und lässt ihren Fehler stehen. Das Kürzen beim Teilen einer Kopie fragt
  nicht, wie im Editor; es sagt den Satz.
- **252 — die Frage nennt, wie viele.** *(gebaut, PR A)* Gezählt am frischen
  Stand: einzeln geänderte Vorkommen nehmen wieder die Angaben der Serie an,
  gelöschte erscheinen wieder.
- **253 — gelöschte wieder löschen.** *(gebaut, PR A)* Nach dem Speichern
  löscht Aperio jedes gelöschte Vorkommen wieder, wo es jetzt steht:
  verschoben wie das erste Vorkommen, also an seinem Platz im Muster, nach dem
  Exchange zählt (eine Verschiebung, ein Zonenwechsel, eine mit dem Beginn
  verschobene Regel, `cal_core::shift_series`, ob mit oder ohne einen
  Wochenbeginn, der keinen Tag ändert — der Editor lässt ihn weg, das Ziehen
  nimmt ihn mit; Runde 6, R1 bis R3); unter einem neuen Muster an seinem
  eigenen Zeitpunkt, wenn das Muster ihn noch hat. Ändern sich Muster und
  Beginn zugleich, verschöbe `shift_series` die Regel nicht, oder ist eine der
  beiden Uhren nicht lesbar, lässt es sich nicht zuordnen: Es zählt in der
  Frage als verloren. Gelöscht wird nur das Vorkommen, dessen Beginn genau
  stimmt; hat das Speichern die Teilnehmer benachrichtigt, bekommen sie die
  Absage, denn ihre Serie hat es wieder, sonst geht es ohne Absage. Nichts kam
  zurück, wo die Serie, Index für Index gelesen, über den Platz springt: von
  einem Vorkommen davor, oder ihrem Beginn, zu einem danach, oder ihrem Ende —
  sie beginnt oder endet jetzt jenseits davon, oder ein neues Muster hat ihn
  nicht mehr —, und wo der Index, den die Regel gibt, eine Löschung ist, die
  Exchange behielt. Ein Index, den Aperio eben wieder gelöscht hat, steht für
  sein Vorkommen, nicht für den Platz. Ein Vorkommen keinen halben Tag vom
  Platz, das nicht das erwartete ist, kam unbestätigt zurück. Eines, das sich
  nicht bestätigen oder löschen lässt, nennen beide Editoren, das Ziehen und
  das Übertragen nach dem Speichern mit seinem Tag, auch nach dem Kürzen beim
  Teilen oder beim Löschen ab einem Termin (`deletions_not_restored`; war
  Exchange nur ausgelastet, löscht Aperio es später selbst,
  `deletions_left`, DESIGN-write-operations.md 9-5); lässt
  sich die Serie danach nicht lesen, dort, wohin das Speichern sie verschob,
  als Tag, wenn es sie ganztägig ließ. Verschoben verspricht Aperio nur, wo es
  beide Uhren lesen kann; sonst zählt die Frage die gelöschten mit. Die Frage
  nennt deshalb nur, was wirklich verloren geht. Mit Aperios eigener Anfrage
  gemessen (Runde 7): Verschieben und neues Muster fragen und schicken nichts
  (Q1, Q5); mit Zustimmung geht das geänderte Vorkommen verloren und das
  gelöschte steht an der neuen Stelle wieder gelöscht (Q2); nur gelöschte
  fragen nicht und bleiben gelöscht, einen Tag später wie unter einem neuen
  Muster (Q3, Q4); der Titel allein schreibt nur den Titel (Q6).
- **254 — der Schnitt endet am Tag davor, auf der Uhr der Serie.** *(gebaut,
  PR zu 235)* Exchange zählt das Enddatum einer Serie als ganzen Tag auf der
  Uhr der Serie (Live-Runde 10a am 17.10.2026: M1, täglich 00:30 Berlin; M2,
  täglich 20:00 New York). Aperio kürzt die alte Serie mit `UNTIL` eine
  Sekunde vor dem Schnitt. Dessen UTC-Datum behielt meist den Schnitttag: Er
  stand in beiden Serien (Live-Test 8a, Schritt 8), und beim Löschen ab einem
  Termin blieb er stehen (M5). Richtig war das UTC-Datum nur östlich von UTC,
  für eine Uhrzeit bis einschließlich dem Abstand der Zone zu UTC (in Berlin
  bis 01:00, im Sommer bis 02:00; M1). Westlich von UTC kam für eine Uhrzeit
  nach 24 Uhr weniger dem Abstand zu UTC der Tag danach hinzu (in New York
  nach 19:00, im Sommer nach 20:00; M2); um 19:00 selbst stand nur der
  Schnitttag doppelt. Die Grenzen in 255 liegen eine Sekunde anders, weil
  dort das zurückgelesene `…T235959Z` zählt und nicht ein Zeitpunkt eine
  Sekunde vor dem Termin. Ein Schnitt einer Serie mit Uhrzeit
  endet deshalb am letzten Tag, dessen Vorkommen, zur Uhrzeit der Serie auf
  ihrer Uhr, bis zum `UNTIL` beginnt: am Tag vor dem Schnitttag. Eine
  wöchentliche Serie, an einem Montag geschnitten, endet am Sonntag davor,
  mit denselben Terminen, und Exchange behält so ein Datum (M3). Ein
  gelöschtes Vorkommen am Endtag bleibt gelöscht (M4). Ein ganztägiger
  Schnitt nennt den Tag davor schon als Datum und war richtig (M6). Mit dem
  gebauten Adapter bestand die Live-Runde 10b am 17.10.2026 alle zehn
  Schritte. S1: täglich 08:00 Berlin, Schnitt nach einem gelöschten
  Vorkommen. S2: montags, Ende am Sonntag. S4: 23:30 Berlin. S6: 20:00 New
  York. S8: Löschen ab einem Termin. Unverändert blieben die Gegenproben S3
  (ganztägiger Schnitt), S5 (Schnitt um 00:30 Berlin) und S7, S7b (ein
  gewähltes Ende um 08:00 und um 00:30). S10: ein Schnitt am 28.3.2027;
  Exchange legt 02:30 an diesem Tag auf 03:30 Sommerzeit, wie Aperio, und
  die Serie endet am 27.3.
- **255 — nur Schnitte.** Ein selbst gewähltes Ende und das zurückgelesene
  `…T235959Z` behalten ihr Datum. Aperios eigene Anzeige liest dieses
  `UNTIL` weiter als Zeitpunkt und irrt in zwei Fenstern um einen Tag: Eine
  Serie in Berlin zwischen 00:00 und 00:59 (im Sommer bis 01:59) zeigt den
  Schnitttag in Aperio doppelt, eine in New York ab 19:00 (im Sommer ab
  20:00) lässt dort den letzten Tag weg. Das gehört zu Stufe 8 (Risiko
  „Altes UNTIL nahe Mitternacht UTC“).
- **256 — ohne Uhr wird abgelehnt.** Kann Aperio die Uhr der Serie nicht
  lesen, lehnt es den Schnitt mit dem Satz zur unlesbaren Zone ab (237),
  statt den Schnitttag doppelt stehen zu lassen; die neue Serie wird
  zurückgenommen.
- **257 — die Rechnung im Kern.** `cal_core::last_day_through` bekommt die
  Uhr als zwei Funktionen und nennt keinen Anbieter; Microsoft 365 nutzt sie
  in seinem eigenen PR.
- **258 — die vorhandene Markierung.** `truncate_tail_overrides` kennzeichnet
  einen Schnitt. Alle sechs Wege setzen es schon: die Editoren, das
  Übertragen und das Löschen ab einem Termin, je auf dem Desktop und auf dem
  Handy.
- **279 — eine eigene Zone ist die Zone mit derselben Uhr.** *(gebaut,
  2026-11-09)* Eine Exchange-Serie, deren Zone Exchange vollständig definiert
  („Customized Time Zone“, 232), wiederholte sich in Aperio auf UTC, im
  Sommer eine Stunde daneben, und ein Schnitt (254) zählte auf zwei Uhren.
  Jetzt liest der Adapter sie als die tzdata-Zone, die in fünf Jahren
  dieselbe Uhr hat (`cal_core::zone_with_clock`, verglichen wie die
  Uhrenwache der Tabelle: täglich, an Umstelltagen stündlich). Die fünf Jahre
  beginnen am ersten Tag, den die Uhrenwache verglich (Veröffentlichung der
  festgeschriebenen CLDR-Fassung, `CLOCKS_COMPARED_FROM`), oder am ersten Tag
  der Serie, wenn der später liegt: verglichen wird, wo Aperio die Serie
  heute liest, nicht in lange vergangenen Jahren. Sonst läse eine Serie von
  2017 auf festem +02:00 als Kairo, das seit 2023 wieder Sommerzeit hat, und
  klingelte jeden Sommer eine Stunde zu früh (Prüfrunde). Das Fenster hängt
  nur am Build und an der Serie, nie am heutigen Datum. Unter mehreren
  gleichen gilt (Toni): +00:00 durchgehend ist keine Zone; dann die Zone des
  Geräts; dann die Standardzone jeder Windows-Kennung in der Reihenfolge der
  Tabelle (für Mitteleuropa Budapest); dann die Weltliste. Passt keine, oder
  schickt Exchange zur Kennung keine Definition, bleibt es bei UTC. Beim
  Speichern behält die Serie ihre Zonen, solange die geschriebene Zone
  dieselbe Uhr hat wie die Definition am Beginn und wie das Ende, ob dieses
  definiert oder benannt ist; ein unlesbares Ende hält das nicht auf (Toni):
  Exchange bekommt dann keine Zone, nichts verschiebt sich, und ob ein Tausch
  der Definition gegen eine Kennung die Ausnahmen behält, ist nicht gemessen
  (245). Eine Zone mit anderer Uhr ist ein Zonenwechsel wie sonst. Eine Serie,
  deren Beginn eine benannte Zone trägt, schreibt ihre Zone wie bisher wieder
  (N3).
  `READ_RULE` 6 übersetzt den Zwischenspeicher neu; die Gerätezone steht
  schon im Token. Der Datei-Import (eine Zone, die nur die Datei kennt) kann
  dieselbe Regel nutzen und tut es noch nicht.

Drei Festlegungen folgen aus diesen Entscheidungen und kamen erst bei der Prüfung
des Dokuments hinzu; sie stehen in den Abschnitten unten:

- Kopieren und Duplizieren behalten die Zonen-Entscheidung der Quelle (aus 5a und
  14a: nicht raten).
- Eine Regel, die nur den Tag nennt, auf den der Beginn ohnehin fällt, gilt als
  „Tage hängen am Beginn“ (sonst hinge die Frage davon ab, welche Felder zuletzt
  angeklickt wurden).
- Die Exchange-Stufe kommt vor die Editoren, damit ein Wechsel nie still
  verpufft.

Sieben weitere Entscheidungen traf Toni am 21. November 2026, als der Bogen
wieder aufgenommen wurde (97a bis 99a später am Tag, zu den Stufen 6 und 7):

- **93b — streng in der Reihenfolge der Stufenliste.** Kein vorgezogener
  Reparatur-Teil mit vorübergehenden Abweichungen (Felder einer zonenlosen Serie
  auf der Geräte-Uhr, Ablehnung statt Wochentag-Frage). Davor kommen die
  zonen-anfälligen Tests und die neuen Zeitzonendaten (96a).
- **94a — Löschungen wandern bei jedem Zonenwechsel mit.** Wechselt eine
  gespeicherte Serie ihre Zone, wandert jede Ausnahme, die einen Termin streicht,
  zum neuen Zeitpunkt ihres Vorkommens, auch wenn keine Wochentag-Frage kommt.
  Eine Ausnahme ohne Wirkung bleibt wörtlich (wie im Abschnitt zur Wochentag-
  Frage). Sonst kämen Löschungen im anderen Sommerzeit-Halbjahr nach einer
  Reparatur zurück. Die Zuordnung von alt zu neu liefert die Kern-Regel aus
  Stufe 9.
- **95a — geänderte Vorkommen bei CalDAV wandern mit.** Einzeln geänderte
  Termine einer CalDAV-Serie (RECURRENCE-ID) werden bei einem Zonenwechsel auf den
  neuen Zeitpunkt ihres Vorkommens umgeschrieben, bevor der Wechsel den Server
  erreicht, mit derselben Zuordnung wie 94a. Das ergänzt 16b, das sonst nur in der
  Hilfe warnt; ohne es erschienen sie im anderen Halbjahr doppelt.
  Gebaut mit Stufe 13, Teil 2 (2026-11-28): Das Speichern der ganzen Serie
  schickt die Verschiebung der Zonen-Antworten mit (`occurrence_shift_minutes`),
  und der CalDAV-Adapter schreibt jede RECURRENCE-ID danach um. Seit 2027-01-02
  schickt es für jedes einzeln geänderte Vorkommen den alten und den neuen Platz
  (`moved_occurrences`), auch wenn die Serie Tag oder Uhrzeit wechselt.
  Steht beim Anbieter eines, das hier noch niemand kennt, zieht es nach derselben
  Regel mit um (`event_versions::takes_along`). Wüsste nur die Änderung selbst,
  wohin, ist das Speichern ein Konflikt.
- **96a — erst neue Zeitzonendaten.** Vor den Stufen 6 und 11 wird tzdata
  2025b abgelöst (32a). Welcher Weg, entscheidet eine eigene Recherche.
- **97a — eine Liste im Manifest** (Stufe 6). Ein Kalender
  sagt in seinem Manifest, welche Zonen eine Serie bei ihm haben kann:
  `"all"`, `"none"` oder eine Liste kanonischer tzdata-Namen
  (`recurrence.time_zones`). Die Liste ist die Aussage des Adapters; der
  Kern kennt nur Listen und keinen Anbieter. Die Exchange-Liste erzeugt
  `cargo xtask windows-zones` aus derselben CLDR-Tabelle, aus der der
  Adapter schreibt. UTC ist keine Zone und steht in keiner Liste; eine
  Serie in UTC speichert jeder Kalender, der eine Regel speichert (26a).
  Was ein einzelner Server nicht kennt (Tonis Exchange kennt die drei
  neuen kanadischen Kennungen nicht), steht nicht darin; das sagt Stufe 7
  beim Speichern (98a). Verworfen: ein Regelname, den der Kern
  auflöst (dann kennte der Kern einen Microsoft-Begriff), und eine Liste,
  die der Adapter zur Laufzeit je Server meldet (ein neuer Plugin-Aufruf
  mit Zwischenspeicher; ohne Netz wüsste der Editor es erst später).
  Seit PR 4 des Bogens „Zeitzone jedes Termins“ (2026-12-06, T8 in
  DESIGN-event-time-zone.md) steht die Angabe am Kalender selbst
  (`Calendar::time_zones`, Typ `CalendarZones`) und gilt für jeden Termin;
  das Manifest lehnt `recurrence.time_zones` ab, und die Exchange-Liste
  berechnet der Adapter aus derselben Tabelle.
- **98a — eine Zone, die der Kalender nicht speichern kann, lehnt das
  Speichern ab** (Stufe 7). Kann Exchange die Zone einer Serie nicht
  speichern (keine Windows-Kennung in CLDR, eine Kennung mit anderer Uhr,
  oder dieser Server kennt die Kennung nicht), wird nichts geschrieben, und
  die Meldung nennt die Stadt: „Dieser Kalender kann die Zeitzone Vancouver
  für eine Serie nicht speichern. Ohne sie würde die Serie bei der
  Zeitumstellung verrutschen, deshalb wurde nichts gespeichert.“ Bisher ging
  sie still ohne Zone hinaus und lief auf UTC. Eine Änderung, die die Zone
  gar nicht schreibt (der Titel, eine Erinnerung), speichert weiter, ebenso
  eine Änderung an einer Serie, deren Kopie auf dem Server schon auf dieser
  Zone wiederholt: Exchange behält dann seine eigene Fassung.
  Verworfen: auf UTC speichern und danach sagen, und Kopieren ablehnen,
  sonst auf UTC speichern.
- **99a — ein Wechsel auf UTC schreibt die Zone „UTC“** (Stufe 7). Ein
  Update ohne Zone lässt Exchange die alte Zone stehen (Runde 1). Wechselt
  eine Exchange-Serie mit Zone auf UTC, schreibt Aperio deshalb die
  Windows-Zone `UTC` ausdrücklich, wie einen anderen Zonenwechsel, und der
  Picker kann UTC auch bei Exchange anbieten. Eine neue Serie in UTC
  schreibt weiter keine Zone (26a). Verworfen: den Wechsel mit Grund
  ablehnen. Der Live-Test vor dem Merge hat es an Tonis Server bestätigt
  (Stufe 7). Seit 3d von DESIGN-event-time-zone.md gilt das für jeden Termin
  mit Uhrzeit und für jeden Rand; die Zone eines Einzeltermins nimmt Aperio
  nur auf den Beweis des Hosts weg (D1 dort).

Fünf Entscheidungen zu Stufe 8 traf Toni am 22. November 2026, nach einer
Bestandsaufnahme der Editoren, des Kerns und der zwei Messungen:

- **100a — die Wanduhr-Umrechnung ist eine Kern-Regel, und die Zonendaten
  kommen ins WebAssembly-Modul.** Datum und Uhrzeit auf der Uhr einer Serie
  in einen Zeitpunkt und zurück (Lücke abgelehnt, Doppelstunde die frühere)
  rechnet der Kern mit denselben Daten (tzdata 2026f), mit denen die Adapter
  schreiben. Damit das auf dem Desktop ohne Warten geht, bekommt
  `cal-core-wasm` die Zonendaten; Stufe 3 hatte sie draußen gelassen. Vorher
  wird gemessen, wie viel größer das Modul wird, und Toni bekommt die Zahl:
  mit einer Probe-Tür 293 KB; mit der Wanduhr-Regel selbst wächst das Modul
  von 2,42 auf 2,84 MB (+418 KB roh, +143 KB gzip), weil sie auch jiffs
  Auflösung von Lücke und Doppelstunde braucht.
  Verworfen: eine Kopie mit den Intl-Daten des Geräts (ein getipptes 09:00
  könnte auf einem Gerät mit alten Daten als 10:00 beim Anbieter ankommen)
  und die Kern-Regel nur asynchron über den Host (Texte kämen erst, nachdem
  der Fokus gelandet ist).
- **101b — ein Ende `…T235959Z` heißt überall „bis zu diesem Datum“.** Nicht
  nur das Formular, auch Ansichten und Erinnerungen lesen es als Datum; das
  schließt 255 und den Punkt aus TODO.md. Dafür braucht es eine Schutzregel:
  Aperios eigener Schnitt schreibt eine Sekunde vor dem Schnitt, und das ist
  genau `…T235959Z`, wenn das Vorkommen um 00:00 UTC beginnt (New York um
  19:00, im Sommer 20:00).
- **102a — das Ende behält die Dauer.** Wandert der Beginn über eine
  Zeitumstellung, behält das Ende die verstrichene Zeit, wie heute; so landet
  es nie von selbst in einer Lücke.
- **104a — eine Quelle, in zwei Laufzeiten übersetzt, und eine Prüfung.**
  Toni wollte die Zonendaten nur einmal haben. Das Handy hat sie ohnehin
  nur einmal (kein WebAssembly). Auf dem Desktop gibt es eine gepinnte
  Quelle (jiff-tzdb in Cargo.lock, die Namen aus `crates/cal-core/tzdata`),
  die beim Bau in den Host und ins WebAssembly-Modul übersetzt wird, wie
  jede Kern-Regel. Beim Start vergleicht der Desktop die tzdata-Version
  beider (`tzdata_version`, `tzdataVersion`) und startet bei einem
  Unterschied nicht, mit Grund; ein Test hält das Modul an die gepinnte
  Version. Verworfen: die Daten nur im Host und beim Start einmal ins Modul
  holen (mehr Umbau, ein Startschritt, ein eigener Weg für die Tests).
- **103b — der Android-Datumsdialog wird sofort berichtigt.** Er las und
  beantwortete einen Tag in UTC; östlich von UTC stand der Vortag
  vorgewählt, westlich kam jedes gewählte Datum einen Tag zu früh zurück
  (eigener PR vor Stufe 8, am Gerät noch ungeprüft).

Zwölf Entscheidungen zum Serienende traf Claude in der Nacht zum 22. November
2026 vorläufig, nach Tonis Auftrag, über Nacht durchzuarbeiten und nur bei
kritischen Fragen anzuhalten. Grundlage ist eine Bestandsaufnahme aller Stellen,
die ein UNTIL lesen oder schreiben, mit Gegenprüfung. **Toni hat sie alle am
2026-11-22 bestätigt**, 107b mit der Verschiebung auf Stufe 12:

- **105a — die Schutzregel erkennt einen Schnitt an der Uhrzeit.** Ein Ende
  `…T235959Z` auf der Uhr einer Zone gilt als Zeitpunkt, wenn die Sekunde
  danach, auf dieser Uhr gelesen, auf eine Uhrzeit der Regel fällt; sonst
  heißt es „bis zu diesem Datum“ (101b). Der Kern rechnet das ohne
  Aufklappen, also auch im WebAssembly-Modul. Preis: Ein echtes Ende genau
  zu dieser Uhrzeit (New York 19:00, im Sommer 20:00) verliert weiter seinen
  letzten Tag. Verworfen: am Termin prüfen (braucht das Aufklappen, zwei
  Kopien) und gar nicht prüfen (alte Schnitte zeigten den Schnitttag doppelt).
- **106a — Aperios Schnitt schreibt nie mehr genau `…T235959Z`,** sondern
  eine Sekunde früher, zusätzlich zur Schutzregel, die alte Schnitte schützt.
- **107b — Exchange und Microsoft 365 lesen ihr Enddatum als Ende dieses
  Tages auf der Uhr der Serie zurück.** Ein getipptes Ende kommt so zurück,
  wie es ging. Braucht eine Live-Runde an Tonis Server.
  Kommt als Ganzes mit Stufe 12 (2026-11-22, nach zwei gescheiterten
  Teilbauten): Lesen, Schreiben und das Ende-Feld (108b) hängen am selben
  toten Winkel von 105a, einer Serie, deren Uhrzeit auf ihrer Uhr Mitternacht
  UTC ist (19:00 in New York). Ein erster Bau las das Enddatum dort als
  letzten Moment des Tages zurück. Dann zeigte das Ende-Feld, das noch die
  UTC-Ziffern liest, den Tag danach, und ein Anlegen (abgeteilter Rest,
  Kopie, Umzug) schrieb einen Tag mehr. Ein zweiter Bau ließ das Zurücklesen
  und schrieb nur ein Ende, das ein Zeitpunkt ist, als sein Datum auf der
  Uhr der Serie. Dann trug `movedSeriesUntil` das am toten Winkel als
  Schnitt gelesene Ende in eine verschobene Serie, und Exchange hätte ihren
  echten letzten Termin gelöscht. Bis Stufe 12 verliert eine Exchange-Serie
  an diesem toten Winkel ihren letzten Tag in Aperio, wie schon vor 101b.
  **Gebaut 2026-11-23 (Stufe 12, Teil 3, 140a bis 142a):** Exchange liest
  über `until_through` zurück (READ_RULE 7) und schreibt über
  `written_end_day`; Microsoft 365 ebenso, ungemessen.
- **108b — das Ende-Feld zeigt den letzten Tag, bis zu dem das Ende reicht,
  auf der Uhr der Serie.** Was man tippt, bleibt stehen; `…T235959Z` zeigt
  nach 101b sein Datum. Verworfen: der Tag des letzten Termins (ein getippter
  Mittwoch spränge bei einer Montagsserie zurück). **Gebaut 2026-11-23
  (Stufe 12, Teil 3):** das Feld zeigt `endDay` des Kerns.
- **109a — stündliche und feinere Regeln behalten ihr Ende als Zeitpunkt.**
  Der Editor legt sie nicht an.
- **110b — wer auf „bis Datum“ umstellt, bekommt den Tag des zehnten
  Termins**, wo die Vorgabe „nach 10 Terminen“ endete. Vorher sprang die
  Auswahl sofort auf „nie“ zurück, weil ohne Datum kein Ende geschrieben
  wurde.
- **111a — die Ziffern-Lesart ganztägiger Serien (201) kommt mit in die
  Kern-Regel;** die Zone des Geräts geht dafür als Eingabe hinein.
- **112a — Erinnerungen schweigen, wenn das Ende vor dem Beginn liegt.**
  Heute klingelt dann der erste Termin, den keine Ansicht zeigt.
- **113a — das Ende-Feld auf dem Handy wird eine Datumsauswahl wie beim
  Beginn.** Das Textfeld schrieb bei jedem Tastendruck, und ein halbes Datum
  wurde ein Ende, das kein Leser verstand.
- **114b — das Ende-Feld auf der Uhr der Serie kommt mit den anderen Feldern
  in Stufe 12.** Stufe 8 baut die Regeln dafür (anzeigen nach 108b, schreiben
  mit `untilOn`), noch unsichtbar, wie die Felder mit Uhr. **Gebaut
  2026-11-23 (Stufe 12, Teil 3):** geschrieben wird mit `until_through`
  statt `untilOn`.
- **115a — ein Datum ohne Uhrzeit als Ende einer Serie mit Uhrzeit heißt
  „bis zu diesem Datum“ auf der Uhr der Serie, eine Uhrzeit ohne Zone gilt
  auf der Uhr der Serie.** So lesen es Ansichten und Erinnerungen künftig
  gleich; heute weichen sie dort voneinander ab.
- **116a — 101b gilt auch, wo Adapter nach einem Schnitt aufräumen**
  (CalDAV, Google): Sie fragen dieselbe Kern-Regel. Gebaut (2026-11-22):
  `cal_core::series_end_instant`.
- **117a — die Vorbelegung wird kanonisch gespeichert** (Stufe 10, wie der
  Entwurf es Stufe 10 überlässt): Eine neue Serie bekommt die Gerätezone in
  tzdatas Schreibweise, `Asia/Kolkata` statt `Asia/Calcutta`, so wie eine
  gewählte Zone. So ist jede neu geschriebene Zone kanonisch, und die
  Exchange-Liste (22a) findet sie ohne Umweg. Kann dieses Gerät tzdatas
  Schreibweise nicht verwenden (alte Zonendaten melden `Europe/Kiev` und
  lehnen `Europe/Kyiv` ab), bleibt es bei der Schreibweise des Geräts.

Geprüft vorab (2026-11-21, Tonis Desktop-Daten nur lesend): Von 89 Serien mit
Uhrzeit im Zwischenspeicher haben drei keine Zone, alle bei CalDAV und alle mit
Kennungen im Apple-Stil, also außerhalb von Aperio angelegt. Alle elf Serien, die
Aperio selbst bei CalDAV angelegt hat, tragen eine Zone. Ein heute noch
laufender Aperio-Weg, der Serien ohne Zone schreibt, ist damit nicht zu sehen.

Toni hat am 2026-11-22 vor den Messungen zu Stufe 11 entschieden:

- **118a — Regel-Gruppen statt der vollen Liste.** Ohne Suche zeigt die
  Liste nicht mehr jede Zone einzeln. Sie zeigt Gruppen von Zonen mit
  denselben Regeln ab heute: dieselbe Verschiebung zu jedem Zeitpunkt,
  Sommerzeit und Umstellungstage eingeschlossen. Aus 312 Zonen werden so
  62 Einträge (tzdata 2026f am 2026-11-22; 63 am 2026-09-14; mit Node und
  tzdata 2026b waren es 63). Berlin, Paris, Rom, Madrid, Wien und 11
  weitere sind eine Gruppe, London, Dublin, Lissabon und 3 weitere eine
  andere. Ein Eintrag nennt die Verschiebung ohne und mit Sommerzeit und
  einige Städte.
  - Aus der Liste gewählt, wird die Gerätezone gespeichert, wenn sie in der
    Gruppe liegt, sonst die Hauptstadt der Gruppe (vor beiden steht seit
    120a die Zone der Serie selbst). Ändert später ein Land
    seine Regeln, gilt das nur für die gespeicherte Zone; wer in Wien die
    Gruppe wählt, behält so Wien.
  - Die Suche findet weiter jede Stadt und speichert genau deren Zone.
  - Verworfen: Gruppen nach der heutigen Verschiebung („GMT+2“, 37
    Einträge). Sie legen Zonen mit verschiedener Sommerzeit zusammen,
    unter UTC+02:00 heute 23 Zonen mit sechs Regeln, Johannesburg ohne
    Sommerzeit neben Helsinki; eine Serie läge dann ein halbes Jahr eine
    Stunde daneben. Ebenso verworfen: erst Gruppe, dann Stadt (ein Schritt
    mehr) und die volle Liste (17b).
  - Die offenen Punkte entschied Toni am selben Tag (119b bis 122b); den Rest
    wählte Claude (123a bis 129a), und Toni bestätigte ihn.
- **119b — ein Gruppen-Eintrag nennt zuerst seine Uhr, dann die Städte:**
  „UTC+01:00, Sommerzeit UTC+02:00: Berlin, Paris, Rome und 13 weitere“.
  Beim Durchpfeilen hört man sofort, wo man in der sortierten Liste steht.
  Verworfen: Städte zuerst wie bei den Städte-Einträgen, und nur zwei Städte.
- **120a — eine Gruppe behält die Zone der Serie:** Liegt die gespeicherte
  Zone der Serie in der gewählten Gruppe, bleibt sie, und nichts wird
  umgeschrieben; sonst die Gerätezone, sonst die Hauptstadt. Der Eintrag
  nennt die Stadt, die gespeichert wird, zuerst. Verworfen: immer die
  Gerätezone wie im Wortlaut von 118a.
- **121a — eine Suche nach einer Verschiebung findet Gruppen:** Besteht die
  Suche nur aus Verschiebungen („+2“, „UTC+1“, „5:30“), findet sie den
  UTC-Eintrag und die Gruppen, deren Uhr diese Verschiebung nennt, Normal-
  oder Sommerzeit oder die kommende. Sobald ein Wort Text ist („berlin
  +2“), sucht sie Städte wie bisher, mit dem Versatz am Beginn der Serie.
  Verworfen: immer Städte.
- **122b — die Zählzeile ist kurz:** „62 Gruppen“. Verworfen: mit dem
  Hinweis, dass die Suche jede Stadt findet.

Von Claude gewählt (2026-11-22, nach einem Entwurf mit drei Ansätzen, zwei
Gutachtern und einer Zusammenführung) und **von Toni am selben Tag
bestätigt**:

- **123a — „ab heute“ reicht zwei Jahre**, das Ende eingeschlossen, und
  verglichen wird jeder Wechsel der Gesamt-Verschiebung genau, nicht in
  Stichproben. Ein Jahr ließ Havanna einen Monat vor seinem letzten
  Sommerzeit-Wechsel in die feste −04:00-Gruppe fallen, die „ohne
  Sommerzeit“ sagt. Die Normalzeit (29a) wird ebenso genau aus dem Jahr ab
  heute gelesen, für Städte und Gruppen mit einer Regel; vorher wurde sie
  alle 15 Tage abgetastet.
- **124a — die Hauptstadt einer Gruppe steht in einer handgeschriebenen
  Rangliste** im Kern (`zone_list/prominence.rs`, 144 Zonen, Gruppe für
  Gruppe gegen 2026f geschrieben): eine große, bekannte Stadt zuerst, eine
  Hauptstadt vor einer anderen Stadt ihres Landes, ein lange gleicher Name
  vor einem neu geänderten (Phoenix vor Vancouver, Mexiko-Stadt vor
  Edmonton, Bogotá vor Winnipeg, Athen vor Kyjiw, das alte Android-Daten
  nicht kennen). Eine Zone ohne Rang folgt nach der Zahl der Namen, die auf
  sie zeigen, dann nach Stadt. Ein Eintrag nennt höchstens drei Städte: die,
  die gespeichert wird, dann die anderen wählbaren nach Rang, und zählt den
  Rest wählbarer Städte als „und N weitere“. Verworfen: Daten aus CLDR oder
  `zonenow.tab` (London, Lissabon, Dublin; Paris vor Berlin; mehr Daten),
  die meisten Verweise (Belgrad gleichauf mit Berlin) und das Alphabet
  (Andorra).
- **125a — die Uhr einer Gruppe hat drei Formen:** fest („UTC+05:30, ohne
  Sommerzeit“), Sommerzeit („UTC+01:00, Sommerzeit UTC+02:00“: zwei Werte im
  Wechsel, ein Wechsel im Jahr ab heute) und ein kommender Wechsel
  („UTC−04:00, ab 7. November 2027 UTC−05:00“). So heißt ein einmaliger
  Wechsel (Casablanca, Havanna) nie Sommerzeit. „ohne Sommerzeit“ wird
  ausgesprochen. Eine Gruppe mit einer Stadt und keiner weiteren liest sich
  wie diese Stadt: „UTC+05:45, ohne Sommerzeit: Kathmandu, Asien“.
- **126a — die Zählzeile einer Suche nach Verschiebungen** sagt „8 Gruppen“
  oder „UTC und 4 Gruppen“, wenn der UTC-Eintrag dabei ist; eine Suche nach
  Städten sagt weiter „12 Zeitzonen“.
- **127a — Gruppen, die ein Kalender oder das Gerät nur zum Teil nehmen:**
  Ein Eintrag nennt und zählt nur Städte, die der Kalender speichern und das
  Gerät verwenden kann (die Gerätezone selbst gilt immer als verwendbar,
  117a). Ist keine wählbar, steht die Gruppe markiert an ihrem Platz, mit
  dem Grund Kalender (keine speicherbar) oder Gerät. Bei Exchange heißt die
  Gruppe von Nuuk so nur „Nuuk“, Troll ist markiert, Casey und Vostok fehlen
  in den Zahlen von Shanghai und Karachi. Verworfen: die ganze Gruppe zu
  markieren, sobald eine Stadt fehlt (Casey hätte Shanghai versteckt).
- **128a — die Zeilen über der Liste sind eine Kern-Regel:** „Aktuell“
  (außer sie sagte die Gerätezone noch einmal: dieselbe Zone der Liste oder
  derselbe Name), „Dieses Gerät“ und UTC. Sie bleiben Städte-Einträge mit dem
  Versatz am Beginn der Serie; Gruppen-Einträge sagen ihre Uhr ab heute und
  ändern sich nicht, wenn der Beginn geändert wird.
- **129a — Versätze und Gruppen kommen auf dem Desktop aus WebAssembly**,
  synchron wie auf dem Handy; der Host-Befehl `zone_offsets` entfällt. Wie
  ein Kalender Zonen speichert (`SeriesTimeZones`, 97a), steht dafür im
  Kern; plugin-core führte es unter dem alten Pfad weiter, bis Schritt 4a
  des Bogens „Zeitzone jedes Termins“ es als `CalendarZones` an den
  Kalender legte (T8).

Toni hat am 2026-11-22 abends für die Stufen 11 und 12 entschieden, nach den
Desktop-Messungen und einer Bestandsaufnahme beider Editoren:

- **130a — die Auswahl heißt „Zeitzone der Serie“, ihr Suchfeld „Zeitzone
  suchen“ und ihre Liste „Zeitzonen“.**
- **131a — Pos1 und Ende springen in der Liste** zum ersten und letzten
  Eintrag, wie Bild hoch und runter um zehn; im Suchfeld bewegen sie den
  Cursor nicht.
- **132a — eine Ablehnung des Kalenders nennt keinen Anbieter:** „(dieser
  Kalender kann diese Zeitzone nicht speichern)“, bei einer Gruppe „(dieser
  Kalender kann keine dieser Zeitzonen speichern)“, „(dieses Gerät kann keine
  dieser Zeitzonen verwenden)“. Die Liste ist die Aussage des Adapters
  (97a), und der Kern kennt keinen Anbieter.
- **133a — die Handy-Teile entstehen auf main;** Tonis SDK-58-Zweig (#178)
  bekommt main danach hineingemergt, nie umgeschrieben.
- **134a — das Wiederholungs-Feld auf dem Desktop rechnet still um und sagt
  es einmal:** Jeder Pfeil schickt eine Änderung (gemessen); schaltet sie die
  Wiederholung an oder aus, wechseln die Felder still die Uhr, und gesagt
  wird es einmal, wenn das Feld verlassen wird und sich an „Wiederholung an
  oder aus“ seit dem Betreten etwas geändert hat. Auf dem Handy, wo ein
  Tippen einmal wählt, nach dem Schließen der Auswahl.
- **135a — scheitert beim Öffnen von „diesen und alle folgenden“ das Laden
  der Serie,** öffnet der Editor mit „Die Serie konnte nicht geladen werden.
  Versuche es noch einmal, oder bearbeite nur diesen Termin.“ und lehnt das
  Speichern ab; die Felder fallen nie auf die Uhr des Geräts zurück.
- **136a — ein importierter Termin (ICS) zählt wie ein gespeicherter:** Die
  Zone der Datei gilt, die Felder stehen auf ihrer Uhr, ein Zonenwechsel
  behält die Zeitpunkte.
- **137a — nach einem Zonenwechsel bietet Aperio bis Stufe 13 nicht an, die
  Kopien einer Termingruppe mitzunehmen;** das Angebot schriebe Beginn und
  Ende ohne Zone und Regel, und die Kopien könnten um eine Stunde oder einen
  Tag verrutschen. Mit Stufe 13 ersetzt durch 143a bis 146a; es gilt nur
  noch für eine Zonenänderung ohne Antwort des Kerns, und bis Schritt 3.9d-2
  des Bogens „Zeitzone jedes Termins“ (K5, K8) für eine in „dieser und alle
  folgenden“.
- **138a — die Wochentag-Frage spricht aus, was mit den Terminen geschieht**
  (die alten Texte waren Toni unklar): Titel „Welcher Wochentag soll
  gelten?“, Nachricht „In {Uhr} fällt der Beginn auf {Tag}, {Uhrzeit}; die
  Regel sagt {Tage}.“, Knöpfe „Zeitzone nicht ändern“, „{Tage}, wie die Regel
  sagt (Termine liegen danach einen Tag früher)“ beziehungsweise „(… später)“
  (bis 2026-12-30 „rücken … vor“ und „zurück“) und „{Tage}, wo die Termine
  jetzt liegen“. „Zeitzone nicht ändern“ steht zuerst und hat den Fokus; Tab
  geht vorwärts zu den Antworten. Am Handy
  (Toni, 2026-11-30) ist die Frage ein Pop-up des Systems (`Alert.alert`):
  „Zeitzone nicht ändern“ ist sein Abbrechen, auf iOS bei drei Knöpfen
  unten; die Wischgeste von VoiceOver, Tippen daneben und Androids Zurück
  wählen es. Die Antwort nach der Regel steht auch dort zuerst.
- **139a — eine gewählte Zone bleibt, wenn der Kalender wechselt:** Kann der
  neue Kalender sie nicht speichern, steht das nach der Endzeit, und
  Speichern wird mit diesem Grund abgelehnt, bis eine andere Zone oder ein
  anderer Kalender gewählt ist.

Technisch, aus der Bestandsaufnahme und ohne eigene Frage: Wer die Zone wählt,
die schon gilt (die Zeile „Aktuell“, ihre Stadt oder ihre Gruppe), ändert
nichts, nicht einmal die Schreibweise (120a). Die Auswahl kommt zuerst allein
(Stufe 11), der Knopf mit der Wahl und der Frage danach (Stufe 12). Jeder Satz
nach der Endzeit ist ein eigenes Lesefeld (`ReadOnlyText`). Wird die
Wiederholung wieder angeschaltet, kommt die gewählte Zone zurück. Ein
Speichern der ganzen Serie rechnet auf der Serie nach der Antwort (Beginn,
Regel, Ausnahmen, neue Zone), nicht auf der alten. Die Frage nach verlorenen
Ausnahmen wird auf dem Handy im Editor selbst gezeigt. Das Serienende auf der
Uhr der Serie (107b, 108b, 114b) kommt als eigener, letzter Schritt von Stufe
12, mit der Live-Runde an Tonis Server.

Für diesen Schritt hat Claude am 2026-11-23 technisch entschieden; **Claude,
technisch, Toni prüft gesammelt**:

- **140a — ein Ende `…T235959Z`, das die Schutzregel als Schnitt liest, zählt
  nur bei Kalendern bis zu seinem eigenen Datum, die das Ende als Datum
  speichern** (Manifest `recurrence.ends_by_date`: Exchange, Microsoft 365).
  Bevor es verschoben oder mitgenommen wird, wird es dort als Ende dieses
  Tages geschrieben, überall sonst als Schnitt `…T235958Z`. Der Kern und
  shared lesen die Fähigkeit, nie den Namen eines Adapters (`endsByDateOf`).
- **141a — eine neue Serie behält bis zum Speichern den getippten Tag.** Das
  Feld hält `{Tag}T235959Z`; jedes Speichern schreibt ihn über `settledEnd`
  auf den Angaben, mit denen gespeichert wird (Beginn, Zone, ganztägig). Das
  gilt auch für einen Termin, der zur Serie wird, für eine Vorbelegung und
  für die Vorgabe von 110b.
- **142a — kein Ende, das Aperio schreibt, braucht die Schutzregel**
  (`until_through`, `cut_before`, `guarded`): „bis Tag D“ schreibt der Kern
  so, dass es ohne 105a richtig gelesen wird, ein Schnitt ist nie genau
  `…T235959Z` (106a, auch ein verschobener), und `SeriesEnd.guarded` sagt,
  wo ein Ende nur durch die Schutzregel ein Zeitpunkt ist.

Für Tonis Textstapel (D10): Das Ende-Feld mit Uhr heißt „Ende-Datum ({Uhr})“,
etwa „Ende-Datum (New York)“, englisch „Repeat until ({clock})“, damit es nicht
mit „End date (New York)“ des Termins zusammenfällt. Offen: Die englische
Beschriftung ohne Uhr bleibt „End date“; soll sie ebenfalls „Repeat until“
heißen? Sie bleibt, bis Toni entscheidet. Neu ist auch „Das Ende-Datum lässt
sich auf diesem Gerät nicht schreiben. Aktualisiere Aperio und versuche es
noch einmal.“ („The repeat end date can't be written on this device. Update
Aperio and try again.“), wenn die Bibliothek des Geräts das Ende nicht
schreiben kann.

Toni hat am 2026-11-23 für Stufe 13 entschieden, jeweils die Empfehlung:

- **143a — die Zone geht in die bestehende Frage „Die anderen Kopien“:**
  eine Frage pro Speichern, die Zone steht in der Liste der Änderungen,
  etwa „Die Änderung (Zeitzone: New York, Titel) mitziehen?“. Bericht,
  erneuter Versuch und die Exchange-Verlustfrage bleiben die der
  bestehenden Mitnahme.
- **144a — eine Kopie aus dem anderen Halbjahr kommt auf die Uhrzeit der
  Serie:** Beginnt die Kopie im Sommer und die Serie im Winter (oder
  umgekehrt), bekommt sie auf der neuen Uhr dieselbe Uhrzeit und dieselbe
  Tagesrückung wie die Serie. Geht das nicht, behält sie ihre Zeiten und wird
  mit Grund genannt.
- **145a — eine Kopie behält ihren Abstand zur Serie:** Lag sie schon vorher
  zu einer anderen Uhrzeit (etwa 10:00 statt 09:00), bleibt dieser Abstand
  auf der neuen Uhr. Eine echte Kopie (Abstand null) landet so genau auf der
  Uhrzeit der Serie.
- **146a — Titel, Ort und Beschreibung gehen auch zu einer Kopie, die die
  Zone nicht bekommen kann:** Ihre Zeiten und ihre Zone bleiben, und sie wird
  mit Grund genannt. Eine Kopie, die dort keine Serie ist (Einzeltermin,
  Gerätekalender), bekommt die Textfelder ohnehin; die Zone gilt dort nicht.

## Was es löst

**Aperio sagt, auf welcher Uhr eine Serie läuft.** Eine zonenlose Serie steht
ehrlich als „UTC (ohne Sommerzeit)“ da, statt stillschweigend so zu laufen.

**Eine verlorene Zone lässt sich in Aperio reparieren.** Wer die Berliner Zone
wählt, stellt die Serie wieder auf ihre Uhr. Liegt sie nahe Mitternacht, kommt
die Wochentag-Frage, und die Serie lässt sich dorthin zurückholen, wo sie
hingehört.

**Man tippt, was man meint.** „09:00 New York“ wird als 09:00 New York
eingegeben, nicht umgerechnet auf die Uhr des Geräts.

## Was es NICHT löst

Ob UTC gewollt oder verloren war, kann Aperio auch weiterhin nicht lesen. Es sagt
nur, was die Serie tut, und lässt Toni entscheiden.

Microsoft-365-Serien kommen ohne Wiederholungsregel bei Aperio an, schon
aufgeklappt in einzelne Termine. Ihre Zone lässt sich beim Anlegen wählen, danach
aber weder zeigen noch ändern.

Handy-Kalender speichern über Aperio keine Wiederholungsregel. Dort gibt es die
Auswahl nicht.

Ansichten, Agenda, Widget, Erinnerungen und Ansagen zeigen weiter die Uhrzeit
des Geräts und nennen keine Zone.

## Verhalten

### Wo die Auswahl erscheint

Die Tabelle hat vier Spalten: was der Editor zeigt, ob wiederholt wird, ob
ganztägig, was mit der Zonen-Auswahl ist, und auf welcher Uhr Beginn und Ende
stehen.

| Der Editor zeigt | Wiederholung | Ganztägig | Zonen-Auswahl | Beginn und Ende stehen auf |
|---|---|---|---|---|
| neuer Termin | keine | egal | nicht da | Geräte-Uhr |
| neuer Termin | ja | aus | wählbar; Vorgabe Gerätezone, UTC, wenn das Gerät UTC oder eine Zone meldet, die tzdata nicht kennt (26a), oder der Kalender die Gerätezone nicht speichern kann (22a) | Uhr der Serie |
| egal | ja | an | nicht da; die Zone wird nicht gespeichert, wenn Ganztägig hier eingeschaltet wurde | Datum des Geräts |
| gespeicherter Einzeltermin, hier zur Serie gemacht | ja | aus | wählbar; Vorgabe wie beim neuen Termin | Uhr der Serie |
| ganze Serie | ja | aus | wählbar | gespeicherte Zone; UTC, wenn keine |
| ganze Serie, auf „keine Wiederholung“ gestellt | – | egal | nicht da | Geräte-Uhr |
| diesen und alle folgenden | ja; eine hier geänderte Regel gilt ab diesem Termin, ihr COUNT von Beginn der Serie an gezählt (121), sonst läuft das Muster der Serie weiter — mit einem neuen Datum verschoben, sofort im Feld (189, 192-194, 197) | aus | wählbar wie bei der ganzen Serie, gefragt am ersten Termin des Rests (K8; bis dahin nur ein Hinweis, 21a) | Uhr der Serie (21a), bis eine andere Zone gewählt ist |
| nur dieser Termin | – | egal | nicht da | Geräte-Uhr |
| Umfang-Auswahl im Formular (Ausweichweg ohne vorherige Frage) | egal | egal | nicht da | Geräte-Uhr |

Die Tabelle ist Geschichte: Jede ihrer Zeilen beantwortet heute der Kern,
nach den Regeln des Bogens „Zeitzone jedes Termins“
(DESIGN-event-time-zone.md; ein neuer Einzeltermin etwa steht dort auf der
Zone des Geräts, E1). Die Zeilen „nur dieser Termin“ und „Umfang-Auswahl im
Formular“ galten am Desktop seit 2g-2b und 2g-2d nicht mehr, am Handy seit
2g-3b und 2g-3e; mit 2g-4 ist der Code der Tabelle (`zoneFormView`) weg.

Die Auswahl hatte ihre **eigene** Sichtbarkeit nach dieser Tabelle. Sie folgte nicht
dem Wiederholungs-Block, denn der Desktop zeigte diesen in jedem Umfang (seit
H14 in 2g-3e-2 steht unter „Nur dieser Termin“ auf beiden Geräten eine Zeile
zum Lesen statt des Felds). In
Kalendern, die keine Zone speichern, ist sie auch heute nicht da. (Die
Handy-Kalender sagten das bis zum Schritt 4a des Bogens „Zeitzone jedes
Termins“; seitdem bieten sie keine Wiederholung an, P1.)

**Diesen und alle folgenden (21a):** Der Desktop lädt dafür die ganze Serie schon
beim Öffnen, wie das Handy. Gelingt das nicht, sagt der Editor es mit der
Meldung, die heute beim Speichern kommt, und fällt nicht still auf die
Geräte-Uhr zurück.

Die Regel wandert mit einem neuen Datum (189, 192-194; `movedTailRule`, im Kern
`cal_core::series_shift::begin_series_anew`): Eine Regel, die ihre Tage nennt,
verschiebt sie wie das Ziehen einer ganzen Serie — aus jeden Montag wird jeden
Dienstag, aus jedem 10. jeder 11. —, gezählt vom Platz des Termins in der Serie
bis zum neuen Beginn auf der Uhr der Serie (beim Wechsel ganztägig/Uhrzeit auf
den Tagen des Geräts). Eine Regel, die ihre Tage aus dem Beginn nimmt, nimmt sie
aus dem neuen und wird nie abgelehnt. In beiden rückt ein UNTIL so, dass die neue
Serie auf dem Vorkommen am Platz des alten letzten endet (194): um ganze Tage,
wo das reicht (so bleibt seine Schreibweise, etwa das Tagesende des Felds), sonst
mit der neuen Uhrzeit, sonst genau auf jenes Vorkommen — als Datum bei einer
ganztägigen Serie, als UTC-Zeit sonst; das braucht eine Monatsregel, die auf
einem anderen Monatstag neu beginnt, und eine ganztägige Serie, die eine Uhrzeit
bekommt (`keepingLength`, nur wenn die neue Serie auf ihrer eigenen Regel
beginnt und die alte ab dem Schnitt höchstens 5000 Vorkommen hat; gezählt wird
auf der Wanduhr, ohne jedes Vorkommen umzurechnen, sonst stockte das Feld bei
jeder Datumsänderung — darüber rückt UNTIL um die Tage und die neue Uhrzeit). Nur ein in dieser Bearbeitung geändertes Datum verschiebt die Tage
(192). Eine Regel, die nicht um ganze Tage wandern kann (gezählter Wochentag,
Tag nach dem 28., BYSETPOS, nur bestimmte Monate) oder bei neuer Uhrzeit eigene
Uhrzeiten nennt, wird abgelehnt (193): Das Feld behält sie mit einem Hinweis,
das Speichern schreibt nichts und sagt den Grund, die Mitzieh-Dialoge melden die
Kopie als nicht übertragen. Das Feld zeigt die verschobene Regel sofort (197),
und wo es sie nur in Worten sagen kann, heißt die Zeile „Wiederholung ab hier“
statt „Gespeicherte Wiederholung“; was der Nutzer dort danach selbst einstellt,
gilt ab dem Beginn, der beim Einstellen geschrieben worden wäre, und wandert von
dort mit einem weiteren neuen Datum. Feld und Speichern lesen denselben
Beginn, den geschriebenen: bei „diesen und alle folgenden“ den des Formulars,
bei der ganzen Serie ihren eigenen, den die Bearbeitung um so viele Tage
verschiebt, wie der geöffnete Termin wanderte (`ruleFrame`; der Desktop lädt
dafür die Serie, wenn ein Termin als ganze Serie offen ist). Nur „diesen und
alle folgenden“ ab dem ersten Vorkommen schreibt erst beim Speichern als ganze
Serie: Sie behält die Uhrzeit ihrer eigenen Uhr, wo die Anzeige der Felder
gleich blieb, und ihre Regel folgt dem. Seit Stufe 12 stehen die Felder dort
auf der Uhr der Serie, sodass Feld und Speichern dieselbe Uhr lesen. Nur die
Umfang-Auswahl im Formular stellte die Felder am Handy bis 2g-3e von
DESIGN-event-time-zone.md auf die Uhr des Geräts; wo diese nicht die der Serie
war, konnte das Feld dort um eine Zeitumstellung danebenliegen. Am Desktop
stehen sie seit 2g-2d auch dort auf der Uhr der Serie, am Handy seit 2g-3e,
und der Beginn, bei dem die Regel gesetzt wurde, gilt nach einem Wechsel des
Umfangs in dessen Rahmen (`RuleSetAt`).

Die gelöschten Termine gehen mit (152, 188, 189, 196; `cal_core::tail_exceptions`):
Nach ihrem Platz in der Serie, wenn jedes Vorkommen mit dem Beginn wandert —
gleiches Muster (ein neues Ende oder eine andere Schreibweise ist keine neue
Regel) und eine Regel, die Tage und Uhrzeiten aus dem Beginn nimmt, oder eine
Regel, die genau die mit dem Datum verschobene alte ist, wer sie auch schrieb
und wie sie auch geschrieben ist (wöchentlich ab Dienstag ist jeden Dienstag) —,
und jedes Vorkommen bis zur letzten Löschung um denselben Schritt verschoben: in
der Einheit der Regel — Tage, Monate oder Jahre; vom 31. auf den 30. überspringt
eine Monatsregel ab dem nächsten kürzeren Monat andere Monate — oder, bei einer
verschobenen Regel, in Tagen. Das gilt auch, wenn die Serie zwischen ganztägig
und mit Uhrzeit wechselt; geschrieben als der Zeitpunkt des Vorkommens der neuen
Serie. Sonst nach ihrem Tag: bei neuer Regel nur, wo sie diesen Tag noch trifft,
und bei einer Regel, die ihre Tage nennt und nicht wanderte, bleiben sie auf
ihrem Tag, weil ihre übrigen Vorkommen nicht wandern. Ein Vorkommen, das die neue Serie zum selben
Zeitpunkt hat, behält seine Löschung genau so. Ein Tag wird auf der Uhr gelesen, auf der beide
Serien wiederholen, sonst auf den Tagen des Geräts — den Tagen, an denen der
Nutzer die Termine gesehen hat. Das erste Vorkommen der neuen Serie wird nie
ausgeschlossen: das ist der Termin, den der Nutzer gerade speichert. Für die Zone
gilt beim Wechsel dasselbe wie unten: ganztägig ohne Zone, aus ganztägig mit
Uhrzeit die Gerätezone.

### Beschriftung, Hinweis und was man hört

**Weicht die Uhr der Felder von der des Geräts ab**, heißen die vier Felder
„Startdatum (New York)“, „Startzeit (New York)“, „Enddatum (New York)“ und
„Endzeit (New York)“. Das Enddatum der Wiederholung nennt die Uhr genauso;
es nennt immer die Zone der Serie, auch wo die anderen Felder auf der Uhr des
Geräts oder auf UTC stehen (Stufe 12, Teil 3).
Verglichen wird mit kanonischen Zonen-Namen, denn V8 meldet alte Namen wie
`Asia/Calcutta` statt `Asia/Kolkata`.

**Nach der Endzeit steht dann ein Hinweis:** „Auf diesem Gerät (Berlin): Montag,
14. September, 15:00 bis 16:00“. Auf dem Desktop ist das ein Lesefeld
(`ReadOnlyText`) mit eigenem Tab-Stopp; ein fokussierbarer Hinweis mit
role=note las NVDA nur als „Anmerkung“ (gemessen), und ein statischer Absatz
wäre im Anwendungsbereich des Dialogs nicht erreichbar. Auf dem Handy ist es
ein Lesefeld mit einem eigenen Wisch-Stopp. Stimmen beide Uhren überein, fehlt
er. Jeder weitere Satz über die Zone nach der Endzeit ist ein eigenes Lesefeld
mit der Beschriftung „Zeitzone der Serie“.

**Beim Öffnen wird nichts zusätzlich angesagt.** Eine zonenlose Serie hört man
als „Startzeit (UTC), 22:30“; nach der Endzeit folgt der Hinweis.

**Die Auswahl selbst** steht nach dem Wiederholungs-Block und vor den
Erinnerungen, auf beiden Plattformen. Auf dem Desktop ist sie ein Knopf, der
einen Dialog öffnet: „Zeitzone der Serie Berlin, Europa, UTC+02:00, Schalter,
öffnet Dialog“. Auf dem Handy ist sie ein Knopf wie die übrigen Auswahlfelder:
„Zeitzone der Serie: Berlin, Europa, UTC+02:00“, Hinweis „Doppeltippen zum
Auswählen.“

### Die Zonenliste

**Seit 118a** zeigt die Liste ohne Suche Regel-Gruppen statt einzelner
Zonen (119b bis 129a). Was dieser Abschnitt über Einträge sagt, gilt für
die Suche nach Städten, für die Zeilen über der Liste und für markierte
Städte; die Zählzeile ohne Suche sagt „62 Gruppen“ (122b).

**313 Städte-Einträge** (die Suche, seit 118a): 312 kanonische Zonen ohne
`Etc/*` und ein UTC-Eintrag. Ein Eintrag lautet „Stadt, Region, UTC±hh:mm“, zum Beispiel „Berlin, Europa,
UTC+02:00“. Dreistufige Namen lauten „Indianapolis (Indiana), Amerika,
UTC−04:00“. Das Minus ist das echte Minuszeichen U+2212 (Form F). Die Stadt ist
der letzte Teil der Id mit `_` als Leerzeichen; Namen ohne Schrägstrich wie
`EST5EDT` stehen nie in der Liste, auch wenn tzdata sie wieder zu Zonen macht.

**Städte stehen unter ihrem Namen aus der Zonen-Datenbank** (Vienna, Moscow,
Kyiv); nur die Region steht in der Sprache der Oberfläche. „Wien“ findet deshalb
nichts.

**Der Versatz** wird im Kern für den aktuellen Beginn im Formular berechnet und
neu erfragt, wenn sich der Beginn ändert; seit 129a antwortet er auf beiden
Oberflächen sofort. Gruppen sagen ihre Uhr ab heute (128a).

**Der UTC-Eintrag** heißt „UTC (ohne Sommerzeit)“. Er passt auch zu GMT,
`Etc/UTC` und Zulu.

**Oben stehen, solange die Suche leer ist:** „Aktuell: {Eintrag}“ (wenn die Zone
weder die des Geräts noch UTC ist), „Dieses Gerät: {Eintrag}“ (außer das Gerät
läuft auf UTC oder auf einer Zone, die tzdata nicht kennt) und der UTC-Eintrag.
Danach folgen alle Einträge nach Normalzeit, dann nach Stadt. Die Normalzeit ist
der kleinste Versatz einer Zone im Jahr ab heute (29a); die Reihenfolge bleibt
fest, auch wenn der angezeigte Versatz im Sommer größer ist (30a). Der
UTC-Eintrag steht dort vor den Zonen mit Normalzeit UTC+00:00.

**Die Suche** findet Teile von Stadt, Gebiet, Zonen-Id, alten Namen, Region in
der Sprache der Oberfläche und Versatz („+2“, „+02:00“, „UTC+2“, „5:30“). Jedes
Wort muss passen; eine Suche ohne Wort zeigt die ganze Liste.

Ein Versatz braucht ein Vorzeichen, einen Doppelpunkt oder „UTC“ davor, und ohne
Minuten gilt die volle Stunde: „+5“ findet UTC+05:00, nicht Kolkata (31a). Ohne
Vorzeichen passt ein Versatz zu beiden Seiten („5:30“). Er passt zu dem Versatz,
den der Eintrag am Beginn der Serie zeigt, also in ganzen Minuten: Die Pariser
Ortszeit von 1900 (+00:09:21) steht als „UTC+00:09“ in der Liste und wird mit
„+00:09“ gefunden. Die Sekunden fallen zur Null hin weg; weniger als eine Minute
westlich von UTC heißt „UTC+00:00“.

Anfrage und Liste werden auf beiden Seiten gleich gefaltet: zerlegt und ohne
kombinierende Zeichen (ä wird a), klein, ß zu ss, „ue/oe/ae“ zu u/o/a. So finden
„Zürich“ und „Zuerich“ beide Zurich. Ein Wortteil passt auch, wenn er ohne die
letzte Regel im Namen steht: „enix“ findet Phoenix, obwohl Phoenix gefaltet
„phonix“ heißt.

Alte Namen findet die Suche unter dem Namen, den die Liste ihnen gibt („Kiev“,
„Oslo“, „US/Pacific“); ein Wort mit Schrägstrich findet sie auch als ganze Id
(„Europe/Kiev“). Wird ein Eintrag über einen alten Namen gefunden, sagt er das:
„Kyiv, Europa, UTC+03:00 (auch Kiev)“. Zusammengelegte Orte und andere
Schreibweisen heißen dabei nach ihrem letzten Teil („auch Oslo“), außer der
letzte Teil ist die Stadt selbst („auch Asia/Istanbul“). Alle anderen alten Namen
heißen mit ihrer ganzen Id („auch US/Pacific“, „auch US/Central“), weil ihr letzter
Teil allein nichts sagt.

Die Zählzeile sagt „Eine Zeitzone“ oder „12 Zeitzonen“. Bei keinem Treffer sagt
sie: Keine Zeitzone passt zu „{Suche}“.

**Markierte Einträge** stehen in der Liste, lassen sich aber nicht wählen, und
der Grund gehört zum Text:
- „(dieses Gerät kann die Zeitzone nicht verwenden)“, wenn Intl auf dem Gerät
  sie ablehnt;
- „(Exchange kann diese Zeitzone nicht speichern)“ in Exchange-Kalendern (22a).

**Gespeicherte Zonen, die nicht in der Liste stehen:**
- Löst sich der Name noch auf (ein alter Name wie `Europe/Kiev`), steht er als
  „Aktuell: Europe/Kiev (nicht in Aperios Liste)“ da, und die Felder stehen auf
  dieser Uhr.
- Löst sich nichts auf (ein Windows-Name, eine eigene TZID), steht er als
  „Aktuell: Pacific Standard Time (Aperio kann diese Zeitzone nicht lesen; die
  Serie wiederholt sich nach UTC)“ da, und die Felder stehen auf UTC, so wie
  Ansichten und Erinnerungen.
- Solange die Auswahl unberührt bleibt, wird nichts umgeschrieben.

**Eine gespeicherte Zone, die Intl auf diesem Gerät ablehnt** (alte
Android-Zeitzonendaten): Die Felder stehen auf UTC, und nach der Endzeit steht
„Dieses Gerät kann die Zeitzone Kyiv nicht verwenden; die Zeiten stehen in UTC.“
Geänderte Zeiten oder eine geänderte Regel lassen sich dann mit diesem Grund
nicht speichern; eine andere Zone zu wählen geht.

**Desktop-Dialog:** ein verschachtelter Dialog „Zeitzone der Serie“. Das Suchfeld
hat den Fokus; die Zählzeile wird als Beschreibung des Suchfelds vorgelesen und
nach einer Tipppause höflich angesagt. Darunter eine Liste, in der Pfeil hoch und
runter die Markierung bewegen, Bild hoch und runter um zehn. Die Eingabetaste
übernimmt den markierten Eintrag und tut ohne Markierung nichts. Escape schließt
nur die Auswahl, der Fokus geht zurück auf den Knopf. Eine Markierung allein
ändert das Formular nie.

**Handy-Dialog:** ein eigener Dialog mit Kopfzeile, Suchfeld mit dem ersten
Fokus, Zählzeile (Android per Live-Region, iOS verzögert angesagt), eine Liste mit
Auswahlzeilen und „Abbrechen“. Wer eine Zeile wählt, übernimmt und schließt.

### Die Zone wechseln

**Bei einem neuen Termin** bleiben die getippten Uhrzeiten stehen und gelten nun
auf der neuen Uhr. Wochentag und Monatstag der Wiederholung kommen aus dem Datum,
also passen Regel und Beginn immer, und die Wochentag-Frage kommt nie. Angesagt
wird: „Zeitzone der Serie: New York. Die Uhrzeiten bleiben wie getippt und
gelten jetzt auf dieser Uhr: Montag, 14. September, 09:00 bis 10:00.“ Gibt es die
getippte Uhrzeit auf der neuen Uhr nicht (Zeitumstellung im Frühjahr), erscheint
sofort der Fehler dazu.

**Bei allem Gespeicherten** (ganze Serie, oder ein gespeicherter Einzeltermin,
der hier zur Serie wird) bleibt der Zeitpunkt. Die Felder zeigen ihn auf der
neuen Uhr, ausgehend von den aktuellen Werten im Formular, also bleiben Änderungen
von vorher erhalten. Angesagt wird: „Zeitzone der Serie: New York. Die Serie
beginnt zum selben Zeitpunkt: Sonntag, 13. September, 18:30 bis 19:30 auf dieser
Uhr.“ Ein Hin- und Rückwechsel mit denselben Antworten ergibt genau die
Ausgangswerte. Gibt es Beginn oder Ende auf der bisherigen Uhr nicht (eine
Lücke, oder ein halb getippter Wert), haben die Felder keinen Zeitpunkt: Beide
bleiben wie getippt, wie bei „Wiederholung aus“, und auch beim Zurückwechseln,
so dass der Fehler auf der Ausgangsuhr wiederkommt. Wird nur einer der beiden
umgerechnet, läge das Ende auf einem anderen Tag als der Beginn.

### Die Wochentag-Frage (15a)

**Sie kommt direkt nach der Wahl** bei etwas Gespeichertem, wenn der Beginn auf
den beiden Uhren an verschiedenen Tagen liegt und außerdem eins von beiden gilt:
Die Regel nennt Tage (Wochentage, Monatstag, Monat), oder die Serie kann ihre Tage
auf der neuen Uhr nicht halten (etwa monatlich am 31.). Gefragt wird gegen Regel,
Zone und Ausnahmen, wie sie gerade im Formular stehen.

**Nicht gefragt werden Serien, deren Tage am Beginn hängen (24a):** täglich,
wöchentlich ohne Wochentage, monatlich oder jährlich ohne genannten Tag bis zum
28. Nennt die Regel nur den Tag, auf den der Beginn ohnehin fällt (so schreibt
Aperios Editor den Monatstag, sobald man die Wiederholung weiter bearbeitet),
zählt sie ebenfalls als „Tage hängen am Beginn“. Sonst hinge die Frage davon ab,
welche Felder zuletzt angeklickt wurden.

**Die zwei Antworten**, berechnet vom Kern auf der Grundlage von series_shift:

- **„wie sie jetzt fallen“:** Die Termine bleiben zu denselben Zeitpunkten; die
  Regel nennt danach die Tage, auf die diese Zeitpunkte auf der neuen Uhr fallen.
  Der Beginn bleibt, jede Ausnahme, die einen Termin streicht, wandert mit, ein
  UTC-UNTIL ebenso. Das geschieht in **einem** Schritt von der alten zur neuen
  Uhr, nie über die Tage des Geräts.
- **„wie in der Regel“:** Der Regeltext bleibt. Der Beginn wandert nur dann auf
  den passenden Tag, wenn die Tage der Regel (Wochentage, Monatstag, Monat)
  **nur** zum Tag des Beginns auf der alten Uhr passen. Ausnahmen, die einen
  Termin streichen, wandern mit, ein UTC-UNTIL ebenso.
- **In beiden Fällen:** Eine Ausnahme, die auf der alten Uhr keinen Termin
  streicht, bleibt wörtlich stehen. So wirkt bei der Reparatur auch eine Löschung
  von vor dem Zonenverlust wieder: Der damals gelöschte Termin ist wieder
  gelöscht. Landet ein verschobener Beginn oder eine Ausnahme in der
  Frühjahrs-Lücke der neuen Uhr, wird diese Antwort mit Grund abgelehnt.

**Ein Beispiel (im Winter, Berlin = UTC+1).** Eine Serie hat ihre Berliner Zone
verloren: Regel „montags“, Beginn Sonntag 23:30 UTC. Heute wiederholt sie sich
also Montag 23:30 UTC, in Berlin dienstags. Wer Berlin wählt und „wie in der
Regel“ antwortet, bekommt den Beginn Montag 00:30 Berlin mit der Regel „montags“:
repariert. Eine Serie, die wirklich UTC meint (Regel „sonntags“, Beginn Sonntag
23:30 UTC), bekommt mit „wie in der Regel“ den Beginn Sonntag 00:30 Berlin, mit
„wie sie jetzt fallen“ Montag 00:30 Berlin mit der Regel „montags“.

**Wortlaut** (seit 138a gilt der neue Wortlaut dort; der alte folgt zum
Vergleich).
- Titel: „An welchen Tagen soll sich die Serie wiederholen?“
- Nachricht: „In {neue Uhr} beginnt die Serie am {Beginn neu}, in {alte Uhr} am
  {Beginn alt}. Ihre Wiederholungsregel nennt {Tage}. {Passung}“. {Passung} ist
  eines von: „Das passt zum Start in {Uhr}.“, „Das passt zum Start in beiden.“,
  „Das passt zum Start in keiner der beiden.“, „Aperio kann nicht erkennen, zu
  welcher Uhr sie passt.“
- Knöpfe: „Wiederholen am: Montag (wie in der Regel)“, „Wiederholen am: Dienstag
  (wie sie jetzt fallen)“ und „{alte Zone} behalten“, etwa „UTC behalten“. Bei
  mehreren Tagen „Wiederholen an: Montag und Mittwoch (…)“, bei einem Monatstag
  „Wiederholen am 15. des Monats (…)“.
- Englisch entsprechend: „On which days should the series repeat?“, „Repeat on:
  Monday (as the rule says)“, „Repeat on: Tuesday (where they fall now)“, „Keep
  UTC“.

**Ablehnungen (20a).** Lässt sich eine der beiden Antworten nicht umsetzen, fällt
ihr Knopf weg, und die Nachricht sagt: „Die Tage, wie sie jetzt fallen, lassen
sich nicht behalten: {Grund}.“ beziehungsweise „Die Tage, wie in der Regel,
lassen sich nicht behalten: {Grund}.“ Die Gründe sind dieselben wie beim
Verschieben ganzer Serien; dazu kommt ein eigener Grund, wenn ein Beginn oder
eine Ausnahme in die Frühjahrs-Lücke der neuen Uhr fiele. Nur wenn keine Antwort
möglich ist (etwa eine Regel mit festen Stunden bei neuer Uhrzeit), wird der
Wechsel selbst abgelehnt, und die Zone bleibt.

**Danach** geht der Fokus immer zurück auf den Zonen-Knopf. Bei „{alte Zone}
behalten“ oder Escape ändert sich nichts („Zeitzone der Serie nicht geändert:
UTC (ohne Sommerzeit)“). Bei einer Antwort wird die Zone gesetzt, die Felder
zeigen die neuen Werte, die Wochentag-Kästchen ändern sich, wenn die Regel
umgeschrieben wurde, und angesagt wird zusätzlich „Wiederholt sich am: Dienstag“.
Hat die Antwort den Beginn verschoben, heißt es statt „Die Serie beginnt zum
selben Zeitpunkt: …“: „Die Serie beginnt jetzt am {Beginn neu} auf dieser Uhr.“

Auf dem Desktop öffnet die Frage erst, wenn die Auswahl geschlossen ist und der
Fokus sicher auf dem Knopf liegt; die Nachricht wird bei jedem Knopf als
Beschreibung vorgelesen, der erste Fokus liegt auf „{alte Zone} behalten“. Auf
dem Handy öffnet sie unter iOS beim Schließen der Auswahl, unter Android einen
Moment später (im nächsten Frame), weil das Schließ-Ereignis dort fehlt; der erste
Fokus liegt auf dem Titel der Frage.

### Kopien in anderen Kalendern (23b)

Liegt die Serie in einer Termingruppe, bietet Aperio nach dem Speichern an, die
Zone auf die Kopien mitzunehmen. Diese Frage kommt nie vor dem Speichern.

Entschieden (2026-11-23) und gebaut mit Stufe 13: Die Zone geht in die
bestehende Mitnahme-Frage, zuerst in der Liste der Änderungen, etwa „Die
Änderung (Zeitzone: New York, Titel) mitziehen?“ (143a). Gefragt wird nach
dem Speichern der ganzen Serie, wenn die Serie vorher und nachher Uhrzeiten hat,
ihre Zone eine andere Uhr ist und die Zonen-Antwort des Kerns vorliegt. Vor der
Frage liest Aperio jede beschreibbare Kopie und fragt den Kern
(`cal_core::group_zone_carry`), wie sie die Zone bekommt:
- Eine Kopie folgt der Serie: dieselbe Uhrzeit und Tagesrückung auf der neuen
  Uhr, auch aus dem anderen Halbjahr (144a), mit ihrem bisherigen Abstand zur
  Serie (145a). Ihre Regel, ihre Löschungen, ihr Ende und ihre einzeln
  geänderten Termine (bei CalDAV, 95a) rücken mit.
- Eine Kopie, die schon so liegt, behält ihre Zeiten und ihre Zone;
  geschrieben wird sie nur, wenn sich Titel, Ort oder Beschreibung geändert
  haben. Stehen alle so und ändert sich sonst nichts, kommt keine Frage.
- Kann eine Serie die Zone nicht bekommen (ganztägig, der Kalender speichert
  die Zone nicht, ihre Termine liegen nicht an den Tagen der Serie, ihre Regel
  kann nicht rücken), bleiben ihre Zeiten und ihre Zone; Titel, Ort und
  Beschreibung gehen trotzdem mit (146a). Die Frage nennt sie mit Grund, der
  Bericht danach noch einmal; sie wird nicht erneut versucht.
- Eine Kopie, die dort keine Serie ist, bekommt Titel, Ort und Beschreibung;
  die Zone gilt für sie nicht, und die Frage sagt das. Beginn und Ende der
  Serie bekommt sie nicht: Es sind Zeitpunkte der Serie, und ein Einzeltermin
  an einem anderen Tag landete auf ihrem ersten Tag oder endete vor seinem
  Beginn (Prüfrunde 1 von Teil 4). Ändert sich kein Textfeld, wird sie nicht
  geschrieben.
- Die Frage sagt, um wie viele Tage die Termine der Kopien früher oder
  später liegen („Bei einer Kopie liegen die Termine danach einen Tag
  früher.“) und wie viele Kopien die Zone nicht bekommen. Bis 2026-12-16
  hieß es wie im Knopf aus 138a „rücken … vor“ und „zurück“; „vor“ ließ
  sich auch als „später“ lesen (Toni, 2026-12-16). Kann keine
  Kopie etwas bekommen, bleibt nur „Schließen“.

Eine Zonenänderung ohne Antwort des Kerns bietet weiter keine Mitnahme an
(137a für diesen Rand). Eine in einem Speichern „dieser und alle folgenden“
zieht seit Schritt 3.9d-2 des Bogens „Zeitzone jedes Termins“ mit, ab dem
Schnitt jeder Kopie (DESIGN-event-time-zone.md, K5, K8, K13).

### Wiederholung, Ganztägig, Umfänge

**Wiederholung aus:** Der Zeitpunkt bleibt, die Felder gehen zurück auf die
Geräte-Uhr, Zusatz und Hinweis verschwinden. Einmal angesagt: „Keine
Wiederholung. Die Zeiten stehen jetzt auf der Uhr dieses Geräts: …“ Gibt es die
aktuellen Uhrzeiten auf der Uhr der Serie nicht, bleiben sie wie getippt.

**Wiederholung wieder an** in derselben Sitzung: Die frühere Zone kommt zurück
(bei einer gespeicherten Serie die gespeicherte), der Zeitpunkt bleibt,
angesagt wie eine Wahl.

**Ganztägig an:** Die Daten bleiben, Auswahl und Hinweis verschwinden, die Zone
wird nicht gespeichert, wenn Ganztägig in dieser Sitzung eingeschaltet wurde. Eine
ganztägige Serie, unberührt gespeichert, behält ihren Wert wörtlich.

**Ganztägig aus:** Die Uhrzeiten kommen auf der gemerkten Uhr zurück. Eine
gespeicherte ganztägige Serie ohne solche Uhr bekommt die Gerätezone, und die
Uhrzeiten gelten wie getippt.

**Ganze Serie (191, 195, 198, 199):** Bearbeitet der Editor die ganze Serie, und
ihr Beginn wandert (Datum oder Uhrzeit) oder sie wechselt zwischen ganztägig und
mit Uhrzeit, liest er das wie „diesen und alle folgenden“ ab ihrem eigenen
Beginn: `planSeriesSplit(series, series.start)` ergibt den Plan `whole`,
`tailRecurrenceFor` die Regel (mitgewandert, 189), die gelöschten Termine (nach
Platz oder Tag), das Ende (194) und die Zone (ganztägig keine, aus ganztägig die
Gerätezone). Der Beginn bleibt, wo die Bearbeitung ihn hinlegt, auch neben der
eigenen Regel, wie Anbieter ihn zeigen; beginnen alte und neue Serie beide neben
ihrer Regel, gelten ihre ersten Vorkommen als erste Plätze (`old_start` im
Kern). Unberührt bleibt die Wiederholung, wie sie ist: Ein neuer Titel schreibt
keine Ausnahme um. Das Feld zeigt die verschobene Regel sofort (199), eine
Ablehnung (193) sagt es ohne „nur diesen Termin“, wenn die Serie selbst geöffnet
ist. Die Mitzieh-Dialoge schreiben jede Kopie, die eine Serie ist, ebenso ab
ihrem eigenen Beginn, wenn ihr Beginn wandert oder ihre Art wechselt; eine
Kopie, deren Regel nicht wandern kann, melden sie mit dem Grund. Das Ziehen
einer ganzen Serie bleibt eine Verschiebung jedes Vorkommens um gleich viele
Tage (`shift_series`, 198).

**Nur dieser Termin:** Geräte-Uhr, keine Zone; seit 2g-2b am Desktop und 2g-3b
am Handy steht er auf seinen eigenen Uhren (E11 in DESIGN-event-time-zone.md).
**Diesen und alle folgenden:** Uhr der Serie (21a); seit K8 lässt sich die Zone
des Rests wählen, er beginnt dann als eigene Serie auf der gewählten Uhr
(DESIGN-event-time-zone.md, 3.7).

**Titelvorschläge** füllen die Regel, lassen die Zone aber stehen.

### Prüfen und Speichern

- **Lücke:** Gibt es einen getippten Beginn oder ein getipptes Ende auf der Uhr
  der Felder nicht, lehnt Aperio das beim Speichern ab, sichtbar, sobald die
  Uhrzeit feststeht: „{Zeit} gibt es am {Datum} in {Uhr} nicht: Die Uhren werden
  vorgestellt. Wähle eine andere Uhrzeit.“ Einzeltermine behalten das heutige
  Verhalten.
- **Doppelte Stunde im Herbst:** Die frühere der beiden Möglichkeiten gilt.
- **Unberührte Werte** speichern die gespeicherten Zeitpunkte unverändert.
- **Eine Speicherfunktion** ersetzt `editedRecurrence` an jeder Stelle. Heute
  würde eine Wahl nie gespeichert, weil `editedRecurrence` die alte Zone behält.
  Unberührt heißt: der gespeicherte Wert wörtlich; gewählt: die kanonische Zone;
  UTC: keine Zone.
- **Anlegen aus dem Editor** stempelt nie die Gerätezone über eine gewählte UTC.
- **Schreibweise der Gerätezone:** Bis Stufe 10 bekommt eine neue Serie die
  Gerätezone so, wie das Gerät sie schreibt, etwa `Asia/Calcutta` (26a). Stufe 10
  entscheidet, ob die Vorbelegung kanonisch gespeichert wird: ja (117a,
  bestätigt), sobald die Editoren das Formular-Modell lesen (Stufe 12).
- **Kopieren und Duplizieren** behalten die Zonen-Entscheidung der Quelle: Eine
  Serie auf „UTC (ohne Sommerzeit)“ bleibt als Kopie auf UTC, statt die
  Gerätezone zu bekommen (gebaut mit PR 8b, 262). Das Verschieben einer ganzen
  Serie ändert die Zone ohnehin nicht.
- **UNTIL:** Ein unberührtes Ende bleibt roh. Ein geändertes Enddatum wird als
  23:59:59 dieses Datums auf der Uhr der Serie gespeichert, als UTC-Zeitpunkt. Ein
  UTC-UNTIL wandert nur über den Zonenwechsel. WKST bleibt erhalten.

### UTC und Anbieter

- **Was als UTC gilt:**
  - keine oder eine leere Zone;
  - die 18 Namen, die tzdata UTC gibt: `Etc/UTC` mit seinen sieben Verweisen wie
    `UTC`, `Zulu` oder `Etc/Universal`, und `Etc/GMT` mit seinen neun Verweisen
    wie `GMT`, `GMT0` oder `Greenwich`;
  - jeder Name, den tzdata nicht kennt: ein Windows-Name, ein Versatz wie
    `+05:30` oder eine Zone, die neuer ist als Aperios tzdata.

  Groß- und Kleinschreibung zählt nicht, Leerzeichen werden nicht entfernt. Das
  ist eine einzige Kern-Regel (`cal_core::series_clock`). Ansichten, Erinnerungen
  und die Gerätezone benutzen sie (26a). `Etc/GMT±N` bleibt eine benannte Zone
  und steht als „Aktuell: Etc/GMT+8 (nicht in Aperios Liste)“ da.
- **Zusammengelegte Orte (25b):** tzdata führt 139 Orte als Verweis auf eine
  andere Stadt, deren Uhr seit 1970 gleich läuft: 106, die früher eine eigene
  Zone mit Länderzeile hatten, und 33 weitere (etwa Montreal auf Toronto).
  Beispiele: Oslo, Stockholm und
  Kopenhagen verweisen auf Berlin, Amsterdam auf Brüssel, Reykjavik auf Abidjan.
  Die Liste bleibt bei 312 Zonen. Die Suche findet einen solchen Ort als „Berlin
  (auch Oslo)“, und gespeichert wird das Ziel.
- **Was die Anbieter für „keine Zone“ bekommen**, bleibt wie heute: Google
  `Etc/UTC`, Microsoft 365 `UTC`, CalDAV `Z`, Exchange keine Zone. Bis Stufe 4
  schrieb Exchange für fünf der 18 UTC-Namen (`UTC`, `Etc/UTC`, `Etc/GMT`,
  `Etc/Universal`, `Etc/Zulu`) `Id="UTC"`. Ab Stufe 4 schreiben alle UTC-Namen
  keine Zone (26a); ein Anlegen ohne Zone ist laut Microsoft-Dokumentation UTC.
- **Exchange:** Ein Update ohne StartTimeZone lässt einer Serie ihre Zone
  (Runde 1). Ein Wechsel auf UTC schreibt deshalb seit Stufe 7 die
  Windows-Zone `UTC` ausdrücklich (99a), und „UTC (ohne Sommerzeit)“ ist auch
  in einer Exchange-Serie mit Zone wählbar.
- **Zonen, die Exchange nicht speichern kann,** sind nach 22a markiert und
  nicht wählbar. Seit Stufe 4 sind es vier:
  - Antarctica/Troll, für das CLDR keinen Windows-Namen hat;
  - America/Scoresbysund, Antarctica/Casey und Antarctica/Vostok, deren
    Windows-Name in CLDR eine andere Uhr hat. Exchange würde dort eine andere
    Zone speichern als die gewählte.

  Die erzeugte Tabelle nennt sie, und ein Test hält die Liste fest. Eine neue
  Serie mit so einer Gerätezone beginnt auf UTC; das Speichern fragt dann
  „Trotzdem speichern?“ mit dem Grund „„{Kalender}“ kann die Zeitzone {Stadt}
  nicht speichern: Die Serie steht dann auf UTC …“, und Nein führt zum Knopf
  „Zeitzone der Serie“ (seit 2026-11-30; vorher stand der Satz nach der
  Endzeit). Kopieren oder Verschieben nach Exchange wird mit der Zone im
  Grund abgelehnt.
- **Exchange** liest seit PR 8a den ersten Tag einer Serie auf der Uhr, auf
  der Exchange sie wiederholt (`rule_start`): ganztägig der Tag des
  Geräts, beim Anlegen die geschriebene Zone, beim Ändern die gespeicherte
  Startzone, solange die Uhr bleibt (234), und die geschriebene Zone, wo sie
  wechselt (241), sonst UTC. Eine neue Zone behält die gespeicherte Uhrzeit
  (Runde 1, B2; Live-Test 8a, Schritt 9). Deshalb schreibt ein Ändern seit dem
  Zonen-PR die Zone zuerst; nennt sie eine andere Uhr als die gespeicherte,
  folgen Beginn, Ende und Ganztägig, auch unverändert, mit den Werten des
  Servers (240), und die Regel kommt zuletzt, nur wenn sich ihre gebaute Form
  ändert (241). Bekommt eine ganztägige Serie Uhrzeiten, kommen Beginn und
  Ende vor und nach der Zone und die Regel immer (244). Schreibt ein Ändern
  Beginn und Ende einer Serie zu neuen Zeitpunkten, die Uhr ihres Beginns oder
  ihr Muster neu, fragt Aperio vorher, was dabei verloren ginge: einzeln
  geänderte Vorkommen und gelöschte, die es nicht wieder zuordnen kann; die
  übrigen gelöschten löscht es danach wieder (243, 246-253). Ein Wechsel nur
  der Zone des Endes fragt seit der Live-Runde F7 nicht mehr, wo Exchange
  beide Ränder unter einer benannten Zone speichert (245). **Microsoft 365** liest seit Stufe 5 Start- und
  Enddatum und die Standard-Tage auf der Uhr, auf der der Beginn geschrieben
  wird: ganztägig der Tag des Geräts, mit Zone der Tag dieser Zone, sonst
  UTC.
- **Handy-Kalender** speichern keine Regel; die Auswahl ist dort nicht da.

### Nach dem Speichern

Ansichten, Agenda, Widget, Erinnerungen, Benachrichtigungen und Ansagen bleiben
auf der Uhr des Geräts. Ein Sync-Konflikt auf der Zone eines Termins nennt im
Konfliktdialog auf jeder Seite die Stadt („Berlin“, „New York“, „UTC“) statt
der rohen Daten (Stufe 14). Seit 0.3.0 steht die Zone nicht mehr in der
Wiederholung, sondern am Beginn und am Ende des Termins; die Felder heißen
darum „Zeitzone Beginn“ und „Zeitzone Ende“ (DESIGN-event-time-zone.md, T1,
T6 und T12).
Zwei Schreibweisen derselben Uhr (UTC und keine Zone, ein Alias und seine
Zone) sind gar kein Konflikt mehr.

### Hilfe

Ein neuer Abschnitt „Zeitzone einer Serie“ in `03-events.md` (Deutsch und
Englisch):

1. Was die Zone entscheidet.
2. Wo die Auswahl erscheint.
3. Uhrzeiten werden auf dieser Uhr getippt (Feldbeschriftung, Hinweis zum
   Gerät).
4. UTC (ohne Sommerzeit) heißt: keine Zone.
5. Wechseln: Bei einem neuen Termin bleiben die getippten Zeiten, bei einem
   gespeicherten der Zeitpunkt; im anderen Sommerzeit-Halbjahr verschiebt sich
   die Serie um eine Stunde.
6. Die Wochentag-Frage, mit dem Berlin-Beispiel und den Ablehnungen.
7. Suchen in der Liste: Städte unter ihrem englischen Namen; der Versatz ist der
   am Beginn der Serie.
8. Warnung nach 16b: Beim Anbieter geänderte Einzeltermine bleiben an ihrer
   alten Zeit hängen; Verweis auf den Abschnitt „Einzeln geänderte oder gelöschte
   Termine“.
9. Kopien in anderen Kalendern (23b).
10. Grenzen: Microsoft-365-Serien, Handy-Kalender, Exchange, Anzeigen auf der
    Geräte-Uhr.

In „Fehlersuche & Protokolle“: Eine Serie, die ihre Zone verloren hat, zeigt
UTC-Zeiten. Ganze Serie öffnen, Zone wählen, bei einer Serie nahe Mitternacht die
Wochentag-Frage beantworten.

## Stufenliste

Die Stufen beschreiben den Stand, mit dem sie gebaut wurden (chrono-tz,
tzdata 2025b, CLDR release-48-2). Für die Zonendaten gilt seit 2026-11-21 die
Entscheidung unter 32a.

Jede Stufe ist ein eigener PR. Wo die Oberfläche berührt wird, kommen Desktop und
Handy im selben PR.

1. **Handy-Tür zu series_shift** — `feat(mobile): a door into cal_core::series_shift`.
   cal-ffi-Export, Kotlin- und Swift-Funktion, `CalFfiModule.ts`, Installation
   in `mobile/index.ts`, Bindungen neu erzeugt. Schließt die Lücke aus #69.
2. **Zonennamen und eine UTC-Regel** — `feat(core): generated zone names and one UTC clock`.
   `cargo xtask tz-list [--check]` liest die tzdata-Dateien, die chrono-tz
   mitliefert. Er schreibt `crates/cal-core/src/series_clock/zone_names.rs`: alle
   597 Namen mit der Zone, auf die sie verweisen, und die 312 Zonen der Liste.
   Dabei prüft er an chrono-tz selbst, dass die Namen, die auf `Etc/UTC` oder
   `Etc/GMT` verweisen, genau die Zonen sind, deren Uhr von 1800 bis 2099 in
   jedem Monat UTC zeigt. Dass es 18 sind, prüft ein Test im Kern.

   Dazu gehören die Kern-Regeln `canonical_zone` und `series_clock_zone`, Türen
   in WebAssembly und cal-ffi und die Hülle `shared/seriesClock.ts`.
   `zoneOrNull`, `localTimeZone` und die Erinnerungen in host-core laufen darüber
   (26a). Die gemeinsame Fixture `seriesClock.json` lesen der Kern, die
   WebAssembly-Tür und die Handy-Tür.

   Gemessen:
   - Das WebAssembly-Modul wächst um 20,6 KB, gepackt um 6,5 KB (gzip) bzw.
     7,2 KB (brotli, so packt Tauri).
   - Ein Aufruf kostet in Node etwa 0,4 µs, einmal pro Serie beim Aufklappen.
   - WebView2 152 meldet `Asia/Calcutta`, `Europe/Kiev` und für jede
     UTC-Schreibweise `UTC`.
   - Hermes auf iOS und Android ist nur aus dem Quelltext gelesen. Das prüft der
     nächste Handy-Build.
3. **Die Weltliste mit Versatz und Suche** — `feat(core): the world zone list with offsets, and its search`.
   `cal_core::zone_list` baut auf der Namens-Tabelle aus Stufe 2 auf. Der
   Generator schreibt dafür zu jedem Namen seine Art, gelesen aus den
   Abschnitten von tzdatas `backward`.
   - Namen, Suche und die Einordnung einer gespeicherten Zone oder der Gerätezone
     brauchen keine Zeitzonen-Regeln. Sie stehen im normalen Kern, auf dem
     Desktop synchron über WebAssembly.
   - Nur die Versätze und die Reihenfolge brauchen chrono-tz. Sie stehen hinter
     dem Kern-Feature `zones`: auf dem Desktop ein Tauri-Befehl (`zone_offsets`),
     auf dem Handy eine synchrone cal-ffi-Tür. CI prüft, dass chrono-tz nicht in
     die WebAssembly-Tür gerät.

   Die Fixture `timeZoneFilter.json` lesen Kern, Handy-Tür und WebAssembly-Tür
   (diese ohne die Zeilen mit Versatz).

   Gemessen:
   - chrono-tz im WebAssembly-Modul kostete etwa 879 KB, deshalb bleibt es dort
     aus. Stufe 3 ohne chrono-tz: +85,8 KB roh, +33,4 KB gzip, +18,7 KB brotli;
     davon die Unicode-Zerlegung der Faltung 21,5 KB roh, 1,5 KB brotli.
   - Die native Handy-Bibliothek enthält chrono-tz schon heute (über host-core
     und die Adapter). Ein Prototyp mit Feature, Faltung und Suche wuchs um
     etwa 21,6 KB (arm64 `.so`), gepackt um etwa 5,3 KB.
   - Ein einfacher Prototyp auf dem Desktop (x64, release) brauchte für die
     Liste mit Versätzen etwa 0,45 ms und für eine Suche etwa 1,2 ms. Er
     rechnete dabei die Versätze bei jeder Suche neu; der gebaute Kern trennt
     beides, die Suche bekommt die Versätze mitgegeben.
   - Noch nicht gemessen: der Zuwachs der iOS-App und was ein Aufruf der
     Versätze für 312 Zonen auf einem Handy kostet.
   - WebView2 152 und Edge 154 (tzdata 2025c) stimmen mit chrono-tz 2025b
     überein.
   - Alte Android-Versionen kennen einzelne Zonen nicht. Von den 597 Namen
     fehlen Android 7.0 elf, 7.1.2 sieben, 8 und 9 sechs und 10 ohne
     Aktualisierung fünf; alle sind gelistete Zonen. Das ist aus AOSP-Dateien
     abgeleitet, nicht auf Geräten gemessen.
   - Die Vorlese-Form hat Toni gewählt: Form F, „UTC−04:00“.
4. **Exchange-Zonentabelle aus CLDR** — `feat(ews): Windows zone table generated from CLDR windowsZones`.
   `cargo xtask windows-zones` erzeugt die Tabelle des EWS-Adapters aus der
   CLDR-Datei `windowsZones.xml`. Die Datei liegt mit Lizenz und Herkunft
   (Release, Datum, sha256) heute in `crates/cal-core/cldr/`, und CI prüft die
   Tabelle mit `--check`. Jeder Name läuft dabei durch `cal_core`, also durch
   dieselbe Regel, die der Adapter beim Schreiben fragt.
   - Lesen: Die Endzone `tzone://Microsoft/Utc` heißt keine Zone (43b). Sonst
     liest sich der Name der Startzone als die Zone seiner Standardzeile, in
     tzdatas kanonischer Schreibweise. `UTC` und unbekannte Namen heißen keine
     Zone.
   - Schreiben: erst die Kern-Regel (26a), dann der Windows-Name der Zone. Ein
     zusammengelegter Ort schreibt den Namen seines Ziels (25b). Vor dem ersten
     Speichern einer Serie mit Zone fragt der Adapter den Server einmal, welche
     Namen er kennt (41a). Einen Namen, den er nicht kennt, bekommt er nicht:
     Seit Stufe 7 lehnt Aperio das Speichern mit Grund ab (98a); vorher ging
     die Serie ohne Zone hinaus, und nur das Protokoll nannte sie. Kann der
     Server nicht gefragt werden, gehen die CLDR-Namen raus, und das nächste
     Speichern fragt erneut.
   - Eine ganztägige Serie schreibt nie eine Zone (46a). Die Regel steht im Kern
     (`written_zone`, bis Dezember 2026 `written_series_zone`), und Exchange,
     Microsoft 365, Google und CalDAV fragen sie. Microsoft 365 schreibt ganztägige Tage ohnehin als
     Mitternacht in UTC, Google und CalDAV als Datum; die Zone der Serie ging
     bei keinem der drei mit. Exchange fragt für eine ganztägige Serie auch nicht mehr, welche
     Zonen der Server kennt.
   - Die Termine im Speicher des Adapters kannten die Endzone nicht. Der
     Zustand eines Ordners trägt deshalb eine Leser-Version (`ITEM_PARSER`);
     ein Zustand von einem älteren Leser wird verworfen, und der Ordner wird
     einmal von vorn gelesen.
   - Ein Uhr-Wächter vergleicht jede Zone fünf Jahre ab der Veröffentlichung
     des Releases mit der Standardzone ihres Windows-Namens. Weicht die Uhr ab,
     wird die Zone nicht geschrieben (22a).
   - Der Sync-Token, den der Host speichert, trägt einen Fingerabdruck der
     Zonen-Übersetzung: die Zeilen der Tabelle und eine Nummer für die Leseregel.
     Nennt der Token eine andere Übersetzung, gibt der Adapter alle
     zwischengespeicherten Exchange-Termine einmal neu aus, ohne Exchange neu zu
     lesen. Sonst behielte die Ansicht eine Zone, die die alte Tabelle gelesen
     hat, und das nächste Bearbeiten schriebe sie unter dem neuen Namen an
     Exchange. Weil der Host einen Token nur zusammen mit seinen Terminen
     speichert, geht eine Neuausgabe nicht verloren, wenn eine Übertragung
     scheitert.

   Gemessen:
   - CLDR 48.2 (`release-48-2`, 17. März 2026) ist aktuell. `windowsZones.xml`
     ist von 48 bis 49-alpha2 byte-gleich und auf dem Stand von tzdata 2025b; sie
     kennt 139 Windows-Namen.
   - 311 der 312 gelisteten Zonen und 596 der 597 Namen haben in CLDR einen
     Windows-Namen, nur Antarctica/Troll nicht. 15 Zonen stehen dort nur unter
     einer alten Schreibweise, etwa Kolkata als Calcutta und Kyiv als Kiev.
   - Drei Zonen stehen unter einem Windows-Namen mit anderer Uhr: Scoresbysund,
     Casey und Vostok. Speicherbar sind also 308 gelistete Zonen, dazu die 26
     festen Versätze `Etc/GMT±N`. Der erste Lauf des Generators fand genau diese
     Zahlen.
   - Auf einem Windows-11-Rechner (Build 26220, TzVersion 7ea0002) ergeben die
     Windows-Regeln aller 139 Windows-Namen im Januar und im Juli 2026 dieselben
     Versätze wie ihre Standardzone. Darauf stützt sich der Uhr-Wächter.
     Exchanges eigene Tabellen sind nicht gemessen.
   - Die alte Handtabelle schrieb 138 gelistete Zonen. Drei Zeilen waren
     falsch: Chihuahua, Almaty und Beirut mit dem erfundenen Namen
     „Lebanon Standard Time“. 31 Windows-Namen las sie nicht, und sie
     kanonisierte nicht: `Asia/Calcutta` bekam keine Zone.
   - Beim Zurücklesen kommen von den 308 speicherbaren gelisteten Zonen 131 als
     sie selbst zurück und 177 als eine andere Zone auf derselben Uhr, etwa Wien
     als Berlin. 11 davon kommen als `Etc/GMT±N` zurück.
   - Microsoft dokumentiert: Ein Anlegen ohne Zone ist UTC. Eine Zeit mit `Z`
     zusammen mit StartTimeZone gilt als UTC. Nur die Zone zu ändern verschiebt
     die gespeicherten Zeitpunkte. Was ein Update ohne StartTimeZone macht, ist
     nicht dokumentiert.
   - EWS in Exchange Online wird ab Oktober 2026 abgeschaltet und ab April 2027
     ganz. Tonis Testserver ist ein eigener (39).
   - Live-Test an Tonis Exchange-Server (38a; Exchange 2019, Build 15.2.2562,
     15. September 2026). Die Anfragen erzeugte ein ignorierter Test aus
     Aperios Code (`live_test_requests`, mit Paket E der Aufräumrunde im
     Dezember 2026 entfernt; in der git-Geschichte):
     - Der Server kennt 140 Windows-Namen: alle aus CLDR außer
       „Sao Tome Standard Time“, dazu Kamchatka und Mid-Atlantic.
     - Ein erfundener Name bekommt `ErrorTimeZone`, und das ganze Anlegen
       scheitert. Daraus folgt 41a.
     - Berlin, Beirut, Wolgograd, Juba, Qyzylorda und Punta Arenas werden mit
       ihrer Zone angenommen, die Termine liegen vor und nach der Zeitumstellung
       richtig.
     - Ein Update ohne Zone lässt die Zone und die Zeitpunkte, wie sie sind.
     - Ein Update, das Beginn und Ende vor einer neuen Zone setzt, verschiebt
       die Zeitpunkte: Exchange behält die Uhrzeit und gibt ihr die neue Zone
       (08:00Z wurde zu 01:00Z). Ein Zonenwechsel muss die Zone deshalb vor
       Beginn und Ende oder getrennt senden (Stufen 9 und 12). Seit dem
       Zonen-PR tut das jedes Ändern (240).
     - Eine Serie ohne Zone kommt mit der Startzone `Greenwich Standard Time`
       und der Endzone `tzone://Microsoft/Utc` zurück. Daraus folgt 43b.
     - Eine ganztägige Serie mit Zone legt Exchange auf die Tagesgrenzen dieser
       Zone und macht zwei Tage daraus. Outlook zeigt sie am Montag, aber über
       zwei Tage. Der „Dienstag“, der zuerst gemeldet wurde, war in Aperio
       abgelesen (siehe Runde 2). Das trifft heute schon jede ganztägige Serie
       in einer der 138 Zonen der alten Tabelle. Daraus folgt 42a.

   Live-Test Runde 2 (15. September 2026, derselbe Server). Gemeint war jeweils
   eine wöchentliche ganztägige Serie ab Montag, dem 19. Oktober 2026. Aperio
   schickt Beginn und Ende als UTC-Mitternacht. Die Wochentage wurden in Outlook
   und in Aperio abgelesen:
   - Ohne Zone (A10) und mit der Zone UTC (A11) speichert Exchange 00:00Z bis
     00:00Z am nächsten Tag. Outlook zeigt die Serie am Montag, einen Tag lang.
     Ohne Zone kommen wieder die Startzone Greenwich und die Endzone
     `tzone://Microsoft/Utc` zurück.
   - Eine Serie in Abidjan mit Uhrzeit (A12) behält die Endzone `Greenwich
     Standard Time`. Die Endzone trennt sie also von einer Serie ohne Zone
     (43b).
   - Reparatur einer Serie mit Zone Los Angeles durch ein Update auf UTC:
     - Kommt die Zone nach Beginn und Ende (B3), speichert Exchange drei Tage,
       und Outlook zeigt Montag bis Mittwoch.
     - Kommt die Zone zuerst (B4), ist die Serie danach sauber: Montag, ein Tag.
   - Aperio zeigt jede dieser Serien einen Tag zu spät, also am Dienstag. Das
     ist ein Lesefehler in Aperio, nicht in Exchange.

   Live-Test Runde 3 (18. September 2026, derselbe Server). Toni hat die
   Termine in Outlook classic angelegt und dort und in einem Aperio-Build vom
   5. September nachgesehen. Gemeint war jeweils Montag, der 19. Oktober 2026:
   - Outlook speichert einen ganztägigen Termin als 18T22:00Z bis 19T22:00Z mit
     der Zone W. Europe, mit Erinnerung und leerem HTML-Text.
   - Regel 47a lässt solche Termine auf ihrem Tag:
     - Eine Serie mit neuem Titel bleibt unverändert.
     - Ein Einzeltermin und eine Ausnahme, die auf Dienstag verschoben werden,
       liegen danach genau einen Tag am Dienstag.
     - Die Zone bleibt in allen drei Fällen.
   - Die heutige Regel beschädigt solche Termine. Aperio schickt
     UTC-Mitternacht ohne Zone, Exchange rundet in der gespeicherten Zone, und
     Serie wie Einzeltermin belegen in Outlook danach Montag und Dienstag.
     Dabei ändert Exchange auch die Zone: beim Einzeltermin auf
     `tzone://Microsoft/Utc`, bei der Serie die Startzone auf Greenwich.
   - Exchange rundet in der gespeicherten Zone, nicht in der Zone des
     Postfachs. Ein Einzeltermin in Tokio wurde auf Tokioter Mitternacht
     gerundet (18T15Z bis 20T15Z).
   - Ein ganztägiger Termin auf Tokioter Mitternacht steht in Outlook in Berlin
     am Montag, einen Tag lang. Das widerlegt die Regeln, die nur auf das
     Datum abschneiden.
   - Eine tägliche ganztägige Serie mit dem Startdatum, das Aperio heute
     schickt (18. Oktober für Montag, den 19.), beginnt in Exchange am Sonntag,
     dem 18. Oktober.
   - Aperios Änderung einer Ausnahme scheitert. Exchange lehnt das Löschen der
     Wiederholung an einer Ausnahme ab (`ErrorInvalidPropertyDelete`), und die
     ganze Änderung schlägt fehl. Ohne dieses Löschen geht sie durch. Das
     betrifft auch main.
   - Aperio zeigt eine Ausnahme unter dem Betreff der Serie, nicht unter ihrem
     eigenen. Die verschobene Ausnahme steht richtig nur am Dienstag.
   - Aperio zeigt die beschädigte Serie einen Tag zu spät (Lesefehler, 48a).

   Live-Test 8a (10. Oktober 2026, derselbe Server). Toni hat die Schritte 1
   bis 5 mit einem Desktop-Build von PR 8a von Hand gemacht und in Outlook
   nachgesehen. Die Schritte 6 bis 9 hat ein Testprogramm außerhalb des
   Repositorys über Aperios eigenen Adapter gemacht; es hat seine Termine
   selbst per EWS angelegt und zurückgelesen, was Exchange speichert und was
   die Kalenderansicht zeigt. Gemeint war jeweils November 2026:
   - Eine neue ganztägige Serie (täglich, 4 Mal, ab Montag, dem 2.) steht vom
     2. bis zum 5., eine zweiwöchentliche am 2., 16. und 30. Eine Serie mit
     Uhrzeit um 00:30 ohne gewählten Wochentag steht montags. Der Datumsfehler
     ist damit behoben. Eine ganztägige Serie ohne Zone zeigt Outlook mit der
     Zone „(UTC+00:00) Monrovia, Reykjavik“, also Greenwich (43b).
   - Ein ganztägiger Outlook-Termin, von Montag auf Dienstag verschoben, und
     eine Ausnahme einer Outlook-Serie liegen danach einen Tag am neuen Tag
     (47a). Eine reine Regeländerung lässt eine Outlook-Serie auf ihren Tagen:
     Die Regel beginnt am Tag des Geräts (`rule_start`, der Datumsfehler).
   - Exchange 2019 schickt die Definition einer eigenen Zone mit, in `GetItem`
     und in `SyncFolderItems`. Gemessen ist das an einem Termin, den das
     Programm selbst mit Definition angelegt hat (ganztägig, eigene Zone
     UTC+03:00, Id „Customized Time Zone“, die Exchange so zurückgab): auf
     Mittwoch verschoben, liegt er auf der Mitternacht dieser Zone, einen Tag
     lang (232, 239). Ein Termin mit der Zone „Europe/Berlin“ ebenso auf
     Berliner Mitternacht (236). Ein Termin vom iPhone oder aus einer
     Einladung und die Ablehnung nach 237 sind nicht gemessen; Schritt 6 war
     ohne Exchange im Apple-Kalender nicht machbar. Später gemessen (Datei-
     Import, Runde ICS-5, Lauf 130307): Die Serie einer importierten
     Einladung speichert Exchange mit der Startzone `Name="Europe/Berlin"`
     neben leerer `Id` und der Endzone `Id="Europe/Berlin"`. Seit I6e
     (DESIGN-file-import.md) nennt der Name die Zone, wo die Kennung leer
     ist, und tzdatas Name gilt auch für die Zone einer Serie.
   - Ein Termin mit Uhrzeit in der Zone W. Europe, wie Outlook ihn speichert
     (vom Programm per EWS angelegt), in Aperio ganztägig gemacht, liegt einen
     Tag auf Berliner Mitternacht.
   - Exchange gibt Start- und Enddatum einer Serie in W. Europe ohne
     `TimeZoneContext` mit Versatz zurück: `2026-11-04+01:00`.
   - Ein Schnitt „dieser und alle folgenden“ an einer täglichen Serie mit
     Uhrzeit zeigt den Schnitttag doppelt. Aperio kürzt die alte Serie mit
     `UNTIL` eine Sekunde vor dem Schnitt, das Enddatum ist dessen Datum, und
     Exchange zählt das Enddatum mit (235). Ein vor dem Schnitt gelöschtes
     Vorkommen bleibt gelöscht. Nach dem Schreibcode von main wäre es dort
     genauso. Behoben durch 254: Der Schnitt endet am Tag davor, auf der Uhr
     der Serie (Live-Runde 10a).
   - Ein in Aperio angelegter Einzeltermin, Montag 00:30, in einem Speichern
     wöchentlich gemacht, steht danach sonntags um 23:30. Die Änderung schrieb
     die Regel (ab Sonntag, dem Tag der gespeicherten Zone UTC, 234) und danach
     die Zone, aber weder Beginn noch Ende. Die neue Zone hat die gespeicherte
     Uhrzeit 23:30 behalten. In welcher Reihenfolge Exchange Regel und Zone
     anwendet, zeigt das nicht: Die Regel nannte den Sonntag selbst, und eine
     Zone, die die Uhrzeit behält, behält auch deren Tag; jede Reihenfolge
     ergäbe sonntags 23:30. 234 bleibt abgeleitet (Runde 1), weder bestätigt
     noch widerlegt. Nach dem Schreibcode von main wäre es dort genauso. Der
     Zonen-PR schreibt die Zone, dann Beginn und Ende, dann die Regel am Tag
     der neuen Zone (240, 241); der Live-Test Zone hat es so gemessen (L1,
     L1b).
5. **Exchange und Microsoft 365 lesen Serien-Daten auf der Uhr der Serie** — `fix(ews, graph): read a series' dates on its own clock when writing`.
   Der Exchange-Teil ist mit PR 8a gebaut, zusammen mit 47a (57a), und im
   Live-Test 8a gemessen. Der Microsoft-365-Teil ist gebaut (2026-11-21):
   Aperio schreibt kein `recurrenceTimeZone`, also liest Graph die Daten
   der Regel auf der Uhr des Beginns, und `startDate` muss dessen Datum
   sein. Die Regel beginnt deshalb an dem Tag, an dem der Beginn
   geschrieben wird: ganztägig am Tag des Geräts, mit Zone am Tag dieser
   Zone, sonst am UTC-Tag; Standard-Wochentag, -Tag und -Monat kommen von
   diesem Tag. Ein Schnitt endet wie bei Exchange am letzten Tag, dessen
   Vorkommen spätestens zum `UNTIL` beginnt (`cal_core::last_day_through`).
   Ungemessen (Toni, 2026-11-21: messen, sobald ein Microsoft-Konto zum
   Testen da ist), ob Graph das Enddatum wie Exchange ganz auf der Uhr der
   Serie zählt und wie es recurrenceTimeZone beim Zurücklesen nennt. Der
   Schnitt ruht, bis der Adapter Serienköpfe liest. Serien, die Aperio
   schon mit falschem Starttag geschrieben hat, bleiben, wie sie sind (231):
   einmal verschieben und Wochentag oder Tag in der Wiederholung neu wählen.
6. **Kalender melden, welche Zonen sie speichern** — `feat(plugin-core): calendars declare which series time zones they can store`.
   Gebaut (2026-11-21, 97a): `recurrence.time_zones` im Manifest ist
   `"all"` (Vorgabe), `"none"` (Handy-Kalender) oder eine Liste (Exchange:
   334 kanonische Zonen, die die CLDR-Tabelle mit einer Windows-Kennung
   schreibt; von den 312 gelisteten fehlen Troll, Scoresbysund, Casey und
   Vostok). `cargo xtask windows-zones` schreibt die Liste mit der Tabelle,
   `--check` und ein Test halten sie dazu. Desktop und Handy fragen dieselbe
   Regel (`host_core::builtin_adapters::recurrence_capabilities_for_account`):
   erst die eingebauten Manifeste, dann die geladenen Plugins. Das Handy
   fragte vorher nur die Plugins; seine eigenen Kalender meldeten deshalb
   jede Zone. Die Antwort steht in der Kalenderzeile
   (`recurrence_capabilities`); die Editoren lesen sie mit dem
   Formular-Modell und den Auswahldialogen (Stufen 10 und 11). Seit
   2026-12-06 (PR 4 des Bogens „Zeitzone jedes Termins“, T8) steht sie am
   Kalender (`Calendar::time_zones`), nicht mehr im Manifest, und die
   Exchange-Liste berechnet der Adapter.
7. **Exchange sagt, was es nicht speichern kann** — `fix(ews): keep what Exchange can store, and say when it cannot`.
   Nach der Messung aus Stufe 4, und vor den Editoren, damit ein Wechsel auf UTC
   oder eine nicht speicherbare Zone nie still verpufft. Gebaut (2026-11-21):
   98a als `cal_core::WriteRefusal::SeriesZoneNotStorable` (die kanonische
   Zone seit Stufe 2-3f im Feld `zone` des Fehlers, vorher vorn im Detail;
   im Detail ein Wort fürs Protokoll, `no-windows-zone`, `other-clock`,
   `not-on-server`); beim Anlegen immer, beim Ändern nur,
   wo die Zone neu hinausginge (nicht, wo die Kopie des Servers schon auf
   ihr wiederholt). Der Satz nennt die Zone als ihre Stadt aus der
   Weltliste des Kerns (`cal_core::zone_list::zone_city`). Kopieren und Verschieben
   nach Exchange legen an und werden so mit der Zone im Grund abgelehnt.
   99a: Ändert Aperio eine Serie, deren Kopie auf dem Server auf einer
   benannten Zone wiederholt, auf UTC (oder auf keine Zone), schreibt der
   Adapter zuerst `StartTimeZone`/`EndTimeZone` mit `Id="UTC"`, danach
   Beginn und Ende auf der neuen Uhr (240) und die Regel (241). Nur am
   Serienkopf, und nur mit der Kopie des Servers. Jedes Ändern einer Serie
   mit Uhrzeit fragt dafür die Zonenliste des Servers; kennt er `UTC`
   nicht, lehnt 98a ab. Live-Test Zonen-UTC (22. November 2026, Tonis Server,
   Programm `ews-zones utc` über Aperios eigenen Adapter): Der Server kennt
   `UTC`. Eine Serie in Berlin, vier Dienstage ab dem 20. Oktober um 10:00,
   stand vorher um 08:00 und nach der Zeitumstellung um 09:00 UTC; nach dem
   Wechsel speichert Exchange Beginn- und Endzone `UTC`, und alle vier Termine
   stehen um 08:00 UTC. Die Serie wiederholt sich also auf UTC.
8. **Datum, Uhrzeit und Regel auf einer Serien-Uhr** — `feat(shared): dates, times and repeat rules on a series clock`.
   Umrechnung mit Lücke und Doppelstunde, Formularfelder mit Uhr, Regel-Ableitung
   aus dem Tages-Schlüssel, WKST, UNTIL. Noch unsichtbar. Fixture
   `wallClock.json`. Vorher messen: ob der Datums-Picker auf dem Handy eine feste
   Zone annimmt, und ob Node auf den CI-Linux-Rechnern IANA-TZ-Werte beachtet.
   Beides ist beantwortet (Picker aus dem Code, CI mit #186: Vitest läuft dort
   auch in New York und Auckland, hinter einem Wächter). Gebaut, Schritt 1
   (2026-11-22): Die Teile, die eine Regel vom Tag des Beginns nimmt
   (Wochentag, Tag im Monat, der wievielte Wochentag, letzte Woche, Monat),
   liest der Kern aus dem Tages-Schlüssel (`cal_core::day_parts`, Fixture
   `dayParts.json`), nicht mehr ein `Date` auf der Uhr des Geräts; beide
   Editoren nehmen dafür eine gemeinsame Regel (heute
   `cal_core::event_repeat`) statt je einer Kopie. WKST bleibt beim Bearbeiten
   erhalten. Gebaut, Schritt 2: die Wanduhr-Regel `cal_core::wall_clock`
   (`wallOf`, `instantOf`: Lücke ohne Zeitpunkt mit den Versätzen
   davor und danach, Doppelstunde die frühere Lesart und die spätere
   genannt; das damalige `untilOn` ist seit `untilThrough` weg), Tür `shared/wallClock.ts`,
   Fixture `wallClock.json` (aus tzdatas Regeln von Hand, gegen Nodes
   ICU-Daten geprüft). Das WebAssembly-Modul trägt die Zonen (100a, 104a);
   der CI-Wächter lässt dort cal-zone zu und hält rrule und chrono-tz
   draußen. Gebaut, Schritt 3: Formularfelder mit Uhr
   (`shared/clockFields.ts`), auf der Uhr der Serie oder der des Geräts.
   Ein Feld, in das niemand tippt, hält seinen Zeitpunkt: den gespeicherten,
   auf die Sekunde, auch in der zweiten Doppelstunde, und ebenso nach einem
   Wechsel auf eine andere Uhr, so dass Hin- und Rückwechsel die
   Ausgangswerte ergeben. Eine getippte Uhrzeit in einer Lücke ist eine
   Antwort mit den Teilen der Meldung. Der Beginn nimmt das Ende um die
   verstrichene Zeit mit (102a), gemessen an den Minuten, die die Felder
   zeigen; eine übersprungene Uhrzeit zählt dabei mit dem Versatz vor der
   Umstellung, wie RFC 5545 sie liest, so dass die Dauer stimmt, sobald der
   Beginn berichtigt ist. Ein Ende in einer Lücke bleibt stehen, bis es
   jemand ändert. Dazu die Prüfung „gleiche
   Uhr wie das Gerät“ nach kanonischem Namen und die Uhr einer Serie, deren
   Zone dieses Gerät nicht verwenden kann: UTC, mit dem Namen der Zone.
   Noch unsichtbar: Die Editoren lesen das ab den Stufen 10 und 12.
   Gebaut, Schritt 4: Das Ende einer Regel bleibt beim Bearbeiten, wie es
   geschrieben war, solange sein Datum im Feld nicht geändert wird; vorher
   schrieb jede Änderung an der Wiederholung es als Ende seines UTC-Tages
   neu, und ein Schnitt reichte wieder über das Vorkommen hinaus, vor dem er
   endete. Nur ein ganzes Datum wird geschrieben. „Bis Datum“ beginnt am Tag
   des zehnten Termins (110b) und springt nicht mehr auf „nie“ zurück; auf
   dem Handy ist das Feld eine Datumsauswahl (113a). Aperios Schnitt
   schreibt nie mehr genau `…T235959Z` (106a).
   Gebaut, Schritt 5: die Regel, wie ein gespeichertes Ende liest
   (`cal_core::read_series_end`, Tür `seriesEnd` an der Wanduhr-Tür):
   „bis zu diesem Datum“, ein Zeitpunkt oder eine Wanduhrzeit auf der Uhr
   der Serie, mit der Grenze als Wanduhrzeit, dem letzten Zeitpunkt davor
   und dem letzten Tag, den sie erreicht (101b, 105a, 108b, 109a, 111a,
   115a). Die Schutzregel rechnet ohne Aufklappen; 27 Zeilen in
   `wallClock.json`, gegen Nodes ICU-Daten geprüft. Gebaut, Schritt 6:
   Ansichten, Erinnerungen, Schnitt, Verschieben und der Zwischenspeicher
   lesen ein Ende über diese Regel (101b live). Eine Berliner Serie um 00:30
   mit Ende „3. Mai“ reicht nicht mehr in den 4. Mai, eine New Yorker um
   20:00 behält ihren letzten Abend; ein Schnitt am letzten Abend endet
   davor; ein Datum ohne Uhrzeit und eine Uhrzeit ohne `Z` lesen Ansichten
   und Erinnerungen jetzt gleich (115a), und ein Ende vor dem Beginn lässt
   auch die Erinnerungen schweigen (112a). Wird eine Serie auf die Uhrzeit
   verschoben, an der die Schutzregel ihr Ende als Schnitt läse, wird es als
   Tagesende auf ihrer Uhr geschrieben. Die Ansichten kappen zusätzlich am
   Zeitpunkt des Endes, wie die Erinnerungen: Ein Schnitt an einem Termin,
   den die Frühjahrsumstellung hinter ihre Lücke schiebt, stand sonst in
   beiden Serien. Der Zwischenspeicher lädt einmal neu (Generation 10).
9. **Die Kern-Regel für den Zonenwechsel (15a)** — `feat(core): changing the clock a series repeats on`.
   `series_clock_change` mit Türen, erweitert `shared/seriesClock.ts` aus Stufe 2, Fixture
   `seriesClockChange.json`. Vorher prüfen, ob das Aufklappen mit rrule.js und die
   Passung im Kern für gezählte Wochentage und negative Monatstage übereinstimmen.
   Geprüft (2026-11-22): Für zehn Regeln mit gezählten Wochentagen, Tagen vom
   Monatsende und Monaten nennt der Kern über zwei Jahre Tag für Tag dieselben
   Tage wie rrule.js (`seriesClockChange.contract.test.ts`). Gebaut
   (2026-11-22): `cal_core::series_clock_change` mit Tür `seriesClockChange`
   (WebAssembly, UniFFI, beide Handy-Module, `shared/seriesClock.ts`), 32 Zeilen
   in `seriesClockChange.json`, von Hand aus den Zonenregeln, darunter die
   beiden Beispiele aus „Die Wochentag-Frage“ und eine je Prüfbefund. Die
   Antworten:
   - „wie sie jetzt fallen“: Der Beginn bleibt, die Regel wandert um so viele
     Tage, wie der Beginn auf der neuen Uhr wandert (`series_shift`, ein
     Schritt von der alten zur neuen Uhr);
   - „wie in der Regel“: Der Regeltext bleibt, der Beginn rückt auf seinen
     alten Tag zurück, wo die Tage der Regel nur zu diesem passen (oder die
     Regel ihre Tage aus dem Beginn nimmt);
   - in beiden wandert jede Ausnahme, die einen Termin streicht, mit ihm in
     Wanduhrzeit, so wie die Aufklapper durch eine Regel schreiten; eine, die
     nichts streicht, bleibt wörtlich. Ob sie streicht, entscheidet, wo der
     Termin steht: hinter einer Lücke, die seine Uhrzeit überspringt, zu
     einer Uhrzeit der Regel, an einem Tag, an dem sie wiederholt, in ihrem
     Intervall (Wochen ab `WKST`) und vor ihrem Ende; stündlich und schneller
     nach dem Raster der Regel. Stehen zwei Termine auf ihrem Zeitpunkt (der
     über die Frühjahrs-Lücke geschobene und der danach), wandern beide;
   - das Ende einer Regel mit einem Termin am Tag wird zum Ende seines
     letzten Tages auf der neuen Uhr, `…T235959Z`, wo die neue Uhr es so
     liest (101b, 105a), sonst der letzte Moment dieses Tages; bei einer
     stündlichen Regel oder mehreren Uhrzeiten am Tag wandert ein Schnitt mit
     dem Termin, vor dem er endet, und bleibt eine Sekunde davor;
   - ein Beginn oder eine Ausnahme in der Frühjahrs-Lücke der neuen Uhr lehnt
     die Antwort ab, ebenso jeder Grund, aus dem `series_shift` ablehnt
     (20a).
   Gefragt wird nur, wenn der Beginn den Tag wechselt und die Regel Tage
   nennt, oder eine Serie, deren Tage am Beginn hängen, sie nicht halten kann
   (24a). Noch liest das kein Editor (Stufen 10 und 12).
   Bekannte Grenzen nach drei Prüfrunden: Fällt bei einer stündlichen Regel
   in der Frühjahrs-Lücke der neuen Uhr der letzte behaltene Termin auf
   denselben Zeitpunkt wie der erste geschnittene (RFC 5545 schiebt den einen
   über die Lücke), endet die Serie vor beiden, und ihr letzter Termin geht
   verloren. Bei Regeln mit `BYSETPOS`, `BYYEARDAY` oder `BYWEEKNO`, deren
   Tage der Kern nicht nachrechnet, gilt jede Ausnahme zu einer Uhrzeit der
   Regel als streichend.
10. **Das Formular-Modell** — `feat(shared): the series clock form model`.
    Sichtbarkeit nach der Tabelle, Vorbelegung, Wechsel, Speicherfunktion,
    Rückfall auf UTC für Zonen, die das Gerät ablehnt, Kopieren und Duplizieren
    mit der Zonen-Entscheidung der Quelle.
    Gebaut (2026-11-22): `shared/seriesZoneForm.ts`, rein, noch von keinem
    Editor gelesen. `zoneFormView` sagt nach der Tabelle, ob die Auswahl, ein
    Hinweis oder nichts dasteht und auf welcher Uhr die Felder stehen (UTC
    mit Namen der Zone, wo das Gerät sie ablehnt). `defaultSeriesZone` ist die
    Vorbelegung (26a, 22a, 117a). `zoneToSave` und `savedRecurrence` sind die
    Speicherfunktion, die `editedRecurrence` ablöst: unberührt wörtlich,
    gewählt kanonisch, UTC ohne Zone, ganztägig hier eingeschaltet ohne Zone,
    eine gespeicherte ganztägige Serie mit Uhrzeiten die Vorbelegung.
    `chooseZone` ist der Wechsel: Ein neuer Termin behält die getippten
    Zeiten, Gespeichertes den Zeitpunkt, und für die Regel fragt es die
    Kern-Regel aus Stufe 9, gelesen auf der Zone, auf der die Serie
    wiederholt (auch wo das Gerät sie ablehnt und die Felder auf UTC zeigt);
    kann keine Antwort geschrieben werden, wird der Wechsel abgelehnt, und
    nichts ändert sich. `applyClockChange` gibt die Regel, die Ausnahmen und
    die Felder einer Antwort zurück, das Ende mit derselben Dauer; die
    Speicherfunktion nimmt die Ausnahmen, die das Formular hält. Felder, die
    wie getippt mitgenommen werden, fragen den Kern nicht. `fieldsOnView`
    (seit Stufe 2f-2 der Zeitzone eines Termins `onEdgeClocks`, je Rand)
    trägt die Felder bei „Wiederholung aus/an“ mit ihren Zeitpunkten und bei
    „Ganztägig an/aus“ mit ihren Werten (die Daten bleiben) auf die richtige
    Uhr; eine gespeicherte ganztägige Serie, die Uhrzeiten bekommt, bekommt
    die Gerätezone, welche Zone sie auch trug; die Ansicht nennt die
    Gerätezone, die der Kalender nicht speichern kann (22a),
    `withAllDay` merkt sich, ob ganztägig hier eingeschaltet wurde, und
    `unusableZoneRefusal` lehnt geänderte Zeiten oder Regeln bei einer Zone
    ab, die das Gerät nicht verwenden kann. Kopieren und Duplizieren
    behielten die Zonen-Entscheidung der Quelle schon (PR 8b, 262).
11. **Die Auswahldialoge** — `feat(editors): the series time zone picker dialogs`.
    Desktop und Handy. Vorher messen: NVDA im verschachtelten Dialog (gemessen
    2026-11-22, siehe „Gemessen“), VoiceOver und TalkBack mit einer langen
    Liste. Mit 118a zuerst die Regel-Gruppen im
    Kern (aus tzdata, mit Türen und Fixture), dann die Dialoge; die Liste ohne
    Suche hat dann 62 Einträge statt 313.
    Gebaut (Kern, 2026-11-22): `cal_core::zone_groups` mit Tür `zoneGroups`
    (WebAssembly, UniFFI, beide Handy-Module), die Gruppen-Suche in
    `zone_search`, `zoneOffsets` auf dem Desktop aus WebAssembly, die
    Rangliste, `shared/zoneList.ts` mit den Wortlauten (119b, 125a, 126a) und
    `writtenZone` für 117a. Zeilen in `timeZoneFilter.json`: groups,
    groupMains, groupOrder, groupSearch, head; geprüft mit einer eigenen
    Lesung der TZif-Daten aus jiff-tzdb.
    Gebaut (Dialoge, 2026-11-22, ohne Handy-Build nach Tonis Auftrag):
    `shared/zonePicker.ts` legt die Zeilen für beide Oberflächen aus
    (`zonePickerList`: Zeilen über der Liste, Gruppen, Städte, Markierungen
    nach 132a, und was eine Wahl tut: eine Zone, das Gerät in seiner
    Schreibweise, oder nichts, wenn sie schon gilt). Desktop
    `SeriesZonePicker` (seit Stufe 2f-2 der Zeitzone eines Termins
    `ZonePicker`, der Titel kommt vom Aufrufer; verschachtelter Dialog,
    Suchfeld als Combobox wie die
    Teilnehmer-Auswahl, 130a, 131a, die Zählzeile nach der Tipppause und nie
    über einer Wahl), Handy `ZonePickerDialog` (eigener Dialog im Bildschirm
    des Editors, Zeilen als Auswahl-Knöpfe, die Wahl erst nach dem Schließen).
    Noch an keinen Knopf gebunden: das kommt mit Stufe 12. Die Prüfung ergab:
    Auch für die Zeilen über der Liste entscheidet der Kern alles (128a). Er
    sagt, ob eine Zeile markiert ist (zuerst der Kalender, dann die
    gespeicherte Schreibweise; auch „Aktuell“, auch für eine Zone außerhalb
    der Liste wie EST5EDT). Er sagt, ob sie die geltende Zone nennt (die
    Zeile des Geräts, wo „Aktuell“ für sie wegfällt, auch markiert). Und er
    sagt, ob ihre Wahl nichts ändert, dazu welche Stadt der Liste die Zone
    behält (`kept`).
12. **Die Editoren** — `feat(editors): times typed on the series clock, and the weekday question`.
    Beschriftungen, Hinweis, Auswahl, Wochentag-Frage, „diesen und alle folgenden“
    lädt auf dem Desktop die ganze Serie beim Öffnen (21a), Hilfe und Fehlersuche.
    Vorher messen: ob WebView2 bei jedem Pfeil im Wiederholungs-Feld ein
    Änderungsereignis schickt (ja, in Edge gemessen), Fokusfolge von Auswahl
    zu Frage (gemessen, trägt), Ansage nach dem Schließen auf iOS.
    Gebaut (Teil 1, Zeiten auf der Uhr der Serie, 2026-11-22, ohne
    Handy-Build): Beide Editoren halten Beginn und Ende als Felder auf der Uhr,
    die `zoneFormView` nennt (`zoneEditingFor` für beide gleich). Dazu kommen
    die Beschriftungen mit Uhr, die Lesefelder nach der Endzeit
    (`shared/zoneFormText.ts`) und die Lücke am Feld. Das Wiederholungs-Feld
    rechnet still um und sagt es einmal (134a). Ein Kalenderwechsel folgt
    einer gemeinsamen Regel (`calendarMoveMode`); ein Import zählt dabei als
    in seinen Kalender verschoben (139a). Gespeichert wird über `zoneToSave` und
    `savedRecurrence`. Der Desktop lädt bei „diesen und alle folgenden“ die
    Serie beim Öffnen (21a, 135a). Ohne eigene Frage formuliert, Toni prüft
    gesammelt: „Keine Wiederholung. Die Zeiten stehen jetzt auf der Uhr
    dieses Geräts: …“ und „Zeitzone der Serie: {Stadt}. Die Zeiten stehen
    jetzt auf dieser Uhr: …“ (wie eine Wahl), der Satz zur Zone, die der
    Kalender nicht speichern kann („… Wähle eine andere Zeitzone oder einen
    anderen Kalender.“), der Speicher-Grund bei einer Zone, die das Gerät
    nicht verwenden kann, und der Hinweis „{Stadt}. Ändern lässt sie sich,
    wenn du die ganze Serie bearbeitest.“ mit der Beschriftung „Zeitzone der
    Serie“. Ungeprüft auf dem Handy: die Ansage nach dem Schließen der
    Wiederholungs-Auswahl, die Lücken-Meldung (Live-Region auf Android,
    Ansage auf iOS), die Reihenfolge der Lesefelder beim Wischen.
    Gebaut (Teil 2, Wahl und Wochentag-Frage, 2026-11-22, ohne Handy-Build):
    Beide Editoren haben den Knopf „Zeitzone der Serie: {Eintrag}“ nach der
    Wiederholung. Eine Wahl geht über `chooseZone`. Die Wochentag-Frage
    steht im Wortlaut von 138a (`shared/zoneQuestion.ts`). Auf dem Desktop
    ist sie ein Dialog mit „Zeitzone nicht ändern“ zuerst und im Fokus; auf
    dem Handy war sie ein Dialog im Editor, der Titel zuerst, und ist seit
    2026-11-30 ein Pop-up des Systems (138a). Ein Speichern
    der ganzen Serie rechnet auf der Serie nach der Antwort
    (`zoneAppliedSeries`). Nach einem Zonenwechsel gibt es kein
    Mitnahme-Angebot (137a). Die Frage nach verlorenen Vorkommen stand auf
    dem Handy im Editor und ist seit 2026-11-30 ebenfalls ein Pop-up des
    Systems (`askNative`). Technisch und ohne eigene Frage entschieden:
    - Wurde der Beginn einer gespeicherten Serie in dieser Sitzung geändert,
      oder hat eine gespeicherte ganztägige Serie hier Uhrzeiten bekommen,
      wartet die Wahl auf ein Speichern („Zeitzone der Serie nicht geändert:
      Speichere zuerst den geänderten Beginn, dann wähle die Zeitzone.“).
      Nennen Beginn oder Ende keinen Zeitpunkt, sagt sie „… Gib zuerst einen
      gültigen Beginn und ein gültiges Ende ein.“ (`zoneChoiceWait`). Erst
      die Zone, dann das Datum geht in einem Schritt. Die andere Reihenfolge
      verlöre sonst die mitwandernden Löschungen oder die mitwandernde Regel.
      Ein Import wartet nie; sein Speichern legt an.
    - Die Wischgeste zum Schließen von VoiceOver bricht jeden Dialog im
      Handy-Editor ab, wie Tippen daneben und Androids Zurück.
    - {Tage} sind die Worte der Zusammenfassung ohne Ende („jeden Montag“).
      Die Nachricht nennt den Beginn mit Datum („Dienstag, 16. Juni,
      00:30“). „vor“ heißt früher, wie im Beispiel Dienstag zu Montag. Wie
      weit die Termine rücken, ist der Tag des Beginns auf der alten Uhr
      weniger seinem Tag auf der neuen, wie der Kern sie nennt: Jeder Termin
      fällt heute um so viele Tage daneben, und wie die Regel sagt, kehrt er
      auf ihren Tag zurück, auch wo der Beginn selbst bleibt.
    - Eine nicht umsetzbare Antwort sagt: „{Tage}, wie die Regel sagt, geht
      nicht: {Grund}.“ beziehungsweise „Die Tage, wo die Termine jetzt
      liegen, gehen nicht: {Grund}.“
    - Ein verschobener Beginn wird angesagt mit „Die Serie beginnt jetzt am
      {Beginn} auf dieser Uhr.“ und „Wiederholt sich jeden Dienstag.“
    Ungeprüft auf dem Handy: der Name und der Hinweis des Knopfs, die Frage
    direkt nach der Auswahl, der Fokus zurück auf den Knopf, die Ansage
    400 ms danach, das Pop-up der Wochentag- und der Verlustfrage über dem
    Editor-Blatt auf iOS.
    Gebaut (Teil 3, Serienende auf der Uhr der Serie, 2026-11-23, ohne
    Handy-Build; 140a bis 142a): Ein Ende ist ein Tag auf der Uhr der Serie,
    und nur der Kern sagt, welcher Tag und wie man ihn schreibt.
    - Gelesen wird überall mit `read_series_end` (`endDay`): Ansichten,
      Erinnerungen, der Wiederholungs-Satz, `movedSeriesUntil`,
      `keepingLength`, `series_clock_change` und jetzt das Ende-Feld. Ein
      Adapter, dessen Kalender das Ende als Datum speichert, schreibt es mit
      `written_end_day`.
    - Geschrieben wird „bis Tag D“ mit `until_through` (`DT235959Z`, wo das
      ohne Schutzregel durch D liest, sonst der letzte Moment von D auf der
      Uhr der Serie; schiebt eine Umstellung, die das Ende von D überspringt,
      den letzten Termin von D darüber hinaus, der Moment, an dem er steht:
      Nuuk im Frühjahr ab 23:00) und „kurz vor einem Termin“ mit `cut_before`
      (106a). Bekannte Grenze: Eine Regel mit mehreren Uhrzeiten am Tag
      (`BYHOUR=10,23`, nur aus CalDAV oder einer Datei) verliert an diesem
      Tag in Nuuk ihren Termin ab 23:00, weil schon die frühere Uhrzeit bis D
      liest.
      `SeriesEnd.guarded` sagt, wo ein Ende nur durch 105a ein Zeitpunkt ist.
    - Das Manifest nennt `recurrence.ends_by_date`; wahr bei Exchange und
      Microsoft 365, sonst falsch.
    - Ein solches Ende wird vor dem Verschieben, Kopieren, Teilen, der
      Zonenwahl und dem Ziehen auf den Angaben seines eigenen Kalenders
      festgelegt (`carriedEnd`): dort bis zu seinem Datum, sonst als Schnitt
      `…T235958Z`. Ein Ziel-Kalender bekommt so nie einen Schnitt, der in
      Wahrheit ein Datum war. Die Zonenwahl (`series_clock_change`) zählt
      dabei auch die Ausnahmen bis zu diesem Datum: eine Löschung an seinem
      Tag wandert mit ihrem Termin. „Diesen und alle folgenden“ mit
      geänderter Regel in einen anderen Kalender legt das Ende ebenso fest.
    - Eine neue Serie behält den getippten Tag bis zum Speichern (141a), auch
      ein einzelner Termin, der hier zur Serie wird, und eine Serie aus einer
      Datei, wenn danach eine Zone gewählt wird: der Kern wird dann ohne das
      Ende gefragt, und der getippte Tag kommt in jede Antwort zurück
      (`chooseZone`).
    - Eine gespeicherte Serie liest und schreibt ihr Feld auf ihren Angaben
      und fällt bei einer Serie mit Uhrzeit auf einer Zone nie auf die
      UTC-Ziffern zurück.
    - Bei einem Termin aus einer Datei wird das Ende einmal beim Füllen des
      Editors als Tag gelesen, auf den Angaben der Datei (`importedRule`;
      eine Datei speichert kein Ende als Datum, ein Ende, das nur die
      Schutzregel als Schnitt liest, gilt also bis zum Tag davor). Danach ist
      es ein getippter Tag wie bei einer neuen Serie, und jedes Speichern
      schreibt ihn mit `settledEnd` auf dem Beginn und der Zone, die
      gespeichert werden: eine geänderte Uhrzeit behält den letzten Tag. Die
      Zone zählt weiter als gespeichert (136a).
    - Das Feld liest und schreibt das Ende immer auf der Zone, mit der die
      Regel gespeichert wird (gespeichert oder gewählt), denn darauf lesen es
      die Ansichten, die Anbieter, `carriedEnd` und das Speichern; ein
      `…T235959Z` heißt auf einer anderen Uhr einen anderen Tag. Die
      Beschriftung nennt diese Zone, wo sie nicht die des Geräts ist, auch
      wenn Beginn und Ende auf einer anderen Uhr stehen (ein Wechsel lässt den
      Beginn bis zum Speichern auf einer, H8; „Nur dieser Termin“ zeigt seit
      2g-3e-2 kein Feld mehr, H14) oder auf UTC (eine Zone, die dieses Gerät
      nicht kennt): „Ende-Datum (New York)“ neben „Startzeit“.
    - Kann der Kern nicht antworten (eine ältere Bibliothek), bleibt ein
      unberührtes Ende wie es ist, und ein neues Datum wird mit Grund
      abgelehnt (D6), auch die Wahl „Bis Datum“; der Desktop sagt den Grund
      einmal an, wie das Handy.
    - READ_RULE 7 schreibt auch die Serien östlich von UTC neu, deren Uhrzeit
      Mitternacht UTC ist (Berlin 01:00 im Winter, 02:00 im Sommer).
    - Das Feld heißt mit Uhr „Ende-Datum (New York)“, englisch „Repeat until
      (New York)“ (im Textstapel, siehe oben).
    - Microsoft 365 geht ungemessen hinein (TODO.md).
    Ungeprüft auf dem Handy: die Beschriftung mit Uhr am Datumsknopf und die
    Ansage einer Ablehnung.
13. **Kopien nehmen die Zone mit (23b)** — `feat(groups): carry a series' time zone to its copies`.
    Die Gruppen-Mitnahme im Kern trägt die Zone und ersetzt für einen
    Zonenwechsel die heutige Mitnahme von Beginn und Ende; das Angebot nach dem
    Speichern nennt die Zone; Kopien, die ablehnen, werden mit Grund genannt. Die
    offenen Punkte aus dem Abschnitt 23b werden hier entschieden.
    Entschieden 2026-11-23: 143a bis 146a. Gebaut, Teil 1 (2026-11-27, ohne
    Verhaltensänderung): `series_clock_change` verschiebt eine Serie über
    einen Verschieber (`ClockMove::moved_by`) um eine Wanduhr-Verschiebung auf
    die neue Uhr: Beginn, Regel, streichende Ausnahmen und Ende gemeinsam.
    Jede geschriebene Antwort sagt, wie weit ihre Termine rücken
    (`movedMinutes`). Die neue Tür `movedSlots` verschiebt die Plätze einzeln
    geänderter Termine (RECURRENCE-ID) um dieselbe Verschiebung, mit derselben
    Zuordnung wie die Ausnahmen (94a). Ganze Minuten: Eine Zone, deren Versatz
    Sekunden hatte (vor 1972, etwa Monrovia), verliert sie dort.
    Gebaut, Teil 2 (2026-11-28, 95a): `fix(caldav): move changed occurrences
    with a series' zone`. Ein `Event` trägt beim Schreiben
    `occurrence_shift_minutes`, ein flüchtiges Signal wie
    `accepts_exception_loss`: Alle Termine der Serie rücken um so viele
    Wanduhr-Minuten. Beide Editoren halten die Zonen-Antworten einer Sitzung als
    eine (`nextZoneAnswer`, die Verschiebungen addiert) und schicken sie beim
    Speichern der ganzen Serie mit, wenn die Serie vorher und nachher Uhrzeiten
    hat, im selben Kalender bleibt und eine Regel hat; nur an diesen einen
    Schreibvorgang, nie an die Kopien. Der CalDAV-Adapter fragt `moved_slots`
    mit Regel, Beginn und Zone der Serie, wie der Server sie hat, und schreibt
    die RECURRENCE-ID jedes geänderten Termins, dessen Platz wandert, in der
    Form des neuen DTSTART neu; DTSTART und DTEND des geänderten Termins und
    alle anderen Bytes bleiben, ebenso jede VTIMEZONE, die er noch nennt. Ein
    Platz, der kein Vorkommen nennt oder nicht wandert, behält seine Zeile.
    Fällt der neue Platz in die doppelte Stunde der Herbst-Umstellung, steht
    die RECURRENCE-ID in UTC (RFC 5545 erlaubt das neben einem DTSTART mit
    TZID); abgelehnt wird nur, was gar nicht zu benennen ist, und ein
    geänderter Termin, der auf den Platz eines anderen fiele. Dann geht nichts
    an den Server (`override-slot`). Andere Adapter übergehen das Feld.
    „Zone, dann Datum“: Der Anker schickt den Zonen-Teil der Verschiebung mit,
    und die Editoren lesen die Zeilen der Serie vor `planSeriesSplit` an den
    Plätzen der neuen Uhr (`zoneSlotMoves`, `rowsWithMovedSlots`), damit ein
    geänderter Termin nicht als Löschung gilt. Der Datums-Teil bleibt offen
    wie bei 198 (TODO.md).
    Gebaut, Teil 3 (2026-11-28, Kern, noch an keinen Dialog gebunden):
    `feat(core): carry a series' zone change to a copy`. Die Kern-Regel
    `zone_carry` (`cal_core::group_zone_carry`, Tür `zoneCarry` auf Desktop
    und Handy) beantwortet für eine Kopie, was die Mitnahme schreibt:
    - Sie paart die Kopie über Zeitpunkte mit der Serie: Das Vorkommen x der
      Kopie, das dem ersten Vorkommen y der Serie (altes Muster) am nächsten
      liegt und weniger als 12 Stunden entfernt ist, beide Muster über Beginn
      und Ende hinaus verlängert. Die Kopie rückt dann um eine Wanduhr-
      Verschiebung S_C: x auf der alten Uhr der Serie gelesen, plus die
      eigene Verschiebung der Serie (die `movedMinutes` der Zonen-Antworten
      und eine Datums- oder Uhrzeit-Änderung danach, auf der neuen Uhr),
      minus x auf der Uhr der Kopie. So landet eine echte Kopie genau auf der
      Serie, eine aus dem anderen Halbjahr auf ihrer Uhrzeit mit derselben
      Tagesrückung (144a), eine zu anderer Uhrzeit behält ihren Abstand
      (145a). Liegt ein Vorkommen der Kopie innerhalb von 12 Stunden an der
      Stelle, an der das erste neue Vorkommen der Serie nach den
      Zonen-Antworten stand (vor einer Datums- oder Uhrzeit-Änderung danach),
      steht die Kopie schon, wo die Serie jetzt steht: Sie behält ihre
      Zeitpunkte und bekommt nur diese spätere Änderung mit. Passen beide
      Paarungen, entscheidet zuerst eine Woche beider Muster, nach Wandtagen
      auf jeder Uhr und mit zwei Stunden Spielraum für eine Zeitumstellung:
      die Paarung, bei der weniger Vorkommen nur auf einer Seite stehen. Eine
      Regel mit Nachbartagen (Montag bis Freitag) steht nahe an beiden
      Mustern; erst ihre Woche trennt eine Kopie der alten Serie von einer
      schon reparierten (Prüfrunde 1). Kann die Woche es nicht sagen (eine
      Regel an jedem Tag, ein Tag pro Woche), entscheidet die Uhr der Kopie:
      Auf der alten Uhr der Serie folgt sie der alten Serie, auf der neuen
      steht sie schon wie die Serie (Prüfrunde 2). Dann die nähere Paarung,
      dann die, die die Kopie weniger verschiebt. Passt keine, „liegt nicht
      an den Tagen der Serie“; ebenso eine Kopie, deren Tage der Leser nicht
      verfolgen kann (eine Position in der Auswahl wie „letzter Werktag im
      Monat“, ein Tag des Jahres, eine Wochennummer) neben einer Serie, deren
      Tage er verfolgen kann. Eine Serie mit solchen Tagen, und eine Regel mit
      mehreren Uhrzeiten am Tag, paaren am eigenen Beginn der Kopie, ohne
      Tagesprüfung. Zuletzt muss die Verschiebung aufgehen: Das gepaarte
      Vorkommen der Serie landet auf der gespeicherten Serie, das der Kopie
      auf ihrer neuen Regel. Wo eine Antwort die Wochen einer Regel neu
      verankert (jede zweite Woche, ab einem Beginn, der auf einer Uhr kein
      Vorkommen ist), geht sie nicht auf, und die Kopie wird mit Grund
      genannt, statt eine Woche daneben geschrieben zu werden. Eine Kopie, die
      genau die Serie vor dem Speichern ist, bekommt die Antwort der Serie.
      Die 12 Stunden sind Claudes technische Entscheidung; Toni prüft sie mit
      dem Textstapel (TODO.md).
    - Die Kopie behält ihre Uhr, wo sie die neue Uhr der Serie ist: beide
      UTC, dieselbe kanonische Zone oder dieselben Regeln ab heute (120a,
      wie die Gruppen der Liste); Wien bleibt Wien neben Berlin. Dort ist sie
      unverändert, wenn S_C null ist und ihre Länge stimmt; ändert das
      Speichern nur die Länge, bekommt sie ihre eigene Regel und ihren
      Beginn mit dem neuen Ende. Sonst bekommt sie die Zone der Serie (UTC
      als keine Zone). Ihre Verschiebung setzt sich zusammen wie die der
      Serie: Für den Zonen-Teil (ohne eine Änderung nach der Zonenwahl)
      bekommt sie ihre eigene Antwort „wie die Regel sagt“ oder „wo die
      Termine jetzt liegen“, wo er eine davon ist, sonst rückt sie als Ganzes;
      danach zieht die spätere Änderung sie auf der neuen Uhr, wie der Editor
      die Serie zog. Als eine einzige Verschiebung verglichen, konnte ein Tag
      Ziehen ihrer Antwort „wie die Regel sagt“ gleichen und ihren Beginn
      stehen lassen (Prüfrunde 3).
    - Abgelehnt mit Grund (146a), Zeilen-Gründe vor Kalender-Gründen: keine
      Serie, ganztägig, liegt nicht an den Tagen der Serie, der Kalender kann
      die Zone nicht speichern, die Regel kann nicht rücken (mit dem Grund
      der Regel, etwa eine übersprungene Uhrzeit).
    - Wie weit die Termine dabei rücken (`zoneDays`), wird an ihrem ersten
      Vorkommen gemessen, vorher und nachher auf der neuen Uhr gelesen, ohne
      eine Datums-Änderung nach der Zonenwahl: 0 für „wo die Termine jetzt
      liegen“ und jede Kopie, die ihre Zeitpunkte behält, −1 („vor“) für die
      Reparatur „wie die Regel sagt“, −1 für eine Juni-Kopie um 00:30 Berlin,
      die auf 23:30 kommt (144a). Gemessen am ersten Vorkommen der Kopie,
      nicht am gepaarten x: x kann vor ihrem Beginn liegen, im anderen
      Halbjahr.
    Die Gruppen-Mitnahme kennt das Feld Zeitzone, nur zwischen zwei Serien
    mit Uhrzeit und kanonisch verglichen, zuerst in der Liste der Änderungen
    und nie auf eine Kopie kopiert; eine reine Zonenänderung ist ein Angebot
    wert, solange es eine andere Kopie gibt, auch nur lesbare, damit sie
    genannt werden. `zoneOffer` fasst das Angebot für beide Oberflächen
    zusammen: Ziele, abgelehnte Serien, Kopien ohne Serie (nur mit
    geänderten Textfeldern ein Ziel, nie mit Beginn oder Ende der Serie),
    Tagesrückungen, „nichts mitzunehmen“ und „still“. Fixture `groupZoneCarry.json`, Kern, Handy-Tür und WebAssembly
    lesen sie.
    Gebaut, Teil 4 (2026-11-28): `feat(groups): carry a series' time zone to
    its copies`. Beide Editoren reichen nach dem Speichern der ganzen Serie
    den Zonenwechsel (`zoneMoveOf`: Serie vorher und nachher, wo die
    Zonen-Antworten den Beginn ließen, ihre Verschiebung, eine neue Länge)
    an die bestehende Mitnahme-Frage; 137a fällt bis auf seinen Rand (keine
    Antwort, „dieser und alle folgenden“; dieser seit Schritt 3.9d-2 des
    Bogens „Zeitzone jedes Termins“ nicht mehr). Vor der Frage liest der Editor
    jede beschreibbare Kopie und fragt den Kern (`zoneVerdictFor`); stehen
    alle schon wie die Serie und ändert sich sonst nichts, kommt keine Frage.
    Die Frage nennt die Zone zuerst, sagt in ihrer Beschreibung die
    Tagesrückung und wie viele Kopien die Zone nicht bekommen, und nennt
    jede davon mit Grund; kann keine Kopie etwas bekommen, bleibt nur
    „Schließen“. Die Mitnahme fragt jede Kopie beim Schreiben noch einmal
    und schreibt sie einmal: Regel, Beginn, Ende, Löschungen und Zone wie
    der Kern sie schrieb, mit `occurrence_shift_minutes` für ihre einzeln
    geänderten Termine (95a), und Titel, Ort, Beschreibung. Eine Serie ohne
    die Zone bekommt nur diese Textfelder und eine Zeile im Bericht, die
    nicht erneut versucht wird (146a). Eine Kopie, die dort keine Serie ist,
    bekommt ebenfalls nur die Textfelder, ohne Zeile. Die
    Exchange-Verlustfrage bleibt die der bestehenden Mitnahme.
14. **Optional: lesbare Sync-Konflikte bei reiner Zonenänderung** — `feat(sync): say what changed when only a series' zone differs`.
    Gebaut (2026-11-28): Die Sync-Engine vergleicht die Zone einer Serie nach
    ihrer Uhr (`canonicalize_recurrence`, auch beim nachträglichen Aufräumen
    alter Konflikte, `conflict_still_genuine`): Jeder Name von UTC und keine
    Zone sind eine Uhr, ein Alias ist seine Zone (120a); ein Name, den tzdata
    nicht kennt, bleibt, wie er geschrieben ist, damit zwei verschiedene
    unbekannte Namen weiter ein Konflikt sind. Unterscheidet sich ein Konflikt
    auf der Wiederholung eines Termins nur in der Zone (`seriesZoneConflict`
    in `shared/syncConflictZone.ts`: alles andere gleich, mit sortierten
    Schlüsseln und ohne leere Teile gelesen), zeigen Desktop und Handy das Feld
    „Zeitzone der Serie“ mit der Stadt jeder Seite, und der kopierte Text am
    Desktop nennt es ebenso. Jeder andere Konflikt zeigt seine Werte auf
    beiden Oberflächen durch dieselbe Lesart (`decodeConflictValue`): Text
    als Text, Zahlen und wahr/falsch wie geschrieben, nichts als Strich,
    Objekte und Listen als JSON, wie der Desktop es schon tat. Das Handy las
    ein Objekt auf beiden Seiten als „[object Object]“ und eine Liste durch
    Kommas getrennt (Prüfrunde 1).
    Die Aufräumrunde 2026-12 (Paket H) hat den Zweig für die Wiederholung
    entfernt: Seit 0.3.0 schreibt kein Build die Zone mehr in die Regel, und
    ein Konflikt, den ein älterer Build so gespeichert hat, zeigt seine Werte
    roh wie jeder andere. Seit dem 2026-12-29 macht der Host daraus Worte
    (`host_core::pending_words::conflicts`): Eine Zone steht dort mit ihrer
    Stadt, die beiden Module in `shared/` gibt es nicht mehr.

## Risiken

- **Die Paarung einer Kopie innerhalb von 12 Stunden (Stufe 13).** Eine
  Kopie, deren Termine 12 Stunden oder weiter von denen der Serie liegen,
  vor und nach dem Wechsel, gilt als „nicht an den Tagen der Serie“ und
  bekommt die Zone nicht. Claudes technische Entscheidung; Toni prüft sie
  mit dem Textstapel. Ebenso misst die Tagesrückung im Angebot das erste
  Vorkommen einer Kopie: Läuft eine Kopie nahe Mitternacht durch beide
  Halbjahre, können ihre Termine im anderen Halbjahr um einen anderen Tag
  rücken, als die Frage sagt.
  Ein Sweep über rund 400 000 Kopien (sechs Zonen, beide Antworten, drei
  spätere Änderungen) fand nach Prüfrunde 3 von Teil 3 nur noch 23 Kopien,
  die nicht im Abstand zur gespeicherten Serie liegen: eine Regel an jedem
  Tag, „wie die Regel sagt“ mit einer Stunde danach, nahe einer
  Zeitumstellung, und eine Kopie auf einer anderen Uhr, Stunden neben der
  Serie.
- **Zwei Zonen-Datenbanken.** Der Versatz kommt aus Aperios tzdata (jiff-tzdb,
  2026f), Anzeige und Aufklappen aus Intl des Geräts, und die Geräte-Uhr
  (`chrono::Local`: der Rückfall der Erinnerungen, das schwebende UNTIL in
  rrule, die Ganztags-Mitternächte der Adapter) aus der Datenbank des
  Betriebssystems. Für Zonen, deren Regeln sich zwischen den Datenständen
  unterscheiden, können Versatz im Eintrag, Uhrzeit in den Feldern und
  Erinnerung auseinanderliegen.
  - V8 meldet alte Namen wie `Asia/Calcutta`.
  - Seit 2026f ist Aperios tzdata neuer als die vieler Geräte: Casablanca und
    El Aaiun ab 20.09.2026, Vancouver, Edmonton, Inuvik und Winnipeg ab
    01.11.2026, Havanna vom 01.11.2026 bis 14.03.2027 und Chisinau lesen dort anders, bis
    das Gerät nachzieht.
  - Eine Zone, die neuer ist als Aperios tzdata, wiederholt sich nach UTC, bis
    jiff-tzdb aktualisiert ist; der wöchentliche Lauf meldet eine neue
    IANA-Version.
- **Zeitzonendaten hinter der Wirklichkeit (32a).** Gelöst am 2026-11-21 mit
  jiff-tzdb (tzdata 2026f), siehe die Entscheidung unter 32a. Ein
  jiff-tzdb-Update ist eine bewusste Änderung (`=1.0.0`) und lässt
  `tz-list --check` und `windows-zones --check` rot werden, bis beide neu
  erzeugt sind.
- **Erinnerungen folgen der Kern-Regel (26a).** Für zwei gespeicherte
  Schreibweisen ändern sie sich:
  - „europe/berlin“ erinnert jetzt nach Berlin statt nach UTC.
  - „ Europe/Berlin “ mit Leerzeichen erinnert nach UTC statt nach Berlin.

  Beides zeigen die Ansichten schon so.
- **Adapter lesen Zonennamen über den Kern (gelöst 2026-11-30).** CalDAV, die
  iCal-Abbildung und Microsoft 365 fragen `cal_core::zone_of` (jede
  Schreibweise, Verweise aufgelöst), nie jiffs eigene Suche (sie kennte
  `Factory` und `Etc/Unknown`). Eine Serie mit „europe/berlin“ wird dort als
  Berlin gelesen und geschrieben. In iCal behalten `TZID` und `VTIMEZONE` die
  gespeicherte Schreibweise (`writable_zone` bleibt die EINE Regel für
  `zoned_datetime` und `vtimezone_for`); Microsoft 365 bekommt den Namen, wie
  tzdata ihn schreibt (`cal_core::tzdata_spelling`, „Europe/Berlin“; ein
  Verweis bleibt ein Verweis), weil ungemessen ist, ob es Namen in jeder
  Schreibweise annimmt. Eine `RECURRENCE-ID` nimmt eine
  Windows-Kennung wie der Leser über die CLDR-Tabelle. Microsoft 365 liest eine
  Wanduhrzeit in einer Umstellung nach RFC 5545 (die erste einer doppelten
  Stunde, eine übersprungene mit dem Versatz davor), statt den Termin aus dem
  Abruf fallen zu lassen. Exchange liest tzdatas eigenen Namen an den Grenzen
  eines Termins in exakter Schreibweise (236, `tzdata_own_zone`), im
  Serienleser in jeder Schreibweise (`read_tzdata_name`, Lese-Regel 5), und
  trimmt die Kennung jetzt überall gleich, auch im Serienleser
  (`read_series_zone`, Lese-Regel 8; seit der Aufräumrunde im Dezember 2026
  nur noch im Test, gelesen wird über `read_edges`).
- **Versatz-Ansagen.** Toni hat die Form „UTC−04:00“ mit echtem Minuszeichen
  gewählt (Vorlese-Vergleich mit NVDA und VoiceOver, 15. September 2026). Mit
  NVDA ist die Liste der Gruppen gemessen (2026-11-22, „Gemessen“); mit
  VoiceOver und TalkBack noch nicht. Die Form steckt in einem Übersetzungsschlüssel und lässt
  sich ohne Rust ändern.
- **Ausnahmen gegen die Regel im Formular.** Ob eine Ausnahme einen Termin
  streicht, prüft Aperio gegen Regel, Uhr und Ausnahmen, wie sie gerade im
  Formular stehen. Wurde die Regel in derselben Sitzung vorher geändert, kann eine
  Ausnahme, die zur gespeicherten Regel gehörte, als wirkungslos gelten, wörtlich
  stehen bleiben und nach dem Zonenwechsel ihren Termin verfehlen.
- **Exchange-Wechsel auf UTC.** Behält Exchange die alte Zone, wenn keine
  geschickt wird, und lässt sie sich nicht entfernen, muss dieser Wechsel
  abgelehnt werden.
- **Städtenamen aus Exchange.** Eine Wiener Serie kommt nach dem Aktualisieren
  als Berlin zurück (dieselbe Uhr). Gezählt in Stufe 4: Von den 308
  speicherbaren gelisteten Zonen kommen 177 als eine andere Zone auf derselben
  Uhr zurück. 11 davon kommen als fester Versatz `Etc/GMT±N`, der nicht in der
  Liste steht.
- **CLDR hinter tzdata.** CLDR ordnet manche Zonen einer Windows-Zone mit
  anderer Uhr zu, und der Uhr-Wächter nimmt sie aus der Tabelle. Ein neuer
  tzdata-Stand kann so auch verbreitete Zonen aus Exchange nehmen, bis CLDR und
  Windows folgen. Vancouver etwa hätte unter tzdata 2026b ab dem 1. November
  2026 eine andere Uhr als Pacific Standard Time. `cargo xtask windows-zones
  --check` nennt jede solche Zone mit „no longer written to Exchange“.
- **Feldreihenfolge im Update.** Beginn und Ende vor einer neuen Zone
  verschoben die Zeitpunkte (Runde 1, B2). Seit dem Zonen-PR schreibt ein
  Ändern die Zone zuerst (240), außer wenn eine ganztägige Serie Uhrzeiten
  bekommt (244). Beginn und Ende zu neuen Zeitpunkten verwerfen die
  Ausnahmen einer Serie (Live-Test Zone, 243), ein neues Muster ebenso
  (Runde 6); Aperio fragt
  vorher und löscht gelöschte danach wieder (246-253). Dieselbe Windows-Zone
  allein lässt sie stehen (N3). Eine andere Endzone allein, ohne Beginn und
  Ende, verschiebt das Ende und mit ihm die Dauer, und die Ausnahmen fallen
  (Live-Runde F7, B4); eine andere Startzone allein ist nur an einem
  Einzeltermin gemessen (B1b: Sie verschiebt den Beginn). Deshalb folgen
  Beginn und Ende jedem Paar, das eine Uhr wechselt, zu ihren bisherigen
  Zeitpunkten; wechselt nur die Uhr des Endes, behält Exchange so die
  Ausnahmen (F7, B8, C1 bis C4).
- **EWS in Exchange Online endet** ab Oktober 2026, ganz im April 2027. Eigene
  Exchange-Server sind nicht betroffen.
- **Die Exchange-Tabelle hängt am Monorepo.** Verlässt der EWS-Adapter das
  Repository, müssen `cldr/`, die erzeugte Tabelle und
  `cargo xtask windows-zones` mitgehen. Sonst fällt die Prüfung still weg.
- **Beim Anbieter geänderte Einzeltermine** behalten nach einem Zonenwechsel
  ihren alten Zeitpunkt und können doppelt erscheinen oder Lücken lassen. Nur die
  Hilfe warnt (16b).
- **Lücken werden abgelehnt.** Serien auf der Gerätezone, die eine
  Frühjahrs-Uhrzeit bisher still gerundet haben, lassen sich so nicht mehr
  speichern.
- **Altes UNTIL nahe Mitternacht UTC.** Zonen-Serien östlich von UTC mit einem
  UNTIL als `{Datum}T235959Z` zeigen ihr Ende einen Tag später. Roh bleibt es,
  solange es unberührt ist; wer das angezeigte Datum neu tippt, verlängert die
  Serie um einen Tag. Westlich von UTC fehlt dagegen der letzte Termin, für eine
  Uhrzeit ab 24 Uhr weniger dem Abstand der Zone zu UTC (New York ab 19:00, im
  Sommer ab 20:00; Los Angeles ab 16:00, im Sommer ab 17:00). Nach einem Schnitt
  bei Exchange liest Aperio das Enddatum so zurück und irrt in zwei Fenstern um
  einen Tag (255). **Behoben mit Stufe 8, Schritt 6 (101b):** Ansichten,
  Erinnerungen, Schnitt, Verschieben und der Zwischenspeicher lesen
  `…T235959Z` auf der Uhr der Serie als „bis zu diesem Datum“. Seit Stufe 12,
  Teil 3 (140a bis 142a) bleibt übrig: Alte Enden `…T235959Z` am blinden Fleck
  lesen bei CalDAV und Google als Schnitt, wie 105a sagt, auch verschoben oder
  kopiert, jetzt als `…T235958Z`. Exchange-Zeilen, die vor READ_RULE 7
  zwischengespeichert wurden, zeigen bis zum ersten Abgleich den Tag davor;
  jedes Schreiben behält den echten Tag. Microsoft 365 ist ungemessen.
- **Lange Listen auf dem Handy.** Virtualisierte Listen können Zeilen vor dem
  Wischen verbergen; der Handy-Dialog zeichnet deshalb alle Zeilen (ohne Suche
  65, mit einer Stadtsuche bis zu 313), was auf alten Android-Geräten langsam
  sein kann.
- **Große Editor-Stufe ohne Handy-Tests.** Stufe 12 berührt zwei große Editoren.
  Die Parität ruht darauf, dass die Logik in shared liegt und dort getestet ist.
- **Microsoft 365.** Eine dort mit Zone angelegte Serie lässt sich danach in
  Aperio weder zeigen noch korrigieren. Ihre Vorkommen tragen auch keine
  Zone, bis der Adapter Serienköpfe liest (DESIGN-event-time-zone.md, F1, seit
  3c-2).
- **Kosten im Aufklappen.** Die Tür läuft in jedem Aufklappen, einmal pro Serie.
  Gemessen in Node:
  - etwa 0,4 µs pro Aufruf;
  - ein Monatsraster mit 55 Serien braucht dafür etwa 0,1 % seiner Zeit.

  Die Kosten auf dem Handy sind ungemessen.
- **Erzeugte Tabellen.** Die Generatoren hängen an jiff-tzdb und den
  eingecheckten tzdata- und CLDR-Dateien (je mit sha256 in `SOURCE`); ein
  Update lässt `--check` laut scheitern.

## Gemessen

**Desktop, 2026-11-22.** Toni mit NVDA (deutsche Stimme) in Microsoft Edge, auf
einer Messseite, die die geplanten Dialoge mit dem Gerüst der App nachbaut
(Dialog mit Anwendungsbereich innen, Suchfeld als Combobox mit
`aria-activedescendant` wie die Teilnehmer-Auswahl) und die echten Einträge aus
dem Kern zeigt. Edge hat dieselbe Engine wie WebView2, ist aber nicht das
Fenster von Aperio.

- **Die Auswahl öffnet** mit Dialogtitel, Suchfeld und Zählzeile („62
  Gruppen“ als Beschreibung des Suchfelds).
- **Die Einträge** werden beim Pfeilen vollständig gelesen, mit Position („3
  von 65“). Länge und Reihenfolge, Uhr zuerst (119b), passen.
- **Die Zählzeile** kommt nach der Tipppause („8 Gruppen“, „Eine Zeitzone“).
  Sie muss abgebrochen werden, sobald gewählt oder geschlossen wird; sonst
  überschreibt die verzögerte Ansage die der Wahl (auf der Messseite gefunden).
- **Escape** schließt nur die Auswahl, der Fokus steht auf dem Knopf, und NVDA
  liest ihn mit der Zone.
- **Die Wochentag-Frage** öffnet direkt nach dem Schließen der Auswahl, ohne
  Wartezeit, und NVDA liest Titel, Nachricht und den ersten Knopf „UTC
  behalten“. Nach einer Antwort kommt die Ansage, und der Fokus steht wieder
  auf dem Knopf.
- **„Startzeit (Tokyo)“** und die anderen Felder mit Uhr lesen sich gut.
- **Der Hinweis „Auf diesem Gerät …“** als fokussierbarer Bereich
  (`role="note"`) wird nur als „Anmerkung“ gelesen, ohne Text. Er wird
  deshalb ein Lesefeld (`ReadOnlyText`, das Textfeld mit `aria-readonly`, von
  Toni am 2026-11-06 geprüft).
- **Das Wiederholungs-Feld** schickt bei jedem Pfeil im geschlossenen Feld
  sofort ein Änderungsereignis. Stufe 12 darf deshalb beim Pfeilen durch
  „Keine / Täglich / …“ nicht jedes Mal die Felder auf eine andere Uhr
  umrechnen oder etwas ansagen; wie, entscheidet Toni mit Stufe 12.

**Exchange, 2026-11-23 (107b, Stufe 12, Teil 3).** Toni startete
`ews-zones.exe ende` gegen seinen Exchange-Server, über Aperios eigenen
Exchange-Adapter. 21 von 21 Prüfungen passten, alle 19 Testserien wurden
wieder entfernt:
- Eine Serie um 19:00 New York mit Ende 10.11. behält ihren letzten Termin
  (Lesen und Schreiben, auch nach einer reinen Titeländerung, die keine
  Wiederholung mitschickt). Die Gegenproben 18:00 New York, 10:00 und 01:00
  Berlin passen ebenso.
- Ein getipptes Ende, ein Schnitt mit Rest (jeder Tag genau einmal), ein Rest
  mit gelöschtem letzten Tag, eine Kopie, das Ziehen um einen Tag und auf
  eine andere Uhrzeit, ein altes `…T235959Z`, ganztägig und Sommerzeit
  schreiben das erwartete Enddatum.
Der Handteil in Aperio (das Ende-Feld mit NVDA, Speichern im Editor) kommt
mit der gesammelten Prüfung.

**Desktop von Hand, 2026-11-28 (Teil B von 107b, Stufen 11 bis 13).** Toni mit
NVDA im Windows-Build der CI von #211, gegen seinen Exchange-Server. Alles
wie erwartet:
- Teil B: Eine Serie um 19:00 New York mit Ende 10.11. zeigt ihren letzten
  Termin am 11.11. um 01:00 Berlin; das Ende-Feld liest „Ende-Datum (New
  York)“, 10.11.2026. Eine reine Titeländerung, ein getipptes Ende 12.11.,
  das Teilen ab dem 7.11. (Kopf bis 6.11., Rest bis 12.11., kein Tag doppelt)
  und das Verschieben der Uhrzeit auf 18:00 und auf 19:00 schreiben das
  erwartete Enddatum. Ein neuer Termin hält sein getipptes Ende, wenn danach
  New York gewählt wird.
- Die Wochentag-Frage (138a) kommt mit Titel, Nachricht, Fokus auf „Zeitzone
  nicht ändern“ und den drei Knöpfen wie entworfen; eine Regel, die nur den
  Tag des Beginns nennt, fragt nicht (24a).
- Die Mitnahme (143a): Die Frage nennt „Zeitzone: Berlin“ zuerst, ohne Satz
  über rückende Tage, wo die Termine ihre Zeitpunkte behalten, und mit „Bei
  einer Kopie rücken die Termine dabei einen Tag vor“ nach „wie die Regel
  sagt“; danach „Eine Kopie aktualisiert.“, und die Kopie steht auf der
  neuen Zone.

**iCloud, 2026-11-28 (95a und das Serienende, Stufe 13, Teil 2).** Das
Programm `icloud-zones` lief über Aperios eigenen CalDAV-Adapter gegen Tonis
iCloud (gestartet von Claude, mit Tonis Erlaubnis für diese Nacht). 55 von 55
Prüfungen passten, alle 16 Testserien wurden danach wieder entfernt:
- Ein Zonenwechsel (nach Tokio, nach New York mit beiden Antworten der
  Wochentag-Frage) schreibt die RECURRENCE-ID jedes geänderten Termins auf
  den neuen Platz seines Vorkommens; DTSTART, DTEND, Erinnerung und eigene
  Eigenschaften bleiben Zeichen für Zeichen, Löschungen wandern mit, kein
  Tag ist doppelt. Das gilt für Termine, die das iPhone geändert hat
  (RECURRENCE-ID mit TZID), und für einen, den Aperio geändert hat.
- Fällt der neue Platz in die doppelte Stunde der Herbst-Umstellung, steht
  die RECURRENCE-ID in UTC neben einem DTSTART mit TZID; iCloud behält diese
  Form, und der Tag ist nicht doppelt.
- Beide Ablehnungen (zwei geänderte Termine auf einem Platz, eine
  Verschiebung, die keine Uhr fassen kann) lassen die Ressource unverändert
  (gleicher ETag, gleicher Inhalt). Eine reine Titeländerung danach lässt die
  RECURRENCE-IDs Zeichen für Zeichen stehen.
- Das Serienende: 19:00 New York bis 10.11. behält seinen letzten Termin, ein
  altes `…T235959Z` endet bei Aperio und iCloud am selben Tag, ein Schnitt
  nennt jeden Tag genau einmal, ganztägig, Sommerzeit und 01:00 Berlin
  passen, ebenso ein Zonenwechsel mit Ende.
- iCloud klappt Serien mit `<C:expand>` nicht selbst auf, und es sortiert die
  Teile einer Regel um (`UNTIL` vor `BYDAY`); Aperio liest beides richtig.
  Nach einem PUT nennt iCloud den neuen ETag.
Toni sah danach am iPhone nach: Die Serien mit geänderten Terminen (Tokio,
Wochentag-Frage, Herbst-Stunde) und die beiden Enden um 19:00 New York zeigt
das iPhone genau so, wie Aperio sie liest. Ein geänderter Termin, dessen
RECURRENCE-ID kein Vorkommen nennt, erscheint am iPhone als eigener Termin,
wie bei Aperio.

## Ungeprüft

- Wie VoiceOver „Startzeit (New York)“ und ganze Einträge in einer langen
  Liste liest, und NVDA mit englischer Stimme. Die Versatz-Form selbst hat Toni
  verglichen (Form F); NVDA auf Deutsch ist gemessen (oben).
- Der verschachtelte Dialog im echten WebView2-Fenster von Aperio; gemessen
  ist Edge (oben).
- iOS: ob eine Ansage nach dem Schließen eines Dialogs gehört wird. Android: ob
  das Öffnen einen Moment später mit TalkBack funktioniert. Ob Listenzeilen per
  Wischen erreichbar bleiben.
- Der Handy-Dialog der Auswahl (Stufe 11) als Ganzes, gebaut ohne Build: ob
  das Suchfeld den ersten Fokus bekommt, ob VoiceOver die Zählzeile nach der
  Pause und TalkBack sie aus der Live-Region sagt, wie die 65 Zeilen beim
  Wischen klingen, und ob die Wahl nach dem Schließen ankommt.
- Welche Zonen-Namen Intl auf Android 7 bis 10 und iOS 16.4 wirklich ablehnt.
  Für Android ist es aus AOSP-Dateien abgeleitet (Stufe 3), für iOS unbekannt.
- Welche Gerätezone iOS und Android für UTC, Indien und die Ukraine melden.
  Gemessen ist nur WebView2 152: `UTC`, `Asia/Calcutta` und `Europe/Kiev`, für
  eine emulierte Gerätezone `GMT` (ICU) `+00:00`.
- Ob der Datums-Picker auf dem Handy eine feste Zone annimmt. Aus dem Code
  (@expo/ui 56): iOS ja (`timeZoneName`), Android nein; die Felder bleiben
  deshalb Datum und Uhrzeit ohne Zone, und Stufe 8 rechnet außerhalb des
  Pickers um. Am Gerät ungeprüft.
- Ob sich die Zone einer Exchange-Serie entfernen lässt. Was ein Update ohne
  Zone, ein unbekannter Name und die Reihenfolge von Beginn, Ende und Zone
  bewirken, hat die erste Runde des Live-Tests an Exchange 2019 gemessen
  (Stufe 4). Offen bleiben:
  - welche Anzeigeregel Outlook für ganztägige Termine anwendet: „schwebend in
    der gespeicherten Zone“ (MS-OXOCAL 3.1.5.5.1) oder „nächste Mitternacht“
    beim Betrachter. Die dritte Runde hat die Regeln widerlegt, die nur auf das
    Datum abschneiden. Unterscheiden würde die beiden ein Termin in einer Zone
    wie UTC−11;
  - ob eine andere Windows-Zone allein, mit derselben Uhrzeit (Paris statt
    Berlin), die Ausnahmen einer Serie stehen lässt. Heute zählt sie als
    andere Uhr, und an einer Serie mit einzeln geänderten Vorkommen fragt
    Aperio vorher (247); vor dem Zonen-Picker (Stufen 11 und 12) messen;
  - wie ganztägige Termine mit Teilnehmern angezeigt werden; für sie gilt die
    Regel „schwebend“ nicht;
  - welche Namen Kerio Connect und Zimbra kennen und was sie mit einem
    unbekannten Namen tun.

  Ungeprüft bleibt, ob Exchange Namen, die nur in der Windows-Registry stehen
  (Kamchatka, Mid-Atlantic), mit ihrer Definition zurückgibt; ohne sie liest
  Aperio sie als keine Zone, mit ihr als die Zone mit derselben Uhr (279).
  Eine eigene Zonendefinition schickt Exchange 2019 in `SyncFolderItems` und
  `GetItem` mit (Live-Test 8a, an einem per EWS angelegten Termin); seit PR 8a
  liest ein ganztägiger Termin sie selbst, seit 279 auch die Uhr einer Serie. Ungeprüft aus PR 8a sind
  außerdem: ob Exchange das Startdatum einer Regel auf der gespeicherten
  Startzone liest, wo die Uhr bleibt (234, aus Runde 1 abgeleitet). Ob es eine
  Regel vor einer Zone anwendet, die dieselbe Änderung danach schreibt, ist
  seit dem Zonen-PR ohne Bedeutung: Die Regel kommt immer nach der Zone.
  Ungeprüft ist auch, was ein Wechsel der Häufigkeit (täglich
  statt wöchentlich) mit den Ausnahmen tut (gemessen: Anzahl und Ende
  behalten beide Arten, auch wenn sie Vorkommen abschneiden, M5, Runden 8
  und 9; Beginn und Ende zu neuen Zeitpunkten verwerfen sie, 243,
  ein neues Muster ebenso, Runde 6); ein Termin mit
  eigener Zone vom iPhone oder aus einer Einladung und
  die Ablehnung nach 237 am echten Server; ob Exchange ein Ende in der Endzone
  rundet, wenn Beginn und Ende verschiedene Zonen tragen (233, R3-2 legt es
  nahe); was Exchange an einem Tag speichert, dessen Mitternacht die
  gespeicherte Zone überspringt. Gemessen hat der Live-Test 8a, dass `EndDate`
  inklusive ist (235), die Live-Runde 10a, dass es auf der Uhr der Serie
  zählt (254), und der Live-Test 8a, dass eine neue Zone ohne Beginn und Ende die
  gespeicherte Uhrzeit behält (siehe Stufe 4, „Gemessen“). Ungeprüft ist auch, ob Exchanges eigene
  Zeitzonen-Regeln denen von Windows gleichen, an denen der Uhr-Wächter über die
  Standardzonen gemessen ist.
- Was Exchange mit den Zonen von Einzelterminen und mit eigenen Endzonen
  tut (3d von DESIGN-event-time-zone.md): die Punkte L-a bis L-m in F7 dort.
- Wie Microsoft 365 recurrenceTimeZone nach Stufe 5 beim Zurücklesen behandelt,
  und ob es das Enddatum einer Serie wie Exchange ganz auf deren Uhr zählt.
- Ob Google und Microsoft 365 alle 312 kanonischen Namen annehmen und
  zurückgeben, besonders umbenannte (Europe/Kyiv, America/Ciudad_Juarez); ob iCloud
  TZIDs mit erzeugten VTIMEZONEs behält.
- Ob Google, Outlook und iCloud einen Beginn, der nicht zur Regel passt, als
  zusätzlichen ersten Termin zeigen.
- Ob das Aufklappen mit rrule.js und die Passung im Kern für gezählte Wochentage
  und negative Monatstage übereinstimmen.
- Abweichungen zwischen Aperios tzdata (2026f) und den Intl-Daten der Handys
  und Browser. Gemessen war nur der alte Stand: WebView2 152 und Edge 154
  stimmten mit 2025b überein; Node 24 (tzdata 2026b) wich für Vancouver ab
  1. November 2026 und für Chisinau ab.
- Ob iCloud und Google VTIMEZONEs mit Zahlen-TZNAME (`+04`) und Dublins
  vertauschten Bezeichnungen annehmen.
- Größenzuwachs der iOS-App und was der Aufruf der Versätze für 312 Zonen auf
  einem Handy kostet. Gemessen sind die Android-Bibliothek (mit einem Prototyp)
  und WebAssembly (Stufe 3).
