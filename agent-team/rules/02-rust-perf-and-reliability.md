# Règle 02 — Barre Performance Rust & Fiabilité Temps Réel

1. **Zéro `.unwrap()` / `.expect()` dans les chemins runtime** (`crates/` hors tests unitaires) : toute erreur réseau, Docker, SQLite, JSON ou IPC doit remonter proprement via `thiserror` / `anyhow` et être traduite en erreur HTTP/WS claire.
2. **Concurrence Tokio maîtrisée (500–5 000 Virtual Bots)** : utiliser `tokio::sync::Semaphore` + rate-limiter pour borner la concurrence, ne jamais bloquer un thread async avec une opération synchrone lourde (`spawn_blocking` obligatoire pour SQLite ou parsing lourd).
3. **SQLite en mode WAL** : activer `PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;` et versionner toutes les migrations.
4. **Contrats synchronisés** : toute route Axum exposée dans `redstage-server` doit être annotée `utoipa` pour rester synchronisée avec `/api/openapi.json` et `/api/docs`.
5. **Isolation Sidecar Playwright** : le pont JSON-RPC/WS vers `workers/playwright-sim` s’exécute exclusivement sur `127.0.0.1` avec jeton éphémère de session, timeout par étape et arrêt propre des processus Chromium à la fin ou en cas d’interruption (`SIGTERM`/`SIGINT`).
