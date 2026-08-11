# native-agent-terminal

Um terminal nativo escrito em Rust usando [GPUI](https://www.gpui.rs/) (o framework de UI do Zed) e [`alacritty_terminal`](https://github.com/alacritty/alacritty) como motor de emulação de terminal.

## Status

Protótipo inicial: abre uma janela com um grid de terminal de tamanho fixo (80x24) rodando `$SHELL` do usuário através de um PTY real.

## Como funciona

- **`src/main.rs`** — abre a janela GPUI (900x600) e monta a `TerminalView`.
- **`src/terminal/pty.rs`** — sobe `$SHELL` atrás de um PTY, usa o event loop de I/O do `alacritty_terminal` para ler/escrever bytes e expõe um `Term` compartilhado (`Arc<FairMutex<Term<EventProxy>>>`). Também traduz `Keystroke` do GPUI (teclas, Ctrl, Alt, setas, etc.) em bytes ANSI para enviar ao shell.
- **`src/terminal/view.rs`** — o elemento GPUI que renderiza o grid: a cada frame, tira um snapshot das células visíveis do `Term`, agrupa colunas contíguas com o mesmo estilo em "spans" (para manter a renderização rápida) e desenha via `div()`s do GPUI. Também captura eventos de teclado e repassa para o PTY.
- **`src/terminal/colors.rs`** — mapeia as cores ANSI/16-color do `alacritty_terminal` para valores `0xRRGGBB`, usando uma paleta escura estilo One Dark (o `alacritty_terminal` não define cores padrão por conta própria).

## Limitações conhecidas

- Grid de tamanho fixo (80 colunas x 24 linhas) — ainda não há resize dinâmico ao redimensionar a janela.
- Sem abas, splits, scrollback na UI, ou configuração de usuário — é um protótipo mínimo.

## Rodando

```bash
cargo run
```

Requer Rust com edition 2024. A fonte usada é `JetBrainsMono Nerd Font Mono`, com fallback para monoespaçada genérica do sistema caso não esteja instalada.

## Dependências principais

- [`gpui`](https://crates.io/crates/gpui) — UI
- [`alacritty_terminal`](https://github.com/zed-industries/alacritty) — parsing de terminal / PTY
- `tokio`, `futures` — runtime assíncrono e canais
- `sysinfo`, `notify-rust`, `reqwest`, `serde`/`serde_json` — dependências para funcionalidades futuras (agente/notificações)
