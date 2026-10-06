// UI 기계 검증 드라이버(계획 2026-09-14-ui-verify-ego-browser Phase 2).
//
// 실행:
//   node tools/ui-verify/driver.mjs [--only s1,s4] [--update-baseline] [--strict-baseline]
//   ego-browser nodejs tools/ui-verify/driver.mjs   (인자는 UI_VERIFY_ARGS 환경변수로)
//
// 시나리오마다 앱(--ui-test)을 새로 스폰한다(Global Constraint 3 — 멱등·완전
// 격리). 결과: report/results.json + report/index.html(불변식 표·스크린샷)
// + exit code(실패 1, 드라이버 오류 2).

import { spawn } from "node:child_process";
import { writeFileSync, mkdirSync, existsSync, readFileSync, copyFileSync, mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { diffPng } from "./lib/png.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const argv = [...process.argv.slice(2), ...(process.env.UI_VERIFY_ARGS || "").split(" ").filter(Boolean)];
const flag = (f) => argv.includes(f);
const opt = (f) => (argv.includes(f) ? argv[argv.indexOf(f) + 1] : null);
const port = Number(opt("--port")) || 8765;
const only = opt("--only")?.split(",") ?? null;
const BIN = process.env.UI_VERIFY_BIN || `${process.env.HOME}/.cargo-target/debug/calendar`;
const OUT = process.env.UI_VERIFY_OUT || join(HERE, "report");
const BASELINE = join(HERE, "baseline");
const DIFF_RATIO = 0.01; // 변경 픽셀 1% 초과 = 베이스라인 이탈 플래그

const SCENARIOS = ["s1", "s2", "s3", "s4", "s5", "s6", "s7", "s8", "s9", "s10", "s11", "s12", "s13", "s14", "s15", "s16", "s17", "s18", "s19", "s20", "s21", "s22", "s23", "s24", "s25", "s26", "s27", "s28", "s29", "s30", "s31", "s32", "s33", "s34", "s35", "s36", "s37", "s38", "s39", "s40", "s41", "s42", "s43", "s44", "s45", "s46", "s47", "s48", "s49", "s50", "s51", "s52", "s53", "s54", "s55", "s56"];
const results = [];
let app = null;

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function api(path, body) {
  const res = await fetch(`http://127.0.0.1:${port}${path}`, body !== undefined
    ? { method: "POST", body: JSON.stringify(body) }
    : {});
  const type = res.headers.get("content-type") || "";
  if (type.includes("json")) return res.json();
  return { _binary: true, status: res.status, bytes: Buffer.from(await res.arrayBuffer()) };
}

async function evalJs(js) {
  const r = await api("/eval", { js });
  if (r.error) throw new Error(`eval 실패: ${r.error}`);
  return r.result;
}

async function waitBridge(timeoutMs = 25000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    try {
      if ((await api("/ping")).ok) return;
    } catch {}
    await sleep(250);
  }
  throw new Error("브리지 기동 대기 시간 초과");
}

async function waitHydrated(timeoutMs = 10000) {
  const start = Date.now();
  while (Date.now() - start < timeoutMs) {
    const st = await api("/state");
    if (st.settings) return st;
    await sleep(200);
  }
  throw new Error("settings 하이드레이트 대기 시간 초과");
}

async function stopApp() {
  if (!app) return;
  const p = app;
  app = null;
  p.kill();
  await new Promise((r) => { p.once("exit", r); setTimeout(r, 3000); });
  // 포트 해제 대기.
  for (let i = 0; i < 20; i++) {
    try { await api("/ping"); await sleep(150); } catch { return; }
  }
}

async function startApp({ dataDir = null, fixture = null } = {}) {
  await stopApp();
  const args = ["--ui-test", "--port", String(port)];
  if (dataDir) args.push("--data-dir", dataDir);
  if (fixture) args.push("--fixture", fixture);
  // 계정 연동 검증 — Google endpoint를 로컬 모의 서버로(uitest 빌드만 존중).
  const env = { ...process.env, CALENDAR_GOOGLE_BASE: process.env.CALENDAR_GOOGLE_BASE || "http://127.0.0.1:8790" };
  app = spawn(BIN, args, { stdio: ["ignore", "ignore", "inherit"], env });
  app.once("exit", (code) => { if (app) console.error(`앱 비정상 종료 code=${code}`); });
  await waitBridge();
  const r = await waitHydrated();
  // 기존 시나리오는 "빈 칸 한 번 클릭 = 새 일정"을 전제로 쓰였다 — 앱 기본값은
  // 더블클릭(newEventOn=double)이므로 검증 세션만 클릭 모드로 맞춘다.
  // 기본값 자체는 keepNewEventDefault 시나리오(s40)가 검증한다.
  if (!keepNewEventDefault) {
    await api("/dispatch", { cmd: "update_setting", key: "newEventOn", value: "single" });
  }
  return r;
}
let keepNewEventDefault = false;

/** 시나리오 컨텍스트 — 시나리오 모듈이 쓰는 도구 전부. */
function makeCtx(id) {
  const ctx = {
    id, api, evalJs, sleep, startApp, stopApp,
    state: () => api("/state"),
    assert(name, ok, detail = "") {
      results.push({ scenario: id, name, ok: !!ok, detail: String(detail) });
      console.log(`${ok ? "PASS" : "FAIL"} [${id}] ${name}${detail ? " — " + detail : ""}`);
    },
    async key(k, ctrl = false) {
      const r = await api("/key", { key: k, ctrl });
      if (r.error) throw new Error(`/key 실패: ${r.error}`);
      await sleep(250);
    },
    async click(sel) {
      const r = await api("/click", { sel });
      await sleep(250);
      return r.clicked?.found === true;
    },
    async clickText(text, scope = "button") {
      const found = await evalJs(`(() => { const b = Array.from(document.querySelectorAll(${JSON.stringify(scope)})).find(x => x.textContent.trim() === ${JSON.stringify(text)}); if (b) b.click(); return !!b; })()`);
      await sleep(300);
      return found;
    },
    /** 앵커를 target(YYYY-MM-DD)로 — 일 뷰 ←/→ 반복 후 원 뷰 복귀. */
    async gotoDate(target, viewKey = "m") {
      await ctx.key("d");
      const st = await api("/state");
      const diff = Math.round((Date.parse(target) - Date.parse(st.anchor)) / 86400000);
      const k = diff < 0 ? "ArrowLeft" : "ArrowRight";
      for (let i = 0; i < Math.abs(diff); i++) await api("/key", { key: k, ctrl: false });
      await sleep(300);
      await ctx.key(viewKey);
      await sleep(300);
    },
    tempDir() { return mkdtempSync(join(tmpdir(), `ui-verify-${id}-`)); },
    /** 창 스크린샷 → report/<id>.png + 베이스라인 diff. */
    async shot(name = id) {
      const r = await api("/shot");
      if (!r._binary || !r.bytes?.length) {
        ctx.assert(`스크린샷(${name})`, false, "빈 PNG");
        return;
      }
      mkdirSync(OUT, { recursive: true });
      const file = join(OUT, `${name}.png`);
      writeFileSync(file, r.bytes);
      const base = join(BASELINE, `${name}.png`);
      const shotRec = { scenario: id, name, file: `${name}.png`, baseline: "none" };
      if (flag("--update-baseline") || !existsSync(base)) {
        mkdirSync(BASELINE, { recursive: true });
        copyFileSync(file, base);
        shotRec.baseline = "registered";
      } else {
        const d = diffPng(readFileSync(base), r.bytes);
        shotRec.baseline = d.sizeMismatch ? "size-mismatch" : d.ratio > DIFF_RATIO ? "drift" : "match";
        shotRec.ratio = d.ratio;
        const detail = d.sizeMismatch ? `크기 ${d.a}≠${d.b}` : `변경 ${(d.ratio * 100).toFixed(2)}%`;
        if (flag("--strict-baseline")) {
          ctx.assert(`베이스라인 일치(${name})`, shotRec.baseline === "match", detail);
        } else if (shotRec.baseline !== "match") {
          console.log(`WARN [${id}] 베이스라인 이탈(${name}) — ${detail}`);
        }
      }
      shots.push(shotRec);
    },
  };
  return ctx;
}

const shots = [];

function writeReport() {
  mkdirSync(OUT, { recursive: true });
  writeFileSync(join(OUT, "results.json"), JSON.stringify({ results, shots }, null, 2));
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" }[c]));
  const failed = results.filter((r) => !r.ok).length;
  const rows = results.map((r) =>
    `<tr class="${r.ok ? "ok" : "ng"}"><td>${esc(r.scenario)}</td><td>${r.ok ? "PASS" : "FAIL"}</td><td>${esc(r.name)}</td><td>${esc(r.detail)}</td></tr>`).join("\n");
  const imgs = shots.map((s) =>
    `<figure><img src="${esc(s.file)}" alt="${esc(s.scenario)} 스크린샷"><figcaption>${esc(s.name)} — 베이스라인: ${esc(s.baseline)}${s.ratio !== undefined ? ` (${(s.ratio * 100).toFixed(2)}%)` : ""}</figcaption></figure>`).join("\n");
  writeFileSync(join(OUT, "index.html"), `<!doctype html><html lang="ko"><meta charset="utf-8">
<title>UI 검증 리포트</title>
<style>body{font-family:-apple-system,sans-serif;margin:24px;color:#18181b}h1{font-size:20px}
table{border-collapse:collapse;width:100%;font-size:13px}td,th{border:1px solid #e4e4e7;padding:6px 8px;text-align:left}
tr.ng td{background:#fef2f2;color:#b91c1c}tr.ok td:nth-child(2){color:#15803d;font-weight:600}
figure{display:inline-block;margin:12px;width:46%}img{width:100%;border:1px solid #e4e4e7}figcaption{font-size:12px;color:#52525b}</style>
<h1>UI 검증 — ${results.length - failed}/${results.length} 통과 · ${new Date().toISOString()}</h1>
<table><thead><tr><th>시나리오</th><th>결과</th><th>불변식</th><th>상세</th></tr></thead><tbody>
${rows}</tbody></table><h2>스크린샷</h2>${imgs}</html>`);
  return failed;
}

async function main() {
  if (!existsSync(BIN)) throw new Error(`앱 바이너리 없음: ${BIN} — cargo build -p calendar --features uitest`);
  for (const id of SCENARIOS) {
    if (only && !only.includes(id)) continue;
    const mod = await import(`./scenarios/${id}.mjs`);
    console.log(`\n── ${id}: ${mod.title}`);
    const ctx = makeCtx(id);
    keepNewEventDefault = !!mod.keepNewEventDefault;
    try {
      // boot === null → 시나리오가 직접 startApp(재기동·data-dir 소유).
      if (mod.boot !== null) await startApp(mod.boot ?? {});
      await mod.run(ctx);
    } catch (e) {
      ctx.assert("시나리오 예외", false, e.message || e);
    } finally {
      await stopApp();
    }
  }
  const failed = writeReport();
  console.log(`\n결과: ${results.length - failed}/${results.length} 통과 → ${join(OUT, "index.html")}`);
  process.exit(failed ? 1 : 0);
}

process.on("SIGINT", () => { app?.kill(); process.exit(130); });
main().catch((e) => {
  console.error("드라이버 치명 오류:", e);
  app?.kill();
  process.exit(2);
});

