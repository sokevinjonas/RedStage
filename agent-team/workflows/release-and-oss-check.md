# Workflow — Checklist Release & Open-Source (MIT / LinkedIn)

1. `python3 agent-team/check.py` → 0 erreur.
2. `cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` → 0 warning, 0 échec.
3. `cd web && npm run build` et `cd workers/playwright-sim && npm run build` → exit 0, 0 vulnérabilité critique.
4. Contrôle UI : 0 occurrence de gradient ou `border-left` dans `web/src/`.
5. Contrôle Sécurité : 0 secret/token hardcodé, `Scope Guard` actif, `SECURITY.md` et `LICENSE` (MIT) présents.
6. Contrôle Démo : exécution fraîche vérifiée contre une stack Docker locale + captures à jour dans `README.md`.
