import React, { useEffect, useRef, useState } from "react";
import { Download, Play, Square } from "lucide-react";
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
type Frame = { frame: string; actor: number; phase: number; paused: boolean };

export function Stage({
  docker,
  logs,
  running,
}: {
  docker: { name: string; status: string }[];
  logs: string[];
  running: boolean;
}) {
  const [prompt, setPrompt] = useState(suggestions[0]);
  const [provider, setProvider] = useState("local");
  const [plan, setPlan] = useState<Plan>();
  const [current, setCurrent] = useState<Frame>();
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
  async function compile() {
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
  function start() {
    if (!plan) return;
    setLive(true);
    setMessage("Démarrage de Chromium…");
    setCurrent(undefined);
    setTrace("");
    const ws = new WebSocket(
      "ws://" +
        location.host +
        "/ws/stage?heroes=" +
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
  function send(action: string) {
    if (socket.current?.readyState === WebSocket.OPEN)
      socket.current.send(action);
  }
  return (
    <>
      <article className="mission">
        <div className="toolbar">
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
          <button onClick={compile} disabled={busy || live}>
            {busy ? "Compilation…" : "Compiler le plan"}
          </button>
          {live ? (
            <button className="primary" onClick={() => send("stop")}>
              <Square />
              Arrêter les navigateurs
            </button>
          ) : (
            <button
              className="primary"
              disabled={!plan || busy || running}
              onClick={start}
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
        {message && <p role="status">{message}</p>}
      </article>
      <div className="stageGrid">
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
                {current && index < current.phase
                  ? "OK"
                  : live && current?.phase === index
                    ? "En cours"
                    : "—"}
              </em>
            </section>
          ))}
        </article>
        <article className="screen">
          <div className="toolbar">
            <h2>Playwright</h2>
            {plan &&
              Array.from({ length: plan.heroes }, (_, i) => (
                <button
                  key={i}
                  disabled={!live}
                  aria-pressed={current?.actor === i}
                  onClick={() => send("actor " + i)}
                >
                  {i ? "Bot " + i : "Admin"}
                </button>
              ))}
          </div>
          {current ? (
            <img
              alt="Capture Chromium de la simulation"
              src={"data:image/jpeg;base64," + current.frame}
            />
          ) : (
            <p>Tournoi synthétique · Chromium</p>
          )}
          <div className="toolbar">
            <button
              disabled={!live || !current}
              onClick={() => send(current?.paused ? "resume" : "pause")}
            >
              {current?.paused ? "Reprendre" : "Pause"}
            </button>
            <button disabled={!live || !current} onClick={() => send("step")}>
              Pas à pas
            </button>
            <button disabled={!live || !current} onClick={() => send("day")}>
              Avancer +1 jour
            </button>
            {trace && (
              <a
                download="redstage-admin.zip"
                href={"data:application/zip;base64," + trace}
              >
                <Download /> Trace admin
              </a>
            )}
          </div>
        </article>
        <article>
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
        </article>
      </div>
    </>
  );
}
