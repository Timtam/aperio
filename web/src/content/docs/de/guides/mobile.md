---
title: "Mobile App"
---

Aperio gibt es auch als **mobile App für iOS und Android**. Sie baut auf
**demselben Kern** wie die Desktop-App auf – deine Kalender, Aufgabenlisten,
Konten und die Synchronisation funktionieren also genau gleich. Und wie die
Desktop-App ist sie von Grund auf darauf ausgelegt, **vollständig mit einem
Screenreader bedienbar** zu sein (VoiceOver unter iOS, TalkBack unter Android).

Diese Seite behandelt das, was an der mobilen App **besonders** ist. Alles zu den
**Funktionen selbst** – Termine, Aufgaben, Ansichten, Erinnerungen, Suche,
Synchronisation, Kontakte und Farbetiketten – steht im
[Tutorial](/de/guides/tutorial/01-installation/) und gilt hier genauso.

## Die App bekommen

Die mobile App befindet sich derzeit in der **Beta-Phase**:

- **iOS** – Verteilung über **TestFlight**. Du bekommst einen Einladungslink und
  installierst sie über Apples TestFlight-App.
- **Android** – direkte Installation aus einem bereitgestellten Build.

Beide werden aus demselben Rust-Kern wie die Desktop-App gebaut – eine Aufgabe
oder ein Termin, den du am Handy anlegst, verhält sich also identisch zu einem am
Desktop.

## Zurechtfinden

Die App hat eine **untere Tab-Leiste** mit vier Tabs:

- **Aufgaben** – deine Aufgabenlisten, gruppiert und zusammenklappbar, mit dem
  ausführlichen Aufgaben-Editor.
- **Kalender** – die Ansichten Tag, Woche, Monat, Jahr und Agenda sowie die
  Kalenderverwaltung.
- **Kontakte** – deine Adressbücher und Kontakte.
- **Einstellungen** – Konten, Synchronisation, Erinnerungen, Farbetiketten,
  Protokolle und die allgemeinen Einstellungen.

Editoren (für eine Aufgabe, einen Termin oder einen Kontakt) öffnen sich als
**Vollbild** über dem aktuellen Tab. Jeder hat eine Aktion **Speichern** und
**Abbrechen**; mit der System-**Zurück**-Geste oder dem Abbrechen-Knopf verlässt
du ihn, ohne zu speichern.

## Mit einem Screenreader arbeiten

Die mobile App folgt denselben **Barrierefreiheits-Grundsätzen** wie die
Desktop-App (die gemeinsamen Konzepte stehen unter
[Barrierefreiheit](/de/guides/accessibility/)), angepasst an die Arbeitsweise
von VoiceOver und TalkBack:

- **Ein Stopp pro Eintrag.** Jede Aufgabe, jeder Termin und jeder Kontakt ist ein
  einzelner Fokus-Stopp. Mit Wischen nach links oder rechts bewegst du dich
  zwischen Einträgen, Überschriften und Bedienelementen.
- **Aktionen statt Tastenkürzel.** Wo der Desktop Tastenkürzel nutzt, bietet die
  mobile App **benutzerdefinierte Aktionen** am fokussierten Eintrag – eine
  Aufgabe erledigen oder wieder öffnen, bearbeiten, löschen, neu terminieren,
  Status oder Priorität ändern, verschieben, duplizieren, einem Termin eine
  Farbe geben, ihn mit oder ohne Nachricht an die Gäste absagen und so weiter:
  - Mit **VoiceOver** wischst du mit einem Finger nach oben oder unten durch die
    verfügbaren Aktionen und tippst dann doppelt, um die ausgewählte auszuführen.
  - Mit **TalkBack** öffnest du das **Aktionsmenü** (nach oben, dann nach rechts
    wischen) und wählst eine Aktion.
- **Live-Ansagen.** Statusänderungen werden ohne Fokuswechsel angesagt –
  „Aufgabe erledigt", „Termin gespeichert", das Synchronisationsergebnis, fällige
  Erinnerungen – genau wie am Desktop. Blätterst du zu Tagen, deren Termine die
  App noch nicht gelesen hat, sagt sie nach einer halben Sekunde „Lädt …", und
  die Tage füllen sich, sobald ihre Termine gelesen sind – auch während deine
  Konten aktualisiert werden.
- **Kalenderwochen.** Die Überschrift der Wochenansicht nennt die Woche,
  sichtbar als „KW 45 · 2. November 2026 – 8. November 2026“ und gesprochen
  als „Kalenderwoche 45, 2. bis 8. November 2026“ – auch wenn du zu einer
  anderen Woche blätterst. Die Tagesansicht nennt die Woche, wenn du in eine
  andere blätterst: „Montag, 9. November 2026, Kalenderwoche 46“. In der
  Monatsansicht nennt der erste Tag jeder Woche sie: „Montag, 2. November
  2026, Kalenderwoche 45, 3 Einträge“, sichtbar als „KW 45“ neben dem Datum.
  Die Agenda tut dasselbe am ersten Tag, den sie in einer Woche erreicht.
  Schaltest du **Einstellungen → Allgemein → Kalenderwochen anzeigen und
  ansagen** ab, nennt die Wochenansicht nur die Tage, und Tages-, Monats- und
  Agendaansicht nennen keine Woche; die Wahl gilt auf allen Geräten, die du
  synchronisierst.
- **Gruppenüberschriften** (z. B. eine Aufgabenliste oder ein Abschnitt) sind
  zusammenklappbare Schalter, die ansagen, ob sie auf- oder zugeklappt sind.
- **Die Verwaltungslisten** – Kalender, Aufgabenlisten, Adressbücher – geben
  jedem Eintrag genau eine Fokusstelle: einen **Schalter**, der ihn ein- oder
  ausblendet und dabei Name, Konto und Farbe ansagt. Das Verwalten (beim
  Adressbuch: Bearbeiten und Löschen) liegt als Aktion auf derselben Stelle –
  zwölf Kalender sind damit zwölf Wischer statt sechsunddreißig. Die
  Schaltflächen bleiben für alle anderen sichtbar.
- **Datum und Uhrzeit** nutzen die **nativen Auswahlfelder**, lesen und verhalten
  sich also so, wie du es von anderen Apps auf deinem Handy kennst.
- **Auswahlen in den Editoren** – Kalender, Aufgabenliste, Abschnitt,
  Farb-Label, Klang, Wochentage und Ähnliches – sind **eingeklappt**: ein
  Knopf, der „Feld: aktueller Wert" ansagt und die Optionen in einem kleinen
  Dialog öffnet. Ein Editor ist damit eine Handvoll Wischer, nicht einer pro
  Kalender, den du besitzt.
- **Formulare mit offener Tastatur** (iPhone, VoiceOver): Das Formular
  scrollt dem Fokus nach, sodass das nächste Feld immer über der Tastatur
  liegt. Du wischst also ohne Scrollen bis ans Ende, etwa zu Aufwand und
  Priorität einer neuen Aufgabe.
- **Entscheidungen** – Löschen, die Frage nach dem Teil einer Serie, das
  Mitziehen bei den anderen Kopien, ein neuer Server-Fingerabdruck – stellt
  das Handy als **Pop-up des Systems**, mit dem Ton und den Gesten, die du von
  anderen Apps kennst. Ebenso das Warten, wenn etwas länger dauert (eine Serie
  in Schritten, das Senden von Feedback), und Hinweise wie den nach einem
  Speichern, das nur zum Teil ankam. Auf Android bleibt die Frage nach dem Teil einer Serie
  ein Dialog der App, weil das System dort höchstens drei Knöpfe zeigt.

## Einstellungen nur für Mobil

Ein paar Einstellungen gibt es nur auf dem Handy, unter **Einstellungen →
Allgemein**. Alle werden **nur auf diesem Gerät** gespeichert (sie werden
nicht synchronisiert):

- **Hintergrund-Synchronisation.** Lässt das System die App wecken, um zu
  synchronisieren, während sie im Hintergrund oder geschlossen ist – so kommen
  Änderungen anderer Geräte und neue Erinnerungen an, ohne dass du die App
  öffnest. Aperio wünscht sich das **Aktualisierungs-Intervall** (ebenfalls unter
  Allgemein), mindestens 15 Minuten; den genauen Zeitpunkt bestimmt das
  Betriebssystem (nicht sofort; unter iOS in vom System gewählten Fenstern), es
  ist also ein „best effort". Beim Öffnen synchronisiert die App immer
  vollständig, es geht also nie etwas verloren. Hintergrund-Runden siehst du im
  Sync-Protokoll mit der Kennzeichnung **Hintergrund**. Standard: an.
- **App-Symbol-Badge.** Zeigt auf dem App-Symbol eine Zahl für die heute noch
  offenen Aufgaben plus die heute noch anstehenden Termine. Benötigt die
  Benachrichtigungsberechtigung. Standard: an.
- **Haptisches Feedback.** Eine kurze Vibration, wenn eine Aktualisierung
  externer Daten beginnt und endet. Standard: an.
- **App-Sperre.** Verlangt Face ID oder Touch ID (auf Android: Fingerabdruck
  oder Gesichtserkennung), ersatzweise den Gerätecode, beim Start der App und
  nach einer Minute im Hintergrund – mit der Bildschirmsperre des Geräts.
  Ein- und Ausschalten verlangen jeweils eine Authentifizierung, und
  ohne eingerichtete Bildschirmsperre lässt sich die Sperre nicht aktivieren.
  Die Authentifizierungs-Abfrage erscheint einmal pro Sperre; brichst du sie
  ab, versucht es der Knopf **Entsperren** auf dem Sperrbildschirm erneut. Sie
  schützt den Zugriff auf die App – die Daten auf dem Gerät werden nicht
  zusätzlich verschlüsselt. Synchronisation, Erinnerungen und das Widget
  arbeiten hinter der Sperre weiter, und wird die Bildschirmsperre des Geräts
  entfernt, schaltet sich die App-Sperre selbst aus, statt dich auszusperren.
  Standard: aus.

## Erinnerungen und Benachrichtigungen

Erinnerungen werden als **lokale Benachrichtigungen** zugestellt. Bei der ersten
Nutzung fragt die App nach der **Benachrichtigungsberechtigung** – erteile sie,
damit Erinnerungen (und das App-Symbol-Badge) erscheinen können. Erinnerungstöne
und Vorlaufzeiten funktionieren wie unter
[Benachrichtigungen](/de/guides/tutorial/07-notifications/) beschrieben.

**Ein Tipp auf eine Erinnerung** öffnet, worum es geht: einen Termin im
Termin-Editor, eine Aufgabe im Aufgaben-Editor. Bei einem Serientermin öffnet er
das Vorkommen, zu dem die Erinnerung gehört, ohne vorher zu fragen; im Feld
**Anwenden auf** des Editors lässt sich trotzdem die ganze Serie wählen. Die
Einladung eines anderen öffnet sich schreibgeschützt, wie aus dem Kalender, mit
den Zeiten dieses Vorkommens, ebenso ein Termin aus einem Kalender, den Aperio
nicht beschreiben kann. Ein
Tipp auf die Benachrichtigung **Tageswechsel-Erinnerungen** öffnet die
**Tageswechsel-Übersicht**, auch wenn sie heute schon lief. Wartet die Prüfung
des Tages noch auf eine Aufgabe, die du offen hast, sagt Aperio das, und die
Übersicht öffnet sich, sobald du die Aufgabe schließt. Ist die App-Sperre
an, wartet all das, bis du entsperrt hast.

Unter **Einstellungen, Allgemein, Benachrichtigungstöne** sagt eine Zeile, ob
das Telefon die Benachrichtigungen von Aperio erlaubt: erlaubt; noch nicht
erlaubt; nicht erlaubt, und erlauben lässt es sich nur in den
Systemeinstellungen; oder Aperio konnte es nicht prüfen. Darunter steht ein
Knopf:

- **Benachrichtigungen erlauben**, solange das Telefon noch fragen kann. Er
  fragt, und erlaubst du es, plant Aperio deine Erinnerungen sofort ein.
  Danach sagt Aperio „Benachrichtigungen erlaubt.“ oder „Benachrichtigungen
  sind weiterhin nicht erlaubt.“
- **Systemeinstellungen öffnen** in allen anderen Fällen. Er öffnet die Seite
  von Aperio in den Einstellungen des Telefons.

Die Zeile wird neu gelesen, wenn du den Bildschirm öffnest und wenn du zur App
zurückkehrst. Eine Änderung in den Systemeinstellungen siehst du also auf dem
Rückweg. Kommst du über diesen Knopf aus den Systemeinstellungen zurück, sagt
Aperio die Zeile an.

## Ausstehende Änderungen, wenn Aperio nicht offen ist

Kommt eine Änderung an einer Aufgabe, einem Termin oder einem Kontakt gerade
nicht beim Anbieter an, wartet sie auf dem Handy (siehe
[Aufgaben](/de/guides/tutorial/04-tasks/)). Verlässt du Aperio, geht es so
weiter:

- **iPhone:** Aperio schickt noch etwa 20 Sekunden lang, was hinausgehen kann.
  Bleibt etwas übrig, sagt dir das eine Benachrichtigung. iOS lässt Aperio
  danach nur ab und zu kurz laufen (**Hintergrund-Synchronisation**); am
  sichersten kommt der Rest an, wenn du Aperio wieder öffnest.
- **Android:** Das System schickt den Rest ohne dich, sobald es ein Netz gibt
  und die Wartezeit vorbei ist, auch nach einem Neustart des Handys.

Braucht eine Änderung deine Entscheidung oder eine neue Anmeldung oder
scheitert sie, während Aperio nicht offen ist, sagt das auf beiden eine
Benachrichtigung. Hat das Handy Aperio inzwischen beendet, kommt sie mit der
nächsten **Hintergrund-Synchronisation**; ist die ausgeschaltet, sagt es dir
Aperio beim nächsten Öffnen. Ein Tipp auf die Benachrichtigung öffnet die Liste,
die du auch unter **Einstellungen → Ausstehende Änderungen** findest. Es ist
immer nur eine, und sie verschwindet, wenn du Aperio öffnest.

## Live-Aktivitäten (iPhone)

Von der **letzten Erinnerung** eines Termins bis zu seinem Ende hält das iPhone
ihn auf dem Sperrbildschirm und in der Dynamic Island: Titel, **10:00 – 11:10**,
ab iOS 18 auch, wie weit Beginn und Ende entfernt sind („Beginn in 10 Minuten ·
Ende in 1 Stunde“), Ort und was an dem Tag danach kommt („Danach: Review um
11:00“).
Ist die Erinnerung des nächsten Termins fällig, während noch einer läuft,
wechselt die Aktivität zu ihm.

- **Ab iOS 26:** Aperio plant bei jedem Öffnen die nächsten zwei Aktivitäten
  ein, und das iPhone startet sie zur Erinnerung von selbst. Die Aktivität ist
  dann die Erinnerung: Sie meldet sich statt der Benachrichtigung. Eine stumme
  Erinnerung bleibt eine Benachrichtigung.
- **iOS 17 bis 25:** Die Aktivität startet, wenn du Aperio im Zeitraum eines
  Termins öffnest, zum Beispiel per Tipp auf seine Erinnerung. Die Erinnerung
  bleibt eine Benachrichtigung.
- Keine Aktivität für ganztägige Termine, für Termine ohne Erinnerung, für
  Termine aus dem iPhone-Kalender oder wenn die letzte Erinnerung mehr als zwei
  Stunden vor Beginn liegt.
- Wischst du eine Aktivität weg, bleibt dieser Termin weg; der nächste Termin
  mit eigener Erinnerung kommt wieder.
- Ein Tipp öffnet den Termin.
- Zeigt das iPhone Vorschauen von Mitteilungen nur entsperrt (oder nie), sind
  Titel, Ort und Anschluss auf dem Sperrbildschirm als privat markiert. Ob iOS
  sie dort ausblendet, ist am Gerät noch nicht ausprobiert.
- Nur iPhone: Das iPad hat keine Live-Aktivitäten, und der Schalter fehlt dort.

VoiceOver liest jede Aktivität als einen Satz, die mitlaufenden Zeiten
eingeschlossen. Ohne laufendes Aperio ändert das iPhone eine Aktivität nur
einmal von selbst: zum nächsten Termin, oder zu **Vorbei**, wenn nichts folgt.
Beenden kann sie nur ein laufendes Aperio. Deshalb bittet Aperio iOS, es zum
Ende des Termins kurz im Hintergrund laufen zu lassen, und beendet dann als
Erstes, was vorbei ist. Wann das geschieht, entscheidet iOS: frühestens einige
Minuten nach dem Ende, oft später, manchmal erst Stunden später. Auf jeden Fall endet die
Aktivität, sobald du Aperio öffnest. Ist die **Hintergrund-Synchronisation**
aus, wartet sie immer darauf. Spätestens acht Stunden nach ihrem Start beendet
iOS sie selbst; auf dem Sperrbildschirm kann sie danach noch bis zu vier
Stunden stehen.

Ein- und ausschalten unter **Einstellungen, Allgemein, Live-Aktivitäten für
Termine** (standardmäßig an, nur dieses Gerät). Schalten die iPhone-Einstellungen
Live-Aktivitäten für Aperio aus, sagt das eine Zeile unter dem Schalter, mit
einem Knopf zu diesen Einstellungen.

## Live-Aktivitäten (Android)

Auf Android ist es eine **laufende Benachrichtigung**: Von der letzten Erinnerung
eines Termins bis zu seinem Ende steht sie in der Benachrichtigungsleiste, mit
dem Titel und einem Satz, „Beginnt um 10:00 · Raum 2.14 · Danach: Review um
11:00“, ab Beginn „Läuft bis 11:00 · …“, und einem Countdown daneben. Sie ist
diese Erinnerung: Sie meldet sich einmal, mit dem Ton der Erinnerung, und
TalkBack liest sie einmal vor; alle Änderungen danach kommen still. Ist die
Erinnerung des nächsten Termins fällig, übernimmt eine neue Benachrichtigung
und meldet sich, wie es diese Erinnerung täte.

- **Auf neueren Android-Versionen (ab 16 QPR1)** erscheint sie auch in der
  Statusleiste als Live Update, aber erst 15 Minuten vor Beginn: Google erlaubt das für einen Termin, der gleich
  beginnt, nicht für einen, der noch bevorsteht. Lässt Android Aperio nicht
  hervorheben, sagt das eine Zeile unter dem Schalter, mit einem Knopf zu dieser
  Einstellung; die Benachrichtigung selbst erscheint trotzdem.
- Dieselben Ausnahmen wie auf dem iPhone: keine ganztägigen Termine, keine ohne
  Erinnerung, keine aus dem Gerätekalender, keine, deren letzte Erinnerung mehr
  als zwei Stunden vor Beginn liegt.
- Wischst du sie weg, bleibt sie weg, bis eine eigene Erinnerung kommt: die des
  nächsten Termins oder eine neue für denselben Termin. Ein Tipp öffnet den
  Termin.
- Sie braucht keine geöffnete App: Sie ist vorausgeplant und kommt nach einem
  Neustart oder einem App-Update wieder. Eine Erinnerung, deren Zeitpunkt das
  Telefon verpasst hat (ausgeschaltet oder im Tiefschlaf), meldet sich, sobald
  es geht, solange ihr Termin läuft.

Ein- und ausschalten unter **Einstellungen, Allgemein, Live-Aktivitäten für
Termine** (standardmäßig an, nur dieses Gerät). Ausgeschaltet ist jede
Erinnerung wieder eine gewöhnliche Benachrichtigung.

## Widget auf dem Startbildschirm (iOS)

**Als Nächstes** zeigt die nächsten Termine und fälligen Aufgaben auf dem
Startbildschirm. Hinzufügen wie gewohnt: Startbildschirm gedrückt halten,
**Widget hinzufügen** wählen, **Aperio** suchen und eine Größe auswählen.
VoiceOver liest jede Zeile als einen Satz – Titel, Tag, Uhrzeit – statt als
einzelne Bruchstücke, zwischen denen du wischen musst.

Die Widgets folgen **Aperios Sprache**, nicht der des Telefons – hast du Aperio
also auf einem englischen Telefon auf Deutsch gestellt, sind auch die Widgets
deutsch. Uhrzeitformat und Datumsreihenfolge bleiben die Regionseinstellungen des
Telefons, so wie sich jede andere Uhr auf dem Startbildschirm verhält.

Das Widget liest aus einer kleinen Übersicht, die die App aktuell hält und die
die nächsten sieben Tage abdeckt. Sie wird jedes Mal erneuert, wenn die App
läuft, und bei jeder Hintergrund-Synchronisation – so bleibt das Widget aktuell,
ohne den Akku zu belasten. Zwei Zustände sind bewusst unterschiedlich formuliert:

- **„Nichts geplant."** – in den nächsten sieben Tagen steht wirklich nichts an.
- **„Keine aktuellen Daten. Öffne Aperio."** – das Widget ist über das hinaus,
  was es weiß. Ein Start der App frischt es auf.

Aufgaben lassen sich **direkt im Widget abhaken**: eine Aufgabenzeile *ist* ein
Kontrollkästchen – die ganze Zeile, kein separater Knopf daneben. VoiceOver liest
sie als einen Eintrag, der mit dem Kontrollkästchen und seinem Zustand endet – was
die Zeile ist und was man mit ihr tun kann, kommen also in einem Wisch. Die Zeile
verschwindet, sobald du sie abhakst.

Ein Tipp bewirkt genau das, was ein Tipp in der App bewirkt – auch im
**durchlaufenden** Abhak-Modus: dort schaltet ein Tipp eine Aufgabe von offen auf
in Arbeit, der nächste schließt sie ab. Das entscheidet nicht das Widget, es bittet
um ein Abhaken und die App wendet deine Einstellung an. In welchem Zustand eine
Aufgabe ist, steht an der Zeile selbst: ein leerer Kreis für offen, ein halb
gefüllter für in Arbeit – und das Wort wird zusätzlich vorgelesen, damit keines
der beiden Signale allein steht.

Der Haken wird sofort vermerkt und von der App ausgeführt, sobald sie das
nächste Mal läuft – beim Öffnen oder bei einer Hintergrund-Synchronisation. Das
ist keine Verzögerung, um die du dich kümmern musst: eine Aufgabe abzuschließen
wirkt in Aperio auf Eltern- und Unteraufgaben, schaltet eine Wiederholung weiter
und stellt eine Synchronisation in die Warteschlange – und ein Widget hat weder
den Speicher noch den Zugriff, um das selbst zu tun. Termine haben keinen Knopf,
und künftige Vorkommen einer wiederkehrenden Aufgabe auch nicht: abgehakt wird
das aktuelle, denn das schaltet die Reihe weiter.

Kann der Anbieter den Haken gerade nicht annehmen, wartet er bei den
[ausstehenden Änderungen](/de/guides/tutorial/04-tasks/). Lehnt der Anbieter ihn
ab, steht er dort als fehlgeschlagen, und Aperio sagt es dir.

Kalender, die du auf diesem Gerät ausgeblendet hast, bleiben auch im Widget
ausgeblendet, und ein abgesagter Termin steht nicht darin. Aufgaben kommen aus **allen** Listen, nicht nur aus den gerade in
der Aufgabenansicht ausgewählten – aber nie eine, die jemand anderem zugewiesen
ist. Eine Aufgabe auf einer geteilten Liste, die den Namen einer anderen Person
trägt und nicht deinen, ist deren Arbeit; das Widget lässt sie genauso weg wie
die Kalenderansichten. Nicht zugewiesene Aufgaben und solche, die unter anderem
dir zugewiesen sind, bleiben.

## Widgets auf dem Sperrbildschirm (iOS)

Beide Widgets lassen sich auf den Sperrbildschirm legen, unter die Uhr:
Sperrbildschirm gedrückt halten, **Anpassen** wählen, dann den Bereich unter der
Uhrzeit.

**Als Nächstes** – dieselbe Liste wie auf dem Startbildschirm, gekürzt: drei
Zeilen, jede einzeilig, jede genauso ein Kontrollkästchen. Eine Aufgabe lässt sich
also direkt vom Sperrbildschirm aus erledigen, ohne das Telefon zu entsperren
oder etwas zu öffnen.

**Nächster Termin** ist das andere: eine einzelne Zeile, die sagt, was als
Nächstes ansteht und in wie langer Zeit – „in 25 Minuten", und
sobald es begonnen hat, „Läuft bis 11:00". Es zeigt **nur Einträge mit Uhrzeit**. Ganztägige bleiben bewusst außen vor: es
gibt keinen Moment, auf den heruntergezählt werden könnte, und ein langer –
etwa ein zweiwöchiger Urlaub – würde sonst zwei Wochen lang auf „was steht als
Nächstes an" mit „Urlaub" antworten, quer durch jeden Termin, den du trotzdem
einhalten musst. Steht nichts mit Uhrzeit an, heißt es **„Nichts mit Uhrzeit."** –
was etwas anderes behauptet als „nichts geplant".

Es liest dieselbe Übersicht wie das Widget auf dem Startbildschirm, braucht also
keine eigene Einrichtung. VoiceOver liest es als einen Satz, der damit endet, ob
es sich um einen Termin oder eine Aufgabe handelt – etwas, das weder das Symbol
noch eine Farbe für sich allein sagen kann.

Der Countdown selbst wird nicht mitgesprochen, während er läuft. Eine Zahl, die
sich jede Sekunde ändert, würde ununterbrochen unterbrechen; gesprochen wird die
grobe Form, die du beim Fokussieren hörst.

## Termine und Aufgaben mit Siri anlegen (iPhone)

Sag zum Beispiel **„Neuer Termin in Aperio“** oder **„Neue Aufgabe in
Aperio“**. Siri fragt nach dem Titel, bei einem Termin nach dem Zeitpunkt, und
dann nach dem Kalender oder der Liste. Danach öffnet sich Aperio und legt an,
was du gesagt hast.

Ist der Anbieter gerade nicht erreichbar oder ausgelastet, wartet der Termin
oder die Aufgabe wie jede andere Änderung und geht von selbst hinaus. Lehnt der
Anbieter ab und ist Aperio seit deiner Anfrage offen, nennt dir ein Pop-up den
Grund. Beides steht in den Einstellungen unter **Ausstehende Änderungen**, wo du
es noch einmal versuchen oder verwerfen kannst.

## Widget auf dem Startbildschirm (Android)

**Als Nächstes** gibt es auch unter Android, auf dem Startbildschirm: freie
Stelle gedrückt halten, **Widgets** wählen, **Aperio** suchen. Es liest dieselbe
Übersicht und zeigt dieselben Zeilen, und eine Aufgabenzeile ist auch dort ein
Kontrollkästchen – TalkBack kündigt sie als solches an, mit ihrem Zustand.

Widgets auf dem Sperrbildschirm gibt es unter Android nicht (sie wurden nach
Android 11 entfernt), das Countdown-Widget hat dort also kein Gegenstück. Alles
Übrige – ausgeblendete Kalender, Aufgaben aus allen Listen, was ein Tipp im
jeweiligen Abhak-Modus bewirkt – verhält sich genau wie unter iOS.
