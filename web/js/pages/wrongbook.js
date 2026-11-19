/* qbank pages: wrong book (normal + AI derived) */
(function () {
  "use strict";
  const { el, icon, toast, badge, typeBadge, sourceBadge, modal, emptyState, loadingSkeleton, fmtRelative, TYPE_LABELS } = window.UI;
  const API = window.API;
  const Pages = (window.Pages = window.Pages || {});

  Pages.wrongbook = async function (container, ctx) {
    let kind = ctx.kind === "derived" ? "derived" : "normal";
    let status = "active";
    let type = "";
    let showOrigins = false;
    const selected = new Set();
    let items = [];

    window.QB.setHeader(
      kind === "derived" ? "AI 衍生专属错题本" : "错题本",
      "按「用户 + 题目」唯一记录，答错累计、答对累计掌握",
      null
    );

    const tabs = el("div", { class: "tabs", style: { marginBottom: "14px" } });
    const toolbar = el("div", { class: "row between", style: { marginBottom: "12px" } });
    const listHost = el("div", { class: "list" });
    const originsHost = el("div", { class: "card stack", hidden: true });
    container.replaceChildren(tabs, toolbar, originsHost, listHost);

    function renderTabs() {
      tabs.replaceChildren();
      tabs.appendChild(el("a", { class: "chip clickable" + (kind === "normal" ? " active" : ""), href: "#/wrongbook" }, "普通错题本"));
      tabs.appendChild(el("a", { class: "chip clickable" + (kind === "derived" ? " active" : ""), href: "#/derived" }, "AI 衍生错题本"));
      tabs.appendChild(el("button", {
        class: "chip clickable" + (showOrigins ? " active" : ""), type: "button",
        onclick: () => { showOrigins = !showOrigins; originsHost.hidden = !showOrigins; renderTabs(); if (showOrigins) loadOrigins(); },
      }, "原题掌握一览"));
    }

    function renderToolbar() {
      toolbar.replaceChildren();
      const filters = el("div", { class: "row" },
        ["active", "mastered", "all"].map((s) =>
          el("button", {
            class: "chip clickable" + (status === s ? " active" : ""), type: "button",
            onclick: () => { status = s; renderToolbar(); load(); },
          }, s === "active" ? "活跃" : s === "mastered" ? "已掌握" : "全部")),
        el("select", { class: "select", style: { width: "130px" }, onchange: (e) => { type = e.target.value; load(); } },
          el("option", { value: "" }, "全部题型"),
          Object.entries(TYPE_LABELS).map(([k, v]) => el("option", { value: k, selected: type === k }, v))));
      const actions = el("div", { class: "row" });
      if (kind === "normal") {
        const enabled = API.state.settings && API.state.settings.derived_enabled;
        actions.appendChild(el("button", {
          class: "btn btn-sm " + (selected.size ? "btn-primary" : ""),
          disabled: !selected.size || !enabled,
          title: enabled ? "" : "请先在个人设置中开启 AI 衍生题",
          onclick: () => deriveDialog(),
        }, icon("sparkles"), `生成衍生题${selected.size ? `（${selected.size}）` : ""}`));
        actions.appendChild(el("button", { class: "btn btn-sm btn-ghost", onclick: () => { selected.clear(); load(); } }, "清除选择"));
      }
      toolbar.appendChild(filters);
      toolbar.appendChild(actions);
    }

    async function load() {
      listHost.replaceChildren(loadingSkeleton(2));
      const qs = new URLSearchParams({ kind, status });
      if (type) qs.set("type", type);
      const data = await API.get(`/api/wrongbook?${qs.toString()}`);
      items = data.items;
      listHost.replaceChildren();
      if (!items.length) {
        listHost.appendChild(emptyState(
          status === "mastered" ? "暂无已掌握的错题" : "这里还没有错题",
          kind === "derived" ? "AI 衍生题答错后会进入这个专属错题本" : "答错的题目会自动进入错题本"));
        return;
      }
      for (const entry of items) {
        const isSelected = selected.has(entry.question_id);
        const row = el("div", { class: "list-item" },
          kind === "normal" ? el("input", {
            type: "checkbox", checked: isSelected, "aria-label": "选择该错题",
            onclick: (e) => {
              e.stopPropagation();
              if (e.target.checked) selected.add(entry.question_id); else selected.delete(entry.question_id);
              renderToolbar();
            },
          }) : null,
          el("div", { class: "list-main", role: "button", tabindex: "0",
            onclick: () => showDetail(entry),
            onkeydown: (e) => { if (e.key === "Enter") showDetail(entry); } },
            el("div", { class: "row", style: { gap: "8px", marginBottom: "4px" } },
              typeBadge(entry.type),
              entry.source_type === "ai_derived" ? badge("AI 衍生", "badge-warning") : null,
              entry.mastered ? badge("已掌握", "badge-success") : badge(`错 ${entry.wrong_count} 次`, "badge-danger"),
              (entry.knowledge_points || []).slice(0, 2).map((k) => el("span", { class: "chip" }, k))),
            el("div", { class: "list-title", style: { whiteSpace: "normal" } }, entry.stem),
            el("div", { class: "list-sub" },
              kind === "derived"
                ? `连续答对 ${entry.streak_correct} 次 · 原题衍生累计答对 ${entry.derived_correct}/${entry.derived_threshold} 次`
                : `连续答对 ${entry.streak_correct}/${entry.threshold} 次 · 最近错误 ${fmtRelative(entry.last_wrong_at)}`,
              entry.origin_stem ? ` · 原题：${entry.origin_stem}` : "")),
          el("button", { class: "btn btn-sm btn-ghost", onclick: (e) => { e.stopPropagation(); showDetail(entry); } }, icon("arrowRight")));
        listHost.appendChild(row);
      }
    }

    async function showDetail(entry) {
      let detail;
      try {
        detail = await API.get(`/api/wrongbook/${entry.id}`);
      } catch (e) {
        toast(e.message, "error");
        return;
      }
      const q = detail.question;
      const body = el("div", { class: "stack" },
        el("div", { class: "row" },
          typeBadge(q.type), sourceBadge(q.source_type),
          detail.mastered ? badge("已掌握", "badge-success") : badge("活跃错题", "badge-danger")),
        detail.kind === "derived" ? el("div", { class: "derived-banner" }, icon("sparkles"),
          el("div", null, "AI 衍生题专属错题本记录",
            q.origin_stem ? el("div", { class: "xs", style: { fontWeight: 400 } }, "来源原题：" + q.origin_stem) : null)) : null,
        el("div", { class: "question-stem", style: { whiteSpace: "pre-wrap" } }, q.stem),
        el("div", { class: "grid cols-3" },
          el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, detail.wrong_count), el("div", { class: "stat-label" }, "累计错误")),
          el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, `${detail.streak_correct}/${detail.threshold}`), el("div", { class: "stat-label" }, "连续答对 / 阈值")),
          el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, `${detail.derived_correct}/${detail.derived_threshold}`), el("div", { class: "stat-label" }, "衍生题累计答对")),
        ),
        el("div", { class: "result-answer" }, el("div", { class: "xs muted" }, "正确答案"),
          el("div", null, window.Answers.summary(q.type, q.answer, q))),
        q.explanation ? el("div", { class: "origin-box" }, "解析：" + q.explanation) : null,
        q.grading_criteria ? el("div", { class: "origin-box" }, "评分标准：" + q.grading_criteria) : null,
        el("p", { class: "help" }, "对简答题 AI 评分有异议时，可在答题后通过申诉入口提交，由管理员在后台处理。"));
      modal({ title: "错题详情", body, wide: true, actions: [{ label: "关闭", class: "btn-ghost" }] });
    }

    function deriveDialog() {
      if (!API.state.settings || !API.state.settings.derived_enabled) {
        toast("请先在个人设置中开启 AI 衍生题功能", "warning");
        return;
      }
      const types = ["single", "multi", "judge", "fill", "short"];
      const checks = types.map((t) => {
        const box = el("input", { type: "checkbox", checked: t === "single" });
        return { t, box };
      });
      const err = el("div", { class: "error-text" });
      modal({
        title: "生成 AI 衍生题",
        body: el("div", { class: "stack" },
          err,
          el("p", { class: "muted small" }, `已选择 ${selected.size} 道错题，将生成数量相同的衍生题，先进入预览，确认后入库到独立的 AI 衍生题库。`),
          el("div", { class: "field" }, el("label", null, "题型（可多选）"),
            el("div", { class: "row" }, checks.map((c) => el("label", { class: "check chip" }, c.box, TYPE_LABELS[c.t]))))),
        actions: [
          { label: "取消", class: "btn-ghost" },
          {
            label: "开始生成", class: "btn-primary",
            onClick: async (close) => {
              const chosen = checks.filter((c) => c.box.checked).map((c) => c.t);
              if (!chosen.length) { err.textContent = "请选择至少一种题型"; return false; }
              try {
                const data = await API.post("/api/ai/derive", {
                  question_ids: Array.from(selected), types: chosen,
                });
                close();
                toast("衍生题生成任务已提交", "success");
                window.QB.navigate(`/ai/tasks/${data.task_id}`);
              } catch (e) {
                err.textContent = e.message;
                return false;
              }
            },
          },
        ],
      });
    }

    async function loadOrigins() {
      originsHost.replaceChildren(loadingSkeleton(1));
      const data = await API.get("/api/wrongbook/origins");
      originsHost.replaceChildren();
      originsHost.appendChild(el("div", { class: "row between" },
        el("h2", { style: { margin: 0 } }, "原题掌握情况"),
        el("span", { class: "muted small" }, `衍生题累计答对达到 ${data.threshold * 2} 次即达到掌握阈值`)));
      if (!data.items.length) {
        originsHost.appendChild(el("p", { class: "muted" }, "还没有衍生题练习记录。"));
        return;
      }
      const table = el("div", { class: "table-wrap" }, el("table", { class: "table" },
        el("thead", null, el("tr", null, ["原题", "衍生题数", "累计答对", "累计答错", "状态"].map((h) => el("th", null, h)))),
        el("tbody", null, data.items.map((o) => el("tr", null,
          el("td", null, el("div", { class: "clamp-3" }, o.stem)),
          el("td", null, String(o.derived_count)),
          el("td", null, `${o.correct_total}/${o.threshold}`),
          el("td", null, String(o.wrong_total)),
          el("td", null, o.mastered ? badge("已掌握", "badge-success") : badge("学习中", "badge-warning")))))));
      originsHost.appendChild(table);
    }

    renderTabs();
    renderToolbar();
    await load();
  };
})();
