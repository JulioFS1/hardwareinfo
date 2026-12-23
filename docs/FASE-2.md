# Fase 2: identificação de hardware

## Funcionalidades

- **Processador:** codinome, soquete, microcódigo, núcleos de desempenho e de eficiência, caches, clocks base, máximo e de barramento.
- **Memória:** desenho dos slots; por módulo, capacidade, tecnologia, fabricante, código, velocidades nominal e configurada, tensão, ranks e banda teórica; memória confirmada, instalada e reservada.
- **Placa de vídeo:** uma entrada por placa física, com driver, link PCIe atual e máximo, VRAM e, em placas NVIDIA, arquitetura, VBIOS, shaders, barramento da memória e Resizable BAR.
- **Placa-mãe e BIOS:** fabricante, modelo, chipset, slots de expansão, versão e data da BIOS, modo de inicialização, Secure Boot e TPM.
- **Armazenamento:** modelo, firmware, barramento, capacidade, volumes e saúde. Discos conectados ou removidos aparecem no ciclo seguinte (30 s por padrão).
- Números de série ficam ocultos até um clique e nunca entram no diagnóstico.
- O diagnóstico agora inclui o inventário, sem nome do computador nem dos volumes.

## Arquivos

- Novos: `core/{hardware,drive_health}.rs`, `collectors/{batch,gpu,motherboard,storage}.rs`, `platform/unsupported.rs`, `platform/windows/{devnode,registry}.rs`, `ui/{gpu,motherboard,storage}.rs`.
- Reescritos: `platform/windows/{firmware,gpu,storage}.rs`, `collectors/memory.rs`, `ui/memory.rs`.
- Ampliados: `core/{metrics,smbios}.rs`, `collectors/cpu.rs`, `monitoring/{scheduler,history}.rs`, `app/state.rs` e as páginas existentes.

## Bibliotecas

`nvml-wrapper` 0.13, só no Windows.

## Testes executados

- 34 testes automatizados. Os novos cobrem módulos de memória do SMBIOS, saúde de NVMe e SATA, identificadores PCI, remoção de discos e coletores só de inventário.
- clippy sem avisos para Linux e Windows.
- `--diagnostico` no Wine e no Windows Server do GitHub Actions, que é uma máquina virtual.
- Páginas conferidas em 1366 x 768 com dados simulados, usados só no teste.

## Limitações

- **Ainda não validado em máquina física nesta fase.** NVML, saúde dos discos e SMBIOS de uma placa real dependem disso.
- Latências, XMP, EXPO e modo de canal da memória ficam no SPD, inacessível sem driver de kernel.
- Clocks anunciados vêm do CPUID, que só a Intel preenche. Nos demais aparece o clock nominal do registro do Windows.
- Codinome e soquete vêm de tabelas; modelos fora delas aparecem sem codinome.
- Arquitetura, VBIOS e shaders só em placas NVIDIA nesta fase.
- O disco pode negar os indicadores de saúde a um usuário comum. Adaptadores USB e RAID em geral não os repassam.

## Próxima etapa

Conferir o diagnóstico no computador de destino e decidir sobre o driver de kernel (decisão 1). Depois, a Fase 3: telemetria em tempo real.
