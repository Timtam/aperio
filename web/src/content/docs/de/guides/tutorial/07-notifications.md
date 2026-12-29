---
title: "07 – Benachrichtigungen"
---

In diesem Kapitel richtest du Erinnerungen für Termine und Aufgaben ein und
lernst, wie du auf sie reagierst.

## Eine Erinnerung hinzufügen

1. Öffne einen Termin oder eine Aufgabe zum Bearbeiten.
2. Unter **Erinnerungen** legt **Erinnerung hinzufügen** eine neue Zeile an.
3. Im Feld **Typ** wählst du, wann sie kommt:
   - **Vor Beginn**, bei Aufgaben **Vor Fälligkeit**: wie lange vorher, mit
     **Anzahl** und **Einheit** (Minuten, Stunden, Tage). Eine neue Zeile
     beginnt mit 15 Minuten.
   - **Zu Beginn**, bei Aufgaben **Bei Fälligkeit**: genau dann, wenn der
     Termin beginnt oder die Aufgabe fällig ist. Eine Aufgabe ohne Uhrzeit
     meldet sich um 9 Uhr.
   - **Nach Beginn**: wie lange nachher, mit **Anzahl** und **Einheit**. Es
     gibt sie nur, wo sie ankommt: in Kalendern, die so eine Erinnerung
     speichern (iCloud und andere CalDAV-Kalender, Aperios eigene Kalender),
     und für eine Erinnerung **Nur in Aperio**. Google, Exchange und Outlook
     kennen nur Erinnerungen vor Beginn; hat eine Zeile dort trotzdem „Nach
     Beginn“, etwa aus einem kopierten Termin, fragt Aperio beim Speichern, ob
     der Termin trotzdem so gespeichert werden soll, denn sie käme dort nicht
     an. Sie klingelt auch, wenn der Termin dann schon vorbei ist. Bei
     Aufgaben heißt sie **Nach Fälligkeit**; Aperio zeigt sie dort, bietet sie
     aber nicht neu an.
   - **Vor dem Ende** und **Zum Ende** (nur bei Terminen): wie lange vor dem
     Ende des Termins, mit **Anzahl** und **Einheit**, oder genau zu seinem
     Ende. Wie „Nach Beginn“ gibt es sie nur, wo sie ankommen: in iCloud und
     anderen CalDAV-Kalendern, Aperios eigenen Kalendern und für eine
     Erinnerung **Nur in Aperio**. Google, Exchange und Outlook zählen jede
     Erinnerung ab dem Beginn; hat eine Zeile dort trotzdem eine, fragt Aperio
     beim Speichern, denn sie käme dort nicht an. Bei einem ganztägigen Termin
     ist das Ende die
     Mitternacht nach seinem letzten Tag.
   - **Zu festem Zeitpunkt**: an einem Datum zu einer Uhrzeit.
   - **Beim nächsten App-Start nach Fälligkeit**: Aperio meldet sich, wenn
     der Zeitpunkt verstrichen ist: am Desktop beim nächsten Start, am Handy
     beim nächsten Öffnen, einmal je Gerät. Bei einem wiederkehrenden Termin
     oder einer wiederkehrenden Aufgabe einmal nach jedem Vorkommen; mehrere
     verpasste Vorkommen ergeben eine Erinnerung. Eine erledigte oder
     abgebrochene Aufgabe bleibt still. Das klappt nur bei Einträgen in
     Aperios eigenen Kalendern und Listen, denn kein Anbieter speichert diese
     Art.
4. Du kannst mehrere Erinnerungen pro Eintrag hinzufügen.
5. **Speichern**.

Bei einem ganztägigen Termin sieht die Liste anders aus, siehe
[Ganztägige Termine und Geburtstage](#ganztägige-termine-und-geburtstage).

Eine Erinnerung, die du in einer anderen App genau zum Termin gesetzt hast,
etwa am iPhone „Zum Ereigniszeitpunkt“, steht in Aperio als **Zu Beginn** und
bleibt beim Speichern so.

Eine Erinnerung, die dein Anbieter per E-Mail verschickt, etwa von Google, zeigt
Aperio als **Per E-Mail** mit ihrer Zeit. Du kannst sie lassen, entfernen oder
zu einer anderen Art machen, aber keine neue anlegen.

## Benachrichtigungen unter Windows

Windows zeigt Benachrichtigungen nur von Programmen, die einen Eintrag im
Startmenü haben. Aperio läuft ohne Installation und hat diesen Eintrag
deshalb erst, wenn du ihn anlegen lässt. Ohne ihn zeigt Windows keine
Erinnerung von Aperio an: kein Banner und nichts im Benachrichtigungscenter.
Aperio zeigt die Erinnerung auch nicht ersatzweise im eigenen Fenster.

Aperio legt den Eintrag nie von selbst an. Drei Stellen bieten ihn an:

- **Einstellungen, Allgemein, Windows-Benachrichtigungen.** Dieser Abschnitt
  erklärt, wozu der Eintrag nötig ist, und sagt, wie es um ihn steht.
  **Benachrichtigungen einrichten** legt ihn an, **Startmenü-Eintrag
  entfernen** entfernt ihn wieder. Den Abschnitt gibt es nur unter Windows.
- **Ein Hinweis nach einer verborgenen Erinnerung.** Wird eine Erinnerung
  fällig und Windows würde sie verbergen, öffnet Aperio den Dialog
  **Erinnerungen werden nicht angezeigt**. **Benachrichtigungen einrichten**
  legt den Eintrag an, **Nicht jetzt** schließt den Dialog. Aperio fragt
  höchstens einmal pro Start. Solange sein Fenster nicht den Fokus hat, ein
  anderer Dialog offen ist oder du gerade in einem Feld schreibst, wartet der
  Hinweis. Nach dem nächsten Start
  kann er wiederkommen, auch wenn du den Eintrag entfernt oder den Schritt im
  Assistenten übersprungen hast.
- **Der Erststart-Assistent.** Bei einer frischen Installation hat er nach der
  Sprache einen Schritt **Erinnerungen unter Windows** (siehe
  [Kapitel 01](/de/guides/tutorial/01-installation/)). **Weiter** geht ohne
  Einrichten weiter.

Der Eintrag ist eine Verknüpfung namens Aperio in deinem eigenen
Startmenü-Ordner. Er braucht keine Administratorrechte und gilt nur für
deinen Windows-Benutzer. Sobald es ihn gibt, steht Aperio auch im Startmenü,
und du kannst es von dort starten.

Verschiebst du den Ordner von Aperio oder startest eine andere Kopie von
Aperio, zeigt der Eintrag noch auf den alten Ort. Beim Start richtet Aperio
seinen Eintrag wieder auf sich selbst. Einen fehlenden Eintrag legt es beim
Start nie an, und einen Eintrag namens Aperio, den es nicht selbst angelegt
hat, lässt es in Ruhe. Ein Tastenkürzel, das du auf dem Eintrag gesetzt hast,
bleibt erhalten.

Bevor du den Ordner von Aperio löschst, entferne den Eintrag unter
**Einstellungen, Allgemein, Windows-Benachrichtigungen**. Sonst bleibt im
Startmenü ein Eintrag zurück, der ins Leere führt.

Eine Entwicklungsversion, die aus einem Build-Ordner (`target\debug` oder
`target\release`) gestartet wird, zeigt ihre Benachrichtigungen als
**Windows PowerShell** an. Sie braucht keinen Eintrag, und der Abschnitt
bietet dort keine Knöpfe an.

> **Screenreader-Hinweis:** Der Hinweis-Dialog öffnet mit dem Fokus auf
> seiner Erklärung, du hörst also erst den Grund und dann die Knöpfe. `Tab`
> führt zu **Benachrichtigungen einrichten**, dann zu **Nicht jetzt**. Nach
> dem Einrichten sagt Aperio „Benachrichtigungen eingerichtet. Windows kann
> die Erinnerungen von Aperio jetzt anzeigen.“, und der Dialog schließt sich.

## Wie Erinnerungen erscheinen

Zur fälligen Zeit zeigt Aperio eine Mitteilung deines Betriebssystems an.
Unter Windows braucht das den oben beschriebenen Startmenü-Eintrag. Optional
wird ein **Ton** abgespielt.

Unter Windows und auf dem Handy öffnet ein Klick auf die Benachrichtigung,
worum es geht:

- Die Erinnerung an einen Termin öffnet diesen Termin. Bei einem
  wiederkehrenden öffnet sie das Vorkommen, für das die Erinnerung war, ohne
  vorher zu fragen; im Editor wählst du weiterhin, ob eine Änderung für dieses
  Vorkommen oder die ganze Serie gilt. Bei iCloud und anderen
  Kalenderservern, die Termine für dich planen, ist eine Besprechung, die
  jemand anderes organisiert, schreibgeschützt; sie öffnet als Serie und zeigt
  Datum und Zeiten des Vorkommens.
- Die Erinnerung an eine Aufgabe öffnet die Aufgabe.
- Die Benachrichtigung zum Tageswechsel öffnet die Tageswechsel-Übersicht.

Wurde der Termin, das Vorkommen oder die Aufgabe inzwischen gelöscht, sagt
Aperio, dass nichts gefunden wurde, und öffnet nichts.

Ist am Desktop beim Klick ein Editor oder ein anderer Dialog offen, sagt
Aperio, dass die Erinnerung sich öffnet, sobald der Dialog geschlossen ist,
und öffnet sie dann. Schreibst du gerade in einem Feld, sagt es, dass sie sich
öffnet, sobald du das Feld verlässt. Deine Eingaben bleiben in beiden Fällen
erhalten. Über der Erinnerungs-Übersicht und über der Tageswechsel-Übersicht
öffnet die Erinnerung sofort, darüber; schließt du sie, bist du wieder dort.
Am Handy öffnet ein Tipp einen neuen Editor über einem offenen, und der
darunter behält deine Eingaben. **Eingabe** in der Erinnerungs-Übersicht
(`Strg+Umschalt+R`) öffnet eine Erinnerung genauso wie ein Klick.

Unter Windows wirkt ein Klick, solange das Banner zu sehen ist und Aperio
läuft, auch verborgen im Infobereich. Ein Klick auf einen Aperio-Eintrag im
Benachrichtigungscenter (`Win+N`) und jeder Klick, nachdem du Aperio beendet
hast, tut noch nichts. Unter macOS und Linux öffnet ein Klick auf die
Benachrichtigung noch nichts; **Eingabe** in der Erinnerungs-Übersicht schon.

Schließen der Benachrichtigung schließt sie nur. „Später erinnern“ gibt es in
der Tageswechsel-Übersicht, aus einer Benachrichtigung heraus noch nicht.

## Standard-Erinnerungen pro Kalender

Neben den Erinnerungen an einzelnen Einträgen kannst du **Standard-Erinnerungen
pro Kalender** festlegen – nützlich etwa für abonnierte oder externe Kalender,
deren Einträge ohne Alarm ankommen. Wo ein Eintrag gilt, wählst du selbst, und
das entscheidet, ob er zusätzlich zu den eigenen Erinnerungen eines Termins
feuert oder für sie einspringt (siehe unten). Unter **Einstellungen → Kalender**
wählst du einen Kalender und legst dort seine Standard-Erinnerungen fest.

Jede Standard-Erinnerung sagt außerdem, wo sie gilt. **Nur in Aperio** ist die
Einstellung, mit der jeder Eintrag beginnt: Aperio erinnert selbst, in den
Termin wird nichts geschrieben – genau so behandelt die iOS-Kalender-App ihre
eigenen „Standardhinweise". **Neuen Terminen angehängt** schreibt diesen Eintrag
stattdessen in jeden Termin, den du in diesem Kalender anlegst und ohne eigene
Erinnerungen lässt, als dessen eigene Erinnerung. Erst dadurch erinnern auch
andere Apps, die denselben Kalender lesen – die iOS-Kalender-App oder ein
Sprachassistent, der deinen iCloud-Kalender vorliest. Hineingeschrieben wird er
nur in Termine, die du *nach* dem Umschalten anlegst; ein Termin mit eigenen
Erinnerungen oder bewusst ohne behält diese Wahl, und ein Termin ohne eigene
Erinnerungen bekommt den Eintrag in Aperio weiterhin. Exchange- und
Outlook-Kalender speichern eine einzige Erinnerung „Vor Beginn" oder „Zu
Beginn"; dort wird nur der erste solche Eintrag angehängt, eine feste Uhrzeit
kommt in diesen Terminen nicht an. Hängst du einen Eintrag an, der so nicht
ankäme – einen zweiten „Vor Beginn“, einen „Nach Beginn“ oder einen ab dem
Ende –, fragt Aperio vorher, ob er trotzdem so eingestellt werden soll.

Ein angehängter Eintrag ist beim Speichern keine Überraschung. Legst du in so
einem Kalender einen Termin an, zeigt der Editor diese Zeilen bereits an,
markiert als **An diesem Termin**: Es sind ganz normale Erinnerungszeilen, du
kannst den Vorlauf ändern, eine weitere hinzufügen oder sie wieder entfernen –
und was stehen bleibt, bekommt der Termin. Alle Zeilen zu entfernen ist eine
Entscheidung wie jede andere; es rutscht danach kein Standard nach. Einträge,
die **nur in Aperio** gelten, stehen dort nicht: Sie gehören nicht zum Termin,
sondern klingeln zusätzlich zu dem, was er trägt – und dafür ist die
Einstellungsseite des Kalenders da.

Eine Standard-Erinnerung kann ein Vorlauf sein („Vor Beginn"), genau zum
Beginn kommen („Zu Beginn"), nach dem Beginn (wo der Kalender das speichert,
oder **Nur in Aperio**) oder ein fester Zeitpunkt sein. Ein
Geburtstagskalender wählt wie ein ganztägiger Termin einen Tag und eine
Uhrzeit. „Beim nächsten App-Start" fehlt hier mit Absicht: Diese Art wird nur
ausgelöst, wenn sie am Eintrag selbst gesetzt ist – als Kalender-Standard wäre
sie eine Einstellung, die sich speichern lässt und dann stumm bleibt.

### Apple Kalender und sein Standardhinweis

Ein iCloud-Konto hat einen eigenen Standardhinweis (iPhone: **Einstellungen →
Apps → Kalender → Standardhinweise**). Das iPhone legt ihn zu jedem Termin
dazu, der nichts anderes sagt. Termine, die es selbst anlegt, sagen es mit
einem stummen Hinweis, der nie klingelt; ein Termin, der ohne ihn von woanders
kommt, bekommt den Standard zusätzlich zu seinen eigenen Hinweisen.

Aperio schreibt diesen stummen Hinweis in jeden Termin, den es bei iCloud
speichert: in einen neuen und in jeden, den du speicherst. Das iPhone zeigt
dann genau die Erinnerungen, die der Termin in Aperio hat, und legt keine
eigene dazu; ein Termin ohne Erinnerung hat also auch am iPhone keinen Hinweis.
Soll dich das iPhone oder ein Sprachassistent, der den Kalender vorliest,
erinnern, gib dem Termin eine Erinnerung oder stell eine Standard-Erinnerung
des Kalenders auf **Neuen Terminen angehängt**. Ein Eintrag **Nur in Aperio**
bleibt in Aperio.

Ein Termin, der vor dieser Version gespeichert wurde, zeigt am iPhone vielleicht
noch den Standard neben seinem eigenen Hinweis, und ein am iPhone angelegter
und in Aperio bearbeiteter Termin vielleicht einen zusätzlichen Hinweis „Zum
Ereigniszeitpunkt". Einmal in Aperio speichern behebt das. Aperio schreibt den
stummen Hinweis nur bei iCloud: Ein iPhone an einem anderen CalDAV-Server legt
seinen Standard zu Terminen aus Aperio dazu, stell dort **Standardhinweise** auf
*Ohne*.

Hat Apple seinen Standard als Hinweis in einen Termin geschrieben, markiert es
diesen Hinweis als seinen eigenen. Aperio erhält diese Markierung: Bearbeitest
du einen am iPhone angelegten Termin – Titel, Uhrzeit, was auch immer –, bleibt
der Hinweis unangetastet, Markierung inklusive. Er bleibt Apples Standard und
wird nicht zu einem Hinweis, den du scheinbar selbst gesetzt hast. Änderst du
die Erinnerung hier, legst eine daneben oder nimmst sie weg, verschwindet die
Markierung: Dann ist es deine Entscheidung.

Apples „1 Woche vorher“ erscheint als **Vor Beginn**, 7 Tage. Einen Hinweis,
den Aperio nicht lesen kann – einen in einer Form, die kein Kalenderstandard
kennt –, zeigt Aperio nicht an, und beim Speichern geht er unverändert an den
Server zurück. Einen, den die App anders schreiben müsste, überlässt sie ebenfalls dem
Server und verzichtet auf die Markierung, statt zu raten.

### Ganztägige Termine und Geburtstage

Ein ganztägiger Termin hat keinen Beginn, von dem aus Minuten zählen. Seine
Erinnerung ist darum ein **Tag** und eine **Uhrzeit**. Im Feld **Typ** wählst
du **Am Tag selbst**, **Tage vorher** oder **Tage danach** (bei den beiden
letzten mit **Anzahl Tage**). Im Feld **Uhrzeit** wählst du **Zur
Tagesstart-Uhrzeit** oder **Zu einer eigenen Uhrzeit** und trägst sie unter
**Eigene Uhrzeit** ein. Die Tagesstart-Uhrzeit ist die des
**Tageswechsel-Auslösers** (**Einstellungen → Aufgaben**; standardmäßig und bei
„Nur beim App-Start“ 00:00), also dieselbe wie die deiner Tages-Erinnerungen.
00:00 als eigene Uhrzeit gilt als Tagesstart-Uhrzeit. Eine neue Zeile beginnt
mit „Am Tag selbst“ zur Tagesstart-Uhrzeit.

So schreibt auch das iPhone seine Hinweise für ganztägige Termine, und so
klingeln sie: „Am Tag des Ereignisses (9:00)“ steht als „Am Tag selbst“ um
09:00, „1 Tag vorher (9:00)“ als „Tage vorher“, 1 Tag, um 09:00. Eine Uhrzeit
am Tag selbst und „Tage danach“ liegen nach Mitternacht des Termins; es gibt
sie, wie „Nach Beginn“, nur wo sie ankommen.

Eine Standard-Erinnerung des Kalenders gilt für Termine mit Uhrzeit und für
ganztägige zugleich. An einem ganztägigen Termin zählt sie darum in ganzen
**Tagen**, zur Tagesstart-Uhrzeit: „15 Minuten vorher“ klingelt am Tag selbst,
nicht am Vorabend, „1 Woche vorher“ sieben Tage früher. Legst du in so einem
Kalender einen ganztägigen Termin an, steht ein angehängter Standard schon in
dieser Form im Editor.

Die automatisch erzeugten **Geburtstagskalender** haben nur ganztägige Termine,
und ihre Standard-Erinnerungen sind deren einzige. Sie sind darum ein Tag und
eine Uhrzeit wie die Erinnerungen an einem ganztägigen Termin und klingeln
genau so, wie sie eingestellt sind, ohne Runden. Ohne eigene Einstellung
erinnern sie **am Tag selbst** zur Tagesstart-Uhrzeit, ohne dass du etwas
einrichten musst. Ein Geburtstagskalender existiert, weil du erinnert werden willst, also
ist er von Anfang an eingeschaltet.

Unter **Einstellungen → Kalender** (auf dem Handy über **Erinnerungen** in der
Kalenderliste) änderst du das, mit Tag und Uhrzeit wie an einem ganztägigen
Termin: etwa „Tage vorher“, 7 Tage, um 09:00, mehrere Erinnerungen, oder alle
entfernen — eine geleerte Liste bleibt leer und der Kalender schweigt.

### Abgesagte Termine

Abgesagte Termine (z. B. eine von der Organisatorin zurückgezogene
Besprechungsserie) lösen **nie** Erinnerungen aus – unabhängig von jeder
Einstellung. Sichtbar bleiben sie standardmäßig im Kalender (wie in Outlook);
unter **Einstellungen → Allgemein** kannst du sie über **Abgesagte Termine
anzeigen** ausblenden. Wird ein abgesagter Termin angezeigt, ist er gedimmt und
sein Titel durchgestrichen, und Screenreader kündigen ihn mit einem
nachgestellten „abgesagt“ an. Löschst du eine einzelne Wiederholung eines
Serientermins, verschwindet diese Wiederholung vollständig – sie bleibt nicht
als abgesagte Zeile stehen. Verschiebst du einen abgesagten Termin in einen
anderen Kalender, kopierst oder duplizierst du ihn, steht der neue dort als
normaler Termin, als fände er statt, und erinnert dich wieder; Aperio fragt
vorher.

## Erinnerungen, die nur du bekommst

Jede Erinnerung, die du an einem Termin setzt, sagt in derselben Zeile, wo sie
gilt. **An diesem Termin** ist das, was eine Erinnerung immer war: Aperio
schreibt sie in den Termin, der Kalender speichert sie, und jede andere App, die
diesen Kalender liest, erinnert ebenfalls – die Kalender-App deines Telefons,
ein Sprachassistent, der dein Konto vorliest, und jeder, mit dem du den Kalender
teilst. Exchange- und Outlook-Kalender speichern eine einzige Erinnerung „Vor
Beginn" oder „Zu Beginn" pro Termin; dort überlebt nur die erste angehängte, eine
zweite oder eine zu fester Uhrzeit setzt du besser auf **Nur in Aperio**. Hängst
du dort doch eine zweite an, fragt Aperio beim Speichern („Trotzdem
speichern?“), ebenso beim Verschieben oder Kopieren eines Termins in einen
solchen Kalender.

**Nur in Aperio** behält sie hier. Der Termin auf dem Server bleibt unberührt,
niemand, der den Kalender mitliest, sieht sie, und keine andere App sagt sie an
– deine eigenen Geräte aber schon: Die Erinnerung reist über Aperios Sync wie
deine Einstellungen und klingelt auf dem Handy genauso wie am Desktop. Das ist
die Wahl für „jetzt losgehen" in einem geteilten Arbeitskalender oder für einen
persönlichen Hinweis an einem Termin, den Kollegen lesen können.

Die Wahl erscheint nur dort, wo sie einen Unterschied macht. Ein lokaler
Kalender hat niemanden sonst, dem er etwas mitteilen könnte; seine Erinnerungen
gehören ohnehin Aperio, und es gibt dort keine Wahl.

Beim Kalender deines Telefons (das Konto **Dieses Gerät**) ist es umgekehrt:
Seine Hinweise gehören der Kalender-App des Telefons. Aperio schreibt dort
Termine, zeigt und schreibt aber ihre Hinweise nicht und klingelt für diese
Termine auch nicht, nicht einmal mit einer Standard-Erinnerung des Kalenders.
Ein Hinweis, den du in der Kalender-App des Telefons setzt, bleibt und klingelt
dort. Deshalb zeigt der Editor von Aperio für so einen Termin statt der
Erinnerungen nur einen Hinweis darauf, ebenso die Einstellungen des Kalenders.

Termin-Kennungen gehören dem Kalender und ändern sich hinter Aperios Rücken: Ein
erneuter Abgleich kann neue vergeben, manche Anbieter tun es nach jeder
Bearbeitung. Eine private Erinnerung merkt sich Namen und Beginn des Termins, an
dem sie gesetzt wurde, und findet ihn darüber wieder – und Aperio hält sich diese
Notiz aktuell, solange es den Termin sehen kann, sodass auch ein Umbenennen oder
Verschieben sie nicht verliert. Nur wenn zwei Termine desselben Kalenders in
Namen und Beginn übereinstimmen, lässt Aperio die Erinnerung lieber stehen, statt
zu raten, und du kannst sie neu setzen.

## Benachrichtigungstöne

Du kannst festlegen, welchen Ton eine Erinnerung abspielt – auf mehreren
Ebenen, wobei jede die darüberliegende überschreibt:

1. **Globaler Standard** – Einstellungen → Kalender → *Benachrichtigungstöne*.
2. **Pro Kalender / pro Aufgabenliste** – im selben Einstellungsbereich, in
   der jeweiligen Kalender- bzw. Listenzeile.
3. **Pro Termin / pro Aufgabe** – im Termin- bzw. Aufgabendialog (beim
   Bearbeiten eines bestehenden Eintrags).
4. **Pro Erinnerung** – direkt an einer einzelnen Erinnerungszeile.

Jede Ebene bietet dieselben Optionen:

- **Systemstandard** – der Benachrichtigungston deines Betriebssystems. Unter
  Windows ist das der Standard-Benachrichtigungston von Windows. Unter macOS
  spielt Aperio bei Systemstandard vorerst keinen Ton; wähle dort einen
  eigenen Ton, wenn du einen brauchst.
- **Kein Ton** – eine rein visuelle Benachrichtigung, ohne Ton.
- **Eigener Ton** – importiere eine eigene Audiodatei (`.mp3`, `.ogg`,
  `.wav`, `.m4a`, `.aac`, `.flac`, bis 5 MB). Mit **Testen** hörst du sie
  probeweise, mit **Entfernen** löschst du einen importierten Ton.

Alles unterhalb der globalen Ebene bietet zusätzlich **Standard verwenden**
– das bedeutet „die darüberliegende Ebene erben". Importierte Töne und deine
Auswahl werden mit deinen anderen Geräten synchronisiert (die Audiodatei
reist mit der Einstellung), sodass eine Erinnerung überall gleich klingt.

> **Lautstärke:** Aperio hat bewusst keinen eigenen Lautstärkeregler – nutze
> den App-Lautstärkemixer deines Betriebssystems (Windows und macOS haben
> beide einen).

## Einstellungen für Benachrichtigungen

Die Einstellungen am Desktop haben keine eigene Seite für Benachrichtigungen.
Den Ton stellst du ein, wie oben unter *Benachrichtigungstöne* beschrieben.
Windows fragt nach keiner Berechtigung: Ob es die Erinnerungen von Aperio
anzeigt, hängt am Startmenü-Eintrag, siehe *Benachrichtigungen unter Windows*
oben. Die Berechtigung am Handy beschreibt die
[Mobile App](/de/guides/mobile/).

> **Screenreader-Hinweis:** Eine Erinnerung kommt nur als Mitteilung deines
> Betriebssystems, und dein Screenreader liest sie wie jede andere Mitteilung
> vor. Das Fenster von Aperio sagt sie nicht noch einmal an, und Knöpfe hat die
> Mitteilung noch keine. Was ansteht, zeigt die Erinnerungs-Übersicht
> (`Strg+Umschalt+R`); **Eingabe** öffnet die gewählte Erinnerung.

## Im Hintergrund laufen (Infobereich)

Damit Erinnerungen auch dann feuern, wenn du das Fenster nicht offen hast,
kann Aperio in den **Infobereich** (System Tray) ausgeblendet werden, statt
sich zu beenden. Unter **Einstellungen → Allgemein**:

- **Beim Schließen in den Infobereich minimieren** – der Schließen-Knopf
  blendet Aperio aus, statt zu beenden.
- **Beim Minimieren in den Infobereich** – der Minimieren-Knopf legt das
  Fenster in den Infobereich statt in die Taskleiste.

Ein Klick auf das Infobereich-Symbol holt das Fenster zurück; über dessen
Menü kannst du Aperio wirklich beenden. Beide Optionen sind standardmäßig
aus. Hat dein System keinen Infobereich (z. B. GNOME ohne
AppIndicator-Erweiterung), sind die Schalter deaktiviert und das Fenster
verhält sich normal.

## Bei der Anmeldung starten

Damit Erinnerungen auch nach einem Neustart wieder ausgelöst werden, ohne dass
du Aperio von Hand öffnest, kannst du unter **Einstellungen → Allgemein →
Systemstart** die Option **„Aperio bei der Anmeldung starten"** aktivieren.
Aperio startet dann automatisch, sobald du dich an diesem Computer anmeldest.
Eine zweite Option, **„Minimiert im Infobereich starten"** (standardmäßig an,
sofern ein Infobereich vorhanden ist), steuert, ob der Autostart ein Fenster
öffnet oder direkt im Infobereich startet — ein Klick auf das Symbol holt es
hervor. Die Einstellungen gelten nur für dieses Gerät; durch Entfernen des
Häkchens wird der Autostart wieder abgeschaltet.

## Zusammenfassung

Du kannst Erinnerungen anlegen, wählen, wo sie gelten, ihre Töne einstellen und
aus einer Mitteilung öffnen, worum es geht. Weiter geht es mit der Suche.
