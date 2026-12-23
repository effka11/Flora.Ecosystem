import { isApiRequestError } from "@flora/client-core/api";
import {
  apiBeginEmailChange,
  apiChangePassword,
  apiChangePhone,
  apiConfirmEmailChange,
  apiDeleteAccount,
  apiGetMe,
  apiGetSecurityStatus,
} from "@flora/client-core/auth";
import { useCallback, useEffect, useRef, useState } from "react";
import { Ionicons } from "@expo/vector-icons";
import {
  ActivityIndicator,
  Pressable,
  Text,
  View,
} from "react-native";
// RNGH TextInput: при активации pager-pan получает ACTION_CANCEL — иначе
// EditText ведёт курсор и рисует лупу выделения весь горизонтальный свайп.
import { TextInput } from "react-native-gesture-handler";
import { PhoneNumberField } from "@/components/settings/phone_number_field";
import {
  SettingsHintModal,
  type SettingsHintAnchor,
} from "@/components/settings/settings_hint_modal";
import { settingsUi as ui } from "@/components/settings/settings_ui";
import {
  phoneDisplayFromStored,
  phoneDraftEqualsStored,
  phoneValueForApi,
  type PhoneDraft,
} from "@/lib/phone_number";
import {
  peekV2AccountPassword,
  setV2AccountPassword,
} from "@/lib/fscp/v2_account_password_store";
import { reencryptV2BackupForPasswordChange } from "@/lib/fscp/v2_key_backup_password";
import { floraColors, floraSpacing, kegl, sPx } from "@/lib/theme";
import { useSPx } from "@/lib/flora_grid_provider";
import { useSessionStore } from "@/stores/session_store";

function normalizeSearch(value: string): string {
  return value.trim().toLowerCase();
}

function matchesSearch(query: string, ...haystacks: readonly (string | null | undefined)[]): boolean {
  const q = normalizeSearch(query);
  if (!q) return true;
  return haystacks.some((item) => (item ?? "").toLowerCase().includes(q));
}

function FieldLabel({
  label,
  verified,
  statusHint,
}: {
  label: string;
  verified?: boolean;
  statusHint?: string;
}) {
  const [tipOpen, setTipOpen] = useState(false);
  const [tipAnchor, setTipAnchor] = useState<SettingsHintAnchor | null>(null);
  const statusAnchorRef = useRef<View>(null);
  const showStatus = verified !== undefined;
  const sp = useSPx();

  const openTip = () => {
    if (!statusHint) return;
    statusAnchorRef.current?.measureInWindow((x, y, width, height) => {
      setTipAnchor({ x, y, width, height });
      setTipOpen(true);
    });
  };

  return (
    <View style={ui.labelWithMeta}>
      <Text style={[ui.fieldLabel, { height: undefined, paddingBottom: 0, paddingLeft: 0 }]}>
        {label}
      </Text>
      {showStatus ? (
        <View ref={statusAnchorRef} collapsable={false}>
          <Pressable
            onPress={openTip}
            hitSlop={sp(8)}
            accessibilityRole="button"
            accessibilityLabel={statusHint ?? (verified ? "Подтверждён" : "Не подтверждён")}
          >
            {verified ? (
              <Ionicons
                name="checkmark"
                size={sp(16)}
                color={floraColors.greenLight}
                style={{ transform: [{ translateY: -sPx(3) }] }}
              />
            ) : (
              <Text
                style={{
                  color: "#f6a8a8",
                  fontSize: kegl(19),
                  fontWeight: "300",
                  lineHeight: sPx(19),
                  transform: [{ translateY: -sPx(2) }],
                }}
              >
                ×
              </Text>
            )}
          </Pressable>
        </View>
      ) : null}
      {statusHint ? (
        <SettingsHintModal
          visible={tipOpen}
          message={statusHint}
          anchor={tipAnchor}
          onDismiss={() => {
            setTipOpen(false);
            setTipAnchor(null);
          }}
        />
      ) : null}
    </View>
  );
}

function ConfirmCheck({
  checked,
  label,
  disabled,
  onChange,
}: {
  checked: boolean;
  label: string;
  disabled?: boolean;
  onChange: (next: boolean) => void;
}) {
  const sp = useSPx();
  return (
    <Pressable
      style={({ pressed }) => [ui.confirmCheckRow, pressed && !disabled && ui.pressed]}
      onPress={() => onChange(!checked)}
      disabled={disabled}
      accessibilityRole="checkbox"
      accessibilityState={{ checked }}
    >
      <View style={[ui.confirmCheckBox, checked && ui.confirmCheckBoxOn]}>
        {checked ? <Ionicons name="checkmark" size={sp(14)} color={floraColors.greenLight} /> : null}
      </View>
      <Text style={ui.confirmCheckLabel}>{label}</Text>
    </Pressable>
  );
}

type Props = {
  searchQuery: string;
};

export function SecuritySettingsTab({ searchQuery }: Props) {
  const me = useSessionStore((s) => s.me);
  const setMe = useSessionStore((s) => s.setMe);
  const logout = useSessionStore((s) => s.logout);

  const refreshMe = useCallback(async () => {
    try {
      setMe(await apiGetMe());
    } catch {
      /* keep previous me */
    }
  }, [setMe]);

  const savedEmail = me?.email?.trim() ?? "";
  const savedPhone = me?.phone?.trim() ?? "";

  const [emailVerified, setEmailVerified] = useState(false);
  const [phoneVerified, setPhoneVerified] = useState(false);

  const [emailDraft, setEmailDraft] = useState(savedEmail);
  const [emailStep, setEmailStep] = useState<"form" | "confirm">("form");
  const [emailPassword, setEmailPassword] = useState("");
  const [emailChangeToken, setEmailChangeToken] = useState("");
  const [emailConfirmCode, setEmailConfirmCode] = useState("");
  const [emailBusy, setEmailBusy] = useState(false);
  const [emailError, setEmailError] = useState<string | null>(null);
  const [emailSuccess, setEmailSuccess] = useState<string | null>(null);

  const [phoneDraft, setPhoneDraft] = useState<PhoneDraft>(() => phoneDisplayFromStored(savedPhone));
  const [phonePassword, setPhonePassword] = useState("");
  const [phoneBusy, setPhoneBusy] = useState(false);
  const [phoneError, setPhoneError] = useState<string | null>(null);
  const [phoneSuccess, setPhoneSuccess] = useState<string | null>(null);

  const [newPassword, setNewPassword] = useState("");
  const [currentPassword, setCurrentPassword] = useState("");
  const [confirmPassword, setConfirmPassword] = useState("");
  const [passwordBusy, setPasswordBusy] = useState(false);
  const [passwordError, setPasswordError] = useState<string | null>(null);
  const [passwordSuccess, setPasswordSuccess] = useState<string | null>(null);

  const [deleteFormOpen, setDeleteFormOpen] = useState(false);
  const [deletePassword, setDeletePassword] = useState("");
  const [deleteConfirm, setDeleteConfirm] = useState(false);
  const [deleteBusy, setDeleteBusy] = useState(false);
  const [deleteError, setDeleteError] = useState<string | null>(null);

  const loadSecurityMeta = useCallback(async () => {
    try {
      const status = await apiGetSecurityStatus();
      setEmailVerified(status.emailVerified);
      setPhoneVerified(status.phoneVerified);
    } catch {
      setEmailVerified(false);
      setPhoneVerified(false);
    }
  }, []);

  useEffect(() => {
    void loadSecurityMeta();
  }, [loadSecurityMeta]);

  useEffect(() => {
    setEmailDraft(savedEmail);
    setEmailStep("form");
    setEmailPassword("");
    setEmailChangeToken("");
    setEmailConfirmCode("");
    setEmailError(null);
  }, [savedEmail]);

  useEffect(() => {
    setPhoneDraft(phoneDisplayFromStored(savedPhone));
    setPhonePassword("");
    setPhoneError(null);
  }, [savedPhone]);

  const emailDirty = emailDraft.trim() !== savedEmail;
  const emailPending = emailDirty || emailStep === "confirm";
  const emailIconVerified = emailVerified && !emailPending;

  const phoneDirty = !phoneDraftEqualsStored(phoneDraft, savedPhone);
  const phoneIconVerified = phoneVerified && !phoneDirty;

  const passwordPending = newPassword.length > 0;

  const loginVisible = matchesSearch(
    searchQuery,
    "email",
    "почта",
    "телефон",
    "пароль",
    "вход",
    "логин",
  );
  const deleteVisible = matchesSearch(searchQuery, "удал", "аккаунт", "delete");

  if (
    normalizeSearch(searchQuery) &&
    !loginVisible &&
    !deleteVisible
  ) {
    return null;
  }

  const resetEmailExtras = () => {
    setEmailDraft(savedEmail);
    setEmailPassword("");
    setEmailChangeToken("");
    setEmailConfirmCode("");
    setEmailStep("form");
    setEmailError(null);
    setEmailSuccess(null);
  };

  const onEmailDraftChange = (value: string) => {
    setEmailDraft(value);
    setEmailError(null);
    setEmailSuccess(null);
    if (emailStep === "confirm") {
      setEmailStep("form");
      setEmailChangeToken("");
      setEmailConfirmCode("");
    }
  };

  const onBeginEmailChange = async () => {
    setEmailError(null);
    setEmailSuccess(null);
    if (!emailDraft.trim()) {
      setEmailError("Укажите новый email.");
      return;
    }
    if (!emailPassword.trim()) {
      setEmailError("Укажите пароль.");
      return;
    }
    setEmailBusy(true);
    try {
      const result = await apiBeginEmailChange(emailPassword, emailDraft.trim());
      setEmailChangeToken(result.changeToken);
      setEmailStep("confirm");
      const devHint = result.devVerificationCode
        ? ` Код для разработки: ${result.devVerificationCode}`
        : "";
      setEmailSuccess(`Код отправлен на ${emailDraft.trim()}.${devHint}`);
    } catch (e) {
      setEmailError(
        isApiRequestError(e) || e instanceof Error ? e.message : "Не удалось начать смену email.",
      );
    } finally {
      setEmailBusy(false);
    }
  };

  const onConfirmEmailChange = async () => {
    setEmailError(null);
    if (!emailConfirmCode.trim()) {
      setEmailError("Введите код из письма.");
      return;
    }
    setEmailBusy(true);
    try {
      await apiConfirmEmailChange(emailChangeToken, emailConfirmCode.trim());
      setEmailSuccess("Email обновлён.");
      setEmailPassword("");
      setEmailChangeToken("");
      setEmailConfirmCode("");
      setEmailStep("form");
      await refreshMe();
      await loadSecurityMeta();
    } catch (e) {
      setEmailError(
        isApiRequestError(e) || e instanceof Error
          ? e.message
          : "Не удалось подтвердить смену email.",
      );
    } finally {
      setEmailBusy(false);
    }
  };

  const resetPhoneExtras = () => {
    setPhoneDraft(phoneDisplayFromStored(savedPhone));
    setPhonePassword("");
    setPhoneError(null);
    setPhoneSuccess(null);
  };

  const onPhoneDraftChange = (next: PhoneDraft) => {
    setPhoneDraft(next);
    setPhoneError(null);
    setPhoneSuccess(null);
  };

  const onSubmitPhone = async () => {
    setPhoneError(null);
    setPhoneSuccess(null);
    const phoneForApi = phoneValueForApi(phoneDraft);
    if (!phoneForApi) {
      setPhoneError("Укажите номер телефона.");
      return;
    }
    if (!phonePassword.trim()) {
      setPhoneError("Укажите пароль.");
      return;
    }
    setPhoneBusy(true);
    try {
      await apiChangePhone(phonePassword, phoneForApi);
      setPhoneSuccess("Номер обновлён. SMS-подтверждение будет добавлено позже.");
      setPhonePassword("");
      await refreshMe();
      await loadSecurityMeta();
    } catch (e) {
      setPhoneError(
        isApiRequestError(e) || e instanceof Error ? e.message : "Не удалось сменить номер телефона.",
      );
    } finally {
      setPhoneBusy(false);
    }
  };

  const resetPasswordExtras = () => {
    setCurrentPassword("");
    setNewPassword("");
    setConfirmPassword("");
    setPasswordError(null);
    setPasswordSuccess(null);
  };

  const onNewPasswordChange = (value: string) => {
    setNewPassword(value);
    setPasswordError(null);
    setPasswordSuccess(null);
    if (!value) {
      setCurrentPassword("");
      setConfirmPassword("");
    }
  };

  const onSubmitPassword = async () => {
    setPasswordError(null);
    setPasswordSuccess(null);
    if (!currentPassword.trim()) {
      setPasswordError("Укажите текущий пароль.");
      return;
    }
    if (newPassword.length < 8) {
      setPasswordError("Новый пароль должен быть не короче 8 символов.");
      return;
    }
    if (newPassword !== confirmPassword) {
      setPasswordError("Новый пароль и подтверждение не совпадают.");
      return;
    }
    setPasswordBusy(true);
    try {
      await apiChangePassword(currentPassword, newPassword);
      let backupWarning: string | null = null;
      const ownerUuid = me?.userUuid?.trim();
      if (ownerUuid) {
        if (peekV2AccountPassword(ownerUuid) !== null) {
          setV2AccountPassword(ownerUuid, newPassword);
        }
        try {
          await reencryptV2BackupForPasswordChange(ownerUuid, currentPassword, newPassword);
          const { rotateV2HistoryBackupForPasswordChange } = await import(
            "@/lib/fscp/v2_history_backup"
          );
          await rotateV2HistoryBackupForPasswordChange(ownerUuid, currentPassword, newPassword);
        } catch {
          backupWarning =
            "Пароль изменён, но не удалось обновить резервную копию ключей под новый пароль. Войдите на этом устройстве и повторите смену пароля или сохраните доступ к старому паролю.";
        }
      }
      setCurrentPassword("");
      setNewPassword("");
      setConfirmPassword("");
      setPasswordError(null);
      setPasswordSuccess(backupWarning ?? "Пароль изменён.");
    } catch (e) {
      setPasswordError(
        isApiRequestError(e) || e instanceof Error ? e.message : "Не удалось сменить пароль.",
      );
    } finally {
      setPasswordBusy(false);
    }
  };

  const resetDeleteForm = () => {
    setDeletePassword("");
    setDeleteConfirm(false);
    setDeleteError(null);
  };

  const onToggleDeleteForm = () => {
    setDeleteFormOpen((open) => {
      if (open) resetDeleteForm();
      return !open;
    });
  };

  const onDeleteAccount = async () => {
    setDeleteError(null);
    if (!deletePassword.trim()) {
      setDeleteError("Введите пароль для подтверждения.");
      return;
    }
    if (!deleteConfirm) {
      setDeleteError("Подтвердите, что понимаете последствия удаления.");
      return;
    }
    setDeleteBusy(true);
    try {
      await apiDeleteAccount(deletePassword);
      await logout(true);
    } catch (e) {
      setDeleteError(
        isApiRequestError(e) || e instanceof Error ? e.message : "Не удалось удалить аккаунт.",
      );
      setDeleteBusy(false);
    }
  };

  const ph = floraColors.overlay(0.3);

  return (
    <View style={ui.tabBody}>
      {loginVisible ? (
        <View style={ui.section}>
          <Text style={ui.sectionTitle}>Данные для входа</Text>
          <View style={ui.fieldsStack}>
            <View style={ui.fieldGroup}>
              <FieldLabel
                label="Email"
                verified={emailIconVerified}
                statusHint={
                  emailIconVerified ? "Email подтвержден" : "Email не подтвержден"
                }
              />
              <TextInput
                style={ui.input}
                value={emailDraft}
                onChangeText={onEmailDraftChange}
                placeholder="Не указан"
                autoCapitalize="none"
                keyboardType="email-address"
                autoComplete="email"
                editable={!emailBusy}
                placeholderTextColor={ph}
              />
              {emailPending ? (
                <View style={[ui.fieldsStack, { marginTop: floraSpacing.grid }]}>
                  {emailStep === "form" ? (
                    <>
                      <TextInput
                        style={ui.input}
                        value={emailPassword}
                        onChangeText={setEmailPassword}
                        placeholder="Текущий пароль"
                        secureTextEntry
                        editable={!emailBusy}
                        placeholderTextColor={ph}
                      />
                      <View style={ui.formActionsRow}>
                        <Pressable
                          style={({ pressed }) => [ui.softPrimaryButton, pressed && ui.pressed]}
                          onPress={() => void onBeginEmailChange()}
                          disabled={emailBusy}
                        >
                          {emailBusy ? (
                            <ActivityIndicator color={floraColors.greenLight} />
                          ) : (
                            <Text style={ui.softPrimaryButtonText}>Отправить код</Text>
                          )}
                        </Pressable>
                        <Pressable
                          style={({ pressed }) => [ui.softMutedButton, pressed && ui.pressed]}
                          onPress={resetEmailExtras}
                          disabled={emailBusy}
                        >
                          <Text style={ui.softMutedButtonText}>Отмена</Text>
                        </Pressable>
                      </View>
                    </>
                  ) : (
                    <>
                      <TextInput
                        style={ui.input}
                        value={emailConfirmCode}
                        onChangeText={(v) => setEmailConfirmCode(v.replace(/\D/g, "").slice(0, 6))}
                        placeholder="Код из письма"
                        keyboardType="number-pad"
                        editable={!emailBusy}
                        placeholderTextColor={ph}
                      />
                      <View style={ui.formActionsRow}>
                        <Pressable
                          style={({ pressed }) => [ui.softPrimaryButton, pressed && ui.pressed]}
                          onPress={() => void onConfirmEmailChange()}
                          disabled={emailBusy}
                        >
                          {emailBusy ? (
                            <ActivityIndicator color={floraColors.greenLight} />
                          ) : (
                            <Text style={ui.softPrimaryButtonText}>Подтвердить</Text>
                          )}
                        </Pressable>
                        <Pressable
                          style={({ pressed }) => [ui.softMutedButton, pressed && ui.pressed]}
                          onPress={() => {
                            setEmailStep("form");
                            setEmailConfirmCode("");
                            setEmailSuccess(null);
                          }}
                          disabled={emailBusy}
                        >
                          <Text style={ui.softMutedButtonText}>Назад</Text>
                        </Pressable>
                      </View>
                    </>
                  )}
                </View>
              ) : null}
              {emailError ? <Text style={ui.feedbackError}>{emailError}</Text> : null}
              {emailSuccess ? <Text style={ui.feedbackSuccess}>{emailSuccess}</Text> : null}
            </View>

            <View style={ui.fieldGroup}>
              <FieldLabel
                label="Номер телефона"
                verified={phoneIconVerified}
                statusHint="Подтверждение телефона пока недоступно"
              />
              <PhoneNumberField
                value={phoneDraft.display}
                onChange={onPhoneDraftChange}
                editable={!phoneBusy}
                placeholder="Не указан"
                placeholderTextColor={ph}
              />
              {phoneDirty ? (
                <View style={[ui.fieldsStack, { marginTop: floraSpacing.grid }]}>
                  <TextInput
                    style={ui.input}
                    value={phonePassword}
                    onChangeText={setPhonePassword}
                    placeholder="Текущий пароль"
                    secureTextEntry
                    editable={!phoneBusy}
                    placeholderTextColor={ph}
                  />
                  <View style={ui.formActionsRow}>
                    <Pressable
                      style={({ pressed }) => [ui.softPrimaryButton, pressed && ui.pressed]}
                      onPress={() => void onSubmitPhone()}
                      disabled={phoneBusy}
                    >
                      {phoneBusy ? (
                        <ActivityIndicator color={floraColors.greenLight} />
                      ) : (
                        <Text style={ui.softPrimaryButtonText}>Сохранить</Text>
                      )}
                    </Pressable>
                    <Pressable
                      style={({ pressed }) => [ui.softMutedButton, pressed && ui.pressed]}
                      onPress={resetPhoneExtras}
                      disabled={phoneBusy}
                    >
                      <Text style={ui.softMutedButtonText}>Отмена</Text>
                    </Pressable>
                  </View>
                </View>
              ) : null}
              {phoneError ? <Text style={ui.feedbackError}>{phoneError}</Text> : null}
              {phoneSuccess ? <Text style={ui.feedbackSuccess}>{phoneSuccess}</Text> : null}
            </View>

            <View style={ui.fieldGroup}>
              <FieldLabel label="Пароль" />
              <TextInput
                style={ui.input}
                value={newPassword}
                onChangeText={onNewPasswordChange}
                placeholder="••••••••"
                secureTextEntry
                autoComplete="new-password"
                editable={!passwordBusy}
                placeholderTextColor={ph}
              />
              {passwordPending ? (
                <View style={[ui.fieldsStack, { marginTop: floraSpacing.grid }]}>
                  <TextInput
                    style={ui.input}
                    value={confirmPassword}
                    onChangeText={setConfirmPassword}
                    placeholder="Подтверждение нового пароля"
                    secureTextEntry
                    editable={!passwordBusy}
                    placeholderTextColor={ph}
                  />
                  <TextInput
                    style={ui.input}
                    value={currentPassword}
                    onChangeText={setCurrentPassword}
                    placeholder="Текущий пароль"
                    secureTextEntry
                    editable={!passwordBusy}
                    placeholderTextColor={ph}
                  />
                  <View style={ui.formActionsRow}>
                    <Pressable
                      style={({ pressed }) => [ui.softPrimaryButton, pressed && ui.pressed]}
                      onPress={() => void onSubmitPassword()}
                      disabled={passwordBusy}
                    >
                      {passwordBusy ? (
                        <ActivityIndicator color={floraColors.greenLight} />
                      ) : (
                        <Text style={ui.softPrimaryButtonText}>Сохранить пароль</Text>
                      )}
                    </Pressable>
                    <Pressable
                      style={({ pressed }) => [ui.softMutedButton, pressed && ui.pressed]}
                      onPress={resetPasswordExtras}
                      disabled={passwordBusy}
                    >
                      <Text style={ui.softMutedButtonText}>Отмена</Text>
                    </Pressable>
                  </View>
                </View>
              ) : null}
              {passwordError ? <Text style={ui.feedbackError}>{passwordError}</Text> : null}
              {passwordSuccess ? <Text style={ui.feedbackSuccess}>{passwordSuccess}</Text> : null}
            </View>
          </View>
        </View>
      ) : null}

      {deleteVisible ? (
        <View style={ui.section}>
          <Text style={ui.sectionTitle}>Удаление аккаунта</Text>
          {!deleteFormOpen ? (
            <View style={ui.listCard}>
              <View style={ui.listCardInfo}>
                <Text style={ui.listCardTitle}>Безвозвратное удаление</Text>
                <Text style={ui.listCardDesc}>
                  Аккаунт, профиль и сессии будут удалены с сервера. Это действие нельзя отменить.
                </Text>
              </View>
              <Pressable
                style={({ pressed }) => [ui.textAction, pressed && ui.pressed]}
                onPress={onToggleDeleteForm}
              >
                <Text style={ui.textActionDanger}>Удалить</Text>
              </Pressable>
            </View>
          ) : (
            <View style={ui.nestedForm}>
              <Text style={ui.sectionHint}>
                Для подтверждения введите пароль и отметьте, что понимаете последствия.
              </Text>
              <TextInput
                style={ui.input}
                value={deletePassword}
                onChangeText={setDeletePassword}
                placeholder="Текущий пароль"
                secureTextEntry
                editable={!deleteBusy}
                placeholderTextColor={ph}
              />
              <ConfirmCheck
                checked={deleteConfirm}
                disabled={deleteBusy}
                onChange={setDeleteConfirm}
                label="Я понимаю, что аккаунт и данные будут удалены без возможности восстановления"
              />
              <View style={ui.formActionsRow}>
                <Pressable
                  style={({ pressed }) => [ui.dangerButton, pressed && ui.pressed]}
                  onPress={() => void onDeleteAccount()}
                  disabled={deleteBusy}
                >
                  {deleteBusy ? (
                    <ActivityIndicator color="#f6a8a8" />
                  ) : (
                    <Text style={ui.dangerButtonText}>Удалить навсегда</Text>
                  )}
                </Pressable>
                <Pressable
                  style={({ pressed }) => [ui.softMutedButton, pressed && ui.pressed]}
                  onPress={onToggleDeleteForm}
                  disabled={deleteBusy}
                >
                  <Text style={ui.softMutedButtonText}>Отмена</Text>
                </Pressable>
              </View>
              {deleteError ? <Text style={ui.feedbackError}>{deleteError}</Text> : null}
            </View>
          )}
        </View>
      ) : null}
    </View>
  );
}
