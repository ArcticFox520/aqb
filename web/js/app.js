/* qbank application shell, routing and theme */
(function () {
  "use strict";
  const { el, icon, toast, clear } = window.UI;
  const state = window.API.state;

  const ROUTES = [
    { re: /^\/?$/, page: "banks", title: "题库" },
    { re: /^\/banks\/(\d+)\/?$/, page: "bankDetail", title: "题库详情" },
    { re: /^\/banks\/(\d+)\/questions\/new\/?$/, page: "questionEdit", title: "新建题目" },
    { re: /^\/questions\/(\d+)\/edit\/?$/, page: "questionEdit", title: "编辑题目" },
    { re: /^\/practice\/(\d+)\/?$/, page: "practice", title: "顺序刷题" },
    { re: /^\/exams\/?$/, page: "exams", title: "模拟考试" },
    { re: /^\/exams\/new\/?$/, page: "examNew", title: "创建考试" },
    { re: /^\/exams\/(\d+)\/?$/, page: "exam", title: "模拟考试" },
    { re: /^\/wrongbook\/?$/, page: "wrongbook", title: "错题本" },
    { re: /^\/derived\/?$/, page: "wrongbook", title: "AI 衍生错题本", params: { kind: "derived" } },
    { re: /^\/ai\/generate\/?$/, page: "aiGenerate", title: "AI 生成题库" },
    { re: /^\/ai\/tasks\/(\d+)\/?$/, page: "aiTask", title: "生成预览" },
    { re: /^\/ai\/config\/?$/, page: "aiConfig", title: "AI 配置" },
    { re: /^\/stats\/?$/, page: "stats", title: "学习统计" },
    { re: /^\/settings\/?$/, page: "settings", title: "个人设置" },
    { re: /^\/admin\/?$/, page: "admin", title: "管理后台", admin: true },
  ];

  const NAV = [
    { href: "#/", page: "banks", label: "题库", icon: "book" },
    { href: "#/wrongbook", page: "wrongbook", label: "错题本", icon: "wrong" },
    { href: "#/exams", page: "exams", label: "模拟考试", icon: "exam" },
    { href: "#/ai/generate", page: "aiGenerate", label: "AI 出题", icon: "sparkles" },
    { href: "#/stats", page: "stats", label: "统计", icon: "chart" },
    { href: "#/settings", page: "settings", label: "设置", icon: "settings" },
  ];

  let shell = null;
  let currentRoute = null;

  function navigate(path) {
    const target = "#" + (path.startsWith("/") ? path : "/" + path);
    if (location.hash === target) route();
    else location.hash = target;
  }

  function parseHash() {
    const raw = location.hash.replace(/^#/, "") || "/";
    return raw.split("?")[0];
  }

  function setHeader(title, subtitle, actions) {
    if (!shell) return;
    shell.title.textContent = title || "";
    clear(shell.subtitle);
    if (subtitle) shell.subtitle.appendChild(window.UI.toNode(subtitle));
    shell.subtitle.hidden = !subtitle;
    clear(shell.actions);
    if (actions) shell.actions.appendChild(window.UI.toNode(actions));
    document.title = (title ? title + " · " : "") + "qbank";
  }

  function resolveTheme(theme) {
    if (theme === "dark" || theme === "light") return theme;
    return window.matchMedia && window.matchMedia("(prefers-color-scheme: dark)").matches
      ? "dark"
      : "light";
  }

  function applyTheme(theme) {
    document.documentElement.dataset.theme = theme || "system";
    try {
      localStorage.setItem("qb_theme", theme || "system");
    } catch (e) {
      /* ignore */
    }
    if (shell && shell.themeIcon) {
      const resolved = resolveTheme(theme);
      clear(shell.themeIcon);
      shell.themeIcon.appendChild(icon(resolved === "dark" ? "sun" : "moon"));
      shell.themeToggle.setAttribute(
        "aria-label",
        resolved === "dark" ? "切换到亮色模式" : "切换到暗色模式"
      );
    }
  }

  async function toggleTheme() {
    const current = state.settings && state.settings.theme ? state.settings.theme : "system";
    const resolved = resolveTheme(current);
    const next = resolved === "dark" ? "light" : "dark";
    applyTheme(next);
    try {
      await window.API.patch("/api/me/settings", { theme: next });
      state.settings.theme = next;
    } catch (e) {
      toast("主题设置保存失败", "error");
    }
  }

  function navItem(item) {
    const active =
      currentRoute &&
      (currentRoute.page === item.page ||
        (item.page === "banks" && currentRoute.page === "bankDetail") ||
        (item.page === "banks" && currentRoute.page === "questionEdit") ||
        (item.page === "wrongbook" && currentRoute.page === "wrongbook"));
    return el(
      "a",
      { class: "nav-item" + (active ? " active" : ""), href: item.href, "aria-current": active ? "page" : null },
      icon(item.icon),
      el("span", null, item.label)
    );
  }

  function buildShell() {
    const sidebar = el("aside", { class: "sidebar", id: "sidebar", "aria-label": "主导航" });
    const brand = el(
      "div",
      { class: "brand" },
      el("div", { class: "brand-mark" }, icon("layers")),
      el(
        "div",
        null,
        el("div", { class: "brand-name" }, "qbank"),
        el("div", { class: "brand-sub" }, "刷题 · 考试 · 复盘")
      )
    );
    const nav = el("nav", { class: "nav", "aria-label": "功能导航" });
    for (const item of NAV) nav.appendChild(navItem(item));
    if (state.user && state.user.role === "admin") {
      nav.appendChild(
        navItem({ href: "#/admin", page: "admin", label: "管理后台", icon: "shield" })
      );
    }

    const userBox = el(
      "div",
      { class: "side-user" },
      el("div", { class: "avatar" }, (state.user.username || "?").slice(0, 1)),
      el(
        "div",
        { class: "side-user-meta" },
        el("div", { class: "side-user-name" }, state.user.username),
        el("div", { class: "side-user-role" }, state.user.role === "admin" ? "管理员" : "普通用户")
      )
    );

    const themeToggle = el(
      "button",
      { class: "btn btn-icon theme-toggle", type: "button", onclick: toggleTheme, "aria-label": "切换主题" },
      el("span", { class: "theme-icon" })
    );
    const logoutBtn = el(
      "button",
      {
        class: "btn btn-sm btn-ghost",
        type: "button",
        onclick: async () => {
          await window.API.logout();
          renderLogin();
        },
      },
      icon("logout"),
      "退出登录"
    );
    const foot = el(
      "div",
      { class: "sidebar-foot" },
      userBox,
      el("div", { class: "row between" }, themeToggle, logoutBtn)
    );

    sidebar.appendChild(brand);
    sidebar.appendChild(nav);
    sidebar.appendChild(foot);

    const title = el("h1", null, "");
    const subtitle = el("div", { class: "topbar-sub" });
    const actions = el("div", { class: "topbar-actions" });
    const menuBtn = el(
      "button",
      {
        class: "btn btn-icon mobile-nav-toggle",
        type: "button",
        "aria-label": "打开导航",
        onclick: () => sidebar.classList.toggle("open"),
      },
      icon("menu")
    );
    const topbar = el(
      "header",
      { class: "topbar" },
      menuBtn,
      el("div", { class: "topbar-title" }, title, subtitle),
      actions
    );

    const main = el("main", { class: "main", id: "main", tabindex: "-1" });
    const page = el("div", { class: "page" });
    main.appendChild(topbar);
    main.appendChild(page);

    const root = document.getElementById("app");
    clear(root);
    root.appendChild(el("div", { class: "shell" }, sidebar, main));
    shell = { sidebar, title, subtitle, actions, page, themeToggle, themeIcon: themeToggle.firstChild };
    applyTheme((state.settings && state.settings.theme) || localStorage.getItem("qb_theme") || "system");
    return shell;
  }

  function examBanner() {
    if (!state.activeExam) return null;
    const ex = state.activeExam;
    return el(
      "div",
      { class: "card", style: { marginBottom: "20px" } },
      el(
        "div",
        { class: "row between" },
        el(
          "div",
          { class: "row" },
          icon("clock"),
          el("div", null,
            el("strong", null, "有一场未完成的模拟考试"),
            el("div", { class: "muted small" }, `共 ${ex.question_count} 题，剩余时间 ${window.UI.fmtDuration(ex.remaining_sec)}`)
          )
        ),
        el("a", { class: "btn btn-primary", href: "#/exams/" + ex.id }, "继续考试", icon("arrowRight"))
      )
    );
  }

  async function route() {
    if (!state.user) {
      renderLogin();
      return;
    }
    const path = parseHash();
    let matched = null;
    let params = [];
    for (const r of ROUTES) {
      const m = path.match(r.re);
      if (m) {
        matched = r;
        params = m.slice(1);
        break;
      }
    }
    if (!matched) {
      renderNotFound();
      return;
    }
    if (matched.admin && !window.API.isAdmin()) {
      toast("需要管理员权限", "error");
      navigate("/");
      return;
    }
    currentRoute = { page: matched.page, params };
    if (!shell) buildShell();
    const pageFn = window.Pages[matched.page];
    if (!pageFn) {
      renderNotFound();
      return;
    }
    clear(shell.page);
    const ctx = { params, route: matched, kind: matched.params && matched.params.kind };
    if (matched.params) Object.assign(ctx, matched.params);
    try {
      await pageFn(shell.page, ctx);
    } catch (err) {
      console.error(err);
      if (err && err.status === 401) return;
      clear(shell.page);
      shell.page.appendChild(window.UI.errorBox(err));
    }
  }

  function renderNotFound() {
    if (!shell) buildShell();
    setHeader("页面不存在", null, null);
    clear(shell.page);
    shell.page.appendChild(
      window.UI.emptyState("没有找到这个页面", "请检查地址或返回题库", el("a", { class: "btn btn-primary", href: "#/" }, "返回题库"))
    );
  }

  function renderLogin() {
    shell = null;
    currentRoute = null;
    const root = document.getElementById("app");
    clear(root);
    const errBox = el("div", { role: "alert", class: "error-text" });
    const username = el("input", { class: "input", id: "login-username", autocomplete: "username", required: true });
    const password = el("input", {
      class: "input", id: "login-password", type: "password", autocomplete: "current-password", required: true,
    });
    const submit = el("button", { class: "btn btn-primary btn-block", type: "submit" }, "登录");
    const form = el(
      "form",
      { class: "stack", novalidate: true },
      el("div", { class: "field" }, el("label", { for: "login-username" }, "用户名"), username),
      el("div", { class: "field" }, el("label", { for: "login-password" }, "密码"), password),
      errBox,
      submit,
      el("p", { class: "help center" }, "账号由管理员创建，忘记密码请联系管理员重置。")
    );
    form.addEventListener("submit", async (e) => {
      e.preventDefault();
      errBox.textContent = "";
      submit.disabled = true;
      submit.textContent = "登录中…";
      try {
        await window.API.login(username.value.trim(), password.value);
        applyTheme((state.settings && state.settings.theme) || "system");
        buildShell();
        navigate("/");
      } catch (err) {
        errBox.textContent = err.message || "登录失败";
      } finally {
        submit.disabled = false;
        submit.textContent = "登录";
      }
    });
    root.appendChild(
      el(
        "div",
        { class: "login-wrap" },
        el(
          "div",
          { class: "card login-card" },
          el(
            "div",
            { class: "login-brand" },
            el("div", { class: "brand-mark" }, icon("layers")),
            el("h1", null, "qbank"),
            el("p", { class: "muted small" }, "多用户刷题、错题复盘与模拟考试")
          ),
          form
        )
      )
    );
    setTimeout(() => username.focus(), 50);
  }

  function onUnauthorized() {
    state.user = null;
    state.csrf = null;
    renderLogin();
    toast("登录状态已失效，请重新登录", "warning");
  }

  async function boot() {
    try {
      localStorage.getItem("qb_theme");
    } catch (e) {
      /* ignore */
    }
    try {
      await window.API.loadMe();
      buildShell();
      if (!location.hash) location.hash = "#/";
      await route();
    } catch (err) {
      if (err && err.status === 401) renderLogin();
      else {
        renderLogin();
        toast(err.message || "加载失败", "error");
      }
    }
    window.addEventListener("hashchange", route);
  }

  window.QB = {
    navigate,
    setHeader,
    route,
    refresh: () => window.API.loadMe(),
    onUnauthorized,
    state,
    applyTheme,
    renderLogin,
    examBanner,
  };

  document.addEventListener("DOMContentLoaded", boot);
})();
