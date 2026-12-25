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
  Maximize2,
  Minimize2,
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
  // Real AI Director state — powered 100% by Antigravity CLI (agy · Compte Google / Google One)
  const [secretsStatus, setSecretsStatus] = useState<SecretsStatus>();
  const [showAuthModal, setShowAuthModal] = useState(false);
  const [modalBusy, setModalBusy] = useState(false);
  const [modalError, setModalError] = useState("");
  const [copiedCmd, setCopiedCmd] = useState("");

  const [aiPrompt, setAiPrompt] = useState("");
  const [aiSuggestions, setAiSuggestions] = useState<AiSuggestion[]>([]);
  const [aiMission, setAiMission] = useState<CompiledMission>();
  const [aiDiagnosis, setAiDiagnosis] = useState<AiDiagnosis>();
  const [aiBusy, setAiBusy] = useState<"" | "suggest" | "compile" | "diagnose">(
    "",
  );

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
  const [autoStartAutopilot, setAutoStartAutopilot] = useState(true);
  const [autopilot, setAutopilot] = useState<{
    running: boolean;
    step?: number;
    maxSteps?: number;
    status?: string;
    done?: boolean;
    error?: string;
  }>({ running: false });
  const [isFullscreen, setIsFullscreen] = useState(false);
  const stageCardRef = useRef<HTMLElement | null>(null);
  const autoTriggeredRef = useRef(false);
  const socket = useRef<WebSocket | null>(null);

  useEffect(() => {
    function onFsChange() {
      if (!document.fullscreenElement) setIsFullscreen(false);
    }
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") setIsFullscreen(false);
    }
    document.addEventListener("fullscreenchange", onFsChange);
    window.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("fullscreenchange", onFsChange);
      window.removeEventListener("keydown", onKey);
      socket.current?.close();
    };
  }, []);

  async function toggleFullscreen() {
    if (isFullscreen) {
      setIsFullscreen(false);
      if (document.fullscreenElement) {
        await document.exitFullscreen().catch(() => {});
      }
      return;
    }
    setIsFullscreen(true);
    if (stageCardRef.current?.requestFullscreen) {
      await stageCardRef.current.requestFullscreen().catch(() => {});
    }
  }

  function startAutopilot() {
    const goalText =
      aiPrompt.trim() ||
      aiMission?.summary ||
      "Explorer l'application locale, vérifier la navigation principale et les formulaires visibles.";
    setAutopilot({
      running: true,
      step: 1,
      maxSteps: 12,
      status: "Démarrage Autopilot IA (agy)…",
    });
    sendRaw({
      cmd: "autopilot_start",
      goal: goalText,
      stack,
      maxSteps: 12,
    });
  }

  function stopAutopilot() {
    sendRaw({ cmd: "autopilot_stop" });
    setAutopilot((prev) => ({
      ...prev,
      running: false,
      status: "Autopilot arrêté.",
    }));
  }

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
    refreshAiStatus();
  }, []);

  // Auto-detect Google login completion while the modal is open
  useEffect(() => {
    if (!showAuthModal) return;
    const timer = window.setInterval(async () => {
      const fresh = await refreshAiStatus();
      if (fresh?.agyInstalled && fresh?.agyAuthenticated) {
        setShowAuthModal(false);
        setMessage("Compte Google connecté via Antigravity (agy) !");
      }
    }, 2500);
    return () => window.clearInterval(timer);
  }, [showAuthModal]);

  function isAgyReady(st = secretsStatus): boolean {
    return Boolean(st?.agyInstalled && st?.agyAuthenticated);
  }

  async function ensureAgyReady(): Promise<boolean> {
    const fresh = (await refreshAiStatus()) ?? secretsStatus;
    if (isAgyReady(fresh)) return true;
    setModalError("");
    setShowAuthModal(true);
    return false;
  }

  async function recheckAgyFromModal() {
    setModalBusy(true);
    setModalError("");
    const fresh = await refreshAiStatus();
    setModalBusy(false);
    if (fresh?.agyInstalled && fresh?.agyAuthenticated) {
      setShowAuthModal(false);
      setMessage("Compte Google connecté via Antigravity (agy) !");
    } else {
      setModalError(
        fresh?.agyInstalled
          ? "Aucune session Antigravity active détectée. Lance `agy` dans un terminal et choisis Continue with Google."
          : "Le binaire `agy` n'est pas encore installé sur ce poste.",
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
    if (!(await ensureAgyReady())) return;
    setAiBusy("suggest");
    setMessage(
      `Antigravity (agy) analyse ${stack} (schémas & docs) pour proposer 4 scénarios ciblés (~15 s)…`,
    );
    try {
      const res = await fetch("/api/ai/suggest", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ stack, provider: "agy" }),
      });
      const data = await res.json();
      if (res.status === 401 && data.code === "AI_AUTH_REQUIRED") {
        setShowAuthModal(true);
        return;
      }
      if (!res.ok) {
        setMessage(
          data.error || "Impossible de générer les suggestions Antigravity.",
        );
        return;
      }
      const list = data.suggestions ?? [];
      setAiSuggestions(list);
      setMessage(
        `${list.length} scénarios suggérés pour ${stack} — clique sur une pastille pour pré-remplir le prompt.`,
      );
    } catch {
      setMessage("Impossible de joindre l'API IA RedStage.");
    } finally {
      setAiBusy("");
    }
  }

  async function generateActionPlan(overridePrompt?: string) {
    const text = (overridePrompt ?? aiPrompt).trim();
    if (!text) return;
    if (!(await ensureAgyReady())) return;
    setAiBusy("compile");
    setMessage("");
    try {
      const res = await fetch("/api/ai/compile", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ stack, provider: "agy", prompt: text }),
      });
      const data = await res.json();
      if (res.status === 401 && data.code === "AI_AUTH_REQUIRED") {
        setShowAuthModal(true);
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
      setAiBusy("");
    }
  }

  async function runCompiledPipeline() {
    if (!aiMission?.suggestedPipeline) return;
    try {
      const res = await fetch(
        "/api/pipeline/run?stack=" + encodeURIComponent(stack),
        {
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
    if (!(await ensureAgyReady())) return;
    const errSummary =
      consoleLogs[0]?.text ||
      network.find((n) => n.status >= 400 || n.flag !== "OK")?.path ||
      "Analyse santé générale de la session";
    setAiBusy("diagnose");
    try {
      const res = await fetch("/api/ai/diagnose", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          provider: "agy",
          errorText: errSummary,
          dockerLogs: logs.slice(-10),
          targetUrl: current?.url || targetUrl,
        }),
      });
      const data = await res.json();
      if (res.status === 401 && data.code === "AI_AUTH_REQUIRED") {
        setShowAuthModal(true);
        return;
      }
      if (res.ok) setAiDiagnosis(data);
      else setMessage(data.error || "Diagnostic IA indisponible.");
    } finally {
      setAiBusy("");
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
    setAutopilot({ running: false });
    autoTriggeredRef.current = false;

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
      if (data.authRequired) {
        setShowAuthModal(true);
      }
      if (data.autopilot) {
        setAutopilot(data.autopilot);
      }
      if (data.frame) {
        setCurrent(data);
        setMessage("");
        if (autoStartAutopilot && !autoTriggeredRef.current) {
          autoTriggeredRef.current = true;
          const goalText =
            aiPrompt.trim() ||
            aiMission?.summary ||
            "Explorer l'application locale et vérifier les écrans principaux sans erreur.";
          setAutopilot({
            running: true,
            step: 1,
            maxSteps: 12,
            status: "Autopilot IA démarré automatiquement…",
          });
          ws.send(
            JSON.stringify({
              cmd: "autopilot_start",
              goal: goalText,
              stack,
              maxSteps: 12,
            }),
          );
        }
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
        setAutopilot((prev) => ({ ...prev, running: false }));
        setMessage("Session Playwright terminée (trace disponible).");
      }
    };
    ws.onclose = () => {
      setLive(false);
      setRecording(false);
      setAutopilot((prev) => ({ ...prev, running: false }));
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

  const readyNow = isAgyReady();

  return (
    <>
      {/* AI CONNECTION MODAL (Opaque, 100% flat — Antigravity CLI agy) */}
      {showAuthModal && (
        <div
          className="modalBackdrop"
          role="dialog"
          aria-modal="true"
          aria-label="Connexion Antigravity requise"
        >
          <article className="modalCard">
            <div className="dockerHeader" style={{ marginBottom: 10 }}>
              <div>
                <h2>
                  <KeyRound /> Connexion Compte Google / Google One requise
                </h2>
                <p>
                  Antigravity CLI (<code>agy</code>) doit être authentifié avec
                  ton compte Google pour générer des plans IA.
                </p>
              </div>
              <button
                type="button"
                className="miniBtn"
                aria-label="Fermer"
                onClick={() => setShowAuthModal(false)}
              >
                <X />
              </button>
            </div>

            <div className="pocPanel">
              <section>
                <strong>État sur ta machine</strong>
                <code>
                  Binaire agy :{" "}
                  {secretsStatus?.agyInstalled
                    ? `Installé (${secretsStatus.agyPath ?? "OK"})`
                    : "Non installé"}
                </code>
                <code>
                  Session Antigravity :{" "}
                  {secretsStatus?.agyAuthenticated
                    ? "Connecté"
                    : "Non authentifié"}
                </code>
              </section>

              <section>
                <div className="pocHead">
                  <strong>
                    Connecte ton compte Google / Google One dans un terminal
                  </strong>
                  <button
                    type="button"
                    className="miniBtn"
                    onClick={() => copyModalCmd("agy")}
                  >
                    {copiedCmd === "agy" ? <Check /> : <Copy />}
                    Copier
                  </button>
                </div>
                <p style={{ marginTop: 4 }}>
                  Lance <code>agy</code> dans un terminal, sélectionne{" "}
                  <strong>Continue with Google</strong>, termine la connexion
                  dans le navigateur — RedStage détectera ta session
                  automatiquement.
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
                  onClick={recheckAgyFromModal}
                >
                  <RefreshCw />
                  {modalBusy ? "Vérification…" : "Vérifier ma connexion"}
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setShowAuthModal(false);
                    onOpenSecrets();
                  }}
                >
                  Ouvrir Secrets & Clés
                </button>
              </div>
            </div>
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
            <em className={readyNow ? "" : "errBadge"}>
              {readyNow
                ? `Antigravity · Compte Google (${secretsStatus?.agyModel ?? "gemini-helium-low"})`
                : "Connexion Antigravity (agy) requise"}
            </em>
            <button
              type="button"
              className="miniBtn"
              onClick={() =>
                readyNow ? onOpenSecrets() : setShowAuthModal(true)
              }
            >
              <KeyRound /> {readyNow ? "Modèle & Connexion" : "Configurer"}
            </button>
            <button
              type="button"
              disabled={!!aiBusy}
              onClick={loadAiSuggestions}
              style={{ marginInlineStart: "auto" }}
            >
              <Sparkles />
              {aiBusy === "suggest"
                ? "Analyse du projet (~15 s)…"
                : "Suggestions IA"}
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
            disabled={!!aiBusy}
            onChange={(e) => setAiPrompt(e.target.value)}
          />

          <div className="toolbar">
            <small>
              L’IA Antigravity analyse ton projet ({stack}) sans aucun secret et
              prépare un plan d’étapes vérifiable avant exécution.
            </small>
            <button
              type="button"
              className="primary"
              disabled={!!aiBusy || !aiPrompt.trim()}
              onClick={() => generateActionPlan()}
              style={{ marginInlineStart: "auto" }}
            >
              <Sparkles />
              {aiBusy === "compile"
                ? "Génération en cours (~20 s)…"
                : "Générer le plan d’actions"}
            </button>
          </div>

          {aiSuggestions.length > 0 && (
            <div className="aiSuggestionsRow">
              {aiSuggestions.map((s) => (
                <button
                  key={s.id}
                  type="button"
                  className="miniBtn"
                  disabled={!!aiBusy}
                  title={s.prompt}
                  onClick={() => {
                    setAiPrompt(s.prompt);
                    setMessage(
                      `Scénario « ${s.title} » chargé — ajuste le nombre de bots si besoin puis clique sur « Générer le plan d’actions ».`,
                    );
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
                    disabled={!!aiBusy}
                    onClick={runAiDiagnosis}
                  >
                    {aiBusy === "diagnose" ? "Diagnostic…" : "Diagnostic IA"}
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
            <label
              style={{
                display: "inline-flex",
                alignItems: "center",
                gap: 6,
                margin: 0,
                fontSize: 12,
                color: "#374151",
              }}
            >
              <input
                type="checkbox"
                style={{ width: "auto" }}
                checked={autoStartAutopilot}
                onChange={(e) => setAutoStartAutopilot(e.target.checked)}
              />
              Autopilot IA auto
            </label>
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
        <article
          ref={stageCardRef}
          className={isFullscreen ? "screen screenFullscreen" : "screen"}
        >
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
            <div className="headActions" style={{ marginInlineStart: "auto" }}>
              {live &&
                (autopilot.running ? (
                  <button
                    type="button"
                    className="miniBtn primary"
                    onClick={stopAutopilot}
                  >
                    <Square /> Arrêter Autopilot
                  </button>
                ) : (
                  <button
                    type="button"
                    className="miniBtn primary"
                    onClick={startAutopilot}
                  >
                    <Sparkles /> Autopilot IA
                  </button>
                ))}
              {live && (
                <>
                  <button
                    type="button"
                    className="miniBtn"
                    onClick={() =>
                      sendRaw({ cmd: "viewport", preset: "mobile" })
                    }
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
                </>
              )}
              <button
                type="button"
                className="miniBtn"
                onClick={toggleFullscreen}
                title={
                  isFullscreen
                    ? "Quitter le plein écran (Échap)"
                    : "Afficher Playwright en plein écran"
                }
              >
                {isFullscreen ? <Minimize2 /> : <Maximize2 />}
                {isFullscreen ? "Quitter plein écran" : "Plein écran"}
              </button>
            </div>
          </div>

          {(autopilot.status || autopilot.error) && (
            <div
              className={
                autopilot.error
                  ? "autopilotBanner is-error"
                  : autopilot.running
                    ? "autopilotBanner is-running"
                    : "autopilotBanner"
              }
              role="status"
            >
              <Sparkles />
              <span>{autopilot.error || autopilot.status}</span>
            </div>
          )}

          {current?.url && (
            <div className="stageUrlBar">
              <code>
                {current.url}{" "}
                {current.width ? `· ${current.width}×${current.height}` : ""}
              </code>
              <small>
                {autopilot.running
                  ? "Autopilot IA aux commandes (aucune saisie requise)"
                  : "Autopilot prêt · clic manuel possible si besoin"}
              </small>
            </div>
          )}

          {current ? (
            <div className="stageFrameWrap">
              <img
                className="clickableStage"
                alt="Capture Chromium temps réel"
                src={"data:image/jpeg;base64," + current.frame}
                onClick={handleStageClick}
              />
            </div>
          ) : (
            <p>
              Clique « Lancer Live Stage » pour lancer les navigateurs — avec{" "}
              <strong>Autopilot IA auto</strong> coché, le bot pilote les écrans
              tout seul.
            </p>
          )}

          {live && (
            <div className="liveControls">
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
              {!isFullscreen && (
                <details>
                  <summary>Pilotage manuel (optionnel)</summary>
                  <div className="toolbar" style={{ marginTop: 8 }}>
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
                          sendRaw({
                            cmd: "type",
                            text: typeInput,
                            submit: false,
                          });
                          setTypeInput("");
                        }
                      }}
                    >
                      Saisir
                    </button>
                  </div>
                </details>
              )}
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
