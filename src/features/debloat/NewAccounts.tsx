import { useCallback, useEffect, useState } from "react";
import { Check, Lock, UserPlus } from "lucide-react";
import { api, errorMessage, type NewAccountTweak } from "../../lib/api";
import { plural } from "../../lib/format";
import { useApp } from "../../state/app";
import { useDebloat } from "../../state/debloat";
import { Dialog } from "../../components/Dialog";
import { Button, Spinner } from "../../components/ui";
import { relaunchAsAdmin } from "./admin";

type Confirm = { kind: "copy"; items: NewAccountTweak[] } | { kind: "reset"; items: NewAccountTweak[] };

/** Gives accounts made later the per-user settings this account has. */
export function NewAccounts() {
  const { system, toast } = useApp();
  const { revision } = useDebloat();
  const elevated = system?.elevated ?? false;
  const [items, setItems] = useState<NewAccountTweak[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [confirm, setConfirm] = useState<Confirm | null>(null);
  const [busy, setBusy] = useState(false);

  const load = useCallback(() => {
    if (!elevated) return;
    api
      .newAccountTweaks()
      .then((list) => {
        setItems(list);
        setError(null);
      })
      .catch((e) => setError(errorMessage(e)));
  }, [elevated]);

  useEffect(load, [load, revision]);

  const toCopy = items?.filter((t) => t.mine && !t.forNew) ?? [];
  const copied = items?.filter((t) => t.forNew) ?? [];

  const run = async (c: Confirm) => {
    setBusy(true);
    try {
      await api.setNewAccountTweaks(
        c.items.map((t) => t.id),
        c.kind === "copy",
      );
      toast(
        c.kind === "copy"
          ? `New accounts get ${plural(c.items.length, "setting")}`
          : `New accounts are back to Windows' defaults for ${plural(c.items.length, "setting")}`,
        { tone: "good" },
      );
      setConfirm(null);
      load();
    } catch (e) {
      toast("Couldn't change new accounts' settings", { detail: errorMessage(e), tone: "danger" });
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="mt-8">
      <h2 className="mb-1 text-[12px] font-semibold tracking-[0.1em] text-ink-3 uppercase">New accounts on this PC</h2>
      <p className="max-w-2xl text-[12.5px] text-ink-2">
        Most settings only change your own account. Give accounts made later the same ones, so a family member's or a new work account
        starts out without the ads and clutter. Settings for the whole PC already cover every account.
      </p>

      {!elevated ? (
        <div className="mt-3 flex items-center gap-3">
          <span className="flex items-center gap-2 text-[12.5px] text-ink-3">
            <Lock className="size-3.5 text-warn" /> Needs administrator rights
          </span>
          <Button size="sm" onClick={() => relaunchAsAdmin(toast)}>
            Restart as administrator
          </Button>
        </div>
      ) : error ? (
        <p className="mt-3 text-[12.5px] text-danger">{error}</p>
      ) : !items ? (
        <Spinner className="mt-3 size-3.5" />
      ) : (
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <Button
            icon={<UserPlus className="size-3.5" />}
            disabled={toCopy.length === 0}
            onClick={() => setConfirm({ kind: "copy", items: toCopy })}
          >
            {toCopy.length ? `Give new accounts ${plural(toCopy.length, "setting")}` : "Give new accounts your settings"}
          </Button>
          {copied.length > 0 && (
            <Button variant="ghost" onClick={() => setConfirm({ kind: "reset", items: copied })}>
              Reset new accounts
            </Button>
          )}
          {toCopy.length === 0 && (
            <span className="flex items-center gap-1.5 text-[12px] text-good">
              <Check className="size-3.5" />
              {copied.length ? "New accounts already get your settings" : "Turn on some settings first"}
            </span>
          )}
        </div>
      )}

      {confirm && (
        <Dialog
          title={confirm.kind === "copy" ? "Give new accounts these settings?" : "Reset new accounts to Windows' defaults?"}
          onClose={busy ? undefined : () => setConfirm(null)}
          width={520}
          footer={
            <>
              <Button variant="ghost" disabled={busy} onClick={() => setConfirm(null)}>
                Cancel
              </Button>
              <Button variant="primary" busy={busy} onClick={() => run(confirm)} data-autofocus>
                {confirm.kind === "copy" ? `Give ${plural(confirm.items.length, "setting")}` : "Reset"}
              </Button>
            </>
          }
        >
          <p>
            {confirm.kind === "copy"
              ? "Accounts made on this PC from now on start with these turned on. Existing accounts don't change."
              : "Accounts made on this PC from now on start with Windows' own settings for these. Existing accounts don't change."}
          </p>
          <ul className="mt-3 flex flex-col gap-1">
            {confirm.items.map((t) => (
              <li key={t.id} className="flex items-center gap-2 text-ink">
                <Check className="size-3.5 shrink-0 text-uv-300" />
                {t.name}
              </li>
            ))}
          </ul>
        </Dialog>
      )}
    </section>
  );
}
