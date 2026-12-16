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
      <div className="grid grid-cols-8 gap-1.5">
        {task.segments.map((seg) => {
          const segTotal = seg.endByte - seg.startByte + 1;
          const pct = segTotal > 0 ? Math.min(100, (seg.downloadedBytes / segTotal) * 100) : 0;
          return (
            <Progress
              key={seg.index}
              value={pct}
              className="h-2 rounded-xs"
              title={`Segment ${seg.index + 1}: ${pct.toFixed(0)}%`}
            />
          );
        })}
      </div>
      <div className="truncate font-mono text-[11px] text-muted-foreground" title={task.url}>
        {task.url}
      </div>
    </section>
  );
}
