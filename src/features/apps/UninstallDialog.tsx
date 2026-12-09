import { useEffect, useRef, useState } from "react";
import { TriangleAlert } from "lucide-react";
import { api, errorMessage, type Leftover, type Program } from "../../lib/api";
import { formatBytes } from "../../lib/format";
import { useApp } from "../../state/app";
import { Dialog } from "../../components/Dialog";
import { Button } from "../../components/ui";
import { ProgramIcon } from "./ProgramIcon";
import { ErrorMessage, LeftoverCleanup, Progress } from "./LeftoverCleanup";

type Step =
  | { kind: "confirm" }
  | { kind: "running" }
  | { kind: "waiting" }
  | { kind: "stillInstalled"; exitCode: number | null }
  | { kind: "scanning" }
  | { kind: "review"; leftovers: Leftover[] }
  | { kind: "error"; message: string };

export const MSI_USER_CANCELLED = 1602;
/** How long to watch for an app to leave the list after its uninstaller hands off to a helper and exits. */
export const WAIT_FOR_HANDOFF_MS = 90_000;

/** The details `scanLeftovers` needs about an app that was just uninstalled. */
export function leftoverQuery(program: Program) {
  return {
    programId: program.id,
    name: program.name,
    publisher: program.publisher,
    installLocation: program.installLocation,
    inferredLocation: program.inferredLocation !== program.installLocation ? program.inferredLocation : null,
  };
}

export function UninstallDialog({
  program,
  size,
  onClose,
}: {
  program: Program;
  size: number | null;
  /** `changed` is true when the program list should be reloaded. */
  onClose: (changed: boolean) => void;
}) {
  const { addReclaimed } = useApp();
  const [step, setStep] = useState<Step>({ kind: "confirm" });
  const changed = useRef(false);
  const cancelled = useRef(false);
  // Bumped whenever the flow moves on, which stops any in-flight wait loop.
  const waitToken = useRef(0);

  useEffect(() => {
    // Set again on mount, since React's development mode mounts twice.
    cancelled.current = false;
    return () => void (cancelled.current = true);
  }, []);

  const markUninstalled = () => {
    if (!changed.current) {
      changed.current = true;
      if (size) addReclaimed(size);
    }
  };

  const scanLeftovers = async () => {
    waitToken.current++;
    setStep({ kind: "scanning" });
    try {
      setStep({ kind: "review", leftovers: await api.scanLeftovers(leftoverQuery(program)) });
    } catch (e) {
      setStep({ kind: "error", message: errorMessage(e) });
    }
  };

  const runUninstaller = async () => {
    setStep({ kind: "running" });
    try {
      const outcome = await api.runUninstaller(program.id);
      if (!outcome.stillInstalled) {
        markUninstalled();
        return scanLeftovers();
      }
      if (outcome.exitCode === MSI_USER_CANCELLED) {
        return setStep({ kind: "stillInstalled", exitCode: outcome.exitCode });
      }
      // Many uninstallers hand off to a copy of themselves and exit right
      // away. Watch the registry entry until it disappears.
      setStep({ kind: "waiting" });
      const token = ++waitToken.current;
      const waiting = () => !cancelled.current && waitToken.current === token;
      const started = Date.now();
      while (waiting() && Date.now() - started < WAIT_FOR_HANDOFF_MS) {
        await new Promise((r) => setTimeout(r, 1500));
        if (waiting() && !(await api.programExists(program.id))) {
          markUninstalled();
          return scanLeftovers();
        }
      }
      if (waiting()) setStep({ kind: "stillInstalled", exitCode: outcome.exitCode });
    } catch (e) {
      setStep({ kind: "error", message: errorMessage(e) });
    }
  };

  const close = () => onClose(changed.current);
  const busy = step.kind === "running" || step.kind === "scanning";
  const title = (
    <span className="flex items-center gap-3">
      <ProgramIcon id={program.id} name={program.name} size={22} />
      <span className="truncate">Uninstall {program.name}</span>
    </span>
  );

  if (step.kind === "review") {
    return (
      <LeftoverCleanup
        title={title}
        leftovers={step.leftovers}
        subject={program.name}
        onClose={(removed) => onClose(changed.current || removed)}
      />
    );
  }

  return (
    <Dialog
      title={title}
      onClose={busy ? undefined : close}
      footer={<Footer step={step} onClose={close} onUninstall={runUninstaller} onScan={scanLeftovers} />}
    >
      {step.kind === "confirm" && (
        <div className="flex flex-col gap-3">
          <p>
            Reclaim runs {program.name}'s own uninstaller first. When it finishes, Reclaim looks for files, registry entries, services,
            and scheduled tasks it left behind so you can choose what to remove.
          </p>
          {size !== null && (
            <p className="text-ink-3">
              This frees about <span className="num text-ink-2">{formatBytes(size)}</span>.
            </p>
          )}
        </div>
      )}
      {(step.kind === "running" || step.kind === "waiting") && (
        <Progress
          label={step.kind === "running" ? "Waiting for the uninstaller" : "The uninstaller is finishing up"}
          detail={
            step.kind === "running"
              ? `Follow the steps in ${program.name}'s uninstaller window. If Windows asks for permission, approve it to continue.`
              : `Reclaim continues as soon as ${program.name} is gone from the installed apps list.`
          }
        />
      )}
      {step.kind === "scanning" && (
        <Progress
          label="Looking for leftovers"
          detail="Checking program folders, app data, shortcuts, the registry, services, scheduled tasks, and firewall rules."
        />
      )}
      {step.kind === "stillInstalled" && (
        <div className="flex gap-3">
          <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warn" />
          <p>
            {program.name} is still installed. The uninstaller was cancelled or didn't finish
            {step.exitCode !== null && step.exitCode !== 0 ? ` (exit code ${step.exitCode})` : ""}. You can still scan for leftovers, but
            the app's own files will show up as long as it's installed.
          </p>
        </div>
      )}
      {step.kind === "error" && <ErrorMessage message={step.message} />}
    </Dialog>
  );
}

function Footer({
  step,
  onClose,
  onUninstall,
  onScan,
}: {
  step: Step;
  onClose: () => void;
  onUninstall: () => void;
  onScan: () => void;
}) {
  switch (step.kind) {
    case "confirm":
      return (
        <>
          <Button variant="ghost" onClick={onClose}>
            Cancel
          </Button>
          <Button variant="primary" onClick={onUninstall} data-autofocus>
            Uninstall
          </Button>
        </>
      );
    case "waiting":
      return (
        <Button variant="ghost" onClick={onScan}>
          It's done, scan for leftovers
        </Button>
      );
    case "stillInstalled":
      return (
        <>
          <Button variant="ghost" onClick={onClose}>
            Close
          </Button>
          <Button onClick={onScan}>Scan for leftovers anyway</Button>
        </>
      );
    case "error":
      return (
        <Button variant="primary" onClick={onClose} data-autofocus>
          Done
        </Button>
      );
    default:
      return null;
  }
}
