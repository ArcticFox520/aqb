import { apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { renderMathText } from "../answer-ui.js";
import { QUESTION_TYPES } from "../question-ui.js";

const STATUS_LABELS = {
  pending_confirmation: ["待确认", "warn"],
  confirmed: ["已确认", "ok"],
  rejected: ["已驳回", "warn"],
  superseded: ["已作废", "idle"],
};
const METHOD_LABELS = { ai: "AI 判分", rule: "规则判分" };
const TYPE_LABELS = Object.fromEntries(QUESTION_TYPES);
const ANSWER_STATUS = {
  draft: "草稿",
  submitted: "已提交",
  graded: "已评分",
  grading_failed: "判分失败",
};
const ANSWER_MODE = { text: "文字", image: "图片", mixed: "图文混合" };

function sectionTitle(title, eyebrow) {
  return el("div", { class: "section-title" }, [
    el("h2", { text: title }),
    el("span", { class: "eyebrow", text: eyebrow }),
  ]);
}

function formatValue(value) {
  if (value === true) {
    return "正确";
  }
  if (value === false) {
    return "错误";
  }
  if (Array.isArray(value)) {
    return value.join("；");
  }
  if (value === null || value === undefined || value === "") {
    return "—";
  }
  return typeof value === "object" ? JSON.stringify(value, null, 2) : String(value);
}

function attachmentUrl(answerId, attachment, variant) {
  return `/api/v1/answers/${answerId}/attachments/${attachment.id}/file?variant=${variant}`;
}

export async function renderGradingDetail(container, params, route) {
  let active = true;
  let detail = null;
  let loading = true;
  let feedback = "";
  let busy = false;
  let adjustOpen = false;
  let rejectOpen = false;
  let adjustScore = "";
  let adjustReason = "";
  let rejectReason = "";

  route.registerCleanup(() => {
    active = false;
  });

  container.replaceChildren(
    el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// GRADING DETAIL" }),
      el("h1", { class: "page-title", text: "AI 阅卷详情" }),
    ]),
    el("p", { class: "loading", text: "正在读取评分详情…" }),
  );

  function pageHeader() {
    const grading = detail?.grading;
    const entry = STATUS_LABELS[grading?.status] || ["评分", "idle"];
    return el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// GRADING DETAIL" }),
      el("div", { class: "session-title-row" }, [
        el("h1", { class: "page-title", text: "AI 阅卷详情" }),
        grading ? statusChip(entry[0], entry[1]) : null,
      ]),
      el("p", {
        class: "page-lede",
        text: "核对题目、作答、参考答案与评分点；确认后的成绩才会进入正式结果。",
      }),
    ]);
  }

  async function load() {
    loading = true;
    render();
    try {
      const data = await apiGet(`/grading/${params.id}`);
      if (!active) {
        return;
      }
      detail = data;
      loading = false;
      render();
    } catch (error) {
      if (!active) {
        return;
      }
      loading = false;
      feedback = `读取评分详情失败：${describeError(error)}`;
      render();
    }
  }

  async function runAction(action, successMessage) {
    if (busy) {
      return;
    }
    busy = true;
    try {
      await action();
      feedback = successMessage;
      await load();
    } catch (error) {
      feedback = `操作失败：${describeError(error)}`;
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  function confirmAction() {
    return runAction(
      () => apiPost(`/grading/${params.id}/confirm`),
      "评分已确认，已写入正式成绩。",
    );
  }

  function openAdjust() {
    const grading = detail.grading;
    adjustOpen = true;
    rejectOpen = false;
    adjustReason = "";
    adjustScore = String(
      grading.status === "confirmed" && grading.final_score !== null
        ? grading.final_score
        : grading.raw_score ?? "",
    );
    render();
  }

  function submitAdjust() {
    if (!adjustReason.trim()) {
      feedback = "改分原因不能为空。";
      render();
      return;
    }
    const score = Number(adjustScore);
    if (!Number.isFinite(score) || score < 0 || score > detail.grading.max_score) {
      feedback = "改分分数必须在 0 到满分之间。";
      render();
      return;
    }
    return runAction(
      () =>
        apiPost(`/grading/${params.id}/adjust`, {
          score,
          reason: adjustReason,
        }),
      "改分已保存，调整历史已记录。",
    );
  }

  function openReject() {
    rejectOpen = true;
    adjustOpen = false;
    rejectReason = "";
    render();
  }

  function submitReject() {
    if (!rejectReason.trim()) {
      feedback = "驳回原因不能为空。";
      render();
      return;
    }
    return runAction(
      () =>
        apiPost(`/grading/${params.id}/reject`, {
          reason: rejectReason,
        }),
      "评分已驳回，未计入正式成绩。",
    );
  }

  function regrade() {
    if (!window.confirm("重新判分会创建新的评分尝试，旧结果保留为历史。继续？")) {
      return;
    }
    return runAction(
      async () => {
        await apiPost(`/grading/${params.id}/regrade`);
      },
      "重新判分任务已创建；任务完成后请在阅卷队列查看新结果。",
    );
  }

  function renderQuestion() {
    const question = detail.question;
    return el("section", { class: "panel grading-detail-panel" }, [
      sectionTitle("题目", "// QUESTION"),
      el("div", { class: "grading-detail-meta" }, [
        el("span", { text: `${TYPE_LABELS[question.type] || question.type} · 满分 ${detail.grading.max_score ?? "—"}` }),
      ]),
      renderMathText(question.stem || "（无题干）", { tag: "p", className: "grading-detail-stem math-text" }),
      Array.isArray(question.options) && question.options.length
        ? el("div", { class: "grading-options" }, question.options.map((option) =>
            el("p", { class: "grading-option" }, [
              el("strong", { text: `${option.key}. ` }),
              renderMathText(option.text, { tag: "span", className: "math-text" }),
            ]),
          ))
        : null,
    ]);
  }

  function renderAnswer() {
    const answer = detail.answer;
    const attachments = detail.attachments || [];
    const children = [
      sectionTitle("作答", "// ANSWER"),
      el("p", { class: "small-print", text: `作答方式：${ANSWER_MODE[answer.answer_mode] || answer.answer_mode} · 状态：${ANSWER_STATUS[answer.status] || answer.status}` }),
    ];
    if (answer.answer_text) {
      children.push(
        el("div", { class: "grading-answer-block" }, [
          el("h4", { text: "用户答案文字" }),
          renderMathText(answer.answer_text, { className: "math-text" }),
        ]),
      );
    }
    if (answer.answer_json !== null && answer.answer_json !== undefined) {
      children.push(
        el("div", { class: "grading-answer-block" }, [
          el("h4", { text: "用户结构化答案" }),
          renderMathText(formatValue(answer.answer_json), { className: "math-text" }),
        ]),
      );
    }
    if (attachments.length) {
      children.push(
        el("div", { class: "grading-answer-block" }, [
          el("h4", { text: "用户答案图片" }),
          el("div", { class: "grading-thumbnails" }, attachments.map((attachment) =>
            el(
              "a",
              {
                class: "grading-thumbnail",
                href: attachmentUrl(answer.id, attachment, "original"),
                target: "_blank",
                rel: "noopener",
                title: "点击放大原图",
              },
              [
                el("img", {
                  src: attachmentUrl(
                    answer.id,
                    attachment,
                    attachment.processed_relative_path ? "processed" : "original",
                  ),
                  alt: attachment.original_filename || "答案图片",
                  loading: "lazy",
                }),
                el("span", { class: "small-print", text: attachment.original_filename || "图片" }),
              ],
            ),
          )),
        ]),
      );
    }
    if (!answer.answer_text && !attachments.length) {
      children.push(el("p", { class: "empty-panel", text: "没有可显示的作答内容。" }));
    }
    return el("section", { class: "panel grading-detail-panel" }, children);
  }

  function renderGrading() {
    const grading = detail.grading;
    const entry = STATUS_LABELS[grading.status] || [grading.status, "idle"];
    const children = [
      sectionTitle("评分", "// GRADING"),
      el("div", { class: "grading-score-strip" }, [
        el("div", { class: "grading-score-cell is-primary" }, [
          el("strong", { text: String(grading.final_score ?? grading.raw_score ?? "—") }),
          el("span", { text: grading.status === "confirmed" ? "正式分数" : "AI 原始分" }),
        ]),
        el("div", { class: "grading-score-cell" }, [
          el("strong", { text: String(grading.max_score ?? "—") }),
          el("span", { text: "满分" }),
        ]),
        el("div", { class: "grading-score-cell" }, [
          el("strong", { text: `${Math.round(Number(grading.confidence ?? 0) * 100)}%` }),
          el("span", { text: "置信度" }),
        ]),
        el("div", { class: "grading-score-cell" }, [
          el("strong", { text: grading.model_name || "—" }),
          el("span", { text: "模型" }),
        ]),
      ]),
      el("div", { class: "grading-detail-meta" }, [
        statusChip(entry[0], entry[1]),
        el("span", { text: `${METHOD_LABELS[grading.method] || grading.method} · 第 ${grading.attempt_no} 次评分` }),
        el("span", { text: `${grading.provider_name || "—"} / ${grading.model_name || "—"}` }),
        el("span", { text: formatTime(grading.created_at) }),
      ]),
      el("div", { class: "grading-answer-block" }, [
        el("h4", { text: "得分理由" }),
        el("p", { text: grading.reason || "—" }),
      ]),
      el("div", { class: "grading-answer-block" }, [
        el("h4", { text: "失分原因" }),
        el("p", { text: grading.loss_reason || "—" }),
      ]),
      el("div", { class: "grading-answer-block" }, [
        el("h4", { text: "改进建议" }),
        el("p", { text: grading.suggestions || "—" }),
      ]),
      el("div", { class: "grading-answer-block" }, [
        el("h4", { text: "参考答案" }),
        renderMathText(grading.reference_answer || detail.question.reference_answer || "—", { className: "math-text" }),
      ]),
      Array.isArray(grading.scoring_points) && grading.scoring_points.length
        ? el("div", { class: "grading-answer-block" }, [
            el("h4", { text: "评分点" }),
            el("ul", { class: "grading-points" }, grading.scoring_points.map((point) =>
              el("li", {}, [
                el("strong", { text: `${point.point ?? "评分点"} · ${point.score ?? "—"} 分` }),
                el("span", { text: point.reason || "" }),
              ]),
            )),
          ])
        : null,
      grading.status === "rejected" && grading.reject_reason
        ? el("p", { class: "small-print", text: `驳回原因：${grading.reject_reason}` })
        : null,
    ];
    return el("section", { class: "panel grading-detail-panel" }, children);
  }

  function renderAdjustmentHistory() {
    const rows = detail.adjustments || [];
    if (!rows.length) {
      return null;
    }
    return el("section", { class: "panel grading-detail-panel" }, [
      sectionTitle("调整历史", "// ADJUSTMENTS"),
      el("div", { class: "grading-adjustments" }, rows.map((item) =>
        el("div", { class: "grading-adjustment-row" }, [
          el("span", { class: "small-print", text: formatTime(item.adjusted_at) }),
          el("strong", { text: `修改前 ${item.before_score} → 修改后 ${item.after_score}` }),
          el("span", { text: item.reason }),
        ]),
      )),
    ]);
  }

  function renderAdjustForm() {
    if (!adjustOpen) {
      return null;
    }
    const grading = detail.grading;
    const before =
      grading.status === "confirmed" && grading.final_score !== null
        ? grading.final_score
        : grading.raw_score;
    const scoreInput = el("input", {
      class: "input",
      type: "number",
      step: "0.5",
      min: "0",
      max: String(grading.max_score),
      value: String(adjustScore),
      "aria-label": "改分分数",
    });
    scoreInput.addEventListener("input", () => {
      adjustScore = scoreInput.value;
    });
    const reasonInput = el("textarea", {
      class: "input answer-textarea",
      rows: 2,
      placeholder: "改分原因（必填）",
      "aria-label": "改分原因",
    });
    reasonInput.value = adjustReason;
    reasonInput.addEventListener("input", () => {
      adjustReason = reasonInput.value;
    });
    return el("div", { class: "grading-action-form" }, [
      el("h4", { text: "人工改分" }),
      el("p", { class: "small-print", text: `修改前 ${before ?? "—"} / ${grading.max_score ?? "—"}；改分后必须填写原因，并写入调整历史。` }),
      el("div", { class: "grading-form-row" }, [
        el("label", { class: "field" }, [el("span", { text: "改分后分数" }), scoreInput]),
        el("label", { class: "field grading-form-grow" }, [el("span", { text: "改分原因" }), reasonInput]),
      ]),
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: busy,
          on: { click: submitAdjust },
          text: "保存改分",
        }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          on: { click: () => { adjustOpen = false; render(); } },
          text: "取消",
        }),
      ]),
    ]);
  }

  function renderRejectForm() {
    if (!rejectOpen) {
      return null;
    }
    const reasonInput = el("textarea", {
      class: "input answer-textarea",
      rows: 2,
      placeholder: "驳回原因（必填）",
      "aria-label": "驳回原因",
    });
    reasonInput.value = rejectReason;
    reasonInput.addEventListener("input", () => {
      rejectReason = reasonInput.value;
    });
    return el("div", { class: "grading-action-form" }, [
      el("h4", { text: "驳回评分" }),
      el("p", { class: "small-print", text: "驳回后不计入正式成绩；仍可人工改分或重新判分。" }),
      el("label", { class: "field" }, [el("span", { text: "驳回原因" }), reasonInput]),
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: busy,
          on: { click: submitReject },
          text: "确认驳回",
        }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          on: { click: () => { rejectOpen = false; render(); } },
          text: "取消",
        }),
      ]),
    ]);
  }

  function renderActions() {
    const grading = detail.grading;
    if (!grading.is_current) {
      return el("section", { class: "panel grading-action-panel" }, [
        el("h3", { text: "历史评分" }),
        el("p", {
          class: "small-print",
          text: "这不是当前评分结果，不能确认、改分、驳回或重新判分；请查看当前结果。",
        }),
      ]);
    }
    const pending = grading.status === "pending_confirmation";
    const rejected = grading.status === "rejected";
    const confirmed = grading.status === "confirmed";
    const buttons = [];
    if (pending) {
      buttons.push(el("button", {
        class: "button button-primary",
        type: "button",
        disabled: busy,
        on: { click: confirmAction },
        text: "确认评分",
      }));
    }
    if (grading.status !== "superseded") {
      buttons.push(el("button", {
        class: "button button-ghost",
        type: "button",
        disabled: busy,
        on: { click: openAdjust },
        text: "改分",
      }));
    }
    if (pending) {
      buttons.push(el("button", {
        class: "button button-ghost",
        type: "button",
        disabled: busy,
        on: { click: openReject },
        text: "驳回",
      }));
    }
    if (pending || rejected) {
      buttons.push(el("button", {
        class: "button button-ghost",
        type: "button",
        disabled: busy,
        on: { click: regrade },
        text: "重新判分",
      }));
    }
    return el("section", { class: "panel grading-action-panel" }, [
      el("h3", { text: confirmed ? "已确认成绩" : "评分操作" }),
      confirmed
        ? el("p", { class: "small-print", text: "已确认结果不提供重新判分或驳回；如需修改只能人工改分。" })
        : el("p", { class: "small-print", text: "确认后进入正式成绩；驳回不进入正式成绩；改分必须填写原因。" }),
      el("div", { class: "button-row" }, buttons),
      renderAdjustForm(),
      renderRejectForm(),
    ]);
  }

  function renderLinked() {
    const linked = detail.linked;
    if (!linked) return null;
    const parts = [];
    if (linked.wrong_questions) {
      const wrong = linked.wrong_questions;
      parts.push(
        `错题：已记录 ${wrong.wrong_count} 次${wrong.mastered ? "（已掌握）" : ""}`,
      );
    }
    if (linked.review_records) {
      const review = linked.review_records;
      parts.push(
        `复习：${review.status}，下次 ${formatTime(review.due_at)}，掌握度 ${review.mastery_level}/5`,
      );
    }
    if (linked.statistics?.dates?.length) {
      parts.push(`统计：已刷新 ${linked.statistics.dates.join("、")}`);
    }
    if (linked.exam_record) {
      parts.push(
        `考试：${linked.exam_record.status}，正式分 ${linked.exam_record.confirmed_score ?? "—"}`,
      );
    }
    if (!parts.length) {
      return el("section", { class: "panel grading-linked-panel" }, [
        el("h3", { text: "学习数据联动" }),
        el("p", { class: "small-print", text: "本次评分尚未产生错题、复习、统计或考试联动。" }),
      ]);
    }
    return el("section", { class: "panel grading-linked-panel" }, [
      el("h3", { text: "学习数据联动" }),
      el(
        "ul",
        { class: "grading-linked-list" },
        parts.map((text) => el("li", { text })),
      ),
    ]);
  }

  function render() {
    container.replaceChildren(pageHeader());
    if (feedback) {
      container.append(notice("阅卷提示", feedback));
    }
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取评分详情…" }));
      return;
    }
    if (!detail) {
      return;
    }
    const grading = detail.grading;
    const answer = detail.answer;
    container.append(
      el("div", { class: "grading-detail-page" }, [
        el("div", { class: "session-topline" }, [
          el("div", { class: "button-row" }, [
            el("a", { class: "link-action", href: "/grading", "data-link": "" }, ["返回阅卷队列"]),
            el("a", {
              class: "link-action",
              href: `/practice/sessions/${answer.session_id}`,
              "data-link": "",
            }, ["查看作答会话"]),
          ]),
          el("span", { class: "small-print", text: `评分记录 ${grading.id.slice(0, 8)}` }),
        ]),
        renderQuestion(),
        renderAnswer(),
        renderGrading(),
        renderAdjustmentHistory(),
        renderActions(),
        renderLinked(),
      ]),
    );
  }

  await load();
}
