# Sysmon – setup e rotina de desenvolvimento

## Uma vez só
1. Rust instalado pelo rustup, com o toolchain `stable-x86_64-pc-windows-msvc`. As dependências atuais exigem Rust **1.95 ou mais recente**. Confira com `rustc --version` e, se precisar atualizar, rode `rustup update stable`.
2. Visual Studio Build Tools: carga de trabalho "Desenvolvimento para desktop com C++" + SDK do Windows 11
   (o SDK traz o `rc.exe`, que o `build.rs` usa para embutir ícone e manifesto).
3. WebView2 Runtime Evergreen instalado para executar a aplicação.
4. Mantenha os arquivos `Cargo.lock` versionados. O Git ignora dependências baixadas, arquivos gerados e instaladores compilados.

## Dia a dia do Tauri
```powershell
Set-Location app/tauri
cargo fmt --check
cargo clippy --locked --all-targets --features distribution -- -D warnings
cargo test --locked --features distribution
cargo run --locked -- --window
cargo build --release --locked
```

O executável de desenvolvimento fica em `app/tauri/target/release/sysmon-tauri-lab.exe`, com identidade separada da instalação do Sysmon.

Quando alterar classes utilitárias do Tailwind, execute `pnpm install --frozen-lockfile` e `pnpm run css` em `app/tauri`. O CSS compilado é versionado para a compilação Rust poder funcionar sem Node.

## Estrutura do projeto

- `app/tauri/` contém a aplicação distribuída, a interface web e a variante de desenvolvimento.
- `src/` contém os coletores, as integrações compartilhadas com o Windows e a interface egui de referência da v0.1.x. O manifesto Cargo na raiz continua compilando essa variante.
- `src/cleaner/` reúne as regras de limpeza e a travessia de arquivos.
- `assets/` guarda fontes, ícones e recursos do executável.
- `installer/` contém o script de empacotamento da distribuição.

## Preferências salvas (%APPDATA%\Sysmon\settings.ini)
`theme`, `tab` (última aba), `cores` (visão de núcleos da CPU), `window` (largura,altura) e `sidebar_collapsed`.
No egui, `--tab=` e `--theme=` na linha de comando têm prioridade sobre o que está salvo. A build Tauri de distribuição lê o mesmo arquivo. A primeira abertura restaura a aba salva e as reaberturas na mesma sessão começam em Desempenho.

## Distribuição e instalador

O laboratório continua com identidade própria para testes. A feature distribution gera a variante Sysmon, com a identidade da instalação anterior, preferências compartilhadas com egui e controle de atualização enquanto a bandeja estiver ativa.

Feche o Sysmon pela opção Sair da bandeja antes de atualizar ou desinstalar. A partir da raiz, use Inno Setup 6 e o script de empacotamento.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\installer\build-installer.ps1
```

A versão padrão está em `app/tauri/tauri.distribution.conf.json`. O resultado fica em `installer/output/`. O script baixa e valida a assinatura do bootstrapper oficial do WebView2 na primeira execução. Durante a instalação, se o runtime da máquina já estiver disponível, o setup usa essa instalação. Se estiver ausente, o bootstrapper precisa de acesso à internet. Em caso de falha, o setup interrompe a instalação antes de substituir os arquivos do Sysmon. Em ambiente offline sem runtime, instale previamente o [WebView2 Evergreen Standalone](https://developer.microsoft.com/microsoft-edge/webview2/).

Publique `Sysmon-Setup-<versão>.exe` como arquivo da release correspondente do GitHub. O instalador e as dependências geradas ficam fora dos commits.

Antes de atualizar uma instalação que inclua o LibreHardwareMonitor, desinstale a versão anterior do Sysmon para remover a tarefa agendada e os arquivos dela.
