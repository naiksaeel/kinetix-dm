import { useEffect, useState, type FormEvent } from "react";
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

interface AddDownloadModalProps {
  open: boolean;
  defaultConnections: number;
  defaultSaveDir: string;
  onClose: () => void;
  onSubmit: (req: AddDownloadRequest) => Promise<void>;
}

export function AddDownloadModal({
  open,
  defaultConnections,
  defaultSaveDir,
  onClose,
  onSubmit,
}: AddDownloadModalProps) {
  const [url, setUrl] = useState("");
  const [filename, setFilename] = useState("");
  const [saveDir, setSaveDir] = useState(defaultSaveDir);
  const [connections, setConnections] = useState(defaultConnections);
  const [error, setError] = useState<string | null>(null);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    if (open) {
      setSaveDir(defaultSaveDir);
      setConnections(defaultConnections);
      setError(null);
    }
  }, [open, defaultSaveDir, defaultConnections]);

  async function handleBrowseFolder() {
    try {
      const selected = await tauriApi.pickFolder(saveDir, "Select Save Folder");
      if (selected) setSaveDir(selected);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleSubmit(e: FormEvent) {
    e.preventDefault();
    if (!url.trim()) return;
    setError(null);
    setSubmitting(true);
    try {
      await onSubmit({
        url: url.trim(),
        filename: filename.trim() || undefined,
        saveDir: saveDir.trim() || undefined,
        connections: Math.min(16, Math.max(1, Math.round(connections) || defaultConnections)),
      });
      setUrl("");
      setFilename("");
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <Dialog open={open} onOpenChange={(nextOpen) => !nextOpen && onClose()}>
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
                min={1}
                max={16}
                value={connections}
                onChange={(e) => setConnections(Number(e.target.value) || 8)}
                className="tabular h-8 text-xs"
              />
            </div>
          </div>

          {error && <p className="text-xs text-destructive">{error}</p>}

          <DialogFooter className="pt-1">
            <Button type="button" size="sm" variant="outline" onClick={onClose}>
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
