<img src="src-tauri/icons/128x128@2x.png" width="128" alt="Coruja do Notivago" />

# Notivago

> Seu notebook acordado enquanto você precisar.

Utilitário open source para Windows, feito para quem programa em notebook. Fica ao lado do relógio, mostra os dados importantes da máquina e evita que a suspensão interrompa seu trabalho.

**🚧 Em desenvolvimento: ainda não há versão para baixar, mas já dá para compilar.**

## O que faz

- **Manter a tela ligada** por 1h, 2h ou até você desligar
- **Funcionar com a tampa fechada**, com proteção contra calor e bateria baixa, restaurando sua configuração original depois
- **Dados do sistema**: CPU, GPU NVIDIA, RAM, disco, bateria e temperaturas
- **Portas em uso**: veja qual processo ocupa a porta e encerre-o
- Português e inglês
- Sem administrador e sem coleta de dados

Detalhes no [documento de design](docs/superpowers/specs/2026-12-22-notivago-design.md).

## Limites conhecidos

- A temperatura da CPU é aproximada (vem da zona térmica do Windows) e só aparece depois que o sensor variar. A da GPU exige uma placa NVIDIA.
- A proteção desliga o modo tampa com bateria em 20% ou menos fora da tomada, ou com calor por 30 segundos (GPU a 85 °C ou zona térmica a 95 °C). Ela reduz o risco, mas não o elimina: **não guarde o notebook na mochila com o modo ligado.**
- Em notebooks com Modern Standby (S0), na bateria, o Windows pode suspender mesmo com o modo ligado. Confira o seu com `powercfg /a`.
- Se o app for encerrado à força, a configuração da tampa só volta ao original quando ele abrir de novo.

## Como compilar

Requisitos: Windows 10 ou 11, Node.js, Rust e Visual Studio Build Tools com C++.

```powershell
npm install
npm run tauri dev
```

O instalador sai com `npm run tauri build`, em `src-tauri/target/release/bundle/nsis`. Testes: `npm test` e, em `src-tauri`, `cargo test`.

## Tecnologia

[Tauri 2](https://tauri.app), com Rust e TypeScript.

## English

Notivago ("night owl" in Portuguese) is an open source Windows tray utility for developers on laptops: keep the screen on, keep working with the lid closed, and see key system data at a glance. In development; no release yet.

**Don't put the laptop in a bag with lid mode on.** The mode turns itself off at 20% battery (unplugged) or after 30 seconds of high heat, which lowers the risk but doesn't remove it.

## Licença

[MIT](LICENSE)
