# Bestix

Selbst betriebener Ticketshop: Rust-Dienst, MariaDB, Svelte-Oberfläche.
Im Aufbau: Eintrittskarten werden noch nicht per Mail verschickt und haben noch keinen Code für den Einlass.

Vorhanden: Shop je Veranstalter (auch unter eigener Domain) mit Gastbestellung, Zahlung per Überweisung und
Rechnung (ZUGFeRD, XRechnung), freiwillige Kundenkonten ohne Passwort (auch für Firmen; Bestellungen, Karten als PDF,
Rechnungen), Kundengruppen mit eigenen Preisen, Mails an Käufer mit eigenen Texten, Gestaltung von Rechnung, Karte und
Teilnahmebescheinigung mit eigenen Schriften (als Muster), Zahlungen abhaken (von Hand oder mit Kontoauszug CAMT/CSV),
Storno, Erstattung, Erinnerung, Rechnungsliste mit Export (CSV, PDF), Veranstaltungen anlegen und veröffentlichen,
Auswertungen (Verkaufsstand, Vergleich mit früheren Veranstaltungen, Kampagnen-Links ohne Cookies, Wochenbericht per
Mail), Anmeldung mit Passwort oder Passkey, Personen und Gruppen mit Rechten je Veranstalter, Zugang für KI-Assistenten
(MCP, mit Anmeldung über OAuth oder mit Schlüssel), helle und dunkle Oberfläche, Betrieb mit Docker Compose oder Docker
Swarm.

- Betreiben: Branch [`deploy`](https://github.com/MagicalWig34653/bestix/tree/deploy), Anleitung in [docs/BETRIEB.md](docs/BETRIEB.md)
- Entwickeln: `make test`, `make e2e`, `make operator-test` (braucht Rust, Node 24, Docker, für `make e2e` auch Java)
- Entscheidungen: [docs/entscheidungen.md](docs/entscheidungen.md)

Lizenz: [AGPL-3.0](LICENSE), Hinweise zu übernommenen Teilen in [NOTICE](NOTICE).

![Übersicht](docs/screenshots/overview-desktop-light.png)
![Veranstaltungsseite im Shop](docs/screenshots/shop-event-mobile-light.png)
