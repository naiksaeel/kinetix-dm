import { useEffect, useState } from "react";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { tauriApi } from "@/services/tauriApi";
import type { BrowserHostStatus } from "@/types/download";
import { formatError } from "@/utils/format";

export function BrowserIntegrationSection() {
  const [status, setStatus] = useState<BrowserHostStatus | null>(null);
  const [extensionId, setExtensionId] = useState("");
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    void tauriApi
      .getBrowserHostStatus()
      .then((loaded) => {
        if (!active || !loaded) return;
        setStatus(loaded);
        const existingOrigin = loaded.allowedOrigin;
        if (existingOrigin) {
          const normalized = existingOrigin
            .replace("chrome-extension://", "")
            .replace(/\/$/, "");
          setExtensionId(normalized);
        }
      })
      .catch((err) => {
        if (active) setError(formatError(err));
      });
    return () => {
      active = false;
    };
  }, []);

  async function handleRegister() {
    setError(null);
    setMessage(null);
    setBusy(true);
    try {
      const updated = await tauriApi.registerBrowserHost(extensionId.trim());
      setStatus(updated);
      setMessage("Registered for Chrome & Edge.");
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  }

  async function handleUnregister() {
    setError(null);
    setMessage(null);
    setBusy(true);
    try {
      const updated = await tauriApi.unregisterBrowserHost();
      setStatus(updated);
      setMessage("Removed browser host registration.");
    } catch (err) {
      setError(formatError(err));
    } finally {
      setBusy(false);
    }
  }

  const isRegistered =
    Boolean(status?.registeredChrome) && Boolean(status?.registeredEdge);
  const canRegister = extensionId.trim().length > 0 && !busy;

  return (
    <div className="space-y-2 rounded-md border px-3 py-2.5">
      <div className="flex items-center justify-between gap-2">
        <Label htmlFor="set-ext-id" className="text-xs font-medium text-foreground">
          Browser Integration (Chrome / Edge)
        </Label>
        <Badge
          variant="outline"
          className={
            isRegistered
              ? "border-status-done/40 bg-status-done/15 text-status-done"
              : "text-muted-foreground"
          }
        >
          {isRegistered ? "Registered" : "Not registered"}
        </Badge>
      </div>

      <div className="flex items-center gap-1.5">
        <Input
          id="set-ext-id"
          type="text"
          placeholder="32-char Extension ID (from extension popup)"
          value={extensionId}
          onChange={(e) => setExtensionId(e.target.value)}
          className="h-8 font-mono text-[11px]"
        />
        <Button
          type="button"
          size="sm"
          variant="secondary"
          disabled={!canRegister}
          onClick={() => void handleRegister()}
        >
          Register
        </Button>
        {(status?.registeredChrome || status?.registeredEdge) && (
          <Button
            type="button"
            size="sm"
            variant="outline"
            disabled={busy}
            onClick={() => void handleUnregister()}
          >
            Remove
          </Button>
        )}
      </div>

      {status && !status.hostExists && (
        <p className="text-[11px] text-status-paused">
          Host binary not found at {status.hostPath}. Build `KinetixDM-host.exe` first.
        </p>
      )}
      {message && <p className="text-[11px] text-status-done">{message}</p>}
      {error && <p className="text-[11px] text-destructive">{error}</p>}
    </div>
  );
}
