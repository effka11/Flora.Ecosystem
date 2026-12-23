//! PostgreSQL store for validated preview v2 envelopes (`fscp_v2.md` §14).
//!
//! Only opaque `fscpnp2:` wires are stored; the server never holds preview
//! plaintext or the installation private key. Legacy v1 preview capability
//! columns are never read here.

use sqlx::{PgPool, Row};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::application::{PreviewStoreFuture, PreviewV2Row, PreviewV2Store, PreviewV2Write};

/// `PreviewV2Store` over `flora_core.user_message_previews_v2`.
pub struct PgPreviewV2Store {
    pool: PgPool,
}

impl PgPreviewV2Store {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

impl PreviewV2Store for PgPreviewV2Store {
    fn upsert(&self, write: PreviewV2Write) -> PreviewStoreFuture<'_, Result<(), String>> {
        Box::pin(async move {
            sqlx::query(
                r#"
                INSERT INTO flora_core.user_message_previews_v2
                    (recipient_user_uuid, wire_message_uuid, recipient_installation_uuid,
                     preview_id, sender_user_uuid, conversation_uuid,
                     recipient_preview_key_id, envelope, issued_at, expires_at, created_at)
                VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
                ON CONFLICT (recipient_user_uuid, wire_message_uuid, recipient_installation_uuid)
                DO UPDATE SET
                    preview_id = EXCLUDED.preview_id,
                    sender_user_uuid = EXCLUDED.sender_user_uuid,
                    conversation_uuid = EXCLUDED.conversation_uuid,
                    recipient_preview_key_id = EXCLUDED.recipient_preview_key_id,
                    envelope = EXCLUDED.envelope,
                    issued_at = EXCLUDED.issued_at,
                    expires_at = EXCLUDED.expires_at,
                    created_at = EXCLUDED.created_at
                "#,
            )
            .bind(write.recipient_user_uuid)
            .bind(write.wire_message_uuid)
            .bind(write.recipient_installation_uuid)
            .bind(write.preview_id)
            .bind(write.sender_user_uuid)
            .bind(write.conversation_uuid)
            .bind(write.recipient_preview_key_id)
            .bind(&write.envelope)
            .bind(write.issued_at)
            .bind(write.expires_at)
            .bind(write.created_at)
            .execute(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            Ok(())
        })
    }

    fn previews_for(
        &self,
        recipient_user_uuid: Uuid,
        wire_message_uuid: Uuid,
    ) -> PreviewStoreFuture<'_, Result<Vec<PreviewV2Row>, String>> {
        Box::pin(async move {
            let rows = sqlx::query(
                r#"
                SELECT preview_id, recipient_installation_uuid, recipient_preview_key_id,
                       envelope, expires_at
                FROM flora_core.user_message_previews_v2
                WHERE recipient_user_uuid = $1 AND wire_message_uuid = $2
                ORDER BY created_at
                "#,
            )
            .bind(recipient_user_uuid)
            .bind(wire_message_uuid)
            .fetch_all(&self.pool)
            .await
            .map_err(|error| error.to_string())?;
            rows.into_iter()
                .map(|row| {
                    Ok(PreviewV2Row {
                        preview_id: row.try_get("preview_id").map_err(|e| e.to_string())?,
                        recipient_installation_uuid: row
                            .try_get("recipient_installation_uuid")
                            .map_err(|e| e.to_string())?,
                        recipient_preview_key_id: row
                            .try_get("recipient_preview_key_id")
                            .map_err(|e| e.to_string())?,
                        envelope: row.try_get("envelope").map_err(|e| e.to_string())?,
                        expires_at: row.try_get("expires_at").map_err(|e| e.to_string())?,
                    })
                })
                .collect()
        })
    }

    fn delete_expired(&self, now: OffsetDateTime) -> PreviewStoreFuture<'_, Result<u64, String>> {
        Box::pin(async move {
            sqlx::query("DELETE FROM flora_core.user_message_previews_v2 WHERE expires_at <= $1")
                .bind(now)
                .execute(&self.pool)
                .await
                .map(|result| result.rows_affected())
                .map_err(|error| error.to_string())
        })
    }
}
