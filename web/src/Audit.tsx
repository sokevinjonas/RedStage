import React, { useEffect, useState } from "react";
import { RefreshCw } from "lucide-react";

type Check = {
  id: string;
  title: string;
  passed: boolean;
  severity: string;
  expected: string;
};
type Report = { blocked: boolean; threshold: string; checks: Check[] };

export function Audit() {
  const [report, setReport] = useState<Report>();
  const [selected, select] = useState(0);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState(false);
  async function inspect() {
    setLoading(true);
    setError(false);
    try {
      const response = await fetch("/api/audit/json");
      if (!response.ok) throw Error();
      const data: Report = await response.json();
      setReport(data);
      select(
        Math.max(
          0,
          data.checks.findIndex((c) => !c.passed),
        ),
      );
    } catch {
      setError(true);
      setReport(undefined);
    } finally {
      setLoading(false);
    }
  }
  useEffect(() => {
    inspect();
  }, []);
  const detail = report?.checks[selected];
  return (
    <>
      <article className="toolbar">
        <h2>Observations synthétiques</h2>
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
        <button disabled={loading} className="primary" onClick={inspect}>
          <RefreshCw />
          {loading ? "Vérification…" : "Relancer les contrôles"}
        </button>
      </article>
      {error && (
        <p role="alert">Impossible de lire les observations locales.</p>
      )}
      {report && detail && (
        <>
          <div className="matrix">
            {report.checks.map((check, index) => (
              <button
                key={check.id}
                aria-pressed={index === selected}
                onClick={() => select(index)}
              >
                {check.title}
                <em className={check.passed ? "success" : "failed"}>
                  {check.passed ? "OK" : "Échec"}
                </em>
              </button>
            ))}
          </div>
          <div className="auditGrid">
            <article>
              <h2>
                Résultats{" "}
                <em className={report.blocked ? "failed" : ""}>
                  CI {report.blocked ? "bloquée" : "acceptée"}
                </em>
              </h2>
              <p>
                Seuil {report.threshold} ·{" "}
                {report.checks.filter((c) => !c.passed).length} contrôles en
                échec
              </p>
              <div className="scroll">
                <table>
                  <thead>
                    <tr>
                      <th>Référence</th>
                      <th>Contrôle</th>
                      <th>Résultat</th>
                    </tr>
                  </thead>
                  <tbody>
                    {report.checks.map((check, index) => (
                      <tr key={check.id}>
                        <td>{check.id}</td>
                        <td>
                          <button onClick={() => select(index)}>
                            {check.title}
                          </button>
                        </td>
                        <td>{check.passed ? "OK" : check.severity}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </article>
            <article>
              <h2>
                {detail.id} · {detail.title}
              </h2>
              <section>{detail.expected}</section>
              <p>Sévérité en cas d’échec · {detail.severity}</p>
              <button onClick={inspect} disabled={loading}>
                Re-tester le correctif
              </button>
              <section>
                Commande CI<code>redstage run --ci --fail-on high</code>
              </section>
            </article>
          </div>
        </>
      )}
    </>
  );
}
