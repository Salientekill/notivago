import { invoke } from "@tauri-apps/api/core";

export type KeepFor = "OneHour" | "TwoHours" | "UntilOff";
export type Notice =
  | "StoppedLowBattery"
  | "StoppedOverheat"
  | "TimeUp"
  | "RestoredAfterCrash"
  | "BackupCorrupt"
  | "RestoreFailed"
  | "SuspendFailed";

export interface Metrics {
  cpu_percent: number | null;
  zone_c: number | null;
  gpu_percent: number | null;
  gpu_c: number | null;
  ram_used: number | null;
  ram_total: number | null;
  disk_used: number | null;
  disk_total: number | null;
  battery_percent: number | null;
  on_ac: boolean;
}

export interface Keep {
  on: boolean;
  remaining: number | null;
}

export interface AppState {
  metrics: Metrics;
  screen: Keep;
  lid: Keep;
  heat_guard: boolean;
  lid_known: boolean;
  notice: Notice | null;
}

export interface PortEntry {
  port: number;
  pid: number;
  start_time: number;
  name: string;
  protected: boolean;
}

export const getState = () => invoke<AppState>("get_state");
export const setScreen = (keep: KeepFor | null) => invoke<void>("set_screen", { keep });
export const setLid = (keep: KeepFor | null) => invoke<void>("set_lid", { keep });
export const dismissNotice = () => invoke<void>("dismiss_notice");
export const hidePanel = () => invoke<void>("hide_panel");
export const listPorts = () => invoke<PortEntry[]>("list_ports");
export const killProcess = (pid: number, startTime: number) =>
  invoke<void>("kill_process", { pid, startTime });
