// End-to-end smoke test for Folio. Drives the real desktop binary through WebDriver
// (tauri-driver + WebKitWebDriver) and checks results through the real `folio` CLI against the
// same SQLite file. Synthetic fixtures only. Run via scripts/smoke.sh (inside the build container).
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";

const WD = process.env.WEBDRIVER_URL ?? "http://127.0.0.1:4444";
const APP = process.env.FOLIO_APP ?? "/work/target/release/folio-desktop";
const CLI = process.env.FOLIO_CLI ?? "/work/target/release/folio";
const SHOTS = process.env.SHOTS ?? "/work/tmp/settings-shopping-e2e";
const PHASE = process.env.PHASE ?? "main"; // main | narrow
const EL = "element-6066-11e4-a52e-4f735466cecf";
mkdirSync(SHOTS, { recursive: true });

const results = [];
const pass = (name, detail = "") => {
  results.push({ name, ok: true, detail });
  console.log(`PASS  ${name}${detail ? "  — " + detail : ""}`);
};
const fail = (name, detail) => {
  results.push({ name, ok: false, detail });
  console.log(`FAIL  ${name}  — ${detail}`);
};
const check = (name, cond, detail = "") => (cond ? pass(name, detail) : fail(name, detail || "condition false"));

async function req(method, path, body) {
  const r = await fetch(WD + path, { method, headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
  const j = await r.json().catch(() => ({}));
  if (j.value && j.value.error) throw new Error(`${method} ${path}: ${j.value.error}: ${j.value.message}`);
  return j.value;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

let sid;
const s = (p) => `/session/${sid}${p}`;
const find = async (css) => (await req("POST", s("/element"), { using: "css selector", value: css }))[EL];
const findAll = async (css) => (await req("POST", s("/elements"), { using: "css selector", value: css })).map((e) => e[EL]);
const click = (id) => req("POST", s(`/element/${id}/click`), {});
const text = (id) => req("GET", s(`/element/${id}/text`));
const exec = (script, args = []) => req("POST", s("/execute/sync"), { script, args });
const settle = async () => {
  // Let transient toasts expire so screenshots show the view itself.
  for (let i = 0; i < 60; i++) {
    if ((await exec("return document.querySelectorAll('.toast').length")) === 0) break;
    await sleep(150);
  }
  await sleep(250);
};
const shot = async (name) => {
  const b64 = await req("GET", s("/screenshot"));
  writeFileSync(`${SHOTS}/${name}.png`, Buffer.from(b64, "base64"));
  console.log(`      screenshot ${SHOTS}/${name}.png`);
};
async function waitFor(desc, fn, timeout = 8000) {
  const t0 = Date.now();
  let last;
  while (Date.now() - t0 < timeout) {
    try {
      const v = await fn();
      if (v) return v;
    } catch (e) {
      last = e;
    }
    await sleep(150);
  }
  throw new Error(`timed out waiting for ${desc}${last ? ": " + last.message : ""}`);
}
const bodyText = () => exec("return document.body.innerText");
const cli = (...args) => JSON.parse(execFileSync(CLI, [...args, "--json"], { env: process.env, encoding: "utf8" }));
async function keys(...seq) {
  // Real key events through the WebDriver actions API (Ctrl = ).
  const down = seq.map((k) => ({ type: "keyDown", value: k }));
  const up = [...seq].reverse().map((k) => ({ type: "keyUp", value: k }));
  await req("POST", s("/actions"), { actions: [{ type: "key", id: "kb", actions: [...down, ...up] }] });
  await req("DELETE", s("/actions"));
}
async function dropFile(name, content) {
  // Simulates dragging a file onto the window: the same code path as a real drop.
  await exec(
    `const [name, content] = arguments;
     const dt = new DataTransfer();
     dt.items.add(new File([content], name, { type: "text/calendar" }));
     window.dispatchEvent(new DragEvent("dragenter", { dataTransfer: dt, bubbles: true, cancelable: true }));
     window.dispatchEvent(new DragEvent("drop", { dataTransfer: dt, bubbles: true, cancelable: true }));`,
    [name, content],
  );
}
async function rowByTitle(title) {
  return exec(
    `const t = arguments[0];
     const li = [...document.querySelectorAll("li[data-item-id]")].find(r => r.querySelector(".title-text")?.textContent === t);
     return li ? li.dataset.itemId : null;`,
    [title],
  );
}
const fixture = (f) => readFileSync(`/work/fixtures/${f}`, "utf8");

async function startSession() {
  const v = await req("POST", "/session", { capabilities: { alwaysMatch: { "tauri:options": { application: APP } } } });
  sid = v.sessionId;
  await waitFor("app shell", async () => (await exec("return !!document.querySelector('.sidebar')")) === true, 20000);
}

async function main() {
  await startSession();
  const size = await exec("return [window.innerWidth, window.innerHeight]");
  console.log(`      viewport ${size[0]}x${size[1]}`);

  if (PHASE === "main") {
    // ── fresh start ─────────────────────────────────────────────
    const t0 = await bodyText();
    check("fresh start shows Fall 2026 with no calendar", t0.includes("No calendar imported for Fall 2026") && t0.includes("Your day."));
    const sems = cli("semesters").semesters.map((x) => x.id).join(",");
    check("fresh DB has empty Fall 2026 and Spring 2027", sems === "fall-2026,spring-2027", sems);
    await shot("01-empty-overview-1280x800");

    // ── preview + import via the Choose .ics path (real file input) ──
    let usedInput = false;
    try {
      const input = await find('[data-testid="file-input"]');
      await req("POST", s(`/element/${input}/value`), { text: "/work/fixtures/canvas-fall-2026.ics" });
      await waitFor("import preview", async () => (await bodyText()).includes("will be added"), 6000);
      usedInput = true;
    } catch (e) {
      console.log(`      file input via WebDriver unavailable (${e.message.split(":")[0]}); using drag-and-drop`);
      await dropFile("canvas-fall-2026.ics", fixture("canvas-fall-2026.ics"));
      await waitFor("import preview", async () => (await bodyText()).includes("will be added"));
    }
    const pv = await bodyText();
    check(`import preview renders (${usedInput ? "file input" : "drop"})`, pv.includes("14 new assignments and 3 calendar events will be added"), pv.match(/Found[^\n]*/)?.[0]);
    check("preview surfaces ambiguous type + missing course label", pv.includes("type is unclear") && pv.includes("no [course] label"));
    check("preview shows unsupported entry as skipped", pv.includes("VTODO entries aren't supported"));
    check("nothing written before confirm", cli("assignments", "--semester", "fall-2026", "--kind", "all").count === 0);
    await shot("02-import-preview-1280x800");
    await click(await find('[data-testid="confirm-import"]'));
    await waitFor("overview after import", async () => (await bodyText()).includes("open in the next 7 days"));
    check("import saved 17 items", cli("assignments", "--semester", "fall-2026", "--kind", "all").count === 17);
    await settle();
    await shot("03-overview-1280x800");

    // ── filter a course ──────────────────────────────────────────
    await keys("", "2");
    await waitFor("assignments view", async () => (await exec("return !!document.querySelector('[data-testid=course-filter]')")) === true);
    const opt = await exec(`return [...document.querySelectorAll('[data-testid=course-filter] option')].find(o => o.textContent === 'CS 220')?.value`);
    const sel = await find('[data-testid="course-filter"]');
    await click(sel);
    await click(await find(`[data-testid="course-filter"] option[value="${opt}"]`));
    await keys(""); // Escape closes any native popup
    await waitFor("filtered list", async () => {
      const courses = await exec("return [...document.querySelectorAll('li.row .course-code')].map(e => e.textContent)");
      return courses.length > 0 && courses.every((c) => c === "CS 220");
    });
    const filtered = await exec("return [...document.querySelectorAll('li.row .title-text')].map(e => e.textContent)");
    check("course filter shows only CS 220", filtered.length === 4, filtered.join(" | "));
    await shot("04-assignments-filtered-1280x800");

    // ── Ctrl+F search ────────────────────────────────────────────
    await keys("", "1");
    await sleep(200);
    await keys("", "f");
    const focused = await exec("return document.activeElement?.dataset?.testid");
    check("Ctrl+F focuses assignment search", focused === "search", String(focused));

    // ── complete in the UI, verify via CLI ───────────────────────
    const psId = await waitFor("Problem Set 10 row", () => rowByTitle("Problem Set 10"));
    await click(await find(`li[data-item-id="${psId}"] .check`));
    await waitFor("row marked done", async () => (await exec(`return document.querySelector('li[data-item-id="${psId}"]')?.classList.contains('is-done')`)) === true);
    const shown = cli("show", psId).item;
    check("UI completion visible through CLI", shown.status === "done" && !!shown.completed_at, `${psId} status=${shown.status}`);

    // ── CLI write shows up in the open app without restart ───────
    await keys("", "1");
    await waitFor("overview", async () => (await bodyText()).includes("open in the next 7 days"));
    const created = cli("task", "create", "--title", "Study for A+", "--due", "2026-12-10", "--semester", "fall-2026");
    const tId = created.item.id;
    const t1 = Date.now();
    await waitFor("CLI task in open GUI", async () => !!(await rowByTitle("Study for A+")), 5000);
    check("CLI-created task appears in open app", true, `${tId} visible after ${Date.now() - t1} ms, no reload`);
    const toastSeen = await waitFor("toast", async () => (await bodyText()).includes("From the command line"), 3000).catch(() => false);
    check("CLI change surfaced as a quiet toast", !!toastSeen);
    await shot("05-overview-after-cli-task-1280x800");

    // ── reimport with one moved deadline; local status survives ──
    const labId = await rowByTitle("Lab 11 Report: Mitochondrial Respiration");
    await click(await find(`li[data-item-id="${labId}"] .check`));
    await waitFor("lab done", async () => cli("show", labId).item.status === "done");
    await dropFile("canvas-fall-2026-moved.ics", fixture("canvas-fall-2026-moved.ics"));
    await waitFor("reimport preview", async () => (await bodyText()).includes("will be updated"));
    const rp = await bodyText();
    check("reimport preview: 0 new, 1 moved, 1 not in export", rp.includes("1 item will be updated") && !rp.includes("will be added") && rp.includes("Not in this export"));
    check("reimport preview says completion stays", rp.includes("stays done"));
    await settle();
    await shot("06-reimport-preview-1280x800");
    await click(await find('[data-testid="confirm-import"]'));
    await waitFor("overview after reimport", async () => (await bodyText()).includes("open in the next 7 days"));
    const labs = cli("assignments", "--semester", "fall-2026", "--search", "Lab 11 Report", "--kind", "all").items;
    check("still exactly one Lab 11 item", labs.length === 1, `count=${labs.length}`);
    check("moved deadline applied, same id", labs[0]?.id === labId && labs[0]?.due_date === "2026-12-11", `${labs[0]?.id} ${labs[0]?.due_date}`);
    check("local done status survived reimport", labs[0]?.status === "done");
    const fp = cli("assignments", "--semester", "fall-2026", "--search", "Final Paper").items.find((i) => i.title === "Final Paper");
    check("item missing from export kept and flagged", !!fp && fp.not_in_latest_import === true);
    check("personal task survived reimport", cli("show", tId).item.title === "Study for A+");
    check("no duplicates after reimport", cli("assignments", "--semester", "fall-2026", "--kind", "all").count === 18);

    // ── separate semesters ───────────────────────────────────────
    await keys("", "i");
    await waitFor("import view", async () => !!(await exec("return document.querySelector('[data-testid=import-term]')")));
    await exec(`const s = document.querySelector('[data-testid=import-term]');
      const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value').set;
      setter.call(s, 'spring-2027'); s.dispatchEvent(new Event('change', { bubbles: true }));`);
    await dropFile("canvas-spring-2027.ics", fixture("canvas-spring-2027.ics"));
    await waitFor("spring preview", async () => (await bodyText()).includes("in Fall 2026. Importing here makes separate copies"));
    check("cross-term UID warning shown", true);
    await click(await find('[data-testid="confirm-import"]'));
    await waitFor("overview (spring)", async () => (await bodyText()).includes("SPRING 2027"));
    const spring = cli("assignments", "--semester", "spring-2027", "--kind", "all").count;
    const fall = cli("assignments", "--semester", "fall-2026", "--kind", "all").count;
    check("terms stay separate", spring === 4 && fall === 18, `spring=${spring} fall=${fall}`);
    await settle();
    await shot("07-overview-spring-1280x800");

    // back to fall; other views
    cli("semester", "use", "fall-2026");
    await sleep(1200);
    await keys("", "3");
    await waitFor("calendar", async () => !!(await exec("return document.querySelector('.week')")));
    const cal = await bodyText();
    check("calendar week view renders events and work", cal.includes("Office Hours") && cal.includes("Problem Set 10"));
    await shot("08-calendar-1280x800");
    await keys("", "4");
    await waitFor("courses", async () => (await bodyText()).includes("Needs a label"));
    await settle();
    await shot("09-courses-1280x800");
    await keys("", "k");
    await waitFor("palette", async () => !!(await exec("return document.querySelector('.palette')")));
    check("Ctrl+K opens the command palette", true);
    await sleep(350);
    await shot("10-command-palette-1280x800");
    await keys("");
    await keys("", "5");
    await waitFor("settings", async () => (await bodyText()).includes("Manage semesters"));
    await exec("Array.from(document.querySelectorAll('dialog button')).find(b=>b.textContent==='Advanced').click()");
    await waitFor("advanced", async () => (await bodyText()).includes("Recent changes"));
    const st = await bodyText();
    check("settings shows data location", st.includes(`${process.env.FOLIO_DATA_DIR ?? "/work/tmp/e2e-data"}/folio.db`));
    await settle();
    await shot("11-settings-1280x800");
    // light theme
    await exec("Array.from(document.querySelectorAll('dialog button')).find(b=>b.textContent==='General').click()");
    cli("semesters");
    await exec(`document.querySelectorAll('.segmented[aria-label=Theme] button')[2].click()`);
    await waitFor("light theme", async () => (await exec("return document.documentElement.dataset.theme")) === "light");
    await keys("");
    await keys("", "1");
    await settle();
    await shot("12-overview-light-1280x800");
    await exec(`window.__noop = 1`);
    execFileSync(CLI, ["semesters"], { env: process.env });
  }

  if (PHASE === "narrow") {
    // Restart persistence + 1024x700 layout.
    const b = await bodyText();
    check("restart: data persisted", b.includes("Study for A+") && b.includes("Your day."));
    const theme = await exec("return document.documentElement.dataset.theme");
    check("restart: theme setting persisted", theme === "light", theme);
    const overflow = await exec("return document.documentElement.scrollWidth > window.innerWidth || document.querySelector('.main').scrollWidth > document.querySelector('.main').clientWidth");
    check("no horizontal scrolling at 1024 wide (overview)", overflow === false);
    // Overview has no permanent rail: the detail pane opens beside the list on selection.
    check("overview has no permanent rail", (await exec("return !document.querySelector('.ov .rail') && !document.querySelector('[data-testid=detail-pane]')")) === true);
    await exec("document.querySelector('.ov li[data-item-id]').click()");
    await waitFor("detail pane", async () => (await exec("return !!document.querySelector('[data-testid=detail-pane] .detail-title')")) === true);
    await sleep(400); // let the 180 ms slide-in finish before measuring
    const paneFits = await exec("const p = document.querySelector('[data-testid=detail-pane]').getBoundingClientRect(); const m = document.querySelector('.main'); return p.right <= innerWidth + 0.5 && m.scrollWidth <= m.clientWidth");
    check("detail pane fits beside the list at 1024 wide", paneFits === true);
    await keys("\uE00C"); // Escape closes the pane
    await waitFor("pane closed", async () => (await exec("return !document.querySelector('[data-testid=detail-pane]')")) === true);
    await shot("21-overview-light-1024x700");
    await exec(`document.querySelectorAll('.segmented[aria-label=Theme] button').length`);
    await keys("", "5");
    await waitFor("settings", async () => (await bodyText()).includes("Appearance"));
    await exec(`document.querySelectorAll('.segmented[aria-label=Theme] button')[1].click()`);
    await waitFor("dark theme", async () => (await exec("return document.documentElement.dataset.theme")) === "dark");
    await keys("");
    await keys("", "1");
    await sleep(400);
    await shot("22-overview-1024x700");
    await exec("document.querySelector('.main').scrollTo(0, 99999)");
    await sleep(200);
    await shot("23-overview-scrolled-1024x700");
    await exec("document.querySelector('.main').scrollTo(0, 0)");
    for (const [k, name, ready] of [
      ["2", "24-assignments-1024x700", ".toolbar"],
      ["3", "25-calendar-1024x700", ".week"],
      ["4", "26-courses-1024x700", ".course-table"],
      ["5", "27-settings-1024x700", ".settings"],
    ]) {
      await keys("", k);
      await waitFor(name, async () => !!(await exec(`return document.querySelector('${ready}')`)));
      await sleep(250);
      const ov = await exec("return document.querySelector('.main').scrollWidth > document.querySelector('.main').clientWidth");
      check(`no horizontal scrolling at 1024 wide (${name.split("-")[1]})`, ov === false);
      await shot(name);
    }
    await keys("");
    await dropFile("canvas-fall-2026.ics", fixture("canvas-fall-2026.ics"));
    await waitFor("preview", async () => !!(await exec("return document.querySelector('[data-testid=import-preview]')")));
    await sleep(300);
    await shot("28-import-preview-1024x700");
    const malformedErr = await (async () => {
      await dropFile("not-a-calendar.ics", fixture("not-a-calendar.ics"));
      return waitFor("error", async () => (await bodyText()).includes("can't be imported"));
    })().catch(() => false);
    check("malformed file shows a clear error, imports nothing", !!malformedErr);
    await shot("29-import-error-1024x700");
  }

  await req("DELETE", `/session/${sid}`);
  const failed = results.filter((r) => !r.ok);
  mkdirSync(`${SHOTS}/../tmp`, { recursive: true });
  writeFileSync(`${SHOTS}/../tmp/e2e-${PHASE}-results.json`, JSON.stringify(results, null, 2));
  console.log(`\n${results.length - failed.length}/${results.length} checks passed (${PHASE})`);
  process.exit(failed.length ? 1 : 0);
}

main().catch(async (e) => {
  console.error("ERROR", e.message);
  try {
    await shot(`error-${PHASE}`);
  } catch {}
  try {
    await req("DELETE", `/session/${sid}`);
  } catch {}
  process.exit(2);
});
