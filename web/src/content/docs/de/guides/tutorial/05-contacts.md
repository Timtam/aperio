---
title: "05 – Kontakte"
---

In diesem Kapitel richtest du dein Adressbuch ein, lernst, wie eine
Telefonnummer sagt, welches Telefon sie ist, und siehst, woher die Geburtstage
kommen.

Aperio führt Kontakte neben deinen Kalendern und Aufgabenlisten, aus denselben
Konten, die du in [Kapitel 02](/de/guides/tutorial/02-connecting-accounts/)
verbunden hast: Ein iCloud- oder Nextcloud-Konto bringt seine
CardDAV-Adressbücher mit, ein Google- oder Microsoft-Konto seine Kontakte, ein
Exchange-Konto deine eigenen plus das Firmenverzeichnis – und es gibt ein
**lokales Adressbuch**, das gar kein Konto braucht.

Aus den Kontakten schöpft die Teilnehmerauswahl, wenn du jemanden zu einem
Termin einlädst ([Kapitel 03](/de/guides/tutorial/03-events/)), und aus ihnen
entstehen die **Geburtstagskalender**.

## Der Überblick

Öffne **Kontakte** in der Seitenleiste (am Telefon: den Reiter **Kontakte**).
Die Liste ist nach Adressbuch gruppiert, die Anzahl der Einträge steht in der
Gruppenüberschrift.

- `Eingabe` öffnet den ausgewählten Kontakt zum Bearbeiten.
- `Einfügen` legt einen neuen an.
- `Entfernen` löscht den ausgewählten Kontakt (mit Rückfrage).
- Die Kontextmenü-Taste oder `Umschalt+F10` öffnet sein Menü.
- Die **Suche** greift in deine eigenen Adressbücher *und* in verbundene
  Verzeichnisse wie die Globale Adressliste – auch auf Personen, die in keinem
  deiner Bücher stehen.

Am Telefon sind die Adressbücher **standardmäßig zugeklappt**: Du bekommst eine
kurze Liste von Buch-Überschriften und klappst nur das auf, das du brauchst –
so begräbt ein Firmenverzeichnis mit tausenden Einträgen nicht dein
persönliches Buch. Jede Kontaktzeile trägt **Bearbeiten** und **Löschen** als
Aktionen an der Zeile selbst.

Ein Verzeichnis steht erst in der Liste, wenn du es anwählst: am Desktop in der
Seitenleiste, am Telefon unter den Adressbüchern. Jedes Gerät merkt sich das für
sich. Die Suche findet darin auch ohne das.

> **Nur-Lese-Bücher.** Verzeichnisse – die Globale Adressliste, Google
> Directory und „Weitere Kontakte", Microsofts „Vorgeschlagene Personen" – sind
> ihrer Natur nach nur lesbar. Ihre Einträge öffnen sich in einem reinen
> Ansichts-Editor: Du kannst jedes Feld lesen, aber Speichern und Löschen sind
> nicht da.

## Was in einem Kontakt steht

- **Anzeigename** (erforderlich), Vorname, Nachname, dazu ein **Titel vor dem
  Namen** („Prof. Dr.") und ein **Namenszusatz dahinter** („jun.") – dieselben
  Präfix-/Suffix-Felder, die Apples Kontakte bieten. Der Anzeigename **schlägt
  sich selbst vor** – aus Titel, Vorname, Nachname und Zusatz (oder der
  Organisation, wenn kein Name gesetzt ist) – und folgt den Feldern, bis du
  ihn selbst änderst; ab dann gilt deine eigene Schreibweise.
- **Organisation**, **Position** und **Abteilung**.
- **E-Mail-Adressen**, **Telefonnummern** und **Webseiten** – beliebig viele,
  jede mit einer eigenen Bezeichnung (siehe unten).
- **Postanschriften** – Straße, PLZ, Ort, Region, Land, jede mit einer
  Bezeichnung: Privat, Dienstlich, Sonstige oder ein eigenes Wort.
- **Geburtstag** und **Jahrestag**.
- **Notizen**.
- Ein **Foto**, das du aus einer Datei setzen kannst (am Telefon aus der
  Fotomediathek) und wieder entfernen. Es ändert sich erst, wenn du den Kontakt
  speicherst; *Abbrechen* lässt das alte stehen.

Ein Kontakt kann auch eine **Verteilerliste** sein: Setze den Haken bei *Dies
ist eine Verteilerliste (Gruppe)*, und die Personenfelder weichen einem
Mitglieder-Editor – ein Mitglied pro Zeile, entweder
`Name <adresse@example.com>` oder eine nackte E-Mail-Adresse. Fehlt einer neuen
Zeile die Adresse, speichert Aperio nicht und nennt sie dir. Organisation und
Notizen hat auch eine Verteilerliste, ein Foto nicht.

Hat jemand anderes den Kontakt geändert, während du ihn offen hattest, oder du
selbst auf einem anderen Gerät, bleibt beides erhalten: deine neue Nummer und
die neue Anschrift von dort. Nur wo beide dasselbe geändert haben, etwa beide
die E-Mail-Adressen, speichert Aperio nichts und sagt es dir. Bei Microsoft 365
gilt das noch nicht; dort bleibt, was zuletzt gespeichert wurde.

## Bezeichnungen: welche Nummer ist welche

Eine E-Mail-Adresse, eine Telefonnummer oder eine Webseite ist nie nur der
Wert. Jede steht in ihrer eigenen Zeile, und davor steht eine **Bezeichnung**:

**Privat · Dienstlich · Mobil · Fax · Sonstige · Ohne Bezeichnung · Eigene …**

Wählst du **Eigene …**, erscheint ein Textfeld – dann heißt eine Nummer eben
*Ferienhaus* oder *Empfang*, wenn sie das ist.

Am Desktop ist die Bezeichnung eine Auswahlliste oben in der Zeile. Am Telefon
ist sie ein **Knopf**, der die Auswahl in einem Dialog öffnet; der Knopf sagt
selbst, was gewählt ist – du hörst „Telefonnummer 2, Bezeichnung: Mobil", ohne
irgendetwas zu öffnen.

Eine Zeile fügst du mit **Telefonnummer hinzufügen** an (bzw. *E-Mail-Adresse
hinzufügen* / *Webseite hinzufügen*), entfernst sie mit dem Knopf **Entfernen**
am Ende ihrer Zeile.

> **Hinweis für Screenreader:** Jede Zeile ist eine kleine Gruppe für sich:
> Bezeichnungs-Knopf bzw. -Auswahl, dann der Wert, dann Entfernen. Die
> Bezeichnung kommt immer vor dem Wert – wanderst du durch einen Kontakt mit
> vier Nummern, hörst du zuerst, welche es ist, und erst dann die Ziffern. Die
> Zeilennummer steckt im Namen jedes Bedienelements („Telefonnummer 2
> entfernen"), du weißt also jederzeit, wo du bist.

### Was die Anbieter aus einer Bezeichnung machen

Jedes System legt eine Telefonnummer unter irgendeiner Art von Bezeichnung ab,
aber sie sind sich nicht einig, wie. Aperio speichert dein Wort, und jedes
Konto übersetzt es beim Hinausschreiben:

- **CardDAV / iCloud / Nextcloud** und **Google** behalten, was du getippt
  hast. Eine eigene Bezeichnung wie *Ferienhaus* übersteht den Umlauf
  unverändert.
- **Exchange** hat ein festes Vokabular und feste Plätze: vier Sprechnummern,
  eine Faxnummer und drei E-Mail-Adressen pro Kontakt. Eine Bezeichnung, für
  die es kein Wort hat, rutscht auf den nächsten freien Sprech-Platz – **die
  Nummer reist immer mit, nur das Wort kann ersetzt werden.** Eine fünfte
  Sprechnummer lässt sich gar nicht ablegen.
- **Outlook / Microsoft 365** hat drei Telefon-Sammlungen – eine Mobilnummer,
  private Nummern, geschäftliche Nummern. Eine zweite Nummer mit der
  Bezeichnung *mobil* landet bei den geschäftlichen, statt die erste zu
  verdrängen.
- Das **lokale Adressbuch** speichert alles genau so, wie du es getippt hast.

Für Webseiten gilt dasselbe: CardDAV und Google behalten beliebig viele,
Exchange und Outlook genau eine (bevorzugt eine mit der Bezeichnung
*dienstlich*, sonst die erste).

> **Jahrestag bei Outlook.** Microsoft-365-Kontakte haben ein Feld für den
> Geburtstag, aber **keines für einen Jahrestag**. Ein Jahrestag, den du an
> einem Outlook-Kontakt einträgst, hat dort keinen Ort und ist nach der
> nächsten Synchronisation wieder leer. Alle anderen Kontoarten behalten ihn.

> **Titel und Namenszusatz bei Exchange (EWS).** Klassisches Exchange zeigt
> Titel und Namenszusatz nur in einem schreibgeschützten Sammelfeld, Aperio
> kann sie dort weder lesen noch speichern – nach der nächsten Synchronisation
> sind sie wieder leer. Alle anderen Kontoarten behalten beide.

### Einen Kontakt in ein anderes Adressbuch verschieben

Wähle im Editor unter **Kontaktbuch** ein anderes und speichere. Aperio legt den
Kontakt dort an, mit seinem Foto, und löscht ihn erst danach im alten.

Hat das neue Adressbuch für etwas keinen Platz, fragt Aperio dich vorher und
nennt es, etwa die vierte E-Mail-Adresse bei Exchange oder den Jahrestag bei
Outlook. Nach Bezeichnungen, die der Anbieter durch eine eigene ersetzt, fragt
es nicht. Das betrifft auch das hier:

- Exchange-Adressbücher bekommen von Aperio keine Postanschriften, und
  Verteilerlisten dort weder Organisation noch Notizen;
- Outlook hat für jede Art von Anschrift einen Platz und kennt keine
  Mitglieder einer Verteilerliste;
- Google bildet den Anzeigenamen selbst aus Vor- und Nachname. In einer
  Verteilerliste behält es weder Organisation noch Notizen und nur Mitglieder,
  die auch als Kontakt in deinem Google-Konto stehen.

Mitglieder ohne E-Mail-Adresse gehen in kein anderes Adressbuch mit. Auch sie
nennt Aperio vorher.

Vor dem Verschieben liest Aperio den Kontakt noch einmal aus dem alten
Adressbuch, damit mitgeht, was andere inzwischen geändert haben, und bei
Exchange auch das, was Aperio dort sonst nicht anzeigt, wie Postanschriften. Ein
Kontakt aus Exchange lässt sich deshalb nur verschieben, solange Exchange
erreichbar ist. Angaben, die Aperio gar nicht kennt, etwa Messenger-Namen, gehen
nicht mit.

Nimmt das neue Adressbuch den Kontakt an, aber sein Foto oder eines der
Mitglieder nicht, bleibt das Original stehen, und Aperio sagt dir das. Ist der
Anbieter des neuen Adressbuchs gerade nicht erreichbar, wartet das Verschieben
wie jede andere Änderung. Der Kontakt steht dann schon im neuen Adressbuch, und
wenn du den Eintrag verwirfst, bleibt er, wo er war. Hat inzwischen jemand
dasselbe geändert wie du, steht deine Fassung im neuen Adressbuch, und Aperio
fragt dich, bevor es das Original löscht. Das tut es auch, wenn sich am Original
etwas geändert hat, was Aperio nicht sehen kann, etwa das Foto.

## Änderungen, die noch nicht angekommen sind

Nimmt der Anbieter gerade nichts an, weil er ausgelastet ist, die Verbindung
fehlt oder er eine neue Anmeldung verlangt, bleibt deine Änderung an einem
Kontakt auf diesem Gerät, und Aperio schickt sie von selbst weiter, sobald es
geht. Für neue Kontakte und das Löschen gilt dasselbe. Die Zeile des Kontakts
sagt so lange, was aussteht, etwa „noch nicht gesendet“ oder „wird gelöscht“,
und der Editor sagt es in einem Satz.

Unter **Einstellungen → Ausstehende Änderungen** siehst du, worauf es wartet,
und kannst es sofort versuchen oder verwerfen. Es ist dieselbe Liste wie bei
den Aufgaben, beschrieben in [Kapitel 04](/de/guides/tutorial/04-tasks/). Hat
jemand anderes inzwischen dasselbe geändert, fragt Aperio dort, was gelten soll.

Ein **neuer Kontakt**, der wartet, steht mit seinem Foto sofort in seinem
Adressbuch. Du kannst ihn ändern, ihm ein anderes Foto geben oder ein anderes
Adressbuch für ihn wählen. Löschst du ihn, bevor er gesendet wurde, geht nichts
hinaus. Hat der Anbieter nicht klar geantwortet, sieht Aperio nach, damit der
Kontakt nicht doppelt entsteht. In CalDAV- und Exchange-Konten erkennt es ihn
dabei sicher wieder; in anderen fragt es dich, wenn dort nur ein anderer mit
demselben Namen steht. Nimmt der Anbieter den Kontakt an, das Foto aber nicht,
sagt Aperio auch das. Lehnt er den Kontakt ab, steht er nur noch in der Liste
der ausstehenden Änderungen.

Nicht warten kann ein neues Foto für einen Kontakt, den der Anbieter schon hat.
Aperio sagt dann gleich, dass es nicht ging.

## Geburtstage im Kalender

Jedes Adressbuch, in dem Geburtstage stehen, erscheint zusätzlich als
**Nur-Lese-Geburtstagskalender** in der Kalenderliste, den du wie jeden anderen
Kalender ein- und ausblenden kannst. Sein Name folgt deiner App-Sprache und
dem Namen des Adressbuchs („Geburtstage – Familie"): benennst du das
Adressbuch um, zieht der Kalender nach. Diese
Einträge entstehen aus den Kontakten selbst – dort gibt es nichts zu
bearbeiten; ändere den Geburtstag am Kontakt, und der Kalender zieht nach.
Trägt der Geburtstag des Kontakts ein **Jahr**, steht das neue Alter mit im
Eintrag (und in der ausgelösten Erinnerung) – „Max (42)".

Einem Geburtstagskalender kannst du eigene **Standard-Erinnerungen** geben, um
ein paar Tage vorher gewarnt zu werden statt erst am Morgen selbst.

## Synchronisation und Datenschutz

Unter **Einstellungen → Kontakte** steuerst du:

- einen Knopf **Jetzt synchronisieren**, der deine Adressbücher sofort liest.
  Von selbst werden Kontakte zusammen mit Kalendern und Aufgabenlisten
  aktualisiert, im **Aktualisierungs-Intervall** unter **Einstellungen →
  Allgemein** (siehe [Kapitel 09](/de/guides/tutorial/09-synchronization/));
  der Abschnitt hat einen Knopf, der dorthin führt;
- ob **Nur-Lese-Verzeichnisse** (Globale Adressliste, Vorgeschlagene Personen,
  Weitere Kontakte, Workspace-Verzeichnis) bei jeder Aktualisierung in diesem
  Takt und bei „Jetzt synchronisieren“ mitgelesen werden. Standardmäßig
  bleiben sie dort außen vor, weil sie sehr groß sein können; Aperio liest sie
  trotzdem beim Start, wenn du von Hand aktualisierst und wenn du ein Konto
  hinzufügst oder änderst, und die Suche erreicht sie ohnehin, bei Bedarf;
- **Cache leeren**, was löscht, was Aperio auf diesem Gerät von den
  Kontaktbüchern deiner Konten gespeichert hat. Beim Anbieter ändert sich
  nichts. Deine eigenen Kontaktbücher auf diesem Gerät bleiben, ebenso Kontakte
  mit einer Änderung, die noch aussteht. Der nächste Abgleich holt die übrigen
  neu, ebenso das Öffnen eines Kontaktbuchs.

Aperio synchronisiert deine Kontakte **direkt mit den verbundenen Anbietern**
und speichert Namen, Adressen, Nummern, Geburtstage und Organisationsfelder auf
diesem Gerät, damit Suche und Teilnehmerauswahl flüssig bleiben. Was ein
Anbieter selbst erhebt und wie lange er es aufbewahrt, regelt dessen eigene
Datenschutzerklärung; die Einstellungsseite verlinkt die von Google und
Microsoft, und für CardDAV-, iCloud- und Exchange-Server gilt die Erklärung des
jeweiligen Servers.

## Zusammenfassung

Du kannst Kontakte über mehrere Adressbücher hinweg führen, jede Telefonnummer,
E-Mail-Adresse und Webseite bezeichnen und Geburtstage im Kalender erscheinen
lassen. Im nächsten Kapitel lernst du die Ansichten kennen.
