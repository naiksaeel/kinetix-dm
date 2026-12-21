import { DOWNLOAD_STATUS, type DownloadStatus } from "../types/download.ts";

export const WORKBENCH_SHORTCUT_ACTION = {
  OPEN_ADD_MODAL: "open-add-modal",
  CLOSE_MODAL: "close-modal",
  REQUEST_REMOVE_SELECTED: "request-remove-selected",
  PAUSE_SELECTED: "pause-selected",
  RESUME_SELECTED: "resume-selected",
} as const;

export type WorkbenchShortcutActionType =
  (typeof WORKBENCH_SHORTCUT_ACTION)[keyof typeof WORKBENCH_SHORTCUT_ACTION];

export type WorkbenchShortcutAction = {
  type: WorkbenchShortcutActionType;
};

export const SHORTCUT_KEY = {
  ADD_URL: "n",
  ESCAPE: "Escape",
  DELETE: "Delete",
  SPACE: " ",
  SPACE_CODE: "Space",
} as const;

export const PAUSABLE_STATUSES: ReadonlySet<DownloadStatus> = new Set([
  DOWNLOAD_STATUS.DOWNLOADING,
  DOWNLOAD_STATUS.QUEUED,
]);

export const RESUMABLE_STATUSES: ReadonlySet<DownloadStatus> = new Set([
  DOWNLOAD_STATUS.PAUSED,
  DOWNLOAD_STATUS.ERROR,
]);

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
  const hasOnlyCtrlModifier =
    event.ctrlKey && !event.metaKey && !event.altKey && !event.shiftKey;
  const isAddKey = event.key.toLowerCase() === SHORTCUT_KEY.ADD_URL;
  return hasOnlyCtrlModifier && isAddKey;
}

/**
 * Resolves a global keydown event into a workbench shortcut action, respecting
 * active modals, menus, editable inputs, and focused interactive controls.
 */
export function resolveWorkbenchShortcut(
  event: ShortcutEventLike,
  ctx: ShortcutContext,
): WorkbenchShortcutAction | null {
  const isEscapeKey = event.key === SHORTCUT_KEY.ESCAPE;
  if (isEscapeKey) {
    const shouldCloseModal = ctx.hasOpenModal && !event.defaultPrevented;
    return shouldCloseModal ? { type: WORKBENCH_SHORTCUT_ACTION.CLOSE_MODAL } : null;
  }

  const isAddShortcut = isAddUrlShortcut(event);
  if (isAddShortcut) {
    const canOpenAddModal = !ctx.hasOpenModal && !event.repeat;
    return canOpenAddModal
      ? { type: WORKBENCH_SHORTCUT_ACTION.OPEN_ADD_MODAL }
      : null;
  }

  const hasModifierKey =
    event.ctrlKey || event.metaKey || event.altKey || event.shiftKey;
  const isShortcutBlocked =
    ctx.hasOpenModal ||
    ctx.isMenuOpen ||
    Boolean(event.repeat) ||
    Boolean(event.defaultPrevented) ||
    hasModifierKey;
  if (isShortcutBlocked) {
    return null;
  }

  const isDeleteKey = event.key === SHORTCUT_KEY.DELETE;
  if (isDeleteKey) {
    const canRemoveSelected = !ctx.isEditableTarget && ctx.selectedStatus !== null;
    return canRemoveSelected
      ? { type: WORKBENCH_SHORTCUT_ACTION.REQUEST_REMOVE_SELECTED }
      : null;
  }

  const isSpaceKey =
    event.code === SHORTCUT_KEY.SPACE_CODE || event.key === SHORTCUT_KEY.SPACE;
  if (isSpaceKey) {
    const canToggleSelection =
      !ctx.isEditableTarget &&
      !ctx.isInteractiveTarget &&
      ctx.selectedStatus !== null;
    if (!canToggleSelection) {
      return null;
    }

    const isPausable =
      ctx.selectedStatus !== null && PAUSABLE_STATUSES.has(ctx.selectedStatus);
    if (isPausable) {
      return { type: WORKBENCH_SHORTCUT_ACTION.PAUSE_SELECTED };
    }

    const isResumable =
      ctx.selectedStatus !== null && RESUMABLE_STATUSES.has(ctx.selectedStatus);
    if (isResumable) {
      return { type: WORKBENCH_SHORTCUT_ACTION.RESUME_SELECTED };
    }
  }

  return null;
}
