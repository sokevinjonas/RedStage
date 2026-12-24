# Règle 03 — Sécurité, Cadre Éthique & Redaction (Non Négociable)

1. **Scope Guard obligatoire** :
   - Cibles autorisées par défaut : `localhost`, `127.0.0.1`, `::1`, réseaux privés Docker locaux.
   - Toute cible publique externe est **refusée par défaut** tant qu’une preuve de propriété n’a pas été validée (`.well-known/redstage-verify.txt` ou DNS TXT `redstage-verify=<token>`).
2. **CLI strictement par Allowlist** :
   - Interdiction absolue d’exécuter une chaîne arbitraire via `sh -c` à partir d’une entrée non fiable ou générée par l’IA sans contrôle.
   - Chaque commande locale exécutée passe par une **allowlist explicite** déclarée dans `redstage.yaml`, des arguments séparés (`Command::new(bin).args(...)`), un `timeout` borné et un répertoire de travail vérifié.
3. **Masquage automatique des secrets** :
   - Tout en-tête `Authorization`, cookie de session, JWT, clé API (`GEMINI_API_KEY`), mot de passe ou secret TOTP doit être automatiquement masqué (`***REDACTED***`) avant stockage SQLite, diffusion sur le Terminal Live WebSocket ou export HTML/JSON/SARIF.
4. **Pentest non destructif par défaut** :
   - Jamais de payload destructif (`DROP`, `DELETE`, wipe, saturation DoS non bornée) ; plafond `maxRps` toujours appliqué.
5. **Isolation du serveur local** : par défaut `redstage-server` écoute uniquement sur `127.0.0.1:4100` (jamais `0.0.0.0` sans flag explicite + avertissement).
