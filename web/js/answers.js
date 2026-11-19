/* qbank answer widgets shared by practice, exams and previews */
(function () {
  "use strict";
  const { el, icon } = window.UI;

  function optionText(question, key) {
    const list = (question && question.options) || [];
    const found = list.find((o) => o.key === key);
    return found ? found.text : key;
  }

  function normalizeAnswer(type, value) {
    if (!value) return null;
    if (type === "single") return value.choice ? { choice: value.choice } : null;
    if (type === "multi") return value.choices && value.choices.length ? { choices: value.choices.slice().sort() } : null;
    if (type === "judge") return typeof value.value === "boolean" ? { value: value.value } : null;
    if (type === "fill") {
      const blanks = (value.blanks || []).map((b) => (b || "").trim());
      return blanks.some((b) => b) ? { blanks } : null;
    }
    if (type === "short") {
      const text = (value.text || "").trim();
      return text ? { text } : null;
    }
    return null;
  }

  function summary(type, answer, question) {
    if (!answer) return "未作答";
    if (type === "single") return answer.choice ? `${answer.choice}. ${optionText(question, answer.choice)}` : "未作答";
    if (type === "multi") {
      return answer.choices && answer.choices.length
        ? answer.choices.map((k) => `${k}. ${optionText(question, k)}`).join("；")
        : "未作答";
    }
    if (type === "judge") return answer.value === true ? "正确" : answer.value === false ? "错误" : "未作答";
    if (type === "fill") return (answer.blanks || []).map((b, i) => `第${i + 1}空：${b || "（空）"}`).join("；");
    if (type === "short") return answer.text || answer.reference || "未作答";
    return "";
  }

  /* Interactive answer widget.  Returns { node, getValue, setValue, focusFirst, isEmpty } */
  function editor(question, initial, onChange) {
    const type = question.type;
    let value = initial ? JSON.parse(JSON.stringify(initial)) : null;
    const node = el("div", { class: "stack-sm" });
    let rerender = () => {};

    function emit() {
      if (onChange) onChange(value);
    }

    if (type === "single" || type === "multi") {
      const multi = type === "multi";
      const selected = new Set(
        multi ? (value && value.choices) || [] : value && value.choice ? [value.choice] : []
      );
      const options = question.options || [];
      options.forEach((opt) => {
        const btn = el(
          "button",
          {
            type: "button",
            class: "option" + (selected.has(opt.key) ? " selected" : ""),
            role: multi ? "checkbox" : "radio",
            "aria-checked": selected.has(opt.key) ? "true" : "false",
            onclick: () => {
              if (multi) {
                if (selected.has(opt.key)) selected.delete(opt.key);
                else selected.add(opt.key);
                value = { choices: Array.from(selected).sort() };
              } else {
                selected.clear();
                selected.add(opt.key);
                value = { choice: opt.key };
              }
              Array.from(node.children).forEach((child, idx) => {
                const on = selected.has(options[idx].key);
                child.classList.toggle("selected", on);
                child.setAttribute("aria-checked", on ? "true" : "false");
              });
              emit();
            },
          },
          el("span", { class: "option-key" }, opt.key),
          el("span", { class: "grow" }, opt.text)
        );
        btn.dataset.key = opt.key;
        node.appendChild(btn);
      });
    } else if (type === "judge") {
      const opts = [
        { key: true, label: "正确" },
        { key: false, label: "错误" },
      ];
      opts.forEach((opt) => {
        const on = value && value.value === opt.key;
        const btn = el(
          "button",
          {
            type: "button",
            class: "option" + (on ? " selected" : ""),
            role: "radio",
            "aria-checked": on ? "true" : "false",
            onclick: () => {
              value = { value: opt.key };
              Array.from(node.children).forEach((c) => {
                c.classList.remove("selected");
                c.setAttribute("aria-checked", "false");
              });
              btn.classList.add("selected");
              btn.setAttribute("aria-checked", "true");
              emit();
            },
          },
          el("span", { class: "option-key" }, opt.key ? "✓" : "✕"),
          el("span", { class: "grow" }, opt.label)
        );
        node.appendChild(btn);
      });
    } else if (type === "fill") {
      const count = Math.max(1, question.blank_count || (value && value.blanks && value.blanks.length) || 1);
      const inputs = [];
      for (let i = 0; i < count; i++) {
        const input = el("input", {
          class: "input",
          placeholder: `第 ${i + 1} 空`,
          value: (value && value.blanks && value.blanks[i]) || "",
          "aria-label": `第 ${i + 1} 空答案`,
          oninput: () => {
            value = { blanks: inputs.map((inp) => inp.value) };
            emit();
          },
        });
        inputs.push(input);
      }
      node.appendChild(el("div", { class: "field-row" }, inputs));
      value = { blanks: inputs.map((inp) => inp.value) };
    } else if (type === "short") {
      const textarea = el("textarea", {
        class: "textarea",
        rows: 5,
        placeholder: "请输入你的答案…",
        "aria-label": "简答题答案",
        oninput: () => {
          value = { text: textarea.value };
          emit();
        },
      });
      if (value && value.text) textarea.value = value.text;
      node.appendChild(textarea);
    }

    return {
      node,
      getValue: () => normalizeAnswer(type, value),
      setValue: (v) => {
        value = v;
        rerender();
      },
      focusFirst: () => {
        const first = node.querySelector("button, input, textarea");
        if (first) first.focus();
      },
      isEmpty: () => normalizeAnswer(type, value) === null,
    };
  }

  window.Answers = { editor, summary, normalizeAnswer, optionText };
})();
