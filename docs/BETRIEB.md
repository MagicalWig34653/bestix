# Bestix betreiben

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
| Bestimmter Stand | `deploy/compose/update.sh --tag <kurzer Commit>` |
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

## Reverse-Proxy
Beispiel für nginx: [`deploy/proxy/nginx.conf.example`](../deploy/proxy/nginx.conf.example) (TLS, Weiterleitung auf
`127.0.0.1:8080`, Bremse für Anmeldungen).

## Eigene Domain für den Shop
Jeder Veranstalter kann seinen Shop unter einer eigenen Domain zeigen:

1. DNS: Die Domain (zum Beispiel `tickets.example.test`) auf den Server zeigen lassen.
2. Proxy: einen weiteren `server`-Block mit eigenem Zertifikat anlegen, sonst wie im Beispiel. Wichtig ist
   `proxy_set_header Host $host;`, denn daran erkennt Bestix, welcher Shop gemeint ist.
3. Bestix: unter „Einstellungen“ → „Shop“ die Domain eintragen, speichern und „Domain prüfen“ wählen. Die Prüfung
   zeigt Namensauflösung, Zertifikat und ob unter der Domain dieser Shop erscheint. Der Dienst ruft die Domain
   dafür per https selbst auf.

Ohne eigene Domain ist der Shop unter der Adresse der Verwaltung erreichbar („Shop öffnen“).
