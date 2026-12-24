# Règle 01 — Portes d'Exécution & Suivi par Stories

1. **Zéro code sans GO explicite** : pour toute nouvelle story (`docs/STORIES.md`), lot ou modification structurante, présenter d’abord un plan concis (fichiers impactés, risques, commande de vérification) et attendre le **GO** utilisateur avant d’écrire le code.
2. **Découpage BMAD-light par Stories** : chaque lot de `docs/ARCHITECTURE.md` est découpé en stories autonomes et vérifiables dans `docs/STORIES.md` (`TODO` → `IN_PROGRESS` → `DONE` avec preuve de commande).
3. **Preuve fraîche obligatoire** : aucune story ne passe à `DONE` sans exécution réelle et sortie vérifiée (`cargo test`, `cargo clippy`, `npm run build`, ou test live sur cible Docker).
4. **Aucun commit ou push automatique** : laisser toujours le contrôle Git à l’utilisateur.
