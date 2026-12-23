import Constants from "expo-constants";
import { floraClientHeader } from "@/lib/client_version_header";
import {
  notifyIfSessionRevoked,
  refreshSession,
  supersedeSessionRefresh,
} from "@flora/client-core/api";
import { apiLogout } from "@flora/client-core/auth";
import type { MeResponse } from "@flora/client-core/contracts";
import { sharedPresenceStore } from "@flora/client-core/presence";
import { create } from "zustand";
import { clearSecurePushMaterial } from "flora-secure-push";
import { mobileFscpKeyStorage } from "@/lib/fscp/storage";
import { clearAllV2AccountPasswords } from "@/lib/fscp/v2_account_password_store";
import { clearV2IdentityWarnings } from "@/lib/fscp/v2_identity_warnings";
import { clearV2OwnPlaintexts } from "@/lib/fscp/v2_own_plaintext";
import { clearV2SafetyStates } from "@/lib/fscp/v2_safety_state_storage";
import { getQueryClientRef } from "@/lib/query_client_ref";
import { clearChatPickPending } from "@/lib/chat_pick_pending";
import { forgetChatSurface } from "@/lib/chat_surface_record";
import { mobileSessionStore, resolveApiBaseUrl } from "@/lib/session";
import {
  createSessionController,
  type SessionControllerStatus,
} from "@/lib/session_controller";
import { useFscpStore } from "@/stores/fscp_store";
import { resetBirthTracking } from "@/lib/message_birth_registry";
import { clearAllPendingOutgoing } from "@/lib/message_thread_outgoing";
import { clearMessageTextMeasures } from "@/lib/message_text_measure_cache";
import { wipeChatDiskCache } from "@/stores/chat_disk_cache";
import { wipeDecryptWarmDisk } from "@/stores/decrypt_warm_disk_cache";
import { messagePreviewCache } from "@/stores/message_preview_cache";
import { messageThreadCache } from "@/stores/message_thread_cache";
import { wipeTextMeasureDisk } from "@/stores/text_measure_disk_cache";

type SessionState = {
  status: SessionControllerStatus;
  me: MeResponse | null;
  isAuthenticated: boolean;
  pendingProfileSetup: boolean;
  bootstrap: () => Promise<void>;
  beginLogin: () => void;
  activateLogin: () => Promise<void>;
  reconcileSession: () => Promise<void>;
  resumeSession: () => Promise<void>;
  setMe: (me: MeResponse | null) => void;
  logout: (clearKeys?: boolean) => Promise<void>;
};

const mobileSessionController = createSessionController({
  sessionStore: mobileSessionStore,
  async refreshSession() {
    const outcome = await refreshSession();
    if (outcome === "invalid") await notifyIfSessionRevoked();
    return outcome;
  },
  supersedeRefresh: supersedeSessionRefresh,
  fetchImpl: ((input, init) => fetch(input, init)) as typeof fetch,
  apiBaseUrl: resolveApiBaseUrl(),
  clientHeader: floraClientHeader(process.env.EXPO_OS, Constants.expoConfig?.version),
  clock: { now: () => Date.now() },
});

export const useSessionStore = create<SessionState>(() => ({
  status: "bootstrapping",
  me: null,
  isAuthenticated: false,
  pendingProfileSetup: false,
  async bootstrap() {
    await mobileSessionController.bootstrap();
  },
  beginLogin() {
    mobileSessionController.beginLogin();
  },
  async activateLogin() {
    await mobileSessionController.onLogin();
  },
  async reconcileSession() {
    await mobileSessionController.reconcile();
  },
  async resumeSession() {
    await mobileSessionController.reconcile();
  },
  setMe(me) {
    if (me) {
      mobileSessionController.acceptAuthenticated(me);
      return;
    }
    mobileSessionController.onUnauthorized();
  },
  async logout(clearKeys = false) {
    const previous = mobileSessionController.getState();
    const me = previous.me;
    mobileSessionController.onLogout();
    clearSecurePushMaterial();
    try {
      await apiLogout();
    } catch {
      /* ignore */
    }
    try {
      await mobileSessionStore.clearSession(clearKeys);
    } catch (error) {
      mobileSessionController.reportStorageUnavailable(error, {
        me,
        pendingProfileSetup: previous.pendingProfileSetup,
      });
      throw error;
    }
    if (clearKeys && me?.userUuid) {
      await mobileFscpKeyStorage
        .clearProfile(me.userUuid.toLowerCase())
        .catch(() => undefined);
    }
    useFscpStore.getState().clearRuntimeState();
  },
}));

mobileSessionController.subscribe((next) => {
  const isAuthenticated =
    next.status === "authenticated" ||
    next.status === "degraded" ||
    (next.status === "storageUnavailable" && next.me !== null);
  useSessionStore.setState({
    status: next.status,
    me: next.me,
    isAuthenticated,
    pendingProfileSetup: next.pendingProfileSetup,
  });
  if (next.status === "anonymous") {
    clearSecurePushMaterial();
    clearAllV2AccountPasswords();
    useFscpStore.getState().clearRuntimeState();
    getQueryClientRef()?.clear();
    messagePreviewCache.clear();
    messageThreadCache.clear();
    // Own-send plaintexts are message text: they must not survive the account.
    clearV2OwnPlaintexts();
    void import("@/lib/fscp/v2_history_backup")
      .then((mod) => mod.forgetV2HistoryBackupSession())
      .catch(() => undefined);
    void import("@/lib/fscp/v2_history_backup_key_store")
      .then((mod) => mod.clearAllV2HistoryBackupKeys())
      .catch(() => undefined);
    // Identity warnings name the previous peers: the next account must not see them.
    clearV2IdentityWarnings();
    // Safety-state records name the owner and conversation: the next account must not see them.
    clearV2SafetyStates();
    wipeChatDiskCache();
    wipeDecryptWarmDisk();
    // Замеры пузырей — это тексты сообщений: ни в памяти, ни на диске они не
    // должны переживать выход из аккаунта.
    clearMessageTextMeasures();
    wipeTextMeasureDisk();
    clearAllPendingOutgoing();
    resetBirthTracking();
    sharedPresenceStore.clear();
    // Запись поверхности и метка пикера — чужие маршруты и uuid: на новом
    // аккаунте они не должны восстанавливаться.
    forgetChatSurface();
    clearChatPickPending();
  }
});

export function handleSessionUnauthorized(): void {
  mobileSessionController.onUnauthorized();
}

export function getMobileSessionController() {
  return mobileSessionController;
}
