# Zeitzone jedes Termins — Entwurf

Status: **Entwurf zum Absegnen (2026-12-01).** Toni hat die acht
Grundentscheidungen E1 bis E8 am 1. Dezember 2026 getroffen. Die technischen
Festlegungen T1 bis T12 sind Vorschläge; die offenen Punkte O1 bis O6 brauchen
noch Tonis Antwort. Nichts davon ist gebaut.

Grundlage ist eine Kartierung des Codes in vier Bereichen (Kern und Speicher,
Anbieter, Editoren, Entwurfsgeschichte; wf_7d0d65e6-bfc, nur lesend) auf
main 43699301. Dieses Dokument baut auf `DESIGN-series-time-zone.md` auf: was
dort für Serien entschieden ist, gilt weiter, wo hier nichts anderes steht.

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
der Serienteil schon (Risiko „Zwei Zonen-Datenbanken“ dort).

## Entscheidungen (Toni, 2026-12-01)

- **E1 — Vorgabe: die Zone des Geräts.** Ein neuer Termin mit Uhrzeit, auch
  ohne Wiederholung, bekommt die Zone des Geräts, wie neue Serien (117a) und
  wie Outlook, Google und Apple es tun. Ganztägige Termine bekommen keine
  Zone (46a). Damit ist auch die Notiz vom 21. September 2026 (damals 103/104
  im 58a-Bogen, bisher nur in Claudes Gedächtnis) entschieden und
  aufgeschrieben.
- **E2 — Ein Knopf, bei den Zeiten.** Einzeltermin und Serie haben denselben
  Knopf „Zeitzone: {Eintrag}“. Er steht direkt nach Beginn und Ende, vor der
  Wiederholung („hinter der Wiederholung ist er thematisch nicht passend, er
  sollte bei den zeitlichen Bestandteilen des Termins stehen“). Das gilt auch
  für Serien: Die Stelle aus Stufe 12 wandert nach vorn. Der Knopf springt
  nicht, wenn die Wiederholung an- oder ausgeht.
- **E3 — Genannt wird die Zone nur im Editor.** Ansichten, Agenda, Widget,
  Erinnerungen und Ansagen bleiben in Gerätezeit, wie bei Serien. Der Editor
  nennt die Zone, auch bei einer Einladung, die er nur zum Lesen öffnet, mit
  der Zeile „Auf diesem Gerät (Berlin): …“, wo die Uhren abweichen.
- **E4 — Eine Zone, die der Kalender nicht speichern kann, wird abgelehnt,**
  wie bei Serien (98a, 139a): Speichern geht erst mit einer Zone, die der
  Kalender kennt. Die Ablehnung nennt keinen Anbieter (132a).
- **E5 — Die Zone liegt am Termin, nicht in der Regel.** Heute steckt die Zone
  einer Serie in `recurrence.tzid`. Künftig hat jeder Termin mit Uhrzeit seine
  Zone selbst; die Serie liest sie dort. Eine Stelle für beide, damit beim
  Wechsel nichts verloren geht.
- **E6 — Beim Wechsel bleibt die Zone.** Ein Einzeltermin, der zur Serie wird,
  behält seine Zone; eine Serie, deren Wiederholung ausgeht, auch. Die Felder
  bleiben auf derselben Uhr.
- **E7 — Eine eigene Zone für das Ende.** Flüge beginnen oft in einer anderen
  Zone als sie enden. Neben „Zeitzone“ (am Beginn) gibt es „Zeitzone am
  Ende“, Vorgabe „wie am Beginn“.
- **E8 — In Stufen.** Erst die Zone behalten (lesen und zurückschreiben, ohne
  Bedienung, mit Live-Messungen je Anbieter, die Toni startet), dann die
  Auswahl in beiden Editoren, dann die übrigen Wege (Kopieren, Import,
  Schnell-Hinzufügen und so weiter).

## Technische Festlegungen (Vorschlag)

**T1 — Modell.** `Event` und `NewEvent` (crates/cal-core/src/types.rs) bekommen
`tzid: Option<String>` (Zone des Beginns) und `end_tzid: Option<String>` (Zone
des Endes; `None` heißt „wie am Beginn“). `EventRecurrence.tzid` entfällt; alle
Leser der Serien-Zone (rund 18 Rust- und 16 TS-Dateien, dazu der Sync-Abgleich
und der Konfliktdialog) lesen `Event.tzid`. Vor dem Release gibt es keine
Rücksicht auf alte Schnittstellen, nur Migrationen ohne Datenverlust. Beide
Felder werden immer geschrieben, auch als `null` (kein
`skip_serializing_if`): Sonst erreicht ein Entfernen der Zone die anderen
Geräte nie, weil ein fehlender Schlüssel beim Zusammenführen den alten Wert
behält.

**T2 — Was „keine Zone“ heißt.** Dieselbe Regel wie für Serien (14a, 26a,
`cal_core::series_clock_zone`): Die 18 UTC-Namen und Namen, die tzdata nicht
kennt, heißen „keine Zone“. Ein zurückgelesenes UTC gilt nicht als Absicht
(TODO): Google liefert `Etc/UTC` für alles, was Aperio bisher geschrieben hat,
Graph `UTC`, CalDAV `Z`, Exchange `Greenwich` mit Ende `tzone://Microsoft/Utc`
(43b). Ein Einzeltermin ohne Zone steht im Editor auf der Uhr des Geräts (wie
heute), eine Serie ohne Zone auf UTC (wie heute). Ganztägige Termine haben nie
eine Zone (46a); die gespeicherte Zone eines ganztägigen Exchange-Termins
bleibt trotzdem beim Anbieter unberührt (47a, 233).

**T3 — Lesen je Anbieter (Stufe 1).**
- Google: `start.timeZone`, `end.timeZone`.
- Microsoft 365 (Graph): `originalStartTimeZone`, `originalEndTimeZone`, denn
  `start.timeZone` kommt ohne `Prefer`-Kopf als UTC. Windows-, IANA- und
  eigene Zonen über die Windows-Tabelle und `zone_with_clock` (279).
- CalDAV und Datei: `DTSTART;TZID`, `DTEND;TZID`; eine Zone, die nur die
  VTIMEZONE der Datei kennt, über `zone_with_clock` (TODO „Eine Zone, die nur
  die Datei kennt“).
- Exchange: `StartTimeZone`, `EndTimeZone` (schon in `ParsedItem`), eigene
  Definitionen über 279.
- iPhone: `EKEvent.timeZone` (`nil` heißt schwebend, also keine Zone).
- Android: `EVENT_TIMEZONE`, `EVENT_END_TIMEZONE`.
- Lokale Kalender: eine Spalte (T6).

**T4 — Schreiben je Anbieter.** Jeder Schreiber schreibt `tzid` und `end_tzid`,
wo gesetzt, sonst UTC wie heute (`written_series_zone` wird zu einer Regel für
alle Termine). Exchange schreibt die Zone vor Beginn und Ende (240, sonst
verschiebt eine neue Zone die gespeicherte Uhrzeit) und beim Entfernen
ausdrücklich `UTC` (99a). CalDAV schreibt `TZID` mit `VTIMEZONE`
(`vtimezone_for`). Android hört auf, bei jedem Speichern `UTC` zu setzen (heute
ein Fehler, auch ohne dieses Vorhaben). Die Einladungsdatei schreibt
`DTSTART;TZID` mit `VTIMEZONE` auch für Einzeltermine und geänderte Vorkommen.

**T5 — Änderungen erkennen.** `EventField` (event_diff.rs) bekommt `Zone` und
`EndZone`. Sonst schreibt eine Änderung nur der Zone nichts: Der Zeitpunkt ist
gleich, `changed_fields` sieht nichts, und die Schreiber (CalDAV-Abkürzung,
Googles `keeps_slot`, Exchanges `slot_changed`) lassen alles beim Alten.

**T6 — Speicher und Sync.** Migration: `events.rrule_tzid` wird zu `tzid`
(mit Rückfüllung, die auf jedem Gerät gleich läuft), dazu `end_tzid`; der
Leser wirft die Zone nicht mehr weg, wenn es keine Regel gibt
(`combine_recurrence`); alle fünf Spaltenlisten vor `row_to_event` bekommen
die Spalten an derselben Stelle. Sync: die volle Zeile trägt beide Felder;
`upsert_event_from_sync` übernimmt sie wie gesendet (nicht `COALESCE`, sonst
lässt sich eine Zone nie entfernen). Ältere Builds würden die Zone in ihrem
Schnappschuss fallen lassen; darum sperrt die Schema-Version sie aus, wie
#130 für 0.2.0. Der Abgleich nach Uhr (Stufe 14, `canonicalize_recurrence`)
gilt für die neuen Felder, und der Konfliktdialog bekommt ihre Namen.

**T7 — Zwischenspeicher neu füllen.** Ohne das tragen alle schon gelesenen
Termine „keine Zone“, und das erste Speichern schriebe UTC über die Zone des
Anbieters. Also `CACHE_GENERATION` 11, Exchange `ITEM_PARSER`/`READ_RULE`
eins höher, Graphs Delta-Marken verworfen (neues `$select`), im selben Schritt,
in dem die Leser die Zone liefern.

**T8 — Welche Zonen ein Kalender speichert.** Die Angabe wandert von
`recurrence.time_zones` an den Kalender selbst (`time_zones`), denn sie gilt
jetzt für jeden Termin. Die Gerätekalender speichern keine Regel, aber eine
Zone je Termin: Sie werden „alle“. Exchange behält seine Liste (97a) und die
Abfrage beim Server (41a).

**T9 — Vorkommen.** Ein geändertes Vorkommen und ein herausgelöster Termin
tragen die Zone der Serie als ihre eigene (E6). Exchange-Ausnahmen teilen sich
die Zone der Serie ohnehin.

**T10 — Beim Speichern ablehnen (E4).** `zoneSaveRefusal` gilt für jeden Termin;
die Sätze verlieren das Wort „Serie“, wo es nicht um eine Regel geht. Die
Frage „Trotzdem speichern? … Die Serie steht dann auf UTC“ (22a) bleibt den
neuen Serien vorbehalten, deren Kalender die Zone des Geräts nicht kennt; ein
neuer Einzeltermin in so einem Kalender bekommt ohne Frage keine Zone (er
rutscht nicht).

**T11 — Typen.** `Event` und `NewEvent` bekommen ts-rs-Typen statt der vier
handgeschriebenen Kopien (src/api/types.ts, mobile/src/api/calendar.ts). Sonst
verliert eine Seite das Feld ohne jeden Fehler. Die vielen ausdrücklichen
`NewEvent`-Literale (Kopieren, Duplizieren, Herauslösen, Schnell-Hinzufügen,
Siri, Import) bekommen die Felder ausdrücklich; Rust erzwingt das, TS durch
die erzeugten Typen.

**T12 — Wörter.** „Zeitzone der Serie“ wird „Zeitzone“; dazu „Zeitzone am
Ende“. Die Ansagen bei Wahl, Wechsel und Ablehnung bekommen Fassungen ohne
„Serie“, wo es um einen Einzeltermin geht. Die Hilfe („Zeitzone einer Serie“,
de und en) wird „Zeitzone eines Termins“.

## Die Bedienung (Stufe 2)

- **Wo:** „Zeitzone: {Eintrag}“ und „Zeitzone am Ende: {Eintrag}“ direkt nach
  dem Ende, für jeden Termin mit Uhrzeit (E2, E7). Nicht bei ganztägigen
  Terminen, nicht bei gesperrten Einladungen (dort ein Lesefeld mit der Zone).
- **Wann sichtbar:** neuer Termin, gespeicherter Einzeltermin, ganze Serie.
  „Dieses und alle folgenden“ zeigt die Zone weiter nur als Hinweis (21a).
  „Nur dieser Termin“: siehe O2.
- **Liste:** dieselbe wie für Serien (118a bis 131a: Regelgruppen, Städte,
  Suche, „Aktuell“, „Dieses Gerät“), mit den Versätzen am Beginn des Termins.
  Für Einzeltermine ersetzt O1 die Zeile „UTC“.
- **Wählen:** Ein neuer Termin behält die getippten Uhrzeiten auf der neuen
  Uhr; ein gespeicherter behält seinen Zeitpunkt (wie bei Serien, „Die Zone
  wechseln“). Eine Lücke (Zeitumstellung) wird abgelehnt, eine doppelte Stunde
  nimmt die frühere Lesart (100a). Die Wochentag-Frage (138a) gibt es nur bei
  Serien.
- **Felder:** „Beginn (New York)“, „Ende (New York)“ und „Auf diesem Gerät
  (Berlin): …“, wo die Uhren abweichen; mit eigener Endzone steht beim Ende
  deren Stadt.
- **Wiederholung an und aus:** Die Felder bleiben auf ihrer Uhr (E6). Die
  heutige Ansage „Keine Wiederholung. Die Zeiten stehen jetzt auf der Uhr
  dieses Geräts“ entfällt.
- **Kalender wechseln:** wie bei Serien (139a): Die gewählte Zone bleibt;
  speichert der neue Kalender sie nicht, lehnt das Speichern ab (E4).

## Stufenplan

1. **Zone behalten, ohne Bedienung** (E8): T1 bis T9 und T11. Die Editoren
   reichen die Zone nur durch; Serien lesen sie am Termin. Danach
   Live-Messungen bei iCloud, Exchange und Microsoft 365 (Google, sobald ein
   Konto da ist), die Toni startet:
   - Behält jeder Anbieter eine geschriebene Zone, und welchen Namen liefert er
     zurück (Graph: Windows- oder IANA-Name?)?
   - Bleibt die Zone eines in Outlook, Google oder Apple angelegten Termins nach
     einem Speichern aus Aperio erhalten?
   - Exchange: Ein Einzeltermin, der eine Zone bekommt, bleibt zum selben
     Zeitpunkt (240).
   - Was zeigen die Einladungsmails der Anbieter und die Einladungsdatei beim
     Empfänger?
2. **Auswahl in beiden Editoren** (E1, E2, E4, E6, E7; T10, T12), Desktop und
   Handy im selben PR, Regeln in `shared` und im Kern.
3. **Die übrigen Wege:** Schnell-Hinzufügen, Siri und Magic Tap (Vorgabe E1),
   Ziehen in den Ansichten, Kopieren, Duplizieren, Verschieben, Import,
   Mitziehen bei Gruppen (O3), die Einladung zum Lesen (E3).

## Offene Punkte (brauchen Toni)

- **O1 — „Keine Zone“ in der Liste eines Einzeltermins.** Weil ein
  zurückgelesenes UTC keine Absicht ist (T2), würde ein gewähltes „UTC“ beim
  nächsten Öffnen als „keine Zone“ auf der Uhr des Geräts stehen. Vorschlag:
  Bei Einzelterminen heißt die Zeile „Keine eigene Zeitzone (Uhr dieses
  Geräts)“ statt „UTC“; bei Serien bleibt „UTC (ohne Sommerzeit)“.
- **O2 — „Nur dieser Termin“.** Zeigt der Editor die Zone der Serie als
  Hinweis (Vorschlag; Exchange speichert für ein Vorkommen keine eigene), oder
  darf ein Vorkommen eine eigene Zone bekommen (CalDAV und Google könnten es)?
- **O3 — Mitziehen bei Gruppen.** Zieht die Zone eines Einzeltermins bei den
  Kopien mit wie Titel und Zeit (Vorschlag), oder bleibt Zonen-Mitziehen den
  Serien vorbehalten (23b, 146a)?
- **O4 — Ziehen über eine Zeitumstellung.** Ein Termin auf New-York-Uhr wird
  in der Ansicht um einen Tag verschoben: um einen Tag auf seiner eigenen Uhr
  (Vorschlag, die Uhrzeit dort bleibt) oder auf der des Geräts?
- **O5 — Nur die Zone einer Besprechung geändert.** Der Zeitpunkt bleibt, aber
  die Anbieter schicken den Gästen eine Aktualisierung. Wie jede andere
  Änderung behandeln (Vorschlag: der übliche Weg mit „Teilnehmer
  benachrichtigen“) oder eigens fragen?
- **O6 — Eine Endzone bei Serien.** Darf auch eine Serie eine eigene Endzone
  haben (Vorschlag: ja, es ist nur die Uhr des Endes; die Dauer bleibt), oder
  gibt es „Zeitzone am Ende“ nur bei Einzelterminen?

## Fallen, die still etwas kaputt machen würden

- Ein fehlender Zwischenspeicher-Neubau (T7) schreibt UTC über fremde Zonen.
- Ohne `EventField::Zone` (T5) geht eine reine Zonenänderung verloren.
- `skip_serializing_if` oder `COALESCE` beim Sync (T1, T6) machen eine
  entfernte Zone unentfernbar.
- Eine vergessene Spaltenliste vor `row_to_event` liefert falsche Werte ohne
  Compilerfehler.
- `{kind:'series', tzid:null}`, `defaultSeriesZone(...) === null` und
  `ZonePick.zone === null` heißen heute UTC; für einen Einzeltermin ohne Zone
  muss es die Uhr des Geräts bleiben (T2).
- Ausdrückliche `NewEvent`-Literale lassen ein neues Feld fallen (T11).
- Graphs `start.timeZone` ist immer UTC (T3).
- Exchange verschiebt einen Termin, wenn die neue Zone nach Beginn und Ende
  kommt (T4).
- Die Entscheidungsnummern 101 bis 106 gibt es doppelt (58a-Bogen vom
  21.09. und `DESIGN-series-time-zone.md` 101b bis 106a). Dieses Dokument
  zählt darum E, T und O.
