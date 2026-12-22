import { getCurrentWindow } from "@tauri-apps/api/window";
import * as api from "./api";
import { formatPercent, formatRemaining, formatTemp, formatUsage } from "./format";
import { type Key, type Language, pickLanguage, setLanguage, t } from "./i18n";

const REFRESH_MS = 2000;
const LANGUAGE_KEY = "language";

type Child = Node | string;

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  props: Partial<HTMLElementTagNameMap[K]> = {},
  ...children: Child[]
): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children); // strings become text nodes, never HTML
  return node;
}

let language: Language = pickLanguage(localStorage.getItem(LANGUAGE_KEY), navigator.language);
let update: (state: api.AppState) => void = () => {};
let updatePorts: (ports: api.PortEntry[]) => void = () => {};
let showError: (key: Key | null) => void = () => {};

async function refresh(): Promise<void> {
  if (document.hidden) return;
  try {
    const [state, ports] = await Promise.all([api.getState(), api.listPorts()]);
    update(state);
    updatePorts(ports);
  } catch (e) {
    console.error(e);
  }
}

/** Runs a command, then shows what really happened instead of assuming. */
async function run(action: Promise<void>, failure: Key): Promise<void> {
  showError(null);
  try {
    await action;
  } catch (e) {
    console.error(e);
    const state = await api.getState();
    if (!state.notice) showError(failure);
  }
  await refresh();
}

function statTile(label: Key) {
  const value = el("strong");
  const detail = el("span", { className: "detail" });
  return { node: el("div", { className: "tile" }, el("span", { className: "label" }, t(label)), value, detail), value, detail };
}

function modeRow(label: Key, apply: (keep: api.KeepFor | null) => Promise<void>) {
  const toggle = el("input", { type: "checkbox", className: "switch" });
  toggle.setAttribute("role", "switch");
  const select = el(
    "select",
    {},
    el("option", { value: "OneHour" }, t("oneHour")),
    el("option", { value: "TwoHours" }, t("twoHours")),
    el("option", { value: "UntilOff" }, t("untilOff")),
  );
  select.setAttribute("aria-label", `${t("duration")}: ${t(label)}`);
  const remaining = el("span", { className: "detail" });
  const send = () => run(apply(toggle.checked ? (select.value as api.KeepFor) : null), "failed");
  toggle.addEventListener("change", send);
  select.addEventListener("change", () => {
    if (toggle.checked) void send();
  });
  return {
    node: el("div", { className: "mode" }, el("label", {}, toggle, el("span", {}, t(label))), remaining, select),
    set(keep: api.Keep) {
      toggle.checked = keep.on;
      remaining.textContent = formatRemaining(keep.remaining);
    },
  };
}

function render(): void {
  setLanguage(language);
  document.documentElement.lang = language === "pt" ? "pt-BR" : "en";

  const cpu = statTile("cpu");
  const gpu = statTile("gpu");
  const ram = statTile("ram");
  const disk = statTile("disk");
  const battery = statTile("battery");
  cpu.detail.title = t("approximate");

  const screen = modeRow("keepScreen", api.setScreen);
  const lid = modeRow("keepLid", api.setLid);
  const lidWarning = el("p", { className: "hint warn", hidden: true }, t("lidWarning"));
  const heatWarning = el("p", { className: "hint warn", hidden: true }, t("noHeatGuard"));

  const noticeText = el("span");
  const noticeClose = el("button", { type: "button", className: "icon" }, "✕");
  noticeClose.setAttribute("aria-label", t("dismiss"));
  const notice = el("div", { className: "notice", hidden: true }, noticeText, noticeClose);
  notice.setAttribute("role", "status");
  noticeClose.addEventListener("click", () => void run(api.dismissNotice(), "failed"));

  const error = el("p", { className: "hint error", hidden: true });
  error.setAttribute("role", "alert");
  showError = (key) => {
    error.hidden = !key;
    error.textContent = key ? t(key) : "";
  };

  let target: api.PortEntry | null = null;
  const dialogProcess = el("p", { className: "process" });
  const cancel = el("button", { type: "button", autofocus: true }, t("cancel"));
  const confirm = el("button", { type: "button", className: "danger" }, t("end"));
  const dialog = el(
    "dialog",
    {},
    el("h2", {}, t("confirmTitle")),
    dialogProcess,
    el("p", { className: "detail" }, t("confirmText")),
    el("div", { className: "actions" }, cancel, confirm),
  );
  cancel.addEventListener("click", () => dialog.close());
  confirm.addEventListener("click", () => {
    dialog.close();
    if (target) void run(api.killProcess(target.pid, target.start_time), "killFailed");
  });

  const own = el("ul");
  const system = el("ul");
  const systemSummary = el("summary");
  const systemBox = el("details", {}, systemSummary, system);
  const noPorts = el("p", { className: "detail" }, t("noPorts"));

  const portRow = (p: api.PortEntry) => {
    const row = el("li", {}, el("code", {}, `:${p.port}`), el("span", { className: "name", title: `PID ${p.pid}` }, p.name));
    if (!p.protected) {
      const end = el("button", { type: "button" }, t("end"));
      end.setAttribute("aria-label", `${t("end")} ${p.name} :${p.port}`);
      end.addEventListener("click", () => {
        target = p;
        dialogProcess.textContent = `${p.name} · PID ${p.pid} · :${p.port}`;
        dialog.showModal();
      });
      row.append(end);
    }
    return row;
  };

  let shown = "";
  updatePorts = (ports) => {
    const key = JSON.stringify(ports);
    if (key === shown) return; // keeps keyboard focus where it is
    shown = key;
    const mine = ports.filter((p) => !p.protected);
    const others = ports.filter((p) => p.protected);
    own.replaceChildren(...mine.map(portRow));
    system.replaceChildren(...others.map(portRow));
    systemSummary.textContent = `${t("systemPorts")} (${others.length})`;
    systemBox.hidden = others.length === 0;
    noPorts.hidden = mine.length > 0;
  };

  update = ({ metrics: m, ...state }) => {
    cpu.value.textContent = formatPercent(m.cpu_percent);
    cpu.detail.textContent = formatTemp(m.zone_c, true);
    gpu.value.textContent = formatPercent(m.gpu_percent);
    gpu.detail.textContent = formatTemp(m.gpu_c, false);
    const share = (used: number | null, total: number | null) => (used !== null && total ? (used / total) * 100 : null);
    ram.value.textContent = formatPercent(share(m.ram_used, m.ram_total));
    ram.detail.textContent = formatUsage(m.ram_used, m.ram_total);
    disk.value.textContent = formatPercent(share(m.disk_used, m.disk_total));
    disk.detail.textContent = formatUsage(m.disk_used, m.disk_total);
    battery.value.textContent = formatPercent(m.battery_percent);
    battery.detail.textContent = t(m.on_ac ? "pluggedIn" : "onBattery");
    screen.set(state.screen);
    lid.set(state.lid);
    lidWarning.hidden = !state.lid.on;
    heatWarning.hidden = !state.lid.on || state.heat_guard;
    notice.hidden = state.notice === null;
    noticeText.textContent = state.notice ? t(state.notice) : "";
  };

  const languageSelect = el(
    "select",
    { className: "language" },
    el("option", { value: "pt" }, "Português"),
    el("option", { value: "en" }, "English"),
  );
  languageSelect.value = language;
  languageSelect.setAttribute("aria-label", t("language"));
  languageSelect.addEventListener("change", () => {
    language = languageSelect.value as Language;
    localStorage.setItem(LANGUAGE_KEY, language);
    render();
    void refresh();
  });

  document.querySelector("#app")!.replaceChildren(
    el("header", {}, el("h1", {}, "Notivago"), languageSelect),
    notice,
    error,
    el("section", { className: "tiles" }, cpu.node, gpu.node, ram.node, disk.node, battery.node),
    el("section", { className: "modes" }, screen.node, lid.node, lidWarning, heatWarning),
    el("section", { className: "ports" }, el("h2", {}, t("ports")), noPorts, own, systemBox),
    dialog,
  );
}

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape" && !document.querySelector("dialog[open]")) void getCurrentWindow().hide();
});
document.addEventListener("visibilitychange", () => void refresh());
window.addEventListener("focus", () => void refresh());

render();
void refresh();
setInterval(() => void refresh(), REFRESH_MS);
