import { useState } from "react";
import { CheckCircle2, ExternalLink, FolderOpen } from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { tauriApi } from "@/services/tauriApi";
import type { DownloadTask } from "@/types/download";
import { formatBytes } from "@/utils/format";

interface DownloadCompleteModalProps {
  task: DownloadTask | null;
  onClose: () => void;
}

export function DownloadCompleteModal({ task, onClose }: DownloadCompleteModalProps) {
  const [error, setError] = useState<string | null>(null);

  async function handleOpenFolder() {
    if (!task) return;
    setError(null);
    try {
      await tauriApi.openDownloadFolder(task.saveDir, task.filename);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  async function handleOpenFile() {
    if (!task) return;
    setError(null);
    try {
      await tauriApi.openDownloadedFile(task.saveDir, task.filename);
    } catch (err) {
      setError(err instanceof Error ? err.message : String(err));
    }
  }

  function handleClose() {
    setError(null);
    onClose();
  }

  const sizeBytes = task ? (task.totalBytes ?? task.downloadedBytes) : null;

  return (
    <Dialog open={task !== null} onOpenChange={(nextOpen) => !nextOpen && handleClose()}>
      <DialogContent className="sm:max-w-md">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2 text-sm font-semibold">
            <CheckCircle2 className="size-4 text-emerald-400" />
            <span>Download Complete</span>
          </DialogTitle>
        </DialogHeader>

        {task && (
          <div className="space-y-3 text-xs">
            <div className="space-y-2 rounded-md border bg-secondary/40 p-3">
              <div className="flex items-start justify-between gap-3">
                <span className="shrink-0 text-muted-foreground">File</span>
                <span className="truncate font-medium text-foreground" title={task.filename}>
                  {task.filename}
                </span>
              </div>

              <div className="flex items-center justify-between gap-3">
                <span className="shrink-0 text-muted-foreground">Size</span>
                <span className="tabular font-medium text-foreground">
                  {formatBytes(sizeBytes)}
                </span>
              </div>

              <div className="flex items-center justify-between gap-3">
                <span className="shrink-0 text-muted-foreground">Connections</span>
                <span className="tabular text-foreground">
                  {task.connections} ({task.supportsRanges ? "segmented" : "single-stream"})
                </span>
              </div>

              <div className="space-y-1 pt-0.5">
                <span className="block text-muted-foreground">Destination Folder</span>
                <button
                  type="button"
                  onClick={() => void handleOpenFolder()}
                  title="Open destination folder"
                  className="flex w-full items-center gap-1.5 rounded border border-border/80 bg-background/70 px-2 py-1.5 text-left font-mono text-[11px] text-primary transition-colors hover:border-primary/60 hover:bg-primary/10"
                >
                  <FolderOpen className="size-3.5 shrink-0" />
                  <span className="truncate underline-offset-2 hover:underline">
                    {task.saveDir}
                  </span>
                </button>
              </div>

              <div className="space-y-1">
                <span className="block text-muted-foreground">Source URL</span>
                <div
                  className="truncate font-mono text-[11px] text-muted-foreground"
                  title={task.url}
                >
                  {task.url}
                </div>
              </div>
            </div>

            {error && <p className="text-xs text-destructive">{error}</p>}

            <DialogFooter className="pt-1">
              <Button type="button" size="sm" variant="outline" onClick={handleClose}>
                Close
              </Button>
              <Button
                type="button"
                size="sm"
                variant="secondary"
                onClick={() => void handleOpenFile()}
              >
                <ExternalLink className="size-3.5" />
                <span>Open File</span>
              </Button>
              <Button type="button" size="sm" onClick={() => void handleOpenFolder()}>
                <FolderOpen className="size-3.5" />
                <span>Open Folder</span>
              </Button>
            </DialogFooter>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
