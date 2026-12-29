# Registro de decisões técnicas

1. **Sem driver de kernel.** Temperatura do pacote da CPU, Vcore, consumo da CPU e ventoinhas da placa-mãe exigem acesso a MSRs ou ao Super I/O. O Windows só permite isso a drivers de kernel, que a seção 8 restringe. O aplicativo os mostra como "Não suportado". O consumo é exceção: ver a decisão 18.
2. **Uso de CPU lido do kernel.** No teste sem contadores de desempenho, a `sysinfo` devolveu 0 % em vez de erro. A leitura passou a usar `NtQuerySystemInformation`, que informa a falha. Cobre um grupo de até 64 threads.
3. **Clock da CPU por contadores de desempenho.** É o clock nominal de cada thread multiplicado pelo desempenho relativo que o processador mede. A frequência da `sysinfo` não separa clock nominal de efetivo, o que a seção 3.2 proíbe confundir.
4. **egui com OpenGL (`glow`).** Executável e uso de memória menores que com `wgpu`. Depende de OpenGL 2.0 ou superior, presente nos drivers dos três fabricantes. Pode falhar em área de trabalho remota ou máquina virtual sem aceleração.
5. **NVML por `nvml-wrapper`.** A Fase 1 usava quatro funções por `libloading`; a lista cresceu na Fase 2. A biblioteca é carregada pelo caminho completo de `System32` (decisão 6).
6. **DLLs de fabricantes só de `System32`.** Evita executar uma DLL plantada na pasta do programa.
7. **Threads em vez de `tokio`.** As APIs de hardware são bloqueantes e os coletores são poucos.
8. **`windows` 0.62 e não a versão mais nova.** É a mesma usada por `sysinfo` e `wmi`, o que evita compilar duas cópias.
9. **Ícones próprios.** Desenhados no código em uma grade de 24 x 24. A imagem de referência é de um banco de imagens e serviu só para o estilo.
10. **Gráficos próprios, sem `egui_plot`.** Precisávamos de lacunas e de poucos elementos; são cerca de 200 linhas.
11. **Interface em português.** Os nomes em inglês da seção 4.6 foram traduzidos. A seleção de idioma fica para depois.
12. **Rede, Energia e Monitoramento na Fase 3.** O roadmap não atribui fase às duas primeiras; ficam junto com a telemetria.
13. **Placas de vídeo enumeradas pelo PCI.** A DXGI listou a mesma placa duas vezes em um computador real. A lista vem dos dispositivos PCI presentes; DXGI e NVML só completam os dados.
14. **Saúde de discos sem acesso de escrita.** NVMe usa a página de log 02h e SATA usa `IOCTL_STORAGE_PREDICT_FAILURE`. Evita comandos ATA diretos, que exigem administrador.
15. **"Sem alertas" em vez de "saudável".** Os indicadores do disco não garantem que ele não vai falhar.
16. **Coletores só de inventário.** Placa-mãe e placas de vídeo são lidas uma vez e a thread termina.
17. **Uso de GPU por motor pelos contadores do Windows.** Serve a qualquer fabricante. Em placas NVIDIA, o uso geral, os clocks, a temperatura, o consumo e as ventoinhas vêm da NVML. Com duas placas idênticas, o Windows não diz a qual a leitura pertence, então ela fica como "Não suportado".
18. **Consumo da CPU pelo medidor de energia do Windows.** Alguns computadores expõem o contador "Energy Meter", que dispensa driver próprio e elevação. Onde ele não existe, o consumo aparece como "Não suportado".
19. **Placas AMD e Intel pelos dados que o driver entrega ao Windows.** São os mesmos do Gerenciador de Tarefas: temperatura, ventoinha, clock da memória e consumo relativo. Evita integrar ADLX e a biblioteca da Intel sem hardware para testar.
20. **Um gráfico por indicador, com cursor compartilhado.** Comparar componentes em um só gráfico exigiria sobrepor unidades diferentes. A escala de tempo é a mesma em todos.
21. **"Não informado" separado de "Não suportado".** O primeiro vale quando a fonte respondeu e deixou o campo em branco.
22. **Endereços IP e MAC fora do diagnóstico.** O MAC também fica oculto na tela até um clique.
23. **Espaço em disco pelo tamanho ocupado, em uma leitura por pasta.** O Windows devolve nomes, tamanhos e identificadores juntos, sem abrir os arquivos. Um arquivo que só existe na nuvem ocupa zero, e um hard link conta uma vez, na primeira pasta em que aparece. Junções não são seguidas, para não contar em dobro. Arquivos comprimidos pelo Windows (CompactOS) aparecem na listagem sem ocupar espaço, então só o tamanho deles é consultado um a um.
24. **Arquivos menores que 1 MiB somados por pasta.** Limita a memória em discos com milhões de arquivos.
25. **Diferença explicada, não escondida.** Se o mapa somar menos do que o Windows informa como ocupado, a página mostra quanto ficou de fora e por quê.
26. **Lista de processos direto do kernel.** Uma consulta traz todos os processos, inclusive os que um usuário comum não pode abrir. A memória privada e os tempos ficam em campos que o SDK declara como reservados, estáveis desde o Windows Vista.
27. **Memória do aplicativo é a privada.** É o critério do Gerenciador de Tarefas. Por isso a soma dos aplicativos é menor que o uso total, que inclui memória compartilhada e do kernel.
28. **Uso de GPU por aplicativo é o do motor mais ocupado.** O total da placa vem da NVML, que mede de outra forma. Com a placa ociosa e em clock baixo, os dois números podem diferir.
29. **Nomes de aplicativos fora do diagnóstico e sem histórico.** Revelam o que a pessoa usa.
30. **DLLs do sistema só de System32 também na carga do programa.** O executável usa `/DEPENDENTLOADFLAG:0x800`, que completa a decisão 6.
31. **Alertas sem limites prontos.** A seção 3.6 veta limites térmicos universais. O aplicativo oferece o limite que o driver da placa de vídeo ou o disco informa; para o resto, o usuário escolhe.
32. **Histerese nos alertas.** O valor precisa ficar além do limite pelo tempo escolhido e, para o alerta terminar, recuar uma margem (3 °C, 2 pontos percentuais ou 3 % do limite) pelo mesmo tempo. A falta de leitura não encerra um alerta.
33. **Zonas térmicas pelos contadores do Windows.** O WMI só as mostra a administradores. São valores do firmware, que podem ser fixos e não equivalem à temperatura da CPU.
34. **Hotspot, tensão e temperatura da VRAM em placas NVIDIA de consumo.** A NVML não os oferece, e as funções que outros programas usam não são documentadas. Ficam como "Não suportado".
35. **Limitação da CPU pelo desempenho permitido.** O contador mostra que há um limite, mas não se a causa é energia ou temperatura.
36. **Desativar vale até reiniciar, por padrão.** É o comportamento do Windows 10 e 11 quando não se pede o contrário, e serve de saída se a pessoa perder o vídeo ou o teclado. A opção permanente fica ao lado.
37. **Elevação para uma única operação.** O aplicativo se executa como administrador só para aquela mudança. Rodar tudo elevado exporia a coleta inteira sem necessidade.
38. **Proteção por dependência.** Não basta proteger o disco: desativar a controladora em que ele está tem o mesmo efeito. A regra olha o dispositivo e tudo o que depende dele. São bloqueados discos, componentes do sistema e de segurança, e o último vídeo, teclado ou mouse ativo.
39. **Todo armazenamento é protegido, e não só o do sistema.** É mais restritivo que a seção 3.8, mas dispensa adivinhar de qual disco o Windows depende. Para unidades removíveis existe a opção de ejetar.
40. **Desinstalação de dispositivos fora desta versão.** A seção 3.8 a coloca em uma etapa avançada. O botão "Abrir no Windows" leva à janela em que ela existe.
41. **Identificador do dispositivo oculto quando revela a unidade.** O fim dele pode ser o número de série ou o endereço Bluetooth. No diagnóstico entram só quantidades.
42. **Fechar aplicativos primeiro com um pedido.** "Fechar" equivale ao botão X da janela. "Forçar" é um segundo passo, com aviso de perda. Tudo o que está na pasta do Windows é protegido, mesmo o que o Gerenciador de Tarefas deixaria encerrar.
43. **Sem elevação para fechar aplicativos.** O que foi aberto como administrador é recusado com explicação.
44. **Data de instalação só quando registrada.** O Windows guarda a data de cada programa, não a de cada arquivo. Um arquivo na pasta de um programa registrado recebe a data dele; os demais mostram a criação no disco, em cinza e com a explicação ao passar o mouse.
45. **Última execução pelos registros do Windows, e não pelo último acesso.** A data de último acesso muda com antivírus e cópias, e pode estar desligada. São usados o UserAssist (programas abertos pelo Explorer) e o registro de atividade do serviço BAM, que cobre os últimos dias e pode exigir administrador. Nenhum dos dois formatos é documentado. Sem registro, aparece "Não informado".
46. **Programas de qualquer tamanho na análise.** Arquivos abaixo de 1 MiB são somados por pasta para limitar a memória, mas os `.exe` ficam de fora da soma, para a lista por data ser útil.
47. **"Atualizar" mede só a pasta aberta.** O resultado é encaixado no mapa anterior, e as pastas acima são recalculadas. Um hard link que já tinha sido contado fora da pasta passa a contar também nela, uma diferença pequena que some na próxima análise completa.
48. **Assinatura sem identificadores.** O SHA-256 cobre modelos, versões, capacidades e IDs de fabricante. Não entram número de série, MAC, UUID nem unidades removíveis, então dois computadores iguais têm a mesma assinatura. Ela descreve a configuração e não serve para autenticar.
49. **Assinatura guardada só quando completa.** Se uma fonte falhou, a página diz qual, e nada é gravado. Assim uma falha de leitura não aparece como peça removida.
50. **Histórico em SQLite, com um resumo por minuto.** São guardados mínimo, máximo e média de cada indicador, em uma thread própria. Um valor por segundo ocuparia 60 vezes mais. Nomes de aplicativos não são gravados. Um arquivo corrompido é renomeado e um novo começa.
51. **Relatórios sem identificadores por padrão.** Incluir tudo é uma escolha explícita. Os aplicativos abertos nunca entram. No CSV, textos que uma planilha executaria como fórmula são neutralizados; no HTML, tudo é escapado e não há scripts.
52. **Bandeja com `Shell_NotifyIcon`, sem biblioteca.** Uma janela invisível em uma thread própria responde mesmo com a principal escondida. Logo após o logon, a barra de tarefas pode recusar o ícone, então há novas tentativas a cada 2 s; se em 1 minuto ele não aparecer, a janela volta sozinha.
53. **Fechar a janela encerra, por padrão.** Continuar na bandeja e abrir com o Windows só valem se a pessoa ligar. A abertura automática usa a chave `Run` do usuário, que dispensa administrador, e respeita quem a desligou no Gerenciador de Tarefas.
54. **Uma cópia por vez.** Duas gravariam no mesmo histórico. Abrir de novo traz a janela que já existe; se a versão for outra, a antiga encerra e dá lugar à nova.
55. **Painel flutuante em uma janela comum do Windows.** É uma janela em camadas, sempre no topo, que ignora cliques. Não injeta código nem lê a memória de outros programas, o que poderia acionar um anticheat. Em troca, não aparece em tela cheia exclusiva nem mostra quadros por segundo.
56. **Energia calculada pelas médias por minuto do histórico.** Só entram minutos com leitura, e a página mostra quanto tempo foi medido. O total cobre processador e placa de vídeo e não tenta estimar o consumo na tomada.
57. **Testes de desempenho em unidades reais, sem pontuação.** GB/s, GFLOPS e operações por segundo dizem o que foi medido. A comparação só acontece com o mesmo componente e o mesmo método, que tem um número de versão.
58. **Teste de disco com um arquivo temporário de 1 GiB, sem o cache do Windows.** O arquivo é criado com a opção de apagar ao fechar, então some mesmo se o programa for encerrado. Os testes só rodam quando a pessoa pede.
59. **Linux, macOS, ADLX e IGCL avaliados, e não implementados.** Falta hardware para validar os valores. A análise está em [AVALIACAO-FASE-7.md](AVALIACAO-FASE-7.md).
60. **Sensores de kernel pelo LibreHardwareMonitor, desligado por padrão.** O aplicativo continua sem driver e só consulta `127.0.0.1`. O conteúdo é tratado como não confiável: há limites de tamanho, de tempo e de quantidade, e valores impossíveis aparecem como "Sensor ausente". Com o programa fechado, a leitura é "Indisponível agora", e uma nova tentativa ocorre a cada 10 s.
61. **Temperatura da CPU pelo PawnIO, em um auxiliar separado.** O driver só atende a administradores. Em vez de elevar a janela inteira, o programa executa a si mesmo para esta única leitura. Os dois conversam em `127.0.0.1`, com uma senha aleatória por execução, e o auxiliar não aceita comandos. O pedido de autorização só aparece com a janela visível e não se repete sozinho.
62. **Módulo oficial do PawnIO embutido, sem modificação.** O driver recusa módulos sem a assinatura do projeto. O usado só lê registradores de uma lista. O instalador do driver não acompanha o programa: a pessoa o baixa do site oficial.
63. **DirectX 12 quando o OpenGL falha na abertura.** Um driver de vídeo pode travar sem devolver um erro, então a tentativa é gravada em `abertura.txt` antes de começar. Se ela não terminou, a próxima usa o outro modo, e o que funcionou é mantido. A janela é considerada boa depois de 20 s de uso ou ao ser fechada normalmente.
64. **Um vigia só para o log.** Uma thread percebe quando a interface ou uma consulta para de responder e registra a etapa. Ela não encerra nada. Se uma cópia travada impede outra de abrir, a nova avisa e pede que a pessoa a finalize no Gerenciador de Tarefas.
65. **Modo seguro em notebooks.** Um deles travou por inteiro quando todas as consultas começaram juntas. Agora elas são liberadas uma a uma, com autorização, e a que estava em andamento quando o computador parou fica desligada. A anotação vai para o disco antes da consulta, porque depois não há quem a grave. Computadores sem bateria seguem como antes.

## Bibliotecas

| Biblioteca | Uso | Licença |
|---|---|---|
| eframe 0.38 | Interface | MIT ou Apache-2.0 |
| wgpu 30 (só DirectX 12) | Modo gráfico alternativo no Windows | MIT ou Apache-2.0 |
| sysinfo 0.40 | Memória, sistema e processo | MIT |
| windows 0.62, wmi 0.18 | APIs do Windows | MIT ou Apache-2.0 |
| windows-registry 0.101 | Programas instalados e início com o Windows, no Registro | MIT ou Apache-2.0 |
| rusqlite 0.44 (com SQLite embutido) | Histórico em disco | MIT; SQLite em domínio público |
| sha2 0.11 | Assinatura de hardware | MIT ou Apache-2.0 |
| raw-cpuid 11 | Identificação da CPU | MIT |
| nvml-wrapper 0.13 | Placas NVIDIA | MIT ou Apache-2.0 |
| libloading 0.9 | Bibliotecas dos demais fabricantes | ISC |
| serde, serde_json, thiserror, chrono, directories | Dados, erros, datas e pastas | MIT ou Apache-2.0 |
| Módulo IntelMSR do PawnIO.Modules | Temperatura da CPU, com o PawnIO instalado | LGPL-2.1 |
| tracing, tracing-subscriber, tracing-appender | Log | MIT |
| winresource (compilação) | Ícone e manifesto | MIT |
