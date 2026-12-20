import { useEffect } from "react";
import type { Theme } from "../ipc/bindings/Theme";

export function useTheme(theme: Theme) {
  useEffect(() => {
    const system = window.matchMedia?.("(prefers-color-scheme: light)");
    const apply = () => {
      const light = theme === "light" || (theme === "system" && system?.matches);
      document.documentElement.className = light ? "theme-light" : "theme-dark";
    };
    apply();
    system?.addEventListener("change", apply);
    return () => system?.removeEventListener("change", apply);
  }, [theme]);
}
