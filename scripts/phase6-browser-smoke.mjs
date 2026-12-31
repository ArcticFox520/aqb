import path from "node:path";
import { connectBrowser, sleep } from "./browser-smoke/cdp.mjs";

const base = process.env.AQB_BASE_URL || "http://127.0.0.1:8000";
const screenshotDir = process.env.AQB_SCREENSHOT_DIR || "";
const cdp = await connectBrowser();
function screenshot(name) {
  if (!screenshotDir) return Promise.resolve();
  return cdp.screenshot(path.join(screenshotDir, name));
}

await cdp.goto(`${base}/settings`);
await cdp.waitFor("document.body.innerText.includes('系统设置')", 15000);
await cdp.waitFor("document.querySelector('[data-setting-control=\"backup.retention_count\"]')", 15000);
const initialStatus = await cdp.evaluate("document.querySelector('#settings-dirty-status')?.textContent");
if (!String(initialStatus).includes("没有未保存")) throw new Error(`settings dirty on load: ${initialStatus}`);
const currentRetention = Number(
  await cdp.evaluate('document.querySelector(\'[data-setting-control="backup.retention_count"]\').value'),
);
const nextRetention = currentRetention >= 100 ? 1 : currentRetention + 1;
await cdp.setValue('[data-setting-control="backup.retention_count"]', String(nextRetention));
await cdp.clickText("保存设置", "button");
await cdp.waitFor("document.body.innerText.includes('设置已保存')", 15000);
console.log("SETTINGS_SAVED", await cdp.evaluate("document.body.innerText.includes('设置已保存')"));

await cdp.goto(`${base}/backups`);
await cdp.waitFor("document.body.innerText.includes('数据备份')", 15000);
await cdp.setValue(".backup-note input", "浏览器验证备份");
await cdp.clickText("立即备份", "button");
await cdp.waitFor("document.body.innerText.includes('已完成')", 30000);
console.log("BACKUP_CREATED", await cdp.evaluate("document.body.innerText.includes('浏览器验证备份')"));
console.log("BACKUP_POLICY", await cdp.evaluate(`document.body.innerText.includes('保留最近 ${nextRetention} 份')`));
await screenshot("phase6-backups-dark.png");

await cdp.clickText("恢复", "button");
await cdp.waitFor("document.querySelector('.backup-restore-confirm')", 15000);
const checked = await cdp.evaluate(`(() => {
  const box = document.querySelector('.backup-restore-confirm input[type="checkbox"]');
  if (!box) return false;
  box.click();
  return true;
})()`);
if (!checked) throw new Error("restore confirmation checkbox missing");
await sleep(500);
await cdp.clickText("确认恢复", "button");
await cdp.waitFor("document.body.innerText.includes('恢复完成')", 30000);
console.log("RESTORE_DONE", await cdp.evaluate("document.body.innerText.includes('恢复完成')"));
await sleep(1800);
await cdp.waitFor("document.body.innerText.includes('数据备份')", 30000);
console.log("PRE_RESTORE_LISTED", await cdp.evaluate("document.body.innerText.includes('恢复前安全备份')"));

const routes = ["/", "/banks", "/documents", "/generate", "/generations", "/ai", "/practice", "/grading", "/wrong", "/favorites", "/review", "/exams", "/statistics", "/settings", "/backups"];
await cdp.send("Emulation.setDeviceMetricsOverride", { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
for (const path of routes) {
  await cdp.goto(`${base}${path}`);
  await sleep(700);
  const overflow = await cdp.evaluate("document.documentElement.scrollWidth > window.innerWidth + 2");
  if (overflow) throw new Error(`mobile overflow at ${path}`);
}
await cdp.goto(`${base}/settings`);
await cdp.waitFor("document.body.innerText.includes('系统设置')", 15000);
await screenshot("phase6-settings-mobile.png");
await cdp.goto(`${base}/backups`);
await cdp.waitFor("document.body.innerText.includes('数据备份')", 15000);
await screenshot("phase6-backups-mobile.png");
console.log("MOBILE_AUDIT_DONE");
if (cdp.consoleErrors.length) {
  throw new Error(`console errors: ${cdp.consoleErrors.join(" | ")}`);
}
console.log("ERRORS", JSON.stringify(cdp.consoleErrors));
await cdp.close();
