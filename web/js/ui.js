/* qbank UI toolkit: DOM helpers, icons, dialogs, toasts, formatting */
(function () {
  "use strict";

  function el(tag, props, ...children) {
    const node = document.createElement(tag);
    if (props) {
      for (const [k, v] of Object.entries(props)) {
        if (v === null || v === undefined || v === false) continue;
        if (k === "class") node.className = v;
        else if (k === "dataset") Object.assign(node.dataset, v);
        else if (k === "style") Object.assign(node.style, v);
        else if (k === "html") node.innerHTML = v;
        else if (k.startsWith("on") && typeof v === "function") {
          node.addEventListener(k.slice(2).toLowerCase(), v);
        } else if (k === "value") node.value = v;
        else if (k === "checked" || k === "disabled" || k === "selected" || k === "multiple") {
          node[k] = !!v;
        } else if (k === "ref") {
          props.ref.node = node;
        } else node.setAttribute(k, v === true ? "" : v);
      }
    }
    append(node, children);
    return node;
  }

  function append(parent, children) {
    for (const child of children.flat(Infinity)) {
      if (child === null || child === undefined || child === false) continue;
      parent.appendChild(child instanceof Node ? child : document.createTextNode(String(child)));
    }
    return parent;
  }

  function clear(node) {
    while (node.firstChild) node.removeChild(node.firstChild);
    return node;
  }

  const ICONS = {
    book: '<path d="M4 5a2 2 0 0 1 2-2h11a1 1 0 0 1 1 1v14a1 1 0 0 1-1 1H6a2 2 0 0 1-2-2z"/><path d="M6 17h12"/>',
    exam: '<rect x="5" y="3" width="14" height="18" rx="2"/><path d="M9 8h6M9 12h6M9 16h3"/>',
    wrong: '<path d="M4 6h16M4 12h16M4 18h9"/><circle cx="19" cy="18" r="2.4"/>',
    sparkles: '<path d="M12 3l1.7 4.6L18 9.3l-4.3 1.7L12 15.6l-1.7-4.6L6 9.3l4.3-1.7z"/><path d="M18 15l.8 2.2L21 18l-2.2.8L18 21l-.8-2.2L15 18l2.2-.8z"/>',
    chart: '<path d="M4 20V10M10 20V4M16 20v-7M22 20H2"/>',
    settings: '<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.7 1.7 0 0 0 .3 1.9l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.9-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.9.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.9 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.9l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.9.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.9-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.9V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z"/>',
    shield: '<path d="M12 3l8 3v6c0 5-3.4 8-8 9-4.6-1-8-4-8-9V6z"/><path d="M9.5 12l1.8 1.8L15 10"/>',
    logout: '<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="M16 17l5-5-5-5M21 12H9"/>',
    sun: '<circle cx="12" cy="12" r="4"/><path d="M12 2v2M12 20v2M4.9 4.9l1.4 1.4M17.7 17.7l1.4 1.4M2 12h2M20 12h2M4.9 19.1l1.4-1.4M17.7 6.3l1.4-1.4"/>',
    moon: '<path d="M21 13A9 9 0 1 1 11 3a7 7 0 0 0 10 10z"/>',
    plus: '<path d="M12 5v14M5 12h14"/>',
    trash: '<path d="M3 6h18M8 6V4h8v2M6 6l1 14h10l1-14"/>',
    edit: '<path d="M12 20h9"/><path d="M16.5 3.5a2.1 2.1 0 0 1 3 3L7 19l-4 1 1-4z"/>',
    arrowLeft: '<path d="M19 12H5M12 19l-7-7 7-7"/>',
    arrowRight: '<path d="M5 12h14M12 5l7 7-7 7"/>',
    check: '<path d="M20 6L9 17l-5-5"/>',
    x: '<path d="M18 6L6 18M6 6l12 12"/>',
    clock: '<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
    search: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/>',
    user: '<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>',
    key: '<circle cx="8" cy="15" r="4"/><path d="M11 12l9-9M17 4l3 3M15 6l3 3"/>',
    download: '<path d="M12 3v12M7 10l5 5 5-5M4 21h16"/>',
    upload: '<path d="M12 21V9M7 14l5-5 5 5M4 3h16"/>',
    refresh: '<path d="M21 12a9 9 0 1 1-3-6.7"/><path d="M21 3v6h-6"/>',
    menu: '<path d="M4 6h16M4 12h16M4 18h16"/>',
    layers: '<path d="M12 2l9 5-9 5-9-5z"/><path d="M3 12l9 5 9-5M3 17l9 5 9-5"/>',
    play: '<path d="M7 4l13 8-13 8z"/>',
    file: '<path d="M14 3H6a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V9z"/><path d="M14 3v6h6"/>',
    alert: '<path d="M12 3l9 17H3z"/><path d="M12 9v5M12 17h.01"/>',
    info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5M12 8h.01"/>',
    more: '<circle cx="5" cy="12" r="1"/><circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/>',
  };

  function icon(name, cls) {
    const span = document.createElement("span");
    span.className = "icon" + (cls ? " " + cls : "");
    span.setAttribute("aria-hidden", "true");
    span.innerHTML =
      '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" ' +
      'stroke-linecap="round" stroke-linejoin="round">' +
      (ICONS[name] || ICONS.info) +
      "</svg>";
    return span.firstChild;
  }

  function fmtDate(ts) {
    if (!ts && ts !== 0) return "—";
    const d = new Date(ts * 1000);
    return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(
      d.getDate()
    ).padStart(2, "0")}`;
  }

  function fmtDateTime(ts) {
    if (!ts && ts !== 0) return "—";
    const d = new Date(ts * 1000);
    return `${fmtDate(ts)} ${String(d.getHours()).padStart(2, "0")}:${String(
      d.getMinutes()
    ).padStart(2, "0")}`;
  }

  function fmtRelative(ts) {
    if (!ts) return "—";
    const diff = Math.floor(Date.now() / 1000 - ts);
    if (diff < 60) return "刚刚";
    if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
    if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
    if (diff < 86400 * 30) return `${Math.floor(diff / 86400)} 天前`;
    return fmtDate(ts);
  }

  function fmtDuration(sec) {
    sec = Math.max(0, Math.floor(sec));
    const h = Math.floor(sec / 3600);
    const m = Math.floor((sec % 3600) / 60);
    const s = sec % 60;
    if (h > 0) return `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
    return `${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}`;
  }

  const TYPE_LABELS = {
    single: "单选",
    multi: "多选",
    judge: "判断",
    fill: "填空",
    short: "简答",
  };
  const SOURCE_LABELS = {
    manual: "人工创建",
    ai_text: "AI 文本生成",
    ai_derived: "AI 衍生",
  };
  const STATUS_LABELS = {
    pending: "等待中",
    running: "生成中",
    success: "已完成",
    failed: "失败",
    cancelled: "已取消",
    in_progress: "进行中",
    submitted: "已交卷",
    accepted: "已通过",
    rejected: "已驳回",
    active: "正常",
    disabled: "已禁用",
  };

  function toast(message, type, ms) {
    const root = document.getElementById("toast-root");
    if (!root) return;
    const node = el("div", { class: "toast " + (type || ""), role: "status" }, message);
    root.appendChild(node);
    setTimeout(() => {
      node.style.opacity = "0";
      node.style.transform = "translateY(6px)";
      node.style.transition = "all 200ms ease";
      setTimeout(() => node.remove(), 220);
    }, ms || 3200);
  }

  function modal({ title, body, actions, wide, onClose }) {
    const root = document.getElementById("modal-root");
    const backdrop = el("div", { class: "modal-backdrop", role: "presentation" });
    const dialog = el("div", {
      class: "modal" + (wide ? " wide" : ""),
      role: "dialog",
      "aria-modal": "true",
      "aria-label": title || "对话框",
    });
    let closed = false;
    const close = () => {
      if (closed) return;
      closed = true;
      backdrop.remove();
      document.removeEventListener("keydown", onKey);
      if (onClose) onClose();
    };
    const onKey = (e) => {
      if (e.key === "Escape") close();
    };
    const head = el(
      "div",
      { class: "modal-head" },
      el("h2", null, title || ""),
      el("button", { class: "btn btn-icon btn-ghost", "aria-label": "关闭", onclick: close }, icon("x"))
    );
    const bodyNode = el("div", { class: "modal-body" }, body);
    dialog.appendChild(head);
    dialog.appendChild(bodyNode);
    if (actions && actions.length) {
      const foot = el("div", { class: "modal-foot" });
      for (const action of actions) {
        foot.appendChild(
          el(
            "button",
            {
              class: "btn " + (action.class || ""),
              onclick: () => {
                const r = action.onClick ? action.onClick(close) : undefined;
                if (r && typeof r.then === "function") {
                  r.then((v) => {
                    if (v !== false && action.close !== false) close();
                  });
                } else if (r !== false && action.close !== false) {
                  close();
                }
              },
            },
            action.label
          )
        );
      }
      dialog.appendChild(foot);
    }
    backdrop.appendChild(dialog);
    backdrop.addEventListener("mousedown", (e) => {
      if (e.target === backdrop) close();
    });
    root.appendChild(backdrop);
    document.addEventListener("keydown", onKey);
    const firstInput = dialog.querySelector("input, select, textarea, button");
    if (firstInput) setTimeout(() => firstInput.focus(), 30);
    return { close, dialog };
  }

  function confirmDialog({ title, message, confirmText, danger, detail }) {
    return new Promise((resolve) => {
      let done = false;
      const finish = (v, close) => {
        if (done) return;
        done = true;
        resolve(v);
        close();
      };
      const body = el(
        "div",
        { class: "stack" },
        el("p", null, message),
        detail ? el("div", { class: "origin-box" }, detail) : null
      );
      modal({
        title: title || "确认操作",
        body,
        onClose: () => {
          if (!done) {
            done = true;
            resolve(false);
          }
        },
        actions: [
          { label: "取消", class: "btn-ghost" },
          {
            label: confirmText || "确认",
            class: danger ? "btn-danger" : "btn-primary",
            onClick: (close) => finish(true, close),
          },
        ],
      });
    });
  }

  function emptyState(title, hint, action) {
    return el(
      "div",
      { class: "empty" },
      icon("layers"),
      el("div", { class: "empty-title" }, title),
      hint ? el("div", { class: "muted small" }, hint) : null,
      action || null
    );
  }

  function loadingSkeleton(count) {
    const wrap = el("div", { class: "stack" });
    for (let i = 0; i < (count || 3); i++) wrap.appendChild(el("div", { class: "skeleton" }));
    return wrap;
  }

  function badge(text, cls) {
    return el("span", { class: "badge" + (cls ? " " + cls : "") }, text);
  }

  function typeBadge(type) {
    return badge(TYPE_LABELS[type] || type, "badge-muted");
  }

  function sourceBadge(source) {
    if (source === "ai_derived") return badge("AI 衍生", "badge-warning");
    if (source === "ai_text") return badge("AI 生成", "badge-info");
    return badge("人工", "badge-muted");
  }

  function debounce(fn, wait) {
    let timer = null;
    return function (...args) {
      clearTimeout(timer);
      timer = setTimeout(() => fn.apply(this, args), wait);
    };
  }

  function errorBox(err) {
    return el("div", { class: "panel error-text", role: "alert" }, err && err.message ? err.message : String(err));
  }

  function toNode(value) {
    if (value instanceof Node) return value;
    return document.createTextNode(String(value));
  }

  window.UI = {
    el,
    toNode,
    append,
    clear,
    icon,
    fmtDate,
    fmtDateTime,
    fmtRelative,
    fmtDuration,
    TYPE_LABELS,
    SOURCE_LABELS,
    STATUS_LABELS,
    toast,
    modal,
    confirmDialog,
    emptyState,
    loadingSkeleton,
    badge,
    typeBadge,
    sourceBadge,
    debounce,
    errorBox,
  };
})();
