import { apiDelete, apiGet, apiPost, apiPut, uploadAnswerImages } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, statusChip } from "../document-ui.js";
import { questionTypeLabel } from "../question-ui.js";

const IMAGE_EXTENSIONS = new Set(["jpg", "jpeg", "png", "webp", "bmp", "tiff", "tif"]);
const RECOGNITION_STATUS = {
  none: ["未识别", "idle"],
  pending: ["识别中", "background"],
  recognized: ["已识别（待确认）", "warn"],
  confirmed: ["已确认", "ok"],
  failed: ["识别失败", "warn"],
};
const ANSWER_STATUS = {
  draft: "草稿",
  submitted: "已提交",
  graded: "已评分",
  grading_failed: "判分失败",
};
const GRADING_STATUS = {
  pending_confirmation: "待确认",
  confirmed: "已确认",
  rejected: "已驳回",
  superseded: "已作废",
};
const TASK_TERMINAL = new Set(["succeeded", "partial", "failed", "cancelled"]);

function sectionTitle(title, eyebrow) {
  return el("div", { class: "section-title" }, [
    el("h2", { text: title }),
    el("span", { class: "eyebrow", text: eyebrow }),
  ]);
}

function modelVisionSupported(model) {
  const capability = model?.capabilities?.vision;
  return Boolean(capability && capability.supported === true);
}

export async function renderAnswerImages(container, params, route) {
  let active = true;
  let answerId = params.answerId;
  let detail = null;
  let loading = true;
  let feedback = "";
  let busy = false;
  let uploadLimits = { maxMb: 20, allowed: ["jpg", "jpeg", "png", "webp", "bmp", "tiff"] };
  let ocrAvailable = false;
  let visionAvailable = false;
  let ocrReason = "";
  let visionReason = "";
  let recognitionTaskId = null;
  let recognitionTaskStatus = null;
  let recognitionTaskError = "";
  let recognitionPollTimer = null;
  let recognizedDraft = "";
  let textDirty = false;
  let editorId = null;
  let editor = null;

  route.registerCleanup(() => {
    active = false;
    if (recognitionPollTimer) {
      window.clearTimeout(recognitionPollTimer);
      recognitionPollTimer = null;
    }
  });

  container.replaceChildren(
    el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// ANSWER IMAGES" }),
      el("h1", { class: "page-title", text: "图片作答 / 识别" }),
    ]),
    el("p", { class: "loading", text: "正在读取图片作答…" }),
  );

  function isDraft() {
    return detail?.answer?.status === "draft";
  }

  function currentAttachments() {
    return detail?.attachments || [];
  }

  function pageHeader() {
    const answer = detail?.answer;
    const question = detail?.question;
    return el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// ANSWER IMAGES" }),
      el("h1", { class: "page-title", text: "图片作答 / 识别" }),
      el("p", {
        class: "page-lede",
        text: question
          ? `${questionTypeLabel(question.type)} · ${answer?.status === "draft" ? "草稿阶段可上传、识别和确认文本" : "已提交，只读查看"}`
          : "上传多张图片，识别文字并在评分前确认。",
      }),
    ]);
  }

  function setCameraDraft() {
    const answer = detail?.answer;
    if (!answer || textDirty) {
      return;
    }
    recognizedDraft =
      answer.recognition_status === "confirmed"
        ? answer.answer_text || ""
        : answer.recognized_text || answer.answer_text || "";
  }

  function statusText(answer) {
    const entry = RECOGNITION_STATUS[answer.recognition_status] || [
      answer.recognition_status || "未知",
      "idle",
    ];
    return statusChip(entry[0], entry[1]);
  }

  function replaceDetail(data, { preserveDraft = false } = {}) {
    detail = data;
    if (!preserveDraft) {
      textDirty = false;
    }
    if (!textDirty) {
      setCameraDraft();
    }
  }

  async function loadDetail({ preserveDraft = false } = {}) {
    const data = await apiGet(`/answers/${answerId}`);
    replaceDetail(data, { preserveDraft });
  }

  async function load() {
    try {
      const [data, health, bindingData, modelData, settingsData, info] =
        await Promise.all([
          apiGet(`/answers/${answerId}`),
          apiGet("/system/health"),
          apiGet("/ai/bindings"),
          apiGet("/ai/models"),
          apiGet("/settings"),
          apiGet("/system/info"),
        ]);
      if (!active) {
        return;
      }
      replaceDetail(data);
      const settingsItems = settingsData.items || [];
      const maxMb = Number(
        settingsItems.find((item) => item.key === "security.image_max_file_mb")?.value,
      );
      if (Number.isFinite(maxMb) && maxMb > 0) {
        uploadLimits.maxMb = maxMb;
      }
      const allowed = (info.allowed_extensions || []).filter((ext) =>
        IMAGE_EXTENSIONS.has(String(ext).toLowerCase()),
      );
      if (allowed.length) {
        uploadLimits.allowed = allowed;
      }
      ocrAvailable = Boolean(health.checks?.ocr?.ok);
      ocrReason = ocrAvailable ? "" : health.checks?.ocr?.message || "OCR 当前不可用";
      const bindingId = bindingData.bindings?.image_recognition;
      const bindingModel = (modelData.items || []).find((model) => model.id === bindingId);
      visionAvailable = Boolean(bindingModel && modelVisionSupported(bindingModel));
      visionReason = visionAvailable
        ? ""
        : "未绑定支持视觉的 image_recognition 模型";
      loading = false;
      if (
        detail.answer.recognition_status === "pending" &&
        detail.answer.recognition_task_id
      ) {
        startPolling(detail.answer.recognition_task_id);
      }
      render();
    } catch (error) {
      if (!active) {
        return;
      }
      loading = false;
      feedback = `读取图片作答失败：${describeError(error)}`;
      render();
    }
  }

  function startPolling(taskId) {
    if (!active) {
      return;
    }
    if (recognitionPollTimer) {
      window.clearTimeout(recognitionPollTimer);
      recognitionPollTimer = null;
    }
    recognitionTaskId = taskId;
    recognitionTaskStatus = "pending";
    recognitionTaskError = "";
    void pollRecognition(taskId);
  }

  async function pollRecognition(taskId) {
    if (!active || recognitionTaskId !== taskId) {
      return;
    }
    try {
      const task = await apiGet(`/tasks/${taskId}`);
      if (!active || recognitionTaskId !== taskId) {
        return;
      }
      recognitionTaskStatus = task.status;
      recognitionTaskError = task.error_message || "";
      if (TASK_TERMINAL.has(task.status)) {
        feedback =
          task.status === "failed" || task.status === "cancelled"
            ? `识别未完成：${task.error_message || "任务已失败，旧文本已保留。"}`
            : "识别任务已完成，请检查识别文本并确认。";
        await loadDetail({ preserveDraft: true });
        if (active) {
          updateRecognitionStatus();
          render();
        }
        return;
      }
      updateRecognitionStatus();
      recognitionPollTimer = window.setTimeout(
        () => void pollRecognition(taskId),
        1800,
      );
    } catch (error) {
      if (!active) {
        return;
      }
      recognitionTaskError = describeError(error);
      originalFeedback(`读取识别任务失败：${recognitionTaskError}`);
      recognitionPollTimer = window.setTimeout(
        () => void pollRecognition(taskId),
        4000,
      );
    }
  }

  function updateRecognitionStatus() {
    const host = container.querySelector("#recognition-task-status");
    if (!host) {
      return;
    }
    const text =
      recognitionTaskError ||
      (recognitionTaskStatus
        ? `识别任务状态：${recognitionTaskStatus}`
        : "");
    host.textContent = text;
  }

  function originalFeedback(message) {
    feedback = message;
    render();
  }

  async function recognize(method) {
    if (busy || !isDraft()) {
      return;
    }
    busy = true;
    feedback = "";
    render();
    try {
      const data = await apiPost(`/answers/${answerId}/recognize`, { method });
      recognitionTaskId = data.task_id;
      recognitionTaskStatus = "pending";
      recognitionTaskError = "";
      await loadDetail({ preserveDraft: true });
      startPolling(data.task_id);
      feedback = "识别任务已创建，正在处理。";
    } catch (error) {
      feedback = `发起识别失败：${describeError(error)}`;
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  async function confirmRecognition() {
    if (busy || !isDraft()) {
      return;
    }
    if (!recognizedDraft.trim()) {
      feedback = "请先填写或确认识别文本。";
      render();
      return;
    }
    busy = true;
    try {
      await apiPost(`/answers/${answerId}/recognition/confirm`, {
        text: recognizedDraft,
      });
      feedback = "识别文本已确认，将作为图片评分文本。";
      textDirty = false;
      await loadDetail({ preserveDraft: true });
      render();
    } catch (error) {
      feedback = `确认识别文本失败：${describeError(error)}`;
      render();
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  async function triggerGrade() {
    if (busy || !detail) {
      return;
    }
    busy = true;
    try {
      await apiPost(`/answers/${detail.answer.id}/grade`, {});
      feedback = "判分任务已创建；完成后前往阅卷确认。";
      await loadDetail({ preserveDraft: true });
    } catch (error) {
      feedback = `触发判分失败：${describeError(error)}`;
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  async function upload(files) {
    if (busy || !files.length || !isDraft()) {
      return;
    }
    busy = true;
    try {
      await uploadAnswerImages(answerId, files);
      feedback = `已追加 ${files.length} 张图片，原图已保留。`;
      await loadDetail({ preserveDraft: true });
      render();
    } catch (error) {
      feedback = `上传图片失败：${describeError(error)}`;
      render();
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  async function removeAttachment(attachment) {
    if (!isDraft() || busy) {
      return;
    }
    if (!window.confirm(`删除图片「${attachment.original_filename}」？草稿阶段删除不影响已保留的原图文件。`)) {
      return;
    }
    busy = true;
    try {
      await apiDelete(`/answers/${answerId}/attachments/${attachment.id}`);
      feedback = "图片已从当前草稿移除。";
      await loadDetail({ preserveDraft: true });
      render();
    } catch (error) {
      feedback = `删除图片失败：${describeError(error)}`;
      render();
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  async function reorder(attachment, direction) {
    if (!isDraft() || busy) {
      return;
    }
    const ids = currentAttachments().map((item) => item.id);
    const index = ids.indexOf(attachment.id);
    const target = index + direction;
    if (index < 0 || target < 0 || target >= ids.length) {
      return;
    }
    [ids[index], ids[target]] = [ids[target], ids[index]];
    busy = true;
    try {
      await apiPut(`/answers/${answerId}/attachments/reorder`, {
        attachment_ids: ids,
      });
      await loadDetail({ preserveDraft: true });
      render();
    } catch (error) {
      feedback = `调整图片顺序失败：${describeError(error)}`;
      render();
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  function editorFor(attachment) {
    return {
      rotation_degrees: Number(attachment.rotation_degrees || 0),
      useCrop: Boolean(attachment.crop_json),
      crop: {
        x: Number(attachment.crop_json?.x ?? 0),
        y: Number(attachment.crop_json?.y ?? 0),
        w: Number(attachment.crop_json?.w ?? attachment.width ?? 0),
        h: Number(attachment.crop_json?.h ?? attachment.height ?? 0),
      },
      useCompress: Boolean(attachment.compress_json),
      maxSide: Number(attachment.compress_json?.max_side ?? 2048),
      quality: Number(attachment.compress_json?.quality ?? 80),
    };
  }

  function openEditor(attachment) {
    editorId = attachment.id;
    editor = editorFor(attachment);
    render();
  }

  async function applyProcessing(attachment) {
    if (!editor || !isDraft() || busy) {
      return;
    }
    busy = true;
    try {
      const body = {
        rotation_degrees: Number(editor.rotation_degrees || 0),
        crop: editor.useCrop
          ? {
              x: Number(editor.crop.x),
              y: Number(editor.crop.y),
              w: Number(editor.crop.w),
              h: Number(editor.crop.h),
            }
          : null,
        compress: editor.useCompress
          ? {
              max_side: Number(editor.maxSide),
              quality: Number(editor.quality),
            }
          : null,
      };
      await apiPut(`/answers/${answerId}/attachments/${attachment.id}`, body);
      editorId = null;
      editor = null;
      feedback = "图片处理完成，原图保持不变。";
      await loadDetail({ preserveDraft: true });
      render();
    } catch (error) {
      feedback = `图片处理失败：${describeError(error)}`;
      render();
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  async function rotate(attachment, degrees) {
    if (!isDraft() || busy) {
      return;
    }
    busy = true;
    try {
      await apiPut(`/answers/${answerId}/attachments/${attachment.id}`, {
        rotation_degrees: (Number(attachment.rotation_degrees || 0) + degrees + 360) % 360,
        crop: attachment.crop_json || null,
        compress: attachment.compress_json || null,
      });
      feedback = "图片已旋转，原图保持不变。";
      await loadDetail({ preserveDraft: true });
      render();
    } catch (error) {
      feedback = `旋转失败：${describeError(error)}`;
      render();
    } finally {
      busy = false;
      if (active) {
        render();
      }
    }
  }

  function renderEditor(attachment) {
    if (editorId !== attachment.id || !editor) {
      return null;
    }
    const numberInput = (key, value, min = 0, max = null) => {
      const input = el("input", {
        class: "input",
        type: "number",
        min: String(min),
        max: max === null ? null : String(max),
        value: String(value),
        "aria-label": key,
      });
      input.addEventListener("input", () => {
        editor[key] = Number(input.value);
      });
      return input;
    };
    const cropInputs = ["x", "y", "w", "h"].map((key) => {
      const input = el("input", {
        class: "input",
        type: "number",
        min: "0",
        value: String(editor.crop[key]),
        "aria-label": `裁剪 ${key}`,
        disabled: !editor.useCrop,
      });
      input.addEventListener("input", () => {
        editor.crop[key] = Number(input.value);
      });
      return el("label", { class: "field" }, [el("span", { text: key.toUpperCase() }), input]);
    });
    const cropCheck = el("input", {
      type: "checkbox",
      checked: editor.useCrop,
      on: {
        change: () => {
          editor.useCrop = cropCheck.checked;
          render();
        },
      },
    });
    const compressCheck = el("input", {
      type: "checkbox",
      checked: editor.useCompress,
      on: {
        change: () => {
          editor.useCompress = compressCheck.checked;
          render();
        },
      },
    });
    return el("div", { class: "image-editor" }, [
      el("div", { class: "image-editor-row" }, [
        el("label", { class: "field" }, [
          el("span", { text: "旋转角度" }),
          (() => {
            const select = el("select", { class: "input" });
            for (const value of [0, 90, 180, 270]) {
              select.append(el("option", { value: String(value), text: `${value}°` }));
            }
            select.value = String(editor.rotation_degrees);
            select.addEventListener("change", () => {
              editor.rotation_degrees = Number(select.value);
            });
            return select;
          })(),
        ]),
        el("label", { class: "check" }, [cropCheck, el("span", { text: "裁剪（原图坐标）" })]),
        el("label", { class: "check" }, [compressCheck, el("span", { text: "压缩" })]),
      ]),
      el("div", { class: "image-editor-grid" }, cropInputs),
      editor.useCompress
        ? el("div", { class: "image-editor-grid" }, [
            el("label", { class: "field" }, [
              el("span", { text: "最大边（px）" }),
              numberInput("maxSide", editor.maxSide, 1, null),
            ]),
            el("label", { class: "field" }, [
              el("span", { text: "质量（1–100）" }),
              numberInput("quality", editor.quality, 1, 100),
            ]),
          ])
        : null,
      el("p", { class: "small-print", text: "裁剪坐标以原图为基准；所有处理都从原图重新生成处理图，原图不会覆盖。" }),
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: busy,
          on: { click: () => applyProcessing(attachment) },
          text: "应用处理",
        }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          disabled: busy,
          on: {
            click: async () => {
              if (!isDraft() || busy) {
                return;
              }
              busy = true;
              try {
                await apiPut(`/answers/${answerId}/attachments/${attachment.id}`, {
                  rotation_degrees: 0,
                  crop: null,
                  compress: null,
                });
                editorId = null;
                editor = null;
                feedback = "已恢复为原图。";
                await loadDetail({ preserveDraft: true });
                render();
              } catch (error) {
                feedback = `重置处理失败：${describeError(error)}`;
                render();
              } finally {
                busy = false;
                if (active) {
                  render();
                }
              }
            },
          },
          text: "恢复原图",
        }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          on: {
            click: () => {
              editorId = null;
              editor = null;
              render();
            },
          },
          text: "取消",
        }),
      ]),
    ]);
  }

  function attachmentImageUrl(attachment, variant) {
    return `/api/v1/answers/${answerId}/attachments/${attachment.id}/file?variant=${variant}`;
  }

  function renderAttachment(attachment, index, total) {
    const processed = attachment.processed_relative_path;
    const preview = attachmentImageUrl(attachment, processed ? "processed" : "original");
    const original = attachmentImageUrl(attachment, "original");
    const processedUrl = attachmentImageUrl(attachment, "processed");
    const recognition = RECOGNITION_STATUS[attachment.recognition_status] || [
      attachment.recognition_status || "未识别",
      "idle",
    ];
    const ocrText = attachment.ocr_text || "";
    return el("article", { class: "panel image-card" }, [
      el("div", { class: "image-card-head" }, [
        el("strong", { text: `第 ${index + 1} 张 · ${attachment.original_filename}` }),
        statusChip(recognition[0], recognition[1]),
      ]),
      el("div", { class: "image-card-body" }, [
        el(
          "a",
          {
            class: "image-preview-link",
            href: preview,
            target: "_blank",
            rel: "noopener",
            title: "打开图片查看大图",
          },
          [
            el("img", {
              class: "answer-image",
              src: preview,
              alt: `${attachment.original_filename} 的${processed ? "处理" : "原始"}图片`,
              loading: "lazy",
            }),
          ],
        ),
        el("div", { class: "image-meta" }, [
          el("span", { class: "small-print", text: `${attachment.width ?? "—"} × ${attachment.height ?? "—"} px · ${attachment.mime_type}` }),
          el("a", { class: "link-action", href: original, target: "_blank", rel: "noopener" }, ["查看原图"]),
          processed
            ? el("a", { class: "link-action", href: processedUrl, target: "_blank", rel: "noopener" }, ["查看处理图"])
            : null,
          el("span", {
            class: "small-print",
            text: processed
              ? `已处理 · 旋转 ${attachment.rotation_degrees || 0}°`
              : "原图（尚未生成处理图）",
          }),
        ]),
      ]),
      el("div", { class: "image-actions" }, [
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: !isDraft() || busy || index === 0,
          on: { click: () => reorder(attachment, -1) },
          text: "上移",
        }),
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: !isDraft() || busy || index === total - 1,
          on: { click: () => reorder(attachment, 1) },
          text: "下移",
        }),
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: !isDraft() || busy,
          on: { click: () => rotate(attachment, -90) },
          text: "左转 90°",
        }),
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: !isDraft() || busy,
          on: { click: () => rotate(attachment, 90) },
          text: "右转 90°",
        }),
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          disabled: !isDraft() || busy,
          on: { click: () => openEditor(attachment) },
          text: "裁剪 / 压缩",
        }),
        el("button", {
          class: "button button-danger button-sm",
          type: "button",
          disabled: !isDraft() || busy,
          on: { click: () => removeAttachment(attachment) },
          text: "删除",
        }),
      ]),
      renderEditor(attachment),
      el("div", { class: "image-ocr-text" }, [
        el("span", { class: "answer-field-label", text: "该图识别文本" }),
        el("p", { class: "image-ocr-preview", text: ocrText || "（暂无识别文本）" }),
        isDraft()
          ? el("button", {
              class: "button button-ghost button-sm",
              type: "button",
              disabled: busy || !ocrText,
              on: {
                click: () => {
                  recognizedDraft = ocrText;
                  textDirty = true;
                  render();
                },
              },
              text: "填入整体文本",
            })
          : null,
      ]),
    ]);
  }

  function renderImages() {
    const attachments = currentAttachments();
    if (!attachments.length) {
      return el("p", {
        class: "empty-panel",
        text: isDraft()
          ? "还没有图片。请上传多张图片；原图会保存，可排序、旋转、裁剪和压缩。"
          : "这次作答没有图片附件。",
      });
    }
    return el(
      "div",
      { class: "image-list" },
      attachments.map((attachment, index) =>
        renderAttachment(attachment, index, attachments.length),
      ),
    );
  }

  function renderUploadPanel() {
    const allowedText = uploadLimits.allowed.join(" / ");
    const input = el("input", {
      class: "input image-file-input",
      type: "file",
      accept: uploadLimits.allowed.map((ext) => `.${ext}`).join(","),
      multiple: true,
      disabled: busy || !isDraft(),
      "aria-label": "选择多张答案图片",
    });
    input.addEventListener("change", () => {
      const files = Array.from(input.files || []);
      void upload(files);
    });
    return el("section", { class: "panel image-upload-panel" }, [
      sectionTitle("多图上传", "// UPLOAD"),
      el("p", {
        class: "small-print",
        text: `允许 ${allowedText}；单张不超过 ${uploadLimits.maxMb} MB。可一次多选，原图保留。`,
      }),
      input,
      el("p", {
        class: "small-print",
        text: isDraft()
          ? "上传、排序、处理、删除与识别均只在草稿阶段可用。"
          : "答案已提交，不能继续上传或修改图片。",
      }),
    ]);
  }

  function renderRecognitionPanel() {
    const answer = detail.answer;
    const recognition = RECOGNITION_STATUS[answer.recognition_status] || [
      answer.recognition_status || "未识别",
      "idle",
    ];
    const textarea = el("textarea", {
      class: "input answer-textarea recognition-text",
      rows: 5,
      disabled: !isDraft() || busy,
      "aria-label": "整体识别文本",
      placeholder: "识别文本会出现在这里，可先人工修改，再确认。",
    });
    textarea.value = recognizedDraft;
    textarea.addEventListener("input", () => {
      recognizedDraft = textarea.value;
      textDirty = true;
    });
    const methodButton = (method, label, available, reason) =>
      el("button", {
        class: "button button-ghost",
        type: "button",
        disabled: !isDraft() || busy || !available,
        title: available ? "" : reason,
        on: { click: () => recognize(method) },
        text: label,
      });
    return el("section", { class: "panel recognition-panel" }, [
      sectionTitle("识别与确认", "// RECOGNITION"),
      el("div", { class: "recognition-status-row" }, [
        statusChip(recognition[0], recognition[1]),
        answer.recognition_status === "pending"
          ? el("span", { class: "small-print", text: "识别任务正在处理；旧文本不会被覆盖。" })
          : null,
        el("span", { id: "recognition-task-status", class: "small-print", text: recognitionTaskError || (recognitionTaskStatus ? `识别任务状态：${recognitionTaskStatus}` : "") }),
      ]),
      el("div", { class: "recognition-actions" }, [
        methodButton("ocr", "OCR 识别", ocrAvailable, ocrReason),
        methodButton("vision", "视觉 AI 识别", visionAvailable, visionReason),
        methodButton(
          "auto",
          "自动识别",
          ocrAvailable || visionAvailable,
          "OCR 不可用且未绑定视觉模型",
        ),
      ]),
      el("p", {
        class: "small-print",
        text: ocrAvailable
          ? "OCR 可用；优先使用本地识别。"
          : `OCR 不可用：${ocrReason}。`,
      }),
      el("p", {
        class: "small-print",
        text: visionAvailable
          ? "视觉识别模型已绑定；识别结果仍需要你确认。"
          : `视觉识别不可用：${visionReason}。`,
      }),
      el("p", {
        class: "small-print",
        text: "未确认的识别文本不会进入评分；确认前请检查每张图片的识别结果。",
      }),
      el("label", { class: "field" }, [el("span", { text: "整体识别文本" }), textarea]),
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: !isDraft() || busy || !recognizedDraft.trim(),
          on: { click: confirmRecognition },
          text: "确认识别文本",
        }),
        el("span", {
          class: "small-print",
          text:
            answer.recognition_status === "confirmed"
              ? `已确认文本：${answer.answer_text || "（空）"}`
              : "确认后该文本才会作为图片答案参与评分。",
        }),
      ]),
    ]);
  }

  function renderQuestionCard() {
    const question = detail.question;
    const answer = detail.answer;
    return el("section", { class: "panel answer-info-panel" }, [
      sectionTitle("题目与作答", "// ANSWER"),
      el("div", { class: "answer-info-head" }, [
        el("span", { class: "small-print", text: `${questionTypeLabel(question.type)} · ${answer.answer_mode}` }),
        el("span", { class: "small-print", text: `作答状态：${ANSWER_STATUS[answer.status] || answer.status}` }),
      ]),
      el("p", { class: "answer-question-stem", text: question.stem || "（无题干）" }),
      existingGrading(answer),
      !detail.current_grading && answer.status !== "draft"
        ? el("div", { class: "answer-tools" }, [
            el("button", {
              class: "button button-primary",
              type: "button",
              disabled: busy,
              on: { click: triggerGrade },
              text: "触发 AI 判分",
            }),
            el("span", {
              class: "small-print",
            }, [
              "需要已绑定对应 AI 用途模型；未绑定时请先前往 ",
              el("a", { class: "link-action", href: "/ai", "data-link": "" }, ["AI 模型配置"]),
              "。",
            ]),
          ])
        : null,
    ]);
  }

  function existingGrading(answer) {
    if (!answer) {
      return null;
    }
    const grading = detail.current_grading;
    if (!grading) {
      return null;
    }
    return el("div", { class: "answer-grading-snippet" }, [
      el("span", { class: "small-print", text: `当前评分：${GRADING_STATUS[grading.status] || grading.status}` }),
      el("span", { class: "small-print", text: `${grading.final_score ?? grading.raw_score ?? "—"} / ${grading.max_score ?? "—"}` }),
      el("a", { class: "link-action", href: `/grading/${grading.id}`, "data-link": "" }, ["查看阅卷详情"]),
    ]);
  }

  function render() {
    container.replaceChildren(pageHeader());
    if (feedback) {
      container.append(notice("图片作答提示", feedback));
    }
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取图片作答…" }));
      return;
    }
    if (!detail) {
      return;
    }
    const answer = detail.answer;
    container.append(
      el("div", { class: "images-page" }, [
        el("div", { class: "session-topline" }, [
          el("a", {
            class: "link-action",
            href: `/practice/sessions/${answer.session_id}`,
            "data-link": "",
          }, ["返回答题页"]),
          el("span", { class: "small-print", text: `作答记录 ${answer.id.slice(0, 8)}` }),
        ]),
        renderQuestionCard(),
        isDraft() ? renderUploadPanel() : null,
        isDraft() ? renderRecognitionPanel() : null,
        el("section", { class: "panel image-list-panel" }, [
          sectionTitle("图片列表", "// IMAGES"),
          renderImages(),
        ]),
        !isDraft()
          ? el("p", {
              class: "small-print",
              text: "答案已提交，图片、识别文本与处理结果只读。",
            })
          : null,
      ]),
    );
  }

  await load();
}
