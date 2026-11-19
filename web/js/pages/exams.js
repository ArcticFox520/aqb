/* qbank pages: mock exams */
(function () {
  "use strict";
  const { el, icon, toast, badge, typeBadge, fmtDate, fmtDateTime, fmtDuration, emptyState, loadingSkeleton, confirmDialog } = window.UI;
  const API = window.API;
  const Pages = (window.Pages = window.Pages || {});

  function statusBadge(status) {
    if (status === "in_progress") return badge("进行中", "badge-warning");
    if (status === "submitted") return badge("已交卷", "badge-success");
    return badge(status, "badge-muted");
  }

  /* ------------------------------------------------------------------ */
  /* exam list                                                           */
  /* ------------------------------------------------------------------ */
  Pages.exams = async function (container) {
    window.QB.setHeader("模拟考试", "随机抽题、限时作答，交卷后统一展示答案解析",
      el("a", { class: "btn btn-primary", href: "#/exams/new" }, icon("plus"), "创建考试"));
    container.replaceChildren(loadingSkeleton(2));
    const data = await API.get("/api/exams");
    container.replaceChildren();
    if (!data.items.length) {
      container.appendChild(emptyState("还没有考试记录", "选择题库和题量开始一场模拟考试",
        el("a", { class: "btn btn-primary", href: "#/exams/new" }, icon("plus"), "创建考试")));
      return;
    }
    const list = el("div", { class: "stack-sm" });
    for (const exam of data.items) {
      const score = exam.total ? Math.round((exam.correct_count / exam.total) * 100) : 0;
      list.appendChild(el("div", { class: "list-item" },
        el("div", { class: "list-main" },
          el("div", { class: "row", style: { gap: "8px" } },
            statusBadge(exam.status),
            el("strong", null, exam.bank_name),
            el("span", { class: "muted small" }, `${exam.question_count} 题 · ${exam.duration_sec / 60} 分钟`)),
          el("div", { class: "list-sub" },
            exam.status === "submitted"
              ? `得分 ${exam.correct_count}/${exam.total}（${score}分） · 交卷于 ${fmtDateTime(exam.submitted_at)}${exam.auto_submitted ? " · 超时自动交卷" : ""}`
              : `开始于 ${fmtDateTime(exam.started_at)} · 结束时间 ${fmtDateTime(exam.ends_at)}`)),
        el("a", { class: "btn btn-sm " + (exam.status === "in_progress" ? "btn-primary" : ""), href: `#/exams/${exam.id}` },
          exam.status === "in_progress" ? "继续考试" : "查看结果", icon("arrowRight"))));
    }
    container.appendChild(list);
  };

  /* ------------------------------------------------------------------ */
  /* new exam                                                            */
  /* ------------------------------------------------------------------ */
  Pages.examNew = async function (container) {
    window.QB.setHeader("创建模拟考试", "服务端随机抽题并保存题目快照",
      el("a", { class: "btn btn-sm btn-ghost", href: "#/exams" }, icon("arrowLeft"), "返回"));
    const banks = (await API.get("/api/banks")).filter((b) => b.question_count > 0);
    container.replaceChildren();
    if (!banks.length) {
      container.appendChild(emptyState("没有可用的题库", "请先创建题库并添加题目", el("a", { class: "btn btn-primary", href: "#/" }, "去题库")));
      return;
    }
    const bankSelect = el("select", { class: "select" }, banks.map((b) =>
      el("option", { value: String(b.id) }, `${b.name}（${b.question_count} 题）`)));
    const count = el("input", { class: "input", type: "number", min: 1, max: 200, value: Math.min(20, banks[0].question_count) });
    const minutes = el("input", { class: "input", type: "number", min: 1, max: 300, value: 30 });
    const err = el("div", { class: "error-text" });
    bankSelect.addEventListener("change", () => {
      const b = banks.find((x) => String(x.id) === bankSelect.value);
      count.value = Math.min(20, b ? b.question_count : 1);
    });
    const form = el("form", { class: "card stack", novalidate: true },
      err,
      el("p", { class: "muted small" }, "题目从题库随机抽取；如题量超过题库现有题目数量，将自动调整并提示。同一时间只能有一场未完成的考试。"),
      el("div", { class: "field" }, el("label", null, "题库"), bankSelect),
      el("div", { class: "field-row" },
        el("div", { class: "field" }, el("label", null, "题目数量"), count),
        el("div", { class: "field" }, el("label", null, "考试时长（分钟）"), minutes)),
      el("div", { class: "row end" },
        el("a", { class: "btn btn-ghost", href: "#/exams" }, "取消"),
        el("button", { class: "btn btn-primary", type: "submit" }, "开始考试")));
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      err.textContent = "";
      try {
        const data = await API.post("/api/exams", {
          bank_id: Number(bankSelect.value),
          question_count: Number(count.value),
          duration_minutes: Number(minutes.value),
        });
        if (data.adjusted) toast(`可用题目不足，题量已调整为 ${data.question_count} 道`, "warning");
        window.QB.navigate(`/exams/${data.id}`);
      } catch (e2) {
        err.textContent = e2.message;
      }
    });
    container.appendChild(form);
  };

  /* ------------------------------------------------------------------ */
  /* exam taking / result                                                */
  /* ------------------------------------------------------------------ */
  Pages.exam = async function (container, ctx) {
    const examId = Number(ctx.params[0]);
    let exam;
    try {
      exam = await API.get(`/api/exams/${examId}`);
    } catch (e) {
      container.replaceChildren(emptyState("考试不存在", e.message, el("a", { class: "btn", href: "#/exams" }, "返回")));
      return;
    }
    if (exam.status === "submitted") return renderResult(container, exam);
    return renderTaking(container, exam);

    function renderTaking(container, exam) {
      window.QB.setHeader("模拟考试 · " + exam.bank_name, el("span", null, "考试进行中不展示答案与解析"),
        el("a", { class: "btn btn-sm btn-ghost", href: "#/exams" }, icon("arrowLeft"), "暂离（进度已保存）"));
      const answers = new Map();
      let current = 0;
      let submitted = false;
      let timerId = null;

      exam.items.forEach((item) => {
        if (item.answer) answers.set(item.id, item.answer);
      });

      const timer = el("div", { class: "timer", role: "timer" });
      const questionHost = el("div", { class: "card stack" });
      const navGrid = el("div", { class: "answer-grid" });
      const answeredText = el("span", { class: "muted small" });
      const submitBtn = el("button", { class: "btn btn-primary" }, "交卷");
      const saveHint = el("span", { class: "help" });
      const sideCard = el("aside", { class: "card stack" },
        el("div", { class: "row between" }, el("strong", null, "答题卡"), answeredText),
        navGrid,
        el("div", { class: "divider" }),
        submitBtn,
        saveHint);
      const layout = el("div", { class: "quiz-layout" }, questionHost, sideCard);
      container.replaceChildren(
        el("div", { class: "row between", style: { marginBottom: "14px" } },
          el("div", { class: "row" }, icon("clock"), timer),
          el("div", { class: "muted small" }, "答案会自动保存；到达结束时间将自动交卷")),
        layout);

      const save = window.UI.debounce(async () => {
        const list = Array.from(answers.entries()).map(([item_id, answer]) => ({ item_id, answer }));
        try {
          await API.patch(`/api/exams/${examId}/answers`, { answers: list });
          saveHint.textContent = "已保存 " + new Date().toLocaleTimeString();
        } catch (e) {
          saveHint.textContent = "";
          toast("答案保存失败：" + e.message, "error");
        }
      }, 500);

      function renderNav() {
        navGrid.replaceChildren();
        exam.items.forEach((item, i) => {
          navGrid.appendChild(el("button", {
            class: "answer-card" + (answers.has(item.id) ? " answered" : "") + (i === current ? " current" : ""),
            type: "button", "aria-label": `第 ${i + 1} 题`,
            onclick: () => { current = i; render(); },
          }, String(i + 1)));
        });
        answeredText.textContent = `${answers.size} / ${exam.items.length}`;
      }

      function render() {
        const item = exam.items[current];
        while (questionHost.firstChild) questionHost.removeChild(questionHost.firstChild);
        questionHost.appendChild(el("div", { class: "row between" },
          el("div", { class: "row" }, typeBadge(item.type),
            item.origin_question_id ? badge("衍生题", "badge-warning") : null),
          el("span", { class: "muted small" }, `第 ${current + 1} / ${exam.items.length} 题`)));
        if (item.source_type === "ai_derived") {
          questionHost.appendChild(el("div", { class: "derived-banner" }, icon("sparkles"),
            el("div", null, "此题为 AI 衍生题", item.origin_stem ? el("div", { class: "xs", style: { fontWeight: 400 } }, "来源原题：" + item.origin_stem) : null)));
        }
        questionHost.appendChild(el("div", { class: "question-stem", style: { whiteSpace: "pre-wrap" } }, item.stem));
        const widget = window.Answers.editor(item, answers.get(item.id), (v) => {
          if (v) answers.set(item.id, v);
          else answers.delete(item.id);
          save();
          renderNav();
        });
        questionHost.appendChild(widget.node);
        questionHost.appendChild(el("div", { class: "row between" },
          current > 0 ? el("button", { class: "btn btn-ghost", onclick: () => { current--; render(); } }, icon("arrowLeft"), "上一题") : el("span"),
          current < exam.items.length - 1
            ? el("button", { class: "btn", onclick: () => { current++; render(); } }, "下一题", icon("arrowRight"))
            : el("button", { class: "btn btn-primary", onclick: () => doSubmit() }, "交卷")));
        renderNav();
      }

      async function doSubmit(skipConfirm) {
        if (submitted) return;
        if (!skipConfirm) {
          const unanswered = exam.items.length - answers.size;
          const ok = await confirmDialog({
            title: "确认交卷",
            message: unanswered > 0
              ? `还有 ${unanswered} 道题未作答，未作答题目按错误处理。确定要提前交卷吗？`
              : "确定要交卷吗？交卷后将展示答案与解析。",
            confirmText: "确认交卷",
            danger: unanswered > 0,
          });
          if (!ok) return;
        }
        submitted = true;
        submitBtn.disabled = true;
        try {
          if (answers.size) {
            await API.patch(`/api/exams/${examId}/answers`, {
              answers: Array.from(answers.entries()).map(([item_id, answer]) => ({ item_id, answer })),
            });
          }
          const result = await API.post(`/api/exams/${examId}/submit`, { confirm: true });
          clearInterval(timerId);
          await API.loadMe();
          renderResult(container, result);
        } catch (e) {
          submitted = false;
          submitBtn.disabled = false;
          toast(e.message, "error");
        }
      }

      submitBtn.addEventListener("click", () => doSubmit());

      function tick() {
        const remaining = exam.ends_at - Math.floor(Date.now() / 1000);
        timer.textContent = fmtDuration(remaining);
        timer.classList.toggle("danger", remaining <= 60);
        if (remaining <= 0) {
          clearInterval(timerId);
          doSubmit(true);
        }
      }
      tick();
      timerId = setInterval(tick, 1000);
      window.addEventListener("hashchange", () => clearInterval(timerId), { once: true });
      render();
      return;
    }

    function renderResult(container, exam) {
      const score = exam.total ? Math.round((exam.correct_count / exam.total) * 100) : 0;
      window.QB.setHeader("考试结果 · " + exam.bank_name,
        el("span", null, `交卷于 ${fmtDateTime(exam.submitted_at)}${exam.auto_submitted ? "（超时自动交卷）" : ""}`),
        el("a", { class: "btn btn-sm", href: "#/exams" }, icon("arrowLeft"), "返回考试列表"));
      const list = el("div", { class: "stack-sm" });
      exam.items.forEach((item, i) => {
        const correct = item.is_correct === true;
        list.appendChild(el("div", { class: "card stack" },
          el("div", { class: "row between" },
            el("div", { class: "row" }, el("span", { class: "chip" }, "第 " + (i + 1) + " 题"), typeBadge(item.type),
              item.is_correct === null ? badge("待评分", "badge-warning") : correct ? badge("正确", "badge-success") : badge("错误", "badge-danger")),
            item.is_correct === null && item.type === "short"
              ? el("button", { class: "btn btn-sm", onclick: async (e) => {
                  e.target.disabled = true;
                  try {
                    const updated = await API.post(`/api/exams/${examId}/items/${item.id}/regrade`);
                    renderResult(container, updated);
                    toast("重新评分完成", "success");
                  } catch (err) { toast(err.message, "error"); e.target.disabled = false; }
                } }, icon("refresh"), "重新评分") : null),
          el("div", { class: "question-stem", style: { whiteSpace: "pre-wrap" } }, item.stem),
          el("div", { class: "panel" },
            el("div", { class: "xs muted" }, "你的作答"),
            el("div", null, window.Answers.summary(item.type, item.answer, item))),
          el("div", { class: "result-answer " + (correct ? "" : "wrong") },
            el("div", { class: "xs muted" }, "正确答案"),
            el("div", null, window.Answers.summary(item.type, item.correct_answer, item))),
          item.explanation ? el("div", { class: "origin-box" }, "解析：" + item.explanation) : null));
      });
      container.replaceChildren(
        el("div", { class: "card stack center", style: { marginBottom: "18px" } },
          el("div", { class: "stat-value", style: { fontSize: "52px" } }, score + " 分"),
          el("div", { class: "muted" }, `答对 ${exam.correct_count} / ${exam.total} 题`),
          el("div", { class: "progress", style: { maxWidth: "320px", width: "100%", margin: "0 auto" } },
            el("span", { style: { width: score + "%" } })),
          el("div", { class: "row", style: { justifyContent: "center" } },
            el("a", { class: "btn btn-ghost", href: "#/wrongbook" }, icon("wrong"), "查看错题本"),
            el("a", { class: "btn btn-primary", href: "#/exams/new" }, icon("refresh"), "再考一次"))),
        list);
    }
  };
})();
