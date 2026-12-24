# RedStage

Studio local de simulation de sessions HTTP, GraphQL et WebSocket. Le cœur Rust pilote une cible Docker de démonstration et un worker Playwright sous Node. Licence MIT.

## Démarrage

Utiliser Rust 1.93+, Node 22.23 ou ultérieur de la série 22, Docker Compose et un accès au socket Docker local. Depuis la racine du dépôt, lancer les commandes suivantes.

```sh
npm ci --prefix fixtures/local
npm ci --prefix workers/playwright-sim
workers/playwright-sim/node_modules/.bin/playwright install chromium
npm ci --prefix web
npm run build --prefix web
docker compose -f fixtures/local/compose.yaml up -d --wait
cargo run --locked --bin redstage -- studio
```

Ouvrir [Studio](http://127.0.0.1:4100) ou [Swagger](http://127.0.0.1:4100/api/docs/). Le [guide Docker](fixtures/local/README.md) détaille la sauvegarde, la restauration, la purge et l’intégration du dossier Ligeo.

## Parcours de démonstration

Dans **API & Commandes CLI**, choisir 20 sessions. Chaque acteur ouvre sa session sur la cible synthétique, puis confirme son identité avec GraphQL et WebSocket. L’inspecteur affiche les opérations horodatées du rapport sélectionné. Le terminal conserve les 2 000 dernières lignes de l’onglet et propose un filtre. Les rapports SQLite de Studio sont locaux et les 100 plus récents apparaissent dans l’historique.

Dans **AI Stage & Bots Live**, compiler « 20 sessions, 2 héros, 1 jour » en mode local, vérifier le plan et lancer la mission. Les navigateurs jouent un tournoi en mémoire. Au premier aperçu Chromium, le Studio lance aussi le pipeline sur la cible Docker. Le bouton de pause, le pas à pas et l’horloge pilotent les navigateurs. Le pipeline API suit sa propre cadence et se contrôle depuis son écran.

![Simulation locale dans Chromium](docs/rs-stage.png)

Le mode local interprète les nombres associés aux sessions, héros et jours. Les adaptateurs facultatifs Gemini CLI et API reçoivent une instruction fixe et les trois paramètres numériques. Pour le mode API, fournir `GEMINI_API_KEY` au processus et éventuellement `REDSTAGE_GEMINI_MODEL`. Pour le mode CLI, configurer au préalable le binaire `gemini`. La conservation côté fournisseur dépend du compte utilisé. Supprimer `gemini-plan` de la liste des commandes autorisées pour désactiver les deux adaptateurs.

Le worker utilise des contextes isolés et des pages synthétiques servies en mémoire. La trace de l’administrateur contient les captures et les actions de ce scénario. Le worker supprime son dossier temporaire à la fermeture normale. Quitter l’écran libère la copie en mémoire du Studio. Pour purger une trace téléchargée, supprimer son ZIP du dossier de téléchargement.

## Contrôles défensifs hors ligne

L’écran **Audit défensif** relit [les observations synthétiques](fixtures/local/observations.json). Il compare les données à six règles locales. Le résultat concerne uniquement le fichier analysé. Pour la CI d’un projet, fournir les observations produites par ses propres tests au format de l’exemple.

![Contrôles sur données de test](docs/rs-audit.png)

```sh
cargo build --locked --bin redstage
target/debug/redstage scan fixtures/local
target/debug/redstage run 20
target/debug/redstage run --ci --input fixtures/local/observations.json --fail-on high --format sarif > report.sarif
target/debug/redstage pentest --format html > report.html
```

Les formats disponibles sont JSON, HTML et SARIF 2.1.0. Le seuil accepte `low`, `medium`, `high` et `critical`. La CLI retourne 0 quand le seuil est respecté et 1 en cas de blocage ou d’erreur de lecture. Les messages publics bruts et les valeurs d’identité sont exclus des rapports.

## Arrêt

Arrêter le Studio avec Ctrl+C. La commande suivante supprime les ressources de la cible de démonstration et ses données temporaires.

```sh
docker compose -f fixtures/local/compose.yaml down -v
```

Voir le [suivi des stories](docs/STORIES.md), les [règles de sécurité](SECURITY.md) et la [licence](LICENSE).
