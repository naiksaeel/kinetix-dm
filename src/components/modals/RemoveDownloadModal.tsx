import { useEffect, useState } from "react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import type { DownloadTask } from "@/types/download";

interface RemoveDownloadModalProps {
  task: DownloadTask | null;
  onClose: () => void;
  onConfirm: (id: string, deleteFile: boolean) => Promise<void>;
}

export function RemoveDownloadModal({
  task,
  onClose,
  onConfirm,
}: RemoveDownloadModalProps) {
  const [deleteFile, setDeleteFile] = useState(false);
  const [submitting, setSubmitting] = useState(false);

  useEffect(() => {
    if (task) {
      setDeleteFile(task.status !== "completed");
    }
  }, [task]);

  async function handleConfirm() {
    if (!task) return;
    setSubmitting(true);
    try {
      await onConfirm(task.id, deleteFile);
      onClose();
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <Dialog open={task !== null} onOpenChange={(nextOpen) => !nextOpen && onClose()}>
      <DialogContent className="sm:max-w-sm">
        <DialogHeader>
          <DialogTitle className="text-sm font-semibold">Remove Download</DialogTitle>
        </DialogHeader>

        {task && (
          <div className="space-y-3 text-xs">
            <p className="text-muted-foreground">
              Remove{" "}
              <span className="font-medium text-foreground">{task.filename}</span> from
              the download list?
            </p>

            <div className="flex items-center justify-between rounded-md border px-3 py-2">
              <Label htmlFor="rm-delete-file" className="text-xs text-foreground">
                Also delete {task.status === "completed" ? "downloaded file" : ".part file"} from disk
              </Label>
              <Switch
                id="rm-delete-file"
                size="sm"
                checked={deleteFile}
                onCheckedChange={setDeleteFile}
              />
            </div>

            <DialogFooter className="pt-1">
              <Button type="button" size="sm" variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="button"
                size="sm"
                variant="destructive"
                disabled={submitting}
                onClick={() => void handleConfirm()}
              >
                {submitting ? "Removing..." : "Remove"}
              </Button>
            </DialogFooter>
          </div>
        )}
      </DialogContent>
    </Dialog>
  );
}
