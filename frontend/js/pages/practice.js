import { apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { DIFFICULTIES, QUESTION_TYPES } from "../question-ui.js";

const MODES = [
  ["sequential", "顺序", "按题库、分类与创建时间顺序出题"],
  ["random", "随机", "从当前筛选题库中随机抽题"],
  ["knowledge", "按知识点", "按知识点筛选题目"],
  ["difficulty", "按难度", "按难度筛选题目"],
  ["type", "按题型", "按题型筛选题目"],
  ["wrong", "错题", "只练尚未掌握的错题"],
  ["favorite", "收藏", "只练收藏夹中的题目"],
  ["custom", "自定义", "手动勾选本次要练的题目"],
];
const MODE_LABELS = Object.fromEntries(MODES.map(([value, label]) => [value, label]));
const SESSION_STATUS = {
  in_progress: ["进行中", "active"],
  paused: ["已暂停", "background"],
  finished: ["已结束", "ok"],
  cancelled: ["已取消", "idle"],
};

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function sectionTitle(title, eyebrow) {
  return el("div", { class: "section-title" }, [
    el("h2", { text: title }),
    el("span", { class: "eyebrow", text: eyebrow }),
  ]);
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// PRACTICE" }),
    el("h1", { class: "page-title", text: "练习中心" }),
    el("p", {
      class: "page-lede",
      text: "选择真实题库中的可用题目开始练习。题目不足或无可用题时会显示原因；错题与收藏来自已有学习数据。",
    }),
  ]);
}

function optionsNode(options, value, onChange) {
  const select = el("select", { class: "input" });
  for (const [optionValue, optionLabel] of options) {
    select.append(el("option", { value: optionValue, text: optionLabel }));
  }
  select.value = value ?? "";
  select.addEventListener("change", () => onChange(select.value));
  return select;
}

function checkboxRow(items, selected, onChange) {
  return el(
    "div",
    { class: "check-row" },
    items.map(([value, label]) => {
      const input = el("input", {
        type: "checkbox",
        value,
        checked: selected.includes(value),
        on: {
          change: () => {
            const next = new Set(selected);
            if (input.checked) {
              next.add(value);
            } else {
              next.delete(value);
            }
            onChange(Array.from(next));
          },
        },
      });
      return el("label", { class: "check" }, [
        input,
        el("span", { text: label }),
      ]);
    }),
  );
}

export async function renderPractice(container, _params, route) {
  let active = true;
  let loading = true;
  let banks = [];
  let sessions = [];
  let sessionTotal = 0;
  let categories = [];
  let knowledgePoints = [];
  let customQuestions = [];
  let customQuestionTotal = 0;
  let customQuestionPage = 1;
  let selectedBankId = "";
  let mode = "sequential";
  let count = 20;
  let categoryId = "";
  let knowledgePointId = "";
  let selectedTypes = [];
  let selectedDifficulties = [];
  let selectedQuestionIds = [];
  let preview = null;
  let previewLoading = false;
  let previewError = "";
  let feedback = "";
  let starting = false;
  let requestSeq = 0;
  let previewSeq = 0;
  let previewTimer = null;

  route.registerCleanup(() => {
    active = false;
    if (previewTimer) {
      window.clearTimeout(previewTimer);
      previewTimer = null;
    }
  });

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取练习资源…" }),
  );

  function showError(error) {
    feedback = describeError(error);
    render();
  }

  function buildPayload() {
    const payload = {
      mode,
      bank_id: selectedBankId || null,
      count: mode === "custom" ? Math.max(1, selectedQuestionIds.length) : Number(count),
      question_ids: mode === "custom" ? selectedQuestionIds : [],
      category_ids: [],
      knowledge_point_ids: [],
      types: [],
      difficulties: [],
    };
    if (mode !== "custom") {
      payload.category_ids = categoryId ? [categoryId] : [];
      payload.knowledge_point_ids = knowledgePointId ? [knowledgePointId] : [];
      payload.types = selectedTypes;
      payload.difficulties = selectedDifficulties;
    }
    return payload;
  }

  function modeMissingReason() {
    if (mode === "knowledge" && !knowledgePointId) {
      return "请选择知识点";
    }
    if (mode === "difficulty" && !selectedDifficulties.length) {
      return "请选择难度";
    }
    if (mode === "type" && !selectedTypes.length) {
      return "请选择题型";
    }
    if (mode === "custom" && !selectedQuestionIds.length) {
      return "请选择题目";
    }
    return "";
  }

  async function refreshPreview() {
    const seq = ++previewSeq;
    if (previewTimer) {
      window.clearTimeout(previewTimer);
      previewTimer = null;
    }
    previewLoading = true;
    previewError = "";
    renderPreview();
    const localReason = modeMissingReason();
    if (localReason) {
      preview = {
        mode,
        available: 0,
        requested: Number(count),
        missing: 0,
        enabled: false,
        reason: localReason,
      };
      previewLoading = false;
      renderPreview();
      return;
    }
    try {
      const data = await apiPost("/practice/preview", buildPayload());
      if (!active || seq !== previewSeq) {
        return;
      }
      preview = data;
    } catch (error) {
      if (!active || seq !== previewSeq) {
        return;
      }
      preview = null;
      previewError = describeError(error);
    }
    previewLoading = false;
    renderPreview();
  }

  function schedulePreview() {
    if (previewTimer) {
      window.clearTimeout(previewTimer);
    }
    previewTimer = window.setTimeout(() => {
      previewTimer = null;
      refreshPreview();
    }, 250);
  }

  function renderPreview() {
    refreshStartButton();
    const host = container.querySelector("#practice-preview");
    if (!host) {
      return;
    }
    host.replaceChildren();
    if (previewLoading) {
      host.append(el("p", { class: "small-print", text: "正在检查可用题目…" }));
      return;
    }
    if (previewError) {
      host.append(notice("无法检查可用题目", previewError));
      return;
    }
    if (!preview) {
      host.append(el("p", { class: "small-print", text: "等待可用性检查。" }));
      return;
    }
    const rows = [
      ["可用题目", `${preview.available} 道`],
      ["本次需要", mode === "custom" ? `${preview.requested} 道已选` : `${preview.requested} 道`],
    ];
    if (preview.missing) {
      rows.push(["不可用", `${preview.missing} 道`]);
    }
    const content = el("div", { class: "preview-summary" }, [
      el(
        "div",
        { class: "preview-numbers" },
        rows.map(([label, value]) =>
          el("div", { class: "preview-number" }, [
            el("strong", { text: String(value) }),
            el("span", { text: label }),
          ]),
        ),
      ),
      preview.reason
        ? el("p", { class: "preview-reason", text: preview.reason })
        : el("p", { class: "small-print", text: "可用性与真实题目数量一致。" }),
    ]);
    host.append(content);
  }

  function refreshStartButton() {
    const button = container.querySelector("#practice-start-button");
    if (button) {
      button.disabled = starting || previewLoading || !preview?.enabled;
    }
  }

  async function loadBankFilters() {
    categories = [];
    knowledgePoints = [];
    if (!selectedBankId) {
      return;
    }
    try {
      const [categoryData, pointData] = await Promise.all([
        apiGet(`/categories?bank_id=${encodeURIComponent(selectedBankId)}`),
        apiGet(
          `/knowledge-points?bank_id=${encodeURIComponent(selectedBankId)}&page_size=200`,
        ),
      ]);
      if (!active) {
        return;
      }
      categories = Array.isArray(categoryData) ? categoryData : categoryData.items || [];
      knowledgePoints = pointData.items || [];
    } catch (error) {
      if (active) {
        feedback = `读取筛选项失败：${describeError(error)}`;
      }
    }
  }

  async function loadCustomQuestions(page = 1) {
    if (mode !== "custom" || !selectedBankId) {
      customQuestions = [];
      customQuestionTotal = 0;
      return;
    }
    try {
      const params = new URLSearchParams({
        bank_id: selectedBankId,
        review_status: "approved",
        status: "active",
        page: String(page),
        page_size: "50",
        sort: "created_at",
        order: "desc",
      });
      if (selectedTypes.length === 1) {
        params.set("type", selectedTypes[0]);
      }
      if (selectedDifficulties.length === 1) {
        params.set("difficulty", selectedDifficulties[0]);
      }
      if (categoryId) {
        params.set("category_id", categoryId);
      }
      const data = await apiGet(`/questions?${params.toString()}`);
      if (!active) {
        return;
      }
      customQuestions = data.items || [];
      customQuestionTotal = Number(data.total || 0);
      customQuestionPage = page;
    } catch (error) {
      if (active) {
        feedback = `读取题目失败：${describeError(error)}`;
        customQuestions = [];
        customQuestionTotal = 0;
      }
    }
  }

  async function load() {
    loading = true;
    render();
    try {
      const [bankData, sessionData] = await Promise.all([
        apiGet("/banks"),
        apiGet("/practice/sessions?session_type=practice&page_size=50"),
      ]);
      if (!active) {
        return;
      }
      banks = bankData.items || [];
      sessions = sessionData.items || [];
      sessionTotal = Number(sessionData.total || 0);
      if (!banks.some((bank) => bank.id === selectedBankId)) {
        selectedBankId = banks[0]?.id || "";
      }
      await loadBankFilters();
      if (mode === "custom") {
        await loadCustomQuestions(1);
      }
      loading = false;
      render();
      await refreshPreview();
    } catch (error) {
      if (!active) {
        return;
      }
      loading = false;
      feedback = `读取练习资源失败：${describeError(error)}`;
      render();
    }
  }

  function renderModePicker() {
    return el(
      "div",
      { class: "practice-mode-tabs", role: "tablist", "aria-label": "练习模式" },
      MODES.map(([value, label, description]) =>
        el("button", {
          class: `practice-mode-tab${mode === value ? " is-current" : ""}`,
          type: "button",
          role: "tab",
          "aria-selected": mode === value ? "true" : "false",
          title: description,
          on: {
            click: async () => {
              mode = value;
              preview = null;
              previewError = "";
              feedback = "";
              if (mode === "custom") {
                await loadCustomQuestions(1);
              }
              render();
              await refreshPreview();
            },
          },
          text: label,
        }),
      ),
    );
  }

  function renderConfig() {
    const children = [
      sectionTitle(`配置 · ${MODE_LABELS[mode]}`, "// CONFIG"),
      el(
        "p",
        {
          class: "small-print",
          text: MODES.find(([value]) => value === mode)?.[2] || "",
        },
      ),
      el("div", { class: "practice-form-grid" }, [
        el("label", { class: "field" }, [
          el("span", { text: "题库" }),
          optionsNode(
            [["", "全部题库"], ...banks.map((bank) => [bank.id, bank.name])],
            selectedBankId,
            async (value) => {
              selectedBankId = value;
              categoryId = "";
              knowledgePointId = "";
              selectedQuestionIds = [];
              await loadBankFilters();
              if (mode === "custom") {
                await loadCustomQuestions(1);
              }
              render();
              refreshPreview();
            },
          ),
        ]),
        el("label", { class: "field" }, [
          el("span", { text: "分类" }),
          optionsNode(
            [
              ["", "全部分类"],
              ...categories.map((category) => [category.id, category.name]),
            ],
            categoryId,
            (value) => {
              categoryId = value;
              if (mode === "custom") {
                loadCustomQuestions(1).then(render);
              }
              refreshPreview();
            },
          ),
        ]),
        el("label", { class: "field" }, [
          el("span", { text: "知识点" }),
          optionsNode(
            [
              ["", mode === "knowledge" ? "请选择知识点" : "全部知识点"],
              ...knowledgePoints.map((point) => [point.id, point.name]),
            ],
            knowledgePointId,
            (value) => {
              knowledgePointId = value;
              refreshPreview();
            },
          ),
        ]),
      ]),
      el("div", { class: "practice-filter-row" }, [
        el("div", { class: "filter-group" }, [
          el("span", { class: "answer-field-label", text: "题型（可多选）" }),
          checkboxRow(QUESTION_TYPES, selectedTypes, (values) => {
            selectedTypes = values;
            if (mode === "custom") {
              loadCustomQuestions(1).then(render);
            }
            refreshPreview();
          }),
        ]),
        el("div", { class: "filter-group" }, [
          el("span", { class: "answer-field-label", text: "难度（可多选）" }),
          checkboxRow(DIFFICULTIES, selectedDifficulties, (values) => {
            selectedDifficulties = values;
            if (mode === "custom") {
              loadCustomQuestions(1).then(render);
            }
            refreshPreview();
          }),
        ]),
      ]),
    ];
    if (mode !== "custom") {
      const input = el("input", {
        class: "input",
        type: "number",
        min: "1",
        max: "500",
        value: String(count),
        "aria-label": "题目数量",
        on: {
          change: () => {
            const value = Number(input.value);
            count = Number.isFinite(value) ? Math.min(500, Math.max(1, value)) : 20;
            refreshPreview();
          },
        },
      });
      children.push(
        el("label", { class: "field practice-count-field" }, [
          el("span", { text: "数量（1–500）" }),
          input,
        ]),
      );
    } else {
      children.push(renderCustomPicker());
    }
    return el("section", { class: "panel practice-config" }, children);
  }

  function renderCustomPicker() {
    const list = customQuestions.length
      ? el(
          "div",
          { class: "custom-question-list" },
          customQuestions.map((question) => {
            const input = el("input", {
              type: "checkbox",
              value: question.id,
              checked: selectedQuestionIds.includes(question.id),
              on: {
                change: () => {
                  const next = new Set(selectedQuestionIds);
                  if (input.checked) {
                    next.add(question.id);
                  } else {
                    next.delete(question.id);
                  }
                  selectedQuestionIds = Array.from(next);
                  render();
                  refreshPreview();
                },
              },
            });
            return el("label", { class: "custom-question-row" }, [
              input,
              el("span", { class: "custom-question-stem", text: question.stem || "（无题干）" }),
              el("span", { class: "small-print", text: question.type || "" }),
            ]);
          }),
        )
      : el("p", {
          class: "empty-panel",
          text: selectedBankId
            ? "当前题库与筛选下没有可选题。"
            : "请先选择题库，再勾选自定义题目。",
        });
    const pager = customQuestionTotal > 50
      ? el("div", { class: "button-row" }, [
          el("button", {
            class: "button button-ghost",
            type: "button",
            disabled: customQuestionPage <= 1,
            on: {
              click: async () => {
                await loadCustomQuestions(customQuestionPage - 1);
                render();
              },
            },
            text: "上一页",
          }),
          el("span", {
            class: "small-print",
            text: `第 ${customQuestionPage} 页 · 共 ${customQuestionTotal} 道`,
          }),
          el("button", {
            class: "button button-ghost",
            type: "button",
            disabled: customQuestionPage * 50 >= customQuestionTotal,
            on: {
              click: async () => {
                await loadCustomQuestions(customQuestionPage + 1);
                render();
              },
            },
            text: "下一页",
          }),
        ])
      : null;
    return el("div", { class: "custom-picker" }, [
      el("p", {
        class: "small-print",
        text: `已选 ${selectedQuestionIds.length} 道。自定义模式会按勾选顺序创建会话。`,
      }),
      list,
      pager,
    ]);
  }

  function renderPreviewPanel() {
    return el("section", { class: "panel practice-launch" }, [
      sectionTitle("可用性检查", "// AVAILABILITY"),
      el("div", { id: "practice-preview" }),
      el("div", { class: "practice-launch-actions" }, [
        el("button", {
          id: "practice-start-button",
          class: "button button-primary",
          type: "button",
          disabled: starting || previewLoading || !preview?.enabled,
          on: {
            click: async () => {
              starting = true;
              render();
              try {
                const data = await apiPost("/practice/start", buildPayload());
                navigate(`/practice/sessions/${data.id}`);
              } catch (error) {
                if (!active) {
                  return;
                }
                starting = false;
                feedback = `无法开始练习：${describeError(error)}`;
                render();
                await refreshPreview();
              }
            },
          },
          text: starting ? "正在创建…" : "开始练习",
        }),
        el(
          "a",
          { class: "link-action", href: "/banks", "data-link": "" },
          ["去题库补充题目"],
        ),
      ]),
    ]);
  }

  function sessionReason(session) {
    const summary = session.summary || {};
    if (session.status === "finished") {
      const confirmed = summary.confirmed ?? 0;
      const pending = summary.pending_confirmation ?? 0;
      return `已确认 ${confirmed} · 待确认 ${pending} · 共 ${session.question_count || 0} 题`;
    }
    return `当前第 ${Number(session.current_index || 0) + 1} / ${session.question_count || 0} 题`;
  }

  function renderSessionList() {
    if (!sessions.length) {
      return el("p", {
        class: "empty-panel",
        text: "还没有练习记录。选择上方的模式与条件后开始第一次练习。",
      });
    }
    return el("div", { class: "session-list" }, [
      el(
        "div",
        { class: "session-group" },
        sessions.map((session) => {
          const status = SESSION_STATUS[session.status] || [session.status, "idle"];
          return el("div", { class: "record practice-session-record" }, [
            el("div", { class: "record-main" }, [
              el("span", {
                class: "record-title",
                text: `${MODE_LABELS[session.mode] || session.mode} · 练习`,
              }),
              el("span", {
                class: "record-meta",
                text: `${formatTime(session.started_at)} · ${status[0]} · ${sessionReason(session)}`,
              }),
            ]),
            el("div", { class: "record-side" }, [
              statusChip(status[0], status[1]),
              el(
                "a",
                {
                  class: "button button-ghost",
                  href: `/practice/sessions/${session.id}`,
                  "data-link": "",
                },
                [session.status === "finished" ? "查看结果" : "继续练习"],
              ),
            ]),
          ]);
        }),
      ),
    ]);
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) {
      container.append(notice("练习提示", feedback));
    }
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取练习资源…" }));
      return;
    }
    container.append(
      el("div", { class: "practice-page" }, [
        el("section", { class: "panel practice-modes" }, [
          sectionTitle("练习模式", "// MODES"),
          renderModePicker(),
        ]),
        renderConfig(),
        renderPreviewPanel(),
        el("section", { class: "panel practice-sessions-panel" }, [
          sectionTitle("练习记录", "// SESSIONS"),
          el("p", {
            class: "small-print",
            text: `共 ${sessionTotal} 条练习会话。进行中与暂停的会话可继续，已结束的会话可查看结果。`,
          }),
          renderSessionList(),
        ]),
      ]),
    );
    renderPreview();
  }

  await load();
}
