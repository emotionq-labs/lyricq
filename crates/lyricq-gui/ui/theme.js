"use strict";
// Theme choice: "system" (follow the OS), "light" or "dark". The CSS only sees the effective theme.
(() => {
  const KEY = "lyricq.theme";
  const osDark = window.matchMedia("(prefers-color-scheme: dark)");
  const stored = localStorage.getItem(KEY);
  let choice = stored === "light" || stored === "dark" ? stored : "system";

  function apply() {
    const dark = choice === "dark" || (choice === "system" && osDark.matches);
    document.documentElement.dataset.theme = dark ? "dark" : "light";
  }

  // Keep the native title bar in step with the page; null hands it back to the OS.
  // A missing or failing window API must not break the page theme.
  async function applyWindow() {
    try {
      await window.__TAURI__.window.getCurrentWindow().setTheme(choice === "system" ? null : choice);
    } catch (e) {
      console.warn("window theme:", e);
    }
  }

  apply();
  osDark.addEventListener("change", apply);

  document.addEventListener("DOMContentLoaded", () => {
    const select = document.getElementById("theme");
    select.value = choice;
    select.addEventListener("change", () => {
      choice = select.value;
      localStorage.setItem(KEY, choice);
      apply();
      applyWindow();
    });
  });
  applyWindow();
})();
