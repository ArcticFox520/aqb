import { apiDelete, apiGet, apiPost, apiPut } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import {
  capabilityText,
} from "../question-ui.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";

const PURPOSE_LABELS = {
  knowledge_extraction: "知识点提取",
  question_generation: "题目生成",
  document_analysis: "资料分析",
  text_grading: "文本阅卷",
  image_recognition: "图片识别",
  image_grading: "图片阅卷",
};

function field(label, control, hint = null) {
  return el("div", { class: "field" }, [
    el("span", { text: label }),
    control,
    hint ? el("span", { class: "field-hint", text: hint }) : null,
  ]);
}

function input(attrs = {}) {
  return el("input", { class: "input", ...attrs });
}

function checkbox(label, attrs = {}) {
  return el("label", { class: "field-check" }, [
    el("input", { type: "checkbox", ...attrs }),
    el("span", { text: label }),
  ]);
}

function select(options, value) {
  const node = el("select", { class: "input" });
  for (const [optionValue, optionLabel] of options) {
    node.append(el("option", { value: optionValue, text: optionLabel }));
  }
  node.value = value ?? "";
  return node;
}

function capabilitySelect(value, name) {
  const node = select(
    [
      ["unknown", "未知"],
      ["true", "支持"],
      ["false", "不支持"],
    ],
    value === true ? "true" : value === false ? "false" : "unknown",
  );
  node.name = name;
  return node;
}

function capabilityValue(selectNode) {
  if (selectNode.value === "true") {
    return true;
  }
  if (selectNode.value === "false") {
    return false;
  }
  return null;
}

export async function renderAiConfig(container, _params, route) {
  let active = true;
  let providers = [];
  let models = [];
  let bindingData = { bindings: {}, purposes: [], models: [] };
  let usage = null;
  let editingProvider = null;
  let editingModel = null;
  let testResult = null;
  let feedback = null;
  let busy = false;

  route.registerCleanup(() => {
    active = false;
  });

  container.append(el("p", { class: "loading", text: "正在读取 AI 配置…" }));

  async function refresh() {
    try {
      const [providerData, modelData, binding, usageData] = await Promise.all([
        apiGet("/ai/providers"),
        apiGet("/ai/models"),
        apiGet("/ai/bindings"),
        apiGet("/ai/usage?page_size=1"),
      ]);
      if (!active) {
        return;
      }
      providers = providerData.items || [];
      models = modelData.items || [];
      bindingData = binding;
      usage = usageData;
      if (
        editingProvider &&
        !providers.some((item) => item.id === editingProvider.id)
      ) {
        editingProvider = null;
      }
      if (editingModel && !models.some((item) => item.id === editingModel.id)) {
        editingModel = null;
      }
      render();
    } catch (error) {
      if (active) {
        renderFatal(error);
      }
    }
  }

  function applyModelToBindingData(saved) {
    const current = bindingData.models || [];
    if (saved.enabled) {
      bindingData.models = current.some((item) => item.id === saved.id)
        ? current.map((item) => (item.id === saved.id ? { ...item, ...saved } : item))
        : [...current, saved];
    } else {
      bindingData.models = current.filter((item) => item.id !== saved.id);
      for (const [purpose, modelId] of Object.entries(bindingData.bindings || {})) {
        if (modelId === saved.id) {
          bindingData.bindings[purpose] = null;
        }
      }
    }
  }

  function removeModelFromBindingData(modelId) {
    bindingData.models = (bindingData.models || []).filter((item) => item.id !== modelId);
    for (const [purpose, boundId] of Object.entries(bindingData.bindings || {})) {
      if (boundId === modelId) {
        bindingData.bindings[purpose] = null;
      }
    }
  }

  function renderFatal(error) {
    container.replaceChildren(
      pageHeading(),
      notice("无法读取 AI 配置", describeError(error)),
    );
  }

  function pageHeading() {
    return el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// AI" }),
      el("h1", { class: "page-title", text: "AI 模型配置" }),
      el("p", {
        class: "page-lede",
        text: "配置 OpenAI-compatible 服务商、模型能力与六个用途的绑定。API Key 只显示末 4 位，不会回填到表单。",
      }),
    ]);
  }

  function render() {
    container.replaceChildren();
    const heading = pageHeading();
    container.append(heading);
    if (feedback) {
      container.append(feedback);
      feedback = null;
    }
    const actions = el("div", { class: "page-actions" }, [
      el("a", { class: "link-action", href: "/generate", "data-link": "" }, ["去生成题目"]),
      el("a", { class: "button button-ghost", href: "/generations", "data-link": "" }, ["生成审核"]),
      el("a", { class: "button button-ghost", href: "/banks", "data-link": "" }, ["题库管理"]),
    ]);
    container.append(actions);
    const testPanel = renderTestResult();
    if (testPanel) {
      container.append(testPanel);
    }
    if (!bindingData.bindings?.question_generation) {
      const warning = notice(
        "尚未绑定「题目生成」用途模型",
        "可以在下方「用途绑定」完成绑定，或在生成页临时选择模型覆盖。",
      );
      warning.append(
        el("a", { class: "link-action", href: "/generate", "data-link": "" }, ["前往生成题目"]),
      );
      container.append(warning);
    }
    container.append(renderProviders());
    container.append(renderModels());
    container.append(renderBindings());
    container.append(renderUsage());
  }

  function renderProviders() {
    const panel = el("section", { class: "panel ai-panel" });
    panel.append(
      el("div", { class: "panel-title" }, [
        el("h3", { text: "服务商" }),
        el("span", { class: "eyebrow", text: "// PROVIDERS" }),
      ]),
      el("div", { class: "panel-actions" }, [
        el(
          "button",
          {
            class: "button button-primary button-sm",
            type: "button",
            on: {
              click: () => {
                editingProvider = null;
                render();
              },
            },
          },
          ["新增服务商"],
        ),
      ]),
    );
    const list = el("div", { class: "ai-record-list" });
    if (!providers.length) {
      list.append(
        el("p", { class: "empty-panel", text: "还没有 AI 服务商。先添加一个 OpenAI-compatible 服务商。" }),
      );
    }
    for (const provider of providers) {
      const actionButtons = el("div", { class: "action-row" }, [
        el(
          "button",
          {
            class: "button button-ghost button-sm",
            type: "button",
            on: {
              click: () => runTest(provider.id, null),
            },
          },
          ["测试连接"],
        ),
        el(
          "button",
          {
            class: "button button-ghost button-sm",
            type: "button",
            on: {
              click: () => {
                editingProvider = provider;
                render();
              },
            },
          },
          ["编辑"],
        ),
        el(
          "button",
          {
            class: "button button-danger button-sm",
            type: "button",
            on: { click: () => removeProvider(provider) },
          },
          ["删除"],
        ),
      ]);
      list.append(
        el("div", { class: "ai-record" }, [
          el("div", { class: "ai-record-main" }, [
            el("strong", { text: provider.name }),
            el("span", { class: "small-print", text: provider.base_url }),
            el("span", { class: "small-print" }, [
              provider.has_api_key
                ? `密钥末 4 位：${provider.api_key_hint || "—"}`
                : "尚未设置 API Key",
            ]),
          ]),
          el("div", { class: "ai-record-side" }, [
            statusChip(provider.enabled ? "启用" : "停用", provider.enabled ? "ok" : "idle"),
            provider.last_test_status
              ? statusChip(
                  provider.last_test_status === "ok" ? "测试通过" : "测试失败",
                  provider.last_test_status === "ok" ? "ok" : "danger",
                )
              : statusChip("未测试"),
            el("span", { class: "small-print", text: formatTime(provider.last_test_at) }),
          ]),
          actionButtons,
        ]),
      );
    }
    panel.append(list);
    const form = renderProviderForm();
    if (form) {
      panel.append(form);
    }
    return panel;
  }

  function renderProviderForm() {
    const provider = editingProvider;
    const form = el("form", {
      class: "ai-form ai-provider-create",
      on: {
        submit: async (event) => {
          event.preventDefault();
          if (busy) {
            return;
          }
          busy = true;
          const name = form.elements.provider_name.value.trim();
          const baseUrl = form.elements.provider_url.value.trim();
          const apiKey = form.elements.provider_key.value.trim();
          const clearKey = form.elements.provider_clear_key
            ? form.elements.provider_clear_key.checked
            : false;
          const timeout = Number(form.elements.provider_timeout.value || 60);
          const retries = Number(form.elements.provider_retries.value || 0);
          const enabled = form.elements.provider_enabled.checked;
          const payload = {
            name,
            base_url: baseUrl,
            timeout_seconds: timeout,
            max_retries: retries,
            enabled,
          };
          if (!provider) {
            if (apiKey) {
              payload.api_key = apiKey;
            }
          } else if (clearKey) {
            payload.api_key = "";
          } else if (apiKey) {
            payload.api_key = apiKey;
          }
          try {
            let saved;
            if (provider) {
              saved = await apiPut(`/ai/providers/${provider.id}`, payload);
              providers = providers.map((item) => (item.id === saved.id ? saved : item));
              models = models.map((item) =>
                item.provider_id === saved.id
                  ? { ...item, provider_name: saved.name }
                  : item,
              );
              bindingData.models = (bindingData.models || []).map((item) =>
                item.provider_id === saved.id
                  ? { ...item, provider_name: saved.name }
                  : item,
              );
            } else {
              saved = await apiPost("/ai/providers", payload);
              providers = [...providers, saved];
            }
            editingProvider = null;
            feedback = notice(provider ? "服务商已更新" : "服务商已创建");
            render();
          } catch (error) {
            if (active) {
              feedback = notice("保存服务商失败", describeError(error));
              render();
            }
          } finally {
            busy = false;
          }
        },
      },
    }, [
      el("h4", { text: provider ? `编辑服务商：${provider.name}` : "新增服务商" }),
      el("div", { class: "form-grid" }, [
        field("名称", input({ name: "provider_name", required: true, value: provider?.name || "" })),
        field("Base URL", input({ name: "provider_url", required: true, value: provider?.base_url || "", placeholder: "https://api.example.com/v1" })),
        field(
          provider ? "API Key（留空不修改）" : "API Key",
          input({ name: "provider_key", type: "password", autocomplete: "off", placeholder: "只在本次请求中提交" }),
          "创建后只返回末 4 位提示，不回填明文。",
        ),
        field("超时（秒）", input({ name: "provider_timeout", type: "number", min: "1", step: "1", value: provider?.timeout_seconds ?? 60 })),
        field("最大重试次数", input({ name: "provider_retries", type: "number", min: "0", step: "1", value: provider?.max_retries ?? 2 })),
        field("状态", checkbox("启用", { name: "provider_enabled", checked: provider ? provider.enabled : true })),
        provider
          ? field("密钥操作", checkbox("清除已保存的 API Key", { name: "provider_clear_key" }))
          : null,
      ]),
      el("div", { class: "button-row" }, [
        el("button", { class: "button button-primary", type: "submit", text: provider ? "保存修改" : "创建服务商" }),
        provider
          ? el("button", {
              class: "button button-ghost",
              type: "button",
              on: {
                click: () => {
                  editingProvider = null;
                  render();
                },
              },
              text: "取消编辑",
            })
          : null,
      ]),
    ]);
    return form;
  }

  function renderModels() {
    const panel = el("section", { class: "panel ai-panel" });
    panel.append(
      el("div", { class: "panel-title" }, [
        el("h3", { text: "模型" }),
        el("span", { class: "eyebrow", text: "// MODELS" }),
      ]),
      el("div", { class: "panel-actions" }, [
        el(
          "button",
          {
            class: "button button-primary button-sm",
            type: "button",
            disabled: !providers.length,
            on: {
              click: () => {
                editingModel = null;
                render();
              },
            },
          },
          ["新增模型"],
        ),
      ]),
    );
    if (!providers.length) {
      panel.append(el("p", { class: "empty-panel", text: "请先创建一个服务商。" }));
      return panel;
    }
    const list = el("div", { class: "ai-record-list" });
    if (!models.length) {
      list.append(el("p", { class: "empty-panel", text: "还没有模型。型号名称要与服务商实际支持的 model 一致。" }));
    }
    for (const model of models) {
      const caps = model.capabilities || {};
      const capabilityChips = [
        capabilityText("视觉", caps.vision),
        capabilityText("结构化输出", caps.structured_output),
        capabilityText("JSON 模式", caps.json_mode),
      ].map((text) => statusChip(text));
      list.append(
        el("div", { class: "ai-record" }, [
          el("div", { class: "ai-record-main" }, [
            el("strong", { text: model.model_name }),
            el("span", { class: "small-print", text: `${model.provider_name || "未知服务商"}${model.display_name ? ` · ${model.display_name}` : ""}` }),
            el("div", { class: "chip-row" }, capabilityChips),
          ]),
          el("div", { class: "ai-record-side" }, [
            statusChip(model.enabled ? "启用" : "停用", model.enabled ? "ok" : "idle"),
            el("span", { class: "small-print", text: model.last_probe_at ? `检测：${model.last_probe_status || "—"}` : "未检测" }),
          ]),
          el("div", { class: "action-row" }, [
            el(
              "button",
              {
                class: "button button-ghost button-sm",
                type: "button",
                on: { click: () => runTest(model.provider_id, model.id) },
              },
              ["测试能力"],
            ),
            el(
              "button",
              {
                class: "button button-ghost button-sm",
                type: "button",
                on: {
                  click: () => {
                    editingModel = model;
                    render();
                  },
                },
              },
              ["编辑"],
            ),
            el(
              "button",
              {
                class: "button button-danger button-sm",
                type: "button",
                on: { click: () => removeModel(model) },
              },
              ["删除"],
            ),
          ]),
        ]),
      );
    }
    panel.append(list, renderModelForm());
    return panel;
  }

  function renderModelForm() {
    const model = editingModel;
    const providerOptions = providers.map((provider) => [
      provider.id,
      `${provider.name}${provider.enabled ? "" : "（已停用）"}`,
    ]);
    const providerSelect = select(
      providerOptions,
      model?.provider_id || providerOptions[0]?.[0],
    );
    providerSelect.name = "model_provider";
    const form = el("form", {
      class: "ai-form",
      on: {
        submit: async (event) => {
          event.preventDefault();
          if (busy) {
            return;
          }
          busy = true;
          const capabilities = {};
          for (const name of ["vision", "structured_output", "json_mode"]) {
            capabilities[name] = {
              supported: capabilityValue(form.elements[`cap_${name}`]),
            };
          }
          const numberOrNull = (value) => (String(value).trim() === "" ? null : Number(value));
          const payload = {
            provider_id: form.elements.model_provider.value,
            model_name: form.elements.model_name.value.trim(),
            display_name: form.elements.model_display.value.trim() || null,
            context_window: numberOrNull(form.elements.model_context.value),
            max_output_tokens: numberOrNull(form.elements.model_output.value),
            default_temperature: numberOrNull(form.elements.model_temperature.value),
            capabilities,
            enabled: form.elements.model_enabled.checked,
          };
          try {
            let saved;
            if (model) {
              saved = await apiPut(`/ai/models/${model.id}`, payload);
              models = models.map((item) => (item.id === saved.id ? saved : item));
            } else {
              saved = await apiPost("/ai/models", payload);
              models = [...models, saved];
            }
            applyModelToBindingData(saved);
            editingModel = null;
            feedback = notice(model ? "模型已更新" : "模型已创建");
            render();
          } catch (error) {
            if (active) {
              feedback = notice("保存模型失败", describeError(error));
              render();
            }
          } finally {
            busy = false;
          }
        },
      },
    }, [
      el("h4", { text: model ? `编辑模型：${model.model_name}` : "新增模型" }),
      el("div", { class: "form-grid" }, [
        field("服务商", providerSelect),
        field("模型名称", input({ name: "model_name", required: true, value: model?.model_name || "", placeholder: "例如 gpt-4o-mini" })),
        field("显示名称", input({ name: "model_display", value: model?.display_name || "" })),
        field("上下文窗口", input({ name: "model_context", type: "number", min: "1", step: "1", value: model?.context_window ?? "" })),
        field("最大输出", input({ name: "model_output", type: "number", min: "1", step: "1", value: model?.max_output_tokens ?? "" })),
        field("默认温度", input({ name: "model_temperature", type: "number", min: "0", max: "2", step: "0.1", value: model?.default_temperature ?? "" })),
        field("能力：视觉", capabilitySelect(model?.capabilities?.vision?.supported, "cap_vision")),
        field("能力：结构化输出", capabilitySelect(model?.capabilities?.structured_output?.supported, "cap_structured_output")),
        field("能力：JSON 模式", capabilitySelect(model?.capabilities?.json_mode?.supported, "cap_json_mode")),
        field("状态", checkbox("启用", { name: "model_enabled", checked: model ? model.enabled : true })),
      ]),
      el("p", { class: "small-print", text: "手动能力声明会标记来源为 manual；未知能力不等于支持，生成任务会走严格解析降级。" }),
      el("div", { class: "button-row" }, [
        el("button", { class: "button button-primary", type: "submit", text: model ? "保存修改" : "创建模型" }),
        model
          ? el("button", {
              class: "button button-ghost",
              type: "button",
              on: {
                click: () => {
                  editingModel = null;
                  render();
                },
              },
              text: "取消编辑",
            })
          : null,
      ]),
    ]);
    return form;
  }

  function renderBindings() {
    const panel = el("section", { class: "panel ai-panel" });
    panel.append(
      el("div", { class: "panel-title" }, [
        el("h3", { text: "用途绑定" }),
        el("span", { class: "eyebrow", text: "// BINDINGS" }),
      ]),
      el("p", { class: "small-print", text: "未绑定时生成、阅卷等任务会明确返回 40905；不会猜测模型。" }),
    );
    const models = bindingData.models || [];
    const modelOptions = [
      ["", "未绑定"],
      ...models.map((model) => [
        model.id,
        `${model.provider_name || ""} · ${model.model_name}`,
      ]),
    ];
    const selects = {};
    const form = el("form", {
      class: "ai-form",
      on: {
        submit: async (event) => {
          event.preventDefault();
          if (busy) {
            return;
          }
          busy = true;
          const bindings = {};
          for (const purpose of bindingData.purposes || []) {
            bindings[purpose] = selects[purpose].value || null;
          }
          try {
            bindingData = await apiPut("/ai/bindings", { bindings });
            feedback = notice("用途绑定已保存");
            render();
          } catch (error) {
            if (active) {
              feedback = notice("保存用途绑定失败", describeError(error));
              render();
            }
          } finally {
            busy = false;
          }
        },
      },
    });
    const grid = el("div", { class: "form-grid" });
    for (const purpose of bindingData.purposes || []) {
      const selectNode = select(modelOptions, bindingData.bindings?.[purpose] || "");
      selects[purpose] = selectNode;
      grid.append(field(PURPOSE_LABELS[purpose] || purpose, selectNode));
    }
    form.append(
      grid,
      el("div", { class: "button-row" }, [
        el("button", { class: "button button-primary", type: "submit", text: "保存绑定" }),
        el("a", { class: "button button-ghost", href: "/generate", "data-link": "", text: "去生成题目" }),
      ]),
    );
    panel.append(form);
    return panel;
  }

  function renderUsage() {
    const summary = usage?.summary || {};
    const panel = el("section", { class: "panel ai-panel" });
    panel.append(
      el("div", { class: "panel-title" }, [
        el("h3", { text: "用量摘要" }),
        el("span", { class: "eyebrow", text: "// USAGE" }),
      ]),
      el("div", { class: "usage-grid" }, [
        usageStat("请求数", summary.requests),
        usageStat("成功 / 失败", `${summary.success ?? 0} / ${summary.errors ?? 0}`),
        usageStat("总 Token", summary.total_tokens),
        usageStat("平均耗时", summary.avg_latency_ms == null ? "—" : `${Math.round(summary.avg_latency_ms)} ms`),
      ]),
    );
    return panel;
  }

  function usageStat(label, value) {
    return el("div", { class: "usage-stat" }, [
      el("span", { class: "eyebrow", text: label }),
      el("strong", { text: String(value ?? 0) }),
    ]);
  }

  function renderTestResult() {
    if (!testResult) {
      return null;
    }
    const data = testResult.data;
    const rows = Object.entries(data.checks || {}).map(([name, result]) => {
      const isConnectivity = name === "connectivity";
      let label = result.ok ? "通过" : "未通过";
      if (!isConnectivity) {
        label = result.supported === true ? "支持" : result.supported === false ? "不支持" : "未知";
      }
      return el("div", { class: "test-row" }, [
        el("strong", { text: { connectivity: "连通性", structured_output: "结构化输出", vision: "视觉" }[name] || name }),
        statusChip(
          label,
          result.ok ? "ok" : result.supported === false ? "idle" : "danger",
        ),
        result.error ? el("span", { class: "small-print", text: result.error }) : null,
        result.latency_ms != null ? el("span", { class: "small-print", text: `${result.latency_ms} ms` }) : null,
      ]);
    });
    return el("section", { class: "panel ai-panel test-panel" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "测试结果" }),
        statusChip(data.ok ? "全部通过" : "有未通过项", data.ok ? "ok" : "warn"),
      ]),
      el("div", { class: "test-list" }, rows),
      data.error ? el("p", { class: "error-text", text: String(data.error) }) : null,
      el("p", { class: "small-print", text: data.capabilities_saved ? "能力检测结果已保存。" : "能力检测结果未写入模型。" }),
    ]);
  }

  async function runTest(providerId, modelId) {
    if (busy) {
      return;
    }
    busy = true;
    try {
      const body = { provider_id: providerId, checks: ["connectivity"] };
      if (modelId) {
        body.model_id = modelId;
        body.checks = ["connectivity", "structured_output", "vision"];
      }
      const data = await apiPost("/ai/test", body);
      testResult = { data };
      const [providerData, modelData] = await Promise.all([
        apiGet("/ai/providers"),
        apiGet("/ai/models"),
      ]);
      if (active) {
        providers = providerData.items || [];
        models = modelData.items || [];
        bindingData.models = models.filter((item) => item.enabled);
        render();
      }
    } catch (error) {
      testResult = {
        data: {
          ok: false,
          checks: {},
          capabilities_saved: false,
          error: describeError(error),
        },
      };
      if (active) {
        render();
      }
    } finally {
      busy = false;
    }
  }

  async function removeProvider(provider) {
    if (!window.confirm(`删除服务商「${provider.name}」？仍被用途绑定的模型需要先确认强制删除。`)) {
      return;
    }
    try {
      await apiDelete(`/ai/providers/${provider.id}?force=true`);
      providers = providers.filter((item) => item.id !== provider.id);
      const removedModels = models
        .filter((item) => item.provider_id === provider.id)
        .map((item) => item.id);
      models = models.filter((item) => item.provider_id !== provider.id);
      for (const modelId of removedModels) {
        removeModelFromBindingData(modelId);
      }
      if (editingProvider?.id === provider.id) {
        editingProvider = null;
      }
      if (editingModel && editingModel.provider_id === provider.id) {
        editingModel = null;
      }
      feedback = notice("服务商已删除");
      render();
    } catch (error) {
      if (active) {
        feedback = notice("删除服务商失败", describeError(error));
        render();
      }
    }
  }

  async function removeModel(model) {
    if (!window.confirm(`删除模型「${model.model_name}」？如仍被用途绑定，会解除绑定。`)) {
      return;
    }
    try {
      await apiDelete(`/ai/models/${model.id}?force=true`);
      models = models.filter((item) => item.id !== model.id);
      removeModelFromBindingData(model.id);
      if (editingModel?.id === model.id) {
        editingModel = null;
      }
      feedback = notice("模型已删除，相关用途绑定已解除");
      render();
    } catch (error) {
      if (active) {
        feedback = notice("删除模型失败", describeError(error));
        render();
      }
    }
  }

  await refresh();
}
