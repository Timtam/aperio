# Design-Dokument: Vorgänge mit Schritten (Schreiben, das wartet, weitermacht und zurücknimmt)

**Status:** Recherchiert am 2026-10-19 (Erhebungen, drei Bauweisen, drei Gutachten, Plan, Kritik mit 28 Punkten). Richtung entschieden am 2026-10-23: ein eigener Bogen **nach PR 7, 9 und 10** (Toni). Die Detailfragen in §8 werden zu Beginn des Bogens gestellt. Am 2026-12-17 um §9 ergänzt: Tonis Wunsch nach einer haltbaren Liste, die Aufrufe taktet, an der Fehlerstelle anhält, später weitermacht, sichtbar ist, einen Neustart übersteht, feste Regeln zum Geräteabgleich hat und die Wartezeit des Anbieters einhält (Kartierung `wf_b492ad03-37b`). Am 2026-12-19 begonnen: Toni beantwortete alle Fragen aus §8 und §9.6 (§10); Stufe 0 und Stufe 2 sind gebaut, Stufe 1 bis auf 1b-1b (Stand 2026-12-20), ab Stufe 4 nach PR 9 und 10. Die Liste heißt **„Ausstehende Änderungen“**.
**Bezug:** Entscheidungen 270-278 (PR 7: „ausgelastet“, „teilweise gespeichert“), 202-213 und 263-269 (Schrittläufe neuer Serien bei Google und Exchange), 106 (Schreibschutz pro Kalender), 112/113 (kein Merkbuch eigener Schreibvorgänge, Nachlesen), 243-253 (Verlust ansagen und fragen), TODO B9, B13, B14.
**Nach Freigabe:** in `DESIGN.md` einarbeiten und dieses Dokument entfernen.

---

## 1. Die Idee (Toni)

Bleibt ein Schreibvorgang heute hängen (Anbieter drosselt, Internet weg, eine Speicherung aus mehreren Anfragen bricht in der Mitte ab), muss der Nutzer alles neu machen. Stattdessen:

- Adapter melden **Vorgänge** beim Kern an. Ein Vorgang führt mehrere **Schritte** aus, jeder meldet Erfolg oder Misserfolg, und es gibt eine **Rücknahme**.
- Der Zustand ist **speicherbar**, damit der Kern später **von selbst weitermacht**: beim nächsten Aktualisieren, nach einer Zeit, beim Aufwecken im Hintergrund.
- Jeder Vorgang trägt das Element im **Zielzustand** mit. Die Oberfläche zeigt es mit dem Hinweis, dass die Werte noch nicht beim Anbieter stehen, und eine weitere Änderung desselben Elements **hängt sich hinter** den laufenden Vorgang, statt mit ihm zu kollidieren.

In verteilten Systemen heißt das Muster *Saga*: Schritte mit Gegenbewegung, ein Ablaufplaner, ein gespeichertes Journal.

## 2. Urteil und Grenzen

**Machbar, und es passt zu Aperio.** Das Schwierigste ist schon da: die Schrittläufe neuer Serien (`crates/adapter-google/src/series_create.rs`, `crates/adapter-ews/src/series_create.rs`), die Begriffe „nichts geändert / steht vielleicht / teilweise gespeichert“ (`WriteRefusal`, `WriteLeftover`, `Error::never_landed`, `Error::after_landed`), die eigene Kennung bei Google-Serien mit Löschungen (je Aufruf gezogen, noch nicht gespeichert) und die UID mit `If-None-Match` bei CalDAV, Migrationen, die nur anfügen, und Aktualisierungs-Auslöser auf beiden Geräten. Weil vor dem Release keine Abwärtskompatibilität nötig ist, dürfen Plugin-ABI, Traits und Fehlerweg ersetzt werden; das macht es bezahlbar.

**Grenzen, die das Design nennt statt versteckt:**

1. Ein Anlegen mit verlorener Antwort lässt sich nur dort fortsetzen, wo Aperio die Kennung selbst wählt und vor dem Senden speichert. Selbst gewählt wird sie heute bei CalDAV (eine neue UID und ein neuer Ressourcenname bei jedem Anlegen), bei Google-Serien mit Löschungen und beim Google-Import einer fremden Einladung, deren Datei keine UID nennt; gespeichert noch nirgends: Alle drei ziehen eine neue Kennung je Aufruf. Fortsetzen können CalDAV und Google-Termine also erst, wenn Stufe 7 die Kennung speichert. Zwei Importe behalten die UID der Datei und machen ein erneutes Senden mehrdeutig: Bei CalDAV bestimmt eine UID, die ein einfacher Name ist, auch den Ressourcennamen; Googles Import einer fremden Einladung sucht vorher über die UID nach einer Kopie. In beiden Fällen sagt ein erneutes Senden nicht, ob der erste Versuch ankam: `UidTaken` heißt auch „der Kalender hatte den Termin schon“. Dort wird erst über die UID gelesen und verglichen (§9.4.4). Bei Exchange, Graph, Google Tasks, Google People, Vikunja, Todoist und Webex bleibt es „steht vielleicht schon, du entscheidest“. Aperio sucht ein Element nie über seinen Titel.
2. Verschickte Post (Einladungen, Absagen) lässt sich nicht zurückholen. Manche Rücknahmen verlieren Daten (Exchange-Löschungen von Vorkommen, Ausnahmen, die das Umschreiben einer Serie verwirft, Graph `/cancel`): Sie werden vorher gefragt, nie still gemacht.
3. Ein Handy lässt sich nicht wecken, wenn das Netz zurückkommt, unter iOS gar nicht; Android schickt mit einem einmaligen Hintergrund-Auftrag (E15). Ein wartender Vorgang geht beim nächsten Öffnen, Abgleich oder Hintergrundfenster weiter, das kann Stunden dauern. Das iOS-Fenster ist etwa 30 s lang.
4. Das Journal bleibt auf dem Gerät, auf dem die Änderung entstand. Andere Geräte zeigen den alten Stand, bis sie ankommt; wiederholt man die Änderung dort, kann sie doppelt entstehen.
5. Das Journal ist an kein Gerät gebunden (F8). Wer den Datenordner kopiert und beide Kopien startet, kann eine ausstehende Änderung zweimal senden.
6. Der Umfang ist groß: nach der Kritik etwa **25 bis 30 PRs** mit Live-Runden je Anbieter. Der erste spürbare Gewinn (eine geänderte oder gelöschte Aufgabe wartet statt zu scheitern) kommt mit Stufe 4, nach etwa elf bis zwölf PRs und erst nach PR 9 und 10 (E1); Termine und Kontakte warten ab Stufe 6, Anlagen ab Stufe 7; Speicherungen aus mehreren Schritten setzen erst in der zweiten Hälfte fort.

## 3. Bauweise

Gewählt (einstimmig von den Gutachten): **Adapter erklären Vorgänge aus Schritten, ein Ablaufplaner in `host-core` führt sie aus.** Dazu Anleihen aus der einfachen Warteschlange (anfangs wartet nur, was sicher nichts geschrieben hat; Schlüssel einmal ziehen; vorläufige Kennungen) und aus dem Mischentwurf (kein Fremdschlüssel auf das Konto; Basis, Ziel und geänderte Felder in eigener Tabelle; Zeiten als Epoch-Millisekunden; Befehle geben ein `SaveOutcome` zurück statt zu werfen).

### 3.1 Regeln einmal im Kern (`cal_core::operation`, rein und WASM-tauglich, liest keine Uhr)

- **IntentKind:** Einzelschreibvorgänge (Termin, Aufgabe, Kontakt, Kontaktgruppe: anlegen, ändern, löschen, Ausnahme, Foto) und zusammengesetzte (Verschieben, Teilen einer Serie, Vorkommen herauslösen, Anlegen mit Unteraufgaben, Status-Kaskade, Tagesstart-Sammelaktion, Folge-Instanz einer Wiederholung, Meeting anhängen/lösen, Gruppen-Übertrag). Die Kritik verlangt, **jede** Schreibstelle der Traits aufzuzählen (auch Einladungsantwort, Abschnitte, Listen/Kalender anlegen und löschen, Mitglieder, Umbenennen) und jede entweder als Art zu führen oder ausdrücklich als „wartet nie“ zu benennen.
- **Intent** mit den Einmal-Schaltern, jetzt bewusst gespeichert (`send_invitations`, `accepts_exception_loss`, `keep_attendees`, `keep_fields`, `clear_attendees`, `truncate_tail_overrides`).
- **Target** je Element: Basis (Zeile und etag, beim Anlegen keine), Zielzeile, geänderte Felder, Wirkung (anlegen, ändern, löschen, hinein-, herausverschieben).
- **Schrittklassen:** lesen, rücknehmbar, Drehpunkt (verschickt Post oder ist unumkehrbar), wiederholbar. **Kosten der Rücknahme:** sauber, laut (verschickt Absagen), verlustreich, keine. **Anker:** eigener Schlüssel, Nachlesen, keiner.
- **StepOutcome:** gelandet, warten (ausgelastet mit Wartezeit, offline, Anmeldung, Taktung), unbekannt (gesendet, Antwort verloren), abgelehnt, braucht den Nutzer (Konflikt, Zustimmung). **CheckOutcome:** gelandet, nicht gelandet, nicht entscheidbar.
- `next_action`, `backoff` (30 s, verdoppelt, höchstens 1 h; eine Wartezeit des Anbieters gewinnt immer), `fold_or_chain`, `rebase` (Termine über `event_diff`; `task_diff` und `contact_diff` neu), `pending_mark` (nach TypeScript erzeugt).
- **WriteError** ersetzt die Wort-Marken am Anfang einer Meldung: Klasse, `landed: never | maybe | partly{row}`, Ablehnung, Rest, Wartezeit, Reichweite der Auslastung, Schritt, eingeladen, Detail. `WriteRefusal` und `WriteLeftover` aus PR 7 bleiben als Aufzählungen; „nie losgeschickt“ (`Unreached`) wird eine eigene Klasse.

### 3.2 Plugin-Grenze (ab ABI-Revision 6)

Revision 5 ging an das Entfernen ungenutzter Plätze in der Aufräumrunde (Paket D, Dezember 2026), Revision 6 an das Fehlerobjekt (Stufe 2-2b, erster Punkt unten). Die übrigen Punkte kommen mit den Stufen, die sie brauchen; ob einer davon eine neue Revision braucht, entscheiden die Regeln in `web/src/content/docs/plugins/abi-versions.md` (Anhängen braucht keine, Verschieben, Entfernen oder eine neue Bedeutung schon).

- Die Fehler-Nutzlast jeder Schnittstelle ist das `WriteError`-JSON (über die Plugin-Grenze gebaut in Stufe 2-2b, seine Tatsachen in 2-2c). Es geht unverändert durch `CommandError` (Desktop) und `StoreError` (Handy); das schließt B9, braucht aber eigene Swift- und Kotlin-Arbeit und einen Gerätetest.
- Lesen über die Kennung kommt dazu: `get_event(id)`, `get_task(list, id)`, `get_contact(id)` (auch für den Host-eigenen lokalen Adapter und den Gerätekalender).
- Ändern und Löschen bekommen eine Vorbedingung (etag oder ChangeKey). Google kennt `If-Match` und antwortet 412; Aperio schickt es heute nur nicht.
- Neue Familie `OperationsVtable`: `op_plan` (sendet nichts, zieht die Schlüssel), `op_step`, `op_check` (liest nur über Schlüssel oder Kennung; ohne Anker zwingend „nicht entscheidbar“), `op_compensate`, `op_upgrade`. Ein Block `operations` im Manifest ersetzt `recurrence.deletions_in_steps`.
- Arten, die ein Plugin nicht erklärt, wickelt der Host als einschrittige Vorgänge um den heutigen Trait-Aufruf.
- SDK-Regeln mit Prüfgerüst: höchstens ein nicht-idempotentes Schreiben je Schritt; nie länger schlafen als die Taktung, sondern „warten“ zurückgeben; Plan-Daten ohne Geheimnisse und ohne URLs, die selbst berechtigen; Fehlerinjektion, die die Antwort nach dem Landen verliert.

### 3.3 Speicherung

Eine Migration fügt nur Tabellen an (die Datenbanken auf Tonis Geräten migrieren ohne Datenverlust): `write_operations`, `write_operation_steps`, `write_operation_targets`. Kein Fremdschlüssel aufs Konto; wird ein Konto entfernt (lokal oder über den Abgleich), macht ein Haken in `host-core` die offenen Vorgänge vorher zu angesagten „aufgegebenen“. Nicht auf der Abgleich-Liste, nie im Ereignisprotokoll: Über den Abgleich führen zwei Geräte nie denselben Vorgang aus. Ein kopierter Datenordner kann ihn aber ein zweites Mal senden (F8, §2 Grenze 5). Fotos als BLOB.

### 3.4 Ablaufplaner (einer je Prozess, in `host-core`)

- Je Konto eine serielle Spur, Spuren parallel; innerhalb einer Kette strikt der Reihe nach.
- Ein Auslastungs-Tor je Konto, das Ablaufplaner und Cache-Aktualisierung teilen: Die Drossel-Regel gibt es einmal.
- Vor jedem Schritt „Versuch offen“ festschreiben, dann senden, dann das Ergebnis mit dem neuen Plan festschreiben. Beim Weitermachen wird ein offener Versuch zuerst geprüft: gelandet geht weiter, nicht gelandet sendet neu, nicht entscheidbar fragt den Nutzer.
- Vor einem fortgesetzten Ändern oder Löschen: die Vorbedingung senden, wo der Anbieter sie kennt; sonst über die Kennung lesen und mit der Basis vergleichen (§9.4.8 Punkt 5; Vikunja und Todoist liefern kein etag, verglichen werden die Felder). Ein kleines Fenster bleibt (§9.7).
- Auslöser: die Speicherung selbst; der App-Start; der Anfang jeder Aktualisierungsrunde; am Desktop ein Zeitgeber; am Handy Vordergrund, Abgleich, ein eigener Aufruf vor der Hintergrund-Aktualisierung und die Hintergrundzeit beim Verlassen (229). Am Handy auf einer eigenen Warteschlange (B13, B14).

### 3.5 Zielzustand, von Anfang bis Ende (Tonis Vorschlag)

- **Gespeichert:** das ganze Element, wie es sein soll, dazu die Basis, von der die erste Änderung ausging.
- **Zusammengeführt** nach einer Kernregel: Solange der letzte Vorgang der Kette noch nichts gesendet hat, wird die neue Änderung **hineingefaltet** (Anlegen und Ändern bleibt Anlegen; Anlegen und Löschen verwirft beides und sagt es an; Ändern und Löschen wird Löschen). Sendet er schon, **hängt** sich die neue Änderung dahinter, höchstens ein Nachfolger, alles Weitere faltet in ihn. Wird der Vorgänger abgelehnt oder zurückgenommen, wartet der Nachfolger als Frage.
- **Gezeigt** über **einen** Lesepfad in `host-core` (die doppelten Lesepfade von Desktop und Handy werden vorher zusammengelegt): Ein Ändern zeigt das Ziel, ein Anlegen erscheint unter einer vorläufigen Kennung, ein Verschieben im Zielbehälter. Auch Erinnerungen, Suche und Serienzeilen lesen durch diesen Pfad.
- **Angesagt** auf beiden Geräten: ein Zeilenzusatz („, noch nicht gesendet“, „, wartet auf deine Entscheidung“, „, Änderung nicht gespeichert“) mit sichtbarer Markierung daneben, nie nur Farbe; ein Hinweis im Editor; ein Satz beim Speichern („Auf diesem Gerät gespeichert. Aperio schickt es an … , sobald … antwortet.“); höfliche Sammelansagen beim Landen, bestimmte bei Fragen und endgültiger Ablehnung (mit Benachrichtigung im Hintergrund); eine Liste „Ausstehende Änderungen“ mit Jetzt versuchen, Abbrechen, Öffnen und Entscheiden.
- **Endet** mit dem Landen (die Antwort des Schreibens oder ein Nachlesen, das das Ziel schon zeigt, gibt die Überlagerung frei), mit der Rücknahme (der Anbieterstand zeigt sich wieder, das Ziel bleibt zum erneuten Speichern) oder mit der endgültigen Ablehnung (die Zeile zeigt den Anbieterstand mit „, Änderung nicht gespeichert“; der Bildschirmleser liest nie ungespeicherte Werte als echt). Eine abgelehnte Änderung bleibt in der Liste, bis du sie verwirfst oder erneut versuchst (E5, F7, E11).
- **Anbieterstand geändert:** Nur beim Anbieter geänderte Felder werden ins Ziel übernommen (der Editor sagt das), nur vom Nutzer geänderte werden gesendet, dasselbe Feld auf beiden Seiten wird gefragt (meins, deins, beide). Für ein Löschen heißt „beim Anbieter weg“: erledigt.

### 3.6 Wiederholen und Zurücknehmen

Ausgelastet, offline und Anmeldung warten; Versuche allein geben dabei nie auf. Unbekanntes wird geprüft. Abgelehnt vor einem Drehpunkt: rückwärts zurücknehmen, jede Rücknahme selbst ein Schritt, der warten kann (sauber ohne Frage; laut nur während der Speicherung selbst, später mit Frage; verlustreich immer mit Frage). Nach einem Drehpunkt nur noch vorwärts. Ein Schritt, der Post verschickt, geht nie verspätet ohne Zustimmung hinaus (§8).

### 3.7 Zusammengesetzte Vorgänge wandern einmal in den Kern

Verschieben über Kalender und Listen (heute doppelt in Desktop und Handy, mit stummem Duplikat), die Folge-Instanz einer Wiederholung, das Teilen einer Serie, das Herauslösen eines Vorkommens, Aufgaben mit Kindern verschieben, Anlegen mit Unteraufgaben, Status-Kaskaden, Tagesstart-Sammelaktionen, der Gruppen-Übertrag, Meetings. Nebentabellen (Farbe, Gruppe, eigene Erinnerungen, Meeting-Bindung) ziehen als lokale Schritte über die erzeugte Kennung um, nie über den Titel.

### 3.8 Über App-Updates hinweg

`intent_json`, `plan_json`, `target_json` und `base_json` tragen je eine Version und werden beim Start in Rust hochgestuft; ein CI-Fixture je Version muss angenommen werden. Ein Vorgang, der nicht mehr verstanden wird, wartet als Frage mit lesbarem Ziel, er wird nie verworfen.

## 4. Korrekturen aus der Kritik (gehören in die Schritte)

1. **Schreibschutz pro Element statt pro Kalender** für wartende Vorgänge; ein Vorgang zählt nur als „im Flug“, solange ein Schritt wirklich sendet. Sonst schaltet ein wartender Vorgang Entscheidung 106 stundenlang für den ganzen Kalender ab.
2. **Stabile Identität:** Exchange-Kennungen tragen den ChangeKey und ändern sich mit jeder Änderung, Graph-Kennungen beim Verschieben. Ketten, Überlagerung und Journal hängen an einer Identität, die der Adapter erklärt; ein Nachfolger setzt auf der gelandeten Zeile auf, nicht auf dem Ziel. Ein fortgesetztes Exchange-Schreiben schickt den ChangeKey der Basis.
3. **„Nie losgeschickt“ nur bei Verbindungsfehlern**, nicht bei einem fehlerhaft gebauten Aufruf (der ist dauerhaft), und nie, wenn ein früherer Versuch derselben Anfrage schon gesendet war (CalDAV-Wiederholung). Ein teilweise gelandeter Vorgang hat Vorrang vor seiner Klasse.
4. **403 aufteilen:** Eine Berechtigung, die das Konto nie bekommt, darf nicht auf „Anmeldung“ warten. Ein aufgebrauchtes Tageskontingent dagegen soll bis zum Zurücksetzen warten statt zu scheitern, wenn der Anbieter die Zeit nennt; sonst wird die Änderung abgelehnt und bleibt in der Liste (E5, §10).
5. **Abhaken mit Wiederholung:** Die Folge-Instanz läuft heute nur im Host-Befehl. Wartet das Abhaken, muss die Folge-Instanz als abhängiger Schritt mitwarten; sonst warten wiederkehrende externe Aufgaben bis dahin gar nicht.
6. **Abläufe der Oberfläche** (Teilen, Herauslösen, Verschieben/Kopieren, Gruppen-Übertrag, Unteraufgaben, Meetings) dürfen bis zu ihrem Umzug in den Kern kein „wartet“ bekommen, sonst bleibt eine halbe Folge zurück.
7. **Abhängigkeiten im Bogen:** Der fortsetzbare Google-Serienlauf braucht die Überlagerung für Termine und Anlagen; das alte Manifest-Feld wird gelesen, bis Exchange umgestellt ist.
8. **Es gibt kein 5-s-Budget**, und ein Zeitlimit des Hosts beendet keinen laufenden Plugin-Aufruf. Ein Register „Schritt läuft“ je Vorgang sperrt jedes Weitermachen, bis der Aufruf wirklich zurückkam.
9. **Handy-Grenzen:** Vorgänge bekommen einen eigenen Teil des Hintergrundfensters mit kürzeren Zeitlimits je Schritt; Schritte des Rust-Planers brauchen auf iOS eine eigene Hintergrundzeit (eine native Schnittstelle). Ein beendetes iPhone macht erst beim Öffnen weiter; Android hält dafür einen einmaligen Hintergrund-Auftrag (E15).
10. **Ein offenes Handy** wiederholt zur fälligen Zeit auch ohne eingerichteten Geräteabgleich.
11. **Zwei Ablaufplaner auf einem Journal** (zweiter Start, kopierter portabler Datenordner): ein Mietvertrag in SQLite und die Geräte-Kennung je Vorgang. Ein fremder Vorgang läuft nicht, er wird gefragt. *Entschieden (F8, Toni 2026-12-19): keine Bindung an Gerät oder Installation; nur eine Laufzeit-Sperre hält zwei gleichzeitig laufende Planer auf derselben Datenbank auseinander (§10).*
12. **Vorläufige Kennungen** dürfen nie in abgeglichene Nebentabellen oder ins Ereignisprotokoll; Nebenänderungen an einem wartenden Element werden Schritte des Vorgangs.
13. **Lokale Schritte und ihr Abgleich-Ereignis:** Das Ereignis landet in einer SQLite-Zeile in derselben Transaktion und wird von dort idempotent ins Protokoll geschoben.
14. **Gespeicherte Zeilen versionieren** (siehe 3.8).
15. **Landen ohne Rückfall:** Nachlesen direkt nach dem Schreiben kann veraltet antworten (107/108). Die Antwort des Schreibens gilt, wo es eine gibt; sonst ein Nachlesen, das das Ziel zeigt, mit einer je Anbieter gemessenen Wartezeit (Live-Runde 7 vor dem ersten Warten).
16. **Rebase rückt die Basis vor**, sonst endet CalDAV in einer 412-Schleife; für ein Löschen ist „weg“ erledigt.
17. **Vorbedingungen echt senden:** `If-Match` bei Google, Basis-ChangeKey bei Exchange; Lesen-und-Vergleichen nur, wo es nichts anderes gibt.
18. **Graph ImmutableId** kommt vor dem ersten wartenden Graph-Termin, als eigener PR mit Umzug der Nebentabellen, nicht als bloßer Header.
19. **Verschieben in eine andere Liste:** Zuständige und Abschnitt nur behalten, wo es sie im Ziel gibt; sonst mit Satz weglassen; die alte übergeordnete Aufgabe neu zuordnen oder leeren.
20. **Der gemeinsame Lesepfad verändert Verhalten** (Erinnerungen lesen heute live, Desktop und Handy blenden Abgesagtes verschieden aus): als Verhaltensänderung behandeln und testen.
21. **Einladungsantworten** (verschicken Post an den Organisator) brauchen eine Art und dieselbe Spät-Post-Regel.
22. **Widget und Siri:** Ein „Umschalten“ wird vor der Übergabe in seinen Zielstatus aufgelöst; Siri-Anlagen erst übergeben, wenn Anlagen warten dürfen und die Antwort sicher „nie losgeschickt“ war.
23. **Ein stabiler Zeilenschlüssel** fehlt heute (Kennung und ChangeKey ändern sich); er kommt vor den wartenden Anlagen, sonst springt der Fokus.
24. **Ansagen nach dem Hintergrund:** ein Feld „angesagt“, und beim nächsten Vordergrund werden noch nicht angesagte Ergebnisse einmal höflich gesagt.
25. **B9 schließen** braucht Swift- und Kotlin-Arbeit und einen Gerätetest (↻).
26. **Konto-, Behälter- und Plugin-Änderungen** zwischen Einreihen und Weitermachen (geänderte Server-Adresse, gelöschter Kalender, entferntes Plugin) machen den Vorgang zu einer Frage.
27. **Gespeicherte Fehlertexte** nur bereinigt (keine URL-Abfragen, keine Antwortkörper).
28. **Umfang** neu geschätzt auf 25 bis 30 PRs; O1 und O4 je aufteilen; Plugin- und Nutzer-Doku in jede Checkliste.

## 5. Der Bogen (vorläufig, wird zu Beginn mit §4 neu geschnitten)

- **O1** Schreib-Ergebnisse als Daten (`WriteError`, ABI 6), alle Adapter melden Folgeschritte nach einem Anlegen als `partly{row}`, Desktop- und Handy-Oberflächen lesen sie; hier sollte „Editor bleibt auf dem Angelegten“ für abgelehnte oder verlorene Folgeschritte kommen. Überholt: Toni entschied am 2026-12-16 („Wie Auslastung“), dass jeder Fehler eines Folgeschritts nach dem Anlegen als „nur zum Teil gespeichert“ gilt, mit dem Schritt, an dem es abbrach, und dem Grund in Worten; der Editor schließt (DESIGN.md, „Jeder spätere Fehler zählt als ‚zum Teil gespeichert‘“). O1 trägt dann nur Schritt und Grund als Daten statt im Text. Laut Kritik mehrere PRs.
- **O2** Ein Lesepfad in `host-core` (Überlagerungs-Haken, noch leer).
- **O3** Ehrliches Verschieben, einmal im Kern; Tagesstart-Sammelaktionen mit Satz.
- **O4** Ausstehende Änderungen für Aufgaben: Journal, Ablaufplaner, Überlagerung, Liste „Ausstehende Änderungen“. Erster spürbarer Gewinn. Laut Kritik zwei PRs.
- **O5** Ausstehende Änderungen für Termine und Kontakte, mit Konflikt-Dialog.
- **O6** Auch Anlagen warten: einmal gezogene Schlüssel, vorläufige Kennungen.
- **O7** Schritt-Vorgänge in der Plugin-ABI; Googles Serienlauf macht weiter.
- **O8** Exchanges Serienlauf macht weiter.
- **O9** Zusammengesetzte Host-Vorgänge machen weiter: Verschieben, Folge-Instanz.
- **O10** Abläufe der Oberfläche ziehen in den Kern (Teilen, Herauslösen, Unteraufgaben, Kaskaden, Übertrag).
- **O11** Folgeschritte der Adapter als Plugin-Vorgänge, je Adapter ein PR (Google, Exchange, Graph mit ImmutableId, Vikunja, Todoist nach Prüfung seiner API).
- **O12** Meetings als systemübergreifende Vorgänge.
- **O13** Markierungen beim Anbieter machen verlorene Anlagen entscheidbar (je Anbieter nach Messung).

## 6. Was PR 7 schon tut und was es bis zum Bogen tut

PR 7 bleibt, wie gebaut: `Error::provider_busy`, `Error::never_landed`, `Error::after_landed`, `WriteRefusal` und `WriteLeftover` (sie werden in O1 zu Teilen von `WriteError`; Sätze und Schlüssel bleiben), Googles Drossel-Erkennung, Durchläufe, die bei Auslastung stoppen, die Taktung der Aktualisierung und die Sätze auf allen Oberflächen. Neue Oberflächen lesen Fehler nur über die geteilten Helfer (`writeNeverLanded`, `eventWriteFailureReason`, `writeErrorMessage`), nie über eigene Marken-Erkennung; dann tauscht O1 eine Stelle. Speichert eine Oberfläche in mehreren Aufrufen (Unteraufgaben nach dem Elternteil, Kaskaden, das Kontaktfoto nach dem Kontakt), liest sie den Fehler eines späteren Aufrufs über `afterLanded` / `writeAfterLanded`: dieselbe Regel wie `Error::after_landed`, an denselben Zeilen von `writeOutcome.json` festgemacht. O1 zieht sie mit `writeNeverLanded` in den Kern, über die Bindungen beider Seiten.

**Anlegen mit gescheitertem Folgeschritt, bis der Bogen kommt (Toni, 2026-10-23: „ehrlicher Abschluss“):**

- Google-Gruppe, deren Mitglieder nicht ankamen: Der Editor schließt mit dem Hinweis, die Änderung sei nur zum Teil gespeichert; seit 2026-12-16 sagt er, dass es beim Speichern der Mitglieder abbrach, und bei einem anderen Grund als Auslastung diesen Grund in Worten. Der Hinweis lässt sich nur schließen, und die Daten laden neu. Kein zweites Anlegen.
- Google-Foto: wird weiter verschluckt; der Editor vergleicht `has_photo` der zurückgegebenen Zeile mit dem gesendeten Foto und sagt „Kontakt … angelegt, aber ohne Foto“.
- Unteraufgaben-Entwürfe: Der Editor bearbeitet danach die angelegte Aufgabe (Überschrift und Knopf sagen es), zeigt die noch nicht angelegten Entwürfe unter eigener Überschrift, und Speichern schreibt die Felder der Aufgabe und legt dann diese Entwürfe an (Toni, 2026-10-24). Das Formular übernimmt dabei die Aufgabe, wie sie gespeichert wurde.
- Vikunja (Zuständige), Todoist (Abschließen), Exchange (Herauslösen, Kontaktfoto ersetzen): Diese Folgeschritte laufen über `Error::after_landed` und nehmen denselben Weg wie die Google-Gruppe. Das Foto eines neuen Kontakts bleibt bei Graph und Exchange wie bei Google verschluckt; der Editor sagt „ohne Foto angelegt“.

## 7. Risiken

- Entscheidung 112: Die Überlagerung darf das verworfene Merkbuch eigener Schreibvorgänge nicht nachbauen; sie gilt nur für nicht gelandete Vorgänge und endet mit dem Landen (113). Die damaligen Einwände sind vor O4 nachzuprüfen.
- Doppelte Schreibvorgänge durch falsche Einordnung, falsche Prüfungen oder zwei Ablaufplaner (§4 Punkte 3, 8, 11).
- Überschreiben neuerer Änderungen ohne Vorbedingung (§4 Punkt 17).
- Verspätete Post (§8).
- Plan-Zustand über App-Updates (§3.8).
- Geheimnisse in Plan-Daten und gespeicherten Fehlertexten (§4 Punkt 27).
- Parität: Desktop und Handy tragen während des Umzugs zwei Wege; jeder PR hält beide im Gleichschritt.
- Todoist nutzt womöglich schon abgekündigte Schnittstellen; vor seinem O11-Teil prüfen.

## 8. Fragen an Toni (beantwortet am 2026-12-19, siehe §10)

Aus dem Plan:

1. Ein wartendes Löschen: bleibt das Element sichtbar („, wird gelöscht“), bis es ankommt, oder verschwindet es sofort? (Vorschlag: sichtbar bleiben; sonst ändern sich angesagte Zahlen vor der Zusage, und bei endgültiger Ablehnung tauchte es wortlos wieder auf.)
2. Neue Serie mit Löschungen, der Anbieter wird mittendrin ausgelastet: pausieren und später fertig machen, oder wie heute zurücknehmen (203)? (Vorschlag: pausieren, wo noch niemand eingeladen ist, also bei Exchange immer, bei Google ohne Eingeladene; bei Google mit Eingeladenen jetzt zurücknehmen. Dazu eine Live-Runde, ob Google still anlegen und nach dem Beweis einladen kann.)
3. Wie spät darf ein wartender Schritt noch Post verschicken (Einladungen, Absagen), ohne zu fragen? (Vorschlag: innerhalb von 24 Stunden nach dem Speichern und vor Beginn des Termins; sonst wartet er als Frage, mit Benachrichtigung.)
4. Wann hört eine Änderung, die weiter wartet, von selbst auf? (Vorschlag: nach 7 Tagen fragen, weiter versuchen oder verwerfen.)
5. Sollen andere Geräte erfahren, dass auf diesem Gerät etwas wartet? (Vorschlag: vorerst nicht; nach O5 über einen reinen Hinweis entscheiden, nie über den Vorgang selbst.)
6. Den Desktop beenden, während etwas wartet (Schließen in den Infobereich ist aus): still beenden oder einmal fragen? (Vorschlag: einmal fragen, nur wenn etwas wartet.)

Aus der Kritik:

7. Ein 403, über das das Konto nie hinwegkommt (keine Schreibrechte, nur der Organisator darf), oder ein aufgebrauchtes Tageskontingent: warten (das Kontingent bis zum Zurücksetzen) oder sofort ablehnen, die Änderung in der Liste behalten?
8. Wartende Änderungen an Gerät und Installation binden, damit ein kopierter portabler Datenordner oder eine zweite Desktop-Instanz sie nie erneut sendet (sondern fragt)?
9. Soll ein offenes Handy wartende Änderungen auch ohne eingerichteten Geräteabgleich nach eigener Uhr wiederholen, wie der Desktop?
10. Bis Teilen, Herauslösen, Verschieben/Kopieren, Gruppen-Übertrag und Unteraufgaben in den Kern gezogen sind (O10): ihre Schreibvorgänge vom Warten ausnehmen (sie scheitern wie heute), damit nie eine halbe Folge zurückbleibt?
11. Eine wiederkehrende Aufgabe bei Google, Todoist oder Vikunja abhaken, während der Anbieter ausgelastet ist: wartet das Abhaken zusammen mit dem Anlegen der nächsten Instanz, oder warten solche Aufgaben erst, wenn das gebaut ist?
12. Einladungsantworten (Zusagen und Absagen schicken Post an den Organisator): warten wie andere Änderungen, unter derselben Spät-Post-Regel?
13. Darf „Jetzt versuchen“ eine Wartezeit übergehen, die der Anbieter selbst genannt hat, oder nur Aperios eigene Pause?
14. Soll das Handy beim Verlassen sagen, dass etwas wartet, da eine weggewischte iOS-App bis zum nächsten Öffnen keine Hintergrundzeit bekommt?
15. Soll der Schreibschutz pro Element den heutigen pro Kalender für wartende Änderungen ersetzen, damit andere Termine im selben Kalender den Schutz aus 106 behalten?

---

## 9. Ausstehende Änderungen: takten, anhalten, weitermachen (Toni, 2026-12-17)

Tonis Wunsch: „Manche Prozesse hängen massiv davon ab, dass der Anbieter nicht zwischendrin einknickt.“ Eine Liste soll Aufrufe verzögern und staffeln, beim ersten Fehler an der Stelle anhalten und später fortsetzen. Du kannst sie einsehen, sie übersteht einen Neustart, und ihr Verhalten beim Geräteabgleich ist festgelegt. Wartezeiten richten sich nach den Vorgaben des Anbieters oder Plugins. Grundsatz: Es kommt keine zweite, „einfache“ Warteschlange neben den Bogen; der Bogen aus §1-§8 ist die Warteschlange, hier stehen Ergänzungen und Festlegungen. Zeilenangaben beziehen sich auf den Stand 9db571c6.

### 9.1 Problem

Jedes Gerät schreibt sofort und direkt zum Anbieter, ohne Journal (Desktop `src-tauri/src/commands/calendars.rs:588-614`, Handy `crates/cal-ffi/src/host.rs:3525-3613`). Bricht ein Aufruf ab, bleibt der Rest liegen. Beispiele bei 9db571c6:

- **Tagesstart von selbst (Desktop).** Der Übertrag und das Anheften fälliger Fristen schreiben alle Aufgaben gleichzeitig (`Promise.all`, `src/components/DayStartReviewChecker.tsx:339`, `src/components/DeadlinePinChecker.tsx:109`). Die Tagesmarke wird vorher gesetzt (DayStartReviewChecker.tsx:156, DeadlinePinChecker.tsx:79-80). Ein Fehler landet nur in `console.warn` (405, 126). Du hörst nichts. Die Aufgaben bleiben am alten Tag, und an diesem Tag versucht es niemand mehr. Das gleichzeitige Schreiben kann die Drosselung selbst auslösen (TODO 953). Seit Stufe 1a schreiben beide nacheinander, zuerst das Anheften, dann der Übertrag aus dem, was das Anheften geschrieben hat (wie am Handy; `DeadlinePinChecker` ist in `DayStartReviewChecker` aufgegangen): Ein Fehler hält die übrigen nicht auf, eine Auslastung hält den Rest ihres Kontos zurück. Eine Aufgabe, die das Anheften übernimmt (Frist heute, keine offene Unteraufgabe), legt der Übertrag nie ins Backlog, er trägt sie auf heute; eine Elternaufgabe mit offenen Unteraufgaben wandert wie sonst. Scheitert das Anheften bei einer liegengebliebenen Aufgabe, trägt der Übertrag sie auf heute, wo ihre Liste still überträgt; eine Liste, die fragt, fragt nach ihr.
- **Sammelknöpfe des Tagesstarts.** Am Desktop schreibt `writeAll` parallel (`shared/eventWriteError.ts:456`, `oneAtATime = false`). Das Handy schreibt nacheinander (`mobile/src/components/DayStartReviewModal.tsx:556-566`). Was scheitert, wird nur gemerkt, solange der Dialog offen ist. Seit Stufe 1a schreibt `writeAll` überall nacheinander; eine Auslastung hält den Rest ihres Kontos zurück, andere Konten schreiben weiter.
- **Nächste Runde einer wiederkehrenden externen Aufgabe.** Scheitert das Anlegen nach dem Abhaken, steht nur eine Warnung im Protokoll (`crates/host-core/src/tasks.rs:113-121`, `140-147`). Noch einmal speichern hilft nicht: Die Sperre in Zeile 69-74 verhindert jeden zweiten Lauf. Die Runde fehlt, und niemand sagt es.
- **Aufgabe mit Unteraufgaben verschieben.** Die Schleife über die Kinder endet beim ersten Fehler (`src/state/moveActions.ts:171-192`). Die übrigen Kinder bleiben in der alten Liste, ihr Elternteil ist dort schon gelöscht. Seit dem Folge-PR vom 2026-12-17 nennt der Satz die fehlenden Unteraufgaben und sagt, wie du sie von Hand nachholst (`moveStoppedSentence`); weitermachen kann Aperio den Vorgang nicht. Enkel werden nie mitgenommen (`src/components/MoveCopyDialog.tsx:155-158`).
- **Original nach dem Verschieben.** Scheitert das Löschen am Ursprung aus einem anderen Grund als Auslastung, steht nur „duplicate may exist“ im Protokoll, und das Verschieben meldet Erfolg (`src-tauri/src/commands/tasks.rs:992-999`, `calendars.rs:1049-1056`). Das Handy verschluckt den Fehler (`host.rs:4642`, `3895-3910`).
- **Exchange-Ausnahme über einen Nachbarn ziehen** (TODO 875): Ist das Löschen ausgelastet, heißt es „nur zum Teil gespeichert“. Wer danach noch einmal zieht, bekommt einen zweiten Einzeltermin.
- **Neue Serie in Schritten.** Wird die App mitten in den Löschungen beendet, steht die halbe neue Serie neben der alten, und keine Oberfläche weiß davon (TODO 308).
- **Gruppen-Übertrag.** Der Dialog weiß, was fehlt (`pending`, `lostWrites`, `createdRows`, `src/components/EventGroupCarryDialog.tsx:210-244`). Das gilt aber nur, bis er geschlossen wird.
- **Folgeschritte einer Speicherung** (Vikunja Zuständige/Eimer/Eltern, Todoist Verschieben/Abschließen, Google Tasks `/move`, Exchange-Foto, Google-Gruppenmitglieder): Sie enden als „nur zum Teil gespeichert“ und werden nie wiederholt (`crates/adapter-vikunja/src/tasks.rs:620-635`).
- **Widget und Siri.** Eine Aktion wird nach dem Versuch gelöscht, auch wenn sie scheiterte (`mobile/src/state/queuedActions.ts:103-112`, `168-172`). Niemand sagt es (TODO 278).
- **Wartezeit des Anbieters.** Vor Stufe 1b-1a lasen Google und Exchange `Retry-After`, schrieben es aber nur ins Protokoll (`crates/adapter-google/src/lib.rs:927-934`, `crates/adapter-ews/src/api.rs:118-160`), und `BusyDetail` trug keine Zeit (`crates/cal-core/src/write_refusal.rs:121-149`). Du hörst „Der Anbieter ist gerade ausgelastet. Versuche es später noch einmal.“ (`translation.json:167`) und fängst von vorn an. Seit Stufe 1b-1a reist die Zeit mit (§9.4.5a), seit Stufe 2-2c als Feld `wait_ms`, das seit 2-3d auch die Oberflächen im Fehlerobjekt bekommen (`wait=<Sekunden>` steht nur noch im Protokolltext); gesagt wird sie weiter nicht.

### 9.2 Ziel

- Ein Vorgang hält an dem Schritt an, der scheitert, und macht genau dort weiter. Das geschieht von selbst (fällige Zeit, Start, Vordergrund, Hintergrundfenster) oder wenn du es anstößt.
- Aufrufe laufen je Konto nacheinander und mit Abstand. Sammelaktionen reihen ein, statt alles auf einmal zu senden.
- Eine Wartezeit des Anbieters wird gespeichert und eingehalten; nur „Jetzt versuchen“, ein Abgleich von Hand und eine Kontoänderung übergehen sie (E10, G5, G13). Danach wächst Aperios eigene Pause.
- Nichts geht doppelt hinaus: kein zweites Anlegen und keine zweite Post. Ausnahme ist ein kopierter Datenordner (F8, §2 Grenze 5).
- Desktop und Handy zeigen dasselbe: eine Liste „Ausstehende Änderungen“, einen Zusatz an der Zeile und Ansagen für NVDA und VoiceOver. Sichtbare Markierungen nutzen nie nur Farbe.
- Die Liste übersteht Neustart und App-Update.
- Für den Geräteabgleich gelten feste Regeln. Kein Vorgang reist über den Abgleich auf ein zweites Gerät. Kein später Schritt überschreibt still, was ein anderes Gerät inzwischen geändert hat.

### 9.3 Was es schon gibt

- **Entwurf `DESIGN-write-operations.md`** (recherchiert 2026-10-19, Richtung 2026-10-23). Er enthält:
  - Schritte mit Rücknahme (§3.1)
  - `OperationsVtable` an der Plugin-Grenze (§3.2)
  - die Tabellen `write_operations`, `write_operation_steps` und `write_operation_targets` (§3.3, Zeile 56)
  - einen Planer in `host-core` mit Spur und Auslastungs-Tor je Konto (§3.4)
  - Zielzustand, Falten, Ketten und die Liste „Ausstehende Änderungen“ (§3.5)
  - 28 Korrekturen (§4), den Bogen O1-O13 (§5) und 15 offene Fragen (§8)
  - Was Toni am 2026-12-17 dazu wünscht, ist dort zum größten Teil schon angelegt. Neu sind der Takt vor einer Ablehnung, die Liste als feste Pflicht und die ausdrücklichen Regeln zum Abgleich.
- **TODO 287-297** ist der Bogen selbst. **A6 (192-197)** ist doppelt und veraltet: Es nennt als Einstieg nur den Desktop, und „Die ETag-Hälfte existiert überall“ stimmt nicht.
- **Entscheidungen 270-278** (`DESIGN.md:1555-1625`):
  - das Kennzeichen `provider-busy:` und `Error::never_landed` / `Error::after_landed` (`crates/cal-core/src/error.rs:77-97`, `198-231`)
  - Sätze ohne Dauer (272/278)
  - ein aufgebrauchtes Kontingent zählt nicht als ausgelastet (275)
  - Toni 2026-12-16 („Wie Auslastung“): Jeder spätere Fehler gilt als „zum Teil gespeichert“ (`DESIGN.md:2284-2400`).
- **Auslastungs-Pause beim Lesen**, übersteht einen Neustart: `busy_paused` (`crates/host-core/src/cache/mod.rs:2162-2194`), Migration 0046, `busy_families` je Durchlauf (`cache/refresh.rs:112-116`).
- **Schrittläufe neuer Serien:** `crates/adapter-google/src/series_create.rs` mit `Pacing::GOOGLE` und `crates/adapter-ews/src/series_create.rs`. Das Budget ist 15 s + 15 s (`crates/cal-core/src/step_write.rs:30-37`). Dazu gehört der Warte-Dialog ohne Knöpfe (`src/components/StepWriteWait.tsx`, `mobile/src/state/stepWriteWait.ts`).
- **Vorbilder für den Bau:**
  - `CacheRefresher` (eine Aufgabe je Prozess, Auslöser, `Forcing`)
  - `CacheObserver` mit TS-Typen (`crates/host-core/src/cache/observer.rs:15-27`)
  - Migrationen in `crates/aperio-db/src/sql` (Stand 53)
  - `DbHandle` mit einem Schreiber und vier Lesern (`crates/host-core/src/db.rs`)
- **Handy:**
  - Alle Schreibvorgänge laufen auf einer seriellen nativen Warteschlange (`CalFfiModule.swift:66-71`, `writeScope` in `CalFfiModule.kt:142-145`). Gleiche Wahl auf beiden Seiten erzwingt `mobile/scripts/check-ffi-bridges.mjs:754`.
  - `beginBackgroundTask` umschließt nur `createEventJson` und `updateEventJson` (`CalFfiModule.swift:235-258`).
  - Hintergrund: `BackgroundRefresh.swift` und `mobile/src/state/backgroundSync.ts`.
- **Geräteabgleich:** Das Ereignisprotokoll ist schon eine haltbare Warteschlange für lokale Daten. Dazu gehören `crates/sync-engine/src/writer.rs` und der Planer mit Pause bis 30 min (`src-tauri/src/event_log/scheduler.rs:95`). Externe Schreibvorgänge kommen nie hinein (`calendars.rs:617-634`).
- **Vorbilder für die Oberfläche:**
  - `sync_conflicts` mit `SyncConflictsDialog.tsx` und `ConflictsScreen.tsx`
  - `sync_log` mit Protokoll-Ansicht
  - die Listbox in `RemindersDialog.tsx`
  - `CacheRefreshIndicator.tsx:77`: gesperrt statt `disabled`
  - `src/a11y/Announcer.tsx` (die letzte Ansage gewinnt)
  - `mobile/src/a11y/said.ts` und `askNative.ts`
- **Was fehlt:**
  - Es gibt nirgends Wiederholen mit wachsender Pause und keine Netzerkennung (kein NWPathMonitor oder ConnectivityManager). DESIGN.md §18.3 verspricht aber eine Ansage bei Verbindungsverlust.
  - Die ABI stand bei dieser Bestandsaufnahme auf 5/5 (`crates/plugin-core/src/version.rs`; Revision 5 entfernte in der Aufräumrunde vom Dezember 2026 ungenutzte Plätze). Seit Stufe 2-2b steht sie auf 6/6 (das Fehlerobjekt); ob die Vorgänge eine weitere Revision brauchen, sagt §3.2.
  - Vorbedingungen schicken nur CalDAV, CardDAV und Google People. Google Calendar/Tasks, Graph, Vikunja und Todoist schicken keine, Exchange schreibt `AlwaysOverwrite` (`crates/adapter-ews/src/soap.rs:733`).
  - Eine eigene Google-Kennung gibt es nur bei Serien mit Löschungen (`crates/adapter-google/src/api.rs:844`) und beim Import einer fremden Einladung, deren Datei keine UID nennt (`api.rs:914`); sie wird je Aufruf neu gezogen und nicht gespeichert. Das berichtigt `DESIGN-write-operations.md:21` und `:25`.
  - Der Schreibweg existiert doppelt: Desktop-Befehle und `cal-ffi`-Host.
  - Das Routing liegt nur im Speicher und fällt auf das lokale Konto zurück (`crates/host-core/src/registry.rs:722-751`).

### 9.4 Entwurf

Grundsatz: Es kommt keine zweite, „einfache“ Warteschlange neben den Bogen. Der Bogen ist die Warteschlange. Hier stehen nur Ergänzungen und Festlegungen.

**9.4.1 Wo sie lebt.**
- Die Regeln liegen rein in `cal_core::operation`: Art, Schrittergebnis, Pause, Takt, Falten. Das Modul liest keine Uhr und ist WASM-tauglich.
- Ein Planer je Prozess liegt in `host-core`, gebaut wie `CacheRefresher`. Er hat eine serielle Spur je Konto und ein Tor je Konto für Takt und Auslastung, das er mit `CacheRefresher` teilt (aus `busy_families`/`busy_paused` wird ein Tor).
- **Auch Lesen läuft über den Planer** (E2, Toni 2026-12-19): Die Aktualisierung eines Kontos ist ein Auftrag in dessen Spur, mit demselben Takt und derselben Wartezeit wie die Schreibvorgänge; `CacheRefresher` wird ein Auftraggeber des Planers. Wie Lese- und Schreibaufträge sich die Spur teilen (Vorrang, Zusammenlegen wiederholter Leserunden), legt Stufe 4 fest; bis dahin (Stufen 1-3) beachtet das Lesen die gespeicherte Wartezeit des Kontos, auch für Bereiche, die noch nie geladen wurden (G1). Ein Abgleich, den du von Hand startest, fragt trotzdem an, wie „Jetzt versuchen“ (G5).
- Ein `OperationObserver` wie `CacheObserver` meldet die Liste an den Desktop (Tauri-Ereignis) und ans Handy (UniFFI).
- Voraussetzung: je Schreibart **eine** Funktion in `host-core` statt Desktop-Befehl plus `cal-ffi` doppelt. Sofort-Speichern und Weitermachen laufen dann durch denselben Code.
- Lokale und Gerätekalender-Schreibvorgänge werden nie eingereiht.

**9.4.2 Speichern und beschreiben.**
- Neue Migration `0055_write_operations.sql` (0054 ist das Tor aus 1b-1b-2). Sie fügt nur Tabellen an, ohne Fremdschlüssel aufs Konto.
- Je Vorgang werden gespeichert:
  - `id`, `account_id` (nie über `account_for_*` auflösen), `kind` (keine Geräte- oder Installations-Kennung, F8)
  - `state`: wartet, läuft, Frage, abgelehnt (bleibt in der Liste, bis du sie verwirfst oder erneut versuchst; E5, F7, E11), aufgegeben, gelandet oder zurückgenommen
  - `not_before_ms`, `attempts`, `last_error` (nur bereinigt, ohne URL-Abfragen und Antwortkörper)
  - `announced`, Vorgänger in der Kette, Element-Identität
  - `intent_json`/`plan_json` mit Version
- Ziele: `base_json`, `target_json`, geänderte Felder.
- Schritte: Nummer, Klasse, Zustand (offen, Versuch offen, gelandet, abgelehnt, zurückgenommen), Anker, Ergebnis.
- Die Beschreibung für die Liste baut der Kern aus Art, Titel des Ziels und Konto, zum Beispiel „Aufgabe ‚Steuer‘ auf heute legen, Vikunja“. Plan-Daten enthalten keine Geheimnisse.

**9.4.3 Fortschritt ohne Duplikate.**
- Vor jedem Senden wird „Versuch offen“ festgeschrieben. Danach werden Ergebnis und neuer Plan in **einer** Transaktion geschrieben.
- Beim Weitermachen wird ein offener Versuch zuerst geprüft (`op_check`): Gelandet geht weiter. Nicht gelandet sendet neu. Ist es nicht entscheidbar, wird es eine Frage an dich.
- Ein Register „Schritt läuft“ sperrt das Weitermachen, bis ein Plugin-Aufruf wirklich zurück ist. Ein Zeitlimit des Hosts beendet ihn nicht.
- Schlüssel werden einmal in `op_plan` gezogen und gespeichert.

**9.4.4 Idempotenz je Schritt.**

| Schritt | Neu senden? | Anker oder Prüfung |
|---|---|---|
| Ändern mit festen Werten (Status, Datum, Felder) | ja | Vorbedingung, sonst über die Kennung lesen und mit der Basis vergleichen |
| Folgeschritt „auf Soll setzen“ (Vikunja, Todoist `item_move`/close, Google Tasks `/move`, Mitglieder, Foto) | ja, allein, mit Anbieter-Kennung | nie das ganze Anlegen wiederholen |
| Löschen | ja | „weg“ gilt als erledigt |
| Exchange: Vorkommen auslassen | erst prüfen | fehlt das Vorkommen schon, antwortet `delete_series_occurrence` mit Fehler (`adapter-ews/src/api.rs:1868-1892`) |
| Anlegen CalDAV | ja, sobald UID und Ressourcenname vor dem Senden gespeichert sind (Stufe 7) | eigene UID, `If-None-Match: *`; ein 412 auf den selbst gewählten Ressourcennamen heißt „der erste Versuch kam an“ (`adapter-caldav/src/events.rs:207-217`); heute je Anlegen neu gezogen |
| Import mit `uid_to_keep`, CalDAV | UID kein einfacher Name: wie „Anlegen CalDAV“, sobald Stufe 7 den Ressourcennamen speichert; sonst nur nach Prüfung | Ist die UID kein einfacher Name, zieht Aperio den Ressourcennamen je Aufruf neu (`events.rs:172-180`), und ein 412 darauf heißt angekommen. Benennt die UID die Ressource, unterscheidet `UidTaken` nicht „mein erster Versuch kam an“ von „der Kalender hatte den Termin schon“ (`events.rs:218-229`): über die UID lesen und mit der Datei vergleichen; weicht der Termin ab, Frage |
| Import einer fremden Einladung, Google | mit der UID der Datei: nur nach Prüfung (Stufe 7); ohne: ja, sobald die gezogene UID vor dem Senden gespeichert ist (Stufe 7) | Mit `uid_to_keep` liest `import_invitation` vorher über die `iCalUID` und lehnt eine gefundene Kopie als `UidTaken` ab (`adapter-google/src/api.rs:898-910`): lesen und mit der Datei vergleichen; weicht sie ab, Frage. Nennt die Datei keine UID, zieht es je Aufruf `{uuid}@aperio` neu (`api.rs:914`); ist sie gespeichert, findet ein Lesen über die `iCalUID` den Termin wieder |
| Anlegen Google-Termin | ja, sobald die Kennung gespeichert ist | heute schickt nur eine Serie mit Löschungen eine eigene Kennung, je Aufruf neu (`api.rs:844`); ein einfaches Anlegen keine |
| Anlegen Exchange, Graph, Google Tasks/People, Vikunja, Todoist, Webex | nein | Antwort verloren = „nicht entscheidbar“ = Frage; nie über den Titel suchen |
| Nächste Runde einer Wiederholung | nur nach Prüfung | offene Instanz mit gleicher `series_id` (`host-core/src/tasks.rs:91-99`); `NewTask` im Plan |
| Serie kürzen (Teilen) | ja | frisches etag oder ChangeKey |
| Post: Einladung, Absage, Graph `/cancel`, Zusage, Datei ans Mailprogramm | nie still | Drehpunkt; verspätet nur mit Zustimmung (E12, §10) |

**9.4.5 Takt und Pause.**
- Je Konto gibt es einen Mindestabstand zwischen Aufrufen, beim Lesen wie beim Schreiben (E2, E3). Der Adapter erklärt ihn im Manifest, der Kern kennt keine Anbieter-Namen. Nach einer Auslastung wird der Abstand größer, nach Erfolgen langsam wieder kleiner.
- Sammelaktionen (Tagesstart, Kaskaden, Frist-Anheften) reihen N Vorgänge ein, statt `Promise.all` zu benutzen.
- Die Pause beginnt bei 30 s, verdoppelt sich und ist höchstens 1 h lang.
- Eine Wartezeit des Anbieters gewinnt immer über Aperios eigene Pause; nur „Jetzt versuchen“, ein Abgleich von Hand und eine Kontoänderung übergehen sie (E10, G5, G13). Sie reist in `WriteError` durch die ABI und wird als `not_before_ms` gespeichert, übersteht also einen Neustart.
- „Offline“ heißt: Verbindungsfehler, nie losgeschickt. Ohne Netzerkennung macht der Planer an den Auslösern weiter.
- Versuche allein führen nie zum Aufgeben (§3.6).

**9.4.5a Wartezeit des Anbieters (Toni, 2026-12-17).** „Wenn Google sagt: Ich bin voll, gib mir 10 Minuten, dann warten wir 10 Minuten, bevor wir die Aktionen weiter abwickeln.“
- Nennt ein Anbieter eine Wartezeit, hält die Spur seines Kontos genau so lange an, höchstens aber eine Stunde (G12; ein aufgebrauchtes Kontingent ist davon nicht betroffen, E5): kein Schritt dieses Kontos geht vorher hinaus, auch keiner eines anderen Vorgangs. Drückst du bei einem Vorgang „Jetzt versuchen“ (E10), geht er hinaus; hängt er in seiner Kette (§3.4) an Vorgängern, die noch offen sind, gehen diese zuerst. Alle anderen Vorgänge des Kontos warten weiter. Aperios eigene Pause (30 s, doppelt, höchstens 1 h) gilt nur, wo der Anbieter nichts nennt; sie verkürzt eine genannte Zeit nie.
- Der Adapter übersetzt, was sein Anbieter schickt, in eine neutrale Dauer oder einen Zeitpunkt: `Retry-After` (Sekunden oder HTTP-Datum, Google, Graph), `BackOffMilliseconds` (Exchange, `ErrorServerBusy`), `x-ratelimit-reset` (Vikunja: die Epochen-Sekunde, zu der die Grenze zurückgesetzt wird, gemessen an der `Date` der Antwort; ab Vikunja 2.7.0 kommt dazu `Retry-After` in Sekunden), `error_extra.retry_after` im Fehlertext (Todoist). CalDAV kennt nur `Retry-After`. Der Kern kennt keine Anbieter-Namen (keine Adapter-Details im Kern).
- **Plugin-Schnittstelle:** Ein Plugin muss die Wartezeit melden können. Seit Stufe 2-2c trägt `WriteError` sie als Feld `wait_ms` (ganze Sekunden, aufgerundet), auch über die Plugin-Grenze, mit der Reichweite der Auslastung (`busy.reach`, G7). Der Protokolltext des Kerns zeigt sie weiter als letztes Wort hinter `provider-busy:`, `deletions-not-kept:` und `created-may-stand:` (etwa `provider-busy: http-429 wait=600`; eingeführt in Stufe 1b-1a); das Wort schreibt nur der Kern (`WriteError::text`), und gelesen wird es nirgends mehr: Seit Stufe 2-3d bekommen die Oberflächen das Fehlerobjekt. Auch ein Schritt eines Plugin-Vorgangs (`op_step`) antwortet „warten“ mit dieser Zeit, statt selbst zu schlafen (SDK-Regel aus §3.2).
- Gespeichert wird der Zeitpunkt als `not_before_ms` am Vorgang und am Tor des Kontos; er übersteht einen Neustart. Liest der Abgleich der Daten (`busy_paused`) dieselbe Auslastung, gilt dieselbe Zeit: ein Tor je Konto für Lesen und Schreiben.
- Die Liste nennt die Uhrzeit, zu der es weitergeht („Google bittet um Geduld, weiter um 14:42“), Fehlersätze bleiben ohne Dauer (E4). „Jetzt versuchen“ übergeht auch eine genannte Zeit (E10, Toni 2026-12-19).
- Ist ein Kontingent aufgebraucht (etwa ein Tageskontingent) und nennt der Anbieter, wann es zurückgesetzt wird, wartet die Änderung bis dahin, auch wenn das lange ist (E5). Nennt er bei einem aufgebrauchten Kontingent keine Zeit, wird die Änderung abgelehnt und bleibt in der Liste. Eine gewöhnliche Auslastung ohne genannte Zeit wartet dagegen Aperios eigene Pause ab.
- Vorlauf ohne Journal (Stufe 1): Schon heute soll eine genannte Wartezeit bis in den Kern reisen und beim Lesen wie bei den Schrittläufen der Serien beachtet werden (TODO 961), damit der Abgleich nicht vorher erneut anklopft. In drei Schritten (1b-1b in acht PRs):
  - **1b-1a (gebaut 2026-12-19):** die Marke. Ein ausgelasteter Anbieter hängt die genannte Zeit als letztes Wort `wait=<ganze Sekunden, aufgerundet>` an `provider-busy:`, `deletions-not-kept:` und `created-may-stand:`, nie an `partly-saved:` (dort stand schon etwas, und der Rest gilt als Teil der Änderung). `cal_core::provider_wait` schrieb und las das Wort (seit 2-2c ist die Zeit ein Feld, und das Wort schreibt nur noch `WriteError::render`); wer das Detail las, überlas es, und `wait=401` galt nie als Anmeldefehler (seit 2-3g liest das Wort niemand mehr: ein gespeicherter Abruffehler behält es nicht). Google, Microsoft Graph, Exchange (`BackOffMilliseconds`, `Retry-After` bei 429) und Webex füllen es aus. Die Schrittläufe beim Anlegen einer Serie (Google, Exchange) merken sich von den genannten Zeiten die, die am spätesten endet (eine Regel im Kern, `cal_core::NamedWait`; eine kürzere verkürzt sie nie), die Kontaktsuche von Google und Microsoft Graph nennt bei mehreren ausgelasteten Quellen die längste (alle sind schon gefragt; Exchange überspringt eine ausgelastete Quelle seiner Suche wie bisher, und sein Gang durchs Verzeichnis endet beim ersten „ausgelastet“, damit er dem Server nichts mehr schickt), Googles Nachlesen wartet eine kurze ab und liest eine lange nicht durch, und was davon übrig ist, steht im Detail, beim Zurücknehmen wie nach einer verlorenen Antwort aufs Anlegen. Sonst beachtete noch niemand die Zeit; seit 1b-1b-1 sitzt das Zurücknehmen eine passende aus, seit 1b-1b-4 warten der Abgleich und das Nachladen der Ansichten.
  - **1b-1b:** die Sperre je Konto im Host: Der Host merkt sich die genannte Zeit, und bis dahin fragt er das Konto nicht von sich aus (Lesen, Abgleich). Toni entschied am 2026-12-19 (G1-G5, §10): Auch nie geladene Bereiche warten; eigene Speichervorgänge und Schrittläufe gehen trotzdem hinaus (bis Stufe 4 gibt es keinen Ort, an dem sie warten könnten); ein Erfolg hebt die Sperre auf; das Zurücknehmen wartet eine kurze genannte Zeit ab, die in die Geduld des Laufs passt; ein Abgleich von Hand fragt trotzdem an. Gebaut wird 1b-1b nach Stufe 2 (G8), dann liest die Sperre die Wartezeit als Feld von `WriteError`. Wie weit sie reicht, sagt der Adapter (G7): Exchange das ganze Postfach, Google nur den ausgelasteten Teil (Kalender, Aufgaben, Kontakte). Bei CalDAV hält die Sperre Kalender und Aufgaben getrennt (entschieden 2026-12-20): CalDAV meldet die Datenart des Aufrufs, weil Adressbücher auf einem eigenen Server liegen können, und die andere Datenart trifft das „ausgelastet“ einmal selbst. Wo eine Antwort ein „ausgelastet“ schluckt, weil das Ergebnis trotzdem steht, reist bis jetzt keine Zeit; ob die Sperre sie auf anderem Weg erfährt. Solche Stellen: Graphs Löschen nach einem gelungenen `/cancel`, die Kontaktsuche mit einer antwortenden Quelle, das Kontaktfoto nach dem Anlegen (Google, Graph, Exchange), die Eingeladenen einer Besprechung bei Webex (`invitees_for`, beim Nachschlagen), bei Google das Aufräumen geänderter Vorkommen nach dem Ändern einer Serie („dieser und alle folgenden“, oder ihre Wiederholung entfernt), das Löschen des Originals nach dem Verschieben bei jedem Adapter (`host-core/src/moves.rs`, `original_kept`, und `removeOriginalAfterCopy`), ein Teil, den die Kopie beim Verschieben ohne sich anlegt (`LeftOut`; der Kern lässt seine Zeit weg), die Kontaktsuche über alle Konten (`search_external_contacts` verwirft jeden Fehler), bei CalDAV die Suche in den Adressbüchern (überspringt jedes Buch, das nicht antwortet, auch ein ausgelastetes), die eigene Adresse (`current_user_email`, ebenso bei Google und Graph), die Probe auf Einladungen beim Erkunden des Servers (die Kalender stehen trotzdem; `Discovery::apply_scheduling` verwirft ihre Zeit, erst eine spätere Probe nennt sie) und beim Umstellen eines per Datei eingeladenen Termins das Nachlesen des ETags und das Zurückholen der Gäste, bei Exchange die Kontaktsuche (Ordner und globale Adressliste), die Zonen des Servers (`server_time_zones`), das Lesen vor dem Ändern eines einzelnen Termins (er wird trotzdem geschrieben), das Wegräumen der Anfrage beim Übernehmen einer Einladung und nach dem Wiederherstellen von Löschungen beim Ändern das Nachlesen der Serie, die Proben und das erneute Löschen der Vorkommen und der ChangeKey, bei Todoist die Namen der Zugewiesenen nach dem Lesen der Aufgaben. Keine solche Stelle, sondern die Regel aus 1b-1a: Wo nach einem „ausgelastet“ etwas gelandet ist (teilweise gespeichert) oder ein Gang unsicher endet, geht keine Zeit mit. Kartiert am 2026-12-20 (`wf_07b83d79-df0`, Fragen G12-G15) und in fünf PRs geschnitten, ein sechster kam dazu (1b-1b-3b), und 1b-1b-5 wurde in drei geteilt (5a, 5b, 5c): 1b-1b-1 das Zurücknehmen sitzt eine kurze genannte Zeit aus (G4); 1b-1b-2 die Regel des Tors im Kern (liest keine Uhr) und sein Speicher je Gerät (eine eigene Tabelle, mit dem Konto gelöscht, übersteht einen Neustart; eine Zeit über einer Stunde wird gekürzt, G12); 1b-1b-3 jeder Aufruf eines Adapters an beiden Geräten setzt das Tor oder hebt es auf (ein Beobachter an der Registry; aufheben nur Aufrufe, die beim Anbieter ankamen; er hält nie etwas auf, G2); 1b-1b-3b ein Schrittlauf bringt die Antwort mit, deren Zeit er trägt, damit Exchange das ganze Postfach hält (G7); 1b-1b-4 der Abgleich und das Nachladen der Ansichten warten, auch nie geladene Bereiche (G1), ein Abgleich von Hand und eine Kontoänderung fragen trotzdem (G5, G13), und die Pause aus Entscheidung 271 folgt dem Tor, wo der Anbieter eine Zeit nannte; 1b-1b-5 fragt der Rest nicht mehr von sich aus: die Erinnerungen und die eigene Person einer Aufgabenliste, am Desktop die Abschnitte einer Liste, am Handy das Beitreten zu einem Datensatz und eine erteilte Kalenderberechtigung, die bis dahin jedes Konto von Hand abgleichen; die Vorschläge für Antwortadressen lassen wartende Konten aus. Was du selbst öffnest, fragt (G14). Ein „ausgelastet“, das der Host schluckt, merkt sich der Beobachter vorher; eines, das ein Plugin in sich schluckt, kostet bis Stufe 4 eine Anfrage mehr.
    - **1b-1b-1 (gebaut 2026-12-20):** Das Zurücknehmen einer neuen Serie sitzt vor seiner ersten Anfrage aus, was von der genannten Zeit noch übrig ist, wenn es mit der langsamsten Anfrage bis dahin, mindestens aber der Zeit, die seine erste Anfrage immer bekommt (226), in die Zeit fürs Zurücknehmen passt; so endet auch diese Anfrage noch darin (G4; eine Regel im Kern, `cal_core::take_back_wait`, für Google und Exchange). Eine längere wartet es nicht ab: Die erste Anfrage geht wie bisher sofort hinaus (Entscheidung 226). Hörbar nichts anders; der Anbieter bekommt eine Anfrage weniger, solange er um Geduld bittet.
    - **1b-1b-2 (gebaut 2026-12-20):** Das Tor steht, ohne Leser bis 1b-1b-4. Seine Regeln liegen im Kern (`cal_core::account_gate`, liest keine Uhr), seine Einträge in der Tabelle `account_gates` (Migration 0054), je Konto eine Zeile fürs ganze Konto und eine je Datenart (`host_core::account_gate::AccountGates`, ohne Kopie im Speicher). Sie bleiben auf dem Gerät (nie abgeglichen, nicht im Schnappschuss, E6), gehen mit dem Konto und überstehen einen Neustart. Ein „ausgelastet“ mit genannter Zeit hält so weit, wie der Anbieter sagt (G7); eines, dessen Reichweite dieser Stand nicht lesen kann (ein Wort eines späteren Plugins), hält das ganze Konto, wie der Kern es überall liest; ein Aufruf ohne Datenart (Besprechungsanbieter) hält das ganze Konto. Der Ausgang eines Schrittlaufs hält so weit, wie die Antwort reichte, deren Zeit er trägt (seit 1b-1b-3b); ein Ausgang ohne sie (ein Plugin von vorher) hält die Datenart seines Aufrufs, und die anderen treffen das „ausgelastet“ einmal selbst. Das spätere Ende gewinnt, nach derselben Regel wie im Schrittlauf (`NamedWait`); eine Zeit über einer Stunde wird auf eine gekürzt, und das Protokoll sagt es (G12). Ein Erfolg hebt die Zeile seiner Datenart und die des Kontos auf, wenn sein Aufruf nicht vor dem letzten „ausgelastet“ mit genannter Zeit dieser Zeile begann (G3). In einem Prozess wartet ein Erfolg auf ein solches seines Kontos, das gerade gespeichert wird, und die Vermerke eines Kontos werden in der Reihenfolge ihrer Zeiten gespeichert; Konten warten nie aufeinander. Ein zweiter Prozess auf derselben Datei wird beim Schreiben abgewartet, nicht überschrieben (`BEGIN IMMEDIATE`); auf seine Vermerke wartet ein Erfolg nicht. Zur Uhr: Jede Zeile hat einen Bezug, den Zeitpunkt ihres letzten Vermerks (`anchored_at_ms`). Liegt die Uhr bis zu einer Minute davor, gilt das als gleichzeitig (ein Vermerk oder Erfolg liest seine Uhr, bevor er auf die Datenbank wartet, und ein anderer Prozess kann inzwischen vermerken), nicht als zurückgestellt. Liegt sie weiter davor, wurde sie zurückgestellt: Eine Zeit, die ein Lesen schon ablaufen sah, bleibt abgelaufen, wie oft die Uhr auch zurückgeht; eine, die bis dahin niemand ablaufen sah, hält ab dem ersten Lesen danach höchstens so lange, wie sie ab dem Bezug hielt, und das Lesen speichert das mit sich selbst als neuem Bezug, sodass auch eine zweite Rückstellung nicht länger hält. Danach lässt sich kein Aufruf mehr gegen den Vermerk ordnen, und jeder Erfolg hebt die Zeile auf. Eine kleinere Rückstellung oder eine auf einen Moment nach dem Bezug ist von vergangener Zeit nicht zu unterscheiden und verlängert die Zeit um sich, nie über eine Stunde ab jetzt, oder ab dem Bezug, wo die Uhr einen Moment davor liegt. Ein Lesen wartet nie auf die Schreibverbindung der Datenbank, auch nicht innerhalb eines eigenen Schreibens: Ist sie belegt, speichert erst ein späteres Lesen, wie die Zeit jetzt steht, und bis dahin läuft eine nach einer Rückstellung neu angesetzte Zeit ab jedem Lesen neu. Ein Lesen, dessen Zurückschreiben scheitert, antwortet trotzdem und sagt es im Protokoll. Die Zeile merkt sich auch, was der Anbieter antwortete (das Wort aus `BusyDetail`), damit ein zurückgehaltener Durchlauf später wie heute als ausgelastet zählen kann (G15); wo das Wort fehlt (ein Schrittlauf eines Plugins von vorher, eine Ablehnung ohne lesbare Antwort) oder dieser Stand es nicht kennt (eine Zeile eines späteren Stands), zählt er seit 1b-1b-4 mit `server-busy` (`account_gate::held_answer`). Hörbar nichts.
    - **1b-1b-3 (gebaut 2026-12-20):** Jeder Aufruf eines Adapters sagt dem Tor, was er traf, an beiden Geräten. Die Registry legt um jeden Kalender-, Aufgaben-, Kontakt- und Besprechungsadapter eines Kontos einen Beobachter (`host_core::gate_observer`); Desktop und Handy reichen ihr das Tor (`AdapterRegistry::with_data_dir`). Ein Fehler mit genannter Zeit setzt das Tor, so weit die Antwort reicht (G7); ein Aufruf eines Besprechungsanbieters hat keine Datenart und hält das ganze Konto. Ein Erfolg hebt es auf (G3), aber nur bei Aufrufen, die immer beim Anbieter fragen: Termine, Aufgaben und Änderungen lesen, Besprechungen auflisten, jedes Schreiben. Den Inhalt eines iCal-Abos hält sein Plugin eine halbe Minute, aber nie über ein „ausgelastet“ hinaus: Er zählt als Antwort des Abos. Aufrufe, die aus dem Speicher, mit einem Vorgabewert oder ohne Frage antworten können, heben nichts auf: die Listen der Kalender, Aufgabenlisten und Adressbücher und die Kontakte einer Liste (Plugins halten sie einige Minuten, Googles Adressbücher stehen fest), die eigene Adresse und Person, Suchen, Mitglieder und Freigaben einer Liste, Abschnitte, ein Kontaktfoto, das Leeren des Kontakt-Zwischenspeichers (es fragt nichts), Frei/Gebucht, eine über ihren Link nachgeschlagene Besprechung (ein leerer Link fragt nichts). Die Zeilen einer Serie und eine Besprechung über ihre Kennung fragen zwar immer, sind aber selten und setzen das Tor nur. Ein gelungenes Verschieben hebt auf; traf sein Nachlesen danach ein „ausgelastet“ mit Zeit, setzt das das Tor ab da wieder. Der Beobachter hält nie einen Aufruf vor dem Anbieter auf (G2). Was er sah, speichert er, bevor er die Antwort weitergibt: Ein Vermerk und ein Erfolg, der eine Zeile seiner Datenart oder des ganzen Kontos findet, warten dafür auf die Schreibverbindung der Datenbank (jedes Schreiben in diesem Prozess, und über `BEGIN IMMEDIATE` das eines anderen Prozesses); ein Erfolg ohne solche Zeile liest nur, wartet aber wie jeder Erfolg auf einen Vermerk seines Kontos, der gerade gespeichert wird, und auf eine Antwort ohne Zeit, die gerade einen abgelaufenen Eintrag räumt (seit 1b-1b-4, `AccountGates::unnamed`, Prüfrunde 3). Seit 1b-1b-4 warten die Leser. Ein „ausgelastet“, das der Host schluckt (das Original nach dem Verschieben, die Kontaktsuche über alle Konten), sieht er vorher und merkt es sich; eines, das ein Plugin in sich schluckt, erreicht ihn nicht (TODO, bis Stufe 4). Wächtertests in `host-plugins` prüfen, dass der Beobachter jede Methode der vier Adapter-Schnittstellen an dieselbe Methode weiterreicht, einmal, mit der Datenart seiner Schnittstelle und mit der Antwort, die seine Tabelle nennt (hebt auf oder nicht), auch die ohne Anfrage, und dass die Registry jede Schnittstelle, die sie aus einem Plugin einträgt, hinter den Beobachter ihrer Art legt: Nur ihre `insert_*` bauen und speichern sie, und zwar das, was der Beobachter zurückgab, und die Proben bauen sie nur. Der Gerätekalender, den der Host selbst baut, fragt keinen Anbieter und bleibt ohne; der Kalender aus den Besprechungen eines Kontos liest durch den Beobachter seiner Besprechungen. Das Prüfen der Einstellungen eines Kontos vor dem Speichern (`probe_account`) geht am Tor vorbei: Es fragt mit den Werten des Formulars, die einen anderen Server nennen können. Hörbar nichts.
    - **1b-1b-3b (gebaut 2026-12-20):** Ein Schrittlauf bringt die Antwort mit, deren Zeit er trägt. Sein Ausgang (`deletions-not-kept`, `created-may-stand`) behält neben der Zeit das „ausgelastet“, das sie nannte, mit Wort und Reichweite (`WriteError::wait_busy`, im Plugin-Objekt `wait_busy`, nicht im Text fürs Protokoll); er bleibt dabei ein Rest oder eine Ablehnung des Schrittlaufs, nie ein „ausgelastet“. Ohne Zeit fällt die Antwort weg. Das Tor hält damit so weit, wie diese Antwort reichte (G7): bei Exchange das ganze Postfach, bei Google die Kalender, und nach einer Antwort des Anmeldedienstes das ganze Konto. Von zwei genannten Zeiten behält der Lauf die, die später endet, mit der Antwort, die sie nannte (`NamedWait`): Zeit und Antwort bleiben beisammen, sodass das Tor keine Datenart länger oder weiter hält, als eine Antwort bat. Ein Ausgang trägt eine Zeit, die kürzere fällt weg: Endet die Zeit fürs ganze Konto später als die, um die eine Datenart gebeten wurde, bleibt die des Kontos, und ein Erfolg einer anderen Datenart hebt sie auf (G3), bevor die weggefallene geendet hätte; die Datenart trifft ihr „ausgelastet“ dann einmal selbst (Prüfrunde 2). Ein Wort, das dieser Stand nicht kennt, liest der Kern als `server-busy`, so weit die Antwort reichte, oder fürs ganze Konto, wo auch das nicht zu lesen ist, nach einer Regel in der Ablehnung wie hinter einer Zeit (`WriteError::parts_of`, Prüfrunde 2; bis dahin hielt eine Ablehnung in einem unbekannten Wort das ganze Konto, was sie auch sagte). Hörbar nichts.
    - **1b-1b-4 (gebaut 2026-12-20):** Aperios eigenes Lesen wartet. Solange das Tor eine Datenart eines Kontos hält, fragt der Abgleich sie nicht, weder ihre Liste noch ihre Behälter, und das Nachladen der Ansichten fragt sie nicht, weder für einen alten Stand noch für einen nie geladenen Bereich (G1; `CacheStore::held`, an beiden Geräten derselbe Code in `host-core`). Ein Abgleich von Hand fragt trotzdem, „Kontakte jetzt abgleichen“ für die Kontakte und eine Kontoänderung für ihr Konto (G5, G13; das sagt `Forcing`, das schon festhält, wer den Durchlauf wollte); was du selbst öffnest, fragt ohnehin (G14). Eine Runde, die das Tor zurückhielt, zählt wie eine, die auf Auslastung traf (G15): auf jedem Behälter der Datenart, der zuletzt ausgelastet war, sonst auf ihrer Liste, mit dem Wort, das das Tor behielt, und wo es keines behielt, mit `server-busy` (`account_gate::held_answer`). Hält eine Zeit, die mitten im Durchlauf genannt wurde, einen Behälter zurück, zählt die Runde dort (Prüfrunde 1). Die Zeile sagt also ab der zweiten automatischen Runde „Anbieter ausgelastet“, und Runden weniger als eine Minute auseinander zählen einmal. Ein Durchlauf, der jedes Konto zurückhielt, endet wie einer, den der Anbieter abwies, zuerst mit „beendet“, ab der zweiten Runde mit „konnte nicht aktualisiert werden“, nie mit „aktualisiert“ (Prüfrunde 1); einer, der nichts fragte und nichts zurückhielt (Kontakte ohne Adressbuch), heißt nicht „nichts konnte aktualisiert werden“. Die Pause aus Entscheidung 271 folgt dem Tor: Solange ein Eintrag fürs Konto oder die Datenart steht, gilt sie nicht, sodass nach Ablauf der Zeit das nächste Lesen fragt, auch für einen Behälter, der seit einer Auslastung angehalten war; eine Antwort ohne Zeit räumt einen abgelaufenen Eintrag, so weit sie reicht, und die Pause gilt wieder (`AccountGates::unnamed`, der Beobachter ruft es). Eine Auslastung mit genannter Zeit und eine zurückgehaltene Runde halten nach 271 nichts an; ist der Eintrag weg, auch von einem Erfolg aufgehoben, fragt das nächste Lesen jedes solchen Behälters (Prüfrunde 1). Einen Behälter, den 271 schon vor der Zeit anhielt, lässt eine zurückgehaltene Runde der Pause, und eine mitten im Durchlauf genannte Zeit zählt die Runde wie eine Auslastung nur einmal, auf dem ersten Behälter, den sie zurückhielt, nie auf den Abschnitten einer Liste (Prüfrunde 2), auch wenn der Durchlauf mehrere Behälter zugleich zurückhält (Prüfrunde 4); was sie sonst erreicht, spart der Durchlauf dann, nur nicht die Datenart, die er von Hand liest, etwa die Adressbücher von „Kontakte jetzt abgleichen“ in einem zusammengelegten Durchlauf (G5, Prüfrunde 3). Dass das Tor einen Behälter regelt, steht nur im Speicher: Nach einem Neustart hält 271 ihn wieder an, bis der Abgleich ihn liest. Nach einer Antwort fürs ganze Konto spart ein Durchlauf auch dessen andere Datenarten, ihre Listen eingeschlossen. Hörbar: Während einer genannten Wartezeit fragt Aperio das Konto nicht von sich aus (nur die Erinnerungen und die eigene Person einer Aufgabenliste fragen bis 1b-1b-5 noch, am Desktop die Abschnitte einer Liste bis 1b-1b-5b; am Handy gleichen das Beitreten zu einem Datensatz und eine erteilte Kalenderberechtigung bis dahin jedes Konto von Hand ab, und die Vorschläge für Antwortadressen fragen jedes Konto, sobald du eine Einladung als Datei verschickst oder die Antwortadresse eines Kalenders einstellst, Prüfrunden 3 und 4), die Warnung kommt wie bisher, und ihr Hinweis sagt an beiden Geräten, dass Aperio eine genannte Wartezeit erst abwartet; die gesprochene Warnung am Handy sagt „versucht es von selbst erneut“ wie am Desktop. Ein Durchlauf, der jedes Konto zurückhielt, sagt nicht „aktualisiert“.
    - **1b-1b-5:** Was Aperio sonst noch von sich aus fragt (Kartierung 2026-12-20), in drei Teilen.
      - **5b (gebaut 2026-12-20):** Am Desktop liest eine Liste ihre Abschnitte weiter beim Anbieter, solange das Tor ihr Konto nicht hält. Hält es, liest der Desktop, was der Zwischenspeicher behält, auch einen Stand, den ein Schreiben als veraltet markierte, und fragt nicht (G1, `swr::sections_unless_held`, `CacheStore::ever_loaded`). Eine Liste, deren Abschnitte nie gelesen wurden, antwortet dann mit dem, was das Tor behielt, wie der ausgelastete Anbieter selbst: Die Abschnittsauswahl sagt es, und ein späteres Lesen versucht es wieder, beim Anbieter, sobald das Tor loslässt. Das Lesen nach dem Schreiben eines Abschnitts beim Anbieter fragt trotzdem, es gehört zum Schreiben (G2); die Farbe eines Abschnitts bleibt auf dem Gerät, das Lesen danach wartet wie jedes andere (Prüfrunde 1). Damit der Zwischenspeicher hält, was zuletzt galt, behält er, was der Desktop beim Anbieter liest, wie beim Abgleich (Prüfrunde 1). Einen neu angelegten, umbenannten oder gelöschten Abschnitt schreiben beide Geräte gleich hinein (`CacheStore::write_through_section`), auch wenn das Lesen danach scheitert, und ein Lesen, das vorher begann, landet nicht darüber (`CacheStore::replace_sections_if_current`, Prüfrunde 2). So zeigt eine spätere Wartezeit, auch nach einem Neustart, den Stand nach dem Schreiben (277). Meldet der Abgleich geänderte Abschnitte einer Liste, die eine Ansicht schon las oder zu lesen versuchte, liest der Desktop sie neu, wie das Handy (Prüfrunde 2); eine Liste, deren Anbieter keine Abschnitte kennt, fragt er gar nicht (sie hat keine, und ein wartendes Konto antwortete sonst „ausgelastet“). Ganz aus dem Zwischenspeicher wie am Handy liest der Desktop die Abschnitte nicht: Dann könnte die Auswahl nicht mehr sagen, warum eine nie gelesene Liste keine zeigt (das fehlt am Handy, TODO).
      - **5a (geplant):** Die Erinnerungen eines wartenden Kontos kommen aus dem Zwischenspeicher, an beiden Geräten (`host_core::reminders`), und seine eigene Person in einer Aufgabenliste fragt Aperio dann nicht (`task_current_user`).
      - **5c (geplant):** Am Handy erzwingt eine erteilte Kalenderberechtigung nur die Gerätekonten und das Beitreten zu einem Datensatz keines; die Vorschläge für Antwortadressen lassen wartende Konten aus.
      - Offen für Toni: eine gespeicherte eigene Person je Konto, Erinnerungen nach einem Lesefehler ohne Zeit, die Kontaktsuche über wartende Konten.
  - **1b-2 (gebaut 2026-12-19):** CalDAV, Vikunja und Todoist füllen die Marke aus, jeweils nur bei einer Antwort, die nichts getan hat. CalDAV: `Retry-After` bei 429 und bei der 503 eines Lesens; die Antwort auf einen wiederholten Schreibvorgang und die 503 eines Schreibvorgangs nennen keine (beide sind unsicher). Ein Gang über alle Kalender endet beim ersten „ausgelastet“ und nimmt dessen Zeit mit; ein Server beantwortet sie alle. Nur wo vorher ein Kalender unsicher antwortete oder eine wiederholte Löschung 404 bekam, bleibt der Gang unsicher und nennt keine Zeit. Vikunja nur bei 429 (Entscheidung 274): die spätere von `Retry-After` (ab Vikunja 2.7.0 schickt Vikunja ihn selbst, sonst ein Proxy davor) und `x-ratelimit-reset`. Todoist nur bei 429: die längere von `Retry-After` und `error_extra.retry_after`; eine Zeit bei einem Anmeldefehler oder in einem gescheiterten Sync-Befehl zählt nicht. Ein Teil, den eine Kopie beim Verschieben ohne sich anlegt (`LeftOut`), nennt seine Ursache ohne Zeit: die Kopie steht, also wartet niemand auf ihn (eine Regel im Kern, `LeftOut::new`). Die iCal-Abos lasen eine 429 bis dahin als Netzfehler; Toni entschied, dass sie „ausgelastet“ werden (G6), gebaut 2026-12-19 als eigener kleiner PR: eine 429 und eine 503 mit `Retry-After` (gleich welcher Wert) gelten als ausgelastet, mit der Zeit, die `Retry-After` nennt (`adapter-ical`, `busy_answer`). Ein Abo wird nur gelesen, also hat keine der beiden Antworten etwas getan; eine 503 ohne `Retry-After` bleibt ein Netzfehler.

**9.4.6 Start, Stopp, Neustart.**
- Beim Start: JSON hochstufen (§3.8), die Laufzeit-Sperre nehmen (läuft schon ein Planer auf dieser Datenbank, bleibt der neue still), offene Versuche prüfen, dann die Spuren starten.
- Desktop: Der Planer startet in `setup()` neben `cache_refresh::start` (`src-tauri/src/lib.rs:1059`), dazu ein Zeitgeber. Beim Beenden fragt Aperio einmal, wenn etwas wartet (`ExitRequested`, `lib.rs:1168-1193`, F6).
- Handy:
  - Auslöser sind `Host::open`, Vordergrund, Abgleich, die Hintergrundrunde (`backgroundSync.ts`) und `BGAppRefresh`.
  - Die Liste bekommt eigene native Warteschlangen auf beiden Plattformen, nicht `slowQueue`, mit Eintrag in `check-ffi-bridges.mjs`.
  - iOS: Hintergrundzeit je Schritt (`beginBackgroundTask`).
  - Android: zur Parität ein einmaliger WorkManager-Auftrag, solange etwas aussteht (E15).
  - iOS: Reicht die Zeit beim Verlassen nicht, kommt eine Benachrichtigung „N Änderungen stehen noch aus. Öffne Aperio, damit sie ankommen.“ (F14). Unter Android schickt der Hintergrund-Auftrag sie ohne dich (E15).
  - Ein offenes Handy wiederholt zur fälligen Zeit auch ohne eingerichteten Geräteabgleich (F9).
- Pausieren und Fortsetzen geht je Konto. Der Zustand bleibt auf dem Gerät.

**9.4.7 Was du siehst und tun kannst.**
- **Desktop:**
  - eine eigene Seite „Ausstehende Änderungen“ in den Einstellungen (master/detail wie die übrigen Seiten) mit einer Listbox mit `aria-activedescendant`, gruppiert je Konto. Die Kopfzeile sagt den Zustand, zum Beispiel „pausiert, Google ausgelastet, nächster Versuch um 14:32“.
  - Öffnen **nur über die Einstellungen** (E8, Toni 2026-12-19): kein Knopf in der Werkzeugleiste, kein eigenes Tastenkürzel. Der Zusatz an der Zeile und die Ansagen bleiben.
- **Handy:**
  - eigener Bildschirm in den Einstellungen über „Synchronisation“, mit Anzahl im Namen
  - ein Zusatz im Namen des Knopfs `SyncStatusButton`, mit der Uhrzeit des nächsten Versuchs, wenn alles wartet (E4)
  - ein Abzeichen am Einstellungs-Tab nur, wenn eine Entscheidung nötig ist
  - „Verwerfen“ bestätigst du über `askNative` mit `destructive`.
- **An der Zeile, auf beiden Geräten:** „, noch nicht gesendet“, „, wird gelöscht“, „, wartet auf deine Entscheidung“, „, Änderung nicht gespeichert“, dazu eine sichtbare Marke. Der Editor zeigt das Ziel mit Hinweis.
- **Ansagen:**
  - Beim Speichern ein Satz: „Auf diesem Gerät gespeichert. Aperio schickt es an …, sobald … antwortet.“
  - Eine Pause wird einmal je Konto-Wechsel höflich gesagt, nie bei jedem Versuch.
  - Gelandetes wird gesammelt höflich gesagt.
  - Frage, Ablehnung oder „aufgegeben“: am Desktop bestimmt, am Handy `announceForAccessibility` plus Abzeichen. Im Hintergrund kommt eine Benachrichtigung, die die Liste öffnet. Was noch nicht gesagt wurde, kommt einmal beim nächsten Vordergrund.
  - Mehrere Sätze immer in **eine** Ansage fassen.
- **Knöpfe je Vorgang:**
  - Jetzt versuchen (gesperrt statt `disabled`)
  - Pausieren
  - Verwerfen (bei teilweise Gesendetem mit den Kosten der Rücknahme)
  - Öffnen
  - Entscheiden (meins, deins, beide; Karten wie bei Abgleich-Konflikten, aber eine eigene Liste)
  - Details: Felder alt → neu, erledigte und offene Schritte, Fehler in Worten über die geteilten Helfer
- Erledigtes bleibt als kurzer Verlauf, gekürzt wie `sync_log`.

**9.4.8 Geräteabgleich (Empfehlung).**
1. **Das Journal bleibt auf dem Gerät.** Es kommt nie ins Ereignisprotokoll und nie auf `SYNC_WHITELIST`. Gründe:
   - Der Sync-Speicher kennt kein Vergleichen-und-Setzen (`DESIGN.md:4148`), zwei Geräte könnten also denselben Vorgang ausführen.
   - Zugangsdaten reisen nur mit E2E.
   - Gerätekalender reisen nie.
   - Die Lösung mit einem Hauptgerät ist verworfen (§19.12).
2. **Keine Bindung an Gerät oder Installation** (F8, Toni 2026-12-19): Wer den Datenordner hat, macht weiter; ein kopierter Ordner kann eine Änderung ein zweites Mal senden. Nur zwei Planer, die zur selben Zeit auf derselben Datenbank laufen, hält eine Laufzeit-Sperre in SQLite auseinander.
3. **Lokale Schritte zusammengesetzter Vorgänge:**
   - Das Abgleich-Ereignis kommt als Ausgangs-Zeile in dieselbe Transaktion (§4.13).
   - Die Zeilen-Uhr wird beim Einreihen gemerkt und vor dem lokalen Schritt verglichen. Grund: `EventLogWriter::append` stempelt eigene Ereignisse immer neuer als alles Bekannte (`crates/sync-engine/src/writer.rs:167-187`). Ein später Schritt schlüge sonst die Änderung eines anderen Geräts.
   - Hat sich die Zeile geändert oder ist sie gelöscht, wird der Vorgang eine Frage.
4. **Vorläufige Kennungen** kommen nie in abgeglichene Nebentabellen (Gruppen, eigene Erinnerungen). Diese Nebenänderungen werden Schritte nach dem Landen.
5. **Vor jedem Weitermachen** die Vorbedingung senden, wo der Anbieter sie kennt. Sonst über die Kennung lesen und vergleichen. Dasselbe Feld fragt. Das schützt Änderungen anderer Geräte und der Web-Oberfläche.
6. **Andere Geräte erfahren nichts** (E6, Toni 2026-12-19): keine Anzahl in `meta.json`, keine Liste im Protokoll.
7. Planer und Abgleich-Runde blockieren sich nicht gegenseitig. Der Pause-Zustand kommt nicht auf die Abgleich-Liste. Eine Regel „aufgeben nach Tagen“ oder ein Fenster für späte Post gibt es nicht (E11, E12).

**9.4.9 Konto entfernen.**
- Lokal (`src-tauri/src/commands/accounts.rs:688-745`): Vor `repo.delete` (725) kommt eine Ja/Nein-Frage: „N Änderungen an diesem Konto warten noch. Trotzdem entfernen?“ Danach werden die Vorgänge „aufgegeben“ und bleiben lesbar.
- Über den Abgleich: Der Haken sitzt bei `register_synced_accounts`/`unregister_removed` (`src-tauri/src/event_log/scheduler.rs:369-410`, `registry.rs:375`, Handy `host.rs:2100-2108`). Die Vorgänge werden „aufgegeben“, bestimmt angesagt.
- Geänderte Konto-Daten über den Abgleich machen einen Vorgang zur Frage (§4.26).
- Kommen Zugangsdaten an (`register_missing`, `registry.rs:365`), weckt das Vorgänge, die auf eine Anmeldung warten.

**9.4.10 Spätere Änderungen am selben Element.**
- Falten, solange noch nichts gesendet ist. Sonst hängt sich höchstens ein Nachfolger an (§3.5).
- Schreibschutz je Element statt je Kalender (`EventWriteTicket`, `crates/host-core/src/event_write.rs:16-46`; §4.1). Sonst schaltet ein wartender Vorgang Entscheidung 106 stundenlang für den ganzen Kalender ab.
- Eine stabile Identität ist nötig, weil sich Exchange-ChangeKey und Graph-Kennungen beim Verschieben ändern.

### 9.5 Stufen

Jede Stufe ist eine PR-Reihe, und jeder PR hält Desktop und Handy gleich.

- **Stufe 0, Aufräumen (1 PR, nur Doku; gebaut 2026-12-19):**
  - A6 in Zeile 287 aufgehen lassen.
  - `DESIGN.md:354`, `1721`, `2498`, `3822-3824`, `3843` als „geplant“ kennzeichnen.
  - `DESIGN-write-operations.md:21/25` berichtigen (Google-Kennung) und §9 aus diesem Text anlegen.
  - TODO 991 berichtigen: Termine laufen schon auf `writeQueue`. Offen ist nur noch, dass ein langsames Schreiben jedes andere Schreiben aufhält.
  - Fragen stellen.
- **Stufe 1, Vorlauf ohne Journal (geplant 4 PRs: 1a, 1b-1a, 1b-1b, 1b-2; dazu einer für G6, und 1b-1b wird in fünf gebaut):** Sammelknöpfe und Tagesstart-Automatik am Desktop schreiben nacheinander (TODO 953; gebaut als 1a am 2026-12-19: `writeAll` schreibt immer nacheinander, eine Auslastung hält den Rest ihres Kontos zurück, andere Konten und andere Fehler halten nichts auf; Übertrag und Anheften gehen am Desktop und am Handy durch `writeAll`, lesen jede Aufgabe vor dem Schreiben frisch und lassen eine offene oder seitdem geänderte liegen; das Anheften läuft zuerst, und der Übertrag legt eine Aufgabe, die das Anheften übernimmt, nie ins Backlog). Die Wartezeit des Anbieters reist bis in den Kern, auch über die Plugin-Grenze, und wird beim Lesen und in den Schrittläufen beachtet (TODO 961, §9.4.5a).
- **Stufe 2, Fehler als Daten und ein Schreibweg (O1, geplant 6 PRs, gebaut in 12 bis 2026-12-20):** `WriteError` mit `landed`, Wartezeit und der Klasse „nie losgeschickt“, ABI 6. Je Schreibart eine Funktion in `host-core`, zuerst `update_task` (gebaut in 2-1); die übrigen Arten kommen mit der Stufe, die sie zuerst braucht, spätestens mit Stufe 4 (TODO). Kartiert am 2026-12-19 (`wf_35c7306c-24b`): 2-1 `update_task` als eine Funktion in `host-core` für beide Geräte, noch auf dem heutigen Fehler; 2-2 `WriteError` als Daten im Kern und über die Plugin-Grenze (ABI 6, jede Schnittstelle), die Oberflächen bekommen noch den heutigen Text, in vier PRs (geplant am 2026-12-19, `wf_48728ce9-7fd`): 2-2a die Geräte reichen den Fehler des Kerns, wie er ist, 2-2b ABI 6 trägt jeden Fehler als JSON, 2-2c Ablehnungen, Auslastung (mit ihrer Reichweite, G7) und Wartezeiten werden Daten, 2-2d „zum Teil gespeichert“ und „nie losgeschickt“ werden Daten; 2-3 die Oberflächen lesen `WriteError` (Desktop, Android, iPhone, geteiltes TS), die Wort-Marken fallen weg. „Nie losgeschickt“ reist nur als Daten mit (G9). Danach 1b-1b (G8).
  - **2-1 (gebaut 2026-12-19):** `host_core::task_write::update_task` ist der eine Weg für eine bearbeitete Aufgabe, ein Verschieben eingeschlossen; der Desktop-Befehl `update_task` und `Host::update_task_json` am Handy reichen nur noch hinein und hinaus. Was nur ein Gerät tut, steht hinter `TaskWriteNotice`: Der Desktop sagt seinem Erinnerungsplaner, welche externe Liste geschrieben wurde, und lässt ihn neu suchen; am Handy plant JavaScript nach jedem Schreiben selbst. Vier Lücken, die beide Geräte teilten, sind dabei geschlossen: Ein Verschieben zwischen zwei lokalen Listen, das eine wiederkehrende Aufgabe abhakt, schickt ihre nächste Runde an die anderen Geräte (bisher fehlte das `task.created`). Ein Original, dessen lokales Löschen scheiterte, gilt für die anderen Geräte nicht mehr als gelöscht. Scheitert das Löschen eines externen Originals ohne Auslastung, liest Aperio die Liste neu, statt die Zeile zu entfernen: Das Original kann noch stehen. Und beide Geräte schreiben dasselbe ins Protokoll und sagen für eine Liste ohne Adapter dieselben Worte (am Handy kam davon bis 2-3a nur „nicht gefunden“ an). Die Gerätekalender-Ausnahme gilt jetzt auf beiden Geräten (am Desktop gibt es keine Gerätekonten). `create_task` folgt mit der Stufe, die es zuerst braucht; die fehlende Serien-Kennung beim Anlegen am Handy steht in TODO.md (B14).
  - **2-2a (gebaut 2026-12-19):** Die Geräte lesen einen Fehler des Kerns an seiner Art (`Error::class`, `ErrorClass`) und reichen den Text weiter, den der Kern dafür nennt (`Error::shell_text`: die Meldung, bei einer Ablehnung des Betriebssystems mit `access-not-granted:` davor). Der Desktop (`CommandError`), das Handy (`map_store_err`) und die Plugin-Hülle (`cal_error_to_response`) nennen keine Variante mehr und bauen die Marke nicht mehr selbst; was sie weiterreichen, ist Byte für Byte gleich. Die Besprechungs-Befehle lesen den Fehler des Termins, nachdem ihre Besprechung steht, als Fehler des Kerns (`after_meeting_landed`): Speichern und Lesen des Termins geben ihn als Fehler des Kerns zurück, und die Rückverwandlung aus Code und Text fällt weg (`CommandError::after_landed`, `store_after_landed`). Dabei nennt das Handy jetzt dieselbe Ursache wie der Desktop: mit dem Text dahinter, wo etwas nicht gefunden wurde, und ohne „input:“ oder „storage error:“ davor. Nur ein Kalender, den das Handy keinem Konto zuordnen kann, hieß dort bis 2-3a „nicht gefunden“ ohne Text; der Desktop nennt den Kalender. Wo der Kern selbst eine Ursache in Text fasst (`partly_saved_because`, das Nachlesen nach einem Verschieben, `LeftOut::new`), behält eine Ablehnung des Betriebssystems ihre Marke ebenso.
  - **2-2b (gebaut 2026-12-19):** Plugin-ABI 6. Ein fehlgeschlagener Aufruf antwortet mit **einem** JSON-Fehlerobjekt `{"class": …, "detail": …}` (`cal_core::WriteError`), ebenso der Fehlerpuffer von `open_instance` und die benannten Exporte (Anmeldung, Suche, Schlüssel-Probe, Import). `class` sind die Wörter von `ErrorClass::code`, darunter `io` für den lokalen Speicher eines Sync-Ziels; ein Fehler des Kerns liest ein `io` als internen Fehler. Der Host liest jedes Objekt mit einer Regel (`cal_core::WriteError::parts_of`; für einen Aufruf `plugin_core::ffi::decode_error`, für die benannten Exporte dieselben Teile): Ein Objekt ist ein JSON-Objekt mit `class`; die Art gilt vor dem Status, ein Widerspruch steht im Log; von einem `open_instance`, dessen Status ein Lebenszyklus-Status ist, nimmt er nur den Text, ohne Log; eine Art, die der Host nicht kennt (die einer späteren Revision), behält ihren Text unter der Art des Status, im Nachlesen nach einem Verschieben als interner Fehler; eine Nutzlast ohne Objekt bleibt Text der Art, die der Status nennt, ein unbekannter Status ein interner Fehler, der ihn nennt. `status_of`/`class_of` sind die eine Tabelle zwischen Art und Status. Auf Plugin-Seite schreibt `write_error_response` jede Antwort eines fehlgeschlagenen Aufrufs, `error_result` dasselbe Objekt für `open_instance`; `error_response(status, text)` geht durch `write_error_response`, ein Status ohne Art wird ein interner Fehler, der ihn nennt. Eine Anmeldung antwortet mit `AuthFailure`, einem Fehler des Kerns (ein Text ist eine abgelehnte Anmeldung). Das Nachlesen nach einem Verschieben trägt seinen Fehler als Objekt (`MovedEvent::read_error`, der Host nimmt den Text getrimmt), `coded_text` fällt weg. Was der Host liest, ist für jedes Plugin aus diesem Baum Byte für Byte gleich; ein Test schickt jeden Fehler jeder Familie durch SDK, Hülle und Plugin-Manager (`plugin-sdk/tests/error_wire.rs`), ein zweiter schickt von Hand geschriebene Antworten wie ein C-Plugin hindurch (`plugin-sdk/tests/hand_built_wire.rs`), dazu ein ausgelasteter iCal-Abruf mit Wartezeit durch das echte Plugin. ABI 5 lädt nicht mehr: Seine Fehlschläge läse der Host noch, aber sein `read_error` als Text ließe die Antwort eines gelandeten Verschiebens scheitern.
  - **2-2c (gebaut 2026-12-19):** Ablehnungen, Auslastung und Wartezeiten sind Daten. Ein Fehler des Kerns trägt, was er über seine Art hinaus sagt, als Tatsachen (`cal_core::WriteError`: `refusal`, `read_refusal`, `leftover`, `busy` mit Wort und Reichweite, `wait_ms`, `why`, `invited`; im Kern `Error::Write`), gebaut nur über die Konstruktoren des Kerns (`provider_busy`, `provider_busy_waiting`, `refused`, `read_refused`, `deletions_not_kept`, `created_may_stand`). Der Kern liest sie dort (`refusal`, `is_provider_busy`, `provider_wait`, `never_landed`; im Host `failure_kind`), nie mehr am Text: Ein Text, der eine Marke nur buchstabiert, sagt nichts. Den Text, den die Oberflächen bis 2-3 lesen, schreibt allein der Kern daraus (`WriteError::render`), Byte für Byte wie bisher; ein Test hält die Ausgaben der alten Textbauer als Tabelle fest. Die Tatsachen reisen als Felder des Fehlerobjekts über die Plugin-Grenze, in ABI 6, das noch nicht ausgeliefert war (danach bräuchte das eine neue Revision: Es ändert, was ein Fehlschlag bedeutet); ein Plugin, das vor 2-2c gebaut wurde, lädt noch, aber seine Auslastung und seine Ablehnungen liest der Host nicht mehr, und eine ausgelastete Anmeldung gilt dort als gescheiterte Anmeldung. Die Reichweite sagt der Adapter (G7): das ganze Konto bei Exchange, Microsoft Graph, Todoist, Vikunja, Webex, den iCal-Abos und Googles Anmeldung, nur die Datenart des Aufrufs bei Googles APIs (Kalender, Aufgaben und Kontakte haben eigene Grenzen) und bei CalDAV (Adressbücher können auf einem eigenen Server liegen; Kalender und Aufgabenlisten teilen sich einen, dort trifft der nächste Aufruf der anderen Art die Auslastung selbst). Ein Besprechungsanbieter reicht einen Fehler des Kerns ganz weiter (`VcError::Provider`), eine Anmeldung behält, was ihr Fehler sagt (`plugin_sdk::auth_error`). CalDAV, Exchange, Google, Microsoft Graph und Vikunja bauen ihre Ablehnungen als Daten (`Refused`-, bei Exchange und Google auch `NotKept`-Varianten). Die Textgrammatik im Kern ist weg (`WriteRefusal::message` und `parse`, `ReadRefusal::message`, `BusyDetail::detail`, `step_detail` und seine Leser, `with_wait`, `named_wait`, `provider_wait_in`); nur „zum Teil gespeichert“ bleibt Text bis 2-2d. Ein Wächtertest (`crates/host-plugins/tests/no_marker_text.rs`) schlägt an, wo eine Zeichenkette im Produktionscode außerhalb von `cal-core/src` (auch in Attributen wie `#[error("…")]`) mit einer Marke beginnt oder eine Wartezeit nennt; aus Stücken zusammengesetzten Text sieht er nicht. Eine Ablehnung beim Lesen entscheidet „nie angekommen“ an ihrer Art, wie die Oberflächen; ein Text, der „created-may-stand“ nur buchstabiert, gilt nicht als Rest. Nebenbei erkennt `failure_kind` „Zugriff nicht erteilt“ eines Plugins jetzt an der Ablehnung.
  - **2-2d (gebaut 2026-12-20):** „Zum Teil gespeichert“ und „nie losgeschickt“ sind Daten. Ein Speichern, das zum Teil steht, trägt den Rest `partly-saved` mit dem Schritt, der nicht ankam (`WriteError::step`), und seiner Ursache als eigenem Fehlerobjekt (`WriteError::cause`); eine ausgelastete Ursache ohne Wartezeit. Gebaut wird es nur über `Error::after_landed`; `Error::partly_saved`, `Error::partly_saved_because`, die freie Funktion `partly_saved_step`, die den Schritt aus dem Text las (jetzt `Error::partly_saved_step` an den Daten), und `WriteLeftover::message`/`parse` sind weg. Ob ein Fehler ankam, sagt der Kern an einer Stelle (`Landed`: nie, vielleicht, zum Teil; `WriteError::landed`, `Error::landed`), daraus `never_landed`, `is_partly_saved` und `status_landed`. Kein Rust-Code liest mehr Marken aus Text; übrig ist der eine Textschreiber für die Oberflächen bis 2-3. „Nie losgeschickt“ ist die Art `ErrorClass::Unreached` (`Error::unreached`, auf der Plugin-Grenze `unreached` mit dem Status von `network`): Bis Stufe 4 lesen Geräte und Oberflächen sie als Netzwerkfehler, der angekommen sein kann (G9). Exchange und Google melden sie, wenn keine Verbindung zustande kam, Google auch, wenn Google eine Anfrage mit 401 beantwortete: beim Anlegen einer Serie in Schritten (`send_raw`), wenn die Anmeldung sich nicht erneuern ließ, ohne dass Google sie ablehnte oder ausgelastet war, bei jeder anderen Anfrage (`send_with_refresh`) nur, wenn der Token-Endpunkt oder die Wiederholung keine Verbindung bekam; ein Token-Endpunkt, der mit einem Fehler antwortete, bleibt dieser Fehler (gesendet, aber nichts ausgeführt; Stufe 4 prüft das gegen §4.3, Punkt 3); ein Durchlauf über mehrere Kalender oder Listen, in dem eine Anfrage gesendet wurde und ihre Antwort verlor, meldet nie „nie losgeschickt“; eine Anmeldung, die ihren Token-Endpunkt nie erreicht, bleibt eine abgelehnte Anmeldung „<Phase>: network error: …“; eine Anfrage, die sich nicht bauen ließ (`NotBuilt`), ist ein gewöhnlicher Netzwerkfehler (§4.3: sie scheiterte wieder), auch wenn ihr Schrittlauf sie wie „nichts gesendet“ behandelt. CalDAV, Graph, Vikunja, Todoist und Webex melden in Stufe 2 noch kein „nie losgeschickt“; CalDAV braucht dafür die Regel für wiederholte Anfragen und kommt mit Stufe 4.
  - **2-3 in sieben PRs (geplant am 2026-12-20, `wf_d730ffb5-e45`):** 2-3a das Handy reicht jeden Fehler des Kerns ganz weiter; 2-3b Anmelde- und Suchfehler mit Tatsachen kommen als Fehler des Kerns an; 2-3c Bildschirme, die einen Fehlertext roh lesen, nehmen die geteilten Helfer; 2-3d der Wechsel: Ein Fehler des Kerns reist als sein JSON-Objekt in der Meldung (G10), TS liest ihn mit Typen aus Rust, und die Wort-Marken fallen weg; 2-3e die Antwort auf eine Einladung sagt einen Fehler des Anbieters als Fehler; 2-3f Verlust, Zone und zu große Importe werden Felder; 2-3g gespeicherte Abruffehler ohne Wartezeit.
  - **2-3a (gebaut 2026-12-20):** Das Handy reicht jeden Fehler des Kerns ganz weiter: `StoreError::Core` mit dem Code und dem Text, die auch der Desktop (`CommandError`) trägt (`map_store_err`), und beide `hostCoded` geben ihn so an JavaScript. `importCoded` ist weg: Ein Lesefehler beim Import kommt nur als Fehler des Kerns und hat damit schon seinen Code. Ein Kalender, eine Aufgaben- oder eine Kontaktliste, die kein Adapter bedient, heißt auf beiden Geräten bei jedem Befehl gleich („calendar '…' is not routable“); die Worte stehen einmal in host-core (`host_core::registry::calendar_not_routable` und seine Zwillinge). Bisher sagte der Desktop beim Löschen, Zusagen und Auslassen eines Vorkommens „account '…' is not routable“, beim Verschieben „target calendar …“ und beim Umbenennen „no adapter registered for account …“; das Handy sagte in all diesen Fällen nur „not found“. Ein fehlender Besprechungsanbieter heißt auf beiden Geräten „meeting account '…' is not routable“ (bisher am Desktop „no videoconference adapter registered for account …“, am Handy eine ungültige Eingabe). Ein Fehler eines Besprechungsanbieters ist der Fehler des Kerns seiner Art (`VcError::into_core`, auch beim Lesen des Besprechungskalenders) und geht auf beiden Geräten so weiter. Ein Fehler des Kerns ohne Text (etwa eine 404 mit leerem Körper) reicht keinen Text weiter; der übersetzte Grund sagt dann nur die Worte seiner Art, und wo es keine Übersetzung gibt, sagen die geteilten Helfer seinen Code statt nichts (`errorMessage`, `eventWriteErrorMessage`, `withoutText`); 2-3d muss das beim Lesen des Objekts behalten. Hörbar anders am Handy: Ein Fehler des Kerns oder einer Besprechung, wo etwas nicht gefunden wurde, sagt, was fehlt, statt nur „not found“, und eine ungültige Eingabe hat kein „input:“ oder „meeting:“ mehr davor. Weil Swift erst in TestFlight übersetzt wird, prüft `check-ffi-bridges`, dass beide `hostCoded` jede Variante von `StoreError` kennen und einen Fehler des Kerns mit seinem eigenen Code und Text weitergeben.
  - **2-3b (gebaut 2026-12-20):** Ein Fehler einer Anmeldung oder einer Suche nach dem Server, der mehr als seine Art sagt (etwa ein ausgelasteter Token-Endpunkt), kommt als der Fehler des Kerns an, der er ist (`InteractiveAuthError::Provider`, `DiscoverError::Provider`), und beide Geräte lesen ihn wie jeden anderen: der Desktop über `CommandError::from`, das Handy über `map_store_err`. Die Regel steht einmal im Plugin-Host (`facts_or_status`). Jeder andere Fehler behält die Worte mit „plugin status N:“ davor, ein nie gesendeter Aufruf auch (G9). Hörbar gleich: Eine ausgelastete Anmeldung sagt weiter, dass der Anbieter ausgelastet ist; ihr Code ist jetzt `forbidden` statt `auth`, wie der eines ausgelasteten Anbieters überall. Eine Suche nach dem Server, die ein Plugin ausgelastet meldet, sagt das jetzt auch, statt „not_found: plugin status 9: provider-busy: …“ am Desktop und einer ungültigen Eingabe („action_key: plugin status 9: …“) am Handy; das kann bisher nur ein Plugin, das sein Fehlerobjekt selbst baut, denn `discover_with` im SDK schickt nur Text.
  - **2-3c (gebaut 2026-12-20):** Die Bildschirme, die einen Fehler des Hosts sagen und dabei einen Fehler des Kerns bekommen können, lesen ihn über die geteilten Helfer, bevor ein Fehler des Kerns als JSON reist: 17 Stellen in zehn Dateien, dazu seit Prüfrunde 1 die Antwortadresse eines Kalenders auf beiden Geräten und am Handy die Einstellungen, das Protokoll und der Text eines Sync-Fehlers. Die Tagesmarken und das Tagesprotokoll sagen ihn auf beiden Geräten über `errorMessage`; die Farben und Signaturen am Desktop wie am Handy über `writeErrorMessage`; das Verschicken einer Einladung auf beiden Geräten über `writeFailureSentence` wie ein Meeting. Hörbar anders: Zwei Stellen am Desktop (das Lesen der Tagesmarken, die Signaturen) sagen nicht mehr „[object Object]“; am Handy sagen diese Stellen nicht mehr Expos englischen Satz „Call to function … has been rejected“; eine Einladung sagt ihren Grund am Desktop und unter Android in Worten (am iPhone fehlt Expo der Code, TODO) und rät bei Auslastung, es später noch einmal zu versuchen. Ein Code des Hosts selbst ohne Worte (etwa `invitation_file`, eine Datei, die der Desktop nicht speichern konnte) steht dabei in keinem Satz mehr vor seinem Text (`eventWriteFailureReason`), und ein Fehler des Hosts ohne Text sagt seinen Code statt „Code: “. Was danach noch roh liest, bekommt nur Text des Hosts, nie einen Fehler des Kerns: Besprechungsgruppen, das Fortsetzen eines Syncs und das Protokoll am Desktop, Links auf beiden Geräten. Weil das Handy hier keinen Testlauf hat, liest ein Test die Quellen (`sharedErrorReaders.phone.test.ts`): Jede Datei sagt jeden Fehler über ihren Helfer, so oft, wie sie Stellen hat, und liest keinen Text von Hand.
  - **2-3d (gebaut 2026-12-20):** Ein Fehler des Kerns reist als sein Objekt: Der Desktop (`CommandError`) und das Handy (`StoreError::Core`) tragen als Meldung das JSON seines `WriteError` (`Error::shell_message`, G10), mit dem Code seiner Art; „nie losgeschickt“ hat den Code `network` (G9). Die Oberflächen lesen keine Marken mehr aus Text; bis 2-3f standen nur drei Einzelheiten noch in den Worten eines Fehlers (ein zu großer Import, verlorene Ausnahmen, eine Zone). `shared/eventWriteError.ts` fragt den Kern über zwei Türen (`cal_core::shell_error`): `read_shell_error` sagt Code, Objekt, ob etwas ankam und ob der Status ankam; `after_landed` sagt, was ein späterer Schritt eines Speicherns übrig lässt, auch unter dem Schritt einer Oberfläche, die andere Elemente mitschreibt. Am Desktop gehen sie über WASM, am Handy über UniFFI (`shellErrorRead`, `shellAfterLanded`); TS hat keinen Zwilling dieser Regeln. Ein Objekt gilt nur als Fehler des Kerns, wenn der Kern seine Art kennt; der eigene Fehler eines Hosts bleibt Code und Worte, auch wenn sie wie JSON aussehen. Die Typen kommen aus Rust (`shared/generated`: `WriteError`, `ErrorClass`, `Landed`, `ShellError` und ihre Teile); `LeftOutCause` ist weg, die Ursache eines ausgelassenen Teils ist ein `WriteError` ohne Wartezeit. Text mit Marken schreibt der Kern nur noch fürs Protokoll (`WriteError::text`); Protokollzeilen der Oberflächen nehmen die Meldung, wie der Host sie gab (`errorWireText`). `writeOutcome.json` hält für jede Zeile Protokolltext, Objekt, Meldung und Code fest, dazu eigene Fehler der Hosts und was ein späteres Speichern aus jedem macht; Rust, WASM, UniFFI und TS prüfen sich daran. Ein Wächtertest für TS (`src/state/noMarkerText.test.ts`) liest den Syntaxbaum jeder Datei unter `shared/`, `src/` und `mobile/src`, Tests eingeschlossen, und sucht in jeder Zeichenkette, jedem Stück einer Vorlage und jedem JSX-Text nach einer Marke am Anfang, hinter Expos Satz oder hinter einem Code; zwei Tests, die Worte eines Hosts absichtlich wie eine Marke schreiben, stehen dort mit Grund, und er schlägt auch an, wenn einer davon verschwindet. Die Helfer werfen nie, auch nicht bei Worten, die mitten in einem Zeichen abgeschnitten sind (Prüfrunde 1). Hörbar anders: Am iPhone sagt eine Ablehnung ohne Code jetzt denselben Satz wie am Desktop und unter Android, und eine Antwort auf eine Einladung, deren Vorkommen der Anbieter nicht kennt, erkennt das auch dort. Am iPhone gilt ein Fehler des Kerns einer ablehnenden Art (etwa `conflict`, `not_found`, `forbidden`) jetzt auch als „nichts wurde geändert“, wie am Desktop und unter Android: der Editor bleibt offen, ein abgelehnter Schnitt nimmt die neue Serie zurück, ein Termin, dessen Import abgelehnt wurde, wird wieder angeboten; bisher galt er dort als „ist vielleicht angekommen“. Die Personen einer Liste, die sich nicht laden ließen, sagen den Grund wie jedes andere Lesen (`readFailureSentence`, Prüfrunde 2): am Handy ohne Code davor, und ein Fehler ohne Text sagt seinen Code statt „not_found: “. Ein Speichern, das zum Teil steht und dessen Ursache ein eigener Fehler einer Oberfläche ohne Code ist, nennt sie als Fehler in Aperio („in Aperio ist ein Fehler aufgetreten (…)“) statt nur ihrer Worte. Ein Fehler, für den es keinen Satz gibt und der keinen Text hat, sagt seinen Code (etwa „forbidden“) statt seiner Marke. Im Protokoll endet eine Ursache ohne Text nicht mehr auf einen Doppelpunkt („partly-saved: parent network“).
  - **2-3e (gebaut 2026-12-20):** Eine Antwort aus einer Antwortdatei, die der Anbieter nicht annahm, sagt den Grund in Worten. `ReplyResult` hat dafür `ProviderFailed { error: WriteError }`: der Fehler des Anbieters als sein Objekt, wie jeder Fehler des Kerns (`host_core::invitation_reply`); `Failed { message }` bleibt für einen Fehler in Aperio (der Speicher, eine Antwort ohne Antwort). Beide Geräte sagen ihn über `writeFailureSentence` im Satz „Die Antwort von … zu „…“ ließ sich nicht eintragen: …“ (`replyOutcomeSentence`). Hörbar anders: Statt „access denied: provider-busy: http-429 wait=30“ heißt es „… ließ sich nicht eintragen: der Anbieter ist gerade ausgelastet. Versuche es später noch einmal.“, jeder andere Fehler des Anbieters mit seinem Grund in Worten; und jeder Satz dieser Art endet jetzt mit einem Punkt, auch der eines Fehlers in Aperio, damit mehrere Antworten hintereinander als Sätze klingen.
  - **2-3f (gebaut 2026-12-20):** Die letzten drei Einzelheiten, die die Oberflächen noch aus den Worten eines Fehlers lasen, sind Felder des Fehlers. Was ein Neuschreiben einer Serie verlöre, steht in `loss` (`cal_core::SeriesLoss`: Neuschreiben, geändert, gelöscht; nur bei `exceptions-would-be-lost`, gebaut mit `Error::exceptions_would_be_lost`); die Zone, die ein Kalender für eine Serie nicht speichern kann, in `zone` (nur bei `series-zone-not-storable`, gebaut mit `Error::series_zone_not_storable`; das Detail bleibt das Wort fürs Protokoll); und eine zu große Datei beim Import ist die Leseablehnung `import-too-large` (`ReadRefusal::ImportTooLarge`, Art `invalid_input`). Der Protokolltext bleibt Wort für Wort, wie er war (`exceptions-would-be-lost: slot:2:1`, `series-zone-not-storable: UTC not-on-server`). Exchange baut beide als eigene Fehler (`EwsError::ExceptionsWouldBeLost`, `EwsError::ZoneNotStorable`); `SeriesRewrite::detail`, `NotStorable::detail`, `host_core::file_import::TOO_LARGE`, `parseExceptionsLoss` und das Zerlegen der Zone in `refusalVars` sind weg. `Error::refused` nimmt beide Ablehnungen nicht mehr an. Die Leseablehnungen und ihre Sätze stehen jetzt bei den anderen (`readRefusal` in `shared/eventWriteError.ts`). Ein Plugin, das vor 2-3f gebaut wurde und Verlust oder Zone noch ins Detail schrieb, wird ohne sie gelesen: keine Frage vor dem Neuschreiben, die Zone ohne Namen. Hörbar nichts anders.
  - **2-3g (gebaut 2026-12-20):** Ein gespeicherter Abruffehler hat keine Wartezeit mehr. `CacheStore::mark_failure` speichert den Protokolltext des Fehlers ohne sie, auch ohne die seiner Ursache (`Error::text_without_wait`): Ein ausgelasteter Anbieter, der jedes Mal eine andere Zeit nennt, bleibt so derselbe Fehler, ohne dass der Host ein Wort liest, und `record_failure` vergleicht die Texte, wie sie sind. `cal_core::without_wait`, `is_wait_word` und das Überlesen des Worts in `is_auth_shaped` sind weg: Eine Wartezeit, die der Fehler als Tatsache trägt, steht in keiner gespeicherten Zeile mehr, und Worte, die ein Plugin oder ein Anbieter selbst schreibt (auch ein buchstabiertes `wait=…`), liest die Anmelde-Heuristik für Zeilen ohne Art wie jeden anderen Text, denn eine buchstabierte Marke sagt nichts (2-2c). Protokollzeilen nennen die Zeit weiter. Eine Zeile, die vor 2-3g mit ihrer Wartezeit gespeichert wurde, gilt beim nächsten Fehler einmal als neu: eine Protokollzeile mehr. Hörbar nichts anders. Damit ist 2-3 gebaut und Stufe 2 fertig: Kein Host liest mehr Marken aus den Worten eines Fehlers; nur die Anmelde-Heuristik liest weiter die Worte einer Zeile ohne Art. Die übrigen Schreibarten bekommen ihre Funktion in `host-core` mit der Stufe, die sie zuerst braucht (2-1).
- **Stufe 3, ein Lesepfad mit Überlagerungs-Haken (O2, 2 PRs).**
- **Stufe 4, Journal, Planer und ein Vorgang durchgehend (O4, 3 PRs):**
  - Migration, `cal_core::operation`, Spur und Tor je Konto (Lesen und Schreiben, E2), Auslöser, Laufzeit-Sperre, Konto-Haken
  - Vorgänge „Aufgabe ändern“ und „Aufgabe löschen“, mit Tagesstart-Automatik, Sammelknöpfen, Frist-Anheften und Status-Kaskade
  - Liste, Zeilenzusatz und Ansagen auf beiden Geräten
  - Prüfen, ob jedes „nie losgeschickt“ (`ErrorClass::Unreached`) wirklich nie gesendet wurde: Google meldet es auch nach einer 401: beim Anlegen einer Serie in Schritten, wenn die Erneuerung der Anmeldung scheiterte, ohne abgelehnt oder ausgelastet zu sein (`send_raw`), sonst, wenn der Token-Endpunkt oder die Wiederholung keine Verbindung bekam (`send_with_refresh`, beides seit 2-2d); gesendet war die Anfrage, ausgeführt nichts. §4.3 Punkt 3 schließt das bisher aus.
  - Das ist der erste spürbare Gewinn.
- **Stufe 5, abhängige Aufgaben-Schritte (2-3 PRs):** nächste Runde einer Wiederholung (F11), Folgeschritte bei Vikunja, Todoist und Google Tasks. Der Widget-/Siri-Eingang speist Vorgänge (§4.22).
- **Stufe 6, Termine und Kontakte ändern und löschen (O5, 3-4 PRs):** echte Vorbedingungen (Google `If-Match`, Exchange Basis-ChangeKey, Graph ImmutableId vorher), Konfliktdialog.
- **Stufe 7, Anlagen warten (O6, 2-3 PRs):** gespeicherte Schlüssel, vorläufige Kennungen, stabiler Zeilenschlüssel.
- **Stufe 8, zusammengesetzte Abläufe in den Kern (O3/O9/O10, 4-6 PRs):** Verschieben und Kopieren mit ganzer Familie, übrig gebliebenes Original, Gruppen-Übertrag, Teilen, Herauslösen.
- **Stufe 9, Schrittläufe der Plugins (O7/O8/O11, je Adapter 1 PR):** Serienläufe machen weiter, `restore_deletions`, App mitten im Lauf beendet.
- **Stufe 10:** Meetings (O12), Markierungen (O13).

### 9.6 Entscheidungen für Toni (beantwortet am 2026-12-19, siehe §10)

Die 15 Fragen aus `DESIGN-write-operations.md` §8 gelten weiter. Hier die neuen und die vorgezogenen, die Empfehlung jeweils zuerst.

- **E1 Beginn.** Die Bedingung „nach PR 7, 9 und 10“ ist nicht erfüllt: Microsoft 365 nimmt noch keine Löschungen (TODO 270, 140).
  - (a) Stufen 0-2 jetzt, sie hängen nicht an PR 9/10; ab Stufe 4 danach.
  - (b) Alles wartet auf PR 9/10.
- **E2 Umfang.**
  - (a) Nur Schreibvorgänge werden eingereiht. Lesen teilt nur Tor und Takt je Konto.
  - (b) Auch Leserunden laufen über den Planer.
  - (c) Lesen bleibt ganz außen vor.
- **E3 Takt.**
  - (a) Der Adapter erklärt einen Mindestabstand im Manifest, und nach einer Auslastung wird er größer.
  - (b) Nur auf Ablehnungen reagieren.
- **E4 Zeiten in Sätzen** (gegen 272/278).
  - (a) Liste und Knopf nennen die Uhrzeit des nächsten Versuchs, Fehlersätze bleiben ohne Dauer.
  - (b) Nie eine Zeit.
- **E5 Aufgebrauchtes Kontingent** (275 gegen F7).
  - (a) Bis zum Zurücksetzen warten, wenn der Anbieter die Zeit nennt. Sonst ablehnen und in der Liste lassen.
  - (b) Wie heute ablehnen.
- **E6 Andere Geräte** (F5).
  - (a) Nach Stufe 6 nur die Anzahl in `meta.json`.
  - (b) Eine Liste mit Titeln im Protokoll (nur unter E2E verschlüsselt).
  - (c) Gar nicht.
- **E7 Name.**
  - (a) „Wartende Änderungen“.
  - (b) „Warteschlange“. Der Name ist schon belegt: native Warteschlangen und die Widget-Aktionen.
- **E8 Platz am Desktop.**
  - (a) Ein dritter fester Knopf in der Statusgruppe plus Tastenkürzel (Strg+Umschalt+W, vorher gegen §15.7 und das Menü prüfen).
  - (b) Im `SyncStatusIndicator` aufgehen.
  - (c) Nur in den Einstellungen.
- **E9 Konto mit Wartendem entfernen.**
  - (a) Ja/Nein-Frage, danach „aufgegeben“.
  - (b) Entfernen verweigern, bis die Liste leer ist.
- **E10 „Jetzt versuchen“** (F13).
  - (a) Übergeht nur Aperios Pause. Der Knopf sagt, bis wann der Anbieter warten will.
  - (b) Übergeht auch die Wartezeit des Anbieters.
- **E11 Aufhören** (F4).
  - (a) Nach 7 Tagen fragen.
  - (b) Nie von selbst aufhören.
- **E12 Späte Post** (F3).
  - (a) Innerhalb von 24 h und vor Beginn ohne Frage, sonst fragen.
  - (b) Immer fragen.
- **E13 Verschieben trägt die ganze Familie.**
  - (a) Ja, wie der Editor (`src/components/TaskDialog.tsx:1706`).
  - (b) Nur direkte Kinder wie heute.
- **E14 Vorbild für die Parität.**
  - (a) Das Handy: nacheinander, `completed_at` behalten (`mobile/src/state/taskToggle.ts:86`).
  - (b) Der Desktop stempelt bei jedem Versuch neu (`src/state/useTaskStatusToggle.ts:321`). Das ändert sich bei jeder Wiederholung.
- **E15 Android im Hintergrund.**
  - (a) Ein einmaliger WorkManager-Auftrag, solange etwas wartet.
  - (b) Nur beim Öffnen weitermachen.

### 9.7 Risiken

- **Doppelte Schreibvorgänge** durch falsche Einordnung „nie losgeschickt“, eine verlorene Antwort beim Anlegen oder zwei Planer auf einem Journal.
- **Stilles Überschreiben** fremder Änderungen: Ohne echte Vorbedingung bleibt beim Lesen-und-Vergleichen ein kleines Fenster.
- **Verspätete Post**, die sich nicht zurückholen lässt.
- **Falsche Ruhe:** „Auf diesem Gerät gespeichert“ darf nie als „beim Anbieter“ gelesen werden. Wer den Laptop zuklappt, hält Änderungen zurück, die andere Geräte nicht sehen. Wiederholt man sie dort, entstehen sie doppelt (Grenze 4).
- **iOS:** Eine weggewischte App macht erst beim Öffnen weiter. Fenster von etwa 30 s reichen für wenige Schritte.
- **Schreibschutz:** Ein wartender Vorgang mit Ticket je Kalender schaltet Entscheidung 106 ab (§4.1).
- **Merkbuch:** Die Überlagerung darf das verworfene Merkbuch eigener Schreibvorgänge nicht nachbauen (Entscheidung 112). Die alten Einwände vor Stufe 4 nachprüfen.
- **Versionen:** Plan-Daten über App-Updates hinweg; ein Vorgang, der nicht mehr verstanden wird, muss als Frage bleiben.
- **Geheimnisse** in Plan-Daten oder gespeicherten Fehlertexten.
- **Umfang:** etwa 25-30 PRs, Live-Runden je Anbieter, und Desktop und Handy tragen während des Umbaus zwei Wege.
- **Handy:** Die serielle `writeQueue` darf nie auf einen wartenden Vorgang warten. Der Planer läuft in Rust, nicht auf dieser Warteschlange.

### 9.8 Betroffene TODO-Punkte (Zeilen bei 9db571c6)

**Gehen darin auf:**
- 192-197 A6 Offline-Queue (veraltet, streichen)
- 270-271 gemeinsamer getakteter Sender
- 278-286 automatische Schreibvorgänge schweigen
- 287-297 der Bogen selbst (um diesen Eintrag ergänzen)
- 298-302 `restore_deletions` ohne Warten
- 308-311 App mitten in den Löschungen beendet
- 851-857 Verschieben nennt Auslastung zweimal und sagt nicht, wie es weitergeht (der Satz ist seit 2026-12-17 gebaut; offen bleibt, dass Aperio selbst weitermacht)
- 875-898 Exchange-Ausnahme mit ausgelastetem Löschen
- 953-960 gleichzeitige Schreibvorgänge
- 961-966 Wartezeit des Anbieters ungenutzt
- 991-998 Handy-Warteschlange (zum Teil schon erledigt, berichtigen)

**Ändern sich:**
- 264-266 eigene Kennung für einfache Google-Anlagen (Voraussetzung für Stufe 7)
- 611-677 B13 mit 640 „220 · Nur Geändertes senden“ (geänderte Felder im Target)
- 858-865 Ablehnungsgrund neben verlorener Antwort (`WriteError`; seit 2026-12-17 gebaut, `refusedBesideMayStand`)
- 866-874 Vikunja Abschnitt und Eltern still (seit 2026-12-17 als „zum Teil gespeichert“ gemeldet; werden Schritte)
- 914-923 Lesen vor dem Ersetzen (Lesen über Kennung, Vorbedingungen)
- 924-929 Zusagen bei Auslastung (eigene Art, Spät-Post-Regel)
- 930-943 Desktop liest am Zwischenspeicher vorbei (muss durchs Tor)
- 967-981 iPhone verliert den Fehlercode (`WriteError` durch `StoreError`)
- 983-989 Plugins lesen „verboten“ als Anmeldung (403 aufteilen)
- 4083 ff. „Anlegen mit Folgeschritt“ (O1 zum Teil überholt, Eintrag schließen oder umschreiben)

**Nur berührt, wenn der Abgleich mitgedacht wird:**
- 520 (B3): Ereignis, das nie angewendet werden kann. Gleiche Frage nach dem Aufgeben.
- 1412-1425: eigener Sync-Dienst mit Push. Nur so ließe sich ein iPhone zum Weitermachen wecken; Android schickt mit seinem Hintergrund-Auftrag (E15).

## 10. Entscheidungen (Toni, 2026-12-19)

Toni beantwortete am 2026-12-19 alle Fragen aus §8 (F1-F15) und §9.6 (E1-E15). Gegen die Empfehlung entschied er E2, E6, E7, E8, E10, E11, E12 und F8. F3, F4, F5 und F13 gingen in E12, E11, E6 und E10 auf. Wo §1-§9 noch anders lesen, gilt diese Liste.

**Beginn und Umfang**
- **E1:** Die Stufen 0 bis 2 laufen jetzt. Journal, Planer und Liste (ab Stufe 4) kommen nach PR 9 und 10.
- **E2:** Auch Lesen läuft über den Planer. Die Aktualisierung eines Kontos ist ein Auftrag in dessen Spur, mit demselben Takt und derselben Wartezeit (§9.4.1).
- **E3:** Jeder Adapter nennt im Manifest einen Mindestabstand zwischen Aufrufen. Nach einer Auslastung wird er größer, nach Erfolgen langsam wieder kleiner.
- **F10:** Abläufe der Oberfläche (Teilen, Herauslösen, Verschieben und Kopieren, Gruppen-Übertrag, Unteraufgaben) warten erst nach ihrem Umzug in den Kern (Stufe 8). Bis dahin scheitern sie wie heute.
- **F11:** Das Abhaken einer wiederkehrenden Aufgabe wartet zusammen mit dem Anlegen der nächsten Runde als ein Vorgang (Stufe 5). Bis dahin scheitert es bei solchen Aufgaben wie heute.
- **F12:** Einladungsantworten warten wie andere Änderungen, unter der Regel für späte Post (E12).

**Warten und Aufhören**
- **E5:** Ist ein Kontingent aufgebraucht und nennt der Anbieter, wann es zurückgesetzt wird, wartet die Änderung bis dahin. Nennt er nichts, wird sie abgelehnt und bleibt in der Liste.
- **F7:** Ein „verboten“, über das das Konto nie hinwegkommt (keine Schreibrechte, nur der Organisator darf ändern), wartet nicht auf eine Anmeldung. Die Änderung wird abgelehnt und angesagt und bleibt in der Liste.
- **E10:** „Jetzt versuchen“ übergeht auch eine Wartezeit, die der Anbieter genannt hat.
- **E11:** Aperio hört nie von selbst auf. Eine Änderung wartet, bis sie ankommt oder du sie verwirfst.
- **E12:** Post (Einladungen, Absagen, Zusagen), die nicht mit dem Speichern selbst hinausging, wartet immer auf deine Zustimmung.
- **F2:** Wird der Anbieter mitten im Anlegen einer neuen Serie mit Löschungen ausgelastet, pausiert der Lauf, wo noch niemand eingeladen ist: bei Exchange immer, bei Google ohne Eingeladene. Bei Google mit Eingeladenen wird wie heute zurückgenommen. Ob Google still anlegen und erst danach einladen kann, klärt eine Live-Runde, sobald Tonis Google-Testkonto verbunden ist.

**Was du siehst**
- **E7:** Die Liste heißt „Ausstehende Änderungen“.
- **E4:** Die Liste nennt die Uhrzeit des nächsten Versuchs. Am Handy nennt sie auch der Abgleich-Knopf der Kopfzeile (`SyncStatusButton`) in seinem Namen; er öffnet die Liste nicht (§9.4.7). Am Desktop öffnet sich die Liste nur über die Einstellungen (E8); ob dort auch der Knopf „Externe Daten“ der Werkzeugleiste die Uhrzeit nennt, ist nicht entschieden (Parität spricht dafür). Fehlersätze bleiben ohne Dauer (272/278). Ein von Hand gestarteter Abgleich und eine Kontoänderung fragen während einer genannten Wartezeit trotzdem an (G5, G13), wie „Jetzt versuchen“ (E10, §9.4.5).
- **E8:** Am Desktop öffnet sich die Liste nur über die Einstellungen, ohne Knopf in der Werkzeugleiste und ohne eigenes Tastenkürzel.
- **F1:** Ein ausstehendes Löschen bleibt mit „, wird gelöscht“ und einer sichtbaren Marke stehen, bis es ankommt.
- **F14:** Geht ein iPhone mit ausstehenden Änderungen in den Hintergrund und reicht die Zeit nicht, kommt eine Benachrichtigung. Unter Android schickt der Hintergrund-Auftrag sie ohne dich (E15); dort kommt keine (aus E15 abgeleitet, Toni bestätigt es noch).
- **F6:** Beim Beenden des Desktops fragt Aperio einmal, wenn noch etwas aussteht.

**Geräte und Konten**
- **E6:** Andere Geräte erfahren nichts. Es gibt keine Anzahl in `meta.json` und keine Liste im Protokoll.
- **F8:** Es gibt keine Bindung an Gerät oder Installation. Wer den Datenordner hat, macht weiter; ein kopierter Ordner kann eine Änderung ein zweites Mal senden. Eine Laufzeit-Sperre hält nur zwei gleichzeitig laufende Planer auf derselben Datenbank auseinander.
- **F9:** Ein offenes Handy wiederholt zur fälligen Zeit, auch ohne eingerichteten Geräteabgleich.
- **E15:** Android plant einen einmaligen Hintergrund-Auftrag (WorkManager), solange etwas aussteht.
- **E9:** Entfernst du ein Konto, an dem noch Änderungen ausstehen, fragt Aperio mit Ja und Nein. Bei Ja werden die Änderungen als aufgegeben markiert und bleiben lesbar.
- **F15:** Der Schreibschutz gilt je Element und nur, solange wirklich gesendet wird. Andere Termine im selben Kalender behalten den Schutz aus 106.

**Verhalten der Vorgänge**
- **E13:** Verschieben nimmt die ganze Familie mit: Kinder, Enkel und tiefer.
- **E14:** Vorbild ist das Handy. Es schreibt nacheinander, und der Erledigt-Zeitpunkt bleibt der des Abhakens.

**Nachtrag (Toni, 2026-12-19, nach Stufe 1b-2)**
- **G1:** Während einer genannten Wartezeit warten auch Bereiche, die Aperio noch nie geladen hat (etwa eine neue Woche).
- **G2:** Deine eigenen Speichervorgänge und Schrittläufe gehen während der Sperre trotzdem hinaus; ist der Anbieter noch voll, scheitern sie mit dem bekannten Satz.
- **G3:** Gelingt während der Sperre ein Aufruf beim Konto, hebt das die Sperre auf.
- **G4:** Das Zurücknehmen eines Schrittlaufs wartet eine kurze genannte Zeit ab, die in die Geduld des Laufs passt.
- **G5:** Ein Abgleich, den du von Hand startest (Handy: Abgleich-Knopf der Kopfzeile, „Externe Daten aktualisieren“; Desktop: Knopf „Externe Daten“), fragt trotzdem an, wie „Jetzt versuchen“ (E10).
- **G6:** iCal-Abos lesen eine 429 und eine 503 mit Wartezeit als „ausgelastet“, wie die anderen Konten.
- **G7:** Wie weit eine Auslastung reicht, sagt der Adapter: Exchange sperrt das ganze Postfach, Google nur den ausgelasteten Teil (Kalender, Aufgaben, Kontakte haben eigene Grenzen).
- **G8:** Stufe 2 kommt vor 1b-1b. Die Sperre wird einmal gebaut und liest die Wartezeit als Feld.
- **G9:** „Nie losgeschickt“ (`Unreached`) reist in Stufe 2 nur als Daten mit (gebaut in 2-2d: `ErrorClass::Unreached`). Die Oberflächen sagen weiter „kann angekommen sein“, bis die Warteschlange (Stufe 4) entscheidet, was mit einer nie gesendeten Änderung geschieht.
- **G10:** Der PR, der Fehler als Daten bis in die Oberfläche bringt, wartet nicht auf einen Test am echten iPhone; die Daten stecken im Meldungstext. Tonis Test danach bestätigt es.
- **G11:** Das Frist-Anheften liest am Handy nur die ausgewählten Listen, wie am Desktop (seit #324).
- Todoist zieht später auf API v1 um, als eigene Arbeit (TODO B17).

**Nachtrag (Toni, 2026-12-20, vor Stufe 1b-1b)**
- **G12:** Eine Wartezeit, die ein ausgelasteter Anbieter nennt, gilt höchstens eine Stunde. Eine längere wird gekürzt, und das Protokoll nennt es. Ein aufgebrauchtes Kontingent ist keine Auslastung (Entscheidung 275) und davon nicht betroffen.
- **G13:** Änderst du während einer Wartezeit ein Konto (Einstellungen, neu anmelden, Serveradresse), zählt das wie ein Abgleich von Hand: Aperio fragt sofort an, und gelingt es, ist die Wartezeit aufgehoben.
- **G14:** Was du selbst öffnest oder drückst, fragt während einer Wartezeit trotzdem an: „Verfügbarkeit prüfen“, die Personen einer Liste, die Benutzersuche, das Foto eines Kontakts, die Besprechung beim Öffnen eines Termins. Nur was Aperio im Hintergrund von sich aus liest, wartet.
- **G15:** Die Kontozeile sagt „Anbieter ausgelastet“ wie heute ab der zweiten automatischen Runde, auch wenn der Anbieter eine Wartezeit genannt hat.

**Noch offen**
- Vor Stufe 4 (die Liste): Entfällt die Benachrichtigung aus F14 unter Android (siehe F14)? Nennt am Desktop der Knopf „Externe Daten“ die Uhrzeit wie der Abgleich-Knopf am Handy (siehe E4)?
