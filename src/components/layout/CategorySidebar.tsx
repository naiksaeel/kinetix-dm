import {
  Archive,
  CheckCircle2,
  Clock,
  Download,
  FileText,
  Film,
  FolderKanban,
  Music,
  Package,
} from "lucide-react";
import { cn } from "@/lib/utils";
import type { SidebarFilter } from "@/types/download";

interface CategorySidebarProps {
  activeFilter: SidebarFilter;
  counts: Record<SidebarFilter, number>;
  onSelectFilter: (filter: SidebarFilter) => void;
}

const STATUS_ITEMS: { id: SidebarFilter; label: string; icon: typeof Download }[] = [
  { id: "all", label: "All Downloads", icon: FolderKanban },
  { id: "status:active", label: "Downloading", icon: Download },
  { id: "status:queued", label: "Queued", icon: Clock },
  { id: "status:completed", label: "Completed", icon: CheckCircle2 },
];

const CATEGORY_ITEMS: { id: SidebarFilter; label: string; icon: typeof Film }[] = [
  { id: "video", label: "Video", icon: Film },
  { id: "programs", label: "Programs", icon: Package },
  { id: "compressed", label: "Compressed", icon: Archive },
  { id: "documents", label: "Documents", icon: FileText },
  { id: "music", label: "Music", icon: Music },
];

export function CategorySidebar({
  activeFilter,
  counts,
  onSelectFilter,
}: CategorySidebarProps) {
  const renderItems = (items: typeof STATUS_ITEMS) =>
    items.map((item) => {
      const Icon = item.icon;
      const isActive = activeFilter === item.id;
      return (
        <button
          key={item.id}
          type="button"
          onClick={() => onSelectFilter(item.id)}
          className={cn(
            "flex w-full items-center justify-between rounded-md px-2 py-1.5 text-xs transition-colors",
            isActive
              ? "bg-primary/15 font-medium text-foreground"
              : "text-muted-foreground hover:bg-accent hover:text-foreground",
          )}
        >
          <span className="flex items-center gap-2">
            <Icon className="size-3.5" />
            <span>{item.label}</span>
          </span>
          <span className="tabular text-[11px] text-muted-foreground">
            {counts[item.id] ?? 0}
          </span>
        </button>
      );
    });

  return (
    <aside className="w-[210px] shrink-0 overflow-y-auto border-r bg-card px-2 py-2.5">
      <div className="space-y-0.5">
        <div className="px-2 pb-1 text-[11px] font-semibold tracking-wider text-muted-foreground uppercase">
          Transfers
        </div>
        {renderItems(STATUS_ITEMS)}
      </div>
      <div className="mt-4 space-y-0.5">
        <div className="px-2 pb-1 text-[11px] font-semibold tracking-wider text-muted-foreground uppercase">
          Categories
        </div>
        {renderItems(CATEGORY_ITEMS)}
      </div>
    </aside>
  );
}
