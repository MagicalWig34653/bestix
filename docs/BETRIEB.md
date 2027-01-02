# Bestix betreiben

Zwei Wege, beide mit denselben Images (`ghcr.io/magicalwig34653/bestix`, Tags `sha-<Commit>`, `latest` und bei
Releases `1.2.3`/`1.2`): ein Server mit eigener MariaDB (Docker Compose, dieser Abschnitt bis „Eigene Domain“) oder
ein Docker Swarm mit externer MariaDB ([Docker Swarm](#docker-swarm), Aufbau wie bei Todolino).

## Voraussetzungen
Ein Linux-Server (amd64 oder arm64) mit Docker und Docker Compose v2, `git`, und ein TLS-Reverse-Proxy
(z. B. nginx, Caddy, Zoraxy) für Ihre Adresse.

## Einrichten
```bash
git clone --depth 1 --single-branch --branch deploy https://github.com/MagicalWig34653/bestix.git
cd bestix
deploy/compose/setup.sh
```
Das Skript fragt drei Dinge (öffentliche Adresse, E-Mail-Adresse und Name der ersten Person), legt `.env` mit
erzeugten Passwörtern an, startet Bestix samt MariaDB und zeigt einen **Link zum Festlegen des Passworts**
(einmal gültig, 7 Tage). Leiten Sie Ihren Proxy auf `http://127.0.0.1:8080`, öffnen Sie den Link, legen Sie ein
Passwort fest und melden Sie sich an. Die Übersicht zeigt „Alles in Ordnung“.

Ohne Rückfragen: `deploy/compose/setup.sh --yes --public-url https://tickets.example.test --admin-email a@example.test --admin-name "Alex"`

Zum Ausprobieren auf dem eigenen Rechner: `--public-url http://localhost:8080`.

## Alltag
| Aufgabe | Befehl (im Ordner `bestix`) |
|---|---|
| Läuft alles? | `deploy/compose/healthcheck.sh` |
| Neuen Stand holen (samt neuen Betriebsskripten) | `deploy/compose/update.sh` |
| Bestimmter Stand | `deploy/compose/update.sh --tag sha-<kurzer Commit>` |
| Zurück zum vorherigen Stand | `deploy/compose/update.sh --rollback` |
| Sichern | `deploy/compose/backup.sh` (nach `backups/`) |
| Sicherung zurückspielen | `deploy/compose/restore.sh backups/<Datei>` (sichert vorher den jetzigen Stand; `--no-backup` nur bei kaputter Datenbank) |
| Ausgesperrt / Passwort weg | `deploy/compose/admin.sh link --email <Adresse>` |
| Einrichtung abgebrochen oder noch kein Konto | `deploy/compose/update.sh`, dann `deploy/compose/admin.sh create --email <Adresse> --name <Name> --admin` |

Vor jedem Wechsel des Stands sichert `update.sh` die Datenbank selbst. Sicherungen regelmäßig (z. B. per cron)
und auf einen zweiten Ort kopieren ist Ihre Aufgabe.

`update.sh` ohne Option holt zuerst die neuen Betriebsskripte, hält den Ordner klein (nur Branch `deploy`, ohne
Geschichte; auch ein früher vollständig geklonter Ordner wird verkleinert) und startet dann den neuesten Stand.
Eigene Änderungen oder Commits an den Betriebsdateien brechen das Update ab, `.env` und `backups/` bleiben.
Installationen von vor dieser Funktion holen die Skripte einmalig mit `git pull && deploy/compose/update.sh`.

## Rückweg vor die Veranstalter-Version

Die Version mit Veranstaltern ändert die Datenbank. Der Stand davor startet darauf nicht: Für diesen einen Schritt
zurück erst `deploy/compose/update.sh --rollback` und dann die vor dem Update angelegte Sicherung mit
`deploy/compose/restore.sh` zurückspielen. Spätere Stände starten auch auf einer neueren Datenbank.

## Datenschlüssel
Käuferdaten liegen verschlüsselt in der Datenbank. Der Schlüssel steht als `BESTIX_DATA_KEY` in `.env`
(`setup.sh` erzeugt ihn, `update.sh` legt ihn bei älteren Installationen an); alternativ liest der Dienst ihn aus
der Datei in `BESTIX_DATA_KEY_FILE` (Container-Secret). **Ohne den Schlüssel sind die Daten verloren.** Bewahren
Sie eine Kopie getrennt von den Sicherungen auf. Mit einem anderen Schlüssel startet der Dienst nicht.

Einen weiteren Veranstalter legt an, wer den Server betreibt:
`deploy/compose/admin.sh` gilt nur für Personen, daher
`docker compose --env-file .env -f deploy/compose/compose.yaml exec app /usr/local/bin/bestix organizer create --name "Name"`.

Den Aufbau der Rechnungsnummer legt ebenfalls der Betrieb fest, **vor der ersten Rechnung** (danach bleibt er):
`docker compose --env-file .env -f deploy/compose/compose.yaml exec app /usr/local/bin/bestix organizer invoice-format --name "Name" --format "RE-{year}-{number:4}"`.
`{number}` ist die laufende Nummer (`{number:4}` mit mindestens vier Stellen), `{year}` das Jahr; mit `{year}` beginnt
die Zählung jedes Jahr neu, ohne läuft sie durch. Der Standard ist `RE-{year}-{number:4}`.

## Einstellungen
Öffentliche Adresse, Port und zusätzliche Proxy-Adressen stehen in `.env`:
```bash
deploy/compose/settings.sh                                              # zeigen
deploy/compose/settings.sh --set BESTIX_PUBLIC_URL=https://tickets.example.test
deploy/compose/update.sh --redeploy                                     # wirksam machen
```
Proxy-Adressen sind einzelne IP-Adressen, durch Komma getrennt; anderes wird abgelehnt (`--check` prüft auch von
Hand geänderte Werte). Vor jedem Speichern bleibt die bisherige Datei als `.env.bak.<Zeit>.<Kennung>` erhalten. Alles andere, auch der angezeigte
Name, steht in der Oberfläche unter „Einstellungen“.

## Mailversand
Bestellbestätigung mit Rechnung, Erinnerungen, Nachrichten an Teilnehmer und die Anmeldung im Kundenkonto brauchen
einen Mailserver. Tragen Sie
in `.env` zwei Zeilen ein und führen Sie `deploy/compose/update.sh --redeploy` aus:
```bash
BESTIX_SMTP_URL=smtps://benutzer:passwort@mail.example.test
BESTIX_MAIL_FROM=tickets@example.test
```
Für STARTTLS: `smtp://benutzer:passwort@mail.example.test:587?tls=required`. Sonderzeichen in Benutzer und
Passwort prozentkodiert schreiben (`@` als `%40`, `$` als `%24`). Unverschlüsselt wird nur an den eigenen Rechner
gesendet. Ohne diese Zeilen läuft alles wie bisher, nur ohne Mails und damit ohne Anmeldung im Kundenkonto; die Seite „Mails“ sagt das. Antworten gehen an
die „E-Mail für Rückfragen“ des Veranstalters. Zum Ausliefern gehören beim Absender SPF, DKIM und DMARC im DNS.
Was sich nicht zustellen ließ, zeigt die Seite „Mails“. Im Docker Swarm ist der Mailversand noch nicht vorgesehen.

## Reverse-Proxy
Beispiel für nginx: [`deploy/proxy/nginx.conf.example`](../deploy/proxy/nginx.conf.example) (TLS, Weiterleitung auf
`127.0.0.1:8080`, Bremse für Anmeldungen). Es gilt auch für den Swarm: Läuft der Proxy auf einem anderen Rechner,
im `upstream` die Adresse eines Knotens statt `127.0.0.1` eintragen.

## Assistenten (MCP)
Ein KI-Assistent verbindet sich mit `<öffentliche Adresse>/mcp`, entweder mit Anmeldung (OAuth: er öffnet die
Verwaltung, die Person wählt „Erlauben“) oder mit einem Schlüssel von der Seite „Assistent“. Für die Anmeldung muss
`BESTIX_PUBLIC_URL` genau die Adresse sein, unter der der Assistent den Dienst erreicht, mit https. Der Proxy
reicht dafür auch `/.well-known/` und `/oauth/` an Bestix weiter (im Beispiel schon so).

## Eigene Domain für den Shop
Jeder Veranstalter kann seinen Shop unter einer eigenen Domain zeigen:

1. DNS: Die Domain (zum Beispiel `tickets.example.test`) auf den Server zeigen lassen.
2. Proxy: einen weiteren `server`-Block mit eigenem Zertifikat anlegen, sonst wie im Beispiel. Wichtig ist
   `proxy_set_header Host $host;`, denn daran erkennt Bestix, welcher Shop gemeint ist.
3. Bestix: unter „Einstellungen“ → „Shop“ die Domain eintragen, speichern und „Domain prüfen“ wählen. Die Prüfung
   zeigt Namensauflösung, Zertifikat und ob unter der Domain dieser Shop erscheint. Der Dienst ruft die Domain
   dafür per https selbst auf.

Ohne eigene Domain ist der Shop unter der Adresse der Verwaltung erreichbar („Shop öffnen“).

## Docker Swarm

Voraussetzungen: ein Swarm-Manager mit `curl` und `whiptail`, eine MariaDB 11, die alle Knoten erreichen (ohne TLS),
mit leerer Datenbank und Benutzer, und davor ein TLS-Proxy.

```bash
git clone --depth 1 --single-branch --branch deploy https://github.com/MagicalWig34653/bestix.git
cd bestix
deploy/swarm/setup.sh
```

`setup.sh` fragt Datenbank, Adresse und erste Person ab, schreibt `.env` (ohne Geheimnisse), legt die Swarm-Secrets
`bestix_db_password` und `bestix_data_key` an, migriert, rollt aus und zeigt den Link für die erste Person. Einen neu
erzeugten Datenschlüssel zeigt es **einmal**: sofort getrennt von den Sicherungen aufbewahren.

| Aufgabe | Befehl |
|---|---|
| Neue Betriebsskripte holen (vor einem Update) | `git pull` |
| Neuen Stand ausrollen | `deploy/swarm/update.sh` (bestimmter Stand: `--tag sha-<Commit>`) |
| Zurück zum vorherigen Stand | `deploy/swarm/update.sh --rollback` (die Datenbank bleibt; der Stand davor steht als `BESTIX_PREVIOUS_TAG` in `.env`) |
| Einstellungen ändern | `deploy/swarm/settings.sh` (danach „Anwenden“) |
| Datenbank-Passwort wechseln | zuerst in MariaDB, dann `deploy/swarm/settings.sh --secret DB_PASSWORD` und `update.sh --force` |
| Person anlegen oder neuer Passwort-Link | `deploy/swarm/admin.sh create …` / `link --email …` (auf einem Knoten mit laufender App) |
| Sicherung / Wiederherstellen | `scripts/backup-db.sh <Ordner>` / `scripts/restore-db.sh <Ordner> <leere Datenbank>` |

Umzug von Compose: auf dem alten Server `deploy/compose/backup.sh`, die Sicherung in die externe MariaDB einspielen
und `setup.sh` in dem Ordner mit der alten `.env` starten (es übernimmt `BESTIX_DATA_KEY`); oder den Schlüssel als
`DATA_KEY=…` in eine Antwortdatei schreiben. Ohne den alten Schlüssel startet Bestix nicht.
