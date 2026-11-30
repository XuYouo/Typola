// Loaded before Mozilla's viewer module so its preferences apply on the first page.
window.zmarkConfigureViewer = () => {
  const app = window.PDFViewerApplication;
  const options = window.PDFViewerApplicationOptions;
  for (const [key, value] of Object.entries({
    disablePreferences: true,
    disableHistory: true,
    viewOnLoad: 1,
    defaultUrl: "",
    defaultZoomValue: "page-width",
    scrollModeOnLoad: 0,
    sidebarViewOnLoad: 0,
    annotationEditorMode: -1,
    enableComment: false,
    enableScripting: false,
    enableAltText: false,
    externalLinkTarget: 2,
  }))
    options.set(key, value);

  let version = 0;
  let canSync = false;
  let location = null;
  const viewerContainer = document.getElementById("viewerContainer");
  const host = window.parent;
  // A PDF opened by the generic viewer would have no matching host revision.
  document.addEventListener(
    "click",
    (event) => {
      if (event.target.id === "fileInput") {
        event.preventDefault();
        host.zmarkPost(window, "open");
      }
    },
    true,
  );
  if (host.ipc) {
    const post = (message) => host.zmarkPost(window, message);
    window.addEventListener("pointerdown", () => post("focus"), true);
    window.addEventListener("focus", () => post("focus"));
    window.addEventListener("blur", () => post("blur"));
    window.zmarkCopySelection = () => {
      const input = document.activeElement;
      const text =
        typeof input?.selectionStart === "number"
          ? input.value.slice(input.selectionStart, input.selectionEnd)
          : window.getSelection()?.toString();
      if (text) post("copy:" + text);
      return Boolean(text);
    };
    window.addEventListener(
      "keydown",
      (event) => {
        if (
          event.isTrusted &&
          (event.metaKey || event.ctrlKey) &&
          !event.shiftKey &&
          !event.altKey &&
          event.key.toLowerCase() === "c" &&
          window.zmarkCopySelection()
        ) {
          event.preventDefault();
        }
      },
      true,
    );
  }
  const dispatch = async (url, options) => {
    const response = await fetch(
      new URL("../" + url, document.baseURI),
      options,
    );
    if (!response.ok) throw new Error("HTTP " + response.status);
    return response;
  };

  function showMarker(pageView, x, y) {
    const [vx, vy] = pageView.viewport.convertToViewportPoint(x, y);
    const mark = document.createElement("span");
    mark.className = "zmark-source-marker";
    mark.style.left = (100 * vx) / pageView.viewport.width + "%";
    mark.style.top = (100 * vy) / pageView.viewport.height + "%";
    pageView.div.append(mark);
    setTimeout(() => mark.remove(), 1800);
  }

  function jumpTo(jump) {
    const pdf = app.pdfDocument;
    if (!pdf || jump.page > app.pagesCount) return;
    const view = app.pdfViewer.getPageView(jump.page - 1);
    return pdf.getPage(jump.page).then((page) => {
      if (!canSync || app.pdfDocument !== pdf) return;
      const x = jump.absolute ? jump.x : page.view[0] + jump.x;
      const y = jump.absolute ? jump.y : page.view[3] - jump.y;
      app.pdfViewer.scrollPageIntoView({
        pageNumber: jump.page,
        destArray: [null, { name: "XYZ" }, x, y, null],
        ignoreDestinationZoom: true,
      });
      showMarker(view, x, y);
    });
  }

  // Use the selectable text layer to disambiguate repeated words on a TeX line.
  function wordAt(event) {
    const caret = document.caretPositionFromPoint?.(
      event.clientX,
      event.clientY,
    );
    const range = caret
      ? null
      : document.caretRangeFromPoint?.(event.clientX, event.clientY);
    const node = caret?.offsetNode ?? range?.startContainer;
    const offset = caret?.offset ?? range?.startOffset;
    if (
      node?.nodeType !== Node.TEXT_NODE ||
      !node.parentElement?.closest(".textLayer")
    )
      return null;
    const text = node.textContent;
    // DOM caret offsets are insertion points. Use the bounds of the adjacent
    // glyph to choose its character on either half of a glyph.
    let index = Math.min(offset, text.length - 1);
    if (offset > 0) {
      const glyph = document.createRange();
      glyph.setStart(node, offset - 1);
      glyph.setEnd(node, offset);
      const r = glyph.getBoundingClientRect();
      if (
        event.clientX >= r.left &&
        event.clientX <= r.right &&
        event.clientY >= r.top &&
        event.clientY <= r.bottom
      )
        index = offset - 1;
    }
    for (const match of text.matchAll(/[\p{L}\p{M}\p{N}]+/gu)) {
      if (match.index > index) break;
      if (index >= match.index + match[0].length) continue;
      return {
        text: match[0],
        character: Array.from(text.slice(match.index, index)).length,
        before: text.slice(Math.max(0, match.index - 80), match.index),
        after: text.slice(
          match.index + match[0].length,
          match.index + match[0].length + 80,
        ),
      };
    }
    return null;
  }

  function inverse(event) {
    if (
      !app.isInitialViewSet ||
      !canSync ||
      event.button !== 0 ||
      event.target.closest("a, input, button")
    )
      return;
    const el = event.target.closest(".page[data-page-number]");
    if (!el) return;
    const page = Number(el.dataset.pageNumber),
      view = app.pdfViewer.getPageView(page - 1);
    if (!view?.pdfPage) return;
    const rect = (
      el.querySelector(".canvasWrapper") || el
    ).getBoundingClientRect();
    const [x, y] = view.viewport.convertToPdfPoint(
      ((event.clientX - rect.left) * view.viewport.width) / rect.width,
      ((event.clientY - rect.top) * view.viewport.height) / rect.height,
    );
    const [left, , , top] = view.pdfPage.view;
    event.preventDefault();
    event.stopPropagation();
    dispatch("source", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({
        version,
        page,
        x,
        y,
        left,
        top,
        word: wordAt(event),
      }),
    }).catch(console.warn);
  }
  viewerContainer.addEventListener("dblclick", inverse, true);
  viewerContainer.addEventListener(
    "click",
    (e) => {
      if (e.ctrlKey || e.metaKey) inverse(e);
    },
    true,
  );
  // The host owns the displayed revision and its source map.
  for (const type of ["dragover", "drop"])
    window.addEventListener(
      type,
      (e) => {
        if (e.dataTransfer?.types.includes("Files")) {
          e.preventDefault();
          e.stopImmediatePropagation();
        }
      },
      true,
    );
  return app.initializedPromise.then(() => {
    const { FINISHED } = window.PDFViewerApplicationConstants.RenderingStates;
    const passwordDialog = document.getElementById("passwordDialog");
    new MutationObserver(() => {
      host.zmarkPasswordPrompt(window, passwordDialog.open);
    }).observe(passwordDialog, { attributes: true, attributeFilter: ["open"] });
    let paintError;
    app.eventBus.on("pagerendered", (event) => {
      if (event.error) paintError = event.error;
    });
    app.eventBus.on("updateviewarea", (event) => {
      location = event.location;
    });
    const state = () => ({
      hash: location?.pdfOpenParams.slice(1),
      page: location?.pageNumber ?? app.page,
      rotation: app.pdfViewer.pagesRotation,
      scroll: app.pdfViewer.scrollMode,
      spread: app.pdfViewer.spreadMode,
      sidebar: app.viewsManager?.visibleView ?? 0,
    });

    return {
      app,
      state,
      jumpTo,
      painted() {
        if (paintError) throw paintError;
        const { views } = app.pdfViewer._getVisiblePages();
        return (
          views.length > 0 &&
          views.every(({ view }) => view.renderingState === FINISHED)
        );
      },
      interacting() {
        return (
          document.hasFocus() &&
          (app.overlayManager.active ||
            app.findBar?.opened ||
            window.getSelection()?.isCollapsed === false ||
            document.activeElement?.matches("input, textarea, select"))
        );
      },
      async open(doc, previous) {
        version = doc.version;
        canSync = doc.sync;
        location = null;
        paintError = undefined;
        if (previous) {
          app.initialBookmark = previous.hash;
          app.initialRotation = previous.rotation;
          options.set("scrollModeOnLoad", previous.scroll);
          options.set("spreadModeOnLoad", previous.spread);
          options.set("sidebarViewOnLoad", previous.sidebar);
        }
        const url = new URL(
          "../document/" + version + ".pdf",
          document.baseURI,
        );
        await app.open({
          url: url.href,
          originalUrl: new URL(encodeURIComponent(doc.name), url).href,
        });
      },
    };
  });
};
