/* qbank API client */
(function () {
  "use strict";

  const state = {
    user: null,
    settings: null,
    csrf: null,
    activeExam: null,
    aiConfigured: false,
  };

  class ApiError extends Error {
    constructor(status, code, message) {
      super(message);
      this.status = status;
      this.code = code;
    }
  }

  async function req(method, path, body) {
    const headers = { Accept: "application/json" };
    if (body !== undefined) headers["Content-Type"] = "application/json";
    if (state.csrf) headers["X-CSRF-Token"] = state.csrf;
    let res;
    try {
      res = await fetch(path, {
        method,
        headers,
        credentials: "same-origin",
        body: body === undefined ? undefined : JSON.stringify(body),
      });
    } catch (e) {
      throw new ApiError(0, "network_error", "网络连接失败，请检查网络后重试");
    }
    let payload = null;
    const ctype = res.headers.get("content-type") || "";
    if (ctype.includes("application/json")) {
      payload = await res.json().catch(() => null);
    }
    if (!res.ok) {
      const e = (payload && payload.error) || {};
      if (res.status === 401 && !path.startsWith("/api/auth/")) {
        window.dispatchEvent(new CustomEvent("qb:unauthorized"));
      }
      throw new ApiError(res.status, e.code || "error", e.message || `请求失败（${res.status}）`);
    }
    return payload ? payload.data : null;
  }

  const api = {
    state,
    ApiError,
    get: (p) => req("GET", p),
    post: (p, b) => req("POST", p, b === undefined ? {} : b),
    put: (p, b) => req("PUT", p, b),
    patch: (p, b) => req("PATCH", p, b),
    del: (p, b) => req("DELETE", p, b === undefined ? {} : b),
    req,
    async loadMe() {
      const data = await req("GET", "/api/auth/me");
      state.user = data.user;
      state.settings = data.settings;
      state.csrf = data.csrf_token;
      state.activeExam = data.active_exam;
      state.aiConfigured = data.ai_configured;
      return data;
    },
    async login(username, password) {
      const data = await req("POST", "/api/auth/login", { username, password });
      state.user = data.user;
      state.csrf = data.csrf_token;
      await api.loadMe();
      return data;
    },
    async logout() {
      try {
        await req("POST", "/api/auth/logout", {});
      } catch (e) {
        /* ignore */
      }
      state.user = null;
      state.settings = null;
      state.csrf = null;
    },
    isAdmin() {
      return state.user && state.user.role === "admin";
    },
  };

  window.API = api;

  window.addEventListener("qb:unauthorized", () => {
    if (window.QB && window.QB.onUnauthorized) window.QB.onUnauthorized();
  });
})();
