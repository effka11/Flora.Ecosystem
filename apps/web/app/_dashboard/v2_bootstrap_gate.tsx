"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { usePathname } from "next/navigation";
import { useCurrentUser } from "@/app/_dashboard/current_user_context";
import { subscribeV2BootstrapGate } from "@/lib/chat_fscp/v2_bootstrap_trigger";
import {
  provisionV2DeviceForOwner,
  subscribeV2ProvisioningEvents,
  type V2WebProvisioningOutcome,
} from "@/lib/fscp/v2_device_provisioning";
import type { V2BootstrapGateAction } from "@/lib/fscp/v2_bootstrap_gate";
import { V2BootstrapModal } from "./v2_bootstrap_modal";
import { v2ProvisioningFailureMessage } from "./v2_bootstrap_copy";

type OpenGate = {
  action: Exclude<V2BootstrapGateAction, "none">;
  ownerUserUuid: string;
  requiresStepUp?: boolean;
  passwordPurpose?: "restore" | "bootstrap";
  allowRecovery?: boolean;
  errorMessage?: string;
};

const AWAITING_POLL_MS = 5_000;

function isMessagesPath(pathname: string): boolean {
  return pathname === "/messages" || pathname.startsWith("/messages/");
}

function gateFromOutcome(
  outcome: V2WebProvisioningOutcome,
  ownerUserUuid: string,
): OpenGate | null {
  switch (outcome.kind) {
    case "active":
      return null;
    case "pending":
      return outcome.consent === "needs-step-up"
        ? { action: "enroll-step-up", ownerUserUuid }
        : { action: "awaiting-device", ownerUserUuid };
    case "bootstrap-required":
      return {
        action: "bootstrap-step-up",
        ownerUserUuid,
        requiresStepUp: outcome.requiresStepUp,
      };
    case "password-required":
      return {
        action: "provision-password",
        ownerUserUuid,
        passwordPurpose: outcome.purpose,
      };
    case "recovery-required":
      return { action: "recovery-required", ownerUserUuid };
    case "wait":
      return { action: "wait", ownerUserUuid };
    case "frozen":
      return { action: "frozen", ownerUserUuid };
    case "failed":
      return {
        action: "provisioning-error",
        ownerUserUuid,
        allowRecovery:
          outcome.stage === "material" &&
          (outcome.code === "rekey-required" ||
            outcome.code === "revoked" ||
            outcome.code === "active-local-missing" ||
            outcome.code === "pending-material-mismatch"),
        errorMessage: v2ProvisioningFailureMessage(outcome.stage, outcome.code),
      };
    case "unsupported":
      return null;
  }
}

/**
 * Mount point of the FCS-2 v2 bootstrap gate with automatic web provisioning.
 *
 * The automatic runtime owns the first-epoch bootstrap (new accounts), pending-device enrollment
 * with D2D recovery (existing epoch) and readiness probes. This component only renders the
 * fallback dialog when the runtime needs user action (legacy-active data-loss confirmation,
 * step-up password, account recovery), waits for another device, or reports a failure.
 */
export function V2BootstrapGate() {
  const pathname = usePathname();
  const { me, fscpUnlockOpen, closeFscpUnlock } = useCurrentUser();
  const ownerUserUuid = me?.userUuid ?? null;
  const active = isMessagesPath(pathname);

  const [gate, setGate] = useState<OpenGate | null>(null);
  const gateRef = useRef<OpenGate | null>(null);
  const mountedRef = useRef(true);
  const requestSeqRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const setGateState = useCallback((next: OpenGate | null) => {
    gateRef.current = next;
    setGate(next);
  }, []);

  const refresh = useCallback(
    async (showProgress: boolean) => {
      const owner = ownerUserUuid;
      const seq = (requestSeqRef.current += 1);
      if (!owner) return;
      if (
        gateRef.current?.action === "recovery-required" &&
        gateRef.current.ownerUserUuid === owner
      ) {
        return;
      }
      if (showProgress) {
        setGateState({ action: "provisioning", ownerUserUuid: owner });
      }
      try {
        const outcome = await provisionV2DeviceForOwner(owner);
        if (!mountedRef.current || seq !== requestSeqRef.current) return;
        if (
          outcome.kind === "failed" &&
          (outcome.stage === "state" ||
            outcome.stage === "epoch" ||
            outcome.stage === "bundle" ||
            outcome.stage === "unexpected")
        ) {
          // Early read/network failures fail open: never block a chat that may still have
          // working local material. An already shown waiting gate stays until the next poll.
          if (gateRef.current?.action === "provisioning") setGateState(null);
          return;
        }
        const hadGate = gateRef.current !== null;
        const next = gateFromOutcome(outcome, owner);
        if (next === null && hadGate && outcome.kind === "active") {
          setGateState(null);
          window.location.reload();
          return;
        }
        setGateState(next);
        // The v2 bootstrap owns message encryption on an fcs2 server: the legacy v1 password
        // modal (needs_restore/backup_not_found) must neither hide nor preempt it.
        if (next !== null && fscpUnlockOpen) closeFscpUnlock();
      } catch {
        // Fail open: a thrown read must never block the chat.
        if (!mountedRef.current || seq !== requestSeqRef.current) return;
        setGateState(null);
      }
    },
    [closeFscpUnlock, fscpUnlockOpen, ownerUserUuid, setGateState],
  );

  useEffect(() => {
    if (!active || !ownerUserUuid) {
      requestSeqRef.current += 1;
      setGateState(null);
      return;
    }
    void refresh(false);
    const offTrigger = subscribeV2BootstrapGate(() => {
      void refresh(false);
    });
    const offProvisioning = subscribeV2ProvisioningEvents(ownerUserUuid, () => {
      void refresh(false);
    });
    return () => {
      offTrigger();
      offProvisioning();
    };
  }, [active, ownerUserUuid, refresh, setGateState]);

  const recoveryRequested = gate?.action === "recovery-required";

  useEffect(() => {
    if (!active || !ownerUserUuid || gate === null || recoveryRequested) return;
    if (gate.action !== "awaiting-device" && gate.action !== "provisioning") return;
    const timer = window.setInterval(() => {
      void refresh(false);
    }, AWAITING_POLL_MS);
    return () => window.clearInterval(timer);
  }, [active, gate, ownerUserUuid, recoveryRequested, refresh]);

  const close = useCallback(() => {
    setGateState(null);
  }, [setGateState]);

  const openRecovery = useCallback(() => {
    if (!ownerUserUuid) return;
    requestSeqRef.current += 1;
    setGateState({ action: "recovery-required", ownerUserUuid });
  }, [ownerUserUuid, setGateState]);

  const complete = useCallback(() => {
    // The new epoch supersedes the previous material of this tab; only a reload sees the new state.
    window.location.reload();
  }, []);

  const retry = useCallback(() => {
    void refresh(true);
  }, [refresh]);

  if (!gate || !active || gate.ownerUserUuid !== ownerUserUuid) return null;

  const canRecover =
    !recoveryRequested &&
    (gate.allowRecovery ??
      (gate.action === "enroll-step-up" || gate.action === "awaiting-device"));

  return (
    <V2BootstrapModal
      open
      action={gate.action}
      ownerUserUuid={gate.ownerUserUuid}
      requiresStepUp={gate.requiresStepUp}
      passwordPurpose={gate.passwordPurpose}
      errorMessage={gate.errorMessage}
      onClose={close}
      onCompleted={complete}
      onRetry={retry}
      onRecover={canRecover ? openRecovery : undefined}
    />
  );
}
