import React, { useEffect, useRef, useState } from "react";
import {
  Check,
  Download,
  FileCode2,
  Save,
  Trash2,
  Upload,
} from "lucide-react";

const BLANK_TEMPLATE = `# Carte du projet (RedStage)

Décris ici tes surfaces, URLs, rôles, menus et règles métier.
Fonctionne même sans accès au code source (local, staging ou prod).

## 1. Surfaces & URLs

| Surface | Rôle | Tech UI | URL locale |
| --- | --- | --- | --- |
| Site public | Visiteur | HTML / React | http://127.0.0.1:8090 |
| App client | Utilisateur | HTML / Wasm | http://127.0.0.1:8080 |
| Back-Office Admin | Staff | SPA | http://127.0.0.1:5173 |
| API Backend | API | GraphQL / REST | http://127.0.0.1:3000/graphql |

## 2. Parcours & Menus
- App client : Connexion -> Accueil -> Catalogue -> Profil
- Back-Office Admin : Connexion -> Tableau de bord -> Utilisateurs

## 3. Règles métier & sécurité critiques
- Ne jamais ouvrir le Back-Office Admin pour un scénario client.
- Vérifier l'isolation des données entre utilisateur A et utilisateur B.
`;

type MapResponse = {
  workspaceId: string;
  exists: boolean;
  content: string;
  source: string | null;
  updatedAt: number | null;
};

export function ProjectMapCard({
  stack,
  onSaved,
}: {
  stack: string;
  onSaved?: (info: string) => void;
}) {
  const [content, setContent] = useState("");
  const [meta, setMeta] = useState<{
    exists: boolean;
    source: string | null;
    updatedAt: number | null;
  }>({ exists: false, source: null, updatedAt: null });
  const [sourceHint, setSourceHint] = useState<"manual" | "imported">("manual");
  const [busy, setBusy] = useState(false);
  const [status, setStatus] = useState("");
  const [error, setError] = useState("");
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    let cancelled = false;
    setStatus("");
    setError("");
    fetch("/api/project-map?stack=" + encodeURIComponent(stack))
      .then((r) => (r.ok ? r.json() : Promise.reject()))
      .then((data: MapResponse) => {
        if (cancelled) return;
        setContent(data.content || "");
        setMeta({
          exists: Boolean(data.exists),
          source: data.source,
          updatedAt: data.updatedAt,
        });
        setSourceHint("manual");
      })
      .catch(() => {
        if (!cancelled) setError("Impossible de charger la carte du projet.");
      });
    return () => {
      cancelled = true;
    };
  }, [stack]);

  async function saveMap(overrideContent?: string, overrideSource?: string) {
    const text = (overrideContent ?? content).trim();
    if (!text) {
      setError("La carte Markdown est vide — importe un fichier .md ou insère le modèle.");
      return;
    }
    setBusy(true);
    setError("");
    setStatus("");
    try {
      const res = await fetch("/api/project-map", {
        method: "PUT",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          workspaceId: stack,
          content: text,
          source: overrideSource ?? sourceHint,
        }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Échec de sauvegarde de la carte .md.");
        return;
      }
      setContent(data.content);
      setMeta({
        exists: true,
        source: data.source,
        updatedAt: data.updatedAt,
      });
      const msg = `Carte .md enregistrée pour ${stack} (${Math.round(
        data.content.length / 1024 * 10,
      ) / 10} Ko) — utilisée automatiquement par AI Stage et Autopilot.`;
      setStatus(msg);
      onSaved?.(`[PROJECT-MAP] ${msg}`);
    } catch {
      setError("Erreur réseau lors de la sauvegarde.");
    } finally {
      setBusy(false);
    }
  }

  async function handleFileChange(e: React.ChangeEvent<HTMLInputElement>) {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    if (file.size > 100_000) {
      setError("Fichier trop volumineux (max 100 Ko).");
      return;
    }
    const text = await file.text();
    setContent(text);
    setSourceHint("imported");
    await saveMap(text, "imported");
  }

  function exportMap() {
    if (!content.trim()) return;
    const blob = new Blob([content], { type: "text/markdown;charset=utf-8" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = `redstage-map-${stack || "projet"}.md`;
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function deleteMap() {
    setBusy(true);
    setError("");
    setStatus("");
    try {
      const res = await fetch(
        "/api/project-map?stack=" + encodeURIComponent(stack),
        { method: "DELETE" },
      );
      if (res.ok) {
        setContent("");
        setMeta({ exists: false, source: null, updatedAt: null });
        setStatus(`Carte .md supprimée pour ${stack}.`);
      }
    } finally {
      setBusy(false);
    }
  }

  const updatedLabel = meta.updatedAt
    ? new Date(meta.updatedAt * 1000).toLocaleString("fr-FR")
    : null;

  return (
    <article className="projectMapCard">
      <div className="dockerHeader">
        <div>
          <h2>
            <FileCode2 /> Carte du projet (.md) <em>{stack}</em>
          </h2>
          <p>
            Importe ou édite un fichier <code>.md</code> décrivant tes surfaces
            (URLs, rôles, tech HTML/Wasm), menus et règles métier. Aucun accès
            au code source requis (local, staging ou prod).
          </p>
        </div>
        <div className="headActions">
          <input
            ref={fileInputRef}
            type="file"
            accept=".md,.markdown,.txt"
            hidden
            onChange={handleFileChange}
          />
          <button
            type="button"
            className="miniBtn"
            disabled={busy}
            onClick={() => fileInputRef.current?.click()}
          >
            <Upload /> Importer .md
          </button>
          <button
            type="button"
            className="miniBtn"
            disabled={!content.trim()}
            onClick={exportMap}
          >
            <Download /> Exporter .md
          </button>
          {meta.exists && (
            <button
              type="button"
              className="miniBtn"
              disabled={busy}
              onClick={deleteMap}
              title="Supprimer la carte importée"
            >
              <Trash2 />
            </button>
          )}
        </div>
      </div>

      <textarea
        className="mapEditor"
        aria-label="Contenu de la carte du projet en Markdown"
        rows={8}
        value={content}
        disabled={busy}
        onChange={(e) => setContent(e.target.value)}
        placeholder={
          "Aucune carte .md importée pour ce projet.\nClique « Importer .md » pour charger le fichier de ton dépôt (ex. REDSTAGE_MAP.md) ou « Insérer un modèle »."
        }
      />

      <div className="deckFooter" style={{ marginTop: 10 }}>
        <small>
          {meta.exists
            ? `Active en base SQLite · source: ${meta.source ?? "manual"}${
                updatedLabel ? ` · maj ${updatedLabel}` : ""
              }`
            : "Aucune carte enregistrée — AI Stage s’appuie uniquement sur le scan local."}
        </small>
        <div className="headActions">
          {!content.trim() && (
            <button
              type="button"
              className="miniBtn"
              disabled={busy}
              onClick={() => {
                setContent(BLANK_TEMPLATE);
                setSourceHint("manual");
              }}
            >
              Insérer un modèle
            </button>
          )}
          <button
            type="button"
            className="primary"
            disabled={busy || !content.trim()}
            onClick={() => saveMap()}
          >
            {status ? <Check /> : <Save />}
            {busy ? "Enregistrement…" : "Enregistrer la carte"}
          </button>
        </div>
      </div>

      {error && (
        <div className="stageNotice failed" role="alert" style={{ marginTop: 8 }}>
          {error}
        </div>
      )}
      {status && (
        <div className="stageNotice" role="status" style={{ marginTop: 8 }}>
          {status}
        </div>
      )}
    </article>
  );
}
