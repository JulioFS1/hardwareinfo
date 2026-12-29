# Versão 0.10.2: modo seguro para notebooks

Relato do usuário: ao abrir a 0.10.0 em um notebook, o Windows inteiro travou. O PawnIO não estava instalado. O log mostra a janela já criada e para quando os coletores começam a consultar as peças, todos ao mesmo tempo. **Ainda não se sabe qual consulta travou**: em um travamento assim, as últimas linhas do log podem não chegar ao disco.

## Mudanças

- Em um computador com bateria, só as leituras básicas começam ligadas: sistema, memória e consumo do próprio aplicativo.
- "Testar as outras leituras" libera uma por vez, depois de um aviso para salvar o que estiver aberto. Leva cerca de um minuto.
- Cada leitura é anotada em `leituras.json`, com gravação forçada no disco, antes de começar. Se o computador parar, ela fica desligada na próxima abertura, junto com as que usam o mesmo driver, e o teste segue com as demais.
- Se o travamento vier nos 5 minutos seguintes ao teste, todas voltam a ficar desligadas.
- `--modo-seguro` faz o mesmo em um computador sem bateria.

## Arquivos

- Novos: `core/trial.rs`, `ui/safe_mode.rs`, `tests/safe_mode.rs`.
- Ampliados: `main.rs`, `app/{opening,state}.rs`, `core/compat.rs`, `monitoring/{scheduler,probes,device_monitor}.rs`, `platform/windows/{battery,gpu,gpu_sensors}.rs`, `ui/{mod,widgets}.rs`.

## Decisões

65 em [DECISOES.md](DECISOES.md).

## Testes

- Espera pela autorização, culpa da leitura mais recente, nova tentativa e saída normal.
- No Wine: abertura em modo seguro, programa derrubado durante um teste, e reabertura com aquela leitura desligada.
- Nenhum teste reproduziu o travamento do notebook.

## Limitações

- O teste ainda pode travar o computador uma vez por leitura com defeito.
- Encerrar o programa à força durante o teste também desliga a leitura em andamento. "Tentar de novo" a libera.
