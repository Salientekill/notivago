import * as api from "./api";
import { el, icon, setText, svg } from "./dom";
import { formatPercent, formatRemaining, formatTemp, formatUsage, heatLevel } from "./format";
import { type Key, type Language, pickLanguage, setLanguage, t } from "./i18n";
import { settingsDialog } from "./settings";
import { type PortGroup, filterGroups, groupPorts } from "./ports";

const REFRESH_MS = 2000;
const LANGUAGE_KEY = "language";
const CPU_LIMIT_C = 95; // same limits as session.rs
const GPU_LIMIT_C = 85;
const LOW_BATTERY = 20;

let language: Language = pickLanguage(localStorage.getItem(LANGUAGE_KEY), navigator.language);
let update: (state: api.AppState) => void = () => {};
let updatePorts: (ports: api.PortEntry[]) => void = () => {};
let showError: (key: Key | null) => void = () => {};

async function refresh(): Promise<void> {
  if (document.hidden) return;
  // Independent: a problem listing ports must not freeze the rest.
  await Promise.all([
    api.getState().then((state) => update(state)).catch(console.error),
    api.listPorts().then((ports) => updatePorts(ports)).catch(console.error),
  ]);
}

/** Runs a command, then shows what really happened instead of assuming. */
async function run(action: Promise<void>, failure: Key): Promise<void> {
  showError(null);
  try {
    await action;
  } catch (e) {
    console.error(e);
    // A refused mode already explains itself in the notice.
    const explained = failure === "failed" && (await api.getState()).notice;
    if (!explained) showError(failure);
  }
  await refresh();
}

/** Ring with the usage inside and the temperature beside it. */
function gauge(label: Key, limit: number, approx: boolean) {
  const arc = svg("circle", { cx: 32, cy: 32, r: 27, pathLength: 100, class: "arc" });
  const value = el("strong");
  const temp = el("span", { className: "temp" });
  if (approx) temp.title = t("approximate");
  const node = el(
    "div",
    { className: "card gauge" },
    el("div", { className: "ring" }, svg("svg", { viewBox: "0 0 64 64", "aria-hidden": "true" }, svg("circle", { cx: 32, cy: 32, r: 27 }), arc), value),
    el("div", {}, el("span", { className: "label" }, t(label)), temp),
  );
  return {
    node,
    set(percent: number | null, c: number | null) {
      setText(value, formatPercent(percent));
      setText(temp, formatTemp(c, approx));
      node.dataset.heat = heatLevel(c, limit);
      arc.style.strokeDashoffset = String(100 - Math.round(percent ?? 0));
    },
  };
}

function meter(label: Key) {
  const value = el("strong");
  const fill = el("i");
  const detail = el("span", { className: "detail" });
  const temp = el("span", { className: "temp", hidden: true });
  const node = el("div", { className: "card meter" }, el("span", { className: "label" }, t(label)), value, el("span", { className: "bar" }, fill), temp, detail);
  return {
    node,
    set(percent: number | null, text: string, c: number | null = null, low = false) {
      setText(value, formatPercent(percent));
      setText(detail, text);
      temp.hidden = c === null; // most batteries do not tell
      setText(temp, formatTemp(c, false));
      fill.style.scale = `${(percent ?? 0) / 100} 1`;
      node.classList.toggle("low", low);
    },
  };
}

const DURATIONS: [api.KeepFor, string, Key][] = [
  ["OneHour", "1h", "oneHour"],
  ["TwoHours", "2h", "twoHours"],
  ["UntilOff", "∞", "untilOff"],
];
const chosen: Record<string, api.KeepFor> = {};

/** The switch uses the last duration; a duration button also turns it on. */
function modeCard(label: Key, hint: Key, symbol: "screen" | "lid", apply: (keep: api.KeepFor | null) => Promise<void>) {
  const toggle = el("input", { type: "checkbox", className: "switch" });
  toggle.setAttribute("role", "switch");
  const status = el("span", { className: "detail" }, t(hint));
  const send = (keep: api.KeepFor | null) => {
    if (keep) chosen[label] = keep;
    void run(apply(keep), "failed");
  };
  const buttons = DURATIONS.map(([keep, text, name]) => {
    const button = el("button", { type: "button", title: t(name) }, text);
    button.setAttribute("aria-label", `${t(label)}: ${t(name)}`);
    button.addEventListener("click", () => send(keep));
    return button;
  });
  toggle.addEventListener("change", () => send(toggle.checked ? (chosen[label] ?? "OneHour") : null));
  const segments = el("div", { className: "segments" }, ...buttons);
  segments.setAttribute("role", "group");
  segments.setAttribute("aria-label", t("duration"));
  const node = el(
    "div",
    { className: "card mode" },
    el("label", {}, el("span", { className: "badge" }, icon(symbol)), el("span", { className: "text" }, el("b", {}, t(label)), status), toggle),
    segments,
  );
  return {
    node,
    set(state: api.Keep) {
      toggle.checked = state.on;
      node.classList.toggle("on", state.on);
      const active = !state.on ? null : state.remaining === null ? "UntilOff" : (chosen[label] ?? null);
      buttons.forEach((b, i) => b.setAttribute("aria-pressed", String(DURATIONS[i][0] === active)));
      const left = state.remaining === null ? t("untilOff") : `${t("timeLeft")} ${formatRemaining(state.remaining)}`;
      setText(status, state.on ? left : t(hint));
    },
  };
}

function render(): void {
  setLanguage(language);
  document.documentElement.lang = language === "pt" ? "pt-BR" : "en";

  const cpu = gauge("cpu", CPU_LIMIT_C, true);
  const gpu = gauge("gpu", GPU_LIMIT_C, false);
  const ram = meter("ram");
  const disk = meter("disk");
  const battery = meter("battery");
  const screen = modeCard("keepScreen", "keepScreenHint", "screen", api.setScreen);
  const lid = modeCard("keepLid", "keepLidHint", "lid", api.setLid);
  const lidWarning = el("p", { className: "hint warn", hidden: true }, t("lidWarning"));
  const heatWarning = el("p", { className: "hint warn", hidden: true }, t("noHeatGuard"));
  const lidUnknown = el("p", { className: "hint warn", hidden: true }, t("lidUnknown"));

  const noticeText = el("span");
  const noticeClose = el("button", { type: "button", className: "plain" }, icon("close"));
  noticeClose.setAttribute("aria-label", t("dismiss"));
  noticeClose.addEventListener("click", () => void run(api.dismissNotice(), "failed"));
  const notice = el("div", { className: "card notice", hidden: true }, noticeText, noticeClose);
  notice.setAttribute("role", "status");

  const error = el("p", { className: "hint error", hidden: true });
  error.setAttribute("role", "alert");
  showError = (key) => {
    error.hidden = key === null;
    setText(error, key ? t(key) : "");
  };

  let target: PortGroup | null = null;
  const dialogProcess = el("p", { className: "process" });
  const cancel = el("button", { type: "button", autofocus: true }, t("cancel"));
  const confirm = el("button", { type: "button", className: "danger" }, t("end"));
  const dialog = el(
    "dialog",
    {},
    el("h2", { id: "confirm-title" }, t("confirmTitle")),
    dialogProcess,
    el("p", { className: "detail" }, t("confirmText")),
    el("div", { className: "actions" }, cancel, confirm),
  );
  dialog.setAttribute("aria-labelledby", "confirm-title");
  cancel.addEventListener("click", () => dialog.close());
  confirm.addEventListener("click", () => {
    dialog.close();
    if (target) void run(api.killProcess(target.pid, target.start_time), "killFailed");
  });

  const own = el("ul");
  const system = el("ul");
  const systemSummary = el("summary");
  const systemBox = el("details", {}, systemSummary, system);
  const empty = el("p", { className: "detail" });
  const search = el("input", { type: "search", placeholder: t("searchPorts") });
  search.setAttribute("aria-label", t("searchPorts"));

  const portRow = (g: PortGroup) => {
    const list = g.ports.map((p) => `:${p}`).join("  ");
    const row = el(
      "li",
      {},
      el("span", { className: "text" }, el("span", { className: "name", title: `PID ${g.pid}` }, g.name), el("code", { title: list }, list)),
    );
    if (!g.protected) {
      const end = el("button", { type: "button", className: "end" }, t("end"));
      end.setAttribute("aria-label", `${t("end")} ${g.name} ${list}`);
      end.addEventListener("click", () => {
        target = g;
        setText(dialogProcess, `${g.name} · PID ${g.pid} · ${list}`);
        dialog.showModal();
      });
      row.append(end);
    }
    return row;
  };

  let groups: PortGroup[] = [];
  let shown = "";
  const showPorts = () => {
    const visible = filterGroups(groups, search.value);
    const key = JSON.stringify(visible);
    if (key !== shown) {
      shown = key; // rebuilding only on change keeps keyboard focus in place
      const others = visible.filter((g) => g.protected);
      own.replaceChildren(...visible.filter((g) => !g.protected).map(portRow));
      system.replaceChildren(...others.map(portRow));
      setText(systemSummary, `${t("systemPorts")} (${others.length})`);
      systemBox.hidden = others.length === 0;
    }
    empty.hidden = own.childElementCount > 0 || (search.value !== "" && !systemBox.hidden);
    setText(empty, t(search.value ? "noMatch" : "noPorts"));
  };
  search.addEventListener("input", showPorts);
  updatePorts = (ports) => {
    groups = groupPorts(ports);
    showPorts();
  };

  const share = (used: number | null, total: number | null) => (used !== null && total ? (used / total) * 100 : null);
  update = ({ metrics: m, ...state }) => {
    cpu.set(m.cpu_percent, m.zone_c);
    gpu.set(m.gpu_percent, m.gpu_c);
    ram.set(share(m.ram_used, m.ram_total), formatUsage(m.ram_used, m.ram_total));
    disk.set(share(m.disk_used, m.disk_total), formatUsage(m.disk_used, m.disk_total), m.disk_c);
    const low = m.battery_percent !== null && m.battery_percent <= LOW_BATTERY && !m.on_ac;
    battery.set(m.battery_percent, t(m.on_ac ? "pluggedIn" : "onBattery"), m.battery_c, low);
    screen.set(state.screen);
    lid.set(state.lid);
    document.body.classList.toggle("awake", state.screen.on || state.lid.on);
    lidWarning.hidden = !state.lid.on;
    heatWarning.hidden = !state.lid.on || state.heat_guard;
    lidUnknown.hidden = !state.lid.on || state.lid_known;
    notice.hidden = state.notice === null;
    setText(noticeText, state.notice ? t(state.notice) : "");
  };

  const switchLanguage = el("button", { type: "button", className: "language", title: t("switchLanguage") }, language.toUpperCase());
  switchLanguage.setAttribute("aria-label", t("switchLanguage"));
  switchLanguage.addEventListener("click", () => {
    language = language === "pt" ? "en" : "pt";
    localStorage.setItem(LANGUAGE_KEY, language);
    render();
    void refresh();
  });

  const settings = settingsDialog();
  const openSettings = el("button", { type: "button", className: "language", title: t("settings") }, icon("settings"));
  openSettings.setAttribute("aria-label", t("settings"));
  openSettings.addEventListener("click", () => settings.open());

  document.querySelector("#app")!.replaceChildren(
    el("header", {}, el("img", { className: "logo", src: "/logo.png", alt: "" }), el("h1", {}, "Notivago"), openSettings, switchLanguage),
    notice,
    error,
    el("section", { className: "gauges" }, cpu.node, gpu.node),
    el("section", { className: "meters" }, ram.node, disk.node, battery.node),
    el("section", { className: "modes" }, screen.node, lid.node, lidWarning, heatWarning, lidUnknown),
    el("section", { className: "ports" }, el("h2", {}, t("ports")), el("label", { className: "search" }, icon("search"), search), empty, own, systemBox),
    dialog,
    settings.node,
  );
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !document.querySelector("dialog[open]")) void api.hidePanel();
});
document.addEventListener("visibilitychange", () => void refresh());
window.addEventListener("focus", () => void refresh());

render();
void refresh();
setInterval(() => void refresh(), REFRESH_MS);
