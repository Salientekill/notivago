export type Ask =
  | { do: "status" }
  | { do: "end"; pid: number; start_time: number }
  | { do: "set_screen" | "set_lid"; keep: "OneHour" | "TwoHours" | "UntilOff" | null }
  | { do: "suspend" };

export interface Busy {
  pid: number;
  start_time: number;
  name: string;
  cpu: number;
  protected: boolean;
  /** Missing from older laptops. */
  ports?: number[];
}

/** Tells apart programs with the same name: ":3000 :5173" or "PID 42". */
export function mark(p: Busy): string {
  return p.ports?.length ? p.ports.map((port) => `:${port}`).join(" ") : `PID ${p.pid}`;
}

/** What a notification button asked for: "end:pid:start", "suspend" or "home". */
export function readOpened(text: string | null, top: Busy[]): { kind: "suspend" } | { kind: "end"; program: Busy } | null {
  if (text === "suspend") return { kind: "suspend" };
  const match = /^end:(\d+):(\d+)$/.exec(text ?? "");
  if (!match) return null;
  const program = top.find((p) => p.pid === Number(match[1]) && p.start_time === Number(match[2]));
  return program ? { kind: "end", program } : null;
}

/** iPads introduce themselves as Macs. */
export const isIphone = (agent: string): boolean => /iPhone|iPad|Macintosh/.test(agent);

export function formatAge(ms: number): string {
  const minutes = Math.floor(ms / 60_000);
  if (minutes < 1) return "";
  if (minutes < 60) return `${minutes} min`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours} h` : `${Math.floor(hours / 24)} d`;
}
