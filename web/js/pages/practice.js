/* qbank pages: sequential practice */
(function () {
  "use strict";
  const { el, icon, toast, badge, typeBadge, sourceBadge, fmtDuration, modal } = window.UI;
  const API = window.API;
  const Pages = (window.Pages = window.Pages || {});

  Pages.practice = async function (container, ctx) {
    const sessionId = Number(ctx.params[0]);
    let questions = [];
    let idx = 0;
    const results = new Map();
    const saved = new Map();

    container.replaceChildren(window.UI.loadingSkeleton(2));
    try {
      const data = await API.get(`/api/practice/sessions/${sessionId}/questions?page_size=500`);
      questions = data.items || [];
      window.__practiceBank = data.bank_id;
    } catch (e) {
      container.replaceChildren(window.UI.emptyState("练习不存在或已结束", e.message,
        el("a", { class: "btn btn-primary", href: "#/" }, "返回题库")));
      return;
    }
    if (!questions.length) {
      container.replaceChildren(window.UI.emptyState("题库中还没有题目", "先添加题目再开始练习",
        el("a", { class: "btn btn-primary", href: "#/" }, "返回题库")));
      return;
    }
    window.QB.setHeader("顺序刷题", el("span", null, `共 ${questions.length} 道题 · 提交后立即判分并展示答案解析`),
      el("a", { class: "btn btn-sm btn-ghost", href: `#/banks/${window.__practiceBank}` }, icon("arrowLeft"), "退出练习"));

    const progressBar = el("span", { style: { width: "0%" } });
    const progressText = el("span", { class: "muted small" });
    const navGrid = el("div", { class: "answer-grid" });
    const questionHost = el("div", { class: "card stack" });
    const sideCard = el("aside", { class: "card stack" },
      el("div", { class: "row between" }, el("strong", null, "答题卡"), progressText),
      el("div", { class: "progress" }, progressBar),
      navGrid,
      el("p", { class: "help" }, "可随时切换题目，已提交的答案会保留。")
    );
    const layout = el("div", { class: "quiz-layout" }, questionHost, sideCard);
    container.replaceChildren(layout);

    function renderNav() {
      navGrid.replaceChildren();
      questions.forEach((q, i) => {
        const answered = results.has(q.id);
        const btn = el("button", {
          class: "answer-card" + (answered ? " answered" : "") + (i === idx ? " current" : ""),
          type: "button",
          "aria-label": `第 ${i + 1} 题`,
          onclick: () => { idx = i; render(); },
        }, String(i + 1));
        navGrid.appendChild(btn);
      });
      const done = results.size;
      progressBar.style.width = Math.round((done / questions.length) * 100) + "%";
      progressText.textContent = `${done} / ${questions.length}`;
    }

    function renderResult(q, data) {
      const result = el("div", { class: "stack" });
      const correct = data.correct;
      result.appendChild(
        el("div", { class: "result-banner " + (correct ? "correct" : "wrong") },
          icon(correct ? "check" : "x"),
          el("div", { class: "grow" },
            el("strong", null, correct ? "回答正确" : "回答错误"),
            el("div", { class: "small muted" },
              data.graded_by === "ai" ? "由 AI 辅助判定" : "由规则判定",
              data.ai_reason ? "：" + data.ai_reason : "")
          )
        )
      );
      const correctSummary = window.Answers.summary(q.type, data.correct_answer, q);
      if (!correct) {
        result.appendChild(el("div", { class: "result-answer wrong" },
          el("div", { class: "xs muted" }, "正确答案"), el("div", null, correctSummary)));
      } else {
        result.appendChild(el("div", { class: "result-answer" },
          el("div", { class: "xs muted" }, "正确答案"), el("div", null, correctSummary)));
      }
      if (data.ai_reference) {
        result.appendChild(el("div", { class: "origin-box" }, "参考答案对照：" + data.ai_reference));
      }
      result.appendChild(el("div", { class: "panel" },
        el("div", { class: "xs muted" }, "解析"),
        el("div", { style: { whiteSpace: "pre-wrap" } }, data.explanation || "暂无解析")));
      if (q.type === "short" && !correct) {
        result.appendChild(el("div", { class: "row between" },
          el("span", { class: "help" }, "如对 AI 评分有异议，可提交申诉，由管理员复核处理。"),
          el("button", { class: "btn btn-sm", onclick: () => appealDialog(data.attempt_id) }, icon("alert"), "提交申诉")));
      }
      return result;
    }

    function appealDialog(attemptId) {
      const reason = el("textarea", { class: "textarea", rows: 4, placeholder: "请说明你认为评分有误的理由" });
      const err = el("div", { class: "error-text" });
      modal({
        title: "提交简答题评分申诉",
        body: el("div", { class: "stack" }, err,
          el("p", { class: "muted small" }, "申诉将提交给管理员复核。申诉通过后按一次正常答对处理，并同步更新错题状态与统计。"),
          el("div", { class: "field" }, el("label", null, "申诉理由"), reason)),
        actions: [{ label: "取消", class: "btn-ghost" }, {
          label: "提交申诉", class: "btn-primary",
          onClick: async (close) => {
            if (!reason.value.trim()) { err.textContent = "请填写申诉理由"; return false; }
            try {
              await API.post("/api/appeals", { attempt_id: attemptId, reason: reason.value.trim() });
              toast("申诉已提交，等待管理员处理", "success");
              close();
            } catch (e) { err.textContent = e.message; return false; }
          },
        }],
      });
    }

    function render() {
      const q = questions[idx];
      const already = results.get(q.id);
      clearNode(questionHost);
      questionHost.appendChild(
        el("div", { class: "row between" },
          el("div", { class: "row" },
            typeBadge(q.type),
            sourceBadge(q.source_type),
            q.knowledge_points && q.knowledge_points.length
              ? el("span", { class: "chip" }, q.knowledge_points.slice(0, 3).join(" · ")) : null),
          el("span", { class: "muted small" }, `第 ${idx + 1} / ${questions.length} 题`)
        )
      );
      if (q.source_type === "ai_derived") {
        questionHost.appendChild(
          el("div", { class: "derived-banner" }, icon("sparkles"),
            el("div", null,
              el("div", null, "此题为 AI 衍生题（不会再次衍生）"),
              q.origin_stem ? el("div", { class: "xs", style: { fontWeight: 400 } }, "来源原题：" + q.origin_stem) : null))
        );
      }
      questionHost.appendChild(el("div", { class: "question-stem", style: { whiteSpace: "pre-wrap" } }, q.stem));

      if (already) {
        questionHost.appendChild(el("div", { class: "panel" },
          el("div", { class: "xs muted" }, "你的作答"),
          el("div", null, window.Answers.summary(q.type, saved.get(q.id), q))));
        questionHost.appendChild(renderResult(q, already));
        const nextLabel = idx >= questions.length - 1 ? "查看练习总结" : "下一题";
        questionHost.appendChild(el("div", { class: "row end" },
          idx > 0 ? el("button", { class: "btn btn-ghost", onclick: () => { idx--; render(); } }, icon("arrowLeft"), "上一题") : null,
          el("button", { class: "btn btn-primary", onclick: () => advance() }, nextLabel, icon("arrowRight"))));
      } else {
        const widget = window.Answers.editor(q, null, (v) => saved.set(q.id, v));
        questionHost.appendChild(widget.node);
        const submit = el("button", { class: "btn btn-primary" }, "提交答案");
        const feedback = el("div", { class: "help" });
        submit.addEventListener("click", async () => {
          const value = widget.getValue();
          if (!value) {
            feedback.textContent = "请先作答再提交。";
            feedback.className = "error-text";
            return;
          }
          submit.disabled = true;
          submit.textContent = "判分中…";
          feedback.textContent = "";
          const cid = `p-${sessionId}-${q.id}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;
          try {
            const data = await API.post("/api/practice/submit", {
              session_id: sessionId,
              question_id: q.id,
              answer: value,
              client_submission_id: cid,
            });
            saved.set(q.id, value);
            results.set(q.id, data);
            render();
          } catch (e) {
            feedback.className = "error-text";
            feedback.textContent = e.code === "ai_failed"
              ? "AI 判分失败，本次作答未计入记录，请重试。"
              : e.message;
            submit.disabled = false;
            submit.textContent = "提交答案";
          }
        });
        questionHost.appendChild(el("div", { class: "row between" },
          el("span", null, feedback),
          el("div", { class: "row" },
            idx > 0 ? el("button", { class: "btn btn-ghost", onclick: () => { idx--; render(); } }, icon("arrowLeft"), "上一题") : null,
            submit)));
        widget.focusFirst();
      }
      renderNav();
    }

    function advance() {
      if (idx >= questions.length - 1) renderSummary();
      else { idx++; render(); }
    }

    function renderSummary() {
      const total = questions.length;
      const correct = Array.from(results.values()).filter((r) => r.correct).length;
      const answered = results.size;
      window.QB.setHeader("练习总结", el("span", null, "本次顺序练习已结束"), null);
      clearNode(container);
      container.appendChild(el("div", { class: "card stack center" },
        el("h2", null, correct >= total * 0.8 ? "表现不错！" : "继续加油"),
        el("div", { class: "grid cols-3", style: { width: "100%" } },
          el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, answered), el("div", { class: "stat-label" }, "已作答")),
          el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, correct), el("div", { class: "stat-label" }, "答对")),
          el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, total ? Math.round((correct / total) * 100) + "%" : "—"), el("div", { class: "stat-label" }, "正确率（按已作答计）"))),
        el("div", { class: "row end" },
          el("a", { class: "btn btn-ghost", href: `#/banks/${window.__practiceBank}` }, "返回题库"),
          el("a", { class: "btn", href: "#/wrongbook" }, icon("wrong"), "查看错题本"),
          el("button", { class: "btn btn-primary", onclick: () => window.QB.navigate(`/practice/${sessionId}`) }, icon("refresh"), "重新练习"))));
    }

    function clearNode(node) { while (node.firstChild) node.removeChild(node.firstChild); }

    render();
  };
})();
