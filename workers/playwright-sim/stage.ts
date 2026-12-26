import { chromium, type BrowserContext, type CDPSession, type Page } from "playwright";
import { createInterface } from "node:readline";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

// Args: <heroes> <days> [mode=synthetic|live] [targetUrl] [adminUrl]
const count = Number(process.argv[2]);
const days = Number(process.argv[3]);
const mode = process.argv[4] === "live" ? "live" : "synthetic";
const targetUrl = process.argv[5] || "";
const adminUrl = process.argv[6] || "";

if (
  !Number.isInteger(count) ||
  count < 1 ||
  count > 5 ||
  !Number.isInteger(days) ||
  days < 0 ||
  days > 30
) {
  throw Error("Plan invalide (1-5 acteurs, 0-30 jours)");
}

function isLocalUrl(raw: string): boolean {
  try {
    const parsed = new URL(raw);
    const host = parsed.hostname.replace(/^\[|\]$/g, "");
    return (
      (parsed.protocol === "http:" || parsed.protocol === "ws:") &&
      (host === "localhost" || host === "127.0.0.1" || host === "::1") &&
      !parsed.username &&
      !parsed.password
    );
  } catch {
    return false;
  }
}

if (mode === "live") {
  if (!isLocalUrl(targetUrl)) {
    throw Error("Scope Guard: targetUrl locale requise (http://localhost|127.0.0.1)");
  }
  if (adminUrl && !isLocalUrl(adminUrl)) {
    throw Error("Scope Guard: adminUrl locale requise");
  }
}

function redactText(input: string): string {
  return input
    .replace(/(bearer\s+)[a-z0-9._\-+/=]+/gi, "$1***REDACTED***")
    .replace(/eyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]+/g, "***REDACTED***")
    .replace(/((?:password|secret|token|pinhash|twofasecret|api[_-]?key)\s*[:=]\s*)([^\s,;'"}\]]+)/gi, "$1***REDACTED***");
}

const send = (data: object) => process.stdout.write(JSON.stringify(data) + "\n");

async function withTimeout<T>(promise: Promise<T>, ms: number, label: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([
      promise,
      new Promise<never>((_, reject) => {
        timer = setTimeout(() => reject(new Error(`Timeout (${ms}ms) sur ${label}`)), ms);
      }),
    ]);
  } finally {
    if (timer) clearTimeout(timer);
  }
}

type RecordedStep = {
  index: number;
  actor: number;
  action: string;
  target: string;
  value?: string;
  url: string;
  code: string;
  atMs: number;
};

type CommandItem =
  | { cmd: "click"; x: number; y: number }
  | { cmd: "type"; text: string; submit?: boolean; replace?: boolean; masked?: boolean }
  | { cmd: "goto"; url: string }
  | { cmd: "scroll"; dy: number }
  | { cmd: "viewport"; preset: "mobile" | "desktop" }
  | { cmd: "bot_explore" }
  | { cmd: "aria" }
  | { cmd: "record_start" }
  | { cmd: "record_stop" }
  | { cmd: "inspect_dom" }
  | { cmd: "click_el"; id: number; label?: string }
  | { cmd: "fill_el"; id: number; value: string; submit?: boolean; masked?: boolean }
  | { cmd: "select_el"; id: number; value: string }
  | {
      cmd: "seed_session";
      cookies?: Array<{ name: string; value: string }>;
      localStorage?: Record<string, string>;
      reload?: boolean;
    };

const queue: CommandItem[] = [];
const recorded: RecordedStep[] = [];
let recording = false;
let paused = false;
let stopped = false;
let single = false;
let selected = 0;
let extraDays = 0;
let virtualDaysOffset = days;

const inputs = createInterface({ input: process.stdin });
inputs.on("close", () => {
  stopped = true;
});
inputs.on("line", (rawLine) => {
  const line = rawLine.trim();
  if (!line) return;
  if (line.startsWith("{")) {
    try {
      const msg = JSON.parse(line) as Record<string, unknown>;
      const cmd = String(msg.cmd ?? "");
      if (cmd === "stop") stopped = true;
      else if (cmd === "pause") paused = true;
      else if (cmd === "resume") paused = false;
      else if (cmd === "step") {
        paused = true;
        single = true;
      } else if (cmd === "day") {
        extraDays++;
      } else if (cmd === "actor") {
        const idx = Number(msg.index);
        if (Number.isInteger(idx) && idx >= 0 && idx < count) selected = idx;
      } else if (cmd === "click") {
        const x = Number(msg.x);
        const y = Number(msg.y);
        if (Number.isFinite(x) && Number.isFinite(y)) {
          queue.push({ cmd: "click", x: Math.max(0, Math.min(1, x)), y: Math.max(0, Math.min(1, y)) });
        }
      } else if (cmd === "type") {
        const text = String(msg.text ?? "").slice(0, 200);
        queue.push({
          cmd: "type",
          text,
          submit: Boolean(msg.submit),
          replace: Boolean(msg.replace),
          masked: Boolean(msg.masked),
        });
      } else if (cmd === "goto") {
        const url = String(msg.url ?? "");
        if (isLocalUrl(url)) queue.push({ cmd: "goto", url });
        else send({ log: "Scope Guard: navigation refusée hors localhost" });
      } else if (cmd === "scroll") {
        const dy = Number(msg.dy ?? 360);
        if (Number.isFinite(dy)) queue.push({ cmd: "scroll", dy: Math.max(-2000, Math.min(2000, dy)) });
      } else if (cmd === "viewport") {
        const preset = msg.preset === "desktop" ? "desktop" : "mobile";
        queue.push({ cmd: "viewport", preset });
      } else if (cmd === "bot_explore") {
        queue.push({ cmd: "bot_explore" });
      } else if (cmd === "aria") {
        queue.push({ cmd: "aria" });
      } else if (cmd === "record_start") {
        queue.push({ cmd: "record_start" });
      } else if (cmd === "record_stop") {
        queue.push({ cmd: "record_stop" });
      } else if (cmd === "inspect_dom") {
        queue.push({ cmd: "inspect_dom" });
      } else if (cmd === "click_el") {
        const id = Number(msg.id);
        if (Number.isInteger(id) && id >= 1 && id <= 100) {
          queue.push({
            cmd: "click_el",
            id,
            label: typeof msg.label === "string" ? msg.label.slice(0, 80) : undefined,
          });
        }
      } else if (cmd === "fill_el") {
        const id = Number(msg.id);
        if (Number.isInteger(id) && id >= 1 && id <= 100) {
          queue.push({
            cmd: "fill_el",
            id,
            value: String(msg.value ?? "").slice(0, 300),
            submit: Boolean(msg.submit),
            masked: Boolean(msg.masked),
          });
        }
      } else if (cmd === "select_el") {
        const id = Number(msg.id);
        if (Number.isInteger(id) && id >= 1 && id <= 100) {
          queue.push({
            cmd: "select_el",
            id,
            value: String(msg.value ?? "").slice(0, 120),
          });
        }
      } else if (cmd === "seed_session") {
        const cookies = Array.isArray(msg.cookies)
          ? msg.cookies
              .filter(
                (c): c is { name: string; value: string } =>
                  Boolean(c) &&
                  typeof c === "object" &&
                  typeof (c as { name?: unknown }).name === "string" &&
                  typeof (c as { value?: unknown }).value === "string",
              )
              .slice(0, 20)
          : undefined;
        const ls =
          msg.localStorage && typeof msg.localStorage === "object"
            ? (msg.localStorage as Record<string, string>)
            : undefined;
        queue.push({
          cmd: "seed_session",
          cookies,
          localStorage: ls,
          reload: msg.reload !== false,
        });
      }
      return;
    } catch {
      return;
    }
  }
  switch (line) {
    case "stop":
      stopped = true;
      break;
    case "pause":
      paused = true;
      break;
    case "resume":
      paused = false;
      break;
    case "step":
      paused = true;
      single = true;
      break;
    case "day":
      extraDays++;
      break;
    default:
      if (/^actor [0-4]$/.test(line)) {
        selected = Math.min(count - 1, Number(line.slice(-1)));
      }
  }
});

function buildPlaywrightScript(steps: RecordedStep[]): string {
  const lines = [
    `import { test, expect } from "@playwright/test";`,
    ``,
    `test("RedStage recorded flow", async ({ page }) => {`,
  ];
  for (const s of steps) {
    lines.push(`  // Step ${s.index} (actor ${s.actor}) — ${s.action}`);
    lines.push(`  ${s.code}`);
  }
  lines.push(`});`, ``);
  return lines.join("\n");
}

function pushRecorded(actor: number, action: string, target: string, url: string, code: string, value?: string) {
  if (!recording) return;
  const step: RecordedStep = {
    index: recorded.length + 1,
    actor,
    action,
    target,
    value,
    url,
    code,
    atMs: Date.now(),
  };
  recorded.push(step);
  send({
    recorded: step,
    recordedCount: recorded.length,
    recordedScript: buildPlaywrightScript(recorded),
  });
}

function attachTelemetry(page: Page, actorIdx: number) {
  const reqTimes = new WeakMap<object, number>();
  page.on("request", (req) => {
    reqTimes.set(req, Date.now());
  });
  page.on("response", async (res) => {
    const req = res.request();
    const resType = req.resourceType();
    if (!["fetch", "xhr", "document"].includes(resType)) return;
    const url = res.url();
    let shortPath = url;
    try {
      const u = new URL(url);
      shortPath = u.pathname + (u.search ? u.search.slice(0, 40) : "");
    } catch {
      // keep raw
    }
    const status = res.status();
    const start = reqTimes.get(req) ?? Date.now();
    const ms = Math.max(0, Date.now() - start);
    let flag = "OK";
    if (status >= 500) flag = "5XX";
    else if (status >= 400) flag = "4XX";
    else if (resType === "document") {
      const headers = res.headers();
      if (!headers["content-security-policy"]) flag = "NO-CSP";
    }
    try {
      const ctype = (res.headers()["content-type"] || "").toLowerCase();
      if (ctype.includes("json")) {
        const txt = await res.text();
        if (/"(pinHash|twoFaSecret|passwordHash|refreshTokenHash)"/i.test(txt)) {
          flag = "SECRET-LEAK";
        }
      }
    } catch {
      // body unavailable on redirect/stream
    }
    send({
      network: {
        actor: actorIdx,
        method: req.method(),
        path: redactText(shortPath),
        status,
        ms,
        type: resType,
        flag,
        atMs: Date.now(),
      },
    });
  });
  page.on("console", (msg) => {
    const level = msg.type();
    if (!["error", "warning"].includes(level)) return;
    send({
      console: {
        actor: actorIdx,
        level,
        text: redactText(msg.text()).slice(0, 260),
        atMs: Date.now(),
      },
    });
  });
  page.on("pageerror", (err) => {
    send({
      console: {
        actor: actorIdx,
        level: "pageerror",
        text: redactText(String(err)).slice(0, 260),
        atMs: Date.now(),
      },
    });
  });
}

async function resolveClickHint(page: Page, px: number, py: number): Promise<{ label: string; code: string }> {
  try {
    const info = await page.evaluate(
      ({ x, y }) => {
        const el = document.elementFromPoint(x, y) as HTMLElement | null;
        if (!el) return null;
        const target = el.closest("button,a,input,select,textarea,[role='button']") as HTMLElement | null;
        const node = target ?? el;
        const tag = node.tagName.toLowerCase();
        const text = (node.innerText || node.getAttribute("aria-label") || node.getAttribute("placeholder") || "")
          .replace(/\s+/g, " ")
          .trim()
          .slice(0, 50);
        const testId = node.getAttribute("data-testid");
        const id = node.id;
        return { tag, text, testId, id };
      },
      { x: px, y: py },
    );
    if (!info) {
      return {
        label: `point(${Math.round(px)}, ${Math.round(py)})`,
        code: `await page.mouse.click(${Math.round(px)}, ${Math.round(py)});`,
      };
    }
    if (info.testId) {
      return {
        label: `[data-testid="${info.testId}"]`,
        code: `await page.getByTestId(${JSON.stringify(info.testId)}).click();`,
      };
    }
    if (info.tag === "button" && info.text) {
      return {
        label: `button "${info.text}"`,
        code: `await page.getByRole("button", { name: ${JSON.stringify(info.text)} }).click();`,
      };
    }
    if (info.tag === "a" && info.text) {
      return {
        label: `link "${info.text}"`,
        code: `await page.getByRole("link", { name: ${JSON.stringify(info.text)} }).click();`,
      };
    }
    if (info.id) {
      return {
        label: `#${info.id}`,
        code: `await page.locator(${JSON.stringify("#" + info.id)}).click();`,
      };
    }
    return {
      label: info.text ? `${info.tag} "${info.text}"` : `${info.tag}(${Math.round(px)},${Math.round(py)})`,
      code: info.text
        ? `await page.getByText(${JSON.stringify(info.text)}).first().click();`
        : `await page.mouse.click(${Math.round(px)}, ${Math.round(py)});`,
    };
  } catch {
    return {
      label: `point(${Math.round(px)}, ${Math.round(py)})`,
      code: `await page.mouse.click(${Math.round(px)}, ${Math.round(py)});`,
    };
  }
}

async function runLiveMode(browser: Awaited<ReturnType<typeof chromium.launch>>, traceFile: string) {
  const contexts: BrowserContext[] = [];
  const pages: Page[] = [];
  const actorUrls: string[] = [];

  for (let i = 0; i < count; i++) {
    const isAdminSlot = i === 0 && Boolean(adminUrl);
    const url = isAdminSlot ? adminUrl : targetUrl;
    actorUrls.push(url);
    const context = await browser.newContext({
      viewport: i === 0 ? { width: 1440, height: 900 } : { width: 390, height: 844 },
      serviceWorkers: "block",
    });
    if (i === 0) {
      await context.tracing.start({ snapshots: true, screenshots: true });
    }
    // Block cloud metadata & file schemes inside browser contexts for defense-in-depth
    await context.route("**/*", (route) => {
      const u = route.request().url();
      if (u.startsWith("file:") || u.includes("169.254.169.254")) {
        return route.abort();
      }
      return route.continue();
    });
    const page = await context.newPage();
    attachTelemetry(page, i);
    await page.clock.install();
    if (days > 0) {
      await page.clock.fastForward(days * 86_400_000);
    }
    send({ log: `Acteur ${i} (${isAdminSlot ? "Admin Desktop" : i === 0 ? "Desktop" : "Mobile"}) → ${url}` });
    try {
      await page.goto(url, { waitUntil: "domcontentloaded", timeout: 15_000 });
    } catch (err) {
      const reason = redactText(String(err)).slice(0, 140);
      send({
        log: `Acteur ${i} · impossible de joindre ${url} (service arrêté ou port fermé) : ${reason}`,
      });
      await page
        .setContent(
          `<!doctype html><html lang="fr"><head><meta charset="utf-8"><style>
          body{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;background:#f5f6f8;color:#14171d;font:14px/1.55 Inter,system-ui,sans-serif;padding:24px;box-sizing:border-box}
          main{max-width:460px;background:#fff;border:1px solid #d5dbe4;border-radius:10px;padding:20px}
          h1{margin:0 0 8px;font-size:16px;color:#c81e3a}
          code{display:block;margin:10px 0;padding:8px 10px;background:#f8f9fb;border:1px solid #e2e6ed;border-radius:6px;font-size:12px;word-break:break-all}
          p{margin:6px 0;color:#4b5563}
          </style></head><body><main>
          <h1>Service inaccessible sur cet acteur</h1>
          <code>${url.replace(/[<>&"]/g, "")}</code>
          <p>Aucun serveur local ne répond sur cette URL (port fermé ou conteneur arrêté).</p>
          <p>Démarre le service concerné ou utilise un preset actif (ex. <strong>:8090</strong> + <strong>:5173</strong>) ou change l’URL ci-dessus.</p>
          </main></body></html>`,
        )
        .catch(() => {});
    }
    contexts.push(context);
    pages.push(page);
  }

  const sessions: CDPSession[] = await Promise.all(
    pages.map((p) => p.context().newCDPSession(p)),
  );

  let showing = -1;
  let lastFrame = 0;

  while (!stopped) {
    if (extraDays > 0) {
      await Promise.all(pages.map((p) => p.clock.fastForward(86_400_000)));
      extraDays--;
      virtualDaysOffset++;
      send({
        log: `Horloge Playwright avancée (+1 jour · total +${virtualDaysOffset}j)`,
        virtualDays: virtualDaysOffset,
      });
    }

    while (queue.length > 0 && !stopped) {
      const item = queue.shift()!;
      const page = pages[selected];
      const vp = page.viewportSize() ?? { width: 1280, height: 800 };

      if (item.cmd === "record_start") {
        recording = true;
        recorded.length = 0;
        const curUrl = page.url();
        pushRecorded(
          selected,
          "goto",
          curUrl,
          curUrl,
          `await page.goto(${JSON.stringify(curUrl)});`,
        );
        send({ recording: true, log: `Enregistreur Live démarré sur acteur ${selected}` });
      } else if (item.cmd === "record_stop") {
        recording = false;
        send({
          recording: false,
          recordedCount: recorded.length,
          recordedScript: buildPlaywrightScript(recorded),
          log: `Enregistreur arrêté (${recorded.length} étapes capturées)`,
        });
      } else if (item.cmd === "goto") {
        try {
          await page.goto(item.url, { waitUntil: "domcontentloaded", timeout: 15_000 });
          pushRecorded(
            selected,
            "goto",
            item.url,
            item.url,
            `await page.goto(${JSON.stringify(item.url)});`,
          );
          send({ log: `Acteur ${selected} → navigation ${item.url}` });
        } catch (err) {
          send({ log: `Navigation échouée: ${redactText(String(err)).slice(0, 120)}` });
        }
      } else if (item.cmd === "click") {
        const px = item.x * vp.width;
        const py = item.y * vp.height;
        const hint = await resolveClickHint(page, px, py);
        await page.mouse.click(px, py);
        pushRecorded(selected, "click", hint.label, page.url(), hint.code);
        send({ log: `Acteur ${selected} · click(${hint.label})` });
      } else if (item.cmd === "type") {
        const isPassword = await page
          .evaluate(() => {
            const el = document.activeElement as HTMLInputElement | null;
            return el?.type === "password";
          })
          .catch(() => false);
        if (item.replace) {
          // Always clear the active input cleanly (including Canvas/Wasm Compose inputs) before typing.
          await page.keyboard.press("ControlOrMeta+a").catch(() => {});
          await page.keyboard.press("Backspace").catch(() => {});
          await page.waitForTimeout(80);
        }
        await page.keyboard.type(item.text, { delay: 15 });
        if (item.submit) await page.keyboard.press("Enter");
        const safeText = isPassword || item.masked ? "***REDACTED***" : redactText(item.text);
        pushRecorded(
          selected,
          "type",
          safeText,
          page.url(),
          `await page.keyboard.type(${JSON.stringify(safeText)});${item.submit ? ' await page.keyboard.press("Enter");' : ""}`,
          safeText,
        );
        send({ log: `Acteur ${selected} · saisie "${safeText}"` });
      } else if (item.cmd === "scroll") {
        await page.mouse.wheel(0, item.dy);
        send({ log: `Acteur ${selected} · scroll ${item.dy > 0 ? "+" : ""}${item.dy}px` });
      } else if (item.cmd === "viewport") {
        const nextVp =
          item.preset === "desktop" ? { width: 1440, height: 900 } : { width: 390, height: 844 };
        if (vp.width !== nextVp.width || vp.height !== nextVp.height) {
          await page.setViewportSize(nextVp);
          send({ log: `Acteur ${selected} · viewport ${nextVp.width}×${nextVp.height}` });
        }
      } else if (item.cmd === "aria") {
        try {
          const snap = await page.locator("body").ariaSnapshot();
          send({
            ariaSnapshot: redactText(snap).slice(0, 2000),
            log: `Snapshot accessibilité capturé (${snap.length} car.)`,
          });
        } catch {
          send({ log: "ariaSnapshot indisponible sur cette page" });
        }
      } else if (item.cmd === "bot_explore") {
        try {
          const picked = await page.evaluate(() => {
            const candidates = Array.from(
              document.querySelectorAll<HTMLElement>("button, a[href], [role='tab']"),
            ).filter((el) => {
              const rect = el.getBoundingClientRect();
              const txt = (el.innerText || "").trim().toLowerCase();
              if (rect.width < 20 || rect.height < 16 || rect.top < 0 || rect.top > window.innerHeight) {
                return false;
              }
              if (/supprimer|delete|logout|déconn|purge|reset|destroy/i.test(txt)) return false;
              const href = el.getAttribute("href") || "";
              if (href.startsWith("http") && !href.includes("127.0.0.1") && !href.includes("localhost")) {
                return false;
              }
              return txt.length > 0 && txt.length <= 45;
            });
            if (!candidates.length) return null;
            const chosen = candidates[Math.floor(Math.random() * candidates.length)];
            const rect = chosen.getBoundingClientRect();
            return {
              text: (chosen.innerText || "").trim().slice(0, 45),
              tag: chosen.tagName.toLowerCase(),
              x: rect.left + rect.width / 2,
              y: rect.top + rect.height / 2,
            };
          });
          if (picked) {
            await page.mouse.click(picked.x, picked.y);
            pushRecorded(
              selected,
              "bot_click",
              `${picked.tag} "${picked.text}"`,
              page.url(),
              `await page.getByText(${JSON.stringify(picked.text)}).first().click();`,
            );
            send({ log: `[BOT-${selected}] Auto-Explore → click(${picked.tag} "${picked.text}")` });
          } else {
            send({ log: `[BOT-${selected}] Aucun bouton/lien sûr visible à explorer` });
          }
        } catch (err) {
          send({ log: `[BOT-${selected}] Explore erreur: ${redactText(String(err)).slice(0, 100)}` });
        }
      } else if (item.cmd === "inspect_dom") {
        let captured = false;
        for (let attempt = 0; attempt < 2 && !captured; attempt++) {
          try {
            await page.waitForLoadState("domcontentloaded", { timeout: 2500 }).catch(() => {});
            const snapshot = await withTimeout(
              page.evaluate(() => {
                document
                  .querySelectorAll("[data-rs-id]")
                  .forEach((n) => n.removeAttribute("data-rs-id"));
                const nodes = Array.from(
                  document.querySelectorAll<HTMLElement>(
                    "a[href], button, input, textarea, select, [role='button'], [role='tab'], [role='menuitem'], [role='link'], [contenteditable='true']",
                  ),
                );
                const elements: Array<Record<string, unknown>> = [];
                let nextId = 1;
                for (const el of nodes) {
                  if (elements.length >= 45) break;
                  const style = window.getComputedStyle(el);
                  if (style.display === "none" || style.visibility === "hidden" || style.opacity === "0") {
                    continue;
                  }
                  const rect = el.getBoundingClientRect();
                  if (rect.width < 8 || rect.height < 8) continue;
                  const id = nextId++;
                  el.setAttribute("data-rs-id", String(id));
                  const tag = el.tagName.toLowerCase();
                  const inp = el as HTMLInputElement;
                  const inputType = tag === "input" ? (inp.type || "text").toLowerCase() : "";
                  const isSecret = inputType === "password";
                  const labelText =
                    (el.getAttribute("aria-label") ||
                      el.innerText ||
                      inp.placeholder ||
                      el.getAttribute("title") ||
                      "")
                      .replace(/\s+/g, " ")
                      .trim()
                      .slice(0, 80);
                  const options =
                    tag === "select"
                      ? Array.from((el as HTMLSelectElement).options)
                          .slice(0, 12)
                          .map((o) => o.value || o.text)
                      : undefined;
                  elements.push({
                    id,
                    tag,
                    type: inputType || undefined,
                    text: labelText,
                    placeholder: (inp.placeholder || "").slice(0, 60) || undefined,
                    name: (el.getAttribute("name") || el.id || "").slice(0, 50) || undefined,
                    value:
                      tag === "input" || tag === "textarea" || tag === "select"
                        ? isSecret
                          ? inp.value
                            ? "***"
                            : ""
                          : String(inp.value || "").slice(0, 60)
                        : undefined,
                    disabled: Boolean((el as HTMLButtonElement).disabled),
                    options,
                  });
                }
                const pageText = (document.body?.innerText || "")
                  .replace(/\s+/g, " ")
                  .trim()
                  .slice(0, 900);
                const hasCanvas = document.querySelectorAll("canvas").length > 0;
                const hasComposeOrFlutter = Boolean(
                  document.querySelector(
                    "compose-component, flt-glass-pane, flutter-view, #unity-canvas",
                  ),
                );
                const shadowRootCount = Array.from(
                  document.querySelectorAll("*"),
                ).filter((el) => el.shadowRoot !== null).length;
                const isCanvasOrWasm =
                  elements.length === 0 &&
                  (hasCanvas || hasComposeOrFlutter || shadowRootCount > 0);
                return { pageText, elements, isCanvasOrWasm, hasComposeOrFlutter, shadowRootCount };
              }),
              4500,
              "inspect_dom",
            );
            const title = await withTimeout(page.title(), 1500, "page.title").catch(() => "");
            let screenshotBase64: string | undefined;
            if (snapshot.isCanvasOrWasm) {
              try {
                // Give Wasm/Canvas apps a tiny beat if still painting initial screen
                await page.waitForLoadState("networkidle", { timeout: 2500 }).catch(() => {});
                const shot = await withTimeout(
                  sessions[selected].send("Page.captureScreenshot", {
                    format: "jpeg",
                    quality: 78,
                  }),
                  3000,
                  "visionScreenshot",
                );
                screenshotBase64 = shot.data;
              } catch {
                // screenshot optional fallback
              }
            }
            send({
              domSnapshot: {
                actor: selected,
                actorCount: count,
                actorUrls: pages.map((p) => p.url()),
                url: page.url(),
                title: redactText(title),
                pageTextSummary: redactText(snapshot.pageText),
                elements: snapshot.elements,
                isCanvasOrWasm: snapshot.isCanvasOrWasm,
                hasComposeOrFlutter: snapshot.hasComposeOrFlutter,
                screenshotBase64,
              },
            });
            captured = true;
          } catch (err) {
            if (attempt === 0) {
              await delay(350);
              continue;
            }
            send({
              domSnapshot: {
                actor: selected,
                actorCount: count,
                actorUrls: pages.map((p) => p.url()),
                url: page.url(),
                title: "",
                pageTextSummary: "Navigation en cours : " + redactText(String(err)).slice(0, 100),
                elements: [],
              },
            });
          }
        }
      } else if (item.cmd === "click_el") {
        try {
          const loc = page.locator(`[data-rs-id="${item.id}"]`).first();
          await loc.scrollIntoViewIfNeeded({ timeout: 3000 }).catch(() => {});
          await loc
            .evaluate((el: HTMLElement) => {
              el.style.outline = "3px solid #c81e3a";
              el.style.outlineOffset = "2px";
            })
            .catch(() => {});
          await page.waitForTimeout(180);
          await loc.click({ timeout: 5000 });
          await loc
            .evaluate((el: HTMLElement) => {
              el.style.outline = "";
              el.style.outlineOffset = "";
            })
            .catch(() => {});
          const desc = item.label || `#${item.id}`;
          pushRecorded(
            selected,
            "autopilot_click",
            desc,
            page.url(),
            `await page.getByText(${JSON.stringify(desc)}).first().click();`,
          );
          send({ log: `[AUTOPILOT] Acteur ${selected} · Clic → ${desc}` });
        } catch (err) {
          send({
            log: `[AUTOPILOT] Acteur ${selected} · Échec clic #${item.id} : ${redactText(String(err)).slice(0, 110)}`,
          });
        }
      } else if (item.cmd === "fill_el") {
        try {
          const loc = page.locator(`[data-rs-id="${item.id}"]`).first();
          await loc.scrollIntoViewIfNeeded({ timeout: 3000 }).catch(() => {});
          await loc
            .evaluate((el: HTMLElement) => {
              el.style.outline = "3px solid #c81e3a";
              el.style.outlineOffset = "2px";
            })
            .catch(() => {});
          await loc.fill(item.value, { timeout: 5000 });
          if (item.submit) {
            await loc.press("Enter").catch(() => {});
          }
          await page.waitForTimeout(180);
          await loc
            .evaluate((el: HTMLElement) => {
              el.style.outline = "";
              el.style.outlineOffset = "";
            })
            .catch(() => {});
          const safeVal = item.masked ? "***REDACTED***" : redactText(item.value);
          pushRecorded(
            selected,
            "autopilot_fill",
            `#${item.id}`,
            page.url(),
            `await page.locator('[data-rs-id="${item.id}"]').fill(${JSON.stringify(safeVal)});`,
            safeVal,
          );
          send({
            log: `[AUTOPILOT] Acteur ${selected} · Saisie #${item.id} → "${safeVal}"`,
          });
        } catch (err) {
          send({
            log: `[AUTOPILOT] Acteur ${selected} · Échec saisie #${item.id} : ${redactText(String(err)).slice(0, 110)}`,
          });
        }
      } else if (item.cmd === "select_el") {
        try {
          const loc = page.locator(`[data-rs-id="${item.id}"]`).first();
          await loc.selectOption(item.value, { timeout: 5000 });
          send({
            log: `[AUTOPILOT] Acteur ${selected} · Sélection #${item.id} → "${redactText(item.value)}"`,
          });
        } catch (err) {
          send({
            log: `[AUTOPILOT] Acteur ${selected} · Échec sélection #${item.id} : ${redactText(String(err)).slice(0, 110)}`,
          });
        }
      } else if (item.cmd === "seed_session") {
        // Inject pre-authenticated cookies & localStorage privately without logging secret values!
        try {
          const curUrl = page.url();
          let hostname = "127.0.0.1";
          try {
            hostname = new URL(curUrl).hostname;
          } catch {
            // keep default loopback
          }
          const isLoopback = hostname === "127.0.0.1" || hostname === "localhost";
          if (item.cookies && item.cookies.length > 0) {
            const cookiePayload: Array<{
              name: string;
              value: string;
              domain: string;
              path: string;
            }> = [];
            for (const c of item.cookies) {
              cookiePayload.push({
                name: c.name,
                value: c.value,
                domain: hostname,
                path: "/",
              });
              if (isLoopback) {
                const alt = hostname === "127.0.0.1" ? "localhost" : "127.0.0.1";
                cookiePayload.push({
                  name: c.name,
                  value: c.value,
                  domain: alt,
                  path: "/",
                });
              }
            }
            await page.context().addCookies(cookiePayload);
          }
          if (item.localStorage && Object.keys(item.localStorage).length > 0) {
            const entries = item.localStorage;
            await page.evaluate((kv) => {
              for (const [k, v] of Object.entries(kv)) {
                try {
                  localStorage.setItem(k, String(v));
                } catch {
                  // ignore storage errors
                }
              }
            }, entries);
          }
          if (item.reload && isLocalUrl(curUrl)) {
            await page.reload({ waitUntil: "domcontentloaded", timeout: 15_000 }).catch(() => {});
          }
          send({
            log: `[PRE-AUTH] Acteur ${selected} · session API injectée (${item.cookies?.length ?? 0} cookie(s), ${Object.keys(item.localStorage ?? {}).length} clé(s) storage)`,
          });
        } catch (err) {
          send({
            log: `[PRE-AUTH] Acteur ${selected} · injection échouée : ${redactText(String(err)).slice(0, 120)}`,
          });
        }
      }
      lastFrame = 0; // force immediate frame refresh after action
    }

    if (queue.length === 0 && (showing !== selected || Date.now() - lastFrame >= 140)) {
      showing = selected;
      try {
        const { data } = await withTimeout(
          sessions[showing].send("Page.captureScreenshot", {
            format: "jpeg",
            quality: 82,
          }),
          2500,
          "captureScreenshot",
        );
        const vp = pages[showing].viewportSize() ?? { width: 1280, height: 800 };
        const curUrl = pages[showing].url();
        const title = await withTimeout(pages[showing].title(), 1000, "title").catch(() => "");
        if (
          !send({
            frame: data,
            actor: showing,
            url: curUrl,
            title,
            width: vp.width,
            height: vp.height,
            paused,
            recording,
            virtualDays: virtualDaysOffset,
          })
        ) {
          await withTimeout(
            new Promise<void>((resolve) => process.stdout.once("drain", resolve)),
            1500,
            "stdout.drain",
          ).catch(() => {});
        }
      } catch {
        // page mid-navigation or screenshot timeout — never starve inspect_dom!
      }
      lastFrame = Date.now();
    }

    await delay(40);
  }

  try {
    await pages[0].context().tracing.stop({ path: traceFile });
    send({ trace: (await readFile(traceFile)).toString("base64") });
  } catch {
    // ignore trace errors on abrupt stop
  }
  for (const ctx of contexts) {
    await ctx.close().catch(() => {});
  }
}

async function runSyntheticMode(browser: Awaited<ReturnType<typeof chromium.launch>>, traceFile: string) {
  const pages: Page[] = [];
  const labels = [
    "Inscription",
    "Confirmation",
    "Jour du match",
    "Saisie du score",
    "Validation",
    "Clôture",
  ];
  for (let i = 0; i < count; i++) {
    const context = await browser.newContext({
      viewport: i === 0 ? { width: 1440, height: 900 } : { width: 390, height: 844 },
      serviceWorkers: "block",
    });
    await context.route("**/*", (route) =>
      route.fulfill({
        contentType: "text/html; charset=utf-8",
        body: `<!doctype html><html lang="fr"><title>RedStage</title>
 <style>body{background:#f4f5f7;color:#14171d;font:clamp(16px,2.6vw,40px) system-ui;margin:0}header{background:#14171d;color:white;padding:1em}main{margin:6%;padding:6%;background:white;border:1px solid #e2e6ed;border-radius:12px}button{background:#0f766e;color:white;padding:1em;border:none;border-radius:6px;font:inherit}</style>
 <header>RedStage · Tournoi local</header><main><p>${i === 0 ? "Administration" : "Joueur " + i}</p><h1>Inscription</h1><p id="date"></p><button>Valider</button></main>
 <script>localStorage.actor='${i}';const phases=${JSON.stringify(labels)};let index=0;const render=()=>{document.querySelector('h1').textContent=phases[index]||'Terminé';document.querySelector('#date').textContent=new Date().toLocaleDateString('fr-FR')};document.querySelector('button').onclick=()=>{index++;render()};render()</script>`,
      }),
    );
    if (i === 0) await context.tracing.start({ snapshots: true, screenshots: true });
    const page = await context.newPage();
    await page.clock.install();
    await page.goto("http://127.0.0.1:44100/stage");
    pages.push(page);
  }
  const sessions = await Promise.all(pages.map((page) => page.context().newCDPSession(page)));
  let phase = 0;
  let next = Date.now() + 1600;
  let showing = -1;
  let lastFrame = 0;
  while (!stopped && phase < labels.length) {
    if (extraDays > 0) {
      await Promise.all(pages.map((p) => p.clock.fastForward(86_400_000)));
      extraDays--;
      await Promise.all(
        pages.map((p) =>
          p.evaluate(() => {
            document.querySelector("#date")!.textContent = new Date().toLocaleDateString("fr-FR");
          }),
        ),
      );
      send({ log: "Horloge navigateur +1 jour" });
    }
    if (showing !== selected || Date.now() - lastFrame >= 65) {
      showing = selected;
      const { data } = await sessions[showing].send("Page.captureScreenshot", {
        format: "jpeg",
        quality: 65,
      });
      if (!send({ frame: data, actor: showing, phase, paused })) {
        await new Promise((resolve) => process.stdout.once("drain", resolve));
      }
      lastFrame = Date.now();
    }
    if (single || (!paused && Date.now() >= next)) {
      if (phase === 1 && days) {
        await Promise.all(pages.map((p) => p.clock.fastForward(days * 86_400_000)));
      }
      await Promise.all(
        pages.map(async (page) => {
          const button = page.getByRole("button", { name: "Valider" });
          await button.click({ timeout: 2000 });
          const expected = labels[phase + 1] ?? "Terminé";
          await page.getByRole("heading", { name: expected, exact: true }).waitFor({ timeout: 2000 });
        }),
      );
      send({ log: labels[phase] + " · " + count + " navigateurs", phase: ++phase });
      single = false;
      next = Date.now() + 1600;
    }
    await delay(35);
  }
  if (!stopped) {
    const last = await sessions[selected].send("Page.captureScreenshot", {
      format: "jpeg",
      quality: 70,
    });
    send({ frame: last.data, actor: selected, phase, paused: false });
    await pages[0].context().tracing.stop({ path: traceFile });
    send({ trace: (await readFile(traceFile)).toString("base64") });
  }
}

const browser = await chromium.launch();
const folder = await mkdtemp(join(tmpdir(), "redstage-"));
const traceFile = join(folder, "stage.zip");
try {
  if (mode === "live") {
    await runLiveMode(browser, traceFile);
  } else {
    await runSyntheticMode(browser, traceFile);
  }
  send({ done: true, stopped });
} finally {
  inputs.close();
  await browser.close();
  await rm(folder, { recursive: true, force: true });
}
process.exitCode = 0;
process.stdin.unref();
