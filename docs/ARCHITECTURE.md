# RedStage — Architecture Technique v3 (Option A : Rust Core + Sidecar Playwright + React Studio)

- **Projet** : **RedStage** — Plateforme open-source unifiée de **Simulation Multi-Bots IA (500–5 000 acteurs)**, **Live Stage Playwright temps réel**, **Orchestration API/CLI/Docker** et **Pentest Défensif Automatisé**
- **Licence** : **MIT**
- **Répertoire** : `/home/jonas-dev/Bureau/RedStage`
- **Objectif** : Connecter RedStage à **n’importe quel projet** (NestJS/GraphQL, Laravel, Next.js, Go, Django, SPA, microservices Docker) **sans modifier son code source**, pour exécuter en quelques minutes des simulations réalistes complètes (création de 500+ comptes, cycle métier complet avec avance rapide du temps, stress-test concurrence et audit sécurité défensif).

---

## 1. Vue d’ensemble de l’architecture (Option A — Haute Performance)

RedStage adopte une architecture **hybride de niveau industriel** (à l’image de Tauri, Biome ou k6) :
- **Un cœur haute performance en Rust (`Tokio` + `Axum`)** qui gère toute la concurrence lourde (500 à 5 000 Virtual Bots API/WS dans ~30–60 Mo de RAM, rafales *Race Conditions* à la microseconde, moteur Pentest, supervision Docker live, base SQLite embarquée, API OpenAPI, Terminal Live WebSocket et orchestration Gemini).
- **Un worker sidecar Playwright léger en TypeScript (`workers/playwright-sim`)** piloté par Rust via JSON-RPC/WebSocket local **uniquement pour les 2 à 5 « Bots Héros » visuels** (vrais navigateurs Chromium, flux vidéo CDP Screencast en direct, `page.clock`, `ariaSnapshot` auto-réparant, Enregistreur Live et export Playwright Trace `.zip`).
- **Une interface Studio Web 100 % flat (`web/`, React 19 + Vite)** compilée en statique et servie directement par le serveur Rust sur un port unique (`http://localhost:4100`).

```mermaid
flowchart LR
    subgraph Target["Projet Cible (Docker Compose Local / Staging)"]
        TDocker["Conteneurs Docker\nAPI · DB · Redis · Web · Admin"]
        TFiles["Dossier Projet Pointé\n.md · docker-compose.yml · schema.gql · OpenAPI"]
    end

    subgraph RedStage["RedStage — Workspace Hybride (MIT)"]
        UI["web/ — RedStage Studio\nReact 19 · Vite · 100 % Flat\nServi sur :4100"]

        subgraph RustCore["Cœur Rust (Cargo Workspace · Tokio + Axum)"]
            Server["redstage-server\nAxum HTTP · WS Hub · utoipa OpenAPI (/api/docs)"]
            Store["redstage-store\nSQLite embarqué (.redstage/redstage.db)"]
            Docker["redstage-docker\nbollard (/var/run/docker.sock)\nHealth · Logs Watch · Snapshot · Time-Warp"]
            Brain["redstage-brain\nScanner dossier (.md + GraphQL + OpenAPI)"]
            AI["redstage-ai\nGemini CLI (local) + Gemini API\nPrompt -> Plan · Suggestions · Auto-Diagnostic"]
            Swarm["redstage-swarm\n500-5000 Virtual Bots (reqwest + tungstenite)\nRace Engine xN · CLI Allowlist"]
            Pentest["redstage-pentest\nScope Guard · BOLA/IDOR · BFLA · GraphQL · JWT · PII"]
            Cli["redstage-cli\nredstage studio · scan · run · pentest · --ci"]
        end

        PW["workers/playwright-sim (Node 22 + Playwright)\n2-5 Bots Héros visuels · CDP Screencast · Trace .zip"]
    end

    UI <-->|"HTTP + WS (Live Terminal & CDP)"| Server
    Cli --> Server
    Server --> Store
    Server --> Docker
    Server --> Brain
    Server --> AI
    Server --> Swarm
    Server --> Pentest
    Server <-->|"JSON-RPC / WS local"| PW

    Docker <-->|"docker.sock"| TDocker
    Brain --> TFiles
    Swarm <-->|"HTTP / GQL / WS (500+ bots)"| TDocker
    Pentest <-->|"Sondes contrôlées"| TDocker
    PW <-->|"Chromium Multi-Contextes"| TDocker
```

---

## 2. Arborescence du dépôt (`/home/jonas-dev/Bureau/RedStage`)

```text
RedStage/
├── Cargo.toml                     # Cargo Workspace Rust (edition 2024, Rust 1.93+)
├── LICENSE                        # Licence MIT
├── README.md                      # Documentation vitrine GitHub / LinkedIn
├── SECURITY.md                    # Cadre éthique, Scope Guard & divulgation
├── docs/
│   ├── ARCHITECTURE.md            # Ce document d'architecture v3
│   └── mockups/                   # 4 planches UI validées (100 % flat)
│       ├── rs01-docker-project.png
│       ├── rs02-ai-stage-bots.png
│       ├── rs03-api-cli-race.png
│       └── rs04-pentest-report.png
├── crates/
│   ├── redstage-core/             # Modèles partagés, redstage.yaml, Scope Guard, redaction secrets, SARIF/HTML
│   ├── redstage-store/            # SQLite embarqué (rusqlite / sqlx), migrations, runs, findings, snapshots
│   ├── redstage-docker/           # Supervision bollard : stacks, health, CPU/RAM, logs live, pg_dump/restore, Time-Warp
│   ├── redstage-brain/            # Indexation dossier projet (.md, GraphQL SDL, OpenAPI JSON/YAML, Docker Compose)
│   ├── redstage-ai/               # Adaptateurs Gemini CLI (local) + Gemini API (REST/@google) : suggestions, plans, diagnostics
│   ├── redstage-swarm/            # Moteur 500–5 000 Virtual Bots (HTTP/GQL/WS), Race Engine xN, CLI runner allowlist
│   ├── redstage-pentest/          # 6 suites défensives OWASP/GraphQL/IDOR/JWT/CORS/PII + générateur PoC cURL
│   ├── redstage-server/           # Serveur Axum (:4100), WebSocket Terminal/CDP Hub, utoipa Swagger (/api/docs)
│   └── redstage-cli/              # Binaire CLI `redstage` (studio, scan, run, pentest, --ci)
├── workers/
│   └── playwright-sim/            # Sidecar TypeScript minimal (~400 lignes) : Playwright multi-acteurs + CDP Screencast + ariaSnapshot
└── web/                           # Studio UI React 19 + Vite + TypeScript (100 % flat, 0 dégradé, 0 border-left)
```

---

## 3. Décisions d’Architecture (ADR)

### ADR-01 — Cœur Rust (`Axum + Tokio`) + Sidecar Playwright (TS)
- **Contexte** : RedStage doit simuler **500 à 5 000 acteurs simultanés**, déclencher des rafales *race condition* précises à la microseconde, surveiller Docker en temps réel et offrir une simulation navigateur Playwright en direct sur un simple PC portable.
- **Décision** : Tout le moteur d’exécution massif, le serveur HTTP/WS, Docker (`bollard`), SQLite, l’API OpenAPI (`utoipa`) et le Pentest sont écrits en **Rust**. Seul le pilotage navigateur visuel (2–5 Bots Héros) est délégué au sidecar **`workers/playwright-sim`** (Playwright officiel Node.js 22) via un protocole JSON-RPC sur WebSocket local authentifié par un token éphémère généré au démarrage.
- **Bénéfices** : Consommation RAM minimale (~30–60 Mo pour 500+ Virtual Bots), concurrence réelle sans GC pause, et conservation à 100 % de l’écosystème Playwright officiel (locators, auto-wait, `page.clock`, `ariaSnapshot`, Trace `.zip`).

### ADR-02 — Exécution Hybride à 2 Vitesses (500+ Utilisateurs réalistes)
- **Problème** : 500 navigateurs Chromium simultanés consommeraient ~80–100 Go de RAM.
- **Solution** :
  1. **Bots Héros visuels (2 à 5 navigateurs Playwright)** : ex. `1 Admin Bot` (Desktop `1440×900`) + `2–4 Player Bots` (Mobile `390×844`) diffusés en direct via CDP Screencast (`10–15 fps`) pour valider le vrai DOM, les formulaires, la console JS et les WebSockets.
  2. **Foule de Virtual Bots Rust (`redstage-swarm`, 50 à 5 000 acteurs Tokio)** : chaque bot possède sa propre identité, sa session/cookie isolée, son profil comportemental (*fair-play 70 %*, *contestataire 15 %*, *lent 10 %*, *sonde sécu 5 %*) et appelle les **vrais endpoints** HTTP/GraphQL/WebSocket du serveur cible avec contrôle de cadence (`concurrency`, `maxRps`).
  3. **Agrégation finale** : stats complètes (inscriptions réussies, matchs joués, litiges arbitrés, latence P50/P95/P99, taux d’erreur, logs `500`/SQL captés dans Docker et vérification du grand livre DB).

### ADR-03 — Moteur IA « Chef d’Orchestre » (Gemini CLI local + Gemini API)
- **Contexte** : L’utilisateur pointe simplement le **dossier racine du projet cible** (ex. `/home/jonas-dev/Bureau/Ligeo`) et veut des simulations pilotées en langage naturel sans coûter des milliers d’appels LLM.
- **Double adaptateur officiel** :
  1. **`Gemini CLI` (local par défaut)** : invoque officiellement le binaire `gemini` déjà installé sur la machine dans le répertoire cible — zéro clé API additionnelle en local, accès natif au contexte du dépôt.
  2. **`Gemini API` (REST `generativelanguage.googleapis.com` via `GEMINI_API_KEY`)** : appels structurés rapides (`gemini-2.5-flash` / `gemini-2.5-pro`) directement depuis Rust (`reqwest`), idéal pour la CI/CD et les utilisateurs sans Gemini CLI.
- **4 responsabilités strictes** :
  1. **Cartographie Projet (*Project Brain*)** : lecture `.md` + `docker-compose*.yml` + GraphQL SDL/introspection + OpenAPI JSON/YAML.
  2. **Smart Mission Suggester** : propose automatiquement 4 à 6 prompts pointus adaptés au projet dès la connexion.
  3. **Compilateur de Mission** : traduit le prompt en **Plan structuré JSON/YAML vérifiable** (jamais d’exécution aveugle, uniquement sur de vrais endpoints issus du schéma).
  4. **Self-Healing & Root-Cause Diagnostic** : répare un sélecteur UI cassé via `ariaSnapshot` et explique toute `500`/faille en croisant capture + requête + log Docker.

### ADR-04 — Supervision Docker-First & Moteur Time-Warp
- **Connexion via `bollard` (`/var/run/docker.sock`)** :
  - Détection automatique des stacks Compose (`com.docker.compose.project`) et de leurs conteneurs, ports, `Healthcheck`, CPU et RAM.
  - Blocage préventif si un conteneur critique est arrêté ou `unhealthy` (+ bouton `Démarrer / Redémarrer`).
  - Veille live (`logs -f`) corrélée à la timeline des bots : détection instantanée des `ERROR:` SQL, `ExceptionsHandler` / `500` et lecture propre des **OTP de développement** en local.
  - **Snapshot DB (`pg_dump`) & Rollback en 1 clic** avant/après une simulation de cycle complet (500 users + saison) afin de laisser la base de développement propre.
- **Time-Warp Engine** (simuler *« le jour J arrive »* en 2 secondes au lieu d’attendre plusieurs jours) :
  1. Hook SQL/CLI autorisé dans le conteneur DB pour décaler les dates (`registration_end_at`, `start_at`, etc.) + déclenchement du worker/CRON métier ;
  2. Route horloge dev optionnelle si exposée par le projet cible ;
  3. Synchronisation `page.clock.fastForward` sur les navigateurs Playwright.

### ADR-05 — Garde-fous Sécurité & Cadre Éthique Open-Source
- **Scope Guard obligatoire** :
  - Autorisé immédiatement sur `localhost`, `127.0.0.1`, `::1` et réseaux Docker privés ;
  - Bloqué par défaut sur tout domaine public externe tant qu’une preuve de propriété n’est pas vérifiée (`.well-known/redstage-verify.txt` ou enregistrement DNS TXT `redstage-verify=<token>`).
- **Allowlist CLI stricte** : aucune exécution shell arbitraire ; uniquement les préfixes déclarés dans `redstage.yaml` (ex. `docker exec`, `psql`, `npm run`), avec timeout et **masquage automatique des secrets** (`Bearer`, JWT, cookies, mots de passe, clés API) dans les logs, SQLite et exports.
- **Mode non destructif par défaut** sur les sondes Pentest (pas de `DROP TABLE` ni DoS non borné, plafond `maxRps`).

### ADR-06 — API OpenAPI & Base SQLite Embarquée
- **SQLite local (`.redstage/redstage.db`)** : zéro service externe requis pour lancer RedStage (aucun risque de conflit de ports avec le projet testé).
- **Documentation API vivante de RedStage** : générée automatiquement en Rust via **`utoipa` + `utoipa-swagger-ui`** sur `GET /api/openapi.json` et `GET /api/docs`.

---

## 4. Protocole Temps Réel (WebSocket Hub & Terminal Live)

Le serveur Axum expose 2 canaux WebSocket dédiés :
1. **`GET /ws/events?runId=<id>`** — Flux unifié du **Terminal Live des Actions**, des métriques Docker et des résultats de bots :
   - Événements typés JSON : `docker.health`, `docker.log`, `ai.plan_ready`, `bot.action`, `swarm.progress` (ex. `342/500 inscrits · P95 62 ms`), `timewarp.applied`, `api.request`, `pentest.finding`, `run.summary`.
2. **`GET /ws/stage?runId=<id>&actor=<id>`** — Relais binaire/JSON du **CDP Screencast** du sidecar Playwright + commandes temps réel du Studio (`pause`, `resume`, `step`, `switch_actor`, `viewport`, `record_start`, `record_stop`).

---

## 5. Maquettes Haute-Fidélité Validées (100 % Flat)

Charte UI stricte de **RedStage** : Graphite `#14171D` (rail & terminaux), Studio Light `#F4F5F7`, surfaces `#FFFFFF` à bordure uniforme `1px solid #E2E6ED`, Crimson Signal `#C81E3A`, Cobalt `#1D4ED8`, Emerald `#0F766E`, Amber `#B45309`. **Zéro dégradé**, **zéro barre latérale `border-left`**.

1. **`RS-01 · Connexion Docker, Surveillance & Cerveau Projet (.md + API Doc)`** : ![RS-01](mockups/rs01-docker-project.png)
2. **`RS-02 · AI Stage Multi-Bots, Time-Warp & Terminal Live des Actions`** : ![RS-02](mockups/rs02-ai-stage-bots.png)
3. **`RS-03 · Orchestrateur API, Commandes CLI & Race Conditions`** : ![RS-03](mockups/rs03-api-cli-race.png)
4. **`RS-04 · Pentest Défensif OWASP/IDOR/GraphQL, PoC cURL & Gate CI`** : ![RS-04](mockups/rs04-pentest-report.png)

---

## 6. Contrat Projet Universel (`redstage.yaml`)

```yaml
version: 1
project: ligeo-local
rootDir: "/home/jonas-dev/Bureau/Ligeo"

scope:
  allowedHosts: ["localhost", "127.0.0.1"]
  safeMode: true
  maxRps: 40

docker:
  composeProject: "ligeo-dev"
  requiredContainers:
    - ligeo-dev-server-1
    - ligeo-dev-postgres-1
    - ligeo-dev-redis-1
    - ligeo-dev-admin-1
    - ligeo-dev-landing-1
  watchLogs: ["ligeo-dev-server-1", "ligeo-dev-postgres-1"]
  dbContainer: "ligeo-dev-postgres-1"
  dbEngine: "postgres"

knowledge:
  markdown:
    - "README.md"
    - "docs/SPEC_SAISONS_LIGEO.md"
  apiDocs:
    graphql: "http://localhost:3000/graphql"
    graphqlSdl: "server/src/schema.gql"
    openapi: "http://localhost:3000/api/docs-json"

ai:
  provider: "gemini-cli" # ou "gemini-api"
  model: "gemini-2.5-flash"

targets:
  web: "http://localhost:8080"
  admin: "http://localhost:5173"
  landing: "http://localhost:8090"
  api: "http://localhost:3000"
  ws: "ws://localhost:3000/api/v1/ws"

cli:
  allowlist: ["docker exec", "psql", "npm run"]
  timeoutMs: 60000
```

---

## 7. Plan d’Implémentation par Lots

### Lot 1 — Socle Rust Core, Supervision Docker, Cerveau Projet, Orchestrateur API/Swarm/CLI & Studio (`RS-01` + `RS-03`)
- Initialisation du Cargo Workspace (`redstage-core`, `redstage-store`, `redstage-docker`, `redstage-brain`, `redstage-swarm`, `redstage-server`, `redstage-cli`) + `LICENSE` (MIT) + `SECURITY.md`.
- **`redstage-docker`** (`bollard`) : détection des stacks Compose, statut `Healthy` + CPU/RAM, veille logs temps réel, Snapshot (`pg_dump`) & Restore DB.
- **`redstage-brain`** : scanner automatique d’un dossier projet (`.md`, `docker-compose*.yml`, `schema.gql`/introspection GraphQL, OpenAPI JSON/YAML).
- **`redstage-swarm`** : moteur HTTP/GraphQL/WebSocket + **foule Virtual Bots (500+ concurrents)** + **Race Engine ×N** + **CLI Runner sécurisé par allowlist**.
- **`redstage-server`** : API REST + **Swagger/OpenAPI auto-généré (`/api/docs`)** + WebSocket **Terminal Live** + SQLite local.
- **`web/` Studio React 19 (100 % flat)** : écrans `RS-01` (Docker + Brain + Veille logs) et `RS-03` (Pipeline API/CLI/Race + Terminal Live).
- **Preuve Lot 1** : `cargo test`, `npm run build` (`web/`), puis test réel branché sur ta stack locale `ligeo-dev` (détection des 5 conteneurs, indexation `Ligeo`, exécution réelle d’un pipeline + terminal live).

### Lot 2 — Moteur IA Gemini (CLI + API), Sidecar Playwright Live Stage & Time-Warp (`RS-02`)
- **`redstage-ai`** : double adaptateur **Gemini CLI (local)** + **Gemini API**, génération automatique de **prompts pointus suggérés** à partir du dossier projet, compilation Prompt → Plan multi-bots JSON/YAML et diagnostic d’erreurs.
- **`workers/playwright-sim`** : sidecar Node 22 + Playwright piloté par Rust via WebSocket local (2–5 Bots Héros visuels, CDP Screencast 15 fps, Pause/Step, `ariaSnapshot` auto-réparation, Enregistreur Live, export Trace `.zip`).
- **Time-Warp Engine** : décalage temporel DB/Docker + déclenchement CRON + `page.clock`, branché dans `RS-02` avec le Terminal Live pleine largeur.
- **Preuve Lot 2** : scénario prompté en français exécuté de bout en bout sur `ligeo-dev` avec bots visibles en direct + foule Virtual Bots + Time-Warp + statistiques finales + restauration DB.

### Lot 3 — Pentest Défensif Automatisé, PoC cURL & Gate CI/CD (`RS-04` + CLI)
- **`redstage-pentest`** : 6 suites défensives non destructives (`BOLA/IDOR` croisé multi-personas, `BFLA` & JWT/Auth, GraphQL depth/alias batching/introspection, Headers/CORS/Cookies, sondes SQLi/XSS sûres, fuite PII/Secrets), PoC cURL reproductible et bouton **`Re-tester le fix`**.
- **Exports & CI** : rapports **HTML autonome**, **JSON** et **SARIF 2.1.0** (GitHub Security) + commande CLI `redstage run --ci --fail-on high`.
- **Packaging Open-Source / LinkedIn** : `README.md` complet avec logo RedStage, captures live, démo reproductible et guide 3 minutes.
