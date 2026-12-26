import * as api from "./api";
import { el, icon, setText } from "./dom";
import { type Key, t, tError } from "./i18n";
import { label, read } from "./shortcut";

/** The line of the settings where the user presses the keys they want. */
export function shortcutRow() {
  const keys = el("button", { type: "button", className: "keys" });
  const remove = el("button", { type: "button", className: "plain", title: t("shortcutRemove") }, icon("close"));
  remove.setAttribute("aria-label", t("shortcutRemove"));
  const problem = el("p", { className: "hint warn", hidden: true });
  problem.setAttribute("role", "alert");
  const text = el("span", { className: "text" }, el("b", {}, t("shortcut")), el("span", { className: "detail" }, t("shortcutHint")));
  const node = el("div", { className: "card shortcut", hidden: true }, el("div", { className: "row" }, text, keys, remove), problem);

  let current: api.Settings["shortcut"] = null;
  let listening = false;
  /** Two of Ctrl, Alt, Shift and Win went down, and no other key came. */
  let waiting = false;

  const tell = (name: Key | null) => {
    problem.hidden = name === null;
    if (name) setText(problem, t(name));
  };
  const draw = () => {
    const chosen = current?.keys ?? null;
    setText(keys, listening ? t("shortcutPress") : chosen ? label(chosen) : t("shortcutChoose"));
    keys.title = chosen ? t("shortcutChange") : "";
    keys.classList.toggle("listening", listening);
    remove.hidden = listening || chosen === null;
  };
  const listen = (on: boolean) => {
    if (listening === on) return;
    listening = on;
    waiting = false;
    draw();
    void api.chooseShortcut(on).catch(console.error);
  };
  const save = async (chosen: string | null) => {
    listening = false; // saving already ends the choice on the other side
    tell(null);
    try {
      await api.setShortcut(chosen);
      if (current) current = { keys: chosen, working: true };
    } catch (e) {
      problem.hidden = false;
      setText(problem, tError(e));
    }
    draw();
  };

  keys.addEventListener("click", () => {
    tell(null);
    listen(!listening);
  });
  keys.addEventListener("blur", () => listen(false));
  keys.addEventListener("keydown", (e) => {
    if (!listening || (e.key === "Tab" && !e.ctrlKey && !e.altKey)) return;
    e.preventDefault();
    e.stopPropagation(); // Esc gives up on the keys, not on the settings
    if (e.key === "Escape") {
      tell(null);
      return listen(false);
    }
    if (e.repeat) return;
    const pressed = read(e);
    waiting = pressed === null && [e.ctrlKey, e.altKey, e.shiftKey, e.metaKey].filter(Boolean).length > 1;
    if (pressed === null) return;
    if ("keys" in pressed) void save(pressed.keys);
    else tell(pressed.problem);
  });
  keys.addEventListener("keyup", (e) => {
    if (!listening) return;
    e.preventDefault(); // Space and Enter would click the button
    // Keys that belong to another program never reach the page.
    if (waiting) tell("shortcutMissed");
    waiting = false;
  });
  remove.addEventListener("click", () => void save(null));

  return {
    node,
    stop: () => {
      listen(false);
      tell(null);
    },
    show(state: api.Settings["shortcut"]) {
      node.hidden = state === null;
      const lost = state !== null && state.keys !== null && !state.working;
      if (lost && !listening && problem.hidden) tell("shortcutTaken");
      current = state;
      draw();
    },
  };
}
