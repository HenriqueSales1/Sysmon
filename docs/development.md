# Sysmon – setup e rotina de desenvolvimento

## Uma vez só
1. Rust instalado pelo rustup, com o toolchain `stable-x86_64-pc-windows-msvc`. As dependências atuais exigem Rust **1.95 ou mais recente**. Confira com `rustc --version` e, se precisar atualizar, rode `rustup update stable`.
2. Visual Studio Build Tools: carga de trabalho "Desenvolvimento para desktop com C++" + SDK do Windows 11
   (o SDK traz o `rc.exe`, que o `build.rs` usa para embutir ícone e manifesto).
3. Mantenha o `Cargo.lock` versionado. O Git ignora os arquivos gerados nas pastas `target/` e `installer/output/`.

## Dia a dia
```powershell
cargo fmt
cargo clippy --all-targets
cargo test
cargo run                                   # bandeja
cargo run -- --window                       # painel e bandeja
cargo run -- --window --tab=limpeza --theme=claro
cargo build --release                       # target\release\sysmon.exe
```

## Estrutura do projeto

- `src/` contém a interface, os coletores e as integrações com o Windows.
- `src/cleaner/` reúne as regras de limpeza e a travessia de arquivos.
- `assets/` guarda fontes, ícones e recursos do executável.
- `installer/` contém o script de empacotamento.

## Preferências salvas (%APPDATA%\Sysmon\settings.ini)
`theme`, `tab` (última aba), `cores` (visão de núcleos da CPU), `window` (largura,altura).
`--tab=` e `--theme=` na linha de comando têm prioridade sobre o que está salvo.

## Instalador
Feche a janela e o ícone da bandeja do Sysmon antes de atualizar ou desinstalar. Gere o instalador com Inno Setup 6.3+ usando [build-installer.ps1](../installer/build-installer.ps1).
Antes de atualizar uma instalação que inclua o LibreHardwareMonitor, desinstale a versão anterior do Sysmon para remover a tarefa agendada e os arquivos dela.
