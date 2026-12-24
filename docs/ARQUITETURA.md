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

Não é um coletor, porque só roda quando o usuário pede. `monitoring::disk_scan` percorre as pastas com quatro threads e devolve uma árvore (`core::disk_usage::Tree`). `app::disk_usage` guarda o alvo, o andamento e a pasta aberta; `ui::treemap` calcula e desenha o mapa. Descartar a análise a interrompe.

## Garantias

- **Indisponível nunca vira zero.** O valor de uma leitura fica em `Outcome::Value`. Sem valor, só existe `Outcome::Missing`, com estado e motivo.
- **Falhas são isoladas.** Um pânico encerra só a thread do coletor. Um erro aumenta a espera entre tentativas até 30 s e a recuperação é automática.
- **Dado antigo é identificado.** Após três intervalos sem atualização, a leitura aparece como "Dado antigo". Pausas e falhas interrompem a linha do gráfico.
- **Encerramento limitado.** O aplicativo espera no máximo 2 s pelas threads.

- **Identificadores são sensíveis.** `Metric::is_sensitive` mantém fora do diagnóstico números de série, endereços de rede e nomes escolhidos pelo usuário. A interface só mostra números de série e MAC após um clique.

## Adicionar um coletor

1. Implemente `Collector` em `src/collectors/`, com acesso ao sistema em `src/platform/`.
2. Declare as métricas em `core::metrics::metric`.
3. Inclua o coletor em `collectors::all()`. Ele passa a aparecer no Diagnóstico e nas Configurações.
