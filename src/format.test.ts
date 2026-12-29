import { expect, test } from "vitest";
import { heatLevel, formatPercent, formatRemaining, formatTemp, formatUsage, withTemp } from "./format";

test("missing readings show a dash, never zero", () => {
  expect(formatTemp(null, true)).toBe("—");
  expect(formatPercent(null)).toBe("—");
});
test("approximate temperatures are marked", () => {
  expect(formatTemp(50.4, true)).toBe("~50 °C");
  expect(formatTemp(45, false)).toBe("45 °C");
});
test("remaining time", () => {
  expect(formatRemaining(null)).toBe("");
  expect(formatRemaining(3540)).toBe("59 min");
  expect(formatRemaining(3541)).toBe("1 h 0 min");
  expect(formatRemaining(3600)).toBe("1 h 0 min");
  expect(formatRemaining(1)).toBe("1 min");
});
test("percent and usage", () => {
  expect(formatPercent(23.4)).toBe("23%");
  const gb = 1024 ** 3;
  expect(formatUsage(11.5 * gb, 31.7 * gb)).toBe("11.5 / 32 GB");
  expect(formatUsage(133.1 * gb, 475.8 * gb)).toBe("133 / 476 GB");
  expect(formatUsage(null, 31.7 * gb)).toBe("—");
});
test("heat level follows the protection limit", () => {
  expect(heatLevel(null, 95)).toBe("none");
  expect(heatLevel(84.9, 95)).toBe("ok");
  expect(heatLevel(85, 95)).toBe("warm");
  expect(heatLevel(95, 95)).toBe("hot");
});
test("a temperature is only added when there is one", () => {
  expect(withTemp("na tomada", 31.4)).toBe("na tomada, 31 °C");
  expect(withTemp("na tomada", null)).toBe("na tomada");
  expect(withTemp("na tomada", undefined)).toBe("na tomada"); // from an older laptop
});
