import React, { useState, useEffect } from "react";
import { Download } from "lucide-react";

const states = {
  running: "En cours",
  success: "Réussi",
  failed: "Échec",
  cancelled: "Annulé",
  interrupted: "Interrompu",
  skipped: "Désactivé",
};
const routes = {
  REST: "POST /session",
  GraphQL: "POST /graphql",
  WS: "GET / · WebSocket",
};
type Step = keyof typeof routes;
type Run = {
  id: number;
  actors: number;
  started: number;
  node: boolean;
  state: keyof typeof states;
};
type Operation = {
  at_ms?: number;
  step: Step;
  actor: number;
  status: number | null;
  us: number;
  ok: boolean;
};
type Summary = {
  errors: number;
  requests: number;
  duration_ms: number;
  p50_us: number;
  p95_us: number;
  p99_us: number;
};
type Report = {
  cli: keyof typeof states;
  operations: Operation[];
  summary?: Summary;
};
const ms = (us: number) =>
  (us / 1000).toLocaleString("fr-FR", {
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  }) + " ms";

function download(run: Run, report: Report) {
  const blob = new Blob(
    [
      JSON.stringify(
        { ...run, target: "redstage-local", routes, ...report },
        null,
        2,
      ),
    ],
    { type: "application/json" },
  );
  const link = document.createElement("a");
  link.href = URL.createObjectURL(blob);
  link.download = "redstage-" + run.id + ".json";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}

export function Results({
  revision,
  onRunning,
}: {
  revision: number;
  onRunning: (value: boolean) => void;
}) {
  const [runs, setRuns] = useState<Run[]>([]);
  const [selected, select] = useState(0);
  const [error, setError] = useState(false);
  useEffect(() => {
    let disposed = false;
    let timer: number;
    async function refresh() {
      try {
        const res = await fetch("/api/runs");
        if (!res.ok) throw Error();
        const list: Run[] = await res.json();
        if (disposed) return;
        setRuns(list);
        setError(false);
        const active = list[0]?.state === "running";
        onRunning(active);
        if (active) {
          select(0);
          timer = window.setTimeout(refresh, 1000);
        }
      } catch {
        if (!disposed) setError(true);
      }
    }
    refresh();
    return () => {
      disposed = true;
      clearTimeout(timer);
    };
  }, [revision, onRunning]);
  const run = runs.find((r) => r.id === selected) ?? runs[0];
  return (
    <article className="results">
      <h2>Résultats du pipeline</h2>
      {error ? (
        <p role="alert">
          Historique indisponible. Vérifier la version du serveur.
        </p>
      ) : !run ? (
        <p>Les résultats apparaîtront ici au lancement du pipeline.</p>
      ) : (
        <>
          <label>
            Historique des simulations
            <select
              disabled={runs[0].state === "running"}
              value={run.id}
              onChange={(e) => select(Number(e.target.value))}
            >
              {runs.map((r) => (
                <option key={r.id} value={r.id}>
                  #{r.id} · {new Date(r.started * 1000).toLocaleString("fr-FR")}{" "}
                  · {r.actors} sessions · {states[r.state]}
                </option>
              ))}
            </select>
          </label>
          {run.state === "interrupted" ? (
            <p>Serveur arrêté avant la sauvegarde du bilan.</p>
          ) : (
            <Detail key={run.id} run={run} />
          )}
        </>
      )}
    </article>
  );
}

function Detail({ run }: { run: Run }) {
  const [data, setData] = useState<Report>();
  const [error, setError] = useState(false);
  const [filter, setFilter] = useState("all");
  const active = run.state === "running";
  useEffect(() => {
    let stopped = false;
    let timer: number;
    async function update() {
      try {
        const res = await fetch("/api/runs/" + run.id);
        if (!res.ok) throw Error();
        const result = await res.json();
        if (!stopped) {
          setData(result);
          setError(false);
        }
      } catch {
        if (!stopped) setError(true);
      }
      if (active && !stopped) timer = window.setTimeout(update, 250);
    }
    update();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }, [run.id, active]);
  if (error) return <p role="alert">Rapport indisponible.</p>;
  if (!data) return <p>Chargement du rapport…</p>;
  const { summary, operations } = data;
  const total = run.actors * 3;
  const filtered = operations.filter(
    (op) => filter === "all" || op.step === filter,
  );
  return (
    <>
      <div className="balance">
        <strong className={run.state}>{states[run.state]}</strong>
        <span>
          {operations.length} / {total} opérations
        </span>
        {!active && (
          <button onClick={() => download(run, data)}>
            <Download />
            Exporter JSON
          </button>
        )}
      </div>
      <progress
        aria-label="Opérations effectuées"
        value={operations.length}
        max={total}
      />
      <div className="checks">
        <section>
          CLI<strong>{states[data.cli]}</strong>
        </section>
        {Object.keys(routes).map((step) => {
          const rows = operations.filter((op) => op.step === step);
          const errors = rows.filter((op) => !op.ok).length;
          const label = errors
            ? errors + " en échec"
            : rows.length === run.actors
              ? "Réussi"
              : active
                ? rows.length
                  ? "En cours"
                  : "En attente"
                : rows.length
                  ? "Incomplet"
                  : "Non exécuté";
          return (
            <section key={step}>
              {step} · {rows.length}/{run.actors}
              <strong className={errors ? "failed" : ""}>{label}</strong>
            </section>
          );
        })}
      </div>
      {summary && (
        <>
          <p className="metrics">
            <strong>
              {run.actors - summary.errors} / {run.actors} sessions réussies
            </strong>{" "}
            · {summary.errors} en échec ·{" "}
            {summary.duration_ms.toLocaleString("fr-FR")} ms
          </p>
          <h3>Latence par opération · hors attente du limiteur</h3>
          {[
            ["P50", summary.p50_us],
            ["P95", summary.p95_us],
            ["P99", summary.p99_us],
          ].map(([label, value]) => (
            <div className="latency" key={label}>
              {label}
              <div>
                <div
                  style={{
                    width:
                      (100 * Number(value)) / Math.max(1, summary.p99_us) + "%",
                  }}
                />
              </div>
              <strong>{ms(Number(value))}</strong>
            </div>
          ))}
        </>
      )}
      {run.state === "failed" && !summary && (
        <p role="alert">
          Vérifier la commande Node et la disponibilité de redstage-local.
        </p>
      )}
      <details>
        <summary>
          Inspecteur des requêtes et réponses ({operations.length})
        </summary>
        <select
          aria-label="Protocole"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        >
          <option value="all">Tous les protocoles</option>
          {Object.keys(routes).map((step) => (
            <option key={step}>{step}</option>
          ))}
        </select>
        <div className="scroll">
          <table>
            <thead>
              <tr>
                {[
                  "Heure",
                  "Acteur",
                  "Requête",
                  "Statut",
                  "Réponse filtrée",
                  "Durée",
                ].map((x) => (
                  <th key={x}>{x}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {filtered.map((op) => (
                <tr key={op.step + op.actor}>
                  <td>
                    {op.at_ms
                      ? new Date(op.at_ms).toLocaleTimeString("fr-FR")
                      : "—"}
                  </td>
                  <td>{op.actor}</td>
                  <td>
                    {routes[op.step]}
                    {op.step === "GraphQL" && <code>{"{ me { id } }"}</code>}
                  </td>
                  <td>{op.status ?? "—"}</td>
                  <td>
                    {op.ok
                      ? op.step === "REST"
                        ? "Session créée"
                        : "Identité confirmée"
                      : "Contrôle échoué"}
                    <code>Identité et cookie masqués</code>
                  </td>
                  <td>{ms(op.us)}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </details>
    </>
  );
}
