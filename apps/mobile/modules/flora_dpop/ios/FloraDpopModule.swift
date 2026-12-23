import CryptoKit
import ExpoModulesCore
import Foundation
import Security

/// Expo bridge over the device-bound DPoP key.
///
/// The private key lives in the Secure Enclave and is never exported: the module returns the
/// public coordinates, DER ECDSA signatures over the JWS signing input and SHA-256 digests.
/// The simulator has no Secure Enclave, so every key call fails closed with `dpop_unavailable`
/// instead of falling back to a software key.
private let keyTagValue = "social.flora.dpop.v1"
private let coordinateLength = 32
private let uncompressedPointPrefix: UInt8 = 0x04
private let uncompressedPointLength = 65

private final class DpopException: Exception {
  private let dpopCode: String

  init(_ code: String) {
    self.dpopCode = code
    super.init()
  }

  override var code: String {
    dpopCode
  }

  override var reason: String {
    dpopCode
  }
}

public final class FloraDpopModule: Module {
  private static let keyTag = Data(keyTagValue.utf8)

  public func definition() -> ModuleDefinition {
    Name("FloraDpop")

    AsyncFunction("isAvailable") { () -> Bool in
      SecureEnclave.isAvailable
    }

    AsyncFunction("ensureKey") { () -> [String: Any] in
      try self.ensurePublicCoordinates()
    }

    AsyncFunction("sign") { (signingInput: String) -> [String: Any] in
      try self.sign(signingInput)
    }

    AsyncFunction("accessTokenHash") { (accessToken: String) -> [String: Any] in
      try self.hash(accessToken)
    }

    AsyncFunction("sha256Base64Url") { (input: String) -> [String: Any] in
      try self.hash(input)
    }

    AsyncFunction("deleteKey") { () -> Bool in
      self.deleteKey()
    }
  }

  private func ensurePublicCoordinates() throws -> [String: Any] {
    let privateKey = try ensurePrivateKey()
    guard let publicKey = SecKeyCopyPublicKey(privateKey) else {
      throw DpopException("dpop_unavailable")
    }
    var error: Unmanaged<CFError>?
    guard let representation = SecKeyCopyExternalRepresentation(publicKey, &error) else {
      throw DpopException("dpop_unavailable")
    }
    let data = representation as Data
    guard data.count == uncompressedPointLength, data.first == uncompressedPointPrefix else {
      throw DpopException("dpop_unavailable")
    }
    let xStart = data.startIndex + 1
    let yStart = xStart + coordinateLength
    let x = data.subdata(in: xStart..<(xStart + coordinateLength))
    let y = data.subdata(in: yStart..<(yStart + coordinateLength))
    return [
      "x": x.base64UrlEncodedString,
      "y": y.base64UrlEncodedString,
    ]
  }

  private func ensurePrivateKey() throws -> SecKey {
    guard SecureEnclave.isAvailable else {
      throw DpopException("dpop_unavailable")
    }
    if let existing = try lookupPrivateKey() {
      return existing
    }
    return try generatePrivateKey()
  }

  private func lookupPrivateKey() throws -> SecKey? {
    let query: [String: Any] = [
      kSecClass as String: kSecClassKey,
      kSecAttrApplicationTag as String: Self.keyTag,
      kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
      kSecAttrKeyClass as String: kSecAttrKeyClassPrivate,
      kSecReturnRef as String: true,
    ]
    var item: CFTypeRef?
    let status = SecItemCopyMatching(query as CFDictionary, &item)
    switch status {
    case errSecSuccess:
      guard let key = item as? SecKey else {
        throw DpopException("dpop_unavailable")
      }
      return key
    case errSecItemNotFound:
      return nil
    default:
      throw DpopException("dpop_unavailable")
    }
  }

  private func generatePrivateKey() throws -> SecKey {
    var accessError: Unmanaged<CFError>?
    let access = SecAccessControlCreateWithFlags(
      nil,
      kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
      .privateKeyUsage,
      &accessError
    )
    guard let access else {
      throw DpopException("dpop_unavailable")
    }
    let attributes: [String: Any] = [
      kSecAttrKeyType as String: kSecAttrKeyTypeECSECPrimeRandom,
      kSecAttrKeySizeInBits as String: 256,
      kSecAttrTokenID as String: kSecAttrTokenIDSecureEnclave,
      kSecPrivateKeyAttrs as String: [
        kSecAttrIsPermanent as String: true,
        kSecAttrApplicationTag as String: Self.keyTag,
        kSecAttrAccessControl as String: access,
      ],
    ]
    var error: Unmanaged<CFError>?
    guard let key = SecKeyCreateRandomKey(attributes as CFDictionary, &error) else {
      throw DpopException("dpop_unavailable")
    }
    return key
  }

  private func sign(_ signingInput: String) throws -> [String: Any] {
    guard !signingInput.isEmpty else {
      throw DpopException("dpop_invalid_input")
    }
    guard SecureEnclave.isAvailable else {
      throw DpopException("dpop_unavailable")
    }
    guard let privateKey = try lookupPrivateKey() else {
      throw DpopException("dpop_key_missing")
    }
    var error: Unmanaged<CFError>?
    guard let signature = SecKeyCreateSignature(
      privateKey,
      .ecdsaSignatureMessageX962SHA256,
      Data(signingInput.utf8) as CFData,
      &error
    ) else {
      throw DpopException("dpop_signing_failed")
    }
    return ["signatureDer": (signature as Data).base64UrlEncodedString]
  }

  private func hash(_ input: String) throws -> [String: Any] {
    guard !input.isEmpty else {
      throw DpopException("dpop_invalid_input")
    }
    let digest = SHA256.hash(data: Data(input.utf8))
    return ["hash": Data(digest).base64UrlEncodedString]
  }

  private func deleteKey() -> Bool {
    let query: [String: Any] = [
      kSecClass as String: kSecClassKey,
      kSecAttrApplicationTag as String: Self.keyTag,
    ]
    return SecItemDelete(query as CFDictionary) == errSecSuccess
  }
}

private extension Data {
  var base64UrlEncodedString: String {
    base64EncodedString()
      .replacingOccurrences(of: "+", with: "-")
      .replacingOccurrences(of: "/", with: "_")
      .replacingOccurrences(of: "=", with: "")
  }
}
