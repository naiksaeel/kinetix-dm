import assert from "node:assert/strict";
import { describe, it } from "node:test";
import {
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
    selectedStatus: "downloading",
    isEditableTarget: false,
    isInteractiveTarget: false,
    isMenuOpen: false,
    ...overrides,
  };
}

describe("resolveWorkbenchShortcut", () => {
  it("opens Add URL modal on Ctrl+N when no modal is open", () => {
    const event = makeEvent({ key: "n", ctrlKey: true });
    assert.equal(isAddUrlShortcut(event), true);
    assert.deepEqual(resolveWorkbenchShortcut(event, makeContext()), {
      type: "open-add-modal",
    });
  });

  it("ignores Ctrl+N when a modal is already open", () => {
    const event = makeEvent({ key: "N", ctrlKey: true });
    assert.equal(isAddUrlShortcut(event), true);
    assert.equal(
      resolveWorkbenchShortcut(event, makeContext({ hasOpenModal: true })),
      null,
    );
  });

  it("closes modal on Escape when a modal is open and event is not prevented", () => {
    const event = makeEvent({ key: "Escape" });
    assert.deepEqual(
      resolveWorkbenchShortcut(event, makeContext({ hasOpenModal: true })),
      { type: "close-modal" },
    );
    assert.equal(
      resolveWorkbenchShortcut(
        makeEvent({ key: "Escape", defaultPrevented: true }),
        makeContext({ hasOpenModal: true }),
      ),
      null,
    );
    assert.equal(resolveWorkbenchShortcut(event, makeContext({ hasOpenModal: false })), null);
  });

  it("requests removal on Delete when a download is selected outside editable inputs", () => {
    const event = makeEvent({ key: "Delete" });
    assert.deepEqual(resolveWorkbenchShortcut(event, makeContext()), {
      type: "request-remove-selected",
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
    const space = makeEvent({ key: " ", code: "Space" });
    assert.deepEqual(
      resolveWorkbenchShortcut(space, makeContext({ selectedStatus: "downloading" })),
      { type: "pause-selected" },
    );
    assert.deepEqual(
      resolveWorkbenchShortcut(space, makeContext({ selectedStatus: "paused" })),
      { type: "resume-selected" },
    );
    assert.deepEqual(
      resolveWorkbenchShortcut(space, makeContext({ selectedStatus: "error" })),
      { type: "resume-selected" },
    );
    assert.equal(
      resolveWorkbenchShortcut(space, makeContext({ selectedStatus: "completed" })),
      null,
    );
    assert.equal(
      resolveWorkbenchShortcut(space, makeContext({ selectedStatus: "queued" })),
      null,
    );
  });

  it("ignores Space inside editable inputs, interactive controls, key repeat, or modals", () => {
    const space = makeEvent({ key: " ", code: "Space" });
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
      resolveWorkbenchShortcut(makeEvent({ key: " ", code: "Space", repeat: true }), makeContext()),
      null,
    );
  });
});
