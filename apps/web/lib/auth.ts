import {
  authPublicFetchUrl,
  clearBrowserSessionCookie,
  ensureFreshAccessToken as ensureCoordinatedAccessToken,
  publicApiUrl,
  refreshSessionIfPossible as refreshCoordinatedSessionIfPossible,
  resolvePublicApiRoot,
  runWebAuthExclusive,
  supersedeWebSessionRefresh,
  syncStoredSessionTokens as syncCoordinatedSessionTokens,
  webApiFetch,
} from "@/lib/api_client";
import {
  ApiRequestError,
  authDelete,
  authDeleteWithBody,
  authGetJson,
  authPatchJson,
  authPostForm,
  authPostJson,
} from "@/lib/authorized_fetch";
import {
  SESSION_CLEARED_EVENT,
  STORAGE_ACCESS,
  STORAGE_EXPIRES,
  STORAGE_REFRESH,
  STORAGE_SESSION,
  webSessionStore,
} from "@/lib/session_store";
import { sharedPresenceStore } from "@flora/client-core/presence";
import type { generatedAuth } from "@flora/client-core/contracts";

export {
  ApiRequestError,
  authPublicFetchUrl,
  resolvePublicApiRoot,
  SESSION_CLEARED_EVENT,
  STORAGE_ACCESS,
  STORAGE_EXPIRES,
  STORAGE_REFRESH,
  STORAGE_SESSION,
};

/**
 * Parsed login/refresh/verification response. Derived from the generated wire contract but
 * tolerant to optional fields the server may omit (`tokenType`, `requiresProfileCompletion`);
 * parsing keeps the camelCase/PascalCase fallbacks below.
 */
export type LoginResponse = Omit<
  generatedAuth.LoginResponse,
  "tokenType" | "requiresProfileCompletion"
> & {
  tokenType?: string;
  requiresProfileCompletion?: boolean;
};

/** Wire body of POST /api/auth/login (generated contract). */
export type LoginRequest = generatedAuth.LoginRequest;

/** Server accepted the password but a TOTP (2FA) code is still required. No tokens yet. */
export type TwoFactorChallenge = generatedAuth.TwoFactorChallengeResponse;

export type LoginResult = LoginResponse | TwoFactorChallenge;

export function isTwoFactorChallenge(result: LoginResult): result is TwoFactorChallenge {
  return (result as TwoFactorChallenge).requiresTwoFactor === true;
}

export type RegisterInitResponse = {
  verificationToken: string;
  expiresAt: string;
  /** Только ASPNETCORE_ENVIRONMENT=Development — код не отправляется по SMTP. */
  devVerificationCode?: string;
};

export type UpdateProfilePayload = {
  displayName: string;
  username: string;
  /** Необязательно; до 150 символов на сервере. */
  status?: string;
  /** `yyyy-MM-dd` или пустая строка, чтобы сбросить. */
  birthDate?: string | null;
};

/** Ответ GET /api/auth/me (поля, которые использует веб; остальное может приходить с API). */
export type MeResponse = {
  userUuid: string;
  username: string;
  displayName: string;
  email?: string;
  phone?: string;
  status?: string;
  birthDate?: string;
  avatarUuid?: string;
  followersCount?: number;
  followingCount?: number;
  accountBlocked?: boolean;
  accountBlockedUntil?: string | null;
};

type ApiError = { error?: string; Error?: string; code?: string; Code?: string };

function readStr(obj: Record<string, unknown>, keys: string[]): string {
  for (const k of keys) {
    const v = obj[k];
    if (typeof v === "string") return v;
  }
  return "";
}

function readBool(obj: Record<string, unknown>, keys: string[]): boolean {
  for (const k of keys) {
    const v = obj[k];
    if (typeof v === "boolean") return v;
  }
  return false;
}

/** ASP.NET по умолчанию отдаёт camelCase, но при иной конфигурации возможны PascalCase — нормализуем. */
function parseLoginPayload(raw: unknown): LoginResponse {
  const o = raw as Record<string, unknown>;
  const accessToken = readStr(o, ["accessToken", "AccessToken"]);
  const refreshToken = readStr(o, ["refreshToken", "RefreshToken"]);
  let expiresAt = readStr(o, ["expiresAt", "ExpiresAt"]);
  if (!expiresAt) {
    const exp = o.expiresAtUtc ?? o.ExpiresAtUtc;
    if (typeof exp === "string") expiresAt = exp;
  }
  if (!accessToken || !refreshToken || !expiresAt) {
    throw new ApiRequestError(500, "Некорректный ответ сервера при входе (нет токенов).");
  }
  return {
    accessToken,
    refreshToken,
    expiresAt,
    tokenType: readStr(o, ["tokenType", "TokenType"]) || undefined,
    requiresProfileCompletion: readBool(o, ["requiresProfileCompletion", "RequiresProfileCompletion"]),
  };
}

function readNum(obj: Record<string, unknown>, keys: string[]): number | undefined {
  for (const k of keys) {
    const v = obj[k];
    if (typeof v === "number" && Number.isFinite(v)) return v;
  }
  return undefined;
}

function parseMePayload(raw: unknown): MeResponse {
  const o = raw as Record<string, unknown>;
  const email = readStr(o, ["email", "Email"]);
  const phone = readStr(o, ["phone", "Phone"]);
  const status = readStr(o, ["status", "Status"]);
  const birthDate = readStr(o, ["birthDate", "BirthDate", "birth_date"]);
  const avatarUuid = readStr(o, ["avatarUuid", "AvatarUuid", "avatar_uuid"]);
  const followersCount = readNum(o, ["followersCount", "FollowersCount"]);
  const followingCount = readNum(o, ["followingCount", "FollowingCount"]);
  const accountBlocked = readBool(o, ["accountBlocked", "AccountBlocked"]);
  let accountBlockedUntil: string | null | undefined;
  if (accountBlocked) {
    for (const k of ["accountBlockedUntil", "AccountBlockedUntil"]) {
      if (k in o) {
        const v = o[k];
        if (v === null) {
          accountBlockedUntil = null;
        } else if (typeof v === "string") {
          accountBlockedUntil = v;
        }
        break;
      }
    }
  }
  return {
    userUuid: readStr(o, ["userUuid", "UserUuid", "user_uuid"]),
    username: readStr(o, ["username", "Username"]),
    displayName: readStr(o, ["displayName", "DisplayName", "display_name"]),
    status,
    accountBlocked,
    ...(email ? { email } : {}),
    ...(phone ? { phone } : {}),
    ...(birthDate ? { birthDate } : {}),
    ...(avatarUuid ? { avatarUuid } : {}),
    ...(followersCount !== undefined ? { followersCount } : {}),
    ...(followingCount !== undefined ? { followingCount } : {}),
    ...(accountBlockedUntil !== undefined ? { accountBlockedUntil } : {}),
  };
}

/** Пока флаг выставлен, защищённые страницы отправляют на /login до заполнения имени. */
export function setPendingProfileSetup(): void {
  webSessionStore.setPendingProfileSetupSync(true);
}

export function clearPendingProfileSetup(): void {
  webSessionStore.setPendingProfileSetupSync(false);
}

export function hasPendingProfileSetup(): boolean {
  return webSessionStore.hasPendingProfileSetupSync();
}

webSessionStore.subscribeSessionCleared(() => {
  clearPendingProfileSetup();
  // Dynamic on purpose: the facade and the reset helper pull the wasm wrapper and the sealed
  // vault, which this module (imported almost everywhere in the app) must not add to its static
  // graph. The handoff stash also self-expires (TTL 90s, single-use).
  void import("@/lib/fscp_profile_reset")
    .then(({ clearFscpLegacyFlatKeys }) => clearFscpLegacyFlatKeys())
    .catch(() => {
      // Best-effort: a missing worker/degraded store does not block the logout.
    });
  void import("@/lib/fscp/facade")
    .then(({ clearProvenAccountPassword }) => clearProvenAccountPassword())
    .catch(() => {
      // Best-effort: the stash is keyed and expires on its own.
    });
  void import("@/lib/fscp/v2_step_up_store")
    .then(({ clearV2StepUp }) => clearV2StepUp())
    .catch(() => {
      // Best-effort: the step-up store lives in memory only.
    });
  void import("@/lib/fscp/v2_account_password_store")
    .then(({ clearAllV2AccountPasswords }) => clearAllV2AccountPasswords())
    .catch(() => {
      // Best-effort: the password handoff lives in memory only.
    });
  void import("@/lib/fscp/v2_history_backup_key_store")
    .then(({ clearAllV2HistoryBackupKeys }) => clearAllV2HistoryBackupKeys())
    .catch(() => {
      // Best-effort: an unavailable vault must not block logout.
    });
});

function authEndpoint(path: string): string {
  return publicApiUrl(path);
}

// Hard guard: the offline "login without auth" bypass is only ever active in non-production builds,
// even if a production build is accidentally created with NEXT_PUBLIC_DEV_AUTO_AUTH=1. NODE_ENV is
// "production" under `next build`/`next start`, so this branch is compiled out and tree-shaken there.
const DEV_AUTO_AUTH =
  process.env.NEXT_PUBLIC_DEV_AUTO_AUTH === "1" && process.env.NODE_ENV !== "production";

export function saveSession(raw: unknown): void {
  const res = parseLoginPayload(raw);
  supersedeWebSessionRefresh();
  webSessionStore.saveSessionSync(res);
}

export function getExpiresAt(): string | null {
  return webSessionStore.getExpiresAtSync();
}

export function getRefreshToken(): string | null {
  return webSessionStore.getRefreshTokenSync();
}

export function clearSession(): Promise<void> {
  supersedeWebSessionRefresh();
  webSessionStore.clearSessionSync();
  const cookiesCleared = clearBrowserSessionCookie();
  sharedPresenceStore.clear();
  void import("@/lib/messaging_session_caches").then((mod) => mod.resetMessagingSessionCaches());
  /**
   * Device-held FSCP material (sealed IndexedDB vault + residual LS) is intentionally kept: a
   * later sign-in on the same browser restores the keys and can decrypt the history
   * (see documents/fscp/FSCP.md — device-held material).
   * Full reset — explicit `resetFscpLocalProfile`.
   */
  return cookiesCleared;
}

export function getAccessToken(): string | null {
  const stored = webSessionStore.getAccessTokenSync();
  if (stored) return stored;
  if (DEV_AUTO_AUTH) return "dev-token";
  return null;
}

/** Сессия «Войти без авторизации» (`dev-token`) при сборке с `NEXT_PUBLIC_DEV_AUTO_AUTH` — без Flora.API. */
export function isDevLocalOfflineSession(): boolean {
  if (typeof window === "undefined") return false;
  if (!DEV_AUTO_AUTH) return false;
  return getAccessToken() === "dev-token";
}

/**
 * Выдаёт новую пару токенов по refresh (POST /api/auth/refresh).
 * После смены Jwt:Secret на сервере старый access невалиден, но сессия в БД жива — без этого пользователю приходилось бы входить заново.
 * Transient errors (network / 429 / 5xx) do not clear the session.
 */
export async function refreshSessionIfPossible(): Promise<boolean> {
  if (isDevLocalOfflineSession()) return false;
  return refreshCoordinatedSessionIfPossible();
}

/** Proactive refresh when access token is near expiry (client-core skew semantics). */
export async function ensureFreshAccessToken(options?: { skewMs?: number }): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  await ensureCoordinatedAccessToken(options);
}

export async function syncStoredSessionTokens(options?: { skewMs?: number }): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  await syncCoordinatedSessionTokens(options);
}

async function postAuthJson<T>(url: string, payload: Record<string, unknown>, defaultError: string): Promise<T> {
  const r = await webApiFetch(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  const data = (await r.json().catch(() => ({}))) as T & ApiError;
  if (!r.ok) {
    const msg =
      (typeof data.error === "string" && data.error) ||
      (typeof data.Error === "string" && data.Error) ||
      defaultError;
    const code =
      (typeof data.code === "string" && data.code) ||
      (typeof data.Code === "string" && data.Code) ||
      undefined;
    throw new ApiRequestError(r.status, msg, code);
  }
  return data;
}

export async function apiLogin(
  email: string,
  password: string,
  twoFactorCode?: string
): Promise<LoginResult> {
  return runWebAuthExclusive(async () => {
    const raw = await postAuthJson<unknown>(
      authEndpoint("/api/auth/login"),
      {
        email,
        phone: email,
        password,
        twoFactorCode: twoFactorCode || undefined,
      } satisfies LoginRequest,
      "Ошибка входа"
    );
    if (raw && typeof raw === "object") {
      const o = raw as Record<string, unknown>;
      if (o.requiresTwoFactor === true || o.RequiresTwoFactor === true) {
        const err = readStr(o, ["error", "Error", "errorMessage", "ErrorMessage"]);
        return { requiresTwoFactor: true, ...(err ? { error: err } : {}) };
      }
    }
    const result = parseLoginPayload(raw);
    saveSession(result);
    return result;
  });
}

/** Issued fresh-auth proof for sensitive actions (`POST /api/auth/step-up`, D29). */
export type StepUpTokenResult = { stepUpToken: string; expiresInSeconds: number };

export type StepUpResult = StepUpTokenResult | { requiresTwoFactor: true; error?: string };

export function isStepUpTwoFactorChallenge(
  result: StepUpResult
): result is { requiresTwoFactor: true; error?: string } {
  return "requiresTwoFactor" in result && result.requiresTwoFactor === true;
}

export type StepUpDeps = {
  postJson?: (path: string, body: Record<string, unknown>) => Promise<unknown>;
};

/**
 * Exchanges the account password (+ optional TOTP code) for a step-up token.
 * Never persists the token; callers pass it to the operation that demands fresh auth.
 */
export async function apiRequestStepUp(
  password: string,
  twoFactorCode?: string,
  deps: StepUpDeps = {}
): Promise<StepUpResult> {
  const postJson = deps.postJson ?? authPostJson;
  try {
    const raw = await postJson("/api/auth/step-up", {
      password,
      twoFactorCode: twoFactorCode || undefined,
    });
    const o = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
    const stepUpToken = readStr(o, ["stepUpToken", "StepUpToken"]);
    const expiresInSeconds = readNum(o, ["expiresInSeconds", "ExpiresInSeconds"]);
    if (!stepUpToken || expiresInSeconds === undefined || expiresInSeconds <= 0) {
      throw new ApiRequestError(500, "Некорректный ответ сервера при step-up (нет токена).");
    }
    return { stepUpToken, expiresInSeconds };
  } catch (error) {
    if (
      error instanceof ApiRequestError &&
      (error.code === "auth.step_up.two_factor_required" ||
        error.code === "auth.step_up.invalid_two_factor_code")
    ) {
      return { requiresTwoFactor: true, error: error.message };
    }
    throw error;
  }
}

export async function apiRegister(email: string, password: string): Promise<RegisterInitResponse> {
  return postAuthJson<RegisterInitResponse>(
    authEndpoint("/api/auth/register"),
    { email, password },
    "Ошибка регистрации"
  );
}

export async function apiVerifyRegistration(verificationToken: string, code: string): Promise<LoginResponse> {
  return runWebAuthExclusive(async () => {
    const raw = await postAuthJson<unknown>(
      authEndpoint("/api/auth/verify-registration"),
      { verificationToken, code },
      "Ошибка верификации"
    );
    const result = parseLoginPayload(raw);
    saveSession(result);
    return result;
  });
}

export async function apiCancelRegistration(verificationToken: string): Promise<void> {
  await postAuthJson<Record<string, never>>(
    authEndpoint("/api/auth/cancel-registration"),
    { verificationToken },
    "Ошибка отмены регистрации"
  );
}

export type PasswordResetStartResponse = {
  resetToken: string;
  expiresAt: string;
  devVerificationCode?: string;
};

export type PasswordResetVerifyResponse = {
  completionToken: string;
  expiresAt: string;
};

export async function apiPasswordResetStart(email: string): Promise<PasswordResetStartResponse> {
  const raw = await postAuthJson<Record<string, unknown>>(
    authEndpoint("/api/auth/password-reset/start"),
    { email },
    "Ошибка сброса пароля"
  );
  const resetToken = readStr(raw, ["resetToken", "ResetToken"]);
  const expiresAt = readStr(raw, ["expiresAt", "ExpiresAt"]);
  if (!resetToken || !expiresAt) throw new Error("Некорректный ответ сброса пароля.");
  const devVerificationCode = readStr(raw, ["devVerificationCode", "DevVerificationCode"]);
  return {
    resetToken,
    expiresAt,
    ...(devVerificationCode ? { devVerificationCode } : {}),
  };
}

export async function apiPasswordResetVerify(
  resetToken: string,
  code: string
): Promise<PasswordResetVerifyResponse> {
  const raw = await postAuthJson<Record<string, unknown>>(
    authEndpoint("/api/auth/password-reset/verify"),
    { resetToken, code },
    "Ошибка проверки кода"
  );
  const completionToken = readStr(raw, ["completionToken", "CompletionToken"]);
  const expiresAt = readStr(raw, ["expiresAt", "ExpiresAt"]);
  if (!completionToken || !expiresAt) throw new Error("Некорректный ответ проверки кода.");
  return { completionToken, expiresAt };
}

export async function apiPasswordResetComplete(
  completionToken: string,
  newPassword: string,
  deviceUuid?: string
): Promise<void> {
  const body: Record<string, unknown> = { completionToken, newPassword };
  const device = deviceUuid?.trim();
  if (device) body.deviceUuid = device;
  const raw = await postAuthJson<Record<string, unknown>>(
    authEndpoint("/api/auth/password-reset/complete"),
    body,
    "Ошибка смены пароля"
  );
  const ok = raw.ok === true || raw.Ok === true;
  if (!ok) throw new Error("Некорректный ответ смены пароля.");
}

export function avatarImageUrl(avatarUuid: string): string {
  const id = avatarUuid.trim();
  return authEndpoint(`/api/auth/avatar/${encodeURIComponent(id)}?fmt=fri`);
}

export async function apiUpdateProfile(payload: UpdateProfilePayload): Promise<void> {
  const body: Record<string, unknown> = {
    displayName: payload.displayName,
    username: payload.username,
  };
  if (payload.status !== undefined) body.status = payload.status;
  if (payload.birthDate !== undefined) body.birthDate = payload.birthDate;
  await authPatchJson("/api/auth/profile", body);
}

export async function apiUploadAvatar(file: File): Promise<string> {
  const form = new FormData();
  form.append("file", file);
  const raw = (await authPostForm("/api/auth/profile/avatar", form)) as Record<
    string,
    unknown
  >;
  return readStr(raw, ["avatarUuid", "AvatarUuid"]);
}

export async function apiDeleteAvatar(): Promise<void> {
  await authDelete("/api/auth/profile/avatar");
}

export async function apiGetMe(): Promise<MeResponse> {
  if (isDevLocalOfflineSession()) {
    const { DEV_LOCAL_ME } = await import("@/lib/dev_local_demo_data");
    return DEV_LOCAL_ME;
  }
  const raw = await authGetJson("/api/auth/me");
  return parseMePayload(raw);
}

export async function apiGetPrivacySettings(): Promise<import("@/app/(dashboard)/settings/settings_draft").UserSettingsPrivacyDraft> {
  const {
    defaultPrivacyDraft,
    privacyDraftFromApi,
  } = await import("@/app/(dashboard)/settings/settings_draft");
  if (isDevLocalOfflineSession()) {
    return defaultPrivacyDraft();
  }
  try {
    const raw = await authGetJson("/api/auth/me/privacy");
    return privacyDraftFromApi(raw);
  } catch {
    return defaultPrivacyDraft();
  }
}

export async function apiUpdatePrivacySettings(
  draft: import("@/app/(dashboard)/settings/settings_draft").UserSettingsPrivacyDraft,
): Promise<import("@/app/(dashboard)/settings/settings_draft").UserSettingsPrivacyDraft> {
  const { privacyDraftFromApi, privacyDraftToApiPayload } = await import(
    "@/app/(dashboard)/settings/settings_draft"
  );
  const raw = await authPatchJson("/api/auth/me/privacy",
    privacyDraftToApiPayload(draft) as Record<string, unknown>,
  );
  return privacyDraftFromApi(raw);
}

export type BlocklistEntryDto = {
  userUuid: string;
  username: string;
  displayName: string;
  blockedAtUtc: string;
};

function parseBlocklistEntry(raw: unknown): BlocklistEntryDto | null {
  if (!raw || typeof raw !== "object") return null;
  const o = raw as Record<string, unknown>;
  const userUuid = readStr(o, ["userUuid", "UserUuid"]);
  if (!userUuid) return null;
  return {
    userUuid,
    username: readStr(o, ["username", "Username"]),
    displayName: readStr(o, ["displayName", "DisplayName"]),
    blockedAtUtc: readStr(o, ["blockedAtUtc", "BlockedAtUtc"]),
  };
}

async function deleteAuthorizedJsonWithBody(
  path: string,
  payload: Record<string, unknown>,
): Promise<void> {
  await authDeleteWithBody(path, payload);
}

export async function apiGetBlocklist(): Promise<BlocklistEntryDto[]> {
  if (isDevLocalOfflineSession()) return [];
  const raw = await authGetJson("/api/auth/me/blocks");
  if (!Array.isArray(raw)) return [];
  const out: BlocklistEntryDto[] = [];
  for (const item of raw) {
    const row = parseBlocklistEntry(item);
    if (row) out.push(row);
  }
  return out;
}

export async function apiBlockUser(username: string): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  const enc = encodeURIComponent(username.replace(/^@+/, "").trim());
  if (!enc) throw new ApiRequestError(400, "Укажите юзернейм.");
  await authPostJson(`/api/auth/me/blocks/${enc}`, {});
}

export async function apiUnblockUser(username: string): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  const enc = encodeURIComponent(username.replace(/^@+/, "").trim());
  if (!enc) throw new ApiRequestError(400, "Укажите юзернейм.");
  await authDelete(`/api/auth/me/blocks/${enc}`);
}

export type SessionDto = {
  sessionId: string;
  createdAt: string;
  lastActivity: string;
  ipAddress: string;
  city?: string;
  countryCode?: string;
  isCurrent: boolean;
};

function parseSessionDto(raw: unknown): SessionDto | null {
  if (!raw || typeof raw !== "object") return null;
  const o = raw as Record<string, unknown>;
  const sessionId = readStr(o, ["sessionId", "SessionId"]);
  if (!sessionId) return null;
  const createdAt = readStr(o, ["createdAt", "CreatedAt"]);
  const lastActivity = readStr(o, ["lastActivity", "LastActivity"]);
  const ipAddress = readStr(o, ["ipAddress", "IpAddress"]);
  const city = readStr(o, ["city", "City"]);
  const countryCode = readStr(o, ["countryCode", "CountryCode"]);
  return {
    sessionId,
    createdAt,
    lastActivity,
    ipAddress,
    ...(city ? { city } : {}),
    ...(countryCode ? { countryCode } : {}),
    isCurrent: readBool(o, ["isCurrent", "IsCurrent"]),
  };
}

export async function apiChangePassword(currentPassword: string, newPassword: string): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  await authPatchJson("/api/auth/me/password", { currentPassword, newPassword });
}

export async function apiGetSessions(): Promise<SessionDto[]> {
  if (isDevLocalOfflineSession()) {
    const now = new Date().toISOString();
    return [
      {
        sessionId: "dev-session",
        createdAt: now,
        lastActivity: now,
        ipAddress: "127.0.0.1",
        isCurrent: true,
      },
    ];
  }
  const raw = await authGetJson("/api/auth/me/sessions");
  if (!Array.isArray(raw)) return [];
  const out: SessionDto[] = [];
  for (const item of raw) {
    const row = parseSessionDto(item);
    if (row) out.push(row);
  }
  return out;
}

export async function apiRevokeOtherSessions(): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  await authDelete("/api/auth/me/sessions/others");
}

export async function apiDeleteAccount(password: string): Promise<void> {
  if (isDevLocalOfflineSession()) {
    await clearSession();
    return;
  }
  await authPostJson("/api/auth/delete-account", { password });
  await clearSession();
}

export type SecurityStatusDto = {
  twoFactorEnabled: boolean;
  emailVerified: boolean;
  phoneVerified: boolean;
  requireNewDeviceApproval: boolean;
  requireChatProtectionFromUntrustedDevices: boolean;
};

function parseSecurityStatus(raw: unknown): SecurityStatusDto {
  const o = (raw && typeof raw === "object" ? raw : {}) as Record<string, unknown>;
  return {
    twoFactorEnabled: readBool(o, ["twoFactorEnabled", "TwoFactorEnabled"]),
    emailVerified: readBool(o, ["emailVerified", "EmailVerified"]),
    phoneVerified: readBool(o, ["phoneVerified", "PhoneVerified"]),
    requireNewDeviceApproval: readBool(o, [
      "requireNewDeviceApproval",
      "RequireNewDeviceApproval",
    ]),
    requireChatProtectionFromUntrustedDevices: readBool(o, [
      "requireChatProtectionFromUntrustedDevices",
      "RequireChatProtectionFromUntrustedDevices",
    ]),
  };
}

export async function apiGetSecurityStatus(): Promise<SecurityStatusDto> {
  if (isDevLocalOfflineSession()) {
    return {
      twoFactorEnabled: false,
      emailVerified: true,
      phoneVerified: false,
      requireNewDeviceApproval: false,
      requireChatProtectionFromUntrustedDevices: false,
    };
  }
  const raw = await authGetJson("/api/auth/me/security");
  return parseSecurityStatus(raw);
}

export type NewDeviceApprovalBeginResult = {
  changeToken: string;
  expiresAt: string;
  devVerificationCode?: string;
};

export async function apiBeginNewDeviceApprovalChange(
  enabled: boolean,
  deviceUuid: string,
): Promise<NewDeviceApprovalBeginResult> {
  if (isDevLocalOfflineSession()) {
    return {
      changeToken: "dev-approval-change",
      expiresAt: new Date().toISOString(),
      devVerificationCode: "000000",
    };
  }
  const raw = (await authPostJson("/api/auth/me/new-device-approval/begin", {
    enabled,
    deviceUuid,
  })) as Record<string, unknown>;
  return {
    changeToken: readStr(raw, ["changeToken", "ChangeToken"]),
    expiresAt: readStr(raw, ["expiresAt", "ExpiresAt", "expiresAtUtc", "ExpiresAtUtc"]),
    devVerificationCode: readStr(raw, ["devVerificationCode", "DevVerificationCode"]) || undefined,
  };
}

export async function apiConfirmNewDeviceApprovalChange(
  changeToken: string,
  code: string,
  deviceUuid: string,
): Promise<boolean> {
  if (isDevLocalOfflineSession()) return true;
  const raw = (await authPostJson("/api/auth/me/new-device-approval/confirm", {
    changeToken,
    code,
    deviceUuid,
  })) as Record<string, unknown>;
  return readBool(raw, ["requireNewDeviceApproval", "RequireNewDeviceApproval"]);
}

export async function apiBeginChatProtectionChange(
  enabled: boolean,
  deviceUuid: string,
): Promise<NewDeviceApprovalBeginResult> {
  if (isDevLocalOfflineSession()) {
    return {
      changeToken: "dev-chat-protection-change",
      expiresAt: new Date().toISOString(),
      devVerificationCode: "000000",
    };
  }
  const raw = (await authPostJson("/api/auth/me/chat-protection/begin", {
    enabled,
    deviceUuid,
  })) as Record<string, unknown>;
  return {
    changeToken: readStr(raw, ["changeToken", "ChangeToken"]),
    expiresAt: readStr(raw, ["expiresAt", "ExpiresAt", "expiresAtUtc", "ExpiresAtUtc"]),
    devVerificationCode: readStr(raw, ["devVerificationCode", "DevVerificationCode"]) || undefined,
  };
}

export async function apiConfirmChatProtectionChange(
  changeToken: string,
  code: string,
  deviceUuid: string,
): Promise<boolean> {
  if (isDevLocalOfflineSession()) return true;
  const raw = (await authPostJson("/api/auth/me/chat-protection/confirm", {
    changeToken,
    code,
    deviceUuid,
  })) as Record<string, unknown>;
  return readBool(raw, [
    "requireChatProtectionFromUntrustedDevices",
    "RequireChatProtectionFromUntrustedDevices",
  ]);
}

export type EmailChangeBeginResult = {
  changeToken: string;
  expiresAt: string;
  devVerificationCode?: string;
};

export async function apiBeginEmailChange(password: string, newEmail: string): Promise<EmailChangeBeginResult> {
  if (isDevLocalOfflineSession()) {
    return { changeToken: "dev-change", expiresAt: new Date().toISOString(), devVerificationCode: "000000" };
  }
  const raw = (await authPostJson("/api/auth/me/email/change", {
    password,
    newEmail,
  })) as Record<string, unknown>;
  return {
    changeToken: readStr(raw, ["changeToken", "ChangeToken"]),
    expiresAt: readStr(raw, ["expiresAt", "ExpiresAt", "expiresAtUtc", "ExpiresAtUtc"]),
    devVerificationCode: readStr(raw, ["devVerificationCode", "DevVerificationCode"]) || undefined,
  };
}

export async function apiConfirmEmailChange(changeToken: string, code: string): Promise<string> {
  if (isDevLocalOfflineSession()) return "dev@example.com";
  const raw = (await authPostJson("/api/auth/me/email/confirm", {
    changeToken,
    code,
  })) as Record<string, unknown>;
  return readStr(raw, ["email", "Email"]);
}

export async function apiChangePhone(password: string, phone: string): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  await authPatchJson("/api/auth/me/phone", { password, phone });
}

export type TwoFactorSetupResult = generatedAuth.TwoFactorSetupResponse;

export async function apiBeginTwoFactorSetup(password: string): Promise<TwoFactorSetupResult> {
  if (isDevLocalOfflineSession()) {
    return { secret: "DEVSECRETDEVSECRET", otpAuthUri: "otpauth://totp/FLORA:dev?secret=DEVSECRETDEVSECRET&issuer=FLORA" };
  }
  const raw = (await authPostJson("/api/auth/me/2fa/setup", {
    password,
  })) as Record<string, unknown>;
  return {
    secret: readStr(raw, ["secret", "Secret"]),
    otpAuthUri: readStr(raw, ["otpAuthUri", "OtpAuthUri"]),
  };
}

export async function apiEnableTwoFactor(code: string): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  await authPostJson("/api/auth/me/2fa/enable", { code });
}

export async function apiDisableTwoFactor(password: string, code: string): Promise<void> {
  if (isDevLocalOfflineSession()) return;
  await deleteAuthorizedJsonWithBody("/api/auth/me/2fa", { password, code });
}

export async function apiLogout(): Promise<void> {
  if (isDevLocalOfflineSession()) {
    await clearSession();
    return;
  }

  try {
    await ensureFreshAccessToken();
  } catch {
    // Revocation remains best-effort; the local tombstone is mandatory.
  }
  try {
    await runWebAuthExclusive(async () => {
      const token = getAccessToken();
      if (!token) return;
      await webApiFetch(authEndpoint("/api/auth/logout"), {
        method: "POST",
        headers: { Authorization: `Bearer ${token}` },
      });
    });
  } catch {
    // Network/proxy failure never prevents explicit local logout.
  } finally {
    // The HttpOnly refresh cookie must be gone before /login resumes and probes it.
    await clearSession();
  }
}
