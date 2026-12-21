<p align="center">
  <img src="assets/icons/sysmon.png" alt="Ícone do Sysmon" width="90">
</p>

<h1 align="center">Sysmon</h1>

<p align="center">
  <a href="https://github.com/HenriqueSales1/Sysmon/actions/workflows/ci.yml"><img src="https://github.com/HenriqueSales1/Sysmon/actions/workflows/ci.yml/badge.svg" alt="Status da integração contínua"></a>
  <a href="https://github.com/HenriqueSales1/Sysmon/blob/main/LICENSE"><img src="https://img.shields.io/github/license/HenriqueSales1/Sysmon" alt="Licença MIT"></a>
</p>

Utilitário de código aberto para Windows. O Sysmon monitora os recursos do PC, ajuda a encontrar arquivos que podem ser removidos e permite gerenciar aplicativos pelo WinGet.

## Instalação

Baixe o arquivo `Sysmon-Setup-*.exe` na [página de releases](https://github.com/HenriqueSales1/Sysmon/releases) e execute o instalador. Para atualizar uma instalação existente, feche o Sysmon pela opção Sair na bandeja.

O Sysmon usa o WebView2 Runtime. Se ele estiver ausente, o instalador baixa e instala o componente com acesso à internet. A aba Aplicativos depende do WinGet.

### Aviso do Windows

O instalador atual não possui assinatura digital. O Windows pode exibir um aviso de editor desconhecido ou sinalizar o arquivo como potencialmente indesejado. Baixe o instalador pela [página oficial de releases](https://github.com/HenriqueSales1/Sysmon/releases) e mantenha o Windows Defender ativo.

## Uso

Abra o Sysmon pelo menu Iniciar. Ao fechar a janela pelo X, o aplicativo continua na bandeja, perto do relógio. Dê um duplo clique no ícone para reabrir o painel ou use o menu do botão direito para abrir ou sair do Sysmon.

- **Desempenho** mostra o uso de CPU, GPU, memória e atividade dos discos em tempo real. É possível consultar o histórico e alternar entre as GPUs e discos detectados. As métricas de GPU dependem do driver, e a temperatura usa NVML em placas NVIDIA compatíveis.
- **Processos** lista os processos agrupados por nome. Permite buscar, ordenar por consumo de CPU ou memória e pausar a atualização da lista.
- **Aplicativos** lista os programas reconhecidos pelo WinGet. Busque por nome ou identificador, selecione os itens e revise a operação antes de atualizar ou desinstalar. As contagens incluem os selecionados que ficaram fora do filtro.
- **Limpeza** mostra quanto espaço os temporários e caches ocupam. Marque as categorias que deseja limpar, confira a estimativa e confirme. Também é possível revisar possíveis sobras de aplicativos e movê-las para a Lixeira. Algumas operações exigem permissão de administrador.

## Compilar no Windows

O projeto usa Rust e Tauri, com HTML, CSS e JavaScript na interface. Para compilar, é necessário o Rust 1.95 ou mais recente, o toolchain `stable-x86_64-pc-windows-msvc`, o Visual Studio Build Tools com Desenvolvimento para desktop com C++ e o SDK do Windows e o WebView2 Runtime.

Execute os comandos abaixo no PowerShell, a partir da raiz do repositório.

~~~powershell
cargo build --manifest-path app/tauri/Cargo.toml --release --locked
.\app\tauri\target\release\sysmon-tauri-lab.exe --window
~~~

Essa build usa um perfil de desenvolvimento separado do Sysmon instalado. Use `--tray` para iniciá-la diretamente na bandeja.

O [guia de desenvolvimento](docs/development.md) explica como editar o CSS, executar as verificações e gerar o instalador.

## Testes

~~~powershell
cargo test --manifest-path app/tauri/Cargo.toml --locked --features distribution
~~~

## Relatar um problema

Abra uma [issue no GitHub](https://github.com/HenriqueSales1/Sysmon/issues) com as versões do Sysmon e do Windows, os passos para reproduzir e o resultado esperado. Se o problema estiver nas métricas da GPU, informe também o modelo da placa e a versão do driver.

Consulte o [changelog](CHANGELOG.md) para ver o histórico de mudanças.

## Licença

O Sysmon usa a [licença MIT](LICENSE). Os ícones são do [Lucide](assets/icons/LICENSE-Lucide.txt), e as fontes são [Instrument Sans](assets/fonts/InstrumentSans-OFL.txt) e [Martian Mono](assets/fonts/MartianMono-OFL.txt).
