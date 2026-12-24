import React from "react";
import { Plus, Trash2, Zap } from "lucide-react";

export type PipelineStep =
  | {
      kind: "http";
      name: string;
      method: string;
      url: string;
      headers: Record<string, string>;
      body?: string;
      expectStatus?: number;
      extract: Record<string, string>;
      assertContains?: string;
      assertNotContains?: string;
    }
  | {
      kind: "graphql";
      name: string;
      url: string;
      query: string;
      headers: Record<string, string>;
      extract: Record<string, string>;
      assertNoErrors: boolean;
    }
  | {
      kind: "race";
      name: string;
      parallel: number;
      method: string;
      url: string;
      headers: Record<string, string>;
      body?: string;
      expectMaxSucceeded?: number;
    }
  | {
      kind: "swarm";
      name: string;
      actors: number;
      concurrency: number;
      method: string;
      url: string;
      headers: Record<string, string>;
      body?: string;
    }
  | {
      kind: "cli";
      name: string;
      program: string;
      args: string[];
      cwd?: string;
      timeoutMs: number;
      expectExitCode: number;
    };

export type PipelineSpec = {
  name: string;
  maxRps: number;
  rootDir?: string;
  allowlist: string[];
  variables: Record<string, string>;
  steps: PipelineStep[];
};

export function ligeoDefaultPreset(rootDir?: string): PipelineSpec {
  return {
    name: "Ligeo · GraphQL + Landing + Race ×10 + CLI",
    maxRps: 100,
    rootDir: rootDir || undefined,
    allowlist: ["node --version", "docker ps", "docker exec"],
    variables: {},
    steps: [
      {
        kind: "graphql",
        name: "Config publique Ligeo (GraphQL)",
        url: "http://127.0.0.1:3000/graphql",
        query:
          "{ publicSiteConfig { effectivePhase showAlertBanner showDownloadLinks showPassesSection } }",
        headers: {},
        extract: { phase: "/data/publicSiteConfig/effectivePhase" },
        assertNoErrors: true,
      },
      {
        kind: "http",
        name: "Landing & registre /verify",
        method: "GET",
        url: "http://127.0.0.1:8090/verify/LIG-2026-TEST",
        headers: {},
        expectStatus: 200,
        extract: {},
        assertContains: "Ligeo",
      },
      {
        kind: "race",
        name: "Barrière concurrence ×10 (GraphQL)",
        parallel: 10,
        method: "POST",
        url: "http://127.0.0.1:3000/graphql",
        headers: {},
        body: JSON.stringify({
          query: "{ publicSiteConfig { effectivePhase } }",
        }),
      },
      {
        kind: "cli",
        name: "Contrôle CLI autorisé",
        program: "node",
        args: ["--version"],
        timeoutMs: 10000,
        expectExitCode: 0,
      },
    ],
  };
}

export function ligeoSwarmPreset(rootDir?: string): PipelineSpec {
  return {
    name: "Ligeo · Charge 100 Virtual Bots (GraphQL)",
    maxRps: 120,
    rootDir: rootDir || undefined,
    allowlist: ["node --version"],
    variables: {},
    steps: [
      {
        kind: "swarm",
        name: "100 Virtual Bots · publicSiteConfig",
        actors: 100,
        concurrency: 20,
        method: "POST",
        url: "http://127.0.0.1:3000/graphql",
        headers: {},
        body: JSON.stringify({
          query: "{ publicSiteConfig { effectivePhase showPassesSection } }",
        }),
      },
    ],
  };
}

export function PipelineBuilder({
  spec,
  disabled,
  rootDir,
  onChange,
}: {
  spec: PipelineSpec;
  disabled: boolean;
  rootDir?: string;
  onChange: (next: PipelineSpec) => void;
}) {
  function updateStep(index: number, patch: Partial<PipelineStep>) {
    const steps = spec.steps.map((s, i) =>
      i === index ? ({ ...s, ...patch } as PipelineStep) : s,
    );
    onChange({ ...spec, steps });
  }

  function removeStep(index: number) {
    onChange({ ...spec, steps: spec.steps.filter((_, i) => i !== index) });
  }

  function addStep(kind: PipelineStep["kind"]) {
    let added: PipelineStep;
    if (kind === "http") {
      added = {
        kind: "http",
        name: "Requête HTTP",
        method: "GET",
        url: "http://127.0.0.1:8090/",
        headers: {},
        expectStatus: 200,
        extract: {},
      };
    } else if (kind === "graphql") {
      added = {
        kind: "graphql",
        name: "Requête GraphQL",
        url: "http://127.0.0.1:3000/graphql",
        query: "{ publicSiteConfig { effectivePhase } }",
        headers: {},
        extract: {},
        assertNoErrors: true,
      };
    } else if (kind === "race") {
      added = {
        kind: "race",
        name: "Test concurrence ×5",
        parallel: 5,
        method: "POST",
        url: "http://127.0.0.1:3000/graphql",
        headers: {},
        body: JSON.stringify({ query: "{ publicSiteConfig { effectivePhase } }" }),
      };
    } else if (kind === "swarm") {
      added = {
        kind: "swarm",
        name: "Foule 50 Virtual Bots",
        actors: 50,
        concurrency: 16,
        method: "GET",
        url: "http://127.0.0.1:8090/",
        headers: {},
      };
    } else {
      added = {
        kind: "cli",
        name: "Commande CLI",
        program: "node",
        args: ["--version"],
        timeoutMs: 10000,
        expectExitCode: 0,
      };
    }
    onChange({ ...spec, steps: [...spec.steps, added] });
  }

  return (
    <div className="builder">
      <div className="presetRow">
        <button
          type="button"
          disabled={disabled}
          onClick={() => onChange(ligeoDefaultPreset(rootDir))}
        >
          <Zap />
          Preset Ligeo + Race ×10
        </button>
        <button
          type="button"
          disabled={disabled}
          onClick={() => onChange(ligeoSwarmPreset(rootDir))}
        >
          100 Virtual Bots
        </button>
      </div>

      <label>
        Nom du pipeline
        <input
          value={spec.name}
          disabled={disabled}
          onChange={(e) => onChange({ ...spec, name: e.target.value })}
        />
      </label>

      <div className="inlineGrid">
        <label>
          Plafond req/s
          <input
            type="number"
            min="1"
            max="500"
            value={spec.maxRps}
            disabled={disabled}
            onChange={(e) =>
              onChange({ ...spec, maxRps: Number(e.target.value) || 1 })
            }
          />
        </label>
        <label>
          Allowlist CLI (virgules)
          <input
            value={spec.allowlist.join(", ")}
            disabled={disabled}
            onChange={(e) =>
              onChange({
                ...spec,
                allowlist: e.target.value
                  .split(",")
                  .map((s) => s.trim())
                  .filter(Boolean),
              })
            }
          />
        </label>
      </div>

      <div className="stepList">
        {spec.steps.map((step, i) => (
          <section key={i} className="stepCard">
            <div className="stepHead">
              <span className={"badge badge-" + step.kind}>
                {step.kind.toUpperCase()}
              </span>
              <input
                aria-label={"Nom étape " + (i + 1)}
                value={step.name}
                disabled={disabled}
                onChange={(e) => updateStep(i, { name: e.target.value })}
              />
              <button
                type="button"
                aria-label={"Supprimer étape " + (i + 1)}
                disabled={disabled}
                onClick={() => removeStep(i)}
              >
                <Trash2 />
              </button>
            </div>

            {step.kind === "http" && (
              <>
                <div className="inlineGrid">
                  <select
                    aria-label="Méthode HTTP"
                    value={step.method}
                    disabled={disabled}
                    onChange={(e) => updateStep(i, { method: e.target.value })}
                  >
                    {["GET", "POST", "PUT", "PATCH", "DELETE"].map((m) => (
                      <option key={m}>{m}</option>
                    ))}
                  </select>
                  <input
                    aria-label="Statut attendu"
                    type="number"
                    placeholder="200"
                    value={step.expectStatus ?? ""}
                    disabled={disabled}
                    onChange={(e) =>
                      updateStep(i, {
                        expectStatus: e.target.value
                          ? Number(e.target.value)
                          : undefined,
                      })
                    }
                  />
                </div>
                <input
                  aria-label="URL HTTP"
                  value={step.url}
                  disabled={disabled}
                  onChange={(e) => updateStep(i, { url: e.target.value })}
                />
              </>
            )}

            {step.kind === "graphql" && (
              <>
                <input
                  aria-label="Endpoint GraphQL"
                  value={step.url}
                  disabled={disabled}
                  onChange={(e) => updateStep(i, { url: e.target.value })}
                />
                <textarea
                  aria-label="Requête GraphQL"
                  rows={2}
                  value={step.query}
                  disabled={disabled}
                  onChange={(e) => updateStep(i, { query: e.target.value })}
                />
              </>
            )}

            {step.kind === "race" && (
              <>
                <div className="inlineGrid">
                  <label>
                    Parallèles (2-100)
                    <input
                      type="number"
                      min="2"
                      max="100"
                      value={step.parallel}
                      disabled={disabled}
                      onChange={(e) =>
                        updateStep(i, {
                          parallel: Number(e.target.value) || 2,
                        })
                      }
                    />
                  </label>
                  <label>
                    Max réussis attendus
                    <input
                      type="number"
                      min="0"
                      placeholder="libre"
                      value={step.expectMaxSucceeded ?? ""}
                      disabled={disabled}
                      onChange={(e) =>
                        updateStep(i, {
                          expectMaxSucceeded: e.target.value
                            ? Number(e.target.value)
                            : undefined,
                        })
                      }
                    />
                  </label>
                </div>
                <input
                  aria-label="URL Race"
                  value={step.url}
                  disabled={disabled}
                  onChange={(e) => updateStep(i, { url: e.target.value })}
                />
              </>
            )}

            {step.kind === "swarm" && (
              <>
                <div className="inlineGrid">
                  <label>
                    Bots (1-500)
                    <input
                      type="number"
                      min="1"
                      max="500"
                      value={step.actors}
                      disabled={disabled}
                      onChange={(e) =>
                        updateStep(i, { actors: Number(e.target.value) || 1 })
                      }
                    />
                  </label>
                  <label>
                    Concurrence (1-64)
                    <input
                      type="number"
                      min="1"
                      max="64"
                      value={step.concurrency}
                      disabled={disabled}
                      onChange={(e) =>
                        updateStep(i, {
                          concurrency: Number(e.target.value) || 1,
                        })
                      }
                    />
                  </label>
                </div>
                <input
                  aria-label="URL Swarm"
                  value={step.url}
                  disabled={disabled}
                  onChange={(e) => updateStep(i, { url: e.target.value })}
                />
              </>
            )}

            {step.kind === "cli" && (
              <div className="inlineGrid">
                <input
                  aria-label="Programme CLI"
                  placeholder="node"
                  value={step.program}
                  disabled={disabled}
                  onChange={(e) => updateStep(i, { program: e.target.value })}
                />
                <input
                  aria-label="Arguments CLI"
                  placeholder="--version"
                  value={step.args.join(" ")}
                  disabled={disabled}
                  onChange={(e) =>
                    updateStep(i, {
                      args: e.target.value
                        .split(/\s+/)
                        .map((s) => s.trim())
                        .filter(Boolean),
                    })
                  }
                />
              </div>
            )}
          </section>
        ))}
      </div>

      <div className="addStepRow">
        {(["http", "graphql", "race", "swarm", "cli"] as const).map((kind) => (
          <button
            key={kind}
            type="button"
            disabled={disabled}
            onClick={() => addStep(kind)}
          >
            <Plus />
            {kind.toUpperCase()}
          </button>
        ))}
      </div>
    </div>
  );
}
