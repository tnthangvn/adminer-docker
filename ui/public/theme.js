(() => {
  const readSavedTheme = () => {
    try {
      return localStorage.getItem("theme");
    } catch {
      return null;
    }
  };
  const saved = readSavedTheme();
  const system = matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
  const theme = saved === "light" || saved === "dark" ? saved : system;
  document.documentElement.classList.add(theme);
  document.documentElement.style.colorScheme = theme;
})();
