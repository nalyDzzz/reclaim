import { useEffect, useRef, useState } from "react";
import { CircleCheck, ShieldHalf, TriangleAlert } from "lucide-react";
import { api, errorMessage, type Confidence, type Leftover, type Program } from "../../lib/api";
import { formatBytes, plural } from "../../lib/format";
import { useApp } from "../../state/app";
import { Dialog } from "../../components/Dialog";
import { relaunchAsAdmin } from "../debloat/admin";
import { Badge, Button, Checkbox, cx, Spinner } from "../../components/ui";
import { ProgramIcon } from "./ProgramIcon";
import { LeftoverCleanup, Progress } from "./LeftoverCleanup";
import { leftoverQuery, MSI_USER_CANCELLED, WAIT_FOR_HANDOFF_MS } from "./UninstallDialog";

/** Where each app is in the queue. */
type AppState =
  | { kind: "queued" }
  | { kind: "running" }
  | { kind: "waiting" }
  | { kind: "removed" }
  | { kind: "stillInstalled" }
  | { kind: "failed"; message: string }
  | { kind: "skipped" };

type Phase =
  | { kind: "confirm" }
  | { kind: "uninstalling" }
  | { kind: "scanning"; done: number; total: number }
  | { kind: "review"; leftovers: Leftover[]; owners: string[] }
  /** Nothing was uninstalled, so there's nothing to look for. */
  | { kind: "summary" };

const RANK: Record<Confidence, number> = { high: 2, medium: 1, low: 0 };

/**
 * Leftovers from several apps as one list. Something two apps both left,
 * like their publisher's folder, is listed once, with the surer rating.
 */
export function mergeLeftovers(found: { owner: string; leftovers: Leftover[] }[]) {
  const byKey = new Map<string, { leftover: Leftover; owners: string[] }>();
  for (const { owner, leftovers } of found) {
    for (const l of leftovers) {
      const key = `${l.kind}|${l.path.toLowerCase()}|${l.valueName?.toLowerCase() ?? ""}`;
      const seen = byKey.get(key);
      if (!seen) byKey.set(key, { leftover: l, owners: [owner] });
      else {
        if (!seen.owners.includes(owner)) seen.owners.push(owner);
        if (RANK[l.confidence] > RANK[seen.leftover.confidence]) seen.leftover = l;
      }
    }
  }
  const merged = [...byKey.values()];
  return { leftovers: merged.map((m) => m.leftover), owners: merged.map((m) => m.owners.join(", ")) };
}

export function BatchUninstallDialog({
  programs,
  sizes,
  onClose,
}: {
  programs: Program[];
  sizes: Record<string, number | null>;
  /** `changed` is true when the program list should be reloaded. */
  onClose: (changed: boolean) => void;
}) {
  const { addReclaimed, toast, system } = useApp();
  const [phase, setPhase] = useState<Phase>({ kind: "confirm" });
  const [states, setStates] = useState<Record<string, AppState>>({});
  const [silent, setSilent] = useState(true);
  const [canBeSilent, setCanBeSilent] = useState<Record<string, boolean> | null>(null);
  const [stopping, setStopping] = useState(false);
  const changed = useRef(false);
  const cancelled = useRef(false);
  const stopRequested = useRef(false);
  const skipWait = useRef(false);

  useEffect(() => {
    // Set again on mount, since React's development mode mounts twice.
    cancelled.current = false;
    api
      .canUninstallSilently(programs.map((p) => p.id))
      .then(setCanBeSilent)
      .catch(() => setCanBeSilent({}));
    return () => void (cancelled.current = true);
  }, [programs]);

  const totalSize = programs.reduce((sum, p) => sum + (sizes[p.id] ?? 0), 0);
  const silentCount = canBeSilent ? programs.filter((p) => canBeSilent[p.id]).length : 0;

  /** Watches for the app to leave the list, for uninstallers that hand off to a helper and exit. */
  const waitUntilGone = async (id: string) => {
    skipWait.current = false;
    const started = Date.now();
    while (!cancelled.current && !skipWait.current && Date.now() - started < WAIT_FOR_HANDOFF_MS) {
      await new Promise((r) => setTimeout(r, 1500));
      if (!(await api.programExists(id))) return true;
    }
    return false;
  };

  const run = async () => {
    setPhase({ kind: "uninstalling" });
    const current: Record<string, AppState> = Object.fromEntries(programs.map((p) => [p.id, { kind: "queued" }]));
    const set = (id: string, state: AppState) => {
      current[id] = state;
      setStates({ ...current });
    };
    setStates({ ...current });

    for (const p of programs) {
      if (cancelled.current) return;
      if (stopRequested.current) {
        set(p.id, { kind: "skipped" });
        continue;
      }
      set(p.id, { kind: "running" });
      try {
        const outcome = await api.runUninstaller(p.id, silent);
        let gone = !outcome.stillInstalled;
        if (!gone && outcome.exitCode !== MSI_USER_CANCELLED) {
          set(p.id, { kind: "waiting" });
          gone = await waitUntilGone(p.id);
        }
        set(p.id, { kind: gone ? "removed" : "stillInstalled" });
      } catch (e) {
        set(p.id, { kind: "failed", message: errorMessage(e) });
      }
    }
    if (cancelled.current) return;

    // Some finish after Reclaim stopped watching them.
    for (const p of programs) {
      if (current[p.id].kind === "stillInstalled" && !(await api.programExists(p.id).catch(() => true))) {
        set(p.id, { kind: "removed" });
      }
    }
    const removed = programs.filter((p) => current[p.id].kind === "removed");
    if (removed.length > 0) {
      changed.current = true;
      addReclaimed(removed.reduce((sum, p) => sum + (sizes[p.id] ?? 0), 0));
    }
    if (removed.length === 0) return setPhase({ kind: "summary" });

    const found: { owner: string; leftovers: Leftover[] }[] = [];
    for (const [i, p] of removed.entries()) {
      if (cancelled.current) return;
      setPhase({ kind: "scanning", done: i, total: removed.length });
      try {
        found.push({ owner: p.name, leftovers: await api.scanLeftovers(leftoverQuery(p)) });
      } catch (e) {
        toast(`Couldn't look for ${p.name}'s leftovers`, { detail: errorMessage(e), tone: "warn" });
      }
    }
    setPhase({ kind: "review", ...mergeLeftovers(found) });
  };

  const count = plural(programs.length, "app");
  const title = `Uninstall ${count}`;
  const close = () => onClose(changed.current);

  if (phase.kind === "review") {
    const removed = programs.filter((p) => states[p.id]?.kind === "removed");
    const left = programs.filter((p) => states[p.id]?.kind !== "removed");
    const lead =
      left.length === 0
        ? `Uninstalled ${plural(removed.length, "app")}.`
        : `Uninstalled ${removed.length} of ${programs.length} apps. ${listNames(left.map((p) => p.name))} ${left.length === 1 ? "is" : "are"} still installed.`;
    return (
      <LeftoverCleanup
        title={title}
        leftovers={phase.leftovers}
        owners={removed.length > 1 ? phase.owners : undefined}
        lead={lead}
        subject={removed.length > 1 ? "They" : removed[0].name}
        many={removed.length > 1}
        onClose={() => onClose(true)}
      />
    );
  }

  const running = phase.kind === "uninstalling" || phase.kind === "scanning";
  const waiting = Object.values(states).some((s) => s.kind === "waiting");
  const position = programs.findIndex((p) => {
    const kind = states[p.id]?.kind;
    return kind === "running" || kind === "waiting";
  });

  return (
    <Dialog
      title={title}
      onClose={running ? undefined : close}
      width={560}
      footer={
        phase.kind === "confirm" ? (
          <>
            {totalSize > 0 && (
              <span className="mr-auto text-[12.5px] text-ink-3">
                Frees about <span className="num text-ink-2">{formatBytes(totalSize)}</span>
              </span>
            )}
            <Button variant="ghost" onClick={close}>
              Cancel
            </Button>
            <Button variant="primary" onClick={run} disabled={!canBeSilent} data-autofocus>
              Uninstall {count}
            </Button>
          </>
        ) : phase.kind === "uninstalling" ? (
          <>
            {waiting && (
              <Button variant="ghost" onClick={() => (skipWait.current = true)}>
                Stop waiting for this one
              </Button>
            )}
            <Button
              variant="ghost"
              disabled={stopping}
              onClick={() => {
                stopRequested.current = true;
                setStopping(true);
              }}
            >
              {stopping ? "Stopping after this app" : "Stop after this app"}
            </Button>
          </>
        ) : phase.kind === "summary" ? (
          <Button variant="primary" onClick={close} data-autofocus>
            Done
          </Button>
        ) : null
      }
    >
      {phase.kind === "confirm" && (
        <div className="flex flex-col gap-4">
          <p>
            Reclaim runs each app's own uninstaller, one at a time. When they're done, it looks for what they left behind so you can choose
            what to remove.
          </p>
          <div
            onClick={() => setSilent(!silent)}
            className="flex cursor-default items-start gap-3 rounded-lg border border-line bg-backdrop/40 px-3 py-2.5 hover:bg-white/3"
          >
            <Checkbox label="Uninstall silently where possible" checked={silent} onChange={setSilent} className="mt-0.5" />
            <span className="min-w-0">
              <span className="block font-medium text-ink">Uninstall silently where possible</span>
              <span className="mt-0.5 block text-[12.5px] text-ink-3">
                {!canBeSilent
                  ? "Checking which apps can…"
                  : silentCount === programs.length
                    ? "All of these can uninstall without asking you anything, choosing the usual answers."
                    : silentCount === 0
                      ? "None of these can, so each one opens its own uninstaller for you to click through."
                      : `${silentCount} of these can uninstall without asking you anything, choosing the usual answers. The others open their own uninstaller for you to click through.`}
              </span>
            </span>
          </div>
          <ul className="flex flex-col divide-y divide-line/60 rounded-lg border border-line">
            {programs.map((p) => (
              <li key={p.id} className="flex items-center gap-3 px-3 py-2">
                <ProgramIcon id={p.id} name={p.name} size={22} />
                <span className="min-w-0 flex-1 truncate text-ink">{p.name}</span>
                {sizes[p.id] ? <span className="num text-[12px] text-ink-3">{formatBytes(sizes[p.id]!)}</span> : null}
                {!canBeSilent ? (
                  <Spinner className="size-3.5" />
                ) : silent && canBeSilent[p.id] ? (
                  <Badge tone="good">Silent</Badge>
                ) : (
                  <Badge>Opens its uninstaller</Badge>
                )}
              </li>
            ))}
          </ul>
          {!system?.elevated && (
            <div className="flex items-center gap-3 text-[12.5px] text-ink-3">
              <div className="min-w-0 flex-1">
                Windows may ask for permission for each app. Running Reclaim as administrator asks once, here, instead.
              </div>
              <Button size="sm" icon={<ShieldHalf className="size-3.5 text-warn" />} onClick={() => relaunchAsAdmin(toast)}>
                Restart as administrator
              </Button>
            </div>
          )}
        </div>
      )}

      {(phase.kind === "uninstalling" || phase.kind === "summary") && (
        <div className="flex flex-col gap-4">
          {phase.kind === "uninstalling" ? (
            <p>
              {position >= 0 ? `Uninstalling ${position + 1} of ${programs.length}. ` : ""}
              {waiting
                ? "This one's uninstaller handed off to a helper, so Reclaim waits for it to leave the list of installed apps."
                : "If an uninstaller opens a window, follow its steps. If Windows asks for permission, approve it to continue."}
            </p>
          ) : (
            <div className="flex gap-3">
              <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warn" />
              <p>
                None of these apps were uninstalled. Their uninstallers were cancelled or didn't finish, so there's nothing to look for yet.
              </p>
            </div>
          )}
          <ul className="flex flex-col divide-y divide-line/60 rounded-lg border border-line">
            {programs.map((p) => (
              <StatusRow key={p.id} program={p} state={states[p.id] ?? { kind: "queued" }} silent={silent && !!canBeSilent?.[p.id]} />
            ))}
          </ul>
        </div>
      )}

      {phase.kind === "scanning" && (
        <Progress
          label={`Looking for leftovers (${phase.done + 1} of ${phase.total})`}
          detail="Checking program folders, app data, shortcuts, the registry, services, scheduled tasks, and firewall rules."
        />
      )}
    </Dialog>
  );
}

function StatusRow({ program: p, state, silent }: { program: Program; state: AppState; silent: boolean }) {
  const active = state.kind === "running" || state.kind === "waiting";
  return (
    <li className={cx("flex items-center gap-3 px-3 py-2", active && "bg-uv-600/8")}>
      <ProgramIcon id={p.id} name={p.name} size={22} />
      <span className={cx("min-w-0 flex-1 truncate", state.kind === "skipped" ? "text-ink-3" : "text-ink")}>{p.name}</span>
      <span className="flex shrink-0 items-center gap-1.5 text-[12px]" title={state.kind === "failed" ? state.message : undefined}>
        {state.kind === "queued" && <span className="text-ink-3">Waiting its turn</span>}
        {state.kind === "running" && (
          <>
            <Spinner className="size-3.5 text-uv-300" />
            <span className="text-ink-2">{silent ? "Uninstalling" : "Follow its uninstaller"}</span>
          </>
        )}
        {state.kind === "waiting" && (
          <>
            <Spinner className="size-3.5 text-uv-300" />
            <span className="text-ink-2">Finishing up</span>
          </>
        )}
        {state.kind === "removed" && (
          <>
            <CircleCheck className="size-3.5 text-good" />
            <span className="text-ink-2">Uninstalled</span>
          </>
        )}
        {state.kind === "stillInstalled" && (
          <>
            <TriangleAlert className="size-3.5 text-warn" />
            <span className="text-ink-2">Still installed</span>
          </>
        )}
        {state.kind === "failed" && (
          <>
            <TriangleAlert className="size-3.5 text-danger" />
            <span className="max-w-[220px] truncate text-ink-2">{state.message}</span>
          </>
        )}
        {state.kind === "skipped" && <span className="text-ink-3">Skipped</span>}
      </span>
    </li>
  );
}

/** "A", "A and B", "A, B, and C". */
function listNames(names: string[]) {
  if (names.length <= 2) return names.join(" and ");
  return `${names.slice(0, -1).join(", ")}, and ${names[names.length - 1]}`;
}
