import { useEffect, useState } from "react";
import { Check, TriangleAlert } from "lucide-react";
import { api, errorMessage, type OneDriveStatus, type Program } from "../../lib/api";
import { useApp } from "../../state/app";
import { useDebloat } from "../../state/debloat";
import { Dialog } from "../../components/Dialog";
import { Badge, Button, Spinner } from "../../components/ui";
import { UninstallDialog } from "../apps/UninstallDialog";

type Step = { kind: "idle" } | { kind: "finding" } | { kind: "warning"; program: Program } | { kind: "uninstalling"; program: Program };

/** "Desktop, Documents, and Pictures" */
function listOf(names: string[]): string {
  if (names.length <= 1) return names.join("");
  if (names.length === 2) return `${names[0]} and ${names[1]}`;
  return `${names.slice(0, -1).join(", ")}, and ${names[names.length - 1]}`;
}

/** The OneDrive app itself, which goes through the same uninstall and leftover cleanup as the Apps page. */
export function OneDriveApp() {
  const { toast } = useApp();
  const { revision, afterChanges } = useDebloat();
  const [status, setStatus] = useState<OneDriveStatus | null>(null);
  const [step, setStep] = useState<Step>({ kind: "idle" });

  const load = () => {
    api
      .oneDriveStatus()
      .then(setStatus)
      .catch(() => setStatus({ programId: null, signedIn: false, backedUp: [] }));
  };
  useEffect(load, [revision]);

  const start = async () => {
    if (!status?.programId) return;
    setStep({ kind: "finding" });
    try {
      const program = (await api.listPrograms()).find((p) => p.id === status.programId);
      if (!program) {
        toast("OneDrive isn't installed anymore", { tone: "neutral" });
        setStep({ kind: "idle" });
        load();
        return;
      }
      setStep(status.signedIn ? { kind: "warning", program } : { kind: "uninstalling", program });
    } catch (e) {
      toast("Couldn't find OneDrive's uninstaller", { detail: errorMessage(e), tone: "danger" });
      setStep({ kind: "idle" });
    }
  };

  const installed = !!status?.programId;
  return (
    <li className="flex items-center gap-4 border-b border-line/60 px-4 py-3 last:border-b-0">
      <div className="min-w-0 flex-1">
        <div className="text-[13.5px] text-ink">OneDrive app</div>
        <div className="mt-0.5 text-[12.5px] text-ink-3">
          {!status
            ? "Checking whether OneDrive is installed…"
            : installed
              ? "Uninstall OneDrive and clean up what it leaves behind. Files already on this PC stay in your OneDrive folder, and everything stays online."
              : "OneDrive isn't installed. Keep OneDrive from running, below, stops a Windows update from setting it up again."}
        </div>
      </div>
      {!status ? (
        <Spinner className="size-3.5" />
      ) : installed ? (
        <Button size="sm" busy={step.kind === "finding"} onClick={start}>
          Uninstall
        </Button>
      ) : (
        <Badge tone="good" icon={<Check />}>
          Not installed
        </Badge>
      )}

      {step.kind === "warning" && status && (
        <Dialog
          title={status.backedUp.length ? "OneDrive is backing up your folders" : "OneDrive is syncing your files"}
          icon={<TriangleAlert className="text-warn" />}
          onClose={() => setStep({ kind: "idle" })}
          footer={
            <>
              <Button variant="ghost" onClick={() => setStep({ kind: "idle" })}>
                Cancel
              </Button>
              <Button variant="primary" onClick={() => setStep({ kind: "uninstalling", program: step.program })} data-autofocus>
                Continue
              </Button>
            </>
          }
        >
          {status.backedUp.length > 0 && (
            <p className="mb-2">
              Your {listOf(status.backedUp)} {status.backedUp.length === 1 ? "is" : "are"} inside your OneDrive folder, which is how OneDrive
              backs {status.backedUp.length === 1 ? "it" : "them"} up. {status.backedUp.length === 1 ? "It stays" : "They stay"} there after
              OneDrive is gone.
            </p>
          )}
          <p>
            Files that are only online won't open on this PC afterwards, though they stay safe at onedrive.com. To keep a copy of everything
            here, right-click each OneDrive folder in File Explorer and choose <span className="text-ink">Always keep on this device</span>{" "}
            first, and wait for it to finish.
          </p>
        </Dialog>
      )}

      {step.kind === "uninstalling" && (
        <UninstallDialog
          program={step.program}
          size={step.program.estimatedSize}
          onClose={(changed) => {
            setStep({ kind: "idle" });
            if (changed) afterChanges({ explorer: true });
            load();
          }}
        />
      )}
    </li>
  );
}
