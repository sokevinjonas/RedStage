import React, { useEffect, useState } from "react";
import {
  Check,
  Copy,
  Download,
  LockKeyhole,
  RefreshCw,
  ShieldAlert,
  ShieldCheck,
  Zap,
} from "lucide-react";

import type { TaskReporter } from "./activity";

type Finding = {
  id: string;
  suite: string;
  title: string;
  severity: string;
  owasp: string;
  cwe: string;
  passed: boolean;
  target: string;
  observed: string;
  expected: string;
  pocCurl: string;
  remediation: string;
  durationMs: number;
};

type SuiteSummary = {
  suite: string;
  label: string;
  total: number;
  failed: number;
  maxSeverity: string | null;
};

type LiveReport = {
  mode: string;
  targetName: string;
  threshold: string;
  blocked: boolean;
  score: number;
  durationMs: number;
  passedCount: number;
  failedCount: number;
  suites: SuiteSummary[];
  findings: Finding[];
};

type OfflineCheck = {
  id: string;
  title: string;
  passed: boolean;
  severity: string;
  expected: string;
};
type OfflineReport = {
  blocked: boolean;
  threshold: string;
  checks: OfflineCheck[];
};

const SEV_LABELS: Record<string, string> = {
  critical: "CRITIQUE",
  high: "HAUTE",
  medium: "MOYENNE",
  low: "BASSE",
  info: "INFO",
};

export function Audit({
  stack,
  onTaskChange,
}: {
  stack: string;
  onTaskChange?: TaskReporter;
}) {
  const [mode, setMode] = useState<"active" | "offline">("active");

  // Active pentest target form (pre-filled for local Ligeo stack, editable for any local project)
  const [name, setName] = useState("Ligeo Local Stack");
  const [graphqlUrl, setGraphqlUrl] = useState("http://127.0.0.1:3000/graphql");
  const [webUrl, setWebUrl] = useState(
    "http://127.0.0.1:8090/verify/LIG-2026-TEST",
  );
  const [adminUrl, setAdminUrl] = useState("http://127.0.0.1:5173/");
  const [publicApiUrl, setPublicApiUrl] = useState(
    "http://127.0.0.1:3000/api/v1/certificates/verify/LIG-2026-TEST",
  );
  const [idorUrl, setIdorUrl] = useState("");
  const [personaBToken, setPersonaBToken] = useState("");
  const [threshold, setThreshold] = useState("high");

  const [liveReport, setLiveReport] = useState<LiveReport>();
  const [selectedId, setSelectedId] = useState<string>("");
  const [suiteFilter, setSuiteFilter] = useState<string>("all");
  const [copied, setCopied] = useState(false);

  const [offlineReport, setOfflineReport] = useState<OfflineReport>();
  const [offlineIdx, setOfflineIdx] = useState(0);

  const [loading, setLoading] = useState(false);
  const [retesting, setRetesting] = useState(false);
  const [error, setError] = useState("");

  function applyLigeoPreset() {
    setName("Ligeo Local Stack");
    setGraphqlUrl("http://127.0.0.1:3000/graphql");
    setWebUrl("http://127.0.0.1:8090/verify/LIG-2026-TEST");
    setAdminUrl("http://127.0.0.1:5173/");
    setPublicApiUrl(
      "http://127.0.0.1:3000/api/v1/certificates/verify/LIG-2026-TEST",
    );
    setIdorUrl("");
    setPersonaBToken("");
  }

  function applyFixturePreset() {
    setName("RedStage Local Fixture");
    setGraphqlUrl("http://127.0.0.1:44100/graphql");
    setWebUrl("http://127.0.0.1:44100/health");
    setAdminUrl("");
    setPublicApiUrl("http://127.0.0.1:44100/health");
    setIdorUrl("");
    setPersonaBToken("");
  }

  async function runActiveAudit(onlySuite?: string) {
    if (onlySuite) setRetesting(true);
    else setLoading(true);
    setError("");
    onTaskChange?.("audit-live", {
      screen: "audit",
      title: onlySuite
        ? `Re-test suite ${onlySuite}`
        : "Audit défensif · 6 suites",
      detail: name || stack,
    });
    try {
      const response = await fetch(
        "/api/pentest/run?stack=" + encodeURIComponent(stack),
        {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          name,
          graphqlUrl: graphqlUrl || null,
          webUrl: webUrl || null,
          adminUrl: adminUrl || null,
          publicApiUrl: publicApiUrl || null,
          idorUrl: idorUrl || null,
          personaBToken: personaBToken || null,
          threshold,
          onlySuite: onlySuite ?? null,
          maxRps: 20,
        }),
      });
      const data = await response.json();
      if (!response.ok) {
        setError(data.error || "Audit refusé par le Scope Guard.");
        return;
      }
      const next: LiveReport = data;
      if (onlySuite && liveReport) {
        // Merge refreshed suite findings back into the full report cleanly
        const updatedMap = new Map(next.findings.map((f) => [f.id, f]));
        const mergedFindings = liveReport.findings.map(
          (f) => updatedMap.get(f.id) ?? f,
        );
        const passedCount = mergedFindings.filter((f) => f.passed).length;
        const failedCount = mergedFindings.length - passedCount;
        const mergedSuites = liveReport.suites.map((s) => {
          if (s.suite !== onlySuite) return s;
          return next.suites.find((ns) => ns.suite === onlySuite) ?? s;
        });
        setLiveReport({
          ...liveReport,
          passedCount,
          failedCount,
          suites: mergedSuites,
          findings: mergedFindings,
        });
      } else {
        setLiveReport(next);
        const firstFail = next.findings.find((f) => !f.passed);
        setSelectedId(firstFail?.id ?? next.findings[0]?.id ?? "");
      }
    } catch {
      setError("Impossible de contacter l'API Pentest RedStage.");
    } finally {
      setLoading(false);
      setRetesting(false);
      onTaskChange?.("audit-live", null);
    }
  }

  async function loadOffline() {
    setLoading(true);
    setError("");
    try {
      const res = await fetch("/api/audit/json");
      if (!res.ok) throw Error();
      const data: OfflineReport = await res.json();
      setOfflineReport(data);
      setOfflineIdx(Math.max(0, data.checks.findIndex((c) => !c.passed)));
    } catch {
      setError("Impossible de lire fixtures/local/observations.json.");
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    if (mode === "offline" && !offlineReport) {
      loadOffline();
    }
  }, [mode]);

  async function copyPoc(text: string) {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      setCopied(false);
    }
  }

  const visibleFindings = (liveReport?.findings ?? []).filter(
    (f) => suiteFilter === "all" || f.suite === suiteFilter,
  );
  const selected =
    visibleFindings.find((f) => f.id === selectedId) ?? visibleFindings[0];

  return (
    <>
      <article className="pentestHeader">
        <div className="toolbar">
          <div className="modeSwitch" style={{ marginTop: 0 }}>
            <button
              type="button"
              aria-pressed={mode === "active"}
              onClick={() => setMode("active")}
            >
              <ShieldAlert />
              Pentest actif (sondes réelles)
            </button>
            <button
              type="button"
              aria-pressed={mode === "offline"}
              onClick={() => setMode("offline")}
            >
              <ShieldCheck />
              Observations CI hors ligne
            </button>
          </div>
          <em className="scopePill">
            <LockKeyhole /> Scope Guard : localhost · non destructif
          </em>
          {mode === "active" && liveReport && (
            <div className="headActions">
              {(["json", "html", "sarif"] as const).map((fmt) => (
                <a
                  key={fmt}
                  className="exportLink"
                  href={"/api/pentest/export/" + fmt}
                  download={"redstage-pentest." + fmt}
                >
                  <Download /> {fmt.toUpperCase()}
                </a>
              ))}
            </div>
          )}
        </div>

        {mode === "active" ? (
          <div className="pentestForm">
            <div className="toolbar">
              <button type="button" onClick={applyLigeoPreset}>
                <Zap />
                Preset Ligeo Local
              </button>
              <button type="button" onClick={applyFixturePreset}>
                Preset Fixture RedStage
              </button>
              <select
                aria-label="Seuil CI"
                value={threshold}
                onChange={(e) => setThreshold(e.target.value)}
                style={{ background: "#f4f5f7", color: "#14171d" }}
              >
                <option value="low">Seuil CI : low</option>
                <option value="medium">Seuil CI : medium</option>
                <option value="high">Seuil CI : high</option>
                <option value="critical">Seuil CI : critical</option>
              </select>
              <button
                type="button"
                className="primary"
                disabled={loading}
                onClick={() => runActiveAudit()}
                style={{ marginInlineStart: "auto" }}
              >
                <RefreshCw />
                {loading ? "Audit actif en cours…" : "Lancer l'audit complet"}
              </button>
            </div>
            <div className="targetGrid">
              <label>
                Cible GraphQL
                <input
                  value={graphqlUrl}
                  placeholder="http://127.0.0.1:3000/graphql"
                  onChange={(e) => setGraphqlUrl(e.target.value)}
                />
              </label>
              <label>
                Page Web / Landing
                <input
                  value={webUrl}
                  placeholder="http://127.0.0.1:8090/"
                  onChange={(e) => setWebUrl(e.target.value)}
                />
              </label>
              <label>
                Back-Office Admin
                <input
                  value={adminUrl}
                  placeholder="http://127.0.0.1:5173/"
                  onChange={(e) => setAdminUrl(e.target.value)}
                />
              </label>
              <label>
                Endpoint API public (scan PII)
                <input
                  value={publicApiUrl}
                  placeholder="http://127.0.0.1:3000/api/v1/..."
                  onChange={(e) => setPublicApiUrl(e.target.value)}
                />
              </label>
              <label>
                Ressource privée IDOR (optionnel)
                <input
                  value={idorUrl}
                  placeholder="http://127.0.0.1:3000/api/v1/receipts/..."
                  onChange={(e) => setIdorUrl(e.target.value)}
                />
              </label>
              <label>
                Token Persona B pour IDOR (masqué)
                <input
                  type="password"
                  value={personaBToken}
                  placeholder="Bearer token d'un second compte"
                  onChange={(e) => setPersonaBToken(e.target.value)}
                />
              </label>
            </div>
          </div>
        ) : (
          <div className="toolbar" style={{ marginTop: 12 }}>
            <code>fixtures/local/observations.json</code>
            {["json", "html", "sarif"].map((format) => (
              <a
                key={format}
                href={"/api/audit/" + format}
                download={"redstage." + format}
              >
                Exporter {format.toUpperCase()}
              </a>
            ))}
            <button
              disabled={loading}
              className="primary"
              onClick={loadOffline}
              style={{ marginInlineStart: "auto" }}
            >
              <RefreshCw />
              Relancer
            </button>
          </div>
        )}
      </article>

      {error && <p role="alert">{error}</p>}

      {mode === "active" && liveReport && (
        <>
          <div className="matrix">
            {liveReport.suites.map((s) => (
              <button
                key={s.suite}
                type="button"
                aria-pressed={suiteFilter === s.suite}
                onClick={() =>
                  setSuiteFilter((cur) => (cur === s.suite ? "all" : s.suite))
                }
              >
                <div>
                  <strong>{s.label}</strong>
                  <small style={{ display: "block", marginTop: 4 }}>
                    {s.total} contrôle(s)
                  </small>
                </div>
                <em
                  className={
                    s.failed > 0
                      ? s.maxSeverity === "critical" || s.maxSeverity === "high"
                        ? "errBadge"
                        : "warnBadge"
                      : ""
                  }
                >
                  {s.total === 0
                    ? "N/A"
                    : s.failed === 0
                      ? `${s.total}/${s.total} OK`
                      : `${s.failed} échec(s)`}
                </em>
              </button>
            ))}
          </div>

          <div className="auditGrid">
            <article>
              <div className="dockerHeader">
                <div>
                  <h2>
                    Constats ({liveReport.passedCount}/
                    {liveReport.findings.length} OK · Score {liveReport.score}
                    /100)
                  </h2>
                  <p>
                    Cible : {liveReport.targetName} · {liveReport.durationMs} ms
                    {suiteFilter !== "all" ? ` · Filtre : ${suiteFilter}` : ""}
                  </p>
                </div>
                <em className={liveReport.blocked ? "errBadge" : ""}>
                  Gate CI : {liveReport.blocked ? "BLOQUÉE" : "ACCEPTÉE"}
                </em>
              </div>
              <div className="scroll">
                <table>
                  <thead>
                    <tr>
                      <th>Statut</th>
                      <th>Contrôle</th>
                      <th>Réf.</th>
                      <th>Durée</th>
                    </tr>
                  </thead>
                  <tbody>
                    {visibleFindings.map((f) => (
                      <tr
                        key={f.id}
                        className={selected?.id === f.id ? "selectedRow" : ""}
                      >
                        <td>
                          <em
                            className={
                              f.passed
                                ? ""
                                : f.severity === "critical" ||
                                    f.severity === "high"
                                  ? "errBadge"
                                  : "warnBadge"
                            }
                          >
                            {f.passed
                              ? "OK"
                              : SEV_LABELS[f.severity] ?? f.severity}
                          </em>
                        </td>
                        <td>
                          <button
                            type="button"
                            className="miniBtn"
                            onClick={() => setSelectedId(f.id)}
                          >
                            {f.id} · {f.title}
                          </button>
                        </td>
                        <td>
                          {f.owasp}
                          <br />
                          {f.cwe}
                        </td>
                        <td>{f.durationMs} ms</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </article>

            {selected && (
              <article className="pocPanel">
                <div className="dockerHeader">
                  <div>
                    <em
                      className={
                        selected.passed
                          ? ""
                          : selected.severity === "critical" ||
                              selected.severity === "high"
                            ? "errBadge"
                            : "warnBadge"
                      }
                    >
                      {selected.passed
                        ? "CONTRÔLE OK"
                        : `${SEV_LABELS[selected.severity] ?? selected.severity} · ${selected.owasp}`}
                    </em>
                    <h2 style={{ marginTop: 8 }}>
                      {selected.id} · {selected.title}
                    </h2>
                  </div>
                  <button
                    type="button"
                    className="miniBtn"
                    disabled={retesting || loading}
                    onClick={() => runActiveAudit(selected.suite)}
                  >
                    <RefreshCw />
                    {retesting ? "Re-test…" : "Re-tester le fix"}
                  </button>
                </div>

                <section>
                  <strong>Observation réelle</strong>
                  <code>{selected.observed}</code>
                  <code style={{ marginTop: 6 }}>Cible : {selected.target}</code>
                </section>

                <section>
                  <strong>Attendu</strong>
                  <p style={{ marginTop: 4 }}>{selected.expected}</p>
                </section>

                <div className="pocBox">
                  <div className="pocHead">
                    <strong>Preuve reproductible (PoC cURL)</strong>
                    <button
                      type="button"
                      className="miniBtn"
                      onClick={() => copyPoc(selected.pocCurl)}
                    >
                      {copied ? <Check /> : <Copy />}
                      {copied ? "Copié" : "Copier cURL"}
                    </button>
                  </div>
                  <pre className="previewBox">{selected.pocCurl}</pre>
                </div>

                <section className="fixBox">
                  <strong>Correctif recommandé</strong>
                  <p style={{ marginTop: 4 }}>{selected.remediation}</p>
                </section>

                <section>
                  <strong>Commande CI / CLI</strong>
                  <code>
                    redstage pentest --live --graphql {graphqlUrl || "URL"}{" "}
                    --fail-on {threshold} --format sarif
                  </code>
                </section>
              </article>
            )}
          </div>
        </>
      )}

      {mode === "offline" && offlineReport && offlineReport.checks[offlineIdx] && (
        <div className="auditGrid">
          <article>
            <h2>
              Observations hors ligne{" "}
              <em className={offlineReport.blocked ? "errBadge" : ""}>
                CI {offlineReport.blocked ? "bloquée" : "acceptée"}
              </em>
            </h2>
            <div className="scroll">
              <table>
                <thead>
                  <tr>
                    <th>ID</th>
                    <th>Contrôle</th>
                    <th>Résultat</th>
                  </tr>
                </thead>
                <tbody>
                  {offlineReport.checks.map((c, idx) => (
                    <tr key={c.id}>
                      <td>{c.id}</td>
                      <td>
                        <button
                          type="button"
                          className="miniBtn"
                          onClick={() => setOfflineIdx(idx)}
                        >
                          {c.title}
                        </button>
                      </td>
                      <td>{c.passed ? "OK" : c.severity}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          </article>
          <article>
            <h2>
              {offlineReport.checks[offlineIdx].id} ·{" "}
              {offlineReport.checks[offlineIdx].title}
            </h2>
            <section>{offlineReport.checks[offlineIdx].expected}</section>
            <p>
              Sévérité : {offlineReport.checks[offlineIdx].severity}
            </p>
          </article>
        </div>
      )}
    </>
  );
}
