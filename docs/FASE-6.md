# Fase 6: assinatura, relatórios, histórico e bandeja

## Funcionalidades

- **Assinatura de hardware:** um SHA-256 da configuração, calculado no computador e nunca enviado. Uma cópia é guardada na primeira vez e a cada mudança.
- **Comparação:** a configuração atual contra uma assinatura guardada ou aberta de um arquivo, com o que foi adicionado, removido, substituído ou alterado.
- **Relatórios:** HTML, CSV e JSON, com nove tipos prontos e escolha das partes. Números de série, MAC, IP e nomes ficam de fora, a menos que a pessoa peça.
- **Histórico persistente:** em Monitoramento, os gráficos mostram agora, 1 hora, 24 horas, 7 ou 30 dias. A retenção vai de 7 dias a 1 ano, pode ser desligada, e o histórico pode ser apagado.
- **Alertas avançados:** segunda condição ("e também"), avisos do Windows por regra, silenciar por 1 hora e ocorrências guardadas entre aberturas.
- **Bandeja:** abrir, pausar e sair. Fechar a janela pode manter o monitoramento.
- **Abrir com o Windows:** começa só com o ícone na bandeja.
- **Atualizar o mapa de espaço (pedido adicional):** mede de novo só a pasta aberta.

## Arquivos

- Novos: `core/fingerprint.rs`, `monitoring/archive.rs`, `app/{fingerprints,report,exports,past,labels}.rs`, `platform/windows/{tray,startup}.rs`, `ui/{fingerprint,reports}.rs`, `tests/windows_shell.rs`.
- Ampliados: `app/{alerts,settings,state,watch,disk_usage}.rs`, `core/disk_usage.rs`, `monitoring/disk_scan.rs`, `platform/windows/files.rs`, `ui/{mod,alerts,charts,monitoring,settings}.rs`, `main.rs`.
- Removido: `ui/planned.rs`, porque não restam páginas por fazer.

## Bibliotecas

`rusqlite`, com o SQLite embutido, e `sha2`.

## Decisões

47 a 54 em [DECISOES.md](DECISOES.md).

## Testes

- Assinatura estável, comparação, formatos de relatório, privacidade, resumo por minuto, retenção, arquivo corrompido e alertas com duas condições, em qualquer sistema.
- No GitHub Actions, em Windows de verdade: ligar e desligar o início automático, criar e remover o ícone e recusar uma segunda cópia.
- No Wine: abrir escondido, abrir e fechar pela bandeja, menu, segunda cópia e gravação de um relatório pelo diálogo.
- Páginas conferidas em 1366 x 768, com dados simulados. O HTML foi aberto em um navegador.

## Limitações

- Os gráficos de períodos anteriores têm no máximo um ponto por minuto. Picos curtos aparecem no máximo e no mínimo.
- A assinatura muda com uma atualização de BIOS, porque a versão faz parte da configuração.
- O início automático aponta para o lugar do programa. Se o arquivo for movido, abri-lo uma vez no lugar novo corrige o endereço.
- Os avisos seguem o modo "Não perturbe" do Windows.

## Próxima etapa

Fase 7: avaliar Linux e macOS, testes de desempenho e sobreposição em jogos.
