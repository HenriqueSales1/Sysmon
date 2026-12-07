<p align="center">
  <img src="assets/icons/sysmon.png" alt="Ícone do Sysmon" width="180">
</p>

<h1 align="center">Sysmon</h1>

<p align="center">
  <a href="https://github.com/HenriqueSales1/Sysmon/actions/workflows/ci.yml"><img src="https://github.com/HenriqueSales1/Sysmon/actions/workflows/ci.yml/badge.svg" alt="Status da integração contínua"></a>
  <a href="https://github.com/HenriqueSales1/Sysmon/releases/latest"><img src="https://img.shields.io/github/v/release/HenriqueSales1/Sysmon?label=vers%C3%A3o" alt="Versão mais recente"></a>
  <a href="https://github.com/HenriqueSales1/Sysmon/releases"><img src="https://img.shields.io/github/downloads/HenriqueSales1/Sysmon/total?label=downloads" alt="Total de downloads"></a>
  <a href="https://github.com/HenriqueSales1/Sysmon/stargazers"><img src="https://img.shields.io/github/stars/HenriqueSales1/Sysmon?style=flat" alt="Estrelas no GitHub"></a>
  <a href="https://github.com/HenriqueSales1/Sysmon/blob/main/LICENSE"><img src="https://img.shields.io/github/license/HenriqueSales1/Sysmon" alt="Licença MIT"></a>
</p>

<p align="center">Ferramenta de desktop para Windows que reúne monitoramento do sistema, limpeza e gerenciamento de aplicativos.</p>

## O que você pode fazer

- **Desempenho** — acompanhe o uso de CPU, memória, GPU e disco em gráficos. Alterne entre GPUs e discos físicos quando disponíveis. As métricas de GPU dependem do driver; a leitura de temperatura usa NVML em GPUs NVIDIA compatíveis.
- **Processos** — consulte os processos e encontre os que mais usam CPU ou memória. Você também pode filtrar a lista pelo nome.
- **Aplicativos** — busque por nome ou ID os aplicativos reconhecidos pelo WinGet, filtre os que têm atualizações disponíveis e atualize um ou vários. Antes de confirmar uma desinstalação, revise os aplicativos selecionados, inclusive os que estiverem ocultos pelo filtro.
- **Limpeza** — confira uma estimativa do espaço recuperável antes de remover temporários e caches. Você também pode revisar possíveis sobras de aplicativos e movê-las para a Lixeira. Algumas ações exigem permissão de administrador.

## Aviso sobre o Windows Defender

O instalador distribuído neste projeto não tem assinatura digital da Microsoft. Por isso, o Windows pode mostrar um aviso de editor desconhecido, e o Defender pode sinalizar o arquivo como potencialmente indesejado. Esse alerta pode ser um falso positivo: a falta de assinatura, por si só, não indica que o arquivo seja malware — mas também não é uma garantia de segurança. Baixe o instalador somente pela [página oficial de versões](https://github.com/HenriqueSales1/Sysmon/releases) e não desative o Defender para executá-lo.

## Instalação

Baixe o instalador `Sysmon-Setup-*.exe` na [página de versões do Sysmon](https://github.com/HenriqueSales1/Sysmon/releases) e execute-o.

### Compilar no Windows

Para compilar, instale o Rust 1.95 ou mais recente com o toolchain `stable-x86_64-pc-windows-msvc`, o Visual Studio Build Tools com a carga de trabalho **Desenvolvimento para desktop com C++** e o SDK do Windows 11. O [guia de desenvolvimento](docs/development.md) detalha a configuração necessária.

Na raiz do projeto, execute no PowerShell:

~~~powershell
cargo build --release --locked
~~~

## Como usar

Abra **Sysmon** pelo menu Iniciar para acessar o painel. Se compilou o projeto, execute no PowerShell:

~~~powershell
.\target\release\sysmon.exe --window
~~~

Sem argumentos, `sysmon.exe` inicia na bandeja do Windows, perto do relógio ou entre os ícones ocultos. Fechar o painel pelo **X** mantém o Sysmon em execução na bandeja. Para reabrir o painel, dê um duplo clique no ícone ou escolha **Abrir** no menu de contexto. Para encerrar o aplicativo, escolha **Sair** nesse menu.

## Testes

Na raiz do projeto, execute no PowerShell:

~~~powershell
cargo test --locked
~~~

## Relatar um problema

[Relate um problema no GitHub](https://github.com/HenriqueSales1/Sysmon/issues) com as versões do Windows e do Sysmon, os passos para reproduzir e o que aconteceu. Diga também o que você esperava. Para problemas nas métricas de GPU, inclua o modelo da placa e a versão do driver.

## Licença e créditos

O Sysmon é distribuído sob a [licença MIT](LICENSE). Os avisos de licença dos ícones [Lucide](assets/icons/LICENSE-Lucide.txt) e das fontes [Instrument Sans](assets/fonts/InstrumentSans-OFL.txt) e [Martian Mono](assets/fonts/MartianMono-OFL.txt) acompanham o projeto.
