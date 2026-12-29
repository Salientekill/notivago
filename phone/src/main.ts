import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { el, icon, setText, svg } from "../../src/dom";
import { formatPercent, formatRemaining, formatTemp, heatLevel, withTemp } from "../../src/format";
import { type Ask, type Busy, formatAge, isIphone, mark, readOpened } from "./logic";
import { type Word, isPortuguese, t, tName } from "./words";

const ANSWER_MS = 20_000;
const CPU_LIMIT_C = 95; // same limits as the laptop
const GPU_LIMIT_C = 85;

interface Keep {
  on: boolean;
  remaining: number | null;
}
interface State {
  computer: string | null;
  metrics: { cpu_percent: number | null; zone_c: number | null; gpu_percent: number | null; gpu_c: number | null; battery_percent: number | null; on_ac: boolean; disk_c?: number | null; battery_c?: number | null };
  screen: Keep;
  lid: Keep;
  lid_closed: boolean | null;
  top: Busy[];
}
interface Happening {
  at: number;
  kind: string;
  reason: string | null;
}
interface View {
  paired: boolean;
  confirmed: boolean;
  connected: boolean;
  state: State | null;
  state_at: number;
  history: Happening[];
  servers: string[];
}
type News = { tell: "updated" | "unpaired" } | { tell: "alert"; event: Happening } | { tell: "answer"; re: string; error: string | null };

const IPHONE = isIphone(navigator.userAgent);
const app = document.querySelector("#app")!;
document.documentElement.lang = isPortuguese() ? "pt-BR" : "en";

function button(word: Word, action: () => void, className = ""): HTMLButtonElement {
  const b = el("button", { type: "button", className }, t(word));
  b.addEventListener("click", action);
  return b;
}

// --- asking the laptop --------------------------------------------------

const pending = new Map<string, (error: string | null) => void>();
const early = new Map<string, string | null>(); // answers that beat us to it
let message: { text: string; bad: boolean } | null = null;
let latest = 0; // only the newest request may change the message

function say(text: string | null, bad = false): void {
  message = text ? { text, bad } : null;
  drawMessage();
}

/** Sends a request and waits for the laptop's own answer. */
async function ask(command: Ask): Promise<boolean> {
  // Refreshing by itself is not news while something else is going on.
  const mine = ++latest;
  const tell = (text: string | null, bad = false) => mine === latest && say(text, bad);
  tell(t("asking"));
  try {
    const id = await invoke<string>("ask", { command });
    const error = await new Promise<string | null>((resolve, reject) => {
      if (early.has(id)) return resolve(early.get(id)!);
      const timer = setTimeout(() => {
        pending.delete(id);
        reject("noAnswer");
      }, ANSWER_MS);
      pending.set(id, (e) => {
        clearTimeout(timer);
        resolve(e);
      });
    });
    if (error) {
      tell(t(error === "process changed" || error === "cannot open process" ? "changed" : "failed"), true);
      return false;
    }
    tell(command.do === "status" ? null : t("done"));
    return true;
  } catch (e) {
    tell(t(e === "noAnswer" || e === "offline" ? e : "somethingWrong"), true);
    return false;
  }
}

// --- confirming ---------------------------------------------------------

function confirm(title: Word, text: Word, action: Word, detail = ""): Promise<boolean> {
  return new Promise((resolve) => {
    const cancel = button("cancel", () => dialog.close());
    cancel.autofocus = true;
    const yes = button(action, () => dialog.close("yes"), "danger");
    const dialog = el("dialog", {}, el("h2", { id: "ask" }, t(title)), ...(detail ? [el("p", {}, detail)] : []), el("p", { className: "detail" }, t(text)), el("div", { className: "actions" }, cancel, yes));
    dialog.setAttribute("aria-labelledby", "ask");
    dialog.addEventListener("close", () => {
      dialog.remove();
      resolve(dialog.returnValue === "yes");
    });
    document.body.append(dialog);
    dialog.showModal();
  });
}

async function end(program: Busy): Promise<void> {
  if (await confirm("endTitle", "endText", "end", `${program.name} (${mark(program)})`)) await ask({ do: "end", pid: program.pid, start_time: program.start_time });
}
async function suspend(): Promise<void> {
  if (await confirm("suspendTitle", "suspendText", "suspend")) await ask({ do: "suspend" });
}

// --- screens ------------------------------------------------------------

const messageLine = el("p", { className: "message", hidden: true });
messageLine.setAttribute("role", "status");
function drawMessage(): void {
  messageLine.hidden = !message;
  messageLine.classList.toggle("error", !!message?.bad);
  setText(messageLine, message?.text ?? "");
}

const logo = () => el("img", { className: "logo", src: "/logo.png", alt: "" });

async function pair(code: string): Promise<void> {
  say(null);
  try {
    await invoke("pair", { code });
  } catch (e) {
    say(t(e === "bad_code" || e === "offline" ? e : "somethingWrong"), true);
  }
  await refresh();
}

async function scan(): Promise<void> {
  const scanner = await import("@tauri-apps/plugin-barcode-scanner");
  let allowed = await scanner.checkPermissions();
  if (allowed !== "granted") allowed = await scanner.requestPermissions();
  if (allowed !== "granted") return say(t("noCamera"), true);
  // The camera shows behind the page, which turns transparent.
  const stop = () => history.back();
  const view = el("div", { className: "scanner" }, el("p", {}, t("aim")), el("div", { className: "frame" }), button("cancel", stop));
  document.body.append(view);
  document.documentElement.classList.add("scanning");
  history.pushState("scanning", ""); // so that Back cancels instead of leaving
  let cancelled = false;
  const onBack = () => {
    cancelled = true;
    void scanner.cancel();
  };
  window.addEventListener("popstate", onBack, { once: true });
  try {
    const found = await Promise.race([
      scanner.scan({ windowed: true, formats: [scanner.Format.QRCode] }),
      new Promise<null>((resolve) => window.addEventListener("popstate", () => resolve(null), { once: true })),
    ]);
    if (found) await pair(found.content);
  } catch (e) {
    if (!cancelled) throw e;
  } finally {
    window.removeEventListener("popstate", onBack);
    if (!cancelled) history.back();
    document.documentElement.classList.remove("scanning");
    view.remove();
  }
}

function welcome(): Node[] {
  const code = el("input", { type: "text", autocomplete: "off", spellcheck: false });
  code.setAttribute("aria-label", t("pasteLabel"));
  const form = el("form", { className: "paste", hidden: true }, code, el("button", { type: "submit" }, t("use")));
  form.addEventListener("submit", (e) => {
    e.preventDefault();
    void pair(code.value);
  });
  const paste = button("paste", () => {
    form.hidden = false;
    paste.hidden = true;
    code.focus();
  }, "link");
  return [
    el("section", { className: "welcome" }, logo(), el("h1", {}, t("connectTitle")), el("p", { className: "detail" }, t("connectText")), button("scan", () => void scan().catch((e) => { console.error(e); say(t("noCamera"), true); }), "primary"), paste, form),
  ];
}

function waiting(): Node[] {
  return [el("section", { className: "welcome" }, logo(), el("h1", {}, t("waiting")), el("p", { className: "detail" }, t("waitingText")), button("startOver", () => void invoke("forget").then(refresh)))];
}

function gauge(name: string, percent: number | null, c: number | null, limit: number, approx: boolean): Node {
  const arc = svg("circle", { cx: 32, cy: 32, r: 27, pathLength: 100, class: "arc" });
  arc.style.strokeDashoffset = String(100 - Math.round(percent ?? 0));
  const node = el(
    "div",
    { className: "card gauge" },
    el("div", { className: "ring" }, svg("svg", { viewBox: "0 0 64 64", "aria-hidden": "true" }, svg("circle", { cx: 32, cy: 32, r: 27 }), arc), el("strong", {}, formatPercent(percent))),
    el("div", {}, el("span", { className: "label" }, name), el("span", { className: "temp" }, formatTemp(c, approx))),
  );
  node.dataset.heat = heatLevel(c, limit);
  return node;
}

const DURATIONS = [["OneHour", "1h", "oneHour"], ["TwoHours", "2h", "twoHours"], ["UntilOff", "∞", "untilOff"]] as const;

function mode(word: Word, symbol: "screen" | "lid", state: Keep, name: "set_screen" | "set_lid"): Node {
  const status = !state.on ? t("off") : state.remaining === null ? t("untilOff") : `${t("timeLeft")} ${formatRemaining(state.remaining)}`;
  const buttons = DURATIONS.map(([keep, text, label]) => {
    const b = el("button", { type: "button" }, text);
    b.setAttribute("aria-label", `${t(word)}: ${t(label)}`);
    b.setAttribute("aria-pressed", String(state.on && state.remaining === null && keep === "UntilOff"));
    b.addEventListener("click", () => void ask({ do: name, keep }));
    return b;
  });
  const toggle = el("input", { type: "checkbox", className: "switch", checked: state.on });
  toggle.setAttribute("role", "switch");
  toggle.addEventListener("change", () => {
    const keep = toggle.checked ? "UntilOff" : null;
    toggle.checked = state.on; // moves only when the laptop confirms
    void ask({ do: name, keep });
  });
  return el(
    "div",
    { className: `card mode${state.on ? " on" : ""}` },
    el("label", {}, el("span", { className: "badge" }, icon(symbol)), el("span", { className: "text" }, el("b", {}, t(word)), el("span", { className: "detail" }, status)), toggle),
    el("div", { className: "segments" }, ...buttons),
  );
}

const clock = new Intl.DateTimeFormat(navigator.language, { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit" });
const describe = (e: Happening) => [tName(e.kind), tName(e.reason)].filter(Boolean).join(", ");

function home(view: View): Node[] {
  const s = view.state;
  const age = formatAge(Date.now() - view.state_at);
  const fresh = age ? (isPortuguese() ? `${t("updated")} ${age}` : `${t("updated")} ${age} ago`) : t("updatedNow");
  const dot = el("i", { className: view.connected ? "dot on" : "dot" });
  const update = el("button", { type: "button", className: "round" }, svg("svg", { viewBox: "0 0 24 24", class: "icon", "aria-hidden": "true" }, svg("path", { d: "M20 11a8 8 0 1 0-2.3 6M20 5v6h-6" })));
  update.setAttribute("aria-label", t("refresh"));
  update.addEventListener("click", () => void ask({ do: "status" }));
  const top = [el("header", {}, logo(), el("div", { className: "text" }, el("h1", {}, s?.computer ?? "Notivago"), el("span", { className: "detail" }, dot, view.state_at ? fresh : "")), update)];
  if (!s) return top;
  const m = s.metrics;
  const facts = [
    withTemp(`${t("battery")} ${formatPercent(m.battery_percent)}, ${t(m.on_ac ? "pluggedIn" : "onBattery")}`, m.battery_c),
    ...(m.disk_c == null ? [] : [`${t("disk")} ${formatTemp(m.disk_c, false)}`]),
    ...(s.lid_closed === null ? [] : [t(s.lid_closed ? "lidClosed" : "lidOpen")]),
  ];
  const programs = s.top.filter((p) => p.cpu >= 0.5).map((p) => {
    const row = el("li", {}, el("span", { className: "text" }, el("span", { className: "name" }, p.name), el("code", {}, mark(p))), el("span", { className: "detail" }, formatPercent(p.cpu)));
    if (!p.protected) {
      const b = button("end", () => void end(p));
      b.setAttribute("aria-label", `${t("end")} ${p.name} ${mark(p)}`);
      row.append(b);
    }
    return row;
  });
  const events = [...view.history].reverse().slice(0, 20).map((e) => el("li", {}, el("span", { className: "name" }, describe(e)), el("span", { className: "detail" }, clock.format(e.at))));
  return [
    ...top,
    el("section", { className: "gauges" }, gauge("CPU", m.cpu_percent, m.zone_c, CPU_LIMIT_C, true), gauge("GPU", m.gpu_percent, m.gpu_c, GPU_LIMIT_C, false)),
    el("p", { className: "facts" }, ...facts.flatMap((fact, i) => [i ? " · " : "", el("span", {}, fact)])),
    mode("keepScreen", "screen", s.screen, "set_screen"),
    mode("keepLid", "lid", s.lid, "set_lid"),
    ...(programs.length ? [el("section", { className: "card" }, el("h2", {}, t("busiest")), el("ul", {}, ...programs))] : []),
    button("suspend", () => void suspend(), "wide"),
    el("section", { className: "card" }, el("h2", {}, t("history")), events.length ? el("ul", {}, ...events) : el("p", { className: "detail" }, t("noHistory"))),
    IPHONE ? el("section", { className: "card" }, el("h2", {}, t("iphoneAlerts")), el("p", { className: "detail" }, t("iphoneAlertsText"))) : el("section", { className: "card" }, el("h2", {}, t("reliable")), el("p", { className: "detail" }, t("reliableText")), el("div", { className: "pair" }, button("allowBattery", () => void invoke("open_settings", { which: "battery" })), button("allowAutostart", () => void invoke("open_settings", { which: "autostart" })))),
    button("disconnect", () => void confirm("disconnectTitle", "disconnectText", "disconnect").then((yes) => {
      if (yes) void invoke("forget").then(refresh);
    }), "link"),
  ];
}

let shown = "";
async function refresh(): Promise<View | null> {
  const view = await invoke<View | null>("view");
  if (!view) return null;
  // The minute is part of it, so that the age stays right.
  const key = JSON.stringify([view, Math.floor(Date.now() / 60_000)]);
  if (key !== shown) {
    shown = key;
    const parts = !view.paired ? welcome() : !view.confirmed ? waiting() : home(view);
    app.replaceChildren(parts[0], messageLine, ...parts.slice(1));
  }
  return view;
}

/** A notification button leads here: ask first, act later. */
async function openAsked(): Promise<void> {
  const text = await invoke<string | null>("take_opened");
  const view = await refresh();
  const asked = readOpened(text, view?.state?.top ?? []);
  if (asked?.kind === "suspend") await suspend();
  else if (asked) await end(asked.program);
  else if (text?.startsWith("end:")) say(t("changed"), true);
}

async function wake(): Promise<void> {
  if (document.hidden) return;
  const view = await refresh();
  if (view?.confirmed) void ask({ do: "status" });
  await openAsked();
}

void listen<News>("news", ({ payload }) => {
  if (payload.tell === "answer") {
    const waitingFor = pending.get(payload.re);
    pending.delete(payload.re);
    if (waitingFor) waitingFor(payload.error);
    else early.set(payload.re, payload.error);
  }
  // Android has notifications for this.
  if (IPHONE && payload.tell === "alert") {
    latest++;
    say(`${describe(payload.event)} · ${clock.format(payload.event.at)}`, true);
  }
  void refresh();
});
void listen("opened", () => void openAsked());
document.addEventListener("visibilitychange", async () => {
  if (IPHONE && !document.hidden) await invoke("reconnect");
  await wake();
});
setInterval(() => !document.hidden && void refresh(), 30_000);
void wake();
