---
description: Activation de la RedStage Engineering Team (agent-team/) et règles d'exécution du dépôt RedStage.
---

# ⚡ Charte d'Exécution & Activation de `agent-team/` (RedStage)

L’équipe **RedStage Engineering Team v1** dispose de **7 rôles spécialisés** (Rust Core, Playwright/AI, Pentest défensif, UI React 100 % flat, Architecture, QA, CTO) et **21 skills**, avec un **suivi structuré par Stories** (`docs/STORIES.md`, inspiré de BMAD en version légère).

Pour toute demande relevant de l’équipe : lire `agent-team/team-config.yaml`, choisir la route pertinente ou l’alias demandé (`@cto`, `@architect`, `@rust-core`, `@sim-ai`, `@security`, `@ux-ui`, `@qa-reviewer`), puis lire la fiche et seulement les `SKILL.md` utiles dans `agent-team/skills/`. Appliquer les règles du dépôt avant toute procédure générique. **Aucun commit ou push automatique.**

## Lois d'Airain (toujours actives)
1. **Zéro code sans GO explicite** (`agent-team/rules/01-execution-gates.md`) : sur chaque nouveau lot ou nouvelle story (`docs/STORIES.md`), proposer d’abord le plan clair + critères d’acceptation et attendre le **GO** utilisateur avant de modifier le code.
2. **Maquette UI validée AVANT tout code Frontend** (`agent-team/workflows/ui-screen-delivery.md`) : `@ux-ui` propose une maquette haute-fidélité validée avant d’écrire un nouvel écran ou une refonte React dans `web/`.
3. **Interdits UI absolus** (`agent-team/rules/04-ui-strict-prohibitions.md`) — **Ne JAMAIS utiliser** :
   - de **liseré / barre d’accentuation latérale ou asymétrique** sur les cartes ou items (`border-left`, `border-inline-start`, `box-shadow: inset ... 0 0`, pseudo-élément `::before` coloré en bordure) ;
   - de **dégradés de couleur** (`linear-gradient`, `radial-gradient`, `conic-gradient`) sur les fonds, cartes, boutons, sidebars ou bannières.
   Utiliser uniquement des **surfaces unies (flat)** et des **bordures fines uniformes (`1px solid`)**.
4. **Sécurité & Cadre Éthique non négociables** (`agent-team/rules/03-security-and-ethical-bar.md`) : Scope Guard obligatoire (`localhost`/Docker par défaut, preuve `.well-known` ou DNS TXT hors local), CLI strictement par allowlist, masquage automatique des secrets (JWT, tokens, mots de passe) dans les logs/SQLite/exports, et sondes Pentest non destructives par défaut.
5. **Preuve fraîche obligatoire** (`verification-before-completion`) : exécuter et rapporter les sorties réelles (`cargo test`, `cargo clippy`, `npm run build`, tests live sur cible Docker) avant toute déclaration de fin de story ou de lot, puis cocher l’état dans `docs/STORIES.md`.

## Contexte du dépôt courant
- **Projet** : **RedStage** (MIT) — lire `docs/ARCHITECTURE.md` et `docs/STORIES.md`.
- **Workspaces** : `crates/` (Rust 1.93+ `Axum` / `Tokio` / `bollard` / `SQLite` / `utoipa`), `workers/playwright-sim/` (Sidecar Playwright TS), `web/` (React 19 + Vite Studio 100 % flat).
