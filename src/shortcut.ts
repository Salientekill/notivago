import type { Key } from "./i18n";

export type Pressed = Pick<KeyboardEvent, "key" | "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "getModifierState">;

const ALONE = /^(Control|Alt|AltGraph|Shift|Meta|OS)$/;
/** Keys that are the same on every keyboard. Punctuation changes place. */
const SAME = /^(Key[A-Z]|Digit\d|F\d{1,2}|Space|Arrow(Up|Down|Left|Right)|Home|End|PageUp|PageDown|Insert)$/;
const NAMES: Record<string, string> = { Control: "Ctrl", Super: "Win", ArrowUp: "↑", ArrowDown: "↓", ArrowLeft: "←", ArrowRight: "→" };

/** What the user pressed, or null while it is not a whole combination yet. */
export function read(e: Pressed): { keys: string } | { problem: Key } | null {
  if (ALONE.test(e.key)) return null;
  // AltGr writes characters such as "/" and "@": taking them would break typing.
  // Windows reports it as Ctrl+Alt, and the character gives it away.
  if (e.getModifierState("AltGraph") || (e.ctrlKey && e.altKey && /^[^a-z0-9 ]$/iu.test(e.key))) return { problem: "shortcutTypes" };
  const held = [e.ctrlKey && "Control", e.altKey && "Alt", e.shiftKey && "Shift", e.metaKey && "Super"].filter((name) => name !== false);
  if (held.length < 2) return { problem: "shortcutTwo" };
  const key = /^[a-z]$/i.test(e.key) ? `Key${e.key.toUpperCase()}` : e.code;
  return SAME.test(key) ? { keys: [...held, key].join("+") } : { problem: "shortcutKey" };
}

export function label(keys: string): string {
  return keys.split("+").map((key) => NAMES[key] ?? key.replace(/^(Key|Digit)/, "")).join(" + ");
}
