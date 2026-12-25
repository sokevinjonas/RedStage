import React, { useEffect, useState } from "react";
import {
  Bot,
  Check,
  Copy,
  KeyRound,
  LockKeyhole,
  RefreshCw,
  ShieldCheck,
  Sparkles,
  Terminal,
  Trash2,
  UserCheck,
  UserPlus,
} from "lucide-react";

import type { TaskReporter } from "./activity";

export type SecretsStatus = {
  agyInstalled: boolean;
  agyAuthenticated: boolean;
  agyPath: string | null;
  agyModel: string;
};

type AuthStep = {
  name: string;
  method: string;
  url: string;
  headers: Record<string, string>;
  body?: string | null;
  waitForOtp?: boolean;
  extract?: Record<string, string>;
  optional?: boolean;
};

type AuthRecipe = {
  workspaceId: string;
  name: string;
  strategy: string;
  authHeader: string;
  authScheme: string;
  otpSource?: {
    dockerContainer: string;
    regex: string;
    timeoutSecs: number;
  } | null;
  flows: Record<string, AuthStep[]>;
  defaultCredentials: Record<string, string>;
  identifierTemplate: string;
  source: string;
  updatedAt: number;
};

type IdentityPublic = {
  id: string;
  workspaceId: string;
  role: string;
  label: string;
  identifier: string;
  credentialKeys: string[];
  hasSession: boolean;
  hasRefreshToken: boolean;
  cookieCount: number;
  expiresAt: number | null;
  expiresInSecs: number | null;
  status: string;
  lastError: string | null;
  lastAuthAt: number | null;
  createdAt: number;
};

function formatRemaining(secs: number | null): string {
  if (secs === null) return "—";
  if (secs <= 0) return "Expiré";
  if (secs < 120) return `${secs} s`;
  if (secs < 7200) return `${Math.round(secs / 60)} min`;
  return `${Math.round(secs / 3600)} h`;
}

export function Secrets({
  stack,
  onTaskChange,
}: {
  stack: string;
  onTaskChange?: TaskReporter;
}) {
  const [status, setStatus] = useState<SecretsStatus>();
  const [model, setModel] = useState("gemini-helium-low");

  const [recipe, setRecipe] = useState<AuthRecipe | null>(null);
  const [recipeDraft, setRecipeDraft] = useState("");
  const [identities, setIdentities] = useState<IdentityPublic[]>([]);

  // Privileged profile form (universal: admin / staff / privileged)
  const [privRole, setPrivRole] = useState("admin");
  const [privIdentifier, setPrivIdentifier] = useState("");
  const [privPassword, setPrivPassword] = useState("");
  const [privTotp, setPrivTotp] = useState("");
  const [privManualToken, setPrivManualToken] = useState("");

  // Autonomous bot pool provisioning controls (universal role/prefix)
  const [botRole, setBotRole] = useState("user");
  const [botCount, setBotCount] = useState(2);
  const [botPrefix, setBotPrefix] = useState("bot");
  const [autoAuth, setAutoAuth] = useState(true);

  const [busy, setBusy] = useState("");
  const [feedback, setFeedback] = useState("");
  const [error, setError] = useState("");
  const [copiedCmd, setCopiedCmd] = useState("");

  useEffect(() => {
    if (!busy || busy === "refresh") {
      onTaskChange?.("secrets-op", null);
      return;
    }
    const labels: Record<string, string> = {
      "test-agy": "Test Antigravity (agy)",
      "detect-recipe": "Détection Recette Auth IA",
      provision: "Provisionnement bots SQLite",
      "save-priv": "Enregistrement profil privilégié",
      "save-recipe": "Sauvegarde recette Auth",
      purge: "Purge du pool d'identités",
    };
    onTaskChange?.("secrets-op", {
      screen: "secrets",
      title: labels[busy] ?? "Vérification / Auto-Auth",
      detail: stack,
    });
  }, [busy, stack, onTaskChange]);

  async function refresh() {
    setBusy("refresh");
    try {
      const [sRes, idRes] = await Promise.all([
        fetch("/api/secrets/status"),
        fetch("/api/identities?stack=" + encodeURIComponent(stack)),
      ]);
      if (sRes.ok) {
        const sData: SecretsStatus = await sRes.json();
        setStatus(sData);
        setModel(sData.agyModel || "gemini-helium-low");
      }
      if (idRes.ok) {
        const idData: {
          recipe: AuthRecipe | null;
          identities: IdentityPublic[];
        } = await idRes.json();
        setRecipe(idData.recipe ?? null);
        setRecipeDraft(
          idData.recipe ? JSON.stringify(idData.recipe, null, 2) : "",
        );
        setIdentities(idData.identities ?? []);
        const existingAdmin = (idData.identities ?? []).find((i) =>
          ["admin", "superadmin", "privileged", "staff"].includes(
            i.role.toLowerCase(),
          ),
        );
        if (existingAdmin && !privIdentifier) {
          setPrivRole(existingAdmin.role);
          setPrivIdentifier(existingAdmin.identifier);
        }
      }
    } catch {
      setError("Impossible de charger le coffre local et le pool d'identités.");
    } finally {
      setBusy("");
    }
  }

  useEffect(() => {
    setPrivIdentifier("");
    refresh();
  }, [stack]);

  async function saveModel() {
    setBusy("model");
    setFeedback("");
    setError("");
    try {
      const res = await fetch("/api/secrets", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ agyModel: model }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Échec de sauvegarde du modèle.");
        return;
      }
      setStatus(data);
      setFeedback(`Modèle ${model} enregistré (droits 0600).`);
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

  async function detectRecipeAi() {
    setBusy("detect-recipe");
    setFeedback("");
    setError("");
    try {
      const res = await fetch("/api/auth-recipe/detect", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ workspaceId: stack }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Impossible de déduire la recette Auth via IA.");
        return;
      }
      setRecipe(data);
      setRecipeDraft(JSON.stringify(data, null, 2));
      setFeedback(
        `Recette Auth universelle « ${data.name} » détectée et enregistrée pour ${stack} (${Object.keys(data.flows || {}).join(", ")}).`,
      );
    } catch {
      setError("Erreur réseau lors de la détection Auth IA.");
    } finally {
      setBusy("");
    }
  }

  async function saveRecipeJson() {
    setBusy("save-recipe");
    setFeedback("");
    setError("");
    try {
      const parsed = JSON.parse(recipeDraft);
      const res = await fetch("/api/auth-recipe/save", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ ...parsed, workspaceId: stack }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Recette JSON invalide.");
        return;
      }
      setRecipe(data);
      setRecipeDraft(JSON.stringify(data, null, 2));
      setFeedback(`Recette Auth sauvegardée pour ${stack}.`);
    } catch (err) {
      setError(
        err instanceof SyntaxError
          ? "JSON invalide dans l'éditeur de recette."
          : "Impossible d'enregistrer la recette.",
      );
    } finally {
      setBusy("");
    }
  }

  async function savePrivileged(e: React.FormEvent) {
    e.preventDefault();
    if (!privIdentifier.trim()) return;
    setBusy("save-priv");
    setFeedback("");
    setError("");
    try {
      const credentials: Record<string, string> = {};
      if (privPassword.trim()) {
        credentials.password = privPassword.trim();
        credentials.pin = privPassword.trim();
      }
      if (privTotp.trim()) {
        credentials.totpSecret = privTotp.trim();
      }
      const res = await fetch("/api/identities/upsert", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          workspaceId: stack,
          role: privRole.trim() || "admin",
          identifier: privIdentifier.trim(),
          credentials,
          manualToken: privManualToken.trim() || null,
        }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Impossible d'enregistrer le profil privilégié.");
        return;
      }
      setPrivPassword("");
      setPrivTotp("");
      setPrivManualToken("");
      setFeedback(
        `Profil privilégié ${data.identifier} (${data.role}) enregistré en local (SQLite 0600).`,
      );
      await refresh();
    } catch {
      setError("Erreur réseau lors de l'enregistrement.");
    } finally {
      setBusy("");
    }
  }

  async function provisionBots() {
    setBusy("provision");
    setFeedback("");
    setError("");
    try {
      const res = await fetch("/api/identities/provision", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          workspaceId: stack,
          role: botRole.trim() || "user",
          count: botCount,
          prefix: botPrefix.trim() || "bot",
          authenticate: autoAuth,
        }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Échec de provisionnement des bots.");
        return;
      }
      if (data.errors?.length) {
        setError(data.errors.slice(0, 3).join(" | "));
      }
      setFeedback(
        `${data.created?.length ?? 0} bot(s) provisionné(s) · ${data.authenticated ?? 0} authentifié(s)` +
          (!data.hasRecipe && autoAuth
            ? " (détecte d'abord la recette Auth IA pour les authentifier automatiquement)."
            : "."),
      );
      await refresh();
    } catch {
      setError("Erreur réseau lors du provisionnement.");
    } finally {
      setBusy("");
    }
  }

  async function runAutoAuth(opts: {
    identityId?: string;
    role?: string;
    force?: boolean;
  }) {
    setBusy("auth-" + (opts.identityId ?? opts.role ?? "all"));
    setFeedback("");
    setError("");
    try {
      const res = await fetch("/api/identities/auth", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          workspaceId: stack,
          identityId: opts.identityId ?? null,
          role: opts.role ?? null,
          force: Boolean(opts.force),
        }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Échec d'auto-authentification.");
        return;
      }
      if (data.errors?.length) {
        setError(data.errors.slice(0, 3).join(" | "));
      }
      setFeedback(
        `Auto-auth : ${data.alreadyFresh} déjà valide(s), ${data.refreshed} ré-authentifiée(s), ${data.failed} erreur(s).`,
      );
      await refresh();
    } catch {
      setError("Erreur réseau lors de la vérification/ré-authentification.");
    } finally {
      setBusy("");
    }
  }

  async function purgePool(opts: { identityId?: string; role?: string }) {
    setBusy("purge");
    setFeedback("");
    setError("");
    try {
      const res = await fetch("/api/identities/purge", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          workspaceId: stack,
          identityId: opts.identityId ?? null,
          role: opts.role ?? null,
        }),
      });
      const data = await res.json();
      if (!res.ok) {
        setError(data.error || "Échec de suppression.");
        return;
      }
      setFeedback(`${data.removed ?? 0} identité(s) retirée(s) du pool local.`);
      await refresh();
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
  const flowNames = recipe ? Object.keys(recipe.flows || {}) : [];

  return (
    <>
      <article className="pentestHeader">
        <div className="toolbar">
          <h2>
            <KeyRound /> Secrets, Connexion IA & Pool d’identités ({stack})
          </h2>
          <em className="scopePill">
            <LockKeyhole /> Stockage local 0600 · Auto-auth & Auto-refresh
          </em>
          <button
            type="button"
            disabled={!!busy}
            onClick={refresh}
            style={{ marginInlineStart: "auto" }}
          >
            <RefreshCw />
            Actualiser
          </button>
        </div>
        <p style={{ marginTop: 8 }}>
          Moteur IA connecté à ton compte Google via <code>agy</code>, recette
          d’authentification universelle déduite par l’IA et pool d’identités
          SQLite vérifié et ré-authentifié automatiquement avant chaque action
          ou audit.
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
              Moteur IA unique connecté directement à ton abonnement Google
              (zéro clé API manuelle)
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
              Modèle IA utilisé par AI Director & Détection Auth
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
              <strong>Connecter ton compte Google / Google One</strong>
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
              <strong>Vérifier ma connexion</strong>.
            </p>
          </section>
        )}

        <div className="headActions">
          <button
            type="button"
            className="primary"
            disabled={!!busy || model === status?.agyModel}
            onClick={saveModel}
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

      {/* CARD 2: UNIVERSAL AUTH RECIPE (AI-DETECTED PER WORKSPACE) */}
      <article className="pocPanel">
        <div className="dockerHeader">
          <div>
            <h2>Recette d’authentification universelle · {stack}</h2>
            <p>
              L’IA analyse le schéma/doc du projet actif (REST, GraphQL, JWT,
              Cookies, OTP Docker ou MFA) pour que les bots s’authentifient et
              renouvellent leurs sessions tout seuls.
            </p>
          </div>
          <em className={recipe ? "" : "warnBadge"}>
            {recipe
              ? `${recipe.strategy || "universelle"} · ${flowNames.length} flux`
              : "Non détectée"}
          </em>
        </div>

        {recipe ? (
          <section>
            <div className="outcomeTop">
              <strong>{recipe.name}</strong>
              <span className="badge">{recipe.authHeader}</span>
              {recipe.authScheme && (
                <span className="badge">{recipe.authScheme}</span>
              )}
              {flowNames.map((f) => (
                <span key={f} className="badge badge-cli">
                  flux: {f}
                </span>
              ))}
              {recipe.otpSource?.dockerContainer && (
                <span className="badge badge-swarm">
                  OTP Docker: {recipe.otpSource.dockerContainer}
                </span>
              )}
            </div>
            <small style={{ display: "block", marginTop: 6 }}>
              Source : {recipe.source} · Modèle d’identifiant :{" "}
              <code>{recipe.identifierTemplate}</code>
            </small>
          </section>
        ) : (
          <section>
            Aucune recette enregistrée pour <code>{stack}</code>. Clique sur{" "}
            <strong>Détecter recette Auth via IA (agy)</strong> pour laisser
            RedStage apprendre automatiquement comment se connecter sur ce
            projet.
          </section>
        )}

        <div className="headActions">
          <button
            type="button"
            className="primary"
            disabled={!!busy || !agyReady}
            onClick={detectRecipeAi}
          >
            <Sparkles />
            {busy === "detect-recipe"
              ? "Analyse du projet par agy (~25 s)…"
              : recipe
                ? "Re-détecter recette Auth (IA agy)"
                : "Détecter recette Auth via IA (agy)"}
          </button>
        </div>

        <details>
          <summary>Voir / ajuster la recette Auth JSON (universelle)</summary>
          <div className="builder" style={{ marginTop: 8 }}>
            <textarea
              className="recipeEditor"
              rows={10}
              value={recipeDraft}
              placeholder='Clique sur "Détecter recette Auth via IA (agy)" ou colle une recette AuthRecipe JSON universelle...'
              onChange={(e) => setRecipeDraft(e.target.value)}
            />
            <div className="headActions">
              <button
                type="button"
                disabled={!!busy || !recipeDraft.trim()}
                onClick={saveRecipeJson}
              >
                Enregistrer la recette JSON
              </button>
            </div>
          </div>
        </details>
      </article>

      {/* CARD 3: PRIVILEGED PROFILE + AUTONOMOUS BOT IDENTITY POOL */}
      <article className="pocPanel">
        <div className="dockerHeader">
          <div>
            <h2>
              <Bot /> Identités & Auto-Auth · {stack} ({identities.length})
            </h2>
            <p>
              Seuls les comptes privilégiés (ex : <code>admin</code>) demandent
              leurs identifiants de base ; les autres bots sont créés, vérifiés
              et ré-authentifiés automatiquement dans SQLite.
            </p>
          </div>
          <div className="headActions">
            <button
              type="button"
              disabled={!!busy || identities.length === 0 || !recipe}
              onClick={() => runAutoAuth({ force: false })}
            >
              <UserCheck />
              {busy.startsWith("auth-")
                ? "Vérification…"
                : "Vérifier & Ré-auth expirés"}
            </button>
            {identities.length > 0 && (
              <button
                type="button"
                disabled={!!busy}
                onClick={() => purgePool({})}
              >
                <Trash2 /> Purger le pool
              </button>
            )}
          </div>
        </div>

        <div className="secretsGrid">
          {/* SUB-PANEL A: PRIVILEGED ACCOUNT (HIGH PERMISSIONS ONLY) */}
          <form className="pocPanel" onSubmit={savePrivileged}>
            <section>
              <strong>Compte privilégié (haute permission)</strong>
              <p style={{ marginTop: 4 }}>
                Renseigne uniquement l’identifiant (et mot de passe / TOTP dev
                si requis) — le bot renouvellera son jeton automatiquement.
              </p>
            </section>
            <div className="inlineGrid">
              <label className="stackedLabel">
                Rôle
                <input
                  value={privRole}
                  placeholder="admin"
                  onChange={(e) => setPrivRole(e.target.value)}
                />
              </label>
              <label className="stackedLabel">
                Identifiant (email ou login)
                <input
                  required
                  value={privIdentifier}
                  placeholder="admin@projet.local"
                  onChange={(e) => setPrivIdentifier(e.target.value)}
                />
              </label>
            </div>
            <div className="inlineGrid">
              <label className="stackedLabel">
                Mot de passe / PIN dev (optionnel)
                <input
                  type="password"
                  value={privPassword}
                  placeholder="Laissé vide = inchangé"
                  onChange={(e) => setPrivPassword(e.target.value)}
                />
              </label>
              <label className="stackedLabel">
                Secret TOTP Base32 dev (optionnel)
                <input
                  type="password"
                  value={privTotp}
                  placeholder="Pour 2FA/3FA auto"
                  onChange={(e) => setPrivTotp(e.target.value)}
                />
              </label>
            </div>
            <details>
              <summary>Option de secours · Jeton manuel statique</summary>
              <label className="stackedLabel" style={{ marginTop: 8 }}>
                Jeton Bearer (uniquement si l’app cible n’a pas de login local)
                <input
                  type="password"
                  value={privManualToken}
                  placeholder="Optionnel"
                  onChange={(e) => setPrivManualToken(e.target.value)}
                />
              </label>
            </details>
            <div className="headActions">
              <button
                type="submit"
                className="primary"
                disabled={!!busy || !privIdentifier.trim()}
              >
                Enregistrer profil privilégié
              </button>
              <button
                type="button"
                disabled={!!busy || !recipe}
                onClick={() => runAutoAuth({ role: privRole, force: true })}
              >
                <UserCheck /> Connecter / Renouveler
              </button>
            </div>
          </form>

          {/* SUB-PANEL B: AUTONOMOUS BOT POOL PROVISIONER */}
          <div className="pocPanel">
            <section>
              <strong>Pool de bots autonomes (SQLite)</strong>
              <p style={{ marginTop: 4 }}>
                Crée et connecte automatiquement des comptes standard réutilisés
                par <strong>AI Stage</strong>, <strong>Pipelines</strong> (
                <code>{"{{bot:0:token}}"}</code>) et{" "}
                <strong>Audit défensif BOLA/IDOR</strong>.
              </p>
            </section>
            <div className="targetGrid">
              <label className="stackedLabel">
                Rôle libre
                <input
                  value={botRole}
                  placeholder="user"
                  onChange={(e) => setBotRole(e.target.value)}
                />
              </label>
              <label className="stackedLabel">
                Préfixe
                <input
                  value={botPrefix}
                  placeholder="bot"
                  onChange={(e) => setBotPrefix(e.target.value)}
                />
              </label>
              <label className="stackedLabel">
                Quantité (1–50)
                <input
                  type="number"
                  min={1}
                  max={50}
                  value={botCount}
                  onChange={(e) =>
                    setBotCount(
                      Math.max(1, Math.min(50, Number(e.target.value) || 1)),
                    )
                  }
                />
              </label>
            </div>
            <label
              style={{
                display: "flex",
                alignItems: "center",
                gap: 8,
                marginTop: 0,
                fontSize: 12.5,
              }}
            >
              <input
                type="checkbox"
                style={{ width: "auto" }}
                checked={autoAuth}
                onChange={(e) => setAutoAuth(e.target.checked)}
              />
              Authentifier immédiatement via la recette Auth active
            </label>
            <div className="headActions">
              <button
                type="button"
                className="primary"
                disabled={!!busy}
                onClick={provisionBots}
              >
                <UserPlus />
                {busy === "provision"
                  ? "Création & auth…"
                  : `Générer ${botCount} bot(s)`}
              </button>
            </div>
          </div>
        </div>

        {/* LIVE IDENTITIES TABLE */}
        {identities.length > 0 && (
          <div className="scroll">
            <table>
              <thead>
                <tr>
                  {[
                    "Label",
                    "Rôle",
                    "Identifiant",
                    "Credentials",
                    "Session",
                    "Expire dans",
                    "Actions",
                  ].map((h) => (
                    <th key={h}>{h}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {identities.map((id) => (
                  <tr key={id.id}>
                    <td>
                      <strong>{id.label}</strong>
                    </td>
                    <td>
                      <span
                        className={
                          "badge " +
                          (id.role === "admin" ? "badge-race" : "badge-cli")
                        }
                      >
                        {id.role}
                      </span>
                    </td>
                    <td>{id.identifier}</td>
                    <td>
                      {id.credentialKeys.length
                        ? id.credentialKeys.join(", ")
                        : "—"}
                    </td>
                    <td>
                      <em
                        className={
                          id.status === "active"
                            ? ""
                            : id.status === "error"
                              ? "errBadge"
                              : "warnBadge"
                        }
                        title={id.lastError ?? ""}
                      >
                        {id.status === "active"
                          ? id.hasRefreshToken
                            ? "Actif (auto-refresh)"
                            : "Actif"
                          : id.status === "expired"
                            ? "Expiré"
                            : id.status === "error"
                              ? "Erreur"
                              : "En attente"}
                      </em>
                      {id.lastError && (
                        <small
                          className="failed"
                          style={{ display: "block", marginTop: 3 }}
                        >
                          {id.lastError}
                        </small>
                      )}
                    </td>
                    <td>{formatRemaining(id.expiresInSecs)}</td>
                    <td>
                      <div className="headActions">
                        <button
                          type="button"
                          className="miniBtn"
                          disabled={!!busy || !recipe}
                          onClick={() =>
                            runAutoAuth({ identityId: id.id, force: true })
                          }
                        >
                          <RefreshCw /> Ré-auth
                        </button>
                        <button
                          type="button"
                          className="miniBtn"
                          disabled={!!busy}
                          onClick={() => purgePool({ identityId: id.id })}
                        >
                          <Trash2 />
                        </button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </article>
    </>
  );
}
