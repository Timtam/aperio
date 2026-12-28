# Einladungen als Datei verschicken

Stand: gebaut (#216, 2026-11-29); Entwurf vom 2026-11-28.

## Anlass

Lädt Toni über iCloud ein, verschickt iCloud die Einladungsmails selbst, und
zwar in der Sprache seines iCloud-Kontos: Deutsch. Für internationale Termine
passt das nicht, und kein Anbieter lässt die Sprache pro Einladung wählen.
Exchange, Google und Microsoft 365 nehmen ebenfalls die Sprache des
Organisators.

Eine Einladung als Datei umgeht das. Eine iCalendar-Einladung
(`METHOD:REQUEST`, RFC 5546) ist sprachneutral: Die Knöpfe zum Zusagen und
Absagen zeigt das Mailprogramm des Empfängers in dessen Sprache. Den
Begleittext schreibt Toni selbst. Der Weg heißt iMIP (RFC 6047), und jedes
verbreitete Mailprogramm versteht ihn.

## Entscheidungen (Toni, 2026-11-28)

- **E1, pro Termin:** Im Editor eines Termins mit Teilnehmern wählt Toni, wer
  einlädt: der Anbieter („Einladung durch iCloud“) oder er selbst
  („Einladung selbst verschicken“). Vorbelegt ist, was er zuletzt in diesem
  Kalender gewählt hat.
- **E2, Desktop:** Aperio übergibt die Einladung an das Standard-Mailprogramm,
  als neue Mail mit den Teilnehmern als Empfängern, dem Titel als Betreff und
  der Datei als Anhang. Geht das nicht, speichert Aperio die Datei und sagt,
  wo sie liegt. Auf dem Handy öffnet Aperio eine neue Mail auf dieselbe Art;
  wo das nicht geht, das Teilen-Menü.
- **E3, Begleittext:** Toni schreibt ihn selbst im Mailprogramm. Aperio füllt
  nur Empfänger, Betreff und Anhang.
- **E4, Antworten:** Zu- und Absagen kommen als Mail mit einer Antwort-Datei
  (`METHOD:REPLY`). Toni öffnet sie mit Aperio wie beim Import, und Aperio
  trägt die Antwort beim Teilnehmer ein.

## Ablauf

### Anlegen

1. Toni legt einen Termin mit Teilnehmern an und wählt „Einladung selbst
   verschicken“.
2. Aperio speichert den Termin so, dass der Anbieter niemanden einlädt
   (siehe „Anbieter“): bei iCloud mit den Teilnehmern, aber ohne
   Organisator-Zeile (M1).
3. Nach dem Speichern bietet Aperio „Einladung verschicken“ an. Das erzeugt die
   Datei und öffnet die Mail (E2).

Die Einladung trägt die UID des gespeicherten Termins. Nur so ordnen die
Kalender der Empfänger spätere Aktualisierungen und Absagen demselben Termin
zu, und nur so findet Aperio den Termin zu einer Antwort wieder.

### Ändern und Absagen

- **Aktualisierung:** Ändert Toni Zeit, Ort, Titel, Beschreibung,
  Wiederholung oder Teilnehmer eines solchen Termins, bietet Aperio nach dem
  Speichern „Aktualisierung verschicken“ an: dieselbe UID, eine höhere
  `SEQUENCE`.
- **Entfernte Teilnehmer** bekommen eine eigene Absage (`METHOD:CANCEL`, nur an
  sie).
- **Löschen:** Aperio bietet „Absage verschicken“ an (`METHOD:CANCEL`,
  `STATUS:CANCELLED`), bevor der Termin weg ist; die Datei braucht seine Daten.
- **Ein Vorkommen** einer Serie ändern oder absagen: eine Datei mit
  `RECURRENCE-ID` für dieses Vorkommen.

**`SEQUENCE` ohne Zähler:** Die Datei nimmt die Minuten seit dem
1. Januar 2026, in UTC. Die Zahl wächst mit jeder späteren Aktualisierung, auf
jedem Gerät, ohne dass ein Zähler gespeichert oder abgeglichen werden muss.
Sie bleibt weit unter der Grenze, die manche Kalender für eine Ganzzahl
annehmen (2³¹). Abweichende Uhren zweier Geräte um wenige Minuten schaden
nur, wenn zwei Aktualisierungen innerhalb dieser Minuten von verschiedenen
Geräten kommen.

### Antworten (E4)

Der vorhandene Import (DESIGN-file-import.md) erkennt `METHOD:REPLY`:

1. Er sucht in Tonis Kalendern den Termin mit der UID der Antwort.
2. Findet er ihn, trägt er den Status des antwortenden Teilnehmers ein
   (zugesagt, abgesagt, vorläufig) und sagt es: „Zusage von … eingetragen“.
3. Findet er keinen, oder antwortet jemand, der nicht eingeladen ist, sagt er
   das und ändert nichts.

Wo der Anbieter eine vom Organisator gesetzte Antwort nicht behält
(Exchange) oder es ungemessen ist (Google), hält Aperio sie selbst; siehe
Stufe 6. Lädt der Anbieter selbst ein, trägt er die Antworten auch selbst
ein; dann sagt Aperio das und ändert nichts.

## Anbieter

| Kalender | Wie der Anbieter still bleibt | Gemessen |
|---|---|---|
| iCloud, CalDAV | Termin mit `ATTENDEE`-Zeilen, aber ohne `ORGANIZER` | Ja, M1: still beim Anlegen, Verschieben und Löschen. `SCHEDULE-AGENT=CLIENT` wirkt bei eigenen Terminen nicht |
| Exchange | Anlegen, Ändern und Löschen mit `SendToNone`; Aperios Markierung als erweiterte Eigenschaft | Ja, E10-Messung: still bei allem, Markierung bleibt |
| Google | `sendUpdates=none`; Aperios private Markierung `aperioInvitesByFile` | Nur laut Doku |
| Microsoft 365 | Graph kennt laut Doku keinen Schalter dafür; Einladungen gehen immer raus | Ungemessen; Wahl vorerst nicht angeboten |
| Lokal | Verschickt nie etwas | Nur „selbst verschicken“ |

Ob ein Kalender die Wahl anbietet, meldet der Adapter als Fähigkeit. Der Kern
fragt keine Anbieternamen ab.

Liest Aperio einen Termin zurück, verrät `Event::invites_by_file`, dass er
selbst eingeladen wird. Daraus belegt der Editor die Wahl beim nächsten
Öffnen vor, und daran erkennt Aperio, wann eine Aktualisierung anzubieten ist.
`scheduling_silenced` bleibt davon getrennt: Es heißt „niemand erfährt etwas“,
ein selbst eingeladener Termin bekommt dagegen Aperios eigene Aktualisierung
oder Absage (Stufe 7). Die Oberflächen behandeln ihn darum als eigenen Fall.

## Datei

Geschrieben vom vorhandenen `ical-mapping`
(`invitation_request` legt heute schon eine Anfrage an):

- `METHOD:REQUEST` oder `METHOD:CANCEL`.
- `ORGANIZER`: die Adresse des Kontos (wie `calendar_current_user_email`).
  An sie gehen die Antworten.
- Je Teilnehmer eine `ATTENDEE`-Zeile mit `RSVP=TRUE` und
  `PARTSTAT=NEEDS-ACTION`. In der Datei selbst steht kein `SCHEDULE-AGENT`:
  Das ist eine Anweisung an Tonis eigenen Server, nicht an die Empfänger.
- UID, `SEQUENCE`, `DTSTAMP`, Serie mit Ausnahmen und `VTIMEZONE` wie beim
  Speichern.
- Keine privaten Erinnerungen und keine Signatur. Erinnerungen der Empfänger
  sind deren Sache.
- Dateiname: `invite.ics` (`cancel.ics` bei einer Absage). Typ
  `text/calendar; method=REQUEST`, damit Mailprogramme die Einladung erkennen.

## Plattformen

- **Windows:** Übergabe per Simple MAPI (`MAPISendMailW`) an das
  Standard-Mailprogramm. eM Client und Outlook nehmen sie an. Ohne
  MAPI-Programm: Datei speichern.
- **macOS:** eine neue Mail in Mail.app mit Anhang. Der genaue Weg wird beim
  Bau gemessen.
- **iOS und Android:** Mail-Verfasser des Systems mit Empfängern, Betreff und
  Anhang (`expo-mail-composer`). Ohne eingerichtetes Mailkonto: das
  Teilen-Menü mit der Datei.

## Gemessen: M1, iCloud (2026-11-28)

Messprogramm `icloud-invite` in `C:\scripts\aperio-livetest`. Eingeladen
waren Tonis Exchange-Adresse und eine Adresse unter `.invalid`. Gelesen hat
Claude die Mails im Exchange-Postfach über eM Client.

| Fall | Gespeichert | Mails von iCloud |
|---|---|---|
| K: eigener Termin, ohne Hinweis | `ORGANIZER` wird zur Principal-URL mit `EMAIL=`; `SCHEDULE-STATUS=1.1` an den Teilnehmern | Einladung und Aktualisierung, deutsch |
| S1: `SCHEDULE-AGENT=CLIENT` an jedem Teilnehmer | Parameter bleibt, trotzdem `SCHEDULE-STATUS=1.1` | Einladung und Aktualisierung |
| S2: dazu am Organisator | wie S1 | Einladung und Aktualisierung |
| S3: Teilnehmer, keine `ORGANIZER`-Zeile | unverändert, kein `SCHEDULE-STATUS` | keine |
| S4: fremder Organisator unter `.invalid` | unverändert, kein `SCHEDULE-STATUS` | keine |

Weitere Befunde:

- **iPhone:** S3 erscheint als gewöhnlicher Termin mit beiden Teilnehmern,
  ohne Knöpfe zum Zusagen und Absagen. Bei S4 steht unter Organisator nur
  „Organisator“, ohne Namen und ohne Adresse.
- **Antwortstatus:** Einen vom Organisator gesetzten `PARTSTAT=ACCEPTED` (S1)
  übernimmt iCloud ohne Mail und erhöht dabei selbst die `SEQUENCE`
  (1 auf 2).
- **Löschen:** Nach dem Löschen per CalDAV kam auch für K binnen gut zwei
  Minuten keine Absage. Ob iCloud bei einem gelöschten eigenen Termin
  überhaupt absagt, ist offen. Das betrifft auch Aperios heutiges Löschen
  von iCloud-Terminen mit Teilnehmern (TODO).

## Gemessen: Exchange (2026-11-28)

Messprogramm `ews-invite` in `C:\scripts\aperio-livetest`. Das Programm prüfte selbst
„Gesendete Elemente“ und die Rückläufer einer Adresse unter `.invalid` im
Posteingang.

| Fall | Anlegen | Verschieben | Löschen |
|---|---|---|---|
| K: `SendToAllAndSaveCopy` | Einladung gesendet, Rückläufer | Aktualisierung, Rückläufer | Absage, Rückläufer |
| X1: `SendToNone`, mit Markierung | nichts | nichts | nichts |

- X1 speichert Exchange als gewöhnlichen Termin mit Teilnehmern
  (`IsMeeting` false, `MeetingRequestWasSent` false), mit UID.
- Aperios Markierung, eine erweiterte Eigenschaft
  (`AperioInvitesByFile`, Eigenschaftensatz
  `{5A7B1C2E-9D4F-4E1A-8B3C-6F2D0E9A1B47}`), bleibt erhalten.
- Eine vom Organisator gesetzte Antwort (`ResponseType` `Accept`) übernimmt
  Exchange nicht; sie bleibt `Unknown`. Antworten (E4) auf Exchange-Terminen
  hält darum Aperio selbst.

**Folgerung (E8):** Lädt Toni selbst ein, speichert Aperio den Termin bei
iCloud mit den Teilnehmern, aber ohne `ORGANIZER`-Zeile. iCloud verschickt
dann nichts, und das iPhone zeigt die Teilnehmer. Den Organisator nennt nur
die Einladungsdatei. `SCHEDULE-AGENT` braucht es dafür nicht.

## Stufen

1. ~~M1 messen~~ (erledigt, siehe oben).
2. **Kern:** Einladungs- und Absage-Datei aus einem gespeicherten Termin
   (`ical-mapping`), `SEQUENCE`-Regel, Tests. Gebaut:
   `ical_mapping::invitation_file::{invitation_file, invitation_sequence}`.
3. **Editor und Anbieter:** die Wahl (E1), still speichern je Adapter,
   Fähigkeit im Manifest, Desktop und Handy.
   - 3a gebaut: `Event::invites_by_file`, `NewEvent::invites_by_file`,
     `Calendar::invites_by_file`; CalDAV liest Teilnehmer ohne Organisator
     als „selbst eingeladen“ und schreibt sie so; lokale Kalender bieten es
     immer an; ein Kalenderwechsel nimmt die Wahl mit.
   - 3b gebaut: Exchange schreibt so einen Termin immer mit `SendToNone`
     (Anlegen, Ändern, Serien mit gelöschten Vorkommen, Herauslösen eines
     Vorkommens) und setzt Aperios Markierung `AperioInvitesByFile` (Boolean,
     in Aperios eigenem Eigenschaften-Satz). Die Detail-Abfrage liest sie mit
     (`ITEM_PARSER` 8); selbst eingeladen heißt: Markierung und mindestens ein
     Gast. Eine Änderung setzt oder entfernt die Markierung nur, wenn die
     Wahl sich gegenüber dem gelesenen Stand ändert, und nie an einem
     einzelnen Vorkommen: Die Serie trägt sie.
   - 3c gebaut: Google schreibt so einen Termin mit `sendUpdates=none`
     (Anlegen, Ändern, Serien in Schritten) und setzt die private
     Eigenschaft `aperioInvitesByFile`. Eine Änderung eines Termins mit
     Gästen schreibt die Wahl immer mit („true“ oder „false“), eine, die den
     letzten Gast entfernt, „false“; ein einzelnes Vorkommen bleibt
     unberührt.
   - 3d gebaut: Desktop und Handy zeigen unter den Teilnehmern zwei
     Optionsfelder, „Einladung durch {Anbieter}“ und „Einladung selbst
     verschicken“ (`@aperio/shared`: `invitationWay`). Exchange und Google
     nennen sich jetzt selbst (`notifier_name`), iCloud tat es schon. Die
     letzte Wahl je Kalender liegt in `calendar.<id>.invitationWay` und
     synchronisiert über das `calendar.`-Präfix. Mit „selbst verschicken“
     verschwindet „Teilnehmer benachrichtigen“, und der Hinweis heißt
     `'byFile'`: Der Anbieter wird um nichts gebeten, auch nicht beim
     Löschen. Kopieren und Teilen tragen den Wert mit, weil sie den Termin
     ausbreiten.
   - Zuerst stand die Wahl nach dem ersten Speichern mit Gästen fest; Toni
     wollte sie überall umstellbar. Wie, steht unter „Nachträglich
     umstellen“.
4. **Versand Desktop:** MAPI, Datei als Rückfall. Gebaut:
   - `host_core::invitation_mail` baut Empfänger (nur Einträge mit „@“),
     Dateiname (`invite.ics`/`cancel.ics`), Typ und Datei; beide Hosts
     nutzen ihn.
   - Beim Anlegen eines Termins „selbst verschicken“ kommt die UID vom
     Adapter (Exchange, CalDAV, lokal vergeben sie, Google nennt seine
     eigene). In einem Kalender ohne den Weg streicht der Host die Wahl
     (`calendar_facts::guard_invitations`).
   - Desktop: Befehl `send_invitation_mail`, `MAPISendMailW` zur Laufzeit
     aus `MAPI32.DLL` (eigener Thread, STA). Ohne Mailprogramm: Datei in
     „Downloads“, benannt nach dem Titel, nie über eine vorhandene; die
     Meldung nennt den Pfad. macOS und Linux speichern vorerst immer.
   - Dialog „Einladung verschicken“ (E11): nach dem Anlegen und nach einer
     Änderung, die die Gäste sehen („Aktualisierung verschicken“), dazu der
     Knopf im Editor und der Eintrag im Kontextmenü. „Antworten an“ ist das
     Titelfeld-Bauteil mit eigenen Sätzen; bekannte Adressen sind die der
     Konten und die früher benutzten (`invitations.replyAddresses`,
     synchronisiert). Ein Vorkommen lädt zur ganzen Serie ein.
   - „Antworten an“ je Kalender in den Kalender-Einstellungen
     (`calendar.<id>.replyTo`), leer heißt Adresse des Kontos.
   - Noch nicht: Angebot nach dem Ändern eines einzelnen Vorkommens oder
     eines Teils einer Serie (Stufe 7).
5. **Versand Handy:** Mail-Verfasser, Teilen als Rückfall. Gebaut:
   - cal-ffi `invitation_mail_json` schreibt die Dateien wie der Desktop
     (`series_for_invitation`, `invitation_mails`), jede in einen eigenen Ordner
     unter dem Cache-Ordner der App (`invitation_folder`, gemeinsam mit dem
     Desktop: Ordner älter als eine Woche gehen). Den Ordner nennt das native
     Modul (Android `cacheDir`, iOS `cachesDirectory`); dort holt
     `expo-mail-composer` den Anhang ab. Fehler tragen die Codes des
     Desktops.
   - Bildschirm „Einladung verschicken“ (`SendInvitationModal`), der Zwilling
     des Desktop-Dialogs: Frage, Hinweis, „Antworten an“ als Textfeld mit den
     bekannten Adressen darunter (E9), „Verschicken“ in der Kopfzeile (seit
     Expo SDK 58 wie in den Editoren: unten erreichte VoiceOver es bei offener
     Tastatur nicht) und „Später“ unten. Ohne
     Mailkonto bietet das Teilen-Menü die Datei an: iOS über das eigene von
     React Native, Android über `expo-sharing` (Toni, 2026-11-29). Erst wo
     beides fehlt, sagt der Bildschirm, dass kein Mailprogramm da ist.
   - Nach dem Speichern bleibt es beim Bildschirm, wie am Desktop, ohne
     vorgeschaltetes System-Pop-up (Toni, 2026-11-29).
   - Nach dem Speichern nimmt der Bildschirm den Platz des Editors ein, nach
     einer Gruppen-Frage erst, wenn diese geschlossen wird. Dazu der Knopf im
     Editor (ein geändertes Formular wird erst gespeichert) und die Aktion
     „Einladung verschicken …“ an der Terminzeile in Tag und Agenda.
   - „Antworten an“ je Kalender in den Kalender-Einstellungen des Handys.
6. **Antworten:** Import erkennt `METHOD:REPLY` (E4). Gebaut (Nachtauftrag
   2026-11-29, Entscheidungen meine, im Bericht genannt):
   - Der iCal-Leser macht aus jeder Gastzeile mit Antwort einer Antwortdatei
     eine `InvitationReply` (UID, Vorkommen aus `RECURRENCE-ID`, Adresse,
     Name, Status, Titel). `COUNTER`, `DECLINECOUNTER`, `REFRESH` und eine
     Antwort ohne Zu- oder Absage bleiben „nicht übernommen“, wie bisher.
   - `host_core::invitation_reply` sucht den Termin per UID im Cache aller
     Konten (`json_extract` auf `ical_uid`) und in den lokalen Kalendern. Von
     mehreren Zeilen zählt der Serienkopf vor einem Vorkommen, ein selbst
     eingeladener Termin vor einem anderen. Nur was der Cache hält: Ein
     Termin außerhalb jedes geladenen Zeitraums wird nicht gefunden (TODO).
   - Lädt der Anbieter selbst ein, ändert Aperio nichts und sagt es. Ist der
     Antwortende kein Gast des Termins, ebenso.
   - Neue Adapter-Methode `record_guest_answer` (Plugin-Slot 17): CalDAV
     setzt den `PARTSTAT` am Gast, roh im gespeicherten Text, unter dem
     gelesenen ETag; für den ganzen Termin in Kopf und allen geänderten
     Vorkommen, für ein Vorkommen nur in dessen eigenem Block. Fehlt der
     Block oder der Gast, schreibt es nichts und meldet `false`.
   - Sonst (Exchange, Google, lokal, oder `false`) hält Aperio die Antwort in
     synchronisierten Einstellungen, eine je Termin, Gast und Vorkommen
     (`invitations.replies.<uid>.<adresse>.<slot>`, jeder Teil hex-kodiert):
     die zuletzt gegebene Antwort (siehe „Reihenfolge der Antworten“). Eine
     Liste je Termin hätte zwei Geräte, die vor dem Abgleich je eine andere
     Antwort eintragen, eine davon verlieren lassen (Prüfrunde 6). Behält
     der Anbieter später eine Antwort desselben Gastes, ersetzt ein Vermerk
     ohne Anzeige Aperios Antwort (auch auf den anderen Geräten), sonst
     würde sie die des Anbieters verdecken.
   - „Antworten der Gäste“ im Editor (Desktop eine fokussierbare Notiz, Handy
     ein Lesefeld, beide ein Halt): je Gast zuerst Aperios Antwort für das
     Vorkommen, dann für den ganzen Termin, dann die Zeile des Anbieters,
     sonst „noch keine Antwort“. Aperios Antwort für den ganzen Termin zählt
     nicht für ein Vorkommen, dessen Antwort der Anbieter behält und die
     nicht vor ihr gegeben wurde. Die Regel lebt im Kern
     (`guest_answers`), die Oberflächen fragen über
     `invitation_guest_answers`.
   - Import am Desktop (Dialog) und am Handy (Hinweis bzw. System-Pop-up):
     je Antwort ein Satz, „Zusage von … eingetragen: …“, oder warum nicht.
     Nahm der Anbieter eine Antwort nicht an (abgelehnt, ausgelastet, Antwort
     verloren), reist sein Fehler als Objekt (`ReplyResult::ProviderFailed`,
     Stufe 2-3e der ausstehenden Änderungen), und der Satz nennt den Grund in
     Worten, bei Auslastung mit „Versuche es später noch einmal.“; vorher
     stand dort der Protokolltext des Fehlers („access denied:
     provider-busy: http-429 wait=30“). Eine verlorene Antwort kann trotzdem
     angekommen sein: der Kalender wird so oder so neu gelesen, und die Datei
     noch einmal zu öffnen schadet nicht. Scheitert das Eintragen in Aperio,
     nennt der Satz den Fehler des Speichers, noch auf Englisch (`Failed`;
     TODO B14). Jeder dieser Sätze endet mit einem Punkt.
7. **Aktualisieren und Absagen.** Gebaut (Nachtauftrag 2026-11-29,
   Entscheidungen meine, im Bericht genannt):
   - **Entfernte Gäste:** Nimmt ein Speichern einem selbst eingeladenen
     Termin Gäste weg (nach Adresse), bietet der Editor zuerst eine Absage nur
     an sie an (`METHOD:CANCEL`, die Datei nennt nur sie), danach die
     Aktualisierung an die übrigen (`sendsAfterSave`). Auch wenn der letzte
     Gast geht. Ein Gast, der nur aus einem Vorkommen entfernt wird, bekommt
     seit 2026-11-30 die Absage dieses Vorkommens und eine eigene Fassung der
     Serie ohne es: siehe „Restlücken (2026-11-30)“.
   - **Löschen:** Jedes Löschen, das der Nutzer auslöst (Editor,
     Kontextmenüs der Ansichten, Termin-Chip, „dieses und alle folgenden“,
     am Handy `confirmDeleteEvent`), liest einen selbst eingeladenen Termin
     vorher und bietet nach dem Löschen „Absage verschicken“ an
     (`deleteEventByUser`). Erst löschen, dann fragen: Das Löschen ist die
     Handlung, die der Nutzer bestätigt hat; die Absage wird aus der vorher
     gelesenen Zeile gemacht, denn danach gibt es weder Cache noch Anbieter
     mehr. Eine Absage liest darum auch keine Serie mehr
     (`rows_for_invitation`). Die geänderten Vorkommen liest die Oberfläche
     vorher wie der Versand und gibt sie als `gone` mit; deren eigene Gäste
     bekommen die Absage ihres Vorkommens (siehe „Restlücken (2026-11-30)“).
     „Nicht verschicken“ lässt es.
   - **Ein Vorkommen** ändern, oder „dieses und alle folgenden“ löschen:
     Aperio bietet die Aktualisierung der ganzen Serie an. Ihre Datei trägt
     das geänderte Vorkommen als eigenen Block mit `RECURRENCE-ID` und ein
     gelöschtes als `EXDATE`, die Kalender der Gäste ersetzen die Serie
     damit. **Ein Vorkommen löschen** bietet seit 2026-11-29 die Absage nur
     dieses Vorkommens an, und Gäste nur einzelner Vorkommen bekommen eigene
     Dateien: siehe „Dateien für einzelne Vorkommen“.
   - Nicht gebaut (TODO): „dieses und alle folgende ändern“, das die Serie
     teilt (der neue Teil ist ein neuer Termin mit neuer UID und bräuchte eine
     Einladung, der alte eine Aktualisierung), ein Vorkommen, das Exchange
     als eigenen Termin herauslöst, und das Verschieben einzelner Vorkommen
     per Ziehen.

## Offen

- **Antwortstatus bei S3-Terminen:** Gemessen ist das Setzen nur an S1, mit
  Organisator. Ohne Organisator-Zeile ist es noch ungemessen.

- **Google, ungemessen:** Ob ein Gast mit Google-Konto den Termin trotz
  `sendUpdates=none` in seinem Kalender sieht (ohne Mail), ob ein PATCH der
  privaten Eigenschaft andere private Schlüssel stehen lässt, und ob ein
  geändertes Vorkommen die Markierung der Serie mitbringt.

## Nachträglich umstellen (Toni, 2026-11-28: überall umstellbar)

Gemessen mit `icloud-invite`, Runden 3 und 4:

- **iCloud → selbst:** Entfernt Aperio die `ORGANIZER`-Zeile, schickt iCloud
  den Gästen sofort eine deutsche Absage. Kein getesteter Weg blieb still:
  auch nicht mit `SCHEDULE-AGENT=CLIENT` an den Gästen, auch nicht Löschen
  und Neuanlegen mit derselben UID (das Löschen allein sagt ab). Aperio stellt
  trotzdem um, fragt aber vorher mit Ja/Nein (`switchConfirmation`; Toni:
  eine Frage statt eines Satzes, den man überliest). Danach bietet Aperio die
  Einladung als Datei an, die die Gäste neu einlädt.
- **selbst → iCloud:** Die `ORGANIZER`-Zeile über vorhandene Zeilen zu setzen
  lädt niemanden ein (erst die nächste Änderung bringt eine
  „aktualisiert“-Mail). Erst die Gäste entfernen und dann mit Organisator
  wieder setzen, in zwei Schreibvorgängen, bringt eine echte Einladung (W1);
  so schreibt der CalDAV-Adapter (`BlockPlan::clear_first`). Scheitert der
  zweite Schreibvorgang, schreibt er den alten Stand zurück.
- **Exchange und Google** stellen ohne Rückfrage um: Die Markierung wechselt,
  und der Anbieter lädt beim Weg zurück selbst ein.
- Ein einzelnes Vorkommen behält den Weg der Serie (`occurrenceWays`); die
  Optionsfelder zeigen immer den Weg, der gilt, darum entfällt der Satz
  „verschickst du selbst als Datei“.

## Prüfrunde 1 (2026-11-28)

17 Funde bestätigt, 4 widerlegt; alle behoben:

- Ein Termin „selbst verschicken“ bittet den Anbieter nie um etwas, auch
  nicht, wenn sein letzter Gast geht: Die Editoren speichern ihn weiter als
  „Datei“ (`savesInvitesByFile` mit dem Original), und `guard_update` im Kern
  nimmt `send_invitations` zurück. Der erste Teil einer geteilten Serie
  behält den Weg der Serie.
- Ein gespeicherter Weg gilt auch, wo der Kalender nur einen anderen
  anbietet (`invitationWayNow`). Ein einzelnes Vorkommen einer Serie, die
  nicht per Datei einlädt, bekommt nur den Weg des Anbieters.
- Die UID vergibt der Adapter: Exchange und der lokale Kalender beim
  Anlegen eines solchen Termins, der lokale auch beim ersten Gast; CalDAV
  und Google haben ohnehin eine. Ein Verschieben in ein anderes Konto
  behält die UID.
- CalDAV: Ein eigener Block mit `ORGANIZER`, aber ohne Gäste, verliert die
  Zeile, wenn die ersten Gäste per Datei kommen (`PeopleChange::Unorganized`).
- Exchange liest die Markierung, wie sie gespeichert ist; eine Änderung
  vergleicht mit ihr.
- Abonnierte Kalender sind nie „selbst eingeladen“; verschickt wird nur aus
  Kalendern, die den Weg anbieten und beschreibbar sind.
- Eine Serien-Einladung nimmt geänderte Vorkommen mit (`RECURRENCE-ID`,
  abgesagte als `EXDATE`).
- Der Knopf im Editor verlangt erst das Speichern; der Versand-Dialog
  schließt nichts mehr, wenn das Mailprogramm erst nach dem Verlassen
  antwortet; nach der Gruppen-Frage folgt die Einladungs-Frage; Kopieren,
  Duplizieren und Übernehmen behalten den Weg (`inviteWayOf`).
- Gerätenamen wie „CON“ werden nie Dateinamen. Das Handy sagt nach dem
  Speichern, dass die Einladung vorerst am Desktop verschickt wird.

## Prüfrunde 2 (2026-11-28)

12 Funde bestätigt, weniger als in Runde 1. Behoben:

- CalDAV, Umstellen einer Serie: Jedes geänderte Vorkommen behält seine
  eigenen Gäste; wen der Editor entfernt, der verschwindet auch dort
  (`PeopleChange::Invite` und `Unorganized` tragen `removed`). Würde der Weg
  zur Datei den eigenen Gästen eines Vorkommens absagen, obwohl die Serie
  selbst keine hat, lehnt der Adapter ab.
- CalDAV, zwei Schreibvorgänge: Scheitert einer, liest der Adapter den
  Stand neu und schreibt die Gäste zurück, falls sie fehlen.
- Ein Vorkommen einer Serie, die per Datei einlädt, gilt beim Lesen auch als
  „per Datei“ und wird so geschrieben; ein Schreiben, das dort einladen
  würde, lehnt der Adapter ab.
- Exchange: Ein Einzeltermin, der ohne gelesene Kopie geschrieben wird,
  verliert die Markierung, falls sie da ist.
- Die Einladung einer Serie liest Serie und Vorkommen über die Kennung, die
  der Zwischenspeicher jetzt hat (Exchange ändert sie bei jedem Speichern),
  mit `series_rows`. Ein Lesefehler bricht ab, statt jedes verschobene
  Vorkommen als gelöscht zu schicken.
- Eine Wahl, vor der Aperio fragen musste, gilt nur in dem Kalender, in dem
  sie fiel. Gemerkt (E6) wird nur ein Weg, den Toni gewählt hat.
- Der erste Teil einer geteilten Serie sagt seinen Gästen auf dem Weg der
  Serie, dass sie früher endet.

- **Google-Serien außerhalb des Zwischenspeichers** (Toni: vor dem Versand
  nachladen): Hält der Zwischenspeicher nur ein Fenster des Kalenders
  (Google: etwa drei Monate zurück, ein Jahr voraus), holt Aperio die Serie
  vor dem Versand beim Anbieter (`CalendarFeature::get_series_rows`, bei
  Google über die `iCalUID`). Scheitert das, bricht der Versand mit einer
  Fehlermeldung ab, statt Vorkommen falsch zu verschicken. Seit Prüfrunde 3
  gilt das für jeden Anbieter, sobald der Zwischenspeicher nicht aktuell
  ist; siehe dort.

Offen aus Runde 2:

- **Verschieben innerhalb eines Kontos** (Funde 4, 5, 8): Ob die UID und
  die Markierung mitkommen, wird an iCloud und Exchange gemessen; Google
  steht in TODO, bis ein Konto da ist.

## Gemessen: Verschieben im selben Konto (2026-11-29)

Prüfrunde 2, Funde 5 und 8: Aperio verschiebt zwischen zwei Kalendern
desselben Kontos durch Anlegen und Löschen und vergibt dabei eine neue UID;
die Gäste kennen den Termin aber unter der alten. Gemessen mit
`icloud-invite verschieben` (Runde 5) und `ews-invite verschieben`, jeweils
an einem selbst eingeladenen Termin (Gäste, kein Organisator bzw.
`SendToNone` und Markierung):

| Weg | iCloud | Exchange |
|---|---|---|
| Kopie mit derselben UID, dann Original löschen | Kopie abgelehnt (HTTP 412), dieselbe UID steht nicht zweimal im Konto | geht, UID und Markierung bleiben |
| Verschieben (WebDAV `MOVE`, EWS `MoveItem`) | geht in einem Schritt, UID bleibt | geht, UID und Markierung bleiben |
| Erst löschen, dann mit derselben UID anlegen | geht | geht |

Keiner der Wege schickte eine Mail, auch das Aufräumen nicht; geprüft direkt
beim Exchange-Server (`ews-invite lesen`), wo iCloud-Mails im Junk-Ordner
landen.

**Folgerung:** Im selben Konto verschiebt der Adapter einen selbst
eingeladenen Termin beim Anbieter (`CalendarFeature::move_event`: WebDAV
`MOVE`, EWS `MoveItem`), statt anzulegen und zu löschen. Das behält UID und
Markierung, bei iCloud ist es der einzige Weg ohne Löschen vor dem Anlegen.
Ein Anbieter ohne diesen Weg (Google, ungemessen) bleibt beim Anlegen und
Löschen.

## Prüfrunde 3 (2026-11-29)

15 Funde bestätigt, einer widerlegt; die meisten zu dem, was seit Runde 2
dazukam (Verschieben, Stufe 5, Nachladen). Behoben:

- **Inhalt der Datei nach dem Speichern** (der schwere Fund): Der
  Zwischenspeicher zeigt nach jedem Schreiben noch den alten Stand, bis er
  neu gelesen ist, und die Einladung wird gerade dann angeboten. Die Serie
  kommt deshalb überall dort vom Anbieter, wo der Zwischenspeicher nicht
  nachweislich aktuell ist: Kopf und geänderte Vorkommen. CalDAV liest die
  eine Ressource, Exchange den Serienkopf und die eigenen Elemente der
  Vorkommen, Google wie bisher über die `iCalUID`. Kann ein Anbieter das
  nicht, bricht der Versand ab, statt alte Zeilen zu verschicken. Das deckt
  auch die Serie nach einem Verschieben ab.
- **Verschieben:** Ein Wechsel des Einladungswegs im selben Speichern wird
  nach dem Verschieben geschrieben. Gruppe und private Erinnerungen ziehen
  mit, sobald das Verschieben gelandet ist, auch wenn der Rest scheitert;
  ein Lesefehler danach heißt „teilweise gespeichert“, nicht „nichts
  gespeichert“. Ressourcennamen mit Doppelpunkt (`urn:uuid:…`) bleiben
  erhalten; die Farbe wird am Desktop wie beim normalen Speichern
  aufgelöst.
- **Die Rückfrage vor einer iCloud-Absage** richtet sich nach dem Kalender,
  in dem der Termin liegt, nicht nach dem gewählten Ziel: Die Absage kommt
  von dort, wo das Original umgeschrieben oder gelöscht wird. Eine einmal
  getroffene Wahl gilt dann in jedem Kalender.
- **Handy:** Android meldet nicht, ob die Mail verschickt wurde; Aperio sagt
  dort nur noch „an dein Mailprogramm übergeben“ bzw. „ans Teilen-Menü
  übergeben“. Das Angebot nach einer Gruppen-Frage öffnet sich auf jedem Weg
  hinaus (Wischen, Zurück-Taste, VoiceOver-Geste). Der Knopf im Editor
  vergleicht nur, was in der Datei steht (Erinnerungen kommen spät und
  gehören nicht hinein). Das Feld „Antworten an“ speichert bei Return nur
  einmal.
- **Desktop:** Ein umgestellter Weg zählt beim Knopf im Editor als
  ungespeicherte Änderung.

## Prüfrunde 4 (2026-11-29)

Kleiner, nur über die Korrekturen aus Runde 3 (Toni): 4 Funde bestätigt,
2 widerlegt; drei davon Folgen der Runde-3-Korrekturen. Behoben:

- Das Verschieben beim Anbieter sagt, wo der Termin danach liegt
  (`cal_core::MovedEvent`: Id und Kalender, dazu der zurückgelesene Termin
  oder warum er nicht zu lesen war). Gruppe und private Erinnerungen ziehen
  dorthin, auch wenn das Zurücklesen scheitert; ändert das Speichern danach
  die Id noch einmal (Exchanges ChangeKey), folgen sie auch dorthin, die
  Gruppe mit dem neuen Titel und Beginn.
- Ein Termin, der per Datei eingeladen gespeichert ist, wird auch dann beim
  Anbieter verschoben, wenn dasselbe Speichern zurück auf den Anbieter
  stellt: Die UID bleibt, und die Umstellung wird danach geschrieben.
- Handy: Der Knopf im Editor vergleicht wieder auch Erinnerungen und Farbe;
  die spät eintreffenden privaten Erinnerungen rücken den Vergleichsstand
  nach, solange das Formular unberührt ist, wie am Desktop.

## Prüfrunde 5 (2026-11-29)

Klein, über die Korrekturen aus Runde 4: 3 Funde bestätigt, alle gering,
einer widerlegt. Damit endet die Prüfschleife nach Tonis Abbruchregel (eine
Runde ohne Funde mittlerer oder höherer Stufe). Verlauf: 17, 12, 15, 4, 3
Funde; Kosten 24, 17, 19, 8, 6 Agenten. Behoben:

- Gruppe und private Erinnerungen ziehen beim Verschieben auch von der Id
  um, die der Zwischenspeicher inzwischen kennt (Exchange hat sie
  neu vergeben, während der Editor offen war); auch beim Anlegen und
  Löschen.
- Handy: Die spät eintreffenden privaten Erinnerungen rücken den
  Vergleichsstand um genau diese Zeilen vor, nie über eine Änderung, die im
  selben Durchgang dazukam.
- „Speichere zuerst“ verspricht das Angebot nach dem Speichern nur, wenn
  sich etwas geändert hat, das in der Datei steht; sonst heißt es nur, zuerst
  zu speichern und dann zu verschicken. Desktop und Handy gleich.

## Prüfrunde 6 (2026-11-29, Nachtauftrag, über Stufen 6 und 7)

Vier Prüfer (Rust, Desktop, Handy, iTIP-Sinn), je ein Gegenprüfer. Ein
hoher Fund, etwa zwölf mittlere (mehrere doppelt), einige niedrige. Behoben:

- **Hoch:** Die Aktualisierung nach einer Absage an entfernte Gäste nahm am
  Desktop den Platz des Absage-Dialogs in derselben Darstellung ein; React
  behielt die Instanz, der Fokus wanderte nicht, die Frage wurde nicht
  gesprochen, und nach „Nicht verschicken“ hing Senden. Jeder Rahmen hat
  jetzt einen eigenen Schlüssel.
- Gelöschte gehaltene Antworten blieben lokal als Text „null“ stehen und
  machten die Antworten des Termins unlesbar; zwei Geräte konnten einander
  Antworten verschiedener Gäste überschreiben. Beides behebt ein Schlüssel
  je Antwort (siehe Stufe 6); entfernt wird mit `delete`.
- Nach dem Eintragen beim Anbieter blieb der Cache alt (das nächste Speichern
  scheiterte am ETag, der Editor zeigte die alte Antwort): Der Kern macht
  den Kalender ungültig, der Desktop stößt seine Auffrischung an.
- Antworten für ein Vorkommen ohne eigenen Block zeigte der Editor nie: Die
  Oberflächen nennen jetzt das Vorkommen (`occurrence`).
- Exchange und Google sagten selbst ab, wenn man einen selbst eingeladenen
  Termin über das Kontextmenü am Termin-Chip oder am Handy als ganze Serie
  löschte; dann kam Aperios Absage obendrauf. Die Oberflächen fragen nicht
  mehr, und beide Hosts sperren es (`provider_may_cancel`).
- Die Serien-Aktualisierung schrieb in jedes geänderte Vorkommen die Gäste
  der Serie; ein Gast nur eines Vorkommens bekam keine Mail. Jetzt nennt
  jedes geänderte Vorkommen seine eigenen Gäste, und die Mail geht an alle.
- Handy: Kopf-Knopf, Wischen, Zurück und VoiceOver-Geste verließen die
  Absage, ohne die Aktualisierung anzubieten; das Angebot nach dem Löschen
  wechselte immer in den Kalender-Tab.
- Herausgelöstes Vorkommen (lokale Kalender, Kalenderwechsel): jetzt
  Aktualisierung der Serie, dann Einladung zum neuen Termin.
- Eine Aktualisierung nach jeder Erinnerungsänderung eines Vorkommens (Regel
  und Zeitschreibweise verglichen): jetzt Zeitpunkte und ohne Regel.
- Ein Vorkommen, dessen Serie nicht lesbar ist, wird nie als ganze Serie
  verschickt (Oberfläche und Kern).
- Kleinere: Gast nur eines Vorkommens gilt dort als eingeladen; letzter Gast
  entfernt heißt „nicht eingeladen“, nicht „der Anbieter trägt ein“; eine
  Antwort von einer anderen Adresse nennt die Adresse; der Grund eines
  Fehlers wird gesagt und protokolliert; beim Umstellen auf den Anbieter
  bekommen entfernte Gäste trotzdem die Absage aus der Datei.

Nicht behoben (Entscheidung, siehe Bericht): Antworten zählen in der
Reihenfolge, in der sie gelesen werden, ohne `DTSTAMP`/`SEQUENCE` (TODO).
Behoben am 2026-11-29, siehe „Reihenfolge der Antworten“.

## Prüfrunde 7 (2026-11-29, nur über die Fixes aus Runde 6)

Drei Prüfer, je ein Gegenprüfer. Ein hoher, fünf mittlere, fünf niedrige
Funde, alle Folgen der Runde-6-Fixes. Behoben:

- **Hoch (Handy):** Die Serien-Aktualisierung nach einem herausgelösten
  Vorkommen nahm die Serie von vor der Lücke; bei lokalen Kalendern bekamen
  die Gäste das Vorkommen doppelt. Beide Oberflächen lesen jetzt jede Serie
  vor dem Verschicken neu (nicht nur ein Vorkommen).
- Am Handy fehlte das Vorkommen bei „Antworten der Gäste“ weiterhin (der
  Editor hält dort die Serie): Es reicht jetzt das geöffnete Vorkommen mit.
- Ein Vorkommen ohne Gäste bekam in der Datei die Gäste der Serie zurück:
  Jedes geänderte Vorkommen nennt nur seine eigenen, auch keine.
- Ein Gast nur eines Vorkommens hätte die ganze Serie bekommen: Er bekommt
  keine Mail mehr (eigene Datei nur mit dem Vorkommen: TODO).
- Die Frage sagte „an 0 Teilnehmer“: Die Aktualisierung eines Vorkommens
  trägt jetzt das Vorkommen, wie die Gäste es kennen.
- Kleinere: eigener Satz, wenn die Serie nicht lesbar ist („nichts
  verschickt“); ein herausgelöstes Vorkommen einer Serie, die der Anbieter
  einlädt, bekommt trotzdem die Einladung zum neuen Termin; Kommentar der
  Sync-Whitelist.

Nicht geändert (Frage im Bericht): Entfernte Gäste bekommen beim Umstellen
auf den Anbieter die Absage aus der Datei, auch wo Exchange oder Google
selbst absagen könnten.

## Prüfrunde 8 (2026-11-29, nur über die Fixes aus Runde 7) und Ende

Zwei Prüfer, je ein Gegenprüfer; wieder nur Folgen der Runde davor. Damit
endet die Prüfschleife nach der Abbruchregel (zwei Runden in Folge nur
Folgefunde). Behoben, weil ich ihn in Runde 7 selbst eingeführt hatte:

- Das Neulesen jeder Serie vor dem Verschicken las bei iCloud, CalDAV und
  Google den Cache, der nach dem Speichern noch die alte Zeile hält: Die
  Mail ging an die Gäste von vor dem Speichern. Jetzt wird nur ein
  Vorkommen als seine Serie gelesen; eine gespeicherte Serie geht, wie das
  Speichern sie zurückgab. Das Handy liest die Serie nach dem Herauslösen
  eines Vorkommens selbst neu (mit der Lücke) und bietet bei einem
  geänderten Vorkommen die Serie an, nicht den Kopf mit den Zeiten des
  Vorkommens.
- Handy und Desktop zeigen bei „Antworten der Gäste“ das geöffnete
  Vorkommen auch im Umfang „ganze Serie“ gleich.

Offen (niedrig, TODO): Bei einem Vorkommen mit eigener Gästeliste beim
Anbieter nennt die Frage dessen Gästezahl, die Mail geht an die der Serie.

## Gemessen: Antworten über Aperios Adapter (2026-11-29, Runde 7)

`icloud-invite antwort2`: eine selbst eingeladene Serie mit einem
verschobenen Vorkommen (eigener Block). Aperios `record_guest_answer` trug
die Zusage eines Gastes für die ganze Serie in beiden Blöcken ein, „vorläufig“
für das verschobene Vorkommen nur in dessen Block, und schrieb für ein
Vorkommen ohne eigenen Block nichts (`false`). iCloud behielt alles und
schickte keine Mail, auch beim Löschen nicht (geprüft beim Exchange-Server
nach drei Minuten).

## Gemessen: Antworten bei iCloud (2026-11-29)

`icloud-invite antwort` (Runde 6): Bei selbst eingeladenen Terminen (ohne
Organisator-Zeile) setzte das Programm den `PARTSTAT` eines Gastes per PUT,
wie Aperio eine Antwort eintragen würde, die `SEQUENCE` unverändert. iCloud
behielt `ACCEPTED` und `TENTATIVE`, auch nach einer Pause, schickte keine
Mail (geprüft direkt beim Exchange-Server), und das iPhone zeigt die
Antworten am richtigen Gast („angenommen“, „vielleicht“). Auch das Löschen
blieb still.

**Folgerung für Stufe 6 (Toni: beim Anbieter, wo er sie behält):** iCloud
und CalDAV bekommen die Antwort am Gast; Exchange behält eine vom
Organisator gesetzte Antwort nicht (E10-Messung), dort hält Aperio sie
selbst, ebenso bei Google (ungemessen) und in lokalen Kalendern.

## Reihenfolge der Antworten (2026-11-29)

Aus Prüfrunde 6: Eine ältere Antwortdatei, nach einer neueren geöffnet,
überschrieb die neuere. Jetzt zählt die Reihenfolge, in der der Gast
geantwortet hat (RFC 5546 §2.1.5), nicht die, in der Toni die Dateien öffnet:

- Der Leser gibt jeder Antwort `SEQUENCE` (fehlt sie, 0) und `DTSTAMP` mit
  (`InvitationReply::sequence`, `stamp`; `ical_mapping::EventRevision`).
- Je Gast und Vorkommen hält Aperio Fassung und Stempel der zuletzt
  eingetragenen Antwort, im selben synchronisierten Schlüssel wie die Antwort.
  Wo der Anbieter die Antwort behält (iCloud, CalDAV), steht dort nur noch
  dieser Vermerk (`HeldAnswer::at_provider`); er zeigt keine Antwort an und
  verdeckt die des Anbieters nicht.
- Eine Antwort auf eine ältere Fassung, oder auf dieselbe und früher
  geschrieben, wird nicht eingetragen und gesagt (`ReplyResult::Older`: „…
  hat zu … schon eine neuere Antwort gegeben. Diese ältere ist nicht
  eingetragen.“). Ohne beide Stempel lässt sich nichts entscheiden; dann zählt
  wie bisher die zuletzt geöffnete.
- Eine Antwort für den ganzen Termin gilt auch für seine Vorkommen. Eine
  Antwort für ein Vorkommen, die älter ist als die des Gastes für den ganzen
  Termin, ist älter. Eine, die danach gegeben wurde, bleibt neben ihr
  stehen: Bei iCloud und CalDAV, die eine Antwort für den ganzen Termin in
  jedes Vorkommen schreiben, trägt Aperio sie dort danach wieder ein. Eine
  vorher gegebene wird durch die neuere Antwort für den ganzen Termin
  ersetzt. Gelingt das Wiedereintragen nicht, behält Aperio die neuere
  Antwort selbst. Die Antwort einer Datei für ein Vorkommen gilt als
  mindestens so neu wie die Antwort derselben Datei und desselben Gastes für
  den ganzen Termin, auch wenn ihr Block früher gestempelt ist. Aus einer
  Datei kommen Antworten für den ganzen Termin vor denen für einzelne
  Vorkommen; gesagt wird in der Reihenfolge der Datei (Prüfrunde 1 der
  Reihenfolge).

## Dateien für einzelne Vorkommen (2026-11-29)

Toni: „Zweite Mail im selben Versand“ und „Absage nur dieses Vorkommens“.

- **Gast nur eines geänderten Vorkommens:** Die Datei der Serie trüge ihm
  jeden Termin ein (Prüfrunde 7). Er bekommt eine eigene Datei nur mit
  diesem Vorkommen (`METHOD:REQUEST`, ein Block mit `RECURRENCE-ID` und
  dessen Gästen, kein Serienkopf; `Invitation::only`), in einer eigenen Mail
  nach der an die Gäste der Serie: eine Mail je Vorkommen, die sich dessen
  Gäste teilen (`host_core::invitation_mail::invitation_mails`). Ein Gast
  zweier Vorkommen bekommt zwei Mails, denn Outlook legt aus einer Mail nur
  einen Termin an, und ohne Serienkopf ginge der zweite verloren
  (Prüfrunde 1). Der Sende-Dialog nennt sie vorher (`invitation_plan`, Satz
  `ownMailsSentence`), das Vorkommen dort, wo es jetzt steht (verschoben mit
  der neuen Zeit, ganztägig nur mit dem Tag; `MailOccurrence`). Weil der
  Fokus auf „Verschicken“ liegt, bevor der Plan da ist, nennt der erste
  Druck sie, erst der zweite verschickt. Danach sagt Aperio jede Mail
  (`sentMailsSentence`). Der Desktop gibt die Mails nacheinander an das
  Mailprogramm; das Handy öffnet den Mail-Verfasser nacheinander (iOS
  meldet erst nach dem Schließen zurück) und nennt bei mehreren vor jeder in
  einem nativen Hinweis, an wen und bei einem Vorkommen für welches sie
  geht, mit „Öffnen“ und „Überspringen“: Das Teilen-Menü trägt keine Empfänger, und
  eine bloße Ansage schnitt es ab (Prüfrunde 2). Danach nennt Aperio jede
  weitere Mail mit Gästen und Vorkommen.
- **Ein Vorkommen auslassen:** Statt der Aktualisierung der Serie mit der
  Lücke bietet Aperio die Absage nur dieses Vorkommens an
  (`METHOD:CANCEL` mit `RECURRENCE-ID`, `MailSend::CancelOccurrence`), an
  die Gäste dieses Vorkommens: die eigene Zeile eines geänderten Vorkommens,
  sonst die Serie an dieser Stelle (nie der Serienkopf selbst, den der
  Editor am Handy hält). Ohne Gast mit Adresse bietet Aperio nichts an.
- **Restlücken geschlossen (2026-11-30):** siehe den Abschnitt danach.

## Restlücken (2026-11-30)

- **Gelöschte Serie:** Vor dem Löschen liest die Oberfläche die geänderten
  Vorkommen der Serie und gibt sie der Absage als `gone` mit; nach dem
  Löschen ist die Serie nicht mehr lesbar. Gelesen wird wie beim Versand
  (`series_for_invitation` über `invitation_series_rows`, am Handy
  `invitation_mail_json` mit `rows_only`): beim Anbieter, wo der
  Zwischenspeicher nicht nachweislich ganz ist (Googles Fenster, gleich nach
  einem Schreiben; Prüfrunde 1). Scheitert das Lesen, geht die Absage
  trotzdem hinaus, und der Dialog sagt, dass Gäste nur einzelner Vorkommen
  keine bekommen (`goneUnread`). Der Kern (`MailSend::Cancel { gone }`) schickt die Absage an die
  Gäste der Serie und, im selben Versand, jedem Gast nur eines solchen
  Vorkommens eine eigene Absage dieses Vorkommens (`METHOD:CANCEL` mit
  `RECURRENCE-ID`), eine Mail je Vorkommen wie bei den Einladungen. Der
  Dialog nennt sie vorher („Dazu eine eigene Absage an …“), der erste Druck
  sagt sie, der zweite verschickt.
- **„Dieses und alle folgenden löschen“:** Die Aktualisierung der gekürzten
  Serie trägt die geänderten Vorkommen ab dem Schnitt als `gone`
  (`MailSend::Invite { gone }`), vor dem Schnitt gelesen wie oben: Ihre
  eigenen Gäste bekommen im selben Versand die Absage ihres Vorkommens;
  eines, das die Serie noch hält, nicht. Jede Mail trägt nun selbst, ob sie
  absagt (`cancel` in Plan und Ergebnis), und wird so angesagt; am Handy
  heißt der Hinweis vor einer solchen Mail „Absage verschicken“ und nennt
  sie als Absage.
- **Gast nur aus einem Vorkommen entfernt:** `occurrenceUpdateOffer` bietet
  ihm zuerst die Absage dieses Vorkommens an („Ein Teilnehmer ist nicht mehr
  zu „…“ am … eingeladen. Ihm eine Absage für diesen Termin verschicken?“),
  danach die Aktualisierung der Serie. Die Absage geht unter der Serie
  hinaus, auch wenn sie mit dem Vorkommen angeboten wurde.
- **Eigene Serienfassung (Toni, 2026-11-30):** Die Aktualisierung danach
  brächte ihm das Vorkommen zurück: Sie ersetzt die Serie samt Block, und
  ohne Block erzeugte die Regel es wieder. Darum bekommt ein Gast der Serie,
  den ein geändertes Vorkommen nicht nennt, im selben Versand eine eigene
  Fassung der Serie, in der dieses Vorkommen gelöscht ist (`EXDATE`, kein
  Block; `Invitation::leave_out`), wie RFC-6638-Server jedem Gast seine
  Kopie schreiben. Gäste mit denselben ausgelassenen Vorkommen teilen sich
  eine Mail (`MailPlan.left_out`); auch jede spätere Aktualisierung lässt es
  für ihn weg. Jede Fassung nennt in der Serie alle ihre Gäste, wie jene
  Server die Teilnehmer der Serie behalten und nur die Vorkommen löschen, zu
  denen ein Gast nicht gehört (Prüfrunde 2). Die Zeile eines Vorkommens nennt seine Gäste, wie der Anbieter
  sie hält (Exchange liest sie aus dem eigenen Element, Google und CalDAV je
  Vorkommen; ein unlesbares Element trägt die der Serie): Eines ohne Gäste
  lassen alle aus, wie sein Block niemanden nennt (Prüfrunde 7). Der Dialog
  nennt jede Fassung vorher („Ana bekommt eine eigene Fassung der Serie,
  ohne den Termin am …“; lassen alle Gäste denselben Termin aus: „Die Serie
  geht ohne den Termin am … hinaus.“) und danach („An Ana, ohne den Termin am
  …: …“). Ohne Fassung, die nichts auslässt, nennt er jede (Prüfrunde 2).
  Mehrere ausgelassene Termine heißen „ohne die Termine am … und …“; bei nur
  einer Mail sagt der erste Druck „um zu verschicken“, nicht „die Mails
  nacheinander“ (Prüfrunde 3). Nach Runde 3 Schluss nach der Abbruchregel:
  Runden 2 und 3 brachten nur Folgen der Runde davor.
- **Hinweis vor dem zweiten Druck:** Er nennt den Knopf, wie er heißt
  („Absage verschicken“ bei einer Absage).
- **Zahl in der Frage:** Bei der Aktualisierung eines Vorkommens zählt die
  Frage die Gäste der Serie, an die die Mail geht; der Dialog liest die Serie
  mit dem Plan. Hat sich die Frage dadurch seit dem Öffnen geändert, sagt der
  erste Druck sie neu, erst der zweite verschickt.

## Weitere Entscheidungen (Toni, 2026-11-28)

- **E5, Editor:** zwei Optionsfelder unter den Teilnehmern, „Einladung durch
  iCloud“ (der Name des Anbieters) und „Einladung selbst verschicken“, wie bei
  „Persönlichen Raum verlinken“ für Webex.
- **E6, Vorbelegung:** Die zuletzt gewählte Option je Kalender ist eine
  synchronisierte Einstellung. Desktop und Handy belegen gleich vor.
- **E9, Antworten an:** Den Organisator der Datei, an den die Zu- und
  Absagen gehen, stellt Toni je Kalender ein („Antworten an“), vorbelegt mit
  der Adresse des Kontos. Beim Verschicken lässt er sich für diese eine
  Einladung ändern. Beide Stellen sind ein Kombinationsfeld: bekannte
  Adressen zur Auswahl (die Adressen aller Konten, früher benutzte
  Antwortadressen) und freie Eingabe. Auf dem Desktop dasselbe Bauteil wie
  das Titelfeld des Editors; auf dem Handy ein Textfeld mit Vorschlägen
  darunter, wie dort beim Titel.
- **E10, Kalender:** Die Wahl gibt es für alle Kalender außer Microsoft 365:
  iCloud und CalDAV, Aperios lokale Kalender, Exchange und Google. Exchange
  und Google ohne vorherige Messung, über ihre bekannten Schalter.
- **E11, Anbieten:** Nach dem Speichern fragt Aperio „Einladung jetzt
  verschicken?“ mit „Verschicken“ und „Später“; dazu jederzeit „Einladung
  verschicken …“ im Editor und im Kontextmenü.
- **E7, M1 zuerst:** Ein Messprogramm `icloud-invite` in
  `C:\scripts\aperio-livetest`; Toni startet es.
