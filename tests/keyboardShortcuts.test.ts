import assert from "node:assert/strict";
import { describe, it } from "node:test";
import { DOWNLOAD_STATUS } from "../src/types/download.ts";
import {
  SHORTCUT_KEY,
  WORKBENCH_SHORTCUT_ACTION,
  isAddUrlShortcut,
  resolveWorkbenchShortcut,
  type ShortcutContext,
  type ShortcutEventLike,
} from "../src/utils/keyboardShortcuts.ts";

function makeEvent(overrides: Partial<ShortcutEventLike> = {}): ShortcutEventLike {
  return {
    key: "",
    ctrlKey: false,
    metaKey: false,
    altKey: false,
    shiftKey: false,
    repeat: false,
    defaultPrevented: false,
    ...overrides,
  };
}

function makeContext(overrides: Partial<ShortcutContext> = {}): ShortcutContext {
  return {
    hasOpenModal: false,
    selectedStatus: DOWNLOAD_STATUS.DOWNLOADING,
    isEditableTarget: false,
    isInteractiveTarget: false,
    isMenuOpen: false,
    ...overrides,
  };
}

describe("resolveWorkbenchShortcut", () => {
  it("opens Add URL modal on Ctrl+N when no modal is open", () => {
    const event = makeEvent({ key: SHORTCUT_KEY.ADD_URL, ctrlKey: true });
    assert.equal(isAddUrlShortcut(event), true);
    assert.deepEqual(resolveWorkbenchShortcut(event, makeContext()), {
      type: WORKBENCH_SHORTCUT_ACTION.OPEN_ADD_MODAL,
    });
  });

  it("ignores Ctrl+N when a modal is already open", () => {
    const event = makeEvent({ key: SHORTCUT_KEY.ADD_URL.toUpperCase(), ctrlKey: true });
    assert.equal(isAddUrlShortcut(event), true);
    assert.equal(
      resolveWorkbenchShortcut(event, makeContext({ hasOpenModal: true })),
      null,
    );
  });

  it("closes modal on Escape when a modal is open and event is not prevented", () => {
    const event = makeEvent({ key: SHORTCUT_KEY.ESCAPE });
    assert.deepEqual(
      resolveWorkbenchShortcut(event, makeContext({ hasOpenModal: true })),
      { type: WORKBENCH_SHORTCUT_ACTION.CLOSE_MODAL },
    );
    assert.equal(
      resolveWorkbenchShortcut(
        makeEvent({ key: SHORTCUT_KEY.ESCAPE, defaultPrevented: true }),
        makeContext({ hasOpenModal: true }),
      ),
      null,
    );
    assert.equal(resolveWorkbenchShortcut(event, makeContext({ hasOpenModal: false })), null);
  });

  it("requests removal on Delete when a download is selected outside editable inputs", () => {
    const event = makeEvent({ key: SHORTCUT_KEY.DELETE });
    assert.deepEqual(resolveWorkbenchShortcut(event, makeContext()), {
      type: WORKBENCH_SHORTCUT_ACTION.REQUEST_REMOVE_SELECTED,
    });
    assert.equal(
      resolveWorkbenchShortcut(event, makeContext({ selectedStatus: null })),
      null,
    );
    assert.equal(
      resolveWorkbenchShortcut(event, makeContext({ isEditableTarget: true })),
      null,
    );
    assert.equal(
      resolveWorkbenchShortcut(event, makeContext({ hasOpenModal: true })),
      null,
    );
    assert.equal(
      resolveWorkbenchShortcut(event, makeContext({ isMenuOpen: true })),
      null,
    );
  });

  it("toggles pause and resume on Space according to selected download status", () => {
    const space = makeEvent({
      key: SHORTCUT_KEY.SPACE,
      code: SHORTCUT_KEY.SPACE_CODE,
    });
    assert.deepEqual(
      resolveWorkbenchShortcut(
        space,
        makeContext({ selectedStatus: DOWNLOAD_STATUS.DOWNLOADING }),
      ),
      { type: WORKBENCH_SHORTCUT_ACTION.PAUSE_SELECTED },
    );
    assert.deepEqual(
      resolveWorkbenchShortcut(
        space,
        makeContext({ selectedStatus: DOWNLOAD_STATUS.PAUSED }),
      ),
      { type: WORKBENCH_SHORTCUT_ACTION.RESUME_SELECTED },
    );
    assert.deepEqual(
      resolveWorkbenchShortcut(
        space,
        makeContext({ selectedStatus: DOWNLOAD_STATUS.ERROR }),
      ),
      { type: WORKBENCH_SHORTCUT_ACTION.RESUME_SELECTED },
    );
    assert.equal(
      resolveWorkbenchShortcut(
        space,
        makeContext({ selectedStatus: DOWNLOAD_STATUS.COMPLETED }),
      ),
      null,
    );
    assert.deepEqual(
      resolveWorkbenchShortcut(
        space,
        makeContext({ selectedStatus: DOWNLOAD_STATUS.QUEUED }),
      ),
      { type: WORKBENCH_SHORTCUT_ACTION.PAUSE_SELECTED },
    );
  });

  it("ignores Space inside editable inputs, interactive controls, key repeat, or modals", () => {
    const space = makeEvent({
      key: SHORTCUT_KEY.SPACE,
      code: SHORTCUT_KEY.SPACE_CODE,
    });
    assert.equal(
      resolveWorkbenchShortcut(space, makeContext({ isEditableTarget: true })),
      null,
    );
    assert.equal(
      resolveWorkbenchShortcut(space, makeContext({ isInteractiveTarget: true })),
      null,
    );
    assert.equal(
      resolveWorkbenchShortcut(space, makeContext({ hasOpenModal: true })),
      null,
    );
    assert.equal(
      resolveWorkbenchShortcut(
        makeEvent({
          key: SHORTCUT_KEY.SPACE,
          code: SHORTCUT_KEY.SPACE_CODE,
          repeat: true,
        }),
        makeContext(),
      ),
      null,
    );
  });
});
