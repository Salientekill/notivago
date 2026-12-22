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
  oneHour: "1 hora",
  twoHours: "2 horas",
  untilOff: "Até desligar",
  duration: "Duração",
  lidWarning: "Não guarde na mochila com este modo ligado.",
  noHeatGuard: "Sem sensor de temperatura: a proteção contra calor está indisponível.",
  ports: "Portas em uso",
  noPorts: "Nenhuma porta em uso por seus programas.",
  systemPorts: "Do sistema",
  end: "Encerrar",
  confirmTitle: "Encerrar este processo?",
  confirmText: "O que não foi salvo nele será perdido.",
  cancel: "Cancelar",
  dismiss: "Fechar aviso",
  language: "Idioma",
  failed: "Não foi possível concluir. Tente de novo.",
  killFailed: "Não foi possível encerrar o processo.",
  StoppedLowBattery: "Modo tampa fechada desligado: bateria em 20% ou menos.",
  StoppedOverheat: "Modo tampa fechada desligado: temperatura alta demais.",
  TimeUp: "O tempo do modo tampa fechada acabou.",
  RestoredAfterCrash: "O Notivago fechou de forma inesperada. Sua configuração da tampa foi restaurada.",
  BackupCorrupt: "O backup da configuração da tampa está ilegível. Confira a ação da tampa nas Opções de Energia do Windows.",
  RestoreFailed: "Não foi possível restaurar a configuração da tampa. Tentando de novo.",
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
  oneHour: "1 hour",
  twoHours: "2 hours",
  untilOff: "Until turned off",
  duration: "Duration",
  lidWarning: "Don't put the laptop in a bag while this is on.",
  noHeatGuard: "No temperature sensor: heat protection is unavailable.",
  ports: "Ports in use",
  noPorts: "None of your programs is using a port.",
  systemPorts: "System",
  end: "End",
  confirmTitle: "End this process?",
  confirmText: "Anything unsaved in it will be lost.",
  cancel: "Cancel",
  dismiss: "Dismiss",
  language: "Language",
  failed: "That didn't work. Try again.",
  killFailed: "Couldn't end the process.",
  StoppedLowBattery: "Lid mode turned off: battery at 20% or less.",
  StoppedOverheat: "Lid mode turned off: temperature too high.",
  TimeUp: "Lid mode reached its time limit.",
  RestoredAfterCrash: "Notivago closed unexpectedly. Your lid setting was restored.",
  BackupCorrupt: "The lid setting backup is unreadable. Check the lid action in Windows Power Options.",
  RestoreFailed: "Couldn't restore the lid setting. Trying again.",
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
