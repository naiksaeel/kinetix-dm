import { useEffect, useRef, useState, type FormEvent } from "react";
import { FolderOpen } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { tauriApi } from "@/services/tauriApi";
import type { AddDownloadRequest } from "@/types/download";
import { formatError } from "@/utils/format";
import { CONNECTIONS_BOUNDS, parseBoundedInteger } from "@/utils/settingsForm";

interface AddDownloadModalProps {
  open: boolean;
  initialUrl?: string | null;
  defaultConnections: number;
  defaultSaveDir: string;
  onClose: () => void;
  onSubmit: (req: AddDownloadRequest) => Promise<void>;
}

export function AddDownloadModal({
  open,
  initialUrl,
  defaultConnections,
  defaultSaveDir,
  onClose,
  onSubmit,
}: AddDownloadModalProps) {
  const [url, setUrl] = useState("");
  const [filename, setFilename] = useState("");
  const [saveDir, setSaveDir] = useState(defaultSaveDir);
  const [sha256, setSha256] = useState("");
  const [connectionsInput, setConnectionsInput] = useState(() =>
    String(defaultConnections),
  );
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);
  const wasOpenRef = useRef(false);
  const sessionIdRef = useRef(0);

  useEffect(() => {
    const isOpening = open && !wasOpenRef.current;
    wasOpenRef.current = open;
    if (!isOpening) {
      return;
    }
    sessionIdRef.current += 1;
    setUrl(initialUrl ?? "");
    setFilename("");
    setSha256("");
    setSaveDir(defaultSaveDir);
    setConnectionsInput(String(defaultConnections));
    setError(null);
    setSubmitting(false);
  }, [open, initialUrl, defaultSaveDir, defaultConnections]);

  function resetFormFields() {
    setUrl("");
    setFilename("");
    setSha256("");
    setError(null);
  }

  function handleClose() {
    sessionIdRef.current += 1;
    setSubmitting(false);
    resetFormFields();
    onClose();
  }

  async function handleBrowseFolder() {
    try {
      const selected = await tauriApi.pickFolder(saveDir, "Select Save Folder");
      if (selected) setSaveDir(selected);
    } catch (err) {
      setError(formatError(err));
    }
  }

  function clampConnectionsOnBlur() {
    const parsed = parseBoundedInteger(
      connectionsInput,
      CONNECTIONS_BOUNDS.MIN,
      CONNECTIONS_BOUNDS.MAX,
      "Connections",
    );
    if (parsed.ok) {
      setConnectionsInput(String(parsed.value));
    }
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    const trimmedUrl = url.trim();
    const hasEmptyUrl = trimmedUrl.length === 0;
    if (hasEmptyUrl) return;

    const parsedConnections = parseBoundedInteger(
      connectionsInput,
      CONNECTIONS_BOUNDS.MIN,
      CONNECTIONS_BOUNDS.MAX,
      "Connections",
    );
    if (!parsedConnections.ok) {
      setError(parsedConnections.error);
      return;
    }

    const activeSessionId = sessionIdRef.current;
    setError(null);
    setSubmitting(true);
    try {
      await onSubmit({
        url: trimmedUrl,
        filename: filename.trim() || undefined,
        saveDir: saveDir.trim() || undefined,
        connections: parsedConnections.value,
        sha256Expected: sha256.trim() || undefined,
      });
      const isSameSession = sessionIdRef.current === activeSessionId;
      if (isSameSession) {
        handleClose();
      }
    } catch (err) {
      const isSameSession = sessionIdRef.current === activeSessionId;
      if (isSameSession) {
        setError(formatError(err));
      }
    } finally {
      const isSameSession = sessionIdRef.current === activeSessionId;
      if (isSameSession) {
        setSubmitting(false);
      }
    }
  }

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => !nextOpen && handleClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="text-sm font-semibold">Add New Download</DialogTitle>
        </DialogHeader>

        <form onSubmit={handleSubmit} className="space-y-3">
          <div className="space-y-1.5">
            <Label htmlFor="dl-url" className="text-xs text-muted-foreground">
              URL
            </Label>
            <Input
              id="dl-url"
              autoFocus
              type="url"
              required
              placeholder="https://example.com/archive.zip"
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              className="h-8 text-xs"
            />
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="dl-name" className="text-xs text-muted-foreground">
              Save As (optional)
            </Label>
            <Input
              id="dl-name"
              type="text"
              placeholder="Auto-detect from URL or headers"
              value={filename}
              onChange={(e) => setFilename(e.target.value)}
              className="h-8 text-xs"
            />
          </div>

          <div className="grid grid-cols-3 gap-2.5">
            <div className="col-span-2 space-y-1.5">
              <Label htmlFor="dl-dir" className="text-xs text-muted-foreground">
                Save Folder
              </Label>
              <div className="flex items-center gap-1.5">
                <Input
                  id="dl-dir"
                  type="text"
                  value={saveDir}
                  onChange={(e) => setSaveDir(e.target.value)}
                  className="h-8 text-xs"
                />
                <Button
                  type="button"
                  size="sm"
                  variant="outline"
                  onClick={() => void handleBrowseFolder()}
                  aria-label="Browse save folder"
                  title="Choose save folder"
                  className="px-2.5 text-xs"
                >
                  <FolderOpen className="size-3.5" />
                  <span>Browse</span>
                </Button>
              </div>
            </div>
            <div className="space-y-1.5">
              <Label htmlFor="dl-conn" className="text-xs text-muted-foreground">
                Connections
              </Label>
              <Input
                id="dl-conn"
                type="number"
                min={CONNECTIONS_BOUNDS.MIN}
                max={CONNECTIONS_BOUNDS.MAX}
                value={connectionsInput}
                onChange={(e) => setConnectionsInput(e.target.value)}
                onBlur={clampConnectionsOnBlur}
                className="tabular h-8 text-xs"
              />
            </div>
          </div>

          <div className="space-y-1.5">
            <Label htmlFor="dl-sha256" className="text-xs text-muted-foreground">
              SHA-256 Checksum (optional)
            </Label>
            <Input
              id="dl-sha256"
              type="text"
              placeholder="64-character hex digest to verify on completion"
              value={sha256}
              onChange={(e) => setSha256(e.target.value)}
              className="h-8 font-mono text-xs"
            />
          </div>

          {error && <p className="text-xs text-destructive">{error}</p>}

          <DialogFooter className="pt-1">
            <Button type="button" size="sm" variant="outline" onClick={handleClose}>
              Cancel
            </Button>
            <Button type="submit" size="sm" disabled={submitting}>
              {submitting ? "Starting..." : "Start Download"}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  );
}
