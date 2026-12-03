import { useState } from "react";
import { Lock, RotateCcw } from "lucide-react";
import { api, errorMessage, type WindowsFeature } from "../../lib/api";
import { useApp } from "../../state/app";
import { Badge, cx, Spinner, Switch } from "../../components/ui";
import { GroupHeading } from "./SettingsGroup";

/** Optional parts of Windows, like WSL, that Windows turns on or off with DISM. */
export function WindowsFeatures({
  features,
  onChanged,
}: {
  /** Already filtered by the search; null while loading. */
  features: WindowsFeature[] | null;
  onChanged: (id: string, enabled: boolean) => void;
}) {
  const { system, toast } = useApp();
  const elevated = system?.elevated ?? false;
  const [pending, setPending] = useState<string | null>(null);
  // Changes waiting for a restart. Windows may report the old state until then.
  const [restart, setRestart] = useState<Map<string, boolean>>(new Map());

  if (features === null) {
    return (
      <section className="mb-5">
        <GroupHeading label="Windows features" />
        <div className="flex items-center gap-2.5 rounded-lg border border-line px-4 py-3 text-[12.5px] text-ink-3">
          <Spinner className="size-3.5" /> Checking which features are on…
        </div>
      </section>
    );
  }
  if (features.length === 0) return null;

  const toggle = async (f: WindowsFeature, on: boolean) => {
    setPending(f.id);
    try {
      const change = await api.setFeature(f.id, on);
      onChanged(f.id, on);
      setRestart((m) => {
        const next = new Map(m);
        if (change.restartNeeded) next.set(f.id, on);
        else next.delete(f.id);
        return next;
      });
      toast(`${f.name} is ${on ? "on" : "off"}`, {
        detail: change.restartNeeded ? "Restart your PC to finish." : undefined,
        tone: "good",
      });
    } catch (e) {
      toast(`Couldn't turn ${on ? "on" : "off"} ${f.name}`, { detail: errorMessage(e), tone: "danger" });
    } finally {
      setPending(null);
    }
  };

  return (
    <section className="mb-5">
      <GroupHeading
        label="Windows features"
        note="Turning these on or off can take a few minutes, and Windows finishes the change when you restart."
      />
      <ul className="overflow-hidden rounded-lg border border-line">
        {features.map((f) => {
          const waiting = restart.get(f.id);
          const checked = waiting ?? f.enabled;
          const busy = pending === f.id;
          return (
            <li key={f.id} className={cx("flex items-center gap-4 border-b border-line/60 px-4 py-3 last:border-b-0", !elevated && "opacity-70")}>
              <div className="min-w-0 flex-1">
                <div className="flex items-center gap-2">
                  <span className="text-[13.5px] text-ink">{f.name}</span>
                  {!elevated && (
                    <Badge tone="warn" icon={<Lock />}>
                      Needs administrator
                    </Badge>
                  )}
                  {waiting !== undefined && (
                    <Badge tone="uv" icon={<RotateCcw />}>
                      Restart to finish
                    </Badge>
                  )}
                </div>
                <div className="mt-0.5 text-[12.5px] text-ink-3">{f.description}</div>
              </div>
              {busy && (
                <span className="flex items-center gap-2 text-[12px] text-ink-3">
                  <Spinner className="size-3.5" /> {checked ? "Turning off…" : "Turning on…"}
                </span>
              )}
              <Switch
                label={f.name}
                checked={checked}
                disabled={!elevated || pending !== null}
                onChange={(on) => toggle(f, on)}
              />
            </li>
          );
        })}
      </ul>
    </section>
  );
}
