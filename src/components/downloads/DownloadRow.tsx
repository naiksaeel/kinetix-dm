import { Badge } from "@/components/ui/badge";
import {
  ContextMenu,
  ContextMenuContent,
  ContextMenuItem,
  ContextMenuSeparator,
  ContextMenuTrigger,
} from "@/components/ui/context-menu";
import { Progress } from "@/components/ui/progress";
import { TableCell, TableRow } from "@/components/ui/table";
import { cn } from "@/lib/utils";
import {
  DOWNLOAD_STATUS,
  type DownloadStatus,
  type DownloadTask,
} from "@/types/download";
import { formatBytes, formatEta, formatSpeed } from "@/utils/format";
import {
  PAUSABLE_STATUSES,
  RESUMABLE_STATUSES,
} from "@/utils/keyboardShortcuts";

interface DownloadRowProps {
  task: DownloadTask;
  isSelected: boolean;
  onSelect: (id: string) => void;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onOpenFolder: (task: DownloadTask) => void;
  onRemove: (id: string, deleteFile: boolean) => void;
}

const STATUS_BADGE_CLASSES: Record<DownloadStatus, string> = {
  [DOWNLOAD_STATUS.DOWNLOADING]: "border-primary/40 bg-primary/15 text-primary",
  [DOWNLOAD_STATUS.COMPLETED]:
    "border-status-done/40 bg-status-done/15 text-status-done",
  [DOWNLOAD_STATUS.PAUSED]:
    "border-status-paused/40 bg-status-paused/15 text-status-paused",
  [DOWNLOAD_STATUS.QUEUED]:
    "border-status-queued/40 bg-status-queued/15 text-status-queued",
  [DOWNLOAD_STATUS.ERROR]:
    "border-status-error/40 bg-status-error/15 text-status-error",
};

export function DownloadRow({
  task,
  isSelected,
  onSelect,
  onPause,
  onResume,
  onOpenFolder,
  onRemove,
}: DownloadRowProps) {
  const isCompleted = task.status === DOWNLOAD_STATUS.COMPLETED;
  const isDownloading = task.status === DOWNLOAD_STATUS.DOWNLOADING;
  const canPause = PAUSABLE_STATUSES.has(task.status);
  const canResume = RESUMABLE_STATUSES.has(task.status);
  const hasKnownTotal = task.totalBytes !== null && task.totalBytes > 0;
  const isUnknownStreaming = task.totalBytes === null && isDownloading;
  const hasDownloadedBytes = task.downloadedBytes > 0;
  const percent = isCompleted
    ? 100
    : hasKnownTotal
      ? Math.min(100, (task.downloadedBytes / task.totalBytes!) * 100)
      : 0;
  const displaySize =
    task.totalBytes !== null
      ? formatBytes(task.totalBytes)
      : hasDownloadedBytes
        ? formatBytes(task.downloadedBytes)
        : "--";

  return (
    <ContextMenu>
      <ContextMenuTrigger asChild>
        <TableRow
          data-state={isSelected ? "selected" : undefined}
          onClick={() => onSelect(task.id)}
          className={cn(
            "h-9 cursor-pointer border-b border-border/70 text-xs",
            isSelected && "bg-primary/15 hover:bg-primary/20",
          )}
        >
          <TableCell className="max-w-[280px] truncate py-1.5 font-medium" title={task.url}>
            {task.filename}
          </TableCell>
          <TableCell className="tabular py-1.5 text-muted-foreground">
            {displaySize}
          </TableCell>
          <TableCell className="py-1.5">
            <div className="flex items-center gap-2">
              <Progress
                value={isUnknownStreaming ? 100 : percent}
                className={cn("h-1.5 w-32", isUnknownStreaming && "animate-pulse opacity-60")}
              />
              <span className="tabular w-9 text-right text-muted-foreground">
                {isUnknownStreaming ? "--" : `${percent.toFixed(0)}%`}
              </span>
            </div>
          </TableCell>
          <TableCell className="tabular py-1.5 text-muted-foreground">
            {formatSpeed(task.speedBps)}
          </TableCell>
          <TableCell className="tabular py-1.5 text-muted-foreground">
            {formatEta(task.etaSeconds)}
          </TableCell>
          <TableCell className="py-1.5">
            <Badge
              variant="outline"
              title={task.errorMessage ?? task.status}
              className={cn("capitalize", STATUS_BADGE_CLASSES[task.status])}
            >
              {task.status}
            </Badge>
          </TableCell>
        </TableRow>
      </ContextMenuTrigger>
      <ContextMenuContent className="w-44">
        {canPause ? (
          <ContextMenuItem onClick={() => onPause(task.id)}>Pause</ContextMenuItem>
        ) : (
          <ContextMenuItem
            disabled={isCompleted || !canResume}
            onClick={() => onResume(task.id)}
          >
            Resume
          </ContextMenuItem>
        )}
        <ContextMenuSeparator />
        <ContextMenuItem onClick={() => onOpenFolder(task)}>
          Open folder
        </ContextMenuItem>
        <ContextMenuItem variant="destructive" onClick={() => onRemove(task.id, false)}>
          Remove from list
        </ContextMenuItem>
        <ContextMenuItem variant="destructive" onClick={() => onRemove(task.id, true)}>
          Remove &amp; delete file
        </ContextMenuItem>
      </ContextMenuContent>
    </ContextMenu>
  );
}
