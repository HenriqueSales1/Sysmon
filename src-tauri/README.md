# Sysmon · Aplicação Tauri

Aplicação para Windows com quatro telas. **Desempenho** mostra CPU, GPU, memória e discos em tempo real. **Processos** consulta os processos da máquina e agrupa as instâncias por nome. **Aplicativos** lista os pacotes instalados que o WinGet reconhece no computador e permite atualizar ou desinstalar os itens selecionados. **Limpeza** estima o tamanho dos arquivos por categoria e permite apagar os itens selecionados após confirmação.

## Abrir

Com o WebView2 Runtime instalado, abra `target\release\sysmon-tauri-lab.exe` na raiz do projeto. O laboratório usa uma identificação própria, um perfil de WebView próprio e o menu **Abrir laboratório** na bandeja. O X libera a janela. Para terminar a coleta, escolha **Sair do laboratório**.

Para compilar e executar a partir da raiz do projeto, use o Rust para Windows MSVC e as ferramentas de compilação C++ instaladas para o projeto.

```powershell
cargo build --release --locked
.\target\release\sysmon-tauri-lab.exe
```

O CSS compilado do Tailwind, as fontes e os ícones são incorporados ao executável. Ao editar os utilitários Tailwind do HTML, execute a build da UI antes de recompilar.

```powershell
pnpm install --frozen-lockfile
pnpm run build
```

## Gerar o instalador

Na raiz do projeto, o script installer/build-installer.ps1 compila a feature distribution e gera o instalador Inno Setup. Essa build usa o nome Sysmon, a identidade da instalação anterior e o arquivo de preferências da v0.1.3. As builds normais do laboratório continuam separadas.

O instalador inclui o bootstrapper oficial do WebView2 Evergreen e só o executa se o runtime da máquina estiver ausente. Se a instalação do runtime falhar, a substituição do Sysmon é interrompida. Consulte o [guia de desenvolvimento](../docs/development.md) para gerar o instalador.

## Experimentar

- Em **Limpeza**, clique em **Analisar arquivos**. O gráfico divide o espaço medido por categoria. Passe o ponteiro pelas fatias ou use Tab na lista para consultar tamanho, percentual e quantidade de itens. Clique em uma fatia ou marque uma categoria para atualizar **Espaço selecionado**. A caixa no cabeçalho marca ou desmarca todas as categorias com espaço medido.
- **Analisar novamente** recalcula o total e mantém as marcações ainda válidas. A análise continua na bandeja. Ao recriar a janela, o laboratório recupera as medições e inicia uma seleção vazia.
- Para medir os temporários do Windows, o cache do Windows Update e os relatórios de erro do sistema, abra **Outras ações → Analisar arquivos do Windows** e autorize o pedido do Windows. Recusar mantém a seleção das categorias comuns. O auxiliar aguarda até cinco minutos depois da medição e atende uma única limpeza. Repetir a análise encerra essa autorização.
- Em **Revisar limpeza**, confira a seleção. **Cancelar** ou Esc mantém os arquivos no disco. **Apagar até…** inicia a exclusão permanente. Se a Lixeira estiver selecionada, o esvaziamento abrange todas as unidades.
- Abra **Outras ações → Revisar pastas de aplicativos** e escolha **Procurar pastas** para revisar separadamente dados de aplicativos em AppData. O aplicativo lista possíveis candidatos sem correspondência no registro que estejam vazios ou sem alterações há pelo menos 180 dias. As pastas podem conter dados importantes. Marque individualmente as que deseja mover, revise os caminhos e confirme a movimentação para a Lixeira do Windows. O resultado mostra as pastas com movimentação confirmada. Depois da operação, analise novamente as categorias comuns para atualizar a estimativa da Lixeira.
- A autorização para fechar navegadores vem desmarcada. Salve seu trabalho antes de marcar a opção. Se você recusar ou se o fechamento falhar, o cache é preservado e as demais categorias seguem para limpeza.
- A limpeza continua com a janela fechada. **Sair do laboratório** aguarda a conclusão. Ao voltar a **Limpeza**, use **Ver relatório** até a próxima análise para conferir as remoções por categoria e as pendências. O total soma os tamanhos dos itens removidos e pode diferir da variação de espaço livre no disco.

- Em **Processos**, filtre por nome, clique nos títulos das colunas para ordenar ou expanda **Maiores consumidores de CPU e memória** para ver até cinco itens por categoria, dependendo do tamanho da janela. O atalho **Ver processos por CPU**, em Desempenho, abre a tabela ordenada por CPU. A aba pede dados detalhados ao coletor enquanto está visível.

- Em **Desempenho**, passe o ponteiro pelos gráficos para consultar uma amostra. A bandeja mantém até 60 leituras por série, com intervalo nominal de um segundo. Ao reabrir o painel, o gráfico retoma o histórico da sessão.
- Em **CPU**, alterne entre o gráfico geral e **Núcleos** para ver o uso por processador lógico. Os atalhos de CPU e memória abrem **Processos** em ordem decrescente pelo recurso correspondente.
- Em **GPU**, escolha a placa quando houver mais de uma. O painel mostra as métricas fornecidas pelo driver. Em **Discos**, escolha o total ou um disco físico. A linha contínua indica leitura e a tracejada indica gravação. As barras mostram a ocupação dos volumes.
- Em **Aplicativos**, procure um nome ou ID, filtre por atualização e selecione um item. A barra de ações aparece com a seleção. Ao trocar de filtro, a contagem indica quantos selecionados ficaram fora da lista visível. Antes de confirmar, confira nome, identificador e origem dos alvos, inclusive os que ficaram fora do filtro. O laboratório executa os comandos em sequência e consulta novamente o WinGet para mostrar o resultado por aplicativo. Fechar a janela mantém o trabalho em andamento. Se escolher **Sair do laboratório**, o processo aguarda a conclusão.
- As atualizações começam com as permissões atuais. Se o WinGet exigir privilégios de administrador, o laboratório pode solicitar uma única tentativa elevada para aquele aplicativo. A tentativa exige o WinGet registrado no Windows, origem `winget` ou `msstore`, identificador exato e versão validada. Cancelar deixa o aplicativo pendente e o lote continua. O resultado é conferido no inventário.
- Alterne o tema, recolha a barra lateral e use Tab para navegar. A preferência de tema pertence ao perfil do laboratório. A transição da barra respeita a preferência de movimento reduzido.
- Abra o executável outra vez para restaurar a janela. Uma nova janela começa em **Desempenho**. Para experimentar a alternativa de manter o WebView oculto, saia pela bandeja e inicie o executável com `--keep-panel`.
