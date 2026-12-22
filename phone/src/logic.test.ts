import { expect, test } from "vitest";
import { formatAge, mark, readOpened } from "./logic";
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
test("both languages have the same words", () => {
  expect(Object.keys(words.en).sort()).toEqual(Object.keys(words.pt).sort());
});
