import React, { useEffect, useRef, useState } from "react";
import {
  Bot,
  Check,
  Clock,
  Copy,
  Disc,
  Download,
  Globe,
  KeyRound,
  Monitor,
  Play,
  RefreshCw,
  Smartphone,
  Sparkles,
  Square,
  X,
  Zap,
} from "lucide-react";
import type { SecretsStatus } from "./Secrets";

type Frame = {
  frame: string;
  actor: number;
  url?: string;
  title?: string;
  width?: number;
  height?: number;
  paused: boolean;
  recording?: boolean;
  virtualDays?: number;
};
type NetworkEntry = {
  actor: number;
  method: string;
  path: string;
  status: number;
  ms: number;
  type: string;
  flag: string;
  atMs: number;
};
type ConsoleEntry = {
  actor: number;
  level: string;
  text: string;
  atMs: number;
};
type RecordedStep = {
  index: number;
  actor: number;
  action: string;
  target: string;
  url: string;
  code: string;
};
type AiSuggestion = {
  id: string;
  category: string;
  title: string;
  prompt: string;
  actors: number;
  heroes: number;
  days: number;
  modules: string[];
};
type AiPhase = {
  index: number;
  actor: string;
  kind: string;
  title: string;
  detail: string;
  endpoint: string | null;
};
type CompiledMission = {
  provider: string;
  projectName: string;
  summary: string;
  actors: number;
  heroes: number;
  days: number;
  useTimeWarp: boolean;
  runPentest: boolean;
  phases: AiPhase[];
  suggestedPipeline?: unknown;
};
type AiDiagnosis = {
  provider: string;
  severity: string;
  rootCause: string;
  suggestedFix: string;
  checks: string[];
};

export function Stage({
  stack,
  docker,
  logs,
  running,
  onOpenSecrets,
}: {
  stack: string;
  docker: { name: string; status: string }[];
  logs: string[];
  running: boolean;
  onOpenSecrets: () => void;
}) {
  // Real AI Director state (ONLY real Gemini engines: gemini-cli or gemini-api — ZERO fake local mode)
  const [aiProvider, setAiProvider] = useState<"gemini-cli" | "gemini-api">(
    "gemini-cli",
  );
  const [secretsStatus, setSecretsStatus] = useState<SecretsStatus>();
  const [aiModalProvider, setAiModalProvider] = useState<
    "gemini-cli" | "gemini-api" | null
  >(null);
  const [modalKeyInput, setModalKeyInput] = useState("");
  const [modalBusy, setModalBusy] = useState(false);
  const [modalError, setModalError] = useState("");
  const [copiedCmd, setCopiedCmd] = useState("");

  const [aiPrompt, setAiPrompt] = useState("");
  const [aiSuggestions, setAiSuggestions] = useState<AiSuggestion[]>([]);
  const [aiMission, setAiMission] = useState<CompiledMission>();
  const [aiDiagnosis, setAiDiagnosis] = useState<AiDiagnosis>();
  const [aiBusy, setAiBusy] = useState(false);

  // Live real-URL Playwright config
  const [targetUrl, setTargetUrl] = useState("http://127.0.0.1:8090/");
  const [adminUrl, setAdminUrl] = useState("http://127.0.0.1:5173/");
  const [liveHeroes, setLiveHeroes] = useState(2);
  const [navUrl, setNavUrl] = useState(
    "http://127.0.0.1:8090/verify/LIG-2026-TEST",
  );
  const [typeInput, setTypeInput] = useState("");
  const [timewarpDays, setTimewarpDays] = useState(1);
  const [timewarpInfo, setTimewarpInfo] = useState("");
  const [timewarpBusy, setTimewarpBusy] = useState(false);

  // Live Playwright session state
  const [current, setCurrent] = useState<Frame>();
  const [network, setNetwork] = useState<NetworkEntry[]>([]);
  const [consoleLogs, setConsoleLogs] = useState<ConsoleEntry[]>([]);
  const [recorded, setRecorded] = useState<RecordedStep[]>([]);
  const [recordedScript, setRecordedScript] = useState("");
  const [recording, setRecording] = useState(false);
  const [tab, setTab] = useState<"network" | "console" | "recorder">("network");
  const [copiedScript, setCopiedScript] = useState(false);

  const [trace, setTrace] = useState("");
  const [message, setMessage] = useState("");
  const [live, setLive] = useState(false);
  const socket = useRef<WebSocket | null>(null);

  useEffect(
    () => () => {
      socket.current?.close();
    },
    [],
  );

  async function refreshAiStatus(): Promise<SecretsStatus | undefined> {
    try {
      const res = await fetch("/api/secrets/status");
      if (!res.ok) return undefined;
      const data: SecretsStatus = await res.json();
      setSecretsStatus(data);
      return data;
    } catch {
      return undefined;
    }
  }

  useEffect(() => {
    refreshAiStatus().then((st) => {
      if (!st) return;
      // Pick whichever real Gemini provider is already ready, otherwise default to gemini-cli
      if (st.geminiApiConfigured && !st.geminiCliAuthenticated) {
        setAiProvider("gemini-api");
      }
    });
  }, []);

  function isProviderReady(
    prov: "gemini-cli" | "gemini-api",
    st = secretsStatus,
  ): boolean {
    if (!st) return false;
    return prov === "gemini-api"
      ? st.geminiApiConfigured
      : st.geminiCliInstalled && st.geminiCliAuthenticated;
  }

  async function ensureProviderReady(
    prov: "gemini-cli" | "gemini-api",
  ): Promise<boolean> {
    const fresh = (await refreshAiStatus()) ?? secretsStatus;
    if (isProviderReady(prov, fresh)) return true;
    setModalError("");
    setModalKeyInput("");
    setAiModalProvider(prov);
    return false;
  }

  async function handleProviderChange(next: "gemini-cli" | "gemini-api") {
    setAiProvider(next);
    const fresh = await refreshAiStatus();
    if (!isProviderReady(next, fresh)) {
      setModalError("");
      setModalKeyInput("");
      setAiModalProvider(next);
    }
  }

  async function saveKeyFromModal(e: React.FormEvent) {
    e.preventDefault();
    if (!modalKeyInput.trim()) return;
    setModalBusy(true);
    setModalError("");
    try {
      const saveRes = await fetch("/api/secrets", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ geminiApiKey: modalKeyInput.trim() }),
      });
      if (!saveRes.ok) {
        setModalError("Impossible d'enregistrer la clé dans le coffre local.");
        return;
      }
      const testRes = await fetch("/api/secrets/test-ai", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ provider: "gemini-api" }),
      });
      const testData = await testRes.json();
      await refreshAiStatus();
      if (!testRes.ok) {
        setModalError(testData.error || "Clé API rejetée par Google Gemini.");
        return;
      }
      setModalKeyInput("");
      setAiModalProvider(null);
      setMessage("Clé Gemini API vérifiée et enregistrée !");
    } catch {
      setModalError("Erreur réseau lors de la vérification.");
    } finally {
      setModalBusy(false);
    }
  }

  async function recheckCliFromModal() {
    setModalBusy(true);
    setModalError("");
    const fresh = await refreshAiStatus();
    setModalBusy(false);
    if (fresh?.geminiCliInstalled && fresh?.geminiCliAuthenticated) {
      setAiModalProvider(null);
      setMessage("Compte Google connecté via Gemini CLI !");
    } else {
      setModalError(
        fresh?.geminiCliInstalled
          ? "Aucune session Google active détectée dans ~/.gemini/. Lance `gemini` dans un terminal puis connecte-toi."
          : "Le binaire `gemini` n'est pas encore installé dans le PATH.",
      );
    }
  }

  async function copyModalCmd(cmd: string) {
    try {
      await navigator.clipboard.writeText(cmd);
      setCopiedCmd(cmd);
      setTimeout(() => setCopiedCmd(""), 1800);
    } catch {
      setCopiedCmd("");
    }
  }

  async function loadAiSuggestions() {
    if (!(await ensureProviderReady(aiProvider))) return;
    setAiBusy(true);
    setMessage("");
    try {
      const res = await fetch("/api/ai/suggest", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ stack, provider: aiProvider }),
      });
      const data = await res.json();
      if (res.status === 401 && data.code === "AI_AUTH_REQUIRED") {
        setAiModalProvider(aiProvider);
        return;
      }
      if (!res.ok) {
        setMessage(data.error || "Impossible de générer les suggestions Gemini.");
        return;
      }
      setAiSuggestions(data.suggestions ?? []);
    } catch {
      setMessage("Impossible de joindre l'API IA RedStage.");
    } finally {
      setAiBusy(false);
    }
  }

  async function generateActionPlan(overridePrompt?: string) {
    const text = (overridePrompt ?? aiPrompt).trim();
    if (!text) return;
    if (!(await ensureProviderReady(aiProvider))) return;
    setAiBusy(true);
    setMessage("");
    try {
      const res = await fetch("/api/ai/compile", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ stack, provider: aiProvider, prompt: text }),
      });
      const data = await res.json();
      if (res.status === 401 && data.code === "AI_AUTH_REQUIRED") {
        setAiModalProvider(aiProvider);
        return;
      }
      if (!res.ok) {
        setMessage(data.error || "Impossible de générer le plan d'actions.");
        return;
      }
      setAiMission(data);
      setLiveHeroes(Math.max(1, Math.min(5, data.heroes || 2)));
      if (data.days > 0) setTimewarpDays(data.days);
    } catch {
      setMessage("Erreur réseau lors de la génération du plan.");
    } finally {
      setAiBusy(false);
    }
  }

  async function runCompiledPipeline() {
    if (!aiMission?.suggestedPipeline) return;
    try {
      const res = await fetch("/api/pipeline/run", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(aiMission.suggestedPipeline),
      });
      if (res.ok) {
        setMessage(
          "Étapes API/Swarm lancées (suis la progression dans le terminal en bas ou API & Commandes CLI).",
        );
      } else {
        const err = await res.json().catch(() => ({}));
        setMessage(err.error || "Exécution refusée.");
      }
    } catch {
      setMessage("Erreur de lancement du pipeline.");
    }
  }

  async function runAiDiagnosis() {
    if (!(await ensureProviderReady(aiProvider))) return;
    const errSummary =
      consoleLogs[0]?.text ||
      network.find((n) => n.status >= 400 || n.flag !== "OK")?.path ||
      "Analyse santé générale de la session";
    setAiBusy(true);
    try {
      const res = await fetch("/api/ai/diagnose", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          provider: aiProvider,
          errorText: errSummary,
          dockerLogs: logs.slice(-10),
          targetUrl: current?.url || targetUrl,
        }),
      });
      const data = await res.json();
      if (res.status === 401 && data.code === "AI_AUTH_REQUIRED") {
        setAiModalProvider(aiProvider);
        return;
      }
      if (res.ok) setAiDiagnosis(data);
      else setMessage(data.error || "Diagnostic IA indisponible.");
    } finally {
      setAiBusy(false);
    }
  }

  function sendRaw(payload: string | object) {
    if (socket.current?.readyState === WebSocket.OPEN) {
      socket.current.send(
        typeof payload === "string" ? payload : JSON.stringify(payload),
      );
    }
  }

  function startLiveReal() {
    setLive(true);
    setMessage("Démarrage des contextes Chromium sur tes URLs locales…");
    setCurrent(undefined);
    setTrace("");
    setNetwork([]);
    setConsoleLogs([]);
    setRecorded([]);
    setRecordedScript("");
    setRecording(false);

    const qs = new URLSearchParams({
      mode: "live",
      heroes: String(liveHeroes),
      days: "0",
      targetUrl: targetUrl.trim(),
    });
    if (adminUrl.trim()) qs.set("adminUrl", adminUrl.trim());

    const ws = new WebSocket(
      "ws://" + location.host + "/ws/stage?" + qs.toString(),
    );
    socket.current = ws;
    let finished = false;

    ws.onmessage = (event) => {
      const data = JSON.parse(event.data);
      if (data.frame) {
        setCurrent(data);
        setMessage("");
      }
      if (data.network) {
        setNetwork((prev) => [data.network, ...prev].slice(0, 120));
      }
      if (data.console) {
        setConsoleLogs((prev) => [data.console, ...prev].slice(0, 120));
      }
      if (typeof data.recording === "boolean") {
        setRecording(data.recording);
      }
      if (data.recorded) {
        setRecorded((prev) => [...prev, data.recorded]);
      }
      if (data.recordedScript) {
        setRecordedScript(data.recordedScript);
      }
      if (data.trace) setTrace(data.trace);
      if (data.error) {
        finished = true;
        setMessage(data.error);
      }
      if (data.done) {
        finished = true;
        setRecording(false);
        setMessage("Session Playwright terminée (trace disponible).");
      }
    };
    ws.onclose = () => {
      setLive(false);
      setRecording(false);
      if (!finished) {
        setMessage(
          "Connexion Stage fermée. Vérifier que les URLs locales répondent et respectent Scope Guard.",
        );
      }
    };
  }

  function handleStageClick(e: React.MouseEvent<HTMLImageElement>) {
    if (!live) return;
    const rect = e.currentTarget.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const x = (e.clientX - rect.left) / rect.width;
    const y = (e.clientY - rect.top) / rect.height;
    sendRaw({ cmd: "click", x, y });
  }

  async function runDbTimeWarp() {
    setTimewarpBusy(true);
    setTimewarpInfo("");
    try {
      const res = await fetch("/api/docker/timewarp", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ stack, days: timewarpDays }),
      });
      const json = await res.json();
      if (!res.ok) {
        setTimewarpInfo("Erreur Time-Warp DB : " + (json.error || "refusé"));
      } else {
        setTimewarpInfo(
          `Time-Warp DB +${json.daysShifted}j sur ${json.dbContainer} : ${json.totalRows} ligne(s) décalée(s)` +
            (json.hasSnapshot ? " (snapshot prêt)" : " (pense au Snapshot DB)"),
        );
        if (live) {
          for (let i = 0; i < Math.abs(timewarpDays); i++) {
            sendRaw({ cmd: "day" });
          }
        }
      }
    } catch {
      setTimewarpInfo("Impossible d'appliquer Time-Warp DB.");
    } finally {
      setTimewarpBusy(false);
    }
  }

  function downloadScript() {
    if (!recordedScript) return;
    const blob = new Blob([recordedScript], { type: "text/typescript" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = "redstage-recorded.spec.ts";
    a.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  }

  async function copyScript() {
    if (!recordedScript) return;
    try {
      await navigator.clipboard.writeText(recordedScript);
      setCopiedScript(true);
      setTimeout(() => setCopiedScript(false), 1800);
    } catch {
      setCopiedScript(false);
    }
  }

  const readyNow = isProviderReady(aiProvider);

  return (
    <>
      {/* AI CONNECTION MODAL (Opaque, 100% flat) */}
      {aiModalProvider && (
        <div
          className="modalBackdrop"
          role="dialog"
          aria-modal="true"
          aria-label="Configuration connexion IA Gemini"
        >
          <article className="modalCard">
            <div className="dockerHeader" style={{ marginBottom: 10 }}>
              <div>
                <h2>
                  <KeyRound />
                  {aiModalProvider === "gemini-api"
                    ? "Clé Gemini API requise"
                    : "Connexion Compte Google / Google One requise"}
                </h2>
                <p>
                  {aiModalProvider === "gemini-api"
                    ? "Aucune clé GEMINI_API_KEY n'est configurée pour utiliser Gemini API."
                    : "Gemini CLI doit être authentifié avec ton compte Google / Google One."}
                </p>
              </div>
              <button
                type="button"
                className="miniBtn"
                aria-label="Fermer"
                onClick={() => setAiModalProvider(null)}
              >
                <X />
              </button>
            </div>

            {aiModalProvider === "gemini-api" ? (
              <form className="pocPanel" onSubmit={saveKeyFromModal}>
                <label style={{ marginTop: 0 }}>
                  Coller votre clé Gemini API (Google AI Studio)
                  <input
                    type="password"
                    required
                    autoFocus
                    value={modalKeyInput}
                    placeholder="AIza..."
                    onChange={(e) => setModalKeyInput(e.target.value)}
                  />
                </label>
                <p>
                  Tu peux générer une clé gratuitement sur{" "}
                  <a
                    href="https://aistudio.google.com/apikey"
                    target="_blank"
                    rel="noreferrer"
                  >
                    aistudio.google.com/apikey ↗
                  </a>
                  . Elle sera sauvegardée uniquement en local (<code>.redstage/secrets.json</code>,
                  droits <code>0600</code>).
                </p>
                {modalError && (
                  <p role="alert" className="failed" style={{ fontWeight: 600 }}>
                    {modalError}
                  </p>
                )}
                <div className="headActions">
                  <button
                    type="submit"
                    className="primary"
                    disabled={modalBusy || !modalKeyInput.trim()}
                  >
                    {modalBusy ? "Vérification…" : "Enregistrer & Tester"}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setAiModalProvider(null);
                      onOpenSecrets();
                    }}
                  >
                    Ouvrir Secrets & Clés
                  </button>
                </div>
              </form>
            ) : (
              <div className="pocPanel">
                <section>
                  <strong>État sur ta machine</strong>
                  <code>
                    Binaire gemini :{" "}
                    {secretsStatus?.geminiCliInstalled
                      ? `Installé (${secretsStatus.geminiCliPath ?? "OK"})`
                      : "Non installé"}
                  </code>
                  <code>
                    Compte Google OAuth (~/.gemini/) :{" "}
                    {secretsStatus?.geminiCliAuthenticated
                      ? "Connecté"
                      : "Non authentifié"}
                  </code>
                </section>

                {!secretsStatus?.geminiCliInstalled && (
                  <section>
                    <div className="pocHead">
                      <strong>1. Installer Gemini CLI</strong>
                      <button
                        type="button"
                        className="miniBtn"
                        onClick={() =>
                          copyModalCmd("npm install -g @google/gemini-cli")
                        }
                      >
                        {copiedCmd === "npm install -g @google/gemini-cli" ? (
                          <Check />
                        ) : (
                          <Copy />
                        )}
                        Copier
                      </button>
                    </div>
                    <code>npm install -g @google/gemini-cli</code>
                  </section>
                )}

                <section>
                  <div className="pocHead">
                    <strong>
                      Connecte ton compte Google / Google One dans un terminal
                    </strong>
                    <button
                      type="button"
                      className="miniBtn"
                      onClick={() => copyModalCmd("gemini")}
                    >
                      {copiedCmd === "gemini" ? <Check /> : <Copy />}
                      Copier
                    </button>
                  </div>
                  <p style={{ marginTop: 4 }}>
                    Lance <code>gemini</code> dans un terminal, sélectionne{" "}
                    <strong>Login with Google</strong>, termine la connexion dans le
                    navigateur, puis clique ci-dessous sur{" "}
                    <strong>Vérifier ma connexion</strong>.
                  </p>
                </section>

                {modalError && (
                  <p role="alert" className="failed" style={{ fontWeight: 600 }}>
                    {modalError}
                  </p>
                )}

                <div className="headActions">
                  <button
                    type="button"
                    className="primary"
                    disabled={modalBusy}
                    onClick={recheckCliFromModal}
                  >
                    <RefreshCw />
                    {modalBusy ? "Vérification…" : "Vérifier ma connexion"}
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setAiModalProvider("gemini-api");
                      setAiProvider("gemini-api");
                      setModalError("");
                    }}
                  >
                    Utiliser une clé Gemini API à la place
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setAiModalProvider(null);
                      onOpenSecrets();
                    }}
                  >
                    Ouvrir Secrets & Clés
                  </button>
                </div>
              </div>
            )}
          </article>
        </div>
      )}

      {/* TOP CARD: AI DIRECTOR + LIVE TARGET SETUP */}
      <article className="mission">
        <div className="aiDirectorBox">
          <div className="toolbar">
            <span className="badge badge-race">
              <Sparkles /> AI Director ({stack})
            </span>
            <select
              aria-label="Moteur IA Gemini"
              value={aiProvider}
              disabled={aiBusy}
              onChange={(e) =>
                handleProviderChange(
                  e.target.value as "gemini-cli" | "gemini-api",
                )
              }
            >
              <option value="gemini-cli">
                Gemini · Compte Google / Google One (CLI)
              </option>
              <option value="gemini-api">Gemini · Clé API (AI Studio)</option>
            </select>
            <em className={readyNow ? "" : "errBadge"}>
              {readyNow
                ? aiProvider === "gemini-api"
                  ? `API prête (${secretsStatus?.geminiApiHint ?? "OK"})`
                  : `Connecté (${secretsStatus?.geminiCliAccountHint ?? "Google"})`
                : "Configuration requise"}
            </em>
            {!readyNow && (
              <button
                type="button"
                className="miniBtn"
                onClick={() => setAiModalProvider(aiProvider)}
              >
                <KeyRound /> Configurer
              </button>
            )}
            <button
              type="button"
              disabled={aiBusy}
              onClick={loadAiSuggestions}
              style={{ marginInlineStart: "auto" }}
            >
              <Sparkles /> Suggestions IA
            </button>
          </div>

          <textarea
            className="aiPromptArea"
            aria-label="Décrire le scénario de simulation"
            rows={4}
            placeholder={
              "Décris en français le scénario complet que tu veux simuler...\nExemple : L'admin se connecte au back-office, crée une saison FC Mobile pour dans 4 jours (8 joueurs, mise 5 IGO), ensuite 8 bots joueurs s'inscrivent, on avance au jour J avec Time-Warp, ils jouent jusqu'à la finale puis on vérifie les dotations et la sécurité."
            }
            value={aiPrompt}
            disabled={aiBusy}
            onChange={(e) => setAiPrompt(e.target.value)}
          />

          <div className="toolbar">
            <small>
              L’IA analyse ton projet ({stack}) sans aucun secret et prépare un
              plan d’étapes vérifiable avant exécution.
            </small>
            <button
              type="button"
              className="primary"
              disabled={aiBusy || !aiPrompt.trim()}
              onClick={() => generateActionPlan()}
              style={{ marginInlineStart: "auto" }}
            >
              <Sparkles />
              {aiBusy ? "Génération par Gemini…" : "Générer le plan d’actions"}
            </button>
          </div>

          {aiSuggestions.length > 0 && (
            <div className="aiSuggestionsRow">
              {aiSuggestions.map((s) => (
                <button
                  key={s.id}
                  type="button"
                  className="miniBtn"
                  disabled={aiBusy}
                  onClick={() => {
                    setAiPrompt(s.prompt);
                    generateActionPlan(s.prompt);
                  }}
                >
                  {s.title}
                </button>
              ))}
            </div>
          )}

          {aiMission && (
            <div className="compiledBox">
              <div className="dockerHeader" style={{ marginBottom: 8 }}>
                <div>
                  <strong>{aiMission.summary}</strong>
                  <small style={{ display: "block", marginTop: 2 }}>
                    Généré par : {aiMission.provider} · {aiMission.actors} bots ·{" "}
                    {aiMission.heroes} héros · Time-Warp :{" "}
                    {aiMission.useTimeWarp ? `+${aiMission.days}j` : "Non"} ·
                    Pentest : {aiMission.runPentest ? "Oui" : "Non"}
                  </small>
                </div>
                <div className="headActions">
                  {Boolean(aiMission.suggestedPipeline) && (
                    <button
                      type="button"
                      className="miniBtn"
                      onClick={runCompiledPipeline}
                    >
                      <Play /> Exécuter étapes API/Swarm
                    </button>
                  )}
                  <button
                    type="button"
                    className="miniBtn"
                    disabled={aiBusy}
                    onClick={runAiDiagnosis}
                  >
                    Diagnostic IA
                  </button>
                </div>
              </div>
              <div className="aiPhasesGrid">
                {aiMission.phases.map((ph) => (
                  <section key={ph.index} className="outcomeCard">
                    <div className="outcomeTop">
                      <span className="badge">{ph.kind.toUpperCase()}</span>
                      <strong>
                        {ph.index}. {ph.title}
                      </strong>
                    </div>
                    <p style={{ marginTop: 4 }}>{ph.detail}</p>
                  </section>
                ))}
              </div>
            </div>
          )}

          {aiDiagnosis && (
            <section className="fixBox" style={{ marginTop: 8 }}>
              <strong>
                Diagnostic IA ({aiDiagnosis.provider} · {aiDiagnosis.severity})
              </strong>
              <p style={{ marginTop: 4 }}>{aiDiagnosis.rootCause}</p>
              <code>Correctif : {aiDiagnosis.suggestedFix}</code>
            </section>
          )}
        </div>

        {/* PLAYWRIGHT LIVE CONFIG */}
        <div className="pentestForm">
          <div className="toolbar">
            <span className="badge">
              <Globe /> Navigateurs Playwright en direct
            </span>
            <button
              type="button"
              disabled={live}
              onClick={() => {
                setTargetUrl("http://127.0.0.1:8090/");
                setAdminUrl("http://127.0.0.1:5173/");
                setNavUrl("http://127.0.0.1:8090/verify/LIG-2026-TEST");
              }}
            >
              <Zap />
              Preset Ligeo (Landing + Admin)
            </button>
            <button
              type="button"
              disabled={live}
              onClick={() => {
                setTargetUrl("http://127.0.0.1:8080/");
                setAdminUrl("http://127.0.0.1:5173/");
              }}
            >
              Ligeo App Web (:8080)
            </button>
            <label
              style={{
                marginTop: 0,
                display: "flex",
                alignItems: "center",
                gap: 6,
              }}
            >
              Acteurs
              <input
                type="number"
                min="1"
                max="5"
                value={liveHeroes}
                disabled={live}
                style={{ width: 64 }}
                onChange={(e) => setLiveHeroes(Number(e.target.value) || 1)}
              />
            </label>
            {current?.virtualDays !== undefined && current.virtualDays > 0 && (
              <em>Horloge +{current.virtualDays} j</em>
            )}
            {recording && (
              <em className="errBadge">
                ● ENREGISTREMENT ({recorded.length})
              </em>
            )}
            {live ? (
              <button
                type="button"
                className="primary"
                style={{ marginInlineStart: "auto" }}
                onClick={() => sendRaw({ cmd: "stop" })}
              >
                <Square />
                Arrêter Live Stage
              </button>
            ) : (
              <button
                type="button"
                className="primary"
                style={{ marginInlineStart: "auto" }}
                disabled={!targetUrl.trim() || running}
                onClick={startLiveReal}
              >
                <Play />
                Lancer Live Stage
              </button>
            )}
          </div>

          <div className="targetGrid">
            <label>
              URL Acteurs Joueurs (Mobile 390×844)
              <input
                value={targetUrl}
                disabled={live}
                onChange={(e) => setTargetUrl(e.target.value)}
              />
            </label>
            <label>
              URL Acteur 0 · Admin (Desktop 1440×900, optionnel)
              <input
                value={adminUrl}
                disabled={live}
                onChange={(e) => setAdminUrl(e.target.value)}
              />
            </label>
            <label>
              Time-Warp DB ({stack}) · Jours à avancer
              <div className="inlineGrid">
                <input
                  type="number"
                  min="1"
                  max="30"
                  value={timewarpDays}
                  onChange={(e) => setTimewarpDays(Number(e.target.value) || 1)}
                />
                <button
                  type="button"
                  disabled={timewarpBusy}
                  onClick={runDbTimeWarp}
                >
                  <Clock />
                  {timewarpBusy ? "Décalage…" : "Time-Warp DB"}
                </button>
              </div>
            </label>
          </div>
          {timewarpInfo && <p role="status">{timewarpInfo}</p>}
        </div>
        {message && (
          <p role="status" style={{ marginTop: 8 }}>
            {message}
          </p>
        )}
      </article>

      {/* SPLIT LIVE STAGE + SYNCHRONIZED TELEMETRY */}
      <div className="liveStageGrid">
        <article className="screen">
          <div className="toolbar">
            <h2>Playwright Live</h2>
            {Array.from({ length: liveHeroes }, (_, i) => (
              <button
                key={i}
                type="button"
                disabled={!live}
                aria-pressed={current?.actor === i}
                onClick={() => sendRaw({ cmd: "actor", index: i })}
              >
                {i === 0 ? (adminUrl ? "Admin" : "Acteur 0") : "Bot " + i}
              </button>
            ))}
            {live && (
              <div className="headActions" style={{ marginInlineStart: "auto" }}>
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => sendRaw({ cmd: "viewport", preset: "mobile" })}
                >
                  <Smartphone /> 390
                </button>
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() =>
                    sendRaw({ cmd: "viewport", preset: "desktop" })
                  }
                >
                  <Monitor /> 1440
                </button>
              </div>
            )}
          </div>

          {current?.url && (
            <div className="stageUrlBar">
              <code>
                {current.url}{" "}
                {current.width ? `· ${current.width}×${current.height}` : ""}
              </code>
              <small>Clique directement sur l’aperçu pour interagir</small>
            </div>
          )}

          {current ? (
            <img
              className="clickableStage"
              alt="Capture Chromium temps réel"
              src={"data:image/jpeg;base64," + current.frame}
              onClick={handleStageClick}
            />
          ) : (
            <p>
              Clique « Lancer Live Stage » pour piloter tes vraies applications
              locales en temps réel.
            </p>
          )}

          {live && (
            <div className="liveControls">
              <div className="toolbar">
                <input
                  aria-label="Naviguer vers URL locale"
                  value={navUrl}
                  onChange={(e) => setNavUrl(e.target.value)}
                  placeholder="http://127.0.0.1:8090/..."
                />
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => sendRaw({ cmd: "goto", url: navUrl })}
                >
                  Aller
                </button>
                <input
                  aria-label="Saisir texte dans le champ actif"
                  value={typeInput}
                  onChange={(e) => setTypeInput(e.target.value)}
                  placeholder="Texte à saisir…"
                />
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => {
                    if (typeInput) {
                      sendRaw({ cmd: "type", text: typeInput, submit: false });
                      setTypeInput("");
                    }
                  }}
                >
                  Saisir
                </button>
              </div>
              <div className="toolbar">
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => sendRaw({ cmd: "bot_explore" })}
                >
                  <Bot /> Bot Auto-Explore
                </button>
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => sendRaw({ cmd: "scroll", dy: 420 })}
                >
                  Scroll ↓
                </button>
                <button
                  type="button"
                  className={recording ? "miniBtn primary" : "miniBtn"}
                  onClick={() =>
                    sendRaw({
                      cmd: recording ? "record_stop" : "record_start",
                    })
                  }
                >
                  <Disc /> {recording ? "Stop REC" : "Enregistrer"}
                </button>
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => sendRaw({ cmd: "day" })}
                >
                  <Clock /> +1j Horloge
                </button>
              </div>
            </div>
          )}

          {trace && (
            <a
              className="exportLink"
              download="redstage-trace.zip"
              href={"data:application/zip;base64," + trace}
            >
              <Download /> Télécharger Trace Playwright (.zip)
            </a>
          )}
        </article>

        <article className="telemetryPanel">
          <div className="modeSwitch" style={{ marginTop: 0 }}>
            <button
              type="button"
              aria-pressed={tab === "network"}
              onClick={() => setTab("network")}
            >
              Réseau ({network.length})
            </button>
            <button
              type="button"
              aria-pressed={tab === "console"}
              onClick={() => setTab("console")}
            >
              Console ({consoleLogs.length})
            </button>
            <button
              type="button"
              aria-pressed={tab === "recorder"}
              onClick={() => setTab("recorder")}
            >
              Enregistreur ({recorded.length})
            </button>
          </div>

          {tab === "network" && (
            <div className="telemetryList">
              {network.length === 0 ? (
                <p>
                  Les requêtes HTTP/Fetch/GraphQL du navigateur apparaîtront ici
                  en direct.
                </p>
              ) : (
                network.map((n, idx) => (
                  <div key={idx} className="netRow">
                    <span className="badge">{n.method}</span>
                    <code className="netPath">{n.path}</code>
                    <strong>{n.status}</strong>
                    <small>{n.ms} ms</small>
                    <em
                      className={
                        n.flag === "OK"
                          ? ""
                          : n.flag === "NO-CSP" || n.flag === "4XX"
                            ? "warnBadge"
                            : "errBadge"
                      }
                    >
                      {n.flag}
                    </em>
                  </div>
                ))
              )}
            </div>
          )}

          {tab === "console" && (
            <div className="telemetryList">
              {consoleLogs.length === 0 ? (
                <p>Aucune erreur ou alerte console navigateur détectée.</p>
              ) : (
                consoleLogs.map((c, idx) => (
                  <section key={idx} className="outcomeCard">
                    <em
                      className={
                        c.level === "warning" ? "warnBadge" : "errBadge"
                      }
                    >
                      Acteur {c.actor} · {c.level}
                    </em>
                    <code>{c.text}</code>
                  </section>
                ))
              )}
            </div>
          )}

          {tab === "recorder" && (
            <div className="telemetryList">
              <div className="headActions">
                <button
                  type="button"
                  className="miniBtn"
                  disabled={!recordedScript}
                  onClick={copyScript}
                >
                  {copiedScript ? <Check /> : <Copy />}
                  {copiedScript ? "Copié" : "Copier .spec.ts"}
                </button>
                <button
                  type="button"
                  className="miniBtn"
                  disabled={!recordedScript}
                  onClick={downloadScript}
                >
                  <Download /> Télécharger
                </button>
              </div>
              {recorded.length === 0 ? (
                <p>
                  Active « Enregistrer » puis clique dans l’aperçu : RedStage
                  génère automatiquement le test Playwright.
                </p>
              ) : (
                <>
                  {recorded.map((s) => (
                    <section key={s.index} className="outcomeCard">
                      <strong>
                        #{s.index} · {s.action}
                      </strong>
                      <code>{s.code}</code>
                    </section>
                  ))}
                  {recordedScript && (
                    <pre className="previewBox">{recordedScript}</pre>
                  )}
                </>
              )}
            </div>
          )}

          <div style={{ marginTop: "auto", paddingTop: 10 }}>
            <small>
              Conteneurs {stack} surveillés ({docker.length})
            </small>
            {docker.slice(0, 4).map((item) => (
              <section
                key={item.name}
                style={{ marginTop: 6, padding: "6px 8px" }}
              >
                {item.name} <code>{item.status}</code>
              </section>
            ))}
          </div>
        </article>
      </div>
    </>
  );
}
