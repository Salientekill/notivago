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
  disk_c: number | null;
  battery_percent: number | null;
  battery_c: number | null;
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

export interface Settings {
  autostart: boolean;
  /** Null where the system does not allow it. */
  shortcut: { keys: string | null; working: boolean } | null;
  phone: { paired: string | null; pairing: number | null; servers: string[] };
}

export interface PairingCode {
  size: number;
  path: string;
  text: string;
}

export const getSettings = () => invoke<Settings>("get_settings");
export const setAutostart = (on: boolean) => invoke<void>("set_autostart", { on });
/** Frees the current keys while the user picks others. */
export const chooseShortcut = (on: boolean) => invoke<void>("choose_shortcut", { on });
export const setShortcut = (keys: string | null) => invoke<void>("set_shortcut", { keys });
export interface ServerLogin {
  host: string;
  port: number;
  user: string;
  password: string;
  key_file: string;
}

/** Without a place, the public server. */
export const setServer = (place: string | null, backup: boolean) => invoke<void>("set_server", { place, backup });
export const serverIdentity = (host: string, port: number) => invoke<string>("server_identity", { host, port });
export const serverRun = (login: ServerLogin, identity: string, action: "check" | "install" | "remove") =>
  invoke<Record<string, string>>("server_run", { login, identity, action });
export const startPairing = () => invoke<PairingCode>("start_pairing");
export const unpair = () => invoke<void>("unpair");
export const getState = () => invoke<AppState>("get_state");
export const setScreen = (keep: KeepFor | null) => invoke<void>("set_screen", { keep });
export const setLid = (keep: KeepFor | null) => invoke<void>("set_lid", { keep });
export const dismissNotice = () => invoke<void>("dismiss_notice");
export const hidePanel = () => invoke<void>("hide_panel");
/** Keeps the panel open when it loses focus. */
export const pinPanel = (on: boolean) => invoke<void>("pin_panel", { on });
export const listPorts = () => invoke<PortEntry[]>("list_ports");
export const killProcess = (pid: number, startTime: number) =>
  invoke<void>("kill_process", { pid, startTime });
