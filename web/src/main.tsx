import { Results } from "./Results";
import { Stage } from "./Stage";
import { Audit } from "./Audit";
import React, { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import {
  Boxes,
  CircleStop,
  ChevronDown,
  CodeXml,
  FileText,
  LockKeyhole,
  Play,
  RefreshCw,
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
  status: string;
  ports: number[];
  cpu: number | null;
  memory: number | null;
};
type Project = {
  name: string;
  maxRps: number;
  brain: { files: string[] } & Record<string, number | string[]>;
};
const stacks = ["redstage-local", "ligeo-dev"];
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
    if (next !== "docker") selectStack(stacks[0]);
    setTerminalOpen(true);
    navigate(next);
  }
  const [stack, selectStack] = useState(stacks[0]);
  const [containers, setContainers] = useState<Record<string, Container[]>>({});
  const [project, setProject] = useState<Project>();
  const [logs, setLogs] = useState<string[]>([]);
  const [search, setSearch] = useState("");
  const [follow, setFollow] = useState(true);
  const [connected, setConnected] = useState(false);
  const [revision, refreshRuns] = useState(0);
  const [running, setRunning] = useState(false);
  const [actors, setActors] = useState(20);
  const [node, setNode] = useState(true);
  const [busy, setBusy] = useState(false);
  const [terminalOpen, setTerminalOpen] = useState(true);
  const output = useRef<HTMLPreElement>(null);
  function log(message: string) {
    const line = "[" + new Date().toLocaleTimeString("fr-FR") + "]  " + message;
    setLogs((previous) => [...previous.slice(-1999), line]);
  }
  async function refresh() {
    setBusy(true);
    try {
      const response = await fetch("/api/docker");
      if (!response.ok) throw Error();
      setContainers(await response.json());
    } catch {
      setContainers({});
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
      .then((r) => r.json())
      .then((p) => {
        setProject(p);
        log("Projet indexé · " + p.name);
      })
      .catch(() => {
        if (!controller.signal.aborted)
          log("Dossier indisponible pour " + stack);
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
      if (event.data.startsWith("run.")) {
        const active = event.data.startsWith("run.started");
        setRunning(active);
        if (
          active ||
          event.data.startsWith("run.summary") ||
          event.data.startsWith("run.cancelled")
        )
          setTerminalOpen(active || currentScreen.current !== "pipeline");
        refreshRuns((n) => n + 1);
      }
      log(event.data);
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
  async function submit() {
    try {
      const response = await fetch(running ? "/api/cancel" : "/api/run", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ actors, node }),
      });
      if (response.status === 409) {
        setRunning(true);
        log("Une exécution est déjà active");
        return;
      }
      if (!response.ok) throw Error();
      refreshRuns((n) => n + 1);
    } catch {
      log("Commande refusée · vérifier le nombre de sessions et la connexion");
    }
  }
  const rows = containers[stack] ?? [];
  const healthy = rows.filter((row) => row.status.includes("(healthy)")).length;
  return (
    <div className="studio">
      <aside>
        <h2>
          <Scan className="logo" />
          RedStage <small>v0.1</small>
        </h2>
        <section>
          <small>Stack Docker active</small>
          <select
            aria-label="Stack Docker"
            disabled={screen !== "docker"}
            value={stack}
            onChange={(e) => selectStack(e.target.value)}
          >
            {stacks.map((s) => (
              <option key={s}>{s}</option>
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
        <footer>
          <LockKeyhole /> Scope Guard <br /> Boucle locale · {project?.maxRps}{" "}
          req/s
        </footer>
      </aside>
      <main>
        <header>
          <h1>
            {screen === "stage"
              ? "AI Stage · Simulation multi-bots"
              : screen === "audit"
                ? "Audit défensif et rapports"
                : pipeline
                  ? "Orchestrateur API & Commandes CLI"
                  : "Connexion Docker & Projet"}
          </h1>
          <a href="/api/docs/" target="_blank">
            API RedStage ↗
          </a>
          {screen === "audit" || screen === "stage" ? (
            <em>redstage-local</em>
          ) : pipeline ? (
            <button
              className="primary"
              disabled={!connected || !actors || actors > 500 || actors < 1}
              onClick={submit}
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
            <button disabled={busy} onClick={refresh}>
              <RefreshCw />
              {busy ? "Analyse…" : "Scanner Docker"}
            </button>
          )}
        </header>
        <div
          className={
            screen === "stage" || screen === "audit"
              ? "workspace"
              : pipeline
                ? "layout edit"
                : "layout"
          }
        >
          {screen === "stage" ? (
            <Stage docker={rows} logs={logs} running={running} />
          ) : screen === "audit" ? (
            <Audit />
          ) : (
            <>
              {pipeline ? (
                <article className="side">
                  <h2>Pipeline d’exécution</h2>{" "}
                  <label>
                    Sessions isolées{" "}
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
                    <b>REST</b> Ouvrir les sessions<code>POST /session</code>
                  </section>
                  <section>
                    <b>GraphQL</b> Vérifier les identités
                    <code>{"{ me { id } }"}</code>
                  </section>
                  <section>
                    <b>WS</b> Confirmer chaque session
                    <code>ws://127.0.0.1:44100</code>
                  </section>
                </article>
              ) : (
                <div className="side">
                  <article>
                    <h2>
                      <FileText />
                      Connaissance projet
                    </h2>
                    <p>
                      {project?.name ??
                        (stack === "ligeo-dev"
                          ? "Définir REDSTAGE_LIGEO_ROOT au démarrage pour indexer le dossier."
                          : "Indexation…")}
                    </p>
                    {Object.entries(project?.brain ?? {})
                      .filter(([key]) => key !== "files")
                      .map(([key, n]) => (
                        <section key={key}>
                          {labels[key]} <em>{n}</em>
                        </section>
                      ))}
                    {project?.brain.files && (
                      <details className="fileList">
                        <summary>
                          Fichiers indexés ({project.brain.files.length})
                        </summary>
                        {project.brain.files.map((file, index) => (
                          <code key={index}>{file}</code>
                        ))}
                      </details>
                    )}
                  </article>
                  <article>
                    <h2>
                      <CodeXml />
                      Documentation API
                    </h2>
                    <a href="/api/openapi.json">/api/openapi.json ↗</a>
                  </article>
                </div>
              )}
              {pipeline ? (
                <Results revision={revision} onRunning={setRunning} />
              ) : (
                <article>
                  <h2>
                    Surveillance Docker en direct <em>{stack}</em>
                  </h2>
                  <p>Actualisation toutes les 10 secondes</p>
                  <div className="scroll">
                    <table>
                      <thead>
                        <tr>
                          {["Conteneur", "Statut", "Ports", "CPU", "RAM"].map(
                            (title) => (
                              <th key={title}>{title}</th>
                            ),
                          )}
                        </tr>
                      </thead>
                      <tbody>
                        {rows.map((row) => (
                          <tr key={row.name}>
                            <td>{row.name}</td>
                            <td>
                              <em title={row.status}>
                                {row.status.includes("(healthy)")
                                  ? "Healthy"
                                  : row.status}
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
    </div>
  );
}
createRoot(document.getElementById("root")!).render(<Studio />);
