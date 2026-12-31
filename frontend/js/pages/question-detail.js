import { apiDelete, apiGet, apiPost, apiPut } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { buildQuestionEditor } from "../question-editor.js";
import {
  REVIEW_STATUS,
  difficultyLabel,
  questionTypeLabel,
  reviewStatusChip,
} from "../question-ui.js";

const CHANGE_TYPES = {
  create: "创建",
  edit: "编辑",
  import: "导入",
  ai_generate: "AI 生成",
  restore: "恢复版本",
};

function categoryPath(category, byId) {
  const parts = [];
  const seen = new Set();
  let current = category;
  while (current && !seen.has(current.id)) {
    parts.unshift(current.name);
    seen.add(current.id);
    current = current.parent_id ? byId.get(current.parent_id) : null;
  }
  return parts.join(" / ");
}

function formatValue(value) {
  if (value === null || value === undefined) {
    return "—";
  }
  if (typeof value === "string") {
    return value;
  }
  return JSON.stringify(value, null, 2);
}

function formatAnswer(question) {
  if (question.type === "true_false") {
    return question.answer_json === true ? "对" : question.answer_json === false ? "错" : "—";
  }
  if (["short_answer", "calculation", "comprehensive"].includes(question.type)) {
    return question.reference_answer || "—";
  }
  if (Array.isArray(question.answer_json)) {
    return question.answer_json.join("；");
  }
  return question.answer_json ?? "—";
}

export async function renderQuestionDetail(container, params, route) {
  let active = true;
  let question = null;
  let versions = [];
  let categories = [];
  let points = [];
  let tags = [];
  let bank = null;
  let sourceDocument = null;
  let sourceDocumentMissing = false;
  let favorite = null;
  let editing = false;
  let archived = false;
  let feedback = null;

  route.registerCleanup(() => {
    active = false;
  });

  container.append(el("p", { class: "loading", text: "正在读取题目…" }));

  function pageHeading() {
    return el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// QUESTION" }),
      el("h1", { class: "page-title", text: "题目详情" }),
      el("p", {
        class: "page-lede",
        text: "查看题目内容、来源快照、审核状态和版本历史；编辑会生成新版本，归档后可在这里恢复。",
      }),
    ]);
  }

  function renderFatal(error) {
    container.replaceChildren(
      pageHeading(),
      notice("无法读取题目", describeError(error)),
      el("a", { class: "link-action", href: "/banks", "data-link": "" }, ["返回题库"]),
    );
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) {
      container.append(notice(feedback));
      feedback = null;
    }
    container.append(
      el("div", { class: "page-actions" }, [
        el("a", { class: "button button-ghost", href: "/banks", "data-link": "" }, ["返回题库"]),
        question?.ai_task_id
          ? el("a", { class: "button button-ghost", href: `/generations/${question.ai_task_id}`, "data-link": "" }, ["查看生成任务"])
          : null,
      ]),
    );
    if (archived) {
      container.append(renderArchived());
      return;
    }
    if (!question) {
      return;
    }
    container.append(renderDetail());
    if (editing) {
      const host = el("div", { class: "question-editor-host" });
      host.append(
        buildQuestionEditor({
          question,
          bankId: question.bank_id,
          categories,
          points,
          tags,
          submitLabel: "保存修改",
          onSubmit: async (payload) => {
            await apiPut(`/questions/${question.id}`, payload);
            editing = false;
            feedback = "题目已保存，已生成新版本。";
            await load();
          },
          onCancel: () => {
            editing = false;
            render();
          },
        }),
      );
      container.append(host);
    }
    container.append(renderVersions());
  }

  function renderArchived() {
    return el("section", { class: "panel archived-panel" }, [
      el("h3", { text: "题目已归档" }),
      el("p", { class: "small-print", text: "归档不会删除题目历史和来源快照，可以恢复到正式题库。" }),
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          on: {
            click: async () => {
              try {
                await apiPost(`/questions/${params.id}/restore`);
                archived = false;
                feedback = "题目已恢复。";
                await load();
              } catch (error) {
                feedback = `恢复失败：${describeError(error)}`;
                render();
              }
            },
          },
          text: "恢复题目",
        }),
      ]),
    ]);
  }

  function renderDetail() {
    const q = question;
    const categoryMap = new Map(categories.map((item) => [item.id, item]));
    const pointMap = new Map(points.map((item) => [item.id, item.name]));
    const tagMap = new Map(tags.map((item) => [item.id, item.name]));
    const questionPath = q.category_id
      ? categoryPath(categoryMap.get(q.category_id), categoryMap)
      : "未分类";
    const pointNames = (q.knowledge_point_ids || [])
      .map((id) => (id === q.primary_knowledge_point_id ? `${pointMap.get(id) || id}（主）` : pointMap.get(id) || id))
      .join("、");
    const tagNames = (q.tag_ids || []).map((id) => tagMap.get(id) || id).join("、");
    const chips = [
      statusChip(questionTypeLabel(q.type)),
      statusChip(difficultyLabel(q.difficulty)),
      reviewStatusChip(q.review_status),
      q.ai_generated ? statusChip("AI 生成", "background") : null,
    ];
    const actions = el("div", { class: "button-row" }, [
      el("button", {
        class: "button button-ghost button-sm",
        type: "button",
        on: { click: toggleFavorite },
        text: favorite ? "取消收藏" : "收藏题目",
      }),
      el("button", {
        class: "button button-primary button-sm",
        type: "button",
        on: {
          click: () => {
            editing = true;
            render();
          },
        },
        text: editing ? "正在编辑" : "编辑",
      }),
      el("button", {
        class: "button button-danger button-sm",
        type: "button",
        disabled: editing,
        on: { click: archiveQuestion },
        text: "归档",
      }),
    ]);
    const options = Array.isArray(q.options) ? q.options : [];
    const children = [
      el("header", { class: "question-detail-head" }, [
        el("div", { class: "chip-row" }, chips),
        actions,
      ]),
      el("p", { class: "question-detail-stem", text: q.stem || "（无题干）" }),
      options.length
        ? el("ol", { class: "question-detail-options" }, options.map((option) => el("li", { text: `${option.key}. ${option.text}` })))
        : null,
      el("div", { class: "question-detail-facts" }, [
        fact("答案", formatAnswer(q)),
        fact("解析", q.explanation || "—"),
        fact("评分标准", formatValue(q.scoring_rubric)),
        fact("分类", questionPath),
        fact("知识点", pointNames || "—"),
        fact("标签", tagNames || "—"),
        fact("难度 / 分值", `${difficultyLabel(q.difficulty)} / ${q.default_score ?? "—"}`),
        fact("审核", REVIEW_STATUS[q.review_status]?.label || q.review_status || "—"),
        fact("审核时间", formatTime(q.reviewed_at)),
        fact("驳回原因", q.rejected_reason || "—"),
        fact("版本号", String(q.current_version_no ?? "—")),
        fact("题库", bank?.name || q.bank_id || "—"),
        fact("创建 / 更新", `${formatTime(q.created_at)} / ${formatTime(q.updated_at)}`),
        fact("创建来源", q.created_via || "—"),
      ]),
      renderSource(q),
    ];
    const panel = el("section", { class: "panel question-detail-panel" }, children);
    return panel;
  }

  function fact(label, value) {
    return el("div", { class: "fact" }, [
      el("span", { class: "eyebrow", text: label }),
      el("span", { class: "fact-value", text: value }),
    ]);
  }

  function renderSource(q) {
    const snapshot = q.source_snapshot;
    if (!snapshot && !q.source_document_id) {
      return el("section", { class: "question-source" }, [
        el("h3", { text: "来源" }),
        el("p", { class: "small-print", text: "这道题没有来源资料（手动创建或导入）。" }),
      ]);
    }
    const sourceChildren = [el("h3", { text: "来源" })];
    if (q.source_document_id) {
      if (sourceDocument) {
        sourceChildren.push(
          el("p", {}, [
            el("a", { class: "link-action", href: `/documents/${q.source_document_id}`, "data-link": "" }, [sourceDocument.title]),
          ]),
        );
      } else if (sourceDocumentMissing) {
        sourceChildren.push(notice("来源资料已删除，下面仍显示创建时保存的来源快照。"));
      }
    }
    if (snapshot) {
      sourceChildren.push(
        el("div", { class: "question-detail-facts" }, [
          fact("资料标题", snapshot.title || "—"),
          fact("原始文件", snapshot.original_filename || "—"),
          fact("页码", (snapshot.page_numbers || q.source_page_numbers || []).join("、") || "—"),
          fact("来源摘录", q.source_excerpt || "—"),
        ]),
      );
    } else {
      sourceChildren.push(
        el("p", { class: "small-print", text: "来源快照不可用，仅显示已保存的页码和摘录。" }),
      );
      sourceChildren.push(
        el("div", { class: "question-detail-facts" }, [
          fact("页码", (q.source_page_numbers || []).join("、") || "—"),
          fact("来源摘录", q.source_excerpt || "—"),
        ]),
      );
    }
    return el("section", { class: "question-source" }, sourceChildren);
  }

  function renderVersions() {
    const panel = el("section", { class: "panel version-panel" }, [
      el("div", { class: "panel-title" }, [
        el("h3", { text: "版本历史" }),
        el("span", { class: "eyebrow", text: "// VERSIONS" }),
      ]),
    ]);
    if (!versions.length) {
      panel.append(el("p", { class: "empty-panel", text: "还没有版本记录。" }));
      return panel;
    }
    const list = el("div", { class: "version-list" });
    for (const version of versions) {
      const current = version.version_no === question?.current_version_no;
      const snapshotNode = el("div", { class: "question-detail-facts" }, [
        el("p", { class: "small-print", text: "展开后加载版本快照。" }),
      ]);
      let snapshotLoaded = false;
      const details = el("details", {
        class: "version-snapshot",
        on: {
          toggle: async () => {
            if (!details.open || snapshotLoaded) {
              return;
            }
            snapshotLoaded = true;
            snapshotNode.replaceChildren(
              el("p", { class: "loading", text: "正在读取版本快照…" }),
            );
            try {
              const data = await apiGet(`/questions/${params.id}/versions/${version.version_no}`);
              snapshotNode.replaceChildren(...versionFacts(data.snapshot || {}));
            } catch (error) {
              snapshotNode.replaceChildren(
                notice("读取版本快照失败", describeError(error)),
              );
            }
          },
        },
      }, [
        el("summary", { text: "查看版本快照" }),
        snapshotNode,
      ]);
      list.append(
        el("div", { class: `version-row${current ? " is-current" : ""}` }, [
          el("div", { class: "version-row-head" }, [
            el("strong", { text: `v${version.version_no}` }),
            el("span", { class: "small-print", text: CHANGE_TYPES[version.change_type] || version.change_type || "版本" }),
            current ? statusChip("当前", "ok") : null,
            el("span", { class: "small-print", text: formatTime(version.created_at) }),
          ]),
          version.change_note ? el("p", { class: "small-print", text: version.change_note }) : null,
          details,
          current
            ? null
            : el("button", {
                class: "button button-ghost button-sm",
                type: "button",
                on: {
                  click: async () => {
                    if (!window.confirm(`恢复到 v${version.version_no}？当前内容会保存为一个新版本。`)) {
                      return;
                    }
                    try {
                      await apiPost(`/questions/${params.id}/versions/${version.version_no}/restore`);
                      editing = false;
                      feedback = `已恢复到 v${version.version_no}。`;
                      await load();
                    } catch (error) {
                      feedback = `恢复版本失败：${describeError(error)}`;
                      render();
                    }
                  },
                },
                text: "恢复此版本",
              }),
        ]),
      );
    }
    panel.append(list);
    return panel;
  }

  function versionFacts(snapshot) {
    return [
      fact("题干", snapshot.stem || "—"),
      fact("题型", questionTypeLabel(snapshot.type)),
      fact("答案", formatAnswer(snapshot)),
      fact(
        "难度 / 分值",
        `${difficultyLabel(snapshot.difficulty)} / ${snapshot.default_score ?? "—"}`,
      ),
      fact("解析", snapshot.explanation || "—"),
    ];
  }

  async function archiveQuestion() {
    if (!window.confirm("归档这道题？归档后不会出现在题库默认列表，但可以在这里恢复。")) {
      return;
    }
    try {
      await apiDelete(`/questions/${params.id}`);
      editing = false;
      archived = true;
      feedback = "题目已归档。";
      render();
    } catch (error) {
      feedback = `归档失败：${describeError(error)}`;
      render();
    }
  }

  async function toggleFavorite() {
    try {
      if (favorite) {
        await apiDelete(`/favorites/${favorite.id}`);
        favorite = null;
        feedback = "已取消收藏。";
      } else {
        favorite = await apiPost("/favorites", { question_id: question.id });
        feedback = "已加入收藏夹。";
      }
      render();
    } catch (error) {
      feedback = `收藏操作失败：${describeError(error)}`;
      render();
    }
  }

  async function load() {
    try {
      const q = await apiGet(`/questions/${params.id}`);
      const [categoryData, pointData, tagData, versionData, banksData, favoriteData] = await Promise.all([
        apiGet(`/categories?bank_id=${encodeURIComponent(q.bank_id)}`),
        apiGet(`/knowledge-points?bank_id=${encodeURIComponent(q.bank_id)}&page_size=200`),
        apiGet("/tags"),
        apiGet(`/questions/${params.id}/versions?page_size=50`),
        apiGet("/banks"),
        apiGet(`/favorites?question_id=${encodeURIComponent(q.id)}&page_size=1`),
      ]);
      let document = null;
      let missing = false;
      if (q.source_document_id) {
        try {
          document = await apiGet(`/documents/${q.source_document_id}`);
        } catch (error) {
          missing = true;
        }
      }
      if (!active) {
        return;
      }
      question = q;
      const rawCategories = categoryData.items || [];
      const categoryById = new Map(rawCategories.map((category) => [category.id, category]));
      categories = rawCategories.map((category) => ({
        ...category,
        path: categoryPath(category, categoryById),
      }));
      points = pointData.items || [];
      tags = tagData.items || [];
      versions = versionData.items || [];
      bank = (banksData.items || []).find((item) => item.id === q.bank_id) || null;
      favorite = (favoriteData.items || [])[0] || null;
      sourceDocument = document;
      sourceDocumentMissing = missing;
      archived = q.status === "archived";
      render();
    } catch (error) {
      if (active) {
        renderFatal(error);
      }
    }
  }

  await load();
}
