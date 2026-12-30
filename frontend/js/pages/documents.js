import { apiDelete, apiGet, apiPost, uploadDocument } from "../api.js";
import { notice } from "../components/notice.js";
import { describeError, documentStatusChip, formatBytes, formatTime } from "../document-ui.js";
import { el } from "../dom.js";

const DEFAULT_ALLOWED_EXTENSIONS = [
  "pdf",
  "docx",
  "pptx",
  "xlsx",
  "png",
  "jpg",
  "jpeg",
  "webp",
  "bmp",
  "tiff",
];
const DEFAULT_MAX_FILE_MB = 100;
const ACTIVE_STATUSES = new Set(["queued", "parsing"]);
const IMAGE_OR_PDF = new Set(["pdf", "png", "jpg", "jpeg", "webp", "bmp", "tiff"]);
const STATUS_FILTERS = [
  ["", "全部状态"],
  ["uploaded", "待解析"],
  ["queued", "排队中"],
  ["parsing", "解析中"],
  ["parsed", "已解析"],
  ["partially_parsed", "部分成功"],
  ["failed", "失败"],
  ["cancelled", "已取消"],
];

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// LIBRARY" }),
    el("h1", { class: "page-title", text: "资料" }),
    el("p", {
      class: "page-lede",
      text: "上传 PDF、Word、PPT、Excel 与图片。文本 PDF 直接提取文字，扫描页和图片使用本机 Tesseract OCR；逐页保存结果，失败页可单独查看与重试。",
    }),
  ]);
}

export async function renderDocuments(container, params, route) {
  let active = true;
  let systemInfo = null;
  let banks = [];
  let listTimer = null;
  let listRequestSeq = 0;
  let filters = { status: "", q: "" };
  let currentPage = 1;
  const pageSize = 20;

  route.registerCleanup(() => {
    active = false;
    if (listTimer) {
      clearTimeout(listTimer);
      listTimer = null;
    }
  });

  container.append(el("p", { class: "loading", text: "正在读取资料…" }));
  try {
    systemInfo = await apiGet("/system/info");
  } catch (error) {
    systemInfo = null;
  }
  try {
    const bankData = await apiGet("/banks");
    banks = bankData.items || [];
  } catch (error) {
    banks = [];
  }
  if (!active) {
    return;
  }

  container.replaceChildren();
  const stack = el("div", { class: "documents-page" });
  container.append(pageHeading(), stack);

  let statusSelect;
  let queryInput;
  let listMeta;
  let listMessage;
  let listBody;
  let pagination;
  let uploadPanel;

  const showListError = (message, detail = null) => {
    listMessage.replaceChildren(notice(message, detail));
  };

  async function refreshList(page = 1) {
    currentPage = page;
    if (listTimer) {
      clearTimeout(listTimer);
      listTimer = null;
    }
    const requestId = ++listRequestSeq;
    listMessage.replaceChildren();
    listBody.replaceChildren(el("p", { class: "loading", text: "正在读取资料…" }));
    const query = new URLSearchParams();
    if (filters.status) {
      query.set("status", filters.status);
    }
    if (filters.q) {
      query.set("q", filters.q);
    }
    query.set("page", String(currentPage));
    query.set("page_size", String(pageSize));
    try {
      const data = await apiGet(`/documents?${query.toString()}`);
      if (!active || requestId !== listRequestSeq) {
        return;
      }
      if (!data.items.length && data.total > 0 && data.page > 1) {
        await refreshList(Math.max(1, Math.ceil(data.total / data.page_size)));
        return;
      }
      renderListData(data);
    } catch (error) {
      if (!active || requestId !== listRequestSeq) {
        return;
      }
      listBody.replaceChildren();
      showListError("无法读取资料", describeError(error));
    }
  }

  function schedulePoll(items) {
    if (listTimer) {
      clearTimeout(listTimer);
      listTimer = null;
    }
    if (!active || !items.some((item) => ACTIVE_STATUSES.has(item.status))) {
      return;
    }
    listTimer = setTimeout(() => {
      listTimer = null;
      if (active) {
        refreshList(currentPage);
      }
    }, 2000);
  }

  function renderListData(data) {
    listMeta.textContent = `共 ${data.total} 份资料`;
    listBody.replaceChildren();
    if (!data.items.length) {
      const filtered = Boolean(filters.status || filters.q);
      const empty = el("div", { class: "empty-panel" }, [
        el("p", {
          text: filtered
            ? "没有符合筛选条件的资料。"
            : "还没有资料。先上传一份 PDF、Word、PPT、Excel 或图片。",
        }),
      ]);
      if (filtered) {
        empty.append(
          el(
            "button",
            {
              class: "button button-ghost",
              type: "button",
              on: {
                click: () => {
                  filters = { status: "", q: "" };
                  statusSelect.value = "";
                  queryInput.value = "";
                  refreshList(1);
                },
              },
            },
            ["清除筛选"],
          ),
        );
      }
      listBody.append(empty);
    } else {
      listBody.append(el("div", { class: "document-list" }, data.items.map(documentCard)));
    }
    pagination.replaceChildren();
    const totalPages = Math.max(1, Math.ceil(data.total / data.page_size));
    if (totalPages > 1) {
      const previous = el(
        "button",
        {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: data.page <= 1,
          on: { click: () => refreshList(data.page - 1) },
        },
        ["上一页"],
      );
      const next = el(
        "button",
        {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: data.page >= totalPages,
          on: { click: () => refreshList(data.page + 1) },
        },
        ["下一页"],
      );
      pagination.append(previous, el("span", { class: "small-print", text: `第 ${data.page} / ${totalPages} 页` }), next);
    }
    schedulePoll(data.items);
  }

  function documentCard(item) {
    const ext = String(item.file_ext || "").toLowerCase();
    const activeTask = ACTIVE_STATUSES.has(item.status);
    const stats = el("div", { class: "document-stats" }, [
      el("strong", {
        text: item.page_count ? `${item.parsed_page_count}/${item.page_count} 页` : "— 页",
      }),
      el("span", { text: `OCR ${item.ocr_page_count}` }),
      item.bank_id ? el("span", { text: "已归属题库" }) : null,
    ]);
    const status = el("div", { class: "document-status" }, [documentStatusChip(item.status)]);
    const actions = el("div", { class: "document-actions" }, [
      el(
        "a",
        {
          class: "button button-ghost button-sm",
          href: `/documents/${item.id}`,
          "data-link": "",
        },
        ["查看"],
      ),
    ]);

    async function perform(button, action) {
      if (button) {
        button.disabled = true;
      }
      try {
        await action();
        await refreshList(currentPage);
      } catch (error) {
        showListError("操作失败", describeError(error));
      } finally {
        if (button) {
          button.disabled = false;
        }
      }
    }

    if (!activeTask) {
      let label = "重新解析";
      if (item.status === "uploaded") {
        label = "开始解析";
      } else if (item.status === "failed" || item.status === "partially_parsed" || item.status === "cancelled") {
        label = "重试解析";
      }
      const needsAttention = ["uploaded", "failed", "partially_parsed", "cancelled"].includes(item.status);
      const parseButton = el(
        "button",
        {
          class: `button ${needsAttention ? "button-primary" : "button-ghost"} button-sm`,
          type: "button",
        },
        [label],
      );
      parseButton.addEventListener("click", () => perform(parseButton, () => apiPost(`/documents/${item.id}/parse`)));
      actions.append(parseButton);
    }

    if (
      !activeTask &&
      IMAGE_OR_PDF.has(ext) &&
      ["parsed", "partially_parsed", "failed"].includes(item.status)
    ) {
      const ocrButton = el("button", { class: "button button-ghost button-sm", type: "button" }, ["重新 OCR"]);
      ocrButton.addEventListener("click", () => perform(ocrButton, () => apiPost(`/documents/${item.id}/ocr`)));
      actions.append(ocrButton);
    }

    const deleteButton = el("button", { class: "button button-danger button-sm", type: "button" }, ["删除"]);
    deleteButton.addEventListener("click", () => {
      if (!window.confirm("确定删除这份资料？资料会从列表隐藏，进行中的解析任务会取消；已有来源快照不会被改写。")) {
        return;
      }
      perform(deleteButton, () => apiDelete(`/documents/${item.id}`));
    });
    actions.append(deleteButton);

    return el("article", { class: "document-row" }, [
      el("div", { class: "document-main" }, [
        el("a", { class: "document-title", href: `/documents/${item.id}`, "data-link": "" }, [item.title]),
        el("span", {
          class: "document-meta",
          text: `${item.original_filename} · ${ext.toUpperCase() || "未知"} · ${formatBytes(item.size_bytes)}`,
        }),
        el("span", { class: "document-meta", text: `上传于 ${formatTime(item.created_at)}` }),
        item.error_message ? el("p", { class: "document-error", text: `解析错误：${item.error_message}` }) : null,
      ]),
      stats,
      status,
      actions,
    ]);
  }

  function buildUploadPanel(info, bankOptions = []) {
    const allowed =
      Array.isArray(info?.allowed_extensions) && info.allowed_extensions.length
        ? info.allowed_extensions.map((extension) => String(extension).toLowerCase())
        : DEFAULT_ALLOWED_EXTENSIONS;
    const maxMb = Number(info?.upload_limits?.file_mb ?? DEFAULT_MAX_FILE_MB);
    const fileInput = el("input", {
      type: "file",
      class: "file-input sr-only",
      accept: allowed.map((extension) => `.${extension}`).join(","),
      "aria-label": "选择要上传的资料文件",
    });
    const fileLabel = el("p", { class: "dropzone-file", text: "尚未选择文件" });
    const dropzone = el("div", {
      class: "dropzone",
      role: "button",
      tabindex: "0",
      "aria-label": "选择要上传的资料文件",
    }, [
      el("p", { class: "dropzone-hint", text: "拖拽文件到这里，或点击选择文件" }),
      fileInput,
      fileLabel,
    ]);
    const titleInput = el("input", {
      type: "text",
      class: "input",
      maxlength: "255",
      placeholder: "默认使用文件名",
      autocomplete: "off",
    });
    const autoParse = el("input", { type: "checkbox", checked: true });
    const bankSelect = el("select", { class: "input", "aria-label": "归属题库" });
    bankSelect.append(el("option", { value: "", text: "不归属题库" }));
    for (const bank of bankOptions) {
      bankSelect.append(el("option", { value: bank.id, text: bank.name }));
    }
    const uploadButton = el("button", { class: "button button-primary", type: "button" }, ["开始上传"]);
    const progress = el("progress", {
      class: "upload-progress",
      max: "100",
      value: "0",
      hidden: true,
    });
    const uploadState = el("span", { class: "small-print" });
    const messageRoot = el("div", { class: "upload-message", "aria-live": "polite" });
    let selectedFile = null;
    let uploading = false;

    const clearMessage = () => messageRoot.replaceChildren();
    const showError = (message, detail = null) => {
      messageRoot.replaceChildren(notice(message, detail));
    };
    const validate = (file) => {
      if (!file) {
        return "请选择文件";
      }
      const name = String(file.name || "");
      const ext = name.includes(".") ? name.split(".").pop().toLowerCase() : "";
      if (!allowed.includes(ext)) {
        return `不支持的文件类型：.${ext || "未知"}`;
      }
      if (Number.isFinite(maxMb) && maxMb > 0 && file.size > maxMb * 1024 * 1024) {
        return `文件超过 ${maxMb} MB 上限`;
      }
      return null;
    };
    const setFile = (file) => {
      selectedFile = file || null;
      fileLabel.textContent = selectedFile
        ? `${selectedFile.name} · ${formatBytes(selectedFile.size)}`
        : "尚未选择文件";
      clearMessage();
      const error = validate(selectedFile);
      if (error && selectedFile) {
        showError(error);
      }
    };

    fileInput.addEventListener("change", () => setFile(fileInput.files[0]));
    dropzone.addEventListener("click", (event) => {
      if (event.target !== fileInput) {
        fileInput.click();
      }
    });
    dropzone.addEventListener("keydown", (event) => {
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        fileInput.click();
      }
    });
    dropzone.addEventListener("dragover", (event) => {
      event.preventDefault();
      dropzone.classList.add("is-dragover");
    });
    dropzone.addEventListener("dragleave", () => dropzone.classList.remove("is-dragover"));
    dropzone.addEventListener("drop", (event) => {
      event.preventDefault();
      dropzone.classList.remove("is-dragover");
      const file = event.dataTransfer?.files?.[0];
      if (file) {
        setFile(file);
      }
    });

    uploadButton.addEventListener("click", async () => {
      if (uploading) {
        return;
      }
      const validation = validate(selectedFile);
      if (validation) {
        showError(validation);
        return;
      }
      uploading = true;
      uploadButton.disabled = true;
      uploadButton.textContent = "上传中…";
      progress.hidden = false;
      progress.value = 0;
      uploadState.textContent = "正在上传…";
      clearMessage();
      try {
        const data = await uploadDocument(
          selectedFile,
          {
            title: titleInput.value,
            autoParse: autoParse.checked,
            bankId: bankSelect.value || undefined,
          },
          ({ percent }) => {
            progress.value = percent;
            uploadState.textContent = `正在上传… ${percent}%`;
          },
        );
        progress.value = 100;
        uploadState.textContent = "";
        const success = el("div", { class: "upload-success" }, [
          el("p", {
            text: autoParse.checked ? "上传成功，已进入解析队列。" : "上传成功。",
          }),
          el(
            "a",
            { class: "link-action", href: `/documents/${data.id}`, "data-link": "" },
            ["查看资料解析详情"],
          ),
        ]);
        messageRoot.replaceChildren(success);
        selectedFile = null;
        fileInput.value = "";
        fileLabel.textContent = "尚未选择文件";
        titleInput.value = "";
        await refreshList(1);
      } catch (error) {
        showError("上传失败", describeError(error));
      } finally {
        uploading = false;
        uploadButton.disabled = false;
        uploadButton.textContent = "开始上传";
        progress.hidden = true;
        uploadState.textContent = "";
      }
    });

    return el("section", { class: "panel upload-panel" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "上传资料" }),
        el("span", { class: "eyebrow", text: "// UPLOAD" }),
      ]),
      el("p", {
        class: "small-print",
        text: `支持 ${allowed.map((extension) => extension.toUpperCase()).join("、")}；单文件上限 ${maxMb} MB。文本页优先提取，扫描页/图片使用 OCR。`,
      }),
      dropzone,
      el("div", { class: "upload-fields" }, [
        el("label", { class: "field" }, [
          el("span", { text: "标题（可选）" }),
          titleInput,
        ]),
        el("label", { class: "field" }, [
          el("span", { text: "归属题库（可选）" }),
          bankSelect,
        ]),
        el("label", { class: "field-check" }, [autoParse, el("span", { text: "上传后自动解析" })]),
      ]),
      el("div", { class: "upload-actions" }, [uploadButton, progress, uploadState]),
      messageRoot,
    ]);
  }

  statusSelect = el(
    "select",
    { class: "input", "aria-label": "按状态筛选资料" },
    STATUS_FILTERS.map(([value, label]) =>
      el("option", { value, text: label }),
    ),
  );
  queryInput = el("input", {
    type: "search",
    class: "input",
    placeholder: "搜索标题或文件名",
    "aria-label": "搜索标题或文件名",
  });
  const filterButton = el("button", { class: "button button-ghost", type: "button" }, ["筛选"]);
  const applyFilters = () => {
    filters = {
      status: statusSelect.value,
      q: queryInput.value.trim(),
    };
    refreshList(1);
  };
  statusSelect.addEventListener("change", applyFilters);
  filterButton.addEventListener("click", applyFilters);
  queryInput.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      applyFilters();
    }
  });

  listMeta = el("p", { class: "small-print" });
  listMessage = el("div", { class: "list-message" });
  listBody = el("div");
  pagination = el("div", { class: "pagination" });

  const listSection = el("section", { class: "panel documents-panel" }, [
    el("div", { class: "panel-title" }, [
      el("h3", { text: "资料列表" }),
      el("span", { class: "eyebrow", text: "// DOCUMENTS" }),
    ]),
    el("div", { class: "document-filters" }, [statusSelect, queryInput, filterButton]),
    listMeta,
    listMessage,
    listBody,
    pagination,
  ]);

  uploadPanel = buildUploadPanel(systemInfo, banks);
  stack.append(uploadPanel, listSection);
  refreshList(1);
}
