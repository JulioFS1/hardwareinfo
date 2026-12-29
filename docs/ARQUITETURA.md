# Arquitetura

## Camadas

```
ui -> app -> monitoring -> collectors -> platform -> core
```

| Pasta | Responsabilidade |
|---|---|
| `core` | Leitura normalizada, erros, diagnóstico e leitor de SMBIOS. Não conhece o sistema operacional nem a interface. |
| `platform` | APIs de cada sistema. Todo código `unsafe` fica aqui. |
| `collectors` | Um coletor por componente, atrás da trait `Collector`. |
| `monitoring` | Agendador, histórico e execução das verificações de compatibilidade. |
| `app` | Estado central, navegação, configurações, formatação e log. Não depende do egui. |
| `ui` | Telas, tema, ícones e gráficos. Só lê o estado. |

## Fluxo de dados

1. O agendador cria uma thread por coletor e chama `detect`, `inventory` (uma vez) e `sample` (a cada intervalo). Coletores sem intervalo terminam depois do inventário.
2. Os resultados seguem por um canal até `AppState::poll`, chamado a cada quadro. A interface nunca espera por hardware.
3. `MetricStore` guarda a última leitura e o histórico dentro do período configurado. Cada `sample` traz o conjunto completo do coletor; o que deixa de vir, como um disco removido, sai da exibição.

## Análise de espaço em disco

Não é um coletor, porque só roda quando o usuário pede. `monitoring::disk_scan` percorre as pastas com quatro threads e devolve uma árvore (`core::disk_usage::Tree`). `app::disk_usage` guarda o alvo, o andamento e a pasta aberta; `ui::treemap` calcula e desenha o mapa. Descartar a análise a interrompe. "Atualizar" mede só a pasta aberta e troca aquele ramo da árvore. No fim, `platform::program_history` lê as instalações e execuções registradas e `core::program_history::Programs` as liga aos itens da árvore. `app::file_list` filtra e ordena a lista por data, refeita só quando algo muda.

## Dispositivos

Também não é um coletor: a lista tem hierarquia e muda por aviso do sistema, e não por intervalo.

1. `platform::devices` lê todos os dispositivos, presentes ou não. `core::devices` classifica, define o estado e guarda as regras de proteção, tudo testável sem Windows.
2. `monitoring::device_monitor` refaz a lista quando o Windows avisa que algo mudou e, por garantia, a cada minuto. `app::devices` compara duas listas para montar o histórico de mudanças.
3. Uma operação passa por `Inventory::check` duas vezes: ao habilitar o botão e, em `monitoring::device_control`, logo antes de aplicar.
4. Só desativar e reativar exigem administrador. O aplicativo executa a si mesmo com `--dispositivo <operação> <identificador>` para aquela única mudança, e o Windows pede a autorização. A janela principal nunca roda elevada por isso.

## Fechar aplicativos

`app::closing` lista os processos de um aplicativo e fecha os que o usuário marcou, em `platform::windows::closing`. Um processo é reconhecido pelo número e pelo instante de criação, porque o Windows reaproveita números.

## Assinatura, relatórios e histórico

- `core::fingerprint` calcula e compara assinaturas, sem tocar em arquivos. `app::fingerprints` a monta a partir das leituras e guarda uma cópia em `assinaturas/` quando algo muda.
- `app::report` transforma as leituras em HTML, CSV ou JSON; `app::exports` cuida da escolha do arquivo e da gravação, fora da thread da interface.
- `monitoring::archive` é o único que abre `historico.db`. Recebe leituras por um canal, resume por minuto e responde a consultas já agrupadas para o tamanho do gráfico. `app::past` guarda o período escolhido.

## Bandeja e início com o Windows

`platform::windows::tray` mantém o ícone em uma thread com janela invisível e devolve eventos (abrir, pausar, painel flutuante, sair). `ui::HardwareMonitor::background` os trata em `App::logic`, que roda também com a janela escondida. `platform::windows::startup` cuida da chave `Run` e da cópia única. O início automático usa `--minimizado`.

## Painel flutuante, energia e testes

- `app::overlay` transforma as leituras em uma `core::overlay::Scene`, só com textos e tons. `platform::windows::overlay` a desenha em uma janela própria, em outra thread, e `ui::overlay` desenha a mesma cena na prévia.
- `monitoring::archive` soma a energia por dia e por componente; `app::energy` guarda o resumo e calcula o custo.
- `monitoring::benchmark` roda os testes em uma thread que pode ser cancelada. `app::benchmarks` guarda até 20 resultados por componente em `desempenho.json`.

## Sensores internos

`collectors::external` lê os sensores que o Windows não mostra, da fonte escolhida em Configurações. `SensorLink` leva a escolha de `AppState` até a thread do coletor.

Com o PawnIO, `monitoring::cpu_helper` executa o programa como administrador com `--sensores-cpu`. Esse processo abre `platform::CoreSensors` e devolve um `core::cpu_sensor::CpuSample` por pedido. Fechar a conexão o encerra.

Com o LibreHardwareMonitor, o coletor consulta o LibreHardwareMonitor por `platform::local_http`, e `core::external` interpreta a resposta. Com a opção desligada, o mesmo coletor informa por que os sensores faltam.

## Garantias

- **Indisponível nunca vira zero.** O valor de uma leitura fica em `Outcome::Value`. Sem valor, só existe `Outcome::Missing`, com estado e motivo.
- **Falhas são isoladas.** Um pânico encerra só a thread do coletor. Um erro aumenta a espera entre tentativas até 30 s e a recuperação é automática.
- **Dado antigo é identificado.** Após três intervalos sem atualização, a leitura aparece como "Dado antigo". Pausas e falhas interrompem a linha do gráfico.
- **Travamentos deixam rastro.** `core::liveness` guarda a etapa da interface e as consultas em andamento, e um vigia registra no log quem parou de responder. `app::opening` lembra uma abertura que não terminou e troca o OpenGL pelo DirectX 12.
- **Modo seguro.** `core::trial` decide se um coletor ou uma verificação pode começar, um por vez, e guarda no disco o que está em teste. Fora de um notebook, libera tudo.
- **Encerramento limitado.** O aplicativo espera no máximo 2 s pelas threads.

- **Identificadores são sensíveis.** `Metric::is_sensitive` mantém fora do diagnóstico números de série, endereços de rede e nomes escolhidos pelo usuário. A interface só mostra números de série e MAC após um clique.

## Adicionar um coletor

1. Implemente `Collector` em `src/collectors/`, com acesso ao sistema em `src/platform/`.
2. Declare as métricas em `core::metrics::metric`.
3. Inclua o coletor em `collectors::all()`. Ele passa a aparecer no Diagnóstico e nas Configurações.
