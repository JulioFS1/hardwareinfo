# Versão 0.9.0: sensores pelo LibreHardwareMonitor

Opção escolhida pelo usuário a partir da [avaliação da Fase 7](AVALIACAO-FASE-7.md). Vem desligada.

## Como ligar

1. Abra o [LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor), 0.9.5 ou mais novo, como administrador. Ele instala um driver próprio.
2. Nele, ligue Options > Remote Web Server > Run.
3. No Hardware Monitor, em Configurações > Sensores de outro programa, escolha "Sim". A linha abaixo mostra se a conexão funcionou.

## Funcionalidades

- Temperatura do pacote da CPU e Vcore no Dashboard, em Processador e em Sensores.
- Temperatura de cada núcleo, temperaturas, tensões e ventoinhas da placa-mãe, e as temperaturas da placa de vídeo que o driver não entrega.
- As leituras valem para alertas, gráficos, painel flutuante, histórico e relatórios, com a origem "LibreHardwareMonitor".

## Arquivos

- Novos: `core/external.rs`, `platform/local_http.rs`, `collectors/external.rs`.
- Ampliados: `collectors/{mod,cpu,motherboard}.rs`, `core/{error,metrics}.rs`, `app/{labels,overlay,sensors,settings,state,watch}.rs`, `ui/{cpu,monitoring,motherboard,settings,widgets}.rs`.

## Bibliotecas

Nenhuma nova.

## Decisões

60 em [DECISOES.md](DECISOES.md).

## Testes

- Leitura do formato, valores impossíveis, programa fechado, senha, resposta incompleta e agrupamento dos sensores.
- Telas conferidas com um servidor simulado, inclusive com ele fechado durante o uso.
- **O programa real não foi executado nos testes.** O formato foi conferido pela leitura do código-fonte público dele.

## Limitações

- Um servidor com senha, ou restrito a outro endereço de rede, não é lido.
- Os nomes dos sensores são os do LibreHardwareMonitor, em inglês. Uma ventoinha com 0 RPM pode estar parada ou não existir.
- Alguns anticheats bloqueiam o driver dele. A FACEIT bloqueava em setembro de 2026.
