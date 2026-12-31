import { apiGet } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { renderMathText } from "../answer-ui.js";
import { questionTypeLabel } from "../question-ui.js";

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// EXAM RESULT" }),
    el("h1", { class: "page-title", text: "考试结果" }),
    el("p", {
      class: "page-lede",
      text: "只有全部当前评分都已确认时才是正式成绩；待确认和已驳回不计入正式成绩。",
    }),
  ]);
}

export async function renderExamResult(container, params, route) {
  const paperId = params.id;
  const query = new URLSearchParams(window.location.search);
  const recordId = query.get("record");
  let active = true;
  let loading = true;
  let feedback = "";
  let result = null;

  route.registerCleanup(() => {
    active = false;
  });

  async function load() {
    loading = true;
    render();
    try {
      const suffix = recordId ? `&exam_record_id=${encodeURIComponent(recordId)}` : "";
      const data = await apiGet(`/exams/${paperId}/result?${suffix.slice(1)}`);
      if (!active) return;
      result = data;
    } catch (error) {
      if (active) feedback = `读取考试结果失败：${describeError(error)}`;
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  function renderAnswer(question) {
    const answer = question.user?.answer;
    if (!answer) {
      return el("p", { class: "small-print", text: "未作答。" });
    }
    const parts = [];
    if (answer.answer_text) parts.push(answer.answer_text);
    if (answer.answer_json !== null && answer.answer_json !== undefined) {
      parts.push(
        typeof answer.answer_json === "string"
          ? answer.answer_json
          : JSON.stringify(answer.answer_json),
      );
    }
    if (answer.attachments?.length) {
      parts.push(`图片 ${answer.attachments.length} 张`);
    }
    return el("p", { class: "small-print", text: parts.join(" / ") || "未作答。" });
  }

  function renderQuestion(question) {
    const grading = question.current_grading;
    const pending = grading?.status === "pending_confirmation";
    const confirmed = grading?.status === "confirmed";
    const rejected = grading?.status === "rejected";
    return el("article", { class: "learning-card panel exam-result-question" }, [
      el("div", { class: "learning-card-head" }, [
        el("div", { class: "chip-row" }, [
          statusChip(`第 ${question.order_no} 题`, "background"),
          statusChip(questionTypeLabel(question.type)),
          statusChip(`${question.score} 分`, "background"),
          grading
            ? statusChip(
                confirmed
                  ? "已确认"
                  : pending
                    ? "待确认"
                    : rejected
                      ? "已驳回"
                      : "历史评分",
                confirmed ? "ok" : pending ? "warn" : "idle",
              )
            : statusChip("无评分", "idle"),
        ]),
        grading
          ? el("span", {
              class: "small-print",
              text: `${grading.final_score ?? "—"} / ${grading.max_score ?? "—"}`,
            })
          : null,
      ]),
      renderMathText(question.stem, { tag: "h3", className: "learning-card-title math-text" }),
      renderAnswer(question),
      question.reference_answer || question.answer_json
        ? el("p", {
            class: "small-print",
            text: `参考答案：${question.reference_answer || JSON.stringify(question.answer_json)}`,
          })
        : null,
      grading?.status === "pending_confirmation"
        ? el(
            "a",
            {
              class: "button button-primary button-sm",
              href: `/grading/${grading.id}`,
              "data-link": "",
            },
            ["前往阅卷确认"],
          )
        : null,
    ]);
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("考试结果提示", feedback));
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取考试结果…" }));
      return;
    }
    if (!result) {
      container.append(
        el("a", { class: "link-action", href: `/exams/${paperId}`, "data-link": "" }, ["返回试卷"]),
      );
      return;
    }
    const formal = Boolean(result.formal);
    container.append(
      el("section", { class: `panel exam-result-summary${formal ? " is-formal" : ""}` }, [
        el("div", { class: "chip-row" }, [
          statusChip(formal ? "正式成绩" : "待确认 / 非正式", formal ? "ok" : "warn"),
          statusChip(result.status, "background"),
        ]),
        el("div", { class: "learning-stat-grid" }, [
          el("div", { class: "learning-stat" }, [
            el("span", { class: "small-print", text: "正式得分" }),
            el("strong", { class: "learning-stat-value", text: String(result.confirmed_score ?? "—") }),
          ]),
          el("div", { class: "learning-stat" }, [
            el("span", { class: "small-print", text: "原始分" }),
            el("strong", { class: "learning-stat-value", text: String(result.raw_score ?? "—") }),
          ]),
          el("div", { class: "learning-stat" }, [
            el("span", { class: "small-print", text: "满分" }),
            el("strong", { class: "learning-stat-value", text: String(result.max_score ?? "—") }),
          ]),
        ]),
        el("p", {
          class: "small-print",
          text: `提交时间 ${formatTime(result.submitted_at)} · 用时 ${Math.round((result.duration_ms || 0) / 1000)} 秒 · 提交方式 ${result.submit_reason || "—"}`,
        }),
        formal
          ? el("p", { class: "small-print", text: "全部当前评分已确认，这是正式考试成绩。" })
          : el("p", { class: "small-print", text: "存在待确认或未评分题目，正式成绩尚未确定；确认后才进入考试统计。" }),
        el("div", { class: "button-row" }, [
          el("a", { class: "link-action", href: `/exams/${paperId}`, "data-link": "" }, ["返回试卷详情"]),
          el("a", { class: "link-action", href: "/grading", "data-link": "" }, ["前往阅卷确认"]),
        ]),
      ]),
    );
    container.append(
      el("div", { class: "learning-list" }, (result.questions || []).map(renderQuestion)),
    );
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取考试结果…" }),
  );
  await load();
}
