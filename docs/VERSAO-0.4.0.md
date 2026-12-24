# Versão 0.4.0: espaço em disco e uso por aplicativo

Dois recursos pedidos pelo usuário, fora do roteiro original.

## Funcionalidades

- **Armazenamento, aba "Espaço ocupado":** mapa de áreas do que ocupa espaço em todos os discos, em um disco ou em uma pasta escolhida. Clicar em uma pasta abre o conteúdo dela, e o caminho no topo volta. Ao lado, os maiores itens em lista. A análise só lê nomes e tamanhos.
- **Dashboard, "Uso por aplicativo":** os aplicativos que mais usam CPU, RAM, GPU e VRAM. Dá para filtrar por nome (`chrome, -discord`), escolher os recursos, ocultar processos do Windows e mostrar 5, 10 ou 20 linhas. As escolhas ficam gravadas, menos o texto do filtro.

## Arquivos

- Novos: `core/disk_usage.rs`, `monitoring/disk_scan.rs`, `collectors/processes.rs`, `platform/windows/{files,processes}.rs`, `app/{disk_usage,ranking}.rs`, `ui/{app_ranking,disk_map,treemap}.rs`, `tests/disk_scan.rs`.
- Ampliados: `ui/{dashboard,storage}.rs`, `app/{state,settings,format}.rs`, `core/{metrics,telemetry}.rs`.

## Bibliotecas

Nenhuma nova.

## Testes executados

- 51 testes automatizados e um sob demanda, que mede um disco inteiro. Os novos cobrem soma e ordenação das pastas, hard links, divisão do mapa, soma de processos por aplicativo, filtro e ordenação.
- clippy sem avisos para Linux e Windows.
- Páginas conferidas em 1366 x 768, nos temas claro e escuro, com dados simulados.

## Limitações

- Sem executar como administrador, algumas pastas protegidas não podem ser lidas. A página mostra quantas são e quanto espaço ficou fora do mapa.
- O mapa é um retrato do momento da análise. Para atualizar, clique de novo no alvo.
- Só entram discos internos e externos com letra de unidade que o Windows identifica; pastas de rede podem ser escolhidas em "Escolher pasta".
- Com mais de uma placa de vídeo, a lista mostra, para cada aplicativo, a placa em que ele usa mais.

## Próxima etapa

Fase 4: página central de sensores, temperaturas detalhadas da GPU e alertas com limites próprios.
