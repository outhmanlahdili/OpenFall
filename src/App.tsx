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
  let role: WindowRole;
  try {
    role = resolveRole(getCurrentWindow().label);
  } catch {
    role = resolveRole(new URLSearchParams(window.location.search).get("window") ?? "pill");
  }

  if (role === "overlay") return <OverlayWindow />;
  if (role === "settings") return <SettingsWindow />;
  return <PillWindow />;
}
