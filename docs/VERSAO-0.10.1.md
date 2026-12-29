# Versão 0.10.1: travamento ao abrir

Relato do usuário: ao tentar abrir em um notebook, o programa trava. **A causa ainda não foi confirmada.** Esta versão trata as suspeitas encontradas no código e registra onde a abertura para.

## Mudanças

- Se uma abertura com OpenGL não termina, a próxima usa DirectX 12. O modo que funcionou é mantido.
- Uma falha ao criar a janela aparece em um aviso do Windows, com a opção de tentar no outro modo. Antes, o programa fechava sem dizer nada.
- Uma cópia travada não impede mais, em silêncio, que outra abra. Um aviso explica como finalizá-la.
- O ícone da bandeja e o painel flutuante têm 5 s para iniciar. Antes, a janela esperava por eles sem limite.
- O log registra cada etapa da abertura, a placa de vídeo que desenha a janela e qualquer consulta parada há mais de 10 s.

## Arquivos

- Novos: `core/liveness.rs`, `app/opening.rs`, `tests/windows_directx.rs`.
- Ampliados: `main.rs`, `ui/mod.rs`, `monitoring/scheduler.rs`, `platform/windows/{startup,tray,overlay}.rs`.

## Bibliotecas

wgpu 30, só no Windows e só com DirectX 12.

## Decisões

63 e 64 em [DECISOES.md](DECISOES.md).

## Testes

- Troca de modo depois de uma abertura interrompida, e detecção de interface parada.
- No Wine: abertura normal, cópia travada, e falha do DirectX com volta ao OpenGL.
- No Windows do GitHub Actions: abertura da janela com DirectX 12, desenhado por software.

## Limitações

- A troca só acontece na segunda abertura: se a primeira travar, é preciso finalizar o programa e abrir de novo.
- Se o Windows inteiro travar, a causa pode ser um driver, e o log mostra só a última etapa gravada.
