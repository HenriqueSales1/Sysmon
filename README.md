<img src="assets/icons/sysmon.png" alt="Ícone do Sysmon" width="72" align="right">

# Sysmon

[![Status da integração contínua](https://github.com/HenriqueSales1/Sysmon/actions/workflows/ci.yml/badge.svg)](https://github.com/HenriqueSales1/Sysmon/actions/workflows/ci.yml) [![Licença MIT](https://img.shields.io/github/license/HenriqueSales1/Sysmon)](LICENSE)

Sysmon é um utilitário de código aberto para Windows. A janela reúne o monitoramento de CPU, GPU, memória e discos, a limpeza de arquivos temporários e o gerenciamento de aplicativos pelo WinGet.

[Baixar Sysmon](https://github.com/HenriqueSales1/Sysmon/releases/latest) · [Histórico de versões](CHANGELOG.md)

## Interface

| Desempenho | Processos |
| --- | --- |
| [![Gráficos de CPU, GPU, memória e discos](docs/screenshots/desempenho.png)](docs/screenshots/desempenho.png) | [![Ranking de consumo e lista de processos](docs/screenshots/processos.png)](docs/screenshots/processos.png) |
| **Aplicativos** | **Limpeza** |
| [![Gerenciador de pacotes com seleção de aplicativos](docs/screenshots/aplicativos.png)](docs/screenshots/aplicativos.png) | [![Gráfico de espaço por categoria e seleção de limpeza](docs/screenshots/limpeza.png)](docs/screenshots/limpeza.png) |

Capturas da interface com dados de demonstração. Clique nas imagens para vê-las em tamanho completo.

## Recursos

- **Desempenho** acompanha o uso dos componentes em tempo real. Consulte o histórico dos gráficos, alterne entre GPUs e discos físicos e veja o uso por núcleo da CPU. As métricas da GPU dependem do driver, e a temperatura está disponível via NVML em placas NVIDIA compatíveis.
- **Processos** agrupa as instâncias por nome, permite buscar e ordenar a lista por CPU ou memória e exibe os maiores consumidores.
- **Aplicativos** lista os programas reconhecidos pelo WinGet. É possível selecionar vários itens, revisar a identidade dos pacotes e confirmar as atualizações ou desinstalações.
- **Limpeza** mostra quanto espaço cada categoria ocupa. Você escolhe o que apagar, revisa a estimativa e consulta o relatório após a operação. Possíveis sobras de aplicativos podem ser revisadas para movimentação à Lixeira.

A interface oferece temas claro e escuro e barra lateral recolhível.

## Instalação

Baixe o arquivo `Sysmon-Setup-*.exe` na [página de releases](https://github.com/HenriqueSales1/Sysmon/releases) e execute-o. Para atualizar uma instalação existente, encerre o Sysmon pela bandeja antes de iniciar o setup.

O instalador utiliza o WebView2 Runtime já presente na máquina ou baixa o componente quando necessário. É preciso ter o WinGet disponível para usar a aba Aplicativos.

O instalador atual não possui assinatura digital. O Windows pode emitir avisos ao abri-lo. Baixe o arquivo pela página oficial de releases e mantenha o Windows Defender ativo.

## Uso

Abra o Sysmon pelo menu Iniciar. Fechar a janela pelo X mantém a coleta na bandeja. Dê um duplo clique no ícone para reabrir o painel ou use o menu de contexto para encerrar o aplicativo.

As operações de limpeza e de alteração de aplicativos passam por uma confirmação. Algumas exigem permissão de administrador. O fechamento dos navegadores para limpar o cache precisa de autorização específica.

## Desenvolvimento

A aplicação principal utiliza Rust, Tauri 2, WebView2, JavaScript e Tailwind CSS.

### Estrutura do repositório

| Diretório | Conteúdo |
| --- | --- |
| `src-tauri/` | Backend Tauri e módulos Rust compartilhados |
| `ui/` | Interface HTML, CSS e JavaScript |
| `assets/` | Fontes e ícones compartilhados |
| `legacy/native/` | Aplicação egui isolada, com manifesto e lockfile próprios |
| `installer/` | Script PowerShell e configuração do Inno Setup |
| `docs/` | Documentação e capturas de tela |

### Compilar no Windows

São necessários Rust 1.95 ou mais recente com o toolchain `stable-x86_64-pc-windows-msvc`, Visual Studio Build Tools com suporte a C++, SDK do Windows e WebView2 Runtime.

Na raiz do repositório, execute no PowerShell.

~~~powershell
cargo build --release --locked
.\target\release\sysmon-tauri-lab.exe --window
~~~

A variante de desenvolvimento usa uma identidade separada da instalação do Sysmon. Para abrir apenas na bandeja, use `--tray`.

O CSS compilado está versionado. Para regenerar a interface após modificações nos arquivos da UI, use pnpm.

~~~powershell
pnpm install --frozen-lockfile
pnpm run build
~~~

Com o Inno Setup 6 instalado, gere o instalador de distribuição.

~~~powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\installer\build-installer.ps1
~~~

Mais detalhes sobre a configuração e o fluxo de trabalho estão no [guia de desenvolvimento](docs/development.md).

## Testes

~~~powershell
cargo test --workspace --locked --features distribution
~~~

## Relatar um problema

Abra uma [issue](https://github.com/HenriqueSales1/Sysmon/issues) com a versão do Sysmon e do Windows, os passos para reproduzir e o resultado esperado. Se o problema envolver métricas da GPU, inclua o modelo da placa e a versão do driver.

## Licença

Distribuído sob a [licença MIT](LICENSE). Os ícones são do [Lucide](assets/icons/LICENSE-Lucide.txt) e as fontes são [Instrument Sans](assets/fonts/InstrumentSans-OFL.txt) e [Martian Mono](assets/fonts/MartianMono-OFL.txt).
