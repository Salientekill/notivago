import { expect, test } from "vitest";
import { type Pressed, label, read } from "./shortcut";

const press = (key: string, code: string, held: string): Pressed => ({
  key,
  code,
  ctrlKey: held.includes("c"),
  altKey: held.includes("a"),
  shiftKey: held.includes("s"),
  metaKey: held.includes("w"),
  getModifierState: (name) => name === "AltGraph" && held.includes("g"),
});

test("reads the keys the user pressed", () => {
  expect(read(press("n", "KeyN", "ca"))).toEqual({ keys: "Control+Alt+KeyN" });
  expect(read(press("!", "Digit1", "cs"))).toEqual({ keys: "Control+Shift+Digit1" });
  expect(read(press(" ", "Space", "sw"))).toEqual({ keys: "Shift+Super+Space" });
  expect(read(press("F9", "F9", "ca"))).toEqual({ keys: "Control+Alt+F9" });
});
test("letters follow what is printed on the key, not its place", () => {
  expect(read(press("A", "KeyQ", "cs"))).toEqual({ keys: "Control+Shift+KeyA" }); // French keyboard
  expect(read(press("Т", "KeyN", "cs"))).toEqual({ keys: "Control+Shift+KeyN" }); // Russian
});
test("waits while only Ctrl, Alt, Shift or Win are down", () => {
  expect(read(press("Control", "ControlLeft", "c"))).toBeNull();
  expect(read(press("AltGraph", "AltRight", "g"))).toBeNull();
});
test("refuses what would take keys from other programs", () => {
  expect(read(press("c", "KeyC", "c"))).toEqual({ problem: "shortcutTwo" }); // copy
  expect(read(press("N", "KeyN", "s"))).toEqual({ problem: "shortcutTwo" });
  expect(read(press("/", "KeyQ", "g"))).toEqual({ problem: "shortcutTypes" }); // AltGr+Q writes "/"
  expect(read(press("/", "KeyQ", "ca"))).toEqual({ problem: "shortcutTypes" }); // the same, as Windows reports it
  expect(read(press("²", "Digit2", "ca"))).toEqual({ problem: "shortcutTypes" });
  expect(read(press("ç", "Semicolon", "cs"))).toEqual({ problem: "shortcutKey" });
});
test("shows the keys as people know them", () => {
  expect(label("Control+Alt+KeyN")).toBe("Ctrl + Alt + N");
  expect(label("Shift+Super+Digit1")).toBe("Shift + Win + 1");
  expect(label("Control+Alt+ArrowUp")).toBe("Ctrl + Alt + ↑");
});
