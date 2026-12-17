import { Progress } from "@/components/ui/progress";
import type { DownloadTask } from "@/types/download";
import { formatBytes } from "@/utils/format";

interface SegmentInspectorProps {
  task: DownloadTask | null;
}

export function SegmentInspector({ task }: SegmentInspectorProps) {
  if (!task) {
    return (
      <section className="border-t bg-card px-3 py-2.5 text-xs text-muted-foreground">
        Select a download to inspect segment connections and file metadata.
      </section>
    );
  }

  const cols = Math.min(Math.max(task.segments.length, 1), 8);
  const hasKnownRange = task.totalBytes !== null || task.status === "completed";

  return (
    <section className="space-y-2 border-t bg-card px-3 py-2.5">
      <div className="flex items-center justify-between text-xs">
        <span className="font-semibold text-foreground">
          {task.filename} ({task.connections} connections
          {task.supportsRanges ? "" : " · single-stream"})
        </span>
        <span className="tabular text-muted-foreground">
          {formatBytes(task.downloadedBytes)} / {formatBytes(task.totalBytes)}
        </span>
      </div>
      <div
        className="grid gap-1.5"
        style={{ gridTemplateColumns: `repeat(${cols}, minmax(0, 1fr))` }}
      >
        {task.segments.map((seg) => {
          const segTotal = seg.endByte - seg.startByte + 1;
          const pct =
            seg.status === "completed"
              ? 100
              : hasKnownRange && segTotal > 0
                ? Math.min(100, (seg.downloadedBytes / segTotal) * 100)
                : 0;
          return (
            <Progress
              key={seg.index}
              value={pct}
              className="h-2 rounded-xs"
              title={`Segment ${seg.index + 1}: ${hasKnownRange ? `${pct.toFixed(0)}%` : formatBytes(seg.downloadedBytes)}`}
            />
          );
        })}
      </div>
      <div className="truncate font-mono text-[11px] text-muted-foreground" title={task.url}>
        {task.url}
      </div>
      {task.status === "error" && task.errorMessage && (
        <div
          className="truncate rounded border border-destructive/40 bg-destructive/10 px-2 py-1 text-[11px] text-destructive"
          title={task.errorMessage}
        >
          Error: {task.errorMessage}
        </div>
      )}
    </section>
  );
}
