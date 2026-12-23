# Fase 1: fundação

## Funcionalidades

- Navegação lateral recolhível com as 16 páginas, temas claro e escuro, escala da interface.
- Páginas em funcionamento: Dashboard, Sistema, Processador, Memória, Diagnóstico e Configurações. As demais informam a fase prevista e se esta máquina tem as fontes necessárias.
- Coleta real de uso de CPU (total e por thread), memória, identificação da CPU, sistema e consumo do próprio aplicativo.
- Diagnóstico de 18 fontes no Windows, com exportação sem dados pessoais.
- Histórico com mínimo, máximo e média; pausa; intervalo por coletor.
- Log com rotação diária, mantendo sete arquivos.

## Testes executados

- 21 testes automatizados: isolamento e recuperação de coletores, pausa, encerramento, histórico, SMBIOS malformado, configurações corrompidas, formatação e cálculo de uso da CPU.
- clippy sem avisos para Linux e Windows.
- Testes e diagnóstico executados no Windows Server 2025 (GitHub Actions). SMBIOS, WMI, contadores, dispositivos e discos responderam.
- Executável do Windows aberto no Wine, com navegação, troca de tema e encerramento, além de `--diagnostico`. O Wine não implementa parte dos contadores de desempenho; foi usada uma `pdh.dll` substituta que sempre falha.

## Limitações

- **Ainda não testado em uma máquina física.** NVML, ADLX, Intel e a interface com driver de vídeo real dependem disso.
- Executável sem assinatura digital: o SmartScreen pode exibir um aviso.
- Temperatura e consumo da CPU, tensões e ventoinhas não são acessíveis sem driver de kernel (decisão 1).

## Pendências da especificação para fases seguintes

Seleção de idioma, unidades, início automático, bandeja do sistema, alertas, histórico persistente e exportação de relatórios.

## Próxima etapa

Rodar o diagnóstico nos computadores de destino e, com o resultado, implementar a Fase 2: CPU, RAM, GPU, placa-mãe, BIOS e armazenamento.
