# Avaliação da Fase 7

O que o roadmap pede para avaliar, o que entrou na versão 0.8.0 e o que ficou de fora, com o motivo. Pesquisa feita em 24/12/2026.

| Item | Resultado |
|---|---|
| Overlay de monitoramento | Feito: painel flutuante |
| Monitoramento avançado de energia | Feito: energia e custo por período |
| Benchmarks | Feito: processador, memória e disco |
| Sensores adicionais | Feito na [versão 0.9.0](VERSAO-0.9.0.md), pelo LibreHardwareMonitor |
| Outros fabricantes de GPU | Adiado até haver uma placa para testar |
| Linux | Viável, em uma versão própria |
| macOS | Não recomendado agora |

## Sensores adicionais

Temperatura da CPU, tensões e ventoinhas da placa-mãe só podem ser lidas por um driver de kernel. A especificação veta um driver próprio e a instalação de drivers pelo aplicativo. Restam estas opções:

| Opção | A favor | Contra |
|---|---|---|
| Não ler (situação atual) | Nenhum risco | "Não suportado" nesses campos |
| Ler do LibreHardwareMonitor, se a pessoa já o usa | O aplicativo continua sem driver e só consulta um endereço do próprio computador | Exige instalar e manter outro programa aberto, com o servidor web dele ligado |
| Ler do HWiNFO | Programa muito usado | A versão gratuita limita a memória compartilhada a 12 horas |
| Usar o driver PawnIO diretamente | Dispensa outro programa | Exige instalar um driver e rodar como administrador |

O LibreHardwareMonitor atual lê esses sensores com o PawnIO, que substituiu o WinRing0, driver com falhas de segurança conhecidas. **O anticheat da FACEIT bloqueava o PawnIO** na última informação encontrada, de setembro de 2026. Isso importa para quem joga nessa plataforma e vale também para a segunda opção.

Recomendação: a segunda opção, desligada por padrão. Cada leitura traria a origem "LibreHardwareMonitor", e os campos ficariam sem leitura quando ele estivesse fechado. O usuário escolheu esta opção, que está na [versão 0.9.0](VERSAO-0.9.0.md).

## Outros fabricantes de GPU

Placas AMD e Intel já mostram uso, memória, temperatura e o que mais o driver entrega ao Windows (decisão 19). As bibliotecas dos fabricantes acrescentariam consumo em watts, hotspot e outros dados:

- **AMD:** ADLX, com interface em C.
- **Intel:** IGCL, com telemetria de energia, temperatura, frequência e ventoinhas.

As duas podem ser carregadas só quando existem, como já é feito com a NVML. O que falta é uma placa de cada fabricante: sem ela, não há como saber se um valor está certo. Antes de começar, conferir também a licença de cada SDK.

## Linux

A interface, o histórico, os alertas, os relatórios, o mapa de espaço e os testes de desempenho já compilam e passam nos testes no Linux. Faltam os coletores:

- **Sem administrador:** processador, memória, discos, rede e bateria em `/proc` e `/sys`; temperaturas e ventoinhas em `hwmon`, inclusive a da CPU, sem driver adicional; NVIDIA pela NVML; AMD em `/sys/class/drm`.
- **Só com administrador:** consumo da CPU, restrito desde a falha CVE-2020-8694, números de série e saúde dos discos.
- **Diferentes:** bandeja, painel flutuante (no Wayland um programa não escolhe a própria posição), abertura automática e controle de dispositivos.

Recomendação: viável como uma versão própria, começando pela telemetria. Precisa de um computador com Linux para validar sensores e placa de vídeo.

## macOS

Nos Macs com Apple Silicon, temperatura e consumo vêm de APIs privadas da Apple. O projeto macmon mostra que funciona sem administrador, mas elas já mudaram entre versões do sistema. Distribuir sem avisos exige conta paga de desenvolvedor, e não há um Mac para testar.

Recomendação: não fazer agora.

## Fontes

- [PawnIO](https://github.com/namazso/PawnIO) e [bloqueio pela FACEIT](https://github.com/namazso/PawnIO.Setup/issues/1)
- [Versões do LibreHardwareMonitor](https://github.com/LibreHardwareMonitor/LibreHardwareMonitor/releases) e [leitura pelo servidor web](https://home-assistant.io/integrations/libre_hardware_monitor)
- [Substituição do WinRing0 no OpenRGB](https://gitlab.com/CalcProgrammer1/OpenRGB/-/merge_requests/2885)
- [Limite de 12 horas do HWiNFO](https://www.hwinfo.com/forum/threads/what-happens-to-the-shared-memory-limit-for-plugins-when-the-pro-license-expires.8782/)
- [ADLX](https://gpuopen.com/manuals/adlx/) e [IGCL](https://intel.github.io/drivers.gpu.control-library/Control/INTRO.html)
- [CVE-2020-8694](https://bugzilla.redhat.com/show_bug.cgi?id=1828580)
- [macmon](https://github.com/vladkens/macmon)
