import React, { useEffect, useRef, useState } from "react";
import {
  Bot,
  Check,
  Clock,
  Copy,
  Disc,
  Download,
  KeyRound,
  Maximize2,
  Minimize2,
  Monitor,
  Play,
  RefreshCw,
  RotateCcw,
  SlidersHorizontal,
  Smartphone,
  Sparkles,
  Square,
  X,
  Zap,
} from "lucide-react";
import type { SecretsStatus } from "./Secrets";
import type { TaskReporter } from "./activity";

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

type PersistedStageState = {
  aiPrompt?: string;
  aiMission?: CompiledMission;
  aiSuggestions?: AiSuggestion[];
  targetUrl?: string;
  adminUrl?: string;
  liveHeroes?: number;
  autoStartAutopilot?: boolean;
};

function storageKey(stack: string) {
  return `redstage.stage.v1.${stack || "default"}`;
}

function readPersisted(stack: string): PersistedStageState {
  try {
    const raw = localStorage.getItem(storageKey(stack));
    if (!raw) return {};
    return JSON.parse(raw) as PersistedStageState;
  } catch {
    return {};
  }
}

export function Stage({
  stack,
  docker,
  logs,
  running,
  onOpenSecrets,
  onTaskChange,
}: {
  stack: string;
  docker: { name: string; status: string }[];
  logs: string[];
  running: boolean;
  onOpenSecrets: () => void;
  onTaskChange?: TaskReporter;
}) {
  const initial = readPersisted(stack);

  // Real AI Director state — powered 100% by Antigravity CLI (agy)
  const [secretsStatus, setSecretsStatus] = useState<SecretsStatus>();
  const [showAuthModal, setShowAuthModal] = useState(false);
  const [modalBusy, setModalBusy] = useState(false);
  const [modalError, setModalError] = useState("");
  const [copiedCmd, setCopiedCmd] = useState("");

  const [aiPrompt, setAiPrompt] = useState(initial.aiPrompt ?? "");
  const [aiSuggestions, setAiSuggestions] = useState<AiSuggestion[]>(
    initial.aiSuggestions ?? [],
  );
  const [aiMission, setAiMission] = useState<CompiledMission | undefined>(
    initial.aiMission,
  );
  const [aiDiagnosis, setAiDiagnosis] = useState<AiDiagnosis>();
  const [aiBusy, setAiBusy] = useState<"" | "suggest" | "compile" | "diagnose">(
    "",
  );

  // Live real-URL Playwright config
  const [targetUrl, setTargetUrl] = useState(
    initial.targetUrl ?? "http://127.0.0.1:8090/",
  );
  const [adminUrl, setAdminUrl] = useState(
    initial.adminUrl ?? "http://127.0.0.1:5173/",
  );
  const [liveHeroes, setLiveHeroes] = useState(initial.liveHeroes ?? 2);
  const [showSettings, setShowSettings] = useState(false);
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
  const [tab, setTab] = useState<"network" | "console" | "recorder" | "docker">(
    "network",
  );
  const [copiedScript, setCopiedScript] = useState(false);

  const [trace, setTrace] = useState("");
  const [message, setMessage] = useState("");
  const [live, setLive] = useState(false);
  const [autoStartAutopilot, setAutoStartAutopilot] = useState(
    initial.autoStartAutopilot ?? true,
  );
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
  const lastStackRef = useRef(stack);

  // Load persisted state when switching Docker stack
  useEffect(() => {
    if (lastStackRef.current === stack) return;
    lastStackRef.current = stack;
    const saved = readPersisted(stack);
    setAiPrompt(saved.aiPrompt ?? "");
    setAiMission(saved.aiMission);
    setAiSuggestions(saved.aiSuggestions ?? []);
    setTargetUrl(saved.targetUrl ?? "http://127.0.0.1:8090/");
    setAdminUrl(saved.adminUrl ?? "http://127.0.0.1:5173/");
    setLiveHeroes(saved.liveHeroes ?? 2);
  }, [stack]);

  // Persist mission state automatically to localStorage per stack
  useEffect(() => {
    try {
      const payload: PersistedStageState = {
        aiPrompt,
        aiMission,
        aiSuggestions,
        targetUrl,
        adminUrl,
        liveHeroes,
        autoStartAutopilot,
      };
      localStorage.setItem(storageKey(stack), JSON.stringify(payload));
    } catch {
      // ignore storage quota errors
    }
  }, [
    stack,
    aiPrompt,
    aiMission,
    aiSuggestions,
    targetUrl,
    adminUrl,
    liveHeroes,
    autoStartAutopilot,
  ]);

  // Sync AI tasks to global bottom-right Uncharted HUD
  useEffect(() => {
    if (!aiBusy) {
      onTaskChange?.("stage-ai", null);
      return;
    }
    const labelMap = {
      suggest: "Suggestions IA · Analyse projet",
      compile: "AI Director · Génération du plan",
      diagnose: "Diagnostic IA en cours",
    };
    onTaskChange?.("stage-ai", {
      screen: "stage",
      title: labelMap[aiBusy],
      detail: `${stack} · ${secretsStatus?.agyModel ?? "agy"}`,
    });
  }, [aiBusy, stack, secretsStatus?.agyModel, onTaskChange]);

  // Sync Playwright Live / Autopilot state to global HUD
  useEffect(() => {
    if (autopilot.running) {
      const step = autopilot.step ?? 1;
      const maxSteps = autopilot.maxSteps ?? 12;
      onTaskChange?.("stage-live", {
        screen: "stage",
        title: `Autopilot IA · Étape ${step}/${maxSteps}`,
        detail: autopilot.status || "Pilotage Playwright en cours",
        progress: (step / maxSteps) * 100,
      });
    } else if (live) {
      onTaskChange?.("stage-live", {
        screen: "stage",
        title: `Playwright Live · ${liveHeroes} acteur(s)`,
        detail: current?.url || targetUrl,
      });
    } else {
      onTaskChange?.("stage-live", null);
    }
  }, [
    autopilot.running,
    autopilot.step,
    autopilot.maxSteps,
    autopilot.status,
    live,
    liveHeroes,
    current?.url,
    targetUrl,
    onTaskChange,
  ]);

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
      `Antigravity analyse ${stack} (schémas & docs) pour proposer 4 scénarios ciblés…`,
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
        `${list.length} scénarios suggérés — clique sur une pastille pour pré-remplir le prompt.`,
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
        },
      );
      if (res.ok) {
        setMessage(
          `Simulation lancée (${aiMission.actors} bots) — suis la progression en bas à droite ou dans le terminal.`,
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

  function clearMission() {
    setAiPrompt("");
    setAiMission(undefined);
    setAiDiagnosis(undefined);
    setMessage("");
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
      {/* AI CONNECTION MODAL (Opaque, 100% flat) */}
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

      {/* ZONE 1: COMMAND DECK — MISSION COMPOSER & EXECUTABLE BLUEPRINT */}
      <article className="stageDeck">
        <div className="deckHead">
          <div className="deckTitleGroup">
            <h2>Mission & Scénario IA</h2>
            <span className="engineChip">
              <span
                className={readyNow ? "statusDot is-ok" : "statusDot is-err"}
              />
              {readyNow
                ? `${secretsStatus?.agyModel ?? "gemini-helium-low"} · ${stack}`
                : "Antigravity (agy) requis"}
            </span>
          </div>
          <div className="headActions">
            <button
              type="button"
              className="miniBtn"
              onClick={() =>
                readyNow ? onOpenSecrets() : setShowAuthModal(true)
              }
            >
              <KeyRound /> {readyNow ? "Modèle" : "Configurer"}
            </button>
            <button
              type="button"
              className="miniBtn"
              disabled={!!aiBusy}
              onClick={loadAiSuggestions}
            >
              <Sparkles />
              {aiBusy === "suggest"
                ? "Analyse du projet…"
                : "Suggestions IA"}
            </button>
            {(aiPrompt || aiMission) && (
              <button
                type="button"
                className="miniBtn"
                disabled={!!aiBusy}
                onClick={clearMission}
                title="Réinitialiser le prompt et le plan"
              >
                <RotateCcw /> Effacer
              </button>
            )}
          </div>
        </div>

        <textarea
          className="aiPromptArea"
          aria-label="Décrire le scénario de simulation"
          rows={3}
          placeholder={
            "Décris en français ce que tu veux simuler sur ce projet…\nEx : Je veux 50 nouveaux joueurs avec un profil complet et un avatar au choix, puis un test de charge sur le classement."
          }
          value={aiPrompt}
          disabled={!!aiBusy}
          onChange={(e) => setAiPrompt(e.target.value)}
        />

        <div className="deckFooter">
          <small>
            Sauvegarde automatique locale par projet — tu peux changer de menu
            pendant une exécution sans rien perdre.
          </small>
          <button
            type="button"
            className="primary"
            disabled={!!aiBusy || !aiPrompt.trim()}
            onClick={() => generateActionPlan()}
          >
            <Sparkles />
            {aiBusy === "compile"
              ? "Génération du plan…"
              : "Générer le plan d’actions"}
          </button>
        </div>

        {aiSuggestions.length > 0 && (
          <div className="aiSuggestionsRow">
            {aiSuggestions.map((s) => (
              <button
                key={s.id}
                type="button"
                className="suggestionPill"
                disabled={!!aiBusy}
                title={s.prompt}
                onClick={() => {
                  setAiPrompt(s.prompt);
                  setMessage(
                    `Scénario « ${s.title} » chargé — ajuste si besoin puis clique « Générer le plan d’actions ».`,
                  );
                }}
              >
                <span className="pillCat">{s.category}</span>
                <span>{s.title}</span>
              </button>
            ))}
          </div>
        )}

        {message && (
          <div className="stageNotice" role="status">
            {message}
          </div>
        )}

        {aiMission && (
          <div className="blueprintCard">
            <div className="blueprintHeader">
              <div className="blueprintSummary">
                <strong>{aiMission.summary}</strong>
                <div className="blueprintMeta">
                  <span className="metaTag">{aiMission.actors} bots</span>
                  <span className="metaTag">
                    {aiMission.heroes} navigateur(s)
                  </span>
                  {aiMission.useTimeWarp && (
                    <span className="metaTag">
                      Time-Warp +{aiMission.days}j
                    </span>
                  )}
                  {aiMission.runPentest && (
                    <span className="metaTag">Audit sécurité inclus</span>
                  )}
                  <span className="metaTag">{aiMission.provider}</span>
                </div>
              </div>

              <div className="blueprintActions">
                {Boolean(aiMission.suggestedPipeline) && (
                  <button
                    type="button"
                    className="primary"
                    disabled={running}
                    onClick={runCompiledPipeline}
                  >
                    <Zap />
                    {running
                      ? "Simulation en cours…"
                      : `Lancer la simulation (${aiMission.actors} bots)`}
                  </button>
                )}
                {!live && (
                  <button
                    type="button"
                    className="darkBtn"
                    disabled={!targetUrl.trim()}
                    onClick={startLiveReal}
                  >
                    <Monitor /> Voir dans Playwright Live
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
                <section key={ph.index} className="phaseTile">
                  <div className="phaseHead">
                    <span className="phaseStepNum">{ph.index}</span>
                    <strong>{ph.title}</strong>
                    <span className="badge" style={{ marginInlineStart: "auto" }}>
                      {ph.kind.toUpperCase()}
                    </span>
                  </div>
                  <p>{ph.detail}</p>
                  {ph.endpoint && <code>{ph.endpoint}</code>}
                </section>
              ))}
            </div>
          </div>
        )}

        {aiDiagnosis && (
          <div className="compiledBox">
            <div className="outcomeTop">
              <span className="badge badge-race">
                DIAGNOSTIC IA · {aiDiagnosis.severity.toUpperCase()}
              </span>
              <strong>{aiDiagnosis.rootCause}</strong>
            </div>
            <p style={{ marginTop: 6 }}>{aiDiagnosis.suggestedFix}</p>
            <div className="assertList">
              {aiDiagnosis.checks.map((c, idx) => (
                <small key={idx}>• {c}</small>
              ))}
            </div>
          </div>
        )}
      </article>

      {/* ZONE 2: BROADCAST MONITOR (PLAYWRIGHT LIVE) + TELEMETRY INSPECTOR */}
      <div className="liveStageGrid">
        <article
          ref={stageCardRef}
          className={
            isFullscreen ? "monitorCard screenFullscreen" : "monitorCard"
          }
        >
          {/* Dark Flat Monitor Bezel */}
          <div className="monitorBezel">
            <div className="bezelLeft">
              <span className={live ? "liveLed is-on" : "liveLed"} />
              <h2>Playwright Live</h2>
              <div className="actorTabs">
                {Array.from({ length: liveHeroes }, (_, i) => (
                  <button
                    key={i}
                    type="button"
                    className="bezelTab"
                    disabled={!live}
                    aria-pressed={current?.actor === i}
                    onClick={() => sendRaw({ cmd: "actor", index: i })}
                  >
                    {i === 0 ? (adminUrl ? "Admin" : "Acteur 0") : "Bot " + i}
                  </button>
                ))}
              </div>
            </div>

            <div className="bezelRight">
              {live &&
                (autopilot.running ? (
                  <button
                    type="button"
                    className="bezelBtn is-accent"
                    onClick={stopAutopilot}
                  >
                    <Square /> Stop Autopilot
                  </button>
                ) : (
                  <button
                    type="button"
                    className="bezelBtn is-ok"
                    onClick={startAutopilot}
                  >
                    <Sparkles /> Autopilot IA
                  </button>
                ))}
              {live && (
                <>
                  <button
                    type="button"
                    className="bezelBtn"
                    onClick={() =>
                      sendRaw({ cmd: "viewport", preset: "mobile" })
                    }
                    title="Vue Mobile 390×844"
                  >
                    <Smartphone /> 390
                  </button>
                  <button
                    type="button"
                    className="bezelBtn"
                    onClick={() =>
                      sendRaw({ cmd: "viewport", preset: "desktop" })
                    }
                    title="Vue Desktop 1440×900"
                  >
                    <Monitor /> 1440
                  </button>
                </>
              )}
              <button
                type="button"
                className="bezelBtn"
                onClick={toggleFullscreen}
                title={
                  isFullscreen
                    ? "Quitter le plein écran (Échap)"
                    : "Afficher Playwright en plein écran"
                }
              >
                {isFullscreen ? <Minimize2 /> : <Maximize2 />}
                {isFullscreen ? "Quitter" : "Plein écran"}
              </button>
              {live ? (
                <button
                  type="button"
                  className="bezelBtn is-accent"
                  onClick={() => sendRaw({ cmd: "stop" })}
                >
                  <Square /> Arrêter
                </button>
              ) : (
                <button
                  type="button"
                  className="bezelBtn is-accent"
                  disabled={!targetUrl.trim() || running}
                  onClick={startLiveReal}
                >
                  <Play /> Lancer
                </button>
              )}
            </div>
          </div>

          {/* Compact Monitor Config Strip (hidden in fullscreen for maximum viewport) */}
          {!isFullscreen && (
            <div className="monitorStrip">
              <button
                type="button"
                className="miniBtn"
                disabled={live}
                onClick={() => {
                  setTargetUrl("http://127.0.0.1:8090/");
                  setAdminUrl("http://127.0.0.1:5173/");
                }}
              >
                Landing + Admin
              </button>
              <button
                type="button"
                className="miniBtn"
                disabled={live}
                onClick={() => {
                  setTargetUrl("http://127.0.0.1:8080/");
                  setAdminUrl("http://127.0.0.1:5173/");
                }}
              >
                App Web (:8080)
              </button>
              <label className="stripInlineField">
                Acteurs
                <input
                  type="number"
                  min="1"
                  max="5"
                  value={liveHeroes}
                  disabled={live}
                  onChange={(e) => setLiveHeroes(Number(e.target.value) || 1)}
                />
              </label>
              <label className="stripCheck">
                <input
                  type="checkbox"
                  checked={autoStartAutopilot}
                  onChange={(e) => setAutoStartAutopilot(e.target.checked)}
                />
                Autopilot IA auto
              </label>
              <button
                type="button"
                className="miniBtn"
                style={{ marginInlineStart: "auto" }}
                onClick={() => setShowSettings((v) => !v)}
              >
                <SlidersHorizontal />
                {showSettings ? "Masquer réglages" : "URLs & Time-Warp"}
              </button>
            </div>
          )}

          {showSettings && !isFullscreen && (
            <div className="monitorDrawer">
              <div className="targetGrid">
                <label className="stackedLabel">
                  URL Acteurs Joueurs (Mobile 390×844)
                  <input
                    value={targetUrl}
                    disabled={live}
                    onChange={(e) => setTargetUrl(e.target.value)}
                  />
                </label>
                <label className="stackedLabel">
                  URL Acteur 0 · Admin (Desktop 1440×900)
                  <input
                    value={adminUrl}
                    disabled={live}
                    onChange={(e) => setAdminUrl(e.target.value)}
                  />
                </label>
                <label className="stackedLabel">
                  Time-Warp DB ({stack}) · Jours
                  <div className="inlineGrid">
                    <input
                      type="number"
                      min="1"
                      max="30"
                      value={timewarpDays}
                      onChange={(e) =>
                        setTimewarpDays(Number(e.target.value) || 1)
                      }
                    />
                    <button
                      type="button"
                      disabled={timewarpBusy}
                      onClick={runDbTimeWarp}
                    >
                      <Clock />
                      {timewarpBusy ? "…" : "Time-Warp"}
                    </button>
                  </div>
                </label>
              </div>
              {timewarpInfo && <small role="status">{timewarpInfo}</small>}
            </div>
          )}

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
                  ? "Autopilot IA aux commandes"
                  : current.virtualDays
                    ? `Horloge +${current.virtualDays}j`
                    : "Aperçu temps réel"}
              </small>
            </div>
          )}

          <div className="stageFrameWrap">
            {current ? (
              <img
                className="clickableStage"
                alt="Capture Chromium temps réel"
                src={"data:image/jpeg;base64," + current.frame}
                onClick={handleStageClick}
              />
            ) : (
              <div className="stageEmpty">
                <Monitor className="emptyIcon" />
                <strong>Moniteur Playwright prêt ({liveHeroes} acteur{liveHeroes > 1 ? "s" : ""})</strong>
                <p>
                  Clique sur <strong>Lancer</strong> dans la barre ci-dessus
                  pour ouvrir tes applications locales ({adminUrl || targetUrl})
                  en direct. Avec <strong>Autopilot IA auto</strong> activé, le
                  bot pilote l’interface tout seul.
                </p>
              </div>
            )}
          </div>

          {live && (
            <div className="monitorFooter">
              <div className="headActions">
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => sendRaw({ cmd: "bot_explore" })}
                >
                  <Bot /> Auto-Explore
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
                  <Disc /> {recording ? `Stop REC (${recorded.length})` : "Enregistrer"}
                </button>
                <button
                  type="button"
                  className="miniBtn"
                  onClick={() => sendRaw({ cmd: "day" })}
                >
                  <Clock /> +1j Horloge
                </button>
                {trace && (
                  <a
                    className="exportLink"
                    download="redstage-trace.zip"
                    href={"data:application/zip;base64," + trace}
                  >
                    <Download /> Trace .zip
                  </a>
                )}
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
        </article>

        {/* RIGHT INSPECTOR PANEL (4 clean tabs) */}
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
              Script ({recorded.length})
            </button>
            <button
              type="button"
              aria-pressed={tab === "docker"}
              onClick={() => setTab("docker")}
            >
              Docker ({docker.length})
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
                  <Download /> Télécharger .spec.ts
                </button>
              </div>
              {recorded.length === 0 ? (
                <p>
                  Clique « Enregistrer » dans le moniteur : toutes les actions
                  (y compris celles de l’Autopilot IA) génèrent un test
                  Playwright exportable.
                </p>
              ) : (
                recorded.map((st) => (
                  <section key={st.index} className="outcomeCard">
                    <strong>
                      #{st.index} · {st.action}
                    </strong>
                    <code>{st.code}</code>
                  </section>
                ))
              )}
            </div>
          )}

          {tab === "docker" && (
            <div className="telemetryList">
              {docker.length === 0 ? (
                <p>Aucun conteneur actif détecté pour {stack}.</p>
              ) : (
                docker.map((d) => (
                  <section key={d.name} className="outcomeCard">
                    <strong>{d.name}</strong>
                    <small style={{ display: "block", marginTop: 3 }}>
                      {d.status}
                    </small>
                  </section>
                ))
              )}
            </div>
          )}
        </article>
      </div>
    </>
  );
}
