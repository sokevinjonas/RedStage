# RedStage — Suivi des Stories (BMAD-light)

Chaque lot de [ARCHITECTURE.md](ARCHITECTURE.md) est découpé en **stories atomiques** avec critères d'acceptation et commande de preuve fraîche.  
Statuts : `TODO` · `IN_PROGRESS` · `DONE` · `BLOCKED`.

---

## Lot 1 — Socle Rust Core, Docker Supervisor, Cerveau Projet, Swarm/CLI & Studio (`RS-01` + `RS-03`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L1-01** | **Initialisation Workspace Rust + MIT + Core & Scope Guard** | `@rust-core`, `@security` | `Cargo.toml` workspace, `LICENSE` (MIT), `SECURITY.md`, `redstage-core` (`redstage.yaml`, Scope Guard `localhost`/anti-SSRF, redaction secrets), `redstage-store` (SQLite WAL + migrations). Preuve : `cargo test -p redstage-core -p redstage-store`. | `DONE` |
| **RS-L1-02** | **Supervision Docker Live (`redstage-docker`)** | `@rust-core`, `@security` | Connexion `bollard` (`/var/run/docker.sock`) : liste des stacks Compose, statut `Healthy` + ports + CPU/RAM, stream logs temps réel (détection `500`/SQL/OTP dev), start/restart stack, Snapshot `pg_dump` & Restore DB. Preuve : test réel détectant les 5 conteneurs `ligeo-dev`. Livrer une cible Compose jetable avec API et identités synthétiques, démarrable et nettoyable depuis un clone propre. Pour les sauvegardes, documenter les données admises, la durée de conservation et la commande de purge. Vérifier la purge après un essai de restauration. | `BLOCKED` |
| **RS-L1-03** | **Cerveau Projet (`redstage-brain`)** | `@rust-core`, `@architect` | Scanner d'un dossier projet pointé : indexe `.md`, `docker-compose*.yml`, `schema.gql` / introspection GraphQL live et OpenAPI JSON/YAML en un `ProjectBrain` structuré persisté en SQLite. Preuve : scan réel de `/home/jonas-dev/Bureau/Ligeo` (`>= 200` ops GraphQL + `.md`). | `IN_PROGRESS` |
| **RS-L1-04** | **Moteur Swarm 500+ Virtual Bots, Race Engine & CLI Allowlist (`redstage-swarm`)** | `@rust-core`, `@security` | Exécution de chaînes REST/GraphQL/WS avec extraction `{{var}}`, rafales parallèles `RACE xN`, foule Virtual Bots (`Semaphore` + `maxRps` + latences P50/P95/P99) et CLI Runner strictement filtré par allowlist + timeout + redaction. Preuve : tests unitaires + benchmark local 500 tâches concurrentes. Sur la cible Compose, exercer 500 sessions isolées et vérifier leur identité. Publier la commande, la machine, le scénario HTTP/WS, sa durée, le débit obtenu, le taux d’erreur, la P95 et le pic mémoire du cœur Rust. Traiter les 30–60 Mo et la précision à la microseconde comme des hypothèses à mesurer. Pour la précision temporelle, préciser le point de mesure et rapporter les écarts observés. | `BLOCKED` |
| **RS-L1-05** | **Serveur Axum, OpenAPI (`/api/docs`), WebSocket Hub & CLI (`redstage-server` + `redstage-cli`)** | `@rust-core`, `@architect` | Serveur `127.0.0.1:4100`, Swagger/OpenAPI `utoipa` sur `/api/openapi.json` et `/api/docs`, `/ws/events` temps réel, binaire `redstage` (`studio`, `scan`, `run`). Preuve : `curl /api/openapi.json` HTTP 200 + `cargo clippy --workspace -- -D warnings`. | `DONE` |
| **RS-L1-06** | **RedStage Studio React 19 — `RS-01` & `RS-03` (`web/`)** | `@ux-ui`, `@qa-reviewer` | Interface 100 % flat (0 dégradé, 0 `border-left`) fidèle à `rs01-docker-project.png` et `rs03-api-cli-race.png` : connexion Docker live, veille logs, cerveau projet `.md`/API, éditeur pipeline API/CLI/Race et Terminal Live WebSocket. Preuve : `npm run build`, grep 0 interdit UI, test live connecté à `ligeo-dev`. Depuis un clone propre, démarrer la cible Compose livrée, exécuter un pipeline dans le Studio et observer son résultat. Annuler une deuxième exécution, redémarrer RedStage, puis vérifier qu’un nouveau pipeline aboutit et nettoyer la cible. | `BLOCKED` |

### Vérification du lot 1

Le [guide de la cible locale](../fixtures/local/README.md) décrit le démarrage et le nettoyage. Les commandes sont exécutées depuis la racine.

- **RS-L1-01** — `cargo test -p redstage-core -p redstage-store` a validé 4 tests. Le périmètre réseau actif est limité à la boucle locale. Les domaines publics sont refusés. SQLite conserve un bilan distinct par dossier.
- **RS-L1-02** — `docker ps -a --filter label=com.docker.compose.project=ligeo-dev` et `GET /api/docker` ont trouvé 4 conteneurs sur les 5 attendus. Le service landing est absent. Sur la cible jetable, les commandes `target/debug/redstage fixture snapshot`, `restore` et `purge` ont permis de retrouver 42 après modification à 1, puis de vérifier la suppression du fichier. Les actions Docker sont réservées à cette cible.
- **RS-L1-03** — `target/debug/redstage scan ../Ligeo` a dénombré 203 opérations GraphQL, 178 fichiers Markdown et 4 fichiers Compose. L’index actuel conserve des compteurs locaux. Le détail des documents et l’introspection en ligne restent à couvrir.
- **RS-L1-04** — `/usr/bin/time -f '%M KiB' target/debug/redstage run 500` sur Intel Core i7-8650U, binaire de développement, a ouvert 500 sessions distinctes. Le scénario a vérifié chaque identité via GraphQL et WebSocket. Les 1 500 opérations ont duré 37,495 s, soit environ 40 opérations/s avec 0 session en erreur. La P95 par opération hors attente du limiteur était de 5,141 ms. Le pic RSS du processus Rust était de 18 364 Kio. Le scénario fixe utilise 32 permis réseau au maximum. Les variables libres, les rafales synchronisées et la mesure de précision temporelle restent hors du parcours livré.
- **RS-L1-05** — `curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:4100/api/openapi.json` a renvoyé 200. Le navigateur a reçu les événements d’exécution et d’annulation. Une commande POST avec une origine étrangère a reçu 403.
- **RS-L1-06** — `npm run build --prefix web` a réussi. Le contrôle de `web/src` a relevé zéro dégradé ou liseré interdit. Chromium a affiché les 4 services Ligeo puis exécuté 20 sessions locales avec 0 erreur, annulé une seconde exécution et rejoué le parcours après redémarrage. Essai depuis une copie propre des sources avec `npm ci` et cache Cargo partagé, suivi de `docker compose -f fixtures/local/compose.yaml down -v`. Les écrans proposent le scénario local paramétrable. L’éditeur libre de chaînes et la totalité des actions des maquettes restent à couvrir.

`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et `cargo test --workspace` ont réussi avec 6 tests Rust et 0 échec.

---

## Lot 2 — Gemini AI Director, Sidecar Playwright Live Stage & Time-Warp (`RS-02`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L2-01** | **Moteur IA Gemini CLI + Gemini API (`redstage-ai`)** | `@sim-ai`, `@rust-core` | Adaptateur `gemini` CLI local + adaptateur REST `GEMINI_API_KEY`, **Smart Mission Suggester** (4–6 prompts pointus auto-générés depuis le `ProjectBrain`), compilateur Prompt → Plan JSON/YAML vérifiable et diagnostic de pannes. Preuve : suggestions & plan générés sur Ligeo. Pour chaque adaptateur, documenter les extraits de dépôt autorisés, leur conservation locale et côté fournisseur ainsi que les possibilités et limites de purge. Placer un faux secret dans le dépôt de test et vérifier son absence dans le contexte transmis au CLI et dans le corps envoyé à l’API. | `TODO` |
| **RS-L2-02** | **Sidecar Playwright Multi-Acteurs & CDP Screencast (`workers/playwright-sim`)** | `@sim-ai`, `@architect` | Worker Node 22 + Playwright piloté par Rust via WebSocket local authentifié : 2–5 Bots Héros isolés (Mobile `390×844` / Desktop `1440×900`), stream CDP `10–15 fps`, `Pause / Step / Resume`, `ariaSnapshot` auto-réparant, Enregistreur Live, export Trace `.zip`. Preuve : contrôle live + trace générée. Définir les données admises dans les captures et traces, leur durée de conservation et leur commande de purge. Placer un faux secret dans la cible, vérifier son absence dans les captures et le contenu décompressé de la trace, puis vérifier la suppression des fichiers après purge. | `TODO` |
| **RS-L2-03** | **Time-Warp Engine & Orchestration Hybride (Héros + 500 Virtual Bots)** | `@sim-ai`, `@rust-core` | Décalage temporel DB/Docker + trigger CRON + `page.clock`, exécution conjointe Bots Héros Playwright + foule Virtual Bots + synthèse finale des stats et logs Docker. Preuve : cycle complet simulé sur `ligeo-dev` + restauration Snapshot DB. Reprendre le scénario de charge de RS-L1-04 avec les héros actifs et publier séparément les pics mémoire du cœur Rust et des processus Chromium. | `TODO` |
| **RS-L2-04** | **Studio UI `RS-02` — AI Stage, Bots Live & Terminal Pleine Largeur** | `@ux-ui`, `@qa-reviewer` | Écran `RS-02` fidèle à `rs02-ai-stage-bots.png` : barre Prompt IA + suggestions 1 clic, plan compilé, vue Playwright live multi-acteurs, bouton Time-Warp, réseau/Docker corrélés et Terminal Live pleine largeur. Preuve : `npm run build` + capture live. | `TODO` |

---

## Lot 3 — Pentest Défensif Automatisé, PoC cURL & Export CI/CD (`RS-04`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L3-01** | **Moteur Pentest Défensif 6 Suites (`redstage-pentest`)** | `@security`, `@rust-core` | Suites non destructives : BOLA/IDOR croisé multi-personas, Auth/JWT/BFLA, GraphQL (introspection, alias batching, depth), Headers/CORS/Cookies, sondes SQLi/XSS sûres, scan PII/Secrets ; PoC cURL redigé + re-test unitaire du fix. Preuve : tests sur serveur vulnérable de test + test sur `ligeo-dev`. | `TODO` |
| **RS-L3-02** | **Reporters HTML, JSON, SARIF 2.1.0 & Mode CI CLI** | `@security`, `@rust-core` | Génération rapport HTML autonome (100 % flat), export SARIF 2.1.0 (GitHub Security) et `redstage run --ci --fail-on high` avec exit codes `0/1`. Preuve : validation schéma SARIF + test exit code. | `TODO` |
| **RS-L3-03** | **Studio UI `RS-04` — Pentest Studio, PoC & Rapports** | `@ux-ui`, `@qa-reviewer` | Écran `RS-04` fidèle à `rs04-pentest-report.png` : matrice 6 suites, tableau sévérités, panneau PoC + bouton `Re-tester le fix`, exports SARIF/HTML. Preuve : `npm run build` + audit live. | `TODO` |
| **RS-L3-04** | **Packaging Open-Source MIT & Vitrine LinkedIn/GitHub** | `@cto`, `@qa-reviewer` | `README.md` vitrine avec logo RedStage, captures live, guide démarrage 3 minutes, checklist `release-and-oss-check.md` 100 % verte. Preuve : `check.py` + `cargo test` + `npm run build`. | `TODO` |
