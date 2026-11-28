# Vitra — Desinstalar programas sem deixar sobras (design)

> Status: aprovado pelo dono em 2026-11-28 ("pode ser assim como você recomendou").

## Por quê

O dono quer desinstalar pelo Vitra os programas que escolher, e **sem sobrar nenhuma pasta ocupando espaço**. Isso combina com o objetivo do Vitra (um PC limpo e organizado). É também a função mais arriscada do app: se ela confundir uma "sobra" com algo do usuário ou de outro programa, apaga o que não devia.

## Objetivos

1. Listar os programas instalados (os Win32 do registro e os da Microsoft Store), com nome, empresa, tamanho e data.
2. Desinstalar vários programas selecionados, um de cada vez, com o **desinstalador oficial** de cada um.
3. Depois de cada desinstalação, **procurar sobras** (pastas, atalhos e chaves do registro) e mostrar a lista com o tamanho de cada uma, para o dono **conferir antes de apagar**.
4. Apagar o que o dono confirmar: arquivos para a **Lixeira** e chaves do registro com **backup `.reg`** antes.

## Não-objetivos (v1)

- Desinstalar sem abrir o assistente do próprio programa (modo silencioso).
- Remover serviços, tarefas agendadas e drivers.
- Desinstalar pelo clique direito em "Todos" (fica para depois).

## Anti-objetivos (falha mesmo "funcionando")

- Apagar qualquer coisa que o dono não marcou.
- Apagar pastas do Windows, pastas compartilhadas (`Common Files`, a pasta de uma empresa com outros programas) ou pastas pessoais (Documentos, Imagens, Downloads, Área de Trabalho, etc.).
- Apagar a pasta de **outro programa instalado**.
- Apagar de vez, sem chance de recuperar.

## Abordagens consideradas

| Abordagem | Prós | Contras |
|---|---|---|
| **Implementação própria no Vitra, com revisão antes de apagar** ✅ | Tudo no visual do Vitra; regras de segurança sob nosso controle e testadas | Mais código; a detecção de sobras é heurística |
| Integrar o Bulk Crap Uninstaller | Detecção madura | Dependência grande; o console dele não cobre bem a revisão das sobras no nosso fluxo |
| Apagar as sobras "com certeza" automaticamente | Menos cliques | Um erro da heurística apaga o que não devia; o dono escolheu revisar |

**Escolhido pelo dono:** revisão antes de apagar. As "com certeza" já vêm marcadas, e as "talvez" vêm desmarcadas.

## Como funciona

1. **Lista:** chaves `Uninstall` em HKLM (64 e 32 bits) e HKCU, ignorando componentes do sistema (`SystemComponent=1`), atualizações (`ParentKeyName`, `ReleaseType`) e entradas sem nome ou sem desinstalador. Os apps da Store vêm do `Get-AppxPackage` (só os que não são do sistema).
2. **Desinstalar:**
   - Win32: o `UninstallString` roda com `ShellExecuteEx`, que pede UAC se o programa exigir. `MsiExec /I{GUID}` vira `/X{GUID}`.
   - Store: `Remove-AppxPackage`.
   - O Vitra espera o processo e depois confere a chave do registro a cada 2 s. Quando a chave some (ou o dono clica **"Já terminei"**), ele procura as sobras.
3. **Sobras.** Pastas com nome igual ao do programa (ou `Empresa\Programa`) em:
   - Program Files (64 e 32 bits);
   - ProgramData;
   - AppData Roaming, Local, LocalLow e `Local\Programs`;
   - Menu Iniciar (usuário e todos);
   - a pasta de instalação, se ainda existir.

   Também entram os atalhos `.lnk` da Área de Trabalho e do Menu Iniciar com o nome do programa, e as chaves `Software\Empresa\Programa` e `Software\Programa` (HKCU e HKLM), além da própria chave `Uninstall`, se tiver ficado.
4. **Confiança:**
   - **Com certeza:** nome normalizado igual ao do programa (ou ao do programa sem versão e arquitetura); a pasta de instalação; e a chave `Uninstall` do próprio programa.
   - **Talvez:** nome parecido (contém o nome, ou o nome o contém) ou a pasta da empresa que só tem a pasta desse programa dentro.
5. **Nunca entra na lista:**
   - caminhos protegidos (raízes de disco, `Windows`, as raízes de Program Files, ProgramData e AppData, `Common Files`, pastas pessoais e as da Microsoft/Windows);
   - nomes com menos de 3 letras ou genéricos;
   - qualquer pasta que contenha a pasta de instalação de outro programa ainda instalado.
6. **Apagar:**
   - o frontend manda **só os ids** das sobras marcadas, e o backend apaga apenas itens da última varredura;
   - antes de apagar, o backend valida de novo cada caminho contra as regras de proteção;
   - arquivos e pastas vão para a Lixeira (`SHFileOperationW` com `FOF_ALLOWUNDO`);
   - chaves do registro são exportadas com `reg export` para `%LOCALAPPDATA%\Vitra\backups\` e depois apagadas;
   - itens que pedem administrador (Program Files, ProgramData, HKLM) são apagados por uma cópia do Vitra aberta como administrador (`vitra.exe --cleanup <arquivo>`, com um pedido de UAC por lote).
7. **Resumo:** quanto espaço foi liberado, onde está o backup e o que não pôde ser apagado (com o motivo).

## Interface

Nova aba **Desinstalar** no painel:

- **Lista:** busca, caixas de seleção, nome, empresa, tamanho e data, e o botão **"Desinstalar selecionados (N)"**.
- **Desinstalando:** o cartão "Desinstalando *Programa*… siga o assistente dele" e o botão **"Já terminei"**.
- **Conferir sobras:** dois grupos, "Com certeza do programa" (marcadas) e "Talvez — confira" (desmarcadas). Cada linha mostra o tipo (Pasta, Atalho ou Registro), o caminho e o tamanho. Botões **"Mover para a Lixeira (X MB)"** e **"Pular"**.
- **Resumo** no final.

## Decisões do construtor (o dono pode mudar)

- Desinstalador oficial em modo normal, com o assistente visível.
- Lixeira para arquivos e backup `.reg` para o registro.
- O limite de "nome parecido" e a lista de nomes genéricos ficam em `vitra-core::leftovers`, com testes.
