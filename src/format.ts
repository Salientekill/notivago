const MISSING = "—";

export function formatTemp(c: number | null, approx: boolean): string {
  return c === null ? MISSING : `${approx ? "~" : ""}${Math.round(c)} °C`;
}

export function withTemp(text: string, c: number | null | undefined): string {
  return c == null ? text : `${text}, ${formatTemp(c, false)}`;
}

export function formatPercent(p: number | null): string {
  return p === null ? MISSING : `${Math.round(p)}%`;
}

export function formatRemaining(seconds: number | null): string {
  if (seconds === null) return "";
  const minutes = Math.ceil(seconds / 60);
  return minutes < 60 ? `${minutes} min` : `${Math.floor(minutes / 60)} h ${minutes % 60} min`;
}

export function formatUsage(used: number | null, total: number | null): string {
  if (used === null || total === null) return MISSING;
  const usedGb = used / 1024 ** 3;
  return `${usedGb < 100 ? usedGb.toFixed(1) : Math.round(usedGb)} / ${Math.round(total / 1024 ** 3)} GB`;
}

export type HeatLevel = "none" | "ok" | "warm" | "hot";

/** "hot" is where the lid protection acts; "warm" starts 10 °C earlier. */
export function heatLevel(c: number | null, limit: number): HeatLevel {
  if (c === null) return "none";
  if (c >= limit) return "hot";
  return c >= limit - 10 ? "warm" : "ok";
}
