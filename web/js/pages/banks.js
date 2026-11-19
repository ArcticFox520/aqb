/* qbank pages: banks, bank detail, question editor */
(function () {
  "use strict";
  const { el, icon, toast, modal, confirmDialog, emptyState, loadingSkeleton, badge, typeBadge,
    sourceBadge, fmtRelative, TYPE_LABELS } = window.UI;
  const API = window.API;
  const Pages = (window.Pages = window.Pages || {});

  const TYPE_ORDER = ["single", "multi", "judge", "fill", "short"];

  /* ------------------------------------------------------------------ */
  /* banks list                                                          */
  /* ------------------------------------------------------------------ */
  Pages.banks = async function (container) {
    window.QB.setHeader(
      "题库",
      "按题库组织你的练习与模拟考试",
      el(
        "button",
        { class: "btn btn-primary", onclick: () => bankForm() },
        icon("plus"),
        "新建题库"
      )
    );
    container.appendChild(loadingSkeleton(2));
    const banks = await API.get("/api/banks");
    container.replaceChildren();
    if (!banks.length) {
      container.appendChild(
        emptyState("还没有题库", "创建第一个题库，然后添加题目开始练习", el(
          "button", { class: "btn btn-primary", onclick: () => bankForm() }, icon("plus"), "新建题库"
        ))
      );
      return;
    }
    const grid = el("div", { class: "grid auto" });
    for (const bank of banks) {
      const card = el(
        "article",
        { class: "card bank-card", tabindex: "0", role: "link",
          onclick: () => window.QB.navigate(`/banks/${bank.id}`),
          onkeydown: (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); window.QB.navigate(`/banks/${bank.id}`); } } },
        el(
          "div",
          { class: "row between" },
          el("h2", { class: "clamp-2", style: { margin: 0 } }, bank.name),
          bank.kind === "derived" ? badge("AI 衍生题库", "badge-warning") : null
        ),
        el("p", { class: "muted small clamp-2" }, bank.description || "暂无描述"),
        el(
          "div",
          { class: "row small" },
          el("span", { class: "chip" }, `${bank.question_count} 道题`),
          el("span", { class: "chip" }, "错题 " + bank.wrong_count),
          bank.owner && window.API.isAdmin() ? el("span", { class: "chip" }, "用户：" + bank.owner) : null
        ),
        el(
          "div",
          { class: "row between" },
          el("span", { class: "faint xs" }, "更新于 " + fmtRelative(bank.updated_at)),
          el(
            "div",
            { class: "row", style: { gap: "8px" } },
            el(
              "button",
              { class: "btn btn-sm btn-ghost", onclick: (e) => { e.stopPropagation(); deleteBank(bank); } },
              icon("trash")
            ),
            el(
              "button",
              {
                class: "btn btn-sm btn-primary",
                onclick: (e) => { e.stopPropagation(); window.QB.navigate(`/banks/${bank.id}`); },
              },
              "进入", icon("arrowRight")
            )
          )
        )
      );
      grid.appendChild(card);
    }
    container.appendChild(grid);
  };

  function bankForm() {
    const name = el("input", { class: "input", placeholder: "例如：数据结构", maxlength: 100, required: true });
    const desc = el("textarea", { class: "textarea", rows: 3, placeholder: "题库说明（可选）", maxlength: 500 });
    const err = el("div", { class: "error-text" });
    modal({
      title: "新建题库",
      body: el("div", { class: "stack" },
        err,
        el("div", { class: "field" }, el("label", null, "题库名称"), name),
        el("div", { class: "field" }, el("label", null, "描述"), desc)),
      actions: [
        { label: "取消", class: "btn-ghost" },
        {
          label: "创建",
          class: "btn-primary",
          onClick: async (close) => {
            try {
              await API.post("/api/banks", { name: name.value.trim(), description: desc.value.trim() });
              toast("题库已创建", "success");
              close();
              window.QB.route();
            } catch (e) {
              err.textContent = e.message;
              return false;
            }
          },
        },
      ],
    });
  }

  async function deleteBank(bank) {
    const ok = await confirmDialog({
      title: "删除题库",
      message: "删除题库会同时删除其中的全部题目、关联的 AI 衍生题、答题记录、错题状态与考试记录。",
      detail: `题库「${bank.name}」当前包含 ${bank.question_count} 道题目。删除后不可恢复（仅能通过系统备份恢复）。`,
      confirmText: "确认删除",
      danger: true,
    });
    if (!ok) return;
    try {
      await API.del(`/api/banks/${bank.id}`, { confirm: true });
      toast("题库已删除", "success");
      window.QB.route();
    } catch (e) {
      toast(e.message, "error");
    }
  }

  /* ------------------------------------------------------------------ */
  /* bank detail                                                         */
  /* ------------------------------------------------------------------ */
  Pages.bankDetail = async function (container, ctx) {
    const bankId = Number(ctx.params[0]);
    const state = { type: "", q: "", page: 1, pageSize: 50 };
    container.appendChild(loadingSkeleton(2));
    let bank;
    try {
      bank = await API.get(`/api/banks/${bankId}`);
    } catch (e) {
      container.replaceChildren();
      container.appendChild(emptyState("题库不存在", e.message, el("a", { class: "btn", href: "#/" }, "返回题库")));
      return;
    }
    container.replaceChildren();
    window.QB.setHeader(
      bank.name,
      el("span", null, bank.kind === "derived" ? "AI 衍生专属题库" : (bank.description || "题库详情")),
      el(
        "div",
        { class: "row", style: { gap: "8px" } },
        el("button", { class: "btn btn-sm", onclick: () => startPractice(bank) }, icon("play"), "顺序刷题"),
        el("button", { class: "btn btn-sm", onclick: () => examDialog(bank) }, icon("exam"), "模拟考试"),
        bank.kind === "derived" ? null : el("button", { class: "btn btn-sm btn-primary", onclick: () => window.QB.navigate(`/banks/${bank.id}/questions/new`) }, icon("plus"), "添加题目"),
        el("button", { class: "btn btn-sm btn-ghost", onclick: () => deleteBank(bank) }, icon("trash"))
      )
    );

    const counts = bank.counts || {};
    const summary = el(
      "div",
      { class: "grid cols-4", style: { marginBottom: "18px" } },
      el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, Object.values(counts).reduce((a, b) => a + b, 0)), el("div", { class: "stat-label" }, "题目总数")),
      el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, counts.single || 0), el("div", { class: "stat-label" }, "单选题")),
      el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, (counts.multi || 0) + (counts.judge || 0)), el("div", { class: "stat-label" }, "多选 / 判断")),
      el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, bank.wrong || 0), el("div", { class: "stat-label" }, "活跃错题")),
      el("div", { class: "stat-card" }, el("div", { class: "stat-value" }, (counts.fill || 0) + (counts.short || 0)), el("div", { class: "stat-label" }, "填空 / 简答"))
    );
    container.appendChild(summary);

    const typeChips = el("div", { class: "tabs" });
    const search = el("input", { class: "input", placeholder: "搜索题干或解析", style: { maxWidth: "280px" } });
    const listWrap = el("div", { class: "stack-sm" });
    const pager = el("div", { class: "row between", style: { marginTop: "14px" } });
    const toolbar = el(
      "div",
      { class: "row between", style: { marginBottom: "12px" } },
      typeChips,
      el("div", { class: "row" }, search)
    );
    container.appendChild(toolbar);
    container.appendChild(listWrap);
    container.appendChild(pager);

    function renderTypeChips() {
      typeChips.replaceChildren();
      const chips = [{ key: "", label: "全部" }].concat(TYPE_ORDER.map((t) => ({ key: t, label: TYPE_LABELS[t] })));
      for (const c of chips) {
        typeChips.appendChild(
          el(
            "button",
            {
              class: "chip clickable" + (state.type === c.key ? " active" : ""),
              type: "button",
              onclick: () => { state.type = c.key; state.page = 1; renderTypeChips(); loadQuestions(); },
            },
            c.label
          )
        );
      }
    }

    let searchTimer = null;
    search.addEventListener("input", () => {
      clearTimeout(searchTimer);
      searchTimer = setTimeout(() => { state.q = search.value.trim(); state.page = 1; loadQuestions(); }, 300);
    });

    async function loadQuestions() {
      listWrap.replaceChildren(loadingSkeleton(2));
      const qs = new URLSearchParams({ page: state.page, page_size: state.pageSize });
      if (state.type) qs.set("type", state.type);
      if (state.q) qs.set("q", state.q);
      const data = await API.get(`/api/banks/${bank.id}/questions?${qs.toString()}`);
      listWrap.replaceChildren();
      if (!data.items.length) {
        listWrap.appendChild(emptyState(state.q || state.type ? "没有匹配的题目" : "题库中还没有题目", "添加题目后即可开始练习",
          el("button", { class: "btn btn-primary", onclick: () => window.QB.navigate(`/banks/${bank.id}/questions/new`) }, icon("plus"), "添加题目")));
      }
      for (const q of data.items) {
        const row = el(
          "div",
          { class: "list-item" },
          el(
            "div",
            { class: "list-main" },
            el(
              "div",
              { class: "row", style: { gap: "8px", marginBottom: "4px" } },
              typeBadge(q.type),
              sourceBadge(q.source_type),
              q.origin_question_id ? badge("来自原题 #" + q.origin_question_id, "badge-warning") : null,
              (q.knowledge_points || []).slice(0, 3).map((k) => el("span", { class: "chip" }, k))
            ),
            el("div", { class: "list-title", style: { whiteSpace: "normal" } }, q.stem),
            q.origin_stem ? el("div", { class: "list-sub" }, "原题：" + q.origin_stem) : null
          ),
          el(
            "div",
            { class: "row", style: { gap: "6px" } },
            q.source_type === "ai_derived" ? null : el(
              "button",
              { class: "btn btn-sm btn-ghost", onclick: () => window.QB.navigate(`/questions/${q.id}/edit`) },
              icon("edit"), "编辑"
            ),
            el(
              "button",
              { class: "btn btn-sm btn-ghost", onclick: () => deleteQuestion(q) },
              icon("trash")
            )
          )
        );
        listWrap.appendChild(row);
      }
      pager.replaceChildren();
      const total = data.total;
      const pages = Math.max(1, Math.ceil(total / state.pageSize));
      pager.appendChild(el("span", { class: "muted small" }, `共 ${total} 道题 · 第 ${state.page}/${pages} 页`));
      pager.appendChild(
        el("div", { class: "row" },
          el("button", { class: "btn btn-sm", disabled: state.page <= 1, onclick: () => { state.page--; loadQuestions(); } }, icon("arrowLeft"), "上一页"),
          el("button", { class: "btn btn-sm", disabled: state.page >= pages, onclick: () => { state.page++; loadQuestions(); } }, "下一页", icon("arrowRight")))
      );
    }

    async function deleteQuestion(q) {
      const ok = await confirmDialog({
        title: "删除题目",
        message: "删除题目会同时删除该题及其全部关联衍生题的答题记录与错题状态。",
        detail: q.stem.slice(0, 160) + (q.stem.length > 160 ? "…" : ""),
        confirmText: "确认删除",
        danger: true,
      });
      if (!ok) return;
      try {
        await API.del(`/api/questions/${q.id}`, { confirm: true });
        toast("题目已删除", "success");
        await loadQuestions();
      } catch (e) {
        toast(e.message, "error");
      }
    }

    renderTypeChips();
    await loadQuestions();
  };

  async function startPractice(bank) {
    try {
      const data = await API.post("/api/practice/sessions", { bank_id: bank.id });
      window.QB.navigate(`/practice/${data.id}`);
    } catch (e) {
      toast(e.message, "error");
    }
  }

  function examDialog(bank) {
    const count = el("input", { class: "input", type: "number", min: 1, max: 200, value: Math.min(20, bank.question_count || 1) });
    const minutes = el("input", { class: "input", type: "number", min: 1, max: 300, value: 30 });
    const err = el("div", { class: "error-text" });
    const total = Object.values(bank.counts || {}).reduce((a, b) => a + b, 0);
    modal({
      title: "开始模拟考试",
      body: el("div", { class: "stack" },
        err,
        el("p", { class: "muted small" }, `题库共有 ${total} 道题。若题量超过可用题目数，将自动调整并提示。`),
        el("div", { class: "field-row" },
          el("div", { class: "field" }, el("label", null, "题目数量"), count),
          el("div", { class: "field" }, el("label", null, "考试时长（分钟）"), minutes))),
      actions: [
        { label: "取消", class: "btn-ghost" },
        {
          label: "开始考试",
          class: "btn-primary",
          onClick: async (close) => {
            err.textContent = "";
            try {
              const data = await API.post("/api/exams", {
                bank_id: bank.id,
                question_count: Number(count.value),
                duration_minutes: Number(minutes.value),
              });
              if (data.adjusted) toast(`可用题目不足，题量已调整为 ${data.question_count} 道`, "warning");
              close();
              window.QB.navigate(`/exams/${data.id}`);
            } catch (e) {
              err.textContent = e.message;
              return false;
            }
          },
        },
      ],
    });
  }

  /* ------------------------------------------------------------------ */
  /* question editor                                                     */
  /* ------------------------------------------------------------------ */
  Pages.questionEdit = async function (container, ctx) {
    const isNew = /\/banks\/\d+\/questions\/new/.test(location.hash);
    const bankId = isNew ? Number(ctx.params[0]) : null;
    const questionId = isNew ? null : Number(ctx.params[0]);
    const model = {
      type: "single",
      options: [
        { key: "A", text: "" },
        { key: "B", text: "" },
        { key: "C", text: "" },
        { key: "D", text: "" },
      ],
      correctSingle: "A",
      correctMulti: [],
      judgeValue: true,
      blanks: [[""]],
      reference: "",
      criteria: "",
      caseSensitive: false,
    };
    let bank = null;
    if (!isNew) {
      const q = await API.get(`/api/questions/${questionId}`);
      bank = { id: q.bank_id, name: q.bank_name };
      model.type = q.type;
      model.stem = q.stem;
      model.explanation = q.explanation || "";
      model.knowledge = (q.knowledge_points || []).join(", ");
      model.criteria = q.grading_criteria || "";
      if (q.options && q.options.length) model.options = q.options.map((o) => ({ key: o.key, text: o.text }));
      if (q.type === "single") model.correctSingle = (q.answer && q.answer.choice) || (model.options[0] && model.options[0].key) || "A";
      if (q.type === "multi") model.correctMulti = (q.answer && q.answer.choices) || [];
      if (q.type === "judge") model.judgeValue = q.answer && q.answer.value === true;
      if (q.type === "fill") model.blanks = ((q.answer && q.answer.blanks) || [[""]]).map((b) => Array.isArray(b) ? b.slice() : [b]);
      if (q.answer && typeof q.answer.case_sensitive === "boolean") model.caseSensitive = q.answer.case_sensitive;
      model.caseSensitive = q.case_sensitive || model.caseSensitive;
      if (q.type === "short") model.reference = (q.answer && q.answer.reference) || "";
    } else {
      bank = await API.get(`/api/banks/${bankId}`);
    }
    window.QB.setHeader(
      isNew ? "新建题目" : "编辑题目",
      el("span", null, bank.name + (isNew ? "" : " · 保存后将重置该题及关联衍生题的历史答题记录")),
      el("a", { class: "btn btn-sm btn-ghost", href: `#/banks/${bank.id}` }, icon("arrowLeft"), "返回题库")
    );
    container.replaceChildren();

    const stem = el("textarea", { class: "textarea", rows: 3, placeholder: "请输入题干", value: model.stem || "" });
    const explanation = el("textarea", { class: "textarea", rows: 3, placeholder: "答案解析（可选）", value: model.explanation || "" });
    const knowledge = el("input", { class: "input", placeholder: "知识点 / 标签，用逗号分隔", value: model.knowledge || "" });
    const criteria = el("textarea", { class: "textarea", rows: 2, placeholder: "简答题评分标准（可选）", value: model.criteria || "" });
    const caseSensitive = el("input", { type: "checkbox", checked: model.caseSensitive });
    const answerArea = el("div", { class: "stack-sm" });
    const typeSelect = el(
      "select",
      { class: "select" },
      TYPE_ORDER.map((t) => el("option", { value: t, selected: model.type === t }, TYPE_LABELS[t]))
    );
    const optionsArea = el("div", { class: "stack-sm" });
    const err = el("div", { class: "error-text" });

    function renderOptions() {
      optionsArea.replaceChildren();
      if (model.type !== "single" && model.type !== "multi") return;
      const wrap = el("div", { class: "stack-sm" });
      model.options.forEach((opt, idx) => {
        wrap.appendChild(
          el(
            "div",
            { class: "row" },
            el("span", { class: "option-key" }, opt.key),
            el("input", {
              class: "input grow", value: opt.text, placeholder: "选项内容",
              oninput: (e) => { opt.text = e.target.value; },
            }),
            el("button", {
              class: "btn btn-sm btn-ghost", type: "button",
              onclick: () => {
                if (model.options.length <= 2) return toast("至少保留 2 个选项", "warning");
                model.options.splice(idx, 1);
                model.options.forEach((o, i) => (o.key = String.fromCharCode(65 + i)));
                renderOptions();
                renderAnswer();
              },
            }, icon("trash"))
          )
        );
      });
      wrap.appendChild(
        el("button", {
          class: "btn btn-sm", type: "button",
          disabled: model.options.length >= 10,
          onclick: () => {
            model.options.push({ key: String.fromCharCode(65 + model.options.length), text: "" });
            renderOptions();
            renderAnswer();
          },
        }, icon("plus"), "添加选项")
      );
      optionsArea.appendChild(wrap);
    }

    function renderAnswer() {
      answerArea.replaceChildren();
      if (model.type === "single" || model.type === "multi") {
        if (model.type === "single") {
          if (!model.options.some((o) => o.key === model.correctSingle)) model.correctSingle = model.options[0] && model.options[0].key;
          const select = el(
            "select",
            { class: "select", onchange: (e) => { model.correctSingle = e.target.value; } },
            model.options.map((o) => el("option", { value: o.key, selected: o.key === model.correctSingle }, `${o.key}. ${o.text || "（未填写）"}`))
          );
          answerArea.appendChild(el("div", { class: "field" }, el("label", null, "正确答案"), select));
        } else {
          const wrap = el("div", { class: "row" });
          model.options.forEach((o) => {
            const checked = model.correctMulti.includes(o.key);
            const box = el("input", { type: "checkbox", checked,
              onchange: (e) => {
                if (e.target.checked) { if (!model.correctMulti.includes(o.key)) model.correctMulti.push(o.key); }
                else model.correctMulti = model.correctMulti.filter((k) => k !== o.key);
              } });
            wrap.appendChild(el("label", { class: "check chip" }, box, `${o.key}. ${o.text || "（未填写）"}`));
          });
          answerArea.appendChild(el("div", { class: "field" }, el("label", null, "正确答案（多选）"), wrap));
        }
      } else if (model.type === "judge") {
        const wrap = el("div", { class: "row" });
        [true, false].forEach((v) => {
          const box = el("input", { type: "radio", name: "judge", checked: model.judgeValue === v,
            onchange: () => { model.judgeValue = v; } });
          wrap.appendChild(el("label", { class: "check chip" }, box, v ? "正确" : "错误"));
        });
        answerArea.appendChild(el("div", { class: "field" }, el("label", null, "正确答案"), wrap));
      } else if (model.type === "fill") {
        const list = el("div", { class: "stack-sm" });
        model.blanks.forEach((blank, idx) => {
          list.appendChild(
            el(
              "div",
              { class: "row" },
              el("span", { class: "chip" }, "第 " + (idx + 1) + " 空"),
              el("input", {
                class: "input grow",
                placeholder: "可接受答案，用逗号分隔（如：答案,同义词）",
                value: blank.join(", "),
                oninput: (e) => { model.blanks[idx] = e.target.value.split(/[,，、]/).map((s) => s.trim()).filter(Boolean); },
              }),
              el("button", { class: "btn btn-sm btn-ghost", type: "button",
                onclick: () => {
                  if (model.blanks.length <= 1) return toast("至少保留一个空", "warning");
                  model.blanks.splice(idx, 1);
                  renderAnswer();
                } }, icon("trash"))
            )
          );
        });
        list.appendChild(el("button", { class: "btn btn-sm", type: "button",
          disabled: model.blanks.length >= 10,
          onclick: () => { model.blanks.push([""]); renderAnswer(); } }, icon("plus"), "添加空"));
        answerArea.appendChild(list);
        answerArea.appendChild(el("label", { class: "check" }, caseSensitive, "英文区分大小写"));
        answerArea.appendChild(el("p", { class: "help" }, "判分时会去除首尾空格、忽略中英文标点差异与英文大小写（除非勾选）。"));
      } else if (model.type === "short") {
        model.reference = model.reference || "";
        const ref = el("textarea", { class: "textarea", rows: 4, placeholder: "参考答案", value: model.reference,
          oninput: (e) => { model.reference = e.target.value; } });
        answerArea.appendChild(el("div", { class: "field" }, el("label", null, "参考答案"), ref));
        answerArea.appendChild(el("div", { class: "field" }, el("label", null, "评分标准"), criteria));
        answerArea.appendChild(el("p", { class: "help" }, "简答题由用户的 AI 配置评分；未单独配置时使用系统默认评分指引。"));
      }
    }

    typeSelect.addEventListener("change", () => {
      model.type = typeSelect.value;
      if (model.type === "fill" && (!model.blanks || !model.blanks.length)) model.blanks = [[""]];
      renderOptions();
      renderAnswer();
    });

    const form = el(
      "form",
      { class: "card stack", novalidate: true },
      err,
      el("div", { class: "field-row" },
        el("div", { class: "field" }, el("label", null, "题型"), typeSelect),
        el("div", { class: "field" }, el("label", null, "知识点 / 标签"), knowledge)),
      el("div", { class: "field" }, el("label", null, "题干"), stem),
      optionsArea,
      el("div", { class: "field" }, el("label", null, "答案设置"), answerArea),
      el("div", { class: "field" }, el("label", null, "解析"), explanation),
      el("div", { class: "row end" },
        el("a", { class: "btn btn-ghost", href: `#/banks/${bank.id}` }, "取消"),
        el("button", { class: "btn btn-primary", type: "submit" }, "保存题目"))
    );
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      err.textContent = "";
      const payload = {
        type: model.type,
        stem: stem.value.trim(),
        explanation: explanation.value.trim(),
        knowledge_points: knowledge.value.split(/[,，、]/).map((s) => s.trim()).filter(Boolean),
        grading_criteria: criteria.value.trim(),
        case_sensitive: caseSensitive.checked,
      };
      if (!payload.stem) { err.textContent = "请填写题干"; return; }
      if (model.type === "single" || model.type === "multi") {
        if (model.options.length < 2) { err.textContent = "至少需要 2 个选项"; return; }
        if (model.options.some((o) => !o.text.trim())) { err.textContent = "选项内容不能为空"; return; }
        payload.options = model.options.map((o) => ({ key: o.key, text: o.text.trim() }));
        payload.answer = model.type === "single" ? { choice: model.correctSingle } : { choices: model.correctMulti.slice().sort() };
        if (model.type === "multi" && !model.correctMulti.length) { err.textContent = "请选择至少一个正确选项"; return; }
      } else if (model.type === "judge") {
        payload.answer = { value: model.judgeValue };
      } else if (model.type === "fill") {
        const blanks = model.blanks.map((b) => b.filter((x) => x.trim()));
        if (blanks.some((b) => !b.length)) { err.textContent = "每个空至少需要一个可接受答案"; return; }
        payload.answer = { blanks, case_sensitive: caseSensitive.checked };
      } else if (model.type === "short") {
        if (!model.reference.trim()) { err.textContent = "请填写参考答案"; return; }
        payload.answer = { reference: model.reference.trim() };
      }
      const btn = form.querySelector('button[type="submit"]');
      btn.disabled = true;
      try {
        if (isNew) {
          await API.post(`/api/banks/${bank.id}/questions`, payload);
          toast("题目已创建", "success");
        } else {
          await API.patch(`/api/questions/${questionId}`, payload);
          toast("题目已保存，历史答题记录已重置", "success");
        }
        window.QB.navigate(`/banks/${bank.id}`);
      } catch (e2) {
        err.textContent = e2.message;
      } finally {
        btn.disabled = false;
      }
    });

    renderOptions();
    renderAnswer();
    container.appendChild(form);
    stem.focus();
  };
})();
