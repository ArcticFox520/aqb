import { apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, statusChip } from "../document-ui.js";
import {
  answerPayload,
  createAnswerState,
  hasAnswer,
  renderAnswerInput,
  renderMathText,
} from "../answer-ui.js";
import { questionTypeLabel } from "../question-ui.js";

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function pageHeading(title) {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// EXAM ATTEMPT" }),
    el("h1", { class: "page-title", text: title || "考试进行中" }),
  ]);
}

export async function renderExamAttempt(container, params, route) {
  const paperId = params.id;
  const query = new URLSearchParams(window.location.search);
  const sessionId = query.get("session");
  let active = true;
  let loading = true;
  let busy = false;
  let feedback = "";
  let session = null;
  let record = null;
  let answers = new Map();
  let currentIndex = 0;
  let expired = false;
  let remainingMs = 0;
  let tick = null;
  let saveTimer = null;
  let saveStatus = "idle";

  route.registerCleanup(() => {
    active = false;
    if (tick) window.clearInterval(tick);
    if (saveTimer) window.clearTimeout(saveTimer);
  });

  async function load() {
    if (!sessionId) {
      loading = false;
      feedback = "缺少考试会话。请从试卷详情页开始考试。";
      render();
      return;
    }
    try {
      const [sessionData, recordData] = await Promise.all([
        apiGet(`/practice/sessions/${encodeURIComponent(sessionId)}`),
        apiGet(`/exams/${paperId}/records`),
      ]);
      if (!active) return;
      session = sessionData;
      record = (recordData.items || []).find(
        (item) => item.session_id === sessionId,
      );
      if (!record) {
        feedback = "找不到对应的考试记录。";
        loading = false;
        render();
        return;
      }
      answers = new Map(
        (session.questions || []).map((question) => [
          question.question_id,
          createAnswerState(question),
        ]),
      );
      remainingMs = Math.max(0, Number(record.deadline_at || 0) - Date.now());
      if (remainingMs <= 0) expired = true;
      loading = false;
      tick = window.setInterval(() => {
        if (!active || !record) return;
        remainingMs = Math.max(0, Number(record.deadline_at || 0) - Date.now());
        if (remainingMs <= 0 && !expired) {
          expired = true;
          window.clearTimeout(saveTimer);
          render();
        } else {
          const node = container.querySelector("#exam-countdown");
          if (node) node.textContent = countdownText();
        }
      }, 1000);
      render();
    } catch (error) {
      if (active) {
        loading = false;
        feedback = `读取考试失败：${describeError(error)}`;
        render();
      }
    }
  }

  function countdownText() {
    const total = Math.max(0, Math.floor(remainingMs / 1000));
    const minutes = Math.floor(total / 60);
    const seconds = total % 60;
    return `${String(minutes).padStart(2, "0")}:${String(seconds).padStart(2, "0")}`;
  }

  function currentQuestion() {
    return session?.questions?.[currentIndex] || null;
  }

  async function saveQuestion(question) {
    if (!question || busy || expired) return;
    const state = answers.get(question.question_id);
    if (!state) return;
    saveStatus = "saving";
    renderSaveStatus();
    try {
      const result = await apiPost(
        `/practice/sessions/${session.id}/answer`,
        {
          question_id: question.question_id,
          ...answerPayload(question, state),
        },
      );
      question.user = {
        ...(question.user || {}),
        answer_record_id: result.answer_record_id,
        status: result.status,
      };
      saveStatus = "saved";
    } catch (error) {
      saveStatus = "error";
      feedback = `保存草稿失败：${describeError(error)}`;
      render();
    } finally {
      renderSaveStatus();
    }
  }

  function scheduleSave(question) {
    saveStatus = "dirty";
    renderSaveStatus();
    if (saveTimer) window.clearTimeout(saveTimer);
    saveTimer = window.setTimeout(() => {
      if (active) void saveQuestion(question);
    }, 700);
  }

  function renderSaveStatus() {
    const node = container.querySelector("#exam-save-status");
    if (!node) return;
    node.textContent =
      saveStatus === "saving"
        ? "正在保存草稿…"
        : saveStatus === "saved"
          ? "草稿已保存"
          : saveStatus === "error"
            ? "保存失败"
            : saveStatus === "dirty"
              ? "有未保存的更改"
              : "";
  }

  async function submitExam(auto = false) {
    if (!record || busy) return;
    if (!auto && !window.confirm("确认提交试卷？提交后不能修改答案。")) return;
    if (saveTimer) {
      window.clearTimeout(saveTimer);
      saveTimer = null;
    }
    const current = currentQuestion();
    if (current && !expired) {
      await saveQuestion(current);
    }
    busy = true;
    try {
      await apiPost(`/exams/${paperId}/submit`, {
        exam_record_id: record.id,
        reason: "manual",
      });
      navigate(`/exams/${paperId}/result?record=${encodeURIComponent(record.id)}`);
    } catch (error) {
      const ids = error?.data?.question_ids;
      const detail = Array.isArray(ids) && ids.length
        ? `；请先确认 ${ids.length} 道客观题的结构化答案后再提交`
        : "";
      feedback = `提交试卷失败：${describeError(error)}${detail}`;
      busy = false;
      render();
    }
  }

  function renderQuestion() {
    const question = currentQuestion();
    if (!question) {
      return el("p", { class: "empty-panel", text: "这场考试没有题目。" });
    }
    const state = answers.get(question.question_id);
    const submitted = false;
    const card = el("section", { class: "panel question-card exam-question-card" }, [
      el("div", { class: "question-card-head" }, [
        el("span", { class: "question-number", text: `第 ${currentIndex + 1} / ${session.questions.length} 题` }),
        el("span", { class: "question-meta", text: `${questionTypeLabel(question.type)} · ${question.score ?? "—"} 分` }),
        hasAnswer(question, state)
          ? statusChip("已作答", "ok")
          : statusChip("未作答", "idle"),
      ]),
      renderMathText(question.stem, { tag: "h2", className: "question-title math-text" }),
      renderAnswerInput(question, state, {
        disabled: expired,
        onChange: () => scheduleSave(question),
      }),
    ]);
    const imageLink = question.user?.answer_record_id
      ? el(
          "a",
          {
            class: "button button-ghost button-sm",
            href: `/answers/${question.user.answer_record_id}/images`,
            "data-link": "",
          },
          ["图片作答 / 识别"],
        )
      : null;
    if (imageLink) {
      card.append(
        el("div", { class: "answer-tools" }, [
          imageLink,
          el("span", { class: "small-print", text: "先保存草稿，再进入图片面板；识别文本确认后才参与评分。" }),
        ]),
      );
    }
    return card;
  }

  function render() {
    if (!session) {
      container.replaceChildren(
        pageHeading(),
        feedback ? notice("考试提示", feedback) : null,
        el("a", { class: "link-action", href: `/exams/${paperId}`, "data-link": "" }, ["返回试卷"]),
      );
      return;
    }
    container.replaceChildren(
      pageHeading(session.title || "考试进行中"),
      feedback ? notice("考试提示", feedback) : null,
      el("div", { class: "session-topline" }, [
        el("a", { class: "link-action", href: `/exams/${paperId}`, "data-link": "" }, ["返回试卷详情"]),
        el("div", { class: "chip-row" }, [
          statusChip(record?.status === "in_progress" ? "考试进行中" : record?.status, record?.status === "in_progress" ? "active" : "background"),
          el("span", { id: "exam-countdown", class: "exam-countdown", text: countdownText() }),
        ]),
      ]),
      expired
        ? notice("已到截止时间", "不能再修改答案；请提交试卷，已保存的草稿将按提交处理；若已开启超时自动交卷，服务器也会处理。")
        : null,
      el("div", { class: "exam-layout" }, [
        renderQuestion(),
        el("aside", { class: "panel exam-navigator" }, [
          el("h3", { text: "题目导航" }),
          el(
            "div",
            { class: "exam-nav-grid" },
            session.questions.map((question, index) => {
              const state = answers.get(question.question_id);
              const answered = state ? hasAnswer(question, state) : false;
              return el("button", {
                class: `exam-nav-item${index === currentIndex ? " is-current" : ""}${answered ? " is-answered" : ""}`,
                type: "button",
                on: {
                  click: () => {
                    currentIndex = index;
                    render();
                  },
                },
                text: String(index + 1),
              });
            }),
          ),
          el("p", {
            class: "small-print",
            text: "提交前可以逐题修改草稿；提交后不能再修改答案。",
          }),
        ]),
      ]),
      el("div", { class: "session-actions exam-actions" }, [
        el("button", {
          class: "button button-ghost",
          type: "button",
          disabled: currentIndex <= 0 || busy,
          on: {
            click: () => {
              currentIndex = Math.max(0, currentIndex - 1);
              render();
            },
          },
          text: "上一题",
        }),
        el("span", { id: "exam-save-status", class: "save-indicator" }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          disabled: currentIndex >= session.questions.length - 1 || busy,
          on: {
            click: () => {
              currentIndex = Math.min(session.questions.length - 1, currentIndex + 1);
              render();
            },
          },
          text: "下一题",
        }),
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: busy,
          on: { click: () => submitExam(false) },
          text: "提交试卷",
        }),
      ]),
    );
    renderSaveStatus();
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取考试…" }),
  );
  await load();
}
