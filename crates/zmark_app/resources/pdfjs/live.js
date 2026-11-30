// Keep one interactive viewer in front while PDF.js paints the new revision
// behind it. An idle frame keeps its viewer code but releases its PDF worker.
const statusMessage = document.querySelector("output");
const client = crypto.randomUUID();
let active, pending, spare, latest, failedVersion, lastJump;
let timer,
  polling = false,
  pollAgain = false;

function frame() {
  const element = document.createElement("iframe");
  element.title = "PDF";
  element.allowFullscreen = true;
  element.inert = Boolean(active);
  const lifetime = new AbortController();
  const slot = { element, lifetime };
  slot.ready = new Promise((resolve, reject) => {
    document.addEventListener(
      "webviewerloaded",
      function loaded(event) {
        if (event.detail.source !== element.contentWindow) return;
        document.removeEventListener("webviewerloaded", loaded);
        try {
          resolve(element.contentWindow.zmarkConfigureViewer());
        } catch (error) {
          reject(error);
        }
      },
      { signal: lifetime.signal },
    );
    lifetime.signal.addEventListener(
      "abort",
      () => reject(lifetime.signal.reason),
      { once: true },
    );
    element.addEventListener(
      "load",
      () => {
        if (!element.contentWindow.PDFViewerApplication)
          reject(new Error("PDF viewer failed to load"));
      },
      { once: true },
    );
  });
  element.src = "viewer.html?file=";
  document.body.prepend(element);
  return slot;
}

function discard(slot) {
  slot.lifetime.abort();
  slot.element.remove();
}

function release(slot) {
  slot.element.classList.remove("password-prompt");
  slot.element.inert = true;
  spare = slot;
  slot.ready = slot.reader.app.close().then(() => slot.reader);
  slot.ready.catch(() => {
    if (spare === slot) {
      spare = undefined;
      discard(slot);
    }
  });
}

function readingPosition() {
  return active?.reader.state();
}

function align(reader, previous) {
  if (!previous) return;
  const { app } = reader;
  const viewer = app.pdfViewer;
  if (viewer.scrollMode !== previous.scroll)
    viewer.scrollMode = previous.scroll;
  if (viewer.spreadMode !== previous.spread)
    viewer.spreadMode = previous.spread;
  if (viewer.pagesRotation !== previous.rotation)
    viewer.pagesRotation = previous.rotation;
  const nav = app.viewsManager;
  if (nav && nav.visibleView !== previous.sidebar) {
    if (previous.sidebar) nav.switchView(previous.sidebar, true);
    else nav.close();
  }
  if (previous.hash) {
    const bookmark = new URLSearchParams(previous.hash);
    bookmark.set("page", Math.min(previous.page, app.pagesCount));
    app.pdfLinkService.setHash(bookmark.toString());
  }
}

function nextFrame() {
  return new Promise((resolve) => requestAnimationFrame(resolve));
}

async function stage(state) {
  const slot = spare ?? frame();
  spare = undefined;
  pending = slot;
  slot.version = state.version;
  try {
    const reader = (slot.reader = await slot.ready);
    if (active && latest.version !== state.version) return;
    const previous = readingPosition();
    await reader.open(state, previous);
    const { app } = reader;
    let aligned;
    // A document can have several partially visible pages. Wait for all their
    // canvases, including after a scroll or zoom in the still-interactive front pane.
    while (!active || latest.version === state.version) {
      await nextFrame();
      if (active && latest.version !== state.version) return;
      if (!app.isInitialViewSet) continue;
      const position = readingPosition();
      if (position) {
        const key = JSON.stringify(position);
        if (aligned !== key) {
          aligned = key;
          align(reader, position);
          continue;
        }
      }
      if (!reader.painted()) continue;
      if (active?.reader.interacting()) {
        await new Promise((resolve) => setTimeout(resolve, 120));
        continue;
      }
      const old = active;
      const keepFocus =
        old?.element === document.activeElement && document.hasFocus();
      slot.element.inert = false;
      active = slot;
      if (keepFocus) app.pdfViewer.focus();
      if (old) release(old);
      document.title = state.name;
      statusMessage.hidden = true;
      lastJump = undefined;
      followJump();
      void refresh();
      return;
    }
  } catch (error) {
    discard(slot);
    if (latest.version === state.version) {
      failedVersion = state.version;
      showError(error);
    }
  } finally {
    if (slot !== active && slot.element.isConnected) release(slot);
    pending = undefined;
    advance();
  }
}

function advance() {
  if (
    !pending &&
    latest.version !== active?.version &&
    latest.version !== failedVersion
  ) {
    void stage(latest);
  }
}

function showError(error) {
  statusMessage.textContent = String(error.message || error);
  statusMessage.hidden = false;
}

function followJump() {
  const jump = latest?.jump;
  if (!jump || active?.version !== latest.version || lastJump === jump.id)
    return;
  lastJump = jump.id;
  Promise.resolve(active.reader.jumpTo(jump)).catch(showError);
}

async function refresh() {
  if (polling) {
    pollAgain = true;
    return;
  }
  polling = true;
  try {
    const response = await fetch(
      `../state?reader=${client}&visible=${active?.version ?? 0}`,
      { cache: "no-store" },
    );
    if (!response.ok) throw new Error("HTTP " + response.status);
    latest = await response.json();
    advance();
    followJump();
  } catch (error) {
    showError(error);
  } finally {
    polling = false;
    clearTimeout(timer);
    timer = setTimeout(refresh, pollAgain ? 0 : document.hidden ? 2000 : 650);
    pollAgain = false;
  }
}

window.zmarkPasswordPrompt = (sender, open) => {
  if (
    !active ||
    pending?.element.contentWindow !== sender ||
    active === pending
  )
    return;
  pending.element.inert = !open;
  pending.element.classList.toggle("password-prompt", open);
};
window.zmarkPost = (sender, message) => {
  const interactive = pending?.element.classList.contains("password-prompt")
    ? pending
    : (active ?? pending);
  if (interactive?.element.contentWindow === sender)
    window.ipc?.postMessage(message);
};
window.zmarkCopySelection = () =>
  active?.element.contentWindow.zmarkCopySelection?.();
window.zmarkFind = () => active?.reader.app.findBar?.open();
window.zmarkRefreshPDF = refresh;
refresh();
