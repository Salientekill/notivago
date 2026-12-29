<div align="center">

<img src="src-tauri/icons/128x128@2x.png" width="140" alt="Coruja do Notivago" />

# Notivago

**Seu notebook acordado enquanto você precisar.**

Mantém a tela ligada, continua rodando com a tampa fechada<br />e mostra o que importa na sua máquina. Leve e sem coletar nada.

[![CI](https://github.com/Salientekill/notivago/actions/workflows/ci.yml/badge.svg)](https://github.com/Salientekill/notivago/actions/workflows/ci.yml)
[![Versão](https://img.shields.io/github/v/release/Salientekill/notivago?include_prereleases&label=vers%C3%A3o&color=35e0ee)](https://github.com/Salientekill/notivago/releases)
[![Licença MIT](https://img.shields.io/badge/licen%C3%A7a-MIT-4a5fc4)](LICENSE)

[**Baixar**](https://github.com/Salientekill/notivago/releases) · [No celular](#no-celular) · [Como funciona](#como-funciona) · [Compilar](#compilar) · [English](README.en.md)

<br />

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/panel-dark-pt.png" />
  <img src="docs/images/panel-light-pt.png" width="380" alt="Painel do Notivago com medidores de CPU e GPU, os dois modos e a lista de portas em uso" />
</picture>

</div>

## O que ele faz

| | |
|---|---|
| 🖥️ **Tela sempre ligada** | Por 1 hora, 2 horas ou até você desligar. |
| 💻 **Tampa fechada, trabalho rodando** | Compilações, downloads e servidores continuam. Sua configuração original volta quando você desliga o modo. |
| 🌡️ **Proteção de verdade** | Com calor demais ou bateria baixa, o modo desliga sozinho e o notebook suspende. |
| 📊 **Sua máquina num olhar** | CPU, GPU NVIDIA, RAM, disco, bateria e temperaturas, inclusive do SSD. |
| 🔌 **Portas em uso** | Descubra quem está ocupando a `:3000` e encerre com dois cliques. |
| 📱 **No seu celular** | Avisos de calor, bateria e tomada, com botões para agir de onde você estiver. |
| ⌨️ **Atalho do teclado** | Escolha as teclas em Ajustes e abra o Notivago de qualquer lugar. |

Fica ao lado do relógio. A coruja dorme quando nada está ligado e abre os olhos quando está mantendo algo acordado.

## Instalar

Baixe na [página de versões](https://github.com/Salientekill/notivago/releases):

| Sistema | Arquivo | Situação |
|---|---|---|
| Windows 10 e 11 | `Notivago_…_x64-setup.exe` | Testado em uso real no Windows 11 |
| Android 8 ou mais novo | `Notivago_…_android.apk` | Testado em uso real |
| iPhone com iOS 16.4 ou mais novo | `Notivago_…_iphone_unsigned.ipa` | 🧪 **Experimental**, [você assina](#no-iphone) |
| Linux com systemd | `.AppImage` ou `.deb` | 🧪 **Experimental** |

O instalador do Windows não pede administrador. Como ainda não é assinado, o SmartScreen pode avisar: clique em *Mais informações* e *Executar assim mesmo*.

<details>
<summary><b>O que significa "experimental" no Linux</b></summary>

<br />

Ele compila, passa nos testes automáticos e abre numa tela virtual, mas **ninguém o testou ainda fechando a tampa de um notebook com Linux**. Confira antes de confiar nele, e [conte como foi](https://github.com/Salientekill/notivago/issues).

- O clique no ícone abre um menu. Use *Abrir / Open* para ver o painel.
- No GNOME, o ícone precisa da extensão AppIndicator.
- No Wayland, é o sistema que escolhe a posição do painel, e o atalho do teclado não aparece em Ajustes.

</details>

## No celular

1. No Android, instale o APK. Ele está fora da Play Store, então o sistema pede para permitir a instalação. No iPhone, veja [como assinar](#no-iphone).
2. No notebook, abra **Ajustes** e **Conectar celular**, e escolha por onde passam os avisos.
3. No celular, toque em **Ler código** e aponte para a tela.

| Caminho | Para quem |
|---|---|
| **Meu servidor** | Você tem uma VPS com Ubuntu ou Debian (x86-64), um endereço que aponta para ela e a porta 443 livre. O Notivago confere tudo, instala e configura sozinho. |
| **ntfy.sh** | Você quer começar agora. É um serviço público e grátis, com limite diário de mensagens. |

As mensagens são cifradas no notebook e só abrem no seu celular. O servidor não lê o conteúdo, mas vê os endereços de internet e os horários. Encerrar programas e suspender sempre pedem confirmação.

Sem celular conectado, o Notivago não usa a internet.

> [!TIP]
> Alguns celulares, como os da Xiaomi, param apps em segundo plano. Se os avisos atrasarem, libere o Notivago nos botões do fim da tela do app.

### No iPhone

O app não está na App Store. O arquivo `.ipa` vem **sem assinatura**, e cada pessoa assina o seu para o próprio aparelho.

1. Baixe o `.ipa` na [página de versões](https://github.com/Salientekill/notivago/releases).
2. Assine e instale com a ferramenta que preferir, como AltStore, SideStore ou Sideloadly.
3. Se o iPhone pedir, ative o **Modo de Desenvolvedor** e confie no seu certificado em *Ajustes › Geral › VPN e Gerenciamento de Dispositivo*.
4. Conecte ao notebook como no Android.

Antes de escolher o iPhone, saiba que:

- **Os avisos só chegam com o app aberto na tela.** Ao abrir, o histórico mostra as últimas 12 horas.
- Com uma conta Apple gratuita, a assinatura vale 7 dias. Depois é preciso assinar de novo.
- Ele foi testado num iPhone simulado, **ainda não num aparelho de verdade**. [Conte como foi](https://github.com/Salientekill/notivago/issues).

> [!CAUTION]
> Quem assina o app por você pode alterá-lo. Prefira ferramentas que usam a sua própria conta Apple, e baixe o `.ipa` só daqui.

## Como funciona

> [!WARNING]
> **Não guarde o notebook na mochila com o modo tampa ligado.** A proteção reduz o risco, mas não o elimina.

O modo tampa desliga sozinho quando:

- a **bateria** chega a 20% fora da tomada;
- a **GPU** passa 30 segundos a 85 °C ou mais;
- a **CPU** passa 30 segundos a 95 °C ou mais;
- o **tempo** escolhido acaba.

Se a tampa estiver fechada nesse momento, o Notivago faz o que ela faria normalmente, como suspender. Se isso falhar por calor ou bateria baixa, ele tenta hibernar e, em último caso, desliga o notebook.

No Windows, a configuração original da tampa é salva em disco antes de qualquer mudança. Se o app fechar de forma inesperada, ela volta na próxima vez que ele abrir. No Linux nada é alterado: o bloqueio some junto com o app.

**Limites conhecidos**

- No Windows, a temperatura da CPU é aproximada (por isso o `~`). Ela só aparece depois que o sensor variar.
- A temperatura da bateria só aparece nos computadores que a informam, e muitos não informam.
- A GPU só aparece se for NVIDIA.
- Em notebooks com Modern Standby (S0), na bateria, o Windows pode suspender mesmo com o modo ligado. Confira o seu com `powercfg /a`.

## Compilar

Você precisa de [Node.js](https://nodejs.org), [Rust](https://rustup.rs) e dos [pré-requisitos do Tauri](https://tauri.app/start/prerequisites/).

```sh
npm install
npm run tauri dev      # abre em modo de desenvolvimento
npm run tauri build    # gera o instalador
```

O app de celular fica em `phone` e o programa do servidor em `relay`.

Testes: `npm test` e, dentro de `src-tauri`, `cargo test`. Eles nunca mudam a energia do seu computador.

Feito com [Tauri 2](https://tauri.app), Rust e TypeScript. Ideias, erros e pull requests são bem-vindos.

## Licença

[MIT](LICENSE)
