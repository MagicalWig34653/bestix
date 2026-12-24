# Bestix – Betrieb

Dieser Branch enthält nur, was ein Server zum Betreiben braucht (wird aus `main` erzeugt, nicht hier ändern).

```bash
git clone --depth 1 --single-branch --branch deploy https://github.com/MagicalWig34653/bestix.git
cd bestix
deploy/compose/setup.sh
```

Docker Swarm mit externer MariaDB: `deploy/swarm/setup.sh`.

Alles Weitere: [docs/BETRIEB.md](docs/BETRIEB.md)
