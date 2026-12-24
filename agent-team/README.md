# RedStage Engineering Team (`agent-team/`)

Équipe spécialisée de **7 rôles** et **21 skills** conçue sur mesure pour **RedStage** (Rust Core + Sidecar Playwright + React 19 Studio + Gemini CLI/API + Pentest Défensif), avec suivi léger par Stories inspiré de BMAD ([docs/STORIES.md](../docs/STORIES.md)).

## Rôles disponibles
- `@cto` — [00-cto.md](agents/00-cto.md) : Orchestration, gouvernance GO, suivi Stories & santé équipe
- `@architect` — [01-architect.md](agents/01-architect.md) : Architecture Rust / IPC Sidecar / OpenAPI / Perf 500+ bots
- `@rust-core` — [02-rust-core.md](agents/02-rust-core.md) : Implémentation crates Rust (`Axum`, `Tokio`, `bollard`, `SQLite`, `Swarm`)
- `@sim-ai` — [03-sim-ai.md](agents/03-sim-ai.md) : Sidecar Playwright (CDP Screencast, `ariaSnapshot`), Time-Warp & Gemini CLI/API
- `@security` — [04-security.md](agents/04-security.md) : Scope Guard, Allowlist CLI, Redaction secrets & Pentest Défensif
- `@ux-ui` — [05-ux-ui.md](agents/05-ux-ui.md) : Maquettes haute-fidélité & Studio React 19 (100 % flat, 0 dégradé, 0 `border-left`)
- `@qa-reviewer` — [06-qa-reviewer.md](agents/06-qa-reviewer.md) : Vérification fraîche (`cargo test`, `npm run build`, tests live Docker) & revue différentielle

## Validation du catalogue
```bash
python3 agent-team/check.py
```
