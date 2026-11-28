import { useEffect, useMemo, useRef, useState } from "react";
import { formatSize, type DeleteSummary, type InstalledApp, type Leftover, type ScanResult } from "../lib/types";
import "./VaultSection.css";
import "./UninstallSection.css";

export interface UninstallSectionProps {
  /** Lista de programas, ou a mensagem de erro. */
  onList(): Promise<InstalledApp[] | string>;
  /** Abre o desinstalador oficial; `null` se abriu, ou o erro. */
  onRun(id: string): Promise<string | null>;
  /** `true` enquanto o programa ainda aparece como instalado. */
  onStatus(id: string): Promise<boolean>;
  onScan(id: string): Promise<ScanResult | string>;
  onDelete(id: string, leftoverIds: string[]): Promise<DeleteSummary | string>;
  /** De quanto em quanto tempo conferir se o desinstalador terminou. */
  pollMs?: number;
}

type Step =
  | { kind: "list" }
  | { kind: "running"; index: number; error: string | null; waiting: boolean }
  | { kind: "scanning"; index: number }
  | { kind: "review"; index: number; scan: ScanResult; checked: Set<string>; error: string | null; busy: boolean }
  | { kind: "summary" };

interface Outcome {
  app: InstalledApp;
  summary: DeleteSummary | null;
}

const KIND_LABEL: Record<Leftover["kind"], string> = { folder: "Pasta", shortcut: "Atalho", registry: "Registro" };

export function UninstallSection({ onList, onRun, onStatus, onScan, onDelete, pollMs = 2000 }: UninstallSectionProps) {
  const [apps, setApps] = useState<InstalledApp[] | null>(null);
  const [listError, setListError] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [queue, setQueue] = useState<InstalledApp[]>([]);
  const [outcomes, setOutcomes] = useState<Outcome[]>([]);
  const [step, setStep] = useState<Step>({ kind: "list" });
  const alive = useRef(true);
  /** Impede um segundo clique de apagar de novo antes da tela atualizar. */
  const deleting = useRef(false);

  async function load() {
    setApps(null);
    setListError(null);
    const result = await onList();
    if (!alive.current) return;
    if (typeof result === "string") {
      setListError(result);
      setApps([]);
    } else {
      setApps(result);
    }
  }

  useEffect(() => {
    alive.current = true;
    void load();
    return () => {
      alive.current = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    return (apps ?? []).filter((a) => !q || a.name.toLowerCase().includes(q) || (a.publisher ?? "").toLowerCase().includes(q));
  }, [apps, query]);

  function toggle(id: string) {
    setSelected((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async function runAt(list: InstalledApp[], index: number) {
    if (index >= list.length) {
      setStep({ kind: "summary" });
      return;
    }
    setStep({ kind: "running", index, error: null, waiting: false });
    const err = await onRun(list[index].id);
    if (!alive.current) return;
    setStep({ kind: "running", index, error: err, waiting: err === null });
  }

  function start() {
    const list = (apps ?? []).filter((a) => selected.has(a.id));
    setQueue(list);
    setOutcomes([]);
    void runAt(list, 0);
  }

  async function scanAt(index: number) {
    setStep({ kind: "scanning", index });
    const result = await onScan(queue[index].id);
    if (!alive.current) return;
    if (typeof result === "string") {
      setStep({ kind: "review", index, scan: { leftovers: [], stillInstalled: false }, checked: new Set(), error: result, busy: false });
      return;
    }
    const checked = new Set(result.leftovers.filter((l) => l.confidence === "certain").map((l) => l.id));
    setStep({ kind: "review", index, scan: result, checked, error: null, busy: false });
  }

  function next(index: number, summary: DeleteSummary | null) {
    setOutcomes((prev) => [...prev, { app: queue[index], summary }]);
    void runAt(queue, index + 1);
  }

  // Confere de tempos em tempos se o programa sumiu da lista do Windows.
  const waitingIndex = step.kind === "running" && step.waiting ? step.index : null;
  useEffect(() => {
    if (waitingIndex === null) return;
    const id = queue[waitingIndex]?.id;
    if (!id) return;
    let stopped = false;
    const timer = setInterval(async () => {
      const still = await onStatus(id);
      if (!stopped && !still) {
        stopped = true;
        clearInterval(timer);
        void scanAt(waitingIndex);
      }
    }, pollMs);
    return () => {
      stopped = true;
      clearInterval(timer);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [waitingIndex, pollMs]);

  async function moveToBin() {
    if (step.kind !== "review" || deleting.current) return;
    deleting.current = true;
    const ids = step.scan.leftovers.filter((l) => step.checked.has(l.id)).map((l) => l.id);
    setStep({ ...step, busy: true, error: null });
    const result = await onDelete(queue[step.index].id, ids);
    deleting.current = false;
    if (!alive.current) return;
    if (typeof result === "string") {
      setStep({ ...step, busy: false, error: result });
      return;
    }
    next(step.index, result);
  }

  function backToList() {
    setSelected(new Set());
    setQueue([]);
    setOutcomes([]);
    setStep({ kind: "list" });
    void load();
  }

  if (step.kind === "running" || step.kind === "scanning") {
    const app = queue[step.index];
    return (
      <div className="vault-card uninst-card">
        <p className="vault-muted">
          Programa {step.index + 1} de {queue.length}
        </p>
        {step.kind === "running" ? (
          <>
            <h2>Desinstalando {app.name}…</h2>
            <p>O desinstalador dele vai abrir: siga o assistente dele. Quando acabar, o Vitra procura o que sobrou.</p>
            {step.error && (
              <p className="vault-alert" role="alert">
                {step.error}
              </p>
            )}
            <div className="uninst-actions">
              <button type="button" className="vault-primary" onClick={() => void scanAt(step.index)}>
                Já terminei
              </button>
              <button type="button" className="vault-ghost" onClick={() => next(step.index, null)}>
                Pular
              </button>
            </div>
          </>
        ) : (
          <>
            <h2>Procurando sobras de {app.name}…</h2>
            <p>Pastas, atalhos e registro. Isso leva alguns segundos.</p>
          </>
        )}
      </div>
    );
  }

  if (step.kind === "review") {
    const app = queue[step.index];
    const certain = step.scan.leftovers.filter((l) => l.confidence === "certain");
    const maybe = step.scan.leftovers.filter((l) => l.confidence === "maybe");
    const total = step.scan.leftovers.filter((l) => step.checked.has(l.id)).reduce((s, l) => s + l.sizeBytes, 0);
    const setChecked = (id: string) => {
      const checked = new Set(step.checked);
      if (checked.has(id)) checked.delete(id);
      else checked.add(id);
      setStep({ ...step, checked });
    };
    const group = (title: string, items: Leftover[]) =>
      items.length > 0 && (
        <fieldset className="uninst-group">
          <legend>{title}</legend>
          {items.map((l) => (
            <label key={l.id} className="uninst-row">
              <input type="checkbox" checked={step.checked.has(l.id)} onChange={() => setChecked(l.id)} />
              <span className="uninst-kind">{KIND_LABEL[l.kind]}</span>
              <span className="uninst-path" title={l.path}>
                {l.path}
              </span>
              <span className="uninst-size">{l.kind === "registry" ? "" : formatSize(l.sizeBytes)}</span>
            </label>
          ))}
        </fieldset>
      );
    return (
      <div className="uninst">
        <p className="vault-muted">
          Programa {step.index + 1} de {queue.length}
        </p>
        <h2 className="uninst-title">Sobras de {app.name}</h2>
        {step.scan.stillInstalled && (
          <p className="vault-alert">
            {app.name} ainda aparece como instalado (o desinstalador pode ter sido cancelado). Por segurança, nada vem marcado: confira com cuidado.
          </p>
        )}
        {step.error && (
          <p className="vault-alert" role="alert">
            {step.error}
          </p>
        )}
        {step.scan.leftovers.length === 0 && !step.error ? (
          <p className="vault-ok">Nenhuma sobra encontrada. Está tudo limpo.</p>
        ) : (
          <>
            {group("Com certeza do programa", certain)}
            {group("Talvez — confira", maybe)}
            <p className="vault-muted">Arquivos vão para a Lixeira; chaves do registro ganham um backup antes de sair.</p>
          </>
        )}
        <div className="uninst-actions">
          {step.scan.leftovers.length > 0 && (
            <button type="button" className="vault-primary" disabled={step.busy || step.checked.size === 0} onClick={() => void moveToBin()}>
              {step.busy ? "Apagando…" : `Mover para a Lixeira (${formatSize(total)})`}
            </button>
          )}
          <button type="button" className="vault-ghost" disabled={step.busy} onClick={() => next(step.index, null)}>
            {step.scan.leftovers.length === 0 ? "Continuar" : "Pular"}
          </button>
        </div>
      </div>
    );
  }

  if (step.kind === "summary") {
    const freed = outcomes.reduce((s, o) => s + (o.summary?.freedBytes ?? 0), 0);
    const backup = outcomes.find((o) => o.summary?.backupDir)?.summary?.backupDir;
    return (
      <div className="vault-card uninst-card">
        <h2>{formatSize(freed)} liberados</h2>
        <ul className="uninst-summary">
          {outcomes.map((o) => (
            <li key={o.app.id}>
              <strong>{o.app.name}:</strong>{" "}
              {o.summary ? `${o.summary.deleted} ${o.summary.deleted === 1 ? "item" : "itens"} para a Lixeira.` : "Nada foi apagado."}
              {o.summary?.failed.map((f) => (
                <div key={f.path} className="uninst-failed">
                  Não deu para apagar {f.path}: {f.reason}
                </div>
              ))}
            </li>
          ))}
        </ul>
        {backup && <p className="vault-muted">Backup do registro em {backup}</p>}
        <button type="button" className="vault-primary" onClick={backToList}>
          Voltar à lista
        </button>
      </div>
    );
  }

  return (
    <div className="uninst">
      <p className="vault-muted">
        Escolha os programas. O Vitra abre o desinstalador de cada um e depois mostra o que sobrou (pastas, atalhos e registro) para você conferir antes de
        apagar.
      </p>
      <div className="vault-head">
        <input className="vault-search" placeholder="Buscar programa" value={query} onChange={(e) => setQuery(e.target.value)} />
        <button type="button" className="vault-primary" disabled={selected.size === 0} onClick={start}>
          Desinstalar selecionados ({selected.size})
        </button>
      </div>
      {listError && (
        <p className="vault-alert" role="alert">
          {listError}
        </p>
      )}
      {apps === null ? (
        <p className="vault-muted">Carregando a lista de programas…</p>
      ) : (
        <div className="uninst-list">
          {visible.map((a) => (
            <label key={a.id} className="uninst-app">
              <input type="checkbox" checked={selected.has(a.id)} onChange={() => toggle(a.id)} />
              <span className="uninst-name">
                {a.name}
                <small>{[a.publisher, a.version, a.kind === "store" ? "Microsoft Store" : null].filter(Boolean).join(" · ")}</small>
              </span>
              <span className="uninst-size">{a.sizeKb ? formatSize(a.sizeKb * 1024) : ""}</span>
              <span className="uninst-date">{a.installDate ? a.installDate.split("-").reverse().join("/") : ""}</span>
            </label>
          ))}
          {visible.length === 0 && <p className="vault-muted">Nenhum programa encontrado.</p>}
        </div>
      )}
    </div>
  );
}
