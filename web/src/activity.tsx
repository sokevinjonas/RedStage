import React, { useEffect, useState } from "react";

export type ScreenKey = "docker" | "stage" | "pipeline" | "audit" | "secrets";

export type ActivityTask = {
  id: string;
  screen: ScreenKey;
  title: string;
  detail?: string;
  progress?: number;
  startedAt: number;
};

export type TaskReporter = (
  id: string,
  task: Omit<ActivityTask, "id" | "startedAt"> | null,
) => void;

function formatElapsed(ms: number): string {
  const totalSec = Math.max(0, Math.floor(ms / 1000));
  const min = Math.floor(totalSec / 60);
  const sec = totalSec % 60;
  return `${String(min).padStart(2, "0")}:${String(sec).padStart(2, "0")}`;
}

/**
 * Floating bottom-right activity HUD inspired by AAA game loading emblems (e.g. Uncharted).
 * 100% flat design: solid surfaces and uniform hairline borders only.
 */
export function ActivityHud({
  tasks,
  onSelectScreen,
}: {
  tasks: ActivityTask[];
  onSelectScreen: (screen: ScreenKey) => void;
}) {
  const [now, setNow] = useState(() => Date.now());

  useEffect(() => {
    if (tasks.length === 0) return;
    setNow(Date.now());
    const id = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(id);
  }, [tasks.length]);

  if (tasks.length === 0) return null;

  const primary = tasks[0];
  const extraCount = tasks.length - 1;
  const pct =
    typeof primary.progress === "number"
      ? Math.max(0, Math.min(100, Math.round(primary.progress)))
      : null;

  return (
    <button
      type="button"
      className="activityHud"
      aria-live="polite"
      title="Cliquer pour revenir sur l'écran du processus en cours"
      onClick={() => onSelectScreen(primary.screen)}
    >
      <span className="hudEmblem" aria-hidden="true">
        <svg viewBox="0 0 36 36" className="hudSvg">
          {/* Outer segmented compass ring rotating clockwise */}
          <circle
            cx="18"
            cy="18"
            r="15"
            fill="none"
            stroke="#3a4354"
            strokeWidth="1.75"
          />
          <circle
            cx="18"
            cy="18"
            r="15"
            fill="none"
            stroke="#c81e3a"
            strokeWidth="2.2"
            strokeDasharray="24 14 10 14"
            strokeLinecap="round"
            className="hudRingOuter"
          />
          {/* Inner counter-rotating geometric diamond */}
          <polygon
            points="18,8.5 27.5,18 18,27.5 8.5,18"
            fill="none"
            stroke="#67e8d0"
            strokeWidth="1.5"
            className="hudRingInner"
          />
          {/* Core indicator */}
          <circle cx="18" cy="18" r="2.8" fill="#c81e3a" />
        </svg>
      </span>

      <span className="hudBody">
        <span className="hudTopRow">
          <strong className="hudTitle">{primary.title}</strong>
          <span className="hudTimer">{formatElapsed(now - primary.startedAt)}</span>
          {extraCount > 0 && <span className="hudExtra">+{extraCount}</span>}
        </span>
        {primary.detail && <span className="hudDetail">{primary.detail}</span>}
        {pct !== null && (
          <span className="hudBarTrack" aria-hidden="true">
            <span className="hudBarFill" style={{ width: `${pct}%` }} />
          </span>
        )}
      </span>
    </button>
  );
}
