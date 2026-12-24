# Workflow — Synchronisation Contrats API (OpenAPI) & IPC Sidecar

1. Toute nouvelle route ou modification DTO dans `crates/redstage-server` met à jour les annotations `utoipa` et le schéma JSON servi sur `/api/openapi.json`.
2. Les types TypeScript dans `web/src/lib/api.ts` et les payloads WebSocket (`/ws/events`, `/ws/stage`) doivent rester strictement alignés avec les structs `serde` Rust.
3. Tout changement du protocole JSON-RPC entre `crates/redstage-server` et `workers/playwright-sim` est testé par un test de contrat bout en bout avant clôture.
