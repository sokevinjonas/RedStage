---
name: ui-mockup-first
description: "Loi d'airain Frontend/UI : toujours concevoir et faire valider une maquette complète ou écran par écran (wireframe haute-fidélité ou prototype HTML interactif) AVANT d'écrire la moindre ligne de code Frontend ou Mobile."
---

# Skill — Maquette First (Validation Écran par Écran avant Code)

## Loi d'Airain
> **AUCUNE LIGNE DE CODE FRONTEND OU MOBILE SANS VALIDATION EXPLICITE DE LA MAQUETTE DE L'ÉCRAN.**

## Procédure obligatoire

### Étape 1 — Cartographie des écrans & parcours
Avant tout composant :
1. Lister tous les écrans du parcours (ex. Onboarding → Auth → Home → Détail → Action → Profil → Admin).
2. Définir la navigation globale, la hiérarchie d'information et les états clés (vide, chargement, erreur, succès, paywall/permissions).
3. Demander au fondateur s'il préfère :
   - **Option A** : une **maquette complète** de toute l'app d'un bloc, ou
   - **Option B** : une validation **étape par étape (écran par écran)**.

### Étape 2 — Proposition de Maquette (zéro code applicatif)
Pour chaque écran (ou pour le parcours complet), livrer une maquette concrète et directement jugeable :
- **Prototype visuel / HTML interactif ou artifact visuel** (ou wireframe détaillé structuré si demandé), montrant :
  - Layout exact, hiérarchie typographique, palette, espacements et CTA principal.
  - Composants exacts, micro-copies réalistes (jamais de *Lorem ipsum*), données d'exemple crédibles.
  - Tous les états critiques : `empty`, `loading`, `error`, `edge cases` (longs textes, petit écran mobile, desktop).
  - Règles UX spécifiques (accessibilité, conversion, zones sans friction).

### Étape 3 — Porte de Validation Écran
Poser une question claire :
- *« Valides-tu cet écran tel quel pour passer au code, ou veux-tu modifier certains éléments (layout, CTA, infos, style) ? »*
- Si des ajustements sont demandés : **itérer sur la maquette uniquement**, sans toucher au code applicatif.

### Étape 4 — Implémentation fidèle au pixel
Uniquement une fois l'écran validé :
1. Coder **uniquement** le ou les écrans validés, fidèlement à la maquette approuvée.
2. Vérifier la compilation, la responsivité et le rendu visuel.
3. Passer à la maquette de l'écran suivant si mode étape par étape.
