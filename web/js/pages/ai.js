/* qbank pages: AI text generation, preview, config */
(function () {
  "use strict";
  const { el, icon, toast, badge, typeBadge, modal, emptyState, loadingSkeleton, fmtRelative, TYPE_LABELS } = window.UI;
  const API = window.API;
  const Pages = (window.Pages = window.Pages || {});

  /* ------------------------------------------------------------------ */
  /* generate from text                                                  */
  /* ------------------------------------------------------------------ */
  Pages.aiGenerate = async function (container) {
    window.QB.setHeader("AI 生成题库", "上传 TXT / MD 文本，生成结果先预览、确认后入库",
      el("a", { class: "btn btn-sm", href: "#/ai/config" }, icon("key"), "AI 配置"));
    if (!API.state.aiConfigured) {
      container.replaceChildren(emptyState("尚未配置 AI 服务", "生成题库需要可用的 AI 配置（Base URL、API Key、模型名）",
        el("a", { class: "btn btn-primary", href: "#/ai/config" }, icon("key"), "去配置 AI")));
      return;
    }
    const banks = (await API.get("/api/banks")).filter((b) => b.kind === "normal");
    const fileInput = el("input", { type: "file", accept: ".txt,.md,text/plain,text/markdown", class: "input" });
    const textArea = el("textarea", { class: "textarea", rows: 6, placeholder: "也可以直接粘贴知识点或题目文本（不超过 1 MB）" });
    const count = el("input", { class: "input", type: "number", min: 1, max: 100, value: 10 });
    const newBankName = el("input", { class: "input", placeholder: "新题库名称", value: "", hidden: true });
    const bankSelect = el("select", { class: "select" },
      banks.map((b) => el("option", { value: String(b.id) }, `${b.name}（${b.question_count} 题）`)),
      el("option", { value: "new" }, "＋ 新建题库"));
    const keepFile = el("input", { type: "checkbox" });
    const types = ["single", "multi", "judge", "fill", "short"];
    const typeChecks = types.map((t) => {
      const box = el("input", { type: "checkbox", checked: t !== "short" });
      return { t, box, label: el("label", { class: "check chip" }, box, TYPE_LABELS[t]) };
    });
    let fileContent = null;
    let fileName = "资料.txt";
    const fileInfo = el("div", { class: "help" });
    fileInput.addEventListener("change", () => {
      const file = fileInput.files && fileInput.files[0];
      fileContent = null;
      if (!file) { fileInfo.textContent = ""; return; }
      if (!/\.(txt|md)$/i.test(file.name)) {
        toast("仅支持 .txt 或 .md 文件", "error");
        fileInput.value = "";
        return;
      }
      if (file.size > 1024 * 1024) {
        toast("文件不能超过 1 MB", "error");
        fileInput.value = "";
        return;
      }
      const reader = new FileReader();
      reader.onload = () => {
        fileContent = String(reader.result || "");
        fileName = file.name;
        fileInfo.textContent = `已读取 ${file.name}（${(file.size / 1024).toFixed(1)} KB）`;
      };
      reader.readAsText(file, "utf-8");
    });
    if (!banks.length) bankSelect.value = "new";
    bankSelect.addEventListener("change", () => { newBankName.hidden = bankSelect.value !== "new"; });

    const err = el("div", { class: "error-text" });
    const submit = el("button", { class: "btn btn-primary" }, icon("sparkles"), "开始生成");
    submit.addEventListener("click", async () => {
      err.textContent = "";
      const content = fileContent !== null ? fileContent : textArea.value;
      if (!content || !content.trim()) { err.textContent = "请上传文件或粘贴文本内容"; return; }
      if (content.length > 1024 * 1024) { err.textContent = "内容不能超过 1 MB"; return; }
      const chosen = typeChecks.filter((c) => c.box.checked).map((c) => c.t);
      if (!chosen.length) { err.textContent = "请选择至少一种题型"; return; }
      const body = {
        filename: fileContent !== null ? fileName : "粘贴文本.txt",
        content,
        count: Number(count.value),
        types: chosen,
        keep_file: keepFile.checked,
      };
      if (bankSelect.value === "new") {
        body.bank_name = newBankName.value.trim() || "AI 生成题库";
      } else {
        body.bank_id = Number(bankSelect.value);
      }
      submit.disabled = true;
      submit.textContent = "提交中…";
      try {
        const data = await API.post("/api/ai/generate/text", body);
        toast("生成任务已提交，正在后台生成", "success");
        window.QB.navigate(`/ai/tasks/${data.task_id}`);
      } catch (e) {
        err.textContent = e.message;
        submit.disabled = false;
        submit.textContent = "开始生成";
      }
    });

    container.replaceChildren(el("div", { class: "grid cols-2" },
      el("section", { class: "card stack" },
        el("h2", null, "资料来源"),
        el("div", { class: "field" }, el("label", null, "上传 TXT / MD（≤ 1 MB）"), fileInput),
        fileInfo,
        el("div", { class: "field" }, el("label", null, "或直接粘贴文本"), textArea),
        el("label", { class: "check" }, keepFile, "保留上传的源文件（默认生成结束后删除临时文件）")),
      el("section", { class: "card stack" },
        el("h2", null, "生成设置"),
        err,
        el("div", { class: "field" }, el("label", null, "目标题库"), bankSelect, newBankName),
        el("div", { class: "field" }, el("label", null, "题目数量（1-100）"), count),
        el("div", { class: "field" }, el("label", null, "题型（可混合）"),
          el("div", { class: "row" }, typeChecks.map((c) => c.label))),
        el("div", { class: "panel" },
          el("div", { class: "row" }, icon("info"), el("strong", null, "生成流程")),
          el("p", { class: "muted small", style: { marginBottom: 0 } },
            "AI 生成结果不会直接入库：先进入预览，可逐题编辑、删除，确认后仅将保留的题目保存到题库。生成失败或取消都不会入库。")),
        el("div", { class: "row end" }, submit))));
  };

  /* ------------------------------------------------------------------ */
  /* task preview                                                        */
  /* ------------------------------------------------------------------ */
  Pages.aiTask = async function (container, ctx) {
    const taskId = Number(ctx.params[0]);
    window.QB.setHeader("生成预览", el("span", null, "任务 #" + taskId),
      el("a", { class: "btn btn-sm btn-ghost", href: "#/ai/generate" }, icon("arrowLeft"), "返回生成"));
    let timer = null;
    let current = null;

    async function load() {
      let task;
      try {
        task = await API.get(`/api/ai/tasks/${taskId}`);
      } catch (e) {
        container.replaceChildren(emptyState("任务不存在", e.message, el("a", { class: "btn", href: "#/ai/generate" }, "返回")));
        return;
      }
      current = task;
      render(task);
      const active = task.status === "pending" || task.status === "running";
      if (active && !timer) {
        timer = setInterval(async () => {
          try {
            const next = await API.get(`/api/ai/tasks/${taskId}`);
            current = next;
            render(next);
            if (next.status !== "pending" && next.status !== "running") {
              clearInterval(timer);
              timer = null;
            }
          } catch (e) {
            clearInterval(timer);
            timer = null;
          }
        }, 1500);
      }
      if (!active && timer) { clearInterval(timer); timer = null; }
    }
    window.addEventListener("hashchange", () => { if (timer) clearInterval(timer); }, { once: true });

    function render(task) {
      container.replaceChildren();
      const pct = task.total ? Math.round((task.progress / task.total) * 100) : 0;
      const header = el("div", { class: "card stack" },
        el("div", { class: "row between" },
          el("div", { class: "row" },
            el("strong", null, task.kind === "derive" ? "AI 衍生题" : "AI 文本生成"),
            task.status === "success" ? badge("已完成", "badge-success")
              : task.status === "failed" ? badge("失败", "badge-danger")
              : task.status === "cancelled" ? badge("已取消", "badge-muted")
              : badge("生成中", "badge-warning")),
          (task.status === "pending" || task.status === "running")
            ? el("button", { class: "btn btn-sm btn-danger", onclick: cancel }, "取消任务") : null),
        el("div", { class: "row between small" },
          el("span", { class: "muted" }, `进度 ${task.progress} / ${task.total}`),
          el("span", { class: "faint" }, fmtRelative(task.created_at))),
        el("div", { class: "progress" }, el("span", { style: { width: pct + "%" } })),
        task.error ? el("div", { class: "error-text" }, task.error) : null,
        (task.status === "success" && task.items.length) ? el("div", { class: "row between" },
          el("span", { class: "muted small" }, `共 ${task.items.length} 道题待确认入库`),
          el("button", { class: "btn btn-primary", onclick: confirmImport }, icon("check"), "确认入库")) : null);
      container.appendChild(header);
      if (task.status === "success" && task.items.length) {
        const list = el("div", { class: "stack-sm", style: { marginTop: "16px" } });
        task.items.forEach((item, i) => list.appendChild(renderItem(item, i, task)));
        container.appendChild(list);
      } else if (task.status === "failed") {
        container.appendChild(emptyState("生成失败", task.error || "请稍后重试",
          el("a", { class: "btn btn-primary", href: "#/ai/generate" }, icon("refresh"), "重新生成")));
      } else if (task.status === "cancelled") {
        container.appendChild(emptyState("任务已取消", "生成结果已丢弃，不会入库",
          el("a", { class: "btn btn-primary", href: "#/ai/generate" }, "重新生成")));
      }
    }

    function renderItem(item, index, task) {
      return el("article", { class: "card stack-sm" },
        el("div", { class: "row between" },
          el("div", { class: "row" }, typeBadge(item.type),
            item.origin_question_id ? badge("来源原题 #" + item.origin_question_id, "badge-warning") : null),
          el("div", { class: "row" },
            el("button", { class: "btn btn-sm btn-ghost", onclick: () => editItem(item, index) }, icon("edit"), "编辑"),
            el("button", { class: "btn btn-sm btn-ghost", onclick: () => removeItem(index) }, icon("trash")))),
        el("div", { class: "question-stem", style: { whiteSpace: "pre-wrap" } }, item.stem),
        (item.options || []).length ? el("div", { class: "stack-sm" },
          item.options.map((o) => el("div", { class: "panel small" }, `${o.key}. ${o.text}`))) : null,
        el("div", { class: "result-answer" },
          el("div", { class: "xs muted" }, "正确答案"),
          el("div", null, window.Answers.summary(item.type, item.answer, item))),
        item.explanation ? el("div", { class: "origin-box" }, "解析：" + item.explanation) : null);
    }

    async function cancel() {
      try {
        await API.post(`/api/ai/tasks/${taskId}/cancel`);
        toast("已请求取消任务", "success");
      } catch (e) {
        toast(e.message, "error");
      }
    }

    async function confirmImport() {
      const ok = await window.UI.confirmDialog({
        title: "确认入库",
        message: `将把当前预览中保留的 ${current.items.length} 道题目保存到题库。确认后不可再修改预览。`,
        confirmText: "确认入库",
      });
      if (!ok) return;
      try {
        const data = await API.post(`/api/ai/tasks/${taskId}/confirm`);
        toast(`已入库 ${data.created} 道题目${data.skipped ? `，跳过 ${data.skipped} 道无效题目` : ""}`, "success");
        window.QB.navigate(`/banks/${data.bank_id}`);
      } catch (e) {
        toast(e.message, "error");
      }
    }

    async function removeItem(index) {
      const ok = await window.UI.confirmDialog({ title: "删除该题", message: "确认从预览中删除这道题？", confirmText: "删除", danger: true });
      if (!ok) return;
      try {
        await API.del(`/api/ai/tasks/${taskId}/items/${index}`);
        toast("已删除", "success");
        await load();
      } catch (e) {
        toast(e.message, "error");
      }
    }

    function editItem(item, index) {
      const stem = el("textarea", { class: "textarea", rows: 3, value: item.stem });
      const explanation = el("textarea", { class: "textarea", rows: 3, value: item.explanation || "" });
      const knowledge = el("input", { class: "input", value: (item.knowledge_points || []).join(", ") });
      const answerHost = el("div", { class: "panel" });
      const state = { answer: JSON.parse(JSON.stringify(item.answer || {})), options: (item.options || []).map((o) => ({ ...o })) };
      const err = el("div", { class: "error-text" });

      function renderAnswerEditor() {
        answerHost.replaceChildren();
        if (item.type === "single") {
          answerHost.appendChild(el("div", { class: "field" }, el("label", null, "正确答案（选项标识）"),
            el("select", { class: "select", onchange: (e) => { state.answer.choice = e.target.value; } },
              state.options.map((o) => el("option", { value: o.key, selected: state.answer.choice === o.key }, `${o.key}. ${o.text}`)))));
        } else if (item.type === "multi") {
          const chosen = new Set(state.answer.choices || []);
          answerHost.appendChild(el("div", { class: "field" }, el("label", null, "正确答案（多选）"),
            el("div", { class: "row" }, state.options.map((o) => el("label", { class: "check chip" },
              el("input", { type: "checkbox", checked: chosen.has(o.key), onchange: (e) => {
                if (e.target.checked) chosen.add(o.key); else chosen.delete(o.key);
                state.answer.choices = Array.from(chosen).sort();
              } }), `${o.key}. ${o.text}`)))));
        } else if (item.type === "judge") {
          answerHost.appendChild(el("label", { class: "check" },
            el("input", { type: "checkbox", checked: state.answer.value === true,
              onchange: (e) => { state.answer.value = e.target.checked; } }), "正确答案为「正确」"));
        } else if (item.type === "fill") {
          const blanks = (state.answer.blanks || []).map((b) => (Array.isArray(b) ? b : [b]));
          answerHost.appendChild(el("div", { class: "stack-sm" }, blanks.map((b, i) =>
            el("div", { class: "field" }, el("label", null, `第 ${i + 1} 空可接受答案（逗号分隔）`),
              el("input", { class: "input", value: b.join(", "), oninput: (e) => {
                blanks[i] = e.target.value.split(/[,，、]/).map((s) => s.trim()).filter(Boolean);
                state.answer.blanks = blanks;
              } })))));
        } else if (item.type === "short") {
          answerHost.appendChild(el("div", { class: "field" }, el("label", null, "参考答案"),
            el("textarea", { class: "textarea", rows: 3, value: state.answer.reference || "",
              oninput: (e) => { state.answer.reference = e.target.value; } })));
        }
      }
      renderAnswerEditor();
      modal({
        title: "编辑生成题目", wide: true,
        body: el("div", { class: "stack" }, err,
          el("div", { class: "field" }, el("label", null, "题干"), stem),
          (item.type === "single" || item.type === "multi") ? el("div", { class: "field" }, el("label", null, "选项"),
            el("div", { class: "stack-sm" }, state.options.map((o, i) => el("div", { class: "row" },
              el("span", { class: "option-key" }, o.key),
              el("input", { class: "input grow", value: o.text,
                oninput: (e) => { state.options[i].text = e.target.value; } }))))) : null,
          el("div", { class: "field" }, el("label", null, "答案"), answerHost),
          el("div", { class: "field" }, el("label", null, "解析"), explanation),
          el("div", { class: "field" }, el("label", null, "知识点（逗号分隔）"), knowledge)),
        actions: [
          { label: "取消", class: "btn-ghost" },
          {
            label: "保存修改", class: "btn-primary",
            onClick: async (close) => {
              err.textContent = "";
              if (!stem.value.trim()) { err.textContent = "题干不能为空"; return false; }
              const payload = {
                type: item.type,
                stem: stem.value.trim(),
                explanation: explanation.value.trim(),
                knowledge_points: knowledge.value.split(/[,，、]/).map((s) => s.trim()).filter(Boolean),
                answer: state.answer,
                options: item.type === "single" || item.type === "multi" ? state.options : undefined,
              };
              try {
                await API.patch(`/api/ai/tasks/${taskId}/items/${index}`, payload);
                toast("题目已更新", "success");
                close();
                await load();
              } catch (e) {
                err.textContent = e.message;
                return false;
              }
            },
          },
        ],
      });
    }

    await load();
  };

  /* ------------------------------------------------------------------ */
  /* AI configuration                                                    */
  /* ------------------------------------------------------------------ */
  Pages.aiConfig = async function (container) {
    window.QB.setHeader("AI 配置", "OpenAI 兼容协议 · 密钥在服务端加密保存",
      el("a", { class: "btn btn-sm btn-ghost", href: "#/ai/generate" }, icon("sparkles"), "去生成题库"));
    container.replaceChildren(loadingSkeleton(1));
    const cfg = await API.get("/api/ai/config");
    container.replaceChildren();
    const baseUrl = el("input", { class: "input", value: cfg.base_url || "", placeholder: "https://api.openai.com/v1" });
    const model = el("input", { class: "input", value: cfg.model || "", placeholder: "gpt-4o-mini" });
    const apiKey = el("input", { class: "input", type: "password", placeholder: cfg.configured ? "留空则保留现有密钥" : "sk-…", autocomplete: "off" });
    const enabled = el("input", { type: "checkbox", checked: cfg.enabled !== false });
    const err = el("div", { class: "error-text" });
    const statusBox = el("div", { class: "panel" },
      cfg.configured
        ? el("div", { class: "stack-sm" },
            el("div", { class: "row" }, badge("已配置", "badge-success"), badge(cfg.source === "admin" ? "管理员配置" : "我的配置", "badge-info")),
            el("div", { class: "small muted" }, `Base URL：${cfg.base_url}`),
            el("div", { class: "small muted" }, `模型：${cfg.model}`),
            el("div", { class: "small muted" }, `API Key：${cfg.key_mask || "****"}`))
        : el("div", { class: "row" }, icon("alert"), el("span", null, "尚未配置 AI 服务，生成题库与简答题评分不可用")));

    const save = el("button", { class: "btn btn-primary" }, "保存配置");
    save.addEventListener("click", async () => {
      err.textContent = "";
      if (!baseUrl.value.trim() || !model.value.trim()) { err.textContent = "请填写 Base URL 与模型名称"; return; }
      save.disabled = true;
      try {
        const body = { base_url: baseUrl.value.trim(), model: model.value.trim(), enabled: enabled.checked };
        if (apiKey.value.trim()) body.api_key = apiKey.value.trim();
        await API.put("/api/ai/config", body);
        toast("AI 配置已保存", "success");
        await API.loadMe();
        window.QB.route();
      } catch (e) {
        err.textContent = e.message;
        save.disabled = false;
      }
    });
    const test = el("button", { class: "btn" }, icon("refresh"), "测试连接");
    test.addEventListener("click", async () => {
      test.disabled = true;
      test.textContent = "测试中…";
      try {
        const data = await API.post("/api/ai/config/test");
        toast("连接成功：" + (data.message || "ok"), "success");
      } catch (e) {
        toast(e.message, "error", 5000);
      } finally {
        test.disabled = false;
        test.textContent = "测试连接";
      }
    });
    const remove = el("button", { class: "btn btn-ghost btn-danger" }, "删除我的配置");
    remove.addEventListener("click", async () => {
      const ok = await window.UI.confirmDialog({ title: "删除 AI 配置", message: "删除后将回退到管理员配置（若存在）。确定删除？", confirmText: "删除", danger: true });
      if (!ok) return;
      try {
        await API.del("/api/ai/config");
        toast("已删除个人配置", "success");
        await API.loadMe();
        window.QB.route();
      } catch (e) { toast(e.message, "error"); }
    });

    container.appendChild(el("div", { class: "grid cols-2" },
      el("section", { class: "card stack" },
        el("h2", null, "服务配置"),
        err,
        el("div", { class: "field" }, el("label", null, "Base URL（仅允许公网 HTTPS）"), baseUrl),
        el("div", { class: "field" }, el("label", null, "模型名称"), model),
        el("div", { class: "field" }, el("label", null, "API Key"), apiKey),
        el("label", { class: "check" }, enabled, "启用该配置"),
        el("div", { class: "row end" }, remove, test, save)),
      el("section", { class: "card stack" },
        el("h2", null, "当前状态"), statusBox,
        el("div", { class: "panel stack-sm" },
          el("div", { class: "row" }, icon("shield"), el("strong", null, "安全说明")),
          el("p", { class: "muted small", style: { marginBottom: 0 } },
            "API Key 使用 AES-256-GCM 加密后存储，前端只显示掩码；服务端禁止访问内网、环回、链路本地与云元数据地址，并在 DNS 解析后再次校验目标地址。AI 调用日志不会记录密钥或敏感请求头。")),
        el("div", { class: "panel stack-sm" },
          el("div", { class: "row" }, icon("info"), el("strong", null, "说明")),
          el("p", { class: "muted small", style: { marginBottom: 0 } },
            "管理员可以为你设置 AI 配置，你也可以用自己的配置覆盖；管理员可选择强制覆盖你的自定义配置。未配置时相关功能会提示先配置 AI。")))));
  };
})();
