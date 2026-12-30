import { apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, taskStatusChip } from "../document-ui.js";
import { DIFFICULTIES } from "../question-ui.js";

const DEFAULT_TYPES = ["single_choice", "multiple_choice", "true_false", "short_answer"];
const TYPE_OPTIONS = [
  ["single_choice", "单选"],
  ["multiple_choice", "多选"],
  ["true_false", "判断"],
  ["fill_blank", "填空"],
  ["short_answer", "简答"],
  ["calculation", "计算"],
  ["comprehensive", "综合"],
];

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function field(label, control, hint = null) {
  return el("div", { class: "field" }, [
    el("span", { text: label }),
    control,
    hint ? el("span", { class: "field-hint", text: hint }) : null,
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

function checkbox(label, attrs = {}) {
  return el("label", { class: "field-check" }, [
    el("input", { type: "checkbox", ...attrs }),
    el("span", { text: label }),
  ]);
}

export async function renderGenerate(container, _params, route) {
  let active = true;
  let banks = [];
  let documents = [];
  let points = [];
  let bindingData = { bindings: {}, models: [] };
  let busy = false;
  let feedback = null;
  let form = null;
  let docSelect;
  let bankSelect;
  let kpContainer;
  let difficultySelect;
  let runningTask = null;
  let pollTimer = null;
  let navigateTimer = null;

  route.registerCleanup(() => {
    active = false;
    if (pollTimer) {
      window.clearTimeout(pollTimer);
    }
    if (navigateTimer) {
      window.clearTimeout(navigateTimer);
    }
  });

  container.append(el("p", { class: "loading", text: "正在读取生成来源…" }));

  function heading() {
    return el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// GENERATE" }),
      el("h1", { class: "page-title", text: "AI 题目生成" }),
      el("p", {
        class: "page-lede",
        text: "选择资料或知识点，指定数量、题型和难度。生成结果先进入待审核，不会直接进入正式题库。",
      }),
    ]);
  }

  function renderFatal(error) {
    container.replaceChildren(heading(), notice("无法读取生成数据", describeError(error)));
  }

  function syncPoints() {
    if (!kpContainer || !bankSelect) {
      return;
    }
    const bankId = bankSelect.value;
    for (const node of kpContainer.querySelectorAll("[data-kp-bank]")) {
      const matches = node.dataset.kpBank === bankId;
      node.classList.toggle("is-hidden", !matches);
      if (!matches) {
        const input = node.querySelector("input");
        if (input) {
          input.checked = false;
        }
      }
    }
  }

  function render() {
    container.replaceChildren(heading());
    if (feedback) {
      container.append(feedback);
      feedback = null;
    }
    container.append(
      el("div", { class: "page-actions" }, [
        el("a", { class: "button button-ghost", href: "/generations", "data-link": "" }, ["生成历史 / 审核"]),
        el("a", { class: "button button-ghost", href: "/ai", "data-link": "" }, ["AI 模型配置"]),
      ]),
    );
    if (runningTask) {
      container.append(renderRunningTask());
    }
    form = el("form", {
      class: "panel gen-form",
      on: {
        submit: async (event) => {
          event.preventDefault();
          await submit();
        },
      },
    });
    const bankOptions = banks.map((bank) => [
      bank.id,
      `${bank.name}${bank.status === "archived" ? "（已归档）" : ""}`,
    ]);
    bankSelect = select(bankOptions, banks[0]?.id);
    bankSelect.name = "bank_id";
    bankSelect.addEventListener("change", syncPoints);
    if (!banks.length) {
      form.append(
        el("p", { class: "empty-panel" }, [
          "还没有题库。",
          el("a", { class: "link-action", href: "/banks", "data-link": "" }, ["先新建题库"]),
        ]),
      );
      container.append(form);
      return;
    }
    const parsedDocs = documents.filter((document) => document.parsed_page_count > 0);
    docSelect = select(
      [
        ["", "不使用资料"],
        ...parsedDocs.map((document) => [
          document.id,
          `${document.title}（${document.parsed_page_count} 页）`,
        ]),
      ],
      "",
    );
    docSelect.name = "document_id";
    const typeInputs = TYPE_OPTIONS.map(([value, label]) =>
      checkbox(label, {
        name: "question_type",
        value,
        checked: DEFAULT_TYPES.includes(value),
      }),
    );
    const modelOptions = [
      ["", "使用用途绑定"],
      ...(bindingData.models || []).map((model) => [
        model.id,
        `${model.provider_name || ""} · ${model.model_name}`,
      ]),
    ];
    const modelSelect = select(
      modelOptions,
      bindingData.bindings?.question_generation || "",
    );
    modelSelect.name = "model_id";
    difficultySelect = select(DIFFICULTIES, "medium");
    difficultySelect.name = "difficulty";
    const bound = bindingData.bindings?.question_generation;
    const fields = el("div", { class: "form-grid" }, [
      field("归属题库", bankSelect),
      field("资料（可选）", docSelect, "只列出至少已解析一页的资料。选择资料但未选知识点时，会根据正文出题。"),
      field("数量", el("input", { class: "input", name: "count", type: "number", min: "1", max: "50", value: "10" })),
      field("难度", difficultySelect),
      field("模型覆盖（可选）", modelSelect),
      field("补充要求", el("textarea", { class: "input textarea", name: "instructions", rows: "3", placeholder: "例如：侧重计算，不要判断题" })),
      field("自动提取知识点", checkbox("资料来源没有知识点时先自动提取", { name: "auto_extract", checked: true })),
    ]);
    form.append(
      el("div", { class: "panel-title" }, [
        el("h3", { text: "生成参数" }),
        el("span", { class: "eyebrow", text: "// PARAMETERS" }),
      ]),
      fields,
      el("div", { class: "field" }, [
        el("span", { text: "题型" }),
        el("div", { class: "check-grid" }, typeInputs),
      ]),
      el("div", { class: "kp-picker" }, [
        el("div", { class: "field-label", text: "知识点（可选；与资料同时选择时以知识点为主）" }),
        el("p", { class: "small-print", text: "知识点按当前题库筛选。" }),
        (kpContainer = el("div", { class: "kp-list" })),
      ]),
    );
    if (!bindingData.bindings?.question_generation) {
      const warning = notice(
        "尚未绑定「题目生成」用途模型，任务会返回 40905。",
        "可在上方选择模型覆盖，或前往 AI 配置完成绑定。",
      );
      warning.append(
        el("a", { class: "link-action", href: "/ai", "data-link": "" }, ["前往 AI 模型配置"]),
      );
      form.append(warning);
    }
    for (const point of points) {
      const inputNode = el("input", {
        type: "checkbox",
        name: "knowledge_point",
        value: point.id,
      });
      const labelNode = el("label", { class: "check-line", dataset: { kpBank: point.bank_id } }, [
        inputNode,
        el("span", { text: `${point.name}${point.description ? ` · ${point.description}` : ""}` }),
      ]);
      kpContainer.append(labelNode);
    }
    syncPoints();
    form.append(
      el("div", { class: "button-row" }, [
        el("button", { class: "button button-primary", type: "submit", disabled: busy || Boolean(runningTask), text: busy ? "正在提交…" : runningTask ? "任务进行中…" : "开始生成" }),
        el("span", { class: "small-print", text: "生成任务会在后台执行；下方显示任务进度与日志，完成后自动进入审核。" }),
      ]),
    );
    container.append(form);
  }

  function renderRunningTask() {
    const task = runningTask.task;
    const status = task?.task_status || task?.status || runningTask.status || "pending";
    const progress = Number(task?.progress ?? runningTask.progress ?? 0);
    const logs = runningTask.logs || [];
    return el("section", { class: "panel gen-running" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "当前生成任务" }),
        taskStatusChip(status),
      ]),
      el("p", { class: "small-print", text: `任务 ${runningTask.taskId} · 创建 ${formatTime(task?.created_at)}` }),
      el("div", { class: "progress-track", role: "progressbar", "aria-valuemin": "0", "aria-valuemax": "100", "aria-valuenow": String(progress) }, [
        el("span", { class: "progress-fill", style: `width: ${Math.max(0, Math.min(100, progress))}%` }),
      ]),
      task?.error_message ? el("p", { class: "error-text", text: task.error_message }) : null,
      runningTask.error ? el("p", { class: "error-text", text: runningTask.error }) : null,
      el("div", { class: "log-list" }, logs.length
        ? logs.map((log) =>
            el("div", { class: "log-row" }, [
              el("span", { class: "small-print", text: formatTime(log.created_at) }),
              el("span", { class: "log-message", text: log.message || "" }),
            ]),
          )
        : [el("p", { class: "empty-panel", text: "等待任务日志…" })]),
      el("div", { class: "button-row" }, [
        el("a", { class: "button button-ghost button-sm", href: `/generations/${runningTask.generationId}`, "data-link": "" }, ["打开任务详情"]),
        ["failed", "cancelled"].includes(status) || Boolean(runningTask.error)
          ? el("button", {
              class: "button button-ghost button-sm",
              type: "button",
              on: {
                click: () => {
                  runningTask = null;
                  render();
                },
              },
              text: "重新填写",
            })
          : null,
        el("span", { class: "small-print", text: "完成后会自动跳转到审核页；失败时会保留在此处显示原因。" }),
      ]),
    ]);
  }

  async function pollGeneration() {
    if (!active || !runningTask) {
      return;
    }
    if (pollTimer) {
      window.clearTimeout(pollTimer);
      pollTimer = null;
    }
    try {
      const [task, logData] = await Promise.all([
        apiGet(`/ai/generation/${runningTask.generationId}`),
        apiGet(`/ai/tasks/${runningTask.generationId}/logs?page_size=20`).catch(() => ({ items: [] })),
      ]);
      if (!active || !runningTask) {
        return;
      }
      runningTask = {
        ...runningTask,
        task,
        logs: logData.items || [],
        status: task.task_status || task.status,
        progress: task.progress,
      };
      render();
      const status = task.task_status || task.status;
      if (["succeeded", "partial"].includes(status)) {
        navigateTimer = window.setTimeout(() => {
          if (active) {
            navigate(`/generations/${runningTask.generationId}`);
          }
        }, 800);
      } else if (!["failed", "cancelled"].includes(status)) {
        pollTimer = window.setTimeout(pollGeneration, 6000);
      }
    } catch (error) {
      if (!active) {
        return;
      }
      runningTask = {
        ...runningTask,
        task: runningTask.task || {},
        error: describeError(error),
      };
      render();
    }
  }

  async function submit() {
    if (busy || runningTask || !form) {
      return;
    }
    const count = Number(form.elements.count.value);
    const bankId = bankSelect.value;
    if (!Number.isInteger(count) || count < 1 || count > 50) {
      feedback = notice("数量必须是 1 到 50 的整数");
      render();
      return;
    }
    const types = Array.from(form.querySelectorAll("input[name='question_type']:checked")).map((node) => node.value);
    if (!types.length) {
      feedback = notice("至少选择一种题型");
      render();
      return;
    }
    const documentId = docSelect.value || null;
    const knowledgeIds = Array.from(form.querySelectorAll("input[name='knowledge_point']:checked")).map((node) => node.value);
    if (!documentId && !knowledgeIds.length) {
      feedback = notice("请选择一份已解析资料，或至少选择一个知识点");
      render();
      return;
    }
    busy = true;
    feedback = null;
    const payload = {
      bank_id: bankId,
      count,
      question_types: types,
      difficulty: difficultySelect.value,
      model_id: form.elements.model_id.value || null,
      instructions: form.elements.instructions.value.trim() || null,
      auto_extract_knowledge: form.elements.auto_extract.checked,
    };
    if (documentId) {
      payload.document_id = documentId;
    }
    if (knowledgeIds.length) {
      payload.knowledge_point_ids = knowledgeIds;
    }
    try {
      const data = await apiPost("/ai/generation", payload);
      if (active) {
        runningTask = {
          generationId: data.generation_id,
          taskId: data.task_id,
          status: "pending",
          progress: 0,
          logs: [],
          task: null,
        };
        busy = false;
        render();
        pollGeneration();
      }
    } catch (error) {
      if (active) {
        feedback = notice("提交生成任务失败", describeError(error));
        if (error.code === 40905) {
          feedback.append(el("a", { class: "link-action", href: "/ai", "data-link": "" }, ["前往 AI 模型配置"]));
        }
      }
      busy = false;
      if (active) {
        render();
      }
    }
  }

  try {
    const [bankData, documentData, pointData, binding] = await Promise.all([
      apiGet("/banks"),
      apiGet("/documents?page_size=200"),
      apiGet("/knowledge-points?page_size=200"),
      apiGet("/ai/bindings"),
    ]);
    if (!active) {
      return;
    }
    banks = bankData.items || [];
    documents = documentData.items || [];
    points = pointData.items || [];
    bindingData = binding;
    render();
  } catch (error) {
    if (active) {
      renderFatal(error);
    }
  }
}
