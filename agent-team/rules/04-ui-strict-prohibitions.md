# 🚫 Règle 04 — Interdits UI Absolus (RedStage Studio)

Règle obligatoire sur **toutes les interfaces RedStage** (`web/`, maquettes et exports HTML) :

## 1. Interdiction des liserés / barres d'accentuation sur les cartes et menus
- **INTERDIT** : `border-left` / `border-inline-start` coloré ou épais sur une carte, alerte ou entrée de menu, `box-shadow: inset <N>px 0 0 ...`, ou pseudo-élément `::before` / `::after` ajoutant une bande colorée sur un côté.
- **À LA PLACE** : cartes à **bordure fine uniforme (`1px solid #E2E6ED`)**, surfaces unies propres, pastilles/pills plates et points de statut ronds.

## 2. Interdiction des dégradés de couleur (Gradients)
- **INTERDIT** : tout dégradé CSS (`linear-gradient`, `radial-gradient`, `conic-gradient`) sur les fonds, sidebars, en-têtes, cartes, boutons ou bannières.
- **À LA PLACE** : exclusivement des **surfaces unies (flat)** issues de la palette RedStage (`#14171D`, `#F4F5F7`, `#FFFFFF`, `#C81E3A`, `#1D4ED8`, `#0F766E`, `#B45309`).
