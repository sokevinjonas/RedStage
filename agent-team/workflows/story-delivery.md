# Workflow — Livraison par Story (BMAD-light)

1. **Sélection** : choisir la prochaine story `TODO` dans `docs/STORIES.md` et relire ses critères d’acceptation + la section correspondante de `docs/ARCHITECTURE.md`.
2. **Plan & GO** : proposer le plan d’exécution (crates/fichiers créés ou modifiés, tests prévus) et attendre le **GO** utilisateur si ce n’est pas déjà couvert par un GO de lot explicite.
3. **Implémentation** : passer la story en `IN_PROGRESS`, coder proprement en respectant les règles `01` à `04`.
4. **Preuve fraîche** : exécuter la commande de vérification réelle (`cargo test`, `cargo clippy`, `npm run build`, ou test live sur Docker).
5. **Clôture** : cocher la story `DONE` dans `docs/STORIES.md` avec la preuve exacte et passer à la story suivante.
