/**
 * Host composition of the v2 device enrollment, approval and activation choreographers.
 *
 * Binds the portable choreographers (`createFscpV2Enrollment`, `createFscpV2Approval`,
 * `createFscpV2Activation`) to the host HTTP adapters of this app: `authFetch`-backed reads and
 * writes by default, or the injected `fetchImpl` / `enrollmentApi` / `approvalApi` /
 * `activationApi` in tests and other transports. This layer owns no ids, retries, caching or
 * storage and builds no active bundle: it only wires the three ports and exposes their `enroll` /
 * `approve` / `activate` verdicts unchanged.
 *
 * The portable modules are imported by their source files, never through `index.ts`, so the
 * composition stays free of Expo and runs in node vitest and inside Hermes.
 */

import {
  createFscpV2Approval,
  type FscpV2ApproveApi,
  type FscpV2ApproveOutcome,
  type FscpV2ApproveParams,
} from "../../modules/flora_client_ffi/src/v2_approve";
import {
  createFscpV2Activation,
  type FscpV2ActivationApi,
  type FscpV2ActivationOutcome,
  type FscpV2ActivationParams,
} from "../../modules/flora_client_ffi/src/v2_activation";
import {
  createFscpV2Enrollment,
  type FscpV2EnrollmentApi,
  type FscpV2EnrollmentOutcome,
  type FscpV2EnrollmentParams,
} from "../../modules/flora_client_ffi/src/v2_enrollment";
import type { FscpV2Commands } from "../../modules/flora_client_ffi/src/v2";
import {
  getV2DeviceApproval,
  putV2ActiveBundle,
  type V2ActivationFetch,
} from "./v2_activation_api";
import {
  getV2ActiveDevices,
  postV2DeviceApproval,
  type V2ApproveFetch,
} from "./v2_approve_api";
import {
  getV2EnrollmentPrimaryEpoch,
  putV2PendingBundle,
  type V2EnrollmentFetch,
} from "./v2_enrollment_api";

export type {
  FscpV2ActivationOutcome,
  FscpV2ActivationParams,
  FscpV2ApproveOutcome,
  FscpV2ApproveParams,
  FscpV2EnrollmentOutcome,
  FscpV2EnrollmentParams,
};
export type { V2ActivationFetch, V2ApproveFetch, V2EnrollmentFetch };
export { FscpV2HostError } from "../../modules/flora_client_ffi/src/v2_host";

/** The three FFI commands the device host choreographs; everything else stays with the caller. */
export type V2DeviceHostCommands = Pick<
  FscpV2Commands,
  "ensureMaterial" | "deviceBundles" | "signDeviceApproval"
>;

/**
 * Optional seams of the composition. A missing API is replaced by the default `authFetch`
 * adapters over `fetchImpl`; an injected API is used as is and its fetch side is not built.
 */
export type V2DeviceHostDeps = Readonly<{
  fetchImpl?: V2EnrollmentFetch;
  enrollmentApi?: FscpV2EnrollmentApi;
  approvalApi?: FscpV2ApproveApi;
  activationApi?: FscpV2ActivationApi;
}>;

/** Host surface: one enrollment attempt, one approval attempt and one activation attempt. */
export type V2DeviceHost = Readonly<{
  enrollDevice(params: FscpV2EnrollmentParams): Promise<FscpV2EnrollmentOutcome>;
  approveDevice(params: FscpV2ApproveParams): Promise<FscpV2ApproveOutcome>;
  activateDevice(params: FscpV2ActivationParams): Promise<FscpV2ActivationOutcome>;
}>;

/**
 * Bind all three choreographers to the host adapters.
 *
 * The default enrollment API reads the owner's primary epoch and publishes one pending §3.2
 * bundle; the default approval API reads the active devices and posts one approve body; the
 * default activation API reads the approval record, publishes the active §3.2 bundle and, after
 * a revision conflict, reads the active devices once. An injected API keeps its own transport, so
 * a throwing `fetchImpl` is never reached. A transport failure inside a default adapter rejects
 * the caller unchanged; `enroll` / `approve` / `activate` are returned untouched, so their
 * pre-call validation and verdicts stay exactly the portable ones.
 */
export function createV2DeviceHost(
  commands: V2DeviceHostCommands,
  deps: V2DeviceHostDeps = {},
): V2DeviceHost {
  const enrollmentApi: FscpV2EnrollmentApi =
    deps.enrollmentApi ?? {
      getPrimaryEpoch: (ownerUserUuid) =>
        getV2EnrollmentPrimaryEpoch(ownerUserUuid, deps.fetchImpl),
      putPendingBundle: (params) => putV2PendingBundle(params, deps.fetchImpl),
    };

  const approvalApi: FscpV2ApproveApi =
    deps.approvalApi ?? {
      getActiveDevices: (ownerUserUuid) => getV2ActiveDevices(ownerUserUuid, deps.fetchImpl),
      postApproval: (params) => postV2DeviceApproval(params, deps.fetchImpl),
    };

  const activationApi: FscpV2ActivationApi =
    deps.activationApi ?? {
      getApproval: (deviceUuid) => getV2DeviceApproval(deviceUuid, deps.fetchImpl),
      getActiveDevices: (ownerUserUuid) => getV2ActiveDevices(ownerUserUuid, deps.fetchImpl),
      putActiveBundle: (params) => putV2ActiveBundle(params, deps.fetchImpl),
    };

  const enrollment = createFscpV2Enrollment(commands, enrollmentApi);
  const approval = createFscpV2Approval(commands, approvalApi);
  const activation = createFscpV2Activation(commands, activationApi);

  return {
    enrollDevice: enrollment.enroll,
    approveDevice: approval.approve,
    activateDevice: activation.activate,
  };
}
