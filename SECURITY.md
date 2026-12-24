# Sécurité & Cadre Éthique — RedStage

## Principes non négociables
1. **Périmètre autorisé (Scope Guard)** : RedStage cible uniquement `localhost`, `127.0.0.1` et `::1` par défaut (HTTP, GraphQL, WebSocket, Playwright et sondes Pentest). Les domaines publics externes, les schémas `file://` et les adresses metadata cloud (`169.254.169.254`) sont refusés automatiquement.
2. **Écoute locale uniquement** : le Studio Axum écoute exclusivement sur `127.0.0.1:4100` avec vérification stricte des en-têtes `Host` et `Origin` (protection anti-CSRF et anti-CSWSH).
3. **CLI par allowlist stricte** : aucune exécution via `sh -c` ; seuls les binaires/préfixes déclarés dans l’allowlist sont exécutés, avec arguments séparés et timeout borné.
4. **Masquage automatique des secrets (Redaction)** : les jetons `Bearer`, JWT, cookies, mots de passe, `pinHash`, `twoFaSecret`, clés API et e-mails sont masqués (`***REDACTED***`) avant stockage SQLite, envoi vers le `BrainDigest` IA (Gemini CLI/API), diffusion WebSocket ou export JSON/HTML/SARIF.
5. **Sondes Pentest non destructives** : les 6 suites actives (`redstage-pentest`) sont strictement non destructives et bornées en débit (`maxRps`).
6. **Hygiène Docker & Snapshots** : garder le socket Docker privé sur un poste de confiance ; purger les snapshots locaux (`.redstage/snapshots/`) et traces Playwright après usage (`redstage docker purge <stack>`).

## Signaler une vulnérabilité
Merci de signaler toute faille de sécurité en privé via **GitHub Security Advisories** avec une reproduction sur une cible locale synthétique.
