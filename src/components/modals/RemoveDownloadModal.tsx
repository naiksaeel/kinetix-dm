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
import { DOWNLOAD_STATUS, type DownloadTask } from "@/types/download";

interface DeleteFileChoice {
  taskId: string;
  isCompleted: boolean;
  checked: boolean;
}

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
  const [deleteFileChoice, setDeleteFileChoice] =
    useState<DeleteFileChoice | null>(null);
  const [submitting, setSubmitting] = useState(false);

  const taskId = task?.id ?? null;
  const isOpen = task !== null;
  const isCompleted = task?.status === DOWNLOAD_STATUS.COMPLETED;
  const fileTargetLabel = isCompleted ? "downloaded file" : ".part file";
  const hasMatchingChoice =
    deleteFileChoice !== null &&
    deleteFileChoice.taskId === taskId &&
    deleteFileChoice.isCompleted === isCompleted;
  const deleteFile = hasMatchingChoice
    ? deleteFileChoice.checked
    : !isCompleted;

  useEffect(() => {
    if (taskId === null) {
      setDeleteFileChoice(null);
    }
  }, [taskId]);

  function handleDeleteFileChange(checked: boolean) {
    if (taskId === null) return;
    setDeleteFileChoice({ taskId, isCompleted, checked });
  }

  function handleClose() {
    setDeleteFileChoice(null);
    onClose();
  }

  async function handleConfirm() {
    if (!task) return;
    setSubmitting(true);
    try {
      await onConfirm(task.id, deleteFile);
      handleClose();
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <Dialog open={isOpen} onOpenChange={(nextOpen) => !nextOpen && handleClose()}>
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
                Also delete {fileTargetLabel} from disk
              </Label>
              <Switch
                id="rm-delete-file"
                size="sm"
                checked={deleteFile}
                onCheckedChange={handleDeleteFileChange}
              />
            </div>

            <DialogFooter className="pt-1">
              <Button type="button" size="sm" variant="outline" onClick={handleClose}>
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
