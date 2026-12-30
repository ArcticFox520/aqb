import { apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import {
  documentStatusChip,
  formatBytes,
  formatConfidence,
  formatTime,
  describeError,
  pageStatusChip,
  taskStatusChip,
  TASK_TYPES,
} from "../document-ui.js";
import { el } from "../dom.js";

const ACTIVE_TASK_STATUSES = new Set(["pending", "running"]);
const IMAGE_OR_PDF = new Set(["pdf", "png", "jpg", "jpeg", "webp", "bmp", "tiff"]);
const LOG_LEVELS = { debug: "DEBUG", info: "INFO", warning: "WARN", error: "ERROR" };
const PAGE_SIZE = 50;

function isTaskActive(task) {
  return Boolean(task) && ACTIVE_TASK_STATUSES.has(task.status);
}

function extractionLabel(method) {
  if (method === "text") {
    return "文本";
  }
  if (method === "ocr") {
    return "OCR";
  }
  return "未提取";
}

function taskTypeLabel(taskType) {
  return TASK_TYPES[taskType] || taskType || "任务";
}

export async function renderDocumentDetail(container, params, route) {
  const documentId = params.id;
  const encodedId = encodeURIComponent(documentId);
  let active = true;
  let doc = null;
  let pagesData = null;
  let pagesError = null;
  let pageNumber = 1;
  let selectedPageNo = null;
  let task = null;
  let taskLogs = [];
  let taskPollTimer = null;
  let isBusy = false;
  let forceOcr = false;
  let shellBuilt = false;

  let titleEl;
  let metaEl;
  let feedbackRoot;
  let summaryRoot;
  let taskRoot;
  let pageListRoot;
  let pagePreviewRoot;
  let pagerRoot;

  container.append(el("p", { class: "loading", text: "正在读取资料…" }));

  route.registerCleanup(() => {
    active = false;
    if (taskPollTimer) {
      clearTimeout(taskPollTimer);
      taskPollTimer = null;
    }
  });

  function showFeedback(message, detail = null) {
    if (feedbackRoot) {
      feedbackRoot.replaceChildren(notice(message, detail));
    }
  }

  function renderFatal(error) {
    container.replaceChildren(
      el("a", { class: "back-link", href: "/documents", "data-link": "" }, ["← 返回资料"]),
      el("header", { class: "page-heading" }, [
        el("div", { class: "eyebrow", text: "// DOCUMENT" }),
        el("h1", { class: "page-title", text: "资料加载失败" }),
        el("p", { class: "page-lede", text: "这份资料暂时无法打开。" }),
      ]),
      notice("无法读取资料", describeError(error)),
      el("a", { class: "link-action", href: "/documents", "data-link": "" }, ["返回资料列表"]),
    );
  }

  function buildShell() {
    titleEl = el("h1", { class: "page-title" });
    metaEl = el("p", { class: "page-lede" });
    const heading = el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// DOCUMENT" }),
      titleEl,
      metaEl,
    ]);
    feedbackRoot = el("div", { class: "detail-feedback", "aria-live": "polite" });
    summaryRoot = el("section", { class: "panel document-summary" });
    taskRoot = el("section", { class: "panel task-panel" });
    pageListRoot = el("div", { class: "page-list" });
    pagePreviewRoot = el("div", { class: "page-preview" });
    pagerRoot = el("div", { class: "pagination" });
    const pagesSection = el("section", { class: "panel pages-panel" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "页面" }),
        el("span", { class: "eyebrow", text: "// PAGES" }),
      ]),
      el("div", { class: "detail-grid" }, [
        el("div", { class: "page-list-pane" }, [pageListRoot, pagerRoot]),
        pagePreviewRoot,
      ]),
    ]);
    container.replaceChildren(
      el("a", { class: "back-link", href: "/documents", "data-link": "" }, ["← 返回资料"]),
      heading,
      feedbackRoot,
      summaryRoot,
      taskRoot,
      pagesSection,
    );
    shellBuilt = true;
  }

  function updateHeading() {
    titleEl.textContent = doc.title;
    metaEl.textContent = `${doc.original_filename} · ${String(doc.file_ext || "").toUpperCase()} · ${formatBytes(doc.size_bytes)} · 上传于 ${formatTime(doc.created_at)}`;
  }

  async function refreshData() {
    if (shellBuilt && feedbackRoot) {
      feedbackRoot.replaceChildren();
    }
    const documentData = await apiGet(`/documents/${encodedId}`);
    if (!active) {
      return;
    }
    let nextPages = null;
    let nextPagesError = null;
    try {
      nextPages = await apiGet(
        `/documents/${encodedId}/pages?page=${pageNumber}&page_size=${PAGE_SIZE}`,
      );
    } catch (error) {
      nextPagesError = error;
    }
    if (!active) {
      return;
    }
    if (nextPages && nextPages.total > 0) {
      const totalPages = Math.max(1, Math.ceil(nextPages.total / nextPages.page_size));
      if (pageNumber > totalPages) {
        pageNumber = totalPages;
        try {
          nextPages = await apiGet(
            `/documents/${encodedId}/pages?page=${pageNumber}&page_size=${PAGE_SIZE}`,
          );
        } catch (error) {
          nextPagesError = error;
        }
      }
    }
    let nextLogs = [];
    if (documentData.latest_task_id) {
      try {
        const logData = await apiGet(
          `/tasks/${encodeURIComponent(documentData.latest_task_id)}/logs`,
        );
        nextLogs = logData.items || [];
      } catch (error) {
        nextLogs = [];
      }
    }
    if (!active) {
      return;
    }
    doc = documentData;
    pagesData = nextPages;
    pagesError = nextPagesError;
    taskLogs = nextLogs;
    task = doc.latest_task || null;
    if (!shellBuilt) {
      buildShell();
    }
    updateHeading();
    isBusy = false;
    renderAll();
    if (isTaskActive(task)) {
      scheduleTaskPoll(task.id);
    }
  }

  function renderAll() {
    renderSummary();
    renderTaskPanel();
    renderPages();
  }

  function statusCounts() {
    return `共 ${doc.page_count} 页 · 已解析 ${doc.parsed_page_count} 页 · OCR ${doc.ocr_page_count} 页`;
  }

  function parseButtonLabel() {
    if (doc.status === "uploaded") {
      return "开始解析";
    }
    return "重新解析";
  }

  function renderSummary() {
    summaryRoot.replaceChildren();
    const activeTask = isTaskActive(doc.latest_task);
    const disabled = activeTask || isBusy;
    const header = el("div", { class: "panel-title" }, [
      el("h3", { text: "资料状态" }),
      el("span", { class: "eyebrow", text: "// STATUS" }),
    ]);
    const statusRow = el("div", { class: "summary-row" }, [
      documentStatusChip(doc.status),
      el("span", { class: "small-print", text: statusCounts() }),
    ]);
    const actions = el("div", { class: "action-row" });
    const forceCheckbox = el("input", { type: "checkbox", disabled });
    forceCheckbox.checked = forceOcr;
    forceCheckbox.addEventListener("change", () => {
      forceOcr = forceCheckbox.checked;
    });
    if (doc.file_ext === "pdf") {
      actions.append(
        el("label", { class: "field-check" }, [
          forceCheckbox,
          el("span", { text: "强制 OCR（PDF 全部页面）" }),
        ]),
      );
    }
    const needsAttention = ["uploaded", "failed", "partially_parsed", "cancelled"].includes(doc.status);
    const parseButton = el(
      "button",
      {
        class: `button ${needsAttention ? "button-primary" : "button-ghost"}`,
        type: "button",
        disabled,
      },
      [parseButtonLabel()],
    );
    parseButton.addEventListener("click", () =>
      runAction(() =>
        apiPost(`/documents/${encodedId}/parse`, { force_ocr: forceOcr }),
      ),
    );
    actions.append(parseButton);
    if (IMAGE_OR_PDF.has(String(doc.file_ext || "").toLowerCase()) && doc.page_count > 0) {
      const reocrButton = el(
        "button",
        { class: "button button-ghost", type: "button", disabled },
        ["全部重新 OCR"],
      );
      reocrButton.addEventListener("click", () =>
        runAction(() => apiPost(`/documents/${encodedId}/ocr`)),
      );
      actions.append(reocrButton);
    }
    summaryRoot.append(header, statusRow, actions);
    if (doc.error_message) {
      summaryRoot.append(notice("最近一次解析错误", doc.error_message));
    }
    summaryRoot.append(
      el("p", {
        class: "small-print",
        text: "重新解析会替换当前页面结果；重新 OCR 会覆盖所选页面的文本和置信度。",
      }),
    );
  }

  function renderTaskPanel() {
    taskRoot.replaceChildren();
    taskRoot.append(
      el("div", { class: "panel-title" }, [
        el("h3", { text: "最近任务" }),
        el("span", { class: "eyebrow", text: "// TASK" }),
      ]),
    );
    if (!task) {
      taskRoot.append(
        el("p", { class: "empty-panel", text: "尚未开始解析。可在上方触发解析。" }),
      );
      return;
    }
    const progress = Math.max(0, Math.min(100, Number(task.progress ?? 0)));
    const taskHeader = el("div", { class: "task-header" }, [
      el("div", { class: "task-type" }, [
        el("strong", { text: taskTypeLabel(task.task_type) }),
        el("span", {
          class: "small-print",
          text: `第 ${task.attempt ?? 1} / ${task.max_attempts ?? "?"} 次尝试`,
        }),
      ]),
      taskStatusChip(task.status),
    ]);
    const progressRow = el("div", { class: "task-progress-row" }, [
      el("progress", { max: "100", value: String(progress) }),
      el("span", { class: "small-print", text: `${progress}%` }),
    ]);
    taskRoot.append(taskHeader, progressRow);
    if (task.error_message) {
      taskRoot.append(notice("任务错误", task.error_message));
    }
    if (isTaskActive(task)) {
      taskRoot.append(
        el("p", { class: "small-print", text: "任务进行中，页面会自动刷新。" }),
      );
    }
    const logsDetails = el("details", {
      class: "task-logs",
      open: task.status === "failed" || task.status === "partial",
    });
    logsDetails.append(
      el("summary", { text: `任务日志（${taskLogs.length}）` }),
    );
    if (!taskLogs.length) {
      logsDetails.append(el("p", { class: "empty-panel", text: "暂无日志。" }));
    } else {
      const logList = el("div", { class: "log-list" });
      for (const log of taskLogs) {
        const level = String(log.level || "info").toLowerCase();
        logList.append(
          el("div", { class: "log-entry" }, [
            el("span", { class: "log-time", text: formatTime(log.created_at) }),
            el("span", {
              class: `log-level is-${level}`,
              text: LOG_LEVELS[level] || level.toUpperCase(),
            }),
            el("span", { class: "log-message", text: log.message }),
          ]),
        );
      }
      logsDetails.append(logList);
    }
    taskRoot.append(logsDetails);
  }

  function renderPages() {
    pageListRoot.replaceChildren();
    pagePreviewRoot.replaceChildren();
    pagerRoot.replaceChildren();
    if (pagesError) {
      pageListRoot.append(notice("无法读取页面", describeError(pagesError)));
      pagePreviewRoot.append(el("p", { class: "empty-panel", text: "页面数据暂时不可用。" }));
      return;
    }
    const items = pagesData?.items || [];
    if (!items.length) {
      const message = isTaskActive(task)
        ? "任务进行中，页面结果将在解析完成后出现。"
        : "尚未解析或没有页面。";
      pageListRoot.append(el("p", { class: "empty-panel", text: message }));
      pagePreviewRoot.append(
        el("p", { class: "empty-panel", text: "选择页面查看文本和页面图。" }),
      );
      return;
    }
    if (!items.some((item) => item.page_no === selectedPageNo)) {
      selectedPageNo = items[0].page_no;
    }
    for (const item of items) {
      const method = extractionLabel(item.extraction_method);
      const confidence =
        item.ocr_confidence === null || item.ocr_confidence === undefined
          ? ""
          : ` · 置信度 ${formatConfidence(item.ocr_confidence)}`;
      const thumb = el("span", { class: "page-row-thumb" });
      if (item.image_url) {
        thumb.append(
          el("img", { src: item.image_url, alt: "", loading: "lazy" }),
        );
      } else {
        thumb.append(el("span", { class: "page-row-thumb-text", text: "TXT" }));
      }
      const row = el("button", {
        class: `page-row${item.page_no === selectedPageNo ? " is-selected" : ""}`,
        type: "button",
        "aria-pressed": String(item.page_no === selectedPageNo),
        "data-page-no": String(item.page_no),
      });
      row.append(
        thumb,
        el("span", { class: "page-row-number", text: `#${String(item.page_no).padStart(2, "0")}` }),
        el("span", { class: "page-row-status" }, [pageStatusChip(item.status)]),
        el("span", {
          class: "page-row-meta",
          text: `${method} · ${item.char_count} 字${confidence}`,
        }),
      );
      if (item.error_message) {
        row.append(el("span", { class: "page-row-error", text: item.error_message }));
      }
      row.addEventListener("click", () => {
        selectedPageNo = item.page_no;
        for (const element of pageListRoot.querySelectorAll(".page-row")) {
          const selected = element.getAttribute("data-page-no") === String(selectedPageNo);
          element.classList.toggle("is-selected", selected);
          element.setAttribute("aria-pressed", String(selected));
        }
        renderPreview(item);
      });
      pageListRoot.append(row);
    }
    renderPreview(items.find((item) => item.page_no === selectedPageNo));
    const totalPages = Math.max(1, Math.ceil(pagesData.total / pagesData.page_size));
    if (totalPages > 1) {
      const previous = el(
        "button",
        {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: pageNumber <= 1,
          on: { click: () => loadPage(pageNumber - 1) },
        },
        ["上一页"],
      );
      const next = el(
        "button",
        {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: pageNumber >= totalPages,
          on: { click: () => loadPage(pageNumber + 1) },
        },
        ["下一页"],
      );
      pagerRoot.append(
        previous,
        el("span", { class: "small-print", text: `第 ${pageNumber} / ${totalPages} 页` }),
        next,
      );
    }
  }

  function renderPreview(page) {
    pagePreviewRoot.replaceChildren();
    if (!page) {
      pagePreviewRoot.append(
        el("p", { class: "empty-panel", text: "选择页面查看文本和页面图。" }),
      );
      return;
    }
    const head = el("div", { class: "preview-head" }, [
      el("div", {}, [
        el("span", { class: "eyebrow", text: `// PAGE ${String(page.page_no).padStart(2, "0")}` }),
        el("h4", { text: `第 ${page.page_no} 页` }),
      ]),
      pageStatusChip(page.status),
    ]);
    pagePreviewRoot.append(
      head,
      el("p", {
        class: "small-print",
        text: `${extractionLabel(page.extraction_method)} · ${page.char_count} 字${
          page.ocr_confidence === null || page.ocr_confidence === undefined
            ? ""
            : ` · 置信度 ${formatConfidence(page.ocr_confidence)}`
        }`,
      }),
    );
    if (page.error_message) {
      pagePreviewRoot.append(notice("本页错误", page.error_message));
    }
    if (page.image_url) {
      const image = el("img", {
        class: "page-preview-image",
        src: page.image_url,
        alt: `第 ${page.page_no} 页页面图`,
        loading: "lazy",
      });
      image.addEventListener("error", () => {
        image.replaceWith(el("p", { class: "small-print", text: "页面图无法加载。" }));
      });
      pagePreviewRoot.append(
        el(
          "a",
          {
            class: "page-image-link",
            href: page.image_url,
            target: "_blank",
            rel: "noopener",
          },
          [image],
        ),
      );
    }
    if (page.content_text) {
      pagePreviewRoot.append(el("pre", { class: "page-text", text: page.content_text }));
    } else if (page.status === "pending") {
      pagePreviewRoot.append(el("p", { class: "empty-panel", text: "此页尚未解析。" }));
    } else {
      pagePreviewRoot.append(el("p", { class: "empty-panel", text: "此页没有提取到文本。" }));
    }
    const activeTask = isTaskActive(task);
    const buttons = el("div", { class: "action-row" });
    const parsePageButton = el(
      "button",
      {
        class: "button button-ghost button-sm",
        type: "button",
        disabled: activeTask || isBusy,
      },
      ["重新解析此页"],
    );
    parsePageButton.addEventListener("click", () =>
      runAction(() =>
        apiPost(`/documents/${encodedId}/parse`, {
          pages: [page.page_no],
          force_ocr: forceOcr,
        }),
      ),
    );
    buttons.append(parsePageButton);
    if (page.image_url) {
      const ocrPageButton = el(
        "button",
        {
          class: "button button-primary button-sm",
          type: "button",
          disabled: activeTask || isBusy,
        },
        ["重新 OCR 此页"],
      );
      ocrPageButton.addEventListener("click", () =>
        runAction(() =>
          apiPost(`/documents/${encodedId}/ocr`, { pages: [page.page_no] }),
        ),
      );
      buttons.append(ocrPageButton);
    }
    pagePreviewRoot.append(buttons);
  }

  async function loadPage(nextPage) {
    if (nextPage < 1 || nextPage === pageNumber) {
      return;
    }
    try {
      const data = await apiGet(
        `/documents/${encodedId}/pages?page=${nextPage}&page_size=${PAGE_SIZE}`,
      );
      if (!active) {
        return;
      }
      pageNumber = nextPage;
      pagesData = data;
      pagesError = null;
      renderPages();
    } catch (error) {
      if (active) {
        showFeedback("无法读取页面", describeError(error));
      }
    }
  }

  function scheduleTaskPoll(taskId) {
    if (!active) {
      return;
    }
    if (taskPollTimer) {
      clearTimeout(taskPollTimer);
    }
    taskPollTimer = setTimeout(() => {
      taskPollTimer = null;
      if (active) {
        pollTask(taskId);
      }
    }, 2000);
  }

  async function pollTask(taskId) {
    try {
      const [taskData, logData] = await Promise.all([
        apiGet(`/tasks/${encodeURIComponent(taskId)}`),
        apiGet(`/tasks/${encodeURIComponent(taskId)}/logs`),
      ]);
      if (!active) {
        return;
      }
      task = taskData;
      taskLogs = logData.items || [];
      renderTaskPanel();
      if (isTaskActive(task)) {
        scheduleTaskPoll(taskId);
        return;
      }
      await refreshData();
    } catch (error) {
      if (!active) {
        return;
      }
      showFeedback("任务状态读取失败", describeError(error));
      if (task && isTaskActive(task)) {
        scheduleTaskPoll(taskId);
      }
    }
  }

  async function runAction(action) {
    if (isBusy) {
      return;
    }
    isBusy = true;
    if (feedbackRoot) {
      feedbackRoot.replaceChildren();
    }
    renderSummary();
    try {
      await action();
      await refreshData();
    } catch (error) {
      isBusy = false;
      if (feedbackRoot) {
        feedbackRoot.replaceChildren(notice("操作失败", describeError(error)));
      }
      if (shellBuilt) {
        renderSummary();
        renderPages();
      }
    }
  }

  try {
    await refreshData();
  } catch (error) {
    if (active) {
      renderFatal(error);
    }
  }
}
