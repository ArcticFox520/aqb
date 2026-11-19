/* qbank pages: admin console */
(function () {
  "use strict";
  const { el, icon, toast, badge, modal, confirmDialog, emptyState, loadingSkeleton, fmtDateTime, fmtRelative, TYPE_LABELS } = window.UI;
  const API = window.API;
  const Pages = (window.Pages = window.Pages || {});

  const TABS = [
    ["overview", "概览"],
    ["users", "用户"],
    ["banks", "题库"],
    ["appeals", "申诉"],
    ["logs", "AI 日志"],
    ["tasks", "生成任务"],
    ["events", "异常"],
    ["audit", "审计"],
    ["data", "导出与备份"],
  ];

  Pages.admin = async function (container) {
    window.QB.setHeader("管理后台", "用户、题库、申诉、AI 记录与数据管理", null);
    let active = "overview";
    const tabBar = el("div", { class: "tabs", style: { marginBottom: "16px" } });
    const body = el("div");
    container.replaceChildren(tabBar, body);

    function renderTabs() {
      tabBar.replaceChildren();
      for (const [key, label] of TABS) {
        tabBar.appendChild(el("button", {
          class: "chip clickable" + (active === key ? " active" : ""), type: "button",
          onclick: () => { active = key; renderTabs(); show(key); },
        }, label));
      }
    }

    function show(key) {
      body.replaceChildren(loadingSkeleton(2));
      const fn = {
        overview: overviewTab, users: usersTab, banks: banksTab, appeals: appealsTab,
        logs: logsTab, tasks: tasksTab, events: eventsTab, audit: auditTab, data: dataTab,
      }[key];
      fn(body).catch((e) => {
        body.replaceChildren(window.UI.errorBox(e));
      });
    }

    renderTabs();
    show(active);
  };

  /* ------------------------------------------------------------------ */
  async function overviewTab(body) {
    const o = await API.get("/api/admin/overview");
    const card = (v, label) => el("div", { class: "stat-card" },
      el("div", { class: "stat-value" }, String(v)), el("div", { class: "stat-label" }, label));
    body.replaceChildren(el("div", { class: "grid cols-4" },
      card(o.users, "用户总数"), card(o.active_users, "正常用户"), card(o.banks, "题库总数"),
      card(o.questions, "题目总数"), card(o.attempts, "答题记录"), card(o.pending_appeals, "待处理申诉"),
      card(o.tasks_running, "进行中生成任务"), card(o.ai_failures_24h, "24h AI 失败"),
      card(o.events_7d, "7 天异常事件")));
  }

  async function usersTab(body) {
    const search = el("input", { class: "input", placeholder: "搜索用户名", style: { maxWidth: "240px" } });
    const createBtn = el("button", { class: "btn btn-primary" }, icon("plus"), "创建用户");
    const host = el("div");
    body.replaceChildren(el("div", { class: "row between", style: { marginBottom: "12px" } }, search, createBtn), host);

    async function load() {
      host.replaceChildren(loadingSkeleton(2));
      const data = await API.get(`/api/admin/users?q=${encodeURIComponent(search.value.trim())}&page_size=100`);
      host.replaceChildren();
      host.appendChild(el("div", { class: "table-wrap card flush" }, el("table", { class: "table" },
        el("thead", null, el("tr", null, ["用户", "角色", "状态", "数据", "创建时间", "操作"].map((h) => el("th", null, h)))),
        el("tbody", null, data.items.map((u) => el("tr", null,
          el("td", null, el("div", { class: "row" }, el("div", { class: "avatar" }, u.username.slice(0, 1)),
            el("div", null, el("strong", null, u.username), el("div", { class: "xs muted" }, "#" + u.id)))),
          el("td", null, u.role === "admin" ? badge("管理员", "badge-info") : badge("用户", "badge-muted")),
          el("td", null, u.status === "active" ? badge("正常", "badge-success") : badge("已禁用", "badge-danger")),
          el("td", null, el("div", { class: "xs muted" }, `${u.bank_count} 题库 · ${u.question_count} 题`,
            el("br"), `${u.attempt_count} 答题 · ${u.wrong_count} 错题`)),
          el("td", null, fmtDateTime(u.created_at)),
          el("td", null, el("div", { class: "row", style: { gap: "6px" } },
            el("button", { class: "btn btn-sm btn-ghost", onclick: () => toggleStatus(u) }, u.status === "active" ? "禁用" : "启用"),
            el("button", { class: "btn btn-sm btn-ghost", onclick: () => resetPassword(u) }, "重置密码"),
            el("button", { class: "btn btn-sm btn-ghost", onclick: () => setAiConfig(u) }, "AI 配置"),
            el("button", { class: "btn btn-sm btn-ghost", onclick: () => deleteUser(u) }, icon("trash"))))))))));
    }

    let timer = null;
    search.addEventListener("input", () => { clearTimeout(timer); timer = setTimeout(load, 300); });
    createBtn.addEventListener("click", createUser);

    async function toggleStatus(u) {
      try {
        await API.patch(`/api/admin/users/${u.id}`, { status: u.status === "active" ? "disabled" : "active" });
        toast(u.status === "active" ? "用户已禁用" : "用户已启用", "success");
        await load();
      } catch (e) { toast(e.message, "error"); }
    }

    function resetPassword(u) {
      const pw = el("input", { class: "input", type: "text", placeholder: "新密码（至少 8 位）" });
      const err = el("div", { class: "error-text" });
      modal({
        title: "重置密码 · " + u.username,
        body: el("div", { class: "stack" }, err, el("div", { class: "field" }, el("label", null, "新密码"), pw),
          el("p", { class: "help" }, "重置后该用户所有登录会话将失效。")),
        actions: [{ label: "取消", class: "btn-ghost" }, {
          label: "确认重置", class: "btn-primary",
          onClick: async (close) => {
            if (pw.value.length < 8) { err.textContent = "密码至少 8 位"; return false; }
            try {
              await API.patch(`/api/admin/users/${u.id}`, { password: pw.value });
              toast("密码已重置", "success"); close();
            } catch (e) { err.textContent = e.message; return false; }
          },
        }],
      });
    }

    function createUser() {
      const name = el("input", { class: "input", placeholder: "用户名（字母数字 _ - .）" });
      const pw = el("input", { class: "input", type: "text", placeholder: "初始密码（至少 8 位）" });
      const role = el("select", { class: "select" }, el("option", { value: "user" }, "普通用户"), el("option", { value: "admin" }, "管理员"));
      const err = el("div", { class: "error-text" });
      modal({
        title: "创建用户",
        body: el("div", { class: "stack" }, err,
          el("div", { class: "field" }, el("label", null, "用户名"), name),
          el("div", { class: "field" }, el("label", null, "初始密码"), pw),
          el("div", { class: "field" }, el("label", null, "角色"), role)),
        actions: [{ label: "取消", class: "btn-ghost" }, {
          label: "创建", class: "btn-primary",
          onClick: async (close) => {
            try {
              await API.post("/api/admin/users", { username: name.value.trim(), password: pw.value, role: role.value });
              toast("用户已创建", "success"); close(); await load();
            } catch (e) { err.textContent = e.message; return false; }
          },
        }],
      });
    }

    function setAiConfig(u) {
      const baseUrl = el("input", { class: "input", placeholder: "https://api.example.com/v1" });
      const model = el("input", { class: "input", placeholder: "模型名称" });
      const apiKey = el("input", { class: "input", type: "password", placeholder: "API Key（留空保留管理员已设置的密钥）" });
      const force = el("input", { type: "checkbox" });
      const err = el("div", { class: "error-text" });
      modal({
        title: "为用户设置 AI 配置 · " + u.username,
        body: el("div", { class: "stack" }, err,
          el("div", { class: "field" }, el("label", null, "Base URL"), baseUrl),
          el("div", { class: "field" }, el("label", null, "模型"), model),
          el("div", { class: "field" }, el("label", null, "API Key"), apiKey),
          el("label", { class: "check" }, force, "强制覆盖该用户的自定义配置"),
          el("p", { class: "help" }, "管理员无法读取用户自行配置的 API Key 明文；不勾选强制覆盖时，用户自己的配置优先生效。")),
        actions: [{ label: "取消", class: "btn-ghost" }, {
          label: "保存", class: "btn-primary",
          onClick: async (close) => {
            try {
              await API.post(`/api/admin/users/${u.id}/ai-config`, {
                base_url: baseUrl.value.trim(), model: model.value.trim(),
                api_key: apiKey.value.trim() || undefined, force: force.checked, enabled: true,
              });
              toast("AI 配置已保存", "success"); close();
            } catch (e) { err.textContent = e.message; return false; }
          },
        }],
      });
    }

    async function deleteUser(u) {
      const ok = await confirmDialog({
        title: "删除用户",
        message: "删除用户将级联删除其全部题库、题目、答题记录、错题、考试记录与 AI 配置，不可恢复。",
        detail: `用户：${u.username}（${u.bank_count} 个题库，${u.question_count} 道题目）`,
        confirmText: "确认删除", danger: true,
      });
      if (!ok) return;
      try {
        await API.del(`/api/admin/users/${u.id}`, { confirm: true });
        toast("用户已删除", "success");
        await load();
      } catch (e) { toast(e.message, "error"); }
    }

    await load();
  }

  async function banksTab(body) {
    const data = await API.get("/api/banks");
    if (!data.length) { body.replaceChildren(emptyState("还没有任何题库")); return; }
    body.replaceChildren(el("div", { class: "table-wrap card flush" }, el("table", { class: "table" },
      el("thead", null, el("tr", null, ["题库", "所有者", "类型", "题目数", "活跃错题", "更新时间", ""].map((h) => el("th", null, h)))),
      el("tbody", null, data.map((b) => el("tr", null,
        el("td", null, el("a", { href: `#/banks/${b.id}` }, b.name)),
        el("td", null, b.owner),
        el("td", null, b.kind === "derived" ? badge("AI 衍生", "badge-warning") : badge("普通", "badge-muted")),
        el("td", null, String(b.question_count)),
        el("td", null, String(b.wrong_count)),
        el("td", null, fmtRelative(b.updated_at)),
        el("td", null, el("a", { class: "btn btn-sm btn-ghost", href: `#/banks/${b.id}` }, "查看"))))))));
  }

  async function appealsTab(body) {
    let status = "pending";
    const bar = el("div", { class: "row", style: { marginBottom: "12px" } });
    const host = el("div");
    body.replaceChildren(bar, host);

    function renderBar() {
      bar.replaceChildren();
      [["pending", "待处理"], ["accepted", "已通过"], ["rejected", "已驳回"], ["all", "全部"]].forEach(([k, label]) =>
        bar.appendChild(el("button", { class: "chip clickable" + (status === k ? " active" : ""), type: "button",
          onclick: () => { status = k; renderBar(); load(); } }, label)));
    }

    async function load() {
      host.replaceChildren(loadingSkeleton(2));
      const data = await API.get(`/api/admin/appeals?status=${status}&page_size=50`);
      host.replaceChildren();
      if (!data.items.length) { host.appendChild(emptyState("没有申诉记录")); return; }
      for (const a of data.items) {
        host.appendChild(el("div", { class: "card stack-sm" },
          el("div", { class: "row between" },
            el("div", { class: "row" }, el("strong", null, a.username), badge(a.status === "pending" ? "待处理" : a.status === "accepted" ? "已通过" : "已驳回",
              a.status === "pending" ? "badge-warning" : a.status === "accepted" ? "badge-success" : "badge-danger"),
              el("span", { class: "faint xs" }, fmtDateTime(a.created_at))),
            a.status === "pending" ? el("div", { class: "row" },
              el("button", { class: "btn btn-sm", onclick: () => resolve(a, false) }, "驳回"),
              el("button", { class: "btn btn-sm btn-primary", onclick: () => resolve(a, true) }, "通过并改判")) : null),
          el("div", { class: "origin-box" }, a.question_stem || "（题目已删除）"),
          el("div", null, el("span", { class: "muted small" }, "申诉理由："), a.reason),
          a.resolution ? el("div", { class: "help" }, "处理结果：" + a.resolution) : null));
      }
    }

    function resolve(appeal, accept) {
      const note = el("textarea", { class: "textarea", rows: 3, placeholder: "处理说明（可选）" });
      const err = el("div", { class: "error-text" });
      modal({
        title: accept ? "通过申诉并改判为正确" : "驳回申诉",
        body: el("div", { class: "stack" }, err,
          el("p", { class: "muted small" }, accept
            ? "改判后将按一次正常答对处理：连续答对计数加一，并同步更新错题状态与统计。"
            : "驳回后保留原 AI 评分结果。"),
          el("div", { class: "field" }, el("label", null, "处理说明"), note)),
        actions: [{ label: "取消", class: "btn-ghost" }, {
          label: accept ? "确认通过" : "确认驳回", class: accept ? "btn-primary" : "btn-danger",
          onClick: async (close) => {
            try {
              await API.post(`/api/admin/appeals/${appeal.id}/resolve`, { accept, resolution: note.value.trim() });
              toast("申诉已处理", "success"); close(); await load();
            } catch (e) { err.textContent = e.message; return false; }
          },
        }],
      });
    }

    renderBar();
    await load();
  }

  function table(headers, rows) {
    return el("div", { class: "table-wrap card flush" }, el("table", { class: "table" },
      el("thead", null, el("tr", null, headers.map((h) => el("th", null, h)))),
      el("tbody", null, rows)));
  }

  async function logsTab(body) {
    const data = await API.get("/api/admin/ai-logs?page_size=100");
    body.replaceChildren(table(["时间", "用户", "类型", "模型", "耗时", "结果", "错误摘要"], data.items.map((l) =>
      el("tr", null,
        el("td", null, fmtDateTime(l.created_at)),
        el("td", null, l.username || "—"),
        el("td", null, l.kind),
        el("td", null, l.model || "—"),
        el("td", null, l.duration_ms + " ms"),
        el("td", null, l.success ? badge("成功", "badge-success") : badge("失败", "badge-danger")),
        el("td", null, el("span", { class: "clamp-2" }, l.error || ""))))));
  }

  async function tasksTab(body) {
    const data = await API.get("/api/admin/ai-tasks?page_size=100");
    body.replaceChildren(table(["时间", "用户", "类型", "状态", "进度", "错误"], data.items.map((t) =>
      el("tr", null,
        el("td", null, fmtDateTime(t.created_at)),
        el("td", null, t.username || "—"),
        el("td", null, t.kind === "derive" ? "衍生题" : "文本生成"),
        el("td", null, window.UI.STATUS_LABELS[t.status] || t.status),
        el("td", null, `${t.progress}/${t.total}`),
        el("td", null, t.error || "")))));
  }

  async function eventsTab(body) {
    const data = await API.get("/api/admin/events?page_size=100");
    body.replaceChildren(table(["时间", "级别", "来源", "消息", "详情"], data.items.map((e) =>
      el("tr", null,
        el("td", null, fmtDateTime(e.created_at)),
        el("td", null, badge(e.level, e.level === "error" ? "badge-danger" : "badge-warning")),
        el("td", null, e.source),
        el("td", null, e.message),
        el("td", null, el("span", { class: "clamp-2" }, e.detail || ""))))));
  }

  async function auditTab(body) {
    const data = await API.get("/api/admin/audit-logs?page_size=100");
    body.replaceChildren(table(["时间", "操作者", "动作", "对象", "IP", "详情"], data.items.map((a) =>
      el("tr", null,
        el("td", null, fmtDateTime(a.created_at)),
        el("td", null, a.actor_name || "—"),
        el("td", null, a.action),
        el("td", null, `${a.target_type || ""} ${a.target_id || ""}`),
        el("td", null, a.ip || ""),
        el("td", null, el("span", { class: "clamp-2 mono xs" }, a.detail || ""))))));
  }

  async function dataTab(body) {
    const host = el("div", { class: "stack" });
    body.replaceChildren(host);
    const exportCard = el("section", { class: "card stack" },
      el("h2", null, "业务数据导出"),
      el("p", { class: "muted small" }, "导出用户、题库、题目、答题记录等业务数据（JSON）。不包含密码哈希、API Key 明文或加密密钥。导出操作会记入审计日志。"),
      el("div", { class: "row" }, el("a", { class: "btn btn-primary", href: "/api/admin/export", download: true }, icon("download"), "下载导出文件")));
    const backupCard = el("section", { class: "card stack" },
      el("div", { class: "row between" }, el("h2", { style: { margin: 0 } }, "数据库备份"),
        el("button", { class: "btn btn-sm btn-primary", onclick: createBackup }, icon("plus"), "手动备份")),
      el("p", { class: "muted small" }, "每周自动备份一次，保留最近 4 份；使用 SQLite 在线备份 API，保证 WAL 模式下的一致性。恢复步骤见部署文档。"),
      el("div", { id: "backup-list" }));
    host.appendChild(exportCard);
    host.appendChild(backupCard);

    async function loadBackups() {
      const list = host.querySelector("#backup-list");
      list.replaceChildren(loadingSkeleton(1));
      const data = await API.get("/api/admin/backups");
      list.replaceChildren();
      if (!data.items.length) { list.appendChild(el("p", { class: "muted small" }, "暂无备份")); return; }
      list.appendChild(el("div", { class: "table-wrap" }, el("table", { class: "table" },
        el("thead", null, el("tr", null, ["文件", "类型", "大小", "校验值", "创建时间", "操作"].map((h) => el("th", null, h)))),
        el("tbody", null, data.items.map((b) => el("tr", null,
          el("td", null, el("span", { class: "mono xs" }, b.filename)),
          el("td", null, b.kind === "auto" ? badge("自动", "badge-info") : badge("手动", "badge-muted")),
          el("td", null, (b.size / 1024).toFixed(1) + " KB"),
          el("td", null, el("span", { class: "mono xs" }, (b.sha256 || "").slice(0, 12) + "…")),
          el("td", null, fmtDateTime(b.created_at)),
          el("td", null, el("div", { class: "row", style: { gap: "6px" } },
            el("a", { class: "btn btn-sm btn-ghost", href: `/api/admin/backups/${b.id}/download`, download: true }, icon("download")),
            el("button", { class: "btn btn-sm btn-ghost", onclick: () => removeBackup(b) }, icon("trash"))))))))));
    }

    async function createBackup() {
      try {
        await API.post("/api/admin/backups", {});
        toast("备份已创建", "success");
        await loadBackups();
      } catch (e) { toast(e.message, "error"); }
    }

    async function removeBackup(b) {
      const ok = await confirmDialog({ title: "删除备份", message: "确定删除该备份文件？", confirmText: "删除", danger: true });
      if (!ok) return;
      try {
        await API.del(`/api/admin/backups/${b.id}`, { confirm: true });
        toast("备份已删除", "success");
        await loadBackups();
      } catch (e) { toast(e.message, "error"); }
    }

    await loadBackups();
  }
})();
