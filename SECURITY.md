# Sécurité de RedStage

Utiliser un poste de confiance et une cible de test autorisée. Studio écoute sur 127.0.0.1. Le scénario fourni utilise uniquement la cible Compose locale et des identités synthétiques. Les domaines publics restent bloqués en attendant la vérification de propriété. Garder le socket Docker privé.

Le scanner conserve dans SQLite des compteurs, sans contenu des fichiers. Les journaux Docker sont classés localement. Ne pas publier de données brutes, de traces ou de sauvegardes. Signaler une vulnérabilité en privé via GitHub Security Advisories avec une reproduction synthétique.
