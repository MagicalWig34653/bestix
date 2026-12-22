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
geändert; Ablauf und Storno erzeugen eine Stornorechnung. PDF, ZUGFeRD, XRechnung und der QR-Code folgen mit dem
Rechnungs-Designer. Steuersatz vorerst 19 %, bis er je Kartenart einstellbar ist (vor dem ersten Verkauf klären).

## 2026-12-22 · Beginn einer Veranstaltung ist Ortszeit
`events.starts_at` ist die Uhrzeit am Veranstaltungsort, alle anderen Zeiten sind UTC. Verglichen wird vorerst mit
mitteleuropäischer Zeit (mit Sommerzeit); eine Zeitzone je Veranstaltung folgt, wenn sie gebraucht wird.

## 2026-12-22 · Veröffentlichte Veranstaltungen sind vorerst unveränderlich
Änderungen im laufenden Verkauf (mit Bestätigung bei Preisen) brauchen eigene Regeln und folgen.

## 2026-12-22 · Älteres Programm startet auf neuerer Datenbank
Unbekannte Migrationen werden ignoriert (Migrationen sind nur ergänzend). Der Stand vor 0002 kann das noch nicht,
dorthin führt nur die Sicherung zurück.
