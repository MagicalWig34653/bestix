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
Ersetzt den Teil „Swarm erst, wenn ein Betreiber es braucht“ vom 2026-12-21: Der Auftraggeber gibt für alle
Server-Projekte Todolinos `deploy`-Ordner vor. `deploy/swarm/` ist davon kopiert (in der schon gekürzten Fassung
von Turaco) und auf Bestix angepasst: externe MariaDB ohne TLS, Secrets `db_password` und `data_key`. Der
Compose-Weg für einen Server bleibt, damit bestehende Installationen weiterlaufen. OAuth ist nicht Teil davon.

## 2026-12-24 · Image-Tags `sha-<Commit>`, `latest` und Releases
Vorgegebenes Tag-Schema: jeder Push auf `main` gibt `:sha-<kurz>` und `:latest`, ein Git-Tag `v1.2.3` gibt `:1.2.3` und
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
Nachtrag 2026-12-25: Welche Rechte ein Veranstalter haben kann, sagt nur der Dienst (`GET /api/rights`, Feld
`organizer`); die Seite „Gruppen“ führt dafür keine eigene Liste mehr. Grund: Ein neues Veranstalter-Recht wäre beim
Speichern still weggefallen.

## 2026-12-24 · Eine Gesundheitsprüfung
`/ready` und der Status (Übersicht und `service_status`) nutzen dieselbe Prüfung. Fällt sie durch, gibt es statt
eines Berichts die Fehlermeldung; das Feld `database` und der rote Zweig der Übersicht sind entfallen.
Grund: Ohne Datenbank scheitert schon die Anmeldeprüfung, den zweiten Weg hat praktisch niemand gesehen.

## 2026-12-22 · Pflegeberichte gehören an die Karte, nicht ins Repo
Das Repo ist öffentlich; Befunde, offene Punkte und Grenzen einer Pflegerunde sind Arbeitsstand. Was bleiben
soll (eine Entscheidung, eine Anleitung), kommt in die passende Datei unter `docs/`.
`tests/repository.rs` hält den Ordner `docs/pflege` draußen. Die Git-Historie bleibt, wie sie ist: Der alte Bericht
enthält keine Zugänge, Kundendaten oder Pfade (geprüft am 2026-12-25).

## 2026-12-25 · OAuth für Assistenten, dazu weiter Schlüssel
Löst „noch ohne OAuth“ vom 2026-12-21 ab: Die Server-Vorgaben verlangen es, und Konnektoren ohne festen
Schlüssel kommen sonst nicht an den MCP-Zugang. OAuth 2.1 im Dienst selbst (`src/oauth.rs`, kein zweiter Server):
Clients melden sich selbst an (RFC 7591), nur öffentliche Clients mit PKCE (S256), Rückadresse https oder der
eigene Rechner, Zugriffstoken eine Stunde, Erneuerungstoken wechselt bei jeder Nutzung (90 Tage ohne Nutzung
beendet die Verbindung, ein zweimal gezeigtes beendet sie sofort). Eine Verbindung hat die Rechte ihrer Person,
steht unter „Assistent“ neben den Schlüsseln und wird dort oder per `token_revoke` entzogen. Zustimmen geht nur
in der Oberfläche (wie ein neuer Schlüssel): Ein Assistent soll sich nicht selbst weitere Zugänge geben. In der
Datenbank ist die Verbindung zusätzlich eine Zeile in `api_tokens` mit einem Hash, zu dem es keinen Schlüssel
gibt, damit nach einem Rückweg auf das ältere Programm kein abgelaufenes Token gilt. Die Anmeldung eines Clients
zählt gegen die Anmeldebremse der Adresse.

## 2026-12-25 · Regeln aus der HIG-Prüfung der Oberfläche
Gesperrte Felder bleiben voll lesbar (eigene Fläche statt Ausbleichen), das Kreuz eines Fensters ist auf Touch
44×44 groß, Löschen und Entziehen in Listen stehen in der Warnfarbe. Fehlt einem Feld etwas (Preis, Plätze,
Höchstmenge), wird es markiert und bekommt den Fokus. Die Beschriftungen der unteren Leiste wachsen mit großer
Schrift nur so weit, dass sie sich nicht überlappen (wie in den Leisten der Betriebssysteme); alle anderen Texte
wachsen weiter mit.

## 2026-12-25 · Neuer Passwort-Link beendet auch Zugänge für Assistenten
Wer den Link einlöst, fängt sauber an: Sitzungen, Passkeys, Zugangsschlüssel, Assistenten-Anmeldungen und noch
nicht eingelöste OAuth-Zustimmungen sind weg. Das steht auf der Seite
zum Festlegen des Passworts und unter „Assistent“. Einen neuen Zugangsschlüssel gibt es wie einen Passkey nur mit
dem eigenen Passwort.

## 2026-12-25 · Bestellungen je Adresse: erst eintragen, dann zählen
Wie bei der Anmeldebremse, damit die Grenze auch bei gleichzeitigen Bestellungen und mehreren Replicas gilt. Eine
abgelehnte Bestellung wird wieder ausgetragen und zählt nicht. Treffen mehrere genau an der Grenze zusammen, können
alle abgelehnt werden, obwohl noch eine Platz hätte; ein neuer Versuch geht dann.

## 2026-12-25 · Rechnung: nicht druckbare Zeichen werden ein Kästchen
PDF/A erlaubt keine Zeichen, die der Schrift fehlen (Emoji, chinesische und arabische Schrift). Im lesbaren Teil
steht dafür „□“, die XML-Daten in der Rechnung behalten das Original. Nicht abgelehnt wird die Eingabe, weil Namen
von Menschen gültig sind und schon gespeicherte Rechnungen sich sonst weiter nicht laden ließen. Welche Zeichen die
Schrift hat, liest `skrifa`, das die PDF-Bibliothek ohnehin mitbringt.

## 2026-12-25 · Swarm: neuester Stand ist `latest`, fester Stand in `.env`, Rückweg mit `--rollback`
`update.sh` und `setup.sh` folgen `latest` (die Vorlage nutzt `edge`, das Bestix nicht veröffentlicht) und schreiben
den passenden `sha-`Stand. Ohne ermittelbaren Stand bricht die Einrichtung mit Grund ab, statt `latest` einzutragen,
damit der Stand davor immer bekannt ist (`BESTIX_PREVIOUS_TAG`, `update.sh --rollback`).

## 2026-12-25 · Seite „Assistent“: Adresse kopieren ist der Hauptweg
Der Hauptknopf kopiert die Adresse; „Schlüssel erstellen“ steht nachgeordnet beim Hinweis für Assistenten ohne
Anmeldung (ein Knopf je Weg).

## 2026-12-25 · Ungespeicherte Veranstaltung: erst fragen, Leisten wachsen begrenzt
Wer das Formular einer Veranstaltung mit ungespeicherten Eingaben verlässt (Link, Zurück, Wechsel des
Veranstalters, Schließen des Tabs), wird gefragt; ohne Änderung kommt keine Frage. Grund: Die Abnahme fand den
stillen Verlust, die Apple-Richtlinien verlangen die Rückfrage. Kopf- und Bestell-Leiste im Shop und der Name im
Kopf der Verwaltung wachsen wie die untere Leiste nur begrenzt mit großer Schrift; Inhalte wachsen voll mit.

## 2026-12-26 · Große Schrift: nichts wird abgeschnitten, Kopf und Bestell-Leiste wachsen mit
Ersetzt für den Shop die Begrenzung vom 25.12.: Kopf und Bestell-Leiste wachsen mit der Schrift. Werden sie dabei
zu hoch (Kopf über ein Sechstel, Leiste über ein Viertel des Bildschirms), bleiben sie nicht mehr stehen, sondern
rollen mit der Seite. Reicht die Breite einer Karte für die Schriftgröße nicht, rückt der Abschnitt unter die
Abreißlinie. Die Rückfrage vor dem Verwerfen gilt auch für die Einstellungen.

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

## 2026-12-27 · Rückgängig auch beim Zuordnen und Ausblenden, Meldung schwebt über der Seite
Wer weit unten in einer Liste handelt, sah Meldung und „Rückgängig“ nicht. Die Meldung liegt deshalb fest am unteren
Rand, bis sie geschlossen oder ersetzt wird. Eine Zuordnung nimmt nur diese eine Buchung zurück
(`transaction_unassign`): „Zahlung zurücknehmen“ hätte bei einer doppelten Zahlung auch die erste gelöst. Storno
und Erstattung bleiben ohne Rückweg wie bisher; die Rückfrage sagt das vorher.

## 2026-12-27 · „Ohne passende Bestellung“ gilt auch gegen erledigte Bestellungen
Löst die engere Regel ab: Passt Betrag oder Name zu einer bezahlten, stornierten oder abgelaufenen Bestellung, steht
die Buchung unter „Bitte prüfen“ und nennt den Zustand. Grund: Die Karte erlaubt „ohne passende Bestellung“ nur,
wenn wirklich nichts passt.

## 2026-12-30 · Zahlungen: ruhige Zeilen, ehrliche Summen
Einziger gefüllter Knopf der Seite ist „Kontoauszug hochladen“. Seltene Aktionen einer Zeile (Erinnern, Stornieren,
Zahlung zurücknehmen) liegen unter „Weitere Aktionen“. Reicht eine zugeordnete Zahlung nicht, gilt die Bestellung
weiter als bezahlt (der Mensch entscheidet); der Dialog sagt das vorher, und die Summe unter „Bezahlt“ nennt nur
das Eingegangene und daneben den Fehlbetrag. Zahlungen und Rechnungen zeigen zehn Einträge, weitere auf Wunsch,
ab elf Einträgen mit Suche. Überall heißt es „Team“, auch in Rechten und Hinweisen.
Grund: Befunde der Abnahme (lange Seite am Handy, irreführende Summe, Zahlen, die zu keiner Liste passten).

## 2026-12-25 · Ein Designer für Rechnung, Karte und Bescheinigung
Seite „Dokumente“ und MCP, Regeln in `src/documents.rs`. Gestaltet wird je
Veranstalter, nicht je Veranstaltung: Schrift, Farbe der Überschriften, Texte mit Platzhaltern, bei der Karte „A4 zum
Falten“ (zweimal gefaltet ergibt A6) oder A6. Freie Anordnung mit der Maus und ein Logo gibt es nicht, weil beides
nicht vorgegeben ist. Pflichtangaben der Rechnung setzt immer das Programm. Karten und Bescheinigungen werden noch
nicht ausgestellt (kein Versand, kein Einlass); der Designer zeigt sie als Muster, der Code darauf ist keiner.

## 2026-12-25 · Eine Anordnung für Muster und PDF
`src/layout.rs` legt jede Seite als Liste von Elementen an; `src/render.rs` macht daraus das PDF, die Oberfläche
zeichnet dieselbe Liste als SVG mit denselben Schriften. So braucht es keinen PDF-Betrachter im Browser (auf Handys
zeigt er nichts) und keine zweite Anordnung. Kann eine eigene Schrift ein Zeichen nicht, steht die Zeile in der
Standardschrift.

## 2026-12-25 · Eine Rechnung behält ihre Gestaltung
Beim Ausstellen wird die Gestaltung in `invoices.design` abgelegt, Storno übernimmt sie. Spätere Änderungen gelten
für spätere Rechnungen; eine entfernte Schrift bleibt für die Rechnungen gespeichert, die sie drucken. Ältere
Rechnungen sehen aus wie bisher. Neue tragen von Haus aus grüne Überschriften und den Zahlcode (GiroCode).

## 2026-12-25 · Eigene Schriften in der Datenbank
TTF oder OTF bis 2 MB, höchstens 10 je Veranstalter, in der Datenbank wie alles Gemeinsame (so sichert `backup.sh`
sie mit). Angenommen wird nur, was die deutschen Zeichen und das Euro-Zeichen kann und sich in PDF/A einbetten
lässt. Ob sie eingebettet werden darf, verantwortet, wer sie hochlädt; die Oberfläche sagt das.

## 2026-12-25 · Recht „Dokumente gestalten“ und Rolle „Gestaltung“
Wie am 2026-12-22 angekündigt kommt die Rolle mit ihrer Funktion: `design.manage` je Veranstalter, die Rolle
„Gestaltung“ (dazu „Veranstaltungen ansehen“). Die Migration gibt das Recht allen Gruppen, die Veranstaltungen und
Zahlungen verwalten (Verwaltung, Inhaber).

## 2026-12-25 · Mails: Warteschlange in der Datenbank, Versand per SMTP
Grundlage ist die Karte „Bau 06: Mails“; damit ist „Die Basis verschickt keine Mails“ (2026-12-21) und
„Bestätigung vorerst nur als Seite“ (2026-12-22) für die Käufer-Mails überholt. Einladungen bleiben Links, die
Bestätigung des Neuigkeiten-Hakens ist nicht Teil davon. Eine Mail wird in derselben Transaktion vorgemerkt wie die
Änderung, die sie auslöst (`src/mails.rs`), jede Replica sendet; sie geht mindestens einmal raus. Adressen stehen
nicht in der Warteschlange, sie kommen beim Senden aus der Bestellung. Mailserver nur über `BESTIX_SMTP_URL` und
`BESTIX_MAIL_FROM` (Betreiber, nicht Oberfläche, wie der Datenschlüssel). Was älter als drei Tage ist, wird nicht
mehr gesendet.

## 2026-12-25 · Gestaltbar heißt: Betreff und Text je Veranstalter
Je Mailart mit Platzhaltern, Vorschau und Rückkehr zum Standardtext; Kopf in Papierfarbe der Veranstaltung. Ein
freier Baukasten (Bilder, Logo, Farben) kommt, wenn es den Gestaltungsbereich gibt. Ändern darf, wer alle
Veranstaltungen des Veranstalters verwaltet (`events.manage`); ein eigenes Recht „Gestaltung“ gibt es noch nicht.

## 2026-12-25 · Wann die Mails gehen
Erinnerung: drei Tage bevor die Reservierung abläuft, frühestens zwei Tage nach der Bestellung. Vortag: ab 9 Uhr
Ortszeit, nur bezahlte (auch kostenlose) Bestellungen. Storno: auch wenn eine Reservierung unbezahlt abläuft.
Änderung, Absage und Nachricht schickt der Veranstalter selbst an alle mit reservierten oder bezahlten Plätzen,
eine je Adresse; die Mail ändert weder Veranstaltung noch Bestellungen.

## 2026-12-25 · Noch ohne Auslöser in der Oberfläche
„Zahlung eingegangen“ und Storno von Hand hängen an `orders::mark_paid` und `orders::cancel`; dafür gibt es noch
keine Ansicht und kein MCP-Werkzeug. Eintrittskarten gibt es noch nicht, die Zahlungsmail trägt deshalb keine.

## 2026-12-30 · Die Zahlungsmail folgt jedem Weg

„Zahlung eingegangen“ geht nach jedem Weg hinaus, auf dem eine Bestellung bezahlt wird: Abhaken von Hand,
Kontoauszug und Zuordnen einer Buchung. Vorher hing sie nur am Abhaken. Die Seite „Zahlungen“ sagt das vorher und
nennt es auch, wenn kein Versand eingerichtet ist (ersetzt den Satz „verschickt noch keine E-Mail“ vom
2026-12-25). Wird eine Zahlung zurückgenommen, bleibt die verschickte Mail bestehen; sie enthält keine Karten, und
ein zweites Bezahlen verschickt sie nicht erneut. Damit haben die Mails ihren Auslöser in der Oberfläche.
Die Erinnerung von Hand bleibt neben der automatischen bestehen; der Dialog nennt beide.

## 2026-12-30 · Vor dem Verlassen fragen, vor der Mail warnen

„Mails“ und „Dokumente“ fragen wie Veranstaltung und Einstellungen, bevor ungespeicherte Eingaben verloren gehen, und
nennen jeden ungespeicherten Entwurf, auch den gerade nicht gezeigten. Die Storno-Rückfrage nennt die Mail an den
Käufer. Bei zu kleinem Betrag sagt das Zuordnen, dass die Zahlungsmail den Fehlbetrag nicht nennt; ihr Wortlaut
bleibt, weil ihn der Veranstalter selbst festlegt. Auf der Rechnung steht die IBAN in Viererblöcken, eine fehlende BIC
entfällt.

## 2026-12-30 · Auswertungen: eine Zählung für Kacheln, Kurve und Vergleich
Regeln in `src/reports.rs` für Oberfläche, MCP und Wochenbericht. „Verkauft“ sind reservierte und bezahlte Karten,
wie in der Liste der Veranstaltungen. Die Kurve zählt je Tag vor der Veranstaltung (Ortszeit), was an diesem Tag
belegt war: Stornierte und abgelaufene Bestellungen zählen bis zu ihrem Ende, danach nicht mehr. So endet die Kurve
heute genau bei „Verkauft“, und der Vergleich „zur gleichen Zeit“ stellt Gleiches gegenüber. Verglichen wird mit
veröffentlichten Veranstaltungen desselben Veranstalters, die früher beginnen; vorgewählt ist die jüngste mit
Bestellungen. Geld sieht nur, wer Bestellungen ansehen darf. Die Auswertungen ändern nichts, was der Shop tut.

## 2026-12-30 · Kacheln je Person heißt: jede Person wählt ihre Kacheln
Gleiche Kacheln auf „Übersicht“ (nächste Veranstaltung) und „Auswertungen“, gespeichert je Person, nicht je
Veranstalter. Ohne Wahl sieht man alle, die das eigene Recht zulässt. Die Reihenfolge ist fest.
(Die feste Reihenfolge ist seit 2027-01-01 überholt, siehe unten.)

## 2026-12-30 · Kampagnen-Links ohne Cookies
Die Kennung steht in der Adresse (`…/event/<Nummer>?k=<Code>`) und bleibt nur im Arbeitsspeicher der Seite, auch
nicht im sessionStorage. Wer vor dem Bestellen neu lädt, ohne dass die Adresse die Kennung noch trägt, wird nicht
mitgezählt. Gezählt werden bestellte Karten, keine Aufrufe: Dafür müsste jeder Besuch etwas an den Dienst melden.

## 2026-12-30 · Wochenbericht: je Person und Veranstalter, Standard aus
Montags ab 8 Uhr Ortszeit, erstmals am Montag nach dem Einschalten; nur kommende Veranstaltungen, ohne Angaben zu
Käufern, mit den Rechten der Person zum Zeitpunkt des Versands. Ein eigener Weg neben der Warteschlange der
Käufer-Mails, weil jene an einer Bestellung hängt; jede Replica darf senden, mindestens einmal.

## 2027-01-01 · Kacheln je Person verschiebbar und in zwei Größen
Löst „Die Reihenfolge ist fest“ (2026-12-30) ab: Nach SPEC §2.1 ordnet jede Person ihre Kacheln selbst an. „Kacheln
anpassen“ schaltet auf der Seite „Auswertungen“ um: ziehen am Griff oder Pfeile (Tastatur), zwei Größen (ein oder
zwei Plätze), ausblenden; erst „Speichern“ gilt, Verlassen fragt nach. Die Übersicht zeigt dieselbe Anordnung, per
MCP geht sie mit `report_tiles_save` (`tiles` in Reihenfolge, `wide`). Die Größe steht in einer eigenen Spalte, damit
das ältere Programm nach einem Rückweg die Wahl weiter lesen kann. Freie Höhen oder eine freie Fläche gibt es nicht.
Grund: Befunde der Abnahme.

## 2027-01-01 · „Bezahlte Bestellungen“ zählt Bestellungen
Die große Zahl ist die Anzahl, der Bestellwert steht darunter („zusammen …“). Grund: Die Überschrift verspricht
Bestellungen, nicht Geld.

## 2027-01-01 · Platzhalter merken sich die Form der letzten Ansicht
Damit beim Laden nichts springt, merkt sich der Browser je Veranstalter Anordnung der Kacheln, Name der nächsten
Veranstaltung und die gewählten Einträge der beiden Auswahllisten (`localStorage`, keine Zahlen, keine Angaben zu
Käufern). Beim allerersten Besuch gilt die übliche Form.

## 2027-01-01 · Kampagnen-Links lassen sich umbenennen
Neuer Name, gleiche Adresse, gleiche Zählung; in der Oberfläche und per MCP (`campaign_link_rename`). Grund: Bei einem
Tippfehler blieb sonst nur Löschen, und damit ging die Zählung verloren (Befund der Abnahme).

## 2026-12-28 · Kundenkonten bauen auf dem Mailversand auf
Die Anmeldung braucht Mails; der Stand aus „Bau 06: Mails“ ist deshalb hier eingemischt statt ein zweiter Versand
gebaut. Seine Migrationen heißen wegen `0007_oauth.sql` jetzt 0008 und 0009.

## 2026-12-28 · Konto freiwillig, ohne Passwort, je Veranstalter
Anmeldung mit Link oder Code aus einer Mail (15 Minuten, einmal gültig, höchstens 5 Versuche je Code) oder mit
Passkey. Das Konto entsteht mit der ersten Anmeldung; damit ist die Adresse bestätigt, und erst dann erscheinen
frühere Gastbestellungen. Die Antwort auf „E-Mail senden“ ist mit und ohne Konto dieselbe. Ein Passkey lässt sich
nur kurz nach der Anmeldung hinzufügen. Sitzungen enden nach 30 Tagen, ohne Nutzung nach 7. Die Adresse ist der
Schlüssel zu den Bestellungen und lässt sich deshalb noch nicht ändern. Gastkauf und Bestell-Link bleiben.

## 2026-12-28 · Kein MCP-Werkzeug für das Konto der Käufer
Wie beim Bestellen (2026-12-22): Ein Assistent hat die Rechte seiner Person in der Verwaltung, nicht die eines
Käufers. Kundengruppen, ihre Preise und die Zuordnung gibt es in Oberfläche und MCP, mit dem neuen Recht
`customers.manage` („Inhaber“ und volle Verwaltungsgruppen erhalten es).

## 2026-12-28 · Preise je Gruppe und Kartenart, nur angemeldet
Jede Person hat je Veranstalter höchstens eine Gruppe, zugeordnet über die Adresse, auch vor der ersten Anmeldung.
Den Preis rechnet der Dienst beim Bestellen; bestehende Bestellungen ändern sich nicht. Ohne Anmeldung gilt der
normale Preis, sonst verriete eine fremde Adresse ihre Gruppe. Eine Gruppe für ganze Firmen gibt es nicht.

## 2026-12-28 · Firmenkonten
Eine Firma hat eine Rechnungsadresse und mehrere Personen: „verwaltet“, „Mitglied“ oder „eingeladen“. Firmen-
bestellungen sehen alle, die angenommen haben; die eigenen privaten Bestellungen sieht nur man selbst. Verwalten
heißt Adresse ändern, einladen, entfernen. Geht die letzte verwaltende Person, übernimmt die nächste; geht die
letzte überhaupt, wird die Firma entfernt und die Bestellungen bleiben bei der Adresse, die bestellt hat.

## 2026-12-28 · Konto löschen
Konto, Passkeys, Sitzungen, Firmenzugehörigkeit und die Zustimmung zu Neuigkeiten sind weg. Bestellungen und
Rechnungen bleiben für die gesetzliche Frist. Wer sich mit derselben Adresse neu anmeldet, sieht sie wieder.
Das Entfernen nach Ablauf der Frist ist noch nicht gebaut.

## 2026-12-28 · Eintrittskarten zunächst als PDF im Konto
Bezahlte (auch kostenlose) Bestellungen lassen sich als PDF laden, je Platz eine Karte mit Nummer (HMAC aus dem
Datenschlüssel, nicht erratbar). Noch ohne QR-Code, weil es den Einlass nicht gibt; Wallet ist Bau 10.

## 2026-12-28 · Eine Zustimmung zu Neuigkeiten je Adresse
Das Konto zeigt sie auch, wenn sie beim Bestellen erteilt wurde; Abschalten im Konto widerruft sie auch an allen
Bestellungen der Adresse.

## 2026-12-28 · Nachbesserungen aus der Abnahme der Kundenkonten
Getippte, ungespeicherte Gruppenpreise bleiben beim Hinzufügen oder Entfernen einer Person stehen (nichts geht
verloren, deshalb ohne Rückfrage); wer die Seite verlässt, wird gefragt. Die Bestätigungsseite verweist für die
Karten auf das Konto, weil sie noch nicht per Mail kommen. In den Fenstern des Shops sagt der Knopf nach einem
Fehlschlag nicht „Fehler“; die Verwaltung behält die Antwort aus dem Elementkatalog.

## 2027-01-01 · Kundenkonten auf dem Stand mit Zahlungen und Dokumenten
Die Migrationen der Mails gelten wie auf `main` (0010, 0011), die Auswertungen sind 0012 und 0013, die Kundenkonten deshalb 0014; das löst die
Nummern vom 2026-12-28 ab. Die Rechnung im Konto trägt wie über den Bestell-Link die Gestaltung, mit der sie
ausgestellt wurde (`shop::invoice_file` für beide Wege). Die Karten als PDF im Konto nutzen die Gestaltung aus
„Dokumente“ noch nicht; dort ist die Karte weiter ein Muster.

## 2027-01-01 · Shop-Kopf am Handy: „Übersicht“
Auf schmalen Bildschirmen heißt der Rückweg im Shop-Kopf „Übersicht“ statt „Alle Veranstaltungen“. Grund: Neben dem
langen Wortlaut und „Anmelden“ brach der Name des Veranstalters mitten im Wort um.

## 2027-01-02 · Unterbau Bestellung und Rechnung: Rechnungsdatum in Ortszeit, eine Rechnungs-PDF
Rechnungsjahr (Nummernkreis) und Rechnungsdatum gelten nach deutscher Zeit; gespeichert bleibt UTC. Grund: Zwischen
0 und 1 Uhr (im Sommer 2 Uhr) trug die Rechnung das Datum des Vortags, an Neujahr auch die Nummer des alten Jahres.
Mail-Anhang, Bestell-Link, Konto und Verwaltung geben dieselbe PDF aus (`shop::invoice_file`), in der Gestaltung vom
Ausstellen. Grund: Mail und Verwaltung lieferten eine schlichte Fassung ohne GiroCode. Der Unterbau selbst
(Kontingent, Reservierung, Nummern, Storno, E-Rechnung) war schon vorhanden und wurde nicht neu gebaut.

## 2027-01-02 · Aufbau der Rechnungsnummer: Befehl für den Betrieb, fest ab der ersten Rechnung
SPEC verlangt einen einstellbaren Aufbau; er ließ sich nur in der Datenbank ändern. `bestix organizer invoice-format`
setzt ihn (Regeln in `src/organizers.rs`). Nach der ersten Rechnung bleibt er: Ein Wechsel könnte eine Nummer
wiederholen oder neu bei 1 beginnen. Ausnahme von „Oberfläche und MCP“ wie beim Anlegen eines Veranstalters
(2026-12-22), weil der Auftrag ohne Oberfläche ist; ein Feld in den Einstellungen und das MCP-Werkzeug gehören
zusammen in eine Folgekarte. Das Zahlungsziel auf Rechnung und Mail ist der Tag nach deutscher Zeit wie auf der
Bestellseite.

## 2027-01-02 · Geheime Veranstaltungen über einen Link mit Code
Grund: Die Vorgabe lässt Link oder Code zu; ein Link braucht keine zweite Eingabe. Der Code (20 Zeichen) steht in
`events.access_code`, liegt offen (die Verwaltung muss den Link zeigen) und bleibt beim erneuten Speichern gleich.
Ohne Code fehlt die Veranstaltung in der Shop-Übersicht, die Seite gibt es nicht und es gibt keine Bestellung.

## 2027-01-02 · Preisstufen als ein Frühbucherpreis je Kartenart
Grund: „je Kartenart ein Zeitraum mit eigenem Preis“ reicht für den Bedarf; eine Stufentabelle käme erst mit einer
zweiten Stufe. Er gilt bis einschließlich zum genannten Tag am Veranstaltungsort. Hat eine Kundengruppe einen
Preis, gilt der niedrigere der beiden.

## 2027-01-02 · Zusatzartikel und Pflichtprodukt als eine Einstellung: „Zusatz zur Karte“
Grund: Beides ist eine Kartenart, die es nur zu einer normalen Karte gibt (Beispiel: Zusatzvortrag). Je normaler
Karte gibt es jeden Zusatz einmal, gezählt über alle gültigen Bestellungen derselben E-Mail-Adresse für diese
Veranstaltung. „Früher gekauft“ weist der Link einer dieser Bestellungen oder das angemeldete Konto nach.
Zusätze zählen nicht in die Plätze und Verkaufszahlen der Veranstaltung. Verfällt oder storniert die normale Karte
später, bleibt die Bestellung des Zusatzes bestehen und wird von Hand behandelt.
