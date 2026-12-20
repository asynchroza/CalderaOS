import { useEffect } from "react";
import { HashRouter, Navigate, Route, Routes } from "react-router";
import { Toasts } from "./components/ui";
import { useTheme } from "./lib/theme";
import { Automations } from "./screens/Automations";
import { History } from "./screens/History";
import { Onboarding } from "./screens/Onboarding";
import { Roast } from "./screens/Roast";
import { Settings } from "./screens/Settings";
import { connectStore, useStore } from "./store";

function Main() {
  const theme = useStore((s) => s.library!.settings.theme);
  useTheme(theme);
  return (
    <HashRouter>
      <Routes>
        <Route path="/" element={<Roast />} />
        <Route path="/automations" element={<Automations />} />
        <Route path="/history" element={<History />} />
        <Route path="/settings" element={<Settings />} />
        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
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
