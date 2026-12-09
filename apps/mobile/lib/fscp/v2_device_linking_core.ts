/**
 * Pure app-level v2 device-linking core.
 *
 * The host service (`createV2DeviceHost`) takes fully assembled enrollment inputs: a device UUID,
 * one signed pre-key id and the one-time pre-key pool. This core supplies those inputs from an
 * injected device-UUID provider and a pre-key id generator, validates them before any host call
 * and returns the host verdicts unchanged.
 *
 * The v2 kernel pins UUIDv4 for `recipientSignedPreKeyId` and `recipientOneTimePreKeyId`
 * (`fscp_core/src/v2/envelope.rs::uuid_field(..., 4)`), so the default generator is
 * `floraNewUuidV4`; `floraNewUuid` is v7 and must not be used for pre-key ids. Storage, retries,
 * caching and active-bundle construction stay outside this layer.
 */

import {
  FSCP_V2_ENROLLMENT_OPK_COUNT,
  type FscpV2EnrollmentOutcome,
} from "../../modules/flora_client_ffi/src/v2_enrollment";
import type { FscpV2ActivationOutcome } from "../../modules/flora_client_ffi/src/v2_activation";
import { FscpV2HostError } from "../../modules/flora_client_ffi/src/v2_host";
import { floraNewUuidV4 } from "../flora_uuid";
import type { V2DeviceHost } from "./v2_device_host";

/** Device UUID source plus the pre-key id generator; the default generator mints UUIDv4. */
export type V2DeviceLinkingDeps = Readonly<{
  deviceUuid: () => string;
  newPreKeyId?: () => string;
}>;

/** App-level linking surface: one enrollment attempt and one activation attempt. */
export type V2DeviceLinking = Readonly<{
  enrollThisDevice(ownerUserUuid: string): Promise<FscpV2EnrollmentOutcome>;
  activateThisDevice(
    params: Readonly<{ ownerUserUuid: string; keyEpochId: string }>,
  ): Promise<FscpV2ActivationOutcome>;
}>;

function malformed(detail: string): FscpV2HostError {
  return new FscpV2HostError(`flora-client-ffi: ${detail}`);
}

function requireNonBlankString(value: unknown, field: string): void {
  if (typeof value !== "string" || value.trim().length === 0) {
    throw malformed(`device linking requires a non-empty ${field}`);
  }
}

type GeneratedPreKeyIds = Readonly<{
  signedPreKeyId: string;
  oneTimePreKeyIds: string[];
}>;

/**
 * Generate the signed pre-key id and the one-time pool, then require all 17 ids to be distinct.
 *
 * A collision fails as {@link FscpV2HostError} instead of retrying, so a broken generator cannot
 * loop forever. The signed id is part of the same uniqueness set, so it never enters the pool.
 * Uniqueness compares trimmed lowercase ids, matching the enrollment validator.
 */
function generatePreKeyIds(newPreKeyId: () => string): GeneratedPreKeyIds {
  const signedPreKeyId = newPreKeyId();
  const oneTimePreKeyIds = Array.from({ length: FSCP_V2_ENROLLMENT_OPK_COUNT }, () =>
    newPreKeyId(),
  );

  const seen = new Set<string>();
  [signedPreKeyId, ...oneTimePreKeyIds].forEach((id, index) => {
    const normalized = id.trim().toLowerCase();
    if (normalized.length === 0) {
      throw malformed(`pre-key generator returned a blank id at position ${index}`);
    }
    if (seen.has(normalized)) {
      throw malformed(`pre-key generator returned the duplicate id ${id}`);
    }
    seen.add(normalized);
  });

  return { signedPreKeyId, oneTimePreKeyIds };
}

/**
 * Bind the linker to the host service.
 *
 * Enrollment validates the owner and the provided device UUID, generates the 17 pre-key ids,
 * forwards exactly one `enrollDevice` call and returns its outcome. Activation validates the
 * owner, the epoch and the provided device UUID, forwards exactly one `activateDevice` call and
 * returns its outcome. Provider and host errors are not caught, so they reject the attempt
 * unchanged.
 */
export function createV2DeviceLinking(
  host: Pick<V2DeviceHost, "enrollDevice" | "activateDevice">,
  deps: V2DeviceLinkingDeps,
): V2DeviceLinking {
  const newPreKeyId = deps.newPreKeyId ?? floraNewUuidV4;

  const enrollThisDevice = async (
    ownerUserUuid: string,
  ): Promise<FscpV2EnrollmentOutcome> => {
    requireNonBlankString(ownerUserUuid, "ownerUserUuid");
    const deviceUuid = deps.deviceUuid();
    requireNonBlankString(deviceUuid, "deviceUuid");

    const { signedPreKeyId, oneTimePreKeyIds } = generatePreKeyIds(newPreKeyId);
    return host.enrollDevice({ ownerUserUuid, deviceUuid, signedPreKeyId, oneTimePreKeyIds });
  };

  const activateThisDevice = async (
    params: Readonly<{ ownerUserUuid: string; keyEpochId: string }>,
  ): Promise<FscpV2ActivationOutcome> => {
    requireNonBlankString(params.ownerUserUuid, "ownerUserUuid");
    requireNonBlankString(params.keyEpochId, "keyEpochId");
    const deviceUuid = deps.deviceUuid();
    requireNonBlankString(deviceUuid, "deviceUuid");

    return host.activateDevice({
      ownerUserUuid: params.ownerUserUuid,
      deviceUuid,
      keyEpochId: params.keyEpochId,
    });
  };

  return { enrollThisDevice, activateThisDevice };
}
