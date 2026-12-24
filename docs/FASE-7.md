# Fase 7: expansão

A avaliação de Linux, macOS, outros fabricantes e sensores adicionais está em [AVALIACAO-FASE-7.md](AVALIACAO-FASE-7.md).

## Funcionalidades

- **Painel flutuante:** indicadores escolhidos pela pessoa, sobre as outras janelas, em um dos quatro cantos, com tamanho de letra e opacidade ajustáveis. Os cliques passam por ele. Liga também pelo menu da bandeja.
- **Energia usada:** soma do consumo medido do processador e da placa de vídeo hoje, em 7 e em 30 dias, com custo a partir do preço do kWh e um gráfico por dia.
- **Desempenho:** testes de processador, memória e disco, com resultados guardados e comparados com o teste anterior do mesmo componente.

## Arquivos

- Novos: `assets.rs`, `core/{overlay,benchmark}.rs`, `app/{overlay,energy,benchmarks}.rs`, `monitoring/benchmark.rs`, `platform/direct_file.rs`, `platform/windows/overlay.rs`, `ui/{overlay,energy,benchmarks}.rs`.
- Ampliados: `monitoring/archive.rs`, `platform/windows/tray.rs`, `app/{alerts,navigation,settings,state,watch}.rs`, `ui/{mod,power,settings,shell,widgets,monitoring}.rs`, `tests/windows_shell.rs`.

## Bibliotecas

Nenhuma nova.

## Decisões

55 a 59 em [DECISOES.md](DECISOES.md).

## Testes

- Soma de energia, custo, montagem do painel, comparação de resultados e gravação dos testes, em qualquer sistema.
- No GitHub Actions, em Windows de verdade: criar e esconder o painel, teste de memória e teste de disco, com a conferência de que o arquivo temporário some.
- No Wine: painel no canto escolhido, atualização dos valores e o item da bandeja.
- Páginas conferidas em 1366 x 768, nos dois temas, com dados simulados.

## Limitações

- O painel não aparece sobre jogos em tela cheia exclusiva. Nesses jogos, é preciso usar o modo janela sem bordas.
- O painel não mostra quadros por segundo.
- A energia só conta o tempo com o aplicativo aberto e o histórico ligado, e não inclui o resto do computador.
- Os números dos testes não são comparáveis com os de outros programas.
- Não há teste de placa de vídeo.

## Pendências

- Escolher se os sensores da placa-mãe e a temperatura da CPU serão lidos do LibreHardwareMonitor.
- Validar no computador do usuário o painel sobre um jogo e os testes de desempenho.

## Próxima etapa

O roadmap termina nesta fase. O que vier depois parte da avaliação e do retorno de uso.
