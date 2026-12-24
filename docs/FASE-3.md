# Fase 3: telemetria em tempo real

## Funcionalidades

- **Processador:** clock médio, clock mais alto e clock de cada thread; consumo do pacote, quando o Windows expõe o medidor de energia.
- **Placa de vídeo:** uso geral e por motor (3D, Compute, codificação e decodificação), clocks, temperatura, consumo e limite, VRAM em uso, ventoinhas, estado de desempenho e o que está limitando o clock.
- **Discos:** taxas de leitura e gravação e tempo ativo.
- **Rede:** adaptadores, endereços, velocidade do link, totais e taxas de download e upload.
- **Energia:** fonte atual, consumo medido e, em notebooks, carga, desgaste, ciclos e tempo estimado da bateria.
- **Monitoramento:** o usuário escolhe os indicadores. Cada um tem gráfico, mínimo, máximo e média, e o cursor marca o mesmo instante em todos.
- **Dashboard:** os oito indicadores com dados reais, espaço em disco e resumo dos coletores.
- Correções da Fase 2: nome comercial do chipset Intel, motivo da falta do clock máximo, placa repetida e temperatura de discos SATA no diagnóstico, microcódigo falso em máquinas virtuais e revisão "x.x" da placa-mãe.

## Arquivos

- Novos: `core/telemetry.rs`, `collectors/{drive_activity,network,power}.rs`, `platform/windows/{battery,device_io,gpu_sensors,network}.rs`, `app/watch.rs`, `ui/{monitoring,network,power}.rs`.
- Reescritos: `platform/windows/perf.rs`, `ui/{charts,dashboard}.rs`.
- Ampliados: `collectors/{cpu,gpu}.rs`, `monitoring/history.rs`, `app/{state,settings,format}.rs` e as páginas de CPU, GPU e armazenamento.

## Bibliotecas

Nenhuma nova.

## Testes executados

- 41 testes automatizados. Os novos cobrem uso por motor de GPU, taxas de rede, desgaste de bateria, escala dos gráficos e indicadores oferecidos.
- clippy sem avisos para Linux e Windows.
- `--diagnostico` no Wine e no Windows Server do GitHub Actions, que é uma máquina virtual.
- Páginas conferidas em 1366 x 768 com dados simulados, usados só no teste.

## Limitações

- Validado em um computador com i5-13600KF e RTX 3080: clocks de P-cores e E-cores, medidor de energia e sensores da GPU. A GPU só foi vista ociosa.
- Placas AMD e Intel, baterias e computadores com duas placas idênticas não foram testados em hardware real.
- Temperatura da CPU, Vcore e ventoinhas da placa-mãe continuam sem suporte (decisão 1).
- Sinal Wi-Fi ainda não é lido.

## Próxima etapa

A versão 0.4.0 traz dois recursos pedidos pelo usuário. Depois, a Fase 4: página central de sensores, temperaturas detalhadas da GPU e alertas com limites próprios.
