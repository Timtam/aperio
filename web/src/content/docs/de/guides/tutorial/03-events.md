---
title: "03 – Termine"
---

In diesem Kapitel legst du Termine an, bearbeitest und verschiebst sie und
richtest Wiederholungen ein.

## Einen Termin anlegen

1. Wechsle in eine Kalenderansicht (z. B. **Woche**, siehe
   [Kapitel 06](/de/guides/tutorial/06-views/)).
2. Navigiere mit den Pfeiltasten zum gewünschten Tag bzw. zur Uhrzeit.
3. Lege ein Ereignis an: **Termin schnell anlegen** (`Strg+N`) öffnet den
   Schnell-Dialog, **Neuer Termin** (`Strg+Umschalt+N`) das vollständige
   Formular – oder über das Kontextmenü. Der gerade markierte Zeitpunkt
   wird als Startzeit vorgeschlagen.
4. Im Dialog gibst du mindestens einen **Titel** ein.

Im Termin-Dialog kannst du außerdem festlegen:

- **Beginn und Ende** (oder **Ganztägig**) mit ihren Zeitzonen (siehe
  [Die Zeitzone eines Termins](#die-zeitzone-eines-termins)),
- **Kalender**, in dem der Termin gespeichert wird,
- **Ort** und **Beschreibung**,
- **Farb-Label** (mit Farbpunkt in der Auswahl),
- **Erinnerung** (siehe [Kapitel 07](/de/guides/tutorial/07-notifications/)),
- **Teilnehmer** (eine E-Mail-Adresse, auch mit Namen davor, oder ein Kontakt,
  der eine hat),
- **Wiederholung** (siehe unten).

> **Beginn und Ende hängen zusammen:** Verschiebst du den **Beginn**, wandert
> das **Ende** um denselben Betrag mit – die Dauer bleibt erhalten, auch über
> Mitternacht und über mehrere Tage hinweg. Änderst du das **Ende**, ändert
> sich nur die Dauer; ein Ende vor dem Beginn wird auf den Beginn gesetzt. Neue
> Termine starten zur nächsten halben Stunde (an einem anderen Tag: 9:00 Uhr)
> und dauern eine Stunde. Das gilt auf dem Desktop und in der mobilen App
> gleichermaßen.

> **Schließen, ohne zu speichern:** Hast du etwas geändert, fragt Aperio beim
> Schließen „Änderungen verwerfen?“. **Weiter bearbeiten** führt zurück ins
> Formular, **Verwerfen** schließt es. Ohne Änderung schließt es sofort. Bei
> Aufgaben und Kontakten ist das genauso. Beim Speichern kommt auch mit, was
> du getippt, aber noch nicht hinzugefügt hast: ein Teilnehmer oder eine
> Unteraufgabe.

> **Eigene Farbe:** Neben dem Farb-Label-Auswahlfeld findest du die
> Schaltfläche **„Andere Farbe…"**. Damit komponierst du spontan eine
> beliebige Farbe (Hex-Wert oder Farbfeld) und wendest sie direkt an – ohne
> erst in die Einstellungen zu müssen. Optional übernimmst du sie dabei als
> benanntes Label in deine Palette. Dieselbe Möglichkeit bietet in der
> Seitenleiste das Kontextmenü **Farbe → Andere…** an Kalendern und Listen.

> **Einzelnen Termin umfärben:** Neben dem Dialog kannst du einen Termin
> direkt über sein **Rechtsklick-Menü** (Untermenü **Farbe**) umfärben, am
> Handy über **Farbe** unter seinen Aktionen – praktisch für eine schnelle
> Anpassung ohne das volle Formular. Bei einem
> Serientermin gilt die Farbe der ganzen Serie; ein einzeln geändertes
> Vorkommen bekommt sie zusätzlich selbst, damit auch der Termin, den du
> angeklickt hast, sie zeigt. Wo der
> Anbieter des Kalenders eine Pro-Termin-Farbe speichern kann (lokale
> Kalender und farbfähige CalDAV-Server), reist die Farbe mit dem Termin und
> erscheint auch in anderen Clients. Bei iCloud, Google, Exchange/Outlook und
> abonnierten Feeds wird die Farbe stattdessen lokal auf diesem Gerät behalten
> (damit sie nie einen Sync-Fehler auslöst) und bleibt genauso angewandt.

> **Abonnierte Kalender:** Wenn ein abonnierter Kalender (iCal-Feed) eigene
> Pro-Termin-Farben setzt, werden diese jetzt ebenfalls angezeigt – nur
> lesend, da ein abonnierter Feed nicht bearbeitet werden kann.

Mit **Speichern** wird der Termin angelegt; eine Live-Region bestätigt
„Termin gespeichert".

> **Teilnehmer benachrichtigen:** Organisierst du einen Termin, ist jemand
> anderes eingeladen und unterstützt der Kalender den serverseitigen Versand
> (iCloud, Google, Exchange/Outlook, Microsoft 365), kann der Anbieter die
> Teilnehmer benachrichtigen – Aperio selbst versendet keine E-Mails. Bei
> Google und Exchange/Outlook erscheint das Kontrollkästchen **Teilnehmer
> benachrichtigen** (standardmäßig aktiv); ist es gesetzt, verschickt der
> Anbieter beim Speichern Einladungen bzw. Aktualisierungen. iCloud und
> Microsoft 365 informieren die Teilnehmer von sich aus über jede Änderung und
> können nicht still speichern. Statt des Kontrollkästchens sagt der Dialog
> das, zum Beispiel „iCloud informiert die Teilnehmer über jede Änderung“.
> Diesen Satz erreichst du mit Tab, und er wird angesagt, wenn er beim
> Bearbeiten erscheint, etwa wenn du den ersten Teilnehmer hinzufügst.
>
> Der Organisator zählt nie als Teilnehmer: Ein Termin, den du in Outlook
> angelegt hast und bei dem Outlook dich als einzigen Teilnehmer führt, hat in
> Aperio keine Teilnehmer. Trägst du ihn selbst ein, sagt Aperio, dass er
> ohnehin zum Termin gehört. Bei einer Besprechung, die jemand anderes
> organisiert, kann nur diese Person Aktualisierungen verschicken; dort
> erscheinen weder das Kontrollkästchen noch der Satz. Entfernst du den
> letzten Teilnehmer, bleiben Kontrollkästchen oder Satz stehen, damit er
> eine Absage bekommen kann. Änderst du nur Titel oder Zeit, lässt Aperio die
> Teilnehmerliste beim Anbieter genau, wie sie ist, samt ihren Antworten.
>
> **Löschen fragt immer erst nach**, egal ob du es im Editor, im Kalender oder
> im Kontextmenü beginnst, und Abbrechen lässt alles, wie es ist. Bei einem
> Termin einer **Serie** ist die Frage, wie viel davon weg soll: **Nur diesen
> Termin**, **Diesen und alle folgenden** (die früheren bleiben) oder die
> **Ganze Serie**. Löschst du im Editor eines Vorkommens, gilt der Umfang, den
> der Editor schon nennt.
>
> Bei einer **Besprechung, die du organisierst** (mit Teilnehmern, auf einem
> Konto mit Server-Terminplanung) folgt eine zweite Frage: ob die Teilnehmer
> benachrichtigt werden oder ob sie ohne Benachrichtigung entfernt wird. So
> kannst du gezielt eine einzelne Wiederholung absagen (die Teilnehmer bekommen
> genau für dieses Datum eine Absage), die Serie ab einem Datum beenden oder
> alles absagen, und entscheidest jeweils, ob eine E-Mail rausgeht. Im
> Kontextmenü und am Handy unter den Aktionen stehen dafür zwei Einträge:
> **Absagen & Teilnehmer benachrichtigen** und **Ohne Benachrichtigung
> entfernen**. Wählst du dort, ist diese Frage schon beantwortet. Bei iCloud und Microsoft 365 verschickt das Löschen die
> Absage immer. Dort gibt es nichts zu wählen: Die Frage sagt, wer die
> Teilnehmer informiert. Hat der Termin ein Online-Meeting, das mit weg kann,
> fragt Aperio danach zuletzt.
>
> Verschickst du die Einladung selbst (siehe „Einladungen selbst
> verschicken“), benachrichtigt der Kalenderserver niemanden, auch iCloud
> nicht und auch nicht beim Löschen. Weder Kontrollkästchen noch Satz
> erscheinen; die Aktualisierung oder Absage bietet dann Aperio an.

> **Eine Einladung, die jemand anderes organisiert:** Bei iCloud – und auf
> jedem Kalenderserver, der die Terminplanung übernimmt – nimmt der Server bei
> einer Besprechung, zu der du eingeladen bist, nur deine eigene Antwort und
> deine eigenen Erinnerungen an. Alles andere lehnt er ab, deshalb zeigt
> Aperio so eine Besprechung schreibgeschützt: Titel, Kalender, Zeiten, Ort,
> Beschreibung und die Gästeliste stehen alle da, jedes als eigener Halt für
> den Screenreader, aber keines lässt sich ändern. Eine Zeile über den Feldern
> sagt, warum. Die Beschreibung ist ein schreibgeschütztes Textfeld: Am Desktop
> bleibt NVDA im Fokusmodus, die Pfeiltasten lesen sie Zeile für Zeile,
> `Strg+Pfeil` Wort für Wort, und `Tab` führt weiter zum nächsten Feld.
>
> Was du weiter tun kannst: antworten (Zusagen, Vorläufig, Absagen), eigene
> Erinnerungen setzen – angehängte, die der Kalender behält, oder eigene, die
> nur Aperio meldet –, einen Klang wählen, eine Farbe vergeben, einer
> Konferenz beitreten, die Verfügbarkeit der Teilnehmer prüfen und löschen.
> Das Antworten schließt den Editor nicht mehr, du kannst also antworten und
> danach eine Erinnerung setzen.
>
> Löschst du die Besprechung, erfährt es der Organisator: Der Dialog sagt
> vorher „Der Organisator bekommt eine Absage“, und die Schaltfläche heißt
> **Löschen und absagen**. Beim Überspringen eines einzelnen Termins steht
> derselbe Satz über den gewohnten Umfang-Schaltflächen. Die Serie eines
> anderen früher zu beenden, wird nicht angeboten – der Server würde es
> ablehnen. Auf einen anderen Tag oder eine andere Zeit ziehen geht ebenfalls
> nicht, und Aperio sagt das. In einen anderen Kalender verschieben geht
> weiter, im Dialog **Verschieben oder kopieren** wie durch Ziehen auf einen
> Kalender in der Seitenleiste; vorher fragt Aperio, denn deine Kopie wird
> dabei gelöscht, und die verschobene Kopie hat keine Teilnehmer. Der
> Organisator bekommt eine Absage – außer bei einer Einladung, von der dein
> Kalender ihm nichts sagt (etwa einer aus einer Datei importierten); dann
> erfährt er nichts, und die Frage sagt das.
>
> Die Wiederholung steht als Satz da – „jeden Montag, 5 Mal“ –, weil es keine
> Bedienelemente zu lesen gibt. Kann Aperio eine Regel nicht in Worte fassen,
> sagt es das offen.

> **Ein Kalender, den Aperio nicht beschreiben kann:** Ein abonnierter Feed
> (iCal) oder ein Kalender, den jemand nur zum Lesen mit dir teilt, öffnet
> seine Termine zum Ansehen, wie eine fremde Einladung: Alle Angaben stehen
> da, jede als eigener Halt, aber keine lässt sich ändern, und eine Zeile über
> den Feldern sagt, warum. Erinnerungen, die der Kalender selbst mitbringt,
> stehen als eigene Zeilen zum Lesen da, etwa „Erinnerung 1 vom Kalender:
> 15 Minuten vor Beginn“. Darunter kannst du eigene Erinnerungen setzen, die
> nur Aperio meldet, und eine Farbe vergeben; **Speichern** schreibt nur das,
> nie etwas in den Kalender, auch bei einem Termin ohne Titel. Ein Vorkommen
> einer Serie öffnet die Serie mit den Zeiten dieses Vorkommens, ohne nach
> dem Umfang zu fragen, auch aus einer Erinnerung. Löschen, Antworten und das
> Benachrichtigen von Teilnehmern gibt es hier nicht. In den Ansichten sagen
> die Entf-Taste, Strg+D und das Ziehen, dass sich der Kalender nicht
> bearbeiten lässt. **Kopieren nach …** im Kontextmenü legt eine Kopie in
> einem deiner Kalender an; **Verschieben oder kopieren** bietet hier nur das
> Kopieren an.
>
> Am Handy gilt dasselbe: Die Zeile bietet Ansehen, **Kopieren nach …**,
> Gruppieren und **Farbe** an, aber weder Löschen noch Verschieben. An Termine
> aus einem schreibgeschützten Kalender des Telefons selbst (Feiertage, Geburtstage, ein im System abonnierter
> Kalender) erinnert Aperio nicht, deshalb bietet es dort keine Erinnerungen
> an; die stellst du in der Kalender-App des Telefons ein. Die Farbe lässt
> sich ändern.

> **Verfügbarkeit prüfen:** Hat ein Termin Teilnehmer und unterstützt der
> Kalender die Server-Terminplanung, erscheint die Schaltfläche
> **Verfügbarkeit prüfen**, unter **Teilnehmer benachrichtigen**, wenn es da
> ist, und auch bei einer Besprechung, die jemand anderes organisiert. Sie
> fragt für das aktuell
> eingestellte Zeitfenster ab, welche Teilnehmer **frei** oder **belegt**
> sind, und zeigt das Ergebnis pro Teilnehmer mit einer Zusammenfassung an
> (die Live-Region kündigt es an). Antwortet ein Anbieter nicht (fehlende
> Berechtigung), gilt der Teilnehmer als „frei/unbekannt".

> **Einladungen beantworten (RSVP):** Öffnest du ein Meeting, zu dem du
> eingeladen wurdest (iCloud, Google, Exchange/Outlook), erscheint oben im
> Dialog **Deine Antwort** mit den Schaltflächen **Zusagen**, **Vorläufig**
> und **Absagen** – die aktuelle Antwort ist hervorgehoben. Deine Antwort
> geht automatisch an den Organisator. Bei einer Serie gilt sie für das, was
> du geöffnet hast: **Nur diesen Termin** antwortet nur diesem einen Termin,
> **Ganze Serie** der ganzen Serie. Bei **Diesen und alle folgenden** gibt es
> keine Antwort, denn Kalender nehmen eine Antwort nur für einen Termin oder
> die ganze Serie an. Kann ein Kalender einem einzelnen Termin nicht
> antworten, sagt Aperio das und antwortet nicht der Serie. Ist der Anbieter
> gerade nicht erreichbar, wartet deine Antwort (siehe „Änderungen, die noch
> nicht angekommen sind“ weiter unten). Bist du selbst der Organisator,
> siehst du stattdessen den Antwortstatus aller Teilnehmer; der Organisator
> ist nicht darunter.

## Termine bearbeiten, verschieben, löschen

- **Bearbeiten:** Termin markieren und mit `Eingabe` öffnen, ihn
  **doppelklicken** oder über das Kontextmenü **Bearbeiten** wählen.
- **Verschieben:** Im Dialog die Zeiten ändern – das funktioniert
  zuverlässig und screenreader-freundlich. Per Maus kannst du einen Termin
  auch auf einen **anderen Tag** in der Wochen- oder Monatsansicht ziehen,
  dann behält er seine Dauer und seine Uhrzeit in seiner Zeitzone. Liegt
  zwischen dem alten und dem neuen Tag eine Zeitumstellung, kann er auf
  deinem Gerät dabei eine Stunde früher oder später beginnen, und Aperio sagt
  die neue Uhrzeit an. Rückt er dadurch über Mitternacht, zählt Aperio die
  Tage so, dass er auf dem Tag landet, auf den du ihn ziehst; zeigt dein
  Gerät ihn an diesem Tag gar nicht, nennt die Ansage den Tag, an dem er
  steht. Ziehst du ihn in das Stundenraster der
  Tages- oder Wochenansicht, bekommt er die Uhrzeit, an der du ihn
  loslässt. Auf einen **Kalender in der Seitenleiste** gezogen, wandert er in
  diesen Kalender, bei einer Serie immer die ganze Serie; die Ansage sagt es
  dazu. Behält der Zielkalender einige seiner Erinnerungen nicht
  (etwa eine nach Beginn bei Google oder eine zweite bei Exchange), fragt
  Aperio vorher, beim Ziehen wie im Dialog **Verschieben oder kopieren**
  („Trotzdem verschieben?“ bzw. „Trotzdem kopieren?“). Bei Serienterminen fragt Aperio, ob nur dieser Termin oder
  die ganze Serie verschoben werden soll. Die ganze Serie verschiebt jeden
  Termin um so viele Tage, wie du ziehst: Aus „jeden Montag“ wird „jeden
  Dienstag“, und das Enddatum wandert mit. Liegt die Serie auf deinem Gerät
  nahe Mitternacht, kann der gezogene Termin in Wochen zwischen zwei
  Zeitumstellungen dabei einen Tag daneben stehen; die Ansage nennt dann Tag
  und Uhrzeit. Manche Regeln lassen sich so nicht
  verschieben, etwa „am zweiten Sonntag jedes Monats“ oder ein Tag nach dem
  28.; dann sagt Aperio, warum, und bietet an, nur diesen Termin zu
  verschieben. Siehe auch **Einzeln geänderte oder gelöschte Termine** unten.
- **Löschen:** Termin markieren und **Löschen** wählen (Standard: `Entf`).
  Vor dem Löschen wird nachgefragt. Hat der Termin ein
  [Webex-Meeting](/de/guides/webex/), fragt Aperio auch, ob es mitgehen soll.

Hat jemand anderes den Termin inzwischen geändert, oder du selbst auf einem
anderen Gerät, bleibt beides erhalten: dein neuer Titel und der neue Ort von
dort. Nur wo beide dasselbe geändert haben, speichert Aperio nichts und sagt es
dir. Zeit, Zeitzone und Wiederholung zählen dabei als eine Angabe. Und einen
Termin, der inzwischen ein anderer geworden ist, löscht Aperio nicht. Bei
Microsoft 365 gilt das noch nicht; dort bleibt, was zuletzt gespeichert wurde.
Verschiebst du den Termin in einen anderen Kalender, kommt er dort so an, wie du
ihn siehst.

## Wiederkehrende Termine

Im Termin-Dialog unter **Wiederholung** wählst du ein Muster:

- täglich, wöchentlich (mit Wochentagen), monatlich, jährlich,
- ein **Ende** (nie, nach X Malen, bis zu einem Datum).

Monatlich und jährlich geht auch an einem Wochentag, etwa jeden zweiten
Sonntag im Monat. Einen fünften Sonntag kennen Exchange und Microsoft 365
nicht; beginnt der Termin am 29. oder später, bietet Aperio dort nur den
letzten Sonntag an. Kommt eine Serie aus einem anderen Kalender oder einer
Datei und hat eine Wiederholung, die der Kalender nicht speichern kann, etwa
am 1. und am 15., sagt Aperio das beim Speichern und ändert nichts.

Die Kalender unter **Dieses Gerät** auf dem Handy bieten keine Wiederholung
an: Dort schreibt Aperio noch keine Wiederholungen. Lege eine Serie in einem
anderen Kalender an. Soll trotzdem eine Serie dorthin, weil du sie
verschiebst, kopierst oder importierst oder weil du die Wiederholung vor dem
Kalender gewählt hast, sagt Aperio, dass dieser Kalender keine Serientermine
speichern kann, und ändert nichts: Eine Serie, die du verschieben wolltest,
bleibt, wo sie ist.

Beim Bearbeiten oder Löschen eines wiederkehrenden Termins fragt Aperio vorab,
ob sich die Änderung auf **nur diesen Termin**, **diesen und alle folgenden**
oder die **ganze Serie** beziehen soll – dieselben drei Umfänge wie bei anderen
Kalendern (Google, Outlook). **Diesen und alle folgenden** teilt die Serie am
gewählten Termin: Die früheren Termine bleiben unangetastet, dieser und jeder
spätere werden geändert (beim Bearbeiten übernimmt ab hier eine neue Serie) oder
entfernt (beim Löschen). Die neue Serie wiederholt sich so, wie es das Feld für
die Wiederholung sagt: Änderst du dort die Regel, folgt die neue Serie ihr;
lässt du sie, läuft das Muster einfach weiter. Verschiebst du den Termin auf
einen anderen Tag, wandert das Feld sofort mit: Aus jeden Montag wird jeden
Dienstag, aus jeden 10. des Monats jeden 11., und ein Enddatum rückt so mit,
dass die neue Serie auf dem Termin am Platz des alten letzten endet. Änderst du
nur etwas anderes, bleibt die Wiederholung, wie sie ist. Manche Regeln lassen
sich nicht um Tage verschieben, ohne etwas anderes zu bedeuten, etwa der zweite
Dienstag im Monat oder jeder 30., oder eine Regel mit eigenen Uhrzeiten, wenn
sich die Uhrzeit ändert: Das Feld behält die Regel und sagt, warum, und das
Speichern sagt es auch. Wähle die Wiederholung dann selbst, oder bearbeite nur
diesen Termin. Liegt vor dem gewählten Termin
keiner mehr – du hast den ersten gewählt, oder alle früheren sind gelöscht –,
gibt es nichts zu behalten: Das Bearbeiten ändert die ganze Serie, die derselbe
Eintrag bleibt, und das Löschen entfernt die Serie. Aperio sagt es dir dann.
Beim Bearbeiten legt Aperio zuerst die neue Serie an und beendet dann die alte
davor. Scheitert das Beenden, löscht Aperio die neue wieder, und nichts hat sich
geändert. Ist unklar, ob die alte schon beendet wurde, etwa nach einer
abgerissenen Verbindung, bleiben beide stehen: Deine Änderung gilt als
gespeichert, und der Editor bleibt mit einem Hinweis offen, der den Tag nennt,
ab dem die Serie möglicherweise doppelt steht, bis du ihn schließt. Scheitert
auch das Löschen der neuen, sagt Aperio auch das; dieser Hinweis lässt sich nur
schließen, damit du den Kalender prüfst, statt noch einmal zu speichern.
Termine nach dem gewählten, die in einer anderen Kalender-App einzeln geändert
wurden, nimmt die neue Serie unverändert mit, wenn sie in iCloud, einem anderen
CalDAV-Kalender, Exchange oder Google steht (bei Exchange und Google die, die
nicht schon vor heute vorbei waren) und du weder Tag, Uhrzeit, Zeitzone noch
Wiederholung änderst. Sonst stehen sie wieder zur üblichen Uhrzeit mit den
Angaben der neuen Serie da, oder sie fallen weg, wo die neue Wiederholung keinen
Termin mehr hat. Auch der gewählte Termin selbst verliert, was dort an ihm allein
geändert wurde: Die neue Serie beginnt mit dem, was der Editor zeigt. Aperio
sagt, wie viele Termine es sind, und fragt, bevor es etwas schreibt.
Gelöschte Termine lässt Aperio in der neuen Serie weg. Sie gehen
mit deiner Änderung mit: Verschiebst du den Termin auf einen anderen Tag, wandert
jeder gelöschte nach seinem Platz in der Serie mit, aus einem gelöschten dritten
Montag wird ein gelöschter dritter Dienstag; wechselst du zwischen ganztägig und
mit Uhrzeit, bleibt er auf dem Tag, an dem du ihn gesehen hast. Bekommt die neue
Serie eine andere Wiederholung, bleibt ein gelöschter Termin nur an einem Tag
gelöscht, den die neue Regel noch trifft; ein neues Ende allein ist keine neue
Regel, und auch nicht die Regel, die das neue Datum ohnehin ergibt, von Hand
eingestellt. Überspringt eine monatliche oder
jährliche Serie durch das neue Datum andere Monate oder Jahre, etwa vom 31. auf
den 30. verschoben, wandern ihre Löschungen nur so weit nach ihrem Platz mit,
wie beide Fassungen noch übereinstimmen; liegt eine Löschung dahinter, bleiben
alle auf ihrem Tag, und ein gelöschter Termin kann wieder erscheinen.
CalDAV-Kalender behalten diese Löschungen, und Exchange, Google und Microsoft
365 behalten sie ab heute: Aperio legt die neue Serie dort ohne sie an und
entfernt sie danach einzeln (siehe den Kasten unten); die vor heute erscheinen
wieder, auch in einer Serie, die du an einem früheren Termin teilst. Die gelöschten Termine
eines Google-Kalenders kennt Aperio nur etwa ein Jahr voraus, ein weiter vorn
gelöschter kommt in der neuen Serie wieder. Und in einer ganztägigen Serie bei Google oder CalDAV bleibt ein in
einer anderen App geänderter Termin vorerst auch in der alten Serie, dieser Tag
steht dann doppelt.
**Die ganze Serie** öffnet die Serie selbst, mit ihrem eigenen Beginn und Ende,
auch wenn du sie von einem späteren Termin aus geöffnet hast. Eine neue Uhrzeit
gilt für jeden Termin. Ein neues Datum verschiebt die Serie so, wie es **diesen
und alle folgenden** ab ihrem ersten Termin täte: Aus jeden Montag wird jeden
Dienstag, gelöschte Termine wandern nach ihrem Platz mit, und ein Enddatum rückt
so, dass die Serie so lang bleibt, wie sie war. Das Feld für die Wiederholung
zeigt die verschobene Regel sofort, und eine Regel, die nicht wandern kann, sagt
es dort und beim Speichern. Wechselt die ganze Serie zwischen ganztägig und mit
Uhrzeit, bleibt ein gelöschter Termin auf dem Tag, an dem du ihn gesehen hast,
und eine ganztägige Serie, die eine Uhrzeit bekommt, bekommt die Zeitzone deines
Geräts dazu (oder UTC, wo der Kalender sie nicht speichert). Ziehst du eine solche Änderung bei den anderen Kopien des Termins
mit, wandert jede Kopie, die sich wiederholt, genauso. Eine Kopie, die auf
diese Weise eine Uhrzeit bekommt, bekommt auch die Zeitzonen der Serie; in einem
Kalender, der keine Zeitzonen speichert, bekommt sie die Uhrzeiten ohne
Zeitzone. Eine Kopie, die dort ein einzelner Termin ist, bekommt ihre Uhrzeiten
auf der Zeitzone, die ein neuer Termin in ihrem Kalender bekommt, und Aperio
nennt diese Zeitzone, wo sie nicht die der Serie ist. Eine Serie, deren Kalender
die Zeitzonen nicht speichern kann, bleibt ganztägig und bekommt nur Titel, Ort
und Beschreibung, und Aperio nennt den Grund; ebenso eine Kopie, deren Zeitzone
Aperio dort nur lesen kann.
**Nur diesen Termin** ändert einen einzelnen Termin, und der hat keine eigene
Wiederholung. Statt des Felds steht dort eine Zeile zum Lesen, etwa
„Wiederholung: jeden Mittwoch. Ändern lässt sie sich unter „Ganze Serie“ oder
„Diesen und alle folgenden“.“ Sie nennt die gespeicherte Regel der Serie mit
ihrem letzten Termin, auf der Uhr der Serie. Für einen Termin, den eine andere
Kalender-App einzeln geändert hat, steht keine Zeile da. Der Titel des Editors nennt deine Wahl, etwa **Nur diesen
Termin bearbeiten**, und wird beim Öffnen vorgelesen. Am Desktop wiederholt das
Formular sie im schreibgeschützten Feld **Anwenden auf**, das du wie jedes andere
Feld mit `Tab` erreichst.

> **Einzeln geänderte oder gelöschte Termine:** Verschiebst du eine ganze Serie
> auf einen anderen Tag oder eine andere Uhrzeit, per Ziehen oder im Dialog,
> bleiben manche Einzeltermine an ihrem alten Datum hängen: Termine, die in
> einem externen Kalender (iCloud, Google) für sich geändert wurden, und
> Termine, die in einem Google-Kalender gelöscht wurden, auch wenn du sie in
> Aperio gelöscht hast. Nach dem Verschieben kann ein gelöschter Termin wieder
> auftauchen, ein geänderter doppelt erscheinen, und an der alten Stelle kann
> ein anderer Termin fehlen. Aperio kann das nicht reparieren. Sieh dir die
> Serie danach in der App des Kalenders an; dort lassen sich solche
> Einzeländerungen rückgängig machen. Bei Exchange fragt Aperio vorher, im
> Editor und wenn du die Serie mit der Maus ziehst: Exchange verwirft beim
> Verschieben jeden einzeln geänderten Termin, er nimmt wieder die Angaben der
> Serie an, und gelöschte Termine löscht Aperio danach selbst wieder.

> **Eine Serie in einem anderen Kalender, kopiert oder dupliziert:**
> Verschiebst du eine ganze Serie in einen anderen Kalender, kopierst du sie,
> duplizierst du sie (`Strg+D`, am Handy **Duplizieren** unter den Aktionen des
> Termins) oder gibst ihr im Editor einen anderen Kalender, schreibt Aperio sie
> dort als neue Serie. Sie nimmt die gelöschten Termine der alten mit. Einzeln geänderte Termine, etwa in Outlook, kommen
> unverändert mit, wenn die neue Serie in iCloud, einem anderen
> CalDAV-Kalender, Exchange oder Google steht; bei Exchange und Google die,
> die nicht schon vor heute vorbei waren. In jedem anderen Kalender ist ein
> solcher Termin zu seiner üblichen Zeit mit den Angaben der Serie wieder da,
> und überall, wenn du im selben Schritt im Editor die Zeiten oder die
> Zeitzone der Serie änderst. Hat die Serie zu dieser Zeit keinen Termin mehr,
> weil sie inzwischen früher endet, fehlt er in der neuen. Aperio sagt, wie
> viele nicht mitkommen, und fragt, bevor es etwas schreibt. Exchange lässt
> keinen Termin auf oder über einem anderen seiner Serie stehen und keinen in
> den nächsten hineinragen; einer, der im alten Kalender so lag, wird zu einem
> eigenen Termin. Ein Termin, der beim Ändern in Aperio zu einem eigenen
> Termin wurde, gehört nicht mehr zur Serie: Er bleibt im alten Kalender, und
> du verschiebst ihn einzeln. Duplizierst du irgendeinen Termin einer Serie,
> dupliziert Aperio die ganze Serie ab ihrem ersten Termin, im selben Kalender. Eine Kopie oder
> ein Duplikat behält die Zeitzone der Serie. Kann der andere Kalender sie
> nicht speichern, sagt Aperio das und schreibt nichts: Wähle einen anderen
> Kalender oder ändere die Zeitzone in der Serie; ein Duplikat bleibt in
> seinem Kalender, dort hilft nur die Zeitzone. Ein Kalender, der keine
> Zeitzonen speichert, nimmt die Serie ohne. Nach Exchange, Google oder
> Microsoft 365 verschoben oder kopiert, oder in Exchange oder Google
> dupliziert, behält die neue Serie die Löschungen ab heute (siehe den
> nächsten Kasten und [Fehlersuche &
> Protokolle](/de/guides/troubleshooting/#nach-dem-verschieben-kopieren-oder-duplizieren-einer-serie-ist-ein-termin-wieder-da)).

> **Was Aperio vor dem Verschieben, Kopieren und Duplizieren fragt:** Ein
> neuer Termin hat nicht alles, was der alte hatte. Aperio fragt vorher, wenn
> Termine der Serie einzeln geändert wurden und der andere Kalender sie nicht
> mitnehmen kann (siehe den Kasten darüber), wenn der Termin oder die Serie
> abgesagt ist (der neue steht dort, als fände er statt) und wenn du deine
> eigene Besprechung aus einem Kalender verschiebst, der sie dann den Gästen
> absagt, wie iCloud: Im anderen Kalender wird niemand neu eingeladen. Im
> Editor kommt die Frage beim Speichern. Vor dem Verschieben liest Aperio
> eine Serie aus ihrem Kalender. Ist der nicht erreichbar, wartet das
> Verschieben in den Kalender eines Anbieters; in einen auf diesem Gerät
> verschiebt Aperio sie dann nicht und sagt, dass die Serie nicht geladen
> werden konnte. In einen Kalender auf diesem Gerät kopierst du auch ohne Verbindung, wo Aperio die ganze Serie
> kennt, etwa aus iCloud oder Exchange, nicht aber aus Google oder einem
> abonnierten Kalender.

> **Eine neue Serie bei Exchange, Google oder Microsoft 365, und das Warten:**
> Exchange und Microsoft 365 nehmen eine neue Serie ohne ihre gelöschten
> Termine an, und Google löscht einen Termin, indem es ihn absagt. Deshalb
> legt Aperio die Serie zuerst an, entfernt die gelöschten Termine dort danach
> einzeln, ab heute, und prüft das Ergebnis. Verschiebst, kopierst oder
> duplizierst du eine Serie, schreibt es bei Exchange und Google auch die
> einzeln geänderten Termine dort einzeln. Bei Exchange und Microsoft 365 lädt
> es erst nach dieser Prüfung ein; bei Google bekommen die Eingeladenen ihre
> Einladung mit der Serie und, wenn du sie benachrichtigst, für jeden
> gelöschten Termin ab heute eine Absage. Das kann bis zu einer halben Minute
> dauern, mit vielen geänderten Terminen bis zu einer Minute. Solange zeigt
> Aperio den Dialog **Vorgang läuft, bitte warten …**, am Desktop wie in der
> Handy-App, ohne Knopf; `Escape` und die Zurück-Taste schließen ihn nicht, er
> schließt sich selbst, wenn die Arbeit getan ist. Lässt sich einer dieser
> Termine nicht schreiben, entfernt Aperio die neue Serie wieder und sagt,
> dass nichts geändert wurde. Gelingt auch das nicht, sagt es, dass die neue
> Serie jetzt möglicherweise zusätzlich im Kalender steht; diese Meldung lässt
> sich nur schließen, damit du den Kalender prüfst, statt noch einmal zu
> speichern (siehe [Fehlersuche &
> Protokolle](/de/guides/troubleshooting/#eine-neue-serie-steht-möglicherweise-zusätzlich-im-kalender)).

> **Einen schon geänderten Termin wieder ändern:** Ein Termin einer Serie, der
> in der App des Kalenders (iCloud, Google, Exchange) für sich geändert wurde,
> bleibt Teil seiner Serie, wenn du wieder nur diesen Termin änderst oder
> verschiebst: im Termin-Dialog am Desktop wie in der Handy-App und per Ziehen am
> Desktop. Einen Termin, den du in Aperio für sich geändert hast, hat Aperio
> schon zu einem eigenen Termin gemacht. Eine Ausnahme macht Exchange: Dort darf
> so ein Termin nicht auf oder über einen anderen Termin derselben Serie rücken
> und nicht in den nächsten hineinragen. Aperio macht ihn dann zu einem eigenen
> Termin zur neuen Zeit, so wie jeden anderen Termin, den du einzeln
> verschiebst.

> **Tipp:** Wiederkehrende Termine aus externen Kalendern (z. B. iCloud)
> werden in allen Ansichten korrekt aufgeklappt – auch dann, wenn die erste
> Wiederholung in der Vergangenheit liegt.

> **Screenreader-Hinweis:** Beim Anlegen springt der Fokus in das
> Titelfeld des Dialogs. Mit `Tab`/`Umschalt+Tab` gehst du die Felder
> durch; `Esc` bricht ab, ohne zu speichern. In der Ansicht werden Termine
> beim Markieren mit Titel, Uhrzeit und Kalender angesagt.

## Die Zeitzone eines Termins

Jeder Termin mit Uhrzeit hat eine Zeitzone am Beginn und eine am Ende.
Ganztägige Termine haben keine. Bei einer Serie entscheidet die Zeitzone am
Beginn, wann die Termine stattfinden: Eine Serie um 9 Uhr in New York bleibt um
9 Uhr New Yorker Zeit, auch wenn dort die Uhren umgestellt werden. Bei einem
einzelnen Termin ändert sie nicht, wann er stattfindet. Sie ist die Uhr, auf der
du ihn eingibst, die der Kalender speichert und die Eingeladene sehen, und sie
geht mit, wenn er zur Serie wird. Deshalb stehen Datum und Uhrzeit im Editor in
der Zeitzone ihres Randes:

- Hinter der Startzeit steht der Knopf **Zeitzone Beginn** mit der Zeitzone, die
  gerade gilt, etwa „Zeitzone Beginn: Berlin, Europa, UTC+01:00“, hinter der
  Endzeit der Knopf **Zeitzone Ende**.
- Weicht eine Zeitzone von der deines Geräts ab, nennen die Felder sie, etwa
  **Startzeit (New York)** oder **Endzeit (London)**. Nach der Endzeit steht
  dann das Lesefeld **Auf diesem Gerät (Berlin)** mit denselben Zeiten auf
  deiner Uhr.
- Ein neuer Termin bekommt die Zeitzone deines Geräts, am Beginn und am Ende.
  Kann der Kalender sie nicht speichern, bekommt ein einzelner Termin keine
  Zeitzone, und eine Serie steht auf UTC. Bei der Serie fragt Aperio beim Speichern, ob sie so
  gespeichert werden soll („Trotzdem speichern?“); **Abbrechen** führt zu
  **Zeitzone Beginn**, um eine Zeitzone zu wählen, die der Kalender speichert.
  Bekommt eine gespeicherte ganztägige Serie Uhrzeiten, lässt sich ihre
  Zeitzone erst nach dem Speichern wählen. Die Frage sagt das und nennt den
  Weg zu einem anderen Kalender: **Ganztägig** wieder einschalten, den
  Kalender wählen und **Ganztägig** wieder ausschalten. Ein anderer Kalender
  allein lässt die Serie auf UTC. **Abbrechen** lässt den Fokus, wo er beim
  Speichern war.
- Ein einzelner Termin ohne Zeitzone steht auf der Uhr deines Geräts. Eine
  Serie ohne Zeitzone wiederholt sich nach UTC; ihre Felder heißen dann etwa
  **Startzeit (UTC)**.
- Der Knopf öffnet eine Liste mit dem Suchfeld **Zeitzone suchen**. Ohne Suche
  zeigt sie oben die aktuelle Zeitzone, die deines Geräts und UTC, danach
  Gruppen von Zeitzonen mit denselben Regeln, etwa „UTC+01:00, Sommerzeit
  UTC+02:00: Berlin, Paris, Rome und 13 weitere“. Ein Stadtname findet die
  Stadt, ein Versatz wie „+2“ die Gruppen. Bei einem einzelnen Termin heißt die
  Zeile für UTC **Keine eigene Zeitzone (Uhr dieses Geräts)**: So einen Termin
  zeigt jedes Gerät auf seiner eigenen Uhr. Was ein Kalender nicht speichern
  kann, sagt die Liste dazu. Die Kalender deines iPhones oder Android-Geräts
  können einem gespeicherten Termin seine Zeitzone nicht nehmen: Hat er am
  Beginn oder am Ende eine, lässt sich dort **Keine eigene Zeitzone** nicht
  wählen.
- Beginn und Ende ziehen miteinander mit: Wählst du eine Zeitzone am Beginn,
  bekommt das Ende sie auch, und umgekehrt, bis du die andere selbst wählst.
  Von da an gilt jede für sich. Ein gespeicherter Termin mit derselben
  Zeitzone an Beginn und Ende öffnet so verbunden; einer mit zwei Zeitzonen,
  etwa ein Flug, öffnet getrennt.
- Bei einem neuen Termin bleiben die getippten Uhrzeiten stehen und gelten
  danach auf der neuen Uhr. Bei einem gespeicherten bleibt der Zeitpunkt, und
  die Felder zeigen ihn auf der neuen Uhr. Aperio sagt danach einmal, was gilt,
  auch für den Rand, der mitgezogen ist.
- Fällt bei einer Serie der Beginn auf der neuen Uhr auf einen anderen Tag, und
  nennt die Regel andere Tage als den des Beginns oder kann die Serie ihre Tage
  auf der neuen Uhr nicht halten (etwa monatlich am 31.), fragt Aperio
  **Welcher Wochentag soll gelten?**. Die Knöpfe: **Zeitzone nicht ändern**, die
  Tage, wie die Regel sagt (rücken die Termine dabei auf einen anderen Tag,
  steht dahinter „Termine liegen danach einen Tag früher“ oder „später“), und
  die Tage,
  wo die Termine jetzt liegen. Am Desktop hat **Zeitzone nicht ändern** den
  Fokus, und Escape tut dasselbe; am Handy liest der Bildschirmleser zuerst den
  Titel, und Zurück, Tippen daneben und die Wischgeste von VoiceOver ändern
  nichts. Lässt sich eine Antwort nicht umsetzen, fehlt ihr Knopf, und die
  Frage sagt, warum.
- Hast du den Beginn einer gespeicherten Serie geändert, oder hat eine
  gespeicherte ganztägige Serie hier Uhrzeiten bekommen, speichere zuerst;
  danach lässt sich die Zeitzone wählen. Andersherum geht es in einem Schritt:
  erst die Zeitzone, dann das Datum. Kann dein Gerät die Zeitzone der Serie
  nicht verwenden, lässt sich der geänderte Beginn nicht speichern; der Knopf
  sagt dann, dass du ihn zuerst zurücksetzt, wie der letzte Punkt dieses
  Abschnitts beschreibt. Haben Beginn oder Ende keine gültige
  Uhrzeit, sagt der Knopf das, statt die Liste zu öffnen.
- **Wiederholung**, **Kalender** und **Ganztägig** schalten immer sofort um,
  auch wenn das den Beginn einer gespeicherten Serie auf eine andere Uhr setzt
  als die, auf der ihre Regel steht: etwa wenn du die Wiederholung
  ausschaltest, eine andere Zeitzone am Beginn wählst und die Wiederholung
  wieder einschaltest. Das klärt Aperio beim Speichern. Rücken die Termine dabei auf andere Tage, wie
  oben beschrieben, fragt es **Welcher Wochentag soll gelten?**, mit dem Knopf
  **Abbrechen** dazu: **Zeitzone nicht ändern** setzt den Beginn zurück auf die
  Zeitzone der Serie und speichert, **Abbrechen** speichert nichts. Am Desktop
  hat **Abbrechen** den Fokus, und Escape tut dasselbe. Auf Android fragt
  Aperio das in einem eigenen Dialog, denn das Pop-up von Android zeigt nur
  drei Knöpfe. Gilt dagegen, was der vorige Punkt sagt (der Beginn ist
  geändert, oder die ganztägige Serie hat hier Uhrzeiten bekommen), kann die
  neue Zeitzone erst gelten, wenn der Beginn gespeichert ist; Aperio fragt dann
  **Ohne neue Zeitzone speichern?** und nennt die Zeitzone, auf der die Serie
  bleibt. Ja speichert so, Nein führt zurück zu **Zeitzone Beginn**. Lässt
  sich die Serie auch auf ihrer alten Zeitzone nicht speichern, etwa weil ein
  anderer Kalender sie nicht speichert, fragt Aperio nicht, sondern sagt,
  warum, und was hilft: den Beginn zurücksetzen, oder bei einer Serie, die
  ganztägig war, **Ganztägig** wieder einschalten oder einen anderen Kalender
  wählen.
- Das Ende einer Wiederholung ist immer ein Tag in der Zeitzone der Serie,
  und sein Feld nennt sie, etwa **Ende-Datum (New York)**. Das gilt auch, wenn
  die anderen Felder auf der Uhr deines Geräts oder in UTC stehen. Eine Serie
  bis zum 10. November hat ihren letzten Termin am 10. November in New York,
  auch wenn das auf deinem Gerät schon der 11. ist. Exchange und Microsoft 365
  speichern genau dieses Datum als Ende der Serie.
- Schaltest du die Wiederholung an oder aus, bleiben die Felder auf ihrer Uhr,
  und die Zeitzonen bleiben. Ein Termin ohne Zeitzone, der zur Serie wird,
  bekommt die Zeitzone deines Geräts, oder UTC, wo der Kalender sie nicht
  speichert; hast du hier selbst **Keine eigene Zeitzone** gewählt, steht die
  Serie auf UTC. Eine Serie auf UTC, die zum einzelnen Termin wird, steht
  danach auf der Uhr deines Geräts, zum selben Zeitpunkt. Wechseln die Felder dabei
  die Uhr, sagt Aperio das einmal, am Desktop, wenn du das Feld für die
  Wiederholung verlässt, am Handy, wenn sich die Auswahl schließt.
- In iCloud und anderen CalDAV-Kalendern ziehen einzeln geänderte Termine mit,
  wenn du die Zeitzone einer Serie wechselst: Jeder bleibt zu seiner Zeit und
  ersetzt weiter den Termin der Serie, für den er geändert wurde. Verschiebst
  du die Serie danach auch auf ein anderes Datum, gilt der Kasten
  „Einzeln geänderte oder gelöschte Termine“ oben.
- Liegt die Serie in einer Termingruppe, fragt Aperio nach dem Speichern wie
  bei jeder Änderung, ob die anderen Kopien sie mitnehmen; die Zeitzone steht
  dann zuerst in der Liste der Änderungen. Jede Kopie, die eine Serie ist,
  kommt auf die neue Zeitzone und liegt danach wie die Serie: zur selben
  Uhrzeit und um dieselben Tage gerückt, auch wenn sie im anderen Halbjahr
  beginnt. Lag sie vorher zu einer anderen Uhrzeit, behält sie diesen Abstand.
  Eine Kopie, die schon so liegt, behält ihre Zeiten und bekommt nur die
  übrigen Änderungen. Kann eine Kopie die Zeitzone nicht bekommen, bleiben
  ihre Zeiten; Titel, Ort und Beschreibung gehen trotzdem mit, und Aperio
  nennt den Grund. Eine Kopie, die dort keine Serie ist, bekommt Titel, Ort
  und Beschreibung; Zeitzone, Beginn und Ende der Serie gelten für sie
  nicht.
- Wechselst du so die Zeitzone einer Serie in einer Termingruppe, gilt für
  das Ende jeder Kopie, die die Zeitzone bekommt: Geht auch das Ende der
  Serie auf eine neue Zeitzone, bekommt das Ende der Kopie diese. Ist sie
  eine andere als die des Beginns, nennt die Liste „Zeitzone Beginn“ und
  „Zeitzone Ende“ einzeln. Behält das Ende der Serie seine Zeitzone, behält
  auch das Ende der Kopie seine eigene. Nur ein Ende, das auf der Zeitzone
  des Beginns der Kopie stand, wechselt mit diesem Beginn. In einem
  Kalender, der keine Zeitzonen speichert, bekommt ein Ende, das wechseln
  würde, keine, und Aperio sagt dazu nichts.
- Bekommt ein einzelner Termin in einer Termingruppe eine andere Zeitzone,
  oder eine Serie, mit **Ganze Serie** gespeichert, nur am Ende eine andere,
  bekommen die anderen Kopien sie, wenn du die Änderung mitziehst, so wie
  ihr eigener Editor diese Wahl übernähme; eine Kopie, die schon darauf
  steht, behält ihre. Bekommt der
  einzelne Termin **Keine eigene Zeitzone**, steht in der Liste der
  Änderungen „Zeitzone: keine eigene“. Eine Kopie, die dort eine Serie ist,
  wo dieser Termin ein einzelner ist, oder umgekehrt, bekommt die übrigen
  Änderungen, aber nicht die Zeitzone, und Aperio sagt das einmal. Kann der
  Kalender einer Kopie die Zeitzone nicht speichern, bekommt die Kopie
  trotzdem die übrigen Änderungen, und Aperio nennt den Grund. Eine Kopie
  in einem Kalender, der keine Zeitzonen speichert, bekommt die übrigen
  Änderungen ohne Zeitzone; Aperio nennt sie nur aus einem anderen Grund,
  etwa weil sie von der anderen Art oder dort ganztägig ist. Bekommt ein
  ganztägiger einzelner Termin eine Uhrzeit, bekommen die Kopien seine
  Zeitzonen mit. Eine einzelne Kopie, die sie nicht bekommen kann, bekommt
  ihre Uhrzeiten auf der Zeitzone, die ein neuer Termin in ihrem Kalender
  bekommt, und Aperio nennt diese Zeitzone; eine Kopie, die eine Serie ist
  oder deren Zeitzone Aperio dort nur lesen kann, bleibt ganztägig, bekommt
  nur Titel, Ort und Beschreibung, und Aperio nennt den Grund.
- Gibt es eine getippte Uhrzeit an diesem Tag in ihrer Zeitzone nicht, weil
  die Uhren vorgestellt werden, sagt Aperio es am Feld. Gespeichert wird erst
  mit einer anderen Uhrzeit. Der Schnell-Dialog legt so einen Termin auf
  beiden Geräten ebenfalls nicht an und sagt dasselbe.
- **Nur diesen Termin** steht auf den Uhren dieses Termins. Kann
  der Kalender für einen einzelnen Termin eine eigene Zeitzone speichern
  (CalDAV, iCloud, Google), hat der Editor beide Knöpfe für die Zeitzonen.
  Sonst (Exchange, lokale Kalender) nennen die Lesefelder **Zeitzone Beginn**
  und **Zeitzone Ende** die Zeitzone der Serie und sagen, dass sie sich unter
  **Ganze Serie** oder **Diesen und alle folgenden** ändern lässt.
  In einer Termingruppe bekommen die Kopien eine hier gewählte Zeitzone, wenn
  du die Änderung mitziehst, jede an ihrem Termin, der diesem entspricht (siehe
  [Derselbe Termin in mehreren
  Kalendern](#derselbe-termin-in-mehreren-kalendern)).
  Verschickst du die Einladungen einer
  Besprechung selbst, bietet Aperio die Aktualisierung auch an, wenn sich nur
  die Zeitzone geändert hat.
- **Diesen und alle folgenden** steht zuerst in den Zeitzonen der Serie. Mit
  **Zeitzone Beginn** und **Zeitzone Ende** wählst du andere, wie bei der
  ganzen Serie; die Frage **Welcher Wochentag soll gelten?** nennt dabei den
  ersten Termin ab hier. Gespeichert beginnen diese Termine als eigene Serie
  auf der gewählten Zeitzone, und die früheren behalten ihre Zeitzone und ihre
  Tage. Ist es der erste Termin der Serie, ändert sich die ganze Serie. Liegt
  die Serie in einer Termingruppe, fragt Aperio, ob die anderen Kopien die
  Änderungen samt Zeitzone mitnehmen: Jede Kopie, die sich wiederholt,
  wechselt ab derselben Stelle auf sie, wie bei der ganzen Serie, und eine
  Kopie, die ein einzelner Termin ist, bekommt die Verschiebung, die du
  selbst gemacht hast, und deine übrigen Änderungen, aber nicht die
  Zeitzone.
  Bekommen die Termine
  Uhrzeiten, wo die Serie ganztägig war, nehmen sie die Zeitzone deines
  Geräts, auch wenn du dabei die Wiederholung ausschaltest.
  Speichert der Kalender diese Zeitzone nicht, stehen die Termine auf UTC,
  ein einzelner Termin ohne eigene Zeitzone. Kann
  Aperio die Serie dafür nicht laden, sagt der Editor es an der Stelle von
  **Zeitzone Beginn** und speichert nicht. Versuche es dann noch einmal, oder
  bearbeite nur diesen Termin. Wiederholt sich die Serie nicht mehr, weil sie
  anderswo geändert wurde, sagt Aperio es beim Speichern, am Handy auch bei
  **Zeitzone Beginn** und **Zeitzone Ende**, und speichert nichts; öffne den
  Termin dann neu.
- Ein Termin, den du nur lesen kannst (eine Einladung, die jemand anderes
  organisiert, oder ein Termin in einem Kalender, in den Aperio nicht
  schreiben kann), steht auf den Uhren des Termins, auch ein einzelner Termin
  einer Serie. Die Lesefelder **Zeitzone Beginn** und
  **Zeitzone Ende** nennen die Zeitzonen. Weicht eine Uhr von der deines
  Geräts ab, nennt der Feldname sie, etwa **Startzeit (New York)**, und nach
  der Endzeit steht, wann der Termin auf deinem Gerät liegt. Eine Serie ohne
  Zeitzone steht in UTC. Eine Einladung aus einer Datei, die der Kalender so
  behält, wie sie kam, steht ebenso auf ihren Uhren; kann der Kalender ihre
  Zeitzone nicht speichern, sagt Aperio es beim Anlegen, und du legst sie in
  einem anderen Kalender an.
- Wählst du den Umfang erst im Editor selbst, im Feld **Anwenden auf** (etwa
  nach einer Erinnerung), steht jeder Umfang so, wie oben beschrieben; bei
  **Ganze Serie** zeigen die Felder dabei diesen Termin auf den Uhren der
  Serie. Wechselst du den Umfang, ziehen die Felder auf seine
  Uhren um, zum selben Zeitpunkt. Hat eine Zeitzone, die du für die ganze
  Serie oder für diesen und alle folgenden Termine gewählt hast, die Termine
  verschoben, mit oder ohne Frage, nimmt ein Wechsel zu einem anderen Umfang
  das zurück: Zeiten und Wiederholung stehen wieder wie vorher; **Ganztägig**
  bleibt, wie es ist. Die gewählte Zeitzone merkt sich der Editor; bei
  **Ganze Serie** und bei **Diesen und alle folgenden** gilt sie, und beim
  Speichern wendet Aperio sie erneut an und fragt, wo es nötig ist. Wo
  sich dabei eine Uhr ändert, eine gewählte Zeitzone nicht gilt oder Antworten
  zurückgenommen werden, sagt Aperio es einmal. Hast du die Wiederholung
  geändert und wechselst zu **Nur diesen Termin**, bleibt die Änderung für
  den Weg zurück im Formular, und Aperio sagt im selben Satz: „Die geänderte
  Wiederholung gilt hier nicht.“ Am Desktop lädt Aperio dabei
  die Serie: Kann es sie nicht laden, sagt es das bei jedem Wechsel zu
  **Diesen und alle folgenden** oder **Ganze Serie**; ein neuer Wechsel
  versucht es noch einmal. Wartet das Speichern noch auf die Serie, bricht
  ein Wechsel es ab; speichere dann noch einmal.
- Die einzelnen Termine einer Serie bei Microsoft 365 liest Aperio vorerst ohne
  Zeitzone. Ihre Zeitzonen stehen in Lesefeldern als **Keine eigene Zeitzone
  (Uhr dieses Geräts)**, und ein Speichern lässt sie so.
- Gibst du einem Termin einen Kalender, der eine seiner Zeitzonen nicht
  speichern kann, sagt ein Lesefeld nach der Endzeit es, und gespeichert wird
  erst mit einer anderen Zeitzone oder einem anderen Kalender. Die Kalender
  deines iPhones behalten für das Ende keine eigene Zeitzone; dort wird ein
  Termin erst gespeichert, wenn Beginn und Ende dieselbe Zeitzone haben.
- Kann dein Gerät die Zeitzone einer Serie nicht verwenden (ältere
  Android-Versionen kennen manche Namen nicht), stehen ihre Zeiten in UTC, und
  geänderte Zeiten oder eine geänderte Wiederholung lassen sich erst nach der
  Wahl einer anderen Zeitzone speichern. Hast du den Beginn schon geändert,
  setze ihn zuerst zurück, wähle die Zeitzone und ändere den Beginn danach.
  Ein einzelner Termin bleibt auf seiner Zeitzone; Aperio rechnet sie selbst
  um.

## Derselbe Termin in mehreren Kalendern

Ein und dieselbe Verabredung liegt oft mehrfach vor: im Arbeitskalender, damit
die Kollegen sie sehen, noch einmal im Privatkalender, weil dieser an einen
Sprachassistenten hängt, und drittens im Kalender einer Kollegin, den Aperio
ebenfalls liest. Für jeden Anbieter sind das unabhängige Termine — Aperio kann
man es sagen.

Öffnen Sie das Kontextmenü eines Termins (Rechtsklick, `Umschalt+F10`, am
Telefon langer Druck) und wählen Sie **Gehört zusammen mit…**. Ist der Termin
bereits gruppiert, heißt der Eintrag **Gruppierung verwalten…** — dasselbe
Fenster, aber der Name sagt jetzt, dass es dort auch etwas zu verwalten gibt.
Der Dialog
listet die übrigen Termine dieses Tages; wählen Sie den Zwilling und bestätigen
Sie mit **Gruppieren**. Die Liste reicht dabei auch in **ausgeblendete
Kalender** — der Kollegenkalender ist oft genau deshalb aus, weil er laut ist,
und liegt dort doch die dritte Kopie. Solche Vorschläge tragen den Zusatz
„(Kalender ausgeblendet)", damit kein Termin aus dem Nichts auftaucht. Derselbe Dialog löst einen Termin wieder heraus
(**Diesen Termin herauslösen**) oder hebt die Gruppe ganz auf (**Gruppe
auflösen**). Die Mitglieder stehen dort als **Liste**, und jedes lässt sich
öffnen: So kommen Sie von der Gruppe direkt in den Editor der Kopie, die Sie
gerade meinen, und danach wieder zurück.

Nichts davon erreicht den Anbieter. Das Gruppieren ändert keinen der beiden
Termine, das Auflösen lässt beide genau so zurück, wie sie waren — die Kalender
behalten ihre Kopien, Aperio weiß nur, dass es eine Verabredung ist. Die
Gruppierung reist wie alles andere zwischen Ihren Geräten.

Ist die zweite Kopie die offensichtliche — gleicher Name, gleiche Zeit, anderer
Kalender —, ist sie beim Öffnen des Dialogs bereits ausgewählt, mit einer Zeile,
die sagt warum. Bestätigen ist ein Tastendruck, Widersprechen heißt, etwas
anderes zu wählen. Von sich aus gruppiert Aperio nie: In einem Büro voller
„Team-Meeting" um 10:00 würde das zwei verschiedene Besprechungen zu einer
Verabredung erklären, und eine falsche Gruppe versteckt eine echte Verpflichtung
hinter der Kopie von etwas anderem.

Gehören beide Termine bereits zu *verschiedenen* Gruppen, verweigert Aperio die
Zusammenführung, statt zu raten: Zwei Aussagen darüber, was ein Termin ist,
zusammenzulegen wäre eine Entscheidung, um die Sie nie gebeten haben. Lösen Sie
zuerst einen davon heraus.

### Was sich mit einer Gruppe ändert

**Eine Zeile statt vier.** Jede Ansicht zeigt die Verabredung einmal, und die
Zeile sagt, wofür sie steht: „ein Termin mit 2 weiteren, in Arbeit, Privat". Die
Zahl gehört der Gruppe — eine Kopie in einem abgeschalteten Kalender zählt mit
und passt so zu dem, was Sie zu haben wissen.

Sichtbar ist es auch: Eine gefaltete Zeile trägt eine kleine Marke — „3×" für
die Verabredung und ihre zwei weiteren Kopien.

Eine Ausnahme, und die ist Absicht: Sind die Kopien **auseinandergelaufen** —
eine wurde verschoben, die andere nicht —, wird NICHT gefaltet. Jede bleibt
sichtbar und sagt es, mit einer hervorgehobenen Marke („3× ≠"). Die Gruppe
stimmt dann nicht mehr, und genau das ist das Einzige, was Sie sehen müssen.

**Ein Bearbeiten statt vier.** Nach dem Speichern einer Änderung an einem
gruppierten Termin fragt Aperio, ob die anderen Kopien nachziehen sollen — und
nennt jede, die es schreiben wird, und jede, die es nicht darf. Ein
Kollegenkalender ist nur lesbar, und ihn still zu überspringen ist der Weg, auf
dem eine Gruppe am Ende zwei verschiedene Zeiten meint. Die Kopien werden nach
ihrem **Kalender** benannt: Der Titel ist auf allen derselbe — das macht sie ja
zur Gruppe. Auch eine Kopie, die eine fremde Einladung ist und auf die der
Anbieter nur antworten lässt, bleibt, wie sie ist, und Aperio nennt sie.

Am Handy ist die Frage ein Pop-up des Systems und sagt dasselbe.

Ist ein Anbieter gerade nicht erreichbar, warten die Kopien wie jede andere
Änderung, und Aperio sagt das dazu. Jede steht für sich unter
**Ausstehende Änderungen**. Was sonst nicht wartet, wartet auch hier nicht,
etwa eine andere Uhrzeit für eine Serie mit geänderten oder gelöschten
Terminen.

Läuft alles wie angekündigt, sagt Aperio nur kurz, wie viele Kopien es geändert
hat. Geht etwas schief, bekommen Sie einen Bericht: welche Kopie nicht geändert
wurde und warum; **Rest erneut versuchen** nimmt genau die noch
einmal vor. Halb mitgezogen ist der eine Zustand, den Sie sehen müssen. Anders
eine Kopie, deren Serie ab dem Schnitt oder deren Einzelkopie an ihrem Tag
möglicherweise doppelt steht: Ihr neuer Teil oder ihre Kopie ist angelegt, oder
vielleicht, wenn die Antwort verloren ging; deshalb wird sie nicht noch einmal
angeboten, und ein Hinweis nennt stattdessen ihren Kalender und den Tag. Prüfen
Sie sie dort. Gibt es nur solche Hinweise, stehen
sie im Bericht, ohne **Rest erneut versuchen**.

Bei Exchange kann das Mitziehen an die ganze Serie einer Kopie dazu führen, dass
Exchange deren einzeln geänderte oder gelöschte Vorkommen verwirft, wie im
Editor. Aperio zieht die Änderung dann zuerst bei allen übrigen Kopien mit und
fragt danach einmal, mit dem Kalender jeder solchen Kopie und dem, was sie
verlöre: **Trotzdem übertragen** zieht die Änderung auch dort mit;
**Abbrechen** lässt diese Kopien unverändert, und Aperio sagt das von jeder.

Mitgezogen wird nur, was der Termin IST: Titel, wann, wo, Beschreibung.
**Erinnerungen bleiben bei jeder Kopie** — die Privatkopie gibt es meist genau
deshalb, weil sie eine Erinnerung trägt, die die Arbeitskopie nicht hat. Farbe,
Kalender und Teilnehmer bleiben aus demselben Grund pro Kopie.

Die Frage kommt nach dem Speichern, nie davor: Ihre eigene Änderung steht damit
nie auf dem Spiel, und Abbrechen kostet nichts.

**Auch bei Serien, und in jedem Umfang.** Ändern Sie **nur dieses Vorkommen**,
bekommt jede Kopie die Änderung an ihrem eigenen Vorkommen, das Ihrem entspricht:
dem zur selben Zeit oder dem in der Nähe, wo die Kopie zu einer anderen Uhrzeit
stattfindet. Wo ihr Kalender geänderte Vorkommen hält, wird dieses Vorkommen in
seiner Serie geändert; sonst wird es aus der Serie geschnitten und ein
Einzeltermin an seine Stelle gesetzt. Eine Kopie, die ein einzelner Termin um
diese Zeit ist, wird als dieser Termin geändert. Hat eine Kopie dort keinen
Termin (ihre Serie hat dort kein Vorkommen, oder sie ist ein einzelner Termin an
einem anderen Tag), wird sie einmal genannt und bleibt, wie sie ist.
Eine Zeitzone, die Sie für dieses Vorkommen gewählt haben, geht mit: Das
Vorkommen der Kopie bekommt sie, wo ihr Kalender einem Vorkommen in seiner
Serie eine eigene Zeitzone lässt, und eine einzelne Kopie, wo ihr Kalender sie
speichern kann. Eine Kopie, deren Vorkommen aus der Serie geschnitten wird,
bleibt auf den Zeitzonen ihrer Serie, ebenso eine, deren Kalender ein Vorkommen
auf der Zeitzone der Serie hält, und eine einzelne Kopie, deren Kalender die
Zeitzone nicht speichern kann, behält ihre eigene; jede bekommt die übrigen
Änderungen, und Aperio nennt sie mit dem Grund, bevor Sie entscheiden. Hat sich
nur die Zeitzone geändert, bleibt eine solche Kopie, wie sie ist. Bekommt das
Vorkommen eine Uhrzeit und kann eine herausgelöste oder eine einzelne Kopie
seine Zeitzonen nicht nehmen, stehen ihre Uhrzeiten auf der Zeitzone, die ein
neuer Termin in ihrem Kalender bekommt, und Aperio nennt diese Zeitzone.
Bei **diesem und allen folgenden** wird die Serie jeder Kopie an derselben Stelle
geteilt — die früheren Vorkommen bleiben unangetastet, die späteren tragen die
Änderung. Läuft eine Kopie in einem anderen Takt (zweiwöchentlich gegen
wöchentlich), wird sie an ihrem eigenen nächsten Vorkommen geteilt, und hat
sie davor keines, wird sie als Ganzes geändert statt geteilt. Eine Kopie, die
ab dort kein Vorkommen mehr hat oder deren Wiederholung nicht mit dem neuen
Datum oder der neuen Uhrzeit wandern kann, wird einmal genannt, bevor Sie
entscheiden, und bleibt, wie sie ist. Jede andere Kopie wird so geändert, auch
wo sonst nichts von der Änderung für sie gilt, damit sie bei der Verabredung
bleibt. Einzeln geänderte Vorkommen einer Kopie gehen unter denselben
Bedingungen mit wie bei Ihrer eigenen Serie; wo sie verloren gehen, nennt Aperio
die Kopie und die Anzahl, bevor Sie entscheiden. Eine allein geänderte Zeitzone am Ende geht an die späteren Vorkommen
jeder Kopie, ebenso eine gewählte Zeitzone am Beginn: Die Vorkommen wechseln ab
der Stelle, an der die Kopie geteilt wird, auf sie, wie bei der ganzen Serie,
und Aperio sagt, um wie viele Tage sie dabei rücken, wo sie es tun. Geben Sie
ganztägigen Vorkommen eine Uhrzeit, bekommen die Kopien deren Zeitzonen mit den
Uhrzeiten, wie bei der ganzen Serie (siehe oben). Eine Kopie, die die
Zeitzonen nicht nehmen kann, nennt Aperio mit dem Grund, bevor Sie
entscheiden. Eine Serie behält dann ihre Zeiten, wo Sie eine Zeitzone am
Beginn gewählt oder den Vorkommen eine Uhrzeit gegeben haben, und bekommt nur
Titel, Ort und Beschreibung; sonst bekommt sie die übrigen Änderungen ohne die
Zeitzonen. Eine Kopie, die ein einzelner Termin ist, bekommt die Uhrzeiten,
die Sie den Vorkommen gegeben haben; von einer gewählten Zeitzone am Beginn
bekommt sie nur die Verschiebung, die Sie selbst gemacht haben, mit den
übrigen Änderungen.

Der Dialog sagt jedes Mal dazu, welche Vorkommen betroffen sind. Und wo ein
Umfang NEUE Einträge erzeugt, werden die anschließend wieder miteinander
verknüpft: Sonst wäre die Verabredung, die Sie gerade zu einer Zeile gemacht
haben, ab dieser Stelle wieder vier.

**Das Meeting gehört der Verabredung.** Ein Meeting-Link hängt an genau einem
Termin, und an welchem, ist ein Zufall des Moments, in dem verknüpft wurde.
Innerhalb einer Gruppe erscheint **Beitreten** an der Kopie, die Sie gerade vor
sich haben.

**Kopien werden wiedergefunden.** Termin-Kennungen gehören dem Anbieter und
ändern sich unter Aperio — eine Neu-Synchronisierung vergibt sie neu, das
Verschieben zwischen Kalendern ebenso. Eine Gruppe merkt sich Name und Beginn
jedes Mitglieds; löst eine Kennung nichts mehr auf, wird die Kopie gesucht und
die Gruppe repariert sich still. Wird nichts Passendes gefunden, bleibt alles,
wie es ist: Es könnte eine Kopie sein, die Sie gelöscht haben, und das auf
Verdacht zu entscheiden steht Aperio nicht zu.

## Einladungen selbst verschicken

Lädt der Kalenderserver zu einem Termin ein, schreibt er die Einladung in der
Sprache deines Kontos, und das lässt sich für keinen einzelnen Termin ändern.
Verschickst du die Einladung selbst, schreibst du den Text der Mail in der
Sprache deiner Gäste. Die Einladung hängt als Datei an der Mail, und die
Knöpfe zum Zusagen und Absagen zeigt das Mailprogramm jedes Gastes in dessen
eigener Sprache.

**Die Wahl.** Im Editor eines Termins mit Teilnehmern fragt das Feld
**Einladung**, wer einlädt: der Kalenderserver („Einladung durch iCloud“, durch
Google, Exchange …) oder du („Einladung selbst verschicken“). Vorbelegt ist,
was du zuletzt in diesem Kalender gewählt hast. Angeboten wird die Wahl in
iCloud und anderen CalDAV-Kalendern, deren Server selbst einlädt, in Exchange
und Google. In lokalen Kalendern und auf CalDAV-Servern, die nicht selbst
einladen, gibt es nichts zu wählen: Jeden Termin mit Teilnehmern lädst du
selbst ein, und Aperio bietet das Verschicken nach dem Speichern an.
Microsoft 365 verschickt Einladungen immer selbst und bietet die Wahl
deshalb nicht an. Ein Termin, zu dem der Kalenderserver schon eingeladen hat,
lässt sich umstellen. Bei iCloud und anderen CalDAV-Kalendern fragt Aperio
vorher, denn der Server schickt den Gästen dabei eine Absage, und deine
Einladung lädt sie danach neu ein; Exchange und Google stellen still um,
ohne dass die Gäste etwas bekommen.

**Verschicken.** Nach dem Anlegen fragt Aperio: „Einladung zu … jetzt an
3 Teilnehmer verschicken?“ Das Feld **Antworten an** nennt die Adresse, an die
die Gäste antworten. Vorbelegt ist, was du beim Kalender unter **Antworten an
(Einladungen als Datei)** eingestellt hast (am Desktop unter Einstellungen,
Kalender, am Handy im Kalender-Editor), sonst die Adresse des Kontos. Ein
lokaler Kalender hat keine, oft auch ein CalDAV-Konto, dessen Server nicht
selbst einlädt, und ein Exchange-Konto, das sich mit einem Benutzernamen
statt einer Adresse anmeldet (DOMÄNE\benutzer); dort bleibt das Feld leer,
bis du eine einstellst.
Leerst du das Feld oder tippst den Anfang einer Adresse, bietet Aperio
passende bekannte Adressen an: am Desktop mit den Pfeiltasten aus dem Feld,
am Handy unter dem Feld.
**Verschicken** öffnet in deinem Mailprogramm eine neue Mail an die Gäste, mit
dem Titel als Betreff und der Einladung als Anhang; den Text schreibst du
selbst. Mit **Später** verschickst du sie danach über die Schaltfläche
**Einladung verschicken …** im Editor. Hast du dort etwas geändert, sagt
Aperio, dass du zuerst speichern sollst. Unter Windows nimmt das
Standard-Mailprogramm die Mail an (Outlook, eM Client und andere). Nimmt kein
Mailprogramm sie an, und unter macOS und Linux vorerst immer, speichert Aperio
die Datei und sagt, wo sie liegt; hänge sie dann selbst an eine Mail. Am Handy
öffnet Aperio den Mail-Verfasser des Systems, ohne eingerichtetes Mailkonto
das Teilen-Menü.

**Ändern und Löschen.** Änderst du Zeit, Ort, Titel, Beschreibung,
Wiederholung oder Teilnehmer, bietet Aperio nach dem Speichern an, eine
**Aktualisierung** zu verschicken; die Kalender der Gäste ersetzen damit den
alten Stand. Wer nicht mehr eingeladen ist, bekommt eine eigene Absage. Löschst
du den Termin, fragt Aperio: „‚…‘ ist gelöscht. Den 3 Teilnehmern eine Absage
verschicken?“ Lässt du ein einzelnes Vorkommen einer Serie aus, bietet Aperio
an, seinen Gästen eine Absage nur dieses Vorkommens zu schicken; ihre
Kalender nehmen dann nur diesen Termin heraus. In zwei Fällen bietet Aperio
noch nichts an: wenn „dieses und alle folgenden“ die Serie teilt, und wenn du
einen Termin durch Ziehen verschiebst. Verschicke dann über **Einladung verschicken …** im
Editor.

Lädst du einen Gast nur zu einem einzelnen Vorkommen ein, bekommt er eine
eigene Mail mit nur diesem Vorkommen, denn die Einladung der Serie trüge ihm
jeden Termin der Serie ein. Aperio fragt vor dem Verschicken nach, etwa „Dazu
eine eigene Einladung an Bo, nur für den Termin am 8. Dezember 2026 um
10:00.“ Nach der Mail an die Gäste der Serie öffnet Aperio die Mail an ihn. Je Vorkommen
geht eine Mail, die sich seine Gäste teilen; wer zu zwei Vorkommen
eingeladen ist, bekommt zwei. Danach sagt Aperio zu jeder Mail, was aus ihr
wurde. Am Handy nennt Aperio vor jeder dieser Mails in einem Hinweis, an wen
sie geht und, bei einem einzelnen Vorkommen, für welchen Termin; du öffnest
sie oder überspringst sie.

Nimmst du einen Gast der Serie aus einem einzelnen Vorkommen heraus, bekommt
er zuerst die Absage dieses Termins und mit der Aktualisierung eine eigene
Fassung der Serie, in der dieser Termin fehlt. So bringt ihn auch keine
spätere Aktualisierung zurück. Aperio nennt sie vorher, etwa „Ana
bekommt eine eigene Fassung der Serie, ohne den Termin am 21. Dezember 2026
um 10:00“. Löschst du die Serie oder „dieses und alle folgenden“, bekommen
Gäste nur einzelner Vorkommen im selben Versand deren Absage; lassen sich
diese Vorkommen vorher nicht lesen, sagt Aperio das.

**Antworten.** Die Gäste antworten per Mail an die Adresse unter **Antworten
an**, mit einer Antwortdatei im Anhang. Öffne sie in Aperio wie jede
Kalenderdatei (siehe unten, „Termine aus einer Datei importieren“). Aperio
trägt jede Antwort beim Termin ein und sagt es: „Zusage von Lea eingetragen:
Jour fixe.“ In iCloud- und anderen CalDAV-Kalendern steht die Antwort danach
beim Kalenderserver. Bei Exchange, Google und lokalen Kalendern behält Aperio
sie selbst und gleicht sie mit deinen anderen Geräten ab. Der Editor des
Termins zeigt sie unter **Antworten der Gäste**, jeden Gast mit seiner
Antwort.

Es zählt die Antwort, die ein Gast zuletzt gegeben hat, nicht die, die du
zuletzt geöffnet hast: Eine Antwort auf eine neuere Fassung der Einladung
zählt vor einer auf eine ältere, und bei derselben Fassung die später
geschriebene. Eine Antwort für die ganze Serie gilt auch für jedes Vorkommen;
eine spätere für ein einzelnes Vorkommen bleibt daneben stehen. Öffnest du
eine ältere Antwort nach einer neueren, sagt Aperio:
„… hat zu … schon eine neuere Antwort gegeben. Diese ältere ist nicht
eingetragen.“ Antwortet jemand, der nicht eingeladen ist, oder von einer
anderen Adresse, oder findet Aperio den Termin in den geladenen Kalendern
nicht, sagt es das ebenfalls und ändert nichts. Nimmt der Kalenderserver eine
Antwort nicht an, sagt Aperio den Grund in Worten, etwa dass der Anbieter
gerade ausgelastet ist und du es später noch einmal versuchen sollst. Riss nur
die Verbindung ab, kann die Antwort trotzdem angekommen sein; der Termin zeigt
danach, was der Server eingetragen hat. In beiden Fällen kannst du die Datei
später einfach noch einmal öffnen. Bei einem Termin, zu dem der Kalenderserver eingeladen hat, trägt der
Server die Antworten selbst ein.

## Termine aus einer Datei importieren

Ein Termin, den dir jemand als `.ics`-Datei geschickt hat — eine Einladung aus
Outlook, Teams oder Google, ein Export aus einem anderen Kalender —, kommt über
**Importieren …** in der Werkzeugleiste (oder `Strg+O`) nach Aperio, oder indem
du die Datei auf das Fenster ziehst. Am Desktop meldet sich Aperio für
keinen Dateityp an; es importiert nur, solange es läuft. Am Handy öffnet **Termine
importieren …** in der Kalenderliste (neben **Neuer Kalender**) die
Dateiauswahl; eine `.ics`-Datei lässt sich auch aus einer anderen App (Mail,
Dateien) an Aperio teilen oder darin öffnen, wobei Aperio angeboten wird, ohne
Standard zu werden. In der Liste mehrerer Termine ist jede Zeile ein
Ankreuzfeld; **Bearbeiten …** ist eine ihrer Aktionen (unter iOS im Rotor).

- **Ein Termin** öffnet den Editor, ausgefüllt aus der Datei: Tag und Uhrzeit,
  Ort und Beschreibung, Erinnerungen, eine Serie mit den Terminen, die sie
  auslässt. Das Feld **Kalender** sagt, wohin er geht; geschrieben wird erst
  mit **Anlegen**.
- **Mehrere** öffnen eine Liste. Jeder lässt sich im Editor öffnen, oder alle
  angehakten auf einmal in einen Kalender schreiben. Erinnerungen aus der
  Datei, die der gewählte Kalender nicht behält, nennt Aperio vor dem
  Importieren in derselben Frage wie die übrigen Gründe.
- **Eine Zeitzone, die der Kalender nicht speichern kann** — eine, die in
  seiner Liste fehlt, oder ein Ende in einer anderen Zeitzone, wo der
  Kalender eine je Termin behält —, lässt ihre Zeile abgewählt; die Zeile
  sagt, warum, ebenso ein Hinweis unter dem Kalender. Der Rest wird
  importiert; danach bleibt die Liste offen und nennt die ausgelassenen,
  außer denen, die du selbst abgewählt hast oder die schon im Kalender
  stehen. Wähle einen anderen Kalender, der die Liste neu prüft, oder öffne
  diesen Termin über **Bearbeiten …** und ändere dort die Zeitzone.
- **Ein Termin, der schon im Kalender steht** — derselbe, früher importiert
  oder doppelt geschickt —, wird an der Kennung erkannt, die ihm die Datei
  gibt, in einem lokalen, iCloud-, anderen CalDAV- oder Exchange-Kalender.
  Die Liste nennt ihn und lässt ihn abgewählt; wer ihn anhakt, importiert ihn
  als Kopie. Liste und Editor fragen vorher, ob er trotzdem angelegt werden
  soll; mit Ja legt Aperio eine Kopie an. Aperio fragt den gewählten
  Kalender, und wieder, wenn du einen anderen wählst. Google (außer bei einer
  Einladung, die es in deinem Hauptkalender behält), Microsoft 365 und die
  Kalender des Handys behalten keine solche Kennung: Dort wird nichts
  erkannt, und was schon da ist, käme erneut, darum fragen Liste und Editor
  in einem solchen Kalender vor dem Anlegen. Ein geänderter Termin einer
  Serie, der als eigener Termin kommt, hat keine Kennung; er wird nirgends
  erkannt und kommt bei einem zweiten Import erneut, ohne dass Aperio fragt.
- **Was die Datei außer Terminen enthält** — Aufgaben, Notizen, eine
  Absage, ein Gegenvorschlag zu einer Einladung, eine Antwort, die nichts
  beantwortet —, wird genannt und nicht übernommen. Eine Zusage, Absage oder
  vorläufige Zusage trägt Aperio beim Termin ein, wenn du die Einladung
  selbst verschickt hast (siehe „Einladungen selbst verschicken“); sonst sagt
  es, warum nicht, und ändert nichts.
- **Ein geänderter Termin einer Serie** wird ein eigener Termin, und die Serie
  lässt seinen Platz aus.
- **Eine Einladung, die jemand anderes organisiert,** bleibt dessen
  Einladung in einem Kalender, der sie behalten kann, ohne jemanden zu
  benachrichtigen: Organisator und Teilnehmer bleiben, niemand bekommt
  etwas, und der Editor zeigt sie wie empfangen — Titel, Zeit, Ort,
  Beschreibung und Teilnehmer wie geschickt; Kalender, Erinnerungen und Farbe
  wählst du. Lokale, iCloud- und andere CalDAV-Kalender behalten Einladungen
  so, und Exchange auch: Dort steht deine Antwort danach auf „Mit Vorbehalt“,
  ohne dass es jemand erfährt, und zu- oder absagen kannst du wie bei jeder
  Einladung. In einem anderen Exchange-Kalender als deinem Hauptkalender legt
  Exchange den Termin zuerst in den Hauptkalender, und Aperio verschiebt ihn
  dann in den gewählten. Google behält sie in deinem Hauptkalender, nicht in deinen
  anderen Google-Kalendern. In einem Kalender, der das nicht kann, wird sie dein eigener
  Termin, ohne Teilnehmer; Editor und Liste fragen dann vorher, ob sie so
  angelegt werden soll.
- **Ein Meeting, das du selbst organisierst,** kommt als neuer Termin, mit
  seinen Teilnehmern, als hättest du ihn gerade angelegt. iCloud- und andere
  CalDAV-Kalender schreiben Teilnehmer nur zusammen mit ihren Einladungen;
  die Liste, die niemanden benachrichtigt, bringt ein solches Meeting dort
  deshalb ohne sie. Im Editor bleiben sie, und sie werden eingeladen.
- **Wenn nicht alle ankommen,** sagt die Liste, wie viele ankamen, und nennt
  jeden, der nicht ankam, mit seinem Grund; bei einem ausgelasteten Anbieter
  endet der Satz mit „Versuche es später noch einmal“, und diese bleiben
  angehakt. Einer, der vielleicht nicht ganz ankam — eine Serie, die Aperio
  weder fertigstellen noch wieder entfernen konnte, eine Einladung, die
  Exchange aufnahm, aber nicht fertigstellte, oder einer, dessen Antwort
  verloren ging —, heißt „vielleicht nicht ganz importiert“ und wird nicht noch
  einmal angeboten, weder in der Liste noch aus seinem Editor: Ein zweites
  Importieren könnte ihn doppelt anlegen. Prüfe ihn im Kalender. Eine Serie,
  deren ausgelassene Termine sich nicht alle entfernen ließen und die Aperio
  darum wieder entfernt hat, heißt „nicht importiert“, mit ihrem Grund, und
  lässt sich noch einmal importieren. Eine Serie, die ein Kalender
  schrittweise schreibt, zeigt solange den Dialog „Vorgang läuft, bitte
  warten“.

Zeiten behalten ihre Zone, auch die Windows-Zonennamen, die Outlook schreibt.
Eine Zone, die nur die Datei selbst festlegt (Outlooks „Customized Time
Zone“), kommt unter dem Namen einer Zone mit derselben Uhr herein, deiner
eigenen zuerst, wo sie passt. So wiederholt sich eine Serie darin auch nach
einer Zeitumstellung richtig. Hat keine benannte Zeitzone diese Uhr,
wiederholt sich die Serie weiter in UTC.

## Änderungen, die noch nicht angekommen sind

Nimmt der Anbieter gerade nichts an, weil er ausgelastet ist, die Verbindung
fehlt oder er eine neue Anmeldung verlangt, bleibt deine Änderung an einem
Termin auf diesem Gerät, und Aperio schickt sie von selbst weiter, sobald es
geht. Das gilt für einen neuen Termin, für einen einzelnen Termin, für eine
ganze Serie und für einen Termin daraus, auch beim Löschen. Der Termin zeigt
deine Änderung sofort. Bis sie ankommt, steht in jeder Ansicht und in der Suche
dabei, was aussteht, etwa „noch nicht gesendet“ oder „wird gelöscht“, und der
Editor sagt es in einem Satz. Speicherst du einen Termin, der gerade gelöscht
wird, bleibt er bestehen. Änderst du einen Termin aus einer Serie, die gerade
gelöscht wird, bleibt die ganze Serie bestehen.

Unter **Einstellungen → Ausstehende Änderungen** siehst du, worauf es wartet,
und kannst es sofort versuchen oder verwerfen. Es ist dieselbe Liste wie bei
den Aufgaben, beschrieben in [Kapitel 04](/de/guides/tutorial/04-tasks/). Bei
einem Termin aus einer Serie steht dort sein Tag mit im Namen. Hat jemand
anderes inzwischen dasselbe geändert, fragt Aperio dort, was gelten soll. Es
fragt auch, wenn der Termin inzwischen Teilnehmer hat: Sie könnten durch deine
Änderung Post bekommen.

**Bekommen Teilnehmer Post**, geht eine wartende Änderung nicht von selbst
hinaus. Sobald der Anbieter wieder erreichbar ist, fragt Aperio dich in dieser
Liste, und erst mit **Jetzt senden** oder **Jetzt löschen** geht sie hinaus.
Genauso ist es, wenn du eine Einladung löschst und der Organisator dadurch deine
Absage bekommt. Eine Änderung, bei der du **Teilnehmer benachrichtigen**
ausgeschaltet hast, geht ohne Rückfrage hinaus.

Ein **neuer Termin**, der wartet, steht sofort in seinem Kalender, mit seinen
privaten Erinnerungen, seiner Farbe und seiner Gruppe. Du kannst ihn ändern, im
Editor einen anderen Kalender für ihn wählen und ihn löschen; löschst du ihn,
bevor er gesendet wurde, geht nichts hinaus. Einen einzelnen Termin aus einer
neuen Serie änderst oder löschst du erst, wenn die Serie angekommen ist, die
ganze Serie jederzeit. Hat der Anbieter beim Anlegen nicht klar geantwortet,
sieht Aperio dort nach, damit der Termin nicht doppelt entsteht. Lehnt er den
Termin ab, steht er nur noch in der Liste der ausstehenden Änderungen. Hat der
Termin Teilnehmer, geht die Einladung erst mit **Jetzt senden** hinaus. Einen
eigenen Benachrichtigungston bekommt er erst, wenn er angekommen ist.

**Wird ein Termin aus einer Serie zum eigenen Termin**, weil du ihn in einen
anderen Kalender verschiebst oder sein Kalender eine einzelne Änderung nicht in
der Serie halten kann, steht der neue Termin sofort da, und der alte ist
ausgeblendet. Beim Anbieter löscht Aperio den alten erst, wenn der neue
angekommen ist. In der Liste ist das ein Eintrag: Verwirfst du ihn, ist der alte
Termin wieder da. Löschst du den neuen Termin, geht der alte mit. Lehnt der
Anbieter den neuen ab, siehst du den alten wieder. Hat jemand anderes den alten
Termin oder seine Serie inzwischen geändert, fragt Aperio dich, bevor es ihn
löscht.

**Verschiebst du einen ganzen Termin oder eine ganze Serie in einen anderen
Kalender**, steht sie sofort dort, mit ihrer Gruppe, ihren Erinnerungen, ihrer
Farbe und ihrem Meeting. Im alten Kalender blendet Aperio sie auf diesem Gerät
aus; andere Geräte zeigen sie dort, bis das Verschieben angekommen ist. In der
Liste ist das ein Eintrag, der beide Kalender nennt. Verwirfst du ihn, steht
alles wieder im alten Kalender. Lehnt der Anbieter ab, siehst du den Termin
wieder im alten Kalender; Gruppe und Meeting bleiben beim neuen, bis du den
Eintrag verwirfst. Hat jemand anderes den Termin im alten Kalender inzwischen
geändert, kommt das mit. Habt ihr beide
dasselbe geändert, gilt im neuen Kalender deine Fassung, und Aperio fragt dich,
bevor es den Termin im alten löscht.

Eine Serie liest Aperio noch einmal, bevor sie hinausgeht, und nimmt mit, was
sich inzwischen an einzelnen Terminen geändert hat. Geht das nicht, fragt es
dich vorher und nennt die Anzahl: wenn der neue Kalender keine geänderten
Termine in einer Serie halten kann oder du die Serie beim Verschieben auf eine
andere Zeit gelegt hast. Es fragt auch, wenn jemand die Zeit oder Wiederholung
der ganzen Serie geändert hat oder wenn sie im alten Kalender verschwunden ist.

**Löschst du bei einer Serie diesen und alle folgenden**, verschwinden diese
Termine sofort aus Kalender, Suche und Erinnerungen, auch solche, die du einzeln
geändert hast. Verwirfst du die ausstehende Änderung, sind sie wieder da. Hat
jemand anderes die Serie inzwischen geändert, fragt Aperio dich vorher: Was
hinter dem neuen Ende liegt, wird beim Anbieter ja gelöscht. Hat jemand
geändert, wie sich die Serie wiederholt, und sind einzelne Termine daraus
geändert oder gelöscht, löscht Aperio nichts. Die Serie steht dann wieder ganz
da, und Aperio sagt dir, dass deine Änderung nicht mehr passt.

Solange dieses Löschen aussteht, kannst du an der Serie alles andere ändern.
Nur eine neue Zeit oder Wiederholung wartet nicht daneben: Aperio schickt dann
zuerst das Löschen los und speichert danach. Geht das gerade nicht, ändert
sich nichts, und Aperio sagt es dir. Genauso ist es, wenn eine neue Zeit oder
Wiederholung aussteht und du dann diesen und alle folgenden löschst.

**Eine neue Serie, in der du schon einzelne Termine geändert oder gelöscht
hast**, legen manche Anbieter in mehreren Schritten an. Reißt die Verbindung
dazwischen ab, steht dort erst ein Teil, und Aperio macht später weiter. Verwirfst
du den Eintrag in diesem Zustand, fragt es dich, ob es diesen Teil beim Anbieter
wieder löschen soll oder ob er so stehen bleibt. Gäste bekommen beim Löschen eine
Absage.

**Änderst du bei einer Serie diesen und alle folgenden**, stehen beide Teile
sofort im Kalender: die alte Serie bis zu diesem Termin und die neue ab ihm. In
der Liste ist das ein Eintrag. Aperio legt zuerst die neue Serie an und beendet
dann die alte. So fehlt nie etwas, auch wenn die Verbindung dazwischen abreißt.
Verwirfst du den Eintrag, bevor er hinausgegangen ist, oder lehnt der Anbieter
die neue Serie ab, ist die alte wieder ganz da.

Lässt sich die alte Serie nicht beenden, löscht Aperio die neue wieder und sagt
dir den Grund. Haben Teilnehmer schon von ihr erfahren, fragt es dich vorher, ob
beide Serien bleiben sollen. Das fragt es auch, wenn du den Eintrag verwirfst,
nachdem die neue Serie angekommen ist, und immer, wenn sie in einem Kalender auf
diesem Gerät liegt. Ist die alte Serie beim Anbieter inzwischen verschwunden,
bleibt die neue einfach stehen. Solange unklar ist, ob das Ende der alten Serie
schon angekommen ist, kannst du den Eintrag nicht verwerfen: Aperio sieht erst
beim Anbieter nach.

Hat jemand anderes inzwischen einzelne Termine der Serie geändert oder gelöscht,
nimmt die neue Serie das mit. Kann ihr Kalender keine geänderten Termine in
einer Serie halten, fragt Aperio dich vorher und nennt die Anzahl. Es fragt
auch, wenn die neue Serie schon angelegt ist und nur noch das Ende der alten
fehlt, wenn jemand die Zeit oder Wiederholung der ganzen Serie geändert hat oder
wenn sie verschwunden ist.

Bis zum Teilen nimmt die alte Serie keine andere Zeit oder Wiederholung an.
Verschieben oder noch einmal teilen kannst du beide Serien erst danach. Alles
andere kannst du an beiden ändern. Löschst du die alte Serie, bevor die neue
angekommen ist, wartet auch das; lehnt der Anbieter die neue ab, bleibt die alte
ganz stehen. Löschst du dagegen die neue, endet die alte trotzdem dort, wo du
sie geteilt hast. Teilen lässt sich eine Serie nicht, solange noch eine neue
Zeit oder Wiederholung von ihr aussteht oder ein Termin, den du aus ihr
herausgelöst hast.

Hast du das Konto der alten oder der neuen Serie pausiert, warten beide, bis du
es fortsetzt.

**Eine neue Serie, aus der einzelne Termine gelöscht oder geändert sind**, etwa
eine, die du dupliziert hast, wartet mit diesen Terminen zusammen. Exchange,
Google und Microsoft 365 legen sie zuerst ganz an. Danach löscht Aperio die
einzelnen Termine, bei Exchange und Google ändert es sie auch; Microsoft 365
übernimmt keine geänderten. Wird das unterbrochen, weil die Verbindung abreißt
oder Aperio geschlossen wird, steht die Serie weiter aus. Aperio zeigt sie so,
wie sie werden soll, legt sie kein zweites Mal an und stellt sie später fertig.
Geht das nach etwa einer Stunde immer noch nicht, sagt Aperio es dir, und du
entscheidest in der Liste.

**Deine Antwort auf eine Einladung** wartet auch, als eigener Eintrag neben
deinen anderen Änderungen an dem Termin. Weil sie an den Organisator geht, fragt
Aperio dich hier ebenfalls, bevor es sie sendet. Antwortest du vorher noch
einmal anders, gilt nur deine letzte Antwort. Wurde der Termin inzwischen
verschoben oder abgesagt, sagt Aperio das bei der Frage dazu.

Das hier wartet nicht, sondern sagt gleich, dass es nicht ging:

- eine Einladung oder ein Termin aus einer Datei;
- ein Termin, zu dem du die Einladungen selbst verschickst;
- eine andere Zeit oder Wiederholung für eine Serie, aus der einzelne Termine
  geändert oder gelöscht sind;
- einen Termin aus einem der eigenen Kalender deines Handys zu verschieben;
- das Verschieben einer Serie, wenn ihr Anbieter nicht erreichbar ist und du sie
  in einen Kalender auf diesem Gerät verschiebst oder Aperio sie noch nicht
  kennt;
- eine Serie in einen Kalender auf diesem Gerät weiterzuverschieben, solange ihr
  letztes Verschieben noch aussteht;
- einen Termin aus einer Serie, die nur auf diesem Gerät steht, in den Kalender
  eines Anbieters zu verschieben;
- „Diesen und alle folgenden“ bei einer Serie, die nur auf diesem Gerät oder in
  einem der eigenen Kalender deines Handys steht, wenn der neue Teil in den
  Kalender eines Anbieters soll;
- das Kopieren einer Serie, die Aperio nicht vollständig hat, meist einer von
  Google, solange ihr Anbieter nicht erreichbar ist.

Steht an demselben Termin oder seiner Serie schon etwas aus, schickt Aperio das
vorher. Kommt es nicht an, wird auch das Neue nicht gesendet, und Aperio sagt
das dazu.

## Zeitschritte

Unter **Einstellungen → Allgemein** legt **Zeitschritte** fest, wie weit ein
Druck der Pfeiltasten ein Uhrzeitfeld bewegt: 1, 5, 10, 15 oder 30 Minuten
(standardmäßig 15). Eine Uhrzeit, die nicht auf diesem Raster liegt, springt
weiter im Minutentakt — so wird nichts unspeicherbar, was du schon gespeichert
hast, und die genaue Eingabe funktioniert immer.

Am Telefon wirkt dieselbe Einstellung anders, weil die Plattform keine Wahl
lässt: Das Rad des nativen Pickers bewegt sich immer minutenweise. Dort
entscheidet die Einstellung, welche Minuten der Knopf **Minuten** neben einem
Uhrzeitfeld anbietet — ein Tippen statt dreißig Wischer bis zur halben Stunde.

## Signaturen

Eine Signatur ist ein benannter Textblock, der ans **Ende** einer Beschreibung
kommt — die Zugangsdaten eines Raums, ein stehender Hinweis, die Einwahl einer
Abteilung. Unter **Einstellungen → Signaturen** — am Telefon über
**Signaturen** in den Einstellungen — schreibst du sie. WELCHE ein Kalender
trägt, legst du am Kalender selbst fest, neben seinen Standard-Erinnerungen,
und ein Kalender mit Signatur setzt sie **von selbst auf neue Termine**: im
Normalfall kein einziger Druck. Ein Termin aus einer Datei bekommt keine von
selbst: Er behält die Beschreibung, die er mitbringt. Bei deinem eigenen
Termin aus einer Datei fügt der Knopf **Signatur** trotzdem eine ein.

Die Bindung ist ein Standard, keine Einschränkung. Jede Signatur bleibt im
Editor wählbar, egal auf welchem Kalender der Termin liegt, und der Knopf
**Signatur** neben der Beschreibung ist für genau diese Ausnahmen da — auch,
um eine wieder herauszunehmen. Wechselst du den Kalender, wird der Block gegen
den des neuen Kalenders getauscht; selbst geschriebener Text oder ein Block,
den du gelöscht hast, bleibt unangetastet.

Das Einfügen ist wiederholbar: Ein zweiter Druck **ersetzt** den Block, statt
einen weiteren anzuhängen, und der Wechsel zu einer anderen Signatur tauscht
ihn aus. Dein eigener Text darüber bleibt unangetastet — eine Signatur ist eine
Ergänzung am Ende, keine Umschreibung. Getrennt wird sie durch eine Zeile mit
`-- `, derselben Marke, die auch Mailprogramme benutzen — und woran Aperio den
eigenen Block wiederfindet.

**Nur Klartext, und das ist keine Einschränkung, die wir gewählt haben.** Eine
verschickte Einladung reist als iCalendar, und dessen Beschreibungsfeld ist als
reiner Text definiert — HTML landet dort als sichtbare Tags bei jedem
Empfänger, dessen Programm es wörtlich darstellt. Setze einen Link in eine
eigene Zeile, dann macht ihn praktisch jedes Programm anklickbar, und mehr
Formatierung braucht eine Einladung nicht.

## Zusammenfassung

Du kannst Termine anlegen, bearbeiten, verschieben, löschen und wiederholen
lassen. Als Nächstes kümmern wir uns um Aufgaben.
