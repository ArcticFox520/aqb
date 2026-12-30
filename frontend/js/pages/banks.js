import { apiGet, apiPost, apiUpload } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { buildQuestionEditor } from "../question-editor.js";
import {
  DIFFICULTIES,
  QUESTION_TYPES,
  difficultyLabel,
  questionStatusChip,
  questionTypeLabel,
  reviewStatusChip,
} from "../question-ui.js";

const REVIEW_FILTERS = [
  ["approved", "已通过（默认）"],
  ["pending_review", "待审核"],
  ["rejected", "已驳回"],
  ["all", "全部审核状态"],
];
const SORT_OPTIONS = [
  ["created_at", "创建时间"],
  ["updated_at", "更新时间"],
  ["difficulty", "难度"],
  ["default_score", "分值"],
];
const DEFAULT_FILTERS = {
  q: "",
  scope: "active",
  review_status: "approved",
  category_id: "",
  knowledge_point_id: "",
  tag_id: "",
  question_type: "",
  difficulty: "",
  sort: "created_at",
  order: "desc",
};

function categoryPath(category, byId) {
  const parts = [];
  const seen = new Set();
  let current = category;
  while (current && !seen.has(current.id)) {
    parts.unshift(current.name);
    seen.add(current.id);
    current = current.parent_id ? byId.get(current.parent_id) : null;
  }
  return parts.join(" / ");
}

function optionsNode(options, value) {
  const node = el("select", { class: "input" });
  for (const [optionValue, optionLabel] of options) {
    node.append(el("option", { value: optionValue, text: optionLabel }));
  }
  node.value = value ?? "";
  return node;
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// QUESTION BANK" }),
    el("h1", { class: "page-title", text: "题库" }),
    el("p", {
      class: "page-lede",
      text: "默认只显示已通过的正式题目；可切换到待审核查看 AI 生成题。编辑会生成新版本，归档与恢复不会丢失历史。",
    }),
  ]);
}

export async function renderBanks(container, _params, route) {
  let active = true;
  let banks = [];
  let selectedBankId = readStoredBank();
  let categories = [];
  let points = [];
  let tags = [];
  let questions = [];
  let total = 0;
  let page = 1;
  const pageSize = 20;
  let filters = { ...DEFAULT_FILTERS };
  let bankFormOpen = false;
  let editorOpen = false;
  let listSeq = 0;
  let importTimer = null;
  let importState = null;
  let importMessage;
  let importFileInput;
  let importButton;
  let importPanel;
  let feedbackRoot;
  let bankSection;
  let layout;
  let editorHost;
  let listBody;
  let listMeta;
  let pager;
  let bankMessage;
  let bankSelect;
  let exportFormatSelect;
  let exportLink;
  let categoryTree;
  let filterControls = {};

  route.registerCleanup(() => {
    active = false;
    if (importTimer) {
      window.clearTimeout(importTimer);
      importTimer = null;
    }
  });

  container.replaceChildren(pageHeading(), el("p", { class: "loading", text: "正在读取题库…" }));

  function readStoredBank() {
    try {
      return window.sessionStorage.getItem("aqb.bank") || "";
    } catch (error) {
      return "";
    }
  }

  function storeBank(value) {
    try {
      if (value) {
        window.sessionStorage.setItem("aqb.bank", value);
      } else {
        window.sessionStorage.removeItem("aqb.bank");
      }
    } catch (error) {
      // Browser storage is optional.
    }
  }

  function showFeedback(message, detail = null) {
    if (feedbackRoot) {
      feedbackRoot.replaceChildren(notice(message, detail));
    }
  }

  function clearFeedback() {
    if (feedbackRoot) {
      feedbackRoot.replaceChildren();
    }
  }

  function selectedBank() {
    return banks.find((bank) => bank.id === selectedBankId) || null;
  }

  function buildPage() {
    feedbackRoot = el("div", { class: "bank-feedback" });
    bankSection = el("section", { class: "panel bank-panel" });
    layout = el("div", { class: "banks-layout" });
    container.replaceChildren(
      pageHeading(),
      el("div", { class: "banks-page" }, [feedbackRoot, bankSection, layout]),
    );
  }

  function renderBankPanel() {
    bankSection.replaceChildren();
    const bank = selectedBank();
    if (bankMessage) {
      bankSection.append(bankMessage);
      bankMessage = null;
    }
    const title = el("div", { class: "panel-title" }, [
      el("h3", { text: "题库切换" }),
      el("span", { class: "eyebrow", text: "// BANKS" }),
    ]);
    bankSection.append(title);
    if (banks.length) {
      bankSection.append(
        el("div", { class: "bank-picker" }, [
          el("span", { class: "small-print", text: "当前题库" }),
          (bankSelect = optionsNode(
            banks.map((item) => [item.id, `${item.name}${item.status === "archived" ? "（已归档）" : ""}`]),
            selectedBankId,
          )),
          el("button", {
            class: "button button-ghost",
            type: "button",
            on: {
              click: () => {
                bankFormOpen = true;
                renderBankPanel();
              },
            },
            text: "新建题库",
          }),
        ]),
      );
      bankSelect.addEventListener("change", async () => {
        selectedBankId = bankSelect.value;
        storeBank(selectedBankId);
        filters = { ...DEFAULT_FILTERS };
        page = 1;
        closeEditor();
        clearImportState();
        clearFeedback();
        await loadBankData();
      });
      if (bank) {
        bankSection.append(
          el("p", { class: "small-print", text: bank.description || "这个题库还没有说明。" }),
        );
      }
    } else {
      bankSection.append(
        el("p", { class: "empty-panel", text: "还没有题库。先创建一个题库，再新建或导入题目。" }),
      );
      bankFormOpen = true;
    }
    if (bankFormOpen || !banks.length) {
      bankSection.append(buildBankForm());
    }
  }

  function buildBankForm() {
    const form = el("form", {
      class: "bank-form",
      on: {
        submit: async (event) => {
          event.preventDefault();
          const nameInput = form.elements.bank_name;
          const descInput = form.elements.bank_description;
          const name = nameInput.value.trim();
          if (!name) {
            showFeedback("题库名称不能为空");
            return;
          }
          try {
            const created = await apiPost("/banks", {
              name,
              description: descInput.value.trim() || null,
            });
            bankFormOpen = false;
            selectedBankId = created.id;
            storeBank(selectedBankId);
            clearFeedback();
            closeEditor();
            clearImportState();
            await refreshAll();
          } catch (error) {
            showFeedback("创建题库失败", describeError(error));
          }
        },
      },
    }, [
      el("h4", { text: "新建题库" }),
      el("div", { class: "form-grid" }, [
        el("label", { class: "field" }, [
          el("span", { text: "名称" }),
          el("input", { class: "input", name: "bank_name", required: true, placeholder: "例如 高等数学" }),
        ]),
        el("label", { class: "field" }, [
          el("span", { text: "说明" }),
          el("input", { class: "input", name: "bank_description", placeholder: "可选" }),
        ]),
      ]),
      el("div", { class: "button-row" }, [
        el("button", { class: "button button-primary", type: "submit", text: "创建题库" }),
        banks.length
          ? el("button", {
              class: "button button-ghost",
              type: "button",
              on: {
                click: () => {
                  bankFormOpen = false;
                  renderBankPanel();
                },
              },
              text: "取消",
            })
          : null,
      ]),
    ]);
    return form;
  }

  async function refreshAll() {
    try {
      const data = await apiGet("/banks");
      if (!active) {
        return;
      }
      banks = data.items || [];
      if (selectedBankId && !banks.some((bank) => bank.id === selectedBankId)) {
        selectedBankId = "";
      }
      if (!selectedBankId && banks.length) {
        selectedBankId = banks[0].id;
      }
      storeBank(selectedBankId);
      renderBankPanel();
      if (selectedBankId) {
        await loadBankData();
      } else {
        categories = [];
        points = [];
        tags = [];
        layout.replaceChildren();
      }
    } catch (error) {
      if (active) {
        showFeedback("读取题库失败", describeError(error));
      }
    }
  }

  async function loadBankData() {
    clearFeedback();
    filters = { ...DEFAULT_FILTERS };
    page = 1;
    if (!selectedBankId) {
      categories = [];
      points = [];
      tags = [];
      layout.replaceChildren();
      return;
    }
    try {
      const [categoryData, pointData, tagData] = await Promise.all([
        apiGet(`/categories?bank_id=${encodeURIComponent(selectedBankId)}`),
        apiGet(`/knowledge-points?bank_id=${encodeURIComponent(selectedBankId)}&page_size=200`),
        apiGet("/tags"),
      ]);
      if (!active) {
        return;
      }
      const rawCategories = categoryData.items || [];
      const byId = new Map(rawCategories.map((category) => [category.id, category]));
      categories = rawCategories.map((category) => ({
        ...category,
        path: categoryPath(category, byId),
      }));
      points = pointData.items || [];
      tags = tagData.items || [];
      page = 1;
      renderLayout();
      await refreshQuestions();
    } catch (error) {
      if (active) {
        showFeedback("读取题库数据失败", describeError(error));
      }
    }
  }

  function renderLayout() {
    layout.replaceChildren();
    if (!selectedBankId) {
      return;
    }
    const leftPanel = el("aside", { class: "panel bank-filters" });
    const rightPanel = el("section", { class: "panel bank-question-panel" });
    layout.append(leftPanel, rightPanel);
    filterControls = {};
    buildFilters(leftPanel);
    editorHost = el("div", { class: "question-editor-host" });
    listMeta = el("p", { class: "small-print list-meta" });
    listBody = el("div", { class: "question-list" });
    pager = el("div", { class: "pagination" });
    rightPanel.append(buildToolbar(), buildImportPanel(), editorHost, listMeta, listBody, pager);
    if (editorOpen) {
      renderEditor(null);
    }
  }

  function buildFilters(panel) {
    panel.append(
      el("div", { class: "panel-title" }, [
        el("h3", { text: "筛选" }),
        el("span", { class: "eyebrow", text: "// FILTER" }),
      ]),
    );
    const searchForm = el("form", {
      class: "bank-search",
      on: {
        submit: (event) => {
          event.preventDefault();
          filters.q = filterControls.q.value.trim();
          page = 1;
          refreshQuestions();
        },
      },
    }, [
      (filterControls.q = el("input", {
        class: "input",
        type: "search",
        placeholder: "搜索题干、解析或来源摘录",
        value: filters.q,
        "aria-label": "搜索题目",
      })),
      el("button", { class: "button button-ghost", type: "submit", text: "搜索" }),
    ]);
    panel.append(searchForm);
    const reviewOptions = REVIEW_FILTERS.map(([value, label]) => [value, label]);
    filterControls.review = optionsNode(reviewOptions, filters.review_status);
    filterControls.review.addEventListener("change", () => {
      filters.review_status = filterControls.review.value;
      page = 1;
      refreshQuestions();
    });
    panel.append(el("label", { class: "field" }, [el("span", { text: "审核状态" }), filterControls.review]));
    filterControls.scope = optionsNode(
      [
        ["active", "正式题目"],
        ["archived", "已归档"],
      ],
      filters.scope,
    );
    filterControls.scope.addEventListener("change", () => {
      filters.scope = filterControls.scope.value;
      if (filters.scope === "archived") {
        filters.review_status = "all";
        if (filterControls.review) {
          filterControls.review.value = "all";
        }
      }
      page = 1;
      refreshQuestions();
    });
    panel.append(el("label", { class: "field" }, [el("span", { text: "题目范围" }), filterControls.scope]));
    panel.append(
      el("label", { class: "field" }, [
        el("span", { text: "题型" }),
        (filterControls.type = optionsNode(
          [["", "全部题型"], ...QUESTION_TYPES],
          filters.question_type,
        )),
      ]),
    );
    filterControls.type.addEventListener("change", () => {
      filters.question_type = filterControls.type.value;
      page = 1;
      refreshQuestions();
    });
    panel.append(
      el("label", { class: "field" }, [
        el("span", { text: "难度" }),
        (filterControls.difficulty = optionsNode(
          [["", "全部难度"], ...DIFFICULTIES],
          filters.difficulty,
        )),
      ]),
    );
    filterControls.difficulty.addEventListener("change", () => {
      filters.difficulty = filterControls.difficulty.value;
      page = 1;
      refreshQuestions();
    });
    filterControls.knowledge = optionsNode(
      [["", "全部知识点"], ...points.map((point) => [point.id, point.name])],
      filters.knowledge_point_id,
    );
    filterControls.knowledge.addEventListener("change", () => {
      filters.knowledge_point_id = filterControls.knowledge.value;
      page = 1;
      refreshQuestions();
    });
    panel.append(el("label", { class: "field" }, [el("span", { text: "知识点" }), filterControls.knowledge]));
    filterControls.tag = optionsNode(
      [["", "全部标签"], ...tags.map((tag) => [tag.id, tag.name])],
      filters.tag_id,
    );
    filterControls.tag.addEventListener("change", () => {
      filters.tag_id = filterControls.tag.value;
      page = 1;
      refreshQuestions();
    });
    panel.append(el("label", { class: "field" }, [el("span", { text: "标签" }), filterControls.tag]));

    const categoryTitle = el("div", { class: "field-label", text: "分类树" });
    panel.append(categoryTitle);
    const categoryWrap = el("div", { class: "category-tree-wrap" });
    categoryTree = buildCategoryTree();
    categoryWrap.append(categoryTree);
    panel.append(categoryWrap);

    const sortRow = el("div", { class: "filter-inline" }, [
      el("label", { class: "field" }, [
        el("span", { text: "排序" }),
        (filterControls.sort = optionsNode(SORT_OPTIONS, filters.sort)),
      ]),
      el("label", { class: "field" }, [
        el("span", { text: "方向" }),
        (filterControls.order = optionsNode(
          [
            ["desc", "降序"],
            ["asc", "升序"],
          ],
          filters.order,
        )),
      ]),
    ]);
    filterControls.sort.addEventListener("change", () => {
      filters.sort = filterControls.sort.value;
      page = 1;
      refreshQuestions();
    });
    filterControls.order.addEventListener("change", () => {
      filters.order = filterControls.order.value;
      page = 1;
      refreshQuestions();
    });
    panel.append(sortRow);
    panel.append(
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          on: { click: resetFilters },
          text: "清除筛选",
        }),
      ]),
    );
  }

  function buildCategoryTree() {
    const list = el("ul", { class: "category-tree" });
    const rootButton = el("button", {
      class: `category-button${filters.category_id ? "" : " is-selected"}`,
      type: "button",
      dataset: { categoryId: "" },
      text: "全部分类",
    });
    rootButton.addEventListener("click", () => selectCategory(""));
    list.append(el("li", {}, [rootButton]));
    const byParent = new Map();
    for (const category of categories) {
      const key = category.parent_id || "";
      if (!byParent.has(key)) {
        byParent.set(key, []);
      }
      byParent.get(key).push(category);
    }
    const appendChildren = (parentId, parentNode) => {
      for (const category of byParent.get(parentId) || []) {
        const button = el("button", {
          class: `category-button${filters.category_id === category.id ? " is-selected" : ""}`,
          type: "button",
          dataset: { categoryId: category.id },
          text: category.name,
        });
        button.addEventListener("click", () => selectCategory(category.id));
        const children = el("ul", {});
        appendChildren(category.id, children);
        parentNode.append(el("li", {}, [button, children.children.length ? children : null]));
      }
    };
    appendChildren("", list);
    return list;
  }

  function selectCategory(categoryId) {
    filters.category_id = categoryId;
    page = 1;
    if (categoryTree) {
      for (const button of categoryTree.querySelectorAll("button[data-category-id]")) {
        button.classList.toggle(
          "is-selected",
          button.dataset.categoryId === categoryId,
        );
      }
    }
    refreshQuestions();
  }

  function resetFilters() {
    filters = { ...DEFAULT_FILTERS };
    page = 1;
    if (!listBody) {
      loadBankData();
      return;
    }
    // Rebuild the filters so every control reflects the reset values.
    const left = layout.querySelector(".bank-filters");
    if (left) {
      left.replaceChildren();
      buildFilters(left);
    }
    refreshQuestions();
  }

  function buildToolbar() {
    const toolbar = el("div", { class: "bank-toolbar" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "题目" }),
        el("span", { class: "eyebrow", text: "// QUESTIONS" }),
      ]),
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          on: { click: () => openEditor(null) },
          text: "新建题目",
        }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          on: { click: () => refreshQuestions() },
          text: "刷新",
        }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          on: {
            click: () => {
              filters.scope = "active";
              if (filterControls.scope) {
                filterControls.scope.value = "active";
              }
              filters.review_status = "pending_review";
              if (filterControls.review) {
                filterControls.review.value = "pending_review";
              }
              page = 1;
              refreshQuestions();
            },
          },
          text: "待审核",
        }),
        el("label", { class: "field inline-field" }, [
          el("span", { text: "导出格式" }),
          (exportFormatSelect = optionsNode(
            [
              ["xlsx", "XLSX"],
              ["json", "JSON"],
            ],
            "xlsx",
          )),
        ]),
        (exportLink = el("a", { class: "button button-ghost", href: "/api/v1/questions/export" }, ["导出当前筛选"])),
      ]),
    ]);
    exportLink.removeAttribute("data-link");
    exportFormatSelect.addEventListener("change", updateExportLink);
    exportFormatSelect.name = "export_format";
    return toolbar;
  }

  function updateExportLink() {
    if (!exportLink || !selectedBankId) {
      return;
    }
    const params = new URLSearchParams();
    params.set("format", exportFormatSelect?.value || "xlsx");
    params.set("bank_id", selectedBankId);
    params.set("review_status", filters.review_status);
    if (filters.scope === "archived") {
      params.set("status", "archived");
      params.set("include_archived", "true");
    }
    for (const [key, value] of Object.entries({
      q: filters.q,
      category_id: filters.category_id,
      knowledge_point_id: filters.knowledge_point_id,
      tag_id: filters.tag_id,
      type: filters.question_type,
      difficulty: filters.difficulty,
      sort: filters.sort,
      order: filters.order,
    })) {
      if (value) {
        params.set(key, value);
      }
    }
    exportLink.href = `/api/v1/questions/export?${params.toString()}`;
  }

  function buildImportPanel() {
    importMessage = el("div", { class: "import-message" });
    importFileInput = el("input", {
      type: "file",
      class: "file-input",
      accept: ".json,.xlsx",
      "aria-label": "选择题库导入文件",
    });
    importButton = el("button", { class: "button button-primary", type: "button", text: "开始导入" });
    importButton.addEventListener("click", importFile);
    importPanel = el("details", { class: "import-panel" }, [
      el("summary", { text: "导入题目（JSON / XLSX）" }),
      el("div", { class: "import-form" }, [
        importFileInput,
        importButton,
        el("span", { class: "small-print", text: "导入后会作为后台任务执行；错误行不会阻断其他行。" }),
      ]),
      importMessage,
    ]);
    renderImportState();
    return importPanel;
  }

  function clearImportState() {
    if (importTimer) {
      window.clearTimeout(importTimer);
      importTimer = null;
    }
    importState = null;
    if (importMessage) {
      importMessage.replaceChildren();
    }
  }

  function renderImportState() {
    if (!importMessage) {
      return;
    }
    importMessage.replaceChildren();
    if (!importState) {
      return;
    }
    if (importState.task) {
      const task = importState.task;
      importMessage.append(
        el("div", { class: "small-print" }, [
          statusChip(task.status || "pending", task.status === "failed" ? "danger" : task.status === "succeeded" ? "ok" : "active"),
          ` 导入任务 ${task.id}${task.progress != null ? ` · ${task.progress}%` : ""}`,
        ]),
      );
      if (task.error_message) {
        importMessage.append(el("p", { class: "error-text", text: task.error_message }));
      }
      const result = task.result;
      if (result && typeof result === "object") {
        importMessage.append(
          el("p", {
            class: "small-print",
            text: `成功 ${result.imported ?? 0} 道，失败 ${result.failed ?? 0} 道`,
          }),
        );
        const errors = Array.isArray(result.errors) ? result.errors : [];
        if (errors.length) {
          importMessage.append(
            el("ul", { class: "warning-list" }, errors.slice(0, 50).map((item) => el("li", { text: `第 ${item.row} 行：${item.message}` }))),
          );
        }
      }
      return;
    }
    if (importState.message) {
      importMessage.append(notice(importState.message, importState.detail || null));
    }
  }

  async function importFile() {
    if (!selectedBankId) {
      showFeedback("请先选择题库");
      return;
    }
    const file = importFileInput.files[0];
    if (!file) {
      importState = { message: "请选择 JSON 或 XLSX 文件" };
      renderImportState();
      return;
    }
    if (importTimer) {
      window.clearTimeout(importTimer);
      importTimer = null;
    }
    importState = { message: "正在上传导入文件…" };
    renderImportState();
    importButton.disabled = true;
    try {
      const form = new FormData();
      form.append("file", file);
      form.append("bank_id", selectedBankId);
      const data = await apiUpload("/questions/import", form);
      if (!active) {
        return;
      }
      importState = { taskId: data.task_id, message: "导入任务已提交，正在等待执行…" };
      renderImportState();
      pollImport();
    } catch (error) {
      importState = { message: "提交导入失败", detail: describeError(error) };
      renderImportState();
    } finally {
      importButton.disabled = false;
    }
  }

  async function pollImport() {
    if (!active || !importState?.taskId) {
      return;
    }
    if (importTimer) {
      window.clearTimeout(importTimer);
      importTimer = null;
    }
    try {
      const task = await apiGet(`/tasks/${importState.taskId}`);
      if (!active) {
        return;
      }
      importState = { taskId: importState.taskId, task };
      renderImportState();
      if (["succeeded", "partial", "failed", "cancelled"].includes(task.status)) {
        if (task.result?.imported) {
          await refreshQuestions();
        }
      } else {
        importTimer = window.setTimeout(pollImport, 1500);
      }
    } catch (error) {
      if (active) {
        importState = { message: "读取导入进度失败", detail: describeError(error) };
        renderImportState();
      }
    }
  }

  function openEditor(question) {
    editorOpen = true;
    editorHost.replaceChildren();
    renderEditor(question);
    editorHost.scrollIntoView({ block: "start", behavior: "smooth" });
  }

  function renderEditor(question) {
    editorHost.replaceChildren(
      buildQuestionEditor({
        question,
        bankId: selectedBankId,
        categories,
        points,
        tags,
        submitLabel: question ? "保存修改" : "创建题目",
        onSubmit: async (payload) => {
          await apiPost("/questions", payload);
          closeEditor();
          clearFeedback();
          await refreshQuestions();
        },
        onCancel: () => closeEditor(),
      }),
    );
  }

  function closeEditor() {
    editorOpen = false;
    if (editorHost) {
      editorHost.replaceChildren();
    }
  }

  async function refreshQuestions(targetPage = page) {
    if (!selectedBankId || !listBody) {
      return;
    }
    page = targetPage;
    const requestId = ++listSeq;
    listBody.replaceChildren(el("p", { class: "loading", text: "正在读取题目…" }));
    if (listMeta) {
      listMeta.textContent = "";
    }
    const params = new URLSearchParams();
    params.set("bank_id", selectedBankId);
    params.set("page", String(page));
    params.set("page_size", String(pageSize));
    for (const [key, value] of Object.entries(filters)) {
      if (value && key !== "scope") {
        params.set(key === "question_type" ? "type" : key, value);
      }
    }
    if (filters.scope === "archived") {
      params.set("status", "archived");
      params.set("include_archived", "true");
    }
    try {
      const data = await apiGet(`/questions?${params.toString()}`);
      if (!active || requestId !== listSeq) {
        return;
      }
      questions = data.items || [];
      total = data.total || 0;
      if (!questions.length && total > 0 && page > 1) {
        await refreshQuestions(Math.max(1, Math.ceil(total / data.page_size)));
        return;
      }
      renderQuestions(data);
      updateExportLink();
    } catch (error) {
      if (!active || requestId !== listSeq) {
        return;
      }
      listBody.replaceChildren(notice("读取题目失败", describeError(error)));
    }
  }

  function renderQuestions(data) {
    listBody.replaceChildren();
    if (listMeta) {
      listMeta.textContent = `共 ${data.total} 道题`;
    }
    if (!data.items.length) {
      const filtered = Boolean(
          filters.q ||
          filters.scope !== DEFAULT_FILTERS.scope ||
          filters.review_status !== DEFAULT_FILTERS.review_status ||
          filters.category_id ||
          filters.knowledge_point_id ||
          filters.tag_id ||
          filters.question_type ||
          filters.difficulty,
      );
      listBody.append(
        el("div", { class: "empty-panel" }, [
          el("p", { text: filtered ? "没有符合筛选条件的题目。" : "题库里还没有已通过的题目。可以从 AI 生成审核，或新建/导入题目。" }),
        ]),
      );
    } else {
      const pointMap = new Map(points.map((point) => [point.id, point.name]));
      const tagMap = new Map(tags.map((tag) => [tag.id, tag.name]));
      const categoryMap = new Map(categories.map((category) => [category.id, category.path]));
      for (const question of data.items) {
        const chips = [
          statusChip(questionTypeLabel(question.type)),
          statusChip(difficultyLabel(question.difficulty)),
          reviewStatusChip(question.review_status),
        ];
        if (question.ai_generated) {
          chips.push(statusChip("AI 生成", "background"));
        }
        if (question.status !== "active") {
          chips.push(questionStatusChip(question.status));
        }
        const knowledge = (question.knowledge_point_ids || [])
          .map((id) => pointMap.get(id) || id)
          .join("、");
        const tagNames = (question.tag_ids || []).map((id) => tagMap.get(id) || id).join("、");
        listBody.append(
          el("a", { class: "question-row", href: `/questions/${question.id}`, "data-link": "" }, [
            el("div", { class: "chip-row" }, chips),
            el("p", { class: "question-stem", text: question.stem || "（无题干）" }),
            el("div", { class: "question-row-meta" }, [
              el("span", { text: categoryMap.get(question.category_id) || "未分类" }),
              knowledge ? el("span", { text: `知识点：${knowledge}` }) : null,
              tagNames ? el("span", { text: `标签：${tagNames}` }) : null,
              (question.source_page_numbers || []).length
                ? el("span", { text: `来源页：${question.source_page_numbers.join("、")}` })
                : null,
              el("span", { text: `更新：${formatTime(question.updated_at)}` }),
            ]),
          ]),
        );
      }
    }
    renderPager(data);
  }

  function renderPager(data) {
    pager.replaceChildren();
    const totalPages = Math.max(1, Math.ceil((data.total || 0) / (data.page_size || pageSize)));
    if (totalPages <= 1) {
      return;
    }
    pager.append(
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        disabled: data.page <= 1,
        on: { click: () => refreshQuestions(data.page - 1) },
        text: "上一页",
      }),
      el("span", { class: "small-print", text: `第 ${data.page} / ${totalPages} 页` }),
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        disabled: data.page >= totalPages,
        on: { click: () => refreshQuestions(data.page + 1) },
        text: "下一页",
      }),
    );
  }

  try {
    buildPage();
    await refreshAll();
  } catch (error) {
    if (active) {
      showFeedback("读取题库失败", describeError(error));
    }
  }
}
