# Changelog

## v0.1.3

### Novidades

- [NOVO] A aba **Atualizações** passou a se chamar **Aplicativos**. O Gerenciador de pacotes lista os aplicativos instalados que o WinGet reconhece, permite buscar por nome ou ID e filtrar os que têm atualização disponível.
- [NOVO] É possível selecionar vários aplicativos para desinstalar. Antes de confirmar, você pode revisar todos os nomes, inclusive os que ficaram fora do filtro. Ao final, o relatório indica o resultado de cada remoção.
- [NOVO] Em **Desempenho**, você pode alternar entre **Todos os discos** e cada disco físico. Cada disco tem histórico próprio, com linha contínua para leitura e tracejada para gravação. Os gráficos também indicam o período exibido.
- [NOVO] Em **Processos**, os rankings de CPU e memória ficam recolhidos até você abri-los, deixando mais espaço para a tabela. Tanto em **Processos** quanto em **Aplicativos**, **Limpar busca** devolve o foco ao campo.
- [NOVO] Em **Limpeza**, as categorias que exigem permissão de administrador ficam agrupadas junto ao botão **Reabrir como administrador**.
- [NOVO] A interface passou a expor ao Windows os nomes das abas, os campos de busca e os dados de cada processo para uso por tecnologias assistivas.

### Correções

- [CORRIGIDO] Ao abrir o Sysmon pelos atalhos da Área de Trabalho ou do menu Iniciar, fechar a janela pelo **X** mantém o aplicativo na bandeja. Um duplo clique no ícone reabre o painel.
- [CORRIGIDO] O botão **Baixar nova versão** voltou a abrir a página de releases do GitHub no navegador padrão, com a barra lateral expandida ou recolhida.
- [CORRIGIDO] A rolagem da tabela de processos agora acompanha a altura real das linhas. Nomes longos aparecem com reticências e podem ser lidos por inteiro ao passar o ponteiro.
