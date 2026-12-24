# Simulation locale

Depuis la racine du dépôt avec Rust 1.93+, Node 22 et Docker Compose.

```sh
npm ci --prefix fixtures/local
docker compose -f fixtures/local/compose.yaml up -d --wait
npm ci --prefix web
npm run build --prefix web
cargo run --bin redstage -- studio
```

Ouvrir http://127.0.0.1:4100 puis API & Commandes CLI. Lancer le pipeline, annuler une seconde exécution, arrêter Studio avec Ctrl+C et relancer la commande Studio. Rejouer le pipeline. Pour mesurer la charge, arrêter Studio et lancer `cargo run --bin redstage -- run 500`. Les sessions synthétiques expirent après deux minutes.

Nettoyer avec `docker compose -f fixtures/local/compose.yaml down -v`. PostgreSQL utilise un volume temporaire isolé du réseau.

## Sauvegarde PostgreSQL

Réserver le service PostgreSQL aux données synthétiques. La commande `cargo run --bin redstage -- fixture snapshot` écrit une seule sauvegarde dans le stockage temporaire du conteneur. Chaque nouvelle capture remplace la précédente. Elle expire à l’arrêt du conteneur. Les sessions de l’API restent en mémoire du processus Node.

Utiliser `fixture restore` pour restaurer les objets de cette base, `fixture purge` pour supprimer le fichier, `fixture restart` pour redémarrer la cible et `fixture start` pour démarrer les services déjà créés.

## Intégration Ligeo

Pour afficher le bilan du dépôt Ligeo en sélectionnant la stack `ligeo-dev`, lancer `REDSTAGE_LIGEO_ROOT=../Ligeo cargo run --bin redstage -- studio`. La commande `cargo run --bin redstage -- scan ../Ligeo` actualise les compteurs SQLite. Le pipeline du Studio cible toujours `redstage-local`.
