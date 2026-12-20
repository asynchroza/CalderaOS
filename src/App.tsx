import { useEffect } from "react";
import { HashRouter } from "react-router";
import { Shell } from "./components/Shell";
import { Toasts } from "./components/ui";
import { useTheme } from "./lib/theme";
import { Onboarding } from "./screens/Onboarding";
import { connectStore, useStore } from "./store";

function Main() {
  const theme = useStore((s) => s.library!.settings.theme);
  useTheme(theme);
  return (
    <HashRouter>
      <Shell />
    </HashRouter>
  );
}

export function App() {
  const ready = useStore((s) => s.state !== null && s.library !== null);
  const onboarded = useStore((s) => s.library?.settings.machine != null);
  useEffect(() => {
    void connectStore();
  }, []);
  if (!ready) return null;
  return (
    <>
      {onboarded ? <Main /> : <Onboarding />}
      <Toasts />
    </>
  );
}
