# Der Abgleich hält weniger leicht an und gerät nicht durcheinander

Auftrag vom 2027-01-02, aus den Resten der Prüfrunden des Schnappschuss-Umbaus
(DESIGN-sync-snapshot-coverage.md) und des Beitritts (DESIGN.md §19.11). Fünf
Dinge, die zusammen gebaut wurden, weil sie an denselben Stellen sitzen.

Alle Geräte brauchen danach Kern 0.4.0: `meta.json` bekommt neue Felder, und
Änderungen nennen ihre Felder. Ältere Builds sperrt `min_app_version` aus,
sobald das erste neue Gerät abgleicht.

## A. Eine Datei, die sich nicht lesen lässt

Vorher scheiterte mit ihr alles, was alle Dateien braucht: Beitritt,
Wiederaufnahme, Nachholen.

- Ein Adapter gibt jede gewünschte Datei zurück, auch eine, die der Speicher
  nicht hergibt: `LogFile::unread` mit dem Grund (`LogFile::gathered` entscheidet
  es einmal für alle). Antwortet der Speicher gar nicht, oder lässt er dieses
  Gerät nicht hinein, sagt das nichts über die Datei, und der Abruf scheitert
  wie bisher.
- Was sich nicht entschlüsseln lässt, gilt genauso als ungelesen, solange der
  Schlüssel passt (siehe D). Passt er nicht, ist das keine Frage einzelner
  Dateien.
- Bricht das Lesen einer Datei ab, obwohl der Speicher sonst antwortet, liegt es
  an ihr: WebDAV holt sie ein zweites Mal, SFTP fragt noch einmal nach ihr.
- Das Gerät merkt sich solche Dateien und fragt sie wieder ab; `meta.json` nennt
  sie (`unreadable`), damit kein Compactor sie löscht.
- Lässt sich eine davon später doch lesen, steht darin womöglich Älteres, als
  hier längst gilt. Das Gerät holt dann über **alle** Dateien nach
  (`catch_up_anew`), statt sie an die falsche Stelle der Reihe zu setzen.
- Gewartet wird auf eine Datei, die der Schlüssel nicht öffnet, genau einmal: Was
  ohne sie nicht gepasst hat, wird mit der nächsten Runde noch einmal abgewogen.
  Auch eine eigene Datei, die der Speicher nicht hergibt, hält das Gerät nur
  einmal auf, und ebenso eine fremde, in der noch nichts steht. Die ist gelesen,
  und niemand muss von ihr wissen: Sie bleibt auch leer, wenn sie nur Passwörter
  enthielt und die Verschlüsselung ausgeschaltet wurde (`UnreadableLogs::empty`).
- `ANY_LEN` merkt sich für eine Datei, dass sie in jedem Fall noch einmal geholt
  wird. Die Länge 0 ist eine Länge: Eine leere Datei ist gelesen.
- Ein Schnappschuss, der noch verschlüsselt ist, wird abgelehnt (`read_body`). Ohne
  Schlüssel gelesen sähe er aus wie einer ohne Zeilen.
- Die Seite des Abgleichs nennt das Gerät, von dem sie stammen
  (`SyncPage::unread`).
- `SyncError` kennt „verboten“ und „ausgelastet“ als eigene Fälle. Beide waren
  vorher eine abgelehnte Anmeldung oder ein Netzfehler.

## B. Nur was geändert wurde

Ein Gerät, das etwas lange nicht gesehen hat, schickte mit einer Änderung am
Titel auch seinen alten Ort mit, und der galt als neu.

- `*.updated` trägt weiter die ganze Zeile, damit ein Gerät sie anlegen kann, das
  sie nicht kennt. Dazu nennt es die geänderten Felder (`EventPayload::changed`).
  Nur diese zählen dort, wo es die Zeile gibt.
- Die Uhr einer Zeile kennt jedes Feld (`sync_row_clock.fields`, Migration 0081).
  Abgewogen wird Feld gegen Feld (`weigh_fields`): Ein neuer Titel von hier und
  ein älterer Ort von dort gelten beide, ohne Rückfrage.
- Abschnitt, Gruppe, Konto und Tagesmarken bleiben ganze Zeilen.
- Eine Uhrzeit aus der Zukunft in der Zeile zählt höchstens so viel wie die der
  Änderung selbst.
- Hat eine Zeile noch keine Uhr, bekommt nur das geänderte Feld eine Zeit. Von den
  übrigen weiß niemand, wann sie sich geändert haben; eine Änderung von dort gilt.
- Bringt eine Änderung eine Zeile zurück, die mit ihrer Liste gegangen war, kommt
  sie mit den Werten des anderen Geräts. Neuere sind hier womöglich schon
  durchgelaufen, deshalb holt das Gerät ebenso nach.
- Wer in einem Konflikt „Meine behalten“ wählt, meldet dieses eine Feld neu. So
  erfahren es auch die anderen Geräte.
- Bekannt: Wer einem Datensatz beitritt, der noch keinen Schnappschuss hat,
  erfährt von einer neueren Änderung auf diesem Gerät nur die Zeile, nicht das
  Feld.
- Bekannt: Verschiebt ein Gerät etwas in eine Liste, die ein anderes gelöscht hat,
  bleibt es dort, wo ein Gerät es noch hatte, und fehlt auf den übrigen, bis es
  das nächste Mal geändert wird.

## C. Welcher Datensatz es ist

Fing ein Gerät am selben Ort neu an, lud ein anderes, das weiterlief, seine alten
Änderungen in den neuen Datensatz.

- `meta.json` hat eine Kennung (`dataset_id`). Jedes Gerät merkt sich, welchem
  Datensatz es angehört (`sync.dataset`, nur lokal).
- Steht dort eine andere, endet die Runde mit `other_dataset`, bevor etwas
  hinausgeht oder hereinkommt. Dasselbe gilt für den schnellen Push, die
  Kompaktierung, das Umstellen der Verschlüsselung, die Wiederaufnahme und die
  Geräteliste. Sie gehen alle durch **eine Tür**, `SyncOrchestrator::admitted`:
  Gibt es den Datensatz, versteht ihn dieser Build, ist es unserer, passt die
  Verschlüsselung. In dieser Reihenfolge.
- Damit ist auch der Umzug eines Kontos beantwortet. Führt es nach einer
  Bearbeitung zu einem anderen Ordner oder Server, liegt dort ein anderer
  Datensatz, und Aperio fragt, statt still weiterzumachen.
- Die Antwort ist der gewöhnliche Beitritt (§19.11) mit seiner Frage, ob
  zusammengeführt werden soll.
- Ein Datensatz ohne Kennung bekommt sie vom ersten neuen Gerät. Hat das Gerät
  noch keine gemerkt, gilt er als seiner, wenn es in der Geräteliste steht.
  Gemerkt wird sie erst, wenn sie dort gelesen ist: Zwei Geräte können sie
  gleichzeitig vergeben.
- Wendet sich ein solches Gerät einem anderen Datensatz zu, merkt es sich vorher,
  dass seiner keine Kennung hatte. Sonst hielte es den anderen nach einem
  zurückgenommenen Beitritt für seinen, weil es dort schon in der Liste steht.
- Bekannt: Bekommt der eigene Datensatz seine Kennung erst nach einem solchen
  zurückgenommenen Beitritt, fragt dieses Gerät einmal zu viel. Zusammengeführt
  geht nichts verloren.
- Bekannt: Eine ältere **Kopie** desselben Datensatzes an einem anderen Ort trägt
  dieselbe Kennung und fällt nicht auf. Den Ort neu zu wählen führt ganz zusammen.

## D. Verschlüsselung in beide Richtungen

- **Der Datensatz sagt, welcher Schlüssel seiner ist** (`EncryptionParams::key_check`):
  ein kurzer Text, mit dem Schlüssel verschlüsselt. Ein falscher fällt damit auf,
  bevor etwas geschrieben wird, und nicht erst an der ersten Datei.
- **Umgestellt wird mit `meta.json`, die Dateien folgen.** Vorher kam es zuletzt:
  Bis dahin konnte ein anderes Gerät noch Lesbares dazulegen, und brach es
  mittendrin ab, blieb ein halb verschlüsselter Datensatz, den niemand fertig
  machte. Jetzt halten die anderen sofort an. Nur der Schnappschuss wird beim
  Ausschalten vorher lesbar, damit beitreten kann, wer es danach sieht.
- **Der Rest folgt** (`sync_target/rest.rs`). Was noch in der anderen Form
  daliegt, schreibt das Gerät um, das umgestellt hat, gleich und mit jeder
  weiteren Runde, bis nichts mehr übrig ist. Gemerkt ist er in
  `sync.adapter.e2eRest`: alles, nur die eigenen Dateien (bei einem Gerät, das
  mitgeht) oder einzelne benannte, die sich nicht lesen ließen. Beim Ausschalten
  bleibt der Schlüssel so lange hier. Passwörter kommen heraus, bevor etwas
  lesbar hinausgeht.
- **Ausschalten auf einem anderen Gerät** ist eine Frage wie das Einschalten:
  `encryption_off` hält an, und die Antwort schaltet sie auch hier aus
  (`SyncHost::adopt_plain`). Ohne die Antwort geht nichts hinaus, weder
  verschlüsselt noch lesbar.
- **Auch wer sein Konto neu auswählt**, wird gefragt, bevor dieses Gerät lesbar
  weitermacht. `SyncHost::select` und `accept` tun es nur, wenn jemand zugestimmt
  hat (`Agreed::opens_up`); sonst lehnen sie mit `encryption_off` ab. Das Ja gilt
  nur für den eigenen Datensatz; liegt dort inzwischen ein anderer, kommt dessen
  Frage.
- **Klänge** lädt nach jeder Umstellung jedes Gerät, das sie hat, in der neuen Form
  noch einmal hoch. Ein Klang zählt nur, wenn er ist, was sein Name sagt: Was
  verschlüsselt daliegt, wird ohne Schlüssel nicht als Klang gespeichert, und was
  hier kaputt ist, geht nicht hinaus, sondern wird ersetzt. Weil ältere Stände das
  nicht geprüft haben, geht mit der Umstellung auf 0.4.0 jeder einmal neu hoch.
- **Gleich wieder eingeschaltet**, solange noch etwas vom letzten Mal übrig ist,
  behält der Datensatz seinen Schlüssel, nur mit der neuen Passphrase. Mit einem
  anderen ließe sich der Rest nie mehr öffnen. Bekannt: Schaltet in dieser Zeit
  ein Gerät sie ein, das den alten Schlüssel nie hatte, bleibt der Rest zu.
- **Passwörter beim Mitgehen** werden mit der Zeit ihrer Änderung gemeldet, nicht
  mit der von jetzt (`repeat_credentials_of`). Das Neuere gilt. Weiß niemand, wann
  das war, sagt die Meldung auch den anderen nichts darüber, und die nächste gilt.

## E. Was nie mehr passen kann

Eine Aufgabe in einer Liste, die inzwischen gelöscht ist, ließ sich nie anwenden.
Ihre Datei blieb für immer liegen, und das Gerät galt nicht mehr als genau.

Sie gilt jetzt als erledigt, wenn das, worin sie steckt, nachweislich gelöscht ist
(dieselbe Regel wie beim Abwägen nach dem Beitritt, `without_deleted`). Kommt die
Liste später zurück, meldet das Gerät, das sie zurückbringt, auch ihren Inhalt neu.
Verschiebt eine Änderung etwas in Gelöschtes, bleibt es hier, wo es ist; ihre
übrigen Felder gelten. Solange eine Datei fehlt, gilt nichts als erledigt.
Was nur **noch** nicht passt, weil niemand von der Liste gehört hat, wird weiter
versucht.

## Eine Frage für alles

Was der Abgleich vom Menschen wissen muss, steht an einer Stelle:
`SyncStanding::question` mit Überschrift, Text, dem Feld für die Passphrase, wo es
eine braucht, und dem einen Knopf, der weiterführt. Es gibt vier:

- `snapshot`: Dieses Gerät war lange offline (§19.10).
- `passphrase`: Der Datensatz ist verschlüsselt, und dieses Gerät kann ihn nicht
  öffnen.
- `plain_text`: Ein anderes Gerät hat die Verschlüsselung ausgeschaltet.
- `joining`: Dort liegt ein anderer Datensatz. Ist er verschlüsselt, steht das Feld
  für die Passphrase gleich dabei. Ist er lesbar, und dieses Gerät verschlüsselt,
  sagt die Frage das dazu.

Die Antwort geht über einen Aufruf, `answer_sync_question`. Eine Oberfläche kennt
die vier Fälle nicht, sie zeigt nur, was da steht.

- **Am Desktop** öffnet sich dafür einmal ein Dialog, sobald kein anderer offen
  und kein Feld in Benutzung ist. Danach führen das Zeichen in der Statusleiste
  und die Sync-Einstellungen dorthin.
- **Am Handy** fragt ein natives Fenster, sobald weder ein Editor noch der
  Tagesstart offen ist und keine andere Frage ansteht. Das gilt für jede weitere
  Frage auch. Klappt es nicht, steht dort der Grund, und man kann es gleich noch
  einmal versuchen. Braucht es eine Passphrase, führt es zur Seite der
  Synchronisation. Bekannt: Auf Android schließt ein Fenster ein anderes. Eine
  kurze Ja-Nein-Frage, die nicht über `beginQuestions` läuft, gilt dann als
  verneint.
- **Auf dem Tablet** steht die Frage auf der Seite des Abgleichs.

Solange sie offen ist, lässt sich die Verschlüsselung nicht umstellen: Ihre
Abschnitte fehlen dann.
