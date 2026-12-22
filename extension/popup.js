const statusBadge = document.getElementById("status-badge");
const interceptToggle = document.getElementById("intercept-toggle");
const ignoreSiteRow = document.getElementById("ignore-site-row");
const ignoreSiteToggle = document.getElementById("ignore-site-toggle");
const activeHostEl = document.getElementById("active-host");
const btnSendAll = document.getElementById("btn-send-all");
const btnSendSelected = document.getElementById("btn-send-selected");
const extIdEl = document.getElementById("ext-id");
const btnCopyId = document.getElementById("btn-copy-id");
const messageEl = document.getElementById("message");

let currentActiveHost = null;

function showMessage(text, isError = false) {
  messageEl.hidden = !text;
  messageEl.textContent = text || "";
  messageEl.className = isError ? "message error" : "message";
}

function sendAction(payload) {
  return new Promise((resolve) => {
    chrome.runtime.sendMessage(payload, (response) => {
      if (chrome.runtime.lastError) {
        resolve({ ok: false, error: chrome.runtime.lastError.message });
        return;
      }
      resolve(response || {});
    });
  });
}

async function refreshState() {
  const state = await sendAction({ action: "get_state" });
  extIdEl.textContent = state.extensionId || chrome.runtime.id;
  interceptToggle.checked = Boolean(state.interceptEnabled);
  currentActiveHost = state.activeHost || null;

  if (currentActiveHost) {
    ignoreSiteRow.hidden = false;
    activeHostEl.textContent = currentActiveHost;
    ignoreSiteToggle.checked = Boolean(state.activeHostIgnored);
  } else {
    ignoreSiteRow.hidden = true;
  }

  if (state.connected) {
    statusBadge.textContent = "Connected";
    statusBadge.className = "badge badge-online";
    showMessage(state.error ? `Last error: ${state.error}` : "", Boolean(state.error));
  } else {
    statusBadge.textContent = "Offline";
    statusBadge.className = "badge badge-offline";
    showMessage(
      state.error || "Launch KinetixDM and register this Extension ID in Settings.",
      true,
    );
  }
}

interceptToggle.addEventListener("change", async () => {
  await sendAction({ action: "set_intercept", enabled: interceptToggle.checked });
});

ignoreSiteToggle.addEventListener("change", async () => {
  if (!currentActiveHost) return;
  const res = await sendAction({
    action: "set_host_ignored",
    host: currentActiveHost,
    ignored: ignoreSiteToggle.checked,
  });
  if (res.ok) {
    showMessage(
      ignoreSiteToggle.checked
        ? `Skipping downloads from ${currentActiveHost}.`
        : `Re-enabled interception for ${currentActiveHost}.`,
    );
  } else {
    showMessage(res.error || "Could not update site list.", true);
  }
});

btnSendAll.addEventListener("click", async () => {
  showMessage("Collecting page links...");
  const res = await sendAction({ action: "send_page_links", selectionOnly: false });
  if (res.ok) {
    showMessage(`Sent ${res.count} link(s) to KinetixDM.`);
  } else {
    showMessage(res.error || "Failed to send links.", true);
  }
});

btnSendSelected.addEventListener("click", async () => {
  showMessage("Collecting selected links...");
  const res = await sendAction({ action: "send_page_links", selectionOnly: true });
  if (res.ok) {
    showMessage(`Sent ${res.count} selected link(s) to KinetixDM.`);
  } else {
    showMessage(res.error || "Failed to send selected links.", true);
  }
});

btnCopyId.addEventListener("click", async () => {
  const id = extIdEl.textContent || chrome.runtime.id;
  try {
    await navigator.clipboard.writeText(id);
    btnCopyId.textContent = "Copied";
    setTimeout(() => {
      btnCopyId.textContent = "Copy";
    }, 1200);
  } catch {
    showMessage("Could not copy Extension ID.", true);
  }
});

void refreshState();
