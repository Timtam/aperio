---
title: "09 – Synchronisation"
---

Konten wie Google oder iCloud werden direkt mit dem jeweiligen Anbieter
abgeglichen. **Lokale** Kalender und Aufgabenlisten kannst du zusätzlich
über deinen **eigenen Speicher** zwischen mehreren Geräten synchronisieren.
Darum geht es in diesem Kapitel.

## Wie die Synchronisation funktioniert

Aperio legt deine lokalen Daten als Änderungsprotokoll ab und gleicht sie
über einen Speicherort ab, den **du** bestimmst – zum Beispiel WebDAV,
Dropbox, die Drive-Ablage deines Google-Kontos oder einen anderen Ordner,
der zwischen deinen Geräten geteilt wird. Es gibt keinen Aperio-Server; deine Daten bleiben bei dir.

## Synchronisation einrichten

Ein Speicherort ist in Aperio ein **Konto** wie jedes andere: Du legst ihn
unter **Einstellungen → Konten** an, und in der Synchronisation wählst du
nur noch aus, welches deiner Konten den Datensatz hält.

1. Öffne die **Einstellungen** und gehe zu **Konten**.
2. Lege ein Konto für deinen Speicherort an (z. B. WebDAV, SFTP, FTPS oder
   Dropbox) und gib Adresse und Zugangsdaten an. Zwei Einträge brauchen kein
   eigenes Konto: **ein Ordner auf diesem Gerät** gehört zu Aperio selbst,
   und **Google Drive** reitet auf einem Google-Konto, das du vielleicht
   schon für deine Kalender hast. Für beide überspringst du diesen Schritt
   und wählst sie im nächsten.
   Felder, die einen **Pfad auf diesem Gerät** meinen – der Ordner des
   lokalen Speichers, die SSH-Schlüsseldatei für SFTP –, haben am Desktop
   einen Knopf **Durchsuchen …** neben dem Eingabefeld. Tippen bleibt
   gleichwertig: der Knopf ist die Bequemlichkeit, das Feld der Weg. Brichst
   du die Auswahl ab, bleibt stehen, was im Feld stand. Auf dem Handy gibt es
   den Knopf nicht, weil es dort keinen Systemdialog gibt, der einen Pfad
   zurückgibt.

3. Wechsle auf **Synchronisation**. Unter **Synchronisationsziel** stehen
   genau die Konten, die einen Datensatz halten können.
4. Wähle das gewünschte Konto in der Liste und aktiviere
   **Über … synchronisieren**. Aperio prüft die Verbindung, bevor die Wahl
   gespeichert wird – schlägt sie fehl, bleibt alles wie vorher. Liegt dort
   schon ein Datensatz anderer Geräte, fragt Aperio vorher: Dieses Gerät führt
   seine Daten beim nächsten Abgleich mit ihm zusammen, und die anderen Geräte
   bekommen sie auch. Ist der Datensatz dort verschlüsselt und kennt dieses
   Gerät seine Passphrase noch nicht, erscheint beim Konto ein Feld dafür.
5. Richte denselben Speicher auf deinem zweiten Gerät ein. Beide Geräte
   teilen sich nun denselben Stand.

Beim **allerersten Start** fragt der Einrichtungsassistent den Speicherort
direkt ab. Ist dort schon ein Datensatz, fragt Aperio vor dem Beitreten, ob
dieses Gerät ihn übernehmen soll, und nennt dazu seinen Stand und die Geräte,
die ihn schon nutzen; an einem leeren Ziel legt es einen neuen an. Im Feld
**Passphrase des Datensatzes** gibst du die Passphrase eines verschlüsselten
Datensatzes ein. Liegt dort noch keiner, wird der neue mit ihr verschlüsselt;
bleibt das Feld leer, wird er es nicht. Speicher, bei denen du dich im Browser
anmeldest, etwa Dropbox oder Google Drive, brauchen erst ein Konto: Überspringe
den Schritt, füge das Konto in den Einstellungen unter **Konten** hinzu und wähle
es danach dort unter **Synchronisation** aus.

Kann Aperio nach einem Neustart über das gewählte Konto nicht
synchronisieren – gesperrter Schlüsselbund, fehlende Zugangsdaten, ein auf
diesem Gerät nicht bestätigter Server-Fingerabdruck oder ein fehlendes
Plugin –, sagt das Synchronisationsziel das bei diesem Konto und bietet
**… erneut versuchen** an. Der Versuch nennt den tatsächlichen Grund und
bietet die Reparatur an, wo sie in einer Bestätigung besteht. **Trennen**
bleibt ebenfalls erreichbar.

Protokolle, die einen Server über seinen Schlüssel identifizieren – SFTP
etwa –, lassen dich dessen Fingerabdruck beim ersten Mal bestätigen und
lehnen danach alles ab, was nicht dazu passt. Zeigt der Server einen anderen
Schlüssel als den bestätigten, synchronisiert Aperio nicht und sagt das.
**… erneut versuchen** führt dann zur Frage mit dem alten und dem neuen
Fingerabdruck. Nimm den neuen nur an, wenn du weißt, warum er gewechselt
hat, etwa nach einer Neuinstallation des Servers. Der bestätigte
Fingerabdruck steht beim Konto, daneben **Pin verwerfen**: Danach fragt die
nächste Verbindung wie beim ersten Mal. Der Pin gehört allein diesem Gerät
und wird nirgendwohin übertragen.

Welches Konto ein Gerät verwendet, ist eine **gerätelokale** Entscheidung:
Die Konten selbst wandern zwischen deinen Geräten, die Wahl des Ziels nicht.
So kann ein Laptop über das Internet und ein Rechner über eine Freigabe im
selben Netz auf denselben Datensatz zugreifen.

## Abgleich und Konflikte

- Der Abgleich passiert automatisch im Hintergrund und bei Programmstart, im
  Aktualisierungs-Intervall (siehe unten).
- Du kannst einen Abgleich auch **manuell** anstoßen.
- Bearbeiten zwei Geräte denselben Eintrag, erkennt Aperio den **Konflikt**
  und löst ihn nachvollziehbar auf bzw. fragt nach, welche Fassung gelten
  soll.
- Unterscheidet sich bei einem Termin die Zeitzone, zeigt der Konfliktdialog
  zwei Felder, **Zeitzone Beginn** und **Zeitzone Ende**, und auf jeder
  Seite steht die Stadt, etwa „Berlin“ oder „New York“. Wähle für beide
  dieselbe Seite, oder entscheide den ganzen Termin auf einmal mit **Alle
  meine Versionen behalten** oder **Alle anderen Versionen nehmen**. Zwei
  Schreibweisen derselben Zone (etwa UTC und keine Zone) gelten nicht als
  Konflikt.
- **Einstellungen** wandern ebenfalls mit, und zwar im laufenden Betrieb:
  Änderst du eine Aufgaben-Einstellung am Handy, übernimmt das offene
  Desktop-Fenster sie beim nächsten Abgleich, ohne Neustart. Steht die
  Einstellungsseite gerade offen, wird die Änderung angesagt.

## Wie oft Aperio aktualisiert

Eine Einstellung bestimmt, wie oft Aperio, solange es geöffnet ist, all das
tut: **Einstellungen → Allgemein → Aktualisierungs-Intervall** (1, 5, 15, 30,
60 oder 240 Minuten; Standard 5). In diesem Abstand

- holt Aperio Kalender, Aufgabenlisten und Kontakte aus deinen Konten neu
  (große Nur-Lese-Verzeichnisse wie ein Firmen-Adressbuch nur, wenn du sie
  unter **Einstellungen → Kontakte** einschaltest),
- gleicht es sich mit deinen anderen Geräten ab, wenn die Synchronisation
  eingerichtet ist,
- und richten sich die Erinnerungen nach dem, was es dabei findet: Ein Termin,
  den ein Kollege eingetragen hat, erinnert rechtzeitig, ohne dass du den
  Kalender öffnest.

Das gilt mit und ohne Synchronisation, und du kannst es in beiden Fällen
einstellen. Der Wert reist mit: Stellst du ihn auf einem Gerät ein, nutzen ihn
auch die anderen. Die Bereiche **Synchronisation** und **Kontakte** sagen je,
wo er steht, und haben einen Knopf, der dorthin führt.

Am Handy geschieht das, solange Aperio geöffnet ist. Ist die
Hintergrund-Synchronisation an, weckt das Handy Aperio auch bei geschlossener
App ab und zu; es wünscht sich das Aktualisierungs-Intervall, mindestens 15
Minuten, und das System entscheidet, wann.

Ein kurzes Intervall hält alles aktuell und fragt deine Anbieter öfter. Nutzt
du Aperio auf vielen Geräten, sind 10 bis 15 Minuten eine gute Wahl.

## Ein neues Gerät, und Nachholen

Von Zeit zu Zeit fasst ein Gerät das Änderungsprotokoll zu einem
**Schnappschuss** zusammen, damit ein neues Gerät nicht Monate an Änderungen
nachspielen muss. Ein neues Gerät übernimmt diesen Schnappschuss und danach
jede Änderung seitdem — auch solche, die ein anderes Gerät in einer Sitzung
geschrieben hat, die schon vor dem Schnappschuss begann. Eine Änderung, die ein
Gerät offline gemacht und erst später hochgeladen hat, kommt ebenfalls bei den
anderen an.

Nach dem Update, das dies mitbringt, **holt jedes Gerät einmal nach**: Es geht
alle noch aufbewahrten Änderungen durch, seine eigenen eingeschlossen.
Verpasste Änderungen kommen an, und anderswo Gelöschtes verschwindet meist. Eine
Änderung zählt nur, wo sie neuer ist als das, was das Gerät schon hat, und es
wird kein Konflikt gemeldet. Nur wo das Gerät nicht weiß, wann ein Eintrag
zuletzt geändert wurde — eine Einstellung, eine Liste, ein Kalender oder eine
Farbe, seit einer älteren Version unverändert, oder eine inzwischen gelöschte
Aufgabe oder ein gelöschter Termin —, kann einmal eine ältere Änderung
gewinnen: Etwas wirkt dann zurückgesetzt, oder Gelöschtes kommt wieder. Stelle
es neu ein, oder lösche es noch einmal.
Diese eine Runde kann etwas länger dauern. Was es nur auf diesem Gerät gibt,
wird nicht entfernt.

Aperio bewahrt die Änderungsprotokolle mindestens zwei Wochen auf und löscht
keines, solange ein Gerät darüber noch nachholen muss. Wenn du von Hand
kompaktierst, nennt es die Geräte, auf die es wartet. Sobald ein Gerät mit
dieser Version synchronisiert hat, werden Geräte mit einer älteren Version um ein
Update gebeten, bevor sie wieder synchronisieren.

Dieselbe Regel gilt jeden Tag: Eine Änderung, die spät ankommt, etwa offline
geschrieben, gewinnt nicht gegen eine neuere. Das Löschen eines Eintrags
gewinnt gegen eine gleichzeitige Bearbeitung auf einem anderen Gerät, damit
beide Geräte gleich bleiben.

## Deine Geräte

Jedes Gerät, das sich mit deinem Datensatz verbindet, trägt sich dort ein. Unter
**Einstellungen → Synchronisation → Geräte** siehst du die Liste und kannst sie
in Ordnung halten.

**Gerätename.** Trag hier ein, wie dieses Gerät auf deinen anderen Geräten heißen
soll – „Arbeitsrechner", „Telefon". Ohne Namen steht dort nur eine lange
Zeichenkette, die niemandem sagt, welches Gerät gemeint ist. Aperio schlägt den
Namen vor, den dein Rechner bzw. Telefon ohnehin trägt; gespeichert wird er erst,
wenn du auf **Gerätenamen speichern** gehst. Der Name gilt nur für dieses Gerät
und erreicht die anderen beim nächsten Abgleich.

**Zuletzt gesehen.** Jede Zeile sagt, wann das Gerät zuletzt einen Abgleich
abgeschlossen hat. Bei Geräten, die sich noch nie mit einer Version gemeldet
haben, die das festhält, steht „unbekannt" – nie ein erfundenes Datum.

**Geräte entfernen.** Nach ein paar Neuinstallationen oder Testgeräten stehen
Einträge in der Liste, hinter denen kein Gerät mehr steckt. Die kannst du
entfernen. Was dabei passiert – und was nicht:

- Es werden **keine Daten gelöscht**. Nur der Eintrag verschwindet, der dieses
  Gerät als Teilnehmer führt.
- Alte Einträge kosten tatsächlich etwas: Aperio hebt beim Aufräumen alte
  Protokolldateien so lange auf, bis **jedes** eingetragene Gerät sie gelesen
  hat. Ein Eintrag, hinter dem nichts mehr steckt, hält sie damit für immer.
- Du kannst dich nicht ernsthaft vertun. Läuft das Gerät noch, trägt es sich beim
  nächsten Abgleich einfach wieder ein.
- Das Gerät, an dem du gerade sitzt, lässt sich nicht entfernen – es würde sich
  sofort wieder eintragen. Wenn du dieses Gerät aus der Synchronisation nehmen
  willst, ist **Trennen** der richtige Weg.

## Ende-zu-Ende-Verschlüsselung & Zugangsdaten

In den Synchronisations-Einstellungen kannst du **Ende-zu-Ende-Verschlüsselung**
mit einer Passphrase aktivieren. Der Speicher sieht dann nur noch verschlüsselte
Daten – die Passphrase verlässt nie dein Gerät, und ohne sie lassen sich die
Daten nicht wiederherstellen (bewahre sie also sicher auf). Leerzeichen am
Anfang und am Ende zählen nicht.

Ist die Verschlüsselung aktiv, werden zusätzlich die **Zugangsdaten deiner
Konten** (Passwörter, Tokens) verschlüsselt mitsynchronisiert. So funktionieren
deine Konten auf jedem Gerät, **ohne** dass du die Zugangsdaten erneut eingeben
musst. Das gilt auch für Konten, die du **vor** dem Aktivieren der
Verschlüsselung angelegt hast – deren Zugangsdaten werden beim Einschalten
automatisch nachgezogen. **Ohne** Verschlüsselung bleiben Zugangsdaten ausschließlich lokal auf
dem jeweiligen Gerät. Schaltest du die Verschlüsselung wieder ab, werden sie aus
dem Sync-Speicher entfernt und nur noch lokal aufbewahrt.

> **Hinweis:** Externe Konten (Google, iCloud, Outlook, Vikunja, Todoist)
> brauchen diese Einrichtung **nicht** – sie synchronisieren über ihren
> eigenen Dienst. Die Synchronisation hier betrifft nur deine **lokalen**
> Kalender und Listen.

> **Screenreader-Hinweis:** Der Status des letzten Abgleichs (Zeitpunkt,
> Erfolg oder Fehler) steht in den Synchronisations-Einstellungen und wird
> bei Änderungen über eine Live-Region angesagt. Konfliktdialoge sind als
> Dialog ausgezeichnet und mit der Tastatur vollständig bedienbar.

## Zusammenfassung

Du kannst deine lokalen Daten über deinen eigenen Speicher zwischen Geräten
synchronisieren und weißt, wie Konflikte behandelt werden. Zum Abschluss
sehen wir uns die Tastaturkürzel an.
