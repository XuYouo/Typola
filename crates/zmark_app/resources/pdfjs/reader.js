// Loaded before Mozilla's viewer module so its preferences apply on the first page.
document.addEventListener(
  "webviewerloaded",
  () => {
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

    let attempted = 0,
      displayed = 0,
      lastJump = 0,
      canSync = false,
      location = null;
    let settled = false,
      scheduled = 0,
      updating = false;
    const viewerContainer = document.getElementById("viewerContainer");
    // A PDF opened by the generic viewer would have no matching host revision.
    document.addEventListener(
      "click",
      (event) => {
        if (event.target.id === "fileInput") {
          event.preventDefault();
          window.ipc?.postMessage("open");
        }
      },
      true,
    );
    if (window.ipc) {
      const post = (message) => window.ipc.postMessage(message);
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

    async function refresh() {
      if (updating) return;
      updating = true;
      try {
        const state = await (
          await dispatch("state", { cache: "no-store" })
        ).json();
        if (state.version !== attempted) {
          attempted = state.version;
          const previous = location;
          const rotation = app.pdfViewer.pagesRotation;
          if (settled) {
            options.set("scrollModeOnLoad", app.pdfViewer.scrollMode);
            options.set("spreadModeOnLoad", app.pdfViewer.spreadMode);
          }
          settled = false;
          canSync = false;
          await app.close();
          if (previous) {
            app.initialBookmark = previous.pdfOpenParams.slice(1);
            app.initialRotation = rotation;
          }
          const version = state.version;
          const url = new URL(
            "../document/" + version + ".pdf",
            document.baseURI,
          );
          await app.open({
            url: url.href,
            originalUrl: new URL(encodeURIComponent(state.name), url).href,
          });
          document.querySelector(".zmark-reader-error")?.remove();
          displayed = version;
          canSync = state.sync;
          lastJump = 0;
        }
        const jump = state.jump;
        if (
          settled &&
          jump &&
          jump.id !== lastJump &&
          jump.page <= app.pagesCount
        ) {
          const p = await app.pdfDocument.getPage(jump.page);
          const x = jump.absolute ? jump.x : p.view[0] + jump.x;
          const y = jump.absolute ? jump.y : p.view[3] - jump.y;
          const viewer = app.pdfViewer;
          viewer.scrollPageIntoView({
            pageNumber: jump.page,
            destArray: [null, { name: "XYZ" }, x, y, null],
            ignoreDestinationZoom: true,
          });
          showMarker(viewer.getPageView(jump.page - 1), x, y);
          lastJump = jump.id;
        }
      } catch (err) {
        if (!document.querySelector(".zmark-reader-error")) {
          const error = document.createElement("div");
          error.className = "zmark-reader-error";
          error.setAttribute("role", "alert");
          error.textContent = String(err.message || err);
          viewerContainer.prepend(error);
        }
        console.warn("PDF reader:", String(err));
      } finally {
        updating = false;
        clearTimeout(scheduled);
        scheduled = setTimeout(refresh, document.hidden ? 2000 : 650);
      }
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
        !settled ||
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
          version: displayed,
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
    app.initializedPromise.then(() => {
      app.eventBus.on("documentinit", () => {
        settled = true;
      });
      app.eventBus.on("updateviewarea", (e) => {
        if (settled) location = e.location;
      });
      window.zmarkRefreshPDF = refresh;
      refresh();
    });
  },
  { once: true },
);
