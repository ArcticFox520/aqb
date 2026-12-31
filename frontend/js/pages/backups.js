import { apiDelete, apiGet, apiPost } from "../api.js";
import { notice } from "../components/notice.js";
import { el } from "../dom.js";
import { describeError, formatBytes, formatTime, statusChip } from "../document-ui.js";

const STATUS = {
  pending: ["等待执行", "warn"],
  running: ["执行中", "active"],
  succeeded: ["已完成", "ok"],
  failed: ["失败", "warn"],
  deleted: ["已删除", "idle"],
};

const TYPES = {
  manual: "手动备份",
  auto: "自动备份",
  pre_restore: "恢复前安全备份",
};

function pageHeading() {
  return el("header", { class: "page-heading" }, [
    el("div", { class: "eyebrow", text: "// BACKUP & RESTORE" }),
    el("h1", { class: "page-title", text: "数据备份" }),
    el("p", {
      class: "page-lede",
      text: "备份包含在线 SQLite 快照、清单和可选上传文件；不包含主密钥、日志或旧备份。恢复会覆盖当前数据并先自动创建 pre_restore 安全备份。",
    }),
  ]);
}

function isActive(backup) {
  return backup.status === "pending" || backup.status === "running";
}

export async function renderBackups(container, _params, route) {
  let active = true;
  let loading = true;
  let busy = false;
  let feedback = "";
  let loadError = "";
  let loaded = false;
  let backups = [];
  let settings = {};
  let total = 0;
  let includeUploads = true;
  let note = "";
  let restoreTarget = null;
  let restoreChecked = false;
  let restoreUploads = false;
  let pollTimer = null;

  route.registerCleanup(() => {
    active = false;
    if (pollTimer) window.clearInterval(pollTimer);
  });

  function settingValue(key, fallback) {
    const item = (settings.items || []).find((entry) => entry.key === key);
    return item ? item.value : fallback;
  }

  async function refreshList() {
    const data = await apiGet("/backups?page_size=100");
    backups = data.items || [];
    total = data.total || 0;
    if (!active) return;
    render();
  }

  async function load() {
    loading = true;
    render();
    try {
      const [list, settingsData] = await Promise.all([
        apiGet("/backups?page_size=100"),
        apiGet("/settings"),
      ]);
      if (!active) return;
      backups = list.items || [];
      total = list.total || 0;
      settings = settingsData;
      loaded = true;
      loadError = "";
      includeUploads = Boolean(settingValue("backup.include_uploads", true));
    } catch (error) {
      if (active) {
        loaded = false;
        loadError = `读取备份失败：${describeError(error)}`;
      }
    } finally {
      if (active) {
        loading = false;
        render();
      }
    }
  }

  async function createBackup() {
    if (busy || backups.some(isActive)) return;
    busy = true;
    feedback = "";
    render();
    try {
      await apiPost("/backups", { include_uploads: includeUploads, note });
      feedback = "已创建备份任务，后台正在生成压缩包。";
      note = "";
      await load();
    } catch (error) {
      feedback = `创建备份失败：${describeError(error)}`;
      busy = false;
      render();
    } finally {
      if (active) {
        busy = false;
        render();
      }
    }
  }

  async function removeBackup(backup) {
    if (busy) return;
    if (!window.confirm(`删除备份 ${backup.filename}？备份文件会移除，审计记录会保留。`)) {
      return;
    }
    busy = true;
    feedback = "";
    render();
    try {
      await apiDelete(`/backups/${encodeURIComponent(backup.id)}`);
      feedback = "备份文件已删除，审计记录保留。";
      await load();
    } catch (error) {
      feedback = `删除备份失败：${describeError(error)}`;
      busy = false;
      render();
    } finally {
      if (active) {
        busy = false;
        render();
      }
    }
  }

  async function confirmRestore(backup) {
    if (busy || !restoreChecked) return;
    if (
      !window.confirm(
        "最终确认：恢复会覆盖当前数据库和所选上传文件，当前内容将由 pre_restore 安全备份保留。恢复期间服务进入维护模式。继续吗？",
      )
    ) {
      return;
    }
    busy = true;
    feedback = "正在恢复，请勿关闭页面；系统会自动创建恢复前安全备份。";
    render();
    try {
      const result = await apiPost(
        `/backups/${encodeURIComponent(backup.id)}/restore`,
        { confirm: true, restore_uploads: restoreUploads },
      );
      feedback = `恢复完成，已创建恢复前安全备份 ${result.pre_restore_backup_id}。正在重新加载页面…`;
      render();
      window.setTimeout(() => window.location.reload(), 1200);
    } catch (error) {
      feedback = `恢复失败：${describeError(error)}`;
      busy = false;
      restoreTarget = null;
      render();
    }
  }

  function startRestore(backup) {
    restoreTarget = backup.id;
    restoreChecked = false;
    restoreUploads = Boolean(backup.includes_uploads);
    render();
  }

  function renderRestoreConfirm(backup) {
    if (restoreTarget !== backup.id) return null;
    return el("div", { class: "backup-restore-confirm" }, [
      el("p", {
        class: "backup-warning",
        text:
          "恢复会覆盖当前数据库；若勾选上传文件也会覆盖当前上传目录。系统会先创建 pre_restore 安全备份，并把数据库迁移到当前版本。",
      }),
      el("label", { class: "check-line" }, [
        el("input", {
          type: "checkbox",
          checked: restoreChecked,
          disabled: busy,
          on: {
            change: (event) => {
              restoreChecked = event.target.checked;
              render();
            },
          },
        }),
        el("span", { text: "我确认恢复会覆盖当前数据库" }),
      ]),
      backup.includes_uploads
        ? el("label", { class: "check-line" }, [
            el("input", {
              type: "checkbox",
              checked: restoreUploads,
              disabled: busy,
              on: {
                change: (event) => {
                  restoreUploads = event.target.checked;
                  render();
                },
              },
            }),
            el("span", { text: "同时恢复上传文件（未勾选只恢复数据库）" }),
          ])
        : el("p", { class: "small-print", text: "该备份不包含上传文件，恢复时只替换数据库。" }),
      el("div", { class: "button-row" }, [
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: busy || !restoreChecked,
          on: { click: () => confirmRestore(backup) },
          text: busy ? "正在恢复…" : "确认恢复",
        }),
        el("button", {
          class: "button button-ghost",
          type: "button",
          disabled: busy,
          on: {
            click: () => {
              restoreTarget = null;
              restoreChecked = false;
              render();
            },
          },
          text: "取消",
        }),
      ]),
    ]);
  }

  function renderBackup(backup) {
    const status = STATUS[backup.status] || [backup.status, "idle"];
    const active = isActive(backup);
    const canDownload = backup.status === "succeeded" && backup.download_url;
    return el(
      "article",
      { class: `panel backup-card${active ? " is-active" : ""}` },
      [
        el("div", { class: "backup-card-head" }, [
          el("div", { class: "chip-row" }, [
            statusChip(status[0], status[1]),
            statusChip(TYPES[backup.backup_type] || backup.backup_type, "background"),
            statusChip(backup.includes_uploads ? "含上传文件" : "仅数据库", "background"),
          ]),
          el("span", { class: "backup-filename", text: backup.filename }),
        ]),
        el("div", { class: "backup-meta" }, [
          el("span", { text: `创建 ${formatTime(backup.created_at)}` }),
          el("span", { text: `大小 ${formatBytes(backup.size_bytes)}` }),
          backup.completed_at ? el("span", { text: `完成 ${formatTime(backup.completed_at)}` }) : null,
          backup.note ? el("span", { text: `备注：${backup.note}` }) : null,
          backup.last_restored_at
            ? el("span", { text: `最近恢复 ${formatTime(backup.last_restored_at)} · 共 ${backup.restore_count} 次` })
            : null,
        ]),
        backup.error_message
          ? el("p", { class: "backup-error", text: backup.error_message })
          : null,
        el("div", { class: "button-row backup-actions" }, [
          canDownload
            ? el("a", {
                class: "button button-ghost button-sm",
                href: backup.download_url,
                text: "下载",
              })
            : null,
          backup.status === "succeeded"
            ? el("button", {
                class: "button button-primary button-sm",
                type: "button",
                disabled: busy,
                on: { click: () => startRestore(backup) },
                text: "恢复",
              })
            : null,
          el("button", {
            class: "button button-danger button-sm",
            type: "button",
            disabled: busy || active,
            on: { click: () => removeBackup(backup) },
            text: "删除",
          }),
        ]),
        renderRestoreConfirm(backup),
      ],
    );
  }

  function renderSummary() {
    const occupied = backups
      .filter((item) => item.status !== "deleted")
      .reduce((sum, item) => sum + Number(item.size_bytes || 0), 0);
    const autoEnabled = Boolean(settingValue("backup.auto_enabled", false));
    return el("section", { class: "panel backup-policy" }, [
      el("div", { class: "backup-policy-copy" }, [
        el("span", { class: "eyebrow", text: "// RETENTION & AUTO" }),
        el("p", {
          class: "small-print",
          text: `保留最近 ${settingValue("backup.retention_count", 20)} 份；自动备份${
            autoEnabled
              ? `已启用（每 ${settingValue("backup.auto_interval_hours", 24)} 小时）`
              : "未启用"
          }；当前占用 ${formatBytes(occupied)}；共 ${total} 份。`,
        }),
        el("p", {
          class: "small-print",
          text: "自动备份在后台 Worker 中调度；备份文件不包含主密钥。恢复期间系统进入维护模式，写入会被拒绝。",
        }),
      ]),
      el("a", { class: "link-action", href: "/settings", "data-link": "" }, ["调整备份策略"]),
    ]);
  }

  function renderCreate() {
    const activeBackup = backups.some(isActive);
    return el("form", { class: "panel backup-create" }, [
      el("div", { class: "panel-title" }, [
        el("h2", { text: "立即创建备份" }),
        el("span", { class: "eyebrow", text: "// ONLINE SNAPSHOT" }),
      ]),
      el("div", { class: "backup-create-grid" }, [
        el("label", { class: "check-line" }, [
          (() => {
            const node = el("input", { type: "checkbox", checked: includeUploads });
            node.addEventListener("change", () => {
              includeUploads = node.checked;
            });
            return node;
          })(),
          el("span", { text: "包含上传文件（资料、答案图片、导出文件）" }),
        ]),
        el("label", { class: "backup-note" }, [
          el("span", { class: "small-print", text: "备注" }),
          (() => {
            const node = el("input", { class: "input", maxlength: "200" });
            node.value = note;
            node.addEventListener("input", () => {
              note = node.value;
            });
            return node;
          })(),
        ]),
        el("button", {
          class: "button button-primary",
          type: "button",
          disabled: busy || activeBackup,
          on: { click: createBackup },
          text: busy ? "正在提交…" : activeBackup ? "有备份任务进行中" : "立即备份",
        }),
      ]),
    ]);
  }

  function render() {
    container.replaceChildren(pageHeading());
    if (feedback) container.append(notice("备份提示", feedback));
    if (loading) {
      container.append(el("p", { class: "loading", text: "正在读取备份…" }));
      return;
    }
    if (!loaded) {
      container.append(notice("无法读取备份", loadError || "请稍后重试"));
      container.append(
        el("button", {
          class: "button button-primary",
          type: "button",
          on: { click: () => load() },
          text: "重试",
        }),
      );
      return;
    }
    container.append(renderSummary(), renderCreate());
    if (!backups.length) {
      container.append(
        el("p", { class: "empty-panel", text: "还没有备份。点击“立即备份”由 Worker 生成真实的在线 SQLite 快照。" }),
      );
      return;
    }
    container.append(
      el("section", { class: "backup-list" }, backups.map(renderBackup)),
    );
  }

  container.replaceChildren(
    pageHeading(),
    el("p", { class: "loading", text: "正在读取备份…" }),
  );
  await load();
  pollTimer = window.setInterval(async () => {
    if (!active || busy) return;
    if (!backups.some(isActive)) return;
    try {
      await refreshList();
    } catch {
      // A transient poll failure keeps the last visible list.
    }
  }, 2000);
}
