import { useEffect, useRef } from "react";
import type { DownloadTask } from "@/types/download";
import {
  WORKBENCH_SHORTCUT_ACTION,
  isAddUrlShortcut,
  resolveWorkbenchShortcut,
} from "@/utils/keyboardShortcuts";

const EDITABLE_TARGET_SELECTOR =
  'input, textarea, select, [contenteditable="true"], [contenteditable=""]';

const INTERACTIVE_TARGET_SELECTOR =
  'button, a[href], summary, [role="button"], [role="menuitem"], [role="switch"], [role="checkbox"], [role="radio"], [role="slider"], [role="tab"]';

const OPEN_MENU_SELECTOR = '[role="menu"]';

function isEditableTarget(target: EventTarget | null): boolean {
  const isHtmlElement = target instanceof HTMLElement;
  if (!isHtmlElement) return false;
  if (target.isContentEditable) return true;
  return target.closest(EDITABLE_TARGET_SELECTOR) !== null;
}

function isInteractiveTarget(target: EventTarget | null): boolean {
  const isHtmlElement = target instanceof HTMLElement;
  if (!isHtmlElement) return false;
  return target.closest(INTERACTIVE_TARGET_SELECTOR) !== null;
}

export interface UseWorkbenchShortcutsOptions {
  selectedTask: DownloadTask | null;
  showAddModal: boolean;
  showSettingsModal: boolean;
  pendingRemoveTask: DownloadTask | null;
  hasCompletedModal: boolean;
  hasBatchModal?: boolean;
  onOpenAddModal: () => void;
  onCloseAddModal: () => void;
  onCloseSettingsModal: () => void;
  onCloseRemoveModal: () => void;
  onCloseCompletedModal: () => void;
  onCloseBatchModal?: () => void;
  onRequestRemove: (task: DownloadTask) => void;
  onPause: (id: string) => void;
  onResume: (id: string) => void;
}

/**
 * Registers global keyboard shortcuts for the workbench and dispatches actions
 * via a ref-backed snapshot so progress ticks do not re-bind the window listener.
 */
export function useWorkbenchShortcuts(options: UseWorkbenchShortcutsOptions): void {
  const stateRef = useRef(options);

  useEffect(() => {
    stateRef.current = options;
  });

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      const shouldPreventBrowserNewWindow = isAddUrlShortcut(event);
      if (shouldPreventBrowserNewWindow) {
        event.preventDefault();
      }

      const current = stateRef.current;
      const hasOpenModal =
        current.showAddModal ||
        current.showSettingsModal ||
        current.pendingRemoveTask !== null ||
        current.hasCompletedModal ||
        Boolean(current.hasBatchModal);
      const isMenuOpen = document.querySelector(OPEN_MENU_SELECTOR) !== null;

      const action = resolveWorkbenchShortcut(event, {
        hasOpenModal,
        selectedStatus: current.selectedTask?.status ?? null,
        isEditableTarget: isEditableTarget(event.target),
        isInteractiveTarget: isInteractiveTarget(event.target),
        isMenuOpen,
      });

      if (!action) return;

      event.preventDefault();
      switch (action.type) {
        case WORKBENCH_SHORTCUT_ACTION.OPEN_ADD_MODAL:
          current.onOpenAddModal();
          break;
        case WORKBENCH_SHORTCUT_ACTION.CLOSE_MODAL:
          if (current.pendingRemoveTask !== null) {
            current.onCloseRemoveModal();
          } else if (current.hasBatchModal) {
            current.onCloseBatchModal?.();
          } else if (current.hasCompletedModal) {
            current.onCloseCompletedModal();
          } else if (current.showSettingsModal) {
            current.onCloseSettingsModal();
          } else if (current.showAddModal) {
            current.onCloseAddModal();
          }
          break;
        case WORKBENCH_SHORTCUT_ACTION.REQUEST_REMOVE_SELECTED:
          if (current.selectedTask) {
            current.onRequestRemove(current.selectedTask);
          }
          break;
        case WORKBENCH_SHORTCUT_ACTION.PAUSE_SELECTED:
          if (current.selectedTask) {
            current.onPause(current.selectedTask.id);
          }
          break;
        case WORKBENCH_SHORTCUT_ACTION.RESUME_SELECTED:
          if (current.selectedTask) {
            current.onResume(current.selectedTask.id);
          }
          break;
      }
    };

    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);
}
