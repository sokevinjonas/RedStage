# Workflow — Livraison d'Écran UI (Maquette First)

1. Vérifier que la maquette haute-fidélité de l’écran existe dans `docs/mockups/` et a été validée par l’utilisateur.
2. Pour tout nouvel écran ou refonte majeure : livrer d’abord une planche visuelle haute-fidélité (100 % flat, 0 dégradé, 0 `border-left`) avant d’écrire le code React.
3. Implémenter l’écran dans `web/` fidèlement à la maquette validée.
4. Vérifier automatiquement qu’aucune occurrence de `linear-gradient`, `radial-gradient`, `conic-gradient` ou `border-left` / `border-inline-start` n’existe dans `web/src/`, puis vérifier le rendu réel (`npm run build` + contrôle visuel navigateur).
