import { render, screen } from "@testing-library/react";
import { describe, it, expect, vi } from "vitest";
import { ErrorBoundary } from "./ErrorBoundary";

function Boom(): never {
  throw new Error("quebrou ao desenhar");
}

describe("ErrorBoundary", () => {
  it("mostra o erro escrito na janela e avisa o registro", () => {
    const onError = vi.fn();
    vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <ErrorBoundary onError={onError}>
        <Boom />
      </ErrorBoundary>,
    );
    expect(screen.getByRole("alert")).toHaveTextContent("O Vitra teve um problema ao desenhar esta janela");
    expect(screen.getByRole("alert")).toHaveTextContent("quebrou ao desenhar");
    expect(onError).toHaveBeenCalledWith(expect.stringContaining("quebrou ao desenhar"));
  });

  it("mostra o conteúdo normal quando não há erro", () => {
    render(
      <ErrorBoundary onError={vi.fn()}>
        <p>tudo certo</p>
      </ErrorBoundary>,
    );
    expect(screen.getByText("tudo certo")).toBeInTheDocument();
  });
});
