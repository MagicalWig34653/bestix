# Entscheidungen

Kurze ADRs: Datum, Entscheidung, Grund.

## 2026-12-21 · Lizenz AGPL-3.0, Teile aus newsletter-rs unter MIT
Vorgabe für das Projekt. Die Hinweise zu den übernommenen Teilen stehen in `NOTICE`.

## 2026-12-21 · Basis neu geschrieben nach dem Muster von newsletter-rs, nicht kopiert
Übernommen sind Aufbau und die generischen Teile (Oberflächen-Bausteine, Farben, Healthcheck, Proxy-Regel,
Anmelde- und MCP-Muster, CI, Branch `deploy`). Der Code der Vorlage ist zu großen Teilen deutsch benannt und an
Newsletter gebunden; eine englische, kleine Fassung war billiger als Umbauen.

## 2026-12-21 · Anzeigename nur in den Einstellungen
Der Name liegt in der Tabelle `settings`, änderbar in der Oberfläche und per MCP. Kein Umgebungswert daneben,
damit es genau eine Stelle gibt. Standard „Bestix“ (`src/settings.rs`).

## 2026-12-21 · Assistenten über persönliche Zugangsschlüssel, noch ohne OAuth
`POST /mcp` mit Bearer-Schlüssel, erstellt und entzogen unter „Assistent“. Er handelt mit den Rechten seiner
Person. OAuth (nötig für Konnektoren, die keinen festen Schlüssel erlauben) kommt erst, wenn es gebraucht wird.

## 2026-12-21 · Einladen per Link statt per Mail
Die Basis verschickt keine Mails. Wer Personen verwaltet, gibt den Einmal-Link selbst weiter; vom Server aus
geht es immer mit `deploy/compose/admin.sh link` (niemand wird ausgesperrt).

## 2026-12-21 · Passwort und neue Zugangsschlüssel nur in der Oberfläche
Für beides gibt es kein MCP-Werkzeug: Ein Schlüssel soll sich nicht selbst vermehren oder das Passwort der
Person ändern können. Alles andere gibt es in Oberfläche und MCP.

## 2026-12-21 · Deploy nur mit Docker Compose
Ein Server, eine MariaDB. Docker Swarm wie beim Newsletter erst, wenn ein Betreiber es braucht.

## 2026-12-21 · Datenbank-Migrationen nur ergänzend
`update.sh --rollback` startet das ältere Programm gegen die neuere Datenbank; deshalb dürfen Migrationen
nichts entfernen oder umbenennen, was der Vorgänger braucht.

## 2026-12-22 · Zurückspielen sichert vorher den jetzigen Stand
`restore.sh` ersetzt die Datenbank; die falsche Datei hätte sonst alles seit der letzten Sicherung gelöscht.
`--no-backup` bleibt für den Fall, dass die Datenbank zum Sichern zu kaputt ist.

## 2026-12-22 · update.sh holt die Betriebsskripte selbst
Wie in newsletter-rs: ohne Option holt `update.sh` den Branch `deploy` ohne Geschichte, verkleinert den Ordner und
startet sich mit den neuen Skripten neu; eigene Änderungen oder Commits brechen ab. `git pull` entfällt, damit es
einen Weg gibt. Mit `--tag`, `--rollback` und `--redeploy` bleiben die Skripte, wie sie sind.

## 2026-12-22 · settings.sh und nginx-Beispiel nur für das, was es gibt
`settings.sh` ändert Adresse, Port und Proxy-Adressen. Menü, Passwortwechsel und Release-Kanäle der Vorlage fehlen:
Bestix hat keine Releases, und die Datenbank-Passwörter erzeugt `setup.sh`. Kein Swarm, kein OAuth.

## 2026-12-22 · CI-Bildschirmfotos nur bei rotem Lauf, 3 Tage
Der Speicher für GitHub-Actions-Artefakte ist knapp; bei grünem Lauf braucht sie niemand.

## 2026-12-22 · Proxy-Adressen in settings.sh wie im Dienst geprüft
`settings.sh` prüft in reiner Shell (auf dem Server gibt es nur die Betriebsdateien), was `src/proxy.rs` annimmt.
`tests/scripts.rs` legt beiden dieselben Werte vor, damit sie nicht auseinanderlaufen: Ein Wert, den der Dienst
ablehnt, hält ihn nach `--redeploy` an.

## 2026-12-22 · Konzept zuerst als Entwurfsbilder
Verwaltung, Shop und Mini-Shop liegen als statische Seite mit Beispieldaten in `docs/concept/mockups.html`
(`render.py` macht daraus mit einem Headless-Chromium Bilder und eine PDF, ohne weitere Pakete), damit Aufbau und Hauptfarbe vor dem Bau entschieden werden.
Die fachlichen Bausteine folgen erst nach dem Konzept.

## 2026-12-22 · Hauptfarbe Grün, schwebende Bedienebene
Seitenleiste, untere Leiste und Dialoge sind aus Milchglas, Inhalte liegen auf deckenden Flächen. Ohne
Weichzeichner, bei „Transparenz reduzieren“ oder höherem Kontrast wird alles deckend; „Bewegung reduzieren“
schaltet Animationen ab. Erfolg (Blaugrün), Warnung (Bernstein) und Fehler (Rot) haben je ein eigenes Zeichen,
damit sie nicht mit den grünen Schaltflächen verwechselt werden. Zeichen der App: abgerissene Karte mit B.

## 2026-12-22 · Rechte je Veranstalter über Gruppen
Eine Gruppe ohne Veranstalter gilt überall, eine mit Veranstalter ist dessen Rolle (wahlweise nur für eine
Veranstaltung). So gibt es eine Stelle für Rechte statt eines zweiten Rollensystems. Jeder Veranstalter erhält
„Inhaber“, „Veranstaltungsleitung“, „Buchhaltung“ und „Nur Lesen“; „Gestaltung“ und „Einlass“ kommen mit ihren
Funktionen. Gruppen für einen Veranstalter tragen nie Rechte über das ganze System. Dass sich niemand aussperrt,
sichert die Regel, dass immer eine aktive Person mit Gruppe ohne Veranstalter Personen verwalten kann.

## 2026-12-22 · Veranstalter legt der Betrieb an
Keine Selbstregistrierung: Die erste Migration bringt „Mein Veranstalter“ mit (Name unter „Einstellungen“),
weitere legt `bestix organizer create` an. Deshalb gibt es dafür weder Oberfläche noch MCP-Werkzeug.

## 2026-12-22 · Käuferdaten verschlüsselt, Schlüssel außerhalb der Datenbank
AES-256-GCM je Feld, an Veranstalter und Feld gebunden; Suche nur über die genaue Adresse per HMAC, mit
Protokoll. Schlüssel als `BESTIX_DATA_KEY` oder Datei (`BESTIX_DATA_KEY_FILE`). Ein falscher Schlüssel hält den
Start an, statt unlesbare Daten zu erzeugen.

## 2026-12-22 · Alles Gemeinsame liegt in der Datenbank
Sitzungen, Anmeldebremse, Kontingent und Rechnungsnummer halten auch bei mehreren Replicas. Plätze werden mit
einer bedingten Anweisung belegt und mit dem Statuswechsel der Bestellung genau einmal frei; das Ablaufen läuft
in jeder Replica und braucht keinen Anführer. Bestell-Transaktionen nutzen „read committed“, weil MariaDB sonst
gleichzeitige Änderungen derselben Zeile ablehnt.

## 2026-12-22 · Rechnung entsteht mit der Bestellung
Nummer lückenlos je Veranstalter (Aufbau in `organizers.invoice_format`), Inhalt verschlüsselt und nie
geändert; Ablauf und Storno erzeugen eine Stornorechnung. Gestaltung und QR-Code folgen mit dem Rechnungs-Designer. Steuersatz vorerst 19 %, bis er je Kartenart einstellbar ist (vor dem ersten Verkauf klären).

## 2026-12-22 · Beginn einer Veranstaltung ist Ortszeit
`events.starts_at` ist die Uhrzeit am Veranstaltungsort, alle anderen Zeiten sind UTC. Verglichen wird vorerst mit
mitteleuropäischer Zeit (mit Sommerzeit); eine Zeitzone je Veranstaltung folgt, wenn sie gebraucht wird.

## 2026-12-22 · Veröffentlichte Veranstaltungen sind vorerst unveränderlich
Änderungen im laufenden Verkauf (mit Bestätigung bei Preisen) brauchen eigene Regeln und folgen.

## 2026-12-22 · Älteres Programm startet auf neuerer Datenbank
Unbekannte Migrationen werden ignoriert (Migrationen sind nur ergänzend). Der Stand vor 0002 kann das noch nicht,
dorthin führt nur die Sicherung zurück.

## 2026-12-22 · Passkeys neben dem Passwort
Nur ES256, mit Prüfung der Person (Fingerabdruck, Gesicht, Code), ohne Attestierung. Der Browser liefert den
öffentlichen Schlüssel selbst, deshalb genügt `p256` statt eines WebAuthn-Rahmenwerks mit OpenSSL. Hinzufügen
verlangt das eigene Passwort; ein neuer Passwort-Link entfernt alle Passkeys. Aufgaben stehen in der Datenbank
(5 Minuten, einmal gültig), so passt jede Replica. Wie beim Passwort gibt es dafür kein MCP-Werkzeug. Passkeys
brauchen eine öffentliche Adresse mit Namen und https (localhost ausgenommen).

## 2026-12-22 · E-Rechnung aus den gespeicherten Rechnungsdaten
`src/einvoice.rs` erzeugt CII-XML nach EN 16931, als XRechnung 3.0 oder als ZUGFeRD (PDF/A-3b mit
`factur-x.xml`). Geprüft mit Mustang (`scripts/einvoice-check.sh`, in `make e2e` und CI). XRechnung braucht
Leitweg-ID und Anschrift des Käufers. Preise sind Bruttopreise: Netto wird je Position gerechnet, die
Cent-Differenz steht als Rundungsbetrag da. Ohne vollständige Angaben des Veranstalters (Anschrift,
Steuernummer, IBAN, Ansprechperson) gibt es keine bezahlten Bestellungen, weil eine Rechnung nicht mehr geändert
wird. Herunterladen und die Eingabe dieser Angaben kommen mit den Ansichten für Bestellungen und Veranstalter.

## 2026-12-22 · Shop unter eigener Domain oder unter der Adresse der Verwaltung
Ein Programm für beides: Der Aufruf unter der eingetragenen Domain (Kopfzeile `Host`) zeigt den Shop des
Veranstalters, sonst ist er unter `…/#/shop/<Nummer>` erreichbar. Kein zweiter Dienst, kein zweites Bauwerk.
DNS und Zertifikat richtet der Betrieb im Proxy ein; „Domain prüfen“ liest nur nach (Namensauflösung und ein
Abruf per https), deshalb braucht der Dienst dafür Zugriff nach außen.

## 2026-12-22 · Bot-Schutz mit dem Kern von Torwache, plus Grenze je Adresse
Wie beim Newsletter ist Torwache als Modul eingebaut (Rechenaufgabe, 15 Bit, einmal gültig, in der Datenbank
entwertet). Zusätzlich höchstens 10 Bestellungen je Netzadresse in 15 Minuten, damit niemand das Kontingent durch
Reservieren leert; gescheiterte Bestellungen zählen nicht. Kein Dienst eines Dritten, keine Cookies.

## 2026-12-22 · Gäste bestellen nur in der Oberfläche
Für die Bestellung im Shop gibt es kein MCP-Werkzeug: Sie ist der Weg von Käuferinnen und Käufern ohne Konto,
ein Assistent hat die Rechte seiner Person. Einrichten, Prüfen und Höchstmenge gibt es in Oberfläche und MCP.

## 2026-12-22 · Angaben im Shop
Anschrift wird erst über 250 € (keine Kleinbetragsrechnung mehr) oder bei Bestellung als Firma verlangt. Eine
Firma steht als „Firma (Person)“ auf der Rechnung. Freie Plätze werden nur unbezahlt reserviert, gezahlt wird per
Überweisung (QR-Code auf der Bestätigungsseite).

## 2026-12-22 · Bestätigung vorerst nur als Seite
Ohne Mailversand (Wortlaut dazu siehe 2026-12-23) zeigt die Bestätigungsseite Zahlungsangaben und die Rechnung als PDF; ihre Adresse ist der
Zugang. Der Haken für Neuigkeiten wird nur gespeichert. Bestätigungsmail (auch für kostenlose Karten) und die
Bestätigung der Neuigkeiten per Mail folgen mit dem Mailversand; vorher wird niemandem etwas geschickt.


## 2026-12-23 · Veranstaltungsseite wie im angenommenen Entwurf
Veranstaltungen haben freiwillige Angaben für Käufer: Kurztext, Beschreibung, Ende, Straße des Orts und je
Kartenart eine Erklärung (Oberfläche und MCP). Oben liegt das farbige Kopfband; die Schrittanzeige steht wie im
Entwurf erst ab „Ihre Angaben“.

## 2026-12-23 · Bestätigung sagt, wie es weitergeht
Sie nennt, dass die Karten nach Zahlungseingang per E-Mail kommen (Wortlaut des Entwurfs). Der Versand ist noch
nicht gebaut und muss vor dem ersten echten Verkauf stehen.

## 2026-12-23 · Veröffentlichen warnt, statt zu sperren
Fehlen Rechnungsangaben (bei bezahlten Karten) oder die Links zu Impressum und Datenschutz, sagen das der
Dialog vor dem Veröffentlichen, die Shop-Einstellungen und `event_publish` per MCP. Gesperrt wird nicht: Die
Angaben lassen sich jederzeit nachtragen.

## 2026-12-23 · Angaben überstehen das Neuladen
Auswahl und Eingaben der Bestellung liegen im Speicher des Browser-Tabs (sessionStorage), verlassen das Gerät
nicht vor dem Bestellen und werden danach geleert.

## 2026-12-23 · Ein Speicherknopf in den Einstellungen
Namen und Shop-Angaben werden zusammen gespeichert.

## 2026-12-23 · Designsprache „Eintrittskarte“
Freigegeben vom Auftraggeber. Veranstaltungen und gekaufte Plätze sind Karten aus zwei Papierhälften mit
Abrisslinie; gelocht heißt bezahlt, gestrichelt heißt offen. Bei einer Veranstaltung heißt gelocht „im Verkauf“,
ein Entwurf ist noch nicht gelocht. Die Schrift Besley (OFL, `frontend/public/fonts`) steht nur für Überschriften
und für das, was auf einer Karte gedruckt wäre; Grün und die schwebenden Leisten bleiben.

## 2026-12-23 · Papier und Lochform gehören zur Veranstaltung
`events.paper` und `events.punch`, wählbar im Formular und per MCP. Ohne Wahl bekommt eine neue Veranstaltung die
nächsten in der Reihe, damit sich Veranstaltungen eines Veranstalters unterscheiden.

## 2026-12-23 · Einlass durch Abreißen erst mit dem Einlass
Die Designsprache sieht das Abreißen am Einlass vor. Eine Einlass-Ansicht gibt es noch nicht und entsteht nicht
nebenbei beim Umgestalten; ebenso die Bestellliste und die Verkaufsübersicht aus dem Entwurf.

## 2026-12-23 Bewegung: erster Teil

Gebaut ist, was die vorhandenen Ansichten tragen: Karte kommt und geht, der gelochte Schnipsel fällt, die Ziffer der
Anzahl dreht sich, der Rahmen wandert zum gewählten Papier, Knöpfe und Karten heben sich. Zurückgestellt: Abreißen
und „Schon abgerissen“ (Einlass), Zahlung zuordnen, Plätze, Stornieren, Liste filtern (Ansichten fehlen noch) sowie
Drucker beim Laden, wandernde Menü-Markierung, Knopf-Perforation, Fenster, Meldung, Schalter, Feldprüfung,
Auswahlliste, Karte auflegen und das Zeichen für Hell/Dunkel.

## 2026-12-24 · Deploy zusätzlich mit Docker Swarm nach Todolinos Vorlage
Ersetzt den Teil „Swarm erst, wenn ein Betreiber es braucht“ vom 2026-12-21: Lino gibt für alle Server-Projekte
Todolinos `deploy`-Ordner vor (Karte F6B7A3E9). `deploy/swarm/` ist davon kopiert (in der schon gekürzten Fassung
von Turaco) und auf Bestix angepasst: externe MariaDB ohne TLS, Secrets `db_password` und `data_key`. Der
Compose-Weg für einen Server bleibt, damit bestehende Installationen weiterlaufen. OAuth ist nicht Teil davon.

## 2026-12-24 · Image-Tags `sha-<Commit>`, `latest` und Releases
Linos Tag-Schema F1: jeder Push auf `main` gibt `:sha-<kurz>` und `:latest`, ein Git-Tag `v1.2.3` gibt `:1.2.3` und
`:1.2`. `deploy/compose/update.sh` nimmt `sha-…` und für ältere Images den Commit allein.

## 2026-12-24 · Begründete Abweichungen von der Prüfung
Die Begründungen stehen an der Stelle, die sie betreffen (vor allem `deploy/swarm/stack.yaml`).
Abweichung ADR: die Entscheidungen stehen in dieser Datei; ein Ordner docs/adr/ wäre eine zweite Ablage.

## 2026-12-24 · Bewegung: zweiter Teil
Vorlage ist der Elementkatalog `bestix.html`. Gebaut: Drucker beim Laden (ab einer halben Sekunde; er legt sich auf
die Platzhalter in Inhaltsform, damit nichts springt), wandernde Menü-Markierung, Perforation und Antwort auf
Knöpfen, die warten lassen, Fenster aus dem Knopf und zurück, Meldung, Schalter, Feldprüfung, Auswahlliste, Karte
auflegen beim Wechsel der Veranstaltung, Zeichen für Hell und Dunkel. „Gesperrt“ bei einer Person ist als einzige
Ein/Aus-Einstellung jetzt ein Schalter; Häkchen bleiben, wo mehrere Dinge gewählt oder Zustimmungen gegeben
werden. Die Auswahlliste rollt nur in Browsern, die eigene Listen gestalten lassen, sonst bleibt die des Geräts.
Weiter offen, weil die Ansicht fehlt: Abreißen, „Schon abgerissen“, Zahlung zuordnen, Plätze, Stornieren, Liste
filtern.

## 2026-12-24 · Vergangene Veranstaltungen: unten und als „Vorbei“
Die Liste (Oberfläche und `events_list`) zeigt kommende zuerst (nächste oben), darunter vergangene (letzte oben) mit
„Vorbei“, ungelocht, weil nicht mehr im Verkauf. Vorbei ist eine Veranstaltung nach ihrem Ende, ohne Ende erst nach
dem Tag des Beginns: Der Shop verkauft schon ab Beginn nicht mehr, aber am Veranstaltungstag soll sie beim
Veranstalter nicht als vorbei stehen.

## 2026-12-24 · Einstellungen: alles oder nichts
Ein Speichern ist ein Aufruf (`PUT /api/settings` mit Systemname, Veranstalternamen und Shop-Angaben) in einer
Transaktion. Schlägt eine Regel an, ist nichts gespeichert; die Antwort nennt Feld und Veranstalter, die Oberfläche
zeigt den Satz am Feld und setzt den Fokus dorthin. Die Einzelwege `PUT /api/organizers/{id}` und `…/shop` sind
entfallen. Die MCP-Werkzeuge bleiben je eine Änderung und damit schon ganz oder gar nicht.
Grund: Vorher wurden die Namen gespeichert, obwohl die IBAN abgelehnt wurde.

## 2026-12-24 · Kartenarten einer Veranstaltung heißen verschieden
Zwei gleich benannte Arten kann beim Bestellen niemand auseinanderhalten, und die Bestellseite brach daran ab.
`events::clean` lehnt sie beim Speichern ab (Oberfläche und MCP), Groß-/Kleinschreibung und Leerzeichen am Rand
zählen nicht als Unterschied. Keine Datenbankregel: Bestehende Veranstaltungen mit doppelten Namen bleiben
bestellbar, die Bestellseite führt die Positionen deshalb nach ihrer Reihenfolge.

## 2026-12-24 · Doppelter Name: Meldung am Feld
Die Abnahme fand die Meldung zu weit von den Feldern. Der Fehler nennt jetzt Namen und Nummern beider Kartenarten
und das Feld (`ticket_types.1.name`, für Oberfläche und MCP derselbe Satz). Die Oberfläche markiert alle
gleich benannten Felder und springt zum späteren, auch aus dem Dialog „Veröffentlichen“; wie in den Einstellungen.

## 2026-12-24 · Eine Namensprüfung
`accounts::clean_name(name, Grenze)` prüft alle Namen (Personen 100, Gruppen und Zugänge 64, Passkeys 100,
Veranstalter 100, System 60); die Meldung nennt die Grenze, die gilt. Vorher gab es drei Prüfungen, und die
gemeinsame Meldung nannte „100 Zeichen, Gruppen 64“ auch dort, wo 64 galt.

## 2026-12-24 · Vorbei auch auf der Seite der Veranstaltung
Die Seite einer vergangenen Veranstaltung (und `event_read`, Feld `past`) sagt „Vorbei“ wie die Liste: statt
„Veröffentlicht“, ohne Link in den Shop und ohne Hinweise, was dem Shop noch fehlt; auf der Karte steht „Vorbei“ statt
der Lochung. Ein vergangener Entwurf bleibt änderbar, damit man das Datum verschieben kann.

## 2026-12-24 · Seiten und Rechteliste stehen je an einer Stelle
`frontend/src/lib/app/pages.ts` nennt jede Seite der Verwaltung einmal (Adresse, Titel, Zeichen, Inhalt, wer sie
öffnen darf); Menü und Seitenwahl lesen dieselbe Liste. Die Rechteliste für Gruppen baut `accounts::right_list`
für Oberfläche und MCP. Grund: Vorher stand beides doppelt und konnte auseinanderlaufen.

## 2026-12-24 · Eine Gesundheitsprüfung
`/ready` und der Status (Übersicht und `service_status`) nutzen dieselbe Prüfung. Fällt sie durch, gibt es statt
eines Berichts die Fehlermeldung; das Feld `database` und der rote Zweig der Übersicht sind entfallen.
Grund: Ohne Datenbank scheitert schon die Anmeldeprüfung, den zweiten Weg hat praktisch niemand gesehen.

## 2026-12-25 · „Bezahlt“ sagt, was wirklich passiert: noch kein Versand
Die Karte erwartet, dass „Als bezahlt markieren“ die Karten verschickt. Der Mailversand ist nicht gebaut (2026-12-23),
und er ist nicht Teil dieses Auftrags. Die Rückfrage nennt deshalb die tatsächliche Folge: Die Bestellseite zeigt die
Zahlung als angekommen und locht die Karten, eine E-Mail geht nicht raus. Mit dem Versand gehört der Satz geändert,
und dann ist auch zu klären, was das Zurücknehmen nach verschickten Karten bedeutet.

## 2026-12-25 · Rückweg: Zahlung zurücknehmen, nichts wird gelöscht
Zurücknehmen (von Hand oder aus dem Auszug) macht die Bestellung wieder offen, mindestens drei Tage reserviert, und
legt die Buchungen zurück unter „Bitte prüfen“. In `payments` steht dafür eine Gegenzeile. Nach einer Erstattung geht
es nicht mehr. Storno bleibt endgültig (Plätze frei, Stornorechnung).

## 2026-12-25 · Kontoauszug: nur sicher Passendes wird abgehakt
CAMT (052, 053, 054) und CSV, höchstens 2 MB und 5000 Zeilen. Abgehakt wird nur bei genau einer genannten
Rechnungsnummer, gleichem Betrag und offener Bestellung; reine kurze Zahlen als Nummer reichen nicht. Alles andere
steht unter „Bitte prüfen“, mit Grund und Vorschlägen; „Zahlungen ohne passende Bestellung“ heißt nur, wozu weder
Nummer noch Betrag noch Name passen. Ausgänge werden übersprungen. Zahler und Verwendungszweck sind verschlüsselt
gespeichert; ein Fingerabdruck verhindert, dass dieselbe Buchung zweimal zählt. Der CAMT-Leser (`roxmltree`) lehnt
DTDs ab.

## 2026-12-25 · Erstattung ist, was mehr eingegangen ist als geschuldet
Keine eigene Liste zum Pflegen: Storno einer bezahlten Bestellung, doppelte Zahlung oder Geld zu einer abgelaufenen
Bestellung erscheinen unter „Erstattung offen“, bis die Person „erstattet“ vermerkt. Überwiesen wird außerhalb.

## 2026-12-25 · Erinnerung aus dem eigenen Mailprogramm
Bestix verschickt keine Mails (wie beim Einladen per Link, 2026-12-21). Es schreibt den Text, die Person sendet ihn
und vermerkt das.

## 2026-12-25 · Listen mit Käufernamen und Export
„Zahlungen“ und „Rechnungen“ zeigen Namen (wie im angenommenen Entwurf), ohne E-Mail-Adresse; wer
„Bestellungen ansehen“ hat, sieht sie. Geld ändern, Auszug lesen und die Liste als CSV oder PDF mitnehmen braucht
„Zahlungen, Rechnungen und Storno“. Ein Protokoll gibt es weiter nur für die Suche nach einer Adresse.
PDF-Dateien gibt es nur in der Oberfläche, die CSV auch per MCP.
