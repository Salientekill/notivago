import * as api from "./api";
import { el } from "./dom";
import { type Key, t, tError } from "./i18n";

const IDENTITY_COMMAND = "ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub";

/** Steps to choose the server. Calls `done` when one works or on giving up. */
export function serverSteps(done: () => void): HTMLElement {
  const box = el("div", { className: "steps" });
  const error = el("p", { className: "hint error", hidden: true });
  error.setAttribute("role", "alert");
  // Lives only while these steps are open.
  let login: api.ServerLogin = { host: "", port: 22, user: "root", password: "", key_file: "" };

  const show = (...children: (Node | string)[]) => {
    error.hidden = true;
    box.replaceChildren(...children, error);
    box.querySelector<HTMLElement>("input, button")?.focus();
  };
  const button = (key: Key, action: () => void, className = "") => {
    const b = el("button", { type: "button", className }, t(key));
    b.addEventListener("click", action);
    return b;
  };
  const actions = (...buttons: Node[]) => el("div", { className: "actions" }, ...buttons);
  const field = (key: Key, value: string, type = "text") => {
    const input = el("input", { type, value, autocomplete: "off", spellcheck: false });
    return { input, node: el("label", { className: "field" }, el("span", {}, t(key)), input) };
  };
  /** Runs one slow step; on trouble says why and stays where it was. */
  const attempt = async <T>(work: Promise<T>): Promise<T | undefined> => {
    const controls = [...box.querySelectorAll<HTMLInputElement | HTMLButtonElement>("input, button")];
    controls.forEach((c) => (c.disabled = true));
    error.className = "hint";
    error.textContent = t("working");
    error.hidden = false;
    try {
      return await work;
    } catch (e) {
      error.className = "hint error";
      error.textContent = tError(e);
      controls.forEach((c) => (c.disabled = false));
      return undefined;
    }
  };
  const finish = () => {
    login = { ...login, password: "", key_file: "" };
    done();
  };

  const choice = (title: Key, hint: Key, action: () => void) => {
    const b = el("button", { type: "button", className: "card choice" }, el("b", {}, t(title)), el("span", { className: "detail" }, t(hint)));
    b.addEventListener("click", action);
    return b;
  };
  const start = () =>
    show(
      el("b", {}, t("chooseServer")),
      el("p", { className: "detail" }, t("chooseServerHint")),
      choice("ownServer", "ownServerHint", askLogin),
      choice("publicServer", "publicServerHint", () => void attempt(api.setServer(null, false).then(() => true)).then((ok) => ok && finish())),
      actions(button("cancel", finish)),
    );

  const askLogin = () => {
    const host = field("address", login.host);
    host.input.placeholder = "ponte.exemplo.com";
    const user = field("user", login.user);
    const password = field("password", login.password, "password");
    const key = field("keyFile", login.key_file);
    key.input.placeholder = "C:\\Users\\…\\.ssh\\id_ed25519";
    const next = () => {
      const [name, port] = host.input.value.trim().split(":");
      login = { host: name, port: Number(port) || 22, user: user.input.value, password: password.input.value, key_file: key.input.value };
      void attempt(api.serverIdentity(login.host, login.port)).then((print) => print && confirm(print));
    };
    show(
      el("b", {}, t("ownServer")),
      host.node,
      el("div", { className: "pair" }, user.node, password.node),
      key.node,
      el("p", { className: "detail" }, t("notStored")),
      button("haveCode", askCode, "link"),
      actions(button("back", start), button("next", next, "primary")),
    );
  };

  const askCode = () => {
    const code = field("connectionCode", "", "password");
    const use = () => void attempt(api.setServer(code.input.value, false).then(() => true)).then((ok) => ok && finish());
    show(el("b", {}, t("ownServer")), code.node, actions(button("back", askLogin), button("useCode", use, "primary")));
  };

  const confirm = (print: string) => {
    const look = () => void attempt(api.serverRun(login, print, "check")).then((found) => found && review(print, found));
    show(
      el("b", {}, t("isThisYours")),
      el("code", { className: "print" }, print),
      el("p", { className: "detail" }, t("compareIdentity")),
      el("code", { className: "print" }, IDENTITY_COMMAND),
      actions(button("back", askLogin), button("itIsMine", look, "primary")),
    );
  };

  const review = (print: string, found: Record<string, string>) => {
    const install = () => void attempt(api.serverRun(login, print, "install")).then((ok) => ok && finish());
    show(
      el("b", {}, t("lookResult")),
      el("p", {}, found.system),
      el("p", { className: "detail" }, t(found.installed === "no" ? "willInstall" : "willUpdate")),
      ...(found.port_80 ? [el("p", { className: "detail" }, t("portUsed"))] : []),
      ...(found.address_points_here === "yes" ? [] : [el("p", { className: "hint warn" }, t("notPointing"))]),
      actions(button("back", askLogin), button("install", install, "primary")),
    );
  };

  start();
  return box;
}
