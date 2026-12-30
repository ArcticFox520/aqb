import { apiGet } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, taskStatusChip } from "../document-ui.js";
import { taskTypeLabel } from "../question-ui.js";

export async function renderGenerations(container, _params, route) {
  let active = true;
  let timer = null;
  let feedback = null;
  let rows = [];
  let documents = new Map();

  route.registerCleanup(() => {
    active = false;
    if (timer) {
      window.clearTimeout(timer);
    }
  });

  container.append(el("p", { class: "loading", text: "正在读取生成任务…" }));

  function heading() {
    return el("header", { class: "page-heading" }, [
      el("div", { class: "eyebrow", text: "// REVIEW" }),
      el("h1", { class: "page-title", text: "生成历史与审核" }),
      el("p", {
        class: "page-lede",
        text: "AI 生成的题目先进入待审核队列；只有确认通过的题目才会出现在题库默认列表中。",
      }),
    ]);
  }

  function render() {
    container.replaceChildren(heading());
    if (feedback) {
      container.append(feedback);
      feedback = null;
    }
    container.append(
      el("div", { class: "page-actions" }, [
        el("a", { class: "button button-primary", href: "/generate", "data-link": "" }, ["开始新生成"]),
        el("button", { class: "button button-ghost", type: "button", on: { click: load } }, ["刷新"]),
      ]),
    );
    if (!rows.length) {
      container.append(
        el("section", { class: "panel" }, [
          el("p", { class: "empty-panel" }, [
            "还没有生成任务。",
            el("a", { class: "link-action", href: "/generate", "data-link": "" }, ["去生成题目"]),
          ]),
        ]),
      );
      return;
    }
    const list = el("div", { class: "generation-list" });
    for (const task of rows) {
      const counts = task.counts || {};
      const docTitle = documents.get(task.document_id) || "无资料（知识点来源）";
      list.append(
        el("a", { class: "generation-row", href: `/generations/${task.id}`, "data-link": "" }, [
          el("div", { class: "generation-row-main" }, [
            el("div", { class: "generation-row-head" }, [
              el("strong", { text: taskTypeLabel(task.task_type) }),
              taskStatusChip(task.task_status || task.status),
              el("span", { class: "small-print", text: formatTime(task.created_at) }),
            ]),
            el("p", { class: "generation-source", text: docTitle }),
            el("p", {
              class: "small-print",
              text: `${task.provider_name || "未知服务商"} · ${task.model_name || "未知模型"} · 请求 ${task.params?.count ?? "—"} 道`,
            }),
          ]),
          el("div", { class: "generation-row-side" }, [
            el("span", { class: "generation-number", text: String(counts.generated ?? 0) }),
            el("span", { class: "eyebrow", text: "已生成" }),
            el("small", {
              class: "small-print",
              text: `待审 ${counts.pending_review ?? 0} · 通过 ${counts.approved ?? 0} · 驳回 ${counts.rejected ?? 0}`,
            }),
            task.error_message
              ? el("small", { class: "error-text", text: task.error_message })
              : null,
          ]),
        ]),
      );
    }
    container.append(list);
    if (rows.some((task) => ["pending", "running"].includes(task.task_status))) {
      timer = window.setTimeout(load, 8000);
    }
  }

  async function load() {
    if (timer) {
      window.clearTimeout(timer);
      timer = null;
    }
    try {
      const [taskData, documentData] = await Promise.all([
        apiGet("/ai/generation?page_size=100"),
        apiGet("/documents?page_size=200"),
      ]);
      if (!active) {
        return;
      }
      rows = taskData.items || [];
      documents = new Map((documentData.items || []).map((item) => [item.id, item.title]));
      render();
    } catch (error) {
      if (active) {
        feedback = notice("读取生成历史失败", describeError(error));
        rows = [];
        render();
      }
    }
  }

  await load();
}
