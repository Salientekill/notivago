export type Language = "pt" | "en";

const pt = {
  cpu: "CPU",
  gpu: "GPU",
  ram: "RAM",
  disk: "Disco",
  battery: "Bateria",
  pluggedIn: "na tomada",
  onBattery: "na bateria",
  approximate: "Leitura aproximada do Windows",
  keepScreen: "Manter tela ligada",
  keepLid: "Funcionar com tampa fechada",
  keepScreenHint: "A tela não apaga sozinha",
  keepLidHint: "Continua ligado ao fechar a tampa",
  oneHour: "Por 1 hora",
  twoHours: "Por 2 horas",
  untilOff: "Até desligar",
  timeLeft: "Faltam",
  duration: "Duração",
  lidWarning: "Não guarde na mochila com este modo ligado.",
  noHeatGuard: "Sem sensor de temperatura: a proteção contra calor está indisponível.",
  lidUnknown: "Não consigo ver se a tampa está fechada. Com calor ou bateria baixa, o notebook suspende mesmo aberto.",
  ports: "Portas em uso",
  noPorts: "Nenhuma porta em uso por seus programas.",
  noMatch: "Nenhum resultado.",
  searchPorts: "Buscar porta ou programa",
  systemPorts: "Do sistema",
  end: "Encerrar",
  confirmTitle: "Encerrar este processo?",
  confirmText: "O que não foi salvo nele será perdido.",
  cancel: "Cancelar",
  settings: "Ajustes",
  close: "Fechar",
  autostart: "Iniciar com o computador",
  autostartHint: "Abre em silêncio, ao lado do relógio",
  phone: "Celular",
  phoneOff: "Receba avisos e controle o notebook de longe. Desligado, o Notivago não usa a internet.",
  connectPhone: "Conectar celular",
  scan: "Leia o código com o app Notivago no Android.",
  codeExpires: "O código vale por",
  connected: "Conectado",
  disconnect: "Desconectar",
  dismiss: "Fechar aviso",
  switchLanguage: "Mudar para inglês",
  failed: "Não foi possível concluir. Tente de novo.",
  killFailed: "Não foi possível encerrar o processo.",
  StoppedLowBattery: "Modo tampa fechada desligado: bateria em 20% ou menos.",
  StoppedOverheat: "Modo tampa fechada desligado: temperatura alta demais.",
  TimeUp: "O tempo do modo tampa fechada acabou.",
  RestoredAfterCrash: "O Notivago fechou de forma inesperada. Sua configuração da tampa foi restaurada.",
  BackupCorrupt: "O backup da configuração da tampa está ilegível. Confira a ação da tampa nas Opções de Energia do Windows.",
  RestoreFailed: "Não foi possível restaurar a configuração da tampa. Tentando de novo.",
  SuspendFailed: "O Notivago tentou suspender o notebook e não conseguiu. Se a tampa estiver fechada, abra e confira a temperatura.",
};

export type Key = keyof typeof pt;

const en: Record<Key, string> = {
  cpu: "CPU",
  gpu: "GPU",
  ram: "RAM",
  disk: "Disk",
  battery: "Battery",
  pluggedIn: "plugged in",
  onBattery: "on battery",
  approximate: "Approximate reading from Windows",
  keepScreen: "Keep screen on",
  keepLid: "Keep running with lid closed",
  keepScreenHint: "The screen won't turn off by itself",
  keepLidHint: "Stays on when you close the lid",
  oneHour: "For 1 hour",
  twoHours: "For 2 hours",
  untilOff: "Until turned off",
  timeLeft: "Time left:",
  duration: "Duration",
  lidWarning: "Don't put the laptop in a bag while this is on.",
  noHeatGuard: "No temperature sensor: heat protection is unavailable.",
  lidUnknown: "Can't tell whether the lid is closed. If it gets too hot or low on battery, the laptop sleeps even when open.",
  ports: "Ports in use",
  noPorts: "None of your programs is using a port.",
  noMatch: "No results.",
  searchPorts: "Search port or program",
  systemPorts: "System",
  end: "End",
  confirmTitle: "End this process?",
  confirmText: "Anything unsaved in it will be lost.",
  cancel: "Cancel",
  settings: "Settings",
  close: "Close",
  autostart: "Start with the computer",
  autostartHint: "Opens quietly, next to the clock",
  phone: "Phone",
  phoneOff: "Get alerts and control the laptop from afar. While off, Notivago doesn't use the internet.",
  connectPhone: "Connect phone",
  scan: "Scan the code with the Notivago app for Android.",
  codeExpires: "The code is valid for",
  connected: "Connected",
  disconnect: "Disconnect",
  dismiss: "Dismiss",
  switchLanguage: "Switch to Portuguese",
  failed: "That didn't work. Try again.",
  killFailed: "Couldn't end the process.",
  StoppedLowBattery: "Lid mode turned off: battery at 20% or less.",
  StoppedOverheat: "Lid mode turned off: temperature too high.",
  TimeUp: "Lid mode reached its time limit.",
  RestoredAfterCrash: "Notivago closed unexpectedly. Your lid setting was restored.",
  BackupCorrupt: "The lid setting backup is unreadable. Check the lid action in Windows Power Options.",
  RestoreFailed: "Couldn't restore the lid setting. Trying again.",
  SuspendFailed: "Notivago tried to put the laptop to sleep and couldn't. If the lid is closed, open it and check the temperature.",
};

export const messages: Record<Language, Record<Key, string>> = { pt, en };

let current: Language = "en";

export function pickLanguage(saved: string | null, system: string): Language {
  if (saved === "pt" || saved === "en") return saved;
  return system.toLowerCase().startsWith("pt") ? "pt" : "en";
}

export function setLanguage(language: Language): void {
  current = language;
}

export function t(key: Key): string {
  return messages[current][key];
}
