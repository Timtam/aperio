# Zeitzone jedes Termins — Entwurf

Status: **entschieden (2026-12-01), Stufe 1 gebaut (2026-12-06), Stufe 2
gebaut (2026-12-14), Stufe 3 entschieden (K1 bis K7, 2026-12-14; K8 bis K13,
2026-12-15) und gebaut (2026-12-15), Live-Messungen offen.** Erledigt: T11 (die
Termin-Typen werden erzeugt, 2026-12-04); T1, T5 und T6 (die Zone liegt am
Termin, Migration 0053, Sync mit Schema-Version 3 und App 0.3.0, Konfliktdialog;
2026-12-04), zuerst nur für Serien: Ein Einzeltermin trägt eine Zone erst,
wenn der Leser seines Anbieters sie liefert (T3, T4, T7). Die Anbieter kommen
in fünf Schritten („PR 3 in fünf Schritten“, Entscheidungen F1 bis F7 vom
5. Dezember); mit 3a reichen die Editoren die Zonen eines Einzeltermins
schon durch, mit 3b lesen und schreiben CalDAV, iCal-Abos, der Datei-Import
und die Einladungsdatei die Zonen jedes Termins mit Uhrzeit, am Beginn und am
Ende, außer bei geänderten Vorkommen (F1); mit F5 bekommt eine Zone, die nur
eine VTIMEZONE definiert, den Namen der Zone, die ihre Uhr fährt; mit 3c-1
liegt die Regel für Windows-Zonen in der Bibliothek `microsoft-zones` (G1),
die Exchange und Microsoft 365 teilen; mit 3c-2 lesen und schreiben Google
und Microsoft 365 die Zonen jedes Termins mit Uhrzeit, wieder außer bei
geänderten Vorkommen (bei Microsoft 365 jedem Vorkommen, weil es nur
Vorkommen liest), und jedes Konto liest einmal neu (`CACHE_GENERATION` 12);
mit 3d liest und schreibt Exchange die Zonen jedes Termins mit Uhrzeit, jeden
Rand für sich, wieder außer bei geänderten Vorkommen (`READ_RULE` 9,
Entscheidungen D1 bis D5 vom 6. Dezember); mit 3e lesen und schreiben die
Gerätekalender auf iPhone und Android die Zonen jedes Termins mit Uhrzeit,
jedes Vorkommen wie einen Einzeltermin, und nehmen ohne Beweis keine Zone
weg (Entscheidung A1 vom 6. Dezember). Damit liefert jeder Leser die Zonen.
Mit 4a, dem ersten Schritt von PR 4, sagt jeder Kalender selbst, welche
Zonen er speichert, ob er am Ende eine eigene trägt und ob ein Vorkommen eine
eigene tragen kann (T8; Entscheidungen P1 bis P4 vom 6. Dezember). Mit 4b
reichen die Editoren die Zonen eines Vorkommens durch, und ein herausgelöstes
Vorkommen behält die Zonen, auf denen es stand (T9, E6). Mit 4c lesen und
schreiben CalDAV, iCloud, iCal-Abos, der Datei-Import und die Einladungsdatei
auch die Zonen geänderter Vorkommen (T9, Lesart 2), mit 4d auch Google (eigene
Lesemarke, P4). Mit 4e gibt Exchange der Zeile einer Ausnahme die Zonen ihrer
Serie, nur zum Lesen (`READ_RULE` 10, P3), und eine Ausnahme, die es nicht
verschieben will, geht als Einzeltermin in ihnen hinaus (E6). Damit sind PR 4
und Stufe 1 gebaut. Die Live-Runde F7 ist bei Exchange gemessen (Ergebnisse
nach der Liste in F7); offen sind dort Microsoft 365, Google, iCloud, iPhone,
Android und die Fragen zu Einladungen. Stufe 2 ist entschieden (H1 bis H7,
7. Dezember) und in sieben Schritten gebaut („Stufe 2 in sieben Schritten“);
mit 2a stehen die Felder eines Formulars auf zwei Uhren, eine je Rand; mit
2b nennen die Gerätekalender die Zonen ihrer Plattform (P2) und sagen, dass
ein Speichern dort keine Zone nehmen kann (H3); mit 2c markiert Microsoft 365
jede Vorkommen-Zeile (`zones_read_only`, H4), mit eigener Lesart in seiner
Sync-Marke; mit 2d-1 liest der Kern einen gespeicherten Namen an einer Stelle
als Uhr (`named_clock`, `one_clock`) und urteilt je Rand, ob ein Kalender eine
Zone behält (`CalendarZones::fits`); mit 2d-2 beantwortet der Kern
(`event_zone_form`), wie die Ränder eines Formulars öffnen, was es je Rand
zeigt und was ein Speichern schreibt, mit 2d-3 auch, was eine Wahl und ein
Umschalten tun; mit 2d-4 hat die Frage ihre Türen zu beiden Plattformen
(WebAssembly und UniFFI), noch fragt sie niemand. Beim Bauen von 2e kamen H8
bis H10 dazu (8. Dezember): Ein Umschalten geht immer durch, Warten und
Wochentag-Frage kommen beim Speichern; mit 2e-1 antwortet der Kern so,
und 2e-2 legt in `shared` die Hülle mit den Wörtern je Rand darum; noch ruft
sie kein Editor. Mit 2f-1 schickt ein Ändern im Gerätekalender eine Zone, die
es neu nennt, in der Schreibweise der Plattform; mit 2f-2 bis 2f-5 fragen
beide Editoren den Kern nach den Zonen. Mit 2g-1 bis 2g-4 (H11 bis H19, 12.
und 13. Dezember) fragen ihn auf beiden Geräten auch die Formulare zum
Lesen, „Nur diesen Termin“, der Rest einer Serie, die ganze Serie aus einem
Vorkommen und der Umfang im Formular; die alten Wege in `shared` sind weg.
Damit ist Stufe 2 gebaut. Stufe 3 (die übrigen Wege) ist entschieden (K1
bis K7, 14. Dezember; K8 bis K13, 15. Dezember) und in zehn Schritten
geplant („Stufe 3 in zehn Schritten“); alle zehn sind gebaut (3.7 in 3.7a
und 3.7b, 3.8 in 3.8a bis 3.8c, 3.9 in 3.9a bis 3.9d-2). Damit ist Stufe 3
gebaut; offen sind die Live-Messungen, die Toni startet (E8).
Toni hat die Entscheidungen E1 bis E14 am 1. Dezember 2026 getroffen, in drei Runden
Rückfragen und einer Vorgabe zur Anordnung der Felder. Die technischen
Festlegungen T1 bis T13 sind Claudes Vorschlag, der diesen Entscheidungen
folgt. Gebaut wird in drei Stufen (E8).

Grundlage ist eine Kartierung des Codes in vier Bereichen (Kern und Speicher,
Anbieter, Editoren, Entwurfsgeschichte; wf_7d0d65e6-bfc, nur lesend) auf
main 43699301. Dieses Dokument baut auf `DESIGN-series-time-zone.md` auf: Was
dort für Serien entschieden ist, gilt weiter, wo hier nichts anderes steht.
Es zählt seine Entscheidungen mit E, T und O, weil die Nummern 101 bis 106
schon doppelt belegt sind (58a-Bogen vom 21.09. und 101b bis 106a dort).

## Der Anlass

Toni, 2026-12-01, nach Build 79: Beim Bearbeiten eines Einzeltermins gibt es
keine Zeitzonen-Auswahl. „Wenn ich einer Person in einer anderen Zeitzone
einen Einzeltermin schicke, muss das doch auch übertragbar sein?“

Die Antwort von heute: Der Zeitpunkt kommt richtig an. Jeder Schreiber schickt
einen Einzeltermin als festen Zeitpunkt in UTC, und der Kalender des
Empfängers rechnet ihn in dessen Ortszeit um. Verloren geht etwas anderes:

- **Die Beschriftung.** Liefert der Anbieter einen Termin als „15:00 Berlin“,
  schreibt Aperio ihn nach dem Bearbeiten als „14:00 UTC“ zurück. Outlook und
  Google zeigen in den Details dann UTC (gemessen bei iCloud, Live-Lauf 6,
  TODO „das ist 18a“).
- **Die Eingabe auf einer fremden Uhr.** „15:00 New York“ muss man heute
  selbst in Ortszeit umrechnen.
- **Die Zone beim Wechsel.** Wird ein Einzeltermin zur Serie, nimmt sie die
  Zone des Geräts, nicht die des Termins; wird eine Serie zum Einzeltermin,
  verliert er ihre Zone.
- **Zwei Zonen.** Ein Flug beginnt in Berlin und endet in New York; jeder
  Anbieter kennt dafür eine eigene Zone am Ende, Aperio keine.

## Was eine Zone bei einem Einzeltermin ist

Bei einer Serie entscheidet die Zone, wann die Termine stattfinden: „jeden
Montag 9:00“ wird jede Woche neu in einen Zeitpunkt übersetzt, und ohne die
richtige Zone rutscht die Serie nach jeder Zeitumstellung um eine Stunde. Ein
Einzeltermin ist dagegen ein fester Zeitpunkt. Seine Zone ändert nicht, wann
er stattfindet oder wann seine Erinnerung kommt. Sie ist:

- die Uhr, auf der der Termin gemeint ist und eingegeben wird,
- die Beschriftung, die der Anbieter speichert und die Empfänger sehen,
- die Zone, die er mitnimmt, wenn er zur Serie wird.

Der Zeitpunkt bleibt die Wahrheit (`Event.start`/`end` bleiben Zeitpunkte).
Ändert tzdata später die Regeln einer Zone, bleibt der Termin zum selben
Zeitpunkt; seine Uhrzeit auf dieser Uhr kann sich dann verschieben. So hält es
der Serienteil schon (Risiko „Zwei Zonen-Datenbanken“ dort). Die Zone am Ende
ist bei einer Serie ebenso nur die Uhr des Endes: Die Dauer jedes Termins
bleibt, wie sie ist.

## Entscheidungen (Toni, 2026-12-01)

- **E1 — Vorgabe: die Zone des Geräts.** Ein neuer Termin mit Uhrzeit, auch
  ohne Wiederholung, bekommt die Zone des Geräts, am Beginn und am Ende, wie
  neue Serien (117a) und wie Outlook, Google und Apple es tun. Ganztägige
  Termine bekommen keine Zone (46a). Damit ist die Notiz vom 21. September
  2026 (damals 103/104 im 58a-Bogen, bisher nur in Claudes Gedächtnis)
  entschieden und aufgeschrieben.
- **E2 — Jede Zone direkt nach ihrer Zeit.** Für Einzeltermine und Serien
  gleich steht jeder Zonen-Knopf direkt nach dem Datums- und Uhrzeitfeld, zu
  dem er gehört: Startdatum, Startzeit, „Zeitzone Beginn“, Enddatum, Endzeit,
  „Zeitzone Ende“ (Toni: „er sollte bei den zeitlichen Bestandteilen des
  Termins stehen“). Die Stelle aus Stufe 12 nach der Wiederholung entfällt.
  Die Knöpfe springen nicht, wenn die Wiederholung an- oder ausgeht.
- **E3 — Genannt wird die Zone nur im Editor.** Ansichten, Agenda, Widget,
  Erinnerungen und Ansagen bleiben in Gerätezeit, wie bei Serien. Der Editor
  nennt die Zonen, auch bei einer Einladung, die er nur zum Lesen öffnet, mit
  der Zeile „Auf diesem Gerät (Berlin): …“, wo die Uhren abweichen.
- **E4 — Eine Zone, die der Kalender nicht speichern kann, wird abgelehnt,**
  wie bei Serien (98a, 139a): Speichern geht erst mit einer Zone, die der
  Kalender kennt. Die Ablehnung nennt keinen Anbieter (132a).
- **E5 — Die Zone liegt am Termin, nicht in der Regel.** Heute steckt die Zone
  einer Serie in `recurrence.tzid`. Künftig hat jeder Termin mit Uhrzeit seine
  Zonen selbst; die Serie liest die Zone des Beginns dort. Eine Stelle für
  beide, damit beim Wechsel nichts verloren geht.
- **E6 — Beim Wechsel bleiben die Zonen.** Ein Einzeltermin, der zur Serie
  wird, behält seine Zonen; eine Serie, deren Wiederholung ausgeht, auch. Die
  Felder bleiben auf derselben Uhr.
- **E7 — Eine eigene Zone für das Ende, auch bei Serien.** „Zeitzone Ende“
  gibt es für jeden Termin mit Uhrzeit.
- **E8 — In Stufen.** Erst die Zonen behalten (lesen und zurückschreiben, ohne
  Bedienung, mit Live-Messungen je Anbieter, die Toni startet), dann die
  Auswahl in beiden Editoren, dann die übrigen Wege (Kopieren, Import,
  Schnell-Hinzufügen und so weiter).
- **E9 — Die beiden Zonen ziehen miteinander mit, bis eine einzeln geändert
  wurde.** Ändert man die Zone am Beginn, ändert sich die am Ende mit, und
  umgekehrt, solange die andere nicht selbst schon gewählt wurde. Beispiel
  (Toni): Neuer Termin, man ändert eine der beiden Zonen, die andere ändert
  sich mit; ändert man danach die andere noch einmal, gilt sie für sich, und
  von da an sind beide unabhängig. Ein gespeicherter Termin mit derselben Zone
  an Beginn und Ende öffnet ebenso verbunden; einer mit zwei Zonen (ein Flug)
  öffnet getrennt. Siehe „Mitziehen der Zonen“.
- **E10 — Bei Einzelterminen heißt die UTC-Zeile „Keine eigene Zeitzone (Uhr
  dieses Geräts)“.** Ein gewähltes UTC wäre beim nächsten Öffnen nicht von
  „keine Zone“ zu unterscheiden, weil die Anbieter UTC auch für Termine ohne
  Zone liefern (T2). Bei Serien bleibt „UTC (ohne Sommerzeit)“.
- **E11 — „Nur dieser Termin“: Der Kalender sagt, ob es geht.** Ein Adapter
  erklärt, ob er ein Vorkommen einer Serie mit eigener Zone schreiben kann
  (iCloud und Google können es, Exchange nicht: Es nimmt eine solche Zone
  an und verwirft sie still, F7, L-o). Wenn ja, hat „Nur dieser
  Termin“ die beiden Zonen-Knöpfe; wenn nein, nennt der Editor die Zone der
  Serie nur zum Lesen.
- **E12 — Mitziehen bei Gruppen: Die Zone zieht mit wie die Zeit.** Eine
  geänderte Zone eines Einzeltermins steht in der Mitzieh-Frage wie die
  anderen Felder und geht an die Kopien (bisher nur zwischen Serien, 23b).
- **E13 — Ziehen in der Ansicht rechnet auf der Uhr des Termins.** Wird ein
  Termin auf New-York-Uhr um einen Tag verschoben, bleibt seine Uhrzeit in New
  York gleich; in Gerätezeit kann er dabei über eine Zeitumstellung eine
  Stunde wandern.
- **E14 — Nur die Zone einer Besprechung geändert: wie jede Änderung.** Der
  Zeitpunkt bleibt, aber die Anbieter schicken den Gästen eine Aktualisierung;
  das läuft über den üblichen Weg („Teilnehmer benachrichtigen“ und die Fragen,
  die Aperio bei jeder Änderung einer Besprechung stellt).

Die Knöpfe heißen „Zeitzone Beginn: {Eintrag}“ und „Zeitzone Ende:
{Eintrag}“ (Toni).

## Mitziehen der Zonen (E9)

Der Editor merkt sich je Zone, ob sie in dieser Sitzung einzeln gewählt wurde.

- Beim Öffnen: Ein neuer Termin und ein gespeicherter mit gleicher Zone an
  Beginn und Ende sind **verbunden** (keine der beiden gilt als einzeln
  gewählt). Ein gespeicherter Termin mit zwei Zonen ist **getrennt** (beide
  gelten als gewählt).
- Wählt man die Zone am Beginn, gilt sie als gewählt; die Zone am Ende
  bekommt dieselbe, sofern sie nicht selbst schon gewählt wurde. Umgekehrt
  ebenso.
- Damit genügt eine Wahl an der zweiten Stelle, um die beiden zu trennen. Wer
  danach die erste noch einmal ändert, ändert nur sie.
- Was beim Mitziehen mit den Feldern geschieht, folgt denselben Regeln wie die
  Wahl selbst (siehe „Die Bedienung“): Bei einem neuen Termin bleiben die
  getippten Uhrzeiten, bei einem gespeicherten der Zeitpunkt.
- Die Ansage nach einer Wahl nennt, was sich mitgeändert hat, etwa „Zeitzone
  Beginn: New York. Zeitzone Ende ebenfalls New York.“
- Wird der Termin ganztägig und wieder mit Uhrzeit, kommen die Zonen mit ihrem
  Stand wieder, so wie die Felder.

## Technische Festlegungen (Vorschlag)

**T1 — Modell.** `Event` und `NewEvent` (crates/cal-core/src/types.rs) bekommen
`tzid: Option<String>` (Zone des Beginns) und `end_tzid: Option<String>` (Zone
des Endes). Gespeichert wird `end_tzid` auch dann, wenn es gleich `tzid` ist;
ob die beiden verbunden sind (E9), ist ein Zustand des Editors, kein Feld des
Termins. `EventRecurrence.tzid` entfällt; alle Leser der Serien-Zone (rund 18
Rust- und 16 TS-Dateien, dazu der Sync-Abgleich und der Konfliktdialog) lesen
`Event.tzid`. Vor dem Release gibt es keine Rücksicht auf alte
Schnittstellen, nur Migrationen ohne Datenverlust. Beide Felder werden immer
geschrieben, auch als `null` (kein `skip_serializing_if`): Sonst erreicht ein
Entfernen der Zone die anderen Geräte nie, weil ein fehlender Schlüssel beim
Zusammenführen den alten Wert behält.

**T2 — Was „keine Zone“ heißt.** Dieselbe Regel wie für Serien (14a, 26a,
`cal_core::series_clock_zone`): Die 18 UTC-Namen und Namen, die tzdata nicht
kennt, heißen „keine Zone“. Ein zurückgelesenes UTC gilt nicht als Absicht
(TODO): Google liefert `Etc/UTC` für alles, was Aperio bisher geschrieben hat,
Graph `UTC`, CalDAV `Z`, Exchange bei Serien `Greenwich` mit Ende
`tzone://Microsoft/Utc` (43b), bei Einzelterminen `tzone://Microsoft/Utc`
(gemessen an einem ganztägigen in Runde 3 von DESIGN-series-time-zone.md und
in F7 an einem mit Uhrzeit, dort an beiden Rändern, L-b). Ein Einzeltermin ohne Zone steht im Editor auf der Uhr des Geräts (wie
heute, E10), eine Serie ohne Zone auf UTC (wie heute). Ganztägige Termine
haben nie eine Zone (46a); die gespeicherte Zone eines ganztägigen
Exchange-Termins bleibt trotzdem beim Anbieter unberührt (47a, 233).

**T3 — Lesen je Anbieter (Stufe 1).**
- Google (3c-2, gebaut): `start.timeZone`, `end.timeZone`, über `read_zone`:
  Jeder Name außer den UTC-Namen bleibt, wie Google ihn schreibt; ein
  fehlendes oder leeres Ende hat die Zone des Beginns. Seit 4d liest eine
  Ausnahme (eine Zeile mit `recurringEventId` und `originalStartTime`, in
  Aperio die `::rid::`-Zeilen) ihre eigenen ebenso (T9; bis dahin keine, F1);
  eine abgesagte, die Google ohne `start` schickt, trägt keine.
- Microsoft 365 (Graph, 3c-2, gebaut): `originalStartTimeZone` und
  `originalEndTimeZone` als Paar, denn `start.timeZone` kommt ohne
  `Prefer`-Kopf als UTC; nur eine Zeile ohne ursprüngliche Startzone liest
  die Zonen ihres `start` und `end` (eine Antwort auf POST oder PATCH).
  Windows- und IANA-Namen über die Windows-Tabelle und die geteilte Regel
  (`microsoft_zones::read_edges`, G1), in tzdatas kanonischer Schreibweise;
  die Endmarke `tzone://Microsoft/Utc` leert beide Ränder (43b); eine eigene
  Zone (`tzone://Microsoft/Custom`) liest als keine, weil Graph keine
  Definition daneben schickt (früher stand hier `zone_with_clock`). Vorkommen
  und Ausnahmen (`type` oder `seriesMasterId`) tragen keine (F1).
- CalDAV und Datei: `DTSTART;TZID`, `DTEND;TZID`; eine Zone, die nur die
  VTIMEZONE der Datei kennt, über `zone_with_clock` (F5, gebaut). Seit 4c
  liest ein Block mit `RECURRENCE-ID` (ein geändertes Vorkommen) seine
  eigenen ebenso (T9).
- Exchange (3d, gebaut): `StartTimeZone` und `EndTimeZone`, jeder Rand für
  sich über die geteilte Regel (`microsoft_zones::read_edges`, G1); eine
  Zone, die Exchange vollständig definiert, über 279, jeder Rand mit seiner
  eigenen Definition, beide vom Beginn des Termins aus benannt. Ein Ende mit
  derselben Id wie der Beginn, aber ohne eigene Definition, liest die des
  Beginns (D5). Ganztägige Termine und Vorkommen tragen keine eigene (T2,
  E11); die Zeile eines geänderten Vorkommens trägt seit 4e die Zonen seiner
  Serie, nur zum Lesen (P3).
- iPhone (3e, gebaut): `EKEvent.timeZone` für beide (EventKit kennt keine
  eigene Zone am Ende; `nil` heißt schwebend, also keine Zone).
- Android (3e, gebaut): `EVENT_TIMEZONE`, `EVENT_END_TIMEZONE`. Beide
  Plattformen geben die Namen roh weiter, und der Rust-Adapter liest sie mit
  derselben Regel wie Google (`cal_core::read_edge_zones`); jedes Vorkommen
  liest wie ein Einzeltermin (F1).
- Lokale Kalender: zwei Spalten (T6).

**T4 — Schreiben je Anbieter.** Jeder Schreiber schreibt `tzid` und `end_tzid`,
wo gesetzt, sonst UTC wie heute (`written_series_zone` ist seit 3a
`written_zone`, eine Regel für alle Termine und beide Ränder). Exchange
schreibt jeden Rand mit seiner eigenen Zone, einen Rand ohne Zone neben einem
mit Zone als `UTC` (3d), die Zonen vor Beginn und Ende (240, sonst verschiebt
eine neue Zone die gespeicherte Uhrzeit) und beim Entfernen ausdrücklich `UTC`
(99a); die Zone eines Einzeltermins nimmt es nur auf den Beweis des Hosts weg
(D1). CalDAV schreibt `TZID` mit `VTIMEZONE`
(`vtimezone_for`), für DTEND die eigene; seit 4c auch im Block eines
geänderten Vorkommens, und jede Zone, die die Ressource noch nicht
definiert, bekommt dort ihre `VTIMEZONE` (eine, die der Server schon hält,
bleibt Byte für Byte). Android hört auf, bei jedem Speichern
`UTC` zu setzen (3e): Es schreibt jeden Rand mit der Zone, die Aperio kennt
und Android führt, und lässt sonst die gespeicherte stehen (A1); nur ein
neuer Termin ohne Zone bekommt `UTC`. Die
Einladungsdatei schreibt `DTSTART;TZID`/`DTEND;TZID` mit `VTIMEZONE` auch für
Einzeltermine und geänderte Vorkommen. Google bekommt jeden Rand als genauen
Zeitpunkt mit dem Namen seiner Zone, `Etc/UTC` wo keine (3c-2), seit 4d auch
an einer Ausnahme; Microsoft 365
die Wanduhrzeit mit dem tzdata-Namen, und ein Rand eines Termins ohne
Wiederholung, der in eine doppelte Stunde fällt, geht dort in UTC, weil
ungemessen ist, welche der beiden Runden Exchange liest. Ein Kalender, der nur eine Zone je
Termin kennt (EventKit), erklärt das (T8); zwei verschiedene Zonen lehnt der
Editor dort ab (E4, seit Stufe 2), Kopieren und Verschieben ebenso (K2,
seit 3.4), und die Importliste wählt eine solche Zeile ab (K3, seit 3.5).

**T5 — Änderungen erkennen.** `EventField` (event_diff.rs) bekommt `Zone` und
`EndZone`. Sonst schreibt eine Änderung nur der Zone nichts: Der Zeitpunkt ist
gleich, `changed_fields` sieht nichts, und die Schreiber (CalDAV-Abkürzung,
Googles `keeps_slot`, Exchanges `slot_changed`) lassen alles beim Alten. Die
Mitzieh-Frage bei Gruppen (E12) und der Versand an Gäste (E14) sehen die
Zone damit wie jedes andere Feld.

**T6 — Speicher und Sync.** Migration: `events.rrule_tzid` wird zu `tzid`
(mit Rückfüllung, die auf jedem Gerät gleich läuft), dazu `end_tzid`, für
Serien gefüllt mit `tzid`; der Leser wirft die Zone nicht mehr weg, wenn es
keine Regel gibt (`combine_recurrence`); alle fünf Spaltenlisten vor
`row_to_event` bekommen die Spalten an derselben Stelle. Sync: Die volle
Zeile trägt beide Felder; `upsert_event_from_sync` übernimmt sie wie gesendet
(nicht `COALESCE`, sonst lässt sich eine Zone nie entfernen). Ältere Builds
würden die Zonen in ihrem Schnappschuss fallen lassen; darum sperrt die
Schema-Version sie aus, wie #130 für 0.2.0. Der Abgleich nach Uhr (Stufe 14,
`canonicalize_recurrence`) gilt für die neuen Felder, und der Konfliktdialog
bekommt ihre Namen.

**T7 — Zwischenspeicher neu füllen.** Ohne das tragen alle schon gelesenen
Termine „keine Zone“, und das erste Speichern schriebe UTC über die Zone des
Anbieters. Also `CACHE_GENERATION` eins höher im selben Schritt, in dem die
Leser die Zonen liefern; das verwirft auch Graphs Delta-Marken und Googles
Sync-Marken (`reset_account_sync`). Graph setzt kein `$select`. Exchange füllt
sich über `READ_RULE` selbst neu (ein Stand aus einer anderen Übersetzung gibt
jedes gespeicherte Element neu aus, ohne alles neu zu holen); `ITEM_PARSER`
bleibt, weil der Parser `StartTimeZone`/`EndTimeZone` schon liest. Die
Gerätekalender lesen bei jedem Durchgang das ganze Fenster und brauchen nichts:
Eine Zeile von vor 3e trägt keine Zone, bis ihr Zeitraum neu gelesen ist, und
ihr Ändern schreibt dann keine (A1). Nur ein Verschieben in einen anderen
Kalender oder eine Kopie legt bis dahin neu an wie vor 3e (Android `UTC`, das
iPhone die Standardzone von EventKit); das endet mit dem Neulesen des
Zeitraums.
Jede Erhöhung von `CACHE_GENERATION` holt auch jeden Exchange-Ordner neu.
Härter als der Neubau ist die Reihenfolge: Die Editoren müssen die Zone eines
Einzeltermins durchreichen, bevor ein Leser sie liefert. Sonst sieht
`changed_fields` eine Zonenänderung, die niemand gemacht hat (gelesen „Berlin“,
gesendet `null`), und Google, Exchange und CalDAV schreiben beim ersten
Speichern UTC über die Zone des Anbieters. Ein Leser ohne Neubau ist dagegen
fast nicht schlechter als heute: Eine alte Zeile trägt `null`, der Editor
sendet `null`, geschrieben wird UTC wie bisher. Zwei Wege vergleichen aber
mit der frischen Kopie des Servers statt mit der Zeile (CalDAV, 3b; Prüfrunde
1): Ein Speichern, das nichts ändert, schreibt dann UTC, wo main nichts
schrieb, und eine Erinnerung an einer fremden Einladung wird als
Zonenänderung abgelehnt. Das gilt nur, bis der Kalender nach dem Neubau
einmal gelesen ist; der erste Abruf ersetzt alle seine Zeilen. CalDAV liest
seit F5 außerdem jeden Kalender einmal neu, wenn sich die Gerätezone oder die
Lesart ändert: Beide stehen in seiner Sync-Marke. So kommen mit 4c auch die
Zonen geänderter Vorkommen in den Zwischenspeicher (Lesart 2), ohne
`CACHE_GENERATION`.
Google und Microsoft 365 (3c-2, `CACHE_GENERATION` 12) vergleichen kein
Speichern mit der Kopie des Servers: Bis zum ersten Abruf nach dem Update
schreibt eine alte Zeile, was main schrieb (`Etc/UTC` bei Google, `UTC` bei
Microsoft 365), und nichts wird abgelehnt. Neu und schmal: Ein Editor, der
auf einer alten Zeile (keine Zone) geöffnet und erst nach dem Neulesen
(Berlin) gespeichert wird, sieht bei Google eine Zonenänderung; Beginn und
Ende gehen dann in `Etc/UTC` hinaus, und mit „Gäste benachrichtigen“ geht
eine Mail. Das betrifft nur die ersten Minuten nach dem Update. Google liest
seit 4d außerdem jeden Kalender einmal neu, wenn sich seine Lesart ändert: Sie
steht vor seiner Sync-Marke (`zt-{Lesart}:`, P4). So bekommen schon gelesene
Ausnahmen ihre Zonen ohne `CACHE_GENERATION`; bis dahin gilt für sie dasselbe
Fenster (`Etc/UTC` beim Speichern einer alten Zeile). Microsoft 365
liest außerdem jeden Kalender einmal neu, wenn sich die Windows-Tabelle oder
die geteilte Regel ändert: Beide stehen in seiner Sync-Marke (G3), seit 2c
dazu seine eigene Lesart (H4).
Exchange (3d) liest über `READ_RULE` 9 neu: Der erste Abruf nach dem Update
gibt jedes gespeicherte Element neu aus, ohne Exchange neu zu lesen. Bis dahin
bleiben zwei Fenster, die Toni hingenommen hat (D2). Erstens trägt eine
zwischengespeicherte Serie am Ende noch die Zone ihres Beginns; ein Speichern,
das nicht belegen kann, dass die Endzone unverändert blieb (106), setzt ein
eigenes Ende aus Outlook auf die Zone des Beginns (eine Regeländerung, die
beide Zonen lässt, behält das Ende des Servers), wie main es bei jedem
Schreiben einer Zone tat, und wo dabei Vorkommen verloren gingen, fragt Aperio
vorher (W1). Zweitens trägt ein Editor, der auf einer alten Zeile geöffnet und
erst nach dem Neulesen gespeichert wird, dasselbe ETag wie die frische Zeile:
Der Beweis aus D1 hält dann, obwohl niemand eine Zone entfernt hat. Ein
Einzeltermin bekommt `UTC` an beiden Rändern, mit „Gäste benachrichtigen“
geht eine Mail, und das eigene Ende einer Serie geht auf die Zone des Beginns
(W2). Kein Zeitpunkt verschiebt sich dabei, weil die Zonen vor Beginn und Ende
gehen (240). Beide Fenster enden mit dem ersten Abruf nach dem Update.
Mit 4e steigt `READ_RULE` auf 10: Der erste Abruf gibt jede Serie mit ihren
Ausnahmen neu aus, jetzt mit den Zonen der Serie, wieder ohne Exchange neu zu
lesen. Bis dahin trägt eine alte Ausnahme-Zeile keine Zone. An Ort und Stelle
schreibt ihr Speichern deshalb nichts anderes (der Schreiber ist gesperrt, und
`clears_zones` übergeht Vorkommen): kein leeres Ändern, keine Mail an Gäste.
Nur eine Ausnahme, die in diesem Fenster herausgelöst wird, wird ohne Zone
angelegt, wie vor 4e (die Entscheidung aus 4b).

**T8 — Was ein Kalender über Zonen erklärt.** Die Angabe ist von
`recurrence.time_zones` im Manifest an den Kalender selbst gewandert
(`cal_core::Calendar`, gebaut mit 4a), denn sie gilt jetzt für jeden Termin.
Jeder Adapter setzt sie je Kalender:
- `time_zones` (`CalendarZones`): welche Zonen er speichert („alle“, „keine“
  oder eine Liste; Exchange nennt seine Liste, 97a, die der Adapter jetzt
  selbst berechnet, und fragt beim Schreiben weiter den Server, 41a). Die
  Gerätekalender speichern keine Regel, aber eine Zone je Termin: Seit 2b
  nennen sie jede Zone, die ihre Plattform unter irgendeinem Namen kennt
  (P2).
- `end_zone`: ob er am Ende eine eigene Zone speichert (EventKit nicht; die
  Brücke sagt es je Plattform).
- `occurrence_zone`: ob er ein Vorkommen einer Serie mit eigener Zone schreiben
  kann (E11; iCloud/CalDAV seit 4c und Google seit 4d ja; Exchange nein,
  seine Ausnahmen tragen seit 4e die Zonen der Serie, nur zum Lesen).
- `clears_zone`: ob ein Speichern einem Termin seine Zone nehmen kann, so
  dass er keine eigene mehr hat (H3, gebaut mit 2b; die Gerätekalender
  nein, A1).
Eine Kalenderliste ohne die Felder liest als alle Zonen, Endzone ja,
Vorkommen-Zone nein und Zone nehmen ja. Die Oberfläche liest nur diese Angaben, nie den Namen
eines Adapters (140a).

**T9 — Vorkommen.** Wo der Kalender `occurrence_zone` erklärt, trägt ein
geändertes Vorkommen seine eigenen Zonen, Vorgabe die der Serie; sonst die der
Serie, nur zum Lesen (E11; seit 4c zeigt ein Kalender, der nur gelesen wird,
wie ein iCal-Abo, trotzdem die Zonen, die sein Leser liest; Exchange gibt der
Zeile einer Ausnahme seit 4e die Zonen der Serie, P3; Microsoft 365 markiert
jede Vorkommen-Zeile, `zones_read_only`, 2c, H4: ihre Zonen, keine, stehen ab
2f nur zum Lesen da). Ein
herausgelöster Termin (Exchange `detach`, das Herauslösen lokaler Vorkommen)
bekommt die Zonen der Serie als seine eigenen
(E6; bei Exchange seit 4e auch eine Ausnahme, die Exchange nicht verschieben
will). Für die Editoren gebaut mit 4b: Jeder Weg, der ein Vorkommen schreibt
oder herauslöst (beide Editoren, das Ziehen, Verschieben und Kopieren eines
Vorkommens, das Mitziehen bei Gruppen), fragt `occurrenceZonesToSave`
(`shared/seriesZoneForm.ts`): die Zonen der Zeile, aus der das Vorkommen
stammt, wörtlich; keine, wo es jetzt ganztägig ist oder ganztägig geöffnet
wurde. Seit 2g-2b schreibt „Nur diesen Termin“ am Desktop stattdessen die
Zonen des Kerns: dieselben, solange niemand eine wählt, außer dass ein
Vorkommen mit Knöpfen, das ganztägig geöffnet wurde und Uhrzeiten bekommt,
die Zone des Geräts nimmt (E1); seit 2g-2d auch im Feld „Anwenden auf“
gewählt. Das Handy schreibt sie seit 2g-3b, im Feld „Anwenden auf“ seit 2g-3e.

**T10 — Beim Speichern ablehnen (E4).** `zoneSaveRefusal` gilt für jeden Termin
und beide Zonen; die Sätze verlieren das Wort „Serie“, wo es nicht um eine
Regel geht. Die Frage „Trotzdem speichern? … Die Serie steht dann auf UTC“
(22a) bleibt den neuen Serien vorbehalten, deren Kalender die Zone des Geräts
nicht kennt; ein neuer Einzeltermin in so einem Kalender bekommt ohne Frage
keine Zone (er rutscht nicht).

**T11 — Typen.** `Event` und `NewEvent` bekommen ts-rs-Typen statt der vier
handgeschriebenen Kopien (src/api/types.ts, mobile/src/api/calendar.ts). Sonst
verliert eine Seite die Felder ohne jeden Fehler. Die vielen ausdrücklichen
`NewEvent`-Literale (Kopieren, Duplizieren, Herauslösen, Schnell-Hinzufügen,
Siri, Import) bekommen die Felder ausdrücklich; Rust erzwingt das, TS durch
die erzeugten Typen.

**T12 — Wörter.** „Zeitzone der Serie“ wird „Zeitzone Beginn“; dazu „Zeitzone
Ende“. Die Ansagen bei Wahl, Mitziehen, Wechsel und Ablehnung bekommen
Fassungen ohne „Serie“, wo es um einen Einzeltermin geht. Die Hilfe
(„Zeitzone einer Serie“, de und en) wird „Zeitzone eines Termins“.

**T13 — Ziehen in der Ansicht (E13).** Das Verschieben um Tage rechnet auf der
Uhr des Termins (`instantOf` mit seiner Zone), nicht mit `setDate` auf der
Uhr des Geräts. Die Minute des Rasters (auf eine Uhrzeit ziehen) bleibt die
Gerätezeit, die die Ansicht zeigt.

## Die Bedienung (Stufe 2)

- **Wo (E2):** Startdatum, Startzeit, „Zeitzone Beginn: {Eintrag}“, Enddatum,
  Endzeit, „Zeitzone Ende: {Eintrag}“, für jeden Termin mit Uhrzeit, Einzeltermin
  wie Serie. Nicht bei ganztägigen Terminen. Bei gesperrten Einladungen, bei
  Terminen in Kalendern nur zum Lesen, bei Einladungen aus einer Datei (E3,
  H1) und bei „Nur dieser Termin“ ohne `occurrence_zone` (E11, H6) stehen
  dort Lesefelder mit der Zone. „Dieses und alle folgenden“ zeigte die Zonen
  der Serie zum Lesen (21a); seit 3.7b wählt der Rest sie wie die ganze
  Serie (K8).
- **Liste:** dieselbe wie für Serien (118a bis 131a: Regelgruppen, Städte,
  Suche, „Aktuell“, „Dieses Gerät“), mit den Versätzen am jeweiligen Rand des
  Termins. Bei Einzelterminen heißt die UTC-Zeile „Keine eigene Zeitzone (Uhr
  dieses Geräts)“ (E10).
- **Wählen:** Ein neuer Termin behält die getippten Uhrzeiten auf der neuen
  Uhr; ein gespeicherter behält seinen Zeitpunkt (wie bei Serien, „Die Zone
  wechseln“). Das gilt für die mitgezogene Zone genauso (E9). Eine Lücke
  (Zeitumstellung) wird abgelehnt, eine doppelte Stunde nimmt die frühere
  Lesart (100a). Die Wochentag-Frage (138a) gibt es nur bei Serien und nur für
  die Zone am Beginn.
- **Felder:** „Beginn (New York)“, „Ende (London)“ und „Auf diesem Gerät
  (Berlin): …“, wo die Uhren abweichen.
- **Wiederholung an und aus:** Die Felder bleiben auf ihrer Uhr (E6). Die
  heutige Ansage „Keine Wiederholung. Die Zeiten stehen jetzt auf der Uhr
  dieses Geräts“ und ihr Gegenstück beim Einschalten („Zeitzone der Serie:
  …“) entfallen, außer wo die Uhr der Felder wirklich wechselt (H2): Eine
  Serie auf UTC, die zum Einzeltermin wird, sagt den ersten Satz; ein
  Einzeltermin ohne Zone, der zur Serie auf UTC wird, weil der Kalender die
  Zone des Geräts nicht speichert, sagt den zweiten.
- **Kalender wechseln:** wie bei Serien (139a): Die gewählten Zonen bleiben;
  speichert der neue Kalender eine nicht, lehnt das Speichern ab (E4).
- **Umschalten geht durch, das Speichern fragt (H8, H9, H10):** Wiederholung,
  Kalender und ganztägig schalten sofort um, auf dem Desktop bei jedem Pfeil,
  auf dem Handy, wenn die Liste schließt. Setzt das den Beginn einer Serie auf
  eine andere Uhr als die, auf der ihre Regel steht, fragt erst das Speichern
  nach den Wochentagen; „Zeitzone nicht ändern“ setzt den Beginn zurück auf
  die Zone der Regel und speichert weiter. Ist der Beginn verschoben, fragt
  das Speichern stattdessen „Ohne neue Zeitzone speichern?“ und sagt, dass
  die Serie ohne sie auf {Zone} bleibt; bis der Beginn gespeichert ist, lässt
  sich am Beginn keine Zone wählen, darum kommt diese Rückfrage auch vor
  einer Ablehnung, die das Bleiben auf {Zone} behebt; kann der Kalender die
  neue Zone nicht speichern, nennt sie das. Würde auch das Speichern ohne
  sie abgelehnt, sagt es, dass beides nicht geht und was das Warten
  beendet: ein zurückgesetzter Beginn, bei einer Serie, die ganztägig
  öffnete, „Ganztägig“ wieder an oder ein anderer Kalender. Eine Ablehnung
  der Zone, die das Ende zeigt, kommt selbst, wo dessen Wähler nicht wartet,
  denn dort lässt sie sich beheben. Würde „Zeitzone nicht
  ändern“ in der Wochentag-Frage abgelehnt, fehlt dieser Knopf, und die
  Frage sagt warum. Eine Wahl im Zonenwähler fragt oder wartet weiter
  sofort.

## Stufenplan

1. **Zonen behalten, ohne Bedienung** (E5, E8): T1 bis T9, T11. Die Editoren
   reichen die Zonen nur durch; Serien lesen sie am Termin. Danach
   Live-Messungen bei iCloud, Exchange und Microsoft 365 (Google, sobald ein
   Konto da ist), die Toni startet:
   - Behält jeder Anbieter eine geschriebene Zone, am Beginn und am Ende, und
     welchen Namen liefert er zurück (Graph: Windows- oder IANA-Name?)?
   - Bleibt die Zone eines in Outlook, Google oder Apple angelegten Termins nach
     einem Speichern aus Aperio erhalten?
   - Exchange: Ein Einzeltermin, der eine Zone bekommt, bleibt zum selben
     Zeitpunkt (240).
   - Kann jeder Anbieter ein Vorkommen mit eigener Zone schreiben (E11, T8)?
   - Was zeigen die Einladungsmails der Anbieter und die Einladungsdatei beim
     Empfänger?
   Zu Stufe 1 gehören außerdem die Messpunkte, die die Kartierung für PR 3
   gefunden hat (F7, siehe „PR 3 in fünf Schritten“).
2. **Auswahl in beiden Editoren** (E1 bis E4, E6, E7, E9 bis E11; T10, T12;
   H1 bis H10), Desktop und Handy in jedem Schritt zusammen, Regeln im Kern
   und Sätze in `shared`; in sieben Schritten („Stufe 2 in sieben
   Schritten“). Die Formulare zum Lesen gehören dazu (H1).
3. **Die übrigen Wege:** Schnell-Hinzufügen, Siri und Magic Tap (Vorgabe E1),
   Ziehen in den Ansichten (E13, T13), Kopieren, Duplizieren, Verschieben,
   Import, Mitziehen bei Gruppen (E12). Die Importliste lehnt dann eine
   Zone, die der Kalender nicht speichert, ab, statt sie wegzulassen (E4
   statt F3); genannt wird eine Zone weiter nur im Editor (E3).

## PR 3 in fünf Schritten (2026-12-05)

Die Kartierung (wf_b50b4c78-a0b, nur lesend, auf main c3da2729) hat T3, T4
und T7 in fünf Schritte geteilt. 3a wird zuerst gemergt; danach ist die
Reihenfolge frei, und jeder Schritt ist für sich sicher.

- **3a — Kernregeln und Durchreichen, ohne sichtbare Änderung.**
  `cal_core::written_zone` (bisher `written_series_zone`) für jeden Termin
  und jeden Rand; `cal_core::read_zone` als eine Leseregel für alle Leser
  (leer und die 18 UTC-Namen heißen keine Zone, jeder andere Name bleibt, wie
  er gelesen wurde). Die Editoren reichen die Zonen eines gespeicherten
  Einzeltermins unverändert durch (nie umbenannt, nie kanonisiert;
  `zonesToSave`), auch die einer Serie, deren Wiederholung ausgeschaltet wird
  (F2), und die eines Termins aus einer Datei (F4). Eine Serie, deren Zone
  niemand anfasst, behält ihre eigene Endzone, beim Speichern wie beim Teilen
  („diesen und alle folgenden“). Die Einladungsdatei vergleicht die Zonen
  jedes Termins mit Uhrzeit, Beginn und Ende; ganztägige tragen keine.
- **3b — CalDAV, iCal-Abo, Datei-Import, Einladungsdatei**, dazu
  `CACHE_GENERATION` 11. Behebt den iCloud-Fall aus Live-Runde 6 (18a).
  Gebaut: Der iCal-Leser gibt jedem Termin mit Uhrzeit die Zone seines
  `DTSTART` und die seines `DTEND` (über `read_zone`; ein fehlendes Ende hat
  die des Beginns, ein Ende in `Z` keine, ganztägige keine), ein Block mit
  `RECURRENCE-ID` keine (F1; seit 4c seine eigenen, T9). Der Schreiber
  schreibt jeden Rand auf seiner eigenen Zone, mit einer `VTIMEZONE` je
  geschriebener Zone; ein Rand, dessen
  Zone sich nicht schreiben lässt, geht allein in UTC und wird protokolliert.
  Ebenso ein Rand in der zweiten Runde einer doppelten Stunde (im Herbst
  02:30 Winterzeit), den jeder Leser eine Stunde früher läse; nur der Beginn
  einer Serie behält dort seine Zone, weil ihre Regel auf ihr läuft, und ihr
  Ende rückt um dieselbe Stunde mit, damit jedes Vorkommen seine Dauer
  behält (Prüfrunde 2). Ein geändertes Vorkommen ging ohne Zone hinaus,
  beim CalDAV-Schreiben wie in der Einladungsdatei (F1; seit 4c in seinen
  eigenen Zonen, mit den fehlenden `VTIMEZONE`s, T9).
  Danach als eigener kleiner Schritt gebaut: die Zonen, die nur eine
  VTIMEZONE definiert (F5). Der iCal-Leser benennt eine solche Zone nach der
  tzdata-Zone, die ihre Uhr fährt (`ZoneDefinitions::zone_with_clock` über
  `cal_core::zone_with_clock`, die Gerätezone zuerst), beide Ränder vom Beginn
  des Termins aus. Eine Uhr, die durchweg +00:00 liest, ist keine Zone. Eine
  Uhr, die keine Zone fährt, und eine Definition, von der ein Teil nicht
  lesbar war, behalten ihren Namen wie in 3b; ein Speichern schreibt diesen
  Rand dann in UTC und protokolliert es. Der Leser fragt das System nach der
  Gerätezone nur, wenn ein Text eine solche Zone definiert; der CalDAV-Abruf
  fragt einmal je Abruf, für seine Sync-Marke. Die Sync-Marke der
  CalDAV-Termine beginnt mit `zt-{Lesart}~{Gerätezone}:`, dahinter stehen
  wie bisher `sync:` oder `ctag:`. Eine Marke mit anderer Gerätezone, anderer
  Lesart oder aus einem Build davor liest den Kalender einmal neu (auch nach
  diesem Update), so wie Exchange nach einem Umzug des Geräts neu ausgibt
  (216). Die Lesart nennt die Zonentabelle des Kerns, ihren ersten
  Vergleichstag und `READING_RULE` (bis 4c `NAMING_RULE`), aber nicht die
  tzdata-Ausgabe: Sonst läse
  jedes Update mit neuer tzdata alle CalDAV-Kalender neu. iCal-Abos lesen
  bei jedem Abruf alles und brauchen keine Marke; der Datei-Import benennt
  ebenso, und F4 behält den Namen. `CACHE_GENERATION` bleibt 11. Gemessen:
  eine Benennung kostet im Release-Build etwa 2,6 ms, 200 Einzeltermine mit
  verschiedenen Beginnen also eine halbe Sekunde beim ersten Lesen; danach
  merkt sich der Leser die Antwort je Definition, Beginn und Gerätezone.
  Zwischen einem Umzug des Geräts und dem nächsten Abruf vergleicht ein
  Speichern die alte Zeile (Berlin) mit der frischen Kopie des Servers
  (Paris): Ein Speichern ohne Änderung schreibt dann die Zone neu, und eine
  Erinnerung an einer fremden Einladung wird als Zonenänderung abgelehnt.
  Das betrifft nur Zonen, die der Server allein definiert. Dasselbe Fenster
  (T7) hat bis zum ersten Abruf nach diesem Update jede Zeile, die ein Build
  davor unter dem eigenen Namen des Servers gespeichert hat: Ein Speichern
  ohne Änderung schreibt dann diesen Rand in UTC, eine Serie wiederholt sich
  danach in UTC, wo main nichts schrieb (Prüfrunde 1 zu F5).
- **3c — Google und Microsoft 365**, in zwei PRs (G2). Kartierung und
  Bauplan: wf_15fa3cbd-1a2 (nur lesend, auf F5 40270b43).
  3c-1, gebaut: Die Regel für Windows-Zonen zieht aus `adapter-ews` in die
  Bibliothek `microsoft-zones` (G1), die Exchange und Microsoft 365 teilen,
  samt der Tabelle `windowsZones.json`, als reiner Umzug: Exchange liest wie
  vorher, sein `READ_RULE` bleibt 8. Die Regel hat eine eigene Version
  (`READ_RULE` 1), und ein Test in `adapter-ews` hält beide fest, damit eine
  Änderung der geteilten Regel auch Exchanges Zahl hebt. Neu dazu
  `read_edges`, beide Zonen eines Termins aus seinen zwei Ids: Die Endmarke
  `tzone://Microsoft/Utc` leert beide Ränder (43b); ein fehlendes oder leeres
  Ende hat die Zone des Beginns, ein Ende `UTC` oder eines, das niemand
  kennt, hat keine; wo kein Id eine Uhr nennt, fragt der Leser den Adapter
  nach dessen Definition (Exchange ab 3d, Microsoft 365 hat keine). Der neue
  Abschnitt `edges` der Tabelle hält das in 19 Zeilen fest. Was nur Exchange
  betrifft (eine Zone, die Exchange vollständig definiert, und die Lesart in
  seiner Sync-Marke), bleibt in `windows_tz.rs`.
  3c-2, gebaut: Google und Microsoft 365 lesen und schreiben die Zonen jedes
  Termins mit Uhrzeit, am Beginn und am Ende, außer bei geänderten Vorkommen
  (F1); bei Microsoft 365 trägt jedes Vorkommen einer Serie keine: Der
  Adapter liest keine Serienköpfe, die Ansichten zeigen jedes Vorkommen wie
  einen Einzeltermin, und eine gelesene Zone ginge beim Speichern,
  Verschieben und Kopieren mit. `CACHE_GENERATION` 12. Google liest jeden Rand über `read_zone` und
  schreibt jeden mit seinem Namen, die Wiederholungszeilen auf der Zone des
  Beginns; eine Ausnahme-Id ging bis 4d ohne Zone hinaus, weil die Ansicht
  einem aufgeklappten Vorkommen die Zonen seiner Serie gibt. Ein neuer Termin
  schickt die Namen in tzdatas Schreibweise; eine Zone, die tzdata nicht
  kennt, fällt bei einem Einzeltermin weg, und der Rand geht in `Etc/UTC`
  (F3), wo Google sonst das ganze Anlegen ablehnte; bei einer Serie bleibt
  sie am Beginn (E4 lehnt sie im Editor ab), und ein solches Ende geht wie
  vor 3c-2 auf der Zone des Beginns hinaus (Prüfrunde 1). Microsoft 365 liest die
  ursprünglichen Zonen über `read_edges` (T3), schreibt jeden Rand als
  Wanduhrzeit auf seiner Zone und den Wiederholungsbereich auf der Zone des
  Beginns; ein Rand in einer doppelten Stunde geht bei einem Termin ohne
  Wiederholung in UTC. Eine Antwort, die eine Windows-Id nennt, wird
  gelesen; abgelehnt galt ein gelandetes Schreiben als gescheitert, und ein
  wiederholtes Anlegen legte den Termin doppelt an. Microsofts Sync-Marke
  beginnt mit `zt-{TABLE_ID}.{READ_RULE}:` (G3), seit 2c mit
  `zt-{TABLE_ID}.{READ_RULE}.{READING_RULE}:` (H4); eine Delta-Marke aus einem
  Build davor liest den Kalender einmal neu.
- **3d — Exchange**, `READ_RULE` 9, gebaut (Bauplan nach vier Kartierungen,
  nur lesend, auf 3c-2 3597fce2; Entscheidungen D1 bis D5 unten). Der Leser
  gibt jedem Termin mit Uhrzeit die Zonen seiner zwei Ränder, jeden für sich
  über `read_edges` (T3); eine eigene Definition am Ende liest er über die
  eigene des Endes, oder über die des Beginns, wenn beide dieselbe Id tragen
  (D5). Die Gerätezone fragt er nur für eine Definition, höchstens einmal je
  Termin. Ganztägige Termine, Vorkommen und geänderte Vorkommen tragen keine,
  auch eine Ausnahme, deren eigenes Element der Adapter liest
  (`override_event`, F1; seit 4e trägt ihre Zeile die Zonen der Serie, P3).
  Die Sync-Marke nennt `READ_RULE` 9: Eine Marke mit
  8 gibt jedes gespeicherte Element neu aus, jetzt mit den Zonen der
  Einzeltermine, ohne Exchange neu zu lesen. `ITEM_PARSER` bleibt, weil der
  Parser beide Ids und beide Definitionen schon liest; `CACHE_GENERATION`
  bleibt 12.
  Anlegen schreibt jeden Rand mit seiner Id, einen Rand ohne Zone neben einem
  mit Zone als `UTC`; kennt der Server `UTC` nicht, bekommt dieser Rand die
  Zone des anderen, nur am Beginn einer Serie lehnt Aperio ab. Eine Zone, die
  Exchange nicht speichern kann, fällt bei einem Einzeltermin weg (F3) und
  lehnt bei einer Serie das Anlegen ab, am Beginn wie am Ende (98a, D4). Der
  angelegte Termin nennt die Zonen, die geschrieben wurden.
  Ändern schreibt die Zonen zuerst (240), jeden Rand mit seiner eigenen
  gespeicherten Uhr verglichen: Wechselt eine der beiden, folgen Beginn und
  Ende. Ein Zonenpaar geht ganz oder gar nicht hinaus. Ein verschobener
  Einzeltermin schickt seine Zonen mit (D3), nie über einen Rand, den
  Exchange in einer Form speichert, die Aperio nicht benennen kann. Eine
  Zone, die die Änderung wegnimmt, geht nur auf den Beweis des Hosts als
  `UTC` hinaus (D1: `Event::clear_zone` und `clear_end_zone`, gesetzt wie
  `clear_recurrence` in 280); ohne ihn behält der Rand die Zone des Servers,
  und ohne die Kopie des Servers geht dann kein Paar. Eine Serie, die Serie
  bleibt, braucht den Beweis nicht (99a). Ohne die Kopie gehen Zonen, die
  der Host als unverändert markiert hat (106), nur aus der Fassung dieses
  Geräts hinaus: mit einem verschobenen Einzeltermin (D3), mit der Regel
  einer Serie (wie eine behaltene Regel in #89) oder als Teil des Paares
  neben der anderen, geänderten Zone. Ein geändertes Vorkommen schreibt
  keine Zone. Eine Endzone, die Exchange nicht speichern kann, lehnt das
  Speichern einer Serie ab, wo sie hinausginge und der Server sie nicht schon
  hält (D4). Eine Zone, die Exchange am Beginn vollständig definiert, bleibt,
  solange jeder Rand dieselbe Uhr fährt (279, der Vergleich jetzt je Rand;
  ein Ende, das niemand lesen kann, zählt nur, solange die Änderung es
  lässt); eine Definition nur am Ende neben einem benannten Beginn ersetzt
  ein Schreiben der Zonen durch die Id. Ein Ende mit derselben Id wie der Beginn
  und ohne eigene Definition gilt auch beim Schreiben als auf der Uhr des
  Beginns gespeichert (D5). Nach seinen Zonen wird der Server
  gefragt, wenn ein neuer Termin an einem Rand eine Zone hat, und bei jedem
  Ändern eines Termins mit Uhrzeit, der kein Vorkommen ist (seit 4e auch beim
  Speichern eines geänderten Vorkommens mit Zone, das als Einzeltermin
  herausgelöst werden kann).
- **3e — Gerätekalender**, gebaut (Bauplan nach vier Kartierungen und einer
  Prüfung, nur lesend, wf_4fcb1e8a-6ba; Entscheidung A1 unten). Rust, Swift
  und Kotlin kommen zusammen, sonst löschte Android eine Endzone, die der
  Leser noch nicht liefert; das braucht einen App-Build. Die Brücken geben
  die Zonen roh weiter (`tzid`, auf Android auch `end_tzid`), und der
  Rust-Adapter liest sie über `cal_core::read_edge_zones`, dieselbe Regel wie
  Google: Ein ganztägiger Termin hat keine Zone, ein fehlendes Ende die des
  Beginns, ein Ende in `UTC` keine. Jedes Vorkommen liest wie ein
  Einzeltermin (F1), weil die Gerätekalender nur aufgeklappte Vorkommen
  liefern. Ein Schreiben schickt immer beide Zonen; `null` heißt „keine, die
  Aperio kennt“: Das iPhone lässt dann die Zone von EventKit (F6), Android
  die gespeicherte (A1), und ein neuer Android-Termin ohne Zone bekommt
  `UTC`, weil der Kalenderdienst eine verlangt. Ein neuer Termin schickt die
  Namen in tzdatas Schreibweise (seit 2b in der, die die Plattform für die
  Zone führt, wo sie ihre Liste nennt), ein geänderter so, wie sie gelesen
  wurden (3a); ein Ende ohne Zone neben einem Beginn mit Zone geht beim
  Anlegen als `UTC` hinaus, wie bei Exchange. Das iPhone setzt die Zone vor
  Beginn und Ende und nur, wenn sie sich ändert, und speichert nur die des
  Beginns; Android schreibt nur Namen, die `java.util.TimeZone` führt. Was
  die Antwort des Geräts nicht trägt, eine Zone (F3) oder einen Zeitpunkt,
  protokolliert der Rust-Adapter für beide Plattformen. Die Schlüssel stehen
  im Vertrag `shared/contracts/deviceEventZones.json`, den ein Rust-Test und
  `check-ffi-bridges.mjs` gegen beide Brücken halten, wie den Zugriffsstatus
  (187). `CACHE_GENERATION` bleibt 12, und `plugin.json` erklärte bis 4a
  weiter `time_zones: "none"` (seitdem sagt es der Kalender selbst, T8).

Entscheidungen (Toni, 2026-12-05, per Rückfrage):

- **F1 — Geänderte Vorkommen bleiben bis PR 4 ohne Zone** (Google-Ausnahmen,
  CalDAV-Blöcke mit RECURRENCE-ID, Vorkommen und Ausnahmen bei Microsoft 365,
  Exchange). Die Editoren schreiben dort weiter keine Zone; T9 und E11 kommen
  mit PR 4. Die Gerätekalender lesen sie trotzdem, weil dort jedes Vorkommen
  als Einzeltermin erscheint. (Seit 4b reichen die Editoren die Zonen eines
  Vorkommens durch, seit 4c liest und schreibt CalDAV sie und seit 4d
  Google; Exchange liest seit 4e die der Serie, sein Schreiber bleibt
  gesperrt, P3; Microsoft 365 markiert seine Vorkommen-Zeilen seit 2c,
  `zones_read_only`, H4.)
- **F2 — Eine Serie, deren Wiederholung ausgeschaltet wird, behält ihre
  Zonen** (E6 in dieser Richtung schon jetzt). Die andere Richtung, ein
  Einzeltermin wird Serie, bleibt bis Stufe 2 bei der Gerätezone.
- **F3 — Eine Zone, die der Zielkalender nicht speichern kann, fällt beim
  Speichern eines Einzeltermins weg und wird protokolliert.** Die Ablehnung
  nach E4 kommt mit Stufe 2 (T10), mit Sätzen ohne „Serie“.
- **F4 — Kopieren, Duplizieren, Verschieben und Import nehmen die Zone eines
  Einzeltermins mit**, auch der Import über den Editor (136a).
- **F5 — Zonen, die nur eine VTIMEZONE definiert** (etwa Outlooks
  „Customized Time Zone“), bekommen ihren Namen wie bei Exchange (279): die
  Gerätezone zuerst, wenn ihre Uhr passt. Die Gerätezone geht deshalb in die
  Sync-Marke von CalDAV ein, damit ein gereistes Gerät neu liest.
- **F6 — iPhone: Ein Termin mit Uhrzeit ohne eigene Zone lässt die Zone von
  EventKit unangetastet.** Ein geänderter Termin behält seine, ein neuer
  bekommt die Vorgabe von Apple.
- **F7 — Die Live-Runde nach Stufe 1** umfasst die Liste im Stufenplan, die
  Gerätekalender und diese ungemessenen Punkte:
  - Microsoft 365: Ändert ein PATCH `originalStartTimeZone`? Welche Namen
    kommen zurück, und lehnt Graph Namen wie `Etc/GMT+11` ab?
  - Microsoft 365, aus 3c-2: Tragen die Zeilen von `calendarView` und
    `calendarView/delta` (erstes Lesen wie Folgelesen) `originalStartTimeZone`,
    `originalEndTimeZone`, `type` und `seriesMasterId`? Was tragen Antworten
    auf POST und PATCH in `start.timeZone` und in `original*`? Nimmt Graph
    `Europe/Kyiv`, `America/Coyhaique` und Links wie `US/Eastern`? Wie liest
    Exchange hinter Graph eine Wanduhrzeit in der doppelten Stunde? Was
    stehen in `original*` für Termine, die Aperio früher als `UTC` schrieb?
    Kommt ein Ende `UTC` neben einem Beginn mit Zone als 43b-Marke zurück
    (dann leert das nächste Lesen auch den Beginn; dieselbe Frage an
    Exchange in 3d)? Heißt eine eigene Zone `tzone://Microsoft/Custom` oder
    `Customized Time Zone`? Bleibt eine eigene Endzone beim Anlegen und beim
    PATCH? Benachrichtigt eine reine Zonenänderung die Gäste?
  - Google, aus 3c-2: Tragen Einzeltermine aus Googles eigenen Apps
    `start.timeZone` und `end.timeZone`? Speichert Google Namen wörtlich,
    oder gleicht es Links und Schreibweise an? Nimmt es `Etc/GMT+11` und
    neue Zonen wie `America/Coyhaique`? Auf welcher Zone wiederholt sich
    eine Serie mit verschiedenen Zonen an Beginn und Ende, und bleibt die
    Dauer über eine Umstellung? Benachrichtigt ein PATCH, der nur die Zone
    des Endes ändert, die Gäste (E14)? Behält eine Ausnahme ihre eigene
    Zone, wenn Aperio sie mit `Etc/UTC` schreibt?
  - Exchange: Behält ein Einzeltermin seine Zone, wenn Aperio ihn ohne Zone
    speichert (D3)? Verwirft eine reine Änderung von `EndTimeZone` an einer
    Serie ihre Ausnahmen (L6)? Wie sieht `invitation_request` für
    Einzeltermine aus (L7)?
  - Exchange, aus 3d (das Testprogramm `ews-zones` baut noch gegen main und
    braucht Modi für Einzeltermine, Paare und Endzonen):
    - L-a: Tragen die Zeilen von `SyncFolderItems` für Einzeltermine mit
      Uhrzeit beide Ids und ihre Definitionen? Wenn nicht, lesen
      Einzeltermine aus dem Zwischenspeicher keine Zone, was dank D1 sicher
      ist; dann führte die Anreicherung die Zonen zusammen (`ITEM_PARSER` 9).
    - L-b: Was melden Einzeltermine, die Aperio ohne Zone angelegt hat?
      Greenwich mit der Endmarke liest als keine, Greenwich an beiden
      Rändern als Abidjan.
    - L-c: Kommt `EndTimeZone Id="UTC"` neben einem Beginn mit Zone als `UTC`
      zurück oder als 43b-Marke, die dann auch den Beginn leert?
    - L-d: Ein Flug (W. Europe nach Eastern): Bleiben beide Ids und die
      Zeiten der Kalenderansicht?
    - L-e: Eine reine Zonenänderung an einem Einzeltermin, Zone zuerst, dann
      Beginn und Ende: Bleibt der Zeitpunkt?
    - L-f: Ein bewiesenes Entfernen als `UTC` an beiden Rändern: Was
      speichert Exchange, und bleiben die Zeitpunkte?
    - L-g: Ein `EndTimeZone` allein; ändert ein `StartTimeZone` allein das
      Ende?
    - L-h: Ein kurzer Termin, der in einem Update auf weit auseinander
      liegende Zonen wechselt (kurz Ende vor Beginn?).
    - L-i: Eine eigene Zone aus Outlook oder vom iPhone: Trägt
      `EndTimeZone` eine eigene Definition (D5)?
    - L-j: Benachrichtigt eine reine Zonenänderung an einer Besprechung die
      Gäste (E14)?
    - L-k: Server ohne `UTC` in ihrer Liste, Kerio und Zimbra.
    - L-m: Wie lange das erste Lesen braucht, um Einzeltermine mit eigener
      Zone zu benennen.
  - Exchange, aus 4e:
    - L-n: Eine Ausnahme, die Aperio über ein Nachbarvorkommen hinaus
      verschiebt, wird als Einzeltermin herausgelöst: Zeigt Outlook ihn in
      der Zone der Serie, an beiden Rändern?
    - L-o: Eine Ausnahme, die an Ort und Stelle verschoben wird, bekommt keine
      Zone mit (P3): Behält Exchange ihre Zone, oder setzt es sie auf UTC?
      Aperio sähe das nicht, weil ihre Zeile die Zonen der Serie liest.
  - iPhone: Welche Zone gibt EventKit einem neuen Termin ohne Zone
    (Systemzone, Zeitzonen-Override oder schwebend)?
  - iPhone, aus 3e: Behält ein bestehender Termin seinen Zeitpunkt, wenn
    Aperio die Zone vor den Zeiten setzt? Ändert ein Speichern nur des
    Titels nichts an der Zone, und bleibt ein schwebender Termin schwebend?
    Welche Zone meldet EventKit für einen ganztägigen Termin, und welche
    bekommt ein ganztägiger, der in Aperio Uhrzeiten bekommt? Ein Flug,
    kopiert oder verschoben in einen iPhone-Kalender, landet auf der Zone
    des Beginns, mit Protokollzeile. Gibt EventKit die Id so zurück, wie sie
    geschrieben wurde (Schreibweise, Links)? Wahlweise: Kommt eine Zone, die
    über EventKit in einen iCloud-Kalender geht, als `DTSTART;TZID` und
    `DTEND;TZID` an?
  - Android: Bleibt eine eigene Endzone erhalten (ein Flug aus Google
    Kalender, nach dem Speichern in Aperio und dem nächsten Google-Sync)?
  - Android, aus 3e, vor dem Release: Nimmt die Instances-Abfrage
    `EVENT_TIMEZONE` und `EVENT_END_TIMEZONE`? Behält ein mit Google
    synchronisierter Termin in Berlin nach einem Speichern nur des Titels
    seine Zone? Was speichern die Sync-Adapter von Google und Samsung in
    `EVENT_END_TIMEZONE`, und bleibt ein Ende, das Aperio danach füllt, bei
    Google gleich? Behält ein Ändern ohne `EVENT_TIMEZONE` (eine Zeile ohne
    Zone in Aperio) Zone und Zeitpunkt, beim Einzeltermin wie bei der
    Grundzeile einer Serie? Liegt ein neuer Aperio-Termin ohne Zone in UTC
    (Beginn `UTC`, Ende leer)? Was geschieht beim Ändern eines Vorkommens einer Serie (siehe
    TODO; vermutlich lehnt der Kalenderdienst `DTEND` neben `DURATION` ab,
    und das Speichern scheitert)? Und ganztägig, angelegt auf einem Handy in
    Berlin und gelesen in New York: derselbe Tag?

Ergebnisse der Live-Runde F7 bei Exchange (Exchange 2019, 15.2.2562; das
Testprogramm `ews-zones` in den Modi `f7` bis `f7d`, Läufe 080806, 093100,
103826 und 104547 am 7. Dezember 2026, Tonis Konto, jede Prüfung bestanden).
Die Schritte heißen nach ihrem Modus: Z und S in `f7`, B und V3 in `f7b`, C
in `f7c`, D in `f7d` (hier „f7d-D1“ bis „f7d-D3“, damit sie nicht mit den
Entscheidungen D1 bis D5 verwechselt werden). L3a, L3b, M3 und M6 (Live-Test
Zone), P1 und P2 (Runde 6), U1 bis U3 (Runde 8) und V1, V2 der Runde 9 sind
ältere Runden in DESIGN-series-time-zone.md. Offen bleiben die übrigen Punkte der Liste oben (Microsoft 365,
Google, iPhone, Android) und aus dem Stufenplan die Messungen bei iCloud und
die Fragen zu Einladungen.

- **L-a:** Die Zeilen von `SyncFolderItems` tragen beide Ids mit ihren
  Definitionen. Schon das erste Lesen nennt die Zonen.
- **L-b:** Ein Einzeltermin, den Aperio ohne Zone anlegt, steht an beiden
  Rändern auf `tzone://Microsoft/Utc` und liest als keine Zone (T2).
- **L-c:** Ein Ende `UTC` neben einem Beginn mit Zone kommt als `UTC` zurück,
  nicht als 43b-Marke, und der Beginn bleibt. Die Regel für die Endmarke
  bleibt, wie sie ist.
- **L-d:** Ein Flug behält beide Ids und die Zeiten der Kalenderansicht.
- **L-e (240):** Zonen zuerst, dann Beginn und Ende: Der Zeitpunkt bleibt.
- **L-f:** Ein bewiesenes Entfernen speichert `UTC` an beiden Rändern; die
  Zeitpunkte bleiben.
- **L-g:** Exchange nimmt eine Zone allein an und behält dabei die
  Wanduhrzeit ihres Randes: Der Rand rückt um den Unterschied der Zonen
  (B1a nur das Ende, B1b nur der Beginn, das Ende bleibt). Dieselbe Uhr unter
  einer anderen Id verschiebt nichts (B1c). Deshalb folgen Beginn und Ende
  jedem Paar, das eine Uhr wechselt, in derselben Anfrage (Test
  `a_pair_that_moves_a_clock_always_brings_the_slot_after_it`).
- **L-h:** Exchange lehnt ein Ändern nur ab, wenn nach dem ganzen Ändern das
  Ende vor dem Beginn läge (`ErrorItemSavePropertyError`, `MessageXml` nennt
  `calendar:End`; Z7, S1); ein Zwischenstand zählt nicht (B2, B3). Bei der
  Ablehnung speichert es nichts: Im SOAP-Protokoll des Laufs 080806 hat das
  Element nach der Ablehnung denselben ChangeKey wie davor (Z7, S1). Aperio
  zählt den Code seither zu den Ablehnungen des Servers
  (`REFUSED_WRITE_CODES`).
- **D3:** Ein Einzeltermin mit Uhrzeit behält seine Zone, wenn er ohne Zone
  verschoben wird (Z9), und Aperios Verschieben mit den Zonen hält Zone und
  Zeit (Z9, zweite Hälfte). Ein unverändertes Paar ergibt nicht einmal einen
  neuen ChangeKey (B10, SOAP-Protokoll des Laufs 093100). D3 bleibt.
- **L-i und D5:** Im Standardkalender (175 Termine mit Uhrzeit) trägt jedes
  Ende eine eigene Definition; D5 greift dort nie. Kein Termin mit Uhrzeit
  hat zwei verschiedene Uhren. Die Zonen: W. Europe 144, die Id
  `Europe/Berlin` 18, ein Beginn mit leerer Id 6 (davon gezeigt 4, jeder nur
  als Name `Europe/Berlin`: die Form der Termine aus Einladungen, siehe
  „Serien aus Einladungen“), `tzone://Microsoft/Utc` 5,
  `Customized Time Zone` 2. Eine davon liest als keine Zone, weil ihre
  Sommerzeit am vierten Sonntag im Oktober endet: richtig, nicht geraten.
  Ob ein Termin eine Serie ist, liest dieser Durchgang nicht.
- **L-k:** Tonis Server listet `UTC` (143 Zonen). Kerio und Zimbra bleiben
  ungemessen.
- **L-m:** Das erste Lesen dauerte 9,8 Sekunden, mit 4 Anfragen für 197
  Zeilen.
- **L-n:** Ein herausgelöstes Vorkommen steht an beiden Rändern in der Zone
  der Serie (S3).
- **L-o und E11:** Exchange nimmt eine Zone an einem Vorkommen mit `NoError`
  an und verwirft sie still; das Vorkommen zeigt die Zone der Serie, auch
  nach einem Verschieben durch Aperio (S2, B11). E11 und die Entscheidung P3
  stimmen.
- **L6, die Regel für Ausnahmen:** Exchange verwirft die geänderten und
  gelöschten Vorkommen einer Serie, wenn sich die Uhrzeit ihres Beginns auf
  der Zone des Beginns, ihre Dauer oder ihr Muster ändert (L3a, L3b, M3, M6,
  P1, P2; B4: ein `EndTimeZone` allein verschob das Ende um drei Stunden und
  machte jedes Vorkommen vier Stunden lang). Es behält sie, wenn Aperio nur
  die Endzone wechselt und Beginn und Ende dazu zu denselben Zeitpunkten neu
  schreibt (B8, Aperios Anfrage; ohne eine andere Zone schrieb kein Schritt
  sie neu), bei einer anderen Endzone mit dem Ende zum selben Zeitpunkt (B5,
  B6), bei derselben Uhr unter einer anderen Id (B7), bei einem Paar mit der
  Regel ohne Beginn und Ende (B9) und bei einer neuen Anzahl (C4, C5,
  f7d-D1, f7d-D2; ein neues Ende der Serie allein maßen schon Runde 8, U1
  bis U3, und Runde 9, V1, V2). Ein Wechsel nur der Endzone durch Aperio behält
  sie auch, wenn das Ende östlich des Beginns liegt, ein Vorkommen
  verschoben ist und die Serie über eine Zeitumstellung läuft (C1, C2), wenn
  Aperio dem Ende die Zone nimmt (C3), zusammen mit einer neuen Anzahl (C4)
  und neben einem Beginn, dessen Zone nur ein Name war (f7d-D3). Jedes Mal
  standen vorher beide Ränder auf einer benannten Zone (Eastern; der Name
  und die Id `Europe/Berlin`), das Ende unter einer eigenen Id. Die Vorkommen behalten dabei ihre Dauer, auch nach der
  Umstellung (C1), so wie Aperio rechnet (Kopf dieses Entwurfs).
- **Serien aus Einladungen (der Beginn nur als Name):** Über EWS mit
  Zonenelementen angelegt, verwirft Exchange den Namen (C5); als
  iCalendar-Datei angelegt (`MimeContent`), entsteht genau die Form der
  eingeladenen Termine (`f7d`). Ihre Felder `StartTimeZoneId` und
  `EndTimeZoneId` sagen dort `tzone://Microsoft/Utc`; die Zone steht nur in
  den Elementen, und nur diese liest Aperio. Bei einer neuen Anzahl schreibt
  Aperio „W. Europe Standard Time“ über beide Zonen und die Regel, ohne zu
  fragen: Die Ausnahmen bleiben, und nach der Umstellung bleibt die Serie um
  10:00 (f7d-D1); ebenso mit der Regel allein (f7d-D2). Eine Serie, deren
  Beginn Exchange nur definiert (232), behält bei einer neuen Anzahl ihre
  Zonen und bekommt nur die Regel; auch dort bleiben die Ausnahmen (C5).

Folgen, gebaut mit den Ergebnissen:

- Wechselt an einer Serie nur die Uhr des Endes, fragt Aperio nicht mehr
  vorher. Die Zonen und danach Beginn und Ende gehen zu ihren Zeitpunkten
  hinaus. Wechselt die Uhr des Beginns, bleibt die Frage (245).
- Ohne Rückfrage festgelegt (Toni kann es ändern): Das gilt nur, wo Exchange
  beide Ränder unter einer Zone speichert, die Aperio benennen kann und die
  nicht UTC ist, und das Ende unter einer eigenen Id; von dort aus ist
  gemessen. Steht ein Rand in einer Form, die Aperio nicht lesen kann oder
  die Exchange nur definiert, oder als UTC (unter jedem Namen, den tzdata UTC
  gibt, oder unter der 43b-Marke), oder hat das Ende keine eigene Zone und
  liest als die des Beginns, fragt Aperio weiter. In Tonis Standardkalender
  steht keine dieser Formen neben einem benannten Rand (V3).
- `ErrorItemSavePropertyError` gilt als Ablehnung des Servers (L-h).
- Die Hilfeseite sagt, dass ein einzeln geänderter Termin bei Exchange immer
  die Zone seiner Serie hat (L-o).

Weiter ungemessen und hingenommen: L-j (Gäste), L-k bei Kerio und Zimbra, L7
(Stufe 3), andere Kalenderordner als der Standardkalender (V3); eine Serie,
deren Beginn Exchange nur definiert und die eine Id statt der Definition
bekommt (279), und jede andere gespeicherte Form, an der nur die Endzone
wechselt: ein Rand als UTC (unter jedem Namen dafür oder der 43b-Marke) oder in
einer unlesbaren Form, ein Ende ohne eigene Zone (Aperio fragt dort weiter; als
Messung dafür: je eine Serie mit einem geänderten und einem gelöschten
Vorkommen); ein neues Ende der Serie zusammen mit einem Wechsel nur der
Endzone ist abgeleitet aus C4 und den Runden 8 und 9 (Aperio fragt dort
nicht).

Entscheidungen zu 3c (Toni, 2026-12-05, per Rückfrage, alle nach
Empfehlung):

- **G1 — Die Regel für Windows-Zonen liegt in einer eigenen kleinen
  Bibliothek** (`crates/microsoft-zones`), die Exchange und Microsoft 365
  teilen, so wie CalDAV, iCal und Exchange sich `ical-mapping` teilen. Nicht
  im Kern (Anbieter-Detail), keine Abhängigkeit zwischen Adaptern, keine
  Kopie.
- **G2 — 3c kommt in zwei PRs:** erst der reine Umzug der Regel (kein
  Neulesen), dann Google und Microsoft 365 zusammen mit einem einzigen
  Neulesen (`CACHE_GENERATION` 12).
- **G3 — Microsofts Sync-Marke nennt Tabelle und Regel**
  (`zt-{TABLE_ID}.{READ_RULE}:`), wie CalDAV seit F5 und Exchange seit
  Stufe 4: Ändert sich eine der beiden, liest nur Microsoft 365 jeden
  Kalender einmal neu, statt dass alle Konten über `CACHE_GENERATION` neu
  lesen.

Ohne Rückfrage festgelegt (die Kartierung schlug es vor; Toni kann es
ändern): Ein fehlendes Ende hat die Zone des Beginns. Ganztägige Termine
tragen bei keinem Anbieter eine Zone, auch nicht bei Exchange. Exchange
schreibt für einen Rand ohne Zone ausdrücklich `UTC` und entfernt die Zone
eines Einzeltermins (99a) nur, wenn die Entfernung bewiesen ist (gleiches
ETag). Microsoft 365 liest immer `original*`, schreibt tzdata-Namen und liest
eigene Zonen als keine. Google schreibt Namen so, wie sie gelesen wurden.
Android schreibt einen neuen Termin ohne Zone als `UTC` (T4); einen Namen, den
Android nicht kennt, ersetzt es bei einem neuen Termin durch UTC und lässt beim
Ändern die gespeicherte Zone stehen (A1, seit 3e); das iPhone lässt seine
stehen, beide mit Protokollzeile.

Zu 3c-2 ebenso ohne Rückfrage festgelegt (der Bauplan schlug es vor; Toni
kann es ändern):
- Google liest jeden Rand über `read_zone`; ein fehlendes oder leeres Ende
  hat die Zone des Beginns, ein Ende in einem UTC-Namen keine. Eine Zeile mit
  `recurringEventId`, aber ohne `originalStartTime`, behält ihre eigene Id
  und liest wie ein Einzeltermin.
- Google bekommt immer ein `timeZone`, `Etc/UTC` wo ein Rand keine Zone hat
  (T4), und den Zeitpunkt genau in UTC; darum braucht Google keine Regel für
  die doppelte Stunde. Ein Update schreibt die Namen, wie sie gelesen wurden;
  nur ein neuer Termin schickt sie in tzdatas Schreibweise. Das Ende einer
  neuen Serie in einer Zone, die tzdata nicht kennt, geht auf der Zone des
  Beginns hinaus, mit Protokollzeile.
- Microsoft 365 liest `original*` als Paar und fällt nur ohne ursprüngliche
  Startzone auf `start`/`end` zurück; Namen kommen in tzdatas kanonischer
  Schreibweise. Das Ende einer Serie liest es auf der Zone des Beginns, und
  `to_utc` liest eine Windows-Id über die geteilte Regel.
- Microsoft 365 schreibt jeden Rand mit tzdata-Namen; eine Zone, die sich
  nicht schreiben lässt, geht in UTC, mit Protokollzeile (F3). Die Regel für
  die doppelte Stunde gilt nur für Termine ohne Wiederholung; eine Serie
  schreibt wie bisher. Ein Vorkommen bekommt beim Schreiben keine eigene
  Sperre: Der Leser gibt ihm keine Zone, und eine aufgeklappte Serie gibt es
  bei Microsoft 365 nicht.
- Die Kalender-Angaben blieben unverändert (kein `time_zones` im Manifest;
  seit 4a stehen sie am Kalender, T8); ein Hinweis für Nutzer kommt erst
  nach 3e (gekommen mit 4e: „Ein Termin zeigt nach dem Speichern in Aperio
  die Zeitzone UTC“ in der Fehlersuche).

Entscheidungen zu 3d (Toni, 2026-12-06, per Rückfrage):

- **D1 — Ein neues Signal im Kern beweist das Entfernen einer Zone.**
  `cal_core::event_diff::clears_zones` setzt in `guard_update`
  `Event::clear_zone` und `clear_end_zone`, so wie `clear_recurrence` (280):
  dieselbe bekannte ETag wie die Kopie, aus der die Änderung stammt, kein
  Vorkommen, kein ganztägiger Termin, und die Kopie trug an diesem Rand eine
  Zone. Das beweist ein Entfernen auch gleich nach dem eigenen Speichern. Die
  Felder werden nie gespeichert und nie synchronisiert (`as_read` leert sie).
  Exchange schreibt das Entfernen der Zone eines Einzeltermins nur mit
  diesem Signal, denn eine Zeile von vor dem Neulesen trägt keine Zone (und
  Exchange prüfte den ChangeKey damals nicht; seit Stufe 6-2b in
  `DESIGN-write-operations.md` tut es das).
- **D2 — Die zwei Fenster vor dem ersten Neulesen werden hingenommen** und in
  T7 beschrieben (W1, W2), wie bei Google in 3c-2 (Empfehlung).
- **D3 — Ein verschobener Einzeltermin schickt seine Zonen mit**, als
  Versicherung wie bei Serien (Empfehlung). Gemessen ist, dass Exchange einen
  ganztägigen Einzeltermin auf `tzone://Microsoft/Utc` umschreibt, wenn Beginn
  und Ende ohne Zone kommen (DESIGN-series-time-zone.md, Runde 3). Ein
  Termin mit Uhrzeit behält seine Zone, und die Versicherung schadet nicht
  (F7, Z9, B10).
- **D4 — Eine Endzone, die Exchange nicht speichern kann, lehnt das
  Speichern einer Serie ab**, wie 98a am Beginn: beim Anlegen immer, beim
  Ändern nur, wo die Zone hinausginge und der Server sie nicht schon hält.
  Empfohlen war, das Ende auf die Zone des Beginns zu setzen.
- **D5 — Ein Ende mit derselben Id wie der Beginn, aber ohne eigene
  Definition, liest die Definition des Beginns** (Empfehlung). Im
  Standardkalender trägt jedes Ende eine eigene; D5 greift dort nie (F7,
  L-i).

Zu 3d ebenso ohne Rückfrage festgelegt (der Bauplan schlug es vor; Toni kann
es ändern):
- Nur Exchanges `READ_RULE` steigt, auf 9, und der Test hält `(1, 9)` fest;
  `microsoft_zones::READ_RULE` bleibt 1, `ITEM_PARSER` 8 und
  `CACHE_GENERATION` 12. Die Kalender-Angaben blieben, wie sie waren; T8 kam
  mit 4a.
- Beide Ränder werden vom Beginn des Termins aus benannt, die Gerätezone
  zuerst. Regel, Enddatum und erster Tag einer Serie bleiben auf der Zone des
  Beginns.
- Das Ende einer Serie wird entfernt wie ihr Beginn (99a): mit der Kopie des
  Servers, ohne Beweis. Den Beweis braucht ein Einzeltermin, auch einer, der
  Serie wird, und eine Serie, die Einzeltermin wird.
- Ein Zonenpaar geht ganz oder gar nicht: Hält der Server einen Rand in
  seiner eigenen Form (eine Id, die er nicht listet, eine Definition, ein
  Name, den nur tzdata kennt) und kann Aperio dort nichts schreiben, bleibt
  das Paar, wie der Server es hält, mit einer Protokollzeile auf
  Debug-Ebene. Ein Paar, das dem des Servers gleicht, geht nur als
  Versicherung (D3) oder mit der Regel einer Serie hinaus.
- Ohne die Kopie des Servers nimmt ein Schreiben eine Zone nur auf den
  Beweis des Hosts weg (dann `UTC`, an einem Rand wie an beiden); ein Rand,
  den die Änderung ohne Beweis leert, gilt als unbekannt, und kein Paar geht
  hinaus. Zonen, die der Host als unverändert markiert hat (106), gehen ohne
  Kopie nur aus der Fassung dieses Geräts hinaus: mit einem verschobenen
  Einzeltermin (D3), mit der Regel einer Serie (wie eine behaltene Regel in
  #89) oder als Teil des Paares neben der anderen, geänderten Zone.
- Lässt die Änderung beide Zonen unverändert und nimmt eine Regeländerung
  die Zone des Beginns aus der Änderung mit, während der Server inzwischen
  einen anderen Beginn hält, kommt auch das Ende aus der Änderung: Ein Ende
  aus der Kopie des Servers daneben mischte zwei Fassungen. Neben dem Beginn
  des Servers bleibt sein Ende, auch wo die Zeile dieses Geräts ein anderes
  trägt (eine Zeile von vor `READ_RULE` 9).
- Die Versicherung schreibt nur, wo jeder Rand eine Zone hat oder als UTC
  gespeichert ist.
- Kennt der Server `UTC` nicht: Der Beginn einer Serie lehnt ab (99a); das
  Ende einer Serie und ein Rand eines Einzeltermins behalten beim Ändern die
  Zone des Servers, sonst nehmen sie die Id des anderen Randes, mit
  Protokollzeile.
- Einen Rand eines Einzeltermins, den Exchange nicht speichern kann, lässt
  das Anlegen weg (F3); beim Ändern bleibt dort die Zone des Servers, `UTC`,
  wo der Server den Rand so speichert, und das ganze Paar, wie es ist, wo er
  ihn in einer Form speichert, die Aperio nicht benennen kann. Beides mit
  Protokollzeile.
- Anlegen behält die Reihenfolge des Schemas (die Zonen nach `Recurrence`);
  Ändern schreibt beide Zonen zuerst. Wechselt nur die Uhr des Endes, zählte
  das als Neuschreiben, das vor dem Verlust von Vorkommen fragt, bis L6
  gemessen war. Seit F7 fragt Aperio dort nicht mehr: Exchange behält die
  Vorkommen (B8, C1 bis C4, f7d-D3). Steht ein Rand als UTC (unter jedem
  Namen dafür oder der 43b-Marke) oder in einer Form, die Aperio nicht
  benennen kann oder die Exchange nur definiert, oder hat das Ende keine
  eigene Zone, fragt es weiter (ungemessen).
- `keeps_its_definition` vergleicht jeden Rand für sich (279), greift aber
  wie bisher nur, wo Exchange den Beginn vollständig definiert. Ein Ende, das
  niemand lesen kann, zählt dort nur als dieselbe Uhr, solange die Änderung
  es lässt, wie der Server es liest: Eine Regeländerung schreibt dann keine
  Zone (245), ein Ende, das jemand geändert hat, geht hinaus.
- D5 gilt auch für die Zonen, in denen Exchange die Ränder speichert
  (`StoredZones`), mit derselben Regel wie beim Lesen; ebenso ein Ende mit
  leerer Id und ohne Definition, das beim Lesen schon die Zone des Beginns
  hat.
- Ein Ändern gibt die Zonen der Änderung zurück, nicht die, die der Server
  behält (etwa an einem Rand, den Exchange nicht speichern kann). Bis zum
  nächsten Abruf zeigt die Zeile sie; ein Entfernen daraus nimmt die Zone
  weg, die der Server hält.
- Ein geändertes Vorkommen hat zwei Sperren: den Leser (die Art des Elements,
  dazu `override_event`) und den Schreiber (kein Zonenpaar für ein Vorkommen
  oder eine Ausnahme). Seit 4e gibt `override_event` der Zeile die Zonen der
  Serie; die Sperre nach der Art des Elements bleibt (rohe `O:`- und `E:`-Ids
  zielen beim Schreiben auf die Serie), und gegen eine Zone an der Ausnahme
  steht nur noch der Schreiber (P3).
- Die geteilte Regel für die Endmarke (43b) bleibt: Ein Ende `UTC` kommt
  bei Exchange als `UTC` zurück, nicht als Marke (F7, L-c).

Entscheidung zu 3e (Toni, 2026-12-06, per Rückfrage):

- **A1 — Ein Gerätekalender nimmt ohne Beweis nie eine Zone weg**, wie das
  iPhone (F6) und Exchange (D1) (Empfehlung). Gerätetermine tragen kein
  Versionskennzeichen (`etag` bleibt leer), also kann der Host nie beweisen,
  dass jemand eine Zone entfernt hat. Android behält beim Ändern die Zone,
  die es speichert, wo Aperio keine schickt oder eine, die Android nicht
  führt; nur ein neuer Termin bekommt dort `UTC`. So setzen eine Zeile von
  vor 3e, ein Speichern mit eingeschalteter Wiederholung (`time_zones:
  "none"` nennt dann keine Zone) und das Ändern eines Vorkommens eine Serie
  nicht mehr auf UTC. Der Preis: Ab Stufe 2 kann „Keine eigene Zeitzone“
  auf keinem der beiden Handys eine Zone entfernen, bis es für Gerätezeilen
  einen Beweis gibt (ein Versionskennzeichen, etwa `lastModifiedDate` auf
  dem iPhone oder ein Fingerabdruck der Zeile auf Android, oder eine Angabe
  nach T8). Das ersetzt für geänderte Termine die Festlegung vom
  5. Dezember, dass Android einen unbekannten Namen durch UTC ersetzt.

Zu 3e ebenso ohne Rückfrage festgelegt (der Bauplan schlug es vor; Toni
kann es ändern):
- Die Schlüssel heißen `tzid` und `end_tzid` und tragen die Namen roh; die
  Regel läuft nur in Rust. Das iPhone schickt kein Ende.
- `cal_core::read_edge_zones` ist neu und gilt für Anbieter, die einfache
  Namen schicken; Google nutzt sie jetzt auch, ohne Änderung im Verhalten.
  Exchange, Microsoft 365 und iCalendar-Dateien behalten ihre eigenen
  Regeln.
- Ein Name, den der Kern als UTC liest, geht als `null` hinaus, ebenso jede
  Zone eines ganztägigen Termins; nur das Ende beim Anlegen geht als `UTC`
  hinaus (nächster Punkt).
- Ein neuer Termin schickt die Namen in tzdatas Schreibweise
  (`tzdata_spelling`; ein Link bleibt ein Link, einen unbekannten Namen
  entscheidet das Gerät, F3); ein geänderter schickt sie wie gelesen. Ein
  Ende ohne Zone neben einem Beginn mit Zone geht beim Anlegen als `UTC`
  hinaus, entschieden in Rust; Android gibt einem neuen Termin außerdem
  `UTC` am Ende, wo es neben einem Beginn, den es führt, den Namen des Endes
  nicht führt (unten).
- Das Protokoll für eine nicht gespeicherte Zone (F3) und für einen
  verschobenen Zeitpunkt schreibt der Rust-Adapter nach der Antwort des
  Geräts, für beide Plattformen; es lehnt nichts ab. Ein Name, der unter
  einem anderen Namen derselben Zone zurückkommt, gilt als gespeichert.
- iPhone: Ein Name, den Foundation nicht kennt, lässt die Zone von EventKit
  stehen; so ist „das iPhone lässt seine stehen“ (oben) gemeint, denn den Namen
  selbst kann EventKit nicht speichern. Nie wird `nil` gesetzt.
- Zwei verschiedene Zonen an einem iPhone-Termin (nur über Kopieren,
  Verschieben oder Import, F4): Die des Beginns wird gespeichert, das Ende
  protokolliert (F3); E4 lehnt erst mit Stufe 2 ab (T10, `end_zone` aus T8).
- Android: Ganztägig bleibt `EVENT_TIMEZONE = UTC`, wie der Kalenderdienst
  verlangt, und `EVENT_END_TIMEZONE` wird geleert, weil ein ganztägiger
  Termin keine Zone hat. Namen prüft Android mit
  `java.util.TimeZone.getAvailableIDs()`, genau wie geschrieben, ohne zu
  kürzen (die Regel läuft in Rust). Ein neuer Termin ohne einen Beginn,
  dessen Zone Android führt, bekommt dort `UTC`, wie der Kalenderdienst
  verlangt. Neben einem Beginn, den Android führt, bekommt auch ein Ende ohne
  eine solche Zone `UTC`, denn leer gelassen läse es sich als Zone des
  Beginns; sonst bleibt das Ende leer und liest sich wie vor 3e als Zone des
  Beginns.
- Android liest die Zonen aus der Instances-Abfrage. Lehnt der
  Kalenderdienst die zwei Spalten ab (ungemessen; eine Projektionstabelle
  mit `IllegalArgumentException`, SQLite selbst mit `SQLiteException`),
  liest es ohne sie weiter, mit einer Zeile im Logcat: ein Kalender ohne Zonen statt eines
  Kalenders, der nicht liest. Auch die Antwort auf ein Schreiben
  (`readEventById`) trägt die Zonen, weil der Host sie behält.
- Eine Android-Zeile ohne Endzone liest als Zone des Beginns; das nächste
  Speichern schreibt diese Zone dann auch in `EVENT_END_TIMEZONE`. Das
  ändert die Zeile, nicht ihre Zeit.
- Die Kalender-Angaben (`time_zones`, `end_zone`, `occurrence_zone`) warteten
  auf PR 4. Mit 4a kommt `end_zone` je Plattform aus der Kalenderliste der
  Brücke, nicht aus `plugin.json`, das iPhone und Android teilen; die
  speicherbaren Zonen sind bis Stufe 2 „alle“ (P2).
- Der UniFFI-Trait und seine Doc-Kommentare bleiben unverändert (die Brücke
  reicht JSON).

Zu F5 ebenso ohne Rückfrage festgelegt: Die Sync-Marke nennt die Lesart ohne
tzdata-Ausgabe. Eine Uhr, die keine Zone fährt, und eine nur teilweise
lesbare Definition behalten ihren Namen. Beide Ränder werden vom Beginn des
Termins aus benannt. Beim Speichern ersetzt der benannte Name samt Aperios
VTIMEZONE den eigenen Namen des Servers (anders als bei Exchange, das eine
Definition behält, solange ihre Uhr gleich bleibt). iCal-Abos und der
Datei-Import nehmen die Gerätezone ebenso zuerst. Kein Neubau über
`CACHE_GENERATION`. Ein Vorkommen einer solchen Serie lässt sich nicht zum
ersten Mal einzeln ändern, solange ihr Kopf beim Server noch die eigene Zone
trägt; ein schon geändertes lässt sich weiter ändern. Die Lesefehler der
VTIMEZONE-Definitionen bleiben, wie sie sind. Beides steht in der TODO.

## PR 4 in fünf Schritten (2026-12-06)

Die Kartierung (wf_6738a4e6-f00, nur lesend, auf
`feat/event-zone-device-calendar` 0018c9ea, also main fb50b5a6 mit 3e) hat
T8 und T9 in fünf Schritte geteilt:

- **4a — die Angaben am Kalender (T8).** Rust, TypeScript, Swift und Kotlin;
  braucht einen App-Build.
- **4b — Vorkommen und herausgelöste Termine in den Editoren (T9, E6).**
  TypeScript, kein neuer Leser; gebaut wie 3a. Die Regel steht einmal in
  `shared`, neben `zonesToSave`: Ein aufgeklapptes Vorkommen hat die Zonen
  seiner Serie, ein schon geändertes seine eigenen, ein ganztägiges keine.
  Gebaut kam eine Zeile Rust dazu: Der CalDAV-Schreiber nahm die Zonen eines
  Vorkommens vor seinem Vergleich heraus (siehe „4b ist gebaut“; bis 4c, das
  es zurücknahm).
- **4c — CalDAV, iCloud, iCal-Abo, Datei-Import und Einladungsdatei** lesen
  und schreiben die Zonen geänderter Vorkommen; jede `TZID` bekommt ihre
  `VTIMEZONE`. Die Lesart steigt (`READING_RULE` 2), `occurrence_zone` wird
  wahr. Gebaut, siehe „4c ist gebaut“.
- **4d — Google** liest und schreibt die Zonen seiner Ausnahmen;
  `occurrence_zone` wird wahr. Gebaut, siehe „4d ist gebaut“.
- **4e — Exchange** zeigt an Ausnahmen die Zonen der Serie, nur zum Lesen;
  das Herauslösen nimmt sie mit (E6). `READ_RULE` 10. Gebaut, siehe „4e ist
  gebaut“.

4a und 4b kommen zuerst, untereinander in beliebiger Reihenfolge; 4c bis 4e
danach, untereinander frei. Sie brauchen 4b, weil die Lehre aus T7 gilt: Die
Editoren reichen die Zonen durch, bevor ein Leser sie liefert, sonst sieht
`changed_fields` eine Zonenänderung, die niemand gemacht hat. 4b bis 4e gehen
in einen App-Build.

Entscheidungen (Toni, 2026-12-06, per Rückfrage):

- **P1 — Die Kalender von „Dieses Gerät“ bieten keine Wiederholung mehr an**
  (Manifest `frequencies: []`, `interval_frequencies: []`). Kein Schreiber
  des Gerätekalenders schickt eine Regel; bisher meldete das Speichern
  Erfolg, und die Wiederholung fehlte. Mit „alle Zonen“ (P2) erschiene sonst
  die Zonen-Auswahl einer Serie, die nie gespeichert wird. Wege, die eine
  Regel trotzdem dorthin tragen (Verschieben, Kopieren, „diesen und alle
  folgenden“, der Import des Handys, eine vorher gewählte Wiederholung),
  verloren sie bis 2026-12-22 still, und das Verschieben löschte danach die
  Serie am alten Platz. Seitdem lehnt der Adapter jeden Termin mit einer
  Regel ab, bevor er die Brücke fragt (`series-not-storable`, Entscheidung
  138); jeder dieser Wege legt zuerst an und lässt das Original dann stehen.
- **P2 — Die Gerätekalender sagen jetzt „alle Zonen“, wie T8 sagt;** die
  genaue Liste je Handy kommt mit Stufe 2, die sie als erste liest (E4).
  Gebaut mit 2b („Stufe 2 in sieben Schritten“).
- **P3 — Exchange: Der Leser gibt jeder Ausnahme die Zonen ihrer Serie, der
  Schreiber bleibt gesperrt** (4e). Editor, Herauslösen und Einladungsdatei
  lesen so eine Quelle.
- **P4 — Google liest seine Ausnahmen über eine eigene Lesemarke neu** (wie
  Microsoft 365, G3), nicht über `CACHE_GENERATION` 13.

Ohne Rückfrage festgelegt (der Bauplan schlug es vor; Toni kann es ändern):

- Die drei Angaben stehen an `cal_core::Calendar` (T8, 140a); jeder Adapter
  setzt sie je Kalender, und nur so können iPhone und Android verschiedene
  Werte haben. Der Host stempelt keine Zonen-Angabe mehr aus dem Manifest.
- Eine Kalenderliste oder ein Schnappschuss ohne die Felder liest als alle
  Zonen, eigene Endzone ja (nichts lehnt sie heute ab) und Vorkommen-Zone
  nein (die sichere Richtung nach F1).
- Der Typ heißt `CalendarZones` (vorher `SeriesTimeZones`), wie sein
  TypeScript-Gegenstück. `WriteRefusal::SeriesZoneNotStorable` behält seinen
  Namen bis T10.
- Die Exchange-Liste (97a) berechnet der Adapter einmal je Prozess
  (`windows_tz::stored_zones`): jede kanonische Zone, die die CLDR-Tabelle
  mit einer Windows-Id schreibt, 334 mit CLDR 49 und tzdata 2026f, ohne
  Troll, Scoresbysund, Casey und Vostok. `cargo xtask windows-zones` schreibt
  nur noch die Tabelle. 41a bleibt eine Abfrage beim Schreiben.
- `RecurrenceCapabilities` lehnt unbekannte Schlüssel ab
  (`deny_unknown_fields`): Ein `time_zones`, das in einer `plugin.json`
  stehen bliebe, fiele sonst still weg.
- Das Ende kommt als roher Schlüssel `end_zone` aus der Kalenderliste der
  Brücke (iPhone nein, Android ja), nicht aus `plugin.json`, das beide
  teilen. Der Vertrag steht als Abschnitt `calendar` in
  `shared/contracts/deviceEventZones.json`; `check-ffi-bridges.mjs` hält
  Schlüssel und Wert in beiden `listCalendars`, ein Test in `aperio-host`
  liest ihn durch `DeviceAdapter::list_calendars`. Ein fehlender Schlüssel liest
  als nein. Der UniFFI-Trait bleibt.
- Werte: CalDAV und Google sagen „Vorkommen-Zone ja“ erst in ihrem eigenen
  Schritt (4c, 4d); CalDAV seit 4c, Google seit 4d. Exchange (P3),
  Microsoft 365, lokale
  Kalender, Gerätekalender, iCal-Abos,
  Geburtstage und Videokonferenz-Kalender sagen nein; Microsoft 365 bleibt
  bei F1, bis der Adapter Serienköpfe liest. Ob Android-Sync-Konten eine
  eigene Endzone behalten, ist ungemessen (F7).
- Kein `CACHE_GENERATION`, keine DB-Migration, kein Sync-Schema: Die
  Kalenderliste wird bei jedem Durchgang neu gelesen (`replace_listing`).
  Bis zum ersten Durchgang nach dem Update gelten die Vorgaben, bei Exchange
  also „alle“; der Adapter lehnt eine Zone, die er nicht speichern kann, bei
  einer Serie weiter ab (98a, D4), und ein Einzeltermin verliert sie mit
  einer Protokollzeile (F3).
- Fertig ist PR 4, wenn `git grep -n -i "PR 4"` in Code, Tests, `web/` und
  TODO keinen vorläufigen Verweis mehr findet, auch nicht „until stage 1's
  PR 4“, „PR 4's … step“ oder eine über zwei Zeilen umbrochene Form; die
  Entscheidungen in diesem Entwurf (etwa F1) behalten ihren Wortlaut.
  Erfüllt mit 4e. Es bleiben Verweise, die Geschichte sind: zweimal „Seit PR
  4“ in der TODO, „DESIGN-event-time-zone.md, PR 4, decision P1“ in
  `builtin_adapters.rs` und vier Kommentare „PR 4 review round N“ aus dem
  Bogen der Serien-Zeitzone (`EventDialog.zoneChoice.test.tsx`,
  `EventGroupCarryDialog.zone.test.tsx` zweimal, `groupZoneCarry.test.ts`).

4a ist gebaut (2026-12-06). Die Oberfläche liest die Zonen eines Kalenders
nur über `calendarZonesOf` (`shared/seriesZoneForm.ts`), am Kalender selbst.

4b ist gebaut (2026-12-06), ohne neuen Leser: Die Editoren, das Ziehen, das
Verschieben und Kopieren eines Vorkommens und das Mitziehen bei Gruppen geben
einem Vorkommen die Zonen der Zeile, aus der es stammt
(`occurrenceZonesToSave`, T9). Sofort wirken E6 und, für die Kopie eines
Vorkommens, F4: Ein Vorkommen, das herausgelöst wird (im lokalen Kalender,
bei Exchange beim ersten Ändern, beim Verschieben in einen anderen Kalender,
beim Mitziehen) oder in einen anderen Kalender kopiert wird, behält die
Zonen, auf denen es stand: ein noch nicht geändertes die seiner Serie statt
der Uhr des Geräts, ein schon geändertes seine eigenen, bei CalDAV, Google
und Exchange bis 4c bis 4e also keine. Kann der Zielkalender eine Zone
nicht speichern,
lässt der Adapter sie weg und protokolliert das (F3). An Ort und Stelle
sperren die Schreiber von CalDAV und Google die Zone eines Vorkommens weiter,
bis 4c und 4d sie schreiben; der von Exchange bleibt gesperrt (P3). Zeilen
geänderter Vorkommen tragen bis 4c bis 4e keine.
Zu 4b ohne Rückfrage festgelegt (Toni kann es ändern):
- Ein geändertes Vorkommen, dessen Zeile keine Zone trägt, bekommt keine,
  auch nicht die der Serie: Die Zeile sagt, was der Anbieter hält.
- Ein Vorkommen, das ganztägig geöffnet und mit Uhrzeit gespeichert wird,
  steht wie ein Einzeltermin auf der Uhr des Geräts (keine Zone).
- Die Einladungsdatei vergleicht die Zonen eines Vorkommens weiter nicht
  (`occurrenceUpdateOffer`): In Stufe 1 ändert keine Bedienung sie, und eine
  Zeile von vor 4c bis 4e trägt keine.
- Die Hilfeseite für Nutzer kommt mit dem letzten Anbieter-Schritt, wenn sie
  für jedes Konto stimmt (gekommen mit 4e).
- Der CalDAV-Schreiber nimmt die Zonen eines Vorkommens schon heraus, bevor er
  „nichts geändert, nichts senden“ prüft (76a), nicht erst beim Schreiben:
  Sonst zählten sie als Änderung, die er gar nicht schreibt, und ein Speichern
  ohne andere Änderung ginge doch hinaus (Prüfrunde 1 von 4b). 4c nimmt das
  zurück, wenn er sie schreibt (geschehen).

4c ist gebaut (2026-12-06). Der iCal-Leser gibt einem Block mit
`RECURRENCE-ID` die Zonen seines `DTSTART` und `DTEND` wie jedem Termin, F5
eingeschlossen; das gilt für CalDAV und iCloud, iCal-Abos und den
Datei-Import (ein importiertes geändertes Vorkommen behält sie, F4).
`override_to_vevent` schreibt sie und gibt die `VTIMEZONE`s daneben zurück
(`RenderedOverride`); `update_override` und `mint_override` setzen jede, die
der Ressource fehlt, vor die erste VEVENT (`ical_raw::with_missing_vtimezones`,
aus dem CalDAV-Adapter nach ical-mapping gezogen), und eine, die der Server
schon hält, bleibt seine. Eine Ressource definiert jede Zone einmal für alle
ihre Blöcke; darum gilt eine Definition, die ein Vorkommen mitbringt, für die
Jahre aller ihrer Blöcke (`vtimezone_spanning`, Prüfrunde 1 von 4c und ihre
Nachkontrolle). In 4c waren das die Jahresregeln des frühesten Jahres, wo
sie bis zum spätesten gleich sind, die Uhrzeit jedes Wechsels eingeschlossen,
sonst jeder einzelne Wechsel vom Jahr vor dem frühesten Block bis zehn Jahre
nach dem spätesten (eine Zone, die ihre Regeln geändert hat, wie Vancouver
2026, oder die keiner festen Regel folgt). Seit 4e gilt eine Regel für alle:
jeder Wechsel vom Jahr vor dem frühesten Block bis zu dem Jahr, ab dem die
Wechsel der Zone gleich bleiben, auch wo es später liegt, und von dort die
Regel dieses Jahres für immer („4e ist gebaut“). Für das Jahr des Vorkommens
allein gebaut, stünde ein früherer Block in dieser Zone vor ihrem ersten
Wechsel, den ein strenger Leser (iCloud) nicht auflöst. Die Einladungsdatei schreibt den Block
eines Vorkommens in dessen Zonen und definiert jede Zone einmal, ebenso für
die Jahre der Serie und aller ihrer Vorkommen, gleich welches zuerst steht.
Der CalDAV-Kalender
sagt `occurrence_zone: true`. `READING_RULE` (vorher `NAMING_RULE`) steigt
auf 2, so liest jeder CalDAV-Kalender einmal neu. Die Sperre aus 4b vor dem
Vergleich fällt weg, weil der Block die Zonen jetzt selbst trägt. Bis ein
Kalender nach dem Update einmal gelesen ist, gilt das Fenster aus 3b und T7:
Eine alte Zeile ohne Zone schreibt ihr Vorkommen beim Speichern in UTC, auch
bei einem Speichern ohne Änderung, wo 4b nichts schrieb, und eine Erinnerung
an einem eingeladenen Vorkommen wird als Zonenänderung abgelehnt.
Zu 4c ohne Rückfrage festgelegt (Toni kann es ändern):
- iCal-Abos sagen weiter `occurrence_zone: false`, die Vorgabe eines
  Kalenders, der nur gelesen wird; ihre Zeilen tragen die Zonen trotzdem,
  weil derselbe Leser sie liest.
- `with_missing_vtimezones` nimmt eine Zone nur einmal auf, auch wo die
  Ressource des Servers sie zweimal definiert (vorher kamen beide mit).
- Wo eine Definition jeden Wechsel einzeln nennt, endet sie zehn Jahre nach
  dem spätesten Block; danach gilt ihr letzter Versatz, wie bei einer Zone
  ohne feste Regel (seit 4e nur noch, wo die Wechsel der Zone nie gleich
  bleiben). Eine Definition, die der Server hält, wird beim Schreiben eines
  Vorkommens nie ersetzt, auch wo sie ein neues Vorkommen nicht abdeckt.
  Das Speichern der Serie selbst schreibt die Definition ihrer Zone neu, für
  ihr Startjahr, und die gewinnt (`with_vtimezone`, dann
  `with_missing_vtimezones`); das steht in der TODO („Die Zonen-Definition
  einer Serie für ihre späteren Jahre bauen“).

4d ist gebaut (2026-12-06). Eine Google-Ausnahme liest `start.timeZone` und
`end.timeZone` wie jeder Termin über `read_edge_zones`, und `event_to_body`
schreibt die Zonen ihrer Zeile so, wie sie gelesen wurden; die Sperre für
Ausnahme-Ids fällt weg. Ein Vorkommen, das zum ersten Mal geändert wird,
trägt die Zonen seiner Serie (die Vorgabe aus T9, 4b reicht sie durch), und
Google bekommt sie an der Instanz. Ganztägige Vorkommen und abgesagte ohne
`start` tragen keine. Der Google-Kalender sagt `occurrence_zone: true`. Neu
ist eine Lesemarke vor jeder Sync-Marke für Termine, `zt-{Lesart}:`
(`mapping::READING_RULE` 1, P4): Eine Marke ohne sie (aus einem Build davor)
oder mit einer anderen Lesart liest den Kalender einmal ganz neu, der Host
ersetzt seine Termine. Kontakte behalten ihre Marken ohne Vorsatz. Bis ein
Kalender neu gelesen ist, gilt das Fenster aus 3c-2 (T7): Eine alte
Ausnahme-Zeile ohne Zone schreibt beim Speichern `Etc/UTC`, wie vor 4d; ein
Editor, der auf ihr geöffnet und erst nach dem Neulesen gespeichert wird,
sieht eine Zonenänderung.
Zu 4d ohne Rückfrage festgelegt (Toni kann es ändern):
- Die Lesemarke beginnt bei 1 und steht nur vor den Marken für Termine; sie
  steigt, wann immer sich das Lesen einer Zone bei Google ändert.
- Eine abgesagte Ausnahme liest Zonen, wenn Google ihr doch ein `start`
  mitgibt; sie bleibt verborgen, und nichts schreibt sie.

4e ist gebaut (2026-12-06). `override_event` gibt der Zeile einer
Exchange-Ausnahme die Zonen ihrer Serie, jeden Rand für sich, ob ihr eigenes
Element gelesen wurde oder sie den Inhalt der Serie erbt
(`inherited_override_event`); eine ganztägige Ausnahme und die Vorkommen einer
ganztägigen Serie tragen keine (T2). Die Sperre nach der Art des Elements in
`to_event` bleibt, ebenso die des Schreibers (P3): An Ort und Stelle geht
keine Zone hinaus. Die Kopie, die das Schreiben vorher liest, trägt weiter
keine, die Zeile die der Serie; dieser Unterschied schreibt nichts (ein Test
hält es fest). Eine Ausnahme, die Exchange nicht verschieben will, wird in den
Zonen ihrer Zeile als Einzeltermin angelegt (`detach_exception`, E6); eine
Zone, die Exchange nicht speichern kann oder die der Server nicht kennt,
fällt dabei weg (F3, 41a). Darum fragt der Adapter den Server nach seinen
Zonen auch, wenn ein geändertes Vorkommen mit einer Zone gespeichert wird:
Sonst schlüge ein Herauslösen auf einem Server fehl, der die Id der
Serienzone nicht kennt (`ErrorTimeZone`), wo es vor 4e gelang. `READ_RULE`
steigt auf 10: Der erste Abruf nach dem Update gibt jede Serie mit ihren
Ausnahmen neu aus, ohne Exchange neu zu lesen; bis dahin gilt das Fenster aus
T7. Die Einladungsdatei schreibt den Block einer Exchange-Ausnahme jetzt in
den Zonen der Serie. Dafür baut sie auch die Definitionen, die die Serie
selbst mitbringt, für die Jahre aller Blöcke (`with_definitions_spanning`):
Eine Zone, die die Serie schon definiert, nimmt sie von einem Vorkommen nicht
noch einmal, und vorher galt die Spanne nur für Zonen, die allein ein
Vorkommen nennt („4c ist gebaut“ versprach sie für alle). Prüfrunde 1 von 4e
fand, dass die Spanne die ewige Jahresregel einer offenen Serie gegen eine
Liste tauschen konnte, die zehn Jahre nach dem spätesten geänderten Vorkommen
endet (New York ab 2000 mit einer Änderung 2010: jeder Sommer nach 2020 eine
Stunde daneben). Seitdem sucht `vtimezone_spanning` das Jahr, ab dem die
Wechsel der Zone jedes Jahr gleich sind, Monat, Wochentag, Uhrzeit, beide
Versätze und Kürzel eingeschlossen, geprüft bis 2100 und mindestens 28 Jahre
lang (`lasting_rule`). Die Liste endet davor, auch wo dieses Jahr mehr als
zehn Jahre nach dem spätesten Block liegt, und die Regel dieses Jahres läuft
von dort für immer; stellt die Zone ab dann die Uhr nicht mehr, gilt der
Versatz, auf dem die Liste endet. Nur eine Zone, deren Wechsel nie gleich
bleiben, behält die zehn Jahre. Eine erste Fassung nahm die Jahresregel, die
`vtimezone_for` für das späteste Jahr schreibt; die Nachkontrolle der
Prüfrunde fand drei Fälle, in denen deren Stichprobe von sechs Jahren ohne
Uhrzeit danebenlag (New York 2000 bis 2005, Vancouver 2005 bis 2019,
St. John's 2009 bis 2012). Eine Messung danach fand zwei weitere: Schon 4c
ließ die Liste für Vancouver mit Blöcken 2005 und 2012 im Jahr 2022 enden
(jeder Sommer danach und jeder Tag ab März 2026 eine Stunde daneben), und
ein paar Jahre kurz vor 2100 können zufällig gleich sein (Jerusalem ab 2097),
ohne eine Regel zu sein. Ein Test über alle Zonen von tzdata
(`every_zone_reads_its_spanning_definition_as_tzdata_does`) liest seitdem
fünf Spannen je Zone gegen tzdata bis 2060, eine davon ab 1960: mittags am 1.
und 15. jedes Monats, eine halbe Stunde vor jedem Wechsel auf der Uhr davor
und eine halbe Stunde danach auf der Uhr danach (wo die Uhr zurückgeht, nach
der wiederholten Stunde). Zonen, die sich nie setzen (`NEVER_SETTLED`), prüft
er bloß bis zehn Jahre nach dem spätesten Jahr. Er fand eine Abkürzung aus
4c: Wo weder das früheste noch das späteste Jahr noch das Jahr davor die Uhr
stellt, ist die Definition beider Jahre derselbe feste Versatz, und die
Spanne nahm ihn, auch wo die Jahre dazwischen die Uhr stellen (Karachi 2002,
Perth 2006 bis 2009). Die Abkürzung ist weg; eine Zone, die die Uhr nie
stellt, bekommt ihren einen Versatz als einzige Beobachtung am Anfang der
Liste, und `lasting_rule` fügt nichts hinzu. Prüfrunde 3 (`wf_ee62bf43-aba`)
fand nur Niedriges, alles behoben: Der feste Versatz am Anfang galt erst ab
1970 und verdeckte frühere Wechsel (eine Serie in Jakarta ab 1960 stand für
immer auf +07:30, Jakarta hat seit 1964 +07); er beginnt jetzt im Jahr vor
der Spanne, wo das früher ist, auch in `vtimezone_for`. Wo eine Zone nach
ihrer letzten Änderung nur Namen oder Sommerzeit-Merkmal wechselt (Vancouver:
PDT wird am 1. November 2026 MST, Istanbul 2016), endete die Liste auf der
Sommerzeit; jede Liste einzelner Wechsel schließt jetzt mit einer Beobachtung
für den Namen, den die Uhr behält (`renamed_after`). Ein Blockjahr nahe dem
Ende der Daten (9980) ließ die Prüfung über das Jahr 9998 laufen und schrieb
Tausende Jahre einzeln; sie endet jetzt dort. Und der Test prüfte nach einer
Rückstellung die Uhr danach nicht. Die Fehlersuche (de, en) erklärt jetzt
je Anbieter, warum ein Termin nach dem Speichern UTC zeigte („Ein Termin
zeigt nach dem Speichern in Aperio die Zeitzone UTC“).
Damit ist PR 4 fertig (das Kriterium oben).
Zu 4e ohne Rückfrage festgelegt (Toni kann es ändern):
- Die Zeile einer Ausnahme trägt immer die Zonen der Serie, nie die ihres
  eigenen Elements, auch wo es ohne seine Art gelesen wird und Ids nennt:
  Exchange hält keine eigene Zone eines Vorkommens (E11).
- Die Kopie, die das Schreiben einer Ausnahme vorher liest, trägt weiter
  keine Zone. Solange der Schreiber gesperrt ist, schreibt der Unterschied
  nichts; wer die Sperre lockert, muss der Kopie die Zonen der Serie geben.
- Der Server wird schon vor dem Ändern einer Ausnahme mit Zone gefragt, nicht
  erst nach der Ablehnung (`ErrorOccurrenceCrossingBoundary`): eine Abfrage
  je Adapter, die zwischengespeichert bleibt, und kein Rückweg aus `api` in
  den Zwischenspeicher des Adapters.
- Ein Herauslösen nimmt die Zonen der Zeile wörtlich; einer alten Zeile ohne
  Zone (vor dem ersten Abruf) schlägt es die der Serie nicht nach, wie in 4b
  entschieden.
- `take_kept_content` nimmt die Zonen aus der Änderung, nie aus der Kopie des
  Servers, deren Ausnahme keine trägt; sein Kommentar sagt es.
- Die Hilfeseite sagte für Exchange zuerst nur, was Aperio tut (keine Zone
  an einem einzeln geänderten Termin schreiben), nicht, was Exchange danach
  hält: Das maß erst L-o (Prüfrunde 1 von 4e). Seit F7 sagt sie auch das.
- Dass CalDAV die Definition der Zone einer Serie beim Speichern der Serie
  für ihr Startjahr baut, auch wo geänderte Vorkommen in späteren Jahren
  liegen, stand schon vor 4e so und steht jetzt in der TODO („Die
  Zonen-Definition einer Serie für ihre späteren Jahre bauen“). Nur die
  Einladungsdatei spannt sie seit 4e über die Jahre aller Blöcke.
- `lasting_rule` prüft bis 2100 (zic schreibt die Wechsel bis 2037 aus und
  danach eine Regel; die Wechsel einer Zone, die dem Ramadan folgt, sagt
  tzdata nur einige Jahrzehnte voraus), höchstens bis 9998, dem letzten
  Jahr, das die Daten ganz abdecken. Die Strecke gleicher Jahre muss
  mindestens 28 Jahre über ihr erstes hinaus reichen, einen
  Wochentagszyklus. Gemessen an 21 Zonen: Jede, die sich setzt, tut es bis
  2028 (Casablanca, Vancouver, Havanna), ihre Liste endet also spätestens
  2027 statt zehn Jahre nach dem spätesten Block. Der Test über alle Zonen
  findet Abweichungen von tzdata nur nach diesen zehn Jahren und nur bei
  Zonen, die sich nie setzen: Gaza, Hebron, Jerusalem, Kairo, Santiago, Nuuk
  und Scoresbysund (Jerusalems Wechsel ist ein Freitag ab dem 23. März, kein
  fester n-ter Wochentag; TODO „Zonen-Wechsel wie ‚Freitag ab dem 23.‘ als
  Jahresregel schreiben“).
- Der Test über alle Zonen lässt weniger als eine Minute Abweichung zu: Ein
  Versatz steht in ganzen Minuten (`fmt_offset`), und Monrovias −00:44:30 bis
  1972 liest sich 30 Sekunden daneben.
- Einen Wechsel nur des Namens schreibt `renamed_after` nach der letzten
  Änderung einer Liste, nicht mitten in ihr; mehrere solche Wechsel nach der
  letzten Änderung findet es nicht alle (bisher keiner bekannt).

## Stufe 2 in sieben Schritten (2026-12-07)

Grundlage ist eine Kartierung beider Editoren, der Regeln in `shared`, der
Wörter und Hilfe und des Kerns, mit Bauplan und Gegenprüfung
(wf_5b70ce97-289, nur lesend, auf main 6d5cbb9f).

Entscheidungen (Toni, 2026-12-07, per Rückfrage, alle nach Empfehlung):

- **H1 — Formulare zum Lesen nennen ihre Zonen schon in Stufe 2:** die
  gesperrte Einladung, ein Termin in einem Kalender nur zum Lesen und eine
  Einladung aus einer Datei. Datum und Uhrzeit stehen auf den Uhren des
  Termins, dazu die Zeilen „Zeitzone Beginn“ und „Zeitzone Ende“ zum Lesen
  und „Auf diesem Gerät (Berlin): …“, wo die Uhren abweichen. Das löst den
  Widerspruch zwischen „Die Bedienung“ (Stufe 2) und dem Stufenplan (E3 in
  Stufe 3). Außerhalb des Editors nennt Aperio weiter keine Zone (E3); für
  die Importliste bleibt in Stufe 3 nur, eine Zone, die der Kalender nicht
  speichert, abzulehnen statt wegzulassen (E4 statt F3).
- **H2 — Wiederholung an und aus bei einem Termin ohne eigene Zone:** Ein
  Einzeltermin ohne Zone, der zur Serie wird, bekommt die Zone des Geräts wie
  jede neue Serie (117a); seine Felder bleiben, wo sie sind. Kann der Kalender
  sie nicht speichern, steht die Serie auf UTC, und die Frage „Trotzdem
  speichern?“ kommt (22a). Eine Serie auf UTC, die zum Einzeltermin wird,
  behält keine Zone; ihre Felder gehen mit denselben Zeitpunkten auf die Uhr
  des Geräts. Nur wo die Uhr der Felder so wirklich wechselt, sagt ein Satz es
  an; jedes andere Umschalten bleibt still. Es bleiben zwei Sätze: „Keine
  Wiederholung. Die Zeiten stehen jetzt auf der Uhr dieses Geräts …“, wenn
  eine Serie auf UTC zum Einzeltermin wird, und „Zeitzone der Serie: UTC. Die
  Zeiten stehen jetzt auf dieser Uhr …“, wenn ein Einzeltermin ohne Zone zur
  Serie auf UTC wird. Jedes andere Ein- und Ausschalten sagt nichts mehr zur
  Uhr. (Gebaut in 2e-2 heißt der zweite „Zeitzone Beginn: UTC. …“, wie der
  Knopf, T12.)
- **H3 — „Keine eigene Zeitzone“ auf den Handy-Kalendern:** Ein Kalender
  erklärt neu, ob ein Speichern einem Termin seine Zone nehmen kann (T8,
  Vorgabe ja). Die Gerätekalender auf iPhone und Android sagen nein (A1). Dort
  bleibt die Zeile in der Liste, mit dem Grund markiert wie eine Zone, die der
  Kalender nicht speichern kann, und lässt sich nicht wählen. Der Satz nennt
  keinen Anbieter (132a). Kommt später ein Beweis, sagen die Gerätekalender ja.
- **H4 — Vorkommen bei Microsoft 365 zum Lesen:** Graph liest die Vorkommen
  einer Serie als einzelne Termine ohne Zone, bis es Serienköpfe liest (F1).
  Sein Leser markiert diese Zeilen (ein neues Feld am Termin, im
  Zwischenspeicher), und der Editor zeigt ihre Zonen nur zum Lesen, wie bei
  Exchange. Graph bekommt dafür eine eigene Lesart in seiner Sync-Marke, wie
  Google mit P4; die geteilte `microsoft_zones::READ_RULE` bleibt, sonst
  läse auch Exchange neu. Die Markierung fällt, sobald Graph Serienköpfe
  liest. Die Markierung ist gebaut mit 2c (Feld `zones_read_only`); der
  Editor liest sie ab 2f.
- **H5 — Eine Uhrzeit in der Lücke wird abgelehnt, bei jedem Termin mit
  Zone:** Neue Einzeltermine (E1, die Zone des Geräts) und gespeicherte mit
  Zone stehen über den Kern auf der Uhr ihrer Zone. Eine Uhrzeit, die es in
  der Frühjahrsnacht nicht gibt, wird unter ihrem Feld abgelehnt, bis eine
  andere getippt ist (100a, wie bei Serien). Bisher rückte ein Einzeltermin
  sie still nach vorn.
- **H6 — „Nur dieser Termin“ nach dem Kalender (E11 wörtlich):** Nur wo der
  Kalender `occurrence_zone` erklärt (CalDAV und iCloud, Google), hat ein
  Vorkommen beide Knöpfe. Sonst (Exchange, lokale Kalender, Gerätekalender)
  stehen die Zonen der Serie zum Lesen da, auch wo Aperio das Vorkommen beim
  Speichern als Einzeltermin herauslöst. Jedes Vorkommen desselben Kalenders
  verhält sich gleich.
- **H7 — Alle neuen Regeln im Kern:** ob ein Kalender eine Zone an einem Rand
  speichern kann, ob er ein eigenes Ende speichert, ob er einem Termin seine
  Zone nehmen kann, auf welcher Uhr ein Rand steht (nach Art: Einzeltermin
  oder Serie), und das Mitziehen (E9). Sie leben in `cal-core`, mit Türen für
  den Desktop (WebAssembly) und das Handy (UniFFI); `shared` ruft sie und baut
  die Sätze. Keine zweite Fassung und keine Vertragsdatei für diese Regeln
  (Tonis Entscheidung vom 9. September 2026: Was ein Frontend synchron ruft,
  gehört nach `cal-core`).

Entscheidungen (Toni, 2026-12-08, per Rückfrage, beim Bauen von 2e):

- **H8 — Ein Umschalten geht immer durch:** Wiederholung, Kalender und
  ganztägig schalten um, auf dem Desktop bei jedem Pfeil, auf dem Handy, wenn
  die Liste schließt. Das Warten (138a) und die Frage nach den Wochentagen,
  die ein Umschalten auslöst, kommen erst beim Speichern. Eine Wahl im
  Zonenwähler fragt oder wartet weiter sofort. (Tonis Wahl, nicht die
  Empfehlung.)
- **H9 — Beim Speichern die Frage nach den Wochentagen:** „Zeitzone nicht
  ändern“ setzt den Beginn zurück auf die Zone der Regel; das Umschalten gilt
  trotzdem, und das Speichern geht weiter. Escape oder Schließen ohne Antwort
  speichert nichts.
- **H10 — Wartet die neue Zone beim Speichern** (der Beginn ist verschoben,
  und das Umschalten setzt ihn auf eine andere Uhr): Ja/Nein-Rückfrage „Ohne
  neue Zeitzone speichern? Die Serie bleibt auf {Zone}.“ Ja behält die alte
  Zone und speichert; Nein kehrt zum Formular zurück, der Fokus auf
  „Zeitzone Beginn“. (Gebaut in 2e-2: Der Titel ist „Ohne neue Zeitzone
  speichern?“, der Text nennt erst den Grund, dann „Ohne sie bleibt die
  Serie auf {Zone}.“)

Entscheidungen (Toni, 2026-12-12, per Rückfrage, alle nach Empfehlung, vor
2g):

- **H11 — Ein Wechsel des Umfangs weg von „Alle Termine“ nimmt die Antwort
  zurück:** Wer im Feld „Anwenden auf“ bei „Alle Termine“ eine Zeitzone
  wählt und die Wochentag-Frage beantwortet (oder die Antwort ohne Frage
  gilt), dann auf „Diesen und alle folgenden“ oder „Nur diesen Termin“
  wechselt, dem gilt die Antwort nicht mehr: Regel, Ausnahmen und Zeiten
  gehen auf den Stand vor der Antwort zurück. Die gewählte Zeitzone bleibt
  gemerkt: Zurück bei „Alle Termine“ gilt sie wieder, und das Speichern
  fragt erneut (H8). So fragte der Rest einer Serie nie nach einer Uhr, die
  er nicht halten kann. Seit K8 (3.7b) wählt der Rest selbst: Ein Wechsel
  weg von ihm nimmt seine Antwort ebenso zurück, die gewählte Zone gilt in
  jedem Umfang mit Knöpfen, und das Speichern fragt dort erneut, am ersten
  Termin des Umfangs.
- **H12 — Ein Wechsel des Umfangs sagt einmal, was sich an den Zeitzonen
  ändert:** nur wo die Uhr der Felder wirklich wechselt oder eine gewählte
  Zeitzone im neuen Umfang nicht gilt, ein Satz, etwa „Zeitzone Beginn:
  Berlin, wie die Serie. Die gewählte Zeitzone New York gilt hier nicht.“
  Sonst bleibt der Wechsel still, wie H2 es für die Wiederholung sagt.
  (Seit 3.7b ohne „wie die Serie“, etwa „Zeitzone Beginn und Ende:
  Berlin.“: Der Rest steht auf der gewählten Zone, K8.)
- **H13 — „Nur diesen Termin“ ohne `occurrence_zone` nennt Grund und
  Ausweg:** Das Lesefeld sagt „Zeitzone Beginn: Berlin, Europa, UTC+01:00.
  Dieser Kalender speichert für einen einzelnen Termin keine eigene
  Zeitzone; ändern lässt sie sich für alle Termine.“, wie der Rest einer
  Serie seinen Ausweg nennt. (Seit 3.7b: „…; ändern lässt sie sich unter
  „Ganze Serie“ oder „Diesen und alle folgenden“.“ Der Rest hat keinen
  Ausweg mehr, er wählt selbst, K8.)

Entscheidungen (Toni, 2026-12-13, per Rückfrage, beide nach Empfehlung, vor
2g-3c):

- **H14 — Unter „Nur diesen Termin“ ist die Wiederholung eine Lesezeile, auf
  beiden Geräten:** etwa „Wiederholung: jeden Mittwoch“, ohne Steuerung. Der
  Desktop zeigte dort das volle Feld, dessen Änderung das Speichern verwarf
  (ein einzelner Termin hat keine Regel); das Handy blendete es aus. Gebaut
  in 2g-3e-2, nach dem Umfang im Formular (2g-3e-1).
- **H15 — Eine Serie, die sich nicht mehr wiederholt, lehnt auch das Handy
  ab:** Hat eine Serie auf einem anderen Gerät ihre Wiederholung verloren und
  öffnest du eines ihrer alten Vorkommen als „Diesen und alle folgenden“,
  sagt das Handy wie der Desktop beim Zeitzonen-Knopf und beim Speichern
  „„{Titel}“ wiederholt sich nicht mehr; es wurde anderswo geändert. Hier
  wurde nichts geändert. Öffne den Termin neu, um ihn zu bearbeiten.“ und
  speichert nichts. Bisher öffnete es den einzelnen Termin mit den Zeiten
  des ersten und speicherte ihn so. Gebaut in 2g-3c.

Entscheidung (Toni, 2026-12-13, per Rückfrage, nach Empfehlung, während
2g-3c):

- **H16 — Auch ein einzeln geänderter Termin einer solchen Serie lehnt ab,
  auf beiden Geräten:** Öffnest du einen Termin, den der Anbieter als
  eigene Zeile hält, als „Diesen und alle folgenden“, und die Serie hat
  ihre Wiederholung verloren, öffnete der Desktop den einfachen Termin ohne
  Umfang und speicherte ihn so. Jetzt öffnet die Frage nach dem Umfang die
  Serie am Platz des Termins wie sonst auch; der Editor findet sie beim
  Laden ohne Wiederholung und sagt beim Speichern den Satz aus H15. Das
  Handy lehnt hier seit 2g-3c ab. Gebaut in 2g-3c
  (`chooseEventEditScope` in `src/state/DialogState.tsx`).

Entscheidungen (Toni, 2026-12-13, per Rückfrage, alle nach Empfehlung, für
2g-3e-2):

- **H17 — Die Lesezeile nennt die gespeicherte Regel, der Wechsel sagt
  einmal, was liegen bleibt:** Unter „Nur diesen Termin“ nennt die Zeile die
  Wiederholung der Serie, wie sie gespeichert ist; nur die behält dieser
  Umfang. Hast du die Wiederholung unter „Ganze Serie“ oder „Diesen und alle
  folgenden“ geändert, bleibt die Änderung im Formular und kommt beim
  Zurückwechseln wieder. Der Wechsel zu „Nur diesen Termin“ sagt dann
  einmal „Die geänderte Wiederholung gilt hier nicht.“, angehängt an den
  Satz der Zeitzonen (H12), wie „Die gewählte Zeitzone Tokyo gilt hier
  nicht.“. Ohne Änderung sagt er dazu nichts.
- **H18 — Ein einzeln geänderter Termin hat keine Zeile:** Den der Anbieter
  als eigene Zeile hält, trägt keine Regel, und die Serie wird für die Zeile
  nicht nachgeladen. Statt einer Zeile steht dort nichts; auch das gesperrte
  Formular (Einladung, Kalender nur zum Lesen) sagt nicht mehr
  „Wiederholung: Keine“, was nicht stimmte.
- **H19 — Die Zeile nennt den Ausweg:** „Wiederholung: jeden Mittwoch.
  Ändern lässt sie sich unter „Ganze Serie“ oder „Diesen und alle
  folgenden“.“, wie die Zeitzonen-Zeile bei H13. Am Desktop steht sie vor
  dem Feld „Anwenden auf“, so hörst du den Weg vorher.

Ohne Rückfrage festgelegt (Toni kann es ändern):

- **Das Ende auf dem iPhone** (`end_zone` falsch): beide Knöpfe wie überall
  (E2, E7). Das Mitziehen hält die Ränder zusammen. Erst wer bewusst ein
  anderes Ende wählt, bekommt nach der Endzeit den Satz, dass dieser Kalender
  kein eigenes Ende behält, und Speichern wird abgelehnt (T4, E4), bis beide
  Zonen gleich sind oder ein anderer Kalender gewählt ist. Keine Markierung in
  der Liste. Das stand schon in T4; die Kartierung hatte es als Frage.
- **Ein Vorkommen liest „keine Zone“ wie ein Einzeltermin:** Uhr des Geräts,
  die E10-Zeile. Die Art eines Formulars kommt aus dem, was bearbeitet wird
  (Einzeltermin, Vorkommen, Serie, „dieses und alle folgenden“), nicht aus der
  Regel, die das Formular eines Vorkommens mitträgt.
- **Die E10-Zeile** steht in der Liste dort, wo bei Serien die UTC-Zeile
  steht; eine Suche nach „UTC“ findet sie auch.
- **Verbunden oder getrennt beim Öffnen (E9):** verbunden, wenn beide Ränder
  dieselbe Uhr sind, kanonisch verglichen. Keine Zone, die UTC-Namen und
  unbekannte Namen zählen als eine Uhr; ein Verweis zählt als seine Zone.
- **Eine Wahl am Ende einer verbundenen Serie** ändert auch den Beginn und
  fragt dann wie eine Wahl am Beginn (138a). Die Zone noch einmal zu wählen,
  die schon gilt, ändert nichts, auch nicht ihre Schreibweise, und trennt die
  Ränder nicht (120a).
- **Feldnamen je Feld:** „Startzeit (New York)“, „Endzeit (London)“, jeder mit
  der Uhr seines Randes; „Beginn (New York)“ unter „Die Bedienung“ ist
  Kurzform. Eine Zeile „Auf diesem Gerät (Berlin): …“, sobald ein Rand von der
  Uhr des Geräts abweicht.
- **Eine Ansage je Wahl,** die mitgezogene Zone eingeschlossen („Zeitzone
  Beginn: New York. Zeitzone Ende ebenfalls New York.“), die Zeiten jedes
  Randes auf seiner Uhr.
- **Der Konfliktdialog** nennt die Felder wie T12: „Zeitzone Beginn“ und
  „Zeitzone Ende“ statt „Zeitzone am Beginn/am Ende“.
- **Bereich im Formular** (der Rückfall ohne vorherige Frage): Die
  Zonen-Knöpfe folgen dem gewählten Bereich (am Desktop gebaut in 2g-2d,
  am Handy in 2g-3e-1).
- **Ganztägig geöffnet, mit Uhrzeit gespeichert:** Ein Einzeltermin und ein
  Vorkommen in einem Kalender mit `occurrence_zone` bekommen die Zone des
  Geräts (E1); eine Zeile mit `zones_read_only` nicht (H4, 2c).
- **Wiederholung aus, Startzone geändert, Wiederholung wieder an** (eine
  gespeicherte Serie): Der Editor fragt den Kern neu, denn Ausnahmen und Regel
  stehen dann auf einer neuen Uhr. Seit H8 fragt das Speichern danach, nicht
  das Umschalten.
- **Import über den Editor:** Eine Zone, die der Kalender nicht speichert,
  lehnt das Speichern ab (E4). Die Importliste wählt eine solche Zeile ab
  (K3, seit 3.5).
- **Zonenlisten der Handys (P2):** Jede Brücke liefert die Zonennamen ihrer
  Plattform je Kalender. Rust liest sie kanonisch, und der
  Gerätekalender-Adapter schickt beim Anlegen eine Schreibweise, die die
  Plattform kennt (etwa `Europe/Kiev` für `Europe/Kyiv`); ein Ändern schickt
  eine gelesene Zone wie gelesen (3a) und eine neu genannte in der
  Schreibweise der Plattform (2b, gebaut in 2f-1).
- **Wörter:** Die Zonen-Wörter des Editors ziehen nach `dialogs.event.zone`;
  `dialogs.seriesTimeZone` behält die Wörter der Liste und der Fragen.
  Deutsch und Englisch ändern sich im selben Commit, und ein Test hält fest,
  dass beide dieselben Schlüssel haben.
- **Ein Rand wechselt allein die Uhr** (eine Wahl nur am Beginn oder nur am
  Ende, getrennte Ränder, bei einem gespeicherten Termin; ein neuer behält die
  getippten Uhrzeiten, siehe „Wählen“ und E9): Er behält seinen Zeitpunkt, wo
  er einen nennt, auch
  wenn der andere Rand in einer Lücke steht oder nur halb getippt ist. Nur
  wenn beide Ränder wechseln, gehen sie ohne gemeinsamen Zeitpunkt beide wie
  getippt mit („Die Zone wechseln“ in `DESIGN-series-time-zone.md`). Sonst
  spränge etwa die Ankunft eines Flugs still um den Abstand der beiden
  Zonen.
- **Gruppen:** Das Mitziehen bei Gruppen bleibt bis E12 (Stufe 3) bei der
  Startzone einer Serie. Seit 3.9 zieht es die Zonen jedes Termins mit.
- **Abschluss:** `git grep -n -i -E "stage 2|Stufe 2|in stage 1"` in Code,
  Tests, `web/` und TODO findet keinen vorläufigen Verweis zu Zonen mehr.

Die Schritte, jeder lässt main lauffähig:

- **2a — Felder auf zwei Uhren.** Nur Umbau, nichts sichtbar: Die Felder
  eines Formulars tragen eine Uhr für den Beginn und eine für das Ende
  (`startClock`, `endClock`; die Art `series` heißt jetzt `zone`). Jedes
  Feld liest sich auf der Uhr seines Randes: das Mitrücken des Endes (102a)
  misst die verstrichene Zeit, ein Ende vor dem Beginn wird zum Zeitpunkt
  des Beginns auf der Uhr des Endes, eine Lücke gilt nur auf der Uhr ihres
  Feldes, und „Auf diesem Gerät“ erscheint, sobald ein Rand abweicht. Ein
  Wechsel der Uhr kann einen Rand allein bewegen (`keepingInstants`,
  `keepingWallTimes`); ein Rand, der allein wechselt, behält seinen
  Zeitpunkt, wo er einen nennt, auch wenn der andere Rand keinen nennt. Die
  Editoren stellen beide Ränder weiter auf eine Uhr.
  Die Ansage nach „Wiederholung“ vergleicht beide Uhren, nennt aber die des
  Beginns; wie sie zwei verschiedene Uhren nennt, legt 2e fest.
- **2b — Gerätekalender:** ihre Zonenliste (P2) und die Angabe, dass sie keine
  Zone nehmen können (H3). Gebaut: Jede Brücke legt die Zonennamen ihrer
  Plattform auf jede Kalenderzeile (`zone_names`: Foundations
  `TimeZone.knownTimeZoneIdentifiers`, Javas `TimeZone.getAvailableIDs()`).
  Rust liest daraus `time_zones` als Liste kanonischer Namen, ohne die
  UTC-Namen, und eine Zone zählt, wo die Plattform irgendeinen Namen für sie
  kennt. Beim Anlegen schickt der Adapter den Namen, den die Plattform für
  die Zone führt: den Namen selbst, wo sie ihn kennt, sonst den kanonischen,
  dann tzdatas Schreibweise, dann den ersten in sortierter Folge
  (`Europe/Kiev` für `Europe/Kyiv` bei älteren Zonendaten). Die Liste merkt
  er sich aus jeder Kalenderliste, die neueste gilt; legt er vor der ersten
  an, fragt er die Brücke einmal. Bis 2f-1 schickte ein Ändern die Zonen
  so, wie sie gelesen wurden (3a): Der Adapter konnte eine gelesene Zone
  nicht von einer gewählten unterscheiden, und ein gelesener Name, den die
  Plattform anders führt (`Asia/Calcutta`, wo sie `Asia/Kolkata` nennt),
  wäre sonst umbenannt zurückgekommen, auch beim Server. Seit 2f-1 sagt der
  Host, welche Zone
  sich geändert hat: Vor jedem Ändern vergleicht er jeden Rand mit der
  zuletzt gelesenen Kopie als Text (`event_diff::changed_zones`) und
  markiert einen Rand, der dort eine Zone nennt, die die Kopie nicht so
  nannte (`zone_changed`, `end_zone_changed`), ohne den ETag-Beweis, den
  ein Entfernen braucht: Ein Umschreiben nimmt nichts weg, und eine Zeile
  des Gerätekalenders hat keinen ETag. Nur einen markierten Rand schickt
  der Adapter in der Schreibweise der Plattform, wie beim Anlegen, und nur
  dann fragt er nach der Liste; jeden anderen wie gelesen. Der Kern
  schreibt einen unberührten Rand ohnehin wörtlich wie gelesen (3a, 2d-2),
  also bleibt er unmarkiert. Ohne Rückfrage festgelegt (Toni kann es
  ändern): diese Reihenfolge der Schreibweisen, dass die UTC-Namen nicht
  als Zone zählen (sie heißen „keine Zone“, T2), dass der Adapter die Liste
  behält, statt vor jedem Anlegen neu zu fragen, dass ein Ändern nur einen
  neu genannten Rand umschreibt (die Prüfrunde fand den Umbenennungsfall),
  dass der Vergleich Text ist, nicht Zone (eine unter anderem Namen
  gewählte Zone wird umgeschrieben, was sie nur zu einem Namen der
  Plattform macht), und dass ohne gelesene Kopie nichts markiert ist (der
  Rand geht dann, wie der Kern ihn für das Gerät buchstabiert, 117a; lehnt
  die Plattform ihn ab, nennt die Protokollzeile es, F3), und dass der
  Vergleich auch ohne den Beweis von Entscheidung 106 gilt. Bis zur nächsten
  Aktualisierung kann die Kopie die von vor dem letzten eigenen Schreiben
  sein; nennt eine Bearbeitung in diesem Fenster genau den Namen dieser
  alten Kopie, bleibt der Rand unmarkiert und geht wörtlich (führt die
  Plattform ihn nicht, lehnt sie ihn ab, F3). Ohne Beweis jeden Rand zu
  markieren, schriebe nach jedem Schreiben gelesene Namen um, die die
  Plattform nicht führt, etwa einen Link wie `US/Eastern` auf dem iPhone;
  das wäre die häufigere Änderung, die niemand gemacht hat. Eine
  Aktualisierung zwischen Öffnen und Speichern, die einen umbenannten Namen
  der Plattform bringt, markiert einen unberührten Rand; er geht dann im
  Namen der Bearbeitung, wo die Plattform ihn noch führt, wie er ohne
  Markierung ginge, sonst in ihrem. Offen, auf einem
  iPhone zu messen: ob `TimeZone.knownTimeZoneIdentifiers` Links wie
  `US/Eastern` und die Zonen `Etc/GMT+2` usw. führt. Wenn nicht, benennt
  ein Anlegen dort (auch Verschieben und Kopieren) einen gelesenen Link in
  den kanonischen Namen um, obwohl EventKit ihn behielte, und die Liste
  nennt `Etc/GMT±N` nicht, die EventKit speichert; Android führt beides.
  Neue Kalender-Angabe `clears_zone` (Vorgabe ja; Gerätekalender nein). Der
  Vertrag `shared/contracts/deviceEventZones.json` nennt den Schlüssel, das
  Prüfskript hält beide Brücken daran, und der Test in `aperio-host` liest
  das Beispiel. Sichtbar wird das erst mit 2f: Bis dahin bieten die
  Gerätekalender keine Wiederholung (P1) und Einzeltermine keine Auswahl;
  nur auf Umwegen (eine Wiederholung aus einem anderen Kalender, eine
  verschobene Serie, eine Datei im Editor) zeigt die Zonen-Auswahl der Serie
  schon die Liste der Plattform. Speichern lehnt der Gerätekalender dort seit
  2026-12-22 ab (P1, `series-not-storable`).
- **2c — Microsoft 365:** Vorkommen-Zeilen nur zum Lesen (H4). Gebaut: Neues
  Feld `zones_read_only` an `cal_core::Event`, nicht an `NewEvent`. Graphs
  Leser setzt es genau dort, wo er die Zonen weglässt (Art `occurrence` oder
  `exception` oder eine `seriesMasterId`, F1), ganztägige und abgesagte
  Vorkommen eingeschlossen, nie an der Antwort einer Serie (`seriesMaster`);
  ein Wahrheitswert legt beides fest. Das Feld lebt nur im Zwischenspeicher
  fremder Termine, der die ganze Zeile als JSON hält: keine Migration, kein
  `CACHE_GENERATION`, nichts im Sync. Kopieren, Verschieben, Duplizieren und
  Herauslösen bauen ein `NewEvent` und lassen es fallen. Graphs Sync-Marke
  nennt seine eigene Lesart (`mapping::READING_RULE` 1):
  `zt-{TABLE_ID}.{READ_RULE}.{READING_RULE}:`. Eine Marke aus 2b liest jeden
  Microsoft-365-Kalender einmal neu; erst danach tragen früher gelesene
  Zeilen die Markierung. `microsoft_zones::READ_RULE` bleibt 1, Exchange
  liest nicht neu. Die Editoren lesen das Feld erst ab 2f. Der
  Schreiber bleibt, wie er ist: Eine markierte Zeile trägt keine Zone, ein
  Speichern schreibt UTC wie bisher. Ohne Rückfrage festgelegt (Toni kann es
  ändern): der Name `zones_read_only` (allgemein, ohne Anbieter; nicht
  `occurrence_…`, das sich mit `Calendar::occurrence_zone` verwechseln
  ließe), auf dem Draht nur, wo wahr (es synct nie, T1 gilt nicht; jede
  andere Zeile bleibt Byte für Byte gleich, und in TypeScript ist es
  optional), es bleibt beim Lesen nach dem Speichern (`as_read`) und zählt
  nie als Änderung (`event_diff`), und Graphs Lesart heißt wie Googles
  `READING_RULE`.
- **2d — Kern:** die Urteile je Rand, die Uhr je Rand und das Mitziehen (H7),
  mit Türen für beide Plattformen; getestet, noch nicht eingebaut. Geplant in
  vier Teilen (Kartierung, Entwurf und zwei Kritiker: wf_1f37c4f1-ce0, nur
  lesend); jeder lässt main, wie es ist:
  - **2d-1 — Bausteine.** Gebaut: `named_clock` (die Uhr, die ein
    gespeicherter Name nennt, kanonisch; keine Zone, die UTC-Namen und
    unbekannte Namen sind UTC) und `one_clock` (zwei Namen sind eine Uhr,
    kanonisch verglichen, nicht nach gleichen Regeln: Berlin und Paris sind
    zwei) stehen an einer Stelle im Kern. Die Zonen-Übernahme und das
    Mitziehen bei Gruppen, die Wanduhr, der Schreiber für Exchange und die
    Erinnerungen lesen einen gespeicherten Namen über `named_clock`;
    `one_clock` nutzt das Formular ab 2d-2.
    `CalendarZones::fits` urteilt, ob ein Kalender eine Zone an einem Rand
    behält: keine, UTC und unbekannte Namen immer, sonst kanonisch nach
    `stores`. Das ist das Urteil, das `storesZone` in `shared` nachbaut; die
    Zonen-Übernahme bei Gruppen nutzt es schon, die Editoren ab 2f.
  - **2d-2 — Das Formular, Teil 1.** Gebaut: ein Modul `event_zone_form` im
    Kern, ohne tzdata (seit 2d-3 mit, hinter `zones`; seit 2e-1 wieder ohne
    und in jedem Build), mit einer Frage in JSON und fünf Operationen. Öffnen
    (E9): verbunden, wo beide Ränder eine Uhr sind, sonst getrennt, ohne
    dass etwas als gewählt gilt. Ansicht: die Art (Einzeltermin oder Serie,
    aus dem, was bearbeitet wird, und der Wiederholung im Formular), je Rand
    der Platz der Wahl (Wähler, Zeile zum Lesen, nichts), die Uhr der Felder
    (E10, T2, H5), die geltende Zone mit den Vorgaben (E1, H2 je Rand, 46a,
    21a), die Urteile (nicht speicherbar E4/139a, eigenes Ende T4, „keine“
    nicht wählbar H3, Warten 138a) und die Frage 22a. Speichern: je Rand die
    gewählte Zone, sonst die Vorgabe, wo sie gilt (E1, H2 je Rand, 46a,
    21a), sonst die gelesene, wörtlich (3a), und die Ablehnungen in fester
    Reihenfolge. Dazu die Vorgabe des Geräts (E1,
    117a, 22a, 26a) und die Schreibweise einer gewählten Zone (117a). Die
    Frage nimmt die Kalender- und die Terminzeile ganz, mit den Vorgaben des
    Kerns für fehlende Felder.

    Ohne Rückfrage festgelegt, beim Bauen (Toni kann es ändern):
    - **Die Antworten tragen keine Operation:** Jede Operation antwortet in
      ihrer eigenen Form; die Hülle in 2e weiß, was sie gefragt hat.
    - **„Keine eigene Zeitzone“ nicht wählbar** ist ein eigenes Feld je Rand
      (`keeps_zone`), keine neue Art Ablehnung in der Zonenliste, denn deren
      Arten werden in `shared` zu Schlüsseln der Übersetzung.
    - **Geänderte Zeiten** schließen wie heute ein Umschalten auf ganztägig
      und Felder ohne Zeitpunkt ein; die Editoren sagen es dem Kern so.
    - **Ganztägig** zeigt die Ansicht als geltende Zone, was ein Speichern
      schreibt: keine, oder die Zonen, mit denen der Termin ganztägig
      geöffnet wurde (47a); „Nur dieser Termin“ immer keine (T9).
    - **Die Reihenfolge der Ablehnungen:** eine Zone, die das Gerät nicht
      nutzen kann, dann nicht speicherbar am Beginn, dann am Ende, dann
      eigenes Ende, zuletzt eine weggenommene Zone (H3).

    Ohne Rückfrage festgelegt, nach der ersten Prüfrunde:
    - **Eine Zeile zum Lesen wird beurteilt, wo der Termin umzieht:**
      „Dieses und alle folgenden“, eine Einladung aus einer Datei und jedes
      andere Formular zum Lesen, das in einen anderen Kalender geht, wird
      abgelehnt wie ein Wähler, wenn der Kalender die Zone nicht behält (E4)
      oder kein eigenes Ende kennt (T4). Im eigenen Kalender nie (98a).
    - **„Nur dieser Termin“ in einen anderen Kalender** wird dort ein
      Einzeltermin mit Wählern, wie eine markierte Zeile (2c), denn die
      Editoren lösen ihn aus der Serie; gewählte Zonen bleiben (139a). H6
      fragt nur den Kalender, der das Vorkommen behält.
    - **Ein Kalender ohne Zonen („none“)** schreibt für einen Termin mit
      Uhrzeit keine Zone und zeigt keine Zeile, auch für einen Termin, der
      dorthin umzieht, und für ein Formular zum Lesen; abgelehnt wird
      nichts. Ganztägig gilt weiter 47a.
    - **Welche Zeile der Kern als geöffnet liest:** den Serienkopf für die
      ganze Serie und für „Dieses und alle folgenden“, die eigene Zeile des
      Vorkommens für „Nur dieser Termin“. Gemessen wird (138a) am Beginn,
      mit dem die Felder öffneten, für die ganze Serie aus einem Vorkommen
      also an dem des Vorkommens.
  - **2d-3 — Teil 2.** Gebaut: zwei weitere Operationen derselben Frage.
    (Was dieser Schritt und seine Festlegungen über ein Umschalten sagen,
    das fragt oder wartet, gilt seit 2e-1 für das Speichern danach, H8.)
    Wählen (`choose`): Die Zeile der geltenden Zone ändert nichts und trennt
    nichts (120a), auch in einer anderen Schreibweise derselben Zone. Jede
    andere Zone, so geschrieben, wie dieses Gerät sie nutzen kann (117a),
    gilt am Rand als einzeln gewählt; der andere Rand zieht mit, solange er
    nicht selbst einzeln gewählt wurde (E9). Jeder Rand, dessen Uhr sich
    ändert, zieht um: ein neuer Termin mit den getippten Zeiten, alles
    Gespeicherte mit seinen Zeitpunkten. Gefragt wird nach der Serie, wo
    Gespeichertes bearbeitet wird und wiederholt, die Wahl die Zone des
    Beginns auf eine andere Uhr setzt als die, auf der die Regel steht, und
    der Beginn einen Zeitpunkt nennt (das Ende auch, wo es mitzieht). Nie
    bei einem neuen Termin, einem Einzeltermin, „Nur dieser Termin“ oder
    einer Wahl am getrennten Ende. Umschalten (`switch`): Wiederholung,
    ganztägig, Kalender oder Umfang; der Kern sagt, welcher Rand wie
    umzieht, holt eine Frage nach, die eine Wahl nicht stellen konnte (bei
    ausgeschalteter Wiederholung, bei „Nur dieser Termin“ vor der ganzen
    Serie, bei „Dieses und alle folgenden“ nach einer Antwort für die ganze
    Serie), oder sagt, warum sie warten muss (138a), und welchen der beiden
    Sätze der H2 die Zeile sagt. Seit 2e-1 (H8) fragt und wartet ein
    Umschalten nicht mehr; das tut das Speichern danach. Seit 2g-1 (H11)
    fragt auch das nichts mehr für „Dieses und alle folgenden“: Der
    Wechsel dorthin lässt die Antwort für die ganze Serie fallen.

    Ohne Rückfrage festgelegt, beim Bauen (Toni kann es ändern):
    - **Eine Wahl, die nicht geht, antwortet `null`:** wo kein Wähler steht,
      wo die Wahl wartet (138a) und wo „Keine eigene Zeitzone“ eine
      gespeicherte Zone wegnähme (H3). Die Ansicht sagt schon, warum.
    - **Ein mitziehender Rand auf derselben Uhr bleibt, wie er ist,** wenn
      dieses Gerät seine Schreibweise nutzen kann: Er gilt nicht als
      gewählt und wird in seinem eigenen Kalender nicht abgelehnt (98a).
      Eine andere Schreibweise derselben Uhr ist auch kein Umzug der
      Felder.
    - **Die Uhr der Regel** (`rule_clock`) hält die Zone, auf die die letzte
      Antwort des Kerns Regel und Ausnahmen gesetzt hat. Ohne sie steht eine
      gespeicherte Serie auf der gespeicherten Zone ihres Beginns (die einer
      Datei auch, nach der ersten Prüfrunde) und eine hier getippte Regel
      auf der Zone des Beginns; eine getippte Regel wird darum beim
      Umschalten nur nach einer solchen Antwort gefragt und wartet nie,
      denn sie hat keine gespeicherten Ausnahmen.
    - **Wie ein Umschalten die Felder bewegt,** die erste passende Regel
      gilt: ganztägig ein oder aus behält die getippten Daten und Zeiten;
      die Wiederholung ein oder aus behält die Zeitpunkte (H2); auf die Uhr
      des Geräts bleiben die Zeitpunkte; ein unberührter Rand eines neuen
      Termins behält die getippten Zeiten auf der Uhr, die sein Kalender ihm
      gibt (22a); alles andere behält die Zeitpunkte.
    - **Die Sätze der H2** sagt die Zeile nur, wo die Wiederholung
      umschaltet und die Uhr des Beginns wirklich zwischen der des Geräts
      und UTC wechselt; auf einem Gerät auf UTC nie.

    Ohne Rückfrage festgelegt, nach der ersten Prüfrunde:
    - **Eine Serie, die ganztägig geöffnet wurde,** steht auf keiner Uhr,
      ihre Regel auf Tagen. Schaltet „Ganztägig“ aus, steht sie auf der
      Vorgabe (46a), die dann auch ihr Beginn bekommt: nichts wird gefragt,
      nichts wartet. Erst eine andere Zone danach wartet aufs Speichern
      (138a), auch eine, die bei ausgeschalteter Wiederholung oder bei „Nur
      dieser Termin“ gewählt wurde, sobald wieder die Serie gilt (nach der
      zweiten Prüfrunde); die einer Datei wird gefragt.
    - **Die Serie aus einer Datei** steht auf der Zone der Datei wie eine
      gespeicherte, denn ihre Ausnahmen stehen dort: Eine Wahl bei
      ausgeschalteter Wiederholung wird gefragt, sobald sie wieder
      wiederholt. Sie wartet nie, denn der Kern wird an keinem gespeicherten
      Beginn gemessen, und ihr Ende bleibt das getippte (141a).
    - **„Dieses und alle folgenden“ nach einer Antwort für die ganze Serie:**
      Der Rest steht auf der Zone der Serie zum Lesen, die Regel aber noch
      dort, wohin die Antwort sie gesetzt hat. Der Wechsel fragt, zurück auf
      die Zone der Serie, oder wartet wie die ganze Serie (138a); das Ende
      ist das der Serie, kein getipptes. Ganztägig und in einem Kalender
      ohne Zonen steht der Rest auf keiner Uhr: Gefragt wird erst, wenn er
      wieder eine Zone zeigt (nach der zweiten Prüfrunde). Mit H11 überholt
      (2g-1): Der Wechsel weg von der ganzen Serie lässt die Antwort fallen,
      und der Rest fragt nie.
    - **Tauscht der Umfang die Zeile** (das Vorkommen und der Serienkopf),
      verknüpft der Kern jeden Rand, den keine Wahl berührt hat, wie die
      neue Zeile öffnet (E9). Gewählte Ränder und die Uhr der Regel bleiben;
      seit 2g-1 (H11) fällt die Uhr der Regel, wo der Umfang die ganze Serie
      verlässt (`dropsAnswer`).
    - **Das getippte Ende** gilt nur, wo die Regel höchstens einmal am Tag
      wiederholt (`endIsADay`, wie `chooseZone` in `shared`): Eine Regel nach
      Stunden hält einen Zeitpunkt als Ende, den der Kern mitbewegt.
    - **Die Sätze der H2 nur beim Umschalten der Wiederholung,** nie beim
      Umfang, auch wo dabei aus einer Serie ein Einzeltermin wird. Ein Gerät
      auf einer Zone, die tzdata nicht kennt, sagt sie (seine Serie steht
      auf UTC, 26a, seine Felder nicht); still bleibt nur ein Gerät auf UTC.
    - **Ein Umschalten fragt nur,** wo der Beginn einen Zeitpunkt nennt, und
      das Ende auch, wo beide Ränder umziehen, wie bei einer Wahl.

    Ohne Rückfrage festgelegt, nach der zweiten Prüfrunde:
    - **Ein Name, den tzdata nicht kennt, ist keine Schreibweise von UTC,**
      auch wenn der Kern ihn so liest (26a): Die Zeile UTC oder „Keine eigene
      Zeitzone“ ersetzt ihn, am gewählten Rand wie am mitziehenden, wo der
      Kalender eine Zone nehmen kann (H3, nach der dritten Prüfrunde). Die
      Zonenliste zeigt ihn als eigene Zeile „nicht lesbar“, die ihn behält.

    Ohne Rückfrage festgelegt, nach der dritten Prüfrunde:
    - **Ein Umschalten misst die Felder dort, wo sie landen:** Behält ein
      Rand beim Umzug die getippten Daten und Zeiten (ganztägig aus), nennt
      er auf der neuen Uhr einen anderen Zeitpunkt, und Warten und Frage
      (138a) richten sich nach diesem. Eine Zeit, die die neue Uhr
      überspringt, nennt keinen; zeigt die Uhr sie zweimal, gilt die
      frühere, wie beim Tippen. Ein Gerät auf einer Zone, die tzdata nicht
      kennt, behält ohne getippte Werte (vierte Prüfrunde) die Zeitpunkte,
      wie die Hülle sie gibt. Dafür liest das Formular tzdata und steht
      wie die Wanduhr hinter dem Merkmal `zones`; beide Türen schalten es
      ein. Seit 2e-1 abgelöst: Ein Umschalten misst nichts mehr (H8); das
      Speichern danach misst die Zeitpunkte, die die Felder der Hülle nach
      dem Umzug nennen, und das Formular liest kein tzdata mehr.
    - **Eine ganztägig geöffnete Serie bleibt auf der Vorgabe, die ihr Beginn
      bekam,** als „Ganztägig“ zuletzt ausging: Ändert ein anderer
      Kalender danach die Vorgabe (22a), zieht nur der Beginn um, und das
      wird gefragt oder wartet wie jeder Uhrwechsel des Beginns. Wechselt
      der Kalender, solange sie ganztägig ist, steht sie auf der Vorgabe
      des neuen.
    - **H3 zählt jeden gespeicherten Namen außer denen für UTC als Zone,**
      auch einen, den tzdata nicht kennt, wie die Leser und `clears_zones`:
      Dort ist „Keine eigene Zeitzone“ nicht wählbar, und ein Formular, das
      ihn wegnimmt, wird abgelehnt. Auch die eigene Zeile eines Geräts auf
      einem solchen Namen ist eine Zone.

    Ohne Rückfrage festgelegt, nach der vierten Prüfrunde:
    - **Die Vorgabe der ganztägig geöffneten Serie gilt unter jedem
      Umfang:** Das Formular merkt sich die Vorgabe, die der Beginn beim
      letzten „Ganztägig aus“ bekam, auch unter „Nur dieser Termin“, und
      misst die Regel daran, sobald der Umfang wieder die Serie ist; ein
      Umfangswechsel verliert sie nicht. Schaltet ein Vorschlag Ganztägig
      und Kalender zugleich, ist es die Vorgabe des neuen Kalenders.
      „Ganztägig an“ vergisst sie.
    - **H3 gilt auch am Rand, der mitzieht:** Sind Beginn und Ende
      verbunden (E9) und verlöre der andere Rand bei „Keine eigene
      Zeitzone“ einen gespeicherten Namen, ist die Wahl auch hier nicht
      möglich und die Zeile markiert, auch an einem Rand, der selbst ohne
      Zone gespeichert ist. Das Verbinden selbst bleibt, wie E9 es
      entschieden hat: Ein UTC-Name, ein unbekannter Name und keine Zone
      sind für das Verbinden eine Uhr.
    - **Die Hülle nennt die getippten Daten und Zeiten mit**
      (`start_typed`, `end_typed`, `JJJJ-MM-TTTHH:MM`): Ein Umschalten
      liest sie auf der neuen Uhr. So zählt auch eine Zeit, die die Uhr
      des Geräts überspringt und die die Laufzeit darum verschoben hat,
      und ein Gerät auf einer Zone, die tzdata nicht kennt, stört nicht.
      Fehlen sie, liest der Kern die Zeitpunkte auf der alten Uhr wie nach
      der dritten Prüfrunde. Seit 2e-1 entfallen: Die Hülle zieht die
      Felder selbst um und nennt dem Speichern die Zeitpunkte, wo sie
      gelandet sind.

    Ohne Rückfrage festgelegt, nach der fünften Prüfrunde (danach endete
    die Prüfung nach der Abbruchregel: zwei Runden in Folge brachten nur
    Folgen der Runde davor):
    - **Die Vorgabe merkt sich das Formular, sobald es Zeiten bekommt:**
      bei „Ganztägig aus“ auch auf der eigenen Zeile eines geänderten
      Vorkommens, die keine Regel trägt (ein Anbieter speichert es so),
      und wenn ein Umfangswechsel ein Formular mit Zeiten auf die Zeile
      der ganztägigen Serie bringt. Ganztägig vergisst sie, auf jeder
      Zeile. So urteilt ein geändertes Vorkommen wie eines, das nur aus
      der Serie errechnet ist.
  - **2d-4 — Türen:** WebAssembly und UniFFI (Kotlin, Swift) und ein Test
    durch das echte WebAssembly; `shared` hängt sie erst in 2e ein.
    Gebaut: `event_zone_form` ist eine Regel mit einer JSON-Frage; beide
    Oberflächen fragen sie wie jede Regel über `coreRule`. Festgenagelt durch
    eine Datei mit Antworten, `crates/cal-core/tests/fixtures/eventZoneForm.json`:
    25 Zeilen (seit 2e-1 28), jede eine Frage, wie die Editoren sie
    stellen, und die Antwort des Kerns, jede Operation mindestens einmal;
    der Kern, die Handy-Tür und vitest durch das echte WebAssembly lesen
    dieselbe Datei. Zwei Zeilen kamen mit der vierten Prüfrunde von 2d-3
    dazu: H3 am mitziehenden Ende und die getippten Zeiten (`startTyped`,
    `endTyped`); die getippten Zeiten nahm 2e-1 wieder heraus.
    Die Seite für Entwickler (`architecture.md`) nennt die Tür.

    Ohne Rückfrage festgelegt, beim Bauen (Toni kann es ändern):
    - **Eine Datei mit festgenagelten Antworten ist keine Vertragsdatei im
      Sinn von H7:** H7 schließt eine zweite Fassung der Regeln aus, die
      eine Vertragsdatei gegen den Kern hält. Die Regeln stehen nur im Kern;
      die Datei nagelt seine Antworten fest, damit beide Türen sie
      unverändert durchreichen, wie `seriesClockChange.json` und
      `groupZoneCarry.json` für ihre Türen.
    - **Die Antworten der Datei kommen vom Kern** und wurden Zeile für Zeile
      gegen die Entscheidungen gelesen, bevor sie festgenagelt wurden.
    - **JSON, das keine Frage ist,** ist auf dem Handy der Feldfehler
      „event zone form question“, auf dem Desktop eine Ausnahme; eine Frage
      mit einem Zeitpunkt, der kein RFC 3339 ist, antwortet `null`.

  Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **H5 auch bei einer Zone, die Intl auf diesem Gerät ablehnt** (alte
    Zonendaten unter Android): Ein Einzeltermin und „Nur dieser Termin“
    stehen über den Kern auf ihrer Uhr und lassen sich ändern. Nur eine
    Serie steht dann auf UTC, an beiden Rändern, wie bisher, denn die
    Ansichten lesen Serien über Intl. Das gilt für die Zone der Serie, die
    ihres Beginns; ein Ende allein auf einer solchen Zone steht über den
    Kern auf seiner Uhr wie bei einem Einzeltermin, und nichts wird
    abgelehnt (nach der ersten Prüfrunde). In der Liste eines Einzeltermins fehlt
    darum die Markierung des Geräts (2e, 2f). Wird ein solcher Einzeltermin
    zur Serie, gehen seine Felder mit denselben Zeitpunkten auf UTC, und die
    Zeile der Zone sagt es wie bei jeder Serie auf dieser Zone; Speichern
    wird abgelehnt, bis eine andere Zone gewählt ist, denn die Regel hat
    sich geändert. Das ist der Stand vor 2d, nur der Einzeltermin davor
    steht jetzt auf seiner Zone.
  - **H3 im Kern, gemessen am gespeicherten Rand:** „Keine eigene Zeitzone“
    lässt sich nicht wählen, wo der Kalender keine Zone nehmen kann und der
    Rand mit einer Zone gespeichert ist. Eine Zone ist dabei jeder
    gespeicherte Name außer denen für UTC, auch einer, den tzdata nicht
    kennt (nach der dritten Prüfrunde von 2d-3). Ein neuer Termin, ein Rand
    ohne gespeicherte Zone (auch nach einer versehentlichen Wahl) und ein
    Termin, der in einen anderen Kalender geht, behalten die Zeile
    wählbar: Dort nimmt das Speichern keine Zone weg. Ausnahme: Zöge der
    verbundene andere Rand mit und verlöre dabei einen gespeicherten
    Namen, ist sie auch an einem Rand ohne gespeicherte Zone markiert
    (nach der vierten Prüfrunde von 2d-3). Gilt am Rand schon keine Zone, ist
    die Zeile der Stand und nicht markiert. Wer einem gespeicherten Rand in
    einem anderen Kalender „keine“ gibt und in den eigenen zurückwechselt,
    dessen Speichern wird abgelehnt.
  - **„Dieses und alle folgenden“** zeigt die Zonen, die der Rest der Serie
    bekommt: die Vorgabe, wo die Serie ganztägig war und jetzt Uhrzeiten hat,
    keine, wo sie ganztägig wird, sonst die der Serie.
  - **H2 je Rand:** Wird ein Einzeltermin zur Serie, behält ein Rand mit
    Zone sie (E6), und ein Rand ohne Zone (auch ein UTC-Name oder ein Name,
    den tzdata nicht kennt) bekommt die Zone des Geräts (117a). So bleibt
    jeder Rand auf seiner Uhr, und keiner geht still auf UTC. Die Frage
    „Trotzdem speichern?“ (22a) kommt nur für den Beginn, denn nur er ist
    die Uhr der Serie; ein Ende, dessen Gerätezone der Kalender nicht
    speichern kann, bleibt ohne Zone.
  - **Eine Zeile mit `zones_read_only`, in einen anderen Kalender
    verschoben,** ist dort ein Einzeltermin mit Wählern (2c).
  - **Ganztägig geöffnet, jetzt mit Uhrzeit:** Eine Zone, die die
    ganztägige Zeile trotzdem nennt, gilt nicht; die Vorgabe gilt.
  - **Der Umfang im Formular** („Nur dieser Termin“, alle, „dieses und alle
    folgenden“) wechselt wie ein Umschalten: Die Ränder ziehen um, und der
    Kern fragt wie bei einer Wahl am Beginn, wo jetzt eine gespeicherte Serie
    auf einer anderen Zone stünde. Seit 2e-1 (H8) fragt das Speichern danach.
  - **Wer wartet** („Speichere zuerst den geänderten Beginn“, 138a),
    entscheidet der Kern; die Editoren geben jedem gespeicherten Termin den
    Beginn, an dem sie messen.
- **2e-1 — der Kern nach H8 bis H10.** Gebaut: Ein Umschalten (`switch`)
  geht immer durch; es sagt, welcher Rand wie umzieht, und fragt und wartet
  nicht mehr. Das Speichern (`save`) nennt die Uhränderung der Serie, die
  noch aussteht (`clockChange`): die Frage (von welcher Zone auf welche),
  ob und woran sie wartet, und den Stand, den die Antwort „ändern“ bringt
  (`answered`, die Regel auf der neuen Uhr). Gemessen wird an den
  Zeitpunkten, die die Felder der Hülle nach dem Umzug nennen. Eine neue
  Operation, `keepRuleZone`, setzt den Beginn zurück auf die Zone der Regel,
  für „Zeitzone nicht ändern“ (H9) und für Ja bei H10; das Ende zieht mit,
  wo es verbunden ist, beide mit ihren Zeitpunkten, und gefragt wird
  nichts. Die Ansicht sagt je Rand, ob seine Liste die Zonen markiert, die
  Intl auf diesem Gerät ablehnt (`marksUnusable`): am Beginn einer Serie
  und an ihrem Ende, solange der Beginn ihm folgt; nie bei einem
  Einzeltermin (H5), nie an einem Ende auf eigener Uhr und nie, wo kein
  Wähler steht. Die Datei mit den Antworten hat 28 Zeilen.

    Ohne Rückfrage festgelegt, beim Bauen (Toni kann es ändern):
    - **Das Formular liest kein tzdata mehr** und steht nicht mehr hinter
      dem Merkmal `zones`, in jedem Build: Das Speichern misst die
      Zeitpunkte, die die Hülle nennt, nachdem sie die Felder umgezogen
      hat; die getippten Daten (`start_typed`, `end_typed`) entfallen.
      Behält ein Umzug die getippten Zeiten (ganztägig aus), nennen die
      Felder auf der neuen Uhr die Zeitpunkte, die das Speichern misst.
      Nennt ein Rand keinen (eine Zeit in der Lücke), behält die Hülle bei
      einem Umzug beider Ränder die getippten Zeiten beider.
    - **Wartet das Speichern, weil ein Feld keinen Zeitpunkt nennt**
      (`times`), ist das die Ablehnung der Zeiten unter ihrem Feld (H5),
      die vor dieser Frage kommt, keine Rückfrage nach H10.
    - **„Zeitzone nicht ändern“ macht einen Rand wieder unberührt,** wo die
      Zone der Regel die ist, die er ohne Wahl hätte: Er wird dann wie
      gelesen geschrieben (3a) und in seinem eigenen Kalender nicht
      abgelehnt (98a). Verglichen wird die Uhr, nicht die Schreibweise:
      Ein Ende auf `Europe/Kiev` neben einer Regel auf `Europe/Kyiv` bleibt
      unberührt und wird nicht umbenannt. Sonst gilt die Zone der Regel als gewählt und wird
      gemessen wie jede Wahl: Kann der neue Kalender sie nicht speichern,
      lehnt das Speichern ab (E4, 139a).
    - **Ein Ende auf eigener Uhr bleibt,** wo der Beginn zurückgeht (E7);
      ein verbundenes Ende auf derselben Uhr bleibt, wie es ist (wie beim
      Wählen).
    - **`keepRuleZone` antwortet „unverändert“, wo nichts aussteht,** und
      sonst `null` am Rest einer Serie („Dieses und alle folgenden“): Dort
      steht kein Wähler, die Zonen der Serie stehen zum Lesen da; was dort
      beim Speichern gilt, kommt mit 2g. Auch ein Zeitpunkt, der kein
      RFC 3339 ist, antwortet `null`. Seit 2g-1 (H11) steht am Rest nie
      etwas aus: `keepRuleZone` antwortet dort „unverändert“, `null` nur
      noch für einen solchen Zeitpunkt.
    - **Die Antwort „ändern“ ist ein Stand,** den die Hülle übernimmt und
      mit dem sie das Speichern wiederholt; danach steht nichts mehr aus.
    - **Die Markierung der Liste kommt vom Kern** (`marksUnusable`), nicht
      aus einer Regel in `shared`: Ob der Beginn einer Wahl am Ende folgt,
      ist E9, und das gehört nach H7 in den Kern.
    - **Die Frage beim Speichern bekommt einen dritten Knopf „Abbrechen“:**
      Escape und Schließen speichern nichts (H9), und so geht es auch ohne
      Escape, auf dem Handy wie auf dem Desktop (kommt mit 2f).
    - **Auch der Umfang im Formular ist ein Umschalten nach H8:** Er geht
      durch, und was er auslöst, fragt das Speichern. Den Umfang im
      Formular bringt 2g (am Desktop 2g-2d).
- **2e-2 — `shared` und die Wörter** (deutsch und englisch). Gebaut, von
  keinem Editor gerufen: `shared/eventZoneForm.ts` ist die Hülle um die Tür
  (`installEventZoneFormRules` auf dem Desktop, im Handy und in vitest), eine
  Funktion je Operation, die Eingaben aus dem, was ein Editor hält (Kalender,
  geöffnete Zeile, Zeitpunkte der Felder, die Namen, die Intl auf diesem
  Gerät ablehnt), die Felder nach den Umzügen des Kerns (zwei Ränder, die
  gleich umziehen, als Paar) und die Schritte um die Antworten: eine Wahl
  fragt sofort (138a), ein Umschalten geht durch, das Speichern fragt oder
  wartet (H8 bis H10). `shared/zoneEdgeText.ts` hat die Wörter je Rand:

  | Schlüssel | Deutsch |
  |---|---|
  | `zone.startTitle`, `endTitle`, `bothTitle` | Zeitzone Beginn, Zeitzone Ende, Zeitzone Beginn und Ende |
  | `zone.startButton`, `endButton` | Zeitzone Beginn: {Eintrag}, Zeitzone Ende: {Eintrag} |
  | `zone.announce.picked` + `followed` | „Zeitzone Beginn: New York. Zeitzone Ende ebenfalls New York.“; auf die Uhr des Geräts „Zeitzone Ende ebenfalls ohne eigene Zeitzone.“ (`followedNoOwnZone`) |
  | `zone.announce.typed` / `typedStart` / `typedEnd` | „Die Uhrzeiten bleiben wie getippt und gelten jetzt auf dieser Uhr: …“, je Rand „Die Startzeit / Endzeit bleibt …“ |
  | `zone.announce.startMoved` / `startMovedEvent` | „Die Serie / Der Termin beginnt jetzt am … auf dieser Uhr.“ |
  | `zone.announce.sameInstantEvent` / `Series` / `Start` / `End` | „Der Termin / Die Serie beginnt zum selben Zeitpunkt: … auf dieser Uhr.“, „Der Beginn / Das Ende bleibt zum selben Zeitpunkt: …“ |
  | `zone.announce.unchanged`, `saveStartFirst`, `validTimesFirst` | „Zeitzone Beginn nicht geändert: …“ |
  | `zone.announce.refused` | „Zeitzone Beginn nicht geändert, denn die Serie lässt sich so nicht verschieben: sie …“ |
  | `zone.endZoneRefused` | „Dieser Kalender behält für das Ende keine eigene Zeitzone. Wähle für Beginn und Ende dieselbe Zeitzone oder einen anderen Kalender.“ (T4) |
  | `zone.keepsZoneSave` | „Dieser Kalender kann einem Termin seine Zeitzone nicht nehmen. Wähle unter Zeitzone Beginn eine Zeitzone.“ (H3) |
  | `zone.repeatOnStart` und Verwandte | „Zeitzone Beginn: UTC. Die Zeiten stehen jetzt auf dieser Uhr: …“, auf zwei Uhren „Die Startzeit steht jetzt …“ (H2) |
  | `zone.keepRuleZone` | „Ohne neue Zeitzone speichern?“: „Die neue Zeitzone Beginn kann erst gelten, wenn der geänderte Beginn gespeichert ist. Ohne sie bleibt die Serie auf Berlin. Ohne neue Zeitzone speichern?“ Ja, Nein (H10) |
  | `zone.keepRuleZone.refused`, `why`, `undo` | „Die neue Zeitzone Beginn kann erst gelten, wenn der geänderte Beginn gespeichert ist. Auf Berlin lässt er sich nicht speichern: dieser Kalender kann diese Zeitzone nicht speichern. Setze zuerst den Beginn zurück.“; ein Ende auf einer anderen Zone „… die Zeitzone New York des Endes …“ (`why.not_storable_end`) |
  | `zone.keepRuleZone.undoAllDay` | „Schalte „Ganztägig“ wieder ein oder wähle einen anderen Kalender.“ statt `undo`, bei einer Serie, die ganztägig öffnete |
  | `seriesTimeZone.question.refused.keep` | „Auf Berlin bleiben geht nicht: dieser Kalender kann diese Zeitzone nicht speichern.“, in der Wochentag-Frage beim Speichern statt „Zeitzone nicht ändern“ |
  | `seriesTimeZone.question.otherZone` | „Wähle eine andere Zeitzone oder einen anderen Kalender.“, wo dazu keine Antwort geht |
  | `seriesTimeZone.question.putBack` | „Wähle eine andere Zeitzone, oder setze geänderte Zeiten und Wiederholung zurück; dann lässt sich die Serie auf Berlin speichern.“, statt `otherZone`, wo das Gerät die alte Zone nicht verwenden kann (26a) |
  | `zone.keepRuleZone.notStorable` | „Dieser Kalender kann die Zeitzone Tokyo nicht speichern.“: der Grund von „Ohne neue Zeitzone speichern?“, wo die Rückfrage überholt, dass der Kalender die neue Zone des Beginns nicht speichert |
  | `seriesTimeZone.question.titleNone` + `messageNone` | „Neue Zeitzone nicht möglich“: „Die Serie lässt sich nicht auf Tokyo umstellen: …“, die Wochentag-Frage beim Speichern ohne Antwort, die geht |
  | `seriesTimeZone.noOwnZone` | „Keine eigene Zeitzone (Uhr dieses Geräts)“ (E10) |
  | `seriesTimeZone.unreadableSingle` | „… (Aperio kann diese Zeitzone nicht lesen; die Zeiten stehen auf der Uhr dieses Geräts)“ |
  | `seriesTimeZone.mark.keepsZone` | „… (dieser Kalender kann einem Termin seine Zeitzone nicht nehmen)“ (H3); die UTC-Zeile einer Serie mit `keepsZoneUtc` „… (UTC hieße hier keine Zeitzone, und …)“ |
  | `seriesTimeZone.countNoOwnZone`, `countWithNoOwnZone` | „Keine eigene Zeitzone“, „Keine eigene Zeitzone und 3 Zeitzonen“ |

  Die Wochentag-Frage beim Speichern hat dazu „Abbrechen“
  (`dialogs.cancel`). Eine Prüfung hält Deutsch und Englisch auf denselben
  Schlüsseln und die Zonenwörter auf denselben Platzhaltern.

    Ohne Rückfrage festgelegt, beim Bauen (Toni kann es ändern):
    - **Die Zeiten einer Ansage kommen aus den Feldern selbst,** Datum und
      Uhrzeit auf der Uhr ihres Rands, so wie getippt: So sagt auch ein Rand
      auf einer Zone, die Intl auf diesem Gerät ablehnt, seine eigenen
      Zeiten (H5). Wo ein Feld keinen Zeitpunkt nennt, fehlen die Zeiten.
    - **Eine Wahl, die einen Rand allein umzieht,** nennt nur seine Zeit
      („Das Ende bleibt zum selben Zeitpunkt: …“); zieht sie beide um, nennt
      sie die Spanne.
    - **Der Wiederholungs-Satz auf zwei Uhren** nennt die Uhr des Beginns
      und nur seine Zeit; „Zeitzone Beginn“ statt „Zeitzone der Serie“, wie
      der Knopf (T12).
    - **Die Sätze nach der Endzeit:** eine Zone, die das Gerät ablehnt, und
      eine, die der Kalender nicht speichert, je Zone einmal, beschriftet mit
      den Rändern, die sie tragen („Zeitzone Beginn und Ende“); ein eigenes
      Ende, das der Kalender nicht behält, unter „Zeitzone Ende“.
    - **Eine Ablehnung kommt vor der Uhränderung:** Wird das Speichern
      abgelehnt, fragt es nicht erst nach den Wochentagen; „Zeitzone nicht
      ändern“ wäre ohnehin eine Wahl wie jede andere. Nicht, wo die neue
      Uhr auf den verschobenen Beginn wartet: Dort lässt sich am Beginn
      keine Zone wählen, „Wähle eine andere Zeitzone“ ginge nicht, und
      „Ohne neue Zeitzone speichern?“ (H10) kommt zuerst, wo das Bleiben
      auf der alten Zone die Ablehnung behebt (`wait.refusal`). Kann der
      Kalender die neue Zone des Beginns nicht speichern, nennt die
      Rückfrage das als Grund: „Dieser Kalender kann die Zeitzone Tokyo
      nicht speichern. Ohne sie bleibt die Serie auf Berlin. Ohne neue
      Zeitzone speichern?“ Jede andere Ablehnung behält den Grund des
      Wartens: Eine Zone, die das Gerät nicht verwenden kann (26a), kann
      gelten, sobald der Beginn gespeichert ist, und eine Ablehnung des
      Endes oder von „keine Zone“ ist nicht die der neuen Zone, „Ohne sie“
      zeigte sonst auf eine andere (Prüfrunde 7). Eine Ablehnung der Zone,
      die das Ende zeigt (nicht speicherbar, oder keine, wo der Kalender
      keine nehmen kann), kommt weiter zuerst, wo der Wähler des Endes
      nicht wartet (der Beginn steht allein), denn dort lässt sie sich
      beheben (`metAtTheEnd`), auch vor einer Ablehnung des Beginns, die
      das Bleiben behebt: Danach fragt H10 mit deren Grund. Nicht „kein
      eigenes Ende“ (`end_zone`): Mit der alten Zone vergleicht der Kern das
      Ende mit ihr, die kein Feld zeigt; wer am Ende die Zone des gezeigten
      Beginns wählt, wie die Ablehnung sagt, träfe sie wieder. Dort heißt
      es „Setze zuerst den Beginn zurück.“ (`keepRefused`).
    - **Eine Uhränderung, deren Antworten nicht geschrieben werden können,**
      fragt beim Speichern trotzdem: Die Frage nennt die Gründe, und es
      bleiben „Abbrechen“ und, wo die alte Zone gespeichert werden kann,
      „Zeitzone nicht ändern“. Eine, die nicht zu fragen braucht, gilt
      still, und das Speichern geht weiter.
    - **Ein Warten auf gültige Zeiten beim Speichern** ist die Meldung über
      ungültige Zeiten, die es schon gibt, keine Rückfrage nach H10.
    - **Die Feldnamen im Konfliktdialog** („Zeitzone Beginn“, „Zeitzone
      Ende“) kommen erst mit 2f, wenn auch die Editoren so heißen; bis dahin
      sagen beide die alten Wörter.
    - **Eine Antwort, die ohne Frage gilt, kommt mit** (`ZoneApplied.answer`),
      wie eine gewählte: Der Editor hält sie für das Speichern, das mit
      ihren Minuten die geänderten Vorkommen (95a) und die Kopien (143a)
      mitnimmt.
    - **Die Frage nach H10 nennt erst beide Gründe, dann die Frage:** „…
      Ohne sie bleibt die Serie auf Berlin. Ohne neue Zeitzone speichern?“
      So bleiben beide Sätze, wo das Speichern zwei Fragen zu einer
      zusammenlegt (dort zählt nur die Frage der ersten).
    - **Eine Wahl, die keine Antwort schreiben kann,** sagt „…, denn die
      Serie lässt sich so nicht verschieben: sie …“; das „sie“ der Gründe
      meint die Serie, nicht die Zeitzone.
    - **Die Zeile ohne Zone eines Einzeltermins** nennt keinen anderen Namen
      von UTC („auch GMT“), auch wo die Suche sie über ihn fand: Sie ist die
      Uhr des Geräts. Die UTC-Zeile einer Serie in einem Kalender, der keine
      Zone nehmen kann, sagt, dass UTC dort keine Zone hieße; Gerätekalender,
      die einzigen solchen Kalender, haben keine Serien (P1).
    - **Eine ganze Serie, aus einem Vorkommen geöffnet,** fragt nach ihrem
      eigenen Beginn (`RuleFacts.fromOccurrence`), nicht nach dem des
      Vorkommens in den Feldern, und die Wochentag-Frage nennt ihn. Eine
      Antwort rückt das Vorkommen so, wie der Kern jedes Vorkommen der
      Serie rückt (`movedSlots`): um ihre Wandminuten von seiner Zeit auf der
      alten Uhr. Ihr erstes Vorkommen ist ihr Beginn und steht, wo die
      Antwort ihn hinsetzt. Ein geändertes Vorkommen behält seine eigenen
      Zeiten, denn das Speichern rückt nur seinen Platz in der Serie (95a);
      einen Beginn, den der Kern nicht rückt oder der kein Vorkommen nennt,
      lässt die Antwort stehen. Wo die Antwort das Vorkommen gerückt hat,
      misst das Formular danach an seinem neuen Platz
      (`ZoneApplied.baselineStart`), und die Ansage spricht vom Termin: „Der
      Termin beginnt jetzt am …“, denn die Felder zeigen ihn, nicht den
      Beginn der Serie. Solange die Serie nicht geladen ist, fragt der Editor
      nichts; er lädt sie zuerst, wie sein Speichern.
    - **„Ja“ nach H10 muss speichern:** Würde auch die alte Zone abgelehnt
      (26a, E4, 139a), fragt das Speichern nicht, sondern sagt, dass beides
      nicht geht: „… Auf Berlin lässt er sich nicht speichern: dieses Gerät
      kann diese Zeitzone nicht verwenden. Setze zuerst den Beginn zurück.“
      (`keepRefused`); danach fragt das Speichern nach der neuen Zone, die
      es auch dann noch ablehnen kann. Bei einer Serie, die ganztägig
      öffnete, wartet der Kern, was auch ihr Beginn sagt (138a); dort heißt
      der Ausweg „Schalte „Ganztägig“ wieder ein oder wähle einen anderen
      Kalender.“ (`undo: 'allDay'`): „Ganztägig“ an speichert ohne Zone,
      ein anderer Kalender, der sie speichert, auf der alten Zone. Steht das
      Ende auf einer anderen Zone, die der Kalender nicht speichert, nennt
      der Satz sie. Im Rest von „Dieses und alle folgenden“, dessen
      Speichern 2g baut, behält der Kern keine Zone (seit 2g-1 steht dort
      nichts mehr aus, H11).
    - **„Zeitzone nicht ändern“, das abgelehnt würde, fehlt:** Würde das
      Speichern mit der alten Zone abgelehnt, lässt die Wochentag-Frage beim
      Speichern den Knopf weg und sagt warum: „Auf Berlin bleiben geht
      nicht: …“ (`keepRefusal`). Sonst verlöre die Wahl die neue Zone, und
      das Speichern lehnte trotzdem ab. Geht auch keine Antwort, endet die
      Frage mit dem Ausweg: „Wähle eine andere Zeitzone oder einen anderen
      Kalender.“; kann das Gerät die alte Zone nicht verwenden (26a), hilft
      kein Kalender, und sie endet mit „Wähle eine andere Zeitzone, oder
      setze geänderte Zeiten und Wiederholung zurück; dann lässt sich die
      Serie auf Berlin speichern.“ Nur
      beim Speichern (`atSave`); bei einer Wahl im Wähler
      heißt „Zeitzone nicht ändern“, die Wahl nicht zu nehmen.
    - **Geänderte Zeiten (26a)** misst die Hülle an den Zeitpunkten und der
      Regel, mit denen das Formular öffnete (`ZoneReference`), nicht an
      einem leeren Zeitpunkt: Ein getippter Beginn bleibt geändert, auch
      nachdem eine Wahl ihn auf eine andere Uhr gesetzt hat, und die
      Reihenfolge von Tippen und Wählen ändert nichts. Was eine Antwort des
      Kerns rückt, ist keine Änderung, denn der Kern rechnet es auf der
      echten Uhr der Serie: Wo das Formular noch auf dem Bezug stand, rückt
      der Bezug mit (`answeredReference`), Zeiten und Regel je für sich.
      Sonst lehnte ein Gerät, das die neue Zone nicht kennt, nach der
      Wochentag-Frage jede Antwort ab.
    - **Die Wochentag-Frage ohne Antwort, die geht,** sagt jeden Grund
      einmal: „Die Serie lässt sich nicht auf Tokyo umstellen: …“.
    - **Die Zeile ohne Zone eines Einzeltermins zählt nicht als Zone:** Die
      Suche zählt „Keine eigene Zeitzone“ oder „Keine eigene Zeitzone und 3
      Zeitzonen“. Die Suche nach einem Abstand („+0“) findet sie nicht, denn
      die Uhr des Geräts hat keinen festen Abstand.
- **2f — beide Editoren schalten um:** „Zeitzone Beginn“ und „Zeitzone Ende“
  nach ihrer Zeit bei jedem Termin mit Uhrzeit (E1, E2, E4, E6, E7, E9, E10,
  T10, T12, H2, H3, H5); die Hilfe neu („Die Zeitzone eines Termins“). Die
  Zeile „Keine eigene Zeitzone“ bleibt markiert und gesperrt in der Liste, wo
  der Kalender `clears_zone` nein sagt (H3). Dazu
  schickt ein Ändern im Gerätekalender eine gewählte Zone in der Schreibweise
  der Plattform, eine gelesene weiter wie gelesen (2b). 2f in fünf Teilen
  (geplant waren drei; der Umbau beider Editoren in einem PR wäre nicht mehr
  zu prüfen gewesen):
  2f-1 der Host markiert die Ränder, deren Zone ein Ändern neu nennt, und
  der Gerätekalender schreibt nur sie in der Schreibweise der Plattform
  (gebaut, sichtbar ändert sich nichts); 2f-2 beide Editoren unsichtbar
  umgebaut (gebaut: Die Felder stehen je Rand auf ihrer Uhr,
  `onEdgeClocks` statt `fieldsOnView`, ein Rand, dessen Uhr gleich bleibt,
  bleibt, wie er ist; die Zonenwähler heißen `ZonePicker` und auf dem Handy
  weiter `ZonePickerDialog` und bekommen Titel, Zeitpunkt, Art, die
  H3-Markierung und die gesperrten Zonen vom Aufrufer; der Fokus kehrt zu
  dem Knopf zurück, den der Editor nennt, auf dem Desktop aus der
  Wochentag-Frage und dem „Nein“ von „Trotzdem speichern?“, auf dem Handy
  nach Wähler und Frage; die native Wochentag-Frage des Handys ist ein
  eigenes Modul, `mobile/src/state/weekdayAlert.ts`, mit der Umkehrung für
  Android und nur einer Antwort; `zoneAppliedSeries` nimmt die Zonen beider
  Ränder; der Rest einer Serie, der Uhrzeiten bekommt, fragt den Kern nach
  der Vorgabe, `deviceDefaultZone` mit den Angaben des Zielkalenders; die
  Prüfung, ob sich die Einladungsdatei geändert hat, zählt die Zone mit,
  E14. Ohne Rückfrage festgelegt: Der Dialog „Gruppe übertragen“ nennt dem
  Rest weiter keinen Kalender, also jede Vorgabe, wie bisher; die Editoren
  sagen `wall_times` statt `values`, wie der Kern); 2f-3 der Desktop
  schaltet um, 2f-4 das Handy, 2f-5 die Hilfe und der tote Code. Eine Zeile mit
  `zones_read_only` (die Vorkommen bei Microsoft 365, H4) zeigt ihre Zonen
  nur zum Lesen, keine Wähler, und bekommt keine Vorgabe (weder die Zone des
  Geräts nach E1 noch nach H2): Ein Speichern schickt ihre Zonen wie gelesen,
  also keine, und Graph schreibt UTC wie seit 2c. Ohne Rückfrage festgelegt
  (Toni kann es ändern): schon in 2f, nicht erst in 2g, denn Graph liest ein
  Vorkommen als Einzeltermin, und 2f bringt jedem Einzeltermin die Wähler
  und die Vorgaben; eine gewählte Zone wäre beim Zurücklesen wieder weg.
  Mit 2f heißen auch die Felder im Konfliktdialog „Zeitzone Beginn“ und
  „Zeitzone Ende“ (aus 2e-2). Die Wochentag-Frage beim Speichern kann vier
  Knöpfe brauchen („Abbrechen“, „Zeitzone nicht ändern“, zwei Antworten);
  Android zeigt im nativen Pop-up nur drei, dort nimmt das Handy den
  App-Dialog, wie bei der Frage nach dem Umfang. Die Wochentag-Frage beim
  Speichern bekommt `keepRefusal` und `ruleZone` des Schritts als
  `keepRefused`; fehlt `keep`, zeigen Desktop und Handy keinen Knopf
  „Zeitzone nicht ändern“. `zoneChangesOf` bekommt einen `ZoneReference`
  aus den Zeitpunkten und der Regel, mit denen das Formular öffnete, und
  der Editor rückt ihn nach jeder Antwort, die er anwendet, mit
  `answeredReference`; `appliedAnswer` bekommt die Frage des Schritts. Eine
  ganze Serie, aus einem Vorkommen geöffnet, gibt der Hülle den Beginn der
  Serie und ob das Vorkommen geändert ist (`RuleFacts.fromOccurrence`),
  erst wenn die Serie geladen ist; sie nennt in der Wochentag-Frage
  `question.start`, misst danach an `ZoneApplied.baselineStart` und sagt
  die Wahl mit `subject: 'event'`. Die Ansage nimmt
  `ZoneApplied.startMoved`. Nach einer Antwort ist ihr Beginn der der
  Antwort (`answer.start`), Regel und Ausnahmen die der Antwort. Ihr
  Speichern liest die Serie, wie die Antwort sie lässt
  (`zoneAppliedSeries`), und rückt die Plätze der geänderten Vorkommen um
  die Minuten der Antwort (`zoneShift`, 95a), wie bei der Serie selbst. Der
  Desktop schließt heute beides für `isOccurrence` aus, das Handy nur
  `zoneShift`; dort öffnet heute kein Weg ein Vorkommen als ganze Serie mit
  Zonenwahl. Die Änderung am Vorkommen misst jede Stelle, die sie liest, an
  der Serie, wie die Antwort sie lässt, und an `baselineStart` statt am
  geöffneten Vorkommen: das Speichern (`seriesTimesFromOccurrenceEdit`, auf
  dem Handy `seededOccurrence`) wie `ruleFrame`, aus dem das Feld
  Wiederholung, sein Satz und das Ende lesen (Desktop `ruleFrame` mit
  `wholeSeriesMaster` und `event`, Handy mit `seeded`). Sonst zählte die
  Antwort ein zweites Mal, und das Feld sagte „jeden Montag“, wo das
  Speichern Dienstag schreibt.

  **2f-3 gebaut, der Desktop:** Der Editor fragt den Kern nach Ansicht,
  Wahl, Umschalten und Speichern (`eventZoneView`, `pickEdgeZone`,
  `switchEdgeZones`, `zoneSaveStep`). Hinter der Startzeit steht der Knopf
  „Zeitzone Beginn: …“, hinter der Endzeit „Zeitzone Ende: …“; wo der Kern
  nur zeigt, eine Zeile zum Lesen mit demselben Titel, und bei ganztägig
  nichts. Wiederholung, Kalender und ganztägig schalten sofort um (H8); das
  Speichern stellt die Wochentag-Frage (H9) oder fragt „Ohne neue Zeitzone
  speichern?“ (H10). Ohne Rückfrage festgelegt, beim Bauen (Toni kann es
  ändern):
  - **Der Kern nennt die Zone der Regel** (`EventZoneView.ruleZone`): Nach
    einem Umschalten kann der Beginn auf einer anderen Uhr stehen als die
    Regel, bis das Speichern es klärt (H8). Das Feld Wiederholung liest
    und rückt die Regel derweil auf ihrer eigenen Uhr, nicht auf der des
    Beginns.
  - **Eine ganze Serie, beim Speichern ab ihrem Beginn neu geschrieben**
    (198), schreibt die Zonen, die der Kern nennt, ein eigens gewähltes
    Ende eingeschlossen. Sonst nähme das Neuschreiben das gespeicherte Ende
    (`tailSeriesFor` behält das Ende der Serie).
  - **Zurückgehaltene Formulare** („Nur dieser Termin“, die Wahl des
    Umfangs im Formular, eine ganze Serie aus einem Vorkommen, ein Formular
    nur zum Lesen) behalten bis 2g den alten Weg: ihre Uhr aus der alten
    Ansicht (`zoneFormView`: das Gerät, für die ganze Serie aus einem
    Vorkommen die Uhr der Serie), ihr Speichern wie bisher, keinen Knopf.
    Die ganze Serie aus einem Vorkommen öffnet die App heute nicht (für
    „Ganze Serie“ öffnet sie die Serie selbst); bis 2g hat sie keinen Knopf
    mehr.
  - **„Dieses und alle folgenden“** zeigt beide Ränder zum Lesen („…
    Ändern lässt sie sich, wenn du die ganze Serie bearbeitest“); lädt die
    Serie nicht, steht der Satz dazu mit dem Titel „Zeitzone Beginn“ an der
    Stelle des Beginns. Ihr Speichern bleibt bis 2g das alte des Rests.
  - **Die Wochentag-Frage beim Speichern:** „Abbrechen“ zuerst und mit dem
    Fokus, Escape bricht ab, und der Fokus bleibt auf „Speichern“. Nach
    einer Antwort oder „Zeitzone nicht ändern“ speichert der Editor von
    vorn, aus dem Formular, das die Antwort lässt, mit den Zusagen des
    ersten Versuchs; so prüft das zweite Speichern alles noch einmal.
  - **„Nein“ auf „Ohne neue Zeitzone speichern?“** setzt den Fokus einen
    Frame später auf „Zeitzone Beginn“, nach der Rückgabe des Dialogs an
    „Speichern“.
  - **Die Zeile zum Lesen einer Zeile ohne Zone** (die Vorkommen bei
    Microsoft 365, H4) sagt die Worte der Zeile ohne Zone aus der Liste,
    „Keine eigene Zeitzone (Uhr dieses Geräts)“: Das ist, was Aperio hält
    und schreibt. Die Alternative wäre ein Grund ohne Anbieternamen, etwa
    „Nicht bekannt: Aperio liest die Zeitzone dieses Termins nicht“.

  **2f-4 gebaut, das Handy:** Der Editor fragt den Kern wie der Desktop:
  dieselben Knöpfe „Zeitzone Beginn“ und „Zeitzone Ende“ hinter Start- und
  Endzeit (oder die Zeile zum Lesen), dasselbe Umschalten, dasselbe
  Speichern. Die Wochentag-Frage nach einer Wahl bleibt das native Pop-up
  (`showWeekdayAlert`); die beim Speichern (`showSaveWeekdayQuestion`) ist
  auf iOS ein natives Pop-up mit „Abbrechen“ als Abbruch, auf Android der
  App-Dialog (`EventScopeDialogHost`), wie die Frage nach dem Umfang.
  „Ohne neue Zeitzone speichern?“ ist ein natives Ja/Nein. Ohne Rückfrage
  festgelegt, beim Bauen (Toni kann es ändern):
  - **„Dieses und alle folgenden“ misst am geöffneten Vorkommen:** Auf dem
    Handy ist `original` die Serie; `baselineStart` nimmt dort den Beginn
    des Vorkommens, wie der Desktop, dessen `event` das Vorkommen ist.
  - **Geladene und importierte Termine öffnen auf der Uhr des Geräts**
    (`DEVICE_CLOCK`): Die Felder halten die gespeicherten Zeitpunkte, und
    schon der erste Render liest sie auf den Uhren, die der Kern nennt,
    ohne einen Zeitpunkt zu verschieben.
  - **Ein zurückgehaltenes Formular behält beim Umschalten die Felder, wie
    sie zu sehen waren,** und liest sie auf der neuen Uhr mit denselben
    Zeitpunkten, wie der Desktop. Bisher kamen auf dem Handy beim
    Umschalten von ganztägig die getippten Zeiten zurück.
  - **Wiederholung an oder aus** sagt die Uhr einmal, sobald die Auswahl
    zu ist, und nur, wo sich die Uhr des Beginns wirklich geändert hat
    (H2, `repeatClockSentence`).
  - **„Nein“ auf „Ohne neue Zeitzone speichern?“** setzt den Fokus nach dem
    Pop-up auf „Zeitzone Beginn“, wie das „Nein“ von „Trotzdem speichern?“.
  - **Eine Zonen-Absage beim Speichern** steht unter dem Formular und wird
    auf beiden Plattformen gesagt, wie bisher; „Datum ungültig“ aus dem
    Kern wie das bisherige „Datum ungültig“ (`showSaid`).
  - **Derselbe Kalender oder dieselbe Wiederholung noch einmal gewählt** ist
    kein Umschalten: Die Auswahl des Handys meldet auch sie, und die Felder
    nur neu geschrieben zählten als Änderung („Einladung senden“ sagte
    „Speichere zuerst“).

  **2f-5 gebaut, Hilfe und toter Code:** Die Hilfe (de und en) hat statt
  „Die Zeitzone einer Serie“ einen eigenen Abschnitt „Die Zeitzone eines
  Termins“ nach den wiederkehrenden Terminen, mit den Knöpfen je Rand, dem
  Mitziehen, „Keine eigene Zeitzone“, dem Umschalten und den Fragen beim
  Speichern; die Fehlersuche nennt „Zeitzone Beginn“. Aus `shared/` fallen
  die alten Wege der Wahl und des Speicherns (`chooseZone`,
  `zoneChoiceWait`, `answeredZone`, `withAllDay`, `calendarMoveMode`,
  `prefillMoveMode`, `unusableZoneRefusal`, `zoneSentences`,
  `followingHint`, `repeatClockAnnouncement`, `zoneSaveRefusal`,
  `zoneChoiceAnnouncement` und ihre Geschwister) mit ihren Tests und den
  Schlüsseln „Zeitzone der Serie“ (Titel, Knopf, Ansagen). Kern, WebAssembly
  und UniFFI verlieren nichts: Was die alten Wege riefen, ruft die Hülle
  weiter. Ohne Rückfrage festgelegt: `zoneFormView` und `zonesToSave`
  bleiben bis 2g für die zurückgehaltenen Formulare; Felder ihrer Ansicht,
  die nur noch Tests lesen (`choice`, `unusable`, `notStorable` und so
  weiter), und `SeriesZoneForm.chosen` fallen mit ihnen in 2g, nicht
  vorher. Die Hilfe nennt einen Termin, den ein anderes Programm einzeln
  geändert hat, unter „Dieses und alle folgenden“ nicht mehr eigens: Er
  öffnet dort wie jedes Vorkommen in den Zeitzonen der Serie
  (`zoneEditingFor` gibt `following`), nicht mehr auf der Uhr des Geräts. Die Prüfrunden fanden zwei Meldungen, die zu einem
  wartenden **Zeitzone Beginn** schicken (die unbrauchbare Zeitzone einer
  Serie mit geändertem Beginn, „Trotzdem speichern?“ einer ganztägig
  gespeicherten Serie mit Uhrzeiten); die Hilfe nennt den Ausweg der ersten,
  beide stehen in TODO.md.
- **2g — Vorkommen und Formulare zum Lesen** (E11, H6, H1) und der
  Abschluss. Grundlage ist eine Kartierung von Kern, beiden Editoren,
  `shared` und den Adaptern (wf_345daecf-c06, nur lesend, auf main
  850fccd1): Der Kern beantwortet jedes zurückgehaltene Formular schon
  (Vorkommen mit und ohne `occurrence_zone`, Formulare zum Lesen, eine
  Einladung aus einer Datei, die ganze Serie aus einem Vorkommen, den
  Umfang im Formular als Umschalten); es fehlt die Verdrahtung in den
  Editoren. Die eine Lücke war der Rest von „Dieses und alle folgenden“
  nach einer Antwort für die ganze Serie (der Kern behält dort keine Zone,
  „Zeitzone nicht ändern“ und „Ja“ nach H10 hätten nichts anzuwenden); H11
  schließt sie. Vier Schritte:
  - **2g-1 — Kern, Hülle und Wörter** für H11 bis H13: Ein Umschalten weg
    von der ganzen Serie lässt die Uhr der Regel fallen und sagt es
    (`dropsAnswer`); ein Umschalten des Umfangs nennt die Ränder, deren
    gewählte Zone dort nicht gilt; die Ansicht sagt, warum eine Zone nur zum
    Lesen dasteht (Formular zum Lesen, Rest einer Serie, Vorkommen ohne
    `occurrence_zone`). Im Rest einer Serie steht danach nie eine
    Uhränderung aus. Die Ablehnung unter einem Lesefeld (eine Einladung aus
    einer Datei, ein verschobener Rest) nennt nur, was dort geht: einen
    anderen Kalender. Neue Zeilen in `eventZoneForm.json` für Formulare zum
    Lesen, Vorkommen mit Wählern und das Umschalten des Umfangs.
  - **2g-2 — Desktop:** Der Editor gibt dem Kern den Umfang, wie er gerade
    steht, und die Zeile, die das Formular bearbeitet (bei „Nur dieser
    Termin“ die des Vorkommens selbst, T9); kein Formular wird mehr
    zurückgehalten. Formulare zum Lesen zeigen Datum und Uhrzeit auf den
    Uhren des Termins mit den Lesefeldern und „Auf diesem Gerät“ (H1). Der
    Umfang im Formular ist ein Umschalten (H8, H11, H12). Die ganze Serie
    aus einem Vorkommen gibt dem Kern ihren Beginn (`baselineStart`) und
    sagt „Der Termin beginnt jetzt am …“. Jedes Speichern schreibt die
    Zonen des Kerns (`SavedZones`), auch ein Vorkommen und der Rest einer
    Serie. Eine geänderte Zone eines Vorkommens zählt für die
    Einladungsdatei (E14).
  - **2g-3 — Handy:** dasselbe, in fünf gestapelten Schritten: 2g-3a
    Formulare zum Lesen, 2g-3b „Nur dieser Termin“, 2g-3c der Rest einer
    Serie und die ganze Serie aus einem Vorkommen (mit H15), 2g-3d der
    Beginn, bei dem eine Regel gesetzt gilt (`RuleSetAt`), 2g-3e der Umfang
    im Formular als Umschalten (2g-3e-1) und H14 (2g-3e-2); danach hält auch
    das Handy nichts mehr zurück.
  - **2g-4 — Hilfe, toter Code und Abschluss:** `zoneFormView`,
    `zonesToSave`, `zoneEditingFor` und was nur sie lesen, der Zweig von
    `ruleStartDayOf` ohne Rahmen (seit H14 nur noch in Tests), die Hilfe (der
    vorläufige Satz zum Handy fiel schon in 2g-3e-1; das „vorerst“ zu
    Microsoft 365 bleibt, bis Graph Serienköpfe liest, H4), und `git grep -n -i -E
    "stage 2|Stufe 2|in stage 1"` findet keinen vorläufigen Verweis zu
    Zonen mehr.

  Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Eine Serie ohne Zone zum Lesen** (ein Abo, eine gesperrte Einladung)
    steht auf UTC wie jede Serie ohne Zone (T2, H1), mit „Auf diesem Gerät“
    darunter; so steht sie auch zum Bearbeiten da.
  - **Ein Rest ohne Wiederholung, der von ganztägig zu Uhrzeiten wechselt,**
    bekommt die Zone des Geräts (E1), wie der Kern es sagt, nicht keine.
  - **Die ganze Serie aus einem Vorkommen, deren Serie nicht lädt,** sagt
    es wie „Dieses und alle folgenden“ (135a) und speichert nicht. „Ganze
    Serie“ vor dem Öffnen öffnet weiter die Serie selbst.
  - **Gerätekalender** haben keine Serien (P1); ihre Termine sind
    Einzeltermine mit Wählern. H6 nennt sie nur der Vollständigkeit halber.
  - **Eine Zone, die im neuen Umfang nicht gilt,** bleibt gemerkt und gilt
    zurück im alten Umfang wieder (H12 sagt es nur).

  **2g-1 gebaut:** Der Kern meldet beim Umschalten `dropsAnswer` (H11: die
  Uhr der Regel fällt, die Wahl bleibt) und `unapplied` (H12: die Ränder,
  deren gewählte Zone im neuen Umfang nicht gilt, nur beim Wechsel des
  Umfangs und nur, wo dort eine andere Uhr gilt). Die Ansicht trägt
  `readOnly` (`fixed`, `following`, `occurrence`), genau wo die Ränder
  Lesefelder sind. Die Uhränderung des Rests (`clock_change` für
  „Dieses und alle folgenden“) und „der Kern behält nichts“ in
  `keepRuleZone` sind entfallen; die Hülle liest ein `null` dort nur noch
  als unlesbare Zeiten. Neue Wörter: die Zeile für ein Vorkommen ohne
  `occurrence_zone`, die Ablehnungen unter Lesefeldern, der Satz nach dem
  Umschalten (`zoneScopeAnnouncement`). Die Editoren reichen den Grund
  schon an die Lesefelder und Ablehnungen weiter; den Satz sagen sie ab
  2g-2/2g-3. Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Der Ausweg heißt wie die Wahl im Feld:** „ändern lässt sie sich für
    die ganze Serie“ statt „für alle Termine“, denn „Anwenden auf“ bietet
    „Ganze Serie“.
  - **Der Satz nach dem Umschalten sagt auch die Zeiten,** direkt nach
    der Uhr, auf der sie stehen („Die Zeiten stehen jetzt auf dieser Uhr:
    …“), denn Sehende sehen die Felder wechseln. Setzt H11 die Zeiten
    zurück, sagt er stattdessen beide Zeiten, auch die eines Randes, dessen
    Uhr blieb, und auch wo keine Uhr wechselt: „Die Antworten für die ganze
    Serie gelten hier nicht; die Zeiten stehen wieder wie vorher: …“
    (Mehrzahl, denn H11 nimmt alle zurück; ein ganztägiges Formular hört
    seine Tage). Das ist
    der eine Fall, in dem ein Umschalten ohne neue Uhr und ohne Zone, die
    nicht mehr gilt, etwas sagt (über H12 hinaus), denn auch dort wechseln
    die Felder. Zwei Uhren sind nie eine Spanne: Dort nennt
    jede Zeit ihre Uhr („Beginn … (Berlin), Ende … (London)“). Erst danach
    kommt „Die gewählte Zeitzone … gilt hier nicht“, damit „dieser Uhr“ nie
    die Zone meint, die nicht gilt. „Wie die Serie“ sagt er nur für den
    Rest; bei einem Vorkommen folgt auf „gilt hier nicht“ der Grund aus
    H13. Kann dieses Gerät die Zone der Serie nicht verwenden, nennt er
    jeden Rand mit seiner Zone, wie das Lesefeld daneben, und einmal, dass
    die Zeiten in UTC stehen (26a); eine Zone, die Aperio nicht lesen kann,
    nennt er wie der Knopf. Eine gewählte „keine
    Zone“ heißt, wie die Liste sie vor dem Umschalten zeigte, also wie
    zuletzt gehört: „UTC“ in einer Serie (T2), „Keine eigene Zeitzone“ bei
    einem Einzeltermin (E10).
  - **H11 nimmt alle Antworten bei der ganzen Serie zurück,** auch zwei
    nacheinander, denn der Kern merkt sich nur eine Uhr der Regel: Alles
    steht wieder wie vor der ersten Antwort, also Regel, Ausnahmen und
    Zeiten, der Beginn, an dem die Wartefrage misst, die Minuten, um die
    die Antworten die Serie verschoben haben, der Stand, an dem Änderungen
    gemessen werden, und der Beginn, an dem die Regel gesetzt wurde. Die
    Zeiten kommen auf die Uhren, auf denen die Felder vor dem Umschalten
    standen; ist das Formular inzwischen ganztägig, behalten sie die
    Daten, die sie vor der ersten Antwort zeigten. Danach nehmen sie die
    Bewegungen des Umschaltens. Sonst fragte das Speichern zurück bei der
    ganzen Serie „Ohne neue Zeitzone speichern?“ statt erneut die
    Wochentagsfrage, und der Rest verschöbe die Regel um einen Tag.
  - **Unter Lesefeldern nennt eine Ablehnung nur, was dort geht:** einen
    anderen Kalender (eine Zone, die er nicht speichert; ein Ende ohne
    eigene Zone), beim Rest mit einer Zone, die dieses Gerät nicht
    verwenden kann, die ganze Serie.
  - **„Zeitzone nicht ändern“ und „Ja“ (H9, H10) schweigen nie:** Behält
    der Kern nichts, geht das Speichern trotzdem weiter und sagt, dass die
    Zeiten nicht lesbar sind.

  2g-2 kommt in vier gestapelten Teilen, je mit eigenem PR: 2g-2a Formulare
  zum Lesen, 2g-2b „Nur diesen Termin“, 2g-2c die ganze Serie aus einem
  Vorkommen und der Rest einer Serie mit den Zonen des Kerns, 2g-2d der
  Umfang im Formular als Umschalten (H11, H12).

  **2g-2a gebaut, Formulare zum Lesen (H1):** Eine Einladung, die jemand
  anderes organisiert, ein Kalender, in den Aperio nicht schreibt, und eine
  Einladung aus einer Datei, die der Kalender so behält, fragen den Kern;
  keines wird mehr zurückgehalten. Die Felder stehen auf den Uhren des
  Termins, ihre Namen nennen die Uhr, nach jeder Zeit steht die Zone zum
  Lesen, nach der Endzeit „Auf diesem Gerät“. Der Kern liest den Umfang, wie
  er gerade steht (`editScope`), für ein Vorkommen. Ohne Rückfrage
  festgelegt (Toni kann es ändern):
  - **Die Einladung aus einer Datei prüft der Kern beim Anlegen:** Kann der
    Kalender ihre Zone nicht speichern, legt Aperio nichts an und nennt einen
    anderen Kalender als Ausweg (E4, 2g-1). Bisher wurde sie ohne Prüfung
    angelegt. Exchange schrieb sie dabei als iCalendar mit ihrer Zone, auch
    eine, die der Kalender nicht nennt; dort lehnt Aperio jetzt ab, was
    vorher ging. Ob Exchange für behaltene Einladungen mehr Zonen nennen
    soll, steht in TODO.md.
  - **Das Handy folgt in 2g-3a.**

  **2g-2b gebaut, „Nur diesen Termin“ (E11, H6, H13, T9, E14):** Der Kern
  liest die Zeile des Vorkommens selbst; die Felder stehen auf ihren Uhren.
  Wo der Kalender `occurrence_zone` erklärt, hat das Vorkommen beide Knöpfe,
  sonst Lesefelder mit Grund und Ausweg (H13). Das Speichern schreibt die
  Zonen des Kerns, an Ort und Stelle wie beim Herauslösen. Ein Vorkommen mit
  Knöpfen (der Kalender erklärt `occurrence_zone`, oder es zieht in einen
  anderen Kalender), das ganztägig geöffnet wurde und Uhrzeiten bekommt,
  nimmt die Zone des Geräts (E1); eines mit Lesefeldern bleibt dann ohne
  Zone, wie bisher (T9). Eine Besprechung, deren Einladungen du selbst verschickst,
  bietet die Aktualisierung auch an, wenn sich nur die Zone geändert hat
  (E14). Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Ob sich die Zone geändert hat, sagt der Editor:** Er gibt die Zonen,
    die er schreibt, an `occurrenceUpdateOffer(…, written)`, und die prüft
    sie gegen die der geöffneten Zeile als Uhren, wie `invitationOffer`:
    ein anderer Name derselben Zone oder ein UTC-Name für keine ist keine
    Änderung. Die Zonen auf den Zeilen selbst zählen dort weiter nicht,
    denn eine Zeile, die gelesen wurde, bevor ihr Anbieter die Zonen eines
    Vorkommens lieferte, hat keine.
  - **Die Regel, die das Formular mitträgt, bleibt auf der Zone und der Art
    der Serie:** „Nur diesen Termin“ schreibt keine Regel; ihre Worte und ihr
    letzter Termin stehen auf der Uhr der Serie, auch nachdem das Vorkommen
    eine andere Zone oder Uhrzeiten bekommen hat. Seit 2g-3e-2 sagt das eine
    Zeile zum Lesen statt des Felds (H14), auf beiden Geräten. Eine Serie
    von Tagen liest ihre Tage auf dem Gerät (48a).
  - **`clears_zones` bleibt für Vorkommen aus:** Nur Exchange liest den
    Beweis, und dort stehen die Zonen eines Vorkommens zum Lesen (H6);
    CalDAV schreibt den ganzen Block neu, Google schreibt für eine fehlende
    Zone UTC.
  - **Das Handy folgt in 2g-3b.**

  **2g-2c gebaut, die ganze Serie aus einem Vorkommen und der Rest einer
  Serie (E1, E9, 95a, 135a):** Die ganze Serie, aus einem ihrer Vorkommen
  geöffnet, fragt den Kern, sobald die Serie geladen ist: Die Felder stehen
  auf den Uhren der Serie, beide Ränder haben Knöpfe. Die Wochentagsfrage
  fragt nach dem Beginn der Serie selbst (`RuleFacts.fromOccurrence`); eine
  Antwort verschiebt das Vorkommen in den Feldern, wie sie jedes verschiebt,
  und die Ansage sagt „Der Termin beginnt jetzt am …“. Gemessen wird danach
  an der Stelle, an die die Antwort das Vorkommen gesetzt hat
  (`ZoneApplied.baselineStart`, im Formular `zoneBaseline`); das Feld
  Wiederholung, sein Satz, das Ende und das Speichern lesen die Serie, wie
  die Antwort sie lässt, sodass keine Antwort zweimal zählt. Das Speichern
  schreibt die Zonen des Kerns und rückt die geänderten Vorkommen um die
  Minuten der Antwort (95a). Der Rest von „Dieses und alle folgenden“, als
  neue Serie nach dem Schnitt wie als ganze Serie ab ihrem ersten Vorkommen,
  schreibt die Zonen des Kerns; ein Rest ohne Wiederholung, der Uhrzeiten
  bekommt, nimmt so die Zone des Geräts (E1). Der Umfang im Formular blieb
  bis 2g-2d zurückgehalten; „Ganze Serie“ vor dem Öffnen öffnet weiter die
  Serie selbst. Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Vor dem Laden fragt und schreibt der Editor nichts:** Ein Knopf für
    die Zeitzone oder Speichern, während die Serie noch lädt, wartet, bis
    sie da ist, und geht dann weiter: Die Liste öffnet sich, das Speichern
    läuft. Lädt sie nicht, steht der Satz aus 135a an der Stelle des
    Beginns und wird beim Öffnen gesagt; wiederholt sie sich nicht mehr,
    sagen Knopf und Speichern „… wiederholt sich nicht mehr“. Das gilt auch
    für den Rest einer Serie: Sonst schriebe ein schnelles Speichern die
    Zonen der Zeile, etwa eines veralteten Zwischenspeichers, über den
    ganzen Rest.
  - **Ein geändertes Vorkommen (eine Zeile des Anbieters) behält seine
    Zeiten,** wenn die Serie auf eine andere Uhr zieht; 95a rückt nur
    seinen Platz. Es trägt keine eigene Regel und keine Löschungen: Der
    Kern und die Wochentagsfrage lesen die Regel der Serie, solange das
    Formular sie nicht ändert, wie das Speichern sie schreibt, und die
    Löschungen der Serie.
  - **Die Ränder öffnen, wie die Serie sie liest:** Trägt ein geändertes
    Vorkommen andere Zonen als seine Serie (T9), oder eine veraltete Zeile
    andere als ihr Kopf, öffnen sie nach dem Laden wie die Serie, solange
    das Formular unberührt ist: Sie gehören zu seinem Ausgangsstand, wie die
    privaten Erinnerungen, die danach noch kommen dürfen (Prüfrunde 2). Ein
    eigenes Ende der Serie (E7) bleibt so bei einer Wahl am Beginn stehen.
    Beim Zurückschalten auf „Nur dieser Termin“ stehen wieder die Ränder
    des Vorkommens (2g-2d).
  - **Ein Kalender ohne Zonen** (`time_zones: none`, das erklärt nur ein
    Plugin) bekommt den Rest ohne Zone, wie der Kern es sagt; Grenze und
    Ausnahmen rechnet `tailSeriesFor` dort weiter auf der Zone der Serie.
  - **`tailSeriesFor` bleibt, wie es ist:** Der Desktop schreibt die Zonen
    des Kerns darüber, das Handy seit 2g-3c ebenso (im Feld „Anwenden auf“
    seit 2g-3e). Die Übertragung an Kopien einer Gruppe erreicht den Zweig
    ohne Regel nie.
  - **Die Wochentagsfrage nennt den Beginn der Serie als solchen, mit
    Jahr:** „In Tokio fällt der Beginn der Serie auf Dienstag, 3. November
    2026, 05:00; …“. Die Felder zeigen das Vorkommen, und der Beginn der
    Serie kann Jahre zurückliegen (`weekdayQuestion`, `ofSeries`; Prüfrunde
    1).
  - **„Wiederholt sich …“ nach einer Wahl nur, wo die Antwort die Regel der
    Serie umschreibt:** Verglichen wird mit der Regel, mit der der Kern
    gefragt wurde, nicht mit der leeren eines geänderten Vorkommens; die
    Tage liest die Ansage vom Beginn der Serie, nicht vom Datum des
    Vorkommens (`zonePickAnnouncement`, `ruleDay`; Prüfrunde 1).
  - **Der Fokus bleibt im Dialog, wenn das Laden ein Zonenfeld umbaut:**
    Wird aus dem Knopf die Zeile aus 135a, fällt der Knopf am Ende weg oder
    wird aus einer Lesezeile ein Knopf (ein Vorkommen aus Microsoft 365, H4),
    geht der Fokus zu dem, was jetzt am selben Rand steht, sonst zur Zeile
    am Beginn, die sagt, warum, sonst zum Titel (Prüfrunde 2).
  - **Wartet ein Speichern auf die Serie, sagt nur seine Meldung, dass sie
    nicht geladen werden konnte,** nicht noch einmal die Ansage des Ladens
    (Prüfrunde 2).
  - **Das Handy folgt in 2g-3c,** ohne die Serie nachzuladen (siehe dort).

  Kein Weg öffnet ein geändertes Vorkommen (eine Zeile des Anbieters)
  bearbeitbar als ganze Serie, auch nach 2g-2d nicht: Eine Erinnerung öffnet
  es mit „Nur diesen Termin“, die Frage nach dem Umfang öffnet für „Ganze
  Serie“ die Serie selbst, und das Feld „Anwenden auf“ erscheint nur ohne
  vorgewählten Umfang. Die Zweige dafür (95a, `fromOccurrence.changed`)
  erreichen nur Tests. Käme ein Weg dazu, müsste das Formular die Regel der
  Serie halten, sobald sie geladen ist: Sonst zeigt das Feld Wiederholung
  „keine“, nimmt nach einer Wahl still die Regel der Serie an, und
  ausschalten wirkt nicht (Prüfrunden 1 und 2).

  **2g-2d gebaut, der Umfang im Formular als Umschalten (H8, H11, H12,
  H13):** Öffnet eine Erinnerung ein Vorkommen ohne vorgewählten Umfang,
  steht das Feld „Anwenden auf“ im Formular, zuerst auf „Nur diesen
  Termin“. Es fragt den Kern nun wie jedes andere Formular: „Nur diesen
  Termin“ auf der Zeile des Vorkommens (T9), mit Knöpfen, wo der Kalender
  einem Vorkommen eine eigene Zone speichert, sonst mit Lesezeilen und dem
  Grund (H13); „Diesen und alle folgenden“ und „Ganze Serie“ auf den Uhren
  der Serie, sobald sie geladen ist, die ganze Serie mit dem Vorkommen in
  den Feldern wie in 2g-2c. Ein Wechsel ist ein Umschalten nach H8: Der
  Kern zieht die Ränder auf die Zeile und die Uhren des gewählten Umfangs
  um, die Zeitpunkte bleiben, und ein Rand ohne Wahl liest die Zeile des
  neuen Umfangs. Wer die ganze Serie nach einer Antwort verlässt, bekommt
  alles zurück, wie es vor der ersten Antwort stand (H11): die Zeiten, die
  Regel, ihre Löschungen, den Beginn, an dem die Regel gesetzt wurde, das
  Maß der Antworten (95a) und den Stand, an dem das Speichern misst. Die
  gewählte Zone bleibt gemerkt; zurück bei der ganzen Serie gilt sie
  wieder, und das Speichern fragt wieder. Ein Satz sagt, was sich geändert
  hat, und nur, wo eine Uhr wechselt, eine Wahl nicht gilt oder Antworten
  zurückgenommen werden (H12, `zoneScopeAnnouncement`). Dafür nimmt
  `switchEdgeZones` die Felder von vor der ersten Antwort an
  (`unanswered`) und sagt mit `timesBack`, ob sie zurückkamen; das Handy
  kann es in 2g-3e so lesen. Der Desktop hält kein Formular mehr zurück;
  die alten Wege in `shared` (`zoneFormView`, `zonesToSave`,
  `zoneEditingFor` und ihre Geschwister) liest nur noch das Handy bis 2g-3e,
  und sie fallen in 2g-4. `HELD_BACK_ZONE_VIEW` (aus `heldBackZoneView`)
  bleibt am Desktop der Rückfall, wo der Kern Zeiten nicht lesen kann, und
  braucht in 2g-4 einen eigenen Platz. Ohne Rückfrage festgelegt (Toni kann
  es ändern):
  - **Die Zeiten von vor der ersten Antwort sind die, die die Felder da
    zeigten:** Ein Formular mit Uhrzeiten bekommt ihre Zeitpunkte zurück,
    auf den Uhren, auf denen die Felder beim Wechsel stehen, ein ganztägiges
    seine Tage. Eine Zeit, die nach der ersten Antwort getippt wurde, und
    eine danach geänderte Wiederholung gehen so mit zurück (H11: Regel,
    Löschungen und Zeiten wie vor der ersten Antwort). „Ganztägig“ bleibt,
    wie es beim Wechsel steht: Ist das Formular inzwischen ganztägig,
    kommen nur seine Tage zurück (wie in 2g-1). Auch eine Wahl, die ohne
    Frage galt, ist eine Antwort und geht zurück. Wer mit den Pfeiltasten nur
    an „Diesen und alle folgenden“ vorbeikommt, nimmt die Antworten ebenso
    zurück (H8: jeder Pfeil wechselt).
  - **Der Umfang, zu dem gewechselt wird, steht auf der Regel, die
    zurückkommt:** Ob sie sich wiederholt, entscheidet dort über die
    Uhren, etwa UTC für eine Serie ohne Zone, auch wenn die Wiederholung
    nach der Antwort ausgeschaltet war; so passen Felder und Satz zusammen
    (Prüfrunde 1).
  - **Eine Wiederholung, die du geändert hast, rückt in den Umfängen, die
    sie schreiben, vom Beginn aus, bei dem sie gesetzt gilt:** Aperio
    merkt sich diesen Beginn (wo das Feld sie nicht verschieben kann, siehe
    den nächsten Punkt) und liest ihn in jedem Umfang auf dessen Weise
    (`RuleSetAt`): bei der ganzen Serie als ihren Beginn, bei „Diesen und
    alle folgenden“ als den Termin. Zwischen diesen beiden behält sie so
    ihre Tage, statt um den Abstand zwischen dem Beginn der Serie und dem
    Termin zu rücken; das gilt auch, wo die Serie erst nach dem Setzen
    geladen ist, und für „Diesen und alle folgenden“ ab dem ersten Termin,
    den der Kalender auf einen anderen Tag gelegt hat. Nimmt ein Wechsel
    die Antworten zurück, kommt die Wiederholung von vor der ersten Antwort
    zurück (H11, oben).
  - **Wo das Feld die Wiederholung nicht verschieben kann, zeigt es sie
    unverschoben, wie sie zuletzt gesetzt war:** Solange Datum oder Uhrzeit
    des Beginns halb getippt sind, behält eine Wiederholung, die du änderst,
    den Beginn, bei dem du sie zuletzt gesetzt hast, sonst den, mit dem der
    Termin geöffnet wurde. Unter „Nur diesen Termin“, das keine Regel
    schreibt, galt das ebenso, bis H14 (2g-3e-2) dort das Feld durch eine
    Zeile zum Lesen ersetzte; eine Regel, die du in einem anderen Umfang
    gesetzt hast, behält dort ihren Beginn und rückt beim Zurückwechseln um
    die Tage, die das Datum seither gewandert ist. Auch was die Regel ihrem Beginn überlässt, zeigt das
    Feld an diesem Beginn, gelesen auf der Uhr der Serie wie beim Wechsel,
    auch wo die Felder auf einer anderen Uhr stehen: einen Tag im Monat,
    den sie nicht nennt, und das Ende, das es vorschlägt (`ruleStartDay`);
    eine Änderung schreibt es dort hinein. Wo die Zeile des Termins keine
    Regel trägt (eine Serie, die sich nicht mehr wiederholt, an einem ihrer
    Plätze geöffnet, H16), steht seine eigene Zone für die der Serie. Beim Wechsel zu einem Umfang, der sie schreibt,
    rückt sie von dort mit dem Datum, wie eine unberührte, und das
    Ende-Datum liest sich an demselben Beginn. Bei der ganzen Serie aus
    einem Termin liest das Feld diese Teile am Beginn der Serie, von dem
    aus das Speichern sie schreibt, nicht am Tag des Termins, auch solange
    Beginn oder Ende halb getippt sind. Ohne Uhrzeit liest das Feld den
    gemerkten Beginn so, wie der gewählte Umfang ihn liest: bei der ganzen
    Serie an ihrem Beginn, bei „Diesen und alle folgenden“ am Termin
    (Prüfrunden 9 bis 11; älter als 2g-2d). Offen und älter: Bei „Diesen und alle folgenden“ ab einem
    ersten Termin, den der Kalender auf einen anderen Tag gelegt hat,
    schreibt das Speichern die Serie ab ihrem Beginn neu, das Feld liest
    diese Teile aber noch am Tag des Termins (TODO.md B14). Eine Uhrzeit, die die Uhr überspringt, nennt
    dagegen einen Tag: Das Feld liest die Wiederholung an dem Tag, den das
    Datum zeigt (mit dem Versatz von vor oder nach der Umstellung, je
    nachdem, welcher auf diesem Tag bleibt, `ruleFrameInstant`), und eine
    Wiederholung, die du dort änderst, gilt als an diesem Tag gesetzt;
    Speichern lehnt die Uhrzeit weiter ab (Prüfrunden 2 bis 8; der Fehler
    war älter als 2g-2d). Offen: Wer die Regel ändert, während
    „Ganztägig“ an ist, und es danach ausschaltet, dessen Regel kann einen
    Tag danebenliegen, weil der gemerkte Beginn die Art des Formulars nicht
    kennt (älter als 2g-2d; TODO.md B14).
  - **Ein Satz je Wechsel,** also je Pfeil in der Gruppe, nicht erst beim
    Verlassen der Gruppe wie beim Feld Wiederholung (134a). Wer schnell
    weiterpfeilt, hört den letzten; wer zurückgenommene Antworten verpasst,
    hört beim Speichern die Frage wieder, wo die Wahl eine stellt.
  - **Ein Wechsel bricht ab, was auf die Serie wartet:** ein Speichern und
    eine Liste der Zonen gehörten zum Umfang, den du verlassen hast. Das
    Formular bleibt offen und sagt dazu nichts; du speicherst noch einmal.
  - **Jeder Wechsel zu „Diesen und alle folgenden“ oder „Ganze Serie“ lädt
    die Serie neu.** Lädt sie nicht, steht der Satz aus 135a am Beginn und
    wird bei jedem solchen Wechsel gesagt; ein neuer Wechsel ist so der
    neue Versuch, den der Satz vorschlägt. Wartet ein Speichern, sagt nur
    seine Meldung es (wie in 2g-2c).
  - **Ein unberührtes Formular bleibt unberührt:** Die Ränder des
    gewählten Umfangs bekommt es über seinen Ausgangsstand, sobald die
    Serie geladen ist (`formBaseline`, wie in 2g-2c), damit die privaten
    Erinnerungen, die danach kommen, es noch erreichen; ein berührtes
    Formular schreibt das Umschalten des Kerns. Der Satz beim Wechsel nennt
    die Uhren, wie sie vor dem Laden stehen; ziehen die Ränder einer
    veralteten Zeile beim Laden auf die der Serie um, sagt das nichts, wie
    in 2g-2c.
  - **Ein berührtes Formular behält beim Laden, was es hat** (wie in
    2g-2c): Ränder ohne Wahl lesen danach die Zonen der Serie, und ob Beginn
    und Ende zusammengehören (E9), bleibt, wie die Zeile es sagte.
  - **Das Handy folgt in 2g-3d und 2g-3e:** `RuleSetAt`, den Tag einer
    übersprungenen Uhrzeit (`ruleFrameInstant`) und den Tag, an dem das
    Feld die Teile liest, die die Regel ihrem Beginn überlässt
    (`ruleStartDay`), liest es seit 2g-3d wie der Desktop; die Zonen des
    Umfangs im Formular seit 2g-3e.

  **2g-3a gebaut, Formulare zum Lesen am Handy (H1):** wie 2g-2a. Eine
  Einladung, die jemand anderes organisiert, ein Kalender, in den Aperio
  nicht schreibt, und eine Einladung aus einer Datei, die der Kalender so
  behält, fragen den Kern. Die Felder stehen auf den Uhren des Termins, ihre
  Namen nennen die Uhr, nach jeder Zeit steht die Zone als Lesefeld, nach
  der Endzeit „Auf diesem Gerät“ und, was der Kern über die Zonen sagt. Der
  Kern liest den Umfang, wie er gerade steht. Ohne Rückfrage festgelegt
  (Toni kann es ändern):
  - **Was das Handy den Kern fragt, steht in einem eigenen Modul**
    (`mobile/src/state/eventEditorZones.ts`), ohne React Native: Den Editor
    selbst kann kein Test zeichnen, das Modul prüfen die Tests
    (`src/state/eventEditorZones.phone.test.ts`) mit dem echten Kern. Es
    wächst mit 2g-3b bis 2g-3e.
  - **Die Ablehnung beim Anlegen bleibt am Handy die Fehlerzeile mit
    Ansage,** kein natives Pop-up: Es gibt nichts zu entscheiden, wie bei
    den anderen Ablehnungen einer Zone am Handy. Derselbe Satz steht vorher
    schon als Lesefeld nach der Zone des Endes.

  **2g-3b gebaut, „Nur diesen Termin“ am Handy (E11, H6, H13, T9, E14):**
  wie 2g-2b, aus der Frage vor dem Öffnen und von der Erinnerung an ein
  geändertes Vorkommen. Der Kern liest die Zeile des Vorkommens, die Felder
  stehen auf ihren Uhren, mit Knöpfen oder Lesefeldern mit Grund und
  Ausweg; das Speichern schreibt an Ort und Stelle wie beim Herauslösen die
  Zonen des Kerns, und eine Besprechung, deren Einladungen du selbst
  verschickst, bietet die Aktualisierung auch an, wenn sich nur die Zone
  geändert hat. Im Feld „Anwenden auf“ blieb „Nur diesen Termin“ bis 2g-3e
  zurückgehalten und schrieb die Zonen der Zeile. Ohne Rückfrage festgelegt
  (Toni kann es ändern):
  - **Die Zeile, die der Kern liest, ist am Handy die Serie selbst,** wo
    der Desktop das aufgeklappte Vorkommen liest: Das Handy öffnet für ein
    Vorkommen, das der Anbieter nicht als eigene Zeile hält, die Serie. Der
    Kern liest daraus nur Zonen, Ganztägig, Regel und die Markierung des
    Lesers, und die trägt das aufgeklappte Vorkommen von der Serie.
  - **Woran der Kern Gespeichertes misst, bleibt am Handy der Platz des
    Vorkommens,** wo es aus der Frage oder der Erinnerung geöffnet wird,
    auch für ein geändertes, das der Desktop an seinem eigenen Beginn misst;
    eines, das die Suche öffnet, misst das Handy wie der Desktop an seinem
    eigenen Beginn. Für einen Einzeltermin liest der Kern diesen Beginn nie
    (er wartet nur bei einer gespeicherten Serie).
  - **Ein geändertes Vorkommen, das die Suche öffnet, ist auch „Nur diesen
    Termin“** (Prüfrunde 1): Die Suche öffnet die eigene Zeile des Anbieters
    ohne Platz und ohne Frage, und das Speichern schreibt sie schon immer an
    Ort und Stelle. Der Kern liest sie jetzt wie der Desktop als Vorkommen,
    mit Lesefeldern und Grund, wo der Kalender keine Zone eines Vorkommens
    hält. Vorher bot das Handy dort Knöpfe an, deren Wahl Exchange nicht
    schreibt, und nach dieser Wahl den Gästen eine Aktualisierung. Auch die
    Einladungen gehen dort jetzt den Weg der Serie wie bei jedem Vorkommen
    (Prüfrunde 2); vorher bot das Handy beide Wege des Kalenders an.

  **2g-3c gebaut, der Rest einer Serie und die ganze Serie aus einem
  Vorkommen am Handy (E1, E7, E9, F2, H15):** wie 2g-2c. „Diesen und alle
  folgenden“ schreibt die Zonen des Kerns über die von `tailSeriesFor`,
  beim Teilen wie beim Umschreiben der ganzen Serie ab ihrem ersten
  Vorkommen: Bekommt der Rest Uhrzeiten, wo die Serie ganztägig war, nimmt
  er die Zone des Geräts, auch ohne Wiederholung (E1), und ein eigenes Ende
  der Serie bleibt (E7). Die ganze Serie aus einem Vorkommen fragt den
  Kern: Die Felder stehen auf dem Vorkommen, der Kern liest die Regel am
  Beginn der Serie, wie die Antworten ihn lassen (`FromOccurrence`), eine
  Wahl verschiebt das Vorkommen, wie sie die Serie verschiebt, und sagt es
  vom Termin. Das Speichern liest die Änderung der Felder am Vorkommen, wo
  die Antworten es hingestellt haben (`zoneBaseline`,
  `occurrenceEditTimes`), und schreibt die Zeiten der Serie mit den Zonen
  des Kerns. Eine Serie, die sich nicht mehr wiederholt, lehnt das Handy ab
  wie der Desktop (H15), und der Desktop lehnt jetzt auch einen einzeln
  geänderten Termin einer solchen Serie ab (H16). `seriesAsAnswered` und
  `occurrenceAsAnswered` stehen dafür jetzt in `shared/seriesZoneForm.ts`,
  für beide Editoren.
  Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Das Handy lädt die Serie nicht nach,** wo der Desktop sie für ein
    Vorkommen lädt: Es öffnet für ein Vorkommen ohnehin die Serie selbst,
    und ein geändertes Vorkommen öffnet es immer als „Nur diesen Termin“.
    `fromOccurrence.changed` ist am Handy darum immer falsch.
  - **Die ganze Serie aus einem Vorkommen fragt am Handy erst seit 2g-3e
    den Kern:** Nur das Feld „Anwenden auf“ öffnet sie so, und seine Zonen
    blieben bis dahin zurückgehalten (die Felder standen dort auf der Uhr
    des Geräts). Bis dahin prüften den Zweig des Kerns nur die Tests
    (`src/state/eventEditorWholeSeries.phone.test.ts`, die Fälle aus
    `EventDialog.zoneChoice.test.tsx` ohne die eines geänderten
    Vorkommens; der Rest in `src/state/eventEditorFollowing.phone.test.ts`).
  - **Ablehnungen bleiben die Fehlerzeile mit Ansage,** wie in 2g-3a.
  - **Eine Serie, die sich nicht mehr wiederholt (H15), liest das Handy als
    den einzelnen Termin, der sie jetzt ist:** mit den Zeiten der Zeile und
    beiden Zonen-Knöpfen, die statt der Liste den Satz sagen. Der Desktop
    zeigt für den Rest Lesefelder und lehnt beim Speichern ab.
  - **Ein Kalender ohne Zonen** (`time_zones: none`) bekommt den Rest ohne
    Zone, wie der Kern es sagt, wie in 2g-2c. Schreibt „Diesen und alle
    folgenden“ ab dem ersten Termin dabei die ganze Serie mit einer anderen
    Zone, bietet Aperio wie am Desktop kein Mitziehen zu den Kopien einer
    Gruppe an; eine ganztägige Serie, die Uhrzeiten und die Zone des Geräts
    bekommt (E1), zählt nicht als geänderte Zone. Ein echtes Teilen bietet
    das Mitziehen wie bisher an; es trägt keine Zone.

  **2g-3d gebaut, der Beginn, bei dem eine Regel gesetzt gilt, am Handy
  (197, 198):** wie 2g-2d. Das Handy merkt sich den Beginn, bei dem du die
  Wiederholung gesetzt hast, als `RuleSetAt` und liest ihn im Rahmen des
  Umfangs, den es speichert: „Diesen und alle folgenden“ vom Platz des
  Vorkommens, die ganze Serie von ihrem eigenen Beginn, die ganze Serie aus
  einem Vorkommen von dem Beginn, den die Änderung des Vorkommens ihr gibt
  (`seriesFromSlot`, `seriesRuleScope`). Eine Uhrzeit, die die Uhr
  überspringt, liest das Feld Wiederholung an dem Tag, den das Datum zeigt
  (`ruleFrameInstant`), und eine Wiederholung, die du dort änderst, gilt als
  an diesem Tag gesetzt; Speichern lehnt die Uhrzeit weiter ab. Bisher
  merkte sich das Handy bei einer solchen Uhrzeit den Beginn, mit dem es
  geöffnet wurde: Eine Regel, die du an diesem Tag gesetzt hattest, rückte
  danach um die Tage zwischen beiden. Den Tag, an dem das Feld liest, was
  eine Regel ihrem Beginn überlässt (einen Monatstag, den sie nicht nennt,
  das angebotene Ende), nimmt das Handy wie der Desktop (`ruleStartDayOf`):
  für die ganze Serie aus einem Vorkommen den Beginn der Serie, nicht den
  des Vorkommens. Wechselst du den Umfang im Formular („Anwenden auf“, etwa
  nach einer Erinnerung), liest das Handy den gemerkten Beginn im Rahmen
  des neuen Umfangs, wie der Desktop; bisher nahm es ihn unverändert mit,
  und die ganze Serie rückte die Regel dann um die Tage zwischen dem
  Vorkommen und ihrem Beginn. „Diesen und alle folgenden“ ab dem ersten
  Vorkommen liest den gemerkten Beginn wie den Beginn der Serie, die es neu
  schreibt (`cutSetAt`). Der gemerkte Beginn kennt jetzt auch die Art des
  Formulars, als die Regel gesetzt wurde (`RuleSetAt.allDay`): Ein anderer
  Rahmen und das Umschreiben ab dem ersten Vorkommen lesen ihn in dieser
  Art (`cutRuleSetAt`), auf beiden Geräten. Wer die Regel mit Uhrzeit
  setzte und danach „Ganztägig“ einschaltete, dem rückte das Speichern sie
  sonst auf Mitternacht des Geräts, bei einer Serie westlich des Geräts auf
  den Vortag, und das Ende verlor einen Termin, den das Feld noch zeigte
  (Prüfrunde 2). Was beide Editoren dafür brauchen, steht jetzt in
  `shared/ruleSetAt.ts` (Tests: `src/intl/ruleSetAt.test.ts`). Offen
  bleibt ein Beginn gegen ein Formular anderer Art: Er bleibt, wie er
  gemerkt wurde, und Feld wie Speichern lesen ihn in der Art des Formulars
  jetzt, im selben Rahmen wie in einem anderen (TODO.md B14).
  Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Das Handy setzt den gemerkten Beginn nie zurück:** Es öffnet für
    jeden Termin einen neuen Bildschirm; der Desktop setzt ihn zurück, wenn
    sein Dialog sich öffnet oder schließt.
  - **Ein halb eingegebenes Datum gibt es am Handy nicht:** Datum und
    Uhrzeit wählst du in Auswahlfeldern. Wo kein Rahmen die Regel liest,
    bleibt sie trotzdem, wo sie gemerkt war, wie am Desktop.
  - **Der Umfang im Formular hielt am Handy bis 2g-3e nur die Zonen
    zurück:** Die Felder standen dort auf der Uhr des Geräts, der Rahmen der
    Regel wechselte aber schon mit dem Umfang. Diesen zurückgehaltenen Weg
    prüfte am Handy kein eigener Test, weil 2g-3e ihn ersetzte; seit
    2g-3e-1 ist er weg. Dass ein Wechsel den gemerkten Beginn in den neuen
    Rahmen umrechnet, prüfen `src/intl/ruleSetAt.test.ts`, die Tests des
    Desktops und seit 2g-3e-1 `src/state/eventEditorScope.phone.test.ts`.
  - **`cutSetAt` rechnet am Handy wie am Desktop:** Ein vom Anbieter
    geänderter erster Termin öffnet dort zwar als „Nur diesen Termin“, und
    unter „Diesen und alle folgenden“ verschiebt keine Antwort das
    Vorkommen (die Zonen sind zum Lesen). Ob die Uhrzeit die des
    Vorkommens blieb, liest die Umrechnung aber auf der Uhr der Felder;
    blieb sie, zählt sie dort auch die Tage und rückt die Serie auf deren
    eigener Uhr um so viele. Wo die Felder auf der Uhr des Geräts standen
    (der Umfang im Formular, bis 2g-3e zurückgehalten), landete ein Beginn
    mit der Uhrzeit des Vorkommens hinter einer Zeitumstellung, die Gerät
    und Serie an verschiedenen Tagen machen, eine Stunde neben dem
    gemerkten (eine neue Uhrzeit nicht); war das Formular dann ganztägig,
    konnte das gespeicherte Ende einen Termin vom Feld abweichen
    (Prüfrunde 3: Gerät Berlin, Serie New York, erster Termin im März eine
    Woche später). Seit 2g-3e stehen diese Felder auf der Uhr der Serie, die Umrechnung gibt
    den gemerkten Beginn dann unverändert zurück; das prüft seit 2g-3e-1
    ein Test mit genau diesem Fall
    (`src/state/eventEditorScope.phone.test.ts`).
  - **Eine Serie, die sich nicht mehr wiederholt (H15),** liest am Handy
    den Tag für das Feld Wiederholung aus ihren Feldern, wie einen
    Einzeltermin: Das Handy öffnet die Serie selbst, also ist die Regel
    eines Vorkommens immer die gespeicherte. Das steht im Modul
    (`editorRuleStartDay`), wo die Tests es erreichen.

  **2g-3e-1 gebaut, der Umfang im Formular am Handy (H8, H11, H12):** wie
  2g-2d. Öffnest du ein Vorkommen einer Serie, die sich noch wiederholt,
  ohne die Frage vorher (etwa aus einer Erinnerung), wählst du den Umfang
  im Feld „Anwenden auf“. Das ist jetzt ein Umschalten wie am Desktop: Der
  Kern liest jeden Umfang, wie er gerade steht, und zieht Zonen und Felder
  auf die Zeile und die Uhren des gewählten Umfangs (`editorScopeSwitch` im
  Modul, darunter `switchScopeZones` in `shared`, das auch der Desktop
  jetzt nutzt). Verlässt du die ganze Serie, nimmt der Wechsel ihre
  Antworten zurück: die Felder, wie sie vor der ersten Antwort standen, die
  Regel, ihre Löschungen, den Beginn, an dem die Regel gesetzt wurde, die
  Antworten und den Stand, an dem das Speichern misst. Die gewählte Zone
  bleibt gemerkt; zurück bei der ganzen Serie gilt sie wieder, und das
  Speichern beantwortet sie wieder oder fragt wieder. Ein Satz sagt, was
  sich geändert hat (`zoneScopeAnnouncement`), mit dem Fokus auf dem Feld
  „Anwenden auf“. Damit hält das Handy nichts mehr zurück:
  `occurrenceZonesOf`, `tailZonesOf`, `withTailZones` und die Zweige für
  zurückgehaltene Formulare sind weg; die Wege in `shared`, die nur sie
  lasen, fallen in 2g-4. Unter „Diesen und alle folgenden“ stehen die
  Felder jetzt auf der Uhr der Serie, also gibt `cutRuleSetAt` beim ersten
  Termin den gemerkten Beginn unverändert zurück (der Fall aus Prüfrunde 3
  von 2g-3d). Die Fälle des Desktops stehen in
  `src/state/eventEditorScope.phone.test.ts`.
  Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **2g-3e in zwei gestapelten Schritten:** 2g-3e-1 das Umschalten am
    Handy, mit dem gemeinsamen Baustein in `shared`; dabei fallen das
    Zurückhalten und der Satz der Hilfe, der das Handy noch auf der Uhr des
    Geräts stehen ließ. 2g-3e-2 H14 auf beiden Geräten (die Lesezeile unter
    „Nur diesen Termin“) mit seiner Hilfe.
  - **Das Handy lädt beim Wechsel nichts nach:** Es hält die Serie selbst,
    also wartet kein Wechsel, kein Speichern und keine Zonenliste auf sie.
    Die Fälle des Desktops, in denen ein Speichern oder eine Liste auf die
    Serie wartet, gibt es am Handy nicht.
  - **Ein unberührtes Formular bleibt unberührt,** wie am Desktop: Der
    Wechsel zieht seine Felder nicht um, sie werden auf den Uhren des
    gewählten Umfangs gelesen und behalten ihre Zeitpunkte, und es gilt
    weiter als unberührt: Private Erinnerungen, die danach ankommen,
    verschieben seinen Stand, und „Einladung senden“ verlangt kein
    Speichern. Unberührt heißt am Handy: Das Formular steht noch, wie es
    geladen wurde (`loadedForm` gleich `formNow`); ob der Wechsel die
    Felder schreibt, sagt das Modul (`setsTimes`).
  - **Was das Handy nicht kann, prüft es nicht:** Die Fälle des Desktops zu
    einer Regel, die unter „Nur diesen Termin“ geändert wurde, fehlten (das
    Handy zeigte dort kein Feld Wiederholung; seit H14 in 2g-3e-2 hat es
    keins der beiden Geräte). Weiter fehlen die eines halb getippten Felds
    (Auswahlfelder), die einer veralteten Zeile (das Handy öffnet die Serie
    selbst) und die eines vom Anbieter geänderten Vorkommens (das Handy
    öffnet es als „Nur diesen Termin“, ohne das Feld „Anwenden auf“). Die privaten
    Erinnerungen, die nach einem Wechsel ankommen, liest nur der
    Bildschirm; der Test prüft, dass das Formular unberührt bleibt. Das
    Feld Wiederholung am Handy schreibt die Wochentage von Montag an, in
    welcher Reihenfolge du sie auch ankreuzt; der Desktop behält die
    Reihenfolge.

  **2g-3e-2 gebaut, die Wiederholung unter „Nur diesen Termin“ (H14,
  H17-H19):** Auf beiden Geräten steht dort kein Feld Wiederholung mehr,
  sondern eine Zeile zum Lesen: „Wiederholung: jeden Mittwoch. Ändern lässt
  sie sich unter „Ganze Serie“ oder „Diesen und alle folgenden“.“ Sie nennt
  die gespeicherte Regel der Serie, gelesen auf ihrer Uhr und ihrer Art, mit
  ihrem letzten Termin; „Keine“, wo die Serie sich nicht mehr wiederholt;
  nichts für einen Termin, den der Anbieter einzeln geändert hat. Die Wörter
  baut ein gemeinsamer Baustein (`occurrenceRepeatLine` in
  `shared/occurrenceRepeat.ts`), am Handy über das Modul
  (`editorRepeatLine`). Wechselst du mit einer Regel, die die Serie nicht
  hat, zu „Nur diesen Termin“, hängt der Wechsel „Die geänderte
  Wiederholung gilt hier nicht.“ an den Satz der Zeitzonen
  (`repeatLeftBehind`, `scopeSwitchAnnouncement`; am Handy
  `editorScopeSwitch` mit `repeatLeft`). Das gesperrte Formular sagt für
  einen einzeln geänderten Termin nicht mehr „Wiederholung: Keine“. Was nur
  das Feld unter „Nur diesen Termin“ las, ist auf beiden Geräten weg: die
  Zone und die Art, auf denen sein Ende-Datum stand, und der gemerkte
  Beginn ohne Rahmen. Die Tests des Desktops, die dort eine Regel änderten,
  setzen sie jetzt in einem anderen Umfang und prüfen die Zeile, den Satz
  und den Weg zurück; die neuen Fälle stehen in
  `src/intl/occurrenceRepeat.test.ts`,
  `src/state/eventEditorScope.phone.test.ts` und den Tests des Desktops.
  Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Ob die Regel geändert ist, liest der Wechsel an ihrem Text,** wie
    jede andere Stelle der Editoren. Stellst du eine Änderung zurück, sagt
    er nichts, solange das Feld die Regel so schreibt, wie sie gespeichert
    war (geprüft für Wochentage auf beiden Geräten). Schreibt das Feld sie
    anders, etwa die Tage in anderer Reihenfolge, sagt er den Satz, obwohl
    dieselben Termine herauskommen.
  - **Ein Tag im Monat beendet den Satz:** „jeden Monat am 2. Ändern lässt
    sie sich …“, ohne zweiten Punkt.
  - **Am Desktop ist die Zeile mehrzeilig zum Lesen** (`ReadOnlyText`, wie
    die Zeitzonen-Zeilen bei H13), weil sie zwei Sätze hat; die Zeile des
    gesperrten Formulars bleibt einzeilig. Am Handy ist sie ein Halt für den
    Screenreader wie jede Lesezeile.
  - **Die Reihenfolge bleibt:** Am Desktop steht die Zeile vor „Anwenden
    auf“, am Handy danach, wie die Felder dort schon standen.
  - **Die Zeile liest am Desktop die Zeile des Vorkommens,** die Regel,
    Zone und Art der Serie trägt, am Handy die Serie selbst; die Wörter
    sind dieselben. Eine veraltete Zeile am Desktop nennt ihre Regel.
  - **Der Satz kommt auch, wo der Kern die Zeiten nicht lesen kann;** dieser
    Weg hat keinen Test, denn auch ein halb getippter Beginn erreicht ihn
    nicht.
  - **Der Rückfall auf die eigene Zone des Termins** im Tag, an dem das
    Feld Wiederholung liest (`ruleStartDay`, Desktop), bleibt für H16 ohne
    Test: Dort lehnt das Speichern ohnehin ab.

  **2g-4 gebaut, toter Code und Abschluss:** Die Wege in `shared`, die nur
  noch Tests lasen, sind weg: in `shared/seriesZoneForm.ts` `zoneEditingFor`,
  `openZoneForm`, `zoneFacts`, `zoneFormView`, `zonesToSave`,
  `storedZoneOf`, `zoneToSave`, `SeriesZoneForm` und was nur sie lasen
  (`defaultSeriesZone`, `writtenZone`, ihre Typen und Helfer), in
  `shared/clockFields.ts` `seriesFieldClock`. Was bleibt, nennt der Kopf
  von `seriesZoneForm.ts`. `heldBackZoneView` ist zu einer festen
  Konstante gefaltet und heißt `DEVICE_CLOCK_ZONE_VIEW`: beide Ränder auf
  der Uhr des Geräts, nichts zu wählen oder zu lesen, wo der Kern nichts
  antwortet (ein Zeitpunkt, der kein RFC 3339 ist). `ruleStartDayOf` liest
  ohne Rahmen das Datum der Felder; der Zweig, der dort den gemerkten Beginn
  las, lief seit H14 nur noch unter „Nur diesen Termin“, wo kein Feld ihn
  las. Die vorläufigen Sätze sind weg: in den Rust-Kommentaren zu
  `clears_zone`, `zones_read_only` und `CalendarZones` (die erzeugten Typen
  mit ihnen), in der Entwickler-Doku und in der Hilfe „Fehlerbehebung“. Dort
  steht jetzt: Ein neuer Termin bekommt im Editor die Zone des Geräts, auf
  Android UTC nur noch über **Termin schnell anlegen** und die anderen Wege
  von Stufe 3; eine Zone, die der Kalender nicht speichert, und am iPhone
  ein Ende auf einer anderen Zone lehnt der Editor ab, Kopieren,
  Verschieben und Importieren lassen sie weg, und eine Zone, die der
  Exchange-Server nicht kennt, obwohl Exchange sie sonst speichert, geht
  bei einem Einzeltermin auch aus dem Editor nicht hinaus: Ein neuer hat
  dann keine, ein geänderter behält die alte (die Liste des Kalenders
  kennt den Server nicht, F3). Bei Microsoft 365 nennt die Hilfe dazu
  die doppelte Stunde beim Zurückstellen der Uhr, in der ein Einzeltermin
  in UTC hinausgeht (3c-2). `git grep -n -i -E "stage
  2|Stufe 2|in stage 1"` findet in Code, Tests, `web/` und TODO keinen
  vorläufigen Verweis zu Zonen mehr: Die Treffer verweisen auf Abschnitte,
  erzählen Geschichte oder gehören zu anderen Bögen (Gruppen,
  Windows-Mitteilungen, Farben, Zeitzonen-Auswahl für Serien). Ohne
  Rückfrage festgelegt (Toni kann es ändern):
  - **Der neue Name sagt, was die Ansicht ist,** nicht, wann sie früher
    galt; sie bleibt in `shared/eventZoneForm.ts`, der Tür zum Kern, und
    der Desktop startet seinen Leser auch mit ihr, bis die erste Antwort
    da ist.
  - **`ruleStartDayOf` verliert `ruleSetAt`, `opened` und `readsNoted`:**
    Wo ein Umfang die Regel rahmt, las jedes Gerät den gemerkten Beginn
    ohnehin (`readsNoted` war dort immer wahr). Am Handy verliert
    `editorRuleStartDay` dazu `occurrence` und `ruleSetAt`.
  - **Zwei Tests fragen den Kern nach der Zone einer neuen Serie**
    (`deviceDefaultZone`) statt `defaultSeriesZone`, wie das Speichern es
    tut. `calendarZonesOf` und `seriesZoneOf` bekommen eigene Tests, aus
    den Tests der gelöschten Wege herausgelöst.
  - **Die Hilfe nennt Kopieren, Verschieben und Importieren** als die
    Wege, auf denen eine Zone noch wegfällt, bis Stufe 3 sie ablehnt (E4
    statt F3; seit 3.4 und 3.5 lehnen sie sie ab), und den Exchange-Server, der eine Zone nicht kennt (Prüfrunde
    1: Die Liste ist die Windows-Tabelle, nicht die des Servers; Prüfrunde
    2: Ein geänderter Termin behält dort seine alte Zone). Der Satz gilt
    nur Zonen, die der Kalender nicht speichert, und zählt nicht jeden Weg
    zu UTC auf; die doppelte Stunde von Microsoft 365 steht deshalb bei
    Microsoft 365.

## Stufe 3 in zehn Schritten (2026-12-14, 3.7 neu seit 2026-12-15)

Grundlage ist eine Kartierung der übrigen Wege auf beiden Geräten (neue
Termine außerhalb des Editors, Ziehen, Kopieren, Verschieben, Import,
Mitziehen bei Gruppen) mit einem Kritiker, der die Angaben im Code
nachgeprüft hat (wf_de5fcbe4-db8, nur lesend, auf 579711c7). Die Schritte
heißen 3.1 bis 3.10, weil 3a bis 3e die Schritte von PR 3 in Stufe 1 sind.

Entscheidungen (Toni, 2026-12-14, per Rückfrage; K1 bis K4 nach Empfehlung,
K5 nicht):

- **K1 — Ziehen landet auf dem gezogenen Tag.** Ein Termin mit eigener Zone
  behält beim Ziehen auf einen anderen Tag seine Uhrzeit auf seiner Uhr
  (E13). Aperio zählt die Tage so, dass er immer auf dem Tag landet, auf den
  du ihn ziehst, auch in Wochen, in denen die beiden Uhren an verschiedenen
  Tagen umstellen. Auf dem Gerät kann seine Uhrzeit dabei um eine Stunde
  wandern; die Ansage nennt dann die neue Uhrzeit.
- **K2 — Kopieren, Verschieben und Duplizieren lehnen ab, mit Satz.** Kann
  der Zielkalender eine Zone des Termins nicht speichern (eine Zone, die
  seine Liste nicht hat, am iPhone ein Ende auf einer anderen Zone; ein
  Kalender ohne Zonen nach K7 nicht), wird nichts geschrieben (E4 statt F3). Der Dialog
  bleibt offen und sagt: „Dieser Kalender kann die Zeitzone New York nicht
  speichern. Wähle einen anderen Kalender oder ändere die Zeitzone im
  Termin.“ Beim Ziehen auf die Seitenleiste und bei Strg+D kommt der Satz
  als Ansage.
- **K3 — Die Importliste wählt ab und nennt den Grund.** Eine Zeile mit einer
  Zone, die der gewählte Kalender nicht speichert, wird abgewählt und sagt
  es („Zeitzone New York kann dieser Kalender nicht speichern“). Die übrigen
  werden importiert, der Schlusssatz nennt die abgelehnten. Über
  „Bearbeiten“ wählst du im Termin eine andere Zone; ein anderer Kalender
  prüft die Liste neu.
- **K4 — Zwischen Einzeltermin und Serie zieht die Zone nicht mit.** Ist eine
  Kopie in ihrem Kalender eine Serie und der geänderte Termin ein
  Einzeltermin, oder umgekehrt, bekommt sie die übrigen Änderungen, und die
  Mitzieh-Frage nennt sie („Die Kopie im Kalender Arbeit ist eine Serie; die
  Zeitzone gilt für sie nicht.“).
- **K5 — Bei Vorkommen ziehen beide Umfänge mit.** Bei „Nur diesen Termin“
  zieht eine geänderte Zone zum selben Vorkommen jeder Kopie, wo deren
  Kalender einem Vorkommen eine eigene Zone geben kann (E11); sonst nennt
  die Frage die Kopie. Bei „Diesen und alle folgenden“ wechseln die Kopien
  ab derselben Stelle auf die neue Zone, wie eine Serie beim Mitziehen
  zwischen Serien (143a), auch wo der Umfang ab dem ersten Termin die Zone
  ändert (dort kam bisher gar keine Frage). Empfohlen war, „Diesen und alle
  folgenden“ nur mit einem Satz („Die Zeitzone zieht hier nicht mit.“)
  anzubieten; Toni hat den größeren Bau gewählt.
- **K6 — Eine ganze Serie rückt um die gezogenen Tage** (Toni, 2026-12-14,
  per Rückfrage nach Prüfrunde 1 von 3.2, nach Empfehlung). Auf einen Tag
  gezogen, rückt jeder Termin der Serie so viele Tage, wie gezogen, auf der
  Uhr der Serie. So steht sie fast das ganze Jahr am Zieltag; liegt sie auf
  dem Gerät nahe Mitternacht, kann der gezogene Termin in Wochen zwischen
  zwei Umstellungen einen Tag daneben stehen, und die Ansage nennt Tag und
  Uhrzeit. Verworfen: K1 wörtlich auch für Serien (der gezogene Termin
  landet immer am Zieltag, dafür steht die Serie im übrigen Jahr einen Tag
  daneben und rückt um einen Tag mehr oder weniger als gezogen).
  Einzeltermine und „Nur diesen Termin“ folgen weiter K1.
- **K7 — Ein Kalender ohne Zonen nimmt Kopien ohne Zone** (Toni,
  2026-12-14, per Rückfrage, nach Empfehlung). Kopieren, Verschieben und
  Duplizieren in einen Kalender, der keine Zonen speichert (`"none"`, nur
  über Plugins), schreiben den Termin ohne Zone und ohne Satz, wie das
  Verschieben im Editor seit Stufe 2. Eine Regel im Kern für beide Wege.
- **K8 — Bei „Diesen und alle folgenden“ ist die Zone wählbar** (Toni,
  2026-12-15, per Rückfrage, gegen die Empfehlung; hebt 21a auf). Der Rest
  einer Serie bekommt die beiden Zonen-Knöpfe wie die ganze Serie, und die
  Kopien einer Gruppe wechseln ab derselben Stelle auf die neue Zone (K5,
  143a). Anlass: Die Kartierung für das Mitziehen (wf_0c747fa2-2e3, nur
  lesend) zeigte, dass sich die Zone des Rests nach 21a nur ändert, wo er in
  einem Kalender ohne Zonen landet oder eine ganztägige Serie Uhrzeiten
  bekommt; K5 hätte für den Rest fast nie gegriffen. Empfohlen war, 21a zu
  behalten: Die Kopien behalten ihre Zone, und die übrigen Änderungen
  ziehen auch dort mit, wo der Umfang ab dem ersten Termin die Zone ändert.
  Verworfen auch: Die Kopien ziehen wörtlich auf keine Zone.
- **K9 — Das Mitziehen zu einem Vorkommen schreibt in die Serie der Kopie
  (79b)** (Toni, 2026-12-15, per Rückfrage, nach Empfehlung). Wo der
  Kalender der Kopie Ausnahmen hält, bleibt ihr Vorkommen in der Serie und
  bekommt die Änderung samt Zone (E11). Sonst wird es wie bisher
  herausgelöst; die Zone gilt dort nicht, und die Frage nennt die Kopie.
  Das gilt für jede Änderung an einem Vorkommen, nicht nur für die Zone.
  Bisher löste das Mitziehen jedes Vorkommen heraus, obwohl
  `occurrenceWrite` die Gruppe schon als Aufrufer nennt.

K10 bis K13 kamen aus der Kartierung für 3.8 (wf_a731519d-396, nur
lesend). Sie zeigte, dass das Mitziehen bei „Nur diesen Termin“ jede Kopie
am Platz des geänderten Termins herauslöst: Ein Einzeltermin bekam einen
zweiten Termin daneben und eine Fehlermeldung, eine Serie ohne Termin an
diesem Tag einen neuen, eine Kopie zu einer anderen Uhrzeit ein Duplikat.

- **K10 — Ein Einzeltermin wird wie der geänderte Termin geschrieben**
  (Toni, 2026-12-15, per Rückfrage, nach Empfehlung). Ist eine Kopie bei
  „Nur diesen Termin“ ein Einzeltermin und liegt sie höchstens 12 Stunden
  neben dem geänderten Vorkommen, bekommt sie die Änderung samt Zonen wie
  ein Einzeltermin: Beide sind ein einzelner Termin, K4 trennt nur eine
  Serie von einem Einzeltermin. Liegt sie weiter weg, gilt K11. Verworfen:
  die Felder ohne Zone (K4 wörtlich); nichts schreiben und nur nennen.
- **K11 — Eine Serie ohne Termin an dieser Stelle bekommt nichts** (Toni,
  2026-12-15, per Rückfrage, nach Empfehlung). Hat eine Kopie bei „Nur
  diesen Termin“ kein Vorkommen höchstens 12 Stunden neben dem geänderten
  (ein anderes Muster, dort gelöscht, weiter weg), schreibt das Mitziehen
  nichts und nennt sie einmal, ohne „Erneut versuchen“, das nie gelingen
  könnte. Verworfen: wie bisher ein neuer Termin zur Zeit des geänderten
  und eine Ausnahme, die nichts trifft.
- **K12 — Eine ganztägige Kopie mit neuen Uhrzeiten, deren Kalender die
  Zone nicht nehmen kann** (Toni, 2026-12-15, per Rückfrage, nach
  Empfehlung). Ein Einzeltermin bekommt die Uhrzeiten auf der Zone, die
  ein neuer Termin in seinem Kalender bekäme (E1, keine, wo es keine gibt),
  und wird genannt; die geänderten Zeiten bleiben so erhalten (E12). Eine
  Serie bleibt ganztägig, bekommt nur die Texte und wird genannt, damit
  ihre Termine nicht wandern (146a). Verworfen: jede solche Kopie bleibt
  ganztägig; die Zone des Geräts ohne Prüfung wie vor T10.
- **K13 — Ein Einzeltermin beim Rest mit neuer Zone bekommt deine
  Verschiebung** (Toni, 2026-12-15, per Rückfrage, nach Empfehlung).
  Ändert „Diesen und alle folgenden“ die Zone, bekommt eine Kopie, die ein
  Einzeltermin ist, die Verschiebung, die du selbst gemacht hast (gemessen
  von dem Beginn, auf den die Antwort zur Zone die Serie legt), und die
  Texte, wie ohne Zonenwechsel; die Zone bekommt sie nicht (K4), und die
  Frage nennt sie. Verworfen: nur die Texte wie beim Ändern der ganzen
  Serie.

Ohne Rückfrage festgelegt (Toni kann es ändern):

- **Neue Termine außerhalb des Editors** (Schnell-Hinzufügen auf beiden
  Geräten, Magic Tap und „+ Neuer Termin“ am Handy, die dort landen, Siri)
  bekommen die Vorgabe des Kerns an beiden Rändern (`deviceDefaultZone` mit
  der Zeile des Kalenders), keine, wo der Kern keine gibt (UTC, unbekannter
  Name, Kalender ohne Zonen oder ohne diese Zone, 26a, T10), ohne Frage. Die
  Ansage bleibt (E3). Siri nimmt die Zone des Augenblicks, in dem du
  sprichst. `withCreatedSeriesZone` geht, damit es eine Regel für E1 gibt.
- **Ziehen:** Das Ende behält die verstrichene Zeit (102a, wie der Editor
  auf zwei Uhren); eine Uhrzeit, die die Uhr am Zieltag überspringt, gilt
  vorwärts gelesen (wie beim Ziehen einer Serie); das Ablegen auf eine
  Uhrzeit im Raster bleibt Gerätezeit (T13); eine Zeile mit
  `zones_read_only` rückt auf der Uhr des Geräts (E10, F1); ganztägige
  Termine bleiben auf Gerätetagen (46a). Das Handy kann keinen Termin in der
  Ansicht ziehen; dort ändert sich nichts.
- **Kopieren, Verschieben, Duplizieren, Import:** Das Urteil fällt vor jedem
  Schreiben, über die Zeile, die geschrieben würde; ein abgelehntes
  Verschieben eines Vorkommens schreibt auch die Ausnahme nicht. Ganztägige
  Zeilen werden nie abgelehnt (46a). Eine Zeile mit `zones_read_only` (H4)
  geht als Einzeltermin mit den Zonen, die sie trägt, geprüft wie beim
  Verschieben im Editor (2c); heute markiert nur Microsoft 365 solche
  Zeilen, sie tragen keine Zone und gehen ohne, nie mit der des Geräts
  (vorhersagbar statt geraten). Ein Termin
  aus einer Datei ohne Zone bleibt ohne. Die Sätze nennen die Stadt der Zone
  wie 98a und keinen Anbieter (132a). Am Handy ist eine Ablehnung eine
  Fehlerzeile mit Ansage, keine native Frage: Sie verlangt keine
  Entscheidung. Die F3-Zeile im Adapter bleibt als zweite Linie für eine
  Zone, die ein Server nicht kennt (41a).
- **Mitziehen:** Eine Kopie, die die Zone nicht nehmen kann (Zone nicht
  speicherbar, Ende am iPhone, ganztägig, `clears_zone` aus, H3,
  `zones_read_only`, H4, K4), bekommt die übrigen Felder und wird genannt
  (146a). Das Ende einer Serie zieht als eigene Zone mit (E7). Mitziehen
  benachrichtigt keine Gäste (`send_invitations: false`, wie bei Zeiten).
  Eine Kopie, die von ganztägig auf Uhrzeiten wechselt, bekommt die Zone des
  geänderten Termins statt der des Geräts, und ihr Kalender wird geprüft
  (bisher ohne Prüfung, T10).

Die Schritte, gestapelt, jeder lässt main lauffähig, Desktop und Handy
zusammen:

- **3.1 — Neue Termine außerhalb des Editors (E1).** `shared` bekommt
  `newEventZones`; Schnell-Hinzufügen auf beiden Geräten und Siri nehmen
  es; `withCreatedSeriesZone` und `preserveRecurrenceZone` gehen; die Hilfe
  verliert den UTC-Satz zu „Termin schnell anlegen“.
- **3.2 — Ziehen auf der Uhr des Termins (E13, T13, K1).** Ein Helfer
  verschiebt den Beginn um ganze Tage auf seiner Uhr; `moveActions`
  nutzt ihn für Einzeltermin, Vorkommen an Ort und herausgelöstes
  Vorkommen, `moveSeries` zählt die Tage wie gezogen; die Ansage nennt
  eine gewanderte Uhrzeit; Hilfe (Tutorial Termine).
- **3.3 — Der Kern urteilt, ob eine Zeile in einen Kalender passt** (ohne
  Aufrufer, wie 2d-4): dieselbe Regel wie die Ablehnung des Editors, eine
  Tür zu beiden Plattformen, Sätze in `shared`.
- **3.4 — Kopieren, Verschieben, Duplizieren lehnen ab (K2).**
- **3.5 — Die Importliste lehnt ab (K3).**
- **3.6 — Mitziehen im Kern: die Zonen jedes Termins (E12, E7, K4).**
- **3.7 — Die Zone des Rests ist wählbar (K8),** auf beiden Geräten, in
  Teilschritten (seit 2026-12-15; bis dahin hieß 3.7 das Mitziehen bei
  Vorkommen, die Schritte danach rücken um eins).
- **3.8 — Mitziehen im Kern: Vorkommen und ab einem Vorkommen (K5, K9
  bis K13).**
- **3.9 — Editoren und Mitzieh-Dialoge auf beiden Geräten (E12, K4, K5,
  K9 bis K13),** in fünf Teilschritten (kartiert am 2026-12-15): 3.9a
  „Ganze Serie“ (E12, E7, T10, K4, K12); 3.9b „Nur diesen Termin“ schreibt
  in das Vorkommen jeder Kopie, ohne Zone (K9 bis K11); 3.9c die Zone bei
  „Nur diesen Termin“ (K5, E11, K12); 3.9d-1 der Rest ohne Zonenwechsel;
  3.9d-2 eine am Rest gewählte Zone zieht mit (K5, K8, K13).
- **3.10 — Abschluss:** Status, Hilfe, TODO, `git grep -n -i -E "stage
  3|Stufe 3|until stage"` ohne vorläufigen Verweis.

Außerhalb von Stufe 3 (in TODO.md): kein Duplizieren eines Termins am
Handy; Ziehen fragt nie „Teilnehmer benachrichtigen“; Webex-Besprechungen
gehen in UTC hinaus, und ein verschobener Termin ändert seine Besprechung
nicht; `DESIGN.md` beschreibt „Unterkante ziehen“, das nicht gebaut ist.

**3.1 gebaut, neue Termine außerhalb des Editors:** `newEventZones` in
`shared/eventZoneForm.ts` fragt den Kern (`deviceDefaultZone` mit der Zeile
des Kalenders) und gibt beiden Rändern dieselbe Zone oder keine.
Schnell-Hinzufügen am Desktop nimmt die Zeile aus dem Speicher der Kalender,
am Handy `quickAddZones` (`mobile/src/state/quickAddZones.ts`); Magic Tap und
„+ Neuer Termin“ landen dort. Siri schreibt die Zone des Augenblicks in die
Anfrage (`zone` in `AperioShortcuts.swift`), und das Abarbeiten der Warteschlange
gibt sie dem Kern. `withCreatedSeriesZone` und `preserveRecurrenceZone` sind
weg: Der Stempel traf keinen Termin mehr, weil jede Anlage, die eine Regel
trägt, ihn abschaltete und ihre Zonen selbst nennt. Die Hilfe sagt in „Ein
Termin zeigt nach dem Speichern in Aperio die Zeitzone UTC“, dass ein neuer
Termin die Zone des Geräts bekommt, wo sein Kalender sie speichern kann, im
Editor, mit „Termin schnell anlegen“ und mit Siri, und in „Ein Android-Termin
zeigt in einer anderen App die Zeitzone UTC“, dass ein Termin ohne eigene
Zone, den du dorthin kopierst, verschiebst oder importierst, dort weiter in
UTC steht (`applyZones` schreibt `UTC` für eine
neue Zeile ohne Zone). Schnell-Hinzufügen las eine Uhrzeit, die die Uhr
überspringt, damals weiter vorwärts, statt sie wie der Editor abzulehnen
(H5), wie schon vor 3.1; seit R1 lehnt es sie ab (siehe „Nach Stufe 3:
kleine Reste“). Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Das Handy liest die Kalender beim Speichern noch einmal,** wo das
    Laden beim Öffnen noch nicht da ist, damit die Fakten des Kalenders
    entscheiden und nicht das „alle Zonen“ des Kerns für einen Kalender, den
    er nicht kennt. Findet auch das ihn nicht, entscheidet der Kern ohne ihn.
  - **Siri nimmt die Zone, die das iPhone beim Sprechen hatte;** eine
    Anfrage eines älteren Builds ohne sie nimmt die Zone des Handys beim
    Abarbeiten. Die Version der Warteschlange bleibt 1, das Feld ist
    zusätzlich.
  - **Kein eigener Vergleichstest Desktop gegen Handy:** Beide rufen
    dieselbe Funktion, und ihre Tests erwarten dieselben Zonen.

**3.2 gebaut, Ziehen auf der Uhr des Termins** (seit 2026-12-29 im Kern,
`cal_core::event_drop`)**:** `shared/dayDrag.ts`
verschiebt den Beginn eines Einzeltermins oder eines Vorkommens um ganze
Tage auf seiner Uhr (`droppedOnDay`): auf der Zone seines Beginns über den
Kern (`wallOf`, `instantOf`), auf der Uhr des Geräts, wo er keine Zone, eine
UTC-Zone oder einen unbekannten Namen trägt (E10, `dragClock`). Ganztägige
Termine rücken um Gerätetage (48a). `landingOnDay` zählt die Tage: die des
Geräts, und wo der Termin damit auf dem Gerät einen Tag daneben landet,
einen Tag weniger oder mehr, wenn er so auf dem gezogenen Tag landet (K1).
`moveActions` nimmt es für Einzeltermin, Vorkommen an Ort und
herausgelöstes Vorkommen. `moveSeries` rückt eine Serie um die gezogenen
Tage auf ihrer Uhr (K6, `moveSeriesInstant`), statt die Tage aus dem auf dem
Gerät verschobenen Beginn zu lesen; daraus wurde nahe Mitternacht auf der
Uhr der Serie in einer Woche, in der die beiden Uhren verschieden
umstellen, ein Tag zu viel oder zu wenig. Das Ablegen im Stundenraster
bleibt Gerätezeit (T13). `onLanded` meldet den neuen Beginn, sobald er
geschrieben ist, auch wo ein späterer Schritt desselben Verschiebens
scheitert (eine herausgelöste Kopie, deren Original stehen blieb oder sich
nicht ausnehmen ließ, eine Farbe, die nicht folgte, 277); nie, wo das
Schreiben selbst scheitert, da es vielleicht nicht ankam. Woche und Monat
sagen „… verschoben, auf deinem Gerät jetzt um …“ an, wo die Uhrzeit auf
dem Gerät gewandert ist oder der Tag ein anderer ist (`dayDropSentence`);
wo statt des Verschiebens die zurückgekehrten gelöschten Termine (253), das
stehen gebliebene Original (277) oder ein gescheiterter späterer Schritt
gesagt werden, folgt „„Titel“ beginnt auf deinem Gerät jetzt am … um …“
(`withLandedAfter`). Die Hilfe (Tutorial Termine, de und en) sagt, dass ein
Termin seine Uhrzeit in seiner Zeitzone behält, wann er auf dem Gerät
wandert und wo er landet. Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Wo kein Tag passt, bleibt die Zahl der gezogenen Tage.** Stellt eine
    Umstellung die Gerätezeit eines Termins nahe Mitternacht über
    Mitternacht hinaus, zeigt das Gerät ihn an einem Tag gar nicht (eine
    Umstellung in die andere Richtung zeigt ihn an einem Tag zweimal).
    Gezogen auf diesen Tag, rückt er so viele Tage wie gezogen, landet einen
    Tag daneben, und die Ansage nennt Tag und Uhrzeit.
  - **Das Ende behält die verstrichene Zeit, auch ohne Zone.** Bisher
    behielt ein Termin auf der Uhr des Geräts beim Ziehen auf einen Tag beide
    Uhrzeiten; jetzt behält das Ende wie beim Editor und beim Ziehen einer
    Serie die Dauer (102a). Anders wird es nur für einen Termin über die
    Nacht einer Umstellung.
  - **Sekunden fahren mit:** Die Uhr des Kerns nennt Minuten; die Sekunden
    eines gespeicherten Beginns bleiben.
  - **Eine Ansage, keine Frage:** Die gewanderte Uhrzeit wird angesagt (K1).
    Der deutsche Satz „auf {{date}} um {{time}} verschoben“ hatte ein
    gerades schließendes Anführungszeichen; er hat jetzt das deutsche.

**3.3 gebaut, das Urteil des Kerns:** Die Tür der Zonen des Formulars
(`event_zone_form`) hat eine neue Frage, `intoCalendar`: die Zeile, die ein
Kopieren, Verschieben oder Duplizieren schreiben würde (bei einer Serie ihr
Kopf, bei einem Vorkommen der Einzeltermin, der es dort wird), oder ein
Termin der Importliste, und der Zielkalender. Die Antwort ist die des
Speicherns (`SavedZones`): die Zonen, die geschrieben werden, und warum der
Kalender ablehnt. `zones_into_calendar` fragt dafür die Regel, mit der der
Editor einen Termin in einen anderen Kalender verschiebt
(`event_zones_to_save` mit `calendar_moved`, nichts geändert), so urteilen
beide Wege gleich (K7): Jeder Rand schreibt die Zone, die die Zeile trägt,
wörtlich (3a); ein Kalender ohne Zonen nimmt eine Zeile mit Uhrzeiten ohne
sie und lehnt nichts ab; eine ganztägige Zeile behält ihre Zonen und wird
nie abgelehnt (46a, 47a). Abgelehnt wird, in dieser Reihenfolge, die Zone
des Beginns, die der Kalender nicht speichern kann, dann die des Endes
(E4, kanonisch verglichen; keine Zone, UTC und ein unbekannter Name passen
immer), dann zwei Uhren, wo der Kalender kein eigenes Ende behält (T4).
Nichts nimmt eine Zone weg (H3 fragt nur im eigenen Kalender), nichts
bekommt die des Geräts. `shared` fragt es mit `zonesIntoCalendar` und sagt
es mit `intoCalendarRefusalText` an drei Stellen: im Dialog und beim Ziehen
auf die Seitenleiste mit dem Ausweg „anderer Kalender oder Zeitzone im
Termin“ (K2), beim Duplizieren im eigenen Kalender nur mit der Zeitzone im
Termin, in der Importliste als Grund der Zeile (K3). Beide Türen (WASM,
UniFFI) reichen die Frage durch; `eventZoneForm.json` hält fünf Zeilen
dafür. Noch ruft es niemand: 3.4 und 3.5. Mit ihnen stimmen drei Texte
nicht mehr, die heute F3 beschreiben, und ändern sich dort: der Kommentar
von `CalendarZones` (`calendar_zones.rs`), T4 („Kopiert, verschoben oder
importiert speichert das iPhone die Zone des Beginns“) und die Hilfe zur
Fehlerbehebung (Kopieren, Verschieben, Import lassen die Zone weg). Die
Ränder zählen, wie die Zeile sie gibt: Ein Ende ohne Zone neben einem
Beginn mit Zone sind zwei Uhren; ein fehlendes Ende hat schon der Leser
eines Anbieters mit der Zone des Beginns gefüllt. Ohne Rückfrage festgelegt
(Toni kann es ändern):
  - **Eine Zeile mit `zones_read_only` geht mit ihren Zonen.** Der Plan
    sagte „ohne Zone“; gemeint war, dass sie nicht die Zone des Geräts
    bekommt. Der Editor verschiebt eine solche Zeile als Einzeltermin mit
    den Zonen, die sie trägt (2c). Heute markiert nur Microsoft 365 solche
    Zeilen, und die tragen keine Zone; gibt ein Adapter später einer eine,
    gilt dieselbe Regel auf beiden Wegen.
  - **Duplizieren hat einen eigenen Satz.** Es bleibt im Kalender des
    Termins, der Ausweg „anderer Kalender“ passt dort nicht.

**3.4 gebaut, Kopieren, Verschieben und Duplizieren lehnen ab (K2):** Die
Zeile, die geschrieben wird, geht vor jedem Schreiben durch das Urteil des
Kerns (`zonesWrittenInto` in `shared/intoCalendar.ts`): der Kopf einer Serie
(wie die Schreibweise ihn lädt) oder ein Einzeltermin, bei „Nur diesen
Termin“ das Vorkommen als der Einzeltermin, der es wird, ohne Regel und mit
den Zonen, auf denen es stand (E6, T9). Geschrieben werden die Zonen des
Kerns: Eine Zeile mit Uhrzeiten geht in einen Kalender ohne Zonen ohne sie
(K7), eine ganztägige behält die Zonen, die sie trägt (46a, 47a). Lehnt der Kalender ab, wirft
es `IntoCalendarRefusedError`, bevor etwas geschrieben ist; ein Vorkommen
verliert auch seine Ausnahme nicht. Das gilt in `moveOrCopyEvent`
(`shared/eventAnew.ts`, für beide Geräte) und `duplicateEvent`. Der Dialog
„Verschieben/Kopieren“ (beide Geräte) und das Ablegen auf der Seitenleiste
bereiten die Zeile vorher vor (`prepareWrite`, seit PR 10a vom
Teilen-Bogen auf `prepareAnew` in `shared/writtenAnew.ts`, DESIGN.md 7.5): aus
derselben gelesenen Zeile die Erinnerungen für die Frage und die Ablehnung,
und geschrieben wird genau diese Zeile. So kommt
der Satz vor jeder Frage nach Erinnerungen oder Einladung: im Dialog als
Fehlerzeile (am Handy mit Ansage), der Dialog bleibt offen und nimmt einen
anderen Kalender; die Seitenleiste sagt ihn an und verschiebt nichts;
Strg+D sagt den Satz des Duplizierens an (`duplicateFailedSentence`). Die
Hilfe zur Fehlerbehebung, das Tutorial „Termine“, T4 und der Kommentar von
`CalendarZones` sagen es. Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Zweimal geurteilt.** Die Oberfläche urteilt vor der Frage, die
    Schreibweise noch einmal vor dem Schreiben, beide mit demselben Satz.
    Seit PR 10a liest das Schreiben den Kopf einer Serie nicht mehr neu,
    sondern schreibt, wonach gefragt wurde. Die Zeile des Zielkalenders
    ist in beiden Dialogen die des Drucks (nach „Ja“ schreibt derselbe Druck
    weiter); nur die Seitenleiste liest sie nach einer Frage neu.
  - **Ein Kopf, der sich nicht laden lässt, wird nicht beurteilt.** Aperio
    sagt dann, dass die Serie nicht geladen werden konnte, und schreibt
    nichts; seit PR 10a schon vor der Frage.
  - **Die Angaben zum Zielkalender reisen mit dem Warten.** Jede Oberfläche
    reicht der Schreibweise schon die Zeile des Zielkalenders
    (`MoveCopySteps.target`); deren Typ nimmt jetzt auch die vier
    Angaben zu Zonen. Fehlt eine, gilt die Vorgabe des Kerns.
  - **Kein zweites Netz im Host.** `guard_update` urteilt nicht; die
    Oberflächen tun es vorher. Die F3-Zeile im Adapter bleibt für eine Zone,
    die ein Server nicht kennt (41a); seit 3.5 urteilt auch die Importliste
    vorher.
  - **Am Handy sagt die Ansage den Satz allein**, wie „Bitte ein Ziel
    auswählen.“, ohne „Fehler:“ davor: Sie meldet keinen Fehler, sondern was
    der Kalender nicht kann.

**3.5 gebaut, die Importliste lehnt ab (K3):** `zoneRefusedRows` in
`shared/fileImport.ts` fragt für jede Zeile der Datei das Urteil des Kerns
wie beim Kopieren (`intoCalendarRefusalOf`, eine Zeile als die, die sie in
der Datei ist), gegen den gewählten Kalender. Eine abgelehnte Zeile ist
abgewählt und lässt sich nicht anwählen; ihr Etikett endet mit dem Grund
(„Zeitzone New York kann dieser Kalender nicht speichern“), ein Hinweis
unter dem Kalender nennt alle mit Titel und Grund und den Auswegen: „wähle
einen anderen Kalender, oder öffne ihn im Editor und ändere dort die
Zeitzone“. Der andere Kalender steht vorn, weil der Editor die Zonen einer
Einladung, die der Kalender als fremde behält (I6), nicht ändern lässt;
„im Editor öffnen“ ist auch, was der Screenreader für den Knopf
„Bearbeiten …“ sagt („„Messe“ im Editor öffnen“). Importiert wird der Rest;
bleiben dabei Zeilen aus, die geschrieben werden sollten (gewählt: weder von
der Person abgewählt noch als vorhanden, I4; eine abgelehnte Zeile wird
abgewählt gezeigt, ihre Wahl bleibt darunter), bleibt die Liste
offen und sagt nach dem Ergebnis „Nicht importiert, weil „Arbeit“ das nicht
speichern kann: „Messe“ (Zeitzone New York).“ mit denselben Auswegen
(`importedNotice`). Der Editor lehnt nach E4 ab und lässt eine andere Zone
wählen; eine dort importierte Zeile nennt die Liste nicht mehr.
`importedCreate` schreibt
die Zonen des Kerns (`zonesWrittenInto`, also auch K7) und wirft für eine
abgelehnte Zeile. Beide Geräte; die Hilfe zur Fehlerbehebung, das Tutorial
„Termine“, T4 und der Kommentar von `CalendarZones` sagen es. Ohne
Rückfrage festgelegt (Toni kann es
ändern):
  - **Die Wahl der Person bleibt darunter.** Eine abgelehnte Zeile wird nur
    abgewählt gezeigt, ihre Wahl bleibt gemerkt: Ein anderer Kalender, der
    sie nimmt, zeigt sie wieder angehakt, und eine Zeile, die die Person
    selbst abgewählt hat, bleibt abgewählt. So greift die Ablehnung nicht in
    das Abwählen dessen ein, was schon im Kalender steht (I4).
  - **Ein Kalenderwechsel sagt es an, das Öffnen nicht.** Beim Öffnen (und
    wenn die Kalenderliste nachkommt) steht der Hinweis unter dem Kalender;
    erst ein Wechsel sagt die abgelehnten Zeilen an. Der Satz wartet, bis
    der neue Kalender auch gesagt hat, was er schon hält und wie er
    Einladungen nimmt, und geht mit diesen Sätzen in einer Ansage hinaus
    (Prüfrunde 1: eine Antwort einen Augenblick später hätte ihn ersetzt).
    Bleibt eine dieser Antworten aus, bleibt die Ansage aus; der Hinweis
    steht trotzdem da, und „Importieren“ sagt, dass Aperio noch prüft. Ein
    weiterer Wechsel verwirft, was der vorige zurückhielt. Am iPhone reiht
    sich die Ansage hinter das Vorlesen der Auswahl, zu der der Fokus
    zurückkehrt (`sayAfterFocusMove`), unter Android wartet sie ebenso lange
    (`FOCUS_SAY_DELAY_MS`). Öffnet man den Editor, bevor die Antworten da
    sind, verwirft die Liste, was sie zurückhält oder noch sagen will: am
    Desktop mit der Liste selbst, die unter dem Editor abgebaut wird, am
    Handy, wo sie darunter bleibt, ausdrücklich, damit nichts über dem
    Editor gesagt wird; Hinweis und Zeilen sagen es weiter. Der Satz zu den
    Zonen entsteht erst beim Sagen, aus den Zeilen, wie sie dann sind
    (Prüfrunde 3). Ein Kalender, der alle nimmt, sagt nichts; die Zeilen
    sind dann wieder angehakt.
  - **Jede Art Zeile wird einmal beurteilt.** Das Urteil liest nur die
    beiden Zonen, „Ganztägig“ und die Regel; gleiche Zeilen einer großen
    Datei fragen den Kern nicht noch einmal (Prüfrunde 2).
  - **Eine Zeile, die schon dasteht und abgelehnt ist, bietet keine Kopie
    an.** Der Satz zu I4 bietet die Kopie nur für vorhandene Zeilen an, die
    sich anwählen lassen, und nennt die abgelehnten danach: „Schon in
    „Arbeit“: „Chorprobe“. Abgewählt; wer einen anwählt, importiert ihn als
    Kopie. Auch schon dort und abgewählt: „Messe“.“ Sind alle abgelehnt,
    heißt es nur „Schon in „Arbeit“: „Messe“. Abgewählt.“ (Prüfrunden 1
    und 2).
  - **Ein Druck auf eine abgelehnte Zeile sagt, warum.** Am Desktop ist das
    Kästchen `aria-disabled` (kein natives `disabled`, das den Fokus
    strandet), am Handy nicht als nicht verfügbar markiert, damit seine
    Aktion „„Messe“ im Editor öffnen“ erreichbar bleibt; dort ist der Rahmen
    gestrichelt. Sehende lesen den Grund in der Zeile und im Hinweis.
  - **„Kein Termin ausgewählt.“** bekommt den Hinweis angehängt, wenn
    gewählte Zeilen abgelehnt sind.
  - **Am Handy verschwindet ein Hinweis, wenn der Editor sich öffnet**, wie
    am Desktop, wo die Liste unter dem Editor abgebaut wird: Er beschreibt
    die Liste, wie sie vor dem Editor war.
  - **Kein Satz in der Frage vor dem Import.** Die abgelehnten Zeilen sind
    nicht gewählt; die Frage nennt nur, was geschrieben wird.

**3.6 gebaut, Mitziehen im Kern: die Zonen jedes Termins (E12, E7, K4):**
Die Mitnahme (`plan_carry`) nennt die Zone jedes Randes als eigenes Feld,
`start_zone` und `end_zone` statt `zone`, verglichen auf der Uhr
(`named_clock`); ein ganztägiger Termin hat keine, und das zählt nicht als
Änderung. `carry_onto` schreibt weiter keine Zone; wie eine Kopie sie
bekommt, urteilt der Kern für jede Kopie:
  - **Der Beginn einer Serie** rückt ihre Vorkommen und bleibt bei
    `zone_carry` (143a). Neu: Das Ende zieht dort als eigene Zone mit (E7).
    Ging das Ende der Serie auf eine andere Uhr, bekommt das Ende der Kopie
    die neue Zone. Ging nur der Beginn, geht ein Ende auf der Uhr des
    Beginns der Kopie mit ihm (E9); ein Ende mit eigener Zone bleibt. Ein
    Ende, das schon auf der Uhr steht, die es bekäme, behält seine Zone
    (120a). Der Kalender urteilt über beide Ränder wie beim Editor: die
    Zone des Beginns, die er nicht speichern kann, dann die des Endes (E4),
    zwei Uhren, wo er kein eigenes Ende behält (T4), eine weggenommene Zone,
    wo er das nicht kann (H3). Die Frage trägt dafür `endZone` und
    `clearsZone` des Kalenders, die Antwort `end_tzid`.
  - **Jede andere Zone** (Beginn und Ende eines Einzeltermins, das Ende
    einer Serie, das sich allein geändert hat) benennt eine Uhr für
    Zeitpunkte, die bleiben. Sie urteilt `zones_onto_copy`
    (`group_copy_zones.rs`, über die Tür der Zonen des Formulars als
    `ontoCopy`) mit der Regel, mit der der Editor der Kopie eine Wahl nähme
    (`event_zones_to_save`). Jeder Rand reist für sich und nur, wo er sich
    geändert hat; ging nur der Beginn, geht ein Ende auf der Uhr des Beginns
    der Kopie mit (E9). Ein Rand, der schon auf dieser Uhr steht, behält
    seine Schreibweise (3a); ein Name, den tzdata nicht kennt, steht wie im
    Editor auf keiner. Zuerst die Zeile: Eine Kopie der anderen Art (K4),
    eine, die ganztägig bleibt, und eine mit `zones_read_only` (H4)
    bekommen die Zonen nicht. K4 gilt auch, wo der Beginn einer Serie
    wechselt: So wird eine Kopie genannt, die Einzeltermin ist, wenn der
    Termin beim Speichern zur Serie wurde (dann fragt `zone_carry` keine
    Kopie, weil die Serie vorher keine war). Dann ein Kalender ohne Zonen: nichts, ohne
    Satz (K7). Dann der Kalender wie oben. Eine Kopie, die mit dem
    geänderten Termin von ganztägig auf Uhrzeiten wechselt, bekommt beide
    Zonen (T10). Seit 3.8a bekommt ein Einzeltermin, der so Uhrzeiten
    bekommt und dessen Kalender die Zonen nicht nehmen kann, die Zone
    eines neuen Termins (K12).

`ZoneCarryRefusal` gilt für beide Wege und hat fünf neue Gründe:
`a_series`, `zones_read_only`, `end_zone_not_storable`, `end_zone`,
`keeps_zone`; `not_a_series` (seit 146a) hat jetzt einen eigenen Satz. Die Mitzieh-Frage nennt die Felder mit `carryFieldNames`:
„Zeitzone: Berlin“, wo beide Ränder auf dieselbe Stadt gingen, sonst
„Zeitzone Beginn: Berlin“ und „Zeitzone Ende: London“. Der Satz für ein
Ende, das der Kalender nicht speichern kann, nennt die Stadt des Endes. Die
beiden Mitzieh-Dialoge schreiben das Ende einer Serie mit seiner eigenen
Zone. Seit 3.9a fragen die Dialoge bei „Ganze Serie“ jede Kopie über
`zones_onto_copy`: für die Zonen eines Einzeltermins, für ein allein
geändertes Ende einer Serie und für die Sätze zu K4. `eventZoneForm.json`
hat 20 Zeilen dafür, `groupZoneCarry.json` 18 neue. Ohne Rückfrage
festgelegt (Toni kann es ändern):
  - **Jeder Rand reist für sich.** Geht nur das Ende auf eine andere Zone,
    bekommt die Kopie nur das neue Ende. Ihr Beginn bleibt, auch wo er auf
    einer anderen Uhr steht als der des geänderten Termins.
  - **Ein verbundenes Ende geht mit dem Beginn** (Prüfrunde 1). Geht nur
    der Beginn auf eine andere Zone, geht das Ende einer Kopie mit, wo es
    auf der Uhr ihres Beginns stand, wie der Editor ein verbundenes Ende
    mitnimmt (E9); ein Ende mit eigener Zone bleibt, und ein Beginn, der
    schon auf der neuen Uhr steht, nimmt nichts mit (Prüfrunde 2), wie die
    Wahl im Editor, die dort nichts ändert. Sonst stünde eine
    Kopie, deren Ende nur dem Beginn folgte (wie bei jeder Kopie vor 3.6
    und bei jeder Kopie am iPhone), danach auf zwei Uhren, die niemand
    gewählt hat, und am iPhone würde sie abgelehnt (T4). Umgekehrt nimmt
    ein Ende den Beginn nie mit: Der Beginn des geänderten Termins ist
    geblieben. Der Preis: Der Kern sieht nur die Zonen davor und danach,
    nicht die Wahlen. Hat jemand am geänderten Termin erst den Beginn
    gewählt (das Ende ging mit) und das Ende dann zurückgestellt, steht
    eine Kopie, die ihm glich, danach auf einer Uhr, nicht auf zweien.
  - **Ein Ende, das bleibt, wird geschrieben, wie es gelesen wurde** (3a,
    Prüfrunde 3), auch ein Name, den tzdata nicht kennt; nur ein Ende, das
    wechselt, bekommt die Schreibweise der Serie. Der Beginn einer Kopie,
    die ihre Uhr behält, geht wie seit Stufe 13 durch die Schreibweise der
    Serie (ein UTC-Alias oder ein unbekannter Name wird keine Zone). Steht
    daneben ein solches Ende, tragen die beiden danach verschiedene Namen,
    lesen sich aber als eine Uhr (Prüfrunde 4).
  - **Eine Kopie wird gefragt, wie ihr eigener Editor eine Wahl nähme.** So
    gilt beim Mitziehen dieselbe Regel wie im Editor (E4, T4, H3), mit
    denselben Gründen.
  - **Eine abgelehnte Kopie bekommt keinen Rand.** Kann ihr Kalender das
    Ende nicht nehmen, bekommt sie auch den Beginn nicht. Sie wird genannt
    und bekommt die übrigen Felder (146a). Halb mitgezogen stünde sie auf
    zwei Uhren, die niemand gewählt hat.
  - **Ein Kalender ohne Zonen sagt nichts (K7),** wie beim Kopieren, für
    die Zonen eines Einzeltermins und für das Ende einer Serie: Sie
    verschieben keinen Zeitpunkt. `zone_carry` schreibt ein Ende, das
    wechseln würde, dort ohne Zone; eines, das schon keine Uhr nennt
    (`Etc/UTC`), bleibt wie gelesen, damit nichts Gleiches neu geschrieben
    wird (Prüfrunden 3 bis 5: `zone_carry` lehnte eine solche Kopie wegen
    ihres Endes ab, dann ließ es das Ende auf seiner alten Zone).
    `zones_onto_copy` lässt eine Kopie in einem solchen Kalender, wie sie
    ist, mit beiden Rändern. Geht der Beginn einer Serie auf eine Zone, lehnt
    `zone_carry` eine solche Kopie weiter ab (seit Stufe 13): Ihre
    Vorkommen rückten auf eine Uhr, die der Kalender nicht hält.
  - **Wechselt der Beginn einer Serie, nimmt `zone_carry` beide Ränder
    einer Kopie, die Serie ist;** `zones_onto_copy` nimmt das Ende einer
    Serie nur, wo es sich allein geändert hat, und nennt eine Kopie, die
    Einzeltermin ist (K4). So urteilt über jeden Rand einer Serie genau
    eine Stelle. Die beiden vergleichen „schon auf dieser Uhr“ verschieden:
    `zone_carry` wie zwischen Serien (dieselben Regeln ab heute, 120a: Wien
    bleibt Wien neben Berlin), `zones_onto_copy` wie der Editor bei der Wahl
    einer Stadt (kanonisch, 3a; die Regeln kennt der Kern nur mit dem
    Merkmal `zones`). Ein Zeitpunkt ändert sich dadurch nie, nur der Name
    der Zone eines Endes, das sich allein geändert hat.

**3.7 geplant, die Zone des Rests ist wählbar (K8):** Grundlage ist eine
Kartierung mit Kritiker (wf_8ff4c894-753, nur lesend, auf 68dba5b2). Die
Editoren beider Geräte zeigen Knöpfe, Fragen und Ablehnungen, sobald der
Kern einem Rand Knöpfe gibt; 21a steckt nur im Kern (`ReadOnlyReason::Following`)
und in drei Texten. Die Arbeit liegt im Speichern: Das Teilen rechnet Regel,
Grenze und Löschungen des Rests auf der Uhr der Serie und schreibt die Zonen
des Kerns nur darüber (`tailZone` nimmt eine neue Zone nur beim Wechsel
ganztägig/Uhrzeit), und „ab dem ersten Termin“ (`wholeFromCut`) übergeht die
Antworten, die Verschiebung nach 95a und das Mitziehen.

Ohne Rückfrage festgelegt (Toni kann es ändern), überall nach K8s „wie die
ganze Serie“: Der Rest verhält sich, als wäre er eine eigene Serie, die am
geöffneten Termin beginnt.

- **Die Frage gilt dem Rest:** Der Kern wird mit dem Beginn des Rests, der
  Regel der Serie ab dort (mit ihrem vollen COUNT, wie das Feld sie zeigt,
  121) und den Löschungen der geladenen Serie gefragt, auf beiden Geräten
  gleich. Die Wochentagsfrage nennt den ersten Termin des Rests mit der
  schlichten Nachricht, nicht „den Beginn der Serie“ mit Jahr; die Ansage
  einer Wahl bleibt „Die Serie beginnt jetzt am …“: Sie nennt den Beginn der
  neuen Serie. Keine neuen Texte.
- **Eine Antwort gilt ihrem Umfang (H11 in beide Richtungen):** Ein Wechsel
  zwischen „Ganze Serie“ und „Diesen und alle folgenden“, oder vom Rest zu
  „Nur diesen Termin“, nimmt Antwort, Regel, Ausnahmen und Zeiten zurück;
  die gewählte Zone bleibt gemerkt, und das Speichern fragt neu. Die
  beiden Antworten haben verschiedene Anker (Beginn der Serie, Beginn des
  Rests). H11s Grund („So fragt der Rest einer Serie nie nach einer Uhr,
  die er nicht halten kann“) gilt nicht mehr; die Sätze dazu sagen „Die
  Antworten zur Zeitzone gelten hier nicht; …“ statt „für die ganze Serie“.
- **Ein verschobener Beginn wartet (138a):** Wählst du am Rest eine Zone,
  nachdem du sein Datum oder seine Uhrzeit geändert oder „ganztägig“
  ausgeschaltet hast, wartet die Wahl wie bei der ganzen Serie: „Speichere
  zuerst den geänderten Beginn“. Das Speichern teilt die Serie; die Zone
  wählst du danach an der neuen Serie.
- **Der Rest wird auf der alten Uhr geplant und dann umgestellt wie eine
  ganze Serie (95a):** Der Rest, wie er gespeichert ist (`seriesFromCut`,
  auch für ein echtes Teilen), geht durch `seriesAsAnswered`; nur seine
  eigenen Löschungen und geänderten Vorkommen, so wie der Plan des Teilens
  sie ihm gibt, rücken mit (`movedSlots`), die davor gehören dem Kopf, das
  COUNT verkürzt der Plan des Teilens genau einmal, und der Kopf behält
  seine Regel bis zum Schnitt. Ein echtes Teilen lässt die geänderten
  Vorkommen nach dem Schnitt weiter fallen (wie bisher); „ab dem ersten
  Termin“ behält sie, außer einem, den die Antwort vor den Beginn des Rests
  rückt (Prüfrunde 2), und sie behalten ihre Zeiten (95a,
  `occurrence_shift_minutes`).
- **Kein Mitziehen nach einem Zonenwechsel im Rest bis 3.9d-2 (137a),** auch
  beim echten Teilen; bisher bot es das Mitziehen ohne Zone an. Seit 3.9d-2
  zieht die Zone mit (K5, K8, K13). Ein Rest,
  der nur ohne Zone ist, weil sein Kalender keine hält, ist keine Wahl und
  zieht weiter wie bisher.
- **H3 am geteilten Rest misst gegen den Kopf:** strenger als nötig, denn
  der Rest ist eine neue Zeile; betroffen wären nur Gerätekalender, die
  einem Termin keine Zone nehmen können und keine Wiederholung anbieten.
- **Ein vom Anbieter geänderter Termin kommt im Editor nie als Rest an:**
  „Diesen und alle folgenden“ öffnet dann auf beiden Geräten die Serie an
  seinem Platz (126), und eine Erinnerung öffnet ihn als „Nur diesen
  Termin“. Der Rest ist darum immer ein Vorkommen der Serie, an der Zeit
  der Serie; die Zeile des Anbieters an diesem Platz liest das Speichern
  wie jede andere Zeile (`answeredTail`). Damit ist der offene Punkt „21a für
  solche Termine braucht die Regel der Serie im Formular“ gegenstandslos.
- **Die 21a-Texte gehen** (`following`, `unusableSaveFollowing`,
  `announce.likeSeries`, `ReadOnlyReason::Following`); eine Zone, die das
  Gerät nicht verwenden kann, sagt am Rest den allgemeinen Satz (26a). Der
  Ausweg bei „Nur diesen Termin“ ohne `occurrence_zone` (H13) nennt beide
  Umfänge, wie die Zeile der Wiederholung.

Die Teilschritte, gestapelt, jeder lässt main lauffähig:

- **3.7a — Der Rest als eigene Serie auf der neuen Uhr, in `shared`**
  (ohne Aufrufer, wie 3.3): `answeredTail` liest den Rest, wie er
  gespeichert ist, rückt ihn wie eine ganze Serie (95a) und gibt den Plan,
  nach dem `tailSeriesFor` ihn schreibt; `seriesFromCut` nimmt auch den Plan
  eines Teilens. Die Editoren rufen es erst in 3.7b, wo eine Antwort am
  Rest entstehen kann; erst dort lässt es sich durch die Editoren prüfen.
- **3.7b — Der Kern gibt dem Rest Knöpfe, auf beiden Geräten zugleich:**
  `Following` wird zur Wahl, sein Ausgangsstand zählt als gespeicherte
  Regel und Serie (Frage, Warten, `typed_end`), ein Verlassen nimmt die
  Antwort zurück. Die Editoren fragen den Kern am Rest mit der Regel und
  den Löschungen der geladenen Serie, schreiben beim Teilen und „ab dem ersten Termin“ den Rest aus
  `answeredTail` (dort mit der Verschiebung nach 95a), und das Mitziehen
  schweigt nach einem gewählten Zonenwechsel auch beim Teilen. Dazu
  Fixtures, die Tests beider Editoren mit Wahl und Antwort, die 21a-Texte,
  Hilfe und die Stellen in DESIGN, die 21a als geltend beschreiben.

*(Seit 2026-12-29 rechnet das der Kern: Was unten `shared/seriesSplit.ts` und
`shared/groupCarry.ts` heißt, steht jetzt in `cal_core::series_split`,
`series_tail`, `occurrence_pairs` und `group_carry`; geschrieben und gefragt
wird in `host_core::event_carry`. Die Entscheidungen gelten weiter.)*

**3.7a gebaut, der Rest als eigene Serie auf der neuen Uhr:**
`answeredTail` in `shared/seriesSplit.ts` nimmt die Serie, den Plan des
Teilens, den Schnitt, die Zeilen der Serie, die Antwort und die Uhr der
Regel. Es liest den Rest mit `seriesFromCut` (jetzt auch nach einem echten
Teilen), rückt ihn mit `seriesAsAnswered` und plant ihn als ganze Serie ab
seinem eigenen Beginn. Seine Löschungen und Zeilen nimmt es nur so, wie der
Plan des Teilens sie zählt: nach einem echten Teilen die nach dem Schnitt
(den Termin am Schnitt schreibt das Teilen neu), sonst die ab dem Schnitt;
bei einer Serie ganzer Tage um einen halben Tag versetzt (Entscheidung 95).
Es rückt sie selbst mit `movedSlots`: Eine geänderte Zeile davor gehört
dem Kopf, und eine Löschung dort könnte auf den ersten gerückten Termin des
Rests fallen und ihn löschen (Prüfrunde 1). Ein Termin, den die Antwort
vor den Beginn des Rests rückt, gehört nicht mehr zu ihm, und seine Zeile
geht nicht mit (Prüfrunde 2): Werktags um 18 Uhr in New York, nach der
Regel nach Berlin, sind werktags Mitternacht; der Beginn bleibt (Mittwoch
0 Uhr in Berlin), und der geöffnete Dienstag rückt auf Dienstag 0 Uhr,
davor. Ohne Antwort rückt nichts; der Rest behält seine Zeitpunkte auf der
neuen Uhr, seine Löschungen und Zeilen auch.
Das COUNT der Antwort (vom ersten Termin der Serie an gezählt, wie das
Feld es zeigt) kürzt es genau einmal um die Termine vor dem Schnitt; der
Plan behält diese Zahl, so kürzt `tailSeriesFor` eine Regel, die der Editor
als die des Nutzers weitergibt, um dieselbe und nie doppelt. Nach einem
echten Teilen ist der Rest eine neue Serie und hält keine Ausnahme für eine
Zeile (`asNewSeries`). Ohne Uhr der Regel gibt es nichts zurück, und der
Rest wird wie bisher geschrieben; lässt sich der gerückte Rest nicht planen
(eine Regel, die die Erweiterung nicht lesen kann), wirft es, bevor etwas
geschrieben ist. Rückt eine Antwort den Rest vor den Schnitt, wie Berlin
nach der Regel einen Montag um 23:30 UTC um fast einen Tag zurück, steht er
dort wie ein früher eingetippter Beginn: Der Kopf endet am Schnitt, wie er
war, auch wenn sein letzter Termin dann zur selben Zeit steht wie der erste
des Rests (bei Montag und Dienstag: der Montag um 23:30 UTC ist in Berlin
schon Dienstag 0:30).

**3.7b gebaut, die Zone des Rests ist wählbar (K8):** Im Kern
(`event_zone_form`) ist „Diesen und alle folgenden“ ein Wähler wie die ganze
Serie: Er liest die Regel und die Zonen der Serie (`stored_rule`,
`stored_series`), ein Wechsel weg von ihm nimmt die Antwort zurück wie einer
weg von der ganzen Serie (`drops_answer`, H11), und `ReadOnlyReason::Following`
ist weg; `eventZoneForm.json` hält sechs neue Zeilen. Beide Editoren öffnen
den Rest auf den Zonen der Serie, nicht des Vorkommens (E9, T9; ein eigenes
Ende der Serie bleibt bei einer Wahl am Beginn stehen), und fragen die
Wochentag-Frage am ersten Termin des Rests, an der Zeit, die die Felder
zeigen. Beim Speichern nimmt `answeredTail` (3.7a) die Antwort: Bei einem
echten Teilen beginnt der Rest als eigene Serie auf der gewählten Uhr, mit
den Tagen der Antwort, seinen Löschungen und Zeilen, geschrieben wie eine
ganze Serie ab ihrem eigenen Beginn (`tailSeriesForEdit` mit `whole`); der
Kopf behält Zone und Tage und endet vor dem Schnitt. Ist der Schnitt der
erste Termin der Serie, wird die ganze Serie an Ort und Stelle so
geschrieben, wie die Antwort sie rückt, und das Speichern gibt mit, um wie
viel die Antwort ihre Termine rückt (95a, `occurrence_shift_minutes`). Wo
am Rest eine Zone am Beginn gewählt ist, bot das Speichern bis 3.9d-2 kein
Mitziehen an; seit 3.9d-2 zieht sie mit (K5, K8, K13). Eine Wahl allein am Ende lässt die Uhr der
Regel stehen und das Mitziehen wie bisher. Die Texte zu 21a gehen (`following`, `unusableSaveFollowing`, `likeSeries`); der Ausweg
bei „Nur diesen Termin“ nennt beide Umfänge, und die zurückgenommenen
Antworten heißen „Die Antworten zur Zeitzone gelten hier nicht; …“, weil sie
jetzt auch vom Rest kommen. Hilfe (Tutorial Termine, de und en) und
DESIGN-series-time-zone.md sagen, dass sich die Zone des Rests wählen lässt.
Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Ein vom Anbieter geänderter Termin als Rest:** Den gibt es in der App
    nicht; beide Geräte öffnen dann die Serie an seinem Platz (126). Die
    Prüfrunden 2 bis 4 von 3.7b suchten Fehler an einer solchen Zeile, die
    nur die Tests so öffneten. Die Sonderwege dafür (die Frage an seinem
    Platz, die Regel ab der Zeit des Termins) sind wieder heraus, damit kein
    Code für einen Weg bleibt, den niemand geht.
  - **Die Ausnahmen, mit denen die Frage rechnet,** kommen auch beim Rest aus
    der ganzen Serie (`ruleFacts`); geschrieben werden die, die
    `answeredTail` zählt.
  - **Die Tests des Desktops warten das Laden der Serie ab,** bevor sie
    tippen: Ein Feld, das im selben Durchlauf getippt wird, in dem die Serie
    ankommt, setzt der Ausgangsstand des Formulars zurück. Das galt schon für
    die ganze Serie aus einem Vorkommen; im Gebrauch kommt die Serie vor dem
    ersten Tastendruck.
  - **Das Handy hat keinen eigenen Test des Bildschirms:** Seine Tests prüfen
    die geteilten Bausteine, wie der Bildschirm sie ruft.
  - **Der Vergleichsstand nach H11 bleibt, ist aber nicht mehr zu sehen:**
    Ein Wechsel, der die Antworten zurücknimmt, setzt auch zurück, wogegen
    die Änderungen gemessen werden (26a, `zoneReference`). Sichtbar war das
    nur am Rest, der auf einer Zone stand, die das Gerät nicht nutzen kann.
    Seit K8 behält jeder Umfang, der eine Antwort zurücknimmt, die gewählte
    Zone, und die ist nutzbar; ohne Knöpfe („Nur diesen Termin“ ohne
    `occurrence_zone`) lehnt 26a nichts ab. Die beiden Tests dazu prüfen
    jetzt, dass der Rest auf der gewählten Zone speichert. Das Zurücksetzen
    bleibt, damit eine spätere Antwort vom Stand vor der ersten aus misst.

**3.8 gebaut, Mitziehen im Kern zu einem Vorkommen und ab einem Vorkommen
(K5, K8 bis K13):** in drei Schritten, ohne Aufrufer: 3.8a das Urteil über ein
Vorkommen einer Kopie, 3.8b das Mitziehen zu einem Vorkommen, 3.8c das
Mitziehen ab einem Vorkommen. Die Dialoge folgen mit 3.9 (ein Vorkommen
seit 3.9b und 3.9c, der Rest seit 3.9d-1, eine am Rest gewählte Zone seit
3.9d-2).

- **3.8a, das Urteil über ein Vorkommen einer Kopie.** `zones_onto_copy`
  (Frage `ontoCopy`) nimmt zwei neue Angaben, beide mit Vorgabe, also ohne
  neue Tür. `occurrence` sagt für eine Serie als Kopie bei „Nur diesen
  Termin“, ob ihr Vorkommen in der Serie bleibt (`in_place`, K9); `device`
  ist das Gerät für K12. Das Vorkommen wird als der Einzeltermin gefragt,
  der es ist, auch wo seine Zeile die Regel seiner Serie trägt
  (Prüfrunde 1). Die Reihenfolge: die Fakten der Zeile (ganztägig, H4), ein
  Kalender ohne Zonen (K7, still), Ränder schon auf den neuen Zonen
  (still), herausgelöst (`carved_out`, K9: der
  Termin an seiner Stelle steht auf den Zonen der Serie, E6), in der Serie
  ohne eigene Zone (`occurrence_zone`, E11), dann der Kalender wie beim
  Speichern im Editor (E4, T4, H3). Neu ist die Antwort `onDefault` (K12):
  Ein Einzeltermin, der mit dem geänderten Termin Uhrzeiten bekommt und
  dessen Kalender dessen Zonen nicht nehmen kann, bekommt die Zone eines
  neuen Termins in seinem Kalender (`device_default_zone`) und wird mit dem
  Grund genannt; eine Serie bleibt bei `refused`. `ZoneCarryRefusal` hat
  zwei neue Gründe mit Sätzen, und ein Test hält fest, dass jeder Grund
  außer dem der Regel einen Satz hat: Der Schlüssel wird aus dem Grund
  gebaut, und ein fehlender würde als Schlüssel vorgelesen.
  `eventZoneForm.json` hat zwölf neue Zeilen.
- **3.8b, ein Plan je Kopie für „Nur diesen Termin“.** `pairedOccurrence`
  in `shared/seriesSplit.ts`, neben `firstOccurrenceFrom`, findet das
  Vorkommen der Kopie, das für den geänderten Termin steht: das nächste
  weniger als 12 Stunden neben seinem Platz, bei Gleichstand das frühere;
  wo einer der beiden ganztägig ist, das früheste am selben Tag (`pairs`;
  ob der Platz einen Tag nennt, sagt die Serie des Termins). Ein
  Vorkommen zählt an seinem Platz, nicht dort, wohin es verschoben wurde,
  und ist an diesem Platz gelöscht (141), steht kein Nachbar dafür ein;
  dazu kommt die Zeile, die der Anbieter für ein schon geändertes hält.
  `occurrenceCarryFor` in `shared/groupCarry.ts` sagt je Kopie, was
  geschrieben wird: an Ort und Stelle über `occurrenceWrite`, herausgelöst,
  als Einzeltermin (K10) oder nichts (K11). Dazu gibt es die Zeile, die
  Zonen und das Urteil des Kerns aus 3.8a, als eine Antwort für das Angebot
  und das Mitziehen.
- **3.8c, ein Plan je Kopie für „Diesen und alle folgenden“.**
  `futureCarryFor` in `shared/groupCarry.ts` sagt je Kopie, was geschrieben
  wird: Sie wird wie bisher an ihrem eigenen ersten Termin ab dem Schnitt
  geschnitten (`firstOccurrenceFrom`) und als Einzeltermin, als ganze Serie
  oder geteilt geschrieben; nichts nur, wo sie ab dem Schnitt keinen Termin
  hat, ihre Regel nicht mit dem neuen Datum gehen kann (193) oder ein
  Zeitpunkt nicht zu lesen ist. Hat der Rest die Zone gewechselt
  (K8), wird der Rest jeder Kopie wie eine ganze Serie gefragt
  (`zone_carry`, K5): der Rest des geänderten Termins und der der Kopie,
  jeder ab seinem eigenen Schnitt (`tailZoneMove` in
  `shared/seriesSplit.ts`). Der Kern brauchte dafür nichts Neues;
  `groupZoneCarry.json` hat vier Zeilen mit Resten (die wahre Kopie, eine
  eine Stunde später, eine vierzehntägliche, ab dem ersten Termin die ganze
  Serie). Geschrieben wird der Rest auf der Uhr des Urteils über
  `answeredTail`, dessen Regel dann schon ab dem Schnitt zählt
  (`answerFromCut`): COUNT wird nur einmal gekürzt. Ein Einzeltermin
  bekommt deine Verschiebung und die Texte, nicht die Zone (K13). Ohne
  Zonenwechsel bekommt der Rest einer Kopie die Zonen, die der Kern einer
  Serie als Kopie gibt (`zonesOntoCopy`): ein allein geändertes Ende (E7),
  beide Zonen beim Wechsel auf Uhrzeiten (T10); eine ganztägige Serie, deren
  Kalender sie nicht nehmen kann, bleibt ganztägig und bekommt nur die Texte
  (K12). Eine Kopie, die mit dem Termin ganztägig wird oder Uhrzeiten
  bekommt, bekommt dessen neue Uhrzeit auf seiner Uhr und seine Länge
  (`kindChangedOnto` in `futureCarryRow`), und im Kern ein Einzeltermin, der mit einer Serie
  Uhrzeiten bekommt, die Zone eines neuen Termins (`zones_onto_copy`).

Ohne Rückfrage festgelegt (Toni kann es ändern):
  - **Ob ein Vorkommen in der Serie bleibt, sagt `occurrenceWrite`** in
    `shared`, wie für jeden anderen Weg, der ein Vorkommen schreibt (79b).
    Der Kern bekommt nur das Ergebnis, weder `stores_occurrence_exceptions`
    noch die Ids geänderter Termine.
  - **Herausgelöst kommt vor E11.** Ein schon geänderter Termin bei
    Exchange wird mit seiner eigenen Id an Ort und Stelle geschrieben und
    bekommt die Zone nicht (E11); ein noch nicht geänderter wird
    herausgelöst (K9).
  - **Ein Vorkommen in der Serie ohne eigene Zone, das nur Uhrzeiten
    bekommt,** bekommt keine Zone und wird nicht genannt, wie in seinem
    eigenen Editor (T10 gegen E11): Es steht auf der Zone der Serie.
    Genannt wird es nur, wo sich eine Zone geändert hat.
  - **Ein herausgelöstes ganztägiges Vorkommen, das Uhrzeiten bekommt,** ist
    ein Einzeltermin und bekommt nach K12 die Zone eines neuen Termins:
    Seine Serie hat dort keine Zonen. Der Satz zu `carved_out` sagt darum
    nur, dass der Kalender den Termin als eigenen Termin herauslöst
    (Prüfrunde 1), nicht, auf welcher Zone er danach steht.
  - **Ein Vorkommen, das schon auf den neuen Zonen steht, wird nicht
    genannt** (Prüfrunde 1), wo immer sein Kalender es hinlegt, wie eine
    ganze Kopie auf ihnen (3a): Herausgelöst und in der Serie ohne eigene
    Zone wird nur gefragt, wo ein Rand wechseln würde.
  - **Die Sätze zu K4 und K12 und der Satz ohne „Ihre Zeiten bleiben“**
    kamen mit 3.9a in die Dialoge, wo sie gebraucht werden. 3.8a bringt nur
    die Sätze der beiden neuen Gründe, weil deren Schlüssel aus dem Grund
    gebaut wird.
  - **Weniger als 12 Stunden, nicht höchstens** (Prüfrunde 1 von 3.8b):
    Genau 12 Stunden zählen nicht, wie im Kern. K10 und K11 sagen
    „höchstens“; mit genau 12 Stunden stünde ein Termin zwischen zwei
    gleich weit entfernten Vorkommen einer täglichen Serie.
  - **Ganztägig gegen eine Uhrzeit zählt der Tag** (Prüfrunde 1 von
    3.8b): Eine ganztägige Kopie eines Termins um 15 Uhr ist die dieses
    Tages auf dem Gerät, nicht die des nächsten, dessen Mitternacht näher
    liegt; umgekehrt steht für einen ganztägigen Termin das Vorkommen der
    Kopie an diesem Tag, das früheste. Ob der Platz des geänderten Termins
    einen Tag nennt, sagt seine Serie, nicht sein Stand vor dem Speichern
    (Prüfrunde 2): Ein früher ganztägig gemachtes Vorkommen einer Serie um
    15 Uhr steht weiter an deren Platz um 15 Uhr, und als Tag gelesen nennte
    der den nächsten. Der Stand vor dem Speichern zählt nur dort, wo der
    Termin stand (der Einzeltermin unten).
  - **Ein gelöschtes Vorkommen hat keinen Vertreter** (Prüfrunde 1 von
    3.8b): Gewählt wird aus der Regel, und ist das gewählte gelöscht, bekommt
    die Kopie nichts (K11), auch wo eine Serie mit zwei Terminen am Tag
    einen Nachbarn unter 12 Stunden hat. Sonst bekäme ein anderer Termin
    die Änderung.
  - **Ein Einzeltermin wird auch dort gefunden, wo der geänderte Termin vor
    dem Speichern stand** (Prüfrunde 1 von 3.8b): Ein früheres Mitziehen hat
    ihn mit dem Termin verschoben, der Platz des Termins blieb.
  - **Die 12 Stunden stehen zweimal:** im Kern für das Mitziehen einer
    Zone (`PAIRING`) und in `shared` für ein Vorkommen (`PAIRING_MS`),
    neben `firstOccurrenceFrom`, das schon in `shared` den Schnitt einer
    Kopie findet. Eine neue Tür in den Kern hätte für eine Zahl zehn
    Dateien samt Kotlin und Swift gekostet. Beide Stellen nennen einander.
  - **Eine Kopie zu einer anderen Uhrzeit** behält ihre eigene Zeit, wo die
    Änderung den Termin nicht verschoben hat; hat sie ihn verschoben,
    bekommt die Kopie die Zeitpunkte des geänderten Termins, wie bisher
    (`occurrence_carry_fields`), beide, auch wo nur Beginn oder Ende sich
    änderte (Prüfrunde 1 von 3.8b): Ihr eigener Beginn mit dem neuen Ende
    könnte vor dem Beginn enden.
  - **Eine Kopie der anderen Art kommt auf den neuen Tag** (Prüfrunden 2
    und 3 von 3.8b): Ist sie ganztägig und der geänderte Termin nicht (oder
    umgekehrt), wären seine Zeitpunkte nicht ihre: ein ganztägiger Termin
    um 16 Uhr, eine Besprechung von Mitternacht bis Mitternacht. Sie kommt
    auf den Tag des Geräts, an dem der Termin jetzt steht, und behält ihre
    Art, ihre Uhrzeit und ihre Länge (`onDayNamedBy`). Gezählt wird in
    Kalendertagen, nicht in einer auf Tage gerundeten Verschiebung: Die
    würde eine Besprechung, die am selben Tag auf 21:30 Uhr rückt, auf den
    nächsten Tag runden, und über die Zeitumstellung landete ein
    ganztägiger Termin eine Stunde vor seiner Mitternacht, also am Vortag.
    Wird die Kopie dabei selbst ganztägig oder bekommt Uhrzeiten, gelten
    die Zeitpunkte des Termins.
  - **Ein Vorkommen, das bleibt, wie es ist, wird trotzdem geschrieben**
    (Prüfrunde 3 von 3.8b), wie bisher jede Kopie: Rückt der Termin am
    selben Tag, bleibt eine ganztägige Kopie, wo sie ist, und wird an Ort
    und Stelle oder herausgelöst geschrieben. Herausgelöst bleibt sie so
    bei einem herausgelösten Termin. Das Angebot nennt sie nicht (3.9b).
  - **Wo ein Platz einen Tag nennt, sagt jeder Aufrufer** (Prüfrunde 3
    von 3.8b): `pairedOccurrence` nimmt es ohne Vorgabe, wie
    `occurrenceCarryFor`; die Art der Kopie war die falsche Vorgabe.
  - **Geschrieben werden die Zonen des Urteils,** wo es welche nennt
    (`changed`, `onDefault`), sonst die, auf denen das Vorkommen oder der
    Einzeltermin stand (E6, T9).
  - **Das Angebot (`zoneOffer`) und die Namen der Felder** lernen das
    Urteil über ein Vorkommen erst mit 3.9, wo die Dialoge es zum ersten
    Mal zeigen; ohne Aufrufer wäre ihre Form geraten. Seit 3.9c tun sie es
    (`occurrenceOffer`, `carryZonesNamed`).
  - **Lässt sich die Zeile eines Vorkommens nicht bauen** (ein Zeitpunkt,
    der keiner ist, auch der Platz des geänderten Termins oder der Beginn
    eines Einzeltermins), schreibt das Mitziehen nichts (`unreadable`); seit
    3.9b nennen die Dialoge es wie einen Fehler und bieten die Kopie wieder
    an.
  - **Der Rest einer Kopie ist eine Serie für sich** (3.8c, vor dem Bau mit
    den vier Zeilen gemessen): Der Kern bekommt keinen eigenen Schnitt.
    Gefragt wird mit dem Rest des Termins und dem der Kopie, wie bei einer
    ganzen Serie; so gelten dieselben Regeln für Uhr, Paarung und Ende.
  - **Eine Kopie, die nicht an den Tagen des Rests liegt** (eine
    vierzehntägliche, deren eigener Schnitt eine Woche nach dem des Termins
    liegt), wird mit `off_pattern` genannt, wie eine ganze Kopie so weit
    daneben.
  - **Hat der Rest die Zone gewechselt, bekommt eine Kopie, die sie nicht
    nehmen kann oder schon so steht,** ab ihrem Schnitt nur Titel, Ort und
    Beschreibung; ihre Zeiten und ihre Zone bleiben (146a). Ohne Wechsel
    der Zone bekommt eine Kopie, deren Kalender ein allein geändertes Ende
    nicht nehmen kann, die Zeiten trotzdem, wie in 3.6.
  - **Jede Kopie mit einem Termin ab dem Schnitt wird geschrieben,** auch
    wo nichts sie erreicht (Prüfrunde 1 von 3.8c): Sie wird geschnitten wie
    bisher, so kommt sie mit dem Rest in eine Gruppe. Das Zusammenfassen
    am Ende nimmt nur die Zeilen, die das Mitziehen schreibt; eine Kopie
    ohne Schnitt bliebe beim Kopf des Termins, und ab dem Schnitt stünde
    der Termin doppelt da. Dasselbe gilt für einen Einzeltermin. Seit 3.9d-1
    bieten die Dialoge sie darum immer an (`futureOffer`).
  - **K13 misst von `appliedStart`:** Ein Einzeltermin bekommt nur die
    Verschiebung, die du nach den Antworten zur Zone gemacht hast. Haben die
    Antworten die Uhrzeit behalten und den Termin damit verschoben, bleibt
    der Einzeltermin, wo er ist, mit seiner eigenen Länge (Prüfrunde 1):
    Gemessen wird gegen die Serie, wie die Antworten sie hinterlassen
    haben, Beginn bei `appliedStart` und Länge wie zuvor. Beginn und Ende
    zählen nur, wo du sie danach verschoben hast. Schiebst du den Termin
    nach den Antworten zurück, ist das deine Verschiebung, und der
    Einzeltermin geht sie mit.
  - **Wird der Termin ganztägig oder bekommt Uhrzeiten,** bekommt eine Kopie
    seine neue Uhrzeit und Länge, ganztägig seine Tage ab Mitternacht, so
    viele Kalendertage von seinem neuen Tag entfernt wie ihr Schnitt von
    seinem alten (Prüfrunden 1 und 2 von 3.8c, `kindChangedOnto`): Von
    Mitternacht auf eine Uhrzeit ist keine Verschiebung, die eine Kopie
    nachmachen könnte. Bisher begann eine ganztägige Kopie, die Uhrzeiten
    bekam, um Mitternacht und dauerte einen Tag; auch der heutige Dialog
    schreibt es nun so. Die Tage werden gelesen wie beim Zuordnen
    (`pairs`, Prüfrunde 3 von 3.8c): Haben Kopie und Termin beide
    Uhrzeiten, zählen die ganzen Tage, die der Abstand am nächsten kommt,
    so dass eine Kopie um 0:15 Uhr zur Besprechung um 23:45 Uhr am Abend
    davor gehört und an deren Tag kommt. Ist einer ganztägig, zählen wie in
    3.8b die Kalendertage des Geräts, jeder Zeitpunkt an dem Tag, den er
    nennt: Eine ganztägige Kopie eines Termins um 14 Uhr steht an dessen
    Tag, nicht am Vortag, auf den vierzehn Stunden runden würden. Die
    Uhrzeit ist die auf der Uhr des Termins (Prüfrunde 3): in der Zone, die
    er jetzt hat, sonst auf der des Geräts, wie beim Ziehen auf einen Tag
    (`droppedOnDay`, K1). So bleibt sie auch über eine Zeitumstellung, die
    nur eine der beiden Uhren macht; dasselbe gilt seither für eine Kopie
    der anderen Art in 3.8b (`onDayNamedBy`). Darum steht das in `shared`
    und nicht im Kern: Der kennt die Zone des Geräts hier nicht.
  - **Ein Einzeltermin, der mit einer Serie Uhrzeiten bekommt,** bekommt
    nicht deren Zone (K4), aber die eines neuen Termins (K12, E1) und wird
    als „keine Serie“ genannt (Prüfrunde 1 von 3.8c). Ohne Zone stünde ein
    Termin mit Uhrzeiten auf UTC. Sind seine Zonen nur lesbar oder kennt
    sein Kalender keine (K7), bleibt es wie zuvor.
  - **Ob der Rest sich noch wiederholt, sagt der Aufrufer** (`repeats`,
    Prüfrunde 1 von 3.8c): Wird die Wiederholung beim Schnitt gelöscht, ist
    der Rest ein Einzeltermin, und eine Serie als Kopie bekommt seine Zonen
    nicht, ein Einzeltermin schon (K4).
  - **Eine Regel, die nicht mit dem neuen Datum gehen kann (193),** ist die
    Antwort für diese Kopie (`rule_cannot_move` mit dem Grund), nicht ein
    Fehler, der das ganze Angebot abbricht. Seit 3.9d-1 nennen die Dialoge
    sie einmal und bieten sie nicht wieder an.
  - **Ein Schnitt, der kein Zeitpunkt ist,** heißt `unreadable`, nicht
    „kein Termin mehr“: Das eine ist ein Fehler, das andere K11.
  - **Eine ganze Kopie ab ihrem ersten Termin** wird an Ort und Stelle
    geschrieben und nennt, wie weit ihre Vorkommen rücken (`shiftMinutes`,
    95a), wie beim Mitziehen einer ganzen Serie.
  - **Eine Serie, deren Teilung sich nicht planen lässt,** bekommt nichts
    (`unreadable`). Bisher schrieb der Dialog sie wie einen Einzeltermin,
    und damit hätte sich jedes Vorkommen verschoben.
  - **Ein Einzeltermin beim Rest wird wie bisher gefunden**
    (`firstOccurrenceFrom`, nicht die 12 Stunden von 3.8b): Er ist dabei,
    solange er beim Schnitt nicht vorbei ist.

**3.9a gebaut, „Ganze Serie“ fragt jede Kopie nach den Zonen des Termins:**
Speichert ein Editor einen Einzeltermin oder eine ganze Serie, reisen die
Zonen des Termins mit (`carriedZoneOf`: beide Ränder, wie gespeichert;
keine, wo der Termin ganztägig ist oder sein Kalender keine Zonen
speichert, K7). Hat sich eine seiner Zonen geändert (E12, E7) oder hat
er Uhrzeiten bekommen (T10), und hat nicht eine Serie ihren Beginn mit einer
Antwort auf eine andere Zone gelegt (das bleibt `zone_carry`, Stufe 13),
fragt der Editor vor dem Angebot jede Kopie, wie ihr eigener Editor die
Zonen nähme (`copyZonesVerdict` über `zones_onto_copy`), und gibt die
Urteile dem Dialog mit (`copyZones`). Steht jede Kopie schon darauf und hat
sich sonst nichts geändert, fragt er nichts. Das Angebot (`copyZonesOffer`)
lässt die Kopien weg, die nichts bekämen, nennt eine Kopie der anderen Art
einmal (K4: „ist dort eine Serie“, „ist dort keine Serie“), eine, deren
Kalender die Zonen nicht nimmt, mit dem Grund, und einen Einzeltermin, der
Uhrzeiten auf der Zone eines neuen Termins bekommt, mit dieser Zone (K12).
Das Mitziehen fragt jede Kopie beim Schreiben noch einmal und schreibt die
übrigen Änderungen mit den Zonen, die sie nimmt, oder ohne sie; der Bericht
nennt, was ohne die Zeitzone oder gar nicht geändert wurde. Beide Geräte
nehmen Angebot und Text aus `shared` (`carryOfferFor`, `carryOfferText`);
das Handy fragt wie bisher mit einem Pop-up und hat damit auch bei einer
reinen Zonenänderung eines Einzeltermins eines. Neue Sätze:
`zoneRefusedOthers`, `zoneASeries`, `onDefaultZone`, `onDefaultNone`,
`zoneNone`. Die Hilfe sagt es unter „Zeitzone“ und beim Wechsel einer
Serie zwischen ganztägig und Uhrzeit. Ohne Rückfrage festgelegt (Toni kann
es ändern):
  - **Drei Fragen der Kartierung, abgeleitet aus früheren
    Entscheidungen:** Ein herausgelöstes Vorkommen darf außerhalb einer
    Gruppe allein stehen (79b; für 3.9b). Eine Kopie im Rest wird auch
    geschnitten, wo sie die Zone nicht nimmt, damit sie verbunden bleibt
    (wie 3.8c; für 3.9d). Eine ganztägige Serie als Kopie eines
    Einzeltermins, der Uhrzeiten bekommt, bleibt ganztägig und bekommt nur
    Titel, Ort und Beschreibung, wie 3.8c es im Rest tut (K12 sinngemäß;
    der Kern antwortet `a_series`).
  - **Die Zonen reisen nur bei „Ganze Serie“:** Die anderen Umfänge
    bekommen sie mit ihren Schritten („Nur diesen Termin“ seit 3.9c, der
    Rest seit 3.9d-1).
  - **Eine Serie, die erst in diesem Speichern eine wurde,** hatte keinen
    Beginn, den `zone_carry` mitnehmen könnte; der Kern überlässt ihm eine
    Serie als Kopie trotzdem (`unchanged`). Sie wird darum wie in K4
    genannt (`a_series`) und behält ihre Zone.
  - **Eine reine Zonenänderung, die eine Kopie nicht nimmt,** schreibt
    nichts und nennt die Kopie („wurde nicht geändert: …“), nie zum
    Wiederholen. Nimmt keine Kopie etwas, kann der Dialog nur schließen und
    nennt den Grund in seiner Meldung, wie bei Stufe 13.
  - **„Ihre Zeiten bleiben“ steht nur, wo sie bleiben:** Bekommt eine
    Kopie die übrigen Änderungen, endet ihr Satz nach dem Grund
    (`zoneRefusedOthers`), und eine Kopie, die keine Serie ist, hört nicht,
    dass Beginn und Ende für sie nicht gelten. Nur wo der Termin Uhrzeiten
    bekam, die sie nicht bekommt (K12), steht der Satz da.
  - **Das Gerät wird einmal je Durchgang gebaut** (`deviceZoneFacts`), für
    Einzeltermine, die Uhrzeiten bekommen (K12).
  - **`tailSeriesFor` bekommt immer die Fakten des Kalenders der Kopie,**
    und die Zone, die sie nimmt: Eine Serie, die Uhrzeiten bekommt, liest
    Regel und gelöschte Termine auf dieser Uhr (E1, T10).
  - **Ein Einzeltermin ohne eigene Zone heißt in der Frage „Zeitzone:
    keine eigene“** (E10), nicht UTC; ohne „(Uhr dieses Geräts)“, weil die
    Frage ihre Felder schon in Klammern nennt (Prüfrunde 1). Eine Serie
    ohne Zone heißt weiter UTC. Zwischen keiner Zone und UTC wechselt ein
    Einzeltermin im Editor nicht: Die Zeile für UTC heißt bei ihm „Keine
    eigene Zeitzone“.
  - **Ein Ende ohne eigene Zone ist eine Uhr für sich** (Prüfrunde 1):
    `carriedZoneOf` liest die Zonen, wie sie gespeichert sind, wie
    `zonesMovedTo` bei Stufe 13. Ein Ende auf der Zone des Beginns wird mit
    ihr gespeichert (die Leser geben einem leeren Ende eines Anbieters die
    des Beginns, `read_edge_zones`); ein Ende ohne Zone neben einem Beginn
    mit einer steht auf der Uhr des Geräts (Einzeltermin) oder auf UTC
    (Serie). Bis Prüfrunde 1 las es die des Beginns: Ein so gewähltes Ende
    zog dann nicht mit, und wo nur der Beginn wechselte, bekam das Ende
    einer Kopie die neue Zone.
  - **Die Zone, die das Speichern einem Einzeltermin gibt, der eine Serie
    wird, ist keine Änderung** (Prüfrunde 1, `zonesAroundSave`): Ein Rand
    ohne Zone stand auf der Uhr des Geräts (E10), und das Speichern gibt
    ihm die Zone des Geräts (H2, 117a). Gemessen wird er darum, wie er
    stand. Ohne Zone heißt wie im Kern (`named_clock`): kein Name, ein Name
    für UTC oder einer, den tzdata nicht kennt (Prüfrunde 2). Bis
    Prüfrunde 1 öffnete das Einschalten der Wiederholung allein
    eine Frage, die eine Zonenänderung nannte, die niemand gemacht hatte.
    Eine dabei gewählte andere Uhr zieht mit (und wird für die Kopien
    genannt, K4), auch UTC (Prüfrunde 3): Gemessen wird sie dann von der
    Zone des Geräts aus, mit deren Namen, denn im Kern ist UTC wie „ohne
    Zone“. Das Handy misst mit der Zone des Geräts, die sein Formular
    beim Öffnen las und das Speichern gab, nicht mit einer neu gelesenen.
    Kann der Kalender die Zone des Geräts nicht speichern (22a) oder liest
    Aperio die Zonen des Termins nur (H4), gibt das Speichern keine; die
    neue Serie steht dann von selbst auf UTC, und auch das ist keine
    Änderung (Prüfrunde 4, `deviceDefaultZone`).
  - **Ein Einzeltermin, der Uhrzeiten auf der Zone eines neuen Termins
    bekommt, die die Uhr des geänderten Termins ist, wird nicht genannt**
    (Prüfrunde 1): Er hat die Zonen dann doch, etwa eine einzelne Kopie
    einer ganztägigen Serie, die Uhrzeiten auf der Zone des Geräts bekommt.
    Ohne Zone steht er auf der Uhr jedes Geräts und wird genannt.
  - **Der Bericht nennt eine Kopie der anderen Art, die das Angebot nicht
    nannte** (Prüfrunde 1): Ihr Lesen schlug vor dem Angebot fehl, oder sie
    war da noch anders. Sonst endete das Mitziehen ohne ein Wort zu ihr.
  - **Ein Einzeltermin auf der Zone eines neuen Termins wird auch nach
    einem zweiten Versuch genannt** (Prüfrunde 2): Kam beim ersten das
    Schreiben an, aber die Antwort nicht, steht er beim zweiten schon auf
    dieser Zone, und sein Urteil heißt `unchanged`. Der Bericht nimmt dann
    das Urteil des Angebots, aber nur, wo die Kopie, wie sie für dieses
    Schreiben gelesen wurde, auf dessen Zonen steht (Prüfrunde 3). Bekam
    sie ihre Uhrzeiten inzwischen anderswo auf einer anderen Zone, behält
    sie die, und der Bericht sagt nichts von ihr.
  - **Ein Wettlauf bleibt wie bei Stufe 13:** Steht eine Kopie beim
    Schreiben schon auf den Zonen, zählt sie nur bei einem zweiten Versuch
    als geschrieben. Schrieb ein Durchgang so gar nichts, sagt er
    „0 Kopien aktualisiert.“

**3.9b gebaut, „Nur diesen Termin“ schreibt in das Vorkommen jeder
Kopie:** Vor dem Angebot fragen beide Editoren jede Kopie, was das
Mitziehen mit ihr täte (`occurrenceCopiesBeforeOffer` über
`occurrenceCarryFor`, mit den Zeilen ihrer Serie), und geben die Antworten
dem Dialog mit (`occurrences`), zusammen damit, ob die Serie des
geänderten Vorkommens ganztägig ist (`seriesAllDayOf`: ein Vorkommen, das
der Anbieter geändert hält, sagt sein eigenes, darum wird seine Serie
gelesen). Das Angebot (`occurrenceOffer`) nennt eine Kopie, deren Serie
dort keinen Termin hat, einmal (K11: „hat keinen Termin, der diesem
entspricht; sie bleibt, wie sie ist“) und schreibt sie nicht; hat keine
Kopie einen, kann es nur schließen. Das Mitziehen fragt jede Kopie beim
Schreiben noch einmal: Ihr Vorkommen wird in seiner Serie geschrieben, wo
ihr Kalender geänderte Vorkommen hält, sonst an ihrem eigenen Platz
herausgelöst (das Auslassen dort, nicht am Platz des Termins), und ein
Einzeltermin in der Nähe als dieser Einzeltermin (K10). Eine Kopie, die
erst beim Schreiben keinen Termin dort hat, nennt der Bericht, ohne
„Erneut versuchen“. Die Zonen bleiben die, auf denen das Vorkommen stand;
die Zone bei „Nur diesen Termin“ kam mit 3.9c. Neue Sätze:
`noOccurrence`, `noOccurrenceCount`, `unreadable`. Die Hilfe sagt es unter
„Auch bei Serien, und in jedem Umfang“. Ohne Rückfrage festgelegt (Toni
kann es ändern):
  - **Was eine Kopie bekommt, wird vor dem Angebot gefragt,** wie die
    Zonen bei „Ganze Serie“: Das kostet je Kopie ein Lesen ihrer Serie vor
    der Frage, nennt dafür eine Kopie ohne Termin dort schon in der Frage.
    Eine Kopie, deren Lesen scheitert, bleibt im Angebot; das Mitziehen
    liest sie noch einmal.
  - **Eine Kopie ohne Termin dort wird nicht als „nicht geändert“
    gezählt** und nie wieder angeboten (K11); eine, deren Vorkommen keinen
    Zeitpunkt nennt, schon (wie ein Fehler).
  - **Ein Vorkommen in seiner Serie oder ein Einzeltermin (K10) kommt in
    keine neue Gruppe:** Die Id eines Vorkommens nennt seine Serie, und der
    Einzeltermin gehört schon zu dieser Gruppe. Gibt Exchange ein so
    geschriebenes Vorkommen als eigenen Einzeltermin zurück, kommt der zu
    den neuen Zeilen (79b).
  - **Ein herausgelöster Termin, dessen Kopien alle in ihrer Serie bleiben,
    steht allein** (79b, die erste der drei abgeleiteten Fragen bei 3.9a).
  - **Ohne Angaben des Editors** (ein Aufruf ohne `occurrences`) nimmt der
    Dialog die Art des geänderten Vorkommens vor dem Speichern als die
    seiner Serie und bietet jede Kopie an.
  - **Das Handy prüft, ob der Mitzieh-Bildschirm erreichbar ist, bevor es
    eine Kopie liest.** Dass es eine Kopie, deren Einladung jemand anders
    verwaltet, nicht überspringt wie der Computer, bleibt offen (TODO.md).

Prüfrunden 1 bis 3 von 3.9b: Ein erneuter Versuch, nachdem die Antwort
auf das Schreiben eines Einzeltermins verloren ging, nannte ihn als einen
ohne Termin dort, obwohl er geändert war. Jetzt zählt eine Kopie, die beim
erneuten Versuch keinen Termin dort hat, als geschrieben, wenn ihr
Schreiben beim vorigen Durchgang hinausging und nur die Antwort fehlte;
jede andere nennt der Bericht wie beim ersten Durchgang (K11). Ein
Einzeltermin nahe der neuen Stelle des geänderten Vorkommens gilt dagegen
nicht als dieser Termin: Er steht für ein anderes Vorkommen (Runde 1 hatte
ihn mitgezählt und hätte ihn überschrieben). Das Handy zeigt den Grund für
eine Kopie, deren Vorkommen keinen Zeitpunkt nennt, auf dem Bildschirm,
nicht nur dem Screenreader, und seine Frage, wenn keine Kopie die Änderung
bekommen kann, sagt wie der Computer, dass sie nur dieses eine Vorkommen
betrifft. Nach Runde 3 Schluss (Abbruchregel: Runden 2 und 3 brachten nur
Folgen der vorigen).

**3.9c gebaut, die Zone bei „Nur diesen Termin“ (K5, E11, K12):** Beide
Editoren geben bei „Nur diesen Termin“ die Zonen des Vorkommens vor und
nach dem Speichern mit (`carriedZoneOf`; herausgelöst die, mit denen der
neue Termin geschrieben wurde). Vor dem Angebot hält
`occurrenceCopiesBeforeOffer` neben der Art jeder Kopie das Urteil des
Kerns über die Zonen ihres Vorkommens fest (`verdicts`). Das Angebot
(`occurrenceOffer`) schreibt eine Kopie, deren Vorkommen etwas bekommt
(`occurrenceWrites`: ein anderes Feld als die Zonen, oder Zonen). Eine,
deren Kalender die Zone nicht nimmt, nennt es mit dem Grund
(`zoneRefusedOthers`; herausgelöst `carved_out`, in der Serie auf deren
Zone `occurrence_zone`, E11; ein Einzeltermin mit dem Grund seines
Kalenders). Eine Kopie, die mit dem Termin Uhrzeiten bekommt, seine Zonen
aber nicht nehmen kann (herausgelöst, oder ein Einzeltermin), nennt es mit
der Zone eines neuen Termins, auf der sie dann steht (K12). Steht das
Vorkommen jeder Kopie schon auf den Zonen (auch in einem Kalender ohne
Zonen, K7), hat sich sonst nichts geändert, wurde keine übersprungen und
hat jede dort einen Termin, fragt der Editor nichts. Die Frage nennt die
Zonen mit ihrer Stadt (`carryZonesNamed`). Das Mitziehen schreibt die
Zonen des Urteils und sagt im Bericht, wo eine Kopie ohne sie geändert
wurde (`changedWithoutZone`) oder nicht geändert (`notChangedReason`).
Keine neuen Sätze. Die Hilfe sagt es unter „Auch bei Serien, und in jedem
Umfang“ und bei „Nur diesen Termin“ unter den Zonen. Ohne Rückfrage
festgelegt (Toni kann es ändern):
  - **Eine Kopie, deren Vorkommen die Zone nicht nehmen kann, bekommt die
    übrigen Änderungen,** wie bei „Ganze Serie“ (146a, K4). Ihr Satz endet
    nach dem Grund, ohne „Ihre Zeiten bleiben“: Ihr Vorkommen bekommt die
    Zeiten des geänderten.
  - **Hat sich nur die Zone geändert, schreibt eine solche Kopie nichts**
    und wird im Bericht als „nicht geändert“ mit dem Grund genannt, nie zum
    Wiederholen. Herausgelöst wird sie dafür nicht: Ein herausgelöster
    Termin, der aussieht wie das Vorkommen, wäre nur eine Zeile mehr.
  - **Ein Vorkommen liest „keine Zone“ wie ein Einzeltermin** (E10): In der
    Frage heißt ein Rand ohne Zone „keine eigene“, nicht UTC.
  - **Eine übersprungene Kopie zählt nur dort zu denen ohne Zone, wo sich
    eine Zone geändert hat** oder der Termin Uhrzeiten auf einer bekam
    (Prüfrunde 1); sonst ist sie nur übersprungen.
  - **Eine Kopie ohne Termin dort lässt die Frage stehen,** auch wo jede
    andere schon auf den Zonen steht: Sie wird einmal genannt (K11).
  - **Ein zweiter Versuch zählt ein Vorkommen, das schon auf den Zonen
    steht, als geschrieben,** wie bei „Ganze Serie“: Es war offen, also kam
    das Schreiben des vorigen Durchgangs an.
  - **Die Urteile reisen mit den Arten** (`OccurrenceCopiesAsked`), als
    reine Daten. Der Dialog fragt beim Schreiben jede Kopie noch einmal und
    nimmt das Urteil des Angebots nur für den Bericht (ein Einzeltermin auf
    der Zone eines neuen Termins nach verlorener Antwort, K12).

Prüfrunde 1 von 3.9c brachte nur Kleines: Der Satz zu einer
herausgelösten Kopie ohne die Zone fehlte im Bericht, wenn das Auslassen
ihres Vorkommens danach scheiterte. Jetzt sagt ihn das Mitziehen, sobald
ihr Schreiben steht. Bekam der Termin Uhrzeiten, zählt eine übersprungene
Kopie zu denen ohne Zone, wie bei „Ganze Serie“. Hilfe, TODO und Kommentare
nennen auch den Einzeltermin, der die Zone nicht bekommt, und dazu kamen
Tests, die die Übergabe der geschriebenen Zonen nach dem Herauslösen und
das Urteil des Angebots im Bericht festhalten. Nach Runde 1 Schluss
(Abbruchregel: kein mittlerer Befund, kein Verhaltensfehler).

**3.9d-1 gebaut, der Rest über den gemeinsamen Kern (E7, T10, K12 im
Rest):** Bei „Diesen und alle folgenden“ geben beide Editoren die Zonen des
Rests vor und nach dem Speichern mit (`carriedZoneOf`). Vor dem Angebot
fragt `futureCopiesBeforeOffer` jede Kopie über `futureCarryFor` (3.8c),
was der Schnitt mit ihr macht: eine neue Serie ab ihrem Schnitt, die ganze
Serie neu geschrieben, ein Einzeltermin, kein Termin mehr ab dort, oder
eine Regel, die nicht mitwandern kann; dazu das Urteil des Kerns über ihre
Zonen und ob der Rest sich noch wiederholt (`FutureCopiesAsked`). Das
Angebot (`futureOffer`) schneidet jede Kopie mit einem Termin ab dem
Schnitt, auch wo sonst nichts sie erreicht, und fragt darum immer. Eine
Kopie ohne Termin ab dort oder mit einer Regel, die nicht mitwandern kann,
nennt es einmal und schreibt sie nie. Eine, deren Kalender die Zonen nicht
nimmt, nennt es mit dem Grund: Eine Serie, die damit Uhrzeiten bekäme,
bleibt ganztägig und bekommt nur Titel, Ort und Beschreibung („Ihre Zeiten
bleiben“, K12), jede andere die übrigen Änderungen. Eine Kopie der anderen
Art nennt es einmal (K4), einen Einzeltermin, der Uhrzeiten auf der Zone
eines neuen Termins bekommt, mit dieser Zone (K12). Beide Dialoge schreiben
jede Kopie so, wie `futureCarryFor` es beim Schreiben noch einmal sagt; der
Bericht nennt, wo eine Kopie ohne die Zone geändert wurde, und eine Kopie,
die erst dann keinen Termin mehr hat oder deren Regel erst dann nicht
mitwandern kann, ohne „Rest erneut versuchen“. Eine am Rest gewählte Zone
am Beginn bot noch kein Mitziehen an; das kam mit 3.9d-2. Neue
Sätze: `noOccurrenceFrom`, `noOccurrenceFromCount`, `shiftRefusedStays`,
`shiftRefusedCount`.
Die Hilfe sagt es unter „Auch bei Serien, und in jedem Umfang“. Ohne
Rückfrage festgelegt (Toni kann es ändern):
  - **Das Angebot ist beim Rest nie still:** Jede Kopie mit einem Termin ab
    dem Schnitt wird geschnitten, auch wo sie die Zone nicht nimmt oder
    schon so steht, damit sie mit dem Rest verbunden bleibt (die zweite
    abgeleitete Frage bei 3.9a).
  - **Keine Wiederholung für eine Kopie ohne Termin ab dem Schnitt oder mit
    einer Regel, die nicht mitwandern kann (193):** Beide werden einmal
    genannt und nie wieder angeboten (K11 sinngemäß); bisher bot das
    Mitziehen beide als „nicht geändert“ zum Wiederholen an, und ein
    zweiter Versuch traf dasselbe. Ein Schnitt, der kein Zeitpunkt ist,
    bleibt ein Fehler und wird wieder angeboten.
  - **„Ab dieser Stelle“ statt eines Datums:** Frage und Bericht sagen den
    Satz gleich, und die Frage sagt schon, ab wo sie gilt.
  - **Eine Kopie, die die Zone nicht nimmt und sonst nichts bekommt, heißt
    im Bericht „ohne die Zeitzone geändert“:** Sie wurde geschnitten,
    „nicht geändert“ stimmte nicht.
  - **Ein Einzeltermin wird ohne Benachrichtigung geschrieben**
    (`send_invitations: false`), wie jede andere Kopie; bisher fehlte es
    nur hier.
  - **Ein Einzeltermin oder eine ganze Kopie, deren Antwort verloren ging,**
    zählt beim zweiten Versuch als geschrieben, wenn sie dann keinen Termin
    ab dem Schnitt mehr hat (wie 3.9b), und wechselt dabei wie jede
    geschriebene in die Gruppe des Rests; der verlorene Durchgang kam nicht
    mehr dazu (Prüfrunde 1).
  - **Eine Kopie, deren Regel nicht mitwandern kann, heißt „bleibt, wie sie
    ist“** (`shiftRefusedStays`), wie eine ohne Termin ab dem Schnitt: Sie
    steht nicht unter „nicht geändert“, und der bisherige Satz allein ließ
    offen, ob sie den Rest der Änderung bekam (Prüfrunde 1).
  - **Ein Einzeltermin, der mit dem Rest Uhrzeiten bekommt, dessen Zonen
    aber nur lesbar sind,** bekommt die Uhrzeiten trotzdem (3.8c) und wird
    ohne „Ihre Zeiten bleiben“ genannt; eine Serie so bleibt ganztägig.
  - **Ohne Angaben des Editors** nimmt der Dialog den Rest für eine Serie,
    bietet jede Kopie an und fragt sie beim Schreiben.

**3.9d-2 gebaut, eine am Rest gewählte Zone zieht mit (K5, K8, K13):** Wo
am Rest eine Zone am Beginn gewählt ist, beim echten Teilen wie ab dem
ersten Termin, messen beide Editoren den Wechsel an der Serie ab dem
Schnitt (`tailZoneMove`) und geben ihn an `futureCopiesBeforeOffer` und an
den Dialog. `futureCarryFor` (3.8c) fragt damit jede Kopie ab ihrem eigenen
Schnitt: Eine Serie wechselt ab dort auf die neue Zone, so wie eine Kopie
die Zone einer ganzen Serie nimmt (143a), und die Frage sagt, um wie viele
Tage ihre Termine dabei rücken. Eine Serie, deren Kalender die Zone nicht
halten kann, behält ihre Zeiten und bekommt nur Titel, Ort und
Beschreibung („Ihre Zeiten bleiben“). Ein Einzeltermin bekommt die
Verschiebung, die du selbst gemacht hast, gemessen von dem Beginn, auf den
die Antwort die Serie legt, und die Texte, aber nicht die Zone; die Frage
nennt ihn (K13, `zoneNotASeries`). Die Schranke aus 3.7a (137a für den
Rest) fällt damit. Neue Sätze gibt es keine. Hilfe (de und en) und
DESIGN-event-groups.md sagen es. Ohne Rückfrage festgelegt (Toni kann es
ändern):
  - **Ein Zonenwechsel ohne Antwort des Kerns bleibt still** (der Rand von
    137a). Über das Formular ist er kaum erreichbar, denn jede Wahl einer
    Zone gibt eine Antwort, auch wo keine Frage kam; die Schranke bleibt für
    den Fall, dass er doch kommt.
  - **Ein Rest in einem Kalender ohne Zonen** fragt nichts und zieht wie in
    3.9d-1.
  - **Eine Serie, die die Zone nicht nimmt, behält ihre Zeiten auch dann,
    wenn du sie verschoben hast:** Die neuen Zeiten stehen auf der neuen
    Zone; ohne sie geschrieben, stünden ihre Termine um den Abstand der
    beiden Zonen daneben. So hält es auch eine ganztägige Serie mit neuen
    Uhrzeiten (K12).
  - **Der Satz zu den Tagen ist der der ganzen Serie** („Bei 2 Kopien liegen
    die Termine danach einen Tag früher.“), gezählt über die Kopien, die die
    Zone bekommen.
  - **Die Editoren geben den Wechsel dem Dialog auch beim Rest mit,** nicht
    nur mit den Urteilen der ganzen Serie, damit der Dialog jede Kopie beim
    Schreiben noch einmal fragt.
  - **Das Handy misst einen Zonenwechsel ab dem ersten Termin an der Serie
    am Schnitt,** wie der Desktop; bisher maß es an der geöffneten Zeile.

Prüfrunde 1 von 3.9d-2 brachte nur Kleines: Zwei Beschreibungen der
Übergabe an den Dialog sagten noch, Zonenwechsel und Urteile kämen nur
zusammen; der Eintrag 137a in DESIGN-series-time-zone.md nannte den Rest
noch. Die Hilfe sagt jetzt, dass ein Einzeltermin mit der eigenen
Verschiebung auch die übrigen Änderungen bekommt. Dazu kam ein Test, der
festhält, dass eine Antwort, die den Beginn des Rests verschiebt, nicht als
deine Verschiebung zählt. Nach Runde 1 Schluss (Abbruchregel: kein
mittlerer Befund, kein Verhaltensfehler).

**3.10 gebaut, Abschluss:** `git grep -n -i -E "stage 3|Stufe 3|until
stage"` und die Suche nach „until“, „bis 3.“ und „from step 3“ finden
keinen vorläufigen Verweis mehr. Die Treffer nennen einen gebauten Schritt
als Herkunft, verweisen auf Abschnitte, erzählen Geschichte (zwei Sätze aus
Plan und Stufe 2 tragen jetzt einen Vermerk „seit 3.x“) oder gehören zu
anderen Bögen. Der letzte vorläufige Satz stand im Kern
(`occurrence_carry_fields` in `group_carry.rs`: „from step 3.9 on; until then they
carve out every copy“). Die Hilfe ist mit jedem Schritt mitgegangen; die
Suche fand dort nichts Vorläufiges zu Stufe 3. Die Entwickler-Doku
(`architecture.md`) nennt die beiden Fragen, die Stufe 3 an die Tür
`eventZoneForm` gab (`intoCalendar`, `ontoCopy`). Der Punkt „Eigene Zone
eines Einzeltermins beim Speichern behalten“ in TODO.md steht jetzt unter
„Erledigt“, und mit ihm ein in 3.7b gegenstandslos gewordener Punkt; die
Live-Messungen stehen hier im Stufenplan.

## Nach Stufe 3: Lesefehler in Kalenderdateien (2026-12-16)

Nach Stufe 3 hat Toni am 16. Dezember als Nächstes die Lesefehler in
Kalenderdateien gewählt, danach die kleinen Reste aus Stufe 3. Die Punkte
stammen aus den Prüfrunden dieses Bogens und stehen in TODO.md (B14). L1 und
L2 sind Lesefehler: Sie treffen CalDAV, iCloud, iCal-Abos und den
Datei-Import, die alle denselben Leser haben. L3 und L4 sind Fehler beim
Schreiben derselben Dateien, über CalDAV und iCloud (L3 auch in der
Einladungsdatei). Jeder Schritt ist ein eigener PR, gestapelt:

- **L1:** Ein Termin gibt seine Länge als `DURATION` statt mit `DTEND` an.
- **L2:** Die drei Lesefehler der Zonen-Definitionen
  (`zone_definitions.rs`).
- **L3:** Ein Vorkommen einer Serie in einer Zone, die nur der Server
  definiert, lässt sich zum ersten Mal einzeln ändern
  (`mint_recurrence_id`).
- **L4:** Die Zonen-Definition einer Serie gilt für alle ihre Jahre, nicht
  nur für das Startjahr (`with_vtimezone`, `update_master`).

**L1 gebaut:** `resolve_range` liest ohne `DTEND` die `DURATION`
(`event_duration`, `end_after`). Bisher endete so ein Termin mit Uhrzeit bei
seinem Beginn (ein ganztägiger dauerte einen Tag), und ein Speichern schrieb
das zum Server; die Länge war für alle weg. Das Speichern baut den Termin
weiter aus dem Modell und schreibt `DTEND` für dieselbe Spanne.

Ohne Rückfrage festgelegt:

- Tage und Wochen rücken das Datum auf der Uhr der Zone des Beginns, Stunden,
  Minuten und Sekunden sind feste Zeit danach (RFC 5545 §3.3.6). `P1D` über
  die Zeitumstellung endet zur selben Uhrzeit, `PT24H` eine Stunde daneben.
- Das Ende trägt die Zone des Beginns, wie ohne `DTEND` schon bisher.
- Ein ganztägiger Termin dauert ganze Tage; ein angebrochener Tag rundet auf
  einen ganzen auf (`PT36H` = zwei Tage). Eine Dauer von null gilt als keine:
  Der Termin dauert seinen Tag, wie ohne `DTEND`.
- Eine negative oder unlesbare Dauer gilt als keine, auch ein Vorzeichen in
  der Zahl (`P-1D`); der Termin endet wie ohne Dauer, mit Uhrzeit bei seinem
  Beginn. RFC 5545 erlaubt einem Termin keine negative.
- Ein Ende nach dem Jahr 9999 gilt ebenso als keine Dauer, wie der Leser
  einen Beginn nur bis 9999 liest. Sonst konnte eine absurd lange Dauer in
  einer Zone, die nur die Datei beschreibt, Aperio beenden (Prüfrunde 1).
- Eine Serie mit `DURATION` hat in Aperio für jedes Vorkommen die genaue
  Länge des ersten, weil die Ausweitung Ende minus Beginn misst, und geht als
  `DTEND` zurück, was nach RFC 5545 §3.8.5.3 dasselbe sagt. `DURATION` in
  Tagen würde jedes Vorkommen auf seiner eigenen Uhr messen. Das ändert nur
  eine Serie mit Uhrzeit, die Tage dauert. Liegt ihr erstes Vorkommen über
  keiner Zeitumstellung, enden nur die Vorkommen über einer um eine Stunde
  daneben. Liegt es über einer, enden die über einer gleichen Umstellung
  richtig, die über keiner um eine Stunde und die über der anderen um zwei
  Stunden daneben (Prüfrunde 2). Das ist besser als die Länge null von
  vorher.
- Die Leseregel in der Sync-Marke der CalDAV-Termine steigt auf 3
  (`READING_RULE`, Prüfrunde 1). Ohne das blieben Termine im
  Zwischenspeicher bei der alten Länge (mit Uhrzeit null, ganztägig ein Tag),
  bis sich ihre Ressource beim Server ändert, und ein Speichern aus diesem
  Stand schriebe sie weiter zum Server. So liest jedes CalDAV- und iCloud-Konto seine Kalender nach dem
  Update einmal neu. iCal-Abos lesen ohnehin bei jedem Abruf neu, der
  Datei-Import liest einmal.

Prüfrunde 1 von L1 (wf_c54c3df5-e52) brachte zwei mittlere Befunde: den
fehlenden Neuabruf (oben, Leseregel 3) und das Ende nach dem Jahr 9999
(oben). Dazu kleine: Ein Vorzeichen in der Zahl wurde gelesen, sodass ein
Termin mit Uhrzeit und `P-1D` einen Tag vor seinem Beginn endete und `P+1D`
als ein Tag galt; und mehrere Sätze stimmten nur für Termine mit Uhrzeit oder
nannten L3 und L4 Lesefehler. Alles behoben.

Prüfrunde 2 von L1 (wf_e6b1aa32-4fb) brachte nur kleine Befunde: Die
Beschreibung der Leseregel sprach nur von Zonen, obwohl Regel 3 die Dauer
betrifft; ein Test für das Jahr 9999 bei einem ganztägigen Termin fehlte;
drei Sätze hier waren ungenau (die alte Länge, die Serie über einer
Zeitumstellung, `P-1D`). Alles behoben. Nach der Abbruchregel ist L1 damit
fertig geprüft.

**L2 gebaut:** Die Zonen-Definitionen einer Datei (`zone_definitions.rs`)
lesen drei Dinge jetzt, wie RFC 5545 sie meint:

- Das `UNTIL` einer Regel steht in UTC (§3.6.5). Bisher wurde es als
  Ortszeit verglichen; östlich von UTC fiel der letzte Wechsel vor dem
  `UNTIL` weg. Jetzt rückt es beim Lesen auf die Uhr vor dem Wechsel, auf der
  die Wechsel stehen.
- Eine Regel, die vor Jahren endete, gibt ihren letzten Wechsel weiter.
  Bisher suchte das Lesen nur im Jahr des Termins und im Jahr davor; danach
  galt der erste Wechsel der Definition, bei einer Zone ohne Sommerzeit seit
  einem Jahr womöglich für immer die Sommerzeit.
- Eine Uhrzeit, die ein Wechsel überspringt, liest mit dem Versatz davor
  (§3.3.5), wie der Kern bei bekannten Zonen (`WallPolicy::Rfc5545`): 02:30
  am Morgen, an dem Berlin auf 03:00 springt, ist 03:30 Sommerzeit. Bisher
  las sie mit dem Versatz danach, eine Stunde zu früh.

Ohne Rückfrage festgelegt:

- Die Leseregel in der Sync-Marke der CalDAV-Termine steigt auf 4
  (`READING_RULE`, nach 3 aus L1). Damit liest jedes CalDAV- und
  iCloud-Konto seine Kalender nach dem Update einmal neu, wie bei F5 und 4c;
  sonst blieben falsch gelesene Zeiten im Zwischenspeicher. Kommen L1 und L2
  im selben Update, liest es nur einmal.
- Ein `UNTIL` ohne `Z` oder als Datum gilt weiter als Ortszeit, ein Datum bis
  23:59:59. RFC 5545 verlangt UTC, aber so schreiben es manche Programme.
- Eine Regel am fünften Wochentag eines Monats, den es in einem Jahr nicht
  gibt, sucht weiter nur in zwei Jahren; Zonen-Definitionen schreiben so
  etwas nicht.

Prüfrunde 1 von L2 (wf_7ecf5130-dbe) fand bei der Korrektheit nichts. Dazu
kamen drei kleine Punkte: Ein `UNTIL` ohne `Z` war nur beim Zerlegen
geprüft, nicht beim Lesen (jetzt ein Test mit New York, westlich von UTC).
Die Entwickler-Doku nannte das `UNTIL` ohne Ausnahme UTC. Ein Zeilenumbruch
zerteilte dort den Namen `W. Europe Standard Time`. Alles behoben; nach
Runde 1 Schluss (Abbruchregel: kein mittlerer Befund, kein
Verhaltensfehler).

**L3 gebaut:** Eine Serie, deren Beginn eine Zone nennt, die nur ihre
Ressource definiert (Outlooks „Customized Time Zone“), lässt ein Vorkommen
jetzt schon beim ersten Mal einzeln ändern. `mint_recurrence_id` bekommt die
Definitionen der Ressource (`ZoneDefinitions`) und liest dort die Uhrzeit des
Vorkommens (`wall_alone`). Bisher lehnte es mit `unknown-zone` ab, bis der
Kopf der Serie einmal aus Aperio gespeichert war und damit eine bekannte Zone
trug. Die `RECURRENCE-ID` nennt die Zone weiter so, wie der Kopf sie
schreibt.

Ohne Rückfrage festgelegt:

- Eine Uhrzeit, die der Herbstwechsel doppelt zeigt, lehnt es ab, beide
  Male, wie bei einer tzdata-Zone (`WallPolicy::Strict`). Beim Verschieben
  einer Serie nennt die Zeile das Vorkommen dann in UTC, wie bisher bei
  bekannten Zonen; ein neues einzelnes Vorkommen lehnt es ab
  (`ambiguous-local-time`).
- Eine Definition, von der ein Teil nicht lesbar war, gilt als unbekannt:
  Ihre Uhr wäre nur der lesbare Rest.
- Die Einladungsdatei und das Verschieben einer Serie geben ihre eigenen
  Definitionen mit. Dort schreibt Aperio den Kopf selbst, mit bekannten
  Zonen; die Definitionen kosten nichts und halten die Regel an einer Stelle.
- Nur ein Vorkommen, das Aperio und die Definition gleich legen
  (`expands_alike`, Prüfrunden 1 und 2). Aperio legt die Serie auf die Uhr,
  die der Leser für die Definition nennt (F5): eine tzdata-Zone mit
  derselben Uhr, oder UTC, wo keine sie fährt; es wiederholt die Regel ab
  der Uhrzeit, die diese Uhr beim ersten Beginn zeigt. Ein Programm ohne
  tzdata wiederholt sie auf der Definition selbst, ab der Uhrzeit des
  `DTSTART`. Beide geben dieselben Vorkommen nur, wenn sie bei derselben
  Uhrzeit beginnen, und ein Vorkommen ist dasselbe nur, wo beide Uhren ihm
  dieselbe Uhrzeit zeigen. Sonst lehnt es ab (`unknown-zone`), wie vor L3.
  Das trifft etwa: eine Definition, die keine Zone fährt und nicht
  auf UTC steht (Aperio legt sie auf die Tage von UTC; montags 19:00 bei
  -06:00 ist in UTC dienstags, und eine Regel nach Wochentag oder Datum
  läge einen Tag daneben); eine solche Definition auf UTC im Sommer; einen
  Beginn, den Aperios Uhr als andere Uhrzeit zeigt, etwa in der Stunde, die
  diese Uhr überspringt (Aperio liest ihn eine Stunde später).
- Am Tag, nachdem Aperios Uhr vorgestellt wurde, kann ein Vorkommen eine
  übersprungene Uhrzeit sein, um so viel später gelesen, wie die Uhr
  vorging (meist eine Stunde, auf Lord Howe eine halbe). Ein Programm ohne
  tzdata liest sie auf der Definition; das trifft dasselbe Vorkommen nur,
  wo auch die Definition in dieser Spanne vor dem Vorkommen umgestellt hat.
  Dort müssen beide Uhren darum auch den Zeitpunkt so weit vor dem
  Vorkommen gleich zeigen (Prüfrunden 3 und 4). Beispiel: heutige US-Regeln, seit 1601 definiert,
  messen sich an New York, das 2006 erst am 2. April umstellte; 02:30 an
  diesem Tag liegt bei Aperio um 07:30 UTC, auf der Definition um 06:30 UTC.
  Stellt die Definition an diesem Tag zu anderer Zeit um, lehnt es dort
  auch ein echtes Vorkommen ab: eine seltene Absage, nie eine falsche Zeile.
- Für die Wahl dieser Uhr nimmt es die Zone des Geräts zuerst, wie die
  Leser, die das Vorkommen gelegt haben (Prüfrunde 2). Ohne sie hätte es in
  Mexiko-Stadt eine feste -06:00-Definition an Regina gemessen statt an
  Mexiko-Stadt, das bis 2022 Sommerzeit hatte. Ein Test prüft, dass
  `expands_alike` die Zone des Geräts nutzt; dass `mint_recurrence_id` sie
  übergibt, prüft keiner: Auf den Zonen der CI (UTC, New York, Auckland)
  wählt die Zone des Geräts dieselbe Uhr wie gar keine.
- Ein Zonenname mit Doppelpunkt, Semikolon oder Komma (Outlooks
  Anzeigenamen wie „(UTC+01:00) Amsterdam, Berlin“) steht in
  Anführungszeichen, wie RFC 5545 §3.2 es verlangt (`param_value`,
  Prüfrunde 1). Ohne sie zerbrach die Zeile am ersten Doppelpunkt.

Prüfrunde 1 von L3 (wf_be7ebe01-b07) brachte zwei mittlere Befunde, beide
oben behoben: die Uhr, auf die Aperio die Serie legt, und der Zonenname ohne
Anführungszeichen. Dazu zwei kleine: Die Beschreibung von
`resolve_with_tzid` nannte noch das Prägen, das nicht mehr hindurchgeht (der
immer gleiche Parameter für die Uhrzeitregel ist jetzt weg), und mehrere
Beschreibungen von `unknown-zone` ließen die nur teilweise lesbare
Definition aus.

Prüfrunde 2 von L3 (wf_40da81df-058) fand, dass die Prüfung aus Runde 1 zu
weit war: Sie verglich nur die Abstände der Uhren. Bei einer Definition, die
keine Zone fährt, legt Aperio eine Regel nach Wochentag auf die Tage von
UTC, und ein Vorkommen konnte einen Tag neben jedem des Servers geprägt
werden (mittel). Dazu kleine: der Beginn in der übersprungenen Stunde, die
fehlende Zone des Geräts (die Begründung oben war falsch: auch der Kopf der
Serie wird mit ihr gelesen), ein fehlender Test für eine Zone, die außerhalb
des Vergleichsfensters anders läuft, und die veraltete Notiz in TODO.md.
`expands_alike` verlangt jetzt denselben Anfang und dieselbe Uhrzeit am
Vorkommen (oben). Ein Befund zum Verschieben einer Serie traf nicht zu: Dort
schreibt Aperio den Kopf selbst, nur mit bekannten Zonen.

Prüfrunde 3 von L3 (wf_4d9084f1-fab) fand nur Kleines, davon einen echten,
sehr seltenen Fehler: ein Vorkommen in der übersprungenen Stunde, wo die
Definition früher umstellt als Aperios Uhr (oben, mit Beispiel). Dazu drei
fehlende Tests (die Zone des Geräts, ein Beginn, den nur die erste Bedingung
ablehnt, und dieser Fall), ein Testkommentar, der die Definition „Spät“
falsch beschrieb (ihr Sommer beginnt jetzt wirklich am 29. März 2020), die
Beschreibung von `expands_alike` zum Beginn in der übersprungenen Stunde
und die Notiz in TODO.md, die „nur im Winter“ als Regel nannte. Alles
behoben.

Prüfrunde 4 von L3 (wf_5055e2df-297) fand nur Kleines und keinen Fehler im
Verhalten: Die Texte sprachen von einer Stunde, die Prüfung nimmt die Größe
der Umstellung und schaut einen Tag weit; ein Test prüfte nicht, zu welchem
Zeitpunkt sie vergleicht (jetzt eine Definition, die um 01:30 statt 02:00
umstellt); eine Testbeschreibung nannte noch „nur im Winter“. Alles
behoben. Nach der Abbruchregel (zwei Runden hintereinander nur Kleines) ist
L3 damit fertig geprüft.

**L4 gebaut:** Die Zonen-Definition einer Serie gilt für alle ihre Jahre.
Bisher baute `with_vtimezone` sie für das Startjahr (`vtimezone_for`) und
schrieb dessen Jahresregel für immer, sobald sie sechs Jahre hielt. Eine
Serie in Vancouver ab 2018 stand darum ab Ende 2026 in jedem Kalender, der
die Definition liest, eine Stunde daneben; eine Serie in Karachi ab 2000
stand in den Sommern 2002, 2008 und 2009 daneben. Jetzt nennt `series_years`
die Jahre einer Serie, vom Startjahr bis zum Jahr ihres `UNTIL`, mindestens
aber bis zum Jahr nach dem Startjahr. Über mehr als ein Jahr baut `vtimezone_spanning` die
Definition (aus 4c und 4e): jeden Wechsel bis zu dem Jahr, ab dem die Wechsel
der Zone gleich bleiben, und von da an deren Regel. Damit gilt sie auch über
das letzte genannte Jahr hinaus. Ein Einzeltermin behält die Definition
seines Jahres.

- **Anlegen und Speichern:** `new_event_to_ical` und
  `event_to_ical_preserving` bauen sie über `series_years`.
- **Speichern einer Serie über CalDAV und iCloud:** `update_master` baut sie
  zusätzlich über die Jahre aller Blöcke der Ressource (`resource_years`),
  wie das Schreiben eines Vorkommens. Der Server behält für die Zonen des
  Kopfes unsere Definition.
- **Einladungsdatei:** Sie nimmt die Jahre der Serie zu denen ihrer Blöcke
  dazu. Sonst baute eine Datei, deren Blöcke alle in einem Jahr beginnen,
  die Definition wieder nur für dieses Jahr.

Ohne Rückfrage festgelegt:

- Eine Serie mit `COUNT` hat hier kein eigenes Endjahr; sie bekommt wie eine
  offene Serie Startjahr und Folgejahr. Die Definition läuft trotzdem weiter,
  solange die Wechsel der Zone gleich bleiben. Nur bei einer Zone ohne feste
  Regel endet die Liste zehn Jahre nach dem letzten Jahr, wie bisher.
- Lässt sich die Definition über die Jahre nicht bauen, weil spätere Jahre
  außerhalb der mitgelieferten Daten liegen, schreibt Aperio die für das
  Startjahr, wie bisher. So hat jede geschriebene `TZID` ihre Definition
  (RFC 5545 §3.6.5).
- Eine Ressource, die eine ältere Version von Aperio schon geschrieben hat,
  behält ihre Definition, bis die Serie das nächste Mal gespeichert wird. Ein
  Vorkommen zu schreiben ersetzt nie die Definition des Servers.
- „Freitag ab dem 23.“ (Jerusalem und andere) bleibt offen (TODO.md). Für
  solche Zonen listet die Definition weiter jeden Wechsel einzeln.
- Ein `UNTIL` nach 2100 zählt als 2100 (Prüfrunde 1). Eine Zone ohne feste
  Regel (Jerusalem) steht Wechsel für Wechsel in der Definition; ein fernes
  `UNTIL` listete sie bis dorthin, bei einem `UNTIL` im Jahr 9000 rund
  14 000 Abschnitte, Megabytes bei jedem Speichern. Ein `UNTIL` ab 9988
  reichte über die mitgelieferten Jahre hinaus und fiel auf die Definition
  des Startjahrs zurück. Der Preis (Prüfrunde 2): Die Liste einer solchen
  Zone endet zehn Jahre nach dem letzten Jahr der Serie, also höchstens
  2110, bei einer Serie, die erst nach 2100 beginnt, elf Jahre nach ihrem
  Beginn. Danach liest ein Programm ohne tzdata den letzten Versatz, in
  Jerusalem also die Sommer ab 2111 eine Stunde daneben, wie bei jeder
  offenen Serie in so einer Zone. Vor L4 endete die Liste schon zehn Jahre
  nach dem Startjahr. Geänderte Vorkommen in späteren Jahren verlängern die
  Liste bis zehn Jahre nach ihrem Jahr, beim Speichern über CalDAV und in
  der Einladungsdatei, wie vor L4 schon beim Schreiben eines Vorkommens.

Prüfrunde 1 von L4 (wf_207dfb65-649) brachte nur kleine Befunde: das ferne
`UNTIL` (oben), zwei Tests, die die neuen Teile beim Speichern über CalDAV
und in der Einladungsdatei nicht wirklich prüften (jetzt eine Serie in
Jerusalem mit einem Vorkommen 2040 und eine Einladung mit einem Vorkommen im
Startjahr), ein fehlender Test für den Rückfall auf das Startjahr, eine
verrutschte Testbeschreibung und ungenaue Sätze („das Jahr danach“ meint das
Jahr nach dem Startjahr).

Prüfrunde 2 von L4 (wf_e9a69042-060) brachte wieder nur Kleines: Die
Begründung der Grenze 2100 nannte das falsche Jahr (ein `UNTIL` im Jahr 9999
fiel auf das Startjahr zurück; Megabytes brachte eines bis 9987), „höchstens
bis 2110“ galt nicht für spätere Serien und Blöcke, und die Grenze kostet
Zonen ohne feste Regel die Jahre nach 2110 (oben; angenommen, denn
gegenüber vor L4 listet sie immer noch rund neunzig Jahre mehr). Ein Test
prüft jetzt den Fall, der wirklich groß wurde: Jerusalem mit `UNTIL` im
Jahr 9000. Ein Befund zu Blöcken in fernen Jahren traf diese Änderung
nicht: Das ist älter und hier unverändert. Nach der Abbruchregel (zwei
Runden hintereinander nur Kleines) ist L4 damit fertig geprüft.

## Nach Stufe 3: kleine Reste (2026-12-16)

Nach den Lesefehlern hat Toni die kleinen Reste aus Stufe 3 gewählt. Sie
stehen in TODO.md (B14), jeder ist ein eigener PR, gestapelt auf L4:

- **R1:** Schnell-Hinzufügen lehnt eine übersprungene Uhrzeit ab wie der
  Editor.
- **R2:** Ganztägige Serien lesen nach einem Zonenwechsel des Geräts die
  neue Zone (`localTimeZone`).
- **R3:** Zwei Meldungen führen nicht mehr ratlos zum wartenden Knopf
  **Zeitzone Beginn**.
- **R4:** Die Suche am Handy öffnet ein einzeln geändertes Vorkommen mit der
  Zeile „Anwenden auf: Nur diesen Termin“ (`eventEditScope`).

**R1 gebaut:** Beide Schnell-Dialoge lesen die getippte Uhrzeit jetzt auf
der Uhr, die der neue Termin bekommt (`newEventStart`): auf seiner Zone,
wie der Editor den Beginn eines einzelnen Termins liest (E10, H5), sonst auf
der Uhr des Geräts. Eine Uhrzeit, die diese Zone überspringt (02:30 am Tag
der Umstellung auf Sommerzeit), legt keinen Termin an; der Dialog sagt den
Satz des Editors („02:30 gibt es am 29. März 2026 in Berlin nicht: Die Uhren
werden vorgestellt. Wähle eine andere Uhrzeit.“). Bisher las er sie
vorwärts (03:30) und gab dem Termin seit 3.1 dazu die Zone des Geräts.

Ohne Rückfrage festgelegt:

- Der Satz steht als Fehler dort, wo der Schnell-Dialog seine anderen
  Fehler zeigt: am Desktop unter dem Formular, am Handy über den Feldern und
  angesagt. Nicht schon beim Tippen am Feld wie im Editor: Der
  Schnell-Dialog prüft erst beim Anlegen.
- Am Handy rechnet `quickAddTimes` (mobile/src/state/quickAddZones.ts) Zonen,
  Beginn und Ende zusammen aus, damit der Desktop-Testlauf auch den Weg des
  Handys prüft (`quickAddZones.phone.test.ts`).
- Ohne Zone (ein Kalender ohne Zonen, ein Gerät auf UTC) bleibt es bei der
  Uhr des Geräts und ihrem Vorwärtslesen, wie im Editor.
- Siri bekommt einen Zeitpunkt vom System, keine getippte Uhrzeit; dort gibt
  es nichts abzulehnen.

Prüfrunde 1 von R1 (wf_d57df88b-391) fand keinen Fehler im Verhalten, nur
Kleines: Der Weg des Handys war ungetestet (jetzt `quickAddTimes` mit Test),
ein Test für einen Kalender ohne Zonen fehlte (jetzt am Desktop und am
Handy), dieser Abschnitt nannte den Ort des Fehlers am Handy falsch, und der
Satz bei 3.1 sagte noch, Schnell-Hinzufügen lese vorwärts. Alles behoben;
nach der Abbruchregel ist R1 damit fertig geprüft.

**R2 gebaut:** `localTimeZone` (`shared/recurrence.ts`) behält seinen
Formatierer nur, solange `Date` dieselbe Uhr liest. Wechselt das Gerät die
Zone, während Aperio läuft, baut es beim nächsten Lesen einen neuen und liest
Serien von ganzen Tagen in der neuen Zone. Bisher blieb die Zone des Starts
bis zum Neustart, und ein Tag konnte neben den Ansichten um einen
verrutschen.

Ohne Rückfrage festgelegt:

- Das Zeichen für einen Wechsel ist die Uhr von `Date`: ihr Versatz jetzt,
  am 1. Januar und am 1. Juli dieses Jahres. Die Ansichten legen jeden Tag
  nach `Date`. Liest `Date` noch die alte Zone, bleibt auch die Serie dort,
  und beide passen zusammen. Zwei Zonen mit denselben drei Versätzen legen
  die Tage dieses Jahres meist gleich (Berlin und Paris), aber nicht immer:
  Athen und Kairo stellen in denselben Monaten an anderen Tagen um und
  trennen sich 2026 vom 29. März bis zum 24. April und vom 25. bis zum 29.
  Oktober.
- Darum baut Aperio den Formatierer außerdem spätestens eine Sekunde nach
  dem letzten Bau neu (Prüfrunde 1). Ein Bild mit vielen Serien teilt sich
  einen; einen Wechsel, den die drei Versätze nicht zeigen, sieht es eine
  Sekunde später.
- Diese Neuprüfung nimmt die neue Zone nur, wenn sie zu den drei Versätzen
  passt, die `Date` liest (Prüfrunde 2). Sonst bliebe die Uhr von `Date` nur
  ein schneller Weg, und auf einer Laufzeit, deren `Date` die alte Zone
  noch hält, während `Intl` schon die neue meldet, rutschte die Serie neben
  den Ansichten. Liest `Date` die neue Zone, folgt die Serie sofort.
- Höchstens ein Formatierer pro Sekunde und pro Wechsel, sonst drei `Date`
  pro Lesen: billig neben einem Formatierer für jede Serie auf dem Schirm
  (48a). Die Neuprüfung liest dazu drei Versätze der neuen Zone über einen
  Formatierer, der pro Zone einmal entsteht.
- Die Ansichten rechnen mit der neuen Zone, sobald sie neu laden (Aktualisieren,
  Blättern, ein geänderter Termin). Ein eigenes Neuladen beim Zonenwechsel
  gibt es nicht.

Prüfrunde 1 von R2 (wf_87d560c6-3d6) fand nur Kleines: die Zonenpaare, die
der Schlüssel nicht trennt (oben, jetzt durch die Neuprüfung nach einer
Sekunde), einen Test, der die Versätze vom 1. Januar und 1. Juli nur im
Winter prüfte, und Tests, die vom Zustand früherer Tests und von der Zone
des Rechners abhingen. Die Tests stehen jetzt auf einer festen Zeit, jeder
auf seiner eigenen, und prüfen die Neuprüfung und dass ein Formatierer
hält, solange sich nichts ändert. Ein mittlerer Befund zum iPhone traf
nicht zu: Foundation setzt die Zone des Systems bei einem Wechsel zurück,
ein neuer Formatierer liest also die neue Zone.

Prüfrunde 2 von R2 (wf_0d648155-e33) fand nur Kleines: Die Neuprüfung nahm
die Zone von `Intl` auch, wo `Date` noch die alte Uhr las, entgegen dem Satz
oben (jetzt nimmt sie die neue Zone nur, wo `Date` sie auch liest); der Versatz vom 1. Januar war
in keinem Test allein entscheidend (jetzt Berlin und Johannesburg im Juli);
der Test der Neuprüfung las nur genau eine Sekunde nach dem Bau (jetzt auch
nach 600 und 999 Millisekunden, sodass die Sekunde vom Bau an zählt und
nicht vom letzten Lesen); dazu das Herbstfenster von Athen und Kairo und
die Zahl der `Date` pro Lesen. R2 ist damit fertig geprüft.

**R3 gebaut:** Zwei Meldungen führten zum Knopf **Zeitzone Beginn**, der
bis zum Speichern wartet (138a), und damit ins Leere.

- Kann das Gerät die Zeitzone einer gespeicherten Serie nicht verwenden und
  ist der Beginn verschoben, sagt die Absage jetzt den Weg: „Setze zuerst
  den Beginn zurück, wähle dann eine andere Zeitzone und ändere den Beginn
  danach.“ (`unusableSaveStartWaits`). Der Speicher-Schritt (`zoneSaveStep`)
  gibt dazu `undo: 'start'` mit, wo die Auswahl am Beginn wartet. Eine
  gewählte Zone nimmt ihre Antwort sofort an (H8), danach darf der Beginn
  wieder wandern; ein Test geht diesen Weg ganz durch. Der wartende Knopf
  sagt in diesem Fall dasselbe statt „Speichere zuerst den geänderten
  Beginn“ (`startBackFirst`, Prüfrunde 1); das gilt auch für **Zeitzone
  Ende**, wo es den Beginn mitzieht.
- Bekommt eine gespeicherte ganztägige Serie Uhrzeiten in einem Kalender,
  der die Zeitzone des Geräts nicht speichert, sagt „Trotzdem speichern?“
  jetzt, was hilft: „Eine andere Zeitzone lässt sich unter „Zeitzone
  Beginn“ erst nach dem Speichern wählen. Soll die Serie nicht auf UTC
  stehen, schalte „Ganztägig“ wieder ein, wähle einen anderen Kalender und
  schalte „Ganztägig“ dann aus.“ **Abbrechen** setzt den Fokus dort nicht
  mehr auf den wartenden Knopf (`saveAnywayQuestion`, `zoneWaits`). Desktop
  und Handy gleich. Ein anderer Kalender allein hilft nicht: Der Beginn hat
  beim Ausschalten von **Ganztägig** die Standardzone dieses Kalenders
  übernommen, hier keine, also UTC, und ein späterer Kalender zieht nur
  den Beginn mit, nicht die Regel (46a, H8); erst **Ganztägig** vergisst
  sie. Ein Test geht den genannten Weg bis zum Schreiben.

Ohne Rückfrage festgelegt:

- Nach **Abbrechen** bleibt der Fokus, wo er beim Speichern war (meist auf
  **Speichern**, nach Enter in einem Feld dort), wie bei jeder Frage ohne
  Zone, und springt nicht in die Kalenderwahl: Ob ein anderer Kalender
  hilft, entscheidest du; der Satz nennt beide Wege.
- Der neue Satz zur Absage gilt nur für `unusable`. Die anderen Absagen
  nennen schon einen zweiten Weg (einen anderen Kalender) oder betreffen
  das Ende, dessen Auswahl nicht wartet, solange der Beginn allein steht.
- Eine Serie, die ganztägig geöffnet wurde, steht auf der Zeitzone des
  Geräts, die hier nie unbrauchbar ist; dort gibt es den Satz nicht.
- Die Regel, dass ein späterer Kalender die Regel einer ganztägig
  geöffneten Serie nicht mitzieht, bleibt (46a, H8); der Satz beschreibt
  den Weg, statt sie zu ändern.

Prüfrunde 1 von R3 (wf_e669539b-476) fand einen mittleren Befund: Der erste
Satz sagte „wähle vorher einen anderen Kalender“, und das ließ die Serie
auf UTC (oben, jetzt der Weg über **Ganztägig**). Dazu zwei kleine: Der
wartende Knopf sagte bei unbrauchbarer Zone noch „Speichere zuerst“, und
„Abbrechen lässt dich bei Speichern“ stimmte nach Enter in einem Feld
nicht. Zwei weitere trafen nicht zu (der Handy-Weg ohne eigenen Test, wie
bisher jede Speicher-Verdrahtung dort; ein Fokus-Test, der jetzt aber
**Speichern** prüft).

Prüfrunde 2 von R3 (wf_6618c2d9-0f7) fand nur Kleines: Der Handy-Nachbau des
Editors (`eventEditorWholeSeries.phone.test.ts`) gab dem wartenden Knopf die
unbrauchbare Zone nicht mit, und kein Handy-Test hatte so eine Zone (jetzt
beides, mit US/Arizona wie am Desktop); dazu stand der neue Hilfesatz vor
„Andersherum …“ und verwies vage nach unten (jetzt danach, mit dem Punkt,
den er meint). R3 ist damit fertig geprüft.

**R4 gebaut:** Die Suche am Handy öffnet einen Treffer über
`editEventWithScope` (`mobile/src/state/eventEditScope.ts`), wie der
Kalender. Ein einzeln geändertes Vorkommen (`::rid::`) fragt jetzt nach dem
Umfang; **Nur diesen Termin** öffnet die Zeile selbst mit der Zeile
„Anwenden auf: Nur diesen Termin“, **Ganze Serie** öffnet die Serie. Eine
Serie, ein Einzeltermin und ein Geburtstag öffnen wie bisher ohne Frage,
eine fremde Einladung (nur Antwort und Erinnerungen) ebenso. Der Desktop
fragt aus der Suche schon so (`openEventDialog`, `isSeriesOccurrence`).

Ohne Rückfrage festgelegt:

- Die Suche gibt den Kalender des Treffers mit, damit eine fremde Einladung
  ohne Frage öffnet wie im Kalender (77a).
- Der Suchbildschirm hat hier keinen eigenen Testlauf. Ein Test prüft die
  Weiche an `editEventWithScope` mit Treffern aus der Suche und liest dazu
  den Quelltext des Bildschirms: Er muss über die Weiche öffnen, nie über
  die Id allein.
- Die Hilfe (Kapitel Suche, de/en) nennt die Frage; sie gilt am Desktop und
  am Handy.

Prüfrunde 1 von R4 (wf_01bd5d61-5a6) fand nur Kleines: Kein Test hielt fest,
dass die Suche den Kalender des Treffers mitgibt, und der Fall einer
fremden Einladung lief nie. Jetzt prüft der Quelltext-Test auch die
Kalendersuche, und ein Test öffnet eine geänderte fremde Besprechung ohne
Frage auf ihrer eigenen Zeile. Zwei Befunde trafen nicht zu: Die Kalender
der Suche fehlen nie, wenn ein Treffer da ist (beide lesen nur den lokalen
Speicher, die Kalender zuerst), und dass CI vitest bei einer Änderung nur
unter `mobile/` auslässt, ist älter als R4 (TODO, B14). R4 ist damit
fertig geprüft.

## Fallen, die still etwas kaputt machen würden

- Ein fehlender Zwischenspeicher-Neubau (T7) schreibt UTC über fremde Zonen.
- Eine `TZID` ohne ihre `VTIMEZONE` in derselben Ressource (RFC 5545
  §3.6.5): iCloud kann die Zone dann nicht auflösen. Darum setzt jeder
  Schreiber eines Vorkommens die fehlenden Definitionen dazu (4c), und eine
  Definition, die der Server hält, wird nie ersetzt. Eine Definition gilt für
  alle Blöcke ihrer Ressource: Für das Jahr eines Vorkommens allein gebaut,
  stünde ein früherer Block vor ihrem ersten Wechsel (`vtimezone_spanning`).
- Ohne `EventField::Zone`/`EndZone` (T5) geht eine reine Zonenänderung
  verloren.
- `skip_serializing_if` oder `COALESCE` beim Sync (T1, T6) machen eine
  entfernte Zone unentfernbar.
- Eine vergessene Spaltenliste vor `row_to_event` liefert falsche Werte ohne
  Compilerfehler.
- `{kind:'zone', tzid:null}` (bis 2a `{kind:'series', …}`),
  `deviceDefaultZone(...).zone === null` und
  `ZonePick.zone === null` heißen heute UTC; für einen Einzeltermin ohne Zone
  muss es die Uhr des Geräts bleiben (T2, E10).
- Ausdrückliche `NewEvent`-Literale lassen ein neues Feld fallen (T11).
- Umgekehrt `zones_read_only` (2c): In `NewEvent` aufgenommen, oder ein Weg,
  der beim Kopieren ein ganzes `Event` weiterreicht, trüge die Markierung in
  einen anderen Kalender, wo der Termin ein Einzeltermin mit eigenen Zonen
  ist.
- Graphs `start.timeZone` ist in Listen immer UTC (T3); die Zonen stehen in
  `original*`, als Paar zu lesen: Ein Beginn aus `original*` mit einem Ende
  aus `end.timeZone` setzte das Ende beim nächsten Speichern auf UTC. Eine
  Antwort auf POST oder PATCH nennt die geschriebene Zone, auch als
  Windows-Id; `to_utc` muss sie lesen, sonst gilt ein gelandetes Schreiben
  als gescheitert.
- Die Ansicht gibt einem aufgeklappten Vorkommen die Zonen seiner Serie (sie
  kopiert die Serie). Wo der Kalender `occurrence_zone` erklärt (CalDAV seit
  4c, Google seit 4d), ist das die Vorgabe aus T9 und geht beim ersten Ändern
  zum Anbieter; wo nicht (Exchange, P3), muss der Schreiber die Zonen eines
  Vorkommens weglassen, sonst trüge er die Zone der Serie als eigene hinaus.
  Seit 4e trägt auch die Zeile einer Exchange-Ausnahme die Zonen der Serie,
  und der Schreiber ist dort die einzige Sperre: Gelockert, tauschte er eine
  Zone, die Exchange vollständig definiert (279), gegen eine Id. Microsoft 365
  liest an einem Vorkommen gar keine (F1).
- Eine Lesart, die sich ändert, ohne dass sie in der Sync-Marke steht, lässt
  schon gelesene Termine mit den alten Zonen stehen: Eine Sync-Marke schickt
  nur, was sich geändert hat (CalDAV `zt-`, Microsoft 365 G3 und H4,
  Google P4, Exchange `READ_RULE`).
- Graphs `original*` mit `read_zone` statt mit der geteilten Regel gelesen,
  behielte die Windows-Ids wörtlich; der Schreiber kann sie nicht nennen und
  schriebe jeden in Outlook angelegten Termin in UTC um.
- Exchange verschiebt einen Termin, wenn die neue Zone nach Beginn und Ende
  kommt (T4).
- Eine Zeile von vor dem Neulesen trägt keine Zone eines Einzeltermins; ohne
  den Beweis des Hosts (D1) schriebe ihr Speichern `UTC` über die Zone aus
  Outlook. Der ChangeKey, den Exchange beim Ändern prüft (seit Stufe 6-2b in
  `DESIGN-write-operations.md`), hilft hier nicht: Der Termin ist derselbe.
- Ein Ende mit derselben Id wie der Beginn, aber ohne eigene Definition, läse
  ohne D5 als keine Zone, und das nächste Schreiben schickte dort `UTC`. Ein
  Ende mit einer anderen Id, die niemand kennt, ohne Definition, liest weiter
  als keine Zone: Ändert sich die Regel der Serie oder die Zone am Beginn,
  geht dort `UTC` hinaus, und an einer Serie fragt Aperio vorher, wo
  Vorkommen verloren gingen (wie vor 3d, als dort die Zone des Beginns
  hinausging). Neben einem Beginn, den Exchange vollständig definiert,
  schreibt eine Regeländerung keine Zone, solange das Ende bleibt (279).
- Gerätekalender (3e): org.json macht aus einem JSON-Null über `optString`
  den Text "null"; Kotlin prüft `isNull` zuerst. Die Antwort auf ein
  Schreiben (`readEventById`, Swifts `eventDict`) muss die Zonen tragen,
  sonst behält der Host eine Zeile ohne Zone. EventKit bekommt die Zone vor
  Beginn und Ende und nie `nil`, sonst würde der Termin schwebend. Ein
  Gerätetermin trägt kein ETag, also hält dort kein Beweis aus 106 oder D1:
  Wer eine Zone entfernen will, braucht erst einen (A1).
- Ein `time_zones`, das in einer `plugin.json` unter `recurrence` stehen
  bliebe, fiele ohne `deny_unknown_fields` still weg; Exchange läse dann
  „alle“, und erst das Schreiben merkte es: Eine Serie lehnt der Adapter ab,
  ein Einzeltermin verliert die Zone mit einer Protokollzeile (F3) (4a).
- `calendarZonesOf` nimmt eine Form, deren Felder alle optional sind: Ein
  falscher Lesepfad kompiliert und antwortet still „all“. Nur der Test mit
  einer Exchange-ähnlichen Zeile fängt das (4a).
- Ein Schlüssel, den eine Brücke in `listCalendars` weglässt oder umbenennt,
  liest in Rust still als „keine Endzone“; `check-ffi-bridges.mjs` hält ihn
  mit dem Vertrag (4a).
- Ein `UTC` am Ende neben einer Zone am Beginn kann als 43b-Marke
  zurückkommen und dann auch den Beginn leeren (L-c). Exchange gibt es als
  `UTC` zurück (F7); bei Microsoft 365 ist es ungemessen.
- Das Ziehen auf einen Tag rechnet seit 3.2 auf der Uhr des Termins
  (seit 2026-12-29 `cal_core::event_drop`); die Gerätezeit gilt nur noch für
  das Stundenraster (T13), ganztägige Termine und Einzeltermine oder
  Vorkommen ohne Zone. Eine ganze Serie ohne Zone wandert auf UTC (K6). Ein
  neuer Weg, der einen Einzeltermin oder ein Vorkommen um Tage verschiebt,
  nimmt `DropPlace::times_of`; einer, der eine ganze Serie verschiebt, zählt
  wie `DropPlace::moved_series` die gezogenen Tage auf der Uhr der Serie (K6),
  nie den Tag, auf dem eine Zeile landet.
- Die heutigen Tests halten das alte Verhalten fest (Einzeltermin ohne Zone,
  Zone nach der Wiederholung, Einzeltermin → Serie nimmt die Gerätezone); sie
  werden bewusst geändert, nie still.
- In TypeScript fällt eine Zone, die noch in `recurrence` geschrieben wird,
  dem Compiler nicht auf (strukturelle Typen; ein Objekt mit mehr Feldern
  passt); der Kern liest sie dort nicht mehr, und sie ist still weg. Jede
  Stelle, die eine Wiederholung baut, schreibt die Zone daneben
  (`savedSeries`, `tailSeriesFor`), und gelesen wird sie nur über
  `seriesZoneOf`. In Rust gilt dasselbe für JSON in Tests und Tabellen
  (`crates/cal-core/tests/fixtures/eventOccurrences.json`).
- Umgekehrt hieß `{ ...serie, recurrence: { rrule } }` bisher „ohne Zone“,
  weil die neue Wiederholung keine trug; jetzt bleibt die Zone der Serie
  stehen. Wo „ohne Zone“ gemeint ist, steht `tzid: null` daneben.
- Ebenso in Rust: Wo ein Vorkommen aus seiner Serie kopiert und nur die
  Wiederholung geleert wird (`row.recurrence = None`), geht die Zone mit. Bei
  Exchange wurde sie bis 4e eigens geleert (F1; `inherited_override_event` und
  seit 3d auch `override_event`); seit 4e ist sie gewollt (P3), ganztägig
  keine. Wo ein Vorkommen keine tragen soll, muss sie eigens geleert werden.
- Die alte Form kommt nicht nur über den Sync-Verlauf: Auch ein
  Schnappschuss, den ein Build vor 0.3.0 geschrieben hat, und ein Konflikt,
  den er aufgezeichnet hat, tragen die Zone in der Regel. Ein typisiertes
  Lesen verwirft sie still; deshalb hebt `lift_rule_zone` sie vorher auf den
  Termin (Verlauf, Schnappschuss, „Andere Fassung übernehmen“). Das Handy
  stellt seinen Navigationszustand mit ganzen Terminen wieder her (Import,
  Einladung, Verschieben); der Schlüssel wechselt mit 0.3.0, ein älterer
  Zustand wird verworfen.
- Wer die Wiederholung als Ganzes vergleicht (`JSON.stringify(recurrence)`),
  sah eine geänderte Zone bisher mit. Die Einladungsdatei vergleicht die Zone
  der Serie jetzt eigens (`invitationOffer`); mit T3, T4 und T7 auch die Zone
  eines Einzeltermins und die am Ende.
- Ein Konflikt um die Zone einer Serie sind zwei Zeilen (Beginn und Ende).
  Wer sie verschieden beantwortet, hat danach zwei Zonen an der Serie, und
  das ist erlaubt (E7): Seit 3b schreiben CalDAV und die Einladungsdatei
  beide, seit 3c-2 auch Google und Microsoft 365; die Editoren zeigen sie
  seit Stufe 2 (2a).
