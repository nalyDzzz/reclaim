import { useCallback, useEffect, useMemo, useState } from "react";
import { CircleDashed, Lock, SearchX } from "lucide-react";
import { api, errorMessage, type Tweak, type WindowsFeature } from "../../lib/api";
import { plural } from "../../lib/format";
import { useApp } from "../../state/app";
import { useDebloat } from "../../state/debloat";
import { Badge, Button, cx, EmptyState, SearchField, Spinner, Switch } from "../../components/ui";
import { relaunchAsAdmin } from "./admin";
import { OneDriveApp } from "./OneDriveApp";
import { GroupHeading, matches } from "./SettingsGroup";
import { WindowsFeatures } from "./WindowsFeatures";

const TWEAK_GROUPS: { id: Tweak["category"]; label: string; note?: string }[] = [
  { id: "privacy", label: "Privacy" },
  { id: "start", label: "Ads, suggestions, and search" },
  { id: "ai", label: "Copilot and AI" },
  {
    id: "edge",
    label: "Microsoft Edge",
    note: "Edge applies these as policies, so it says it's “managed by your organization” while any of them are on.",
  },
  { id: "onedrive", label: "OneDrive" },
  { id: "updates", label: "Windows Update" },
  { id: "taskbar", label: "Start and taskbar" },
  { id: "explorer", label: "File Explorer" },
  { id: "multitasking", label: "Multitasking" },
  { id: "appearance", label: "Appearance" },
  { id: "gaming", label: "Gaming" },
  { id: "system", label: "System" },
];

export function WindowsSettings() {
  const { system, toast } = useApp();
  const { revision, settleTweak, setNeedsExplorerRestart, setNeedsSignIn } = useDebloat();
  const elevated = system?.elevated ?? false;
  const [tweaks, setTweaks] = useState<Tweak[] | null>(null);
  const [pending, setPending] = useState<Set<string>>(new Set());
  const [features, setFeatures] = useState<WindowsFeature[] | null>(null);
  const [query, setQuery] = useState("");

  const load = useCallback(() => {
    api
      .listTweaks()
      .then(setTweaks)
      .catch(() => setTweaks([]));
  }, []);

  useEffect(load, [load, revision]);

  useEffect(() => {
    api
      .listFeatures()
      .then(setFeatures)
      .catch(() => setFeatures([]));
  }, [revision]);

  const toggle = async (t: Tweak, on: boolean) => {
    setPending((s) => new Set(s).add(t.id));
    try {
      await api.setTweak(t.id, on);
      setTweaks((list) => list?.map((x) => (x.id === t.id ? { ...x, applied: on, partly: false } : x)) ?? null);
      settleTweak(t.id);
      if (t.restartExplorer) setNeedsExplorerRestart(true);
      if (t.signOut) setNeedsSignIn(true);
      // A few settings are choices for the same thing, like how search shows on the taskbar.
      load();
    } catch (e) {
      toast(`Couldn't change “${t.name}”`, { detail: errorMessage(e), tone: "danger" });
    } finally {
      setPending((s) => {
        const next = new Set(s);
        next.delete(t.id);
        return next;
      });
    }
  };

  const shown = useMemo(() => tweaks?.filter((t) => matches(query, t.name, t.description)) ?? [], [tweaks, query]);
  const shownFeatures = useMemo(() => features?.filter((f) => matches(query, f.name, f.description)) ?? null, [features, query]);
  const oneDriveMatches = matches(query, "onedrive uninstall remove app");
  const blocked = tweaks?.filter((t) => t.blocked).length ?? 0;
  const searching = query.trim() !== "";

  if (!tweaks) {
    return (
      <div className="flex flex-1 items-center justify-center">
        <Spinner />
      </div>
    );
  }

  return (
    <div className="flex min-h-0 flex-1 flex-col">
      <div className="flex items-center gap-3 px-7 pb-4">
        <SearchField value={query} onChange={setQuery} placeholder={`Search ${tweaks.length} settings`} className="w-72" />
        {blocked > 0 && !elevated && (
          <div className="ml-auto flex items-center gap-2.5 text-[12.5px] text-ink-2">
            <Lock className="size-3.5 text-warn" />
            {plural(blocked, "setting")} {blocked === 1 ? "needs" : "need"} administrator rights
            <Button size="sm" onClick={() => relaunchAsAdmin(toast)}>
              Restart as administrator
            </Button>
          </div>
        )}
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-7 pb-8">
        {TWEAK_GROUPS.map((g) => {
          const group = shown.filter((t) => t.category === g.id);
          const oneDrive = g.id === "onedrive" && oneDriveMatches;
          // Older versions of Windows don't have every setting.
          if (group.length === 0 && !oneDrive) return null;
          return (
            <section key={g.id} className="mb-5">
              <GroupHeading label={g.label} note={g.note} />
              <ul className="overflow-hidden rounded-lg border border-line">
                {oneDrive && <OneDriveApp />}
                {group.map((t) => (
                  <li
                    key={t.id}
                    className={cx("flex items-center gap-4 border-b border-line/60 px-4 py-3 last:border-b-0", t.blocked && "opacity-70")}
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2">
                        <span className="text-[13.5px] text-ink">{t.name}</span>
                        {t.partly && <Badge icon={<CircleDashed />}>Partly on</Badge>}
                        {t.blocked && (
                          <Badge tone="warn" icon={<Lock />}>
                            Needs administrator
                          </Badge>
                        )}
                      </div>
                      <div className="mt-0.5 text-[12.5px] text-ink-3">
                        {t.description}
                        {t.partly && (
                          <span className="text-ink-2"> Part of this is already set, maybe from Windows' own settings. Turn it on for the rest.</span>
                        )}
                      </div>
                    </div>
                    {pending.has(t.id) && <Spinner className="size-3.5" />}
                    <Switch
                      label={t.name}
                      checked={t.applied}
                      disabled={t.blocked || pending.has(t.id)}
                      onChange={(on) => toggle(t, on)}
                    />
                  </li>
                ))}
              </ul>
            </section>
          );
        })}

        <WindowsFeatures
          features={shownFeatures}
          onChanged={(id, enabled) => setFeatures((list) => list?.map((f) => (f.id === id ? { ...f, enabled } : f)) ?? null)}
        />

        {searching && shown.length === 0 && !oneDriveMatches && shownFeatures?.length === 0 && (
          <EmptyState icon={<SearchX />} title="No settings match">
            Try another word, like “ads”, “Copilot”, or “taskbar”.
          </EmptyState>
        )}

        <p className="px-3 text-[12px] text-ink-3">
          Each switch only changes its own setting. Turning it off restores the Windows default. Reclaim checks on each start whether Windows
          has turned ads, suggestions, tracking, or AI back on.
        </p>
      </div>
    </div>
  );
}
