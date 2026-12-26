import * as api from "./api";
import { el, icon, setText, svg } from "./dom";
import { formatRemaining } from "./format";
import { t } from "./i18n";
import { serverSteps } from "./server";
import { shortcutRow } from "./shortcut-row";

const REFRESH_MS = 1000;

/** The settings window: start with the computer, the shortcut and the phone. */
export function settingsDialog() {
  const autostart = el("input", { type: "checkbox", className: "switch" });
  autostart.setAttribute("role", "switch");
  const shortcut = shortcutRow();
  const phone = el("div", { className: "phone" });
  const error = el("p", { className: "hint error", hidden: true }, t("failed"));
  error.setAttribute("role", "alert");
  const close = el("button", { type: "button", className: "plain" }, icon("close"));
  close.setAttribute("aria-label", t("close"));
  const title = el("h2", { id: "settings-title" }, t("settings"));
  const node = el(
    "dialog",
    { className: "settings" },
    el("header", {}, title, close),
    el("label", { className: "card row" }, el("span", { className: "text" }, el("b", {}, t("autostart")), el("span", { className: "detail" }, t("autostartHint"))), autostart),
    shortcut.node,
    phone,
    error,
  );
  node.setAttribute("aria-labelledby", "settings-title");

  let code: api.PairingCode | null = null;
  let choosing = false;
  let shown = "";
  let timer = 0;
  const left = el("span", { className: "detail" });

  const attempt = async (action: () => Promise<unknown>) => {
    error.hidden = true;
    try {
      await action();
    } catch (e) {
      console.error(e);
      error.hidden = false;
    }
    await refresh();
  };
  const button = (text: string, action: () => Promise<unknown>, className = "") => {
    const b = el("button", { type: "button", className }, text);
    b.addEventListener("click", () => void attempt(action));
    return b;
  };
  const stop = async () => {
    code = null;
    await api.unpair();
  };

  const choose = async () => {
    choosing = true;
    await api.pinPanel(true);
  };
  const draw = (state: string, name: string | null, servers: string[]) => {
    if (state === "choosing") {
      return [
        serverSteps(() => {
          choosing = false;
          void api.pinPanel(false).catch(console.error);
          void refresh().catch(console.error);
        }),
      ];
    }
    const via = el("p", { className: "detail" }, `${t("via")} ${servers.join(", ")}`);
    if (state === "paired") {
      return [el("div", { className: "row" }, el("span", { className: "badge" }, icon("phone")), el("span", { className: "text" }, el("b", {}, name ?? ""), el("span", { className: "detail" }, t("connected"))), button(t("disconnect"), stop)), via];
    }
    if (state === "pairing" && code) {
      const box = svg("svg", { viewBox: `-3 -3 ${code.size + 6} ${code.size + 6}`, class: "qr", role: "img", "aria-label": "QR code" }, svg("path", { d: code.path }));
      const { text } = code;
      const copy = button(t("copyCode"), async () => {
        await navigator.clipboard.writeText(text);
        setText(copy, t("copied"));
      });
      return [el("p", {}, t("scan")), box, left, el("div", { className: "actions" }, copy, button(t("cancel"), stop))];
    }
    const intro = [el("b", {}, t("phone")), el("p", { className: "detail" }, t("phoneOff"))];
    if (servers.length === 0) return [...intro, button(t("connectPhone"), choose, "primary")];
    return [...intro, button(t("connectPhone"), async () => (code = await api.startPairing()), "primary"), via, button(t("changeServer"), choose, "link")];
  };

  async function refresh(): Promise<void> {
    const s = await api.getSettings();
    autostart.checked = s.autostart;
    shortcut.show(s.shortcut);
    const { paired, pairing, servers } = s.phone;
    if (pairing === null) code = null;
    const state = choosing ? "choosing" : paired !== null ? "paired" : pairing !== null && code ? "pairing" : "off";
    setText(left, `${t("codeExpires")} ${formatRemaining(pairing)}`);
    const key = `${state} ${paired} ${code?.path.length} ${servers}`;
    if (key !== shown) {
      shown = key;
      phone.replaceChildren(...draw(state, paired, servers));
    }
  }

  autostart.addEventListener("change", () => void attempt(() => api.setAutostart(autostart.checked)));
  close.addEventListener("click", () => node.close());
  node.addEventListener("close", () => {
    clearInterval(timer);
    shortcut.stop();
    if (choosing) void api.pinPanel(false).catch(console.error);
    choosing = false;
    shown = "";
    if (code) void stop(); // a code nobody is looking at should not stay valid
  });
  return {
    node,
    open() {
      node.showModal();
      void refresh().catch(console.error);
      timer = window.setInterval(() => void refresh().catch(console.error), REFRESH_MS);
    },
  };
}
