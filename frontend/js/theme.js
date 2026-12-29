const THEME_KEY = "aqb.theme";
const VALID_THEMES = new Set(["dark", "light"]);

export function currentTheme() {
  return document.documentElement.dataset.theme === "light" ? "light" : "dark";
}

export function applyTheme(theme) {
  const value = VALID_THEMES.has(theme) ? theme : "dark";
  document.documentElement.dataset.theme = value;
}

function persistTheme(theme) {
  try {
    localStorage.setItem(THEME_KEY, theme);
  } catch (error) {
    // storage may be unavailable; the current page still switches
  }
}

export function initThemeToggle(button) {
  const update = () => {
    const dark = currentTheme() === "dark";
    const label = dark ? "浅色" : "深色";
    button.textContent = label;
    button.setAttribute("aria-label", `切换到${label}主题`);
    button.setAttribute("aria-pressed", String(dark));
  };

  button.addEventListener("click", () => {
    const next = currentTheme() === "dark" ? "light" : "dark";
    applyTheme(next);
    persistTheme(next);
    update();
  });

  update();
}
