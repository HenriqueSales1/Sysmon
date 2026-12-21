# Produto

<!-- impeccable:product-schema 1 -->

## Platform

windows

## Público

Usuários domésticos do Windows que querem entender por que o computador está lento, liberar espaço e manter os aplicativos atualizados.

## Propósito

O Sysmon reúne monitoramento, limpeza e atualizações em um utilitário de desktop. As tarefas comuns devem ser simples de executar, com acesso a informações mais detalhadas quando o usuário quiser investigar um problema.

## Contexto de uso

O aplicativo roda na bandeja do sistema e oferece uma janela com quatro abas: Desempenho, Processos, Aplicativos e Limpeza. A bandeja dá uma visão rápida do consumo de recursos. A janela serve para investigar e executar ações de manutenção.

## Capacidades e limites

- **Desempenho e processos.** A janela apresenta uso da CPU, RAM e disco, dados de GPU quando disponíveis e uma lista de processos por consumo de recursos. O Windows enumera GPUs integradas e dedicadas e fornece o uso e a memória quando o driver expõe esses dados. A leitura opcional de temperatura de GPUs NVIDIA usa a NVML do driver.
- **Limpeza.** O aplicativo estima o espaço recuperável antes da remoção de temporários e caches. Possíveis sobras de aplicativos podem ser revisadas e movidas para a Lixeira. Algumas operações exigem privilégios de administrador.
- **Aplicativos.** O WinGet lista os pacotes instalados que reconhece e permite atualizar ou desinstalar os selecionados após revisão.
- **Dependências.** A interface Tauri usa o WebView2 Runtime do Windows. O aplicativo opera sem o LibreHardwareMonitor. A leitura de temperatura da CPU foi retirada quando a integração com esse serviço foi removida.

## Princípios de produto

- Facilitar o acesso às tarefas mais comuns para quem faz manutenção do próprio computador.
- Oferecer uma visão rápida e dar acesso progressivo aos dados de que o usuário precisa para investigar.
- Mostrar o que pode ser limpo e quanto espaço pode ser recuperado antes de executar a remoção.
