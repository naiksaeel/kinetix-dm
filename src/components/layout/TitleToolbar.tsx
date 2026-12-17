import { Pause, Play, Plus, Search, Settings, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Separator } from "@/components/ui/separator";
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from "@/components/ui/tooltip";

interface TitleToolbarProps {
  hasSelection: boolean;
  canPause: boolean;
  canResume: boolean;
  searchQuery: string;
  onSearchChange: (value: string) => void;
  onAddClick: () => void;
  onResumeSelected: () => void;
  onPauseSelected: () => void;
  onDeleteSelected: () => void;
  onSettingsClick: () => void;
}

export function TitleToolbar({
  hasSelection,
  canPause,
  canResume,
  searchQuery,
  onSearchChange,
  onAddClick,
  onResumeSelected,
  onPauseSelected,
  onDeleteSelected,
  onSettingsClick,
}: TitleToolbarProps) {
  return (
    <header className="flex items-center justify-between gap-2 border-b bg-card px-3 py-2">
      <div className="flex items-center gap-1.5">
        <Tooltip>
          <TooltipTrigger asChild>
            <Button size="sm" onClick={onAddClick}>
              <Plus className="size-3.5" />
              <span>Add URL</span>
            </Button>
          </TooltipTrigger>
          <TooltipContent>Add new download (Ctrl+N)</TooltipContent>
        </Tooltip>

        <Separator orientation="vertical" className="mx-1 h-5" />

        <Button
          size="sm"
          variant="secondary"
          disabled={!canResume}
          onClick={onResumeSelected}
        >
          <Play className="size-3.5" />
          <span>Resume</span>
        </Button>

        <Button
          size="sm"
          variant="secondary"
          disabled={!canPause}
          onClick={onPauseSelected}
        >
          <Pause className="size-3.5" />
          <span>Pause</span>
        </Button>

        <Button
          size="sm"
          variant="outline"
          disabled={!hasSelection}
          onClick={onDeleteSelected}
          className="hover:border-destructive hover:text-destructive"
        >
          <Trash2 className="size-3.5" />
          <span>Remove</span>
        </Button>
      </div>

      <div className="flex items-center gap-2">
        <div className="relative flex items-center">
          <Search className="pointer-events-none absolute left-2.5 size-3.5 text-muted-foreground" />
          <Input
            value={searchQuery}
            onChange={(e) => onSearchChange(e.target.value)}
            placeholder="Filter downloads..."
            className="h-8 w-52 bg-background pl-8 text-xs"
          />
        </div>
        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              size="icon-sm"
              variant="outline"
              aria-label="Settings"
              onClick={onSettingsClick}
            >
              <Settings className="size-4" />
            </Button>
          </TooltipTrigger>
          <TooltipContent>Settings</TooltipContent>
        </Tooltip>
      </div>
    </header>
  );
}
