const NATIVE_HOST_NAME = "com.kinetixdm.host";
const MENU_DOWNLOAD_LINK = "kinetixdm-download-link";
const MENU_BATCH_LINKS = "kinetixdm-batch-links";
const STORAGE_KEY_INTERCEPT = "interceptEnabled";
const MAX_BATCH_LINKS = 500;

function isHttpUrl(rawUrl) {
  if (!rawUrl || typeof rawUrl !== "string") return false;
  try {
    const parsed = new URL(rawUrl);
    return parsed.protocol === "http:" || parsed.protocol === "https:";
  } catch {
    return false;
  }
}

async function getInterceptEnabled() {
  const stored = await chrome.storage.sync.get({ [STORAGE_KEY_INTERCEPT]: true });
  return Boolean(stored[STORAGE_KEY_INTERCEPT]);
}

async function buildCookieHeader(url) {
  if (!isHttpUrl(url)) return undefined;
  try {
    const cookies = await chrome.cookies.getAll({ url });
    if (!cookies || cookies.length === 0) return undefined;
    return cookies.map((c) => `${c.name}=${c.value}`).join("; ");
  } catch {
    return undefined;
  }
}

function sendToNativeHost(payload) {
  return new Promise((resolve) => {
    try {
      chrome.runtime.sendNativeMessage(NATIVE_HOST_NAME, payload, (response) => {
        const lastError = chrome.runtime.lastError;
        if (lastError) {
          resolve({ ok: false, error: lastError.message || "Native host unavailable" });
          return;
        }
        resolve(response || { ok: false, error: "Empty response from KinetixDM" });
      });
    } catch (err) {
      resolve({ ok: false, error: err instanceof Error ? err.message : String(err) });
    }
  });
}

function filenameFromPath(rawPath) {
  if (!rawPath || typeof rawPath !== "string") return undefined;
  const parts = rawPath.split(/[\\/]/);
  const leaf = parts[parts.length - 1];
  return leaf && leaf.trim() ? leaf.trim() : undefined;
}

async function handoffSingleDownload({ url, filename, referrer }) {
  if (!isHttpUrl(url)) {
    return { ok: false, error: "Only http(s) URLs can be sent to KinetixDM." };
  }
  const cookie = await buildCookieHeader(url);
  return sendToNativeHost({
    type: "add_download",
    url,
    filename: filename || undefined,
    referrer: isHttpUrl(referrer) ? referrer : undefined,
    userAgent: navigator.userAgent,
    cookie,
  });
}

async function collectTabLinks(tabId, selectionOnly) {
  const results = await chrome.scripting.executeScript({
    target: { tabId },
    args: [selectionOnly, MAX_BATCH_LINKS],
    func: (onlySelection, maxLinks) => {
      const seen = new Set();
      const collected = [];

      const pushLink = (rawHref, text, downloadAttr) => {
        if (!rawHref || collected.length >= maxLinks) return;
        let normalized;
        try {
          const resolved = new URL(rawHref, document.baseURI);
          if (resolved.protocol !== "http:" && resolved.protocol !== "https:") return;
          normalized = resolved.href;
        } catch {
          return;
        }
        if (seen.has(normalized)) return;
        seen.add(normalized);
        collected.push({
          url: normalized,
          filename: downloadAttr && downloadAttr.trim() ? downloadAttr.trim() : undefined,
          text: text && text.trim() ? text.trim().slice(0, 120) : undefined,
        });
      };

      const roots = [];
      if (onlySelection) {
        const sel = window.getSelection();
        if (sel && sel.rangeCount > 0 && !sel.isCollapsed) {
          for (let i = 0; i < sel.rangeCount; i += 1) {
            const container = document.createElement("div");
            container.appendChild(sel.getRangeAt(i).cloneContents());
            roots.push(container);
          }
        }
      }
      if (roots.length === 0) {
        roots.push(document);
      }

      for (const root of roots) {
        for (const el of root.querySelectorAll("a[href]")) {
          pushLink(el.getAttribute("href"), el.textContent, el.getAttribute("download"));
        }
        for (const el of root.querySelectorAll("video[src], audio[src], source[src]")) {
          pushLink(el.getAttribute("src"), el.getAttribute("title") || el.tagName.toLowerCase());
        }
      }

      return { pageUrl: location.href, links: collected };
    },
  });

  const payload = results && results[0] ? results[0].result : null;
  return payload || { pageUrl: undefined, links: [] };
}

async function sendTabLinks(tabId, pageUrl, selectionOnly) {
  let extracted;
  try {
    extracted = await collectTabLinks(tabId, selectionOnly);
  } catch (err) {
    return {
      ok: false,
      error: err instanceof Error ? err.message : "Cannot inspect this page.",
    };
  }
  if (!extracted.links || extracted.links.length === 0) {
    return { ok: false, error: "No http(s) links found on this page." };
  }
  const resolvedPageUrl = extracted.pageUrl || pageUrl;
  const cookie = await buildCookieHeader(resolvedPageUrl);
  return sendToNativeHost({
    type: "batch_links",
    pageUrl: resolvedPageUrl,
    referrer: isHttpUrl(resolvedPageUrl) ? resolvedPageUrl : undefined,
    userAgent: navigator.userAgent,
    cookie,
    links: extracted.links,
  });
}

function registerContextMenus() {
  chrome.contextMenus.removeAll(() => {
    chrome.contextMenus.create({
      id: MENU_DOWNLOAD_LINK,
      title: "Download with KinetixDM",
      contexts: ["link", "image", "video", "audio"],
    });
    chrome.contextMenus.create({
      id: MENU_BATCH_LINKS,
      title: "Download links with KinetixDM",
      contexts: ["page", "selection"],
    });
  });
}

chrome.runtime.onInstalled.addListener(registerContextMenus);
chrome.runtime.onStartup.addListener(registerContextMenus);

chrome.contextMenus.onClicked.addListener(async (info, tab) => {
  if (info.menuItemId === MENU_DOWNLOAD_LINK) {
    const targetUrl = info.linkUrl || info.srcUrl;
    await handoffSingleDownload({
      url: targetUrl,
      referrer: info.pageUrl || (tab ? tab.url : undefined),
    });
    return;
  }

  if (info.menuItemId === MENU_BATCH_LINKS && tab && tab.id !== undefined) {
    const hasSelection = Boolean(info.selectionText && info.selectionText.trim().length > 0);
    await sendTabLinks(tab.id, info.pageUrl || tab.url, hasSelection);
  }
});

chrome.downloads.onCreated.addListener(async (item) => {
  const interceptEnabled = await getInterceptEnabled();
  if (!interceptEnabled) return;

  const targetUrl = item.finalUrl || item.url;
  if (!isHttpUrl(targetUrl)) return;

  const response = await handoffSingleDownload({
    url: targetUrl,
    filename: filenameFromPath(item.filename),
    referrer: item.referrer,
  });

  if (response && response.ok) {
    try {
      await chrome.downloads.cancel(item.id);
      await chrome.downloads.erase({ id: item.id });
    } catch {
      // Download may have already finished before cancel arrived.
    }
  }
});

chrome.runtime.onMessage.addListener((message, _sender, sendResponse) => {
  if (!message || typeof message.action !== "string") {
    return false;
  }

  (async () => {
    switch (message.action) {
      case "get_state": {
        const [interceptEnabled, ping] = await Promise.all([
          getInterceptEnabled(),
          sendToNativeHost({ type: "ping" }),
        ]);
        sendResponse({
          extensionId: chrome.runtime.id,
          interceptEnabled,
          connected: Boolean(ping && ping.ok),
          error: ping && !ping.ok ? ping.error : undefined,
        });
        break;
      }
      case "set_intercept": {
        const nextValue = Boolean(message.enabled);
        await chrome.storage.sync.set({ [STORAGE_KEY_INTERCEPT]: nextValue });
        sendResponse({ ok: true, interceptEnabled: nextValue });
        break;
      }
      case "send_page_links": {
        const [tab] = await chrome.tabs.query({ active: true, currentWindow: true });
        if (!tab || tab.id === undefined) {
          sendResponse({ ok: false, error: "No active browser tab." });
          break;
        }
        const res = await sendTabLinks(tab.id, tab.url, Boolean(message.selectionOnly));
        sendResponse(res);
        break;
      }
      default:
        sendResponse({ ok: false, error: "Unknown extension action." });
    }
  })();

  return true;
});
