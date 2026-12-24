<p align="left">
  <img src="docs/assets/redstage-logo.svg" alt="RedStage" height="52" />
</p>

# RedStage — Plateforme Open-Source de Simulation Multi-Bots IA, Live Stage Playwright, Orchestration API/CLI & Pentest Défensif

**RedStage** est un studio open-source (**licence MIT**), auto-hébergé en local et connectable à **n’importe quel projet Docker / Web / REST / GraphQL / WebSocket** **sans modifier son code source**.

Il réunit dans un seul poste de pilotage propulsé par un **cœur Rust haute performance (`Axum + Tokio + bollard + SQLite`)**, un **sidecar Playwright TypeScript** et une **interface Studio React 19 (100 % flat)** ce qui demande d’ordinaire 4 outils séparés :

1. **Supervision Docker-First & Cerveau Projet (`RS-01`)** : auto-découverte de toutes les stacks Docker Compose locales, santé `Healthy` + CPU/RAM, veille live des logs, **Snapshot / Restore / Purge PostgreSQL** en 1 clic, et indexation automatique du dépôt (`.md`, `schema.gql`, OpenAPI, Compose).
2. **AI Director & Live Stage Playwright Temps Réel (`RS-02`)** : pilotez en direct **1 à 5 vrais navigateurs Chromium isolés** sur vos vraies applications locales (`Admin Desktop 1440` + `Bots Mobile 390`), cliquez directement dans le stream vidéo, capturez le **réseau + sécurité passive + console**, enregistrez automatiquement vos parcours en **`.spec.ts`**, utilisez **`Bot Auto-Explore`**, décalez le temps (**Time-Warp DB + `page.clock`**) et compilez vos prompts en français via **Local / Gemini CLI / Gemini API**.
3. **Orchestrateur Universel API, `RACE ×N`, Virtual Bots & CLI (`RS-03`)** : enchaînez `HTTP`, `GraphQL`, extraction `{{var}}` / `{{randUuid}}`, **rafales de concurrence synchronisées par `tokio::sync::Barrier` (`RACE ×2..100`)**, **foule 1 à 500 Virtual Bots** et commandes **CLI filtrées par allowlist**.
4. **Pentest Défensif Actif, PoC cURL & Gate CI SARIF (`RS-04`)** : **6 vraies suites non destructives** protégées par **Scope Guard** (`BOLA/IDOR`, `Auth/JWT alg:none/BFLA`, `GraphQL Alias Batching & Batching HTTP`, `CORS & Security Headers`, `XSS/SQLi sûres`, `Scan PII & Secrets`), **PoC `curl` redigé**, bouton **`Re-tester le fix`** et exports **JSON / HTML / SARIF 2.1.0**.

---

## Performances réelles mesurées

| Scénario mesuré (Intel Core i7-8650U, binaire dev Rust) | Résultat vérifié |
| --- | --- |
| **500 sessions concurrentes isolées** (`1 500` ops REST + GraphQL + WS) | **0 erreur · P95 `5,14 ms` · pic RSS cœur Rust `18 Mo`** |
| **Barrière de concurrence `RACE ×10`** (`tokio::sync::Barrier`) | **Écart de relâchement (skew) `438 µs`** |
| **Foule `SWARM ×50` Virtual Bots** sur API GraphQL locale | **`200,8 req/s` · P95 `3,39 ms` · 0 erreur** |
| **Audit Défensif Actif (`13` contrôles OWASP/GraphQL/CORS/PII)** | **Exécuté en `69 ms` · Export SARIF 2.1.0** |

---

## Architecture Hybride (Rust Core + Sidecar Playwright + React 19)

```mermaid
flowchart LR
    UI["web/ · RedStage Studio\nReact 19 · Vite · 100 % Flat\nhttp://127.0.0.1:4100"]

    subgraph RustCore["Cargo Workspace Rust 1.93+ (Tokio + Axum)"]
        Server["redstage-server\nAxum · WS Hub · utoipa OpenAPI (/api/docs)"]
        Docker["redstage-docker\nbollard · Health · Logs · pg_dump · Time-Warp"]
        Brain["redstage-brain\nScanner .md · GraphQL SDL · OpenAPI · Compose"]
        AI["redstage-ai\nLocal · Gemini CLI · Gemini API · BrainDigest"]
        Swarm["redstage-swarm\nPipelines · RACE xN Barrier · 500 Bots · CLI Allowlist"]
        Pentest["redstage-pentest\nScope Guard · 6 Suites OWASP · PoC · SARIF 2.1.0"]
        Store["redstage-store\nSQLite WAL (.redstage/redstage.db)"]
    end

    PW["workers/playwright-sim\nPlaywright 1.63 · CDP Stream · Recorder · Trace .zip"]
    Target["N'importe quel projet Docker / Local\nWeb · Admin · REST · GraphQL · WS · Postgres"]

    UI <-->|"HTTP + WS Live"| Server
    Server --> Docker & Brain & AI & Swarm & Pentest & Store
    Server <-->|"IPC JSON local"| PW
    Docker & Swarm & Pentest & PW <-->|"Scope Guard (localhost)"| Target
```

Documentation technique complète : [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) · Suivi des stories : [docs/STORIES.md](docs/STORIES.md)

---

## Aperçu du Studio

| Live Stage & Bots Playwright | Pentest Défensif & Rapports |
| --- | --- |
| ![Live Stage](docs/mockups/rs02-ai-stage-bots.png) | ![Pentest Défensif](docs/mockups/rs04-pentest-report.png) |

| Connexion Docker & Cerveau Projet | Orchestrateur API, Race & CLI |
| --- | --- |
| ![Docker & Projet](docs/mockups/rs01-docker-project.png) | ![API & Race](docs/mockups/rs03-api-cli-race.png) |

---

## Démarrage en 3 minutes

**Prérequis** : Rust `1.93+`, Node.js `22+`, Docker (optionnel mais recommandé pour la supervision live).

```bash
# 1. Installer le Studio React et le worker Playwright
npm ci --prefix web && npm run build --prefix web
npm ci --prefix workers/playwright-sim
workers/playwright-sim/node_modules/.bin/playwright install chromium

# 2. Lancer RedStage Studio (serveur Rust + UI + Swagger OpenAPI sur :4100)
cargo run --locked --bin redstage -- studio
```

Ouvrir ensuite :
- **RedStage Studio** : `http://127.0.0.1:4100`
- **Documentation API Swagger (20 routes)** : `http://127.0.0.1:4100/api/docs/`
- **Schéma OpenAPI JSON** : `http://127.0.0.1:4100/api/openapi.json`

---

## Utilisation en ligne de commande (CLI & CI/CD)

```bash
# Compiler le binaire CLI
cargo build --locked --bin redstage

# Auto-découvrir toutes les stacks Docker Compose locales
./target/debug/redstage docker list

# Snapshot & purge PostgreSQL d'une stack locale
./target/debug/redstage docker snapshot <stack>
./target/debug/redstage docker purge <stack>

# Indexer le cerveau d'un dépôt (.md, GraphQL, OpenAPI, Compose)
./target/debug/redstage scan /chemin/vers/mon-projet

# Exécuter un pipeline universel (HTTP + GraphQL + RACE xN + SWARM + CLI)
./target/debug/redstage pipeline mon-pipeline.yaml

# Audit Pentest Défensif Actif + sortie SARIF 2.1.0 pour GitHub Security
./target/debug/redstage pentest --live \
  --graphql http://127.0.0.1:3000/graphql \
  --web http://127.0.0.1:8090/ \
  --admin http://127.0.0.1:5173/ \
  --fail-on high --format sarif > redstage.sarif
```

---

## Moteur IA (Local · Gemini CLI · Gemini API)

RedStage supporte 3 modes d’intelligence dans **AI Stage (`RS-02`)** :
- **`Local (instantané)`** : génère des missions sur mesure et compile des plans multi-étapes sans appel externe à partir du `ProjectBrain`.
- **`Gemini CLI (local)`** : invoque le binaire officiel `gemini` installé sur votre poste avec un `BrainDigest` strictement filtré.
- **`Gemini API`** : appelle `generativelanguage.googleapis.com` via `GEMINI_API_KEY` (et optionnellement `REDSTAGE_GEMINI_MODEL`, par défaut `gemini-2.5-flash`).

> **Zéro fuite de secret vers l’IA** : tous les titres, chemins, logs et prompts passent par `redstage_core::redact_inline` avant tout appel CLI ou API (vérifié par test unitaire avec secret canari).

---

## Sécurité & Cadre Éthique

- **Scope Guard strict** : les sondes actives et le navigateur Playwright sont limités par défaut à `localhost` / `127.0.0.1` / `::1` (refus des domaines externes et des IP metadata cloud `169.254.169.254`).
- **Binding local uniquement** : le Studio écoute exclusivement sur `127.0.0.1:4100` avec contrôle `Host` / `Origin` anti-CSWSH/CSRF.
- **CLI par Allowlist** : aucun `sh -c`, aucune exécution arbitraire, redaction automatique des tokens, cookies, JWT et mots de passe.

Consulter [SECURITY.md](SECURITY.md) et la licence [LICENSE](LICENSE) (**MIT**).
