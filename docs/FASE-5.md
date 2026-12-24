# Fase 5: gerenciamento de dispositivos

## Funcionalidades

- **Inventário:** todos os dispositivos presentes e os que já estiveram no computador, em 21 categorias, com fabricante, modelo, identificadores, driver, localização, energia e datas.
- **Árvore de conexão:** quem está ligado a quem, com busca que mantém o caminho até o resultado.
- **Estados:** funcionando, com problema, desativado, desconectado, não presente, driver ausente, driver com erro e desconhecido, com a explicação do código do Windows.
- **Conexão e desconexão:** a lista se atualiza sozinha, e as mudanças ficam registradas até o aplicativo fechar.
- **Operações:** desativar (até reiniciar ou até reativar), reativar, ejetar com segurança, copiar identificadores e abrir as propriedades no Windows. As que alteram algo mostram o impacto e pedem confirmação.
- **Fechar aplicativos (pedido adicional):** um clique em um item de "Uso por aplicativo", no Dashboard, lista os processos e permite fechar ou forçar o encerramento.
- **Correção:** o consumo da RAM dizia que o Windows não tinha o medidor. Quando ele existe e só registra zero, a mensagem agora diz isso.

### Versão 0.6.1

- **Copiar:** a biblioteca gráfica estava compilada sem acesso à área de transferência do sistema, então toda cópia só valia dentro do aplicativo. Agora funciona, com o aviso "Copiado".
- **Seleção de texto:** valores podem ser selecionados com o mouse. Um clique copia; onde o clique tem outra função, o botão direito oferece "Copiar".
- **Botões sem reticências:** "Forçar…" parecia um texto cortado e virou "Forçar encerramento".
- **Atualizar o mapa de espaço:** mede de novo o mesmo alvo, com o mapa anterior na tela e a mesma pasta aberta.

### Versão 0.6.2

- **Lista por data:** em Armazenamento, Espaço ocupado, a lista mostra tamanho, instalação, modificação e última execução. Um clique no título ordena. Pode incluir subpastas e mostrar só programas. As origens das datas estão nas decisões 44 a 46.

## Arquivos

- Novos: `core/devices.rs`, `platform/windows/{devices,closing,shell}.rs`, `monitoring/{device_monitor,device_control,task}.rs`, `app/{devices,closing}.rs`, `ui/{devices,closing}.rs`, `tests/devices.rs`.
- Ampliados: `platform/windows/{devnode,processes,system,files,perf}.rs`, `app/{state,disk_usage,navigation}.rs`, `ui/{widgets,app_ranking}.rs`, `main.rs`.

## Bibliotecas

Nenhuma nova.

## Decisões

36 a 43 em [DECISOES.md](DECISOES.md).

## Testes

- Regras de proteção, estados, categorias, identificadores, mudanças, busca na árvore e resultado de fechamento, em qualquer sistema.
- No Windows: leitura da lista real, proteção do disco e encerramento de um processo criado pelo teste.
- No GitHub Actions: um dispositivo da máquina temporária é desativado e reativado de verdade.
- Páginas conferidas em 1366 x 768, nos temas claro e escuro, com dados simulados.

## Limitações

- Mudanças sem aviso do Windows, como um fone Bluetooth fora de alcance, podem levar até um minuto para aparecer.
- Um mouse com teclas programáveis pode contar como teclado, e a regra do último teclado não percebe a diferença. A janela de confirmação avisa do risco.
- Aplicativos abertos como administrador não podem ser fechados por aqui.
- A remoção segura e o pedido de autorização do Windows dependem de teste em computador físico.

## Próxima etapa

Fase 6: assinatura de hardware, comparação, relatórios, histórico persistente e bandeja.
