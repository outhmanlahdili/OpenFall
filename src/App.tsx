import { useEffect, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { PillWindow } from "./windows/PillWindow";
import { OverlayWindow } from "./windows/OverlayWindow";
import { SettingsWindow } from "./windows/SettingsWindow";

type WindowRole = "pill" | "overlay" | "settings";

function resolveRole(label: string): WindowRole {
  if (label === "overlay") return "overlay";
  if (label === "settings") return "settings";
  return "pill";
}

export default function App() {
  const [role, setRole] = useState<WindowRole>("pill");

  useEffect(() => {
    try {
      const label = getCurrentWindow().label;
      setRole(resolveRole(label));
    } catch {
      // Browser preview fallback: ?window=settings|overlay|pill
      const param = new URLSearchParams(window.location.search).get("window");
      setRole(resolveRole(param ?? "pill"));
    }
  }, []);

  if (role === "overlay") return <OverlayWindow />;
  if (role === "settings") return <SettingsWindow />;
  return <PillWindow />;
}
