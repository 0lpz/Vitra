import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, it, expect, vi } from "vitest";
import { UninstallSection } from "./UninstallSection";
import { formatSize, type DeleteSummary, type InstalledApp, type ScanResult } from "../lib/types";

const app = (id: string, name: string, publisher: string | null = null): InstalledApp => ({
  id,
  name,
  publisher,
  version: "1.0",
  installLocation: null,
  sizeKb: 2048,
  installDate: "2024-05-01",
  kind: "win32",
});

const apps = [app("w:1", "Foo Editor", "Acme"), app("w:2", "Bar Player"), app("w:3", "Zeta")];

const scan: ScanResult = {
  stillInstalled: false,
  leftovers: [
    { id: "l:1", kind: "folder", path: "C:\\Users\\Ana\\AppData\\Roaming\\Foo Editor", sizeBytes: 300 * 1024 * 1024, confidence: "certain", needsAdmin: false },
    { id: "l:2", kind: "registry", path: "HKCU\\Software\\Foo Editor", sizeBytes: 0, confidence: "certain", needsAdmin: false },
    { id: "l:3", kind: "folder", path: "C:\\Users\\Ana\\AppData\\Local\\FooEditorHelper", sizeBytes: 1024, confidence: "maybe", needsAdmin: false },
  ],
};

const summary: DeleteSummary = {
  freedBytes: 300 * 1024 * 1024,
  freedText: "300 MB",
  deleted: 2,
  failed: [{ path: "C:\\x", reason: "Está em uso." }],
  backupDir: "C:\\Users\\Ana\\AppData\\Local\\Vitra\\backups",
};

function setup(over: Partial<Parameters<typeof UninstallSection>[0]> = {}) {
  const props = {
    onList: vi.fn(async () => apps as InstalledApp[] | string),
    onRun: vi.fn(async () => null as string | null),
    onStatus: vi.fn(async () => true),
    onScan: vi.fn(async () => scan as ScanResult | string),
    onDelete: vi.fn(async () => summary as DeleteSummary | string),
    pollMs: 10_000,
    ...over,
  };
  render(<UninstallSection {...props} />);
  return props;
}

async function startUninstall(names: string[]) {
  for (const n of names) await userEvent.click(await screen.findByRole("checkbox", { name: new RegExp(n) }));
  await userEvent.click(screen.getByRole("button", { name: `Desinstalar selecionados (${names.length})` }));
}

describe("UninstallSection", () => {
  it("lista com busca e seleção", async () => {
    setup();
    expect(await screen.findByText("Foo Editor")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Desinstalar selecionados (0)" })).toBeDisabled();
    await userEvent.type(screen.getByPlaceholderText("Buscar programa"), "bar");
    expect(screen.queryByText("Foo Editor")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("checkbox", { name: /Bar Player/ }));
    expect(screen.getByRole("button", { name: "Desinstalar selecionados (1)" })).toBeEnabled();
  });

  it("mostra o erro da lista", async () => {
    setup({ onList: vi.fn(async () => "Sem permissão.") });
    expect(await screen.findByRole("alert")).toHaveTextContent("Sem permissão.");
  });

  it("Desinstalar selecionados chama onRun do primeiro", async () => {
    const props = setup();
    await startUninstall(["Foo Editor", "Zeta"]);
    expect(props.onRun).toHaveBeenCalledWith("w:1");
    expect(await screen.findByText(/siga o assistente dele/)).toBeInTheDocument();
  });

  it("Já terminei procura as sobras", async () => {
    const props = setup();
    await startUninstall(["Foo Editor"]);
    await userEvent.click(await screen.findByRole("button", { name: "Já terminei" }));
    expect(props.onScan).toHaveBeenCalledWith("w:1");
    expect(await screen.findByText("Com certeza do programa")).toBeInTheDocument();
  });

  it("procura as sobras sozinho quando o programa some da lista", async () => {
    const onStatus = vi.fn(async () => false);
    const props = setup({ onStatus, pollMs: 5 });
    await startUninstall(["Foo Editor"]);
    expect(await screen.findByText("Com certeza do programa")).toBeInTheDocument();
    expect(props.onScan).toHaveBeenCalledWith("w:1");
  });

  it("sobras com certeza vêm marcadas e talvez desmarcadas", async () => {
    setup();
    await startUninstall(["Foo Editor"]);
    await userEvent.click(await screen.findByRole("button", { name: "Já terminei" }));
    const certain = await screen.findByRole("group", { name: "Com certeza do programa" });
    const maybe = screen.getByRole("group", { name: "Talvez — confira" });
    within(certain).getAllByRole("checkbox").forEach((c) => expect(c).toBeChecked());
    within(maybe).getAllByRole("checkbox").forEach((c) => expect(c).not.toBeChecked());
    expect(screen.getByRole("button", { name: "Mover para a Lixeira (300 MB)" })).toBeEnabled();
  });

  it("avisa quando o programa ainda parece instalado", async () => {
    setup({ onScan: vi.fn(async () => ({ ...scan, stillInstalled: true })) });
    await startUninstall(["Foo Editor"]);
    await userEvent.click(await screen.findByRole("button", { name: "Já terminei" }));
    expect(await screen.findByText(/ainda aparece como instalado/)).toBeInTheDocument();
  });

  it("Mover para a Lixeira manda só os ids marcados", async () => {
    const props = setup();
    await startUninstall(["Foo Editor"]);
    await userEvent.click(await screen.findByRole("button", { name: "Já terminei" }));
    await userEvent.click(await screen.findByRole("checkbox", { name: /FooEditorHelper/ }));
    await userEvent.click(screen.getByRole("checkbox", { name: /HKCU\\Software\\Foo Editor/ }));
    await userEvent.click(screen.getByRole("button", { name: /Mover para a Lixeira/ }));
    expect(props.onDelete).toHaveBeenCalledWith("w:1", ["l:1", "l:3"]);
  });

  it("clique duplo em Mover para a Lixeira apaga uma vez só", async () => {
    let finish: (v: DeleteSummary) => void = () => {};
    const onDelete = vi.fn(() => new Promise<DeleteSummary | string>((r) => (finish = r)));
    setup({ onDelete });
    await startUninstall(["Foo Editor"]);
    await userEvent.click(await screen.findByRole("button", { name: "Já terminei" }));
    const button = await screen.findByRole("button", { name: /Mover para a Lixeira/ });
    await userEvent.dblClick(button);
    expect(onDelete).toHaveBeenCalledTimes(1);
    finish(summary);
    expect(await screen.findByText(/300 MB liberados/)).toBeInTheDocument();
  });

  it("Pular vai para o próximo", async () => {
    const props = setup();
    await startUninstall(["Foo Editor", "Zeta"]);
    await userEvent.click(await screen.findByRole("button", { name: "Já terminei" }));
    await userEvent.click(await screen.findByRole("button", { name: "Pular" }));
    expect(props.onDelete).not.toHaveBeenCalled();
    expect(props.onRun).toHaveBeenLastCalledWith("w:3");
  });

  it("resumo mostra espaço liberado e falhas", async () => {
    setup();
    await startUninstall(["Foo Editor"]);
    await userEvent.click(await screen.findByRole("button", { name: "Já terminei" }));
    await userEvent.click(await screen.findByRole("button", { name: /Mover para a Lixeira/ }));
    expect(await screen.findByText(/300 MB liberados/)).toBeInTheDocument();
    expect(screen.getByText(/Está em uso/)).toBeInTheDocument();
    expect(screen.getByText(/backups/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Voltar à lista" })).toBeInTheDocument();
  });

  it("erro do desinstalador deixa pular ou procurar sobras", async () => {
    const props = setup({ onRun: vi.fn(async () => "Você cancelou o pedido de permissão.") });
    await startUninstall(["Foo Editor"]);
    expect(await screen.findByRole("alert")).toHaveTextContent("cancelou");
    expect(screen.getByRole("button", { name: "Já terminei" })).toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "Pular" }));
    expect(await screen.findByText(/Nada foi apagado/)).toBeInTheDocument();
    expect(props.onScan).not.toHaveBeenCalled();
  });
});

describe("formatSize", () => {
  it("igual ao Rust", () => {
    expect(formatSize(0)).toBe("0 KB");
    expect(formatSize(100)).toBe("1 KB");
    expect(formatSize(320 * 1024 * 1024)).toBe("320 MB");
    expect(formatSize(1536 * 1024 * 1024)).toBe("1,5 GB");
  });
});
