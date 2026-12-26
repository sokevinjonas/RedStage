import { Results } from "./Results";
import { Stage } from "./Stage";
import { Audit } from "./Audit";
import { Secrets } from "./Secrets";
import { ProjectMapCard } from "./ProjectMap";
import {
  ActivityHud,
  ActivityTask,
  ScreenKey,
  TaskReporter,
} from "./activity";
import {
  PipelineBuilder,
  PipelineSpec,
  ligeoDefaultPreset,
} from "./PipelineStudio";
import React, { useCallback, useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  Boxes,
  CircleStop,
  ChevronDown,
  CodeXml,
  Database,
  FileText,
  FolderPlus,
  KeyRound,
  LockKeyhole,
  Play,
  RefreshCw,
  RotateCcw,
  Scan,
  ShieldCheck,
  Terminal,
  Trash2,
} from "lucide-react";
import "@fontsource/inter/400.css";
import "@fontsource/inter/600.css";
import "@fontsource/inter/700.css";
import "./style.css";

type Container = {
  name: string;
  service: string;
  image: string;
  state: string;
  status: string;
  healthy: boolean;
  ports: number[];
  cpu: number | null;
  memory: number | null;
};
type DockerStack = {
  project: string;
  workingDir: string | null;
  configFiles: string[];
  dbContainer: string | null;
  hasSnapshot: boolean;
  snapshotBytes: number | null;
  healthyCount: number;
  runningCount: number;
  containers: Container[];
};
type GraphqlOp = {
  kind: string;
  name: string;
  args: string[];
  returnType: string;
};
type OpenApiRoute = {
  method: string;
  path: string;
  summary: string;
};
type ComposeService = {
  file: string;
  name: string;
  image: string;
  ports: string[];
};
type MarkdownDoc = {
  path: string;
  title: string;
  headings: string[];
  excerpt: string;
};
type ProjectBrain = {
  files: string[];
  markdown: number;
  compose: number;
  graphql: number;
  openapi: number;
  invalid: number;
  graphqlOps?: GraphqlOp[];
  openapiRoutes?: OpenApiRoute[];
  composeServices?: ComposeService[];
  markdownDocs?: MarkdownDoc[];
};
type Project = {
  name: string;
  rootDir?: string;
  maxRps: number;
  brain: ProjectBrain;
};
type WorkspaceProfile = {
  id: string;
  name: string;
  rootDir: string;
  composeProject: string;
  dbContainer: string;
  targets: Record<string, string>;
  allowlist: string[];
};

const labels: Record<string, string> = {
  markdown: "Documents Markdown",
  compose: "Fichiers Compose",
  graphql: "Opérations GraphQL",
  openapi: "Chemins OpenAPI",
  invalid: "Fichiers invalides",
};

function Studio() {
  const [screen, navigate] = useState("docker");
  const pipeline = screen === "pipeline";
  const currentScreen = useRef(screen);
  function openScreen(next: string) {
    currentScreen.current = next;
    setTerminalOpen(true);
    navigate(next);
  }

  const [stacks, setStacks] = useState<DockerStack[]>([]);
  const [workspaces, setWorkspaces] = useState<WorkspaceProfile[]>([]);
  const [stack, selectStack] = useState("ligeo-dev");
  const [project, setProject] = useState<Project>();
  const [logs, setLogs] = useState<string[]>([]);
  const [search, setSearch] = useState("");
  const [follow, setFollow] = useState(true);
  const [connected, setConnected] = useState(false);
  const [revision, refreshRuns] = useState(0);
  const [running, setRunning] = useState(false);
  const [busy, setBusy] = useState(false);
  const [dockerBusy, setDockerBusy] = useState("");
  const [terminalOpen, setTerminalOpen] = useState(true);
  const [tasks, setTasks] = useState<Record<string, ActivityTask>>({});

  const reportTask: TaskReporter = useCallback((id, incoming) => {
    setTasks((prev) => {
      if (!incoming) {
        if (!(id in prev)) return prev;
        const copy = { ...prev };
        delete copy[id];
        return copy;
      }
      const existing = prev[id];
      return {
        ...prev,
        [id]: {
          id,
          ...incoming,
          startedAt: existing?.startedAt ?? Date.now(),
        },
      };
    });
  }, []);

  // Connect custom project modal/form state
  const [showConnect, setShowConnect] = useState(false);
  const [newName, setNewName] = useState("");
  const [newRoot, setNewRoot] = useState("");
  const [newCompose, setNewCompose] = useState("");
  const [newApiUrl, setNewApiUrl] = useState("http://127.0.0.1:3000/graphql");
  const [connectError, setConnectError] = useState("");

  // RS-03 Pipeline mode ("universal" | "fixture")
  const [pipelineMode, setPipelineMode] = useState<"universal" | "fixture">(
    "universal",
  );
  const [spec, setSpec] = useState<PipelineSpec>(() => ligeoDefaultPreset());
  const [actors, setActors] = useState(20);
  const [node, setNode] = useState(true);

  const output = useRef<HTMLPreElement>(null);

  function log(message: string) {
    const line = "[" + new Date().toLocaleTimeString("fr-FR") + "]  " + message;
    setLogs((previous) => [...previous.slice(-1999), line]);
  }

  async function refresh() {
    setBusy(true);
    try {
      const [dockerRes, wsRes] = await Promise.all([
        fetch("/api/docker"),
        fetch("/api/workspaces"),
      ]);
      if (!dockerRes.ok) throw Error();
      const dockerJson = await dockerRes.json();
      const discovered: DockerStack[] = dockerJson.stacks ?? [];
      setStacks(discovered);
      if (wsRes.ok) {
        setWorkspaces(await wsRes.json());
      }
      if (
        discovered.length > 0 &&
        !discovered.some((s) => s.project === stack)
      ) {
        const preferred =
          discovered.find((s) => s.project === "ligeo-dev") ?? discovered[0];
        selectStack(preferred.project);
      }
    } catch {
      setStacks([]);
      log("Docker indisponible · vérifier le socket local");
    } finally {
      setBusy(false);
    }
  }

  useEffect(() => {
    const controller = new AbortController();
    setProject(undefined);
    fetch("/api/project?stack=" + encodeURIComponent(stack), {
      signal: controller.signal,
    })
      .then((r) => {
        if (!r.ok) throw Error();
        return r.json();
      })
      .then((p: Project) => {
        setProject(p);
        log(
          `Projet indexé · ${p.name} (${p.brain.graphql} ops GraphQL, ${p.brain.markdown} .md, ${p.brain.openapi} OpenAPI)`,
        );
      })
      .catch(() => {
        if (!controller.signal.aborted)
          log("Dossier projet introuvable pour " + stack);
      });
    return () => controller.abort();
  }, [stack]);

  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, 10000);
    const ws = new WebSocket("ws://" + location.host + "/ws/events");
    ws.onopen = () => {
      setConnected(true);
      log("Terminal connecté · surveillance Docker active");
    };
    ws.onmessage = (event) => {
      const msg = String(event.data || "");
      if (msg.startsWith("run.")) {
        const active = msg.startsWith("run.started");
        setRunning(active);
        if (active) {
          const originScreen: ScreenKey =
            currentScreen.current === "stage" ? "stage" : "pipeline";
          reportTask("pipeline", {
            screen: originScreen,
            title: "Exécution API / Swarm",
            detail: "Initialisation du pipeline…",
          });
        } else if (
          msg.startsWith("run.summary") ||
          msg.startsWith("run.cancelled") ||
          msg.startsWith("run.error")
        ) {
          reportTask("pipeline", null);
        }
        if (
          active ||
          msg.startsWith("run.summary") ||
          msg.startsWith("run.cancelled")
        )
          setTerminalOpen(active || currentScreen.current !== "pipeline");
        refreshRuns((n) => n + 1);
      } else if (msg.startsWith("[BOT-WAVE]")) {
        const m = msg.match(/\[BOT-WAVE\]\s+(\d+)\/(\d+)\s+·\s+(.+)/);
        if (m) {
          const done = Number(m[1]);
          const total = Number(m[2]) || 1;
          reportTask("pipeline", {
            screen: currentScreen.current === "pipeline" ? "pipeline" : "stage",
            title: `Bot-Wave · ${done}/${total}`,
            detail: m[3],
            progress: (done / total) * 100,
          });
        } else if (msg.includes("démarrage")) {
          reportTask("pipeline", {
            screen: currentScreen.current === "pipeline" ? "pipeline" : "stage",
            title: "Bot-Wave en cours",
            detail: msg.replace("[BOT-WAVE] ", "").slice(0, 72),
            progress: 2,
          });
        }
      } else if (msg.startsWith("[SWARM]") || msg.startsWith("[RACE]")) {
        reportTask("pipeline", {
          screen: currentScreen.current === "pipeline" ? "pipeline" : "stage",
          title: msg.startsWith("[RACE]") ? "Race synchronisée" : "Swarm Virtual Bots",
          detail: msg.replace(/^\[(SWARM|RACE)\]\s*/, "").slice(0, 72),
        });
      }
      log(msg);
    };
    ws.onclose = () => {
      setConnected(false);
      log("Connexion perdue · recharger la page");
    };
    return () => {
      clearInterval(timer);
      ws.close();
    };
  }, []);

  useEffect(() => {
    if (follow && output.current)
      output.current.scrollTop = output.current.scrollHeight;
  }, [logs, terminalOpen, follow, search]);

  async function runDockerAction(action: string) {
    setDockerBusy(action);
    try {
      const res = await fetch("/api/docker/action", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          stack,
          action,
          dbContainer: activeStack?.dbContainer ?? undefined,
        }),
      });
      const json = await res.json();
      if (!res.ok) {
        log("[DOCKER] Erreur · " + (json.error || "Action refusée"));
      } else {
        await refresh();
      }
    } catch {
      log("[DOCKER] Impossible d'exécuter l'action " + action);
    } finally {
      setDockerBusy("");
    }
  }

  async function inspectContainerLogs(containerName: string) {
    try {
      const res = await fetch(
        "/api/docker/logs/" + encodeURIComponent(containerName),
      );
      if (!res.ok) throw Error();
      const data: { container: string; lines: string[] } = await res.json();
      setTerminalOpen(true);
      log(`=== Logs ${data.container} (${data.lines.length} lignes) ===`);
      for (const l of data.lines.slice(-30)) {
        log(`[${data.container}] ${l}`);
      }
    } catch {
      log(`Impossible de lire les logs de ${containerName}`);
    }
  }

  async function saveWorkspace(e: React.FormEvent) {
    e.preventDefault();
    setConnectError("");
    const id = (newCompose || newName)
      .toLowerCase()
      .replace(/[^a-z0-9_-]+/g, "-");
    try {
      const res = await fetch("/api/workspaces", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          id,
          name: newName,
          rootDir: newRoot,
          composeProject: newCompose || id,
          dbContainer: "",
          targets: newApiUrl ? { api: newApiUrl } : {},
          allowlist: ["node --version", "docker ps", "docker exec"],
        }),
      });
      const json = await res.json();
      if (!res.ok) {
        setConnectError(json.error || "Erreur de validation");
        return;
      }
      setShowConnect(false);
      setNewName("");
      setNewRoot("");
      setNewCompose("");
      await refresh();
      selectStack(json.id);
    } catch {
      setConnectError("Connexion impossible au serveur RedStage");
    }
  }

  async function submitPipeline() {
    try {
      if (running) {
        await fetch("/api/cancel", { method: "POST" });
        refreshRuns((n) => n + 1);
        return;
      }
      const response =
        pipelineMode === "universal"
          ? await fetch(
              "/api/pipeline/run?stack=" + encodeURIComponent(stack),
              {
                method: "POST",
                headers: { "Content-Type": "application/json" },
                body: JSON.stringify({
                  ...spec,
                  rootDir: spec.rootDir || project?.rootDir,
                }),
              },
            )
          : await fetch("/api/run", {
              method: "POST",
              headers: { "Content-Type": "application/json" },
              body: JSON.stringify({ actors, node }),
            });

      if (response.status === 409) {
        setRunning(true);
        log("Une exécution est déjà active");
        return;
      }
      if (!response.ok) {
        const err = await response.json().catch(() => ({}));
        log("Refusé · " + (err.error || "Vérifier les paramètres"));
        return;
      }
      refreshRuns((n) => n + 1);
    } catch {
      log("Commande refusée · vérifier la cible locale et la connexion");
    }
  }

  const stackOptions = Array.from(
    new Set([
      ...stacks.map((s) => s.project),
      ...workspaces.map((w) => w.id),
    ]),
  );
  const activeStack = stacks.find((s) => s.project === stack);
  const rows = activeStack?.containers ?? [];
  const healthy = rows.filter((row) => row.healthy).length;

  return (
    <div className="studio">
      <aside>
        <h2>
          <Scan className="logo" />
          RedStage <small>v0.2</small>
        </h2>
        <section>
          <small>Stack Docker / Projet actif</small>
          <select
            aria-label="Stack Docker"
            value={stack}
            onChange={(e) => selectStack(e.target.value)}
          >
            {stackOptions.length === 0 && (
              <option value={stack}>{stack}</option>
            )}
            {stackOptions.map((s) => (
              <option key={s} value={s}>
                {s}
              </option>
            ))}
          </select>
          <span>
            {rows.length} conteneurs · {healthy} healthy
          </span>
        </section>
        <small>Poste de pilotage</small>
        <button
          aria-pressed={screen === "docker"}
          onClick={() => openScreen("docker")}
        >
          <Boxes />
          Docker & Projet
        </button>
        <button
          aria-pressed={screen === "stage"}
          onClick={() => openScreen("stage")}
        >
          <Play />
          AI Stage & Bots Live
        </button>
        <button aria-pressed={pipeline} onClick={() => openScreen("pipeline")}>
          <Terminal />
          API & Commandes CLI
        </button>
        <button
          aria-pressed={screen === "audit"}
          onClick={() => openScreen("audit")}
        >
          <ShieldCheck />
          Audit défensif
        </button>
        <button
          aria-pressed={screen === "secrets"}
          onClick={() => openScreen("secrets")}
        >
          <KeyRound />
          Secrets & Clés
        </button>
        <footer>
          <LockKeyhole /> Scope Guard <br /> Boucle locale ·{" "}
          {project?.maxRps ?? 60} req/s
        </footer>
      </aside>
      <main>
        <header>
          <h1>
            {screen === "stage"
              ? "AI Stage · Simulation multi-bots"
              : screen === "audit"
                ? "Audit défensif et rapports"
                : screen === "secrets"
                  ? "Secrets & Clés"
                  : pipeline
                    ? "Orchestrateur API, Race & CLI"
                    : "Connexion Docker & Projet"}
          </h1>
          <a href="/api/docs/" target="_blank">
            API RedStage ↗
          </a>
          {screen === "audit" || screen === "stage" || screen === "secrets" ? (
            <em>{stack}</em>
          ) : pipeline ? (
            <button
              className="primary"
              disabled={
                !connected ||
                (pipelineMode === "universal"
                  ? spec.steps.length === 0
                  : !actors || actors > 500 || actors < 1)
              }
              onClick={submitPipeline}
            >
              {running ? (
                <>
                  <CircleStop />
                  Annuler
                </>
              ) : (
                <>
                  <Play />
                  Exécuter le pipeline
                </>
              )}
            </button>
          ) : (
            <div className="headActions">
              <button onClick={() => setShowConnect((v) => !v)}>
                <FolderPlus />
                Connecter un projet
              </button>
              <button disabled={busy} onClick={refresh}>
                <RefreshCw />
                {busy ? "Analyse…" : "Scanner Docker"}
              </button>
            </div>
          )}
        </header>

        <div
          className={
            screen === "stage" || screen === "audit" || screen === "secrets"
              ? "workspace"
              : pipeline
                ? "layout edit"
                : "layout"
          }
        >
          {/* Keep-Alive panes: switching menus NEVER loses prompts, plans, live Playwright sessions or running tasks */}
          <div className="keepAlivePane" hidden={screen !== "stage"}>
            <Stage
              stack={stack}
              docker={rows}
              logs={logs}
              running={running}
              onOpenSecrets={() => openScreen("secrets")}
              onTaskChange={reportTask}
            />
          </div>
          <div className="keepAlivePane" hidden={screen !== "audit"}>
            <Audit stack={stack} onTaskChange={reportTask} />
          </div>
          <div className="keepAlivePane" hidden={screen !== "secrets"}>
            <Secrets stack={stack} onTaskChange={reportTask} />
          </div>

          {(screen === "docker" || screen === "pipeline") && (
            <>
              {pipeline ? (
                <article className="side">
                  <h2>Pipeline d’exécution</h2>
                  <div className="modeSwitch">
                    <button
                      type="button"
                      aria-pressed={pipelineMode === "universal"}
                      disabled={running}
                      onClick={() => setPipelineMode("universal")}
                    >
                      Universel (API/Race/CLI)
                    </button>
                    <button
                      type="button"
                      aria-pressed={pipelineMode === "fixture"}
                      disabled={running}
                      onClick={() => setPipelineMode("fixture")}
                    >
                      Fixture locale
                    </button>
                  </div>

                  {pipelineMode === "universal" ? (
                    <PipelineBuilder
                      spec={spec}
                      disabled={running}
                      rootDir={project?.rootDir}
                      onChange={setSpec}
                    />
                  ) : (
                    <>
                      <label>
                        Sessions isolées (fixture)
                        <input
                          type="number"
                          min="1"
                          max="500"
                          value={actors}
                          disabled={running}
                          onChange={(e) => setActors(Number(e.target.value))}
                        />
                      </label>
                      <label>
                        <input
                          type="checkbox"
                          checked={node}
                          disabled={running}
                          onChange={(e) => setNode(e.target.checked)}
                        />{" "}
                        CLI · node --version
                      </label>
                      <section>
                        <b>REST</b> Ouvrir les sessions
                        <code>POST /session</code>
                      </section>
                      <section>
                        <b>GraphQL</b> Vérifier les identités
                        <code>{"{ me { id } }"}</code>
                      </section>
                      <section>
                        <b>WS</b> Confirmer chaque session
                        <code>ws://127.0.0.1:44100</code>
                      </section>
                    </>
                  )}
                </article>
              ) : (
                <div className="side">
                  <article>
                    <h2>
                      <FileText />
                      Connaissance projet
                    </h2>
                    <p>
                      {project
                        ? `${project.name} · ${project.rootDir ?? ""}`
                        : "Indexation du dossier…"}
                    </p>
                    {Object.entries(project?.brain ?? {})
                      .filter(([key]) => key in labels)
                      .map(([key, n]) => (
                        <section key={key}>
                          {labels[key]} <em>{String(n)}</em>
                        </section>
                      ))}

                    {project?.brain.graphqlOps &&
                      project.brain.graphqlOps.length > 0 && (
                        <details className="fileList">
                          <summary>
                            Opérations GraphQL ({project.brain.graphqlOps.length})
                          </summary>
                          {project.brain.graphqlOps.slice(0, 80).map((op, idx) => (
                            <code key={idx}>
                              [{op.kind}] {op.name}({op.args.join(", ")}) →{" "}
                              {op.returnType}
                            </code>
                          ))}
                        </details>
                      )}

                    {project?.brain.openapiRoutes &&
                      project.brain.openapiRoutes.length > 0 && (
                        <details className="fileList">
                          <summary>
                            Routes OpenAPI ({project.brain.openapiRoutes.length})
                          </summary>
                          {project.brain.openapiRoutes.map((r, idx) => (
                            <code key={idx}>
                              {r.method} {r.path}{" "}
                              {r.summary ? "· " + r.summary : ""}
                            </code>
                          ))}
                        </details>
                      )}

                    {project?.brain.markdownDocs &&
                      project.brain.markdownDocs.length > 0 && (
                        <details className="fileList">
                          <summary>
                            Specs Markdown ({project.brain.markdownDocs.length})
                          </summary>
                          {project.brain.markdownDocs.map((d, idx) => (
                            <code key={idx}>
                              <strong>{d.path}</strong> — {d.title}
                            </code>
                          ))}
                        </details>
                      )}
                  </article>
                  <article>
                    <h2>
                      <CodeXml />
                      Documentation API
                    </h2>
                    <a href="/api/openapi.json" target="_blank">
                      RedStage OpenAPI JSON ↗
                    </a>
                    <a href="/api/docs/" target="_blank">
                      Swagger UI interactif ↗
                    </a>
                  </article>
                </div>
              )}

              {pipeline ? (
                <Results revision={revision} onRunning={setRunning} />
              ) : (
                <article>
                  <div className="dockerHeader">
                    <div>
                      <h2>
                        Surveillance Docker en direct <em>{stack}</em>
                      </h2>
                      <p>
                        {activeStack?.workingDir
                          ? `Dossier Compose détecté : ${activeStack.workingDir}`
                          : "Actualisation automatique toutes les 10 secondes"}
                      </p>
                    </div>
                    {activeStack && (
                      <div className="dockerActions">
                        {activeStack.dbContainer && (
                          <>
                            <button
                              disabled={!!dockerBusy}
                              onClick={() => runDockerAction("snapshot")}
                            >
                              <Database />
                              {dockerBusy === "snapshot"
                                ? "Snapshot…"
                                : activeStack.hasSnapshot
                                  ? `Snapshot (${Math.round((activeStack.snapshotBytes ?? 0) / 1024)} Ko)`
                                  : "Snapshot DB"}
                            </button>
                            {activeStack.hasSnapshot && (
                              <>
                                <button
                                  disabled={!!dockerBusy}
                                  onClick={() => runDockerAction("restore")}
                                >
                                  <RotateCcw />
                                  Restaurer
                                </button>
                                <button
                                  disabled={!!dockerBusy}
                                  onClick={() => runDockerAction("purge")}
                                >
                                  Purger
                                </button>
                              </>
                            )}
                          </>
                        )}
                        <button
                          disabled={!!dockerBusy}
                          onClick={() => runDockerAction("restart")}
                        >
                          <RefreshCw />
                          Redémarrer
                        </button>
                      </div>
                    )}
                  </div>

                  {showConnect && (
                    <form className="connectForm" onSubmit={saveWorkspace}>
                      <h3>Connecter un nouveau projet local</h3>
                      <div className="inlineGrid">
                        <input
                          required
                          placeholder="Nom (ex. mon-projet)"
                          value={newName}
                          onChange={(e) => setNewName(e.target.value)}
                        />
                        <input
                          placeholder="Stack Docker Compose (optionnel)"
                          value={newCompose}
                          onChange={(e) => setNewCompose(e.target.value)}
                        />
                      </div>
                      <input
                        required
                        placeholder="Chemin absolu du dossier (ex. /home/jonas-dev/Bureau/Ligeo)"
                        value={newRoot}
                        onChange={(e) => setNewRoot(e.target.value)}
                      />
                      <input
                        placeholder="URL API locale (ex. http://127.0.0.1:3000/graphql)"
                        value={newApiUrl}
                        onChange={(e) => setNewApiUrl(e.target.value)}
                      />
                      {connectError && <p role="alert">{connectError}</p>}
                      <div className="headActions">
                        <button type="submit" className="primary">
                          Enregistrer & Indexer
                        </button>
                        <button
                          type="button"
                          onClick={() => setShowConnect(false)}
                        >
                          Fermer
                        </button>
                      </div>
                    </form>
                  )}

                  <div className="scroll">
                    <table>
                      <thead>
                        <tr>
                          {[
                            "Conteneur",
                            "Service",
                            "Statut",
                            "Ports",
                            "CPU",
                            "RAM",
                            "Action",
                          ].map((title) => (
                            <th key={title}>{title}</th>
                          ))}
                        </tr>
                      </thead>
                      <tbody>
                        {rows.map((row) => (
                          <tr key={row.name}>
                            <td>{row.name}</td>
                            <td>{row.service || "—"}</td>
                            <td>
                              <em title={row.status}>
                                {row.healthy ? "Healthy" : row.status}
                              </em>
                            </td>
                            <td>{row.ports.join(", ") || "—"}</td>
                            <td>
                              {row.cpu === null
                                ? "—"
                                : row.cpu.toFixed(1) + " %"}
                            </td>
                            <td>
                              {row.memory === null
                                ? "—"
                                : Math.round(row.memory / 1048576) + " Mo"}
                            </td>
                            <td>
                              <button
                                type="button"
                                className="miniBtn"
                                onClick={() => inspectContainerLogs(row.name)}
                              >
                                Logs
                              </button>
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                  {!rows.length && (
                    <p>
                      {busy
                        ? "Connexion au moteur Docker…"
                        : "Aucun conteneur détecté pour cette stack."}
                    </p>
                  )}
                </article>
              )}
            </>
          )}

          {(screen === "docker" || screen === "pipeline") && !pipeline && (
            <ProjectMapCard stack={stack} onSaved={log} />
          )}

          <article
            className={"terminal" + (terminalOpen ? "" : " is-collapsed")}
          >
            <h2>
              <Terminal />
              {screen === "docker"
                ? "Veille Docker"
                : "Commandes & réponses"}{" "}
              <small>{connected ? "En direct" : "Hors ligne"}</small>
              <button
                aria-label={
                  terminalOpen ? "Replier le terminal" : "Ouvrir le terminal"
                }
                aria-expanded={terminalOpen}
                onClick={() => setTerminalOpen((open) => !open)}
              >
                <ChevronDown />
              </button>
              <button
                aria-label="Effacer le terminal"
                onClick={() => setLogs([])}
              >
                <Trash2 />
              </button>
            </h2>
            {terminalOpen && (
              <div className="logTools">
                <input
                  aria-label="Filtrer les logs"
                  placeholder="Filtrer les logs…"
                  value={search}
                  onChange={(e) => setSearch(e.target.value)}
                />
                <label>
                  <input
                    type="checkbox"
                    checked={follow}
                    onChange={(e) => setFollow(e.target.checked)}
                  />{" "}
                  Défilement automatique
                </label>
              </div>
            )}
            <pre ref={output} role="log">
              {logs
                .filter((line) =>
                  line.toLowerCase().includes(search.toLowerCase()),
                )
                .join("\n")}
            </pre>
          </article>
        </div>
      </main>
      <ActivityHud
        tasks={Object.values(tasks)}
        onSelectScreen={(s) => openScreen(s)}
      />
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<Studio />);
