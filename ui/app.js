"use strict";
const $ = (id) => document.getElementById(id);
const preferences = window.__SYSMON_PREFERENCES__;
if (preferences) document.title = "Sysmon";

function remember(key, value) {
  if (preferences) {
    window.__TAURI__.core.invoke("save_preference", { key, value }).catch(console.error);
  }
}
const themeQuery = matchMedia("(prefers-color-scheme: light)");
function applyTheme() {
  const theme = preferences ? preferences.theme : localStorage.getItem("theme");
  const light = theme === "light" || ((!theme || theme === "system") && themeQuery.matches);
  document.documentElement.classList.toggle("light", light);
  $("theme").firstElementChild.src = light ? "moon.svg" : "sun.svg";
  $("theme").ariaLabel = $("theme").title = light
    ? "Usar tema escuro"
    : "Usar tema claro";
}
$("theme").onclick = () => {
  const theme = document.documentElement.classList.contains("light") ? "dark" : "light";
  if (preferences) {
    preferences.theme = theme;
    remember("theme", theme);
  } else {
    localStorage.setItem("theme", theme);
  }
  applyTheme();
};
themeQuery.addEventListener("change", applyTheme);
applyTheme();
function setCollapsed(compact) {
  document.body.classList.toggle("compact", compact);
  $("collapse").ariaExpanded = String(!compact);
  $("collapse").ariaLabel = $("collapse").title = compact
    ? "Expandir barra lateral"
    : "Recolher barra lateral";
  $("collapse").firstElementChild.src = compact
    ? "panel-left-open.svg"
    : "panel-left-close.svg";
}
setCollapsed(Boolean(preferences?.collapsed));
$("collapse").onclick = () => {
  const compact = !document.body.classList.contains("compact");
  setCollapsed(compact);
  remember("sidebar_collapsed", compact ? "1" : "0");
};
function markOperation(tab, active) {
  const button = $(tab);
  if (button.classList.contains("working") === Boolean(active)) return;
  const label = button.querySelector("span").textContent;
  button.classList.toggle("working", active);
  button.ariaLabel = button.title = active ? label + " · operação em andamento" : label;
}
function page(tab, persist = true) {
  $("hardware").hidden = $("period").hidden = tab !== "performance";
  $("cleanup-page").hidden = tab !== "cleanup";
  $("apps").hidden = tab !== "packages";
  $("process-page").hidden = tab !== "processes";
  document.querySelector("h1").textContent = $(tab).querySelector("span").textContent;
  for (const id of ["performance", "processes", "packages", "cleanup"]) {
    if (id === tab) $(id).setAttribute("aria-current", "page");
    else $(id).removeAttribute("aria-current");
  }
  performancePage.sync();
  processPage.sync();
  appsPage.sync();
  cleanupPage.sync();
  if (persist) remember("tab", tab);
}
for (const tab of ["performance", "processes", "packages", "cleanup"]) {
  $(tab).onclick = () => page(tab);
}
for (const key of ["cpu", "memory"]) {
  $(key + "-processes").onclick = () => {
    processPage.rankBy(key);
    page("processes");
    $("process-query").focus();
  };
}
window.resetPanel = () => {
  page("performance", false);
  $("performance").focus();
};

if (preferences) {
  window.addEventListener("DOMContentLoaded", () => page(preferences.tab, false));
}
