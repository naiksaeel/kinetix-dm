import { Separator } from "@/components/ui/separator";
import { formatSpeed } from "@/utils/format";

interface StatusBarProps {
  activeCount: number;
  queuedCount: number;
  totalSpeedBps: number;
  speedLimitBps: number | null;
}

export function StatusBar({
  activeCount,
  queuedCount,
  totalSpeedBps,
  speedLimitBps,
}: StatusBarProps) {
  return (
    <footer className="tabular flex h-7 items-center gap-3 border-t bg-card px-3 text-xs text-muted-foreground">
      <span>Active: {activeCount}</span>
      <Separator orientation="vertical" className="h-3.5" />
      <span>Queued: {queuedCount}</span>
      <Separator orientation="vertical" className="h-3.5" />
      <span>Total Speed: {formatSpeed(totalSpeedBps)}</span>
      <span className="ml-auto">
        Limit: {speedLimitBps ? formatSpeed(speedLimitBps) : "Unlimited"}
      </span>
    </footer>
  );
}
