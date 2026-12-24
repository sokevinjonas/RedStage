import React, { useEffect, useRef, useState } from "react";
import {
  Bot,
  Check,
  Clock,
  Copy,
  Disc,
  Download,
  Globe,
  Monitor,
  Play,
  Smartphone,
  Sparkles,
  Square,
  Zap,
} from "lucide-react";

const phases = [
  "Inscription",
  "Confirmation",
  "Jour du match",
  "Saisie du score",
  "Validation",
  "Clôture",
];
const suggestions = [
  "20 sessions, 2 héros, 1 jour",
  "50 sessions, 3 héros, 2 jours",
  "100 sessions, 4 héros, 7 jours",
  "500 sessions, 5 héros, 3 jours",
];

type Plan = { actors: number; heroes: number; days: number };
type Frame = {
  frame: string;
  actor: number;
  phase?: number;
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
}: {
  stack: string;
  docker: { name: string; status: string }[];
  logs: string[];
  running: boolean;
}) {
  const [stageMode, setStageMode] = useState<"live" | "synthetic">("live");

  // Live real-URL config
  const [targetUrl, setTargetUrl] = useState("http://127.0.0.1:8090/");
  const [adminUrl, setAdminUrl] = useState("http://127.0.0.1:5173/");
  const [liveHeroes, setLiveHeroes] = useState(2);
  const [navUrl, setNavUrl] = useState("http://127.0.0.1:8090/verify/LIG-2026-TEST");
  const [typeInput, setTypeInput] = useState("");
  const [timewarpDays, setTimewarpDays] = useState(1);
  const [timewarpInfo, setTimewarpInfo] = useState("");
  const [timewarpBusy, setTimewarpBusy] = useState(false);

  // AI Mission Director state (contextual to active stack's ProjectBrain)
  const [aiProvider, setAiProvider] = useState("local");
  const [aiPrompt, setAiPrompt] = useState("");
  const [aiSuggestions, setAiSuggestions] = useState<AiSuggestion[]>([]);
  const [aiMission, setAiMission] = useState<CompiledMission>();
  const [aiDiagnosis, setAiDiagnosis] = useState<AiDiagnosis>();
  const [aiBusy, setAiBusy] = useState(false);

  // Synthetic mission state
  const [prompt, setPrompt] = useState(suggestions[0]);
  const [provider, setProvider] = useState("local");
  const [plan, setPlan] = useState<Plan>();

  // Shared live session state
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
  const [busy, setBusy] = useState(false);
  const [live, setLive] = useState(false);
  const socket = useRef<WebSocket | null>(null);

  useEffect(
    () => () => {
      socket.current?.close();
    },
    [],
  );

  async function loadAiSuggestions(selectedProvider = aiProvider) {
    setAiBusy(true);
    try {
      const res = await fetch("/api/ai/suggest", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ stack, provider: selectedProvider }),
      });
      if (!res.ok) throw Error();
      const data = await res.json();
      setAiSuggestions(data.suggestions ?? []);
      if (!aiPrompt && data.suggestions?.[0]?.prompt) {
        setAiPrompt(data.suggestions[0].prompt);
      }
    } catch {
      setMessage("Impossible de générer les suggestions IA pour " + stack);
    } finally {
      setAiBusy(false);
    }
  }

  useEffect(() => {
    loadAiSuggestions("local");
  }, [stack]);

  async function compileAiMission(overridePrompt?: string) {
    const text = (overridePrompt ?? aiPrompt).trim();
    if (!text) return;
    setAiBusy(true);
    setMessage("");
    try {
      const res = await fetch("/api/ai/compile", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ stack, provider: aiProvider, prompt: text }),
      });
      const data = await res.json();
      if (!res.ok) {
        setMessage(data.error || "Compilation IA refusée.");
        return;
      }
      setAiMission(data);
      setLiveHeroes(Math.max(1, Math.min(5, data.heroes || 2)));
      if (data.days > 0) setTimewarpDays(data.days);
    } catch {
      setMessage("Impossible de joindre le compilateur IA.");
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
        setMessage("Pipeline IA lancé en arrière-plan (voir Terminal Live & RS-03).");
      } else {
        const err = await res.json().catch(() => ({}));
        setMessage(err.error || "Pipeline refusé.");
      }
    } catch {
      setMessage("Erreur de lancement du pipeline IA.");
    }
  }

  async function runAiDiagnosis() {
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
      if (res.ok) setAiDiagnosis(await res.json());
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

  async function compileSynthetic() {
    setBusy(true);
    setPlan(undefined);
    setCurrent(undefined);
    setTrace("");
    setMessage("");
    try {
      const response = await fetch("/api/plan", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ prompt, provider }),
      });
      if (!response.ok) throw Error();
      setPlan(await response.json());
    } catch {
      setMessage(
        "Plan refusé. Vérifier le fournisseur et les limites de la mission.",
      );
    } finally {
      setBusy(false);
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

    const ws = new WebSocket("ws://" + location.host + "/ws/stage?" + qs.toString());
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

  function startSynthetic() {
    if (!plan) return;
    setLive(true);
    setMessage("Démarrage de Chromium…");
    setCurrent(undefined);
    setTrace("");
    const ws = new WebSocket(
      "ws://" +
        location.host +
        "/ws/stage?mode=synthetic&heroes=" +
        plan.heroes +
        "&days=" +
        plan.days,
    );
    socket.current = ws;
    let started = false,
      finished = false;
    ws.onmessage = async (event) => {
      const data = JSON.parse(event.data);
      if (data.frame) {
        setCurrent(data);
        if (!started) {
          started = true;
          setMessage("");
          try {
            const response = await fetch("/api/run", {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({ actors: plan.actors, node: false }),
            });
            if (!response.ok) throw Error();
          } catch {
            setMessage("Pipeline indisponible. Consultez le terminal.");
            ws.close();
          }
        }
      }
      if (data.trace) setTrace(data.trace);
      if (data.error) {
        finished = true;
        setMessage(data.error);
      }
      if (data.done) {
        finished = true;
        setMessage(
          data.stopped ? "Navigateurs arrêtés" : "Parcours navigateur terminé",
        );
        if (!data.stopped)
          setCurrent(
            (previous) => previous && { ...previous, phase: phases.length },
          );
      }
    };
    ws.onclose = () => {
      setLive(false);
      if (!finished)
        setMessage((previous) =>
          previous.startsWith("Pipeline")
            ? previous
            : "Stage indisponible. Vérifier le worker et Chromium.",
        );
    };
  }

  function handleStageClick(e: React.MouseEvent<HTMLImageElement>) {
    if (!live || stageMode !== "live") return;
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

  const actorCount = stageMode === "live" ? liveHeroes : plan?.heroes ?? 0;

  return (
    <>
      <article className="mission">
        <div className="aiDirectorBox">
          <div className="toolbar">
            <span className="badge badge-race">
              <Sparkles /> AI Director ({stack})
            </span>
            <input
              aria-label="Prompt Mission IA"
              placeholder="Décris ta simulation en français (ex. L'admin crée une saison, 100 joueurs s'inscrivent, Time-Warp +4j...)"
              value={aiPrompt}
              disabled={aiBusy}
              onChange={(e) => setAiPrompt(e.target.value)}
            />
            <select
              aria-label="Moteur IA"
              value={aiProvider}
              disabled={aiBusy}
              onChange={(e) => setAiProvider(e.target.value)}
            >
              <option value="local">Local (instantané)</option>
              <option value="gemini-cli">Gemini CLI (local)</option>
              <option value="gemini-api">Gemini API</option>
            </select>
            <button
              type="button"
              disabled={aiBusy}
              onClick={() => loadAiSuggestions(aiProvider)}
            >
              <Sparkles /> Suggestions IA
            </button>
            <button
              type="button"
              className="primary"
              disabled={aiBusy || !aiPrompt.trim()}
              onClick={() => compileAiMission()}
            >
              {aiBusy ? "Analyse…" : "Compiler la mission"}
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
                    compileAiMission(s.prompt);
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
                    Moteur : {aiMission.provider} · Time-Warp :{" "}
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

        <div className="toolbar" style={{ marginTop: 12 }}>
          <div className="modeSwitch" style={{ marginTop: 0 }}>
            <button
              type="button"
              disabled={live}
              aria-pressed={stageMode === "live"}
              onClick={() => setStageMode("live")}
            >
              <Globe />
              Apps réelles (URLs locales)
            </button>
            <button
              type="button"
              disabled={live}
              aria-pressed={stageMode === "synthetic"}
              onClick={() => setStageMode("synthetic")}
            >
              Tournoi synthétique
            </button>
          </div>
          {current?.virtualDays !== undefined && current.virtualDays > 0 && (
            <em>Horloge +{current.virtualDays} j</em>
          )}
          {recording && <em className="errBadge">● ENREGISTREMENT ({recorded.length})</em>}
        </div>

        {stageMode === "live" ? (
          <div className="pentestForm">
            <div className="toolbar">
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
              <label style={{ marginTop: 0, display: "flex", alignItems: "center", gap: 6 }}>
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
                  disabled={!targetUrl.trim()}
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
                    {timewarpBusy ? "Décalage…" : `Time-Warp DB`}
                  </button>
                </div>
              </label>
            </div>
            {timewarpInfo && <p role="status">{timewarpInfo}</p>}
          </div>
        ) : (
          <>
            <div className="toolbar" style={{ marginTop: 12 }}>
              <h2>Mission</h2>
              <input
                aria-label="Mission"
                value={prompt}
                disabled={busy || live}
                onChange={(e) => {
                  setPrompt(e.target.value);
                  setPlan(undefined);
                }}
              />
              <select
                aria-label="Fournisseur"
                value={provider}
                disabled={busy || live}
                onChange={(e) => {
                  setProvider(e.target.value);
                  setPlan(undefined);
                }}
              >
                <option value="local">Local</option>
                <option value="gemini-cli">Gemini CLI</option>
                <option value="gemini-api">Gemini API</option>
              </select>
              <button onClick={compileSynthetic} disabled={busy || live}>
                {busy ? "Compilation…" : "Compiler le plan"}
              </button>
              {live ? (
                <button className="primary" onClick={() => sendRaw("stop")}>
                  <Square />
                  Arrêter
                </button>
              ) : (
                <button
                  className="primary"
                  disabled={!plan || busy || running}
                  onClick={startSynthetic}
                >
                  <Play />
                  Lancer la mission
                </button>
              )}
            </div>
            <div className="toolbar">
              {suggestions.map((text) => (
                <button
                  disabled={busy || live}
                  key={text}
                  onClick={() => {
                    setPrompt(text);
                    setPlan(undefined);
                  }}
                >
                  {text}
                </button>
              ))}
            </div>
          </>
        )}
        {message && <p role="status" style={{ marginTop: 8 }}>{message}</p>}
      </article>

      <div className={stageMode === "live" ? "liveStageGrid" : "stageGrid"}>
        {stageMode === "synthetic" && (
          <article>
            <h2>Plan de simulation</h2>
            {plan ? (
              <p>
                {plan.actors} sessions · {plan.heroes} héros · +{plan.days} j
              </p>
            ) : (
              <p>Choisir une mission et compiler son plan.</p>
            )}
            {phases.map((phase, index) => (
              <section key={phase}>
                {phase}
                <em>
                  {current && (current.phase ?? 0) > index
                    ? "OK"
                    : live && current?.phase === index
                      ? "En cours"
                      : "—"}
                </em>
              </section>
            ))}
          </article>
        )}

        <article className="screen">
          <div className="toolbar">
            <h2>Playwright Live</h2>
            {actorCount > 0 &&
              Array.from({ length: actorCount }, (_, i) => (
                <button
                  key={i}
                  type="button"
                  disabled={!live}
                  aria-pressed={current?.actor === i}
                  onClick={() => sendRaw({ cmd: "actor", index: i })}
                >
                  {i === 0 ? (adminUrl && stageMode === "live" ? "Admin" : "Acteur 0") : "Bot " + i}
                </button>
              ))}
            {stageMode === "live" && live && (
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
                  onClick={() => sendRaw({ cmd: "viewport", preset: "desktop" })}
                >
                  <Monitor /> 1440
                </button>
              </div>
            )}
          </div>

          {stageMode === "live" && current?.url && (
            <div className="stageUrlBar">
              <code>
                {current.url} {current.width ? `· ${current.width}×${current.height}` : ""}
              </code>
              <small>Clique directement sur l’aperçu pour interagir</small>
            </div>
          )}

          {current ? (
            <img
              className={stageMode === "live" ? "clickableStage" : ""}
              alt="Capture Chromium temps réel"
              src={"data:image/jpeg;base64," + current.frame}
              onClick={handleStageClick}
            />
          ) : (
            <p>
              {stageMode === "live"
                ? "Clique « Lancer Live Stage » pour piloter tes vraies applications locales en temps réel."
                : "Tournoi synthétique · Chromium"}
            </p>
          )}

          {stageMode === "live" && live && (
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
                    sendRaw({ cmd: recording ? "record_stop" : "record_start" })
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

          {stageMode === "synthetic" && (
            <div className="toolbar">
              <button
                disabled={!live || !current}
                onClick={() => sendRaw(current?.paused ? "resume" : "pause")}
              >
                {current?.paused ? "Reprendre" : "Pause"}
              </button>
              <button disabled={!live || !current} onClick={() => sendRaw("step")}>
                Pas à pas
              </button>
              <button disabled={!live || !current} onClick={() => sendRaw("day")}>
                Avancer +1 jour
              </button>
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
          {stageMode === "live" ? (
            <>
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
                    <p>Les requêtes HTTP/Fetch/GraphQL du navigateur apparaîtront ici en direct.</p>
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
                        <em className={c.level === "warning" ? "warnBadge" : "errBadge"}>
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
                      Active « Enregistrer » puis clique dans l’aperçu : RedStage génère automatiquement le test Playwright.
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
                <small>Conteneurs {stack} surveillés ({docker.length})</small>
                {docker.slice(0, 4).map((item) => (
                  <section key={item.name} style={{ marginTop: 6, padding: "6px 8px" }}>
                    {item.name} <code>{item.status}</code>
                  </section>
                ))}
              </div>
            </>
          ) : (
            <>
              <h2>Réseau et Docker</h2>
              <p>Pipeline local · {running ? "En cours" : "Au repos"}</p>
              {logs
                .filter((line) => line.includes("acteur "))
                .slice(-5)
                .map((line, index) => (
                  <code key={index}>{line}</code>
                ))}
              {docker.map((item) => (
                <section key={item.name}>
                  {item.name}
                  <code>{item.status}</code>
                </section>
              ))}
            </>
          )}
        </article>
      </div>
    </>
  );
}
