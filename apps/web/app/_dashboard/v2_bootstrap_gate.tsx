"use client";

import { useCallback, useEffect, useRef, useState } from "react";
import { usePathname } from "next/navigation";
import { useCurrentUser } from "@/app/_dashboard/current_user_context";
import { subscribeV2BootstrapGate } from "@/lib/chat_fscp/v2_bootstrap_trigger";
import { msgGetE2EState } from "@/lib/messaging_api";
import {
  decideV2BootstrapGate,
  probeLocalV2Material,
  type V2BootstrapGateAction,
  type V2BootstrapGateState,
} from "@/lib/fscp/v2_bootstrap_gate";
import { getV2Facade } from "@/lib/fscp/v2_facade";
import { V2BootstrapModal } from "./v2_bootstrap_modal";

type OpenGate = {
  action: Exclude<V2BootstrapGateAction, "none">;
  ownerUserUuid: string;
};

function isMessagesPath(pathname: string): boolean {
  return pathname === "/messages" || pathname.startsWith("/messages/");
}

/** Only these account states have to answer the local-material question. */
function needsMaterialProbe(state: V2BootstrapGateState): boolean {
  return state === "active" || state === "locked" || state === "active_new_epoch";
}

/**
 * Mount point of the FCS-2 v2 bootstrap gate (`FCS2-5a`, web slice 60b).
 *
 * The Messages shell activates the gate on entry and on every send-failure trigger, reads the
 * server account state, probes the local v2 material without mutating it, and mounts the
 * props-only dialog for the decided action. Any read or probe failure fails open (no modal).
 * A completed bootstrap reloads the page: the cutover is one-way.
 */
export function V2BootstrapGate() {
  const pathname = usePathname();
  const { me, fscpUnlockOpen, closeFscpUnlock } = useCurrentUser();
  const ownerUserUuid = me?.userUuid ?? null;
  const active = isMessagesPath(pathname);

  const [gate, setGate] = useState<OpenGate | null>(null);
  const mountedRef = useRef(true);
  const requestSeqRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const refresh = useCallback(async () => {
    const owner = ownerUserUuid;
    const seq = (requestSeqRef.current += 1);
    if (!owner) return;
    try {
      const serverState = await msgGetE2EState();
      const hasLocalMaterial = needsMaterialProbe(serverState.state)
        ? await probeLocalV2Material(owner, getV2Facade)
        : false;
      if (!mountedRef.current || seq !== requestSeqRef.current) return;
      const action = decideV2BootstrapGate(serverState.state, hasLocalMaterial);
      setGate(action === "none" ? null : { action, ownerUserUuid: owner });
      // The v2 bootstrap owns message encryption on an fcs2 server: the legacy v1 password
      // modal (needs_restore/backup_not_found) must neither hide nor preempt it.
      if (action !== "none" && fscpUnlockOpen) closeFscpUnlock();
    } catch {
      // Fail open: an unreadable state or material probe must never block the chat.
      if (!mountedRef.current || seq !== requestSeqRef.current) return;
      setGate(null);
    }
  }, [closeFscpUnlock, fscpUnlockOpen, ownerUserUuid]);

  useEffect(() => {
    if (!active || !ownerUserUuid) {
      // Invalidate an in-flight refresh that belongs to the previous route or owner.
      requestSeqRef.current += 1;
      setGate(null);
      return;
    }
    void refresh();
    return subscribeV2BootstrapGate(() => {
      void refresh();
    });
  }, [active, ownerUserUuid, refresh]);

  const close = useCallback(() => {
    setGate(null);
  }, []);

  const complete = useCallback(() => {
    // The new epoch supersedes the v1 material of this tab; only a reload sees the new state.
    window.location.reload();
  }, []);

  if (!gate || !active || gate.ownerUserUuid !== ownerUserUuid) return null;

  return (
    <V2BootstrapModal
      open
      action={gate.action}
      ownerUserUuid={gate.ownerUserUuid}
      onClose={close}
      onCompleted={complete}
    />
  );
}
