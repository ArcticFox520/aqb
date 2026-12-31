import { apiGet, apiPut } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";

const CATEGORY_ORDER = [
  "app",
  "security",
  "ocr",
  "ai",
  "review",
  "stats",
  "backup",
  "exam",
  "generation",
];

const CATEGORY_LABELS = {
  app: ["应用", "// APPLICATION"],
  security: ["网络安全", "// NETWORK & LIMITS"],
  ocr: ["OCR", "// OCR"],
  ai: ["AI", "// AI"],
  review: ["复习策略", "// REVIEW"],
  stats: ["学习统计", "// STATISTICS"],
  backup: ["备份与恢复", "// BACKUP"],
  exam: ["考试", "// EXAM"],
  generation: ["生成默认参数", "// GENERATION"],
};

const TIMEZONE_OPTIONS = ["Asia/Shanghai", "UTC", "Asia/Tokyo", "Europe/London", "America/New_York"];

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// SETTINGS" }),
    el("h1", { class: "page-title", text: "系统设置" }),
    el("p", {
      class: "page-lede",
      text: "只编辑现有白名单设置项；保存后立即生效。统计时区变更会触发统计缓存重建。",
    }),
  ]);
}

function isComplex(value) {
  return value !== null && typeof value === "object";
}

function displayValue(item) {
  if (isComplex(item.value)) return JSON.stringify(item.value, null, 2);
  if (typeof item.value === "boolean") return item.value;
  if (typeof item.value === "number") return String(item.value);
  return item.value === null || item.value === undefined ? "" : String(item.value);
}

function controlType(item) {
  if (item.key === "app.theme_default") return "select";
  if (typeof item.value === "boolean") return "boolean";
  if (isComplex(item.value)) return "json";
  if (typeof item.value === "number") return "number";
  return "text";
}

function parseDraft(item, raw) {
  const type = controlType(item);
  if (type === "boolean") return { value: Boolean(raw) };
  if (type === "number") {
    if (String(raw).trim() === "") return { error: "必须是数字" };
    const value = Number(raw);
    if (!Number.isFinite(value)) return { error: "必须是数字" };
    return { value };
  }
  if (type === "json") {
    try {
      return { value: JSON.parse(raw) };
    } catch {
      return { error: "JSON 格式无效" };
    }
  }
  return { value: String(raw) };
}

function sameValue(left, right) {
  return JSON.stringify(left) === JSON.stringify(right);
}

export async function renderSettings(container, _params, route) {
  let active = true;
  let loading = true;
  let saving = false;
  let feedback = "";
  let loadError = "";
  let loaded = false;
  let health = null;
  let items = [];
  let draft = new Map();
  let fieldErrors = new Map();

  route.registerCleanup(() => {
    active = false;
  });

  function resetDraft() {
    draft = new Map(
      items.map((item) => [item.key, displayValue(item)]),
    );
    fieldErrors = new Map();
  }

  async function load() {
    loading = true;
    render();
    try {
      const [data, healthData] = await Promise.all([
        apiGet("/settings"),
        apiGet("/system/health"),
      ]);
      if (!active) return;
      items = data.items || [];
      health = healthData;
      loaded = true;
      loadError = "";
      resetDraft();
      feedback = "";
    } catch (error) {
      if (active) {
        loaded = false;
        loadError = `读取设置失败：${describeError(error)}`;
      }
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  function collectChanges() {
    const changes = {};
    const errors = new Map();
    for (const item of items) {
      const parsed = parseDraft(item, draft.get(item.key));
      if (parsed.error) {
        errors.set(item.key, parsed.error);
        continue;
      }
      if (!sameValue(parsed.value, item.value)) changes[item.key] = parsed.value;
    }
    return { changes, errors };
  }

  function updateDirty() {
    const status = container.querySelector("#settings-dirty-status");
    const button = container.querySelector("#settings-save-button");
    if (!status || !button) return;
    const { changes, errors } = collectChanges();
    const count = Object.keys(changes).length;
    if (errors.size) {
      status.textContent = `${errors.size} 项格式错误`;
    } else if (count) {
      status.textContent = `有 ${count} 项未保存`;
    } else {
      status.textContent = "没有未保存的更改";
    }
    button.disabled = saving || count === 0 || errors.size > 0;
  }

  function updateFieldError(item) {
    const parsed = parseDraft(item, draft.get(item.key));
    const node = container.querySelector(`[data-settings-error="${item.key}"]`);
    if (node) {
      node.textContent = parsed.error || "";
      node.hidden = !parsed.error;
    }
    const input = container.querySelector(`[data-setting-control="${item.key}"]`);
    if (input) input.setAttribute("aria-invalid", parsed.error ? "true" : "false");
    updateDirty();
  }

  function fieldControl(item) {
    const type = controlType(item);
    const value = draft.get(item.key);
    let control;
    if (type === "boolean") {
      control = el("select", { class: "input", "data-setting-control": item.key });
      control.append(el("option", { value: "true", text: "启用" }));
      control.append(el("option", { value: "false", text: "关闭" }));
      control.value = value ? "true" : "false";
      control.addEventListener("change", () => {
        draft.set(item.key, control.value === "true");
        updateFieldError(item);
      });
      return control;
    }
    if (type === "select") {
      control = el("select", { class: "input", "data-setting-control": item.key });
      const options =
        item.key === "app.theme_default"
          ? [
              ["dark", "深色"],
              ["light", "浅色"],
            ]
          : TIMEZONE_OPTIONS.map((zone) => [zone, zone]);
      for (const [optionValue, label] of options) {
        control.append(el("option", { value: optionValue, text: label }));
      }
      control.value = value;
      control.addEventListener("change", () => {
        draft.set(item.key, control.value);
        updateFieldError(item);
      });
      return control;
    }
    if (type === "json") {
      control = el("textarea", {
        class: "input settings-json",
        rows: String(value).split("\n").length + 1,
        "data-setting-control": item.key,
        spellcheck: "false",
      });
      control.value = value;
      control.addEventListener("input", () => {
        draft.set(item.key, control.value);
        updateFieldError(item);
      });
      return control;
    }
    control = el("input", {
      class: "input",
      type: type === "number" ? "number" : "text",
      "data-setting-control": item.key,
    });
    if (type === "number") control.step = "any";
    if (item.key === "stats.timezone") control.setAttribute("list", "settings-timezones");
    control.value = value;
    control.addEventListener("input", () => {
      draft.set(item.key, control.value);
      updateFieldError(item);
    });
    return control;
  }

  function renderGroup(category, groupItems) {
    const labels = CATEGORY_LABELS[category] || [category, `// ${category.toUpperCase()}`];
    const group = el("section", { class: "panel settings-section" }, [
      el("div", { class: "settings-section-head" }, [
        el("h2", { text: labels[0] }),
        el("span", { class: "eyebrow", text: labels[1] }),
      ]),
      el("p", {
        class: "small-print",
        text: "只支持既有设置项和校验范围；复杂对象使用 JSON 编辑，保存前会校验。",
      }),
      ...groupItems.map((item) =>
        el("div", { class: "settings-field" }, [
          el("div", { class: "settings-field-label" }, [
            el("div", { class: "settings-label-row" }, [
              el("span", { class: "settings-label", text: item.description || item.key }),
              el("code", { class: "settings-key", text: item.key }),
              statusChip(
                sameValue(item.value, item.default) ? "默认" : "已修改",
                sameValue(item.value, item.default) ? "background" : "warn",
              ),
            ]),
            el("span", {
              class: "small-print",
              text: `分类 ${item.category}${item.updated_at ? ` · 更新于 ${formatTime(item.updated_at)}` : ""}`,
            }),
          ]),
          el("div", { class: "settings-control" }, [
            fieldControl(item),
            el("p", { class: "settings-error", "data-settings-error": item.key, hidden: true }),
          ]),
        ]),
      ),
    ]);
    if (category === "ai") {
      group.append(
        el("div", { class: "settings-inline-link" }, [
          el("a", { class: "link-action", href: "/ai", "data-link": "" }, ["前往 AI 服务商与模型配置"]),
        ]),
      );
    }
    if (category === "review") {
      group.append(
        el("p", {
          class: "small-print",
          text: "review.strategy 的阶段五实现只注册 sm2；review.include_exams 是考试纳入复习的唯一切换。",
        }),
      );
    }
    if (category === "backup") {
      group.append(
        el("div", { class: "settings-inline-link" }, [
          el("a", { class: "link-action", href: "/backups", "data-link": "" }, ["前往数据备份与恢复"]),
          el("span", {
            class: "small-print",
            text: "备份文件不包含主密钥；恢复前会自动生成 pre_restore 安全备份。",
          }),
        ]),
      );
    }
    return group;
  }

  function renderHealth() {
    if (!health) {
      return el("section", { class: "panel settings-health" }, [
        el("p", { class: "small-print", text: "无法读取系统健康状态；设置仍可编辑。" }),
      ]);
    }
    const checks = health.checks || {};
    const rows = [
      ["服务状态", health.status === "ok", health.status],
      ["Worker", Boolean(checks.worker?.ok), checks.worker?.ok ? "心跳正常" : "心跳异常"],
      ["OCR", Boolean(checks.ocr?.ok), checks.ocr?.ok ? "可用" : "不可用"],
      [
        "迁移",
        Boolean(checks.migrations?.current && checks.migrations.current === checks.migrations.head),
        `${checks.migrations?.current || "未知"} / ${checks.migrations?.head || "未知"}`,
      ],
      [
        "存储",
        Boolean(checks.storage?.uploads_writable && checks.storage?.backups_writable),
        "上传与备份目录可写",
      ],
    ];
    return el("section", { class: "panel settings-health" }, [
      el("div", { class: "settings-section-head" }, [
        el("h2", { text: "系统健康" }),
        el("span", { class: "eyebrow", text: "// HEALTH" }),
      ]),
      el(
        "div",
        { class: "settings-health-row" },
        rows.map(([label, ok, detail]) =>
          statusChip(`${label}：${ok ? "正常" : "异常"}（${detail}）`, ok ? "ok" : "warn"),
        ),
      ),
      el("p", {
        class: "small-print",
        text: "Worker、OCR 或迁移异常时请查看 docs/troubleshooting.md 或服务日志；修改 OCR 路径后保存并观察此面板。",
      }),
    ]);
  }

  async function save() {
    if (saving) return;
    const { changes, errors } = collectChanges();
    fieldErrors = errors;
    for (const item of items) {
      const node = container.querySelector(`[data-settings-error="${item.key}"]`);
      if (node) {
        node.textContent = errors.get(item.key) || "";
        node.hidden = !errors.has(item.key);
      }
    }
    if (errors.size) {
      feedback = "有些设置项格式无效，请先修正。";
      render();
      return;
    }
    if (!Object.keys(changes).length) {
      feedback = "没有需要保存的更改。";
      render();
      return;
    }
    if (
      Object.keys(changes).some((key) => key.startsWith("security.")) &&
      !window.confirm(
        "即将保存安全设置，可能影响当前设备的访问（网段、限流、扩展名等）。确认继续？",
      )
    ) {
      feedback = "已取消保存安全设置。";
      render();
      return;
    }
    saving = true;
    render();
    try {
      const data = await apiPut("/settings", { settings: changes });
      if (!active) return;
      items = data.items || [];
      resetDraft();
      feedback = `设置已保存：${Object.keys(changes).length} 项。`;
    } catch (error) {
      if (active) {
        if (error?.data?.errors) {
          for (const itemError of error.data.errors) {
            if (itemError.key) fieldErrors.set(itemError.key, itemError.message || "设置值无效");
          }
        }
        feedback = `保存设置失败：${describeError(error)}`;
      }
    } finally {
      if (active) {
        saving = false;
        render();
      }
    }
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("设置提示", feedback));
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取设置…" }));
      return;
    }
    if (!loaded) {
      container.append(notice("无法读取设置", loadError || "请稍后重试"));
      container.append(
        el("button", {
          class: "button button-primary",
          type: "button",
          on: { click: () => load() },
          text: "重试",
        }),
      );
      return;
    }
    if (!items.length) {
      container.append(
        el("p", { class: "empty-panel", text: "没有可显示的设置项。请先初始化设置。" }),
      );
      return;
    }
    container.append(
      renderHealth(),
      el("div", { class: "settings-toolbar panel" }, [
        el("div", { class: "settings-toolbar-copy" }, [
          el("span", { class: "eyebrow", text: "// WHITELIST" }),
          el("span", { id: "settings-dirty-status", class: "small-print" }),
        ]),
        el("div", { class: "button-row" }, [
          el("button", {
            class: "button button-ghost",
            type: "button",
            disabled: saving,
            on: { click: resetDraftAndRender },
            text: "还原未保存",
          }),
          el("button", {
            id: "settings-save-button",
            class: "button button-primary",
            type: "button",
            disabled: saving,
            on: { click: save },
            text: saving ? "正在保存…" : "保存设置",
          }),
        ]),
      ]),
    );
    const groups = new Map();
    for (const item of items) {
      const category = item.category || "other";
      if (!groups.has(category)) groups.set(category, []);
      groups.get(category).push(item);
    }
    const ordered = [
      ...CATEGORY_ORDER.filter((category) => groups.has(category)),
      ...[...groups.keys()].filter((category) => !CATEGORY_ORDER.includes(category)),
    ];
    for (const category of ordered) {
      container.append(renderGroup(category, groups.get(category)));
    }
    container.append(
      el("datalist", { id: "settings-timezones" }, TIMEZONE_OPTIONS.map((zone) => el("option", { value: zone }))),
    );
    for (const item of items) {
      const node = container.querySelector(`[data-settings-error="${item.key}"]`);
      if (node && fieldErrors.has(item.key)) {
        node.textContent = fieldErrors.get(item.key);
        node.hidden = false;
      }
    }
    updateDirty();
  }

  function resetDraftAndRender() {
    resetDraft();
    feedback = "已还原未保存的更改。";
    render();
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取设置…" }),
  );
  await load();
}
