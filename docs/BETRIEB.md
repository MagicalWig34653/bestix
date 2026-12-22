# Bestix betreiben

## Voraussetzungen
Ein Linux-Server (amd64 oder arm64) mit Docker und Docker Compose v2, `git`, und ein TLS-Reverse-Proxy
(z. B. nginx, Caddy, Zoraxy) für Ihre Adresse.

## Einrichten
```bash
git clone --branch deploy https://github.com/MagicalWig34653/bestix.git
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
| Neuen Stand holen | `git pull && deploy/compose/update.sh` |
| Bestimmter Stand | `deploy/compose/update.sh --tag <kurzer Commit>` |
| Zurück zum vorherigen Stand | `deploy/compose/update.sh --rollback` |
| Sichern | `deploy/compose/backup.sh` (nach `backups/`) |
| Sicherung zurückspielen | `deploy/compose/restore.sh backups/<Datei>` (sichert vorher den jetzigen Stand; `--no-backup` nur bei kaputter Datenbank) |
| Ausgesperrt / Passwort weg | `deploy/compose/admin.sh link --email <Adresse>` |
| Einrichtung abgebrochen oder noch kein Konto | `deploy/compose/update.sh`, dann `deploy/compose/admin.sh create --email <Adresse> --name <Name> --admin` |

Vor jedem Wechsel des Stands sichert `update.sh` die Datenbank selbst. Sicherungen regelmäßig (z. B. per cron)
und auf einen zweiten Ort kopieren ist Ihre Aufgabe.

## Einstellungen
In `.env` (danach `deploy/compose/update.sh --tag <aktueller Stand>`): öffentliche Adresse, Port, zusätzliche
Proxy-Adressen (`BESTIX_TRUSTED_PROXIES`). Alles andere, auch der angezeigte Name, steht in der Oberfläche unter
„Einstellungen“.
