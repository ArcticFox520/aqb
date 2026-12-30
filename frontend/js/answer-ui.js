import { el } from "./dom.js";
import { statusChip } from "./document-ui.js";

const CHOICE_TYPES = new Set(["single_choice", "multiple_choice", "true_false"]);
const TEXT_TYPES = new Set(["short_answer", "calculation", "comprehensive"]);

function appendMath(target, text) {
  const source = String(text ?? "");
  if (!window.katex || typeof window.katex.render !== "function") {
    target.append(source);
    return;
  }
  const parts = source.split(/(\$\$[^$]+\$\$|\$[^$]+\$)/g);
  for (const part of parts) {
    if (!part) {
      continue;
    }
    const display = part.startsWith("$$") && part.endsWith("$$") && part.length > 4;
    const inline = part.startsWith("$") && part.endsWith("$") && part.length > 2;
    if (!display && !inline) {
      target.append(part);
      continue;
    }
    const span = el("span", { class: display ? "math-block" : "math-inline" });
    try {
      window.katex.render(part.slice(display ? 2 : 1, -1), span, {
        displayMode: display,
        throwOnError: false,
      });
    } catch (error) {
      span.textContent = part;
    }
    target.append(span);
  }
}

export function renderMathText(text, { tag = "div", className = "math-text" } = {}) {
  const node = el(tag, { class: className });
  appendMath(node, text);
  return node;
}

export function renderQuestionStem(question) {
  return el("div", { class: "question-stem" }, [
    renderMathText(question.stem, { className: "math-text question-stem-text" }),
    question.options?.length
      ? el(
          "p",
          { class: "question-option-hint" },
          ["本题为选择题，请在下方选择答案。"],
        )
      : null,
  ]);
}

export function createAnswerState(question) {
  const user = question.user || {};
  const type = question.type;
  let answerJson = user.answer_json;
  if (type === "single_choice") {
    answerJson = typeof answerJson === "string" ? answerJson : null;
  } else if (type === "multiple_choice") {
    answerJson = Array.isArray(answerJson) ? answerJson : [];
  } else if (type === "true_false") {
    answerJson = typeof answerJson === "boolean" ? answerJson : null;
  } else if (type === "fill_blank") {
    if (Array.isArray(answerJson)) {
      answerJson = answerJson.map((item) => String(item ?? ""));
    } else if (typeof answerJson === "string" && answerJson) {
      answerJson = answerJson.split("\n");
    } else {
      answerJson = [];
    }
  } else {
    answerJson = null;
  }
  return {
    answer_mode: user.answer_mode || "text",
    answer_text: user.answer_text || "",
    answer_json: answerJson,
    attachments: Array.isArray(user.attachments) ? user.attachments : [],
  };
}

export function hasAnswer(question, state) {
  const type = question.type;
  if (state.answer_mode !== "text" && state.attachments.length) {
    return true;
  }
  if (type === "single_choice") {
    return typeof state.answer_json === "string" && Boolean(state.answer_json);
  }
  if (type === "multiple_choice") {
    return Array.isArray(state.answer_json) && state.answer_json.length > 0;
  }
  if (type === "true_false") {
    return typeof state.answer_json === "boolean";
  }
  if (type === "fill_blank") {
    return (
      Array.isArray(state.answer_json) &&
      state.answer_json.some((item) => String(item).trim())
    );
  }
  if (TEXT_TYPES.has(type)) {
    return Boolean(String(state.answer_text || "").trim());
  }
  return false;
}

export function answerPayload(question, state, mode) {
  const payload = {
    answer_mode: mode || state.answer_mode || "text",
    answer_text:
      TEXT_TYPES.has(question.type) || payloadUsesText(question, mode)
        ? state.answer_text || null
        : null,
    answer_json: null,
  };
  if (question.type === "single_choice") {
    payload.answer_json = state.answer_json || null;
  } else if (question.type === "multiple_choice") {
    payload.answer_json = Array.isArray(state.answer_json)
      ? state.answer_json
      : [];
  } else if (question.type === "true_false") {
    payload.answer_json =
      typeof state.answer_json === "boolean" ? state.answer_json : null;
  } else if (question.type === "fill_blank") {
    payload.answer_json = Array.isArray(state.answer_json)
      ? state.answer_json
      : [];
  } else {
    payload.answer_json = null;
  }
  return payload;
}

function payloadUsesText(question, mode) {
  return mode === "image" || mode === "mixed";
}

function fieldLabel(text) {
  return el("span", { class: "answer-field-label", text });
}

export function renderAnswerInput(question, state, options = {}) {
  const { disabled = false, onChange = () => {} } = options;
  const type = question.type;
  if (CHOICE_TYPES.has(type)) {
    const multiple = type === "multiple_choice";
    const trueFalse = type === "true_false";
    const choices = trueFalse
      ? [
          { key: "true", text: "正确" },
          { key: "false", text: "错误" },
        ]
      : question.options || [];
    return el("div", { class: "answer-input", dataset: { type } }, [
      fieldLabel(multiple ? "多选题（可多选）" : trueFalse ? "判断题" : "单选题"),
      ...choices.map((option, index) => {
        const key = trueFalse ? option.key : String(option.key ?? index);
        const value = trueFalse ? key === "true" : key;
        const checked = multiple
          ? Array.isArray(state.answer_json) && state.answer_json.includes(value)
          : trueFalse
            ? state.answer_json === value
            : state.answer_json === value;
        const input = el("input", {
          type: multiple ? "checkbox" : "radio",
          name: `answer-${question.question_id}`,
          value: String(value),
          checked,
          disabled,
          on: {
            change: () => {
              if (multiple) {
                const current = new Set(
                  Array.isArray(state.answer_json) ? state.answer_json : [],
                );
                if (input.checked) {
                  current.add(String(value));
                } else {
                  current.delete(String(value));
                }
                state.answer_json = Array.from(current);
              } else {
                state.answer_json = value;
              }
              onChange();
            },
          },
        });
        return el(
          "label",
          { class: `answer-choice${checked ? " is-selected" : ""}` },
          [
            input,
            el("span", {
              class: "answer-choice-key",
              text: trueFalse ? (option.key === "true" ? "对" : "错") : option.key,
            }),
            renderMathText(option.text, { tag: "span", className: "answer-choice-text" }),
          ],
        );
      }),
    ]);
  }
  if (type === "fill_blank") {
    const textarea = el("textarea", {
      class: "input answer-textarea",
      rows: 4,
      disabled,
      placeholder: "每行填写一个空的答案",
      "aria-label": "填空题答案，每行一个空",
    });
    textarea.value = Array.isArray(state.answer_json)
      ? state.answer_json.join("\n")
      : "";
    textarea.addEventListener("input", () => {
      state.answer_json = textarea.value.split("\n");
      onChange();
    });
    return el("div", { class: "answer-input", dataset: { type } }, [
      fieldLabel("填空题（每行一个空）"),
      textarea,
    ]);
  }
  if (TEXT_TYPES.has(type)) {
    const textarea = el("textarea", {
      class: "input answer-textarea",
      rows: type === "short_answer" ? 5 : 7,
      disabled,
      placeholder: "输入答案，可使用 $LaTeX$ 与行内公式",
      "aria-label": "答案文本",
    });
    textarea.value = state.answer_text || "";
    textarea.addEventListener("input", () => {
      state.answer_text = textarea.value;
      onChange();
    });
    const preview = el("div", { class: "answer-math-preview" });
    const updatePreview = () => {
      preview.replaceChildren(renderMathText(state.answer_text || "公式预览", { className: "math-text" }));
    };
    updatePreview();
    textarea.addEventListener("input", updatePreview);
    return el("div", { class: "answer-input", dataset: { type } }, [
      fieldLabel("答案文本"),
      textarea,
      el("div", { class: "answer-preview-label", text: "实时预览" }),
      preview,
    ]);
  }
  return el("p", { class: "empty-panel", text: "暂不支持该题型。" });
}

function formatAnswerValue(value) {
  if (value === true) {
    return "正确";
  }
  if (value === false) {
    return "错误";
  }
  if (Array.isArray(value)) {
    return value.join("；");
  }
  if (value === null || value === undefined || value === "") {
    return "—";
  }
  return typeof value === "object" ? JSON.stringify(value) : String(value);
}

function renderGradingSummary(grading, answerStatus) {
  if (!grading) {
    if (answerStatus === "submitted") {
      return el("div", { class: "answer-result-status" }, [
        statusChip("待确认", "warn"),
        "已提交，评分结果尚未生成；确认前不计入正式成绩。",
        el(
          "a",
          { class: "button button-primary", href: "/grading", "data-link": "" },
          ["前往阅卷确认"],
        ),
      ]);
    }
    if (answerStatus === "grading_failed") {
      return el("div", { class: "answer-result-status is-pending" }, [
        statusChip("判分失败", "warn"),
        "AI 判分未成功，未生成评分结果；可前往阅卷页面重新判分。",
        el(
          "a",
          { class: "button button-primary", href: "/grading", "data-link": "" },
          ["前往阅卷确认"],
        ),
      ]);
    }
    return null;
  }
  const raw = grading.raw_score ?? "—";
  const final = grading.final_score ?? "—";
  const max = grading.max_score ?? "—";
  if (grading.status === "confirmed") {
    return el("div", { class: "answer-result-status" }, [
      statusChip("已确认", "ok"),
      `正式成绩 ${final} / ${max}`,
      el("span", { class: "small-print", text: "已确认成绩计入结果与后续统计。" }),
    ]);
  }
  if (grading.status === "pending_confirmation") {
    return el("div", { class: "answer-result-status is-pending" }, [
      statusChip("待确认", "warn"),
      `AI 原始分 ${raw} / ${max}`,
      el("span", { class: "small-print", text: "未确认，不计入正式成绩。" }),
      el(
        "a",
        {
          class: "button button-primary",
          href: `/grading/${grading.id}`,
          "data-link": "",
        },
        ["前往阅卷确认"],
      ),
    ]);
  }
  if (grading.status === "rejected") {
    return el("div", { class: "answer-result-status is-pending" }, [
      statusChip("已驳回", "warn"),
      el("span", {
        class: "small-print",
        text: grading.reject_reason || "该评分已驳回，不计入正式成绩。",
      }),
      el(
        "a",
        {
          class: "button button-ghost",
          href: `/grading/${grading.id}`,
          "data-link": "",
        },
        ["查看阅卷"],
      ),
    ]);
  }
  return el("div", { class: "answer-result-status" }, [
    statusChip(grading.status || "未评分", "background"),
  ]);
}

export function renderQuestionResult(question, reveal, answerStatus) {
  if (!reveal) {
    return null;
  }
  const grading = reveal.grading;
  const children = [
    el("div", { class: "answer-result-head" }, [
      el("h4", { text: "本题结果" }),
      renderGradingSummary(grading, answerStatus),
    ]),
  ];
  if (grading && Array.isArray(grading.scoring_points) && grading.scoring_points.length) {
    children.push(
      el("div", { class: "scoring-points" }, [
        el("h5", { text: "评分点" }),
        el(
          "ul",
          {},
          grading.scoring_points.map((point) =>
            el("li", { class: "scoring-point" }, [
              el("strong", { text: `${point.point ?? "评分点"} · ${point.score ?? "—"} 分` }),
              el("span", { text: point.reason || "" }),
            ]),
          ),
        ),
      ]),
    );
  }
  if (reveal.reference_answer) {
    children.push(
      el("div", { class: "answer-reveal-block" }, [
        el("h5", { text: "参考答案" }),
        renderMathText(reveal.reference_answer, { className: "math-text" }),
      ]),
    );
  }
  if (reveal.answer_json !== null && reveal.answer_json !== undefined) {
    children.push(
      el("div", { class: "answer-reveal-block" }, [
        el("h5", { text: "正确答案" }),
        renderMathText(formatAnswerValue(reveal.answer_json), { className: "math-text" }),
      ]),
    );
  }
  if (reveal.explanation) {
    children.push(
      el("div", { class: "answer-reveal-block" }, [
        el("h5", { text: "解析" }),
        renderMathText(reveal.explanation, { className: "math-text" }),
      ]),
    );
  }
  return el("section", { class: "answer-result" }, children);
}

export function answerStatusFor(question, threshold = 0.6) {
  const user = question.user || {};
  if (!user.answer_record_id) {
    return "unanswered";
  }
  if (user.status === "draft") {
    return "draft";
  }
  const grading = question.reveal?.grading;
  if (grading?.status === "confirmed") {
    const max = Number(grading.max_score || 0);
    const final = Number(grading.final_score || 0);
    if (CHOICE_TYPES.has(question.type) || question.type === "fill_blank") {
      return final >= max ? "correct" : "wrong";
    }
    return final / (max || 1) >= threshold ? "correct" : "wrong";
  }
  if (grading?.status === "pending_confirmation") {
    return "pending";
  }
  if (grading?.status === "rejected") {
    return "rejected";
  }
  return "submitted";
}
