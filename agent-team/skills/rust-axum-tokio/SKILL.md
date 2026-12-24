---
name: rust-axum-tokio
description: "Bonnes pratiques Rust 1.93+ pour RedStage (Cargo workspace, Axum, Tokio haute concurrence 500-5000 Virtual Bots, bollard Docker, SQLite WAL, utoipa OpenAPI et gestion d'erreurs sans unwrap)."
---

# Skill — Rust Core (`Axum + Tokio + Bollard + SQLite`)

## Règles de conception
1. **Workspace modulaire** : découper les responsabilités par crate (`redstage-core`, `redstage-store`, `redstage-docker`, `redstage-brain`, `redstage-ai`, `redstage-swarm`, `redstage-pentest`, `redstage-server`, `redstage-cli`) avec des frontières de types propres (`serde`, `thiserror`).
2. **Zéro panic en production** : interdiction de `.unwrap()` / `.expect()` dans `src/` (autorisé uniquement dans `#[cfg(test)]`). Utiliser `?`, `Result<T, RedStageError>` et `IntoResponse` dans Axum.
3. **Haute concurrence Virtual Bots (500–5 000)** :
   - Partager un seul `reqwest::Client` (connection pool réutilisé, `pool_max_idle_per_host` réglé).
   - Isoler les cookies/tokens par acteur dans un `ActorContext` dédié (jamais de jar partagé entre Persona A et Persona B).
   - Borner la concurrence avec `tokio::sync::Semaphore` et respecter `maxRps`.
   - Agréger les latences en histogramme/vecteur trié pour calculer `P50 / P95 / P99` exacts.
4. **SQLite WAL sans bloquer Tokio** :
   - Initialiser `PRAGMA journal_mode = WAL; PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;`.
   - Exécuter les accès synchrones `rusqlite` via `tokio::task::spawn_blocking` ou pool `sqlx` SQLite.
5. **OpenAPI & WebSocket** :
   - Annoter les handlers et DTOs avec `#[utoipa::path]` et `#[derive(ToSchema)]` pour exposer `/api/openapi.json` et `/api/docs`.
   - Diffuser les événements temps réel via `tokio::sync::broadcast::Sender<LiveEvent>` vers `/ws/events` avec gestion propre du lag (`RecvError::Lagged`).

## Vérification obligatoire
Avant de clôturer toute story Rust :
```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
