import { useCallback, useEffect, useRef, useState } from "react";
import {
  drainV2IdentityWarnings,
  type FscpV2IdentityWarning,
} from "@/lib/fscp/v2_facade";
import { subscribeV2IdentityWarnings } from "@/lib/fscp/v2_identity_warning_events";
import { identityWarningKey, mergeIdentityWarnings } from "./messages_identity_warnings";

type IdentityWarningsState = Readonly<{
  owner: string;
  warnings: readonly FscpV2IdentityWarning[];
}>;

type V2IdentityWarningsResult = Readonly<{
  warnings: readonly FscpV2IdentityWarning[];
  dismiss: (warning: FscpV2IdentityWarning) => void;
}>;

const EMPTY_STATE: IdentityWarningsState = { owner: "", warnings: [] };

/**
 * Identity warnings of the signed-in owner, live and drain-seeded.
 *
 * On mount and owner change the hook drains the facade queue first, so notices recorded before
 * the subscription are not lost, then follows the process-local event stream. The state carries
 * its owner, so a switched chat never renders the previous account list. The last list also lives
 * in a ref to survive the dev StrictMode setup/cleanup/setup cycle that clears the state.
 */
export function useV2IdentityWarnings(
  ownerUserUuid: string | null | undefined,
): V2IdentityWarningsResult {
  const owner = (ownerUserUuid ?? "").trim().toLowerCase();
  const [state, setState] = useState<IdentityWarningsState>(EMPTY_STATE);
  const lastWarningsRef = useRef<readonly FscpV2IdentityWarning[]>([]);
  const ownerRef = useRef<string | null>(null);

  useEffect(() => {
    if (!owner) {
      ownerRef.current = null;
      lastWarningsRef.current = [];
      return undefined;
    }

    const sameOwner = ownerRef.current === owner;
    ownerRef.current = owner;
    const next = mergeIdentityWarnings(
      sameOwner ? lastWarningsRef.current : [],
      drainV2IdentityWarnings(owner),
    );
    lastWarningsRef.current = next;
    setState({ owner, warnings: next });

    const unsubscribe = subscribeV2IdentityWarnings(owner, (warning) => {
      setState((current) => {
        const merged = mergeIdentityWarnings(
          current.owner === owner ? current.warnings : [],
          [warning],
        );
        lastWarningsRef.current = merged;
        return { owner, warnings: merged };
      });
    });

    return () => {
      unsubscribe();
      setState(EMPTY_STATE);
    };
  }, [owner]);

  const dismiss = useCallback((warning: FscpV2IdentityWarning) => {
    const key = identityWarningKey(warning);
    setState((current) => {
      const next = current.warnings.filter((entry) => identityWarningKey(entry) !== key);
      lastWarningsRef.current = next;
      return { owner: current.owner, warnings: next };
    });
  }, []);

  const warnings = owner && state.owner === owner ? state.warnings : [];
  return { warnings, dismiss };
}
