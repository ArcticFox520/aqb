import { el } from "./dom.js";

const SVG_NS = "http://www.w3.org/2000/svg";

function svgElement(tag, attrs = {}, text = null) {
  const node = document.createElementNS(SVG_NS, tag);
  for (const [key, value] of Object.entries(attrs)) {
    if (value === null || value === undefined || value === false) continue;
    node.setAttribute(key, String(value));
  }
  if (text !== null && text !== undefined) node.textContent = String(text);
  return node;
}

function emptyChart(container, message) {
  container.replaceChildren(
    el("p", { class: "chart-empty", text: message || "暂无已确认数据" }),
  );
}

function labelText(value, max = 8) {
  const text = String(value ?? "");
  return text.length > max ? `${text.slice(0, max - 1)}…` : text;
}

function numberText(value, format) {
  const number = Number(value ?? 0);
  if (!Number.isFinite(number)) return "—";
  return format ? format(number) : String(Math.round(number * 1000) / 1000);
}

export function renderBarChart(container, { labels, values, format, ariaLabel } = {}) {
  const safeLabels = Array.isArray(labels) ? labels : [];
  const safeValues = Array.isArray(values) ? values.map((value) => Number(value || 0)) : [];
  if (!safeLabels.length || !safeValues.length) {
    emptyChart(container);
    return;
  }
  const width = 680;
  const height = 260;
  const left = 48;
  const right = 18;
  const top = 22;
  const bottom = 52;
  const plotWidth = width - left - right;
  const plotHeight = height - top - bottom;
  const max = Math.max(...safeValues, 0.0001);
  const slot = plotWidth / safeValues.length;
  const barWidth = Math.max(8, slot * 0.58);
  const svg = svgElement("svg", {
    viewBox: `0 0 ${width} ${height}`,
    role: "img",
    "aria-label": ariaLabel || "柱状图",
    class: "chart-svg",
  });
  svg.append(
    svgElement("line", {
      x1: left,
      y1: top + plotHeight,
      x2: width - right,
      y2: top + plotHeight,
      stroke: "var(--rule)",
      "stroke-width": 1,
    }),
  );
  for (let tick = 0; tick <= 4; tick += 1) {
    const ratio = tick / 4;
    const y = top + plotHeight - plotHeight * ratio;
    svg.append(
      svgElement("line", {
        x1: left,
        y1: y,
        x2: width - right,
        y2: y,
        stroke: "var(--rule)",
        "stroke-width": 1,
        "stroke-dasharray": tick === 0 ? null : "2 4",
      }),
      svgElement(
        "text",
        { x: left - 8, y: y + 4, "text-anchor": "end", fill: "var(--ink-3)", "font-size": 11 },
        numberText(max * ratio, format),
      ),
    );
  }
  safeValues.forEach((value, index) => {
    const x = left + slot * index + (slot - barWidth) / 2;
    const barHeight = Math.max(0, (value / max) * plotHeight);
    const y = top + plotHeight - barHeight;
    svg.append(
      svgElement("rect", {
        x,
        y,
        width: barWidth,
        height: barHeight,
        fill: "var(--trace)",
        rx: 0,
      }),
      svgElement(
        "text",
        {
          x: x + barWidth / 2,
          y: Math.max(top + 12, y - 6),
          "text-anchor": "middle",
          fill: "var(--ink-2)",
          "font-size": 11,
        },
        numberText(value, format),
      ),
      svgElement(
        "text",
        {
          x: x + barWidth / 2,
          y: height - 20,
          "text-anchor": "middle",
          fill: "var(--ink-2)",
          "font-size": 11,
        },
        labelText(safeLabels[index]),
      ),
    );
  });
  container.replaceChildren(svg);
}

export function renderLineChart(container, { labels, values, format, ariaLabel } = {}) {
  const safeLabels = Array.isArray(labels) ? labels : [];
  const safeValues = Array.isArray(values) ? values.map((value) => Number(value || 0)) : [];
  if (!safeLabels.length || !safeValues.length) {
    emptyChart(container);
    return;
  }
  const width = 680;
  const height = 260;
  const left = 48;
  const right = 18;
  const top = 22;
  const bottom = 52;
  const plotWidth = width - left - right;
  const plotHeight = height - top - bottom;
  const max = Math.max(...safeValues, 0.0001);
  const count = safeValues.length;
  const xAt = (index) => left + (count === 1 ? plotWidth / 2 : (plotWidth * index) / (count - 1));
  const yAt = (value) => top + plotHeight - (value / max) * plotHeight;
  const svg = svgElement("svg", {
    viewBox: `0 0 ${width} ${height}`,
    role: "img",
    "aria-label": ariaLabel || "折线图",
    class: "chart-svg",
  });
  for (let tick = 0; tick <= 4; tick += 1) {
    const ratio = tick / 4;
    const y = top + plotHeight - plotHeight * ratio;
    svg.append(
      svgElement("line", {
        x1: left,
        y1: y,
        x2: width - right,
        y2: y,
        stroke: "var(--rule)",
        "stroke-width": 1,
        "stroke-dasharray": tick === 0 ? null : "2 4",
      }),
      svgElement(
        "text",
        { x: left - 8, y: y + 4, "text-anchor": "end", fill: "var(--ink-3)", "font-size": 11 },
        numberText(max * ratio, format),
      ),
    );
  }
  svg.append(
    svgElement("polyline", {
      points: safeValues
        .map((value, index) => `${xAt(index).toFixed(1)},${yAt(value).toFixed(1)}`)
        .join(" "),
      fill: "none",
      stroke: "var(--trace)",
      "stroke-width": 2,
      "stroke-linejoin": "round",
    }),
  );
  safeValues.forEach((value, index) => {
    const x = xAt(index);
    const y = yAt(value);
    svg.append(
      svgElement("circle", {
        cx: x,
        cy: y,
        r: 3.5,
        fill: "var(--trace)",
        stroke: "var(--panel)",
        "stroke-width": 1.5,
      }),
      svgElement(
        "text",
        {
          x,
          y: height - 20,
          "text-anchor": "middle",
          fill: "var(--ink-3)",
          "font-size": 10,
        },
        labelText(safeLabels[index], 10),
      ),
    );
  });
  container.replaceChildren(svg);
}
