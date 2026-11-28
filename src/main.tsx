import { StrictMode, useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { createRoot } from "react-dom/client";
import { ErrorBoundary } from "./ErrorBoundary";
import "./theme/tokens.css";
import * as api from "./lib/api";
import { EMPTY_LIBRARY, type Discovered, type Library, type Settings } from "./lib/types";
import { setIconLoader } from "./lib/useIcon";
import { QuickLauncher } from "./quick/QuickLauncher";
import { Panel } from "./panel/Panel";
import { ALL, FAVORITES, ItemsSection } from "./panel/ItemsSection";
import { VaultSection } from "./panel/VaultSection";
import { UninstallSection } from "./panel/UninstallSection";
import type { VaultView } from "./lib/types";

function useSettings(): Settings | null {
  const [settings, setSettings] = useState<Settings | null>(null);
  useEffect(() => {
    api.getSettings().then(setSettings);
    const off = api.onSettingsChanged(setSettings);
    return () => {
      off.then((f) => f());
    };
  }, []);
  return settings;
}

setIconLoader(api.getIcon);

function useLibrary(): { library: Library; discovered: Discovered[] } {
  const [library, setLibrary] = useState<Library>(EMPTY_LIBRARY);
  const [discovered, setDiscovered] = useState<Discovered[]>([]);
  useEffect(() => {
    api.getLibrary().then(setLibrary);
    api.getDiscovered().then(setDiscovered);
    const offs = [api.onLibraryChanged(setLibrary), api.onAppsDiscovered(setDiscovered)];
    return () => {
      offs.forEach((off) => off.then((f) => f()));
    };
  }, []);
  return { library, discovered };
}

function QuickApp() {
  const settings = useSettings();
  useEffect(() => {
    document.body.dataset.glass = settings?.glass ?? "acrylic";
  }, [settings?.glass]);
  const [vault] = useVault();
  const { library, discovered } = useLibrary();
  const [nonce, setNonce] = useState(0);
  useEffect(() => {
    const off = api.onQuickShown(() => setNonce((n) => n + 1));
    return () => {
      off.then((f) => f());
    };
  }, []);
  if (!settings) return null;
  return (
    <QuickLauncher
      accent={settings.accent}
      hotkeyLabel={settings.hotkey}
      showNonce={nonce}
      library={library}
      discovered={discovered}
      onHide={() => void api.hideQuick()}
      onOpenPanel={() => void api.openPanel()}
      onLaunch={api.launchItem}
      onApply={api.applyOp}
      onReveal={api.revealItem}
      shortcuts={settings.webShortcuts ?? []}
      onSystem={api.runSystemCommand}
      onOpenUrl={api.openUrl}
      onCopy={api.copyText}
      onSearchFiles={api.searchFiles}
      onOpenPath={api.openPath}
      onRevealPath={api.revealPath}
      onEverythingFix={api.fixEverything}
      vault={vault?.status === "unlocked" ? vault.entries : []}
      onVaultCopy={api.vaultCopy}
    />
  );
}

function PanelItems() {
  const { library, discovered } = useLibrary();
  const current = useRef(FAVORITES);
  const [dropError, setDropError] = useState<{ message: string | null } | null>(null);

  // Arquivos e pastas soltos do Windows entram na categoria aberta.
  useEffect(() => {
    const off = getCurrentWebview().onDragDropEvent(async (e) => {
      if (e.payload.type !== "drop" || e.payload.paths.length === 0) return;
      const target = current.current === ALL ? FAVORITES : current.current;
      setDropError({ message: await api.addPaths(e.payload.paths, target) });
    });
    return () => {
      off.then((f) => f());
    };
  }, []);

  return (
    <ItemsSection
      library={library}
      discovered={discovered}
      onApply={api.applyOp}
      onLaunch={api.launchItem}
      onReveal={api.revealItem}
      onAddFiles={api.pickAndAdd}
      onAddSite={api.addSite}
      onSelectCategory={(id) => (current.current = id)}
      externalError={dropError}
    />
  );
}

/** Estado do cofre de senhas, atualizado pelos eventos do Rust. */
function useVault(): [VaultView | null, () => Promise<void>] {
  const [view, setView] = useState<VaultView | null>(null);
  const refresh = async () => setView(await api.vaultStatus());
  useEffect(() => {
    void refresh();
    const off = api.onVaultChanged(setView);
    return () => {
      off.then((f) => f());
    };
  }, []);
  return [view, refresh];
}

function PanelVault() {
  const [view, refresh] = useVault();
  return (
    <VaultSection
      view={view}
      onRecheck={refresh}
      onPickCli={api.vaultPickCli}
      onInstall={api.vaultInstallCli}
      onCreateAccount={() => void api.openUrl(api.BITWARDEN_SIGNUP)}
      onLogin={api.vaultLogin}
      onLoginApiKey={api.vaultLoginApiKey}
      onUnlock={api.vaultUnlock}
      onLock={api.vaultLock}
      onLogout={api.vaultLogout}
      onSync={api.vaultSync}
      onCopy={api.vaultCopy}
      onOpenSite={api.vaultOpenSite}
      onOpenVault={() => void api.openUrl(api.BITWARDEN_VAULT)}
    />
  );
}

function PanelApp() {
  const settings = useSettings();
  const [everything, setEverything] = useState<import("./lib/types").EverythingStatus | null>(null);
  const refreshEverything = () => void api.everythingStatus().then(setEverything);
  useEffect(() => {
    refreshEverything();
    // O Everything pode ser instalado ou aberto por fora: confere de tempos em tempos.
    const timer = setInterval(refreshEverything, 15000);
    return () => clearInterval(timer);
  }, []);
  const [hotkeyError, setHotkeyError] = useState<string | null | undefined>(undefined);
  useEffect(() => {
    api.getHotkeyError().then(setHotkeyError);
  }, []);
  if (!settings || hotkeyError === undefined) return null;
  return (
    <Panel
      settings={settings}
      hotkeyError={hotkeyError}
      initialSection={hotkeyError ? "config" : "itens"}
      onSave={api.saveSettings}
      itemsSection={<PanelItems />}
      vaultSection={<PanelVault />}
      uninstallSection={
        <UninstallSection
          onList={api.uninstallList}
          onRun={api.uninstallRun}
          onStatus={api.uninstallStatus}
          onScan={api.uninstallScan}
          onDelete={api.uninstallDelete}
        />
      }
      everythingStatus={everything}
      onEverythingFix={async (status) => {
        const err = await api.fixEverything(status);
        setTimeout(refreshEverything, 3000);
        return err;
      }}
    />
  );
}

const label = api.currentWindowLabel();
document.body.classList.add(`window-${label}`);
void api.frontendReady(label);
window.addEventListener("error", (e) => void api.frontendLog(label, `erro: ${e.message} (${e.filename}:${e.lineno})`));
window.addEventListener("unhandledrejection", (e) => void api.frontendLog(label, `promessa recusada: ${String(e.reason)}`));

createRoot(document.getElementById("root")!).render(
  <StrictMode>
    <ErrorBoundary onError={(m) => void api.frontendLog(label, m)}>{label === "quick" ? <QuickApp /> : <PanelApp />}</ErrorBoundary>
  </StrictMode>,
);
