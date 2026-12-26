import { expect, test } from "vitest";
import { formatAge, mark, readOpened, isIphone } from "./logic";
import { words } from "./words";

const java = { pid: 7, start_time: 99, name: "java.exe", cpu: 60, protected: false };

test("opens what the notification asked for", () => {
  expect(readOpened("end:7:99", [java])).toEqual({ kind: "end", program: java });
  expect(readOpened("suspend", [])).toEqual({ kind: "suspend" });
  for (const other of [null, "home", "end:7", "end:7:98", "end:x:y"]) expect(readOpened(other, [java])).toBeNull();
});
test("programs with the same name can be told apart", () => {
  expect(mark({ ...java, ports: [3000, 5173] })).toBe(":3000 :5173");
  expect(mark({ ...java, ports: [] })).toBe("PID 7");
  expect(mark(java)).toBe("PID 7");
});
test("tells how old the news is", () => {
  expect(formatAge(59_000)).toBe("");
  expect(formatAge(5 * 60_000)).toBe("5 min");
  expect(formatAge(3 * 3_600_000)).toBe("3 h");
  expect(formatAge(50 * 3_600_000)).toBe("2 d");
});
test("tells an iPhone from an Android phone", () => {
  expect(isIphone("Mozilla/5.0 (iPhone; CPU iPhone OS 18_5 like Mac OS X) AppleWebKit/605.1.15")).toBe(true);
  expect(isIphone("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15")).toBe(true); // iPads say this
  expect(isIphone("Mozilla/5.0 (Linux; Android 15; POCO F7 Ultra) AppleWebKit/537.36")).toBe(false);
});
test("both languages have the same words", () => {
  expect(Object.keys(words.en).sort()).toEqual(Object.keys(words.pt).sort());
});
