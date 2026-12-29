# Hardware Monitor

Identificação, telemetria e diagnóstico de hardware para Windows 10 e 11 x64, em Rust com egui.

Estado atual: **Fase 7 (painel flutuante, energia e testes de desempenho)**. Veja [o relatório da fase](docs/FASE-7.md), [a avaliação de outros sistemas e sensores](docs/AVALIACAO-FASE-7.md), [a arquitetura](docs/ARQUITETURA.md) e [as decisões técnicas](docs/DECISOES.md).

## Usar

Abra `hardware-monitor.exe`. Não precisa instalar nem executar como administrador. Só desativar ou reativar um dispositivo e ler a temperatura pelo PawnIO pedem autorização.

`hardware-monitor.exe --diagnostico relatorio.json` grava o diagnóstico de compatibilidade sem abrir a janela.

Configurações, histórico, assinaturas e logs ficam em `%LOCALAPPDATA%\HardwareMonitor\data`. Nada é enviado pela rede.

A temperatura da CPU e os sensores da placa-mãe são opcionais. A temperatura pode vir do [PawnIO](docs/VERSAO-0.10.0.md), e os dois podem vir do [LibreHardwareMonitor](docs/VERSAO-0.9.0.md).

Se a janela travar ao abrir, veja a [versão 0.10.1](docs/VERSAO-0.10.1.md). Em notebooks, o programa abre em [modo seguro](docs/VERSAO-0.10.2.md).

## Compilar

No Windows, com [Rust](https://rustup.rs) 1.95 ou mais novo e as Build Tools do Visual Studio (carga de trabalho C++):

```
cargo run              # desenvolvimento
cargo test
cargo build --release  # gera target\release\hardware-monitor.exe
```

No Linux, `./check.sh` roda formatação, clippy para Linux e Windows e os testes. Requer `gcc-mingw-w64-x86-64` e `rustup target add x86_64-pc-windows-gnu`.

## Licenças de terceiros

As fontes IBM Plex Sans e JetBrains Mono usam a SIL Open Font License; os textos estão em `assets/fonts`.

O módulo IntelMSR do PawnIO.Modules usa a LGPL-2.1 ou posterior; a origem e o texto estão em `assets/pawnio`.
