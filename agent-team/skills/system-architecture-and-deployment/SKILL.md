---
name: system-architecture-and-deployment
description: Conception d'architecture système scalable, Architecture Decision Records (ADR), contrats API stricts, CI/CD, migrations zero-downtime, FinOps cloud et checklist production readiness pour toute startup tech.
---

# Skill — System Architecture, FinOps & Production Deployment

## Objectif
Concevoir des architectures **simples, résilientes, peu coûteuses au démarrage et capables de scaler** sans réécriture complète, jusqu'au déploiement en production avec rollback maîtrisé.

## 1. Principes d'Architecture Startup
- **Monolithe modulaire d'abord** : frontières de domaines strictes en modules indépendants avant d'envisager des microservices.
- **Passerelles externes abstraites** : paiements, emails, SMS/OTP, stockage fichiers, analytics et IA toujours derrière une interface dédiée (mode simulé/local en dev, provider réel en prod).
- **Contrats API versionnés & synchronisés** : toute évolution de schéma REST/GraphQL/gRPC documente les DTOs, codes d'erreur, authentification et impacts clients avant implémentation.
- **Idempotence par conception** : clés d'idempotence sur paiements, webhooks, jobs asynchrones et CRONs.

## 2. Format ADR (Architecture Decision Record)
Pour toute décision structurante (stack, DB, auth, hébergement, cache) :
1. **Contexte** : problème et contraintes (budget, équipe, trafic cible).
2. **Options évaluées** : 2 à 3 options avec compromis réels.
3. **Décision retenue** : choix clair + justification pragmatique.
4. **Coût mensuel estimé (FinOps)** : à 100 / 10 000 / 100 000 utilisateurs.
5. **Plan de sortie / réversibilité** : comment migrer si l'hypothèse change.

## 3. Production Readiness & Déploiement (Checklist)
- **Configuration & Secrets** : zéro secret dans Git, séparation `dev` / `staging` / `prod`, rotation possible.
- **Base de données** : migrations versionnées réversibles (`sync=false`), sauvegardes automatiques testées, pool de connexions dimensionné.
- **CI/CD** : lint + typecheck + tests unitaires + build reproductible obligatoires avant merge et déploiement.
- **Observabilité** : logs structurés JSON (sans fuite de PII/tokens), healthcheck `/health`, alertes erreurs 5xx, latence P95 et échecs de jobs/CRON.
- **Rollback** : procédure de retour arrière en < 5 minutes en cas d'incident post-déploiement.
