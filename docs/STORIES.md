# RedStage — Suivi des Stories (BMAD-light)

Chaque lot de [ARCHITECTURE.md](ARCHITECTURE.md) est découpé en **stories atomiques** avec critères d'acceptation et commande de preuve fraîche.  
Statuts : `TODO` · `IN_PROGRESS` · `DONE` · `BLOCKED`.

---

## Lot 1 — Socle Rust Core, Docker Supervisor, Cerveau Projet, Swarm/CLI & Studio (`RS-01` + `RS-03`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L1-01** | **Initialisation Workspace Rust + MIT + Core & Scope Guard** | `@rust-core`, `@security` | `Cargo.toml` workspace, `LICENSE` (MIT), `SECURITY.md`, `redstage-core` (`redstage.yaml`, Scope Guard `localhost`/anti-SSRF, redaction secrets), `redstage-store` (SQLite WAL + migrations). Preuve : `cargo test -p redstage-core -p redstage-store`. | `TODO` |
| **RS-L1-02** | **Supervision Docker Live (`redstage-docker`)** | `@rust-core`, `@security` | Connexion `bollard` (`/var/run/docker.sock`) : liste des stacks Compose, statut `Healthy` + ports + CPU/RAM, stream logs temps réel (détection `500`/SQL/OTP dev), start/restart stack, Snapshot `pg_dump` & Restore DB. Preuve : test réel détectant les 5 conteneurs `ligeo-dev`. | `TODO` |
| **RS-L1-03** | **Cerveau Projet (`redstage-brain`)** | `@rust-core`, `@architect` | Scanner d'un dossier projet pointé : indexe `.md`, `docker-compose*.yml`, `schema.gql` / introspection GraphQL live et OpenAPI JSON/YAML en un `ProjectBrain` structuré persisté en SQLite. Preuve : scan réel de `/home/jonas-dev/Bureau/Ligeo` (`>= 200` ops GraphQL + `.md`). | `TODO` |
| **RS-L1-04** | **Moteur Swarm 500+ Virtual Bots, Race Engine & CLI Allowlist (`redstage-swarm`)** | `@rust-core`, `@security` | Exécution de chaînes REST/GraphQL/WS avec extraction `{{var}}`, rafales parallèles `RACE xN`, foule Virtual Bots (`Semaphore` + `maxRps` + latences P50/P95/P99) et CLI Runner strictement filtré par allowlist + timeout + redaction. Preuve : tests unitaires + benchmark local 500 tâches concurrentes. | `TODO` |
| **RS-L1-05** | **Serveur Axum, OpenAPI (`/api/docs`), WebSocket Hub & CLI (`redstage-server` + `redstage-cli`)** | `@rust-core`, `@architect` | Serveur `127.0.0.1:4100`, Swagger/OpenAPI `utoipa` sur `/api/openapi.json` et `/api/docs`, `/ws/events` temps réel, binaire `redstage` (`studio`, `scan`, `run`). Preuve : `curl /api/openapi.json` HTTP 200 + `cargo clippy --workspace -- -D warnings`. | `TODO` |
| **RS-L1-06** | **RedStage Studio React 19 — `RS-01` & `RS-03` (`web/`)** | `@ux-ui`, `@qa-reviewer` | Interface 100 % flat (0 dégradé, 0 `border-left`) fidèle à `rs01-docker-project.png` et `rs03-api-cli-race.png` : connexion Docker live, veille logs, cerveau projet `.md`/API, éditeur pipeline API/CLI/Race et Terminal Live WebSocket. Preuve : `npm run build`, grep 0 interdit UI, test live connecté à `ligeo-dev`. | `TODO` |

---

## Lot 2 — Gemini AI Director, Sidecar Playwright Live Stage & Time-Warp (`RS-02`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L2-01** | **Moteur IA Gemini CLI + Gemini API (`redstage-ai`)** | `@sim-ai`, `@rust-core` | Adaptateur `gemini` CLI local + adaptateur REST `GEMINI_API_KEY`, **Smart Mission Suggester** (4–6 prompts pointus auto-générés depuis le `ProjectBrain`), compilateur Prompt → Plan JSON/YAML vérifiable et diagnostic de pannes. Preuve : suggestions & plan générés sur Ligeo. | `TODO` |
| **RS-L2-02** | **Sidecar Playwright Multi-Acteurs & CDP Screencast (`workers/playwright-sim`)** | `@sim-ai`, `@architect` | Worker Node 22 + Playwright piloté par Rust via WebSocket local authentifié : 2–5 Bots Héros isolés (Mobile `390×844` / Desktop `1440×900`), stream CDP `10–15 fps`, `Pause / Step / Resume`, `ariaSnapshot` auto-réparant, Enregistreur Live, export Trace `.zip`. Preuve : contrôle live + trace générée. | `TODO` |
| **RS-L2-03** | **Time-Warp Engine & Orchestration Hybride (Héros + 500 Virtual Bots)** | `@sim-ai`, `@rust-core` | Décalage temporel DB/Docker + trigger CRON + `page.clock`, exécution conjointe Bots Héros Playwright + foule Virtual Bots + synthèse finale des stats et logs Docker. Preuve : cycle complet simulé sur `ligeo-dev` + restauration Snapshot DB. | `TODO` |
| **RS-L2-04** | **Studio UI `RS-02` — AI Stage, Bots Live & Terminal Pleine Largeur** | `@ux-ui`, `@qa-reviewer` | Écran `RS-02` fidèle à `rs02-ai-stage-bots.png` : barre Prompt IA + suggestions 1 clic, plan compilé, vue Playwright live multi-acteurs, bouton Time-Warp, réseau/Docker corrélés et Terminal Live pleine largeur. Preuve : `npm run build` + capture live. | `TODO` |

---

## Lot 3 — Pentest Défensif Automatisé, PoC cURL & Export CI/CD (`RS-04`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L3-01** | **Moteur Pentest Défensif 6 Suites (`redstage-pentest`)** | `@security`, `@rust-core` | Suites non destructives : BOLA/IDOR croisé multi-personas, Auth/JWT/BFLA, GraphQL (introspection, alias batching, depth), Headers/CORS/Cookies, sondes SQLi/XSS sûres, scan PII/Secrets ; PoC cURL redigé + re-test unitaire du fix. Preuve : tests sur serveur vulnérable de test + test sur `ligeo-dev`. | `TODO` |
| **RS-L3-02** | **Reporters HTML, JSON, SARIF 2.1.0 & Mode CI CLI** | `@security`, `@rust-core` | Génération rapport HTML autonome (100 % flat), export SARIF 2.1.0 (GitHub Security) et `redstage run --ci --fail-on high` avec exit codes `0/1`. Preuve : validation schéma SARIF + test exit code. | `TODO` |
| **RS-L3-03** | **Studio UI `RS-04` — Pentest Studio, PoC & Rapports** | `@ux-ui`, `@qa-reviewer` | Écran `RS-04` fidèle à `rs04-pentest-report.png` : matrice 6 suites, tableau sévérités, panneau PoC + bouton `Re-tester le fix`, exports SARIF/HTML. Preuve : `npm run build` + audit live. | `TODO` |
| **RS-L3-04** | **Packaging Open-Source MIT & Vitrine LinkedIn/GitHub** | `@cto`, `@qa-reviewer` | `README.md` vitrine avec logo RedStage, captures live, guide démarrage 3 minutes, checklist `release-and-oss-check.md` 100 % verte. Preuve : `check.py` + `cargo test` + `npm run build`. | `TODO` |
