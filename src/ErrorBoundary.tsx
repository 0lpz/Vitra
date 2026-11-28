import { Component, type ErrorInfo, type ReactNode } from "react";

interface Props {
  children: ReactNode;
  /** Recebe o texto do erro (vai para o registro do Vitra). */
  onError(message: string): void;
}

/** Em vez de uma janela em branco, mostra o erro escrito (e avisa o registro). */
export class ErrorBoundary extends Component<Props, { message: string | null }> {
  state = { message: null as string | null };

  static getDerivedStateFromError(error: unknown) {
    return { message: error instanceof Error ? error.message : String(error) };
  }

  componentDidCatch(error: unknown, info: ErrorInfo) {
    const text = error instanceof Error ? `${error.message}\n${error.stack ?? ""}` : String(error);
    this.props.onError(`${text}\n${info.componentStack ?? ""}`);
  }

  render() {
    if (this.state.message === null) return this.props.children;
    return (
      <div
        role="alert"
        style={{
          margin: 16,
          padding: 16,
          borderRadius: 12,
          background: "rgba(255, 120, 100, 0.16)",
          border: "1px solid rgba(255, 120, 100, 0.45)",
          color: "#ffd4cc",
          font: "14px/1.5 system-ui, sans-serif",
          overflow: "auto",
        }}
      >
        <strong>O Vitra teve um problema ao desenhar esta janela.</strong>
        <p style={{ margin: "8px 0 0", whiteSpace: "pre-wrap" }}>{this.state.message}</p>
        <p style={{ margin: "8px 0 0", opacity: 0.8 }}>
          Feche e abra o Vitra de novo. O registro está em %LOCALAPPDATA%\Vitra\vitra.log
        </p>
      </div>
    );
  }
}
