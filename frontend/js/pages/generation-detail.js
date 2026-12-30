import { apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip, taskStatusChip } from "../document-ui.js";
import {
  difficultyLabel,
  questionTypeLabel,
  reviewStatusChip,
  taskTypeLabel,
} from "../question-ui.js";

const REVIEW_FILTERS = [
  ["pending_review", "待审核"],
  ["approved", "已通过"],
  ["rejected", "已驳回"],
  ["", "全部"],
];

function jsonValue(value) {
  if (value === null || value === undefined) {
    return "—";
  }
  if (typeof value === "string") {
    return value;
  }
  try {
    return JSON.stringify(value);
  } catch (error) {
    return String(value);
  }
}

export async function renderGenerationDetail(container, params, route) {
  let active = true;
  let timer = null;
  let detail = null;
  let results = [];
  let logs = [];
  let documents = new Map();
  let points = new Map();
  let reviewFilter = "pending_review";
  let reason = "";
  let feedback = null;
  let feedbackDetail = null;
  let busy = false;
  let mapsLoaded = false;

  route.registerCleanup(() => {
    active = false;
    if (timer) {
      window.clearTimeout(timer);
    }
  });

  container.append(el("p", { class: "loading", text: "正在读取生成任务…" }));

  function heading() {
    return el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// GENERATION" }),
      el("h1", { class: "page-title", text: "生成任务详情" }),
      el("p", {
        class: "page-lede",
        text: "查看进度与日志，逐题审阅 AI 生成的题目。确认前题目不会出现在题库的默认列表中。",
      }),
    ]);
  }

  function renderFatal(error) {
    container.replaceChildren(
      heading(),
      notice("无法读取生成任务", describeError(error)),
      el("a", { class: "link-action", href: "/generations", "data-link": "" }, ["返回生成历史"]),
    );
  }

  function render() {
    container.replaceChildren(heading());
    if (feedback) {
      container.append(notice(feedback, feedbackDetail));
      feedback = null;
      feedbackDetail = null;
    }
    const task = detail;
    container.append(
      el("div", { class: "page-actions" }, [
        el("a", { class: "button button-ghost", href: "/generations", "data-link": "" }, ["返回生成历史"]),
        el("a", { class: "button button-ghost", href: "/generate", "data-link": "" }, ["再生成一批"]),
      ]),
    );
    container.append(renderSummary(task), renderLogs(), renderReview(task), renderResults());
    if (detail && ["pending", "running"].includes(detail.task_status || detail.status)) {
      timer = window.setTimeout(load, 6000);
    }
  }

  function renderSummary(task) {
    const counts = task.counts || {};
    const paramsData = task.params || {};
    const progress = Number(task.progress ?? 0);
    const sourceLabels = [];
    if (task.document_id) {
      sourceLabels.push(documents.get(task.document_id) || `资料 ${task.document_id}`);
    }
    for (const pointId of paramsData.knowledge_point_ids || []) {
      sourceLabels.push(points.get(pointId) || pointId);
    }
    return el("section", { class: "panel gen-summary" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: taskTypeLabel(task.task_type) }),
        el("div", { class: "chip-row" }, [
          taskStatusChip(task.task_status || task.status),
          statusChip(`模型：${task.model_name || "—"}`),
        ]),
      ]),
      el("div", { class: "summary-grid" }, [
        summaryStat("请求数量", paramsData.count ?? task.params?.count ?? "—"),
        summaryStat("已生成", counts.generated ?? task.result_count ?? 0),
        summaryStat("待审核", counts.pending_review ?? 0),
        summaryStat("已通过", counts.approved ?? 0),
        summaryStat("已驳回", counts.rejected ?? 0),
      ]),
      el("p", { class: "small-print", text: `服务商 / 模型：${task.provider_name || "—"} / ${task.model_name || "—"}` }),
      el("p", { class: "small-print", text: `来源：${sourceLabels.length ? sourceLabels.join("、") : "未记录"}` }),
      el("p", {
        class: "small-print",
        text: `题型：${(paramsData.question_types || []).map(questionTypeLabel).join("、") || "—"} · 难度：${difficultyLabel(paramsData.difficulty)} · 自动提取：${paramsData.auto_extract_knowledge ? "是" : "否"}`,
      }),
      el("p", { class: "small-print", text: `创建时间：${formatTime(task.created_at)}` }),
      el("div", { class: "progress-track", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100", "aria-valuenow": String(progress) }, [
        el("span", { class: "progress-fill", style: `width: ${Math.max(0, Math.min(100, progress))}%` }),
      ]),
      task.error_message ? el("p", { class: "error-text", text: task.error_message }) : null,
      task.result?.auto_extracted
        ? el("p", { class: "small-print", text: `自动提取并使用了 ${task.result.auto_extracted} 个知识点。` })
        : null,
    ]);
  }

  function summaryStat(label, value) {
    return el("div", { class: "summary-stat" }, [
      el("span", { class: "eyebrow", text: label }),
      el("strong", { text: String(value) }),
    ]);
  }

  function renderLogs() {
    if (!logs.length) {
      return null;
    }
    return el("details", { class: "panel log-panel" }, [
      el("summary", { text: `任务日志（${logs.length}）` }),
      el(
        "div",
        { class: "log-list" },
        logs.map((log) =>
          el("div", { class: "log-row" }, [
            el("span", { class: "small-print", text: formatTime(log.created_at) }),
            statusChip(log.level || "info", log.level === "error" ? "danger" : log.level === "warning" ? "warn" : "idle"),
            el("span", { text: log.message || "" }),
            log.details ? el("span", { class: "small-print log-data", text: jsonValue(log.details) }) : null,
          ]),
        ),
      ),
    ]);
  }

  function renderReview(task) {
    const filterSelect = el("select", { class: "input select-sm" });
    for (const [value, label] of REVIEW_FILTERS) {
      filterSelect.append(el("option", { value, text: label }));
    }
    filterSelect.value = reviewFilter;
    filterSelect.addEventListener("change", () => {
      reviewFilter = filterSelect.value;
      load();
    });
    const pendingCount = task.counts?.pending_review ?? 0;
    const reasonInput = el("input", {
      class: "input",
      type: "text",
      placeholder: "驳回原因（驳回时必填）",
      value: reason,
      maxlength: "500",
      "aria-label": "驳回原因",
    });
    reasonInput.addEventListener("input", () => {
      reason = reasonInput.value;
    });
    const actionButtons = [
      el("button", {
        class: "button button-primary",
        type: "button",
        disabled: busy || !pendingCount,
        on: { click: () => confirmAll() },
        text: `通过全部待审（${pendingCount}）`,
      }),
      el("button", {
        class: "button button-danger",
        type: "button",
        disabled: busy || !pendingCount,
        on: { click: () => rejectAll(reasonInput.value) },
        text: `驳回全部待审（${pendingCount}）`,
      }),
    ];
    return el("section", { class: "panel review-panel" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "审阅" }),
        el("span", { class: "eyebrow", text: "// REVIEW GATE" }),
      ]),
      el("div", { class: "review-toolbar" }, [
        el("label", { class: "field inline-field" }, [
          el("span", { text: "显示" }),
          filterSelect,
        ]),
        el("label", { class: "field inline-field grow" }, [
          el("span", { text: "驳回原因" }),
          reasonInput,
        ]),
        ...actionButtons,
      ]),
      el("p", { class: "small-print", text: "逐题通过/驳回可在下方卡片操作。驳回原因会写入题目记录；编辑请打开题目详情，编辑后仍保持待审。" }),
    ]);
  }

  function renderResults() {
    if (!detail) {
      return null;
    }
    if (!results.length) {
      const generating = ["pending", "running"].includes(detail.task_status || detail.status);
      return el("section", { class: "panel" }, [
        el("p", { class: "empty-panel", text: generating ? "题目正在生成，完成后会显示在这里。" : "当前筛选下没有题目。" }),
      ]);
    }
    return el(
      "div",
      { class: "review-list" },
      results.map((question) => renderQuestionCard(question)),
    );
  }

  function renderQuestionCard(question) {
    const options = Array.isArray(question.options) ? question.options : [];
    const answer = question.answer_json ?? question.reference_answer;
    const chips = [
      statusChip(questionTypeLabel(question.type)),
      statusChip(difficultyLabel(question.difficulty)),
      reviewStatusChip(question.review_status),
    ];
    if (question.ai_generated) {
      chips.push(statusChip("AI 生成", "background"));
    }
    const knowledgeNames = (question.knowledge_point_ids || [])
      .map((id) => points.get(id) || id)
      .join("、");
    const warnings = question.validation_warnings || [];
    const pending = question.review_status === "pending_review";
    const reasonInput = el("input", {
      class: "input",
      type: "text",
      placeholder: "本卡驳回原因",
      "aria-label": "本卡驳回原因",
    });
    return el("article", { class: "review-card" }, [
      el("header", { class: "review-card-head" }, [
        el("div", { class: "chip-row" }, chips),
        el("span", { class: "small-print", text: formatTime(question.created_at) }),
      ]),
      el("p", { class: "review-stem", text: question.stem || "（无题干）" }),
      options.length
        ? el("ul", { class: "review-options" }, options.map((option) => el("li", { text: `${option.key}. ${option.text}` })))
        : null,
      el("div", { class: "review-facts" }, [
        fact("答案", jsonValue(answer)),
        fact("解析", question.explanation || "—"),
        fact("知识点", knowledgeNames || "—"),
        fact("来源页码", (question.source_page_numbers || []).join("、") || "—"),
        fact("来源摘录", question.source_excerpt || "—"),
      ]),
      warnings.length
        ? el("ul", { class: "warning-list" }, warnings.map((warning) => el("li", { text: warning })))
        : null,
      el("div", { class: "review-card-actions" }, [
        el("a", { class: "button button-ghost button-sm", href: `/questions/${question.id}`, "data-link": "" }, ["编辑 / 查看"]),
        pending
          ? el("button", {
              class: "button button-primary button-sm",
              type: "button",
              disabled: busy,
              on: { click: () => confirmOne(question.id) },
              text: "通过",
            })
          : null,
        pending ? reasonInput : null,
        pending
          ? el("button", {
              class: "button button-danger button-sm",
              type: "button",
              disabled: busy,
              on: { click: () => rejectOne(question.id, reasonInput.value) },
              text: "驳回",
            })
          : null,
      ]),
    ]);
  }

  function fact(label, value) {
    return el("div", { class: "fact" }, [
      el("span", { class: "eyebrow", text: label }),
      el("span", { class: "fact-value", text: value }),
    ]);
  }

  async function confirmOne(questionId) {
    await review({ question_ids: [questionId] }, "confirm");
  }

  async function confirmAll() {
    await review({ confirm_all: true }, "confirm");
  }

  async function rejectOne(questionId, reasonText) {
    if (!String(reasonText || "").trim()) {
      feedback = "驳回原因不能为空";
      feedbackDetail = "请先在卡片或顶部输入原因。";
      render();
      return;
    }
    await review({ question_ids: [questionId], reason: String(reasonText).trim() }, "reject");
  }

  async function rejectAll(reasonText) {
    if (!String(reasonText || "").trim()) {
      feedback = "驳回原因不能为空";
      feedbackDetail = "请先在顶部输入原因。";
      render();
      return;
    }
    await review({ reject_all: true, reason: String(reasonText).trim() }, "reject");
  }

  async function review(body, action) {
    if (busy) {
      return;
    }
    busy = true;
    try {
      const endpoint =
        action === "confirm"
          ? `/ai/generation/${params.id}/confirm`
          : `/ai/generation/${params.id}/reject`;
      const data = await apiPost(endpoint, body);
      const skipped = data.skipped || [];
      feedback =
        action === "confirm"
          ? `已通过 ${data.approved ?? 0} 道题${skipped.length ? `，跳过 ${skipped.length} 道` : ""}`
          : `已驳回 ${data.rejected ?? 0} 道题${skipped.length ? `，跳过 ${skipped.length} 道` : ""}`;
      feedbackDetail = skipped.length
        ? skipped.map((item) => `${item.question_id}：${item.reason}`).join("；")
        : null;
      if (action === "reject") {
        reason = "";
      }
      await load();
    } catch (error) {
      feedback = action === "confirm" ? "审核通过失败" : "审核驳回失败";
      feedbackDetail = describeError(error);
      busy = false;
      render();
    }
  }

  async function load() {
    if (timer) {
      window.clearTimeout(timer);
      timer = null;
    }
    try {
      const query = reviewFilter
        ? `/ai/generation/${params.id}/results?review_status=${encodeURIComponent(reviewFilter)}&page_size=100`
        : `/ai/generation/${params.id}/results?page_size=100`;
      const task = await apiGet(`/ai/generation/${params.id}`);
      if (!active) {
        return;
      }
      const activeTask = ["pending", "running"].includes(
        task.task_status || task.status,
      );
      const needsMaps = !mapsLoaded;
      const needsResults = !activeTask;
      const [logData, documentData, pointData, resultData] = await Promise.all([
        apiGet(`/ai/tasks/${params.id}/logs?page_size=100`).catch(() => ({ items: [] })),
        needsMaps ? apiGet("/documents?page_size=200").catch(() => ({ items: [] })) : Promise.resolve(null),
        needsMaps ? apiGet("/knowledge-points?page_size=200").catch(() => ({ items: [] })) : Promise.resolve(null),
        needsResults ? apiGet(query) : Promise.resolve(null),
      ]);
      if (!active) {
        return;
      }
      detail = task;
      if (needsResults) {
        results = resultData.items || [];
      }
      logs = logData.items || [];
      if (needsMaps) {
        documents = new Map((documentData.items || []).map((item) => [item.id, item.title]));
        points = new Map((pointData.items || []).map((item) => [item.id, item.name]));
        mapsLoaded = true;
      }
      busy = false;
      render();
    } catch (error) {
      if (active) {
        if (detail) {
          feedback = "刷新任务失败";
          feedbackDetail = describeError(error);
          busy = false;
          render();
        } else {
          renderFatal(error);
        }
      }
    }
  }

  await load();
}
