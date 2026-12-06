# Changelog

## v0.1.3

- **Aplicativos.** O Gerenciador de pacotes lista os aplicativos reconhecidos pelo WinGet, permite buscar por nome ou ID e atualizar um ou todos. Antes de desinstalar, é possível revisar a seleção de todos os filtros. O relatório detalha falhas por aplicativo.
- **Desempenho.** O gráfico de discos pode mostrar a atividade total ou a de cada disco físico. Leitura e gravação têm legendas e traços próprios. Os gráficos indicam o período exibido.
- **Processos.** A busca e a tabela aparecem primeiro. Os rankings de CPU e memória podem ser expandidos.
- **Limpeza.** As categorias que exigem elevação ficam agrupadas com a ação de reabrir como administrador.
- **Bandeja.** Abrir pelos atalhos da Área de Trabalho ou do menu Iniciar garante a bandeja ativa. Feche o painel pelo **X** e reabra pelo ícone.
- **Versões do Sysmon.** O botão **Baixar nova versão** abre a página da versão no navegador padrão do Windows.

## v0.1.2

### Correções

- **Cache dos navegadores.** Adiciona suporte ao Zen. O Sysmon só limpa o cache depois de confirmar que os navegadores compatíveis foram fechados. O relatório informa quanto foi removido dessa categoria.
- **Ícone no Windows.** A janela define o ícone preto e branco na barra de tarefas, e o instalador usa o mesmo ícone nos atalhos.
- **Barra lateral.** A divisória voltou a aparecer acima da versão e do botão **Verificar versão**, com a barra expandida ou recolhida.
- **Bandeja.** A atualização das informações e o encerramento da bandeja passaram a liberar os recursos do Windows de forma mais previsível.

### Segurança

- **Limpeza de arquivos.** A limpeza preserva arquivos somente leitura e ignora junções do Windows que poderiam levar a outras pastas. O envio de sobras de aplicativos à Lixeira agora usa a opção explícita de reciclagem do Windows.
- **Instalador.** A atualização e a desinstalação pedem que o Sysmon seja fechado. O instalador deixou de encerrar processos Windows pelo nome do executável.
- **Ferramentas do sistema.** PowerShell, WinGet, Limpeza de Disco e a biblioteca NVIDIA NVML são abertos por caminhos explícitos.

### Documentação e compilação

- O README agora inclui o instalador, as instruções de uso e o comando de testes. [Guia de desenvolvimento](docs/development.md)
- O instalador e a integração contínua usam `--locked` para respeitar as versões de dependências registradas no `Cargo.lock`.
