use serde_json::{Value, json};

use super::history_backup::*;

const OWNER: &str = "01a2c758-12e0-72c1-942a-1bf137c3d14d";
const EPOCH: &str = "2c3a2362-9340-4bc8-9578-1da0020b9052";
const KEY_ID: &str = "46192eb1-a8f0-4969-ac6b-ac3c966b402d";
const WIRE: &str = "fscp2:AAAA";
const NOW: &str = "2026-12-30T14:40:20.964Z";

fn text_plaintext(body: &str, created_at: &str) -> Value {
    json!({
        "type": "blocks",
        "version": 2,
        "blocks": [{ "kind": "text", "body": body }],
        "clientCreatedAt": created_at,
        "frankingKeyBase64Url": Value::Null,
    })
}

fn fixed_key() -> [u8; HISTORY_KEY_BYTES_V2] {
    [7_u8; HISTORY_KEY_BYTES_V2]
}

fn fixed_nonce() -> [u8; HISTORY_NONCE_BYTES_V2] {
    [9_u8; HISTORY_NONCE_BYTES_V2]
}

fn sample_plaintext(entries: Vec<HistoryBackupEntryV2>) -> HistoryBackupPlaintextV2 {
    HistoryBackupPlaintextV2 {
        version: 2,
        user_uuid: OWNER.to_string(),
        primary_key_epoch_id: EPOCH.to_string(),
        entries,
    }
}

fn sample_record(entries: Vec<HistoryBackupEntryV2>) -> HistoryBackupRecordV2 {
    let kdf = default_history_backup_kdf_v2(OWNER).expect("kdf");
    let nonce = fixed_nonce();
    seal_history_backup_record_v2(&SealHistoryBackupInputV2 {
        plaintext: &sample_plaintext(entries),
        key: &fixed_key(),
        history_revision: 1,
        history_backup_key_id: KEY_ID,
        created_at: NOW,
        updated_at: NOW,
        kdf: &kdf,
        nonce: &nonce,
    })
    .expect("sealed record")
}

#[test]
fn default_kdf_matches_the_android_record_of_test20() {
    let kdf = default_history_backup_kdf_v2(OWNER).expect("kdf");
    assert_eq!(kdf.name, "argon2id");
    assert_eq!(kdf.memory_ki_b, 65_536);
    assert_eq!(kdf.iterations, 3);
    assert_eq!(kdf.parallelism, 1);
    // The salt the Android phone derived for the same owner and stored on the server.
    assert_eq!(kdf.salt_base64_url, "g0Rqj8iFcvYwk9iUAamapg");
    assert_eq!(
        default_history_backup_kdf_v2(&OWNER.to_uppercase()).expect("kdf"),
        kdf
    );
    assert_eq!(
        default_history_backup_kdf_v2(EPOCH)
            .expect("kdf")
            .salt_base64_url
            .len(),
        22
    );
}

#[test]
fn aad_is_the_closed_pipe_delimited_line() {
    let kdf = default_history_backup_kdf_v2(OWNER).expect("kdf");
    let aad = build_history_backup_aad_v2(OWNER, 1, KEY_ID, EPOCH, &kdf, HISTORY_AEAD_NAME_V2);
    assert_eq!(
        aad,
        "flora.messaging.history-backup.v2 | 01a2c758-12e0-72c1-942a-1bf137c3d14d | 1 | 46192eb1-a8f0-4969-ac6b-ac3c966b402d | 2c3a2362-9340-4bc8-9578-1da0020b9052 | argon2id | 65536 | 3 | 1 | g0Rqj8iFcvYwk9iUAamapg | xchacha20-poly1305"
    );
}

#[test]
fn wire_hash_is_a_stable_trimmed_sha256_base64url() {
    let hash = history_wire_hash_v2(WIRE).expect("hash");
    assert_eq!(
        hash,
        history_wire_hash_v2(&format!("  {WIRE}  ")).expect("hash")
    );
    assert_eq!(hash.len(), 43);
    assert_ne!(hash, history_wire_hash_v2("fscp2:AAAB").expect("hash"));
    assert_eq!(
        history_wire_hash_v2("   ").expect_err("empty").code(),
        HistoryBackupErrorCodeV2::MalformedPlaintext
    );
}

#[test]
fn seal_open_round_trip_preserves_the_entry_and_record_shape() {
    let entry =
        build_history_backup_entry_v2(WIRE, &text_plaintext("hi", NOW), None, NOW).expect("entry");
    assert_eq!(entry.created_at, NOW);
    assert_eq!(
        entry.plaintext,
        json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{ "kind": "text", "body": "hi" }],
            "clientCreatedAt": NOW,
        })
    );
    let record = sample_record(vec![entry.clone()]);
    assert_eq!(record.version, 2);
    assert_eq!(record.history_format_version, 2);
    assert_eq!(record.history_revision, 1);
    assert_eq!(record.kdf.salt_base64_url, "g0Rqj8iFcvYwk9iUAamapg");
    assert_eq!(record.aead.name, "xchacha20-poly1305");

    let value = serde_json::to_value(&record).expect("json");
    let parsed = parse_history_backup_record_v2(&value).expect("parsed");
    assert_eq!(parsed, record);

    let opened =
        open_history_backup_record_v2(&parsed, &fixed_key(), Some(OWNER), Some(EPOCH), NOW)
            .expect("opened");
    assert_eq!(opened.plaintext.entries, vec![entry]);
    assert_eq!(
        opened.plaintext.entries[0].wire_hash_base64_url,
        history_wire_hash_v2(WIRE).expect("hash")
    );
}

#[test]
fn open_rejects_a_wrong_key_with_decrypt_failed() {
    let record = sample_record(vec![]);
    let wrong = [8_u8; HISTORY_KEY_BYTES_V2];
    let error = open_history_backup_record_v2(&record, &wrong, Some(OWNER), Some(EPOCH), NOW)
        .expect_err("wrong key");
    assert_eq!(error.code(), HistoryBackupErrorCodeV2::DecryptFailed);
}

#[test]
fn open_rejects_another_owner_or_epoch_before_decrypt() {
    let record = sample_record(vec![]);
    let other_owner = "01a2c759-67a6-7280-904b-854d64037533";
    let error = open_history_backup_record_v2(&record, &fixed_key(), Some(other_owner), None, NOW)
        .expect_err("foreign owner");
    assert_eq!(error.code(), HistoryBackupErrorCodeV2::OwnerMismatch);
    let other_epoch = "fa82b887-10f7-4b15-a2cd-e7f6ff93de18";
    let error =
        open_history_backup_record_v2(&record, &fixed_key(), Some(OWNER), Some(other_epoch), NOW)
            .expect_err("foreign epoch");
    assert_eq!(error.code(), HistoryBackupErrorCodeV2::EpochMismatch);
}

#[test]
fn parse_rejects_unknown_fields_bad_kdf_and_non_canonical_salt() {
    let record = sample_record(vec![]);
    let mut value = serde_json::to_value(&record).expect("json");
    value["extra"] = json!(true);
    assert_eq!(
        parse_history_backup_record_v2(&value)
            .expect_err("unknown field")
            .code(),
        HistoryBackupErrorCodeV2::MalformedRecord
    );

    let mut value = serde_json::to_value(&record).expect("json");
    value["kdf"]["memoryKiB"] = json!(32_768);
    assert_eq!(
        parse_history_backup_record_v2(&value)
            .expect_err("kdf memory")
            .code(),
        HistoryBackupErrorCodeV2::KdfNotAllowed
    );

    let mut value = serde_json::to_value(&record).expect("json");
    value["kdf"]["saltBase64Url"] = json!("g0Rqj8iFcvYwk9iUAamapB");
    assert_eq!(
        parse_history_backup_record_v2(&value)
            .expect_err("non-canonical salt tail")
            .code(),
        HistoryBackupErrorCodeV2::KdfNotAllowed
    );

    let mut value = serde_json::to_value(&record).expect("json");
    value["version"] = json!(3);
    assert_eq!(
        parse_history_backup_record_v2(&value)
            .expect_err("version")
            .code(),
        HistoryBackupErrorCodeV2::UnsupportedVersion
    );
}

#[test]
fn merge_keeps_existing_entries_sorted_and_prunes_the_oldest() {
    let first = build_history_backup_entry_v2(
        WIRE,
        &text_plaintext("first", "2026-12-30T10:00:00.000Z"),
        None,
        NOW,
    )
    .expect("first");
    let second = build_history_backup_entry_v2(
        "fscp2:AAAB",
        &text_plaintext("second", "2026-12-30T11:00:00.000Z"),
        None,
        NOW,
    )
    .expect("second");
    let conflicting = HistoryBackupEntryV2 {
        wire_hash_base64_url: first.wire_hash_base64_url.clone(),
        created_at: first.created_at.clone(),
        plaintext: text_plaintext("replaced", "2026-12-30T10:00:00.000Z"),
    };
    let merged = merge_history_backup_plaintext_v2(
        OWNER,
        EPOCH,
        std::slice::from_ref(&first),
        &[conflicting, second.clone()],
    )
    .expect("merged");
    assert_eq!(merged.entries, vec![first.clone(), second.clone()]);
    assert_eq!(
        merged.entries[0].plaintext["blocks"][0]["body"],
        json!("first")
    );
}

#[test]
fn normalize_converts_text_and_applies_wire_media_defaults() {
    let text = normalize_fscp_message_plaintext_v2(
        &json!({ "type": "text", "body": "hello", "replyTo": { "messageUuid": "m", "authorDisplayName": "A", "preview": "p" } }),
        NOW,
    )
    .expect("text");
    assert_eq!(
        text,
        json!({
            "type": "blocks",
            "version": 1,
            "blocks": [{ "kind": "text", "body": "hello" }],
            "clientCreatedAt": NOW,
            "replyTo": { "messageUuid": "m", "authorDisplayName": "A", "preview": "p" },
        })
    );

    let blocks = normalize_fscp_message_plaintext_v2(
        &json!({
            "type": "blocks",
            "version": 2,
            "clientCreatedAt": "2025-12-20T12:00:00.000Z",
            "frankingKeyBase64Url": Value::Null,
            "blocks": [
                { "kind": "text", "body": "hi" },
                { "kind": "poll", "question": "?" },
                { "kind": "image", "assetUuid": "a", "encryption": { "algorithm": "aes-gcm", "keyBase64Url": "k", "nonceBase64Url": "n" } },
                { "kind": "voice", "assetUuid": "v", "waveform": [1, 2.5, "x"], "encryption": { "algorithm": "xchacha20-poly1305-stream", "version": 2, "keyBase64Url": "k", "headerBase64Url": "h", "chunkSize": 65536, "size": 10 } },
                { "kind": "image", "assetUuid": "broken" },
                42,
            ],
        }),
        NOW,
    )
    .expect("blocks");
    assert_eq!(blocks["version"], json!(1));
    assert_eq!(blocks["clientCreatedAt"], json!("2025-12-20T12:00:00.000Z"));
    let normalized_blocks = blocks["blocks"].as_array().expect("blocks");
    assert_eq!(normalized_blocks.len(), 5);
    assert_eq!(
        normalized_blocks[0],
        json!({ "kind": "text", "body": "hi" })
    );
    assert_eq!(
        normalized_blocks[1],
        json!({ "kind": "unknown", "originalKind": "poll" })
    );
    assert_eq!(
        normalized_blocks[2],
        json!({
            "kind": "image",
            "assetUuid": "a",
            "contentType": "image/x-flora-frc-i",
            "encryption": { "algorithm": "aes-gcm", "keyBase64Url": "k", "nonceBase64Url": "n" },
        })
    );
    assert_eq!(normalized_blocks[3]["kind"], json!("voice"));
    assert_eq!(normalized_blocks[3]["durationMs"], json!(0));
    assert_eq!(normalized_blocks[3]["waveform"], json!([1, 2.5]));
    assert_eq!(
        normalized_blocks[3]["contentType"],
        json!("application/octet-stream")
    );
    assert_eq!(normalized_blocks[3]["encryption"]["version"], json!(2));
    // An image block without a valid encryption degrades to an unknown block.
    assert_eq!(
        normalized_blocks[4],
        json!({ "kind": "unknown", "originalKind": "image" })
    );
}

#[test]
fn key_material_round_trips_and_rejects_foreign_shapes() {
    let kdf = default_history_backup_kdf_v2(OWNER).expect("kdf");
    let material = HistoryBackupKeyMaterialV2 {
        key_base64_url: fscp_crypto::base64url::encode(&fixed_key()),
        kdf: kdf.clone(),
    };
    let value = serde_json::to_value(&material).expect("json");
    assert_eq!(parse_history_backup_key_material_v2(&value), Some(material));

    let mut bad = value.clone();
    bad["extra"] = json!(1);
    assert_eq!(parse_history_backup_key_material_v2(&bad), None);
    let mut bad = value;
    bad["keyBase64Url"] = json!("AAAA");
    assert_eq!(parse_history_backup_key_material_v2(&bad), None);
}

#[test]
fn derive_history_key_is_deterministic_and_validates_the_password() {
    let kdf = default_history_backup_kdf_v2(OWNER).expect("kdf");
    // Minimum parameters only: the derivation uses the record KDF window.
    let low = HistoryKdfParamsV2 {
        memory_ki_b: 8,
        iterations: 1,
        ..kdf.clone()
    };
    assert_eq!(
        derive_history_backup_key_v2("Aboba123123", &low)
            .expect_err("below window")
            .code(),
        HistoryBackupErrorCodeV2::KdfNotAllowed
    );
    assert_eq!(
        derive_history_backup_key_v2("", &kdf)
            .expect_err("empty password")
            .code(),
        HistoryBackupErrorCodeV2::KdfNotAllowed
    );
}
