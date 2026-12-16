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
import type { DownloadStatus, DownloadTask } from "@/types/download";
import { formatBytes, formatEta, formatSpeed } from "@/utils/format";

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
  downloading: "border-primary/40 bg-primary/15 text-primary",
  completed: "border-emerald-500/40 bg-emerald-500/15 text-emerald-400",
  paused: "border-amber-500/40 bg-amber-500/15 text-amber-400",
  queued: "border-violet-500/40 bg-violet-500/15 text-violet-400",
  error: "border-destructive/40 bg-destructive/15 text-destructive",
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
  const hasKnownTotal = task.totalBytes !== null && task.totalBytes > 0;
  const isUnknownStreaming = task.totalBytes === null && task.status === "downloading";
  const percent =
    task.status === "completed"
      ? 100
      : hasKnownTotal
        ? Math.min(100, (task.downloadedBytes / task.totalBytes!) * 100)
        : 0;
  const displaySize =
    task.totalBytes !== null
      ? formatBytes(task.totalBytes)
      : task.downloadedBytes > 0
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
        {task.status === "downloading" ? (
          <ContextMenuItem onClick={() => onPause(task.id)}>Pause</ContextMenuItem>
        ) : (
          <ContextMenuItem
            disabled={task.status === "completed"}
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
