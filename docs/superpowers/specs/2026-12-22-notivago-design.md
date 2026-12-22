# Notivago: design

Status: aprovado em conversa em 2026-12-22. Itens "(decisão do Claude)" não foram discutidos e podem ser mudados.

## Intenção
App open source para Windows que fica ao lado do relógio e ajuda quem programa num notebook: mostra os dados importantes da máquina e evita que tela ou suspensão interrompam trabalho em andamento. Usado só no notebook, sem monitor externo (leitura do Claude da resposta "uso no notebook").

## Objetivos (v1)
- Ícone na bandeja que abre um painel pequeno.
- CPU (uso, temperatura), GPU NVIDIA (uso, temperatura), RAM, disco, bateria e tomada.
- "Manter tela ligada" e "Funcionar com tampa fechada", cada um com 1h, 2h ou até desligar.
- Portas TCP em escuta com o processo dono e botão Encerrar, sempre com confirmação.
- Português e inglês. Licença MIT. Nenhuma coleta de dados.

## Fora da v1
Administrador, driver de kernel, controle de ventoinha, outros sistemas operacionais, gráficos históricos.

## O que seria fracasso
- Deixar a configuração da tampa alterada depois de sair.
- Notebook superaquecendo fechado sem reação.
- Mostrar temperatura aproximada como se fosse exata.

## Regras
### Tampa fechada
- Antes de alterar, gravar em disco o plano de energia e os valores originais (tomada e bateria). Depois definir "Nada a fazer" e impedir a suspensão por inatividade.
- Restaurar ao desligar, ao fim do tempo, ao sair e na próxima abertura após travamento. Restaurar só valores que ainda sejam os gravados pelo app, para não desfazer mudança do usuário.
- Proteção: desligar o modo com bateria em 20% ou menos fora da tomada, ou calor contínuo por 30 s (GPU >= 85 °C ou zona térmica >= 95 °C) (limites: decisão do Claude; o da zona subiu de 90 a pedido do usuário, pois compilar chega a 90).
- Restaurar a configuração com a tampa JÁ fechada não suspende o Windows. Por isso o app acompanha o estado da tampa e, se ela estiver fechada quando o modo terminar (tempo ou proteção), executa a ação original: suspender, hibernar ou desligar.
- Sem nenhuma temperatura legível, avisar no painel que a proteção contra calor está indisponível.
- Limite conhecido: se o app travar com a tampa fechada, nada é restaurado até ele abrir de novo.

### Temperatura
- GPU: NVIDIA (NVML). CPU: zona térmica do Windows, marcada como aproximada. Leitura ausente aparece como "—", nunca como zero.
- Conferir cedo se a zona térmica deste notebook varia sob carga; se for fixa, tratá-la como indisponível.

### Portas
- Encerrar exige confirmação com nome e PID. Conferir de novo que o PID ainda é o mesmo processo antes de encerrar. Processos do sistema não têm botão.

## Abordagens
1. **Tauri 2 (Rust + TypeScript): escolhida pelo Claude**, coberta pela aprovação. Leve para algo sempre aberto, acesso direto às APIs do Windows; Rust e Node já instalados. Custo: Rust é mais trabalhoso.
2. C# / WPF: ótimo no Windows, mas o SDK do .NET não está instalado.
3. Electron: mais simples, porém pesado demais para um utilitário sempre aberto.

## A cargo de quem constrói
Visual do painel, intervalo de atualização (sugestão: 2 s com painel aberto, 10 s fechado), organização interna. Regras de tampa, tempo e proteção devem ser lógica pura, testável sem mexer na energia real.
