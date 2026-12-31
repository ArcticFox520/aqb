import { apiDelete, apiGet, apiPatch, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatTime, statusChip } from "../document-ui.js";
import { questionTypeLabel } from "../question-ui.js";

function navigate(path) {
  window.history.pushState({}, "", path);
  window.dispatchEvent(new PopStateEvent("popstate"));
}

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// FAVORITES" }),
    el("h1", { class: "page-title", text: "收藏夹" }),
    el("p", {
      class: "page-lede",
      text: "收藏题目可在题目详情和答题页操作；这里集中查看、练习和整理备注。",
    }),
  ]);
}

export async function renderFavorites(container, _params, route) {
  let active = true;
  let loading = true;
  let busy = false;
  let feedback = "";
  let items = [];
  let total = 0;
  let tags = [];
  let tagId = "";
  let search = "";

  route.registerCleanup(() => {
    active = false;
  });

  async function load() {
    loading = true;
    render();
    try {
      const params = new URLSearchParams({ page_size: "200" });
      if (tagId) params.set("tag_id", tagId);
      const [data, tagData] = await Promise.all([
        apiGet(`/favorites?${params.toString()}`),
        apiGet("/tags"),
      ]);
      if (!active) return;
      items = data.items || [];
      total = data.total || 0;
      tags = tagData.items || [];
    } catch (error) {
      if (active) feedback = `读取收藏失败：${describeError(error)}`;
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  function visibleItems() {
    const keyword = search.trim().toLowerCase();
    if (!keyword) return items;
    return items.filter((item) => {
      const question = item.question || {};
      return (
        String(question.stem || "").toLowerCase().includes(keyword) ||
        String(item.note || "").toLowerCase().includes(keyword)
      );
    });
  }

  async function practice(item) {
    if (busy) return;
    busy = true;
    try {
      const session = await apiPost("/practice/start", {
        mode: "custom",
        bank_id: item.question.bank_id,
        question_ids: [item.question_id],
        title: "收藏练习",
      });
      navigate(`/practice/sessions/${session.id}`);
    } catch (error) {
      feedback = `开始练习失败：${describeError(error)}`;
      busy = false;
      render();
    }
  }

  async function editNote(item) {
    const value = window.prompt("填写收藏备注", item.note || "");
    if (value === null) return;
    try {
      await apiPatch(`/favorites/${item.id}`, { note: value });
      feedback = "收藏备注已保存。";
      await load();
    } catch (error) {
      feedback = `保存备注失败：${describeError(error)}`;
      render();
    }
  }

  async function removeFavorite(item) {
    if (!window.confirm("取消收藏这道题？")) return;
    try {
      await apiDelete(`/favorites/${item.id}`);
      feedback = "已取消收藏。";
      await load();
    } catch (error) {
      feedback = `取消收藏失败：${describeError(error)}`;
      render();
    }
  }

  function renderCard(item) {
    const question = item.question || {};
    const tagName = (tagId) =>
      (tags.find((tag) => tag.id === tagId) || {}).name || tagId;
    return el("article", { class: "learning-card panel" }, [
      el("div", { class: "learning-card-head" }, [
        el("div", { class: "chip-row" }, [
          statusChip(questionTypeLabel(question.type)),
          ...(item.tags || []).map((tag) =>
            statusChip(tagName(tag.id), "background"),
          ),
        ]),
        el("span", {
          class: "small-print",
          text: `收藏于 ${formatTime(item.created_at)}`,
        }),
      ]),
      el("h3", { class: "learning-card-title" }, [
        el(
          "a",
          { class: "link-action", href: `/questions/${item.question_id}`, "data-link": "" },
          [question.stem || "（无题干）"],
        ),
      ]),
      el("p", {
        class: "small-print",
        text: `备注：${item.note || "—"} / 题库：${question.bank_name || "—"}`,
      }),
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary button-sm",
          type: "button",
          disabled: busy,
          on: { click: () => practice(item) },
          text: "练习收藏题",
        }),
        el("button", {
          class: "button button-ghost button-sm",
          type: "button",
          on: { click: () => editNote(item) },
          text: "编辑备注",
        }),
        el("button", {
          class: "button button-danger button-sm",
          type: "button",
          on: { click: () => removeFavorite(item) },
          text: "取消收藏",
        }),
      ]),
    ]);
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("收藏夹提示", feedback));
    container.append(
      el("div", { class: "learning-filters" }, [
        el("label", { class: "learning-filter" }, [
          el("span", { class: "small-print", text: "标签" }),
          (() => {
            const node = el("select", { class: "input" });
            node.append(el("option", { value: "", text: "全部标签" }));
            for (const tag of tags) {
              node.append(el("option", { value: tag.id, text: tag.name }));
            }
            node.value = tagId;
            node.addEventListener("change", () => {
              tagId = node.value;
              void load();
            });
            return node;
          })(),
        ]),
        el("label", { class: "learning-filter learning-search" }, [
          el("span", { class: "small-print", text: "搜索当前列表" }),
          (() => {
            const node = el("input", {
              class: "input",
              type: "search",
              placeholder: "题干或备注",
            });
            node.value = search;
            node.addEventListener("input", () => {
              search = node.value;
              render();
              const next = container.querySelector(
                ".learning-search input[type='search']",
              );
              next?.focus();
              next?.setSelectionRange(next.value.length, next.value.length);
            });
            return node;
          })(),
        ]),
      ]),
    );
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取收藏…" }));
      return;
    }
    const rows = visibleItems();
    if (!rows.length) {
      container.append(
        el("p", {
          class: "empty-panel",
          text: items.length
            ? "当前搜索没有匹配的收藏。"
            : "还没有收藏题目。可以在题目详情或答题页点击收藏。",
        }),
      );
      return;
    }
    container.append(
      el("p", {
        class: "small-print",
        text: `共 ${total} 条收藏，当前显示 ${rows.length} 条。`,
      }),
      el("div", { class: "learning-list" }, rows.map(renderCard)),
    );
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取收藏…" }),
  );
  await load();
}
