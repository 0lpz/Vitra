# Histórico de versões

## 0.2.0 — desinstalar sem deixar sobras

- Nova aba **Desinstalar** no painel: escolha um ou vários programas (inclusive os da Microsoft Store) e o Vitra abre o desinstalador oficial de cada um.
- Depois, ele **procura o que sobrou**: pastas em Arquivos de Programas, ProgramData e AppData, atalhos na Área de Trabalho e no Menu Iniciar, e chaves do registro.
- Você **confere antes de apagar**: o que é "com certeza do programa" já vem marcado, e o que é "talvez" vem desmarcado.
- Nada é apagado de vez: **pastas e atalhos vão para a Lixeira**, e cada chave do registro ganha um **backup `.reg`** em `%LOCALAPPDATA%\Vitra\backups` antes de sair.
- Pastas do Windows, pastas pessoais (Documentos, Downloads…), pastas compartilhadas e pastas de **outros programas instalados** nunca entram na lista.

## 0.1.2 — ferramenta do Bitwarden que "não era encontrada"

- Na aba Senhas, o Vitra continuava pedindo para instalar a ferramenta do Bitwarden mesmo depois de instalada. Agora:
  - ele procura em **mais lugares** (winget, npm, Chocolatey, Scoop) e usa a **lista de pastas atualizada do Windows**, então enxerga o que foi instalado depois que o Vitra abriu;
  - o botão **Verificar de novo** existe de verdade;
  - dá para apontar o arquivo na mão: **"Já instalei: escolher o arquivo bw.exe"**.
- O registro (`vitra.log`) passa a mostrar por que a instalação automática pelo winget falhou, quando falha.

## 0.1.1 — correção do pop-up em branco

- **Pop-up cinza/vazio em alguns PCs:** novo seletor **"Efeito de vidro do pop-up"** em Configurações (Acrílico, Mica ou Nenhum). O padrão agora é o Acrílico. Se o pop-up aparecer vazio, escolha **Nenhum**.
- Se algo der errado ao desenhar uma janela, o erro aparece **escrito na janela** (em vez de ficar em branco).
- **Registro de eventos** em `%LOCALAPPDATA%\Vitra\vitra.log` (atalho, pop-up, efeito de vidro e erros), para ajudar a descobrir problemas. Nunca guarda senhas nem o que você digita.
- O pop-up deixa de se esconder sozinho no instante em que abre pelo atalho `Alt+Espaço` (o Windows mexe no foco nesse momento).

## 0.1.0 — primeira versão pública

- **Pop-up de vidro** com `Alt+Espaço`, abre junto com o Windows e fica na bandeja.
- **Itens:** programas do Menu Iniciar e da Store encontrados sozinhos, com ícones reais; favoritos (`Alt+1…6`), categorias, recentes, arrastar programas, pastas e arquivos do Windows; sites; clique direito com abrir como administrador e abrir o local.
- **Busca:** por pedaço do nome, iniciais ou com erro de digitação; calculadora; palavras-chave de internet (`yt lofi`, `g receita`); comandos do PC; **arquivos do PC pelo Everything**.
- **Comandos do PC:** desligar, reiniciar, suspender, bloquear, sair e esvaziar lixeira (os perigosos pedem confirmação).
- **Modos:** grupos de itens que abrem juntos.
- **Senhas com o Bitwarden:** login (com 2FA ou chave de API), copiar usuário/senha/código 2FA, trava automática e cópia segura.
