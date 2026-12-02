import { requireOptionalNativeModule } from "expo-modules-core";

export type SecurePushCapability = {
  installationUuid: string;
  securePreviewVersion: 1;
  previewKeyId: string;
  previewPublicKeyBase64Url: string;
};

type FloraSecurePushNative = {
  ensureCapability(ownerUserUuid: string): SecurePushCapability;
  setPreviewsEnabled(enabled: boolean): void;
  arePreviewsEnabled(): boolean;
  setActiveConversation(conversationUuid: string | null): void;
  setAppForeground(foreground: boolean): void;
  cancelConversationNotification(conversationUuid: string): void;
  getPushToken(): string | null;
  clearPushToken(): void;
  clear(): void;
};

const native = requireOptionalNativeModule<FloraSecurePushNative>("FloraSecurePush");

export function ensureSecurePushCapability(
  ownerUserUuid: string,
): SecurePushCapability | null {
  if (!native) return null;
  return native.ensureCapability(ownerUserUuid);
}

export function setSecurePushPreviewsEnabled(enabled: boolean): void {
  native?.setPreviewsEnabled(enabled);
}

export function areSecurePushPreviewsEnabled(): boolean {
  return native?.arePreviewsEnabled() ?? true;
}

export function setSecurePushActiveConversation(conversationUuid: string | null): void {
  native?.setActiveConversation(conversationUuid);
}

export function setSecurePushAppForeground(foreground: boolean): void {
  native?.setAppForeground(foreground);
}

export function cancelSecurePushConversationNotification(conversationUuid: string): void {
  native?.cancelConversationNotification(conversationUuid);
}

export function clearSecurePushMaterial(): void {
  native?.clear();
}

/**
 * FCM token cached by the Android `onNewToken` handler. Returns `null` when the
 * module is absent (iOS, old dev client) or the native side has no token yet.
 */
export function getSecurePushToken(): string | null {
  if (!native) return null;
  try {
    const token = native.getPushToken();
    return typeof token === "string" ? token : null;
  } catch {
    return null;
  }
}

export function clearSecurePushToken(): void {
  if (!native) return;
  try {
    native.clearPushToken();
  } catch {
    // Same optional-module contract as the read path: nothing to clear.
  }
}
