import type { ReactNode } from "react";

interface AppShellProps {
  toolbar: ReactNode;
  sidebar: ReactNode;
  main: ReactNode;
  inspector: ReactNode;
  statusBar: ReactNode;
}

export function AppShell({ toolbar, sidebar, main, inspector, statusBar }: AppShellProps) {
  return (
    <div className="flex h-screen flex-col bg-background text-foreground">
      {toolbar}
      <div className="flex min-h-0 flex-1">
        {sidebar}
        <div className="flex min-w-0 flex-1 flex-col">
          <main className="min-h-0 flex-1 overflow-auto">{main}</main>
          {inspector}
        </div>
      </div>
      {statusBar}
    </div>
  );
}
