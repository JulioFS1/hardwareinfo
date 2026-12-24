# Fase 4: sensores avançados e alertas

## Funcionalidades

- **Sensores:** página única com temperaturas, tensões, ventoinhas, consumo e limitação de desempenho de todos os componentes. Cada sensor tem valor atual, mínimo, máximo, média e origem; um clique mostra o histórico. O que não pode ser lido aparece à parte, com o motivo.
- **Novas leituras:** consumo dos núcleos da CPU e da memória RAM (quando o Windows expõe), desempenho permitido da CPU, zonas térmicas do firmware sem exigir administrador, temperatura da memória em placas que a informam, e os limites de temperatura definidos pela placa de vídeo e pelo disco.
- **Alertas:** limites próprios para qualquer sensor ou uso de componente, em quatro níveis, com tempo mínimo e histerese. Os ativos aparecem no cabeçalho de todas as páginas, e as ocorrências ficam listadas até o aplicativo fechar. Um botão cria os alertas com os limites do fabricante.

- **Correção no mapa de espaço (0.5.1):** arquivos do Windows comprimidos pelo sistema contavam como zero. Em um Windows Server de teste, isso escondia o espaço de cerca de 50 mil arquivos.

## Arquivos

- Novos: `app/{alerts,sensors}.rs`, `collectors/thermal.rs`, `ui/{alerts,sensors}.rs`.
- Ampliados: `platform/windows/{perf,gpu_sensors,storage}.rs`, `collectors/{cpu,gpu,motherboard,storage}.rs`, `app/{state,settings,watch}.rs`, `ui/{shell,gpu,storage}.rs`.

## Bibliotecas

Nenhuma nova.

## Testes executados

- 53 testes automatizados. Os novos cobrem picos curtos, oscilação em torno do limite, falta de leitura e remoção de uma regra ativa.
- clippy sem avisos para Linux e Windows.
- Páginas conferidas em 1366 x 768 com dados simulados.

## Limitações

- Temperatura da CPU, Vcore e sensores da placa-mãe exigem driver de kernel (decisão 1).
- Hotspot e tensão da GPU não têm interface pública (decisão 34).
- Os alertas aparecem só dentro do aplicativo, e só enquanto ele está aberto.
- As novas leituras ainda não foram validadas em máquina física.

## Próxima etapa

Fase 5: gerenciamento de dispositivos.
