import { apiDelete, apiGet, apiPost, apiPut } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { QUESTION_TYPES, questionTypeLabel } from "../question-ui.js";

const PAPER_STATUS = {
  draft: ["草稿", "idle"],
  published: ["已发布", "active"],
  archived: ["已归档", "background"],
};
const RECORD_STATUS = {
  in_progress: ["进行中", "active"],
  submitted: ["已提交 / 待确认", "warn"],
  confirmed: ["正式成绩", "ok"],
  cancelled: ["已取消", "idle"],
};

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// EXAM DETAIL" }),
    el("h1", { class: "page-title", text: "试卷详情" }),
    el("p", {
      class: "page-lede",
      text: "没有考试记录时可以编辑；有记录后题目和分值只读，只能归档或另建新卷。",
    }),
  ]);
}

export async function renderExamDetail(container, params, route) {
  const paperId = params.id;
  let active = true;
  let loading = true;
  let busy = false;
  let feedback = "";
  let paper = null;
  let records = [];
  let editing = false;
  let title = "";
  let description = "";
  let duration = 60;
  let publish = true;

  route.registerCleanup(() => {
    active = false;
  });

  async function load() {
    loading = true;
    render();
    try {
      const [paperData, recordData] = await Promise.all([
        apiGet(`/exams/${paperId}`),
        apiGet(`/exams/${paperId}/records`),
      ]);
      if (!active) return;
      paper = paperData;
      records = recordData.items || [];
      title = paper.title || "";
      description = paper.description || "";
      duration = paper.duration_minutes || 60;
      publish = paper.status === "published" || paper.status === "draft";
      if (paper.status === "draft") publish = false;
    } catch (error) {
      if (active) feedback = `读取试卷失败：${describeError(error)}`;
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  async function startExam() {
    if (busy) return;
    busy = true;
    try {
      const started = await apiPost(`/exams/${paperId}/start`, {});
      navigate(
        `/exams/${paperId}/attempt?session=${encodeURIComponent(started.session_id)}&record=${encodeURIComponent(started.exam_record_id)}`,
      );
    } catch (error) {
      feedback = `开始考试失败：${describeError(error)}`;
      busy = false;
      render();
    }
  }

  async function archive() {
    if (!window.confirm("归档这份试卷？已有考试记录会保留。")) return;
    try {
      await apiDelete(`/exams/${paperId}`);
      feedback = "试卷已归档。";
      await load();
    } catch (error) {
      feedback = `归档失败：${describeError(error)}`;
      render();
    }
  }

  async function saveEdit(event) {
    event.preventDefault();
    if (busy) return;
    busy = true;
    try {
      const body = {
        title,
        description,
        bank_ids: paper.bank_ids || [],
        publish,
        duration_minutes: Number(duration || 60),
        total_score: paper.total_score,
      };
      if (paper.assembly_mode === "manual") {
        body.questions = (paper.questions || []).map((item) => ({
          question_id: item.question_id,
          score: item.score,
        }));
      } else {
        body.groups = paper.groups || [];
      }
      paper = await apiPut(`/exams/${paperId}`, body);
      editing = false;
      feedback = "试卷已更新。";
      await load();
    } catch (error) {
      feedback = `保存试卷失败：${describeError(error)}`;
      busy = false;
      render();
    }
  }

  function renderEditForm() {
    return el("form", { class: "panel exam-edit-form", on: { submit: saveEdit } }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "编辑试卷" }),
        el("span", { class: "eyebrow", text: "// NO RECORDS YET" }),
      ]),
      el("div", { class: "learning-filters" }, [
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "试卷名称" }),
          (() => {
            const node = el("input", { class: "input", required: true });
            node.value = title;
            node.addEventListener("input", () => {
              title = node.value;
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "说明" }),
          (() => {
            const node = el("input", { class: "input" });
            node.value = description;
            node.addEventListener("input", () => {
              description = node.value;
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "时长（分钟）" }),
          (() => {
            const node = el("input", { class: "input", type: "number", min: "1", max: "1440" });
            node.value = String(duration);
            node.addEventListener("input", () => {
              duration = Number(node.value || 60);
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "状态" }),
          (() => {
            const node = el("select", { class: "input" });
            node.append(el("option", { value: "true", text: "发布" }));
            node.append(el("option", { value: "false", text: "草稿" }));
            node.value = publish ? "true" : "false";
            node.addEventListener("change", () => {
              publish = node.value === "true";
            });
            return node;
          })(),
        ]),
      ]),
      el("div", { class: "button-row" }, [
        el("button", { class: "button button-primary", type: "submit", disabled: busy, text: "保存" }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          on: {
            click: () => {
              editing = false;
              render();
            },
          },
          text: "取消",
        }),
      ]),
    ]);
  }

  function renderQuestions() {
    const rows = paper.questions || [];
    return el("section", { class: "panel exam-question-list" }, [
      el("h3", { text: "题目与分值" }),
      ...rows.map((item) => {
        const snapshot = item.snapshot || {};
        return el("div", { class: "exam-question-row" }, [
          el("div", { class: "chip-row" }, [
            statusChip(`第 ${item.order_no} 题`, "background"),
            statusChip(questionTypeLabel(snapshot.type)),
            statusChip(`${item.score} 分`, "background"),
          ]),
          el("p", { class: "exam-question-stem", text: snapshot.stem || "（无题干）" }),
          el("p", {
            class: "small-print",
            text: `参考答案：${snapshot.reference_answer || snapshot.answer_json || "—"} / 版本 v${item.version_no ?? "—"}`,
          }),
        ]);
      }),
    ]);
  }

  function renderRecords() {
    if (!records.length) {
      return el("p", { class: "empty-panel", text: "还没有考试记录。" });
    }
    return el(
      "div",
      { class: "learning-history-list" },
      records.map((record) => {
        const status = RECORD_STATUS[record.status] || [record.status, "idle"];
        return el("div", { class: "learning-history-row" }, [
          el("div", { class: "chip-row" }, [
            statusChip(status[0], status[1]),
            el("span", {
              class: "small-print",
              text: `${formatTime(record.started_at)}${record.submit_reason ? ` · ${record.submit_reason}` : ""}`,
            }),
          ]),
          el("span", {
            class: "small-print",
            text: `正式分 ${record.confirmed_score ?? "—"} / ${record.max_score}${record.raw_score !== null ? ` · 原始分 ${record.raw_score}` : ""}`,
          }),
          record.status === "in_progress"
            ? el("a", {
                class: "button button-primary button-sm",
                href: `/exams/${paperId}/attempt?session=${encodeURIComponent(record.session_id)}&record=${encodeURIComponent(record.id)}`,
                "data-link": "",
              }, ["继续考试"])
            : el("a", {
                class: "link-action",
                href: `/exams/${paperId}/result?record=${encodeURIComponent(record.id)}`,
                "data-link": "",
              }, ["查看结果"]),
        ]);
      }),
    );
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("试卷提示", feedback));
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取试卷…" }));
      return;
    }
    if (!paper) return;
    const status = PAPER_STATUS[paper.status] || [paper.status, "idle"];
    container.append(
      el("section", { class: "panel exam-detail-head" }, [
        el("div", { class: "chip-row" }, [
          statusChip(status[0], status[1]),
          statusChip(paper.assembly_mode === "random" ? "随机组卷" : "手动组卷", "background"),
          statusChip(`${paper.question_count} 题`, "background"),
          statusChip(`${paper.total_score} 分`, "background"),
          statusChip(`${paper.duration_minutes} 分钟`, "background"),
        ]),
        el("h2", { text: paper.title }),
        el("p", { class: "small-print", text: paper.description || "（无说明）" }),
        el("div", { class: "button-row" }, [
          el("button", {
            class: "button button-primary",
            type: "button",
            disabled: busy || paper.status !== "published",
            on: { click: startExam },
            text: "开始考试",
          }),
          records.length
            ? null
            : el("button", {
                class: "button button-ghost",
                type: "button",
                on: {
                  click: () => {
                    editing = true;
                    render();
                  },
                },
                text: "编辑",
              }),
          el("button", {
            class: "button button-danger",
            type: "button",
            disabled: busy || paper.status === "archived",
            on: { click: archive },
            text: "归档",
          }),
          el("a", { class: "link-action", href: "/exams", "data-link": "" }, ["返回试卷列表"]),
        ]),
        records.length
          ? el("p", {
              class: "small-print",
              text: "已有考试记录，题目与分值只读；如需不同组卷请新建试卷。",
            })
          : null,
      ]),
    );
    if (editing && !records.length) container.append(renderEditForm());
    container.append(renderQuestions());
    container.append(
      el("section", { class: "panel learning-history" }, [
        el("div", { class: "panel-title" }, [
          el("h3", { text: "考试记录" }),
          el("span", { class: "eyebrow", text: "// ATTEMPTS" }),
        ]),
        renderRecords(),
      ]),
    );
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取试卷…" }),
  );
  await load();
}
