import { chromium, type Page } from "playwright";
import { createInterface } from "node:readline";
import { mkdtemp, readFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

const count = Number(process.argv[2]);
const days = Number(process.argv[3]);
if (
  !Number.isInteger(count) ||
  count < 2 ||
  count > 5 ||
  !Number.isInteger(days) ||
  days < 0 ||
  days > 30
)
  throw Error("Plan invalide");
const send = (data: object) =>
  process.stdout.write(JSON.stringify(data) + "\n");
const inputs = createInterface({ input: process.stdin });
let paused = false,
  stopped = false,
  single = false,
  selected = 0,
  extraDays = 0;
inputs.on("close", () => {
  stopped = true;
});
inputs.on("line", (line) => {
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
      if (/^actor [0-4]$/.test(line))
        selected = Math.min(count - 1, Number(line.slice(-1)));
  }
});
const browser = await chromium.launch();
const folder = await mkdtemp(join(tmpdir(), "redstage-"));
const pages: Page[] = [];
const labels = [
  "Inscription",
  "Confirmation",
  "Jour du match",
  "Saisie du score",
  "Validation",
  "Clôture",
];
const traceFile = join(folder, "stage.zip");
try {
  for (let i = 0; i < count; i++) {
    const context = await browser.newContext({
      viewport:
        i === 0 ? { width: 1440, height: 900 } : { width: 390, height: 844 },
      serviceWorkers: "block",
    });
    // This synthetic page is served entirely in memory. No external traffic enters the trace.
    await context.route("**/*", (route) =>
      route.fulfill({
        contentType: "text/html; charset=utf-8",
        body: `<!doctype html><html lang="fr"><title>RedStage</title>
 <style>body{background:#f4f5f7;color:#14171d;font:clamp(16px,2.6vw,40px) system-ui;margin:0}header{background:#14171d;color:white;padding:1em}main{margin:6%;padding:6%;background:white;border:1px solid #e2e6ed;border-radius:12px}button{background:#0f766e;color:white;padding:1em;border:none;border-radius:6px;font:inherit}</style>
 <header>RedStage · Tournoi local</header><main><p>${i === 0 ? "Administration" : "Joueur " + i}</p><h1>Inscription</h1><p id="date"></p><button>Valider</button></main>
 <script>localStorage.actor='${i}';const phases=${JSON.stringify(labels)};let index=0;const render=()=>{document.querySelector('h1').textContent=phases[index]||'Terminé';document.querySelector('#date').textContent=new Date().toLocaleDateString('fr-FR')};document.querySelector('button').onclick=()=>{index++;render()};render()</script>`,
      }),
    );
    if (i === 0)
      await context.tracing.start({ snapshots: true, screenshots: true });
    const page = await context.newPage();
    await page.clock.install();
    await page.goto("http://127.0.0.1:44100/stage");
    pages.push(page);
  }
  for (const [index, page] of pages.entries()) {
    if ((await page.evaluate(() => localStorage.actor)) !== String(index))
      throw Error("Isolation");
  }
  const sessions = await Promise.all(
    pages.map((page) => page.context().newCDPSession(page)),
  );
  let phase = 0;
  let next = Date.now() + 1600;
  let showing = -1;
  let lastFrame = 0;
  while (!stopped && phase < labels.length) {
    if (extraDays > 0) {
      await Promise.all(pages.map((p) => p.clock.fastForward(86400000)));
      extraDays--;
      await Promise.all(
        pages.map((p) =>
          p.evaluate(
            () =>
              (document.querySelector("#date")!.textContent =
                new Date().toLocaleDateString("fr-FR")),
          ),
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
      if (!send({ frame: data, actor: showing, phase, paused }))
        await new Promise((resolve) => process.stdout.once("drain", resolve));
      lastFrame = Date.now();
    }
    if (single || (!paused && Date.now() >= next)) {
      if (phase === 1 && days)
        await Promise.all(
          pages.map((p) => p.clock.fastForward(days * 86400000)),
        );
      await Promise.all(
        pages.map(async (page) => {
          const button = page.getByRole("button", { name: "Valider" });
          if (!(await button.count())) {
            const snapshot = await page.locator("body").ariaSnapshot();
            if (!snapshot.includes('button "Confirmer"'))
              throw Error("Action absente");
            await page
              .getByRole("button", { name: "Confirmer", exact: true })
              .click({ timeout: 2000 });
          } else await button.click({ timeout: 2000 });
          const expected = labels[phase + 1] ?? "Terminé";
          await page
            .getByRole("heading", { name: expected, exact: true })
            .waitFor({ timeout: 2000 });
        }),
      );
      send({
        log: labels[phase] + " · " + count + " navigateurs",
        phase: ++phase,
      });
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
  send({ done: true, stopped });
} finally {
  inputs.close();
  await browser.close();
  await rm(folder, { recursive: true, force: true });
}
process.exitCode = 0;
process.stdin.unref();
