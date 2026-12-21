# Changelog

## v0.2.0

### Novidades

- [NOVO] Migração da interface para Tauri e WebView2, utilizando CSS e Tailwind.
- [NOVO] Reformulação visual das quatro abas, com tipografia, espaçamentos, animações e temas aprimorados.
- [NOVO] Gráficos interativos de CPU, GPU, memória e discos, com consulta de valores históricos.
- [NOVO] Gráfico de setores na aba Limpeza, exibindo a distribuição do espaço ocupado por categoria.
- [NOVO] Estimativa dinâmica do espaço selecionado para limpeza, revisão antes da exclusão e relatório das remoções confirmadas.
- [NOVO] Revisão de possíveis pastas residuais de aplicativos, com opção de movê-las para a Lixeira.
- [NOVO] Seleção em lote de aplicativos, com contagem individual para atualização e desinstalação.
- [NOVO] Exibição opcional de detalhes técnicos e identificação de pacotes homônimos.
- [NOVO] Solicitação de permissões administrativas conforme a necessidade da operação.
- [NOVO] Integração do WebView2 Runtime ao instalador, que mantém as preferências existentes.

### Correções

- [CORRIGIDO] Reformulação do gerenciamento da janela e da bandeja do sistema.
- [CORRIGIDO] Melhor tratamento de falhas na leitura do inventário do WinGet.
- [CORRIGIDO] Validação dos arquivos selecionados antes da exclusão.
- [CORRIGIDO] Preservação do cache quando o encerramento dos navegadores não for autorizado ou confirmado. A estimativa informa quanto espaço depende dessa autorização.
- [CORRIGIDO] Renderização de setores pequenos no gráfico de limpeza.
- [CORRIGIDO] Deslocamento do conteúdo ao expandir o menu de ações complementares. A categoria bloqueada informa onde solicitar a permissão de administrador.
- [CORRIGIDO] Ambiguidade na seleção de aplicativos durante operações em lote, inclusive quando há itens selecionados fora do filtro.
- [CORRIGIDO] Inconsistências de alinhamento, contraste, dimensionamento e navegação por teclado.
- [CORRIGIDO] Liberação dos recursos do WebView2 ao fechar o painel.
