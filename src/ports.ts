import type { PortEntry } from "./api";

export interface PortGroup {
  pid: number;
  start_time: number;
  name: string;
  protected: boolean;
  ports: number[];
}

/** One group per process, ordered by its lowest port. */
export function groupPorts(entries: PortEntry[]): PortGroup[] {
  const groups = new Map<number, PortGroup>();
  for (const e of [...entries].sort((a, b) => a.port - b.port)) {
    const group = groups.get(e.pid);
    if (group) {
      group.ports.push(e.port);
      group.protected ||= e.protected;
    } else {
      groups.set(e.pid, { pid: e.pid, start_time: e.start_time, name: e.name, protected: e.protected, ports: [e.port] });
    }
  }
  return [...groups.values()];
}

export function filterGroups(groups: PortGroup[], query: string): PortGroup[] {
  const text = query.trim().toLowerCase().replace(/^:/, "");
  return groups.filter((g) => g.name.toLowerCase().includes(text) || g.ports.some((p) => String(p).includes(text)));
}
