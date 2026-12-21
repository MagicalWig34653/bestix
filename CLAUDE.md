# Leitplanken für dieses Repo

- **Öffentliches Repo.** Keine Kundendaten, Kundennamen, Geheimnisse oder internen Pfade in Code, Tests, Bildern,
  Doku oder Commit-Nachrichten. Testadressen nur unter `example.test`.
- **Code nur Englisch**, Texte für Menschen (Oberfläche, Anleitungen, Skript-Meldungen) Deutsch.
- **Kein Deploy, keine Eingriffe an Live-Systemen.** Keine fachlichen Funktionen ohne abgestimmte Vorgabe.
- **Test zuerst rot**, jede Funktion mit E2E-Test (`tests/e2e.rs`, `e2e/browser.mjs`).
- Jede Funktion gibt es in der Oberfläche und per MCP (Ausnahmen in `docs/entscheidungen.md`); Regeln gehören in
  `src/accounts.rs` bzw. `src/settings.rs`, damit beide Wege gleich prüfen.
- Migrationen nur ergänzend (Rückweg). Images immer linux/amd64 und linux/arm64.
- Entscheidungen in `docs/entscheidungen.md` eintragen.
- Befehle: `make test`, `make e2e`, `make image`.
