# Versão 0.10.0: temperatura da CPU pelo PawnIO

Pedido do usuário: ler a temperatura do processador sem o LibreHardwareMonitor aberto. Vem desligada, e o LibreHardwareMonitor continua como alternativa.

## Como ligar

1. Instale o PawnIO 2.2.0 ou mais novo, de [pawnio.eu](https://pawnio.eu). É uma vez só.
2. No Hardware Monitor, em Configurações > Sensores internos, escolha "PawnIO" e autorize o pedido do Windows.

## Funcionalidades

- Temperatura do pacote, de cada núcleo e tensão pedida pelo processador, em Dashboard, Processador, Sensores, alertas, gráficos, painel flutuante e relatórios.
- O limite de temperatura informado pelo próprio processador é oferecido ao criar um alerta.
- Um botão tenta de novo se a autorização foi recusada ou se a leitura parou.

## Como funciona

A janela continua sem direitos de administrador. O programa executa a si mesmo com `--sensores-cpu`, e só esse auxiliar fala com o driver. Ele não aceita comandos: responde a cada pedido com uma leitura, e termina com a janela.

## Arquivos

- Novos: `core/cpu_sensor.rs`, `monitoring/cpu_helper.rs`, `platform/windows/pawnio.rs`, `assets/pawnio/`.
- Ampliados: `collectors/{mod,cpu,external}.rs`, `core/{external,metrics}.rs`, `platform/windows/{cpu,registry,shell}.rs`, `app/{labels,sensors,settings,state}.rs`, `ui/{mod,settings}.rs`, `main.rs`.

## Bibliotecas

Nenhuma nova no Cargo. O módulo assinado `IntelMSR.bin`, do projeto PawnIO.Modules, acompanha o programa sob a LGPL-2.1. O PawnIO não é distribuído junto.

## Decisões

61 e 62 em [DECISOES.md](DECISOES.md).

## Testes

- Conversão dos registradores, conversa com o auxiliar, senha errada, recusa, e nenhum pedido antes de a janela aparecer.
- No Wine, com uma biblioteca do PawnIO simulada: leitura completa e queda do auxiliar durante o uso.
- **Nenhum teste usou o driver real.** Isso só acontece no computador do usuário.

## Limitações

- Só processadores Intel. Em um AMD, a opção é o LibreHardwareMonitor.
- O Windows pede a autorização cada vez que o programa abre. Se ele abrir com o Windows, só na bandeja, o pedido espera a janela aparecer.
- Tensões e ventoinhas da placa-mãe não são lidas por aqui.
- A FACEIT bloqueava versões antigas do PawnIO. [Há relatos de que a 2.2.0 resolveu](https://github.com/Rem0o/FanControl.Releases/issues/4114).
