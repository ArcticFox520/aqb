import { apiDelete, apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, statusChip } from "../document-ui.js";
import { questionTypeLabel } from "../question-ui.js";
import {
  answerPayload,
  answerStatusFor,
  createAnswerState,
  hasAnswer,
  renderAnswerInput,
  renderMathText,
  renderQuestionResult,
} from "../answer-ui.js";

const MODE_LABELS = {
  sequential: "顺序练习",
  random: "随机练习",
  knowledge: "知识点练习",
  difficulty: "难度练习",
  type: "题型练习",
  wrong: "错题练习",
  favorite: "收藏练习",
  custom: "自定义练习",
  paper: "试卷练习",
};
const SESSION_STATUS = {
  in_progress: ["进行中", "active"],
  paused: ["已暂停", "background"],
  finished: ["已结束", "ok"],
  cancelled: ["已取消", "idle"],
};
const NAV_LABELS = {
  unanswered: "未答",
  draft: "草稿",
  submitted: "待确认",
  pending: "待确认",
  correct: "正确",
  wrong: "错误",
  rejected: "已驳回",
  grading_failed: "判分失败",
};

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function formatDuration(ms) {
  const total = Math.max(0, Math.floor(Number(ms || 0) / 1000));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  return `${minutes} 分 ${String(seconds).padStart(2, "0")} 秒`;
}

function clampIndex(value, total) {
  if (!total) {
    return 0;
  }
  return Math.min(total - 1, Math.max(0, Number(value) || 0));
}

export async function renderPracticeSession(container, params, route) {
  let active = true;
  let session = null;
  let currentIndex = 0;
  let answers = new Map();
  let questionStarted = new Map();
  let loadedAt = Date.now();
  let threshold = 0.6;
  let loading = true;
  let feedback = "";
  let saving = null;
  let dirty = false;
  let saveStatus = "idle";
  let saveTimer = null;
  let actionBusy = false;
  let favorites = new Map();
  let tickTimer = null;

  route.registerCleanup(() => {
    active = false;
    if (saveTimer) {
      window.clearTimeout(saveTimer);
      saveTimer = null;
    }
    if (tickTimer) {
      window.clearInterval(tickTimer);
      tickTimer = null;
    }
    if (dirty && session?.status === "in_progress") {
      void saveCurrentAnswer();
    }
  });

  container.replaceChildren(
    el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// PRACTICE SESSION" }),
      el("h1", { class: "page-title", text: "答题" }),
    ]),
    el("p", { class: "loading", text: "正在读取答题页…" }),
  );

  function pageHeader() {
    const status = session
      ? SESSION_STATUS[session.status] || [session.status, "idle"]
      : null;
    const title = session?.title || MODE_LABELS[session?.mode] || "练习会话";
    return el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// PRACTICE SESSION" }),
      el("div", { class: "session-title-row" }, [
        el("h1", { class: "page-title", text: title }),
        status ? statusChip(status[0], status[1]) : null,
      ]),
      el("p", {
        class: "page-lede",
        text: session
          ? `${MODE_LABELS[session.mode] || session.mode} · ${session.question_count} 题 · 以真实作答状态为准`
          : "正在读取会话。",
      }),
    ]);
  }

  function currentQuestion() {
    return session?.questions?.[currentIndex] || null;
  }

  function syncFromSession(data, { keepIndex = false } = {}) {
    session = data;
    const total = session.questions?.length || 0;
    currentIndex = keepIndex
      ? clampIndex(currentIndex, total)
      : clampIndex(session.current_index, total);
    answers = new Map(
      (session.questions || []).map((question) => [
        question.question_id,
        createAnswerState(question),
      ]),
    );
    questionStarted = new Map(
      (session.questions || []).map((question) => [question.question_id, Date.now()]),
    );
    loadedAt = Date.now();
  }

  async function readThreshold() {
    try {
      const data = await apiGet("/settings");
      const item = (data.items || []).find(
        (entry) => entry.key === "stats.subjective_correct_ratio",
      );
      const value = Number(item?.value);
      if (Number.isFinite(value) && value > 0 && value <= 1) {
        threshold = value;
      }
    } catch (error) {
      threshold = 0.6;
    }
  }

  function setSaveIndicator() {
    const node = container.querySelector("#draft-save-status");
    if (!node) {
      return;
    }
    const labels = {
      idle: "草稿未改动",
      saving: "保存中…",
      saved: "已保存",
      error: "保存失败",
    };
    node.textContent = labels[saveStatus] || labels.idle;
    node.className = `save-indicator save-${saveStatus}`;
    node.title = saveStatus === "error" ? feedback : "";
  }

  function refreshTimer() {
    const node = container.querySelector("#session-elapsed");
    if (!node || !session) {
      return;
    }
    const live =
      session.status === "in_progress" ? Math.max(0, Date.now() - loadedAt) : 0;
    node.textContent = formatDuration((session.active_duration_ms || 0) + live);
  }

  function startTimer() {
    if (tickTimer) {
      window.clearInterval(tickTimer);
      tickTimer = null;
    }
    if (!session || session.status !== "in_progress") {
      return;
    }
    tickTimer = window.setInterval(refreshTimer, 1000);
  }

  function statusFor(question) {
    return answerStatusFor(question, threshold);
  }

  function answeredCount() {
    return (session?.questions || []).filter((question) => Boolean(question.user?.answer_record_id))
      .length;
  }

  function submittedCount() {
    return (session?.questions || []).filter(
      (question) => question.user?.status && question.user.status !== "draft",
    ).length;
  }

  function confirmedCount() {
    return (session?.questions || []).filter(
      (question) => question.reveal?.grading?.status === "confirmed",
    ).length;
  }

  function pendingCount() {
    return (session?.questions || []).filter((question) => {
      const status = statusFor(question);
      return status === "pending" || status === "submitted";
    }).length;
  }

  function buildProgress() {
    const total = session?.question_count || session?.questions?.length || 0;
    const answered = answeredCount();
    const submitted = submittedCount();
    const confirmed = confirmedCount();
    const pending = pendingCount();
    const ratio = total ? Math.round((answered / total) * 100) : 0;
    return el("section", { class: "session-progress" }, [
      el("div", { class: "session-progress-head" }, [
        el("strong", { text: `进度 ${answered} / ${total}` }),
        el("span", { class: "small-print", text: `已提交 ${submitted} · 已确认 ${confirmed} · 待确认 ${pending}` }),
      ]),
      el("div", { class: "progress-track", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": String(total), "aria-valuenow": String(answered), "aria-label": "作答进度" }, [
        el("span", { class: "progress-fill", style: `width: ${ratio}%` }),
      ]),
      el("div", { class: "session-meta-row" }, [
        el("span", { class: "small-print" }, ["活动时长 "]),
        el("strong", { id: "session-elapsed", text: formatDuration(0) }),
        el("span", { class: "small-print", text: " · 以页面打开后的真实活动时间累计" }),
      ]),
    ]);
  }

  function buildNavigator() {
    const buttons = (session?.questions || []).map((question) => {
      const status = statusFor(question);
      const isCurrent = question.index === currentIndex;
      return el("button", {
        class: `session-nav-button nav-${status}${isCurrent ? " is-current" : ""}`,
        type: "button",
        dataset: { questionId: question.question_id },
        "aria-current": isCurrent ? "step" : null,
        "aria-label": `第 ${question.index + 1} 题，${NAV_LABELS[status] || status}`,
        title: `${NAV_LABELS[status] || status}${question.user?.answer_text ? ` · ${question.user.answer_text}` : ""}`,
        on: {
          click: () => switchTo(question.index),
        },
        text: String(question.index + 1),
      });
    });
    return el("div", { class: "session-nav-grid" }, buttons);
  }

  function refreshChrome() {
    const progress = container.querySelector("#session-progress-panel");
    if (progress) {
      progress.replaceChildren(buildProgress());
    }
    const navigator = container.querySelector("#session-navigator");
    if (navigator) {
      navigator.replaceChildren(buildNavigator());
    }
    const question = currentQuestion();
    const state = question ? answers.get(question.question_id) : null;
    const submitted = Boolean(
      question?.user?.status && question.user.status !== "draft",
    );
    const submitButton = container.querySelector("#practice-submit-button");
    if (submitButton) {
      submitButton.disabled =
        actionBusy ||
        session.status !== "in_progress" ||
        !question ||
        !state ||
        !hasAnswer(question, state) ||
        submitted;
    }
    const saveButton = container.querySelector("#practice-save-button");
    if (saveButton) {
      saveButton.disabled =
        actionBusy ||
        session.status !== "in_progress" ||
        !shouldSave() ||
        submitted;
    }
    setSaveIndicator();
    refreshTimer();
  }

  function shouldSave() {
    const question = currentQuestion();
    const state = answers.get(question?.question_id);
    return Boolean(question && state && hasAnswer(question, state));
  }

  async function saveCurrentAnswer({ force = false } = {}) {
    if (!session || session.status !== "in_progress") {
      return;
    }
    if (saving) {
      await saving;
    }
    const question = currentQuestion();
    const state = answers.get(question?.question_id);
    if (!question || !state) {
      return;
    }
    const alreadySubmitted = question.user?.status && question.user.status !== "draft";
    if (!force && alreadySubmitted) {
      return;
    }
    if (!hasAnswer(question, state)) {
      return;
    }
    const payload = answerPayload(question, state, state.answer_mode);
    const elapsed = Math.max(0, Date.now() - (questionStarted.get(question.question_id) || Date.now()));
    dirty = false;
    saveStatus = "saving";
    setSaveIndicator();
    saving = (async () => {
      try {
        const data = await apiPost(
          `/practice/sessions/${session.id}/answer`,
          {
            question_id: question.question_id,
            ...payload,
            time_spent_ms: elapsed,
          },
        );
        question.user = {
          ...(question.user || {}),
          answer_record_id: data.answer_record_id,
          status: "draft",
          answer_mode: state.answer_mode,
          answer_text: state.answer_text || null,
          answer_json: state.answer_json,
          attachments: state.attachments || [],
        };
        saveStatus = dirty ? "saving" : "saved";
      } catch (error) {
        saveStatus = "error";
        dirty = true;
        feedback = `草稿保存失败：${describeError(error)}`;
      }
    })();
    await saving;
    saving = null;
    setSaveIndicator();
    refreshChrome();
  }

  async function flushSave() {
    if (saveTimer) {
      window.clearTimeout(saveTimer);
      saveTimer = null;
    }
    if (saving) {
      await saving;
    }
    if (dirty && shouldSave()) {
      await saveCurrentAnswer();
    }
  }

  function scheduleSave() {
    if (!session || session.status !== "in_progress") {
      return;
    }
    dirty = true;
    saveStatus = "saving";
    setSaveIndicator();
    if (saveTimer) {
      window.clearTimeout(saveTimer);
    }
    saveTimer = window.setTimeout(() => {
      saveTimer = null;
      void saveCurrentAnswer();
    }, 700);
  }

  async function switchTo(index) {
    if (index === currentIndex || actionBusy) {
      return;
    }
    await flushSave();
    currentIndex = clampIndex(index, session.questions.length);
    questionStarted.set(currentQuestion()?.question_id, Date.now());
    render();
  }

  async function refreshSession({ keepIndex = true } = {}) {
    const data = await apiGet(`/practice/sessions/${params.id}`);
    syncFromSession(data, { keepIndex });
    saveStatus = "idle";
    dirty = false;
    startTimer();
  }

  async function submitCurrent() {
    if (actionBusy) {
      return;
    }
    const question = currentQuestion();
    if (!question) {
      return;
    }
    actionBusy = true;
    try {
      await flushSave();
      if (!question.user?.answer_record_id) {
        feedback = "请先填写答案，再提交本题。";
        return;
      }
      const result = await apiPost(
        `/practice/sessions/${session.id}/submit`,
        { question_ids: [question.question_id] },
      );
      const item = result.results?.[0];
      feedback = item?.task_id
        ? "已提交，AI 评分待确认；确认前不计入正式成绩。"
        : "本题已提交。";
      await refreshSession();
    } catch (error) {
      feedback = `提交失败：${describeError(error)}`;
    } finally {
      actionBusy = false;
      if (active) {
        render();
      }
    }
  }

  async function reanswer() {
    if (actionBusy) {
      return;
    }
    const question = currentQuestion();
    const state = answers.get(question?.question_id);
    if (!question || !state) {
      return;
    }
    actionBusy = true;
    try {
      await flushSave();
      await apiPost(`/practice/sessions/${session.id}/answer`, {
        question_id: question.question_id,
        ...answerPayload(question, state, state.answer_mode),
        time_spent_ms: 0,
      });
      feedback = "已创建新的作答尝试，旧历史仍然保留。";
      await refreshSession();
    } catch (error) {
      feedback = `重新作答失败：${describeError(error)}`;
    } finally {
      actionBusy = false;
      if (active) {
        render();
      }
    }
  }

  async function prepareImageAnswer() {
    if (actionBusy) {
      return;
    }
    const question = currentQuestion();
    const state = answers.get(question?.question_id);
    if (!question || !state) {
      return;
    }
    actionBusy = true;
    let navigated = false;
    try {
      await flushSave();
      const result = await apiPost(`/practice/sessions/${session.id}/answer`, {
        question_id: question.question_id,
        answer_mode: "image",
        answer_text: state.answer_text || null,
        answer_json: state.answer_json ?? null,
        time_spent_ms: 0,
      });
      navigate(`/answers/${result.answer_record_id}/images`);
      navigated = true;
    } catch (error) {
      feedback = `无法进入图片作答：${describeError(error)}`;
    } finally {
      actionBusy = false;
      if (active && !navigated) {
        render();
      }
    }
  }

  async function pause() {
    if (actionBusy) {
      return;
    }
    actionBusy = true;
    try {
      await flushSave();
      const data = await apiPost(`/practice/sessions/${session.id}/pause`);
      syncFromSession(data, { keepIndex: true });
      feedback = "练习已暂停，可随时恢复。";
      startTimer();
    } catch (error) {
      feedback = `暂停失败：${describeError(error)}`;
    } finally {
      actionBusy = false;
      if (active) {
        render();
      }
    }
  }

  async function resume() {
    if (actionBusy) {
      return;
    }
    actionBusy = true;
    try {
      const data = await apiPost(`/practice/sessions/${session.id}/resume`);
      syncFromSession(data, { keepIndex: true });
      feedback = "练习已恢复。";
      startTimer();
    } catch (error) {
      feedback = `恢复失败：${describeError(error)}`;
    } finally {
      actionBusy = false;
      if (active) {
        render();
      }
    }
  }

  async function finish() {
    if (actionBusy) {
      return;
    }
    if (
      !window.confirm(
        "结束本次练习？存在未提交草稿时会自动提交；AI 待确认成绩不计入正式成绩。",
      )
    ) {
      return;
    }
    actionBusy = true;
    try {
      await flushSave();
      const data = await apiPost(`/practice/sessions/${session.id}/finish`, {
        auto_submit: true,
      });
      syncFromSession(data, { keepIndex: true });
      saveStatus = "idle";
      dirty = false;
      feedback = "练习已结束。";
      startTimer();
    } catch (error) {
      feedback = `结束练习失败：${describeError(error)}`;
    } finally {
      actionBusy = false;
      if (active) {
        render();
      }
    }
  }

  async function triggerGrade(question) {
    const answerId = question?.user?.answer_record_id;
    if (!answerId || actionBusy) {
      return;
    }
    actionBusy = true;
    try {
      await apiPost(`/answers/${answerId}/grade`, {});
      feedback = "判分任务已创建；完成后前往阅卷确认。";
      await refreshSession();
    } catch (error) {
      feedback = `重新判分失败：${describeError(error)}`;
    } finally {
      actionBusy = false;
      if (active) {
        render();
      }
    }
  }

  function renderGradeTrigger(question) {
    const recordId = question?.user?.answer_record_id;
    if (!recordId || question?.reveal?.grading) {
      return null;
    }
    const status = question.user?.status;
    if (!["submitted", "grading_failed"].includes(status)) {
      return null;
    }
    return el("div", { class: "answer-tools" }, [
      el("button", {
        class: "button button-primary",
        type: "button",
        disabled: actionBusy,
        on: { click: () => triggerGrade(question) },
        text: status === "grading_failed" ? "重新触发 AI 判分" : "触发 AI 判分",
      }),
      el("span", {
        class: "small-print",
      }, [
        "需要已绑定对应 AI 用途模型；未绑定时请先前往 ",
        el("a", { class: "link-action", href: "/ai", "data-link": "" }, ["AI 模型配置"]),
        "。",
      ]),
    ]);
  }

  function renderImageEntry(question) {
    const recordId = question.user?.answer_record_id;
    if (recordId) {
      return el(
        "a",
        {
          class: "button button-ghost button-sm",
          href: `/answers/${recordId}/images`,
          "data-link": "",
        },
        ["图片作答 / 识别"],
      );
    }
    return el("button", {
      class: "button button-ghost button-sm",
      type: "button",
      disabled: session.status !== "in_progress",
      on: { click: prepareImageAnswer },
      text: "切换到图片作答",
    });
  }

  async function toggleFavorite(question) {
    if (actionBusy) return;
    const questionId = question?.question_id;
    if (!questionId) return;
    actionBusy = true;
    try {
      const existing = favorites.get(questionId);
      if (existing) {
        await apiDelete(`/favorites/${existing.id}`);
        favorites.delete(questionId);
        feedback = "已取消收藏。";
      } else {
        const created = await apiPost("/favorites", { question_id: questionId });
        favorites.set(questionId, created);
        feedback = "已加入收藏夹。";
      }
      render();
    } catch (error) {
      feedback = `收藏操作失败：${describeError(error)}`;
      render();
    } finally {
      actionBusy = false;
    }
  }

  function renderFavoriteButton(question) {
    const existing = favorites.get(question.question_id);
    return el("button", {
      class: "button button-ghost button-sm",
      type: "button",
      disabled: actionBusy,
      on: { click: () => toggleFavorite(question) },
      text: existing ? "取消收藏" : "收藏",
    });
  }

  function renderQuestionCard() {
    const question = currentQuestion();
    if (!question) {
      return el("p", { class: "empty-panel", text: "这个会话没有题目。" });
    }
    const state = answers.get(question.question_id);
    const status = statusFor(question);
    const submitted = Boolean(question.user?.status && question.user.status !== "draft");
    const editable = session.status === "in_progress" && !submitted;
    const card = el("section", { class: "panel question-card" }, [
      el("div", { class: "question-card-head" }, [
        el("span", { class: "question-number", text: `第 ${question.index + 1} / ${session.questions.length} 题` }),
        el("span", { class: "question-meta", text: `${questionTypeLabel(question.type)} · ${question.score ?? "—"} 分` }),
        statusChip(NAV_LABELS[status] || status, status === "correct" ? "ok" : status === "pending" || status === "submitted" ? "warn" : "idle"),
      ]),
      renderMathText(question.stem, { tag: "h2", className: "question-title math-text" }),
    ]);
    if (submitted && question.user?.answer_record_id) {
      card.append(
        el("p", { class: "question-submitted-note" }, [
          "本题已提交，输入已锁定；如需修改请重新作答。",
        ]),
      );
    } else if (session.status === "paused") {
      card.append(el("p", { class: "question-submitted-note", text: "会话已暂停，恢复后可继续作答。" }));
    }
    if (state) {
      card.append(
        renderAnswerInput(question, state, {
          disabled: !editable,
          onChange: () => {
            scheduleSave();
            refreshChrome();
          },
        }),
      );
      if (question.user?.attachments?.length) {
        card.append(
          el("p", {
            class: "small-print",
            text: `已有 ${question.user.attachments.length} 张图片附件；图片与识别确认在图片面板中管理。`,
          }),
        );
      }
      card.append(
        el("div", { class: "answer-tools" }, [
          renderImageEntry(question),
          renderFavoriteButton(question),
          el("span", { class: "small-print", text: "图片原图会保留，识别文本确认后才参与评分。" }),
        ]),
      );
    }
    if (question.reveal) {
      card.append(renderQuestionResult(question, question.reveal, question.user?.status));
    }
    const gradeTrigger = renderGradeTrigger(question);
    if (gradeTrigger) {
      card.append(gradeTrigger);
    }
    if (submitted) {
      card.append(
        el("div", { class: "answer-tools" }, [
          el("button", {
            class: "button button-ghost",
            type: "button",
            disabled: session.status !== "in_progress" || actionBusy,
            on: { click: reanswer },
            text: "重新作答",
          }),
          el("span", { class: "small-print", text: "重新作答会创建新的尝试，旧历史保留。" }),
        ]),
      );
    }
    return card;
  }

  function renderActive() {
    const status = SESSION_STATUS[session.status] || [session.status, "idle"];
    const actions = [];
    if (session.status === "in_progress") {
      actions.push(
        el("button", {
          class: "button button-ghost",
          type: "button",
          disabled: actionBusy,
          on: { click: pause },
          text: "暂停",
        }),
      );
    } else if (session.status === "paused") {
      actions.push(
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: actionBusy,
          on: { click: resume },
          text: "恢复",
        }),
      );
    }
    actions.push(
      el("button", {
        class: "button button-ghost",
        type: "button",
        disabled: actionBusy,
        on: { click: finish },
        text: "结束练习",
      }),
    );
    const current = currentQuestion();
    const currentAnswer = current ? answers.get(current.question_id) : null;
    const currentHasAnswer = Boolean(
      current && currentAnswer && hasAnswer(current, currentAnswer),
    );
    return el("div", { class: "session-page" }, [
      feedback ? notice("练习提示", feedback) : null,
      el("div", { class: "session-topline" }, [
        el("a", { class: "link-action", href: "/practice", "data-link": "" }, ["返回练习中心"]),
        el("div", { class: "button-row" }, actions),
      ]),
      el("section", { id: "session-progress-panel" }, [buildProgress()]),
      el("div", { class: "session-layout" }, [
        el("div", { class: "session-main" }, [
          renderQuestionCard(),
          el("div", { class: "session-actions" }, [
            el("button", {
              id: "practice-save-button",
              class: "button button-ghost",
              type: "button",
              disabled: currentIndex <= 0 || actionBusy,
              on: { click: () => switchTo(currentIndex - 1) },
              text: "上一题",
            }),
            el("span", { id: "draft-save-status", class: "save-indicator" }),
            el("button", {
              class: "button button-ghost",
              type: "button",
              disabled: currentIndex >= session.questions.length - 1 || actionBusy,
              on: { click: () => switchTo(currentIndex + 1) },
              text: "下一题",
            }),
            el("button", {
              class: "button button-ghost",
              type: "button",
              disabled:
                !shouldSave() ||
                actionBusy ||
                session.status !== "in_progress" ||
                Boolean(
                  currentQuestion()?.user?.status &&
                    currentQuestion().user.status !== "draft",
                ),
              on: { click: () => saveCurrentAnswer() },
              text: "保存",
            }),
            el("button", {
              id: "practice-submit-button",
              class: "button button-primary",
              type: "button",
              disabled:
                !currentHasAnswer ||
                actionBusy ||
                session.status !== "in_progress" ||
                Boolean(currentQuestion()?.user?.status && currentQuestion().user.status !== "draft"),
              on: { click: submitCurrent },
              text: "提交本题",
            }),
          ]),
        ]),
        el("aside", { class: "session-side" }, [
          el("section", { class: "panel session-nav-panel" }, [
            el("h3", { text: "题号导航" }),
            el("div", { id: "session-navigator" }, [
              session.questions?.length
                ? buildNavigator()
                : el("p", { class: "small-print", text: "暂无题目。" }),
            ]),
            el("div", { class: "nav-legend" }, [
              el("span", { class: "legend-dot nav-correct" }),
              "正确",
              el("span", { class: "legend-dot nav-wrong" }),
              "错误",
              el("span", { class: "legend-dot nav-pending" }),
              "待确认",
              el("span", { class: "legend-dot nav-draft" }),
              "草稿",
            ]),
            el("p", { class: "small-print", text: "只有已确认的评分才显示正确或错误；待确认不计入正式成绩。" }),
          ]),
          el("section", { class: "panel session-note-panel" }, [
            el("h3", { text: "阅卷与提交" }),
            el("p", { class: "small-print", text: `当前状态：${status[0]}。草稿会自动保存；提交后不能修改，需重新作答。` }),
            el("div", { class: "button-row" }, [
              el("a", { class: "button button-ghost", href: "/grading", "data-link": "" }, ["前往阅卷确认"]),
            ]),
          ]),
        ]),
      ]),
    ]);
  }

  function renderFinished() {
    const summary = session.summary || {};
    const confirmedRows = (session.questions || []).filter(
      (question) => question.reveal?.grading?.status === "confirmed",
    );
    const correct = confirmedRows.filter(
      (question) => answerStatusFor(question, threshold) === "correct",
    ).length;
    const accuracy = confirmedRows.length
      ? `${Math.round((correct / confirmedRows.length) * 100)}%`
      : "—";
    const score = Number(summary.score || 0);
    const maxScore = Number(summary.max_score || 0);
    const scoreRate = maxScore > 0 ? `${Math.round((score / maxScore) * 100)}%` : "—";
    const unanswered = (session.questions || []).filter(
      (question) => !question.user?.answer_record_id,
    ).length;
    const pending = Math.max(Number(summary.pending_confirmation || 0), pendingCount());
    return el("div", { class: "session-page" }, [
      feedback ? notice("练习提示", feedback) : null,
      el("div", { class: "session-topline" }, [
        el("a", { class: "link-action", href: "/practice", "data-link": "" }, ["返回练习中心"]),
        el("div", { class: "button-row" }, [
          pending > 0
            ? el("a", { class: "button button-primary", href: "/grading", "data-link": "" }, ["前往阅卷确认"])
            : null,
        ]),
      ]),
      el("section", { class: "panel session-summary" }, [
        el("div", { class: "section-title" }, [
          el("h2", { text: "练习结果" }),
          el("span", { class: "eyebrow", text: "// SUMMARY" }),
        ]),
        el("p", { class: "small-print", text: `共 ${session.question_count || 0} 题 · 已作答 ${summary.answered ?? "—"} · 未作答 ${unanswered}。正确率只计算已确认评分，待确认不计入正式成绩。` }),
        el("div", { class: "summary-grid" }, [
          el("div", { class: "summary-cell" }, [
            el("strong", { text: String(summary.confirmed ?? 0) }),
            el("span", { text: "已确认" }),
          ]),
          el("div", { class: "summary-cell is-attention" }, [
            el("strong", { text: String(pending) }),
            el("span", { text: "待确认" }),
          ]),
          el("div", { class: "summary-cell" }, [
            el("strong", { text: accuracy }),
            el("span", { text: "已确认正确率" }),
          ]),
          el("div", { class: "summary-cell" }, [
            el("strong", { text: scoreRate }),
            el("span", { text: "已确认得分率" }),
          ]),
        ]),
        el("p", { class: "small-print", text: `已确认得分 ${score} / ${maxScore}。待确认数量不会进入结果、后续统计或错题联动。` }),
      ]),
      el("section", { class: "session-result-list" }, [
        el("div", { class: "section-title" }, [
          el("h2", { text: "逐题结果" }),
          el("span", { class: "eyebrow", text: "// ANSWERS" }),
        ]),
        ...(session.questions || []).map((question) =>
          el("article", { class: "panel session-result-item" }, [
            el("div", { class: "question-card-head" }, [
              el("span", { class: "question-number", text: `第 ${question.index + 1} 题` }),
              el("span", { class: "question-meta", text: `${questionTypeLabel(question.type)} · ${question.score ?? "—"} 分` }),
              statusChip(NAV_LABELS[statusFor(question)] || statusFor(question), "idle"),
            ]),
            renderMathText(question.stem, { tag: "h3", className: "session-result-stem math-text" }),
            question.user?.answer_text
              ? el("div", { class: "answer-reveal-block" }, [
                  el("h5", { text: "你的答案" }),
                  renderMathText(question.user.answer_text, { className: "math-text" }),
                ])
              : null,
            renderQuestionResult(question, question.reveal, question.user?.status),
            renderGradeTrigger(question),
          ]),
        ),
      ]),
    ]);
  }

  function render() {
    container.replaceChildren(pageHeader());
    if (feedback && !session) {
      container.append(notice("练习提示", feedback));
    }
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取答题页…" }));
      return;
    }
    if (!session) {
      return;
    }
    if (session.session_type === "exam") {
      container.append(
        notice("考试答题将在阶段五提供", "阶段四只实现练习与复习共用答题流程；当前页面不会伪造考试数据。"),
      );
      container.append(el("a", { class: "link-action", href: "/practice", "data-link": "" }, ["返回练习中心"]));
      return;
    }
    container.append(session.status === "finished" ? renderFinished() : renderActive());
  }

  async function load() {
    try {
      const [data, , favoriteData] = await Promise.all([
        apiGet(`/practice/sessions/${params.id}`),
        readThreshold(),
        apiGet("/favorites?page_size=200").catch(() => ({ items: [] })),
      ]);
      if (!active) {
        return;
      }
      syncFromSession(data);
      favorites = new Map(
        (favoriteData.items || []).map((item) => [item.question_id, item]),
      );
      loading = false;
      startTimer();
      render();
    } catch (error) {
      if (!active) {
        return;
      }
      loading = false;
      feedback = `读取答题页失败：${describeError(error)}`;
      render();
    }
  }

  await load();
}
