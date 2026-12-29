---
title: "Fehlersuche & Protokolle"
---

Wenn etwas nicht wie erwartet funktioniert, sind Aperios Protokolle der
schnellste Weg zur Ursache. Aperio führt auf deinem Gerät eine rollierende
Protokolldatei — auch im normalen (Release-)Build — die du exportieren und
einem Fehlerbericht beilegen kannst.

## Der Protokolle-Bereich

Öffne **Einstellungen → Protokolle**. Dort kannst du:

- **Den Detailgrad einstellen.** *Normal* ist die Voreinstellung und für den
  Alltag richtig. Wechsle nur zu *Debug* oder *Trace*, während du ein Problem
  nachstellst — sie protokollieren deutlich mehr und machen das Protokoll
  umfangreicher. Die Auswahl wird auf diesem Gerät gemerkt und **nicht** auf
  deine anderen Geräte synchronisiert.
- **Das aktuelle Protokoll ansehen** — die letzten Zeilen der aktuellen
  Protokolldatei, mit einer **Aktualisieren**-Schaltfläche.
- **Das Protokoll in eine Datei exportieren** — Speicherort wählen und dem
  Bericht beilegen.
- **Das Protokoll in die Zwischenablage kopieren** — praktisch zum Einfügen in
  ein Ticket oder einen Chat.
- **Protokolle löschen** — entfernt die gespeicherten Protokolldateien (die
  aktuelle Sitzung protokolliert weiter).
- **Protokolle senden** — öffnet das Feedback-Formular mit angehängten
  Protokollen (siehe [Feedback senden](#feedback-senden)).

## Datenschutz

Der Export ist zum Teilen gedacht, daher ist **Persönliche Daten entfernen**
standardmäßig aktiv: E-Mail-Adressen und Zugriffstokens werden vor dem
Verlassen des Geräts durch Platzhalter ersetzt. Passwörter, die
Sync-Passphrase oder Konto-Tokens protokolliert Aperio ohnehin nie — die
liegen ausschließlich im Schlüsselbund deines Betriebssystems. Lass die
Schwärzung aktiviert, sofern der Support nicht ausdrücklich ein
ungeschwärztes Protokoll anfordert.

## Wo die Protokolle liegen

Die Protokolldateien liegen in deinem Datenverzeichnis im Ordner `logs/`
(`aperio.log.<Datum>`). Einstellungen → Protokolle zeigt den genauen Pfad mit
einer **Pfad kopieren**-Schaltfläche. Dateien, die älter als 14 Tage sind,
werden automatisch entfernt.

## Ein Konto aktualisiert sich nicht mehr

Wenn ein verbundenes Konto nicht mehr aktualisiert werden kann — meist, weil
das Passwort bzw. App-Passwort geändert oder widerrufen wurde — zeigt Aperio
weiter die zuletzt bekannten Daten und warnt dich, statt still zu scheitern:

- **Desktop:** Das Konto in der Seitenleiste trägt eine Warnung, und eine
  höfliche Screenreader-Ansage verweist auf **Einstellungen → Konten**. Dort
  listet das betroffene Konto jeden fehlschlagenden Kalender bzw. jede Liste,
  den Fehler des Anbieters und den Zeitpunkt der letzten erfolgreichen
  Aktualisierung. Deuten die Fehler auf ein Anmeldeproblem hin, öffnet eine
  Schaltfläche **Passwort neu eingeben** direkt den Verbinden-Dialog.
- **Mobil:** Die Sync-Schaltfläche in der Kopfzeile wird zur Warnung (ihre
  Beschriftung nennt das Problem), die Details stehen im Bereich
  **Synchronisierung**, und das betroffene Konto erhält auf dem
  Konten-Bildschirm eine Schaltfläche **Neu verbinden**, um das Passwort neu
  einzugeben bzw. die Anbieter-Anmeldung zu wiederholen.

Der Satz am Ende einer Aktualisierung nennt, was nicht aktualisiert werden
konnte: „Externe Daten aktualisiert, außer: Arbeit und Zuhause.“ (am Handy
nach jeder Aktualisierung, am Desktop nach einer, die du gestartet hast).
Konnte die Aktualisierung gar nichts lesen, sagt er, dass nichts aktualisiert
werden konnte, und die Warnung mit ihrer Ursache folgt; ein erster, noch
unbestätigter Netzaussetzer sagt nur, dass die Aktualisierung beendet ist. Die genannten Konten
werden nicht ein zweites Mal angesagt, außer ihre Ursache wird schwerer, und
ihre Warnungen erscheinen zusammen mit dem Satz.

Gibt das Betriebssystem die Daten eines Kontos nicht frei — die Kalender des
Telefons ohne Zugriff —, steht beim Konto eine Zeile statt einer pro Kalender
(„Aperio darf die Kalender nicht lesen“), am Handy mit einer Schaltfläche, die
die Konten öffnet, wo **Zugriff erlauben…** steht. Wo Aperio nur eines nennt,
geht fehlender Zugriff einem Anmeldeproblem vor, ein Anmeldeproblem einem
ausgelasteten Anbieter und ein ausgelasteter Anbieter allem anderen. Ein
Konto, das schon ausfällt, wird nur dann noch einmal angesagt, wenn seine
Ursache schwerer wird.

Ist der Anbieter ausgelastet — er weist Anfragen ab, weil in kurzer Zeit
viele kamen —, sagt die Warnung das, und dass du nichts tun musst: Aperio
versucht es von selbst erneut, am Handy beim nächsten Aktualisieren, zum
Beispiel wenn du die App wieder öffnest. Seine Zeilen sagen „Der Anbieter
ist ausgelastet.“ Solange er ausgelastet ist, fragen die Ansichten ihn nicht
nach dem, was sie schon zeigen; eine Woche oder ein Monat, die noch nie
geladen wurden, oder eine Liste, die noch nie geladen wurde, werden trotzdem
einmal angefragt.

Nennt der Anbieter, wie lange er warten lässt, fragt Aperio das Konto bis
dahin gar nicht von sich aus, höchstens eine Stunde lang: weder beim
automatischen Aktualisieren noch in den Ansichten, auch nicht für eine Woche
oder Liste, die noch nie geladen wurde. Nur wenn ein Kontingent aufgebraucht
ist und der Anbieter sagt, wann es wieder gefüllt wird, wartet Aperio bis
dahin, auch wenn das Stunden dauert. Die Erinnerungen klingeln dann nach
dem, was Aperio zuletzt gelesen hat, ebenso wenn ein Konto gar nicht
erreichbar ist (ohne Netz, ein Serverfehler). Wer du in einer Aufgabenliste
bist (für die Aufgaben, die dir zugewiesen sind) und deine Adresse bei einem
Konto merkt sich Aperio auf dem Gerät. Wartet ein Konto, nimmt Aperio das
Gemerkte; wo es noch nichts gemerkt hat, warten die Ansichten, und nur was du
öffnest oder drückst, fragt, wer du bist: der Aufgaben-Editor und das Abhaken
einer Aufgabe oder ein Status, den du selbst an ihr setzt, wo auch immer,
solange **In geteilten Listen mir zuweisen** an ist; **Alle erledigt** im
Tagesstart und das Zurücklegen einer Aufgabe in den Backlog weisen dich nicht
zu und fragen daher nicht; auch das Anlegen oder Löschen einer Unteraufgabe
fragt, wenn es den Status ihrer Elternaufgabe ändert. Ohne Netz nimmt es,
was es zuletzt wusste; bearbeitest du ein Konto, vergisst es beides. Eine
Aktualisierung, die du startest, **Kontakte jetzt abgleichen** und die
Änderung eines Kontos fragen trotzdem, am Handy auch ein erteilter Zugriff auf
die Kalender des Geräts für die Konten des Geräts. Ebenso fragt alles, was du
selbst öffnest oder nachschlägst, etwa die Verfügbarkeit, die Mitglieder einer
Liste oder ein Meeting; verschickst du eine Einladung als Datei oder stellst
du die Antwortadresse eines Kalenders ein, fragt Aperio diesen Kalender nach
seiner Adresse; für die vorgeschlagenen Antwortadressen nimmt es bei einem
wartenden Konto die gemerkte und fragt nur, wo es keine kennt. Gelingt
inzwischen ein Abgleich oder ein Speichern, ist die Wartezeit für diese Art
von Daten vorbei, und eine fürs ganze Konto auch; ein Nachschlagen wie die
Verfügbarkeit beendet sie nicht. Eine automatische Aktualisierung, die so
wartet, zählt wie eine, die auf den ausgelasteten Anbieter traf.

Ein kurzer, einmaliger Verbindungsaussetzer löst die Warnung nicht aus: Ein
Netzwerkfehler oder ein ausgelasteter Anbieter wird erst gezeigt, wenn er bei
einer zweiten automatischen Aktualisierung mindestens eine Minute nach der
ersten wieder auftritt — ein Kaltstart mit noch nicht bereitem Netz erzeugt
so keinen Fehlalarm, und die zwei oder drei Aktualisierungen beim Öffnen des
Handys zählen einmal. Trifft eine Ansicht, die von sich aus anfragt, auf einen
ausgelasteten Anbieter, zählt das nicht; jeder andere Fehler dabei zählt jedes
Mal. Ein Anmeldeproblem, das sich nie von selbst behebt, erscheint sofort, und
eine Aktualisierung, die du startest, oder die Änderung eines Kontos meldet
ihr Ergebnis für die betroffenen Konten unmittelbar, auch in den ersten
Sekunden nach dem Start. Die Warnung verschwindet von selbst, sobald eine
Aktualisierung wieder gelingt.

## „Dieses Gerät“ aktualisiert sich nach dem Umzug auf ein neues Telefon nicht mehr

Beim Umzug auf ein neues iPhone kommen Aperios Daten mit, auch das Konto
**Dieses Gerät**, aber nicht die Erlaubnis, die Kalender und Erinnerungen des
Telefons zu lesen: Danach fragt iOS auf jedem Telefon neu. Bis sie erteilt ist,
zeigt Aperio weiter, was es zuletzt gelesen hat, und das Konto aktualisiert
sich nicht.

Gibt es das Konto und hat iOS auf diesem Telefon noch nie gefragt, fragt
Aperio beim Start, sobald die App entsperrt ist und der erste Bildschirm
geladen hat. Erlaube den vollen Zugriff auf die Kalender und auf die
Erinnerungen; Aperio aktualisiert das Konto dann sofort und sagt es an.

Fehlt der Zugriff, trägt **Dieses Gerät** unter Einstellungen → Konten ein
Abzeichen, das sagt, was fehlt (**Kein Zugriff**, **Kalender ohne Zugriff**
oder **Erinnerungen ohne Zugriff**), und die Aktion **Zugriff erlauben…**. Hat
iOS noch nicht gefragt, fragt es jetzt. Hast du abgelehnt, fragt iOS nicht
noch einmal: Die Aktion sagt dann, was fehlt, und öffnet Aperios Seite in der
App „Einstellungen“. Stelle dort **Kalender** und **Erinnerungen** jeweils auf
**Voller Zugriff** (bis iOS 16: einschalten). „Nur Termine hinzufügen“ reicht
nicht: Aperio muss deine Kalender lesen können. Kommst du zurück zu Aperio,
aktualisiert es das Konto und sagt es an, oder es sagt, wofür der Zugriff noch
fehlt. Verbietet eine Einschränkung wie Bildschirmzeit den Zugriff, sagt Aperio
auch das; ändern lässt er sich dann nur bei dieser Einschränkung.

Unter Android gilt dasselbe für die Kalender. Gibt es das Konto und hat
Aperio auf diesem Telefon noch nie gefragt — auch auf einem neuen —, fragt es
beim Start einmal. Danach fragt die Aktion, solange Android fragt, und führt
sonst zu Aperios Berechtigungen in den Android-Einstellungen.

Es gibt ein Konto **Dieses Gerät** pro Telefon. Wählst du unter Konto
hinzufügen noch einmal **Dieses Gerät**, entsteht kein zweites: Fehlt der
Zugriff, führt es zum selben **Zugriff erlauben…**, sonst sagt es, dass das
Konto schon hinzugefügt ist, und springt zu ihm. Steht **Dieses Gerät** zweimal
da (von einer älteren Version zweimal hinzugefügt), erscheint jeder
Gerätekalender doppelt; lösche eines der beiden.

## Erinnerungen erscheinen unter Windows nicht

Windows zeigt Benachrichtigungen nur von Programmen, die einen Eintrag im
Startmenü haben. Aperio läuft ohne Installation und legt diesen Eintrag nur
an, wenn du es möchtest. Bis dahin legt Windows jede Erinnerung ab und zeigt
keine an: kein Banner und nichts im Benachrichtigungscenter.

Was du tun kannst: Öffne **Einstellungen, Allgemein,
Windows-Benachrichtigungen** und wähle **Benachrichtigungen einrichten**. Die
nächste Erinnerung erscheint; Aperio muss dafür nicht neu starten. Denselben
Knopf hat der Hinweis **Erinnerungen werden nicht angezeigt**, den Aperio
einmal pro Start öffnet, wenn eine Erinnerung fällig wurde, die Windows
verborgen hätte.

Der Abschnitt sagt, wie es um den Eintrag steht:

- **Nicht eingerichtet.** Es gibt keinen Eintrag. Richte ihn ein.
- **Eingerichtet.** Windows kann die Erinnerungen anzeigen. Erscheinen sie
  trotzdem nicht, prüfe Windows selbst (unten).
- **Nicht eingerichtet, obwohl es einen Eintrag namens Aperio gibt.** Dieser
  Eintrag wurde nicht für Benachrichtigungen angelegt, zum Beispiel einer,
  den du selbst angelegt hast. **Benachrichtigungen einrichten** fragt, ob
  Aperio ihn ersetzen soll, und ersetzt ihn erst nach deinem Ja.
  **Startmenü-Eintrag entfernen** fasst ihn nie an.
- **Für eine andere Kopie von Aperio eingerichtet**, mit dem Pfad dieser
  Kopie. Das passiert, wenn du den Ordner von Aperio verschoben oder eine
  andere Kopie gestartet hast. Beim nächsten Start richtet Aperio den Eintrag
  auf sich selbst; **Benachrichtigungen einrichten** tut es sofort.
- **Eine Entwicklungsversion.** Aus einem Build-Ordner gestartet, zeigt sie
  ihre Benachrichtigungen als Windows PowerShell an. Es gibt nichts
  einzurichten.
- **Aperio konnte den Startmenü-Eintrag nicht prüfen**, mit dem Fehler.
  Öffne den Abschnitt später noch einmal. Bleibt die Meldung, schick das
  Protokoll mit deinem Bericht (siehe unten).

Ist der Eintrag eingerichtet und erscheinen Erinnerungen trotzdem nicht,
prüfe Windows:

- Unter **Windows-Einstellungen, System, Benachrichtigungen** müssen
  Benachrichtigungen an sein, und **Aperio** darf in der Liste der Apps nicht
  ausgeschaltet sein.
- **Nicht stören** hält Banner zurück. Die Benachrichtigungen warten dann im
  Benachrichtigungscenter.

Die **Erinnerungs-Übersicht** (`Strg+Umschalt+R`) kann dir nicht sagen, ob
eine Benachrichtigung angezeigt wurde. Sie listet die anstehenden
Erinnerungen, berechnet aus deinen Terminen und Aufgaben. Sie ist kein
Protokoll der Benachrichtigungen, die Windows zugestellt hat.

Fehlen nur die Erinnerungen eines Kalenders, sieh nach, ob du ihn auf diesem
Gerät ausgeblendet hast: Dann erinnert er hier nicht.

## Erinnerungen erscheinen am Handy nicht

Das Telefon zeigt die Erinnerungen von Aperio nur, wenn du es erlaubst. Die
App fragt bei der ersten Nutzung danach; hast du abgelehnt, verwirft das
Telefon jede Erinnerung, ohne etwas zu sagen.

Unter **Einstellungen, Allgemein, Benachrichtigungstöne** sagt eine Zeile, wie
es um die Erlaubnis steht:

- **Erlaubt.** Das Telefon zeigt die Erinnerungen an; wie, bestimmen seine
  Systemeinstellungen.
- **Noch nicht erlaubt.** Der Knopf **Benachrichtigungen erlauben** fragt das
  Telefon. Erlaubst du es, plant Aperio deine Erinnerungen sofort ein.
- **Nicht erlaubt, und erlauben lässt es sich nur in den
  Systemeinstellungen.** Der Knopf **Systemeinstellungen öffnen** öffnet dort
  die Seite von Aperio.
- **Aperio konnte nicht prüfen**, ob es Benachrichtigungen zeigen darf. Der
  Knopf öffnet dann ebenfalls die Systemeinstellungen.

Die Zeile wird neu gelesen, wenn du den Bildschirm öffnest und wenn du zur App
zurückkehrst. Eine Änderung in den Systemeinstellungen siehst du also auf dem
Rückweg.

## Eine Aufgabenzeit hat sich einmalig verschoben

Aufgaben mit einer **Uhrzeit** auf einem **CalDAV**-Konto (iCloud Erinnerungen,
Nextcloud, Radicale, Tasks.org) hat Aperio früher als UTC-Zeit abgelegt, obwohl
die Uhrzeit eine lokale Wanduhrzeit ist. Für Aperio selbst fiel das nicht auf,
weil beim Lesen derselbe Fehler rückwärts gemacht wurde — in jedem anderen
Programm war die Aufgabe aber um deinen Zeitzonen-Abstand verschoben.

Seit dieser Version wird die Uhrzeit als das geschrieben, was sie ist. Aufgaben,
die **Aperio selbst** früher mit Uhrzeit angelegt hat, verschieben sich dadurch
**einmalig** um genau diesen Abstand — eine 09:00-Aufgabe steht in
Mitteleuropa danach auf 11:00. Korrigiere sie einmal, danach bleibt sie stehen.
Aufgaben, die in einem anderen Programm angelegt wurden, waren bisher falsch und
sind jetzt richtig.

Eine weitere Sache ist damit behoben: eine Aufgabe, deren Uhrzeit eine
**Zeitzone** mitbringt (so schreiben es Thunderbird, Tasks.org und Nextcloud),
verlor bei uns nicht nur die Uhrzeit, sondern den **ganzen Tag** und lag ohne
Datum im Backlog.

## Eine Terminserie steht nach der Zeitumstellung eine Stunde daneben

Beim Speichern einer Terminserie im Editor von Aperio ging bisher ihre Zeitzone
verloren. Das betraf jede Serie mit Zeitzone, die seit Juni 2026 in Aperio als
Ganzes bearbeitet wurde, auch Serien, die anderswo angelegt wurden, etwa auf dem
iPhone, in Outlook oder im Google-Kalender, und im lokalen Kalender genauso wie
bei iCloud, Google, Microsoft 365 oder Exchange. Ein Termin, der im Editor zur
Serie wurde, bekam gar keine Zeitzone.

Ohne Zeitzone behält eine Serie ihre Uhrzeit in UTC. Nach der Zeitumstellung
steht sie eine Stunde zu früh oder zu spät, bei uns und in jedem anderen
Programm, das den Kalender liest. In den Kalenderansichten sieht man es schon,
wenn man über die nächste Umstellung hinaus blättert.

Seit dieser Version behält der Editor die Zeitzone, und ein Termin, der zur
Serie wird, bekommt die Zeitzone deines Geräts. Meldet dein Gerät UTC oder eine
Zeitzone, die Aperio nicht kennt, bekommt die Serie keine Zeitzone.

Eine Serie, deren Zeitzone UTC unter einem anderen Namen ist, etwa „Etc/UTC“
oder „GMT“, gilt als Serie ohne Zeitzone; ihre Zeiten ändern sich dadurch nicht.
Dasselbe gilt für eine Zeitzone, die Aperio nicht kennt, etwa den Namen einer
Windows-Zeitzone oder einen reinen Versatz wie „+05:30“. Eine Serie mit so einem
Versatz wiederholt sich jetzt in UTC, und nahe Mitternacht können ihre Termine
auf andere Tage fallen als bisher. Alle diese Serien wiederholen sich in UTC, in
den Ansichten und in den Erinnerungen gleich, und stehen nach der Zeitumstellung
eine Stunde daneben, wie oben beschrieben.

Eine Serie, die ihre Zeitzone schon verloren hat, ändert Aperio nicht von
selbst: Für Aperio sieht sie genauso aus wie eine Serie, die absichtlich in UTC
geführt wird. Um eine betroffene Serie zu reparieren, öffne die ganze Serie und
wähle unter **Zeitzone Beginn** die Zeitzone, die sie hatte. Fragt Aperio
dann **Welcher Wochentag soll gelten?**, nimm die Tage, wie die Regel sagt,
wenn die Regel die Tage nennt, an denen die Serie gemeint war. Ein Termin, den
du vor dem Verlust der Zeitzone gelöscht hattest, ist danach wieder gelöscht.

## Ein Exchange-Termin ist verschoben, nachdem er zur Serie wurde

Hast du in Aperio einen Termin auf einem Exchange-Konto zur Serie gemacht oder
einer ganztägigen Exchange-Serie Uhrzeiten gegeben, stand der Termin danach
meist um ein oder zwei Stunden verschoben, nahe Mitternacht auch an einem
anderen Tag. Ein in
Aperio angelegter Termin am Montag um 00:30 stand danach zum Beispiel sonntags
um 23:30.

Exchange behält beim Wechsel der Zeitzone die gespeicherte Uhrzeit und deutet
sie in der neuen Zone. Seit dieser Version schickt Aperio die Zeitzone zuerst
und danach Beginn und Ende, so bleibt der Termin, wo er war. Bekommt eine
ganztägige Serie Uhrzeiten, schickt Aperio Beginn und Ende vor und nach der
Zeitzone und danach die Wiederholung: Die Zeitzone zuerst lehnt Exchange bei
einer täglichen Serie ab, und ohne die Wiederholung begänne die Serie einen
Tag später.

Was du tun kannst: Eine Serie, die schon verschoben ist, verschiebst du einmal
von Hand an die richtige Stelle.

## Aperio fragt, ob Vorkommen einer Serie verloren gehen dürfen

Beim Speichern einer Exchange-Serie fragt Aperio manchmal „Vorkommen gehen
verloren“, mit einem Satz wie: „„Teamrunde“: Diese Änderung schreibt Beginn und
Ende der Serie neu. Exchange verwirft dabei ein Vorkommen, das einzeln geändert
wurde: Es nimmt wieder die Angaben der Serie an. Trotzdem speichern?“

Exchange verwirft jedes einzeln geänderte und jedes gelöschte Vorkommen einer
Serie, sobald sich die Uhrzeit ihres Beginns, ihre Dauer oder das Muster ihrer
Wiederholung ändert: wenn du die Serie auf eine andere Uhrzeit oder einen
anderen Tag legst, ihre Dauer änderst, sie ganztägig machst, ihr eine andere
Zeitzone gibst oder andere Wochentage, einen anderen Abstand oder eine andere
Häufigkeit wählst (täglich statt wöchentlich). Titel, Ort und Erinnerung ändern
daran nichts, und in aller Regel auch die Anzahl der Termine und ihr Ende nicht;
dann fragt Aperio nicht. Nur bei einer Serie, deren Zeitzone Aperio mit ihrer
Wiederholung neu schreibt (siehe unten), bringen auch sie die Frage.

Eine andere Zeitzone nur für das Ende der Termine, etwa bei einem Flug, ändert
daran ebenfalls nichts: Die Termine bleiben zu denselben Zeiten, und Exchange
behält die Vorkommen; Aperio fragt nicht. Nur wenn Exchange Beginn oder Ende
bisher ohne Zeitzone speichert oder in einer Zeitzone, die Aperio nicht genauso
zurückschreiben kann (etwa eine eigene Zeitzone aus einem anderen Programm),
fragt es weiter.

Gelöschte Vorkommen löscht Aperio nach dem Speichern selbst wieder, dort, wo sie
jetzt stehen. Nur wenn du das Muster und die Uhrzeit oder den Tag zugleich
änderst oder Aperio die Zeitzone der Serie nicht lesen kann, lässt sich nicht
sagen, wo sie stehen; dann zählt die Frage sie mit. Einzeln geänderte Vorkommen
gehen verloren: Sie nehmen wieder die Angaben der Serie an.

Was du tun kannst: „Abbrechen“ lässt die Serie, wie sie ist, und deine Änderung
bleibt im Editor stehen. „Trotzdem speichern“ speichert sie. Ließ sich ein
gelöschtes Vorkommen danach nicht wieder löschen, nennt Aperio seinen Tag; lösche
es dann einzeln. War Exchange nur ausgelastet, zu langsam oder nicht erreichbar,
sagt Aperio das, blendet das Vorkommen aus und löscht es später noch einmal. Bis
dahin steht die Löschung unter
[Ausstehende Änderungen](/de/guides/tutorial/03-events/#änderungen-die-noch-nicht-angekommen-sind).
Du musst dann nichts tun, außer die Gäste haben vom Speichern erfahren: Dann
fragt Aperio dich dort, bevor es löscht, denn auch davon erfahren sie.

Wählst du unter **Zeitzone Beginn** eine andere Zeitzone, kommt die Frage
beim Speichern ebenso, wenn dabei etwas verloren ginge. Ohne deine Wahl fragt
Aperio nach einer anderen Zeitzone nur, wenn die Zeitzone der Serie anderswo
geändert wurde, seit Aperio sie zuletzt gelesen hat, oder wenn Exchange das
Ende der Serie in einer Zeitzone speichert, die Aperio nicht genauso
zurückschreiben kann (etwa eine eigene Zeitzone aus einem anderen Programm).
Im ersten Fall öffne die Serie neu, sobald Aperio den Kalender aktualisiert
hat. Würde bei einer solchen Serie etwas verloren gehen —
einzeln geänderte Vorkommen oder gelöschte, die Aperio nicht zuordnen kann —,
kommt die Frage, sobald du ihre Wiederholung änderst, auch nur die Anzahl der
Termine oder ihr Ende; sie ab einem späteren Termin zu ändern oder zu löschen
lehnt Aperio dann mit dem Satz ab (unten). Sonst speichert Aperio und löscht die
gelöschten wieder.

Ziehst du eine Serie mit der Maus und wählst „Ganze Serie“, stellt Aperio
danach dieselbe Frage in einem eigenen Dialog; „Trotzdem speichern“ verschiebt
die Serie, „Abbrechen“ lässt sie, wo sie war. Überträgst du eine Änderung an
Kopien in anderen Kalendern, überträgt Aperio sie zuerst an alle übrigen Kopien
und fragt dann einmal nach den Kopien, deren Serie Vorkommen verlöre, jede mit
ihrem Kalender: „Trotzdem übertragen“ überträgt die Änderung auch dorthin;
„Abbrechen“ lässt diese Kopien unverändert, und Aperio nennt sie unter „Nicht
geändert“.

Eine Serie ab einem ihrer Termine zu ändern oder zu löschen kürzt nur die alte
Serie, und das behält ihre einzeln geänderten und gelöschten Vorkommen. Wo
Aperio dabei die Zeitzone neu schriebe (siehe oben) und etwas verloren ginge,
kürzt es die Serie nicht: Aperio fragt dort nicht, sondern sagt den Satz und
ändert nichts. Das geht dann in Outlook. Auch eine Serie mit Uhrzeit, die
Exchange in einer Zeitzone speichert, die Aperio nicht lesen kann, kürzt Aperio
nicht (siehe den nächsten Abschnitt). Ab ihrem ersten Termin geändert, wird die
ganze Serie neu geschrieben, und Aperio fragt wie im Editor.

Kann Aperio den aktuellen Stand einer Serie nicht vom Server lesen, ändert es
sie nicht, denn dann weiß es nicht, was verloren ginge. Aperio sagt dann:
„Aperio konnte den aktuellen Stand dieses Termins nicht vom Server lesen und hat
ihn deshalb nicht geändert. Versuche es gleich noch einmal.“

## Exchange speichert einen Termin in einer Zeitzone, die Aperio nicht lesen kann

Aperio sagt dann: „Exchange speichert diesen Termin in einer Zeitzone, die
Aperio nicht lesen kann. Seinen Tag kannst du deshalb hier nicht ändern; den
Titel und anderes schon. Es wurde nichts geändert.“

Exchange legt einen ganztägigen Termin auf die Mitternächte der Zeitzone, in
der es ihn speichert. Damit der Termin einen Tag lang bleibt, schreibt Aperio
einen neuen Tag deshalb als Mitternacht in genau dieser Zeitzone. Meist kennt
Aperio sie: eine Windows-Zeitzone wie „W. Europe Standard Time“ oder einen
Namen wie „Europe/Berlin“. Eine eigene Zeitzone, etwa „Customized Time Zone“
bei Terminen aus anderen Programmen, kann Aperio lesen, wenn Exchange ihre
Regeln mitschickt. Schickt Exchange nur einen Namen, den Aperio nicht kennt,
ohne ihre Regeln, rät Aperio nicht: Sonst stünde der Termin danach in Outlook
über zwei Tage.

Eine Serie mit Uhrzeit in so einer eigenen Zeitzone wiederholt sich in Aperio
auf der Zeitzone, die genau dieselbe Uhr hat. Hat die Zeitzone deines Geräts
diese Uhr, ist es ihre: Eine Serie auf mitteleuropäischer Zeit zeigt auf einem
Gerät in Berlin die Zeitzone Berlin, auf einem in Paris die Zeitzone Paris, zu
denselben Zeiten. Speicherst du die Serie, behält sie in Exchange ihre eigene
Zeitzone, solange die Uhr gleich bleibt. In UTC läuft die Serie, nach einer
Zeitumstellung eine Stunde daneben, nur dann, wenn Exchange die eigene
Zeitzone ohne ihre Regeln schickt oder keine benannte Zeitzone ihre Uhr hat.

Was du tun kannst: Ändere den Tag in Outlook. Alles andere, etwa Titel, Ort
oder Erinnerung, kannst du in Aperio weiter ändern, solange du den Tag dabei
nicht verschiebst.

Derselbe Satz kommt, wenn du eine Serie mit Uhrzeit ab einem ihrer Termine
änderst oder löschst und Exchange sie in so einer Zeitzone speichert. Den Tag,
an dem die gekürzte Serie endet, zählt Exchange in dieser Zeitzone; Aperio
wüsste also nicht, an welchem Tag es sie enden lassen soll, und ändert nichts.
Ändere oder lösche diese Serie ab dem Termin in Outlook. Titel, Ort und
Erinnerung der Serie kannst du in Aperio weiter ändern.

Ähnlich klingt: „Aperio konnte den aktuellen Stand dieses Termins nicht vom
Server lesen und hat ihn deshalb nicht geändert.“ Um die Zeitzone zu kennen,
liest Aperio den Termin vor dem Speichern vom Server. Gelingt das nicht, etwa
weil der Server gerade nicht antwortet, schickt Aperio nichts. Versuche es
nach einem Moment noch einmal.

## Ein Termin zeigt nach dem Speichern in Aperio die Zeitzone UTC

Bis zu dieser Version hat Aperio einen Termin mit Uhrzeit, der keine Serie
war, beim Speichern ohne seine Zeitzone in iCloud und andere CalDAV-Kalender,
zu Google und zu Microsoft 365 geschrieben. Die Uhrzeit blieb richtig, aber
Outlook, Google Kalender, Apples Kalender und die Kalender deiner Gäste
zeigten danach UTC als seine Zeitzone. Auch beim Kopieren, beim Verschieben in
einen anderen Kalender und beim Import ging die Zeitzone verloren.

Jetzt behält Aperio die Zeitzone eines Termins, wenn du ihn speicherst,
verschiebst, kopierst oder importierst, am Beginn und am Ende; ein Flug behält
also beide. Ein neuer Termin bekommt die Zeitzone deines Geräts, wo sein
Kalender sie speichern kann, im Editor, mit **Termin schnell anlegen** und mit
Siri ebenso. Ganztägige Termine haben keine. Manche Kalender behalten weniger:

- **iCloud, andere CalDAV-Kalender und Google** behalten auch die Zeitzone
  eines einzeln geänderten Termins einer Serie. Ein Termin der Serie, den du
  zum ersten Mal änderst, bekommt die Zeitzone der Serie.
- **Exchange**: Ein einzeln geänderter Termin einer Serie hat dort immer die
  Zeitzone der Serie; eine eigene kann Exchange für ihn nicht speichern. Ein
  Termin der Serie, den Aperio zu einem eigenen Termin macht, bekommt ebenfalls
  die Zeitzone der Serie: wenn du ihn zum ersten Mal änderst, einen schon
  geänderten auf oder über einen anderen Termin der Serie verschiebst oder ihn
  in den nächsten hineinragen lässt.
- **Microsoft 365**: Dort liest Aperio Serien nur als einzelne Termine. Jeder
  Termin einer Serie geht weiter in UTC hinaus, zur richtigen Uhrzeit, bis
  Aperio Serien von Microsoft 365 liest. Ein Termin, der keine Serie ist und
  in der Stunde beginnt oder endet, die die Uhr beim Zurückstellen zweimal
  zeigt, geht ebenfalls in UTC hinaus, zur richtigen Uhrzeit, und das
  Protokoll vermerkt es.
- **iPhone**: Ein Kalender auf dem iPhone behält eine Zeitzone je Termin.
  Aperio speichert, kopiert, verschiebt oder importiert einen Termin dorthin
  erst, wenn Beginn und Ende dieselbe Zeitzone haben.
- **Android**: siehe den nächsten Abschnitt.
- Der Editor speichert einen Termin nur mit Zeitzonen, die sein Kalender
  speichern kann, und Aperio kopiert oder verschiebt keinen Termin in einen
  Kalender, der seine Zeitzone nicht speichern kann. Der Dialog
  **Verschieben oder kopieren** nennt dann die Zeitzone und bleibt offen: Wähle
  einen anderen Kalender oder ändere die Zeitzone im Termin. Ziehst du den
  Termin in der Seitenleiste auf einen solchen Kalender, bleibt er, wo er
  ist, und dein Screenreader hört denselben Satz. Ein Duplikat bleibt im
  eigenen Kalender; dort hilft nur eine andere Zeitzone im Termin. Die
  Importliste wählt einen Termin ab, dessen Zeitzone der Kalender nicht
  speichern kann, und sagt, warum; wähle einen anderen Kalender, oder öffne
  ihn über **Bearbeiten …** und ändere dort die Zeitzone. Eine Einladung, die
  der Kalender als fremde behält, behält im Editor ihre Zeitzone; bei ihr
  hilft nur ein anderer Kalender. Ein Kalender, der gar keine Zeitzonen
  speichert, nimmt einen Termin mit Uhrzeit ohne Zeitzone. Eine Zeitzone, die
  der Kalender doch nicht speichern kann, lässt Aperio bei einem Termin, der
  keine Serie ist, trotzdem weg, und das Protokoll nennt sie: wenn du ihn auf
  einem Exchange-Server anlegst, dorthin importierst, kopierst oder
  verschiebst, der eine Zeitzone nicht kennt, die Exchange sonst speichern
  kann. Stellst du einen Termin, der schon dort ist, auf eine solche Zeitzone,
  behält er seine alte.

Die Kalenderansichten, Erinnerungen und das Widget zeigen weiter jeden Termin
auf der Uhr deines Geräts. Direkt nach dem Update kann ein Termin, den du
geöffnet hast, bevor Aperio seinen Kalender einmal gelesen hat, noch in UTC
gespeichert werden.

Was du tun kannst: Stelle die Zeitzone in der anderen App wieder ein, etwa in
Outlook oder Google Kalender. Aperio behält sie danach, außer an einem Termin
einer Serie von Exchange oder Microsoft 365 (siehe oben).

## Ein Android-Termin zeigt in einer anderen App die Zeitzone UTC

Bis zu dieser Version hat Aperio jeden Termin, den du in einem Kalender auf
einem Android-Handy geändert hast, mit der Zeitzone UTC gespeichert. Die
Uhrzeit blieb richtig, aber andere Apps wie Google Kalender zeigen danach UTC
als seine Zeitzone.

Jetzt behält Aperio die Zeitzone, die ein Termin auf dem Handy hat, wenn du
ihn änderst. Zeigt ein Termin schon UTC, stelle seine Zeitzone in der anderen
App wieder ein; Aperio lässt sie danach stehen. Auf dem iPhone hat Aperio die
Zeitzone eines Termins nie so geändert.

Einen neuen Termin, den du in Aperio anlegst, im Editor oder mit **Termin
schnell anlegen**, speichert Aperio mit der Zeitzone deines Geräts. Einen
Termin ohne eigene Zeitzone, den du in einen Kalender auf einem Android-Handy
kopierst, verschiebst oder importierst, speichert Aperio weiter ohne, und
Android zeigt ihn in UTC. Auch hier stimmt die Uhrzeit, und stellst du seine
Zeitzone in der anderen App ein, behält Aperio sie.

## Nach dem Verschieben, Kopieren oder Duplizieren einer Serie ist ein Termin wieder da

Verschiebst du eine ganze Serie in einen anderen Kalender, kopierst sie,
duplizierst sie oder wählst im Editor einen anderen Kalender für sie, schreibt
Aperio sie dort als neue Serie. Sie nimmt die gelöschten Termine der alten
Serie mit:

- Ein einzeln geänderter Termin, etwa in Outlook, kommt nach iCloud, in andere
  CalDAV-Kalender, nach Exchange und nach Google unverändert mit, außer du
  änderst im selben Schritt die Zeiten oder die Zeitzone der Serie. Exchange
  merkt sich für ihn keine eigene Zeitzone: Er steht dort zum selben
  Zeitpunkt, in der Zeitzone der Serie. Bei Exchange und Google kommt einer,
  der schon vor heute vorbei war, nicht mit, und auch keiner, den die Serie
  nicht mehr erreicht. Einer, der nicht mitkommt, ist zu seiner üblichen Zeit
  wieder da, mit Titel, Ort und Uhrzeit der Serie; hat die Serie dort keinen
  Termin mehr, fehlt er. Aperio sagt, wie viele das sind, und fragt, bevor es
  etwas schreibt. Nach dem Verschieben sind ihre eigenen Änderungen mit der
  alten Serie weg; nach dem Kopieren oder Duplizieren bleiben sie in der
  alten.
- Ein Termin, der beim Ändern in Aperio zu einem eigenen Termin wurde, bleibt
  im alten Kalender: Er gehört nicht mehr zur Serie. Verschiebe ihn einzeln.
- Exchange lässt keinen Termin auf oder über einem anderen seiner Serie stehen
  und keinen in den nächsten hineinragen. Ein Termin, der im alten Kalender so
  lag, wird in Exchange zu einem eigenen Termin, zur selben Zeit und mit
  denselben Angaben.
- Nach Exchange, Google oder Microsoft 365 verschoben oder kopiert, oder in
  Exchange oder Google dupliziert, behält die neue Serie die Löschungen ab
  heute: Exchange und Microsoft 365 nehmen beim Anlegen einer Serie keine an,
  und Google löscht einen Termin, indem es ihn absagt, deshalb entfernt Aperio
  sie danach einzeln. Die vor heute erscheinen wieder.

Was du tun kannst: Lösche oder ändere den wieder aufgetauchten Termin im neuen
Kalender.

Sagt Aperio, dass die Serie nicht geladen werden konnte, wurde nichts
geändert. Vor dem Verschieben liest es die Serie immer aus ihrem Kalender,
denn die alte wird danach gelöscht. Geht das gerade nicht, wartet das
Verschieben in den Kalender eines Anbieters (siehe
[Änderungen, die noch nicht angekommen sind](/de/guides/tutorial/03-events/#änderungen-die-noch-nicht-angekommen-sind)),
nicht aber das in einen Kalender auf diesem Gerät. Beim Kopieren und Duplizieren
liest Aperio die Serie, wo es sie nicht ganz kennt, etwa aus Google oder einem
abonnierten Kalender. Versuche es noch einmal, sobald eine Verbindung besteht.

## Aperio hat eine neue Serie wieder entfernt

Bei Exchange, Google und Microsoft 365 legt Aperio eine neue Serie zuerst an
und entfernt ihre gelöschten Termine dort danach einzeln, während der Dialog
**Vorgang läuft, bitte warten …** zu sehen ist: Exchange und Microsoft 365
nehmen eine neue Serie ohne sie an, und Google löscht einen Termin, indem es
ihn absagt. Bei Exchange und Google schreibt es die einzeln geänderten Termine
dort auf dieselbe Weise. Gelingt das nicht ganz — der Kalender findet einen
Termin nicht, antwortet zu langsam, oder die Serie hat danach nicht genau die
Löschungen und Änderungen, die Aperio gemacht hat —, entfernt Aperio die neue
Serie wieder und sagt das: Es wurde nichts geändert, die alte Serie ist, wie
sie war. Bei Exchange und Microsoft 365 liegt die entfernte Serie in den
gelöschten Elementen. Hatte die Serie Leute eingeladen, haben sie auch die
Absage bekommen, und die Meldung sagt das; bei Google können sie, wenn du sie
benachrichtigt hast, auch für jeden Termin eine Absage bekommen haben, den
Aperio vorher abgesagt hatte. Sagt sie, es habe zu lange gedauert, hat der
Kalender langsam geantwortet, oder die Serie hat ab heute sehr viele gelöschte
oder geänderte Termine. Sagt sie, der Anbieter sei ausgelastet gewesen, hat
der Kalender Aperio immer wieder warten lassen: Das tut er, wenn in kurzer
Zeit viele Anfragen kommen. Sagt sie, das Einladen sei fehlgeschlagen, stand
die Serie schon richtig da, und nur die Einladung ging nicht durch, etwa weil
der Kalender eine Adresse nicht annimmt.

Eine neue Serie mit gelöschten, aber ohne geänderte Termine entfernt Aperio nur
wieder, wenn der Kalender etwas endgültig ablehnt oder Google den Eingeladenen
schon Bescheid gesagt hat. Fehlt nur die Verbindung oder ist der Anbieter
ausgelastet, bleibt sie stehen und wird später fertig. Bis dahin steht sie unter
[Ausstehende Änderungen](/de/guides/tutorial/03-events/#änderungen-die-noch-nicht-angekommen-sind).

Was du tun kannst: Versuche es später noch einmal; ist das Einladen
fehlgeschlagen, prüfe vorher die Eingeladenen. Scheitert es weiter, schick das
Protokoll mit der Meldung (siehe unten): Es nennt den Schritt, der gescheitert
ist, und warum, ohne Kennungen von Terminen oder Kalendern.

Steht die Serie richtig da und sind die Einladungen schon verschickt, sieht
Aperio sie zuletzt noch einmal an. Antwortet der Kalender dabei nicht mehr,
bleibt die Serie stehen, damit niemand eine Absage bekommt, und Aperio sagt,
dass es sie nicht noch einmal ansehen konnte. Die Serie ist dann gespeichert:
Leg sie nicht noch einmal an, sondern sieh nur kurz nach, ob die gelöschten
Termine dort wirklich fehlen und die geänderten so sind, wie sie waren.

## Eine neue Serie steht möglicherweise zusätzlich im Kalender

Konnte Aperio eine neue Serie bei Exchange, Google oder Microsoft 365 weder
fertigstellen noch wieder entfernen, sagt es, dass sie jetzt möglicherweise
zusätzlich im Kalender steht — neben der alten, ab dem Tag, an dem du geteilt
hast, oder im anderen Kalender nach dem Verschieben oder Kopieren. Diese
Meldung lässt sich nur schließen: Erneutes Speichern legte noch eine Serie an.
Können schon Einladungen rausgegangen sein, sagt die Meldung auch das.

Was du tun kannst: Öffne den Kalender, in Aperio oder in der App des Kalenders
(Outlook, Google Kalender), und lösche die Serie, die doppelt da ist. Bei
Exchange können daneben oder stattdessen einzelne Termine der Serie übrig
sein, die der Kalender nicht in der Serie halten kann; lösche auch die. Eine
Serie in Microsoft 365 löschst du in Outlook: Aperio zeigt sie nur als
einzelne Termine.

## Der Anbieter ist gerade ausgelastet

Kommen in kurzer Zeit viele Anfragen, weisen manche Anbieter weitere eine
Weile ab. Aperio sagt dann „Der Anbieter ist gerade ausgelastet“: beim
Speichern mit „Es wurde nichts geändert“, beim Laden, bei der Verfügbarkeit
und bei Meetings ohne. In einem Editor bleibt deine Eingabe stehen; die
Ansichten zeigen, was zuletzt geladen wurde. Konnten am Desktop die
Abschnitte einer Liste noch nicht geladen werden, sagt das die
Abschnittsauswahl im Aufgaben-Editor und unter Verschieben/Kopieren; ein
Abschnitt, den du dort anlegst, steht trotzdem darin. Wie lange der
Anbieter warten lässt, sagt Aperio nicht, es steht im Protokoll; so lange
fragt Aperio das Konto nicht von sich aus.

Änderst oder löschst du etwas, das es schon gibt, hebt Aperio das meist auf
und schickt es selbst nach, sobald der Anbieter antwortet. Was dabei warten
kann und was nicht, steht für jedes einzeln:
[Aufgaben](/de/guides/tutorial/04-tasks/#änderungen-die-noch-nicht-angekommen-sind),
[Termine](/de/guides/tutorial/03-events/#änderungen-die-noch-nicht-angekommen-sind),
[Kontakte](/de/guides/tutorial/05-contacts/#änderungen-die-noch-nicht-angekommen-sind).

Was du sonst tun kannst: Warte einen Moment und versuche es noch einmal.

## Eine Änderung wurde nur zum Teil gespeichert

Manche Anbieter speichern eine Aufgabe, einen Termin oder einen Kontakt in
mehreren Schritten: erst das Element, dann zum Beispiel die Zuständigen, das
Foto oder die Mitglieder einer Gruppe. Scheitert nach dem ersten ein
späterer Schritt, weil der Anbieter ausgelastet ist, die Verbindung abbricht
oder er ihn ablehnt, steht das Element, aber nicht alles daran. Aperio sagt
dann, dass die Änderung nur zum Teil gespeichert ist, bei welchem Schritt sie
abbrach, etwa beim Speichern der Personen oder bei der Zuordnung zum
Abschnitt, und warum. Was
nach diesem Schritt kam, fehlt ebenfalls. Die Meldung lässt sich nur schließen:
Erneutes Speichern legte das Element ein zweites Mal an. Die Ansicht lädt neu
und zeigt, was beim Anbieter steht.

Bei einer bestehenden Aufgabe holt Aperio den fehlenden Schritt selbst nach,
wenn der Anbieter nur ausgelastet oder nicht erreichbar war. Es sagt dann, dass
bisher nur ein Teil gespeichert ist und dass es den Rest schickt; du musst
nichts tun. Mehr dazu steht unter
[Änderungen, die noch nicht angekommen sind](/de/guides/tutorial/04-tasks/#änderungen-die-noch-nicht-angekommen-sind).

Nimmt der Anbieter das Foto eines neuen Kontakts nicht an, steht der Kontakt
ohne Foto, und Aperio sagt das.

Legst du eine Aufgabe mit Unteraufgaben an und scheitert eine Unteraufgabe,
bearbeitet der Editor danach die angelegte Aufgabe: Die noch nicht angelegten
Unteraufgaben stehen unter einer eigenen Überschrift, und Speichern übernimmt
deine Änderungen an der Aufgabe und legt die noch fehlenden Unteraufgaben an.
Eine Unteraufgabe, deren Antwort verloren ging, wurde vielleicht angelegt:
Aperio sagt das und bietet sie nicht noch einmal an; prüfe sie.

Wurde eine Aufgabe nur zum Teil gespeichert, kam ihr neuer Status aber an (ein
späterer Schritt wie ihre Zuständigen wurde abgewiesen), übernehmen die
Aufgaben darüber und darunter ihn trotzdem, wie beim Abhaken; nimmt eine ihn
nicht an, sagt die Meldung das danach. Kam der Status selbst nicht an, lässt
der Editor sie, wie sie waren; beim Abhaken schreibt Aperio sie trotzdem, und
manche können den neuen Status haben, während die Aufgabe ihren alten behielt.
Lehnt der Anbieter das Abhaken selbst ab, etwa weil dir dort ein Recht fehlt,
und ging bei einer Aufgabe darüber oder darunter die Antwort verloren, nennt
die Meldung beides: warum er ablehnte, und dass offen ist, ob jene Aufgabe den
neuen Status bekam. Dasselbe gilt für die Knöpfe des Tagesstarts, die alle
Aufgaben auf einmal ändern, und am Desktop für das Rückgängigmachen des
automatischen Übertrags. Am iPhone gelingt das noch nicht immer: Dort geht
unterwegs verloren, welcher Art ein Fehler ist, und die Meldung nennt dann nur
eines von beiden.

In Vikunja kann eine Spalte eine Höchstzahl an Aufgaben haben. Ist der
Abschnitt voll, steht beim Bearbeiten der Rest, und Aperio sagt, dass das
Speichern bei der Zuordnung zum Abschnitt abbrach, weil er voll ist; die
Aufgabe bleibt in ihrem alten Abschnitt. Eine neue Aufgabe, die nicht
erledigt ist, legt Vikunja zuerst in die Standardspalte des Projekts. Ist die voll, entsteht
nichts, und Aperio sagt das. Ist nur der Abschnitt voll, den du gewählt hast,
landet die neue Aufgabe in der Standardspalte, und Aperio sagt das noch
nicht; ordne sie dann im Editor neu zu, sobald dort Platz ist.

Was du tun kannst: Öffne das Element noch einmal, prüfe, was angekommen ist,
und ergänze, was fehlt; war der Anbieter ausgelastet, warte damit einen
Moment. Hat der Anbieter den Schritt abgelehnt, etwa weil dir dort ein Recht
fehlt, hilft erneutes Speichern nicht; kläre das zuerst beim Anbieter. Ist ein
Abschnitt voll, verschiebe zuerst eine andere Aufgabe aus ihm heraus oder
erhöhe in Vikunja die Höchstzahl der Spalte, und ordne die Aufgabe dann
erneut zu.

## Nach dem Verschieben steht das Original noch da

Verschiebst du eine Aufgabe oder einen Termin in eine andere Liste oder einen
anderen Kalender — außer zwischen zwei lokalen von Aperio, auch innerhalb
eines Kontos —, legt Aperio dort eine Kopie an und löscht dann das Original.
Geht das Löschen gerade nicht, steht das Verschobene am Ziel, und das Original
bleibt vorerst, wo es war. Verschiebe es nicht noch einmal, denn das legte am
Ziel eine zweite Kopie an.

Aperio löscht das Original selbst, sobald der Anbieter wieder antwortet. Bis
dahin trägt es eine Markierung, und unter **Einstellungen → Ausstehende
Änderungen** steht „Original eines verschobenen Termins löschen“ oder „Original
einer verschobenen Aufgabe löschen“. Hat jemand das Original inzwischen geändert
oder könnte das Löschen Gäste benachrichtigen, fragt Aperio dich dort vorher.
Lehnt der Anbieter das Löschen ab, steht dort, warum, und du kannst es noch
einmal versuchen. Sagt Aperio, dass sich das Original nicht löschen oder
entfernen ließ, lösche es selbst.

Das Original einer Aufgabe löscht Aperio nicht von selbst, solange in der alten
Liste noch eine Unteraufgabe darunter steht: weil du sie behalten hast, weil der
Anbieter ihr Löschen abgelehnt hat oder weil sie erst später dazukam. Unter
**Ausstehende Änderungen** steht dann, dass darunter noch eine Unteraufgabe
steht. Wählst du dort **Jetzt versuchen**, löscht Aperio das Original trotzdem.
Je nach Anbieter gehen die Unteraufgaben darunter mit.

**Wird aus einem Termin einer Serie ein eigener Termin**, weil du ihn in einen
anderen Kalender verschiebst oder sein Kalender eine einzelne Änderung an der
Serie nicht halten kann, gilt dasselbe für seinen Platz in der Serie. Der alte
Termin steht dann noch neben dem neuen, und in der Liste heißt es „Termin einer
Serie löschen, der jetzt ein eigener Termin ist“. Speichere oder verschiebe ihn
nicht noch einmal. Solange der neue Termin selbst noch nicht angekommen ist, ist
der alte ausgeblendet.

**Zieht eine Aufgabe mit ihren Unteraufgaben um**, legt Aperio erst alle am Ziel
an und löscht dann die Originale. Lässt sich eine der Unteraufgaben dort nicht
anlegen, hält das Verschieben an. Aperio sagt dann, welche Unteraufgaben nicht
mitkamen und warum, oder dass unklar ist, ob eine von ihnen angekommen ist. Das
Original der Aufgabe lässt es mit Absicht stehen, weil die fehlenden
Unteraufgaben noch darunter stehen.

Verschiebe die Aufgabe dann nicht noch einmal. Öffne die verschobene Aufgabe in
der Zielliste und lege unter **Unteraufgaben** neu an, was dort fehlt; was unter
einer anderen Unteraufgabe stand, legst du bei dieser an. Lösche erst danach das
Original mit allem, was darunter steht. Hast du die Aufgabe dabei auch erledigt
oder abgesagt und sollten ihre Unteraufgaben folgen, sagt Aperio, dass sie den
neuen Status nicht übernommen haben. Eine Unteraufgabe einzeln zu verschieben
bringt sie nicht unter die verschobene Aufgabe.

## Einen Fehler melden

1. Stelle in Einstellungen → Protokolle die Stufe auf **Debug**.
2. Stelle das Problem nach.
3. Wähle **Protokolle senden** und schreib dazu, was du getan und was du
   erwartet hast. Oder **exportiere** das Protokoll (oder kopiere es) und lege
   es einem Bericht auf GitHub bei.

## Feedback senden

Unter **Einstellungen → Feedback** schreibst du direkt aus Aperio an den
Entwickler: was dir auffällt, was fehlt oder was nicht funktioniert. Die
Nachricht geht über den Dienst Static Forms; Aperio verschickt keine E-Mails.

- **E-Mail-Adresse** ist freiwillig. Gibst du sie an, kann dir der Entwickler
  antworten.
- **Protokolle anhängen** legt die Protokolle als ZIP-Datei bei, geschwärzt wie
  beim Export: so viele der neuesten Zeilen, wie gepackt in die Nachricht
  passen (etwa 4 MB als ZIP, meist alle der letzten 14 Tage, höchstens 32 MB
  Text). Bevor du sendest, kannst du genau den Text lesen, der mitgeht: am
  Computer im Feld darunter, auf dem Telefon über **Protokolle lesen**.
- **Geht immer mit** nennt die Version von Aperio, das Betriebssystem und
  seine Version und die Prozessorarchitektur, auf dem Telefon auch die
  App-Version und die Build-Nummer und unter Android das Gerätemodell.

Gesendet wird erst, wenn du auf **Senden** drückst. Solange das läuft, steht
ein Fenster „Feedback wird gesendet, bitte warten …“ da und bekommt den Fokus;
mit Protokollen kann das bis zu einer Minute dauern. Es schließt sich von
selbst, danach steht das Ergebnis im Formular und wird angesagt. Das Formular ist ohne
sichtbares Rätsel gegen Spam geschützt: Aperio löst eine kleine Rechenaufgabe
selbst. Selbst gebaute Versionen von Aperio haben keinen Schlüssel für das
Formular und sagen das an seiner Stelle.
