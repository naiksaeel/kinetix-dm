import type { DownloadStatus } from "../types/download";

export type WorkbenchShortcutAction =
  | { type: "open-add-modal" }
  | { type: "close-modal" }
  | { type: "request-remove-selected" }
  | { type: "pause-selected" }
  | { type: "resume-selected" };

export interface ShortcutEventLike {
  key: string;
  code?: string;
  ctrlKey: boolean;
  metaKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  repeat?: boolean;
  defaultPrevented?: boolean;
}

export interface ShortcutContext {
  hasOpenModal: boolean;
  selectedStatus: DownloadStatus | null;
  isEditableTarget: boolean;
  isInteractiveTarget: boolean;
  isMenuOpen: boolean;
}

export function isAddUrlShortcut(event: ShortcutEventLike): boolean {
  return (
    event.ctrlKey &&
    !event.metaKey &&
    !event.altKey &&
    !event.shiftKey &&
    event.key.toLowerCase() === "n"
  );
}

/**
 * Resolves a global keydown event into a workbench shortcut action, respecting
 * active modals, menus, editable inputs, and focused interactive controls.
 */
export function resolveWorkbenchShortcut(
  event: ShortcutEventLike,
  ctx: ShortcutContext,
): WorkbenchShortcutAction | null {
  if (event.key === "Escape") {
    if (ctx.hasOpenModal && !event.defaultPrevented) {
      return { type: "close-modal" };
    }
    return null;
  }

  if (isAddUrlShortcut(event)) {
    if (ctx.hasOpenModal || event.repeat) return null;
    return { type: "open-add-modal" };
  }

  if (
    ctx.hasOpenModal ||
    ctx.isMenuOpen ||
    event.repeat ||
    event.defaultPrevented ||
    event.ctrlKey ||
    event.metaKey ||
    event.altKey ||
    event.shiftKey
  ) {
    return null;
  }

  if (event.key === "Delete") {
    if (ctx.isEditableTarget || ctx.selectedStatus === null) return null;
    return { type: "request-remove-selected" };
  }

  if (event.code === "Space" || event.key === " ") {
    if (ctx.isEditableTarget || ctx.isInteractiveTarget || ctx.selectedStatus === null) {
      return null;
    }
    if (ctx.selectedStatus === "downloading") {
      return { type: "pause-selected" };
    }
    if (ctx.selectedStatus === "paused" || ctx.selectedStatus === "error") {
      return { type: "resume-selected" };
    }
  }

  return null;
}
