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
  agyInstalled: boolean;
  agyAuthenticated: boolean;
  agyPath: string | null;
  agyModel: string;
  personaAConfigured: boolean;
  personaBConfigured: boolean;
  adminTokenConfigured: boolean;
  devTotpConfigured: boolean;
};

export function Secrets() {
  const [status, setStatus] = useState<SecretsStatus>();
  const [model, setModel] = useState("gemini-helium-low");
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
      setModel(data.agyModel || "gemini-helium-low");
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
      setFeedback(
        label + " enregistré dans .redstage/secrets.json (droits 0600).",
      );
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

  async function testAgy() {
    setBusy("test-agy");
    setFeedback("");
    setError("");
    try {
      const res = await fetch("/api/secrets/test-ai", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ provider: "agy" }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Test Antigravity (agy) échoué.");
      } else {
        setFeedback(data.message || "Connexion Antigravity validée !");
        await refresh();
      }
    } catch {
      setError("Erreur réseau lors du test Antigravity.");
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

  const agyReady = Boolean(status?.agyInstalled && status?.agyAuthenticated);

  return (
    <>
      <article className="pentestHeader">
        <div className="toolbar">
          <h2>
            <KeyRound /> Coffre local · Connexion Google (Antigravity) & Jetons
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
          RedStage pilote ton abonnement{" "}
          <strong>Google / Google One via Antigravity CLI (<code>agy</code>)</strong>{" "}
          sans aucune clé API à gérer. Tes jetons locaux de personas sont
          enregistrés uniquement sur ta machine dans{" "}
          <code>.redstage/secrets.json</code> (ignoré par Git).
        </p>
        {feedback && (
          <p
            role="status"
            className="success"
            style={{ marginTop: 8, fontWeight: 600 }}
          >
            {feedback}
          </p>
        )}
        {error && (
          <p
            role="alert"
            className="failed"
            style={{ marginTop: 8, fontWeight: 600 }}
          >
            {error}
          </p>
        )}
      </article>

      {/* CARD 1: ANTIGRAVITY CLI (GOOGLE ACCOUNT / GOOGLE ONE) */}
      <article className="pocPanel">
        <div className="dockerHeader">
          <div>
            <h2>Antigravity · Compte Google / Google One (CLI <code>agy</code>)</h2>
            <p>
              Moteur IA officiel connecté directement à ton abonnement Google
              (zéro clé API, zéro mot de passe saisi dans RedStage)
            </p>
          </div>
          <em className={agyReady ? "" : "warnBadge"}>
            {status?.agyInstalled
              ? status.agyAuthenticated
                ? "Connecté · Compte Google actif"
                : "Installé · Connexion requise"
              : "CLI agy non installé"}
          </em>
        </div>

        <div className="secretsGrid">
          <section>
            <strong>État détecté sur ce poste</strong>
            <code>
              Binaire agy :{" "}
              {status?.agyInstalled
                ? status.agyPath ?? "présent"
                : "absent du PATH (~/.local/bin/agy)"}
            </code>
            <code>
              Session Antigravity (~/.gemini/antigravity-cli/) :{" "}
              {status?.agyAuthenticated ? "Active" : "Aucune session détectée"}
            </code>
          </section>

          <section>
            <label className="stackedLabel">
              Modèle IA utilisé par AI Director
              <select
                value={model}
                style={{
                  background: "#ffffff",
                  color: "#14171d",
                  border: "1px solid #d5dbe4",
                }}
                onChange={(e) => setModel(e.target.value)}
              >
                <option value="gemini-helium-low">
                  Gemini Helium (Rapide · recommandé pour le Studio)
                </option>
                <option value="gemini-helium-medium">
                  Gemini Helium (Équilibré)
                </option>
                <option value="gemini-4-neon-medium">
                  Gemini Neon (Raisonnement avancé)
                </option>
                <option value="gemini-4-neon-high">
                  Gemini Neon (Raisonnement profond)
                </option>
                <option value="gemini-4-hydrogen-medium">
                  Gemini Hydrogen (Standard)
                </option>
              </select>
            </label>
          </section>
        </div>

        {!agyReady && (
          <section>
            <div className="pocHead">
              <strong>
                {status?.agyInstalled
                  ? "Connecter ton compte Google / Google One"
                  : "Installer & connecter Antigravity CLI (agy)"}
              </strong>
              <button
                type="button"
                className="miniBtn"
                onClick={() => copyCommand("agy")}
              >
                {copiedCmd === "agy" ? <Check /> : <Copy />}
                Copier
              </button>
            </div>
            <p style={{ marginTop: 4 }}>
              Ouvre un terminal sur ta machine, lance <code>agy</code> et choisis{" "}
              <strong>Continue with Google</strong>, puis clique sur{" "}
              <strong>Vérifier ma connexion</strong>. Plus d’infos sur{" "}
              <a
                href="https://antigravity.google"
                target="_blank"
                rel="noreferrer"
              >
                antigravity.google ↗
              </a>
              .
            </p>
          </section>
        )}

        <div className="headActions">
          <button
            type="button"
            className="primary"
            disabled={!!busy || model === status?.agyModel}
            onClick={() => savePatch({ agyModel: model }, "Modèle Antigravity")}
          >
            <ShieldCheck /> Enregistrer le modèle
          </button>
          <button
            type="button"
            className={agyReady ? "primary" : ""}
            disabled={!!busy || !agyReady}
            onClick={testAgy}
          >
            <Terminal />
            {busy === "test-agy"
              ? "Test en cours (~20 s)…"
              : "Tester Antigravity (agy)"}
          </button>
          <button type="button" disabled={!!busy} onClick={refresh}>
            <RefreshCw /> Vérifier ma connexion
          </button>
        </div>
      </article>

      {/* CARD 2: TEST PERSONA TOKENS */}
      <article className="pocPanel">
        <div className="dockerHeader">
          <div>
            <h2>
              Jetons & Personas de test locaux (réutilisés par Audit IDOR &
              Pipelines)
            </h2>
            <p>
              Optionnel : enregistre ici des jetons de test locaux pour que
              l’Audit BOLA/IDOR les utilise automatiquement sans les ressaisir.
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
            <strong>
              {status?.adminTokenConfigured ? "Configuré" : "Vide"}
            </strong>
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
            disabled={
              !!busy ||
              (!personaA.trim() &&
                !personaB.trim() &&
                !adminToken.trim() &&
                !devTotp.trim())
            }
            onClick={() => {
              const patch: Record<string, string> = {};
              if (personaA.trim()) patch.personaAToken = personaA.trim();
              if (personaB.trim()) patch.personaBToken = personaB.trim();
              if (adminToken.trim()) patch.adminToken = adminToken.trim();
              if (devTotp.trim()) patch.devTotpSecret = devTotp.trim();
              savePatch(patch, "Jetons personas");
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
                  "Effacement jetons",
                )
              }
            >
              <Trash2 /> Vider tous les jetons
            </button>
          )}
        </div>
      </article>
    </>
  );
}
