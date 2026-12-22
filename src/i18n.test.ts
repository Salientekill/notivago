import { expect, test } from "vitest";
import { messages, pickLanguage, setLanguage, t } from "./i18n";

test("both languages have the same keys", () => {
  expect(Object.keys(messages.en).sort()).toEqual(Object.keys(messages.pt).sort());
});
test("language follows the system unless chosen", () => {
  expect(pickLanguage(null, "pt-BR")).toBe("pt");
  expect(pickLanguage(null, "de-DE")).toBe("en");
  expect(pickLanguage("en", "pt-BR")).toBe("en");
  expect(pickLanguage("xx", "pt-BR")).toBe("pt");
});
test("translates to the current language", () => {
  setLanguage("pt");
  expect(t("cancel")).toBe("Cancelar");
  setLanguage("en");
  expect(t("cancel")).toBe("Cancel");
});
