package social.flora.mobile.feature.messages

import java.util.Base64
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import social.flora.ffi.contracts.BridgeFscpBootstrapStatus
import social.flora.ffi.contracts.FscpV2BackupOutcomeCode
import social.flora.ffi.contracts.FscpV2BackupOutcomeDto
import social.flora.ffi.contracts.FscpV2BackupOutcomeStatus
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeCode
import social.flora.ffi.contracts.FscpV2BootstrapOutcomeDto
import social.flora.ffi.contracts.FscpV2BootstrapStatus
import social.flora.ffi.contracts.FscpV2DeviceApproverStatus
import social.flora.ffi.contracts.FscpV2IdentityBindingVerdict
import social.flora.ffi.contracts.FscpV2ReceivedDto
import social.flora.ffi.contracts.FscpV2ReceiveOutcome
import social.flora.ffi.contracts.FscpV2SafetyIdentityDto
import social.flora.ffi.contracts.FscpV2SendAttemptOutcome
import social.flora.ffi.contracts.FscpV2SendRetryAction
import social.flora.ffi.contracts.FscpV2SendRetryDto
import social.flora.ffi.contracts.FscpV2SenderDeviceStatus
import social.flora.i18n.FloraFallbackStrings

class FscpLogicTest {
    private val owner = "00000000-0000-4000-8000-000000000599"
    private val peerA = "00000000-0000-4000-8000-000000000511"
    private val peerB = "00000000-0000-4000-8000-000000000512"
    private val deviceA = "00000000-0000-4000-8000-000000000591"
    private val deviceB = "00000000-0000-4000-8000-000000000592"
    private val epochA = "00000000-0000-4000-8000-000000000523"
    private val epochB = "00000000-0000-4000-8000-000000000524"
    private val hex = "0123456789abcdef".repeat(8)
    private val otherHex = "fedcba9876543210".repeat(8)

    private fun b64Bytes(count: Int): String =
        Base64.getUrlEncoder().withoutPadding().encodeToString(ByteArray(count) { 1 })

    private fun identity(userUuid: String = peerA, epoch: String = epochA) =
        FscpV2SafetyIdentityDto(
            ed25519PublicKeyBase64Url = b64Bytes(32),
            keyEpochId = epoch,
            mlDsa65PublicKeyBase64Url = b64Bytes(1952),
            userUuid = userUuid,
        )

    private fun bundleJson(userUuid: String = peerA, epoch: String = epochA): JsonObject =
        buildJsonObject {
            put("userUuid", userUuid)
            put("keyEpochId", epoch)
            putJsonObject("accountIdentity") {
                put("ed25519PublicKeyBase64Url", b64Bytes(32))
                put("mlDsa65PublicKeyBase64Url", b64Bytes(1952))
            }
        }

    private fun wireOf(obj: JsonObject): String {
        val encoded = Base64.getUrlEncoder().withoutPadding()
            .encodeToString(obj.toString().toByteArray(Charsets.UTF_8))
        return "fscp2:$encoded"
    }

    private fun conversation(
        content: String? = null,
        wire: String? = null,
        encryptedForMe: Boolean = false,
    ) = MessagesConversation(
        conversationUuid = "00000000-0000-4000-8000-000000000501",
        otherUserUuid = peerA,
        otherUsername = "konstantin",
        otherDisplayName = "Константин",
        lastMessageEncryptedForMe = encryptedForMe,
        lastMessageWire = wire,
        lastMessageContent = content,
    )

    private fun received(
        outcome: FscpV2ReceiveOutcome,
        plaintextJson: String? = null,
    ) = FscpV2ReceivedDto(
        requestId = 1L,
        outcome = outcome,
        plaintextJson = plaintextJson,
        rejection = null,
        identityVerdict = null,
        senderIdentity = null,
    )

    @Test
    fun `bootstrap status maps every bridge status`() {
        assertEquals(
            FscpBootstrapStatus.READY,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.Ready),
        )
        assertEquals(
            FscpBootstrapStatus.NOT_INITIALIZED,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.NotInitialized),
        )
        assertEquals(
            FscpBootstrapStatus.NEEDS_RESTORE,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.NeedsRestore),
        )
        assertEquals(
            FscpBootstrapStatus.WRONG_PASSWORD,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.WrongPassword),
        )
        assertEquals(
            FscpBootstrapStatus.BACKUP_NOT_FOUND,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.BackupNotFound),
        )
        assertEquals(
            FscpBootstrapStatus.KEY_MISMATCH,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.KeyMismatch),
        )
        assertEquals(
            FscpBootstrapStatus.ORPHAN_LOCAL_PROFILE,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.OrphanLocalProfile),
        )
        assertEquals(
            FscpBootstrapStatus.REGISTRATION_PENDING,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.RegistrationPending),
        )
        assertEquals(
            FscpBootstrapStatus.TRANSIENT_ERROR,
            fscpBootstrapStatusFromBridge(BridgeFscpBootstrapStatus.TransientError),
        )
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, FscpBootstrapStatus.fromWire("bogus"))
        assertEquals(FscpBootstrapStatus.WRONG_PASSWORD, FscpBootstrapStatus.fromWire(" wrong_password "))
    }

    @Test
    fun `banner copy and actions follow the RN status table`() {
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.needs_restore", FscpBannerAction.ENTER_PASSWORD),
            fscpBannerUi(FscpBootstrapStatus.NEEDS_RESTORE),
        )
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.wrong_password", FscpBannerAction.ENTER_PASSWORD),
            fscpBannerUi(FscpBootstrapStatus.WRONG_PASSWORD),
        )
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.key_mismatch", FscpBannerAction.ENTER_PASSWORD),
            fscpBannerUi(FscpBootstrapStatus.KEY_MISMATCH),
        )
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.orphan_local_profile", FscpBannerAction.PUBLISH),
            fscpBannerUi(FscpBootstrapStatus.ORPHAN_LOCAL_PROFILE),
        )
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.backup_not_found", FscpBannerAction.ENTER_PASSWORD),
            fscpBannerUi(FscpBootstrapStatus.BACKUP_NOT_FOUND),
        )
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.registration_pending", FscpBannerAction.RETRY),
            fscpBannerUi(FscpBootstrapStatus.REGISTRATION_PENDING),
        )
        assertNull(fscpBannerUi(FscpBootstrapStatus.READY))
        assertNull(fscpBannerUi(FscpBootstrapStatus.NOT_INITIALIZED))
        assertNull(fscpBannerUi(FscpBootstrapStatus.TRANSIENT_ERROR))
    }

    @Test
    fun `provisioning banner ownership and record rules match RN`() {
        for (state in listOf(
            FscpProvisioningState.NeedsBootstrap,
            FscpProvisioningState.Pending,
            FscpProvisioningState.Active,
            FscpProvisioningState.AlreadyActive,
            FscpProvisioningState.PasswordRequired,
        )) {
            assertTrue("$state owns encryption", fscpProvisioningOwnsEncryption(state))
        }
        for (state in listOf(
            FscpProvisioningState.Unknown,
            FscpProvisioningState.Unavailable,
            FscpProvisioningState.Failed("x", null),
        )) {
            assertFalse("$state must not own encryption", fscpProvisioningOwnsEncryption(state))
        }
        assertEquals(
            FscpBannerUi("mobile.chat.encryption.not_configured"),
            fscpProvisioningBanner(FscpProvisioningState.NeedsBootstrap),
        )
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.provisioning_pending", FscpBannerAction.CHECK),
            fscpProvisioningBanner(FscpProvisioningState.Pending),
        )
        assertEquals(
            FscpBannerUi("mobile.chat.encryption.need_password", FscpBannerAction.ENTER_PASSWORD),
            fscpProvisioningBanner(FscpProvisioningState.PasswordRequired),
        )
        assertNull(fscpProvisioningBanner(FscpProvisioningState.Active))
        assertNull(fscpProvisioningBanner(FscpProvisioningState.AlreadyActive))
        assertNull(fscpProvisioningBanner(FscpProvisioningState.Unavailable))

        assertEquals(
            FscpProvisioningState.Pending,
            fscpProvisioningRecord(FscpProvisioningState.Unavailable, FscpProvisioningState.Pending),
        )
        assertEquals(
            FscpProvisioningState.Active,
            fscpProvisioningRecord(FscpProvisioningState.Active, FscpProvisioningState.Unavailable),
        )
        assertEquals(
            FscpProvisioningState.Unknown,
            fscpProvisioningRecord(
                FscpProvisioningState.Unknown,
                FscpProvisioningState.Failed("x", "c"),
            ),
        )
        assertEquals(FscpProvisioningState.Pending, fscpProvisioningStateFor("pending"))
        assertEquals(FscpProvisioningState.AlreadyActive, fscpProvisioningStateFor("already-active"))
        assertEquals(
            FscpProvisioningState.Failed("deviceBundles", "code"),
            fscpProvisioningStateFor("failed", "deviceBundles", "code"),
        )
        assertEquals(FscpProvisioningState.Unknown, fscpProvisioningStateFor("other"))
    }

    @Test
    fun `list banner prefers v2 provisioning and auto-open only needs v1 password`() {
        val v2pending = FscpUiState(
            status = FscpBootstrapStatus.READY,
            provisioning = FscpProvisioningState.Pending,
        )
        assertEquals(
            fscpProvisioningBanner(FscpProvisioningState.Pending),
            fscpListBanner(v2pending),
        )
        assertFalse(fscpAutoOpenUnlock(v2pending))

        val legacyRestore = FscpUiState(status = FscpBootstrapStatus.NEEDS_RESTORE)
        assertEquals(fscpBannerUi(FscpBootstrapStatus.NEEDS_RESTORE), fscpListBanner(legacyRestore))
        assertTrue(fscpAutoOpenUnlock(legacyRestore))
        assertTrue(fscpAutoOpenUnlock(FscpUiState(status = FscpBootstrapStatus.WRONG_PASSWORD)))
        assertTrue(fscpAutoOpenUnlock(FscpUiState(status = FscpBootstrapStatus.BACKUP_NOT_FOUND)))
        assertFalse(fscpAutoOpenUnlock(FscpUiState(status = FscpBootstrapStatus.TRANSIENT_ERROR)))
        assertFalse(fscpAutoOpenUnlock(FscpUiState(status = FscpBootstrapStatus.KEY_MISMATCH)))

        val v2restore = FscpUiState(
            status = FscpBootstrapStatus.NEEDS_RESTORE,
            provisioning = FscpProvisioningState.PasswordRequired,
        )
        assertFalse(fscpAutoOpenUnlock(v2restore))
        assertEquals(
            fscpProvisioningBanner(FscpProvisioningState.PasswordRequired),
            fscpListBanner(v2restore),
        )
        val v2active = FscpUiState(
            status = FscpBootstrapStatus.NEEDS_RESTORE,
            provisioning = FscpProvisioningState.Active,
        )
        assertNull(fscpListBanner(v2active))
    }

    @Test
    fun `unlock sheet state machine covers submit busy close and errors`() {
        assertFalse(fscpUnlockSubmitEnabled(""))
        assertFalse(fscpUnlockSubmitEnabled("   "))
        assertTrue(fscpUnlockSubmitEnabled(" password "))
        assertTrue(fscpUnlockIsBusy(FscpUnlockUiState.Submitting))
        assertFalse(fscpUnlockIsBusy(FscpUnlockUiState.Idle))
        assertTrue(fscpUnlockShouldClose(FscpUnlockUiState.Success))
        assertFalse(fscpUnlockShouldClose(FscpUnlockUiState.Idle))
        assertNull(fscpUnlockErrorMessageKey(FscpUnlockUiState.Idle))

        assertEquals(
            FscpUnlockUiState.Success,
            fscpUnlockStateForOutcome(MessagesFscpOutcome.READY),
        )
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.wrong_password", retryable = true),
            fscpUnlockStateForOutcome(MessagesFscpOutcome.WRONG_PASSWORD),
        )
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.backup_not_found", retryable = true),
            fscpUnlockStateForOutcome(MessagesFscpOutcome.BACKUP_NOT_FOUND),
        )
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.failed", retryable = true),
            fscpUnlockStateForOutcome(MessagesFscpOutcome.FAILED),
        )
        assertEquals(
            "mobile.chat.unlock.network_error",
            fscpUnlockErrorMessageKey(fscpUnlockNetworkError()),
        )
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.no_user", retryable = false),
            fscpUnlockNoUserError(),
        )
        assertEquals(
            FscpUnlockUiState.Success,
            fscpUnlockStateForStatus(FscpBootstrapStatus.READY),
        )
        assertEquals(
            "mobile.chat.unlock.network_error",
            fscpUnlockErrorMessageKey(fscpUnlockStateForStatus(FscpBootstrapStatus.TRANSIENT_ERROR)),
        )
        assertEquals(
            "mobile.chat.unlock.wrong_password",
            fscpUnlockErrorMessageKey(fscpUnlockStateForStatus(FscpBootstrapStatus.WRONG_PASSWORD)),
        )
    }

    @Test
    fun `backup and bootstrap outcomes map to closed UI states`() {
        val restored = FscpV2BackupOutcomeDto(
            backupRevision = null,
            code = null,
            epochsApplied = 3L,
            ownerUserUuid = owner,
            requestId = 1L,
            status = FscpV2BackupOutcomeStatus.Restored,
        )
        assertEquals(FscpBackupUiState.Restored(3L), fscpBackupOutcomeUi(restored))
        assertEquals(FscpBootstrapStatus.READY, fscpStatusForBackup(FscpBackupUiState.Restored(3L)))
        assertEquals(FscpUnlockUiState.Success, fscpUnlockStateForBackup(FscpBackupUiState.Restored(3L)))

        val rotated = restored.copy(
            status = FscpV2BackupOutcomeStatus.Rotated,
            backupRevision = 7L,
            epochsApplied = null,
        )
        assertEquals(FscpBackupUiState.Rotated(7L), fscpBackupOutcomeUi(rotated))
        assertNull(fscpUnlockStateForBackup(FscpBackupUiState.Rotated(7L)))

        val missing = restored.copy(
            status = FscpV2BackupOutcomeStatus.Missing,
            epochsApplied = null,
        )
        assertEquals(FscpBackupUiState.Missing, fscpBackupOutcomeUi(missing))
        assertEquals(
            FscpBootstrapStatus.BACKUP_NOT_FOUND,
            fscpStatusForBackup(FscpBackupUiState.Missing),
        )
        assertEquals(
            "mobile.chat.unlock.backup_not_found",
            fscpUnlockErrorMessageKey(fscpUnlockStateForBackup(FscpBackupUiState.Missing)!!),
        )

        val wrong = restored.copy(
            status = FscpV2BackupOutcomeStatus.Rejected,
            code = FscpV2BackupOutcomeCode.Unreadable,
            epochsApplied = null,
        )
        val wrongUi = fscpBackupOutcomeUi(wrong)
        assertEquals(
            FscpBackupUiState.Rejected(
                code = "unreadable",
                messageKey = "mobile.chat.unlock.backup_unreadable",
            ),
            wrongUi,
        )
        assertEquals(FscpBootstrapStatus.NEEDS_RESTORE, fscpStatusForBackup(wrongUi))
        val malformed = fscpBackupOutcomeUi(
            wrong.copy(code = FscpV2BackupOutcomeCode.Malformed),
        ) as FscpBackupUiState.Rejected
        assertEquals("malformed", malformed.code)
        assertEquals("mobile.chat.unlock.failed", malformed.messageKey)
        assertNull(fscpStatusForBackup(malformed))
        assertEquals("revisionBelowWatermark", fscpBackupCodeName(FscpV2BackupOutcomeCode.RevisionBelowWatermark))
        assertEquals("unknown", fscpBackupCodeName(FscpV2BackupOutcomeCode.Unknown))
        assertNull(fscpBackupCodeName(null))

        val bootstrapped = FscpV2BootstrapOutcomeDto(
            code = null,
            newKeyEpochId = epochB,
            ownerUserUuid = owner,
            requestId = 2L,
            status = FscpV2BootstrapStatus.Bootstrapped,
        )
        assertEquals(
            FscpBootstrapOutcomeUi.Bootstrapped(epochB),
            fscpBootstrapOutcomeUi(bootstrapped),
        )
        assertEquals(
            FscpBootstrapOutcomeUi.Bootstrapped(null),
            fscpBootstrapOutcomeUi(bootstrapped.copy(newKeyEpochId = "  ")),
        )
        val rejected = bootstrapped.copy(
            status = FscpV2BootstrapStatus.Rejected,
            newKeyEpochId = null,
            code = FscpV2BootstrapOutcomeCode.IdentityConflict,
        )
        assertEquals(
            FscpBootstrapOutcomeUi.Rejected("identityConflict", "mobile.chat.unlock.failed"),
            fscpBootstrapOutcomeUi(rejected),
        )
        assertEquals("stepUpRequired", fscpBootstrapCodeName(FscpV2BootstrapOutcomeCode.StepUpRequired))
        assertEquals("unknown", fscpBootstrapCodeName(FscpV2BootstrapOutcomeCode.Unknown))
    }

    @Test
    fun `safety number formats 128 lowercase hex and status transitions`() {
        val formatted = fscpSafetyFormatNumber(" ${hex.trim()} ") as String
        assertEquals(16, formatted.split(" ").size)
        assertTrue(formatted.split(" ").all { it.length == 8 })
        assertNull(fscpSafetyFormatNumber("a".repeat(64)))
        assertNull(fscpSafetyFormatNumber(hex.uppercase()))
        assertNull(fscpSafetyFormatNumber("g".repeat(128)))
        assertNull(fscpSafetyFormatNumber(null))

        assertEquals(
            ThreadSafetyViewState.Error,
            fscpSafetyReadyState("bad", ThreadSafetyViewState.Idle),
        )
        val fresh = fscpSafetyReadyState(hex, ThreadSafetyViewState.Idle) as ThreadSafetyViewState.Ready
        assertEquals(formatted, fresh.groups)
        assertEquals(ThreadSafetyStatus.NEW, fresh.status)
        assertFalse(fresh.verified)

        assertEquals(fresh, fscpSafetyReadyState(hex, fresh))
        val changed = fscpSafetyReadyState(otherHex, fresh) as ThreadSafetyViewState.Ready
        assertEquals(ThreadSafetyStatus.CHANGED, changed.status)
        assertFalse(changed.verified)

        val verified = fscpSafetyVerify(fresh) as ThreadSafetyViewState.Ready
        assertEquals(ThreadSafetyStatus.UNCHANGED, verified.status)
        assertTrue(verified.verified)
        assertEquals(
            ThreadSafetyViewState.Unavailable(ThreadSafetyUnavailableReason.PARAMS),
            fscpSafetyVerify(ThreadSafetyViewState.Unavailable(ThreadSafetyUnavailableReason.PARAMS)),
        )
        assertEquals(
            ThreadSafetyViewState.Unavailable(ThreadSafetyUnavailableReason.OWN_IDENTITY),
            fscpSafetyUnavailable(ThreadSafetyUnavailableReason.OWN_IDENTITY),
        )
    }

    @Test
    fun `safety request guards blank params then peer then own identity`() {
        val conversation = "00000000-0000-4000-8000-000000000501"
        assertEquals(
            ThreadSafetyUnavailableReason.PARAMS,
            (fscpSafetyRequest(" ", null, null) as FscpSafetyRequestResult.Unavailable).reason,
        )
        assertEquals(
            ThreadSafetyUnavailableReason.PARAMS,
            (fscpSafetyRequest("   ", identity(), identity()) as FscpSafetyRequestResult.Unavailable).reason,
        )
        assertEquals(
            ThreadSafetyUnavailableReason.PARAMS,
            (fscpSafetyRequest("   ", null, null) as FscpSafetyRequestResult.Unavailable).reason,
        )
        assertEquals(
            ThreadSafetyUnavailableReason.PEER_IDENTITY,
            (fscpSafetyRequest(conversation, null, null) as FscpSafetyRequestResult.Unavailable).reason,
        )
        assertEquals(
            ThreadSafetyUnavailableReason.OWN_IDENTITY,
            (fscpSafetyRequest(conversation, null, identity(epoch = epochB)) as FscpSafetyRequestResult.Unavailable).reason,
        )
        val ready = fscpSafetyRequest(
            " $conversation ",
            identity(peerA, epochB),
            identity(peerB, epochA),
        ) as FscpSafetyRequestResult.Ready
        assertEquals(conversation, ready.request.conversationUuid)
        assertEquals(peerA, ready.request.first.userUuid)
        assertEquals(epochB, ready.request.first.keyEpochId)
        assertEquals(peerB, ready.request.second.userUuid)
        assertEquals(epochA, ready.request.second.keyEpochId)
    }

    @Test
    fun `identity warning merge dedupes caps and keeps only rebind`() {
        val first = FscpIdentityWarning(peerA, deviceA, FscpIdentityWarningKind.REBIND)
        val duplicateCase = first.copy(peerUserUuid = peerA.uppercase(), senderDeviceUuid = deviceA.uppercase())
        val merged = fscpMergeIdentityWarning(listOf(first), duplicateCase)
        assertEquals(listOf(first), merged)
        assertEquals(listOf(first), fscpMergeIdentityWarning(emptyList(), first))

        var capped = emptyList<FscpIdentityWarning>()
        for (index in 0 until 25) {
            capped = fscpMergeIdentityWarning(
                capped,
                FscpIdentityWarning(
                    peerUserUuid = "00000000-0000-4000-8000-0000000005%02d".format(index),
                    senderDeviceUuid = deviceA,
                    kind = FscpIdentityWarningKind.REBIND,
                ),
            )
        }
        assertEquals(FSCP_IDENTITY_WARNING_LIMIT, capped.size)

        assertEquals(
            emptyList<FscpIdentityWarning>(),
            fscpMergeIdentityVerdict(emptyList(), FscpIdentityVerdict.BOUND, peerA, deviceA),
        )
        assertEquals(
            emptyList<FscpIdentityWarning>(),
            fscpMergeIdentityVerdict(emptyList(), FscpIdentityVerdict.FIRST_CONTACT, peerA, deviceA),
        )
        assertEquals(
            emptyList<FscpIdentityWarning>(),
            fscpMergeIdentityVerdict(emptyList(), FscpIdentityVerdict.REBIND, " ", deviceA),
        )
        val rebind = fscpMergeIdentityVerdict(
            emptyList(),
            FscpIdentityVerdict.REBIND,
            peerA,
            deviceA,
            " Константин ",
        )
        assertEquals(
            listOf(
                FscpIdentityWarning(peerA, deviceA, FscpIdentityWarningKind.REBIND, "Константин"),
            ),
            rebind,
        )

        val other = FscpIdentityWarning(peerB, deviceB, FscpIdentityWarningKind.REBIND)
        assertEquals(listOf(first), fscpFilterIdentityWarnings(listOf(first, other), peerA))
        assertTrue(fscpFilterIdentityWarnings(listOf(first), " ").isEmpty())
        assertTrue(fscpIsIdentityWarningForPeer(first, peerA.uppercase()))
        assertFalse(fscpIsIdentityWarningForPeer(first, peerB))
        val third = FscpIdentityWarning(peerA, deviceB, FscpIdentityWarningKind.FIRST_CONTACT)
        assertEquals(
            listOf(first, other),
            fscpVisibleIdentityWarnings(listOf(first, other, third)),
        )
        assertEquals(
            "mobile.chat.safety.first_contact",
            fscpIdentityWarningTextKey(FscpIdentityWarningKind.FIRST_CONTACT),
        )
        assertEquals(
            "mobile.chat.safety.key_changed",
            fscpIdentityWarningTextKey(FscpIdentityWarningKind.REBIND),
        )
        assertEquals("собеседника", fscpIdentityWarningName("  ", "собеседника"))
        assertEquals("Константин", fscpIdentityWarningName(" Константин ", "собеседника"))
    }

    @Test
    fun `identity warning queue is owner scoped deduped capped and drainable`() {
        val queue = FscpIdentityWarningQueue()
        assertNull(queue.record(owner, FscpIdentityVerdict.BOUND, peerA, deviceA))
        assertNull(queue.record(owner, FscpIdentityVerdict.FIRST_CONTACT, peerA, deviceA))
        assertNull(queue.record(owner, FscpIdentityVerdict.REBIND, " ", deviceA))
        val recorded = queue.record(owner, FscpIdentityVerdict.REBIND, peerA.uppercase(), deviceA.uppercase())
        assertNotNull(recorded)
        assertNull(queue.record(owner, FscpIdentityVerdict.REBIND, peerA, deviceA))
        assertNotNull(queue.record(owner, FscpIdentityVerdict.REBIND, peerB, deviceB))
        assertTrue(queue.drain("other-owner").isEmpty())
        assertEquals(2, queue.drain(owner).size)
        assertTrue(queue.drain(owner).isEmpty())

        for (index in 0 until 22) {
            queue.record(
                owner,
                FscpIdentityVerdict.REBIND,
                "00000000-0000-4000-8000-0000000005%02d".format(index),
                deviceA,
            )
        }
        val drained = queue.drain(owner)
        assertEquals(FSCP_IDENTITY_WARNING_LIMIT, drained.size)
        queue.record(owner, FscpIdentityVerdict.REBIND, peerA, deviceA)
        queue.clear()
        assertTrue(queue.drain(owner).isEmpty())
    }

    @Test
    fun `wire helpers decode fixture sender facts and reject malformed input`() {
        assertTrue(fscpIsV2Wire(" fscp2:abc "))
        assertFalse(fscpIsV2Wire("fscp1:abc"))
        assertFalse(fscpIsV2Wire(null))
        assertTrue(fscpIsV1Wire(" fscp1:abc "))
        assertFalse(fscpIsV1Wire("fscp2:abc"))
        assertFalse(fscpIsV1Wire(null))
        assertTrue(fscpIsWire("fscp1:abc"))
        assertTrue(fscpIsWire("fscp2:abc"))
        assertFalse(fscpIsWire("plain"))
        assertFalse(fscpIsWire(null))

        val facts = fscpReadV2WireSenderFacts(MessagesFixture.FscpFixtureV2Wire)
        assertNotNull(facts)
        assertEquals(MessagesFixture.DashulyaUserUuid, facts!!.senderUserUuid)
        assertEquals("00000000-0000-4000-8000-000000000592", facts.senderDeviceUuid)
        assertNull(fscpReadV2WireSenderFacts("fscp2:not-base64!"))
        assertNull(fscpReadV2WireSenderFacts("fscp1:eyJzZW5kZXJVc2VyVXVpZCI6ImEifQ"))
        assertNull(fscpReadV2WireSenderFacts(wireOf(buildJsonObject { put("senderUserUuid", "a") })))
        assertNull(fscpReadV2WireSenderFacts(wireOf(buildJsonObject {
            put("senderUserUuid", "a")
            put("senderDeviceUuid", " ")
        })))
        assertNull(fscpReadV2WireSenderFacts("fscp2:"))
    }

    @Test
    fun `identity readers extract public identity from bundle and wire`() {
        val expected = identity()
        assertEquals(expected, fscpReadBundleIdentity(bundleJson()))
        assertNull(
            fscpReadBundleIdentity(
                bundleJson(userUuid = "00000000-0000-4000-8000-0000000005AB"),
            ),
        )
        assertNull(fscpReadBundleIdentity(bundleJson(epoch = "not-a-uuid")))
        val badKey = buildJsonObject {
            put("userUuid", peerA)
            put("keyEpochId", epochA)
            putJsonObject("accountIdentity") {
                put("ed25519PublicKeyBase64Url", b64Bytes(31))
                put("mlDsa65PublicKeyBase64Url", b64Bytes(1952))
            }
        }
        assertNull(fscpReadBundleIdentity(badKey))
        val paddedKey = buildJsonObject {
            put("userUuid", peerA)
            put("keyEpochId", epochA)
            putJsonObject("accountIdentity") {
                put("ed25519PublicKeyBase64Url", b64Bytes(32) + "=")
                put("mlDsa65PublicKeyBase64Url", b64Bytes(1952))
            }
        }
        assertNull(fscpReadBundleIdentity(paddedKey))
        assertNull(fscpReadBundleIdentity(buildJsonObject { put("userUuid", peerA) }))

        val wire = wireOf(buildJsonObject {
            put("senderUserUuid", peerA)
            put("senderDeviceKeyBundle", bundleJson())
        })
        assertEquals(expected, fscpReadWireSenderIdentity(wire))
        assertEquals(
            expected,
            fscpReadWireSenderIdentity(wireOf(buildJsonObject {
                put("senderDeviceKeyBundle", bundleJson())
            })),
        )
        assertNull(
            fscpReadWireSenderIdentity(wireOf(buildJsonObject {
                put("senderUserUuid", peerB)
                put("senderDeviceKeyBundle", bundleJson())
            })),
        )
        assertNull(fscpReadWireSenderIdentity("fscp1:${wire.removePrefix("fscp2:")}"))
        assertNull(fscpReadWireSenderIdentity(wireOf(buildJsonObject { put("senderDeviceKeyBundle", 1) })))
    }

    @Test
    fun `plaintext blocks parse to preview text and received outcome maps state`() {
        val plaintext = fscpTextPlaintextJson(" Привет ", "2025-12-20T12:00:00.000Z")
        assertEquals("Привет", fscpPreviewText(plaintext.toString()))
        val legacy = buildJsonObject {
            put("type", "text")
            put("body", " legacy body ")
        }
        assertEquals("legacy body", fscpPreviewText(legacy.toString()))
        val nonText = buildJsonObject {
            put("type", "blocks")
            put("version", 2)
        }
        assertNull(fscpPreviewText(nonText.toString()))
        assertNull(fscpPreviewText("not json"))
        assertNull(fscpPreviewText(""))
        assertNull(fscpPreviewText(null))

        assertEquals(
            FscpPreviewUiState.Ready("Привет"),
            fscpPreviewStateFromReceived(received(FscpV2ReceiveOutcome.Opened, plaintext.toString())),
        )
        assertEquals(
            FscpPreviewUiState.Ready("Привет"),
            fscpPreviewStateFromReceived(received(FscpV2ReceiveOutcome.Stored, plaintext.toString())),
        )
        assertEquals(
            FscpPreviewUiState.Failed,
            fscpPreviewStateFromReceived(received(FscpV2ReceiveOutcome.Opened, null)),
        )
        assertEquals(
            FscpPreviewUiState.Unavailable,
            fscpPreviewStateFromReceived(received(FscpV2ReceiveOutcome.Dropped)),
        )
        assertEquals(
            FscpPreviewUiState.Failed,
            fscpPreviewStateFromReceived(received(FscpV2ReceiveOutcome.Rejected)),
        )
        assertEquals(FscpPreviewStatus.READY, FscpPreviewUiState.Ready("x").flowStatus)
        assertEquals(FscpPreviewStatus.FAILED, FscpPreviewUiState.Failed.flowStatus)
    }

    @Test
    fun `conversation preview states resolve wire placeholders and overrides`() {
        assertEquals(
            FscpPreviewUiState.Passthrough,
            fscpConversationPreviewState(conversation(content = "hello")),
        )
        assertEquals(
            FscpPreviewUiState.Decrypting,
            fscpConversationPreviewState(conversation(encryptedForMe = true)),
        )
        assertEquals(
            FscpPreviewUiState.Passthrough,
            fscpConversationPreviewState(conversation()),
        )
        assertEquals(
            FscpPreviewUiState.Unavailable,
            fscpConversationPreviewState(
                conversation(wire = MessagesFixture.FscpFixtureV2Wire, encryptedForMe = true),
            ),
        )
        assertEquals(
            FscpPreviewUiState.Decrypting,
            fscpConversationPreviewState(conversation(wire = "fscp1:old-wire")),
        )
        assertEquals(
            FscpPreviewUiState.Ready("decoded"),
            fscpConversationPreviewState(
                conversation(wire = MessagesFixture.FscpFixtureV2Wire),
                resolved = FscpPreviewUiState.Ready("decoded"),
            ),
        )
        assertEquals(
            FscpPreviewUiState.Passthrough,
            fscpConversationPreviewState(
                conversation(content = "kept"),
                resolved = FscpPreviewUiState.Ready("ignored"),
            ),
        )

        assertEquals("mobile.messages.decrypting", FscpPreviewUiState.Decrypting.placeholderKey)
        assertEquals("mobile.chat.decrypt_unavailable", FscpPreviewUiState.Unavailable.placeholderKey)
        assertEquals("mobile.messages.decrypt_failed", FscpPreviewUiState.Failed.placeholderKey)
        assertEquals(
            "mobile.chat.message.own_other_device",
            FscpPreviewUiState.OwnOtherDevice.placeholderKey,
        )
        assertNull(FscpPreviewUiState.Ready("x").placeholderKey)
        assertNull(FscpPreviewUiState.Passthrough.placeholderKey)

        assertNull(fscpPreviewDisplay(null, FloraFallbackStrings))
        assertNull(fscpPreviewDisplay(FscpPreviewUiState.Passthrough, FloraFallbackStrings))
        assertEquals("decoded", fscpPreviewDisplay(FscpPreviewUiState.Ready("decoded"), FloraFallbackStrings))
        assertEquals(
            "mobile.messages.decrypting",
            fscpPreviewDisplay(FscpPreviewUiState.Decrypting, FloraFallbackStrings),
        )
    }

    @Test
    fun `receive request builder validates owner wire and sender facts`() {
        val wire = wireOf(buildJsonObject {
            put("senderUserUuid", peerA)
            put("senderDeviceUuid", deviceA)
        })
        assertNull(
            fscpBuildReceiveRequest(" ", wire, 100L),
        )
        assertNull(
            fscpBuildReceiveRequest(owner, "plain", 100L),
        )
        assertNull(
            fscpBuildReceiveRequest(owner, "fscp2:AAAA", 100L),
        )
        val request = fscpBuildReceiveRequest(owner, " $wire ", 100L)
        assertNotNull(request)
        assertEquals(owner, request!!.ownerUserUuid)
        assertEquals(wire, request.wire)
        assertEquals(peerA, request.senderUserUuid)
        assertEquals(deviceA, request.senderDeviceUuid)
        assertEquals(FscpV2SenderDeviceStatus.Active, request.senderDeviceStatus)
        assertEquals(100L, request.receivedAtUnixSeconds)
        assertEquals(0L, fscpBuildReceiveRequest(owner, wire, -5L)!!.receivedAtUnixSeconds)
        assertEquals(
            FscpIdentityVerdict.BOUND,
            fscpReceiveVerdict(FscpV2IdentityBindingVerdict.Bound),
        )
        assertEquals(
            FscpIdentityVerdict.FIRST_CONTACT,
            fscpReceiveVerdict(FscpV2IdentityBindingVerdict.FirstContact),
        )
        assertNull(fscpReceiveVerdict(null))
    }

    @Test
    fun `exact wire retry honours kernel action and local budgets`() {
        assertEquals(300L, fscpTransportBackoffMs(0))
        assertEquals(600L, fscpTransportBackoffMs(1))
        assertEquals(300L, fscpTransportBackoffMs(-1))
        assertEquals(
            FscpSendRetryAction.CLEAR_STORED,
            fscpSendRetryActionFromBridge(FscpV2SendRetryAction.ClearStored),
        )
        assertEquals(
            FscpSendRetryAction.RETRY_PERSISTED_WIRE,
            fscpSendRetryActionFromBridge(FscpV2SendRetryAction.RetryPersistedWire),
        )
        assertEquals(FscpSendRetryAction.REBUILD, fscpSendRetryActionFromBridge(FscpV2SendRetryAction.Rebuild))
        assertEquals(FscpSendRetryAction.FAIL, fscpSendRetryActionFromBridge(FscpV2SendRetryAction.Fail))
        assertEquals(
            FscpSendAttemptOutcome.ACKED,
            fscpSendAttemptOutcomeFromBridge(FscpV2SendAttemptOutcome.Acked),
        )
        assertEquals(
            FscpSendAttemptOutcome.TRANSPORT_FAILURE,
            fscpSendAttemptOutcomeFromBridge(FscpV2SendAttemptOutcome.TransportFailure),
        )
        assertEquals(
            FscpSendAttemptOutcome.RECIPIENTS_INCOMPLETE,
            fscpSendAttemptOutcomeFromBridge(FscpV2SendAttemptOutcome.RecipientsIncomplete),
        )
        assertEquals(
            FscpSendAttemptOutcome.MESSAGE_UUID_CONFLICT,
            fscpSendAttemptOutcomeFromBridge(FscpV2SendAttemptOutcome.MessageUuidConflict),
        )
        assertEquals(
            FscpSendAttemptOutcome.REJECTED,
            fscpSendAttemptOutcomeFromBridge(FscpV2SendAttemptOutcome.Rejected),
        )

        val retryDto = FscpV2SendRetryDto(
            requestId = 1L,
            action = FscpV2SendRetryAction.RetryPersistedWire,
            code = " ",
            messageUuid = "m1",
            newMessageUuid = " ",
            wire = "fscp2:wire",
        )
        val decision = fscpSendRetryDecision(retryDto)
        assertEquals(FscpSendRetryAction.RETRY_PERSISTED_WIRE, decision.action)
        assertNull(decision.code)
        assertNull(decision.newMessageUuid)
        assertEquals("fscp2:wire", decision.wire)
        assertEquals("m1", decision.messageUuid)

        assertEquals(
            FscpSendStep.UploadExactWire("fscp2:wire", 300L),
            fscpSendStep(decision, transportRetries = 0, rebuilds = 0),
        )
        assertEquals(
            FscpSendStep.UploadExactWire("fscp2:wire", 600L),
            fscpSendStep(decision, transportRetries = 1, rebuilds = 0),
        )
        assertEquals(
            FscpSendStep.Pending,
            fscpSendStep(decision, transportRetries = FSCP_SEND_MAX_TRANSPORT_RETRIES, rebuilds = 0),
        )
        assertEquals(
            FscpSendStep.Pending,
            fscpSendStep(decision.copy(wire = null), transportRetries = 0, rebuilds = 0),
        )

        val rebuild = FscpSendRetryDecision(
            action = FscpSendRetryAction.REBUILD,
            code = null,
            messageUuid = "m1",
            newMessageUuid = "m2",
            wire = null,
        )
        assertEquals(
            FscpSendStep.Rebuild("m2"),
            fscpSendStep(rebuild, transportRetries = 0, rebuilds = 0),
        )
        assertEquals(
            FscpSendStep.Failed("rebuild_limit"),
            fscpSendStep(rebuild, transportRetries = 0, rebuilds = FSCP_SEND_MAX_REBUILDS),
        )
        assertEquals(
            FscpSendStep.Rebuild("m2"),
            fscpSendStep(rebuild.copy(code = "code"), transportRetries = 0, rebuilds = 0),
        )
        assertEquals(
            FscpSendStep.Failed("code"),
            fscpSendStep(
                rebuild.copy(code = "code"),
                transportRetries = 0,
                rebuilds = FSCP_SEND_MAX_REBUILDS,
            ),
        )
        assertEquals(
            FscpSendStep.Failed("failed"),
            fscpSendStep(rebuild.copy(action = FscpSendRetryAction.FAIL), transportRetries = 0, rebuilds = 0),
        )
        assertEquals(
            FscpSendStep.Sent,
            fscpSendStep(rebuild.copy(action = FscpSendRetryAction.CLEAR_STORED), 0, 0),
        )

        assertEquals(
            FscpSendUiState.Sent("m1"),
            fscpSendUiState(FscpSendStep.Sent, "m1"),
        )
        assertEquals(
            FscpSendUiState.RetryWire("m1"),
            fscpSendUiState(FscpSendStep.UploadExactWire("w", 300L), "m1"),
        )
        assertEquals(
            FscpSendUiState.Rebuild("m1", "m2"),
            fscpSendUiState(FscpSendStep.Rebuild("m2"), "m1"),
        )
        assertEquals(
            FscpSendUiState.Pending("m1"),
            fscpSendUiState(FscpSendStep.Pending, "m1"),
        )
        assertEquals(
            FscpSendUiState.Failed("m1", "x", "mobile.chat.send.retry_failed"),
            fscpSendUiState(FscpSendStep.Failed("x"), "m1"),
        )
        assertEquals(
            "mobile.chat.send.peer_no_keys",
            fscpSendFailureMessageKey(FSCP_SEND_CODE_PEER_NO_KEYS),
        )
        assertEquals(
            "mobile.chat.send.retry_failed",
            fscpSendFailureMessageKey("fscp.v2.bundle:own-bundle"),
        )
        assertEquals("mobile.chat.send.retry_failed", fscpSendFailureMessageKey(null))
        assertEquals(
            FscpSendUiState.RetryWire("m1"),
            fscpSendUiStateFromRetry(retryDto),
        )
        assertEquals(
            FscpSendUiState.Pending("m1"),
            fscpSendUiStateFromRetry(retryDto, transportRetries = 2),
        )

        val request = fscpBuildSendRetryRequest(
            ownerUserUuid = owner,
            messageUuid = "m1",
            outcome = FscpSendAttemptOutcome.TRANSPORT_FAILURE,
            regeneratedMessageUuid = "m2",
        )
        assertEquals("m1", request.messageUuid)
        assertEquals(owner, request.ownerUserUuid)
        assertEquals("m2", request.regeneratedMessageUuid)
        assertEquals(FscpV2SendAttemptOutcome.TransportFailure, request.outcome)
    }

    @Test
    fun `device approval state machine only lets active devices sign`() {
        assertTrue(fscpApproverCanSign(FscpV2DeviceApproverStatus.Active))
        assertFalse(fscpApproverCanSign(FscpV2DeviceApproverStatus.Pending))
        assertFalse(fscpApproverCanSign(FscpV2DeviceApproverStatus.Revoked))

        var state: FscpDeviceApprovalUiState = FscpDeviceApprovalUiState.Idle
        state = fscpDeviceApprovalNext(state, FscpDeviceApprovalEvent.REQUESTED)
        assertEquals(FscpDeviceApprovalUiState.Pending, state)
        state = fscpDeviceApprovalNext(state, FscpDeviceApprovalEvent.APPROVAL_STARTED)
        assertEquals(FscpDeviceApprovalUiState.Approving, state)
        state = fscpDeviceApprovalNext(state, FscpDeviceApprovalEvent.SIGNED)
        assertEquals(FscpDeviceApprovalUiState.Approved, state)
        state = fscpDeviceApprovalNext(state, FscpDeviceApprovalEvent.FAILED)
        assertTrue(state is FscpDeviceApprovalUiState.Error)
        state = fscpDeviceApprovalNext(state, FscpDeviceApprovalEvent.RESET)
        assertEquals(FscpDeviceApprovalUiState.Idle, state)
    }

    @Test
    fun `thread lock and blocked copy follow provisioning and v1 statuses`() {
        val ready = FscpUiState(status = FscpBootstrapStatus.READY)
        assertFalse(fscpThreadLocked(ready))
        assertNull(fscpThreadBlockedTextKey(ready))

        val restore = FscpUiState(status = FscpBootstrapStatus.NEEDS_RESTORE)
        assertTrue(fscpThreadLocked(restore))
        assertEquals("mobile.chat.encryption.locked_hint", fscpThreadBlockedTextKey(restore))
        assertEquals(
            "mobile.chat.fscp.blocked_backup_not_found",
            fscpThreadBlockedTextKey(FscpUiState(status = FscpBootstrapStatus.BACKUP_NOT_FOUND)),
        )
        assertEquals(
            "mobile.chat.fscp.blocked_key_mismatch",
            fscpThreadBlockedTextKey(FscpUiState(status = FscpBootstrapStatus.KEY_MISMATCH)),
        )

        val pending = FscpUiState(
            status = FscpBootstrapStatus.NEEDS_RESTORE,
            provisioning = FscpProvisioningState.Pending,
        )
        assertTrue(fscpThreadLocked(pending))
        assertEquals("mobile.chat.fscp.blocked_pending", fscpThreadBlockedTextKey(pending))
        assertEquals(
            "mobile.chat.fscp.blocked_needs_bootstrap",
            fscpThreadBlockedTextKey(
                pending.copy(provisioning = FscpProvisioningState.NeedsBootstrap),
            ),
        )
        assertEquals(
            "mobile.chat.fscp.blocked_password_required",
            fscpThreadBlockedTextKey(
                pending.copy(provisioning = FscpProvisioningState.PasswordRequired),
            ),
        )
        assertEquals(
            "mobile.chat.encryption.locked_hint",
            fscpThreadBlockedTextKey(
                pending.copy(provisioning = FscpProvisioningState.Active),
                isGroupChat = true,
            ),
        )

        val v2active = pending.copy(provisioning = FscpProvisioningState.Active)
        assertFalse(fscpThreadLocked(v2active))
        val v2already = pending.copy(provisioning = FscpProvisioningState.AlreadyActive)
        assertFalse(fscpThreadLocked(v2already))
        assertFalse(
            fscpThreadLocked(
                FscpUiState(status = FscpBootstrapStatus.READY, provisioning = FscpProvisioningState.Active),
                isGroupChat = true,
            ),
        )
        assertTrue(
            fscpThreadLocked(
                FscpUiState(status = FscpBootstrapStatus.NEEDS_RESTORE, provisioning = FscpProvisioningState.Active),
                isGroupChat = true,
            ),
        )
        assertTrue(fscpThreadLocked(restore, isGroupChat = true))
        assertNull(fscpThreadBlockedTextKey(v2active))

        assertEquals(
            "mobile.messages.decrypt_failed",
            fscpDecryptFailHintKey(pending),
        )
        assertEquals(
            "mobile.chat.fscp.blocked_decrypt_fail",
            fscpDecryptFailHintKey(restore),
        )
    }

    @Test
    fun `unresolved initial check hides keys prompts and stays locked on a stale ready`() {
        val checking = FscpUiState(
            status = FscpBootstrapStatus.READY,
            provisioning = FscpProvisioningState.Unavailable,
            initialCheck = FscpInitialCheck.CHECKING,
        )
        // A frame that publishes READY must not unlock compose or claim anything either.
        assertNull(fscpListBanner(checking))
        assertNull(fscpInitialCheckGuidance(checking))
        assertNull(fscpThreadBlockedTextKey(checking))
        assertNull(fscpThreadBlockedTextKey(checking, isGroupChat = true))
        assertFalse(fscpAutoOpenUnlock(checking))
        assertFalse(fscpEncryptionReady(checking))
        assertTrue(fscpThreadLocked(checking))
        assertEquals(FSCP_READINESS_LOCKED, fscpReadinessKey(checking))
        assertTrue(fscpInterimEventDropped(checking))

        // A confirmed v2 verdict arriving as an interim frame is still not ready.
        val interimActive = checking.copy(provisioning = FscpProvisioningState.Active)
        assertFalse(fscpEncryptionReady(interimActive))
        assertNull(fscpListBanner(interimActive))

        // Settled and explicitly constructed states keep the legacy v1 rules.
        val settled = FscpUiState(status = FscpBootstrapStatus.NEEDS_RESTORE)
        assertEquals(FscpInitialCheck.SETTLED, settled.initialCheck)
        assertFalse(fscpInterimEventDropped(settled))
        assertEquals(fscpBannerUi(FscpBootstrapStatus.NEEDS_RESTORE), fscpListBanner(settled))
        assertTrue(fscpAutoOpenUnlock(settled))
        assertTrue(fscpEncryptionReady(FscpUiState(status = FscpBootstrapStatus.READY)))
        assertEquals(FSCP_READINESS_LEGACY, fscpReadinessKey(FscpUiState(status = FscpBootstrapStatus.READY)))
    }

    @Test
    fun `failed initial check answers retry guidance instead of a keys prompt`() {
        val failed = FscpUiState(
            status = FscpBootstrapStatus.NEEDS_RESTORE,
            provisioning = FscpProvisioningState.Unavailable,
            initialCheck = FscpInitialCheck.FAILED,
        )
        assertEquals(
            FscpBannerUi("mobile.chat.unlock.network_error", FscpBannerAction.CHECK),
            fscpListBanner(failed),
        )
        assertEquals("mobile.chat.unlock.network_error", fscpThreadBlockedTextKey(failed))
        assertFalse(fscpAutoOpenUnlock(failed))
        assertFalse(fscpEncryptionReady(failed))
        assertTrue(fscpThreadLocked(failed))
        assertEquals(FSCP_READINESS_LOCKED, fscpReadinessKey(failed))

        val noUser = failed.copy(initialCheck = FscpInitialCheck.NO_USER)
        assertEquals(FscpBannerUi("mobile.chat.unlock.no_user"), fscpListBanner(noUser))
        assertEquals("mobile.chat.unlock.no_user", fscpThreadBlockedTextKey(noUser))
        assertFalse(fscpAutoOpenUnlock(noUser))
        assertFalse(fscpEncryptionReady(noUser))
    }

    @Test
    fun `settled check keeps confirmed failures and the refresh verdict rule`() {
        // Confirmed verdicts are never masked by an earlier check: their own guidance returns.
        val passwordRequired = FscpUiState(
            status = FscpBootstrapStatus.NEEDS_RESTORE,
            provisioning = FscpProvisioningState.PasswordRequired,
            initialCheck = FscpInitialCheck.SETTLED,
        )
        assertEquals(
            fscpProvisioningBanner(FscpProvisioningState.PasswordRequired),
            fscpListBanner(passwordRequired),
        )
        assertEquals(
            "mobile.chat.fscp.blocked_password_required",
            fscpThreadBlockedTextKey(passwordRequired),
        )
        assertEquals(
            fscpProvisioningBanner(FscpProvisioningState.Pending),
            fscpListBanner(passwordRequired.copy(provisioning = FscpProvisioningState.Pending)),
        )
        assertEquals(
            "mobile.chat.unlock.backup_unreadable",
            fscpThreadBlockedTextKey(
                passwordRequired.copy(
                    backup = FscpBackupUiState.Rejected(
                        "unreadable",
                        "mobile.chat.unlock.backup_unreadable",
                    ),
                ),
            ),
        )

        // One refresh pass: only a v2 verdict that owns encryption, a v1 READY or (without a live
        // provisioner) a real v1 answer settles it.
        assertEquals(
            FscpInitialCheck.SETTLED,
            fscpInitialCheckAfterRefresh(
                current = FscpInitialCheck.CHECKING,
                v1Status = FscpBootstrapStatus.READY,
                provisioning = FscpProvisioningState.Unavailable,
                hasProvisioner = false,
            ),
        )
        assertEquals(
            FscpInitialCheck.SETTLED,
            fscpInitialCheckAfterRefresh(
                current = FscpInitialCheck.CHECKING,
                v1Status = FscpBootstrapStatus.NEEDS_RESTORE,
                provisioning = FscpProvisioningState.PasswordRequired,
                hasProvisioner = true,
            ),
        )
        // A live provisioner without a v2 verdict never accepts a v1 `needs_restore`.
        assertEquals(
            FscpInitialCheck.FAILED,
            fscpInitialCheckAfterRefresh(
                current = FscpInitialCheck.CHECKING,
                v1Status = FscpBootstrapStatus.NEEDS_RESTORE,
                provisioning = FscpProvisioningState.Unavailable,
                hasProvisioner = true,
            ),
        )
        assertEquals(
            FscpInitialCheck.FAILED,
            fscpInitialCheckAfterRefresh(
                current = FscpInitialCheck.CHECKING,
                v1Status = FscpBootstrapStatus.NEEDS_RESTORE,
                provisioning = FscpProvisioningState.Failed("epoch", null),
                hasProvisioner = true,
            ),
        )
        // Legacy keys stay usable even when the v2 answer is missing.
        assertEquals(
            FscpInitialCheck.SETTLED,
            fscpInitialCheckAfterRefresh(
                current = FscpInitialCheck.CHECKING,
                v1Status = FscpBootstrapStatus.READY,
                provisioning = FscpProvisioningState.Failed("epoch", null),
                hasProvisioner = true,
            ),
        )
        // The plain v1 path (no provisioner) keeps settling on a real answer and retrying on none.
        assertEquals(
            FscpInitialCheck.SETTLED,
            fscpInitialCheckAfterRefresh(
                current = FscpInitialCheck.CHECKING,
                v1Status = FscpBootstrapStatus.NEEDS_RESTORE,
                provisioning = FscpProvisioningState.Unavailable,
                hasProvisioner = false,
            ),
        )
        assertEquals(
            FscpInitialCheck.FAILED,
            fscpInitialCheckAfterRefresh(
                current = FscpInitialCheck.CHECKING,
                v1Status = null,
                provisioning = FscpProvisioningState.Unavailable,
                hasProvisioner = false,
            ),
        )
        // A settled check never reopens, so a later transient miss cannot hide guidance.
        assertEquals(
            FscpInitialCheck.SETTLED,
            fscpInitialCheckAfterRefresh(
                current = FscpInitialCheck.SETTLED,
                v1Status = null,
                provisioning = FscpProvisioningState.Unavailable,
                hasProvisioner = true,
            ),
        )
    }

    @Test
    fun `peer wire selector scans oldest-first rows from newest to oldest`() {
        val older = "fscp2:older"
        val newer = "fscp2:newer"
        assertEquals(
            newer,
            fscpSelectPeerWireOldestFirst(
                listOf(
                    true to "fscp2:own",
                    false to older,
                    false to "plain",
                    false to " $newer ",
                ),
            ),
        )
        assertEquals(
            older,
            fscpSelectPeerWireOldestFirst(listOf(false to older, true to newer)),
        )
        assertNull(fscpSelectPeerWireOldestFirst(listOf(true to newer, false to "fscp1:x")))
        assertNull(fscpSelectPeerWireOldestFirst(emptyList()))
    }

    @Test
    fun `preview flow status carries no plaintext`() {
        assertEquals(FscpPreviewStatus.PASSTHROUGH, FscpPreviewUiState.Passthrough.flowStatus)
        assertEquals(FscpPreviewStatus.DECRYPTING, FscpPreviewUiState.Decrypting.flowStatus)
        assertEquals(FscpPreviewStatus.READY, FscpPreviewUiState.Ready("secret").flowStatus)
        assertEquals(FscpPreviewStatus.UNAVAILABLE, FscpPreviewUiState.Unavailable.flowStatus)
        assertEquals(FscpPreviewStatus.FAILED, FscpPreviewUiState.Failed.flowStatus)
        assertEquals(FscpPreviewStatus.OWN_OTHER_DEVICE, FscpPreviewUiState.OwnOtherDevice.flowStatus)
        val state = FscpUiState(preview = FscpPreviewUiState.Ready("secret").flowStatus)
        assertFalse(state.toString().contains("secret"))
        assertFalse(state.toString().contains("password"))
    }

    @Test
    fun `encryption ready and unlock verdict follow provisioning states`() {
        assertTrue(fscpEncryptionReady(FscpUiState(status = FscpBootstrapStatus.READY)))
        assertTrue(fscpEncryptionReady(FscpUiState(provisioning = FscpProvisioningState.Active)))
        assertTrue(fscpEncryptionReady(FscpUiState(provisioning = FscpProvisioningState.AlreadyActive)))
        assertFalse(
            fscpEncryptionReady(
                FscpUiState(
                    status = FscpBootstrapStatus.NEEDS_RESTORE,
                    provisioning = FscpProvisioningState.Pending,
                ),
            ),
        )
        assertFalse(
            fscpEncryptionReady(
                FscpUiState(
                    status = FscpBootstrapStatus.NEEDS_RESTORE,
                    provisioning = FscpProvisioningState.PasswordRequired,
                ),
            ),
        )

        assertEquals(
            FscpUnlockUiState.Success,
            fscpUnlockStateForProvisioning(FscpProvisioningState.Active),
        )
        assertEquals(
            FscpUnlockUiState.Success,
            fscpUnlockStateForProvisioning(FscpProvisioningState.AlreadyActive),
        )
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.backup_not_found", retryable = true),
            fscpUnlockStateForProvisioning(FscpProvisioningState.Failed("backup", "missing")),
        )
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.backup_unreadable", retryable = true),
            fscpUnlockStateForProvisioning(FscpProvisioningState.Failed("backup", "unreadable")),
        )
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.failed", retryable = true),
            fscpUnlockStateForProvisioning(FscpProvisioningState.Failed("enroll", "bundle")),
        )
    }

    @Test
    fun `unreadable backup records as password required but keeps the raw verdict for the sheet`() {
        // A v2 backup that fails to open under the account password is still a definitive v2
        // pending device, so the recorder normalizes that precise failure to PasswordRequired.
        assertEquals(
            FscpProvisioningState.PasswordRequired,
            fscpProvisioningRecord(
                FscpProvisioningState.Unavailable,
                FscpProvisioningState.Failed("backup", "unreadable"),
            ),
        )
        // Other backup failures keep the existing record rule and never masquerade as v2 verdicts.
        assertEquals(
            FscpProvisioningState.Pending,
            fscpProvisioningRecord(
                FscpProvisioningState.Pending,
                FscpProvisioningState.Failed("backup", "missing"),
            ),
        )
        assertEquals(
            FscpProvisioningState.Unavailable,
            fscpProvisioningRecord(
                FscpProvisioningState.Unavailable,
                FscpProvisioningState.Failed("backup", "malformed"),
            ),
        )
        // The raw verdict still drives the unlock sheet: the backup did not open, which is never
        // reported as a wrong account password on the v2 path.
        assertEquals(
            FscpUnlockUiState.Error("mobile.chat.unlock.backup_unreadable", retryable = true),
            fscpUnlockStateForProvisioning(FscpProvisioningState.Failed("backup", "unreadable")),
        )
    }

    @Test
    fun `unreadable v2 backup answers with its own copy and keeps v1 wrong password`() {
        val unreadable = FscpUiState(
            status = FscpBootstrapStatus.NEEDS_RESTORE,
            provisioning = FscpProvisioningState.PasswordRequired,
            backup = FscpBackupUiState.Rejected("unreadable", "mobile.chat.unlock.backup_unreadable"),
        )
        assertTrue(fscpBackupUnreadable(unreadable))
        // Specific copy with the same password action: no stale "log in again" row.
        assertEquals(
            FscpBannerUi("mobile.chat.unlock.backup_unreadable", FscpBannerAction.ENTER_PASSWORD),
            fscpListBanner(unreadable),
        )
        assertEquals("mobile.chat.unlock.backup_unreadable", fscpThreadBlockedTextKey(unreadable))

        // Without that verdict both surfaces keep the plain password prompt.
        val plain = unreadable.copy(backup = FscpBackupUiState.Idle)
        assertFalse(fscpBackupUnreadable(plain))
        assertEquals(
            fscpProvisioningBanner(FscpProvisioningState.PasswordRequired),
            fscpListBanner(plain),
        )
        assertEquals("mobile.chat.fscp.blocked_password_required", fscpThreadBlockedTextKey(plain))

        // The raw provisioning verdict maps to the same rejection state, so a refresh alone is
        // enough even without an FFI event stream.
        assertEquals(
            FscpBackupUiState.Rejected("unreadable", "mobile.chat.unlock.backup_unreadable"),
            fscpBackupStateForProvisioning(FscpProvisioningState.Failed("backup", "unreadable")),
        )
        assertNull(fscpBackupStateForProvisioning(FscpProvisioningState.Failed("backup", "missing")))
        assertNull(fscpBackupStateForProvisioning(FscpProvisioningState.PasswordRequired))
        assertTrue(
            fscpBackupUnreadable(
                plain.copy(provisioning = FscpProvisioningState.Failed("backup", "unreadable")),
            ),
        )

        // A later success drops the stale copy: an active device is never told it is unreadable.
        val recovered = unreadable.copy(provisioning = FscpProvisioningState.Active)
        assertNull(fscpListBanner(recovered))
        assertNull(fscpThreadBlockedTextKey(recovered))

        // A newer authoritative verdict is never overridden by the stale rejection either.
        for (verdict in listOf(
            FscpProvisioningState.Pending,
            FscpProvisioningState.NeedsBootstrap,
        )) {
            val newer = unreadable.copy(provisioning = verdict)
            assertFalse(fscpBackupUnreadable(newer))
            assertEquals(fscpProvisioningBanner(verdict), fscpListBanner(newer))
        }
        assertEquals(
            "mobile.chat.fscp.blocked_pending",
            fscpThreadBlockedTextKey(unreadable.copy(provisioning = FscpProvisioningState.Pending)),
        )
        // Group threads follow the same effective verdict, keep the v1 lock rule.
        assertEquals(
            "mobile.chat.unlock.backup_unreadable",
            fscpThreadBlockedTextKey(unreadable, isGroupChat = true),
        )
        assertEquals(
            "mobile.chat.fscp.blocked_pending",
            fscpThreadBlockedTextKey(
                unreadable.copy(provisioning = FscpProvisioningState.Pending),
                isGroupChat = true,
            ),
        )
        assertFalse(
            fscpThreadLocked(
                unreadable.copy(
                    status = FscpBootstrapStatus.READY,
                    provisioning = FscpProvisioningState.Active,
                ),
                isGroupChat = true,
            ),
        )

        // v1 and unrelated wrong-password semantics stay exactly as they were.
        assertEquals(
            FscpBootstrapStatus.WRONG_PASSWORD,
            fscpStatusForBackup(
                FscpBackupUiState.Rejected("unreadable", "mobile.chat.unlock.wrong_password"),
            ),
        )
        assertFalse(
            fscpBackupUnreadable(
                plain.copy(
                    backup = FscpBackupUiState.Rejected(
                        "unreadable",
                        "mobile.chat.unlock.wrong_password",
                    ),
                ),
            ),
        )
        assertEquals(
            FscpBannerUi("mobile.messages.fscp.wrong_password", FscpBannerAction.ENTER_PASSWORD),
            fscpListBanner(FscpUiState(status = FscpBootstrapStatus.WRONG_PASSWORD)),
        )
        assertEquals(
            "mobile.chat.encryption.locked_hint",
            fscpThreadBlockedTextKey(FscpUiState(status = FscpBootstrapStatus.WRONG_PASSWORD)),
        )
    }

    @Test
    fun `stale legacy ready defers to authoritative password required`() {
        val staleReady = FscpUiState(
            status = FscpBootstrapStatus.READY,
            provisioning = FscpProvisioningState.PasswordRequired,
        )
        // Authoritative v2 PasswordRequired overrides a stale legacy READY: not ready, thread locked.
        assertFalse(fscpEncryptionReady(staleReady))
        assertTrue(fscpThreadLocked(staleReady))
        assertEquals(
            "mobile.chat.fscp.blocked_password_required",
            fscpThreadBlockedTextKey(staleReady),
        )
        // An active v2 device still unlocks, and legacy READY with no v2 verdict stays ready.
        val activeReady = FscpUiState(
            status = FscpBootstrapStatus.READY,
            provisioning = FscpProvisioningState.Active,
        )
        assertTrue(fscpEncryptionReady(activeReady))
        assertFalse(fscpThreadLocked(activeReady))
        assertTrue(fscpEncryptionReady(FscpUiState(status = FscpBootstrapStatus.READY)))
        assertFalse(fscpThreadLocked(FscpUiState(status = FscpBootstrapStatus.READY)))
        // Group behavior is unchanged: only a v1 READY status unlocks the group.
        assertFalse(fscpThreadLocked(staleReady, isGroupChat = true))
        assertTrue(
            fscpThreadLocked(
                FscpUiState(
                    status = FscpBootstrapStatus.NEEDS_RESTORE,
                    provisioning = FscpProvisioningState.PasswordRequired,
                ),
                isGroupChat = true,
            ),
        )
    }

    @Test
    fun `readiness key separates legacy ready from v2 active and ignores active aliases`() {
        assertEquals(
            FSCP_READINESS_LOCKED,
            fscpReadinessKey(FscpUiState(status = FscpBootstrapStatus.NOT_INITIALIZED)),
        )
        assertEquals(
            FSCP_READINESS_LEGACY,
            fscpReadinessKey(FscpUiState(status = FscpBootstrapStatus.READY)),
        )
        // An authoritative non-active v2 verdict over a stale legacy READY is still locked.
        assertEquals(
            FSCP_READINESS_LOCKED,
            fscpReadinessKey(
                FscpUiState(
                    status = FscpBootstrapStatus.READY,
                    provisioning = FscpProvisioningState.PasswordRequired,
                ),
            ),
        )
        // Both active spellings share one source: Active -> AlreadyActive must not reload.
        val active = FscpUiState(
            status = FscpBootstrapStatus.NEEDS_RESTORE,
            provisioning = FscpProvisioningState.Active,
        )
        val already = active.copy(provisioning = FscpProvisioningState.AlreadyActive)
        assertEquals(FSCP_READINESS_V2_ACTIVE, fscpReadinessKey(active))
        assertEquals(FSCP_READINESS_V2_ACTIVE, fscpReadinessKey(already))
        // A post-sync v2 activation landing after a legacy READY is a real source change.
        assertTrue(fscpEncryptionReady(FscpUiState(status = FscpBootstrapStatus.READY)))
        assertNotEquals(
            fscpReadinessKey(FscpUiState(status = FscpBootstrapStatus.READY)),
            fscpReadinessKey(active.copy(status = FscpBootstrapStatus.READY)),
        )
        // Non-ready provisioning stays locked regardless of a legacy READY.
        assertEquals(
            FSCP_READINESS_LOCKED,
            fscpReadinessKey(
                FscpUiState(status = FscpBootstrapStatus.READY, provisioning = FscpProvisioningState.Pending),
            ),
        )
    }

    @Test
    fun `dm thread lock is the inverse of encryption readiness and groups keep v1 rule`() {
        val states = listOf(
            FscpUiState(status = FscpBootstrapStatus.READY),
            FscpUiState(status = FscpBootstrapStatus.NEEDS_RESTORE),
            FscpUiState(
                status = FscpBootstrapStatus.READY,
                provisioning = FscpProvisioningState.PasswordRequired,
            ),
            FscpUiState(
                status = FscpBootstrapStatus.NEEDS_RESTORE,
                provisioning = FscpProvisioningState.Pending,
            ),
            FscpUiState(provisioning = FscpProvisioningState.Active),
            FscpUiState(provisioning = FscpProvisioningState.AlreadyActive),
        )
        states.forEach { state ->
            assertEquals(!fscpEncryptionReady(state), fscpThreadLocked(state))
        }
        // Groups are unchanged: only a v1 READY status unlocks, regardless of an active v2 device.
        assertFalse(
            fscpThreadLocked(
                FscpUiState(status = FscpBootstrapStatus.READY, provisioning = FscpProvisioningState.Active),
                isGroupChat = true,
            ),
        )
        assertTrue(
            fscpThreadLocked(
                FscpUiState(
                    status = FscpBootstrapStatus.NEEDS_RESTORE,
                    provisioning = FscpProvisioningState.Active,
                ),
                isGroupChat = true,
            ),
        )
    }
}
