(() => {
  const STORAGE_KEY_INTERCEPT = "interceptEnabled";
  const STORAGE_KEY_APP_ONLINE = "appOnline";

  const DOWNLOADABLE_EXTENSIONS = new Set([
    "zip", "rar", "7z", "7zip", "tar", "gz", "tgz", "xz", "txz", "bz2", "tbz2", "zst",
    "iso", "img", "cab", "exe", "msi", "msix", "dmg", "pkg", "run", "appimage", "deb",
    "rpm", "apk", "xapk", "ipa", "jar", "whl", "nupkg", "vsix", "crx", "mp4", "mkv",
    "webm", "avi", "mov", "flv", "wmv", "m4v", "3gp", "ts", "mp3", "flac", "wav", "aac",
    "ogg", "opus", "m4a", "wma", "aiff", "pdf", "doc", "docx", "xls", "xlsx", "ppt",
    "pptx", "rtf", "epub", "mobi", "csv", "torrent", "bin", "dat",
  ]);

  let interceptEnabled = true;
  let appOnline = true;
  let ready = false;

  function hydrate() {
    if (!chrome.storage) return;
    chrome.storage.sync.get({ [STORAGE_KEY_INTERCEPT]: true }, (syncData) => {
      if (chrome.runtime.lastError) return;
      interceptEnabled = Boolean(syncData[STORAGE_KEY_INTERCEPT]);
      chrome.storage.local.get({ [STORAGE_KEY_APP_ONLINE]: true }, (localData) => {
        if (chrome.runtime.lastError) return;
        appOnline = Boolean(localData[STORAGE_KEY_APP_ONLINE]);
        ready = true;
      });
    });
  }

  chrome.storage.onChanged.addListener((changes, areaName) => {
    if (areaName === "sync" && STORAGE_KEY_INTERCEPT in changes) {
      interceptEnabled = Boolean(changes[STORAGE_KEY_INTERCEPT].newValue);
      ready = true;
    } else if (areaName === "local" && STORAGE_KEY_APP_ONLINE in changes) {
      appOnline = Boolean(changes[STORAGE_KEY_APP_ONLINE].newValue);
      ready = true;
    }
  });

  function hasDownloadableExtension(name) {
    if (!name || typeof name !== "string") return false;
    const dot = name.lastIndexOf(".");
    if (dot <= 0 || dot >= name.length - 1) return false;
    const ext = name.slice(dot + 1).toLowerCase();
    return DOWNLOADABLE_EXTENSIONS.has(ext);
  }

  function isLikelyDownloadLink(anchor, resolvedUrl) {
    if (anchor.hasAttribute("download")) return true;
    const segments = resolvedUrl.pathname.split("/").filter(Boolean);
    const lastSegment = segments.length > 0 ? segments[segments.length - 1] : "";
    if (hasDownloadableExtension(lastSegment)) return true;

    for (const [key, val] of resolvedUrl.searchParams.entries()) {
      const lowerKey = key.toLowerCase();
      const lowerVal = val.toLowerCase();
      if ((lowerKey === "download" || lowerKey === "dl") && (lowerVal === "1" || lowerVal === "true")) {
        return true;
      }
      if (hasDownloadableExtension(val)) return true;
    }
    return false;
  }

  document.addEventListener(
    "click",
    (event) => {
      if (!ready || !interceptEnabled || !appOnline) return;
      if (event.defaultPrevented || event.button !== 0) return;
      // Hold Alt/Ctrl/Meta/Shift to let the browser handle the click normally.
      if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return;

      const target = event.target;
      if (!(target instanceof Element)) return;
      const anchor = target.closest("a[href]");
      if (!(anchor instanceof HTMLAnchorElement)) return;

      let resolvedUrl;
      try {
        resolvedUrl = new URL(anchor.getAttribute("href") || "", document.baseURI);
      } catch {
        return;
      }
      if (resolvedUrl.protocol !== "http:" && resolvedUrl.protocol !== "https:") return;
      if (!isLikelyDownloadLink(anchor, resolvedUrl)) return;

      // Prevent Chrome/Edge from starting its download manager or opening Save As.
      event.preventDefault();
      event.stopPropagation();

      const downloadAttr = anchor.getAttribute("download");
      const filename = downloadAttr && downloadAttr.trim() ? downloadAttr.trim() : undefined;
      try {
        chrome.runtime.sendMessage(
          {
            action: "intercept_link",
            url: resolvedUrl.href,
            filename,
            referrer: location.href,
          },
          () => {
            void chrome.runtime.lastError;
          },
        );
      } catch {
        // Extension context invalidated after reload.
      }
    },
    true,
  );

  hydrate();
})();
