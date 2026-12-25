import React, { useEffect, useState } from "react";
import {
  Check,
  Copy,
  KeyRound,
  LockKeyhole,
  RefreshCw,
  ShieldCheck,
  Terminal,
  Trash2,
} from "lucide-react";

export type SecretsStatus = {
  geminiApiConfigured: boolean;
  geminiApiSource: string;
  geminiApiHint: string | null;
  geminiModel: string;
  geminiCliInstalled: boolean;
  geminiCliAuthenticated: boolean;
  geminiCliAccountHint: string | null;
  geminiCliPath: string | null;
  personaAConfigured: boolean;
  personaBConfigured: boolean;
  adminTokenConfigured: boolean;
  devTotpConfigured: boolean;
};

export function Secrets() {
  const [status, setStatus] = useState<SecretsStatus>();
  const [apiKey, setApiKey] = useState("");
  const [model, setModel] = useState("gemini-2.5-flash");
  const [personaA, setPersonaA] = useState("");
  const [personaB, setPersonaB] = useState("");
  const [adminToken, setAdminToken] = useState("");
  const [devTotp, setDevTotp] = useState("");

  const [busy, setBusy] = useState("");
  const [feedback, setFeedback] = useState("");
  const [error, setError] = useState("");
  const [copiedCmd, setCopiedCmd] = useState("");

  async function refresh() {
    setBusy("refresh");
    try {
      const res = await fetch("/api/secrets/status");
      if (!res.ok) throw Error();
      const data: SecretsStatus = await res.json();
      setStatus(data);
      setModel(data.geminiModel || "gemini-2.5-flash");
    } catch {
      setError("Impossible de charger l'état du coffre local.");
    } finally {
      setBusy("");
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function savePatch(patch: Record<string, string>, label: string) {
    setBusy(label);
    setFeedback("");
    setError("");
    try {
      const res = await fetch("/api/secrets", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(patch),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Échec de sauvegarde.");
        return;
      }
      setStatus(data);
      setFeedback(label + " enregistré dans .redstage/secrets.json (droits 0600).");
      if ("geminiApiKey" in patch) setApiKey("");
      if ("personaAToken" in patch) setPersonaA("");
      if ("personaBToken" in patch) setPersonaB("");
      if ("adminToken" in patch) setAdminToken("");
      if ("devTotpSecret" in patch) setDevTotp("");
    } catch {
      setError("Connexion impossible au serveur RedStage.");
    } finally {
      setBusy("");
    }
  }

  async function testProvider(provider: "gemini-api" | "gemini-cli") {
    setBusy("test-" + provider);
    setFeedback("");
    setError("");
    try {
      const res = await fetch("/api/secrets/test-ai", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ provider }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Test de connexion IA échoué.");
      } else {
        setFeedback(data.message || "Connexion IA validée !");
        await refresh();
      }
    } catch {
      setError("Erreur réseau lors du test IA.");
    } finally {
      setBusy("");
    }
  }

  async function copyCommand(cmd: string) {
    try {
      await navigator.clipboard.writeText(cmd);
      setCopiedCmd(cmd);
      setTimeout(() => setCopiedCmd(""), 1800);
    } catch {
      setCopiedCmd("");
    }
  }

  return (
    <>
      <article className="pentestHeader">
        <div className="toolbar">
          <h2>
            <KeyRound /> Coffre local · Secrets & Connexions IA
          </h2>
          <em className="scopePill">
            <LockKeyhole /> Stockage local 0600 · Jamais exposé en clair
          </em>
          <button
            type="button"
            disabled={!!busy}
            onClick={refresh}
            style={{ marginInlineStart: "auto" }}
          >
            <RefreshCw />
            Actualiser les statuts
          </button>
        </div>
        <p style={{ marginTop: 8 }}>
          Configure ici tes connexions <strong>Gemini (Clé API ou Compte Google / Google One)</strong>{" "}
          et tes jetons de personas de test. Les valeurs sont enregistrées uniquement sur ta machine
          dans <code>.redstage/secrets.json</code> (ignoré par Git).
        </p>
        {feedback && (
          <p role="status" className="success" style={{ marginTop: 8, fontWeight: 600 }}>
            {feedback}
          </p>
        )}
        {error && (
          <p role="alert" className="failed" style={{ marginTop: 8, fontWeight: 600 }}>
            {error}
          </p>
        )}
      </article>

      <div className="secretsGrid">
        {/* CARD 1: GEMINI API KEY */}
        <article className="pocPanel">
          <div className="dockerHeader">
            <div>
              <h2>Gemini · Clé API (Google AI Studio)</h2>
              <p>Rapide, idéal pour générer des plans JSON structurés et la CI</p>
            </div>
            <em className={status?.geminiApiConfigured ? "" : "errBadge"}>
              {status?.geminiApiConfigured
                ? `Configurée (${status.geminiApiHint ?? "OK"})`
                : "Non configurée"}
            </em>
          </div>

          <label style={{ marginTop: 0 }}>
            Clé GEMINI_API_KEY
            <input
              type="password"
              value={apiKey}
              placeholder="Coller votre clé AIza..."
              onChange={(e) => setApiKey(e.target.value)}
            />
          </label>

          <label style={{ marginTop: 0 }}>
            Modèle Gemini API
            <select
              value={model}
              style={{ background: "#f8f9fb", color: "#14171d", border: "1px solid #d5dbe4" }}
              onChange={(e) => setModel(e.target.value)}
            >
              <option value="gemini-2.5-flash">gemini-2.5-flash (rapide & économique)</option>
              <option value="gemini-2.5-pro">gemini-2.5-pro (raisonnement avancé)</option>
              <option value="gemini-2.0-flash">gemini-2.0-flash</option>
            </select>
          </label>

          <div className="headActions">
            <button
              type="button"
              className="primary"
              disabled={!!busy || (!apiKey.trim() && model === status?.geminiModel)}
              onClick={() =>
                savePatch(
                  apiKey.trim()
                    ? { geminiApiKey: apiKey.trim(), geminiModel: model }
                    : { geminiModel: model },
                  "Gemini API",
                )
              }
            >
              Enregistrer
            </button>
            <button
              type="button"
              disabled={!!busy || !status?.geminiApiConfigured}
              onClick={() => testProvider("gemini-api")}
            >
              <ShieldCheck />
              {busy === "test-gemini-api" ? "Test en cours…" : "Tester la clé"}
            </button>
            {status?.geminiApiConfigured && status.geminiApiSource === "vault" && (
              <button
                type="button"
                disabled={!!busy}
                onClick={() => savePatch({ geminiApiKey: "" }, "Suppression clé Gemini")}
              >
                <Trash2 /> Supprimer
              </button>
            )}
          </div>

          <section>
            Obtenir une clé officielle :{" "}
            <a href="https://aistudio.google.com/apikey" target="_blank" rel="noreferrer">
              aistudio.google.com/apikey ↗
            </a>
          </section>
        </article>

        {/* CARD 2: GEMINI CLI (GOOGLE ACCOUNT / GOOGLE ONE) */}
        <article className="pocPanel">
          <div className="dockerHeader">
            <div>
              <h2>Gemini · Compte Google / Google One (CLI)</h2>
              <p>Utilise ton abonnement Google officiel via le CLI local <code>gemini</code></p>
            </div>
            <em
              className={
                status?.geminiCliInstalled && status?.geminiCliAuthenticated
                  ? ""
                  : "warnBadge"
              }
            >
              {status?.geminiCliInstalled
                ? status.geminiCliAuthenticated
                  ? `Connecté (${status.geminiCliAccountHint ?? "Google"})`
                  : "Installé · Connexion requise"
                : "CLI non installé"}
            </em>
          </div>

          <section>
            <strong>État détecté sur ce poste</strong>
            <code>
              Binaire gemini :{" "}
              {status?.geminiCliInstalled
                ? status.geminiCliPath ?? "présent"
                : "absent du PATH"}
            </code>
            <code>
              Session OAuth Google (~/.gemini/) :{" "}
              {status?.geminiCliAuthenticated ? "Active" : "Aucune session active"}
            </code>
          </section>

          {!status?.geminiCliInstalled && (
            <section>
              <div className="pocHead">
                <strong>1. Installer Gemini CLI officiel</strong>
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => copyCommand("npm install -g @google/gemini-cli")}
                >
                  {copiedCmd === "npm install -g @google/gemini-cli" ? <Check /> : <Copy />}
                  Copier
                </button>
              </div>
              <code>npm install -g @google/gemini-cli</code>
            </section>
          )}

          <section>
            <div className="pocHead">
              <strong>
                {status?.geminiCliInstalled
                  ? "Connecter ton compte Google / Google One"
                  : "2. Lancer la connexion Google OAuth"}
              </strong>
              <button
                type="button"
                className="miniBtn"
                onClick={() => copyCommand("gemini")}
              >
                {copiedCmd === "gemini" ? <Check /> : <Copy />}
                Copier
              </button>
            </div>
            <p style={{ marginTop: 4 }}>
              Ouvre un terminal sur ta machine, lance <code>gemini</code> et choisis{" "}
              <strong>Login with Google</strong>. RedStage ne te demandera jamais ton mot de passe Google.
            </p>
          </section>

          <div className="headActions">
            <button type="button" disabled={!!busy} onClick={refresh}>
              <RefreshCw /> Vérifier ma connexion
            </button>
            <button
              type="button"
              className="primary"
              disabled={
                !!busy || !status?.geminiCliInstalled || !status?.geminiCliAuthenticated
              }
              onClick={() => testProvider("gemini-cli")}
            >
              <Terminal />
              {busy === "test-gemini-cli" ? "Test Gemini CLI…" : "Tester Gemini CLI"}
            </button>
          </div>
        </article>
      </div>

      {/* CARD 3: TEST PERSONA TOKENS */}
      <article className="pocPanel">
        <div className="dockerHeader">
          <div>
            <h2>Jetons & Personas de test locaux (réutilisés par Audit IDOR & Pipelines)</h2>
            <p>
              Optionnel : enregistre ici des jetons de test locaux pour que l’Audit BOLA/IDOR les
              utilise automatiquement sans les ressaisir.
            </p>
          </div>
        </div>

        <div className="targetGrid">
          <label>
            Token Persona A (Joueur A) ·{" "}
            <strong>{status?.personaAConfigured ? "Configuré" : "Vide"}</strong>
            <input
              type="password"
              value={personaA}
              placeholder="Bearer token Joueur A"
              onChange={(e) => setPersonaA(e.target.value)}
            />
          </label>
          <label>
            Token Persona B (Joueur B · IDOR) ·{" "}
            <strong>{status?.personaBConfigured ? "Configuré" : "Vide"}</strong>
            <input
              type="password"
              value={personaB}
              placeholder="Bearer token Joueur B"
              onChange={(e) => setPersonaB(e.target.value)}
            />
          </label>
          <label>
            Token Admin local ·{" "}
            <strong>{status?.adminTokenConfigured ? "Configuré" : "Vide"}</strong>
            <input
              type="password"
              value={adminToken}
              placeholder="Bearer token Admin"
              onChange={(e) => setAdminToken(e.target.value)}
            />
          </label>
          <label>
            Secret TOTP dev ·{" "}
            <strong>{status?.devTotpConfigured ? "Configuré" : "Vide"}</strong>
            <input
              type="password"
              value={devTotp}
              placeholder="Base32 TOTP dev uniquement"
              onChange={(e) => setDevTotp(e.target.value)}
            />
          </label>
        </div>

        <div className="headActions">
          <button
            type="button"
            className="primary"
            disabled={!!busy || (!personaA && !personaB && !adminToken && !devTotp)}
            onClick={() => {
              const patch: Record<string, string> = {};
              if (personaA.trim()) patch.personaAToken = personaA.trim();
              if (personaB.trim()) patch.personaBToken = personaB.trim();
              if (adminToken.trim()) patch.adminToken = adminToken.trim();
              if (devTotp.trim()) patch.devTotpSecret = devTotp.trim();
              savePatch(patch, "Jetons Personas");
            }}
          >
            Enregistrer les jetons
          </button>
          {(status?.personaAConfigured ||
            status?.personaBConfigured ||
            status?.adminTokenConfigured ||
            status?.devTotpConfigured) && (
            <button
              type="button"
              disabled={!!busy}
              onClick={() =>
                savePatch(
                  {
                    personaAToken: "",
                    personaBToken: "",
                    adminToken: "",
                    devTotpSecret: "",
                  },
                  "Purge jetons Personas",
                )
              }
            >
              <Trash2 /> Tout effacer
            </button>
          )}
        </div>
      </article>
    </>
  );
}
