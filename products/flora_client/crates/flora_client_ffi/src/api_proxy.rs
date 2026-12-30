//! Authenticated API proxy and streaming transfers behind the bridge (`ffi_abi.md` §2.5).
//!
//! `api.request`, `api.upload` and `api.download` validate the closed bridge DTO, attach Bearer
//! and DPoP to the host call, refresh the session single-flight when the access token is near
//! expiry or the server answers 401 (one retry) and return an allowlisted
//! `BridgeApiResponseDto`. File bytes and oversized bodies never cross the bridge.

use std::collections::BTreeMap;

use flora_client_bridge_contracts::generated::{
    BridgeApiResponseDtoBody, BridgeApiResponseHeadersDtoCacheControl,
    BridgeApiResponseHeadersDtoContentType, BridgeApiResponseHeadersDtoEtag,
    BridgeApiResponseHeadersDtoRequestId, BridgeApiResponseHeadersDtoRetryAfter,
};
use flora_client_bridge_contracts::{
    BridgeApiDownloadRequestDto, BridgeApiRequestDto, BridgeApiResponseDto,
    BridgeApiResponseHeadersDto, BridgeApiTransferMetadataDto, BridgeApiUploadRequestDto,
};

use crate::abi::{FFI_HOST_ERROR, FFI_MAX_PAYLOAD, FFI_PAYLOAD_TOO_LARGE};
use crate::async_engine::JobOutcome;
use crate::host_services::{
    self, HostDpopRequest, HostError, HostHttpRequest, HostHttpResponse, HostTransferDirection,
    HostTransferMetadata, HostTransferRequest,
};
use crate::session::{self, ApiRefreshOutcome};

/// One asynchronous API proxy command.
pub(crate) enum ApiJob {
    Request(BridgeApiRequestDto),
    Upload(BridgeApiUploadRequestDto),
    Download(BridgeApiDownloadRequestDto),
}

enum ApiFailure {
    Host(&'static str),
    HostTransport(HostError),
    PayloadTooLarge,
}

/// Failure of one authenticated host call made from the core itself (FSCP transport seam).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum HostCallError {
    /// No host HTTP executor is installed; the caller keeps its own transport path.
    Unavailable,
    /// The host could not reach the server.
    Network,
    /// The host call ran past its deadline.
    Timeout,
    /// Malformed answer or an internal auth/DPoP failure.
    Protocol,
}

fn host_failure_detail(error: HostError) -> &'static str {
    match error {
        HostError::Unavailable => "host services are unavailable",
        HostError::Network => "host network failure",
        HostError::Timeout => "host timeout",
        HostError::Protocol => "host protocol failure",
        HostError::Storage => "host token store failure",
    }
}

fn build_headers(
    method: &str,
    path_and_query: &str,
    has_body: bool,
    access_token: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> Result<BTreeMap<String, String>, ApiFailure> {
    let mut headers = BTreeMap::new();
    if has_body {
        headers.insert("content-type".to_owned(), "application/json".to_owned());
    }
    if let Some(token) = access_token {
        headers.insert("authorization".to_owned(), format!("Bearer {token}"));
    }
    let proof = host_services::dpop_sign(&HostDpopRequest {
        method: method.to_owned(),
        path_and_query: path_and_query.to_owned(),
        access_token: access_token.map(str::to_owned),
    })
    .map_err(|_| ApiFailure::Host("api: DPoP signing failed"))?;
    if let Some(proof) = proof
        && !proof.trim().is_empty()
    {
        headers.insert("dpop".to_owned(), proof);
    }
    for (name, value) in extra_headers {
        headers.insert((*name).to_owned(), (*value).to_owned());
    }
    Ok(headers)
}

fn execute_http_with(
    method: &str,
    path_and_query: &str,
    body: Option<String>,
    extra_headers: &[(&str, &str)],
    access_token: Option<&str>,
) -> Result<HostHttpResponse, ApiFailure> {
    let headers = build_headers(
        method,
        path_and_query,
        body.is_some(),
        access_token,
        extra_headers,
    )?;
    host_services::http_execute(&HostHttpRequest {
        method: method.to_owned(),
        path_and_query: path_and_query.to_owned(),
        headers,
        body,
    })
    .map_err(ApiFailure::HostTransport)
}

fn execute_http(
    method: &str,
    path_and_query: &str,
    body: Option<String>,
    access_token: Option<&str>,
) -> Result<HostHttpResponse, ApiFailure> {
    execute_http_with(method, path_and_query, body, &[], access_token)
}

fn execute_transfer(
    direction: HostTransferDirection,
    method: &str,
    path_and_query: &str,
    file_handle: &str,
    metadata: HostTransferMetadata,
    access_token: Option<&str>,
) -> Result<HostHttpResponse, ApiFailure> {
    let headers = build_headers(method, path_and_query, false, access_token, &[])?;
    host_services::http_transfer(&HostTransferRequest {
        direction,
        method: method.to_owned(),
        path_and_query: path_and_query.to_owned(),
        headers,
        file_handle: file_handle.to_owned(),
        metadata,
    })
    .map_err(|_| ApiFailure::Host("api.transfer: host HTTP failed"))
}

fn header_value<T>(headers: &BTreeMap<String, String>, name: &str) -> Result<Option<T>, ApiFailure>
where
    T: TryFrom<String>,
{
    let value = headers
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str());
    match value {
        Some(text) => T::try_from(text.to_owned())
            .map(Some)
            .map_err(|_| ApiFailure::Host("api.response: invalid header value")),
        None => Ok(None),
    }
}

fn build_response(
    request_id: u64,
    response: HostHttpResponse,
    include_body: bool,
) -> Result<BridgeApiResponseDto, ApiFailure> {
    if !(100..=599).contains(&response.status) {
        return Err(ApiFailure::Host("api.response: invalid HTTP status"));
    }
    let headers = BridgeApiResponseHeadersDto {
        cache_control: header_value::<BridgeApiResponseHeadersDtoCacheControl>(
            &response.headers,
            "cache-control",
        )?,
        content_type: header_value::<BridgeApiResponseHeadersDtoContentType>(
            &response.headers,
            "content-type",
        )?,
        etag: header_value::<BridgeApiResponseHeadersDtoEtag>(&response.headers, "etag")?,
        request_id: header_value::<BridgeApiResponseHeadersDtoRequestId>(
            &response.headers,
            "x-request-id",
        )?,
        retry_after: header_value::<BridgeApiResponseHeadersDtoRetryAfter>(
            &response.headers,
            "retry-after",
        )?,
    };
    let body = if include_body {
        match response.body {
            Some(text) => Some(
                BridgeApiResponseDtoBody::try_from(text)
                    .map_err(|_| ApiFailure::PayloadTooLarge)?,
            ),
            None => None,
        }
    } else {
        None
    };
    Ok(BridgeApiResponseDto {
        request_id,
        status: response.status,
        headers,
        body,
    })
}

fn refresh_for_call(request_id: u64, force: bool) -> Result<bool, ApiFailure> {
    match session::refresh_for_api(request_id, force) {
        ApiRefreshOutcome::Refreshed => Ok(true),
        ApiRefreshOutcome::Fresh
        | ApiRefreshOutcome::Transient
        | ApiRefreshOutcome::Invalid
        | ApiRefreshOutcome::NotAuthenticated => Ok(false),
        ApiRefreshOutcome::Internal(detail) => Err(ApiFailure::Host(detail)),
    }
}

fn request_with_retry(
    request_id: u64,
    call: impl Fn(Option<&str>) -> Result<HostHttpResponse, ApiFailure>,
) -> Result<HostHttpResponse, ApiFailure> {
    let _ = refresh_for_call(request_id, false)?;
    let token = session::access_token();
    let had_token = token.is_some();
    let response = call(token.as_deref())?;
    if response.status != 401 || !had_token {
        return Ok(response);
    }
    if refresh_for_call(request_id, true)?
        && let Some(new_token) = session::access_token()
    {
        return call(Some(new_token.as_str()));
    }
    Ok(response)
}

/// Perform one authenticated host HTTP call for a core-orchestrated request (the FSCP transport
/// seam): proactive and 401 refresh single-flight, Bearer, DPoP and caller-supplied headers.
///
/// The caller supplies the exact relative path; every non-2xx answer is a normal `Ok` response,
/// so the FSCP taxonomy can classify `404`/`409` itself.
pub(crate) fn host_http_call(
    request_id: u64,
    method: &str,
    path_and_query: &str,
    body: Option<String>,
    extra_headers: &[(&str, &str)],
) -> Result<HostHttpResponse, HostCallError> {
    match request_with_retry(request_id, |token| {
        execute_http_with(method, path_and_query, body.clone(), extra_headers, token)
    }) {
        Ok(response) => Ok(response),
        Err(ApiFailure::HostTransport(error)) => Err(match error {
            HostError::Unavailable => HostCallError::Unavailable,
            HostError::Network => HostCallError::Network,
            HostError::Timeout => HostCallError::Timeout,
            HostError::Protocol | HostError::Storage => HostCallError::Protocol,
        }),
        Err(ApiFailure::Host(_) | ApiFailure::PayloadTooLarge) => Err(HostCallError::Protocol),
    }
}

fn perform_request(
    request_id: u64,
    request: &BridgeApiRequestDto,
) -> Result<BridgeApiResponseDto, ApiFailure> {
    let method = request.method.to_string();
    let path = request.path_and_query.as_str().to_owned();
    let body = request.body.as_ref().map(|body| body.as_str().to_owned());
    let response = request_with_retry(request_id, |token| {
        execute_http(&method, &path, body.clone(), token)
    })?;
    build_response(request_id, response, true)
}

fn perform_transfer(
    request_id: u64,
    direction: HostTransferDirection,
    method: &str,
    path_and_query: &str,
    file_handle: &str,
    metadata: &BridgeApiTransferMetadataDto,
) -> Result<BridgeApiResponseDto, ApiFailure> {
    let metadata = HostTransferMetadata {
        content_type: metadata
            .content_type
            .as_ref()
            .map(|value| value.as_str().to_owned()),
        content_length: metadata.content_length,
        file_name: metadata
            .file_name
            .as_ref()
            .map(|value| value.as_str().to_owned()),
    };
    let response = request_with_retry(request_id, |token| {
        execute_transfer(
            direction,
            method,
            path_and_query,
            file_handle,
            metadata.clone(),
            token,
        )
    })?;
    // Upload responses carry a small JSON body (for example the created media asset id);
    // download responses stream into a sandbox file and stay body-less on the bridge.
    let include_body = matches!(direction, HostTransferDirection::Upload);
    build_response(request_id, response, include_body)
}

/// Execute one API proxy command on the worker.
pub(crate) fn run_api_job(request_id: u64, job: ApiJob) -> JobOutcome {
    let before = serde_json::to_string(&session::state_dto()).ok();
    let outcome = match job {
        ApiJob::Request(request) => perform_request(request_id, &request),
        ApiJob::Upload(request) => {
            let method = request.method.to_string();
            perform_transfer(
                request_id,
                HostTransferDirection::Upload,
                &method,
                request.path_and_query.as_str(),
                request.file_handle.as_str(),
                &request.metadata,
            )
        }
        ApiJob::Download(request) => {
            let method = request.method.to_string();
            perform_transfer(
                request_id,
                HostTransferDirection::Download,
                &method,
                request.path_and_query.as_str(),
                request.file_handle.as_str(),
                &request.metadata,
            )
        }
    };
    match outcome {
        Ok(response) => match serde_json::to_string(&response) {
            Ok(text) if text.len() > FFI_MAX_PAYLOAD => JobOutcome::FailedCode {
                code: FFI_PAYLOAD_TOO_LARGE,
                detail: "api.response payload exceeds FFI_MAX_PAYLOAD".to_owned(),
            },
            Ok(_) => {
                let after_dto = session::state_dto();
                let after = serde_json::to_string(&after_dto).ok();
                let state_changed = if after != before {
                    Some(after_dto)
                } else {
                    None
                };
                JobOutcome::Api {
                    response,
                    state_changed,
                }
            }
            Err(_) => JobOutcome::FailedCode {
                code: FFI_HOST_ERROR,
                detail: "api.response serialization failed".to_owned(),
            },
        },
        Err(ApiFailure::Host(detail)) => JobOutcome::FailedCode {
            code: FFI_HOST_ERROR,
            detail: detail.to_owned(),
        },
        Err(ApiFailure::HostTransport(error)) => JobOutcome::FailedCode {
            code: FFI_HOST_ERROR,
            detail: host_failure_detail(error).to_owned(),
        },
        Err(ApiFailure::PayloadTooLarge) => JobOutcome::FailedCode {
            code: FFI_PAYLOAD_TOO_LARGE,
            detail: "api.response body exceeds FFI_MAX_PAYLOAD".to_owned(),
        },
    }
}
