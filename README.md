# Bestix

Selbst betriebene Grundlage für einen Ticketshop: Rust-Dienst, MariaDB, Svelte-Oberfläche.
Im Aufbau: Verkauft werden kann noch nichts.

Vorhanden: Anmeldung mit Passwort oder Passkey, Personen und Gruppen mit Rechten je Veranstalter, Veranstaltungen anlegen und
veröffentlichen, Einstellungen, Zugang für KI-Assistenten (MCP), helle und dunkle Oberfläche, Betrieb mit
Docker Compose. Bestellung, Kontingent, Rechnung (ZUGFeRD, XRechnung) und Zahlung sind als Unterbau da, noch ohne Shop und
Oberfläche.

- Betreiben: Branch [`deploy`](https://github.com/MagicalWig34653/bestix/tree/deploy), Anleitung in [docs/BETRIEB.md](docs/BETRIEB.md)
- Entwickeln: `make test`, `make e2e`, `make operator-test` (braucht Rust, Node 24, Docker, für `make e2e` auch Java)
- Entscheidungen: [docs/entscheidungen.md](docs/entscheidungen.md)

Lizenz: [AGPL-3.0](LICENSE), Hinweise zu übernommenen Teilen in [NOTICE](NOTICE).

![Übersicht](docs/screenshots/overview-desktop-light.png)
