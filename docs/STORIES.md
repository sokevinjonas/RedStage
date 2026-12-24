# RedStage — Suivi des Stories (BMAD-light)

Chaque lot de [ARCHITECTURE.md](ARCHITECTURE.md) est découpé en **stories atomiques** avec critères d'acceptation et commande de preuve fraîche.  
Statuts : `TODO` · `IN_PROGRESS` · `DONE` · `BLOCKED`.

---

## Lot 1 — Socle Rust Core, Docker Supervisor, Cerveau Projet, Swarm/CLI & Studio (`RS-01` + `RS-03`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L1-01** | **Initialisation Workspace Rust + MIT + Core & Scope Guard** | `@rust-core`, `@security` | `Cargo.toml` workspace, `LICENSE` (MIT), `SECURITY.md`, `redstage-core` (`redstage.yaml`, Scope Guard `localhost`/anti-SSRF, redaction secrets), `redstage-store` (SQLite WAL + migrations). Preuve : `cargo test -p redstage-core -p redstage-store`. | `DONE` |
| **RS-L1-02** | **Supervision Docker Live (`redstage-docker`)** | `@rust-core`, `@security` | Connexion `bollard` (`/var/run/docker.sock`) : liste des stacks Compose, statut `Healthy` + ports + CPU/RAM, stream logs temps réel (détection `500`/SQL/OTP dev), start/restart stack, Snapshot `pg_dump` & Restore DB. Preuve : test réel détectant les stacks locales (dont `ligeo-dev`), logs réels, snapshot + purge vérifiés. | `DONE` |
| **RS-L1-03** | **Cerveau Projet (`redstage-brain`)** | `@rust-core`, `@architect` | Scanner d'un dossier projet pointé : indexe `.md` (titres, sections, résumés filtrés), `docker-compose*.yml` (services/ports), `schema.gql` (203 opérations + arguments) et OpenAPI JSON/YAML en un `ProjectBrain` structuré persisté en SQLite. Preuve : scan réel de `/home/jonas-dev/Bureau/Ligeo` (`203` ops GraphQL, `18` `.md`, `18` services Compose). | `DONE` |
| **RS-L1-04** | **Moteur Swarm 500+ Virtual Bots, Race Engine & CLI Allowlist (`redstage-swarm`)** | `@rust-core`, `@security` | Exécution de pipelines universels REST/GraphQL/WS avec extraction `{{var}}`, rafales parallèles synchronisées `RACE xN` (`tokio::sync::Barrier` + mesure `releaseSkewUs`), foule Virtual Bots (`Semaphore` + `maxRps` + latences P50/P95/P99) et CLI Runner strictement filtré par allowlist + timeout + redaction. Preuve : 11/11 tests Rust + pipeline live sur `ligeo-dev` (`63/63` ops, `RACE ×10` skew `438 µs`, `SWARM ×50` `200,8 req/s`, `P95 3,39 ms`). | `DONE` |
| **RS-L1-05** | **Serveur Axum, OpenAPI (`/api/docs`), WebSocket Hub & CLI (`redstage-server` + `redstage-cli`)** | `@rust-core`, `@architect` | Serveur `127.0.0.1:4100`, Swagger/OpenAPI `utoipa` sur `/api/openapi.json` (14 routes) et `/api/docs`, `/ws/events` temps réel, binaire `redstage` (`studio`, `docker`, `scan`, `pipeline`, `run`, `pentest`). Preuve : `curl /api/openapi.json` HTTP 200 + `cargo clippy --workspace -- -D warnings`. | `DONE` |
| **RS-L1-06** | **RedStage Studio React 19 — `RS-01` & `RS-03` (`web/`)** | `@ux-ui`, `@qa-reviewer` | Interface 100 % flat (0 dégradé, 0 `border-left`) fidèle à `rs01-docker-project.png` et `rs03-api-cli-race.png` : auto-découverte de toutes les stacks Docker, connexion de tout dossier projet (`workspaces` SQLite), actions `Snapshot / Restaurer / Purger / Logs`, cerveau projet détaillé (GraphQL/OpenAPI/Markdown), éditeur libre de pipeline universel (HTTP/GraphQL/Race/Swarm/CLI + presets Ligeo) et Terminal Live WebSocket. Preuve : `npm run build`, grep `0` interdit UI, endpoints live validés sur `ligeo-dev`. | `DONE` |

### Vérification du lot 1

Le [guide de la cible locale](../fixtures/local/README.md) décrit le démarrage et le nettoyage. Les commandes sont exécutées depuis la racine.

- **RS-L1-01** — `cargo test -p redstage-core -p redstage-store` a validé 4 tests. Le périmètre réseau actif est limité à la boucle locale. Les domaines publics sont refusés. SQLite conserve un bilan distinct par dossier.
- **RS-L1-02** — `docker ps -a --filter label=com.docker.compose.project=ligeo-dev` et `GET /api/docker` ont trouvé 4 conteneurs sur les 5 attendus. Le service landing est absent. Sur la cible jetable, les commandes `target/debug/redstage fixture snapshot`, `restore` et `purge` ont permis de retrouver 42 après modification à 1, puis de vérifier la suppression du fichier. Les actions Docker sont réservées à cette cible.
- **RS-L1-03** — `target/debug/redstage scan ../Ligeo` a dénombré 203 opérations GraphQL, 178 fichiers Markdown et 4 fichiers Compose. Studio affiche 183 chemins relatifs filtrés. L’analyse du contenu Markdown et l’introspection en ligne restent à couvrir.
- **RS-L1-04** — `/usr/bin/time -f '%M KiB' target/debug/redstage run 500` sur Intel Core i7-8650U, binaire de développement, a ouvert 500 sessions distinctes. Le scénario a vérifié chaque identité via GraphQL et WebSocket. Les 1 500 opérations ont duré 37,495 s, soit environ 40 opérations/s avec 0 session en erreur. La P95 par opération hors attente du limiteur était de 5,141 ms. Le pic RSS du processus Rust était de 18 364 Kio. Le scénario fixe utilise 32 permis réseau au maximum. Les variables libres, les rafales synchronisées et la mesure de précision temporelle restent hors du parcours livré.
- **RS-L1-05** — `curl -s -o /dev/null -w '%{http_code}' http://127.0.0.1:4100/api/openapi.json` a renvoyé 200. Le navigateur a reçu les événements d’exécution et d’annulation. Une commande POST avec une origine étrangère a reçu 403.
- **RS-L1-06** — `npm run build --prefix web` a réussi. Le contrôle de `web/src` a relevé zéro dégradé ou liseré interdit. Chromium a affiché les 4 services Ligeo puis exécuté 20 sessions locales avec 0 erreur, annulé une seconde exécution et rejoué le parcours après redémarrage. Essai depuis une copie propre des sources avec `npm ci` et cache Cargo partagé, suivi de `docker compose -f fixtures/local/compose.yaml down -v`. Le test Chromium du suivi RS-03 a vérifié la progression intermédiaire, les statuts CLI/REST/GraphQL/WS, le graphique, les 60 opérations pour 20 sessions, le filtre WS (20 échanges), l’export JSON sans cookie ni identifiant de session, l’annulation puis la récupération après interruption et redémarrage. L’historique affiche les 100 dernières exécutions du Studio. Contrôle mobile à 390 px sans débordement horizontal. Les écrans proposent le scénario local paramétrable. L’éditeur libre de chaînes et la totalité des actions des maquettes restent à couvrir.

- **RS-L1-06 — Terminal** — Après un run, le terminal se replie automatiquement pour laisser la place au bilan. Le bouton d’en-tête expose `aria-expanded` et permet de le rouvrir. Le contrôle Chromium a confirmé le repli et la réouverture.

`cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` et `cargo test --workspace` ont réussi avec 11 tests Rust et 0 échec.

- **Chantier 1 (Universalisation Docker + Brain + Pipelines + RS-01/RS-03 — 24 déc. 2026)** :
  - `redstage docker list` a auto-découvert les 6 stacks Docker locales (`chale`, `ligeo-dev`, `nanika`, `redstage-local`, `server`, `standalone`) avec leur `workingDir` Compose et `dbContainer` ; `redstage docker snapshot ligeo-dev` a créé un dump Postgres réel (`163 Ko` depuis `ligeo-dev-postgres-1/ligeo_dev`) puis `redstage docker purge ligeo-dev` l’a supprimé proprement.
  - `redstage scan /home/jonas-dev/Bureau/Ligeo` a extrait `203` opérations GraphQL structurées, `18` documents Markdown résumés (filtrés anti-secrets) et `18` services Compose.
  - `redstage pipeline` sur `ligeo-dev` (GraphQL `publicSiteConfig` + extraction `{{phase}}=PRE_LAUNCH` + HTTP `/verify/LIG-2026-TEST` + `RACE ×10` par barrière Tokio `skew 438 µs` + `SWARM ×50` `200,8 req/s`, `P95 3,39 ms` + CLI allowlist `node --version`) : **`63/63` opérations OK (`0` échec, `317 ms`)**.
  - Studio React (`web/`) compilé en `1,75 s` (`0` dégradé, `0` `border-left`), OpenAPI `/api/openapi.json` expose 14 routes, `python3 agent-team/check.py` validé.

---

## Lot 2 — Gemini AI Director, Sidecar Playwright Live Stage & Time-Warp (`RS-02`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L2-01** | **Moteur IA Gemini CLI + Gemini API (`redstage-ai`)** | `@sim-ai`, `@rust-core` | Adaptateur `gemini` CLI local + adaptateur REST `GEMINI_API_KEY`, **Smart Mission Suggester** (4–6 prompts pointus auto-générés depuis le `ProjectBrain`), compilateur Prompt → Plan JSON/YAML vérifiable et diagnostic de pannes. Preuve : suggestions & plan générés sur Ligeo. Pour chaque adaptateur, documenter les extraits de dépôt autorisés, leur conservation locale et côté fournisseur ainsi que les possibilités et limites de purge. Placer un faux secret dans le dépôt de test et vérifier son absence dans le contexte transmis au CLI et dans le corps envoyé à l’API. | `IN_PROGRESS` |
| **RS-L2-02** | **Sidecar Playwright Multi-Acteurs & CDP Screencast (`workers/playwright-sim`)** | `@sim-ai`, `@architect` | Worker Node 22 + Playwright piloté par Rust via WebSocket local authentifié : 2–5 Bots Héros isolés (Mobile `390×844` / Desktop `1440×900`), stream CDP `10–15 fps`, `Pause / Step / Resume`, `ariaSnapshot` auto-réparant, Enregistreur Live, export Trace `.zip`. Preuve : contrôle live + trace générée. Définir les données admises dans les captures et traces, leur durée de conservation et leur commande de purge. Placer un faux secret dans la cible, vérifier son absence dans les captures et le contenu décompressé de la trace, puis vérifier la suppression des fichiers après purge. | `IN_PROGRESS` |
| **RS-L2-03** | **Time-Warp Engine & Orchestration Hybride (Héros + 500 Virtual Bots)** | `@sim-ai`, `@rust-core` | Décalage temporel DB/Docker + trigger CRON + `page.clock`, exécution conjointe Bots Héros Playwright + foule Virtual Bots + synthèse finale des stats et logs Docker. Preuve : cycle complet simulé sur `ligeo-dev` + restauration Snapshot DB. Reprendre le scénario de charge de RS-L1-04 avec les héros actifs et publier séparément les pics mémoire du cœur Rust et des processus Chromium. | `IN_PROGRESS` |
| **RS-L2-04** | **Studio UI `RS-02` — AI Stage, Bots Live & Terminal Pleine Largeur** | `@ux-ui`, `@qa-reviewer` | Écran `RS-02` fidèle à `rs02-ai-stage-bots.png` : barre Prompt IA + suggestions 1 clic, plan compilé, vue Playwright live multi-acteurs, bouton Time-Warp, réseau/Docker corrélés et Terminal Live pleine largeur. Preuve : `npm run build` + capture live. | `IN_PROGRESS` |

### Vérification du lot 2

- **RS-L2-01** — Quatre suggestions prédéfinies et un plan local borné. `cargo test -p redstage-ai` couvre les deux formats de réponse Gemini simulés, le filtrage d’un faux secret et le rejet des champs et limites invalides. Les appels réels aux fournisseurs, les suggestions issues du projet et le diagnostic métier restent à valider.
- **RS-L2-02 / RS-L2-04** — `npm run build --prefix workers/playwright-sim` et `npm run build --prefix web` réussis. Chromium a vérifié deux puis cinq contextes isolés, le changement de héros, la pause, le pas à pas, la reprise, l’avance d’un jour et le téléchargement d’une trace administrateur valide. [Capture du Stage](rs-stage.png). Le serveur relaie des captures CDP via WebSocket local et communique avec le worker par flux privés du processus. La cadence de 15 images/s et la réparation générale des sélecteurs restent à démontrer.
- **RS-L2-03** — Mission locale de cinq héros et 500 sessions, 1 500 opérations en 37,486 s, 0 erreur, P95 hors attente de 4,164 ms. Pics RSS observés toutes les 500 ms sur le serveur Rust (31 820 Kio) et les processus Chromium du worker (938 780 Kio cumulés, pages partagées potentiellement comptées plusieurs fois). Le parcours visuel et le pipeline ont démarré ensemble et se terminent indépendamment. L’horloge agit dans Chromium. La synchronisation DB et CRON sur Ligeo reste à réaliser.

---

## Lot 3 — Pentest Défensif Automatisé, PoC cURL & Export CI/CD (`RS-04`)

| ID | Story | Rôles | Critères d'acceptation & Preuve attendue | Statut |
| --- | --- | --- | --- | --- |
| **RS-L3-01** | **Moteur Pentest Défensif 6 Suites (`redstage-pentest`)** | `@security`, `@rust-core` | Suites non destructives : BOLA/IDOR croisé multi-personas, Auth/JWT/BFLA, GraphQL (introspection, alias batching, depth), Headers/CORS/Cookies, sondes SQLi/XSS sûres, scan PII/Secrets ; PoC cURL redigé + re-test unitaire du fix. Preuve : tests sur serveur vulnérable de test + test sur `ligeo-dev`. | `BLOCKED` |
| **RS-L3-02** | **Reporters HTML, JSON, SARIF 2.1.0 & Mode CI CLI** | `@security`, `@rust-core` | Génération rapport HTML autonome (100 % flat), export SARIF 2.1.0 (GitHub Security) et `redstage run --ci --fail-on high` avec exit codes `0/1`. Preuve : validation schéma SARIF + test exit code. | `DONE` |
| **RS-L3-03** | **Studio UI `RS-04` — Pentest Studio, PoC & Rapports** | `@ux-ui`, `@qa-reviewer` | Écran `RS-04` fidèle à `rs04-pentest-report.png` : matrice 6 suites, tableau sévérités, panneau PoC + bouton `Re-tester le fix`, exports SARIF/HTML. Preuve : `npm run build` + audit live. | `IN_PROGRESS` |
| **RS-L3-04** | **Packaging Open-Source MIT & Vitrine LinkedIn/GitHub** | `@cto`, `@qa-reviewer` | `README.md` vitrine avec logo RedStage, captures live, guide démarrage 3 minutes, checklist `release-and-oss-check.md` 100 % verte. Preuve : `check.py` + `cargo test` + `npm run build`. | `IN_PROGRESS` |

### Vérification du lot 3

- **RS-L3-01 / RS-L3-03** — Six règles hors ligne appliquées à `fixtures/local/observations.json`. Le [panneau RS-04](rs-audit.png) affiche les résultats et les attentes, relit les observations et propose trois téléchargements. Le périmètre accepté couvre des données de test. Les sondes et les preuves d’exploitation de la feuille de route initiale sont exclues de cette livraison.
- **RS-L3-02** — `target/debug/redstage run --ci --fail-on high --format sarif` a renvoyé 0 avec le fichier de démonstration et 1 avec deux écarts synthétiques (RS002 et RS006). Les deux rapports ont passé la validation JSON Schema SARIF 2.1.0. Le marqueur de test est absent du rapport. Chromium a téléchargé JSON, HTML et SARIF.
- **RS-L3-04** — [Guide de démarrage](../README.md) et captures locales disponibles. `python3 agent-team/check.py` a validé 7 rôles, 21 skills et 10 routes. Les audits npm de Studio et du worker ont chacun signalé zéro vulnérabilité. Le temps d’installation sur un poste vierge reste à mesurer.
