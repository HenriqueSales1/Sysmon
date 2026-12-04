# Sysmon

Utilitário para Windows que ajuda a entender por que o PC está lento, liberar espaço e atualizar aplicativos.

## Abrir o Sysmon

A versão portátil ainda não foi publicada no GitHub. Para usar o Sysmon agora, [compile no Windows](#compilar-no-windows).

Ao executar `sysmon.exe`, procure o ícone na bandeja do Windows, perto do relógio ou entre os ícones ocultos. Dê um duplo clique no ícone ou escolha **Abrir** no menu do botão direito. Para encerrar o aplicativo, escolha **Sair** no mesmo menu.

## Recursos

- **Desempenho** — gráficos de CPU, memória, GPU e disco. Escolha a GPU se houver mais de uma. As métricas dependem do driver. A temperatura usa NVML em placas NVIDIA compatíveis.
- **Processos** — encontre quem mais usa CPU ou memória e filtre pelo nome.
- **Limpeza** — confira quanto espaço pode liberar antes de apagar temporários e caches. Você pode mover possíveis sobras de aplicativos para a Lixeira. Algumas ações exigem permissão de administrador.
- **Atualizações** — com o WinGet, atualize aplicativos individualmente ou em lote e veja o resultado no Sysmon.

## Compilar no Windows

Siga o [guia de instalação para desenvolvimento](SETUP.md) para preparar o Rust 1.95 ou mais recente, o toolchain MSVC e o SDK do Windows. Abra o PowerShell na pasta do projeto e compile:

~~~powershell
cargo build --release --locked
~~~

Quando a compilação terminar, abra o painel:

~~~powershell
.\target\release\sysmon.exe --window
~~~

## Relatar um problema

[Relate um problema no GitHub](../../issues) com as versões do Windows e do Sysmon, os passos para reproduzir e o que aconteceu. Diga também o que você esperava. Para problemas nas métricas de GPU, inclua o modelo da placa e a versão do driver.

## Licença e créditos

O Sysmon é distribuído sob a [licença MIT](LICENSE). Os avisos de licença dos ícones [Lucide](assets/icons/LICENSE-Lucide.txt) e das fontes [Instrument Sans](assets/fonts/InstrumentSans-OFL.txt) e [Martian Mono](assets/fonts/MartianMono-OFL.txt) acompanham o projeto.
