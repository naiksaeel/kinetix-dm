import { Button } from "@/components/ui/button";
import {
  Table,
  TableBody,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import type { DownloadTask } from "@/types/download";
import { DownloadRow } from "./DownloadRow";

interface DownloadTableProps {
  tasks: DownloadTask[];
  selectedId: string | null;
  onSelect: (id: string) => void;
  onAddClick: () => void;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
  onOpenFolder: (task: DownloadTask) => void;
  onRemove: (id: string, deleteFile: boolean) => void;
}

export function DownloadTable({
  tasks,
  selectedId,
  onSelect,
  onAddClick,
  onPause,
  onResume,
  onOpenFolder,
  onRemove,
}: DownloadTableProps) {
  if (tasks.length === 0) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 text-muted-foreground">
        <p className="text-sm font-semibold text-foreground">No downloads in this view</p>
        <p className="mb-1 text-xs">
          Click <strong className="text-foreground">Add URL</strong> or press{" "}
          <code className="rounded bg-secondary px-1.5 py-0.5 text-[11px]">Ctrl+N</code> to
          start a segmented download.
        </p>
        <Button size="sm" onClick={onAddClick}>
          Add URL
        </Button>
      </div>
    );
  }

  return (
    <Table>
      <TableHeader className="sticky top-0 z-10 bg-card">
        <TableRow className="border-b hover:bg-transparent">
          <TableHead className="h-8 text-[11px] tracking-wide text-muted-foreground uppercase">
            File Name
          </TableHead>
          <TableHead className="h-8 text-[11px] tracking-wide text-muted-foreground uppercase">
            Size
          </TableHead>
          <TableHead className="h-8 text-[11px] tracking-wide text-muted-foreground uppercase">
            Progress
          </TableHead>
          <TableHead className="h-8 text-[11px] tracking-wide text-muted-foreground uppercase">
            Speed
          </TableHead>
          <TableHead className="h-8 text-[11px] tracking-wide text-muted-foreground uppercase">
            ETA
          </TableHead>
          <TableHead className="h-8 text-[11px] tracking-wide text-muted-foreground uppercase">
            Status
          </TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {tasks.map((task) => (
          <DownloadRow
            key={task.id}
            task={task}
            isSelected={task.id === selectedId}
            onSelect={onSelect}
            onPause={onPause}
            onResume={onResume}
            onOpenFolder={onOpenFolder}
            onRemove={onRemove}
          />
        ))}
      </TableBody>
    </Table>
  );
}
