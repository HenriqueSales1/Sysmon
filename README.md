# Sysmon

Utilitário para Windows que ajuda a entender por que o PC está lento, liberar espaço e atualizar aplicativos.

## Instalação (Installation)

Baixe o arquivo `Sysmon-Setup-*.exe` da versão mais recente e execute o instalador. [Versões do Sysmon no GitHub](https://github.com/HenriqueSales1/Sysmon/releases)

### Compilar no Windows

Prepare o Rust 1.95 ou mais recente, o toolchain MSVC e o SDK do Windows. Consulte o [guia de desenvolvimento](docs/development.md).

Na raiz do projeto, execute no PowerShell.

~~~powershell
cargo build --release --locked
~~~

## Uso (Usage)

Abra **Sysmon** pelo menu Iniciar para acessar o painel. Se compilou o projeto, também pode abrir o painel pelo PowerShell.

~~~powershell
.\target\release\sysmon.exe --window
~~~

Ao executar `sysmon.exe` sem argumentos, o Sysmon inicia na bandeja do Windows, perto do relógio ou entre os ícones ocultos. O **X** fecha o painel e mantém o Sysmon na bandeja. Dê um duplo clique no ícone ou escolha **Abrir** no menu do botão direito para voltar ao painel. Para encerrar o aplicativo, escolha **Sair** no mesmo menu.

## Recursos

- **Desempenho** — gráficos de CPU, memória, GPU e disco. Alterne entre GPUs ou entre discos físicos quando houver mais de um. As métricas de GPU dependem do driver. A temperatura usa NVML em placas NVIDIA compatíveis.
- **Processos** — encontre quem mais usa CPU ou memória e filtre pelo nome.
- **Aplicativos** — abre o Gerenciador de pacotes. Busque por nome ou ID e filtre os aplicativos com atualização disponível para atualizar um ou todos. Para desinstalar, revise os selecionados, inclusive os que ficaram fora do filtro, e confirme pelos nomes.
- **Limpeza** — confira quanto espaço pode liberar antes de apagar temporários e caches. Você pode mover possíveis sobras de aplicativos para a Lixeira. Algumas ações exigem permissão de administrador.

## Testes (Tests)

Na raiz do projeto, execute no PowerShell.

~~~powershell
cargo test --locked
~~~

## Relatar um problema

[Relate um problema no GitHub](https://github.com/HenriqueSales1/Sysmon/issues) com as versões do Windows e do Sysmon, os passos para reproduzir e o que aconteceu. Diga também o que você esperava. Para problemas nas métricas de GPU, inclua o modelo da placa e a versão do driver.

## Licença e créditos (License)

O Sysmon é distribuído sob a [licença MIT](LICENSE). Os avisos de licença dos ícones [Lucide](assets/icons/LICENSE-Lucide.txt) e das fontes [Instrument Sans](assets/fonts/InstrumentSans-OFL.txt) e [Martian Mono](assets/fonts/MartianMono-OFL.txt) acompanham o projeto.
