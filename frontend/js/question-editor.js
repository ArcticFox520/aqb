import { el } from "./dom.js";
import { describeError } from "./document-ui.js";
import { DIFFICULTIES, QUESTION_TYPES } from "./question-ui.js";

function field(label, control, hint = null) {
  return el("div", { class: "field" }, [
    el("span", { text: label }),
    control,
    hint ? el("span", { class: "field-hint", text: hint }) : null,
  ]);
}

function optionText(options) {
  return (options || [])
    .map((option) => `${option.key}=${option.text}`)
    .join("\n");
}

function answerText(question) {
  if (!question) {
    return "";
  }
  if (question.type === "true_false") {
    return question.answer_json === true || question.answer_json === false
      ? String(question.answer_json)
      : "true";
  }
  if (["short_answer", "calculation", "comprehensive"].includes(question.type)) {
    return question.reference_answer || "";
  }
  if (Array.isArray(question.answer_json)) {
    return question.answer_json.join(";");
  }
  return question.answer_json ?? "";
}

function parseOptions(text) {
  const options = [];
  for (const rawLine of String(text || "").split(/\r?\n/)) {
    const line = rawLine.trim();
    if (!line) {
      continue;
    }
    const match = line.match(/^([A-Za-z])\s*[.、:：=＝)\-]\s*(.*)$/);
    let key;
    let value;
    if (match) {
      key = match[1].toUpperCase();
      value = match[2].trim();
    } else {
      key = String.fromCharCode(65 + options.length);
      value = line;
    }
    if (value) {
      options.push({ key, text: value });
    }
  }
  return options;
}

function splitValues(text) {
  return String(text || "")
    .split(/[;；,，\n]/)
    .map((item) => item.trim())
    .filter(Boolean);
}

function selectedValues(form, name) {
  return Array.from(form.querySelectorAll(`input[name='${name}']:checked`)).map(
    (node) => node.value,
  );
}

export function buildQuestionEditor({
  question = null,
  bankId,
  categories = [],
  points = [],
  tags = [],
  submitLabel = "保存题目",
  onSubmit,
  onCancel = null,
}) {
  let submitting = false;
  const errorBox = el("div", { class: "editor-error" });
  const form = el("form", { class: "panel question-editor" });
  const selectedPoints = new Set(question?.knowledge_point_ids || []);
  const selectedTags = new Set(question?.tag_ids || []);

  const typeSelect = el("select", { class: "input", name: "type" });
  for (const [value, label] of QUESTION_TYPES) {
    typeSelect.append(el("option", { value, text: label }));
  }
  typeSelect.value = question?.type || "single_choice";

  const stemInput = el("textarea", {
    class: "input textarea",
    name: "stem",
    required: true,
    rows: "4",
  });
  stemInput.value = question?.stem || "";

  const optionsArea = el("div", { class: "editor-options" });
  const optionsInput = el("textarea", {
    class: "input textarea",
    name: "options",
    rows: "5",
    placeholder: "每行一个选项，例如：\nA=选项一\nB=选项二",
  });
  optionsInput.value = optionText(question?.options);
  optionsArea.append(
    field("选项（选择题使用）", optionsInput, "每行一个，支持 A=文本；未写字母时按顺序自动编号 A-F。"),
  );

  const answerArea = el("div", { class: "editor-answer" });
  function renderAnswer() {
    const currentType = typeSelect.value;
    answerArea.replaceChildren();
    const value = answerText(question?.type === currentType ? question : null);
    if (currentType === "true_false") {
      const selectNode = el("select", { class: "input", name: "answer" }, [
        el("option", { value: "true", text: "对" }),
        el("option", { value: "false", text: "错" }),
      ]);
      selectNode.value = value || "true";
      answerArea.append(field("答案", selectNode));
    } else if (["short_answer", "calculation", "comprehensive"].includes(currentType)) {
      const textarea = el("textarea", {
        class: "input textarea",
        name: "answer",
        rows: "3",
        placeholder: "参考答案",
      });
      textarea.value = value;
      answerArea.append(field("参考答案", textarea));
    } else {
      const inputNode = el("input", {
        class: "input",
        name: "answer",
        placeholder:
          currentType === "single_choice"
            ? "例如 A"
            : currentType === "multiple_choice"
              ? "例如 A;B"
              : "多个答案用分号分隔",
      });
      inputNode.value = value;
      answerArea.append(
        field(
          "正确答案",
          inputNode,
          currentType === "single_choice"
            ? "填写选项字母。"
            : currentType === "multiple_choice"
              ? "多个字母用分号分隔。"
              : "多个答案用分号分隔。",
        ),
      );
    }
  }
  renderAnswer();

  const categorySelect = el("select", { class: "input", name: "category_id" });
  categorySelect.append(el("option", { value: "", text: "未分类" }));
  for (const category of categories) {
    categorySelect.append(
      el("option", {
        value: category.id,
        text: category.path || category.name,
      }),
    );
  }
  categorySelect.value = question?.category_id || "";

  const difficultySelect = el("select", { class: "input", name: "difficulty" });
  for (const [value, label] of DIFFICULTIES) {
    difficultySelect.append(el("option", { value, text: label }));
  }
  difficultySelect.value = question?.difficulty || "medium";

  const scoreInput = el("input", {
    class: "input",
    name: "default_score",
    type: "number",
    min: "0",
    step: "0.5",
    value: question?.default_score ?? 1,
  });
  const explanationInput = el("textarea", {
    class: "input textarea",
    name: "explanation",
    rows: "3",
  });
  explanationInput.value = question?.explanation || "";
  const rubricInput = el("textarea", {
    class: "input textarea",
    name: "scoring_rubric",
    rows: "3",
    placeholder: '[{"要点":"..."}]',
  });
  rubricInput.value = question?.scoring_rubric
    ? JSON.stringify(question.scoring_rubric, null, 2)
    : "";

  const pointsBox = el("div", { class: "check-grid" });
  if (!points.length) {
    pointsBox.append(el("p", { class: "small-print", text: "当前题库暂无知识点。" }));
  }
  for (const point of points) {
    pointsBox.append(
      el("label", { class: "check-line" }, [
        el("input", {
          type: "checkbox",
          name: "knowledge_point",
          value: point.id,
          checked: selectedPoints.has(point.id),
        }),
        el("span", { text: point.name }),
      ]),
    );
  }
  const tagsBox = el("div", { class: "check-grid" });
  if (!tags.length) {
    tagsBox.append(el("p", { class: "small-print", text: "暂无标签。" }));
  }
  for (const tag of tags) {
    tagsBox.append(
      el("label", { class: "check-line" }, [
        el("input", {
          type: "checkbox",
          name: "tag",
          value: tag.id,
          checked: selectedTags.has(tag.id),
        }),
        el("span", { text: tag.name }),
      ]),
    );
  }

  form.append(
    el("div", { class: "panel-title" }, [
      el("h3", { text: question ? "编辑题目" : "新建题目" }),
      el("span", { class: "eyebrow", text: "// QUESTION" }),
    ]),
    el("div", { class: "form-grid" }, [
      field("题型", typeSelect),
      field("难度", difficultySelect),
      field("分值", scoreInput),
      field("分类", categorySelect),
    ]),
    field("题干", stemInput),
    answerArea,
    optionsArea,
    field("解析", explanationInput),
    field("评分标准（JSON 数组，可空）", rubricInput),
    field("知识点", pointsBox),
    field("标签", tagsBox),
    errorBox,
    el("div", { class: "button-row" }, [
      el("button", { class: "button button-primary", type: "submit", text: submitLabel }),
      onCancel
        ? el("button", {
            class: "button button-ghost",
            type: "button",
            on: { click: onCancel },
            text: "取消",
          })
        : null,
    ]),
  );

  typeSelect.addEventListener("change", () => {
    const isChoice = ["single_choice", "multiple_choice"].includes(typeSelect.value);
    optionsArea.classList.toggle("is-hidden", !isChoice);
    renderAnswer();
  });
  optionsArea.classList.toggle(
    "is-hidden",
    !["single_choice", "multiple_choice"].includes(typeSelect.value),
  );

  form.addEventListener("submit", async (event) => {
    event.preventDefault();
    if (submitting) {
      return;
    }
    errorBox.replaceChildren();
    try {
      const type = typeSelect.value;
      const stem = stemInput.value.trim();
      const isChoice = ["single_choice", "multiple_choice"].includes(type);
      const options = isChoice ? parseOptions(optionsInput.value) : null;
      const answerRaw = form.elements.answer.value;
      let answerJson = null;
      let referenceAnswer = null;
      if (type === "true_false") {
        answerJson = String(answerRaw) === "true";
      } else if (type === "single_choice") {
        answerJson = String(answerRaw).trim().toUpperCase();
      } else if (type === "multiple_choice") {
        answerJson = splitValues(answerRaw).map((item) => item.toUpperCase());
      } else if (type === "fill_blank") {
        answerJson = splitValues(answerRaw);
      } else {
        referenceAnswer = String(answerRaw).trim();
      }
      let rubric = null;
      const rubricRaw = rubricInput.value.trim();
      if (rubricRaw) {
        rubric = JSON.parse(rubricRaw);
        if (!Array.isArray(rubric)) {
          throw new Error("评分标准必须是 JSON 数组");
        }
      }
      const knowledgeIds = selectedValues(form, "knowledge_point");
      const tagIds = selectedValues(form, "tag");
      const payload = {
        type,
        stem,
        options,
        answer_json: answerJson,
        reference_answer: referenceAnswer,
        explanation: explanationInput.value.trim() || null,
        difficulty: difficultySelect.value,
        default_score: Number(scoreInput.value),
        scoring_rubric: rubric,
        category_id: categorySelect.value || null,
        knowledge_point_ids: knowledgeIds,
        primary_knowledge_point_id:
          question?.primary_knowledge_point_id &&
          knowledgeIds.includes(question.primary_knowledge_point_id)
            ? question.primary_knowledge_point_id
            : knowledgeIds[0] || null,
        tag_ids: tagIds,
      };
      if (!question) {
        payload.bank_id = bankId;
      }
      submitting = true;
      await onSubmit(payload);
    } catch (error) {
      errorBox.append(el("p", { class: "error-text", text: describeError(error) }));
    } finally {
      submitting = false;
    }
  });

  return form;
}
