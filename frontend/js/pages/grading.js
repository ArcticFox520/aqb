import { apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { QUESTION_TYPES, questionTypeLabel } from "../question-ui.js";

const STATUS_TABS = [
  ["pending_confirmation", "待确认"],
  ["confirmed", "已确认"],
  ["rejected", "已驳回"],
  ["all", "全部"],
];
const STATUS_LABELS = {
  pending_confirmation: ["待确认", "warn"],
  confirmed: ["已确认", "ok"],
  rejected: ["已驳回", "warn"],
  superseded: ["已作废", "idle"],
};
const METHOD_LABELS = { ai: "AI 判分", rule: "规则判分" };
const ANSWER_MODE = { text: "文字", image: "图片", mixed: "图文混合" };

function sectionTitle(title, eyebrow) {
  return el("div", { class: "section-title" }, [
    el("h2", { text: title }),
    el("span", { class: "eyebrow", text: eyebrow }),
  ]);
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// GRADING" }),
    el("h1", { class: "page-title", text: "AI 阅卷确认" }),
    el("p", {
      class: "page-lede",
      text: "默认查看待确认队列。待确认与已驳回不计入正式成绩；确认后才进入结果与后续学习联动。",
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

function confidenceText(value) {
  if (value === null || value === undefined) {
    return "—";
  }
  const number = Number(value);
  return Number.isFinite(number) ? `${Math.round(number * 100)}%` : "—";
}

export async function renderGrading(container, _params, route) {
  let active = true;
  let loading = true;
  let feedback = "";
  let status = "pending_confirmation";
  let sessionId = "";
  let questionType = "";
  let method = "";
  let page = 1;
  let pageSize = 20;
  let items = [];
  let total = 0;
  let sessions = [];
  let selected = new Set();
  let batchResult = null;
  let batchBusy = false;

  route.registerCleanup(() => {
    active = false;
  });

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取阅卷队列…" }),
  );

  function queryString() {
    const params = new URLSearchParams({
      page: String(page),
      page_size: String(pageSize),
    });
    if (status !== "all") {
      params.set("status", status);
    }
    if (sessionId) {
      params.set("session_id", sessionId);
    }
    if (questionType) {
      params.set("question_type", questionType);
    }
    if (method) {
      params.set("method", method);
    }
    return params.toString();
  }

  async function load() {
    loading = true;
    selected = new Set();
    render();
    try {
      const [list, sessionData] = await Promise.all([
        apiGet(`/grades?${queryString()}`),
        apiGet("/practice/sessions?page_size=100"),
      ]);
      if (!active) {
        return;
      }
      items = list.items || [];
      total = Number(list.total || 0);
      sessions = sessionData.items || [];
      loading = false;
      render();
    } catch (error) {
      if (!active) {
        return;
      }
      loading = false;
      feedback = `读取阅卷队列失败：${describeError(error)}`;
      render();
    }
  }

  function reload() {
    return load();
  }

  async function batchConfirm() {
    if (batchBusy || selected.size === 0) {
      return;
    }
    batchBusy = true;
    batchResult = null;
    render();
    try {
      const data = await apiPost("/grading/batch-confirm", {
        ids: Array.from(selected),
      });
      batchResult = data;
      feedback = `批量确认完成：成功 ${data.succeeded?.length || 0} 项，失败 ${data.failed?.length || 0} 项。`;
      selected = new Set();
      await load();
    } catch (error) {
      feedback = `批量确认失败：${describeError(error)}`;
    } finally {
      batchBusy = false;
      if (active) {
        render();
      }
    }
  }

  function renderBatchResult() {
    if (!batchResult) {
      return null;
    }
    const succeeded = batchResult.succeeded || [];
    const failed = batchResult.failed || [];
    return el("section", { class: "panel grading-batch-result" }, [
      sectionTitle("批量确认逐项结果", "// BATCH RESULT"),
      succeeded.length
        ? el("div", { class: "batch-result-column" }, [
            el("h4", { text: `成功 ${succeeded.length} 项` }),
            el(
              "ul",
              {},
              succeeded.map((item) =>
                el("li", { text: `${item.id} · ${item.grading?.final_score ?? "—"} 分` }),
              ),
            ),
          ])
        : null,
      failed.length
        ? el("div", { class: "batch-result-column is-failed" }, [
            el("h4", { text: `失败 ${failed.length} 项` }),
            el(
              "ul",
              {},
              failed.map((item) => el("li", { text: `${item.id} · ${item.reason}` })),
            ),
          ])
        : null,
    ]);
  }

  function renderStatusTabs() {
    return el(
      "div",
      { class: "grading-status-tabs", role: "tablist", "aria-label": "评分状态" },
      STATUS_TABS.map(([value, label]) =>
        el("button", {
          class: `grading-status-tab${status === value ? " is-current" : ""}`,
          type: "button",
          role: "tab",
          "aria-selected": status === value ? "true" : "false",
          on: {
            click: () => {
              status = value;
              page = 1;
              selected = new Set();
              batchResult = null;
              load();
            },
          },
          text: label,
        }),
      ),
    );
  }

  function renderFilters() {
    return el("section", { class: "panel grading-filter-panel" }, [
      renderStatusTabs(),
      el("div", { class: "grading-filter-grid" }, [
        el("label", { class: "field" }, [
          el("span", { text: "会话" }),
          optionsNode(
            [
              ["", "全部会话"],
              ...sessions.map((session) => [
                session.id,
                `${session.title || session.mode || "练习"} · ${formatTime(session.started_at)}`,
              ]),
            ],
            sessionId,
            (value) => {
              sessionId = value;
              page = 1;
              selected = new Set();
              load();
            },
          ),
        ]),
        el("label", { class: "field" }, [
          el("span", { text: "题型" }),
          optionsNode(
            [["", "全部题型"], ...QUESTION_TYPES],
            questionType,
            (value) => {
              questionType = value;
              page = 1;
              selected = new Set();
              load();
            },
          ),
        ]),
        el("label", { class: "field" }, [
          el("span", { text: "方式" }),
          optionsNode(
            [
              ["", "全部方式"],
              ["ai", "AI 判分"],
              ["rule", "规则判分"],
            ],
            method,
            (value) => {
              method = value;
              page = 1;
              selected = new Set();
              load();
            },
          ),
        ]),
      ]),
      el("p", { class: "small-print", text: "待确认与已驳回不计入正式统计；确认后才进入结果与后续学习联动。" }),
    ]);
  }

  function pendingItems() {
    return items.filter(
      (item) => item.status === "pending_confirmation" && item.is_current !== false,
    );
  }

  function toggleItem(item, checked) {
    const next = new Set(selected);
    if (checked) {
      next.add(item.id);
    } else {
      next.delete(item.id);
    }
    selected = next;
    render();
  }

  function toggleAll(checked) {
    selected = checked
      ? new Set(pendingItems().map((item) => item.id))
      : new Set();
    render();
  }

  function renderItem(item) {
    const statusEntry = STATUS_LABELS[item.status] || [item.status, "idle"];
    const current = item.is_current !== false;
    const pending = item.status === "pending_confirmation" && current;
    const question = item.question || {};
    const score =
      item.status === "confirmed"
        ? `${item.final_score ?? "—"} / ${item.max_score ?? "—"}`
        : `${item.raw_score ?? "—"} / ${item.max_score ?? "—"}`;
    const checkbox = pending
      ? el("input", {
          type: "checkbox",
          checked: selected.has(item.id),
          "aria-label": `选择评分 ${item.id}`,
          on: { change: () => toggleItem(item, checkbox.checked) },
        })
      : null;
    return el("article", { class: "record grading-record" }, [
      checkbox ? el("div", { class: "grading-select" }, [checkbox]) : null,
      el("div", { class: "record-main" }, [
        el("a", {
          class: "record-title grading-record-title",
          href: `/grading/${item.id}`,
          "data-link": "",
          text: question.stem || "（无题干）",
        }),
        el("span", {
          class: "record-meta",
          text: `${questionTypeLabel(question.type)} · ${ANSWER_MODE[item.answer_mode] || "作答"} · ${METHOD_LABELS[item.method] || item.method} · ${formatTime(item.created_at)}`,
        }),
        el("span", {
          class: "record-meta",
          text: `模型 ${item.provider_name || "—"} / ${item.model_name || "—"} · 置信度 ${confidenceText(item.confidence)}`,
        }),
      ]),
      el("div", { class: "record-side grading-record-side" }, [
        statusChip(statusEntry[0], statusEntry[1]),
        current ? null : statusChip("历史", "idle"),
        el("strong", { class: "grading-score", text: score }),
        el("a", {
          class: "button button-ghost button-sm",
          href: `/grading/${item.id}`,
          "data-link": "",
        }, ["查看"]),
      ]),
    ]);
  }

  function renderList() {
    if (loading) {
      return el("p", { class: "loading", text: "正在读取阅卷队列…" });
    }
    if (!items.length) {
      return el("p", {
        class: "empty-panel",
        text: "当前筛选下没有评分记录。待确认队列为空时，可以切换到已确认或全部查看。",
      });
    }
    return el("div", { class: "record-list" }, items.map(renderItem));
  }

  function renderPager() {
    const pages = Math.max(1, Math.ceil(total / pageSize));
    return el("div", { class: "grading-pager" }, [
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        disabled: page <= 1,
        on: {
          click: () => {
            page -= 1;
            load();
          },
        },
        text: "上一页",
      }),
      el("span", { class: "small-print", text: `第 ${page} / ${pages} 页 · 共 ${total} 条` }),
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        disabled: page >= pages,
        on: {
          click: () => {
            page += 1;
            load();
          },
        },
        text: "下一页",
      }),
    ]);
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) {
      container.append(notice("阅卷提示", feedback));
    }
    container.append(
      el("div", { class: "grading-page" }, [
        el("div", { class: "grading-topline" }, [
          el("a", { class: "link-action", href: "/practice", "data-link": "" }, ["返回练习中心"]),
          el("button", {
            class: "button button-ghost",
            type: "button",
            disabled: loading,
            on: { click: reload },
            text: "刷新",
          }),
        ]),
        renderFilters(),
        el("section", { class: "panel grading-queue-panel" }, [
          sectionTitle("评分队列", "// QUEUE"),
          el("div", { class: "grading-batch-bar" }, [
            el("label", { class: "check" }, [
              el("input", {
                type: "checkbox",
                checked:
                  pendingItems().length > 0 &&
                  pendingItems().every((item) => selected.has(item.id)),
                disabled: pendingItems().length === 0,
                on: {
                  change: (event) => toggleAll(event.target.checked),
                },
              }),
              el("span", {
                text: `全选当前待确认（${pendingItems().length}）`,
              }),
            ]),
            el("button", {
              class: "button button-primary",
              type: "button",
              disabled: batchBusy || selected.size === 0,
              on: { click: batchConfirm },
              text: batchBusy ? "正在批量确认…" : "批量确认",
            }),
            el("span", { class: "small-print", text: `已选 ${selected.size} 项；批量确认逐项返回成功与失败。` }),
          ]),
          renderBatchResult(),
          renderList(),
          renderPager(),
        ]),
      ]),
    );
  }

  await load();
}
