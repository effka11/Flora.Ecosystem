#![forbid(unsafe_code)]
//! Canvas share export for one chat message (`P6-4`, early slice via `P6-2`).
//!
//! The export renders an already-decrypted [`chat::MessageRow`] into a
//! 1080×1350 PNG and hands it to the browser as a download. Every pixel comes
//! from canvas primitives: the message text is drawn with `fillText` (never
//! parsed as HTML), and decrypted photos are decoded from `Blob` bytes, so the
//! card is not tainted and no plaintext media is uploaded anywhere. A
//! `getImageData` probe after the last draw is the runtime taint check the
//! `P6-4` gate asks for.
//!
//! # Lifecycle
//!
//! One export at a time (`SHARE_BUSY`); a `reset` (chat switch, idle lock,
//! shell lock, logout) bumps the generation, revokes the pending download URL
//! and discards a late completion. Photos that were already opened reuse their
//! cached blob URL; the rest are fetched as ciphertext through the bridge and
//! opened with the message key, exactly like the photo bubble. Temporary blob
//! URLs are revoked as soon as the card is painted.
//!
//! The card's colours and font come from the live CSS tokens
//! (`--flora-bg`, `--flora-white-template`, `--flora-text-secondary`,
//! `--flora-accent`, `--flora-accent-dark`), so no component hard-codes a
//! brand hex.

use std::cell::{Cell, RefCell};

use wasm_bindgen::JsCast;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    Blob, CanvasRenderingContext2d, Document, Event, HtmlAnchorElement, HtmlCanvasElement,
    HtmlImageElement, Url,
};

use social_web_view::messaging as view;

use crate::chat;
use crate::chat_media;
use crate::chat_share;
use crate::web_chat::{self, ShellPeer, VoiceFailure};

/// The labels the card needs; built once from the SSR-provided chat labels.
#[derive(Debug, Clone, Default)]
pub(crate) struct ShareLabels {
    /// Progress line while the card is being drawn.
    pub working: String,
    /// Success line.
    pub saved: String,
    /// Failure line.
    pub error: String,
    /// Label drawn in a photo placeholder.
    pub photo: String,
    /// Label of a voice block line.
    pub voice: String,
    /// Label of a video block line.
    pub video: String,
    /// Label of a message this browser sent.
    pub you: String,
}

/// Why an export stopped before the download.
enum ShareFailure {
    /// The bridge rejected the token: the session is over.
    Unauthorized,
    /// Any other failure (decode, canvas, encode, download).
    Failed,
}

/// Tokens measured for one export, milliseconds.
struct ShareMetrics {
    /// From click to the download anchor click (includes media fetch).
    total: u32,
    /// From the first draw to the encoded blob (the budgeted part).
    render: u32,
}

// One export in flight; a second click is ignored until it finishes.
thread_local! {
    /// Busy flag of the single export.
    static SHARE_BUSY: Cell<bool> = const { Cell::new(false) };
    /// Bumped by every reset; a late export whose generation is stale stops.
    static SHARE_GENERATION: Cell<u64> = const { Cell::new(0) };
    /// Blob URL currently handed to the download anchor; revoked on the next
    /// export or on reset, never while the browser is still consuming it.
    static SHARE_URL: RefCell<Option<String>> = const { RefCell::new(None) };
}

/// Card palette and body font read from the live CSS tokens.
struct Palette {
    bg: String,
    text: String,
    secondary: String,
    accent: String,
    divider: String,
    font: String,
}

/// Starts one export; the caller supplies the row and the bridge token.
pub(crate) fn start_share(
    peer: &ShellPeer,
    document: &Document,
    row: &chat::MessageRow,
    token: &str,
    labels: &ShareLabels,
) {
    if SHARE_BUSY.with(|busy| busy.replace(true)) {
        return;
    }
    let generation = SHARE_GENERATION.with(Cell::get);
    set_status(document, &labels.working, None);
    let peer = peer.clone();
    let document = document.clone();
    let row = row.clone();
    let labels = labels.clone();
    let token = token.to_string();
    let run_revision = web_chat::revision();
    spawn_local(async move {
        let outcome = export(&peer, &document, &row, &token, &labels, generation).await;
        SHARE_BUSY.with(|busy| busy.set(false));
        if generation != SHARE_GENERATION.with(Cell::get) || !web_chat::same_revision(run_revision)
        {
            return;
        }
        match outcome {
            Ok(metrics) => {
                if let Some(status) = status_element(&document) {
                    let _ = status.set_attribute("data-flora-share-ms", &metrics.total.to_string());
                    let _ = status
                        .set_attribute("data-flora-share-render-ms", &metrics.render.to_string());
                }
                set_status(&document, &labels.saved, Some("saved"));
            }
            Err(ShareFailure::Unauthorized) => web_chat::end_session(&document, &peer),
            Err(ShareFailure::Failed) => set_status(&document, &labels.error, Some("error")),
        }
    });
}

/// Drops the status line and any pending download URL; a late export is
/// discarded by the generation check.
pub(crate) fn reset(document: &Document) {
    SHARE_GENERATION.with(|generation| generation.set(generation.get().wrapping_add(1)));
    SHARE_BUSY.with(|busy| busy.set(false));
    if let Some(url) = SHARE_URL.with(|slot| slot.borrow_mut().take()) {
        let _ = Url::revoke_object_url(&url);
    }
    if let Some(status) = status_element(document) {
        status.set_text_content(Some(""));
        let _ = status.set_attribute("hidden", "");
        for name in [
            "data-flora-share-ms",
            "data-flora-share-render-ms",
            "data-flora-share-state",
        ] {
            let _ = status.remove_attribute(name);
        }
        let _ = status.set_attribute("aria-busy", "false");
    }
}

/// Builds the card, paints it and starts the download.
async fn export(
    peer: &ShellPeer,
    document: &Document,
    row: &chat::MessageRow,
    token: &str,
    labels: &ShareLabels,
    generation: u64,
) -> Result<ShareMetrics, ShareFailure> {
    let started = js_sys::Date::now();
    let window = web_sys::window().ok_or(ShareFailure::Failed)?;
    let root = document.document_element().ok_or(ShareFailure::Failed)?;
    let palette = palette(&window, document).ok_or(ShareFailure::Failed)?;
    let rtl = root
        .get_attribute("dir")
        .is_some_and(|dir| dir.eq_ignore_ascii_case("rtl"));

    let mut owned = OwnedUrls::default();
    let images = load_card_images(peer, token, &row.images, &mut owned).await?;
    if generation != SHARE_GENERATION.with(Cell::get) {
        return Err(ShareFailure::Failed);
    }

    let canvas = document
        .create_element("canvas")
        .ok()
        .and_then(|element| element.dyn_into::<HtmlCanvasElement>().ok())
        .ok_or(ShareFailure::Failed)?;
    canvas.set_width(chat_share::CARD_WIDTH);
    canvas.set_height(chat_share::CARD_HEIGHT);
    let context = canvas
        .get_context("2d")
        .ok()
        .flatten()
        .and_then(|object| object.dyn_into::<CanvasRenderingContext2d>().ok())
        .ok_or(ShareFailure::Failed)?;

    let render_started = js_sys::Date::now();
    draw(
        &context,
        &palette,
        row,
        labels,
        &images,
        peer_name(document).as_deref(),
        rtl,
    )?;
    // A tainted canvas (a remote image slipped into the card) fails here; the
    // card never leaves the browser in that case.
    if context.get_image_data(0.0, 0.0, 1.0, 1.0).is_err() {
        return Err(ShareFailure::Failed);
    }
    if generation != SHARE_GENERATION.with(Cell::get) {
        return Err(ShareFailure::Failed);
    }
    let blob = canvas_to_png(&canvas).await?;
    if generation != SHARE_GENERATION.with(Cell::get) {
        return Err(ShareFailure::Failed);
    }
    let render_ms = js_sys::Date::now() - render_started;
    download_blob(
        document,
        &blob,
        &chat_share::share_filename(&row.message_uuid),
    )?;
    let total_ms = js_sys::Date::now() - started;
    Ok(ShareMetrics {
        total: millis(total_ms),
        render: millis(render_ms),
    })
}

/// Fetches and decodes up to [`chat_share::MAX_CARD_IMAGES`] photos.
///
/// A photo that cannot be fetched, decrypted or decoded is a placeholder, not a
/// failed export: the card still carries the text. Only a rejected bridge token
/// aborts the whole export.
async fn load_card_images(
    peer: &ShellPeer,
    token: &str,
    blocks: &[chat::ImageMessage],
    owned: &mut OwnedUrls,
) -> Result<Vec<Option<HtmlImageElement>>, ShareFailure> {
    let mut loaded = Vec::new();
    for image in blocks.iter().take(chat_share::MAX_CARD_IMAGES) {
        if !chat_media::is_renderable_photo_mime(&image.content_type) {
            loaded.push(None);
            continue;
        }
        if let Some(url) = web_chat::cached_photo_url(&image.asset_uuid) {
            loaded.push(load_image(&url).await);
            continue;
        }
        let url = chat::image_asset_url(&peer.origin, &image.asset_uuid)
            .map_err(|_| ShareFailure::Failed)?;
        let bytes = match web_chat::fetch_asset_bytes(&url, token).await {
            Ok(bytes) => bytes,
            Err(VoiceFailure::Unauthorized) => return Err(ShareFailure::Unauthorized),
            Err(VoiceFailure::Failed) => {
                loaded.push(None);
                continue;
            }
        };
        let Some(plaintext) = decrypt_image(image, &bytes) else {
            loaded.push(None);
            continue;
        };
        let Some(blob) =
            web_chat::blob_from_bytes(&plaintext, chat_media::photo_mime(&image.content_type)).ok()
        else {
            loaded.push(None);
            continue;
        };
        let Ok(url) = Url::create_object_url_with_blob(&blob) else {
            loaded.push(None);
            continue;
        };
        owned.push(url.clone());
        loaded.push(load_image(&url).await);
    }
    Ok(loaded)
}

/// Opens one image asset with the key material of its wire block.
fn decrypt_image(image: &chat::ImageMessage, bytes: &[u8]) -> Option<Vec<u8>> {
    chat_media::AssetKey::from_base64(&image.key_base64_url, &image.nonce_base64_url)
        .ok()
        .and_then(|key| key.decrypt(bytes).ok())
}

/// Paints the whole card; the geometry mirrors [`chat_share`] constants.
#[allow(clippy::too_many_arguments)]
fn draw(
    context: &CanvasRenderingContext2d,
    palette: &Palette,
    row: &chat::MessageRow,
    labels: &ShareLabels,
    images: &[Option<HtmlImageElement>],
    peer_name: Option<&str>,
    rtl: bool,
) -> Result<(), ShareFailure> {
    const WORDMARK_TOP: f64 = 90.0;
    const RULE_TOP: f64 = 168.0;
    const META_TOP: f64 = 210.0;
    const BODY_TOP: f64 = 300.0;
    const BODY_LINE: f64 = 60.0;
    const CONTENT_BOTTOM: f64 = 1155.0;
    const FOOTER_RULE: f64 = 1245.0;
    const FOOTER_TOP: f64 = 1200.0;
    const WORDMARK_SIZE: f64 = 60.0;
    const BODY_SIZE: f64 = 42.0;
    const META_SIZE: f64 = 30.0;
    const MAX_BODY_LINES: usize = 14;

    let width = f64::from(chat_share::CARD_WIDTH);
    let height = f64::from(chat_share::CARD_HEIGHT);
    let margin = chat_share::CARD_MARGIN;
    let content_width = chat_share::CARD_CONTENT_WIDTH;
    let start_x = if rtl { width - margin } else { margin };
    let align = if rtl { "end" } else { "start" };
    let font = palette.font.as_str();

    context.set_fill_style_str(&palette.bg);
    context.fill_rect(0.0, 0.0, width, height);
    context.set_stroke_style_str(&palette.divider);
    context.set_line_width(1.0);
    context.stroke_rect(0.5, 0.5, width - 1.0, height - 1.0);
    context.set_text_baseline("top");

    set_font(context, "600", WORDMARK_SIZE, font);
    context.set_fill_style_str(&palette.text);
    draw_line(context, "Flora", start_x, WORDMARK_TOP, align)?;

    context.set_fill_style_str(&palette.accent);
    let rule_x = if rtl { width - margin - 90.0 } else { margin };
    context.fill_rect(rule_x, RULE_TOP, 90.0, 3.0);

    let date = format_date(&row.at);
    let sender = if row.from_me {
        labels.you.as_str()
    } else {
        peer_name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or("")
    };
    let meta = match (sender.is_empty(), date.is_empty()) {
        (false, false) => format!("{sender} · {date}"),
        (false, true) => sender.to_string(),
        (true, false) => date,
        (true, true) => String::new(),
    };
    set_font(context, "400", META_SIZE, font);
    context.set_fill_style_str(&palette.secondary);
    if !meta.is_empty() {
        draw_line(context, &meta, start_x, META_TOP, align)?;
    }

    let (columns, rows) = chat_share::media_grid(images.len().min(chat_share::MAX_CARD_IMAGES));
    let meta_lines = usize::from(row.voice.is_some()) + usize::from(row.video.is_some());
    let meta_height = if meta_lines == 0 {
        0.0
    } else {
        chat_share::MEDIA_GAP + chat_share::MEDIA_LINE_HEIGHT * meta_lines as f64
    };
    let has_text = !row.text.trim().is_empty();
    // A text card leaves the media a fixed strip at the bottom; a media-only
    // message has no reason to keep that reserved body area, so the picture
    // fills the card instead of leaving a void.
    let image_height = if rows == 0 {
        0.0
    } else if has_text {
        if rows == 1 {
            chat_share::MEDIA_ROW_HEIGHT
        } else {
            2.0 * chat_share::MEDIA_CELL_HEIGHT + chat_share::MEDIA_GAP
        }
    } else {
        (CONTENT_BOTTOM - BODY_TOP - meta_height).clamp(0.0, 900.0)
    };
    let image_cell_height = if rows > 1 {
        (image_height - chat_share::MEDIA_GAP) / 2.0
    } else {
        image_height
    };
    let media_height = image_height
        + if image_height > 0.0 {
            meta_height
        } else {
            meta_lines as f64 * chat_share::MEDIA_LINE_HEIGHT
        };
    let media_top = if has_text {
        CONTENT_BOTTOM - media_height
    } else {
        BODY_TOP
    };

    set_font(context, "400", BODY_SIZE, font);
    let mut measure = |text: &str| {
        context
            .measure_text(text)
            .map(|metrics| metrics.width())
            .unwrap_or(0.0)
    };
    let available = (media_top - BODY_TOP).max(0.0);
    let max_lines = ((available / BODY_LINE).floor() as usize).clamp(2, MAX_BODY_LINES);
    let lines = chat_share::wrap_text(&row.text, content_width, &mut measure);
    let lines = chat_share::fit_lines(lines, max_lines, content_width, &mut measure);
    context.set_fill_style_str(&palette.text);
    for (index, line) in lines.iter().enumerate() {
        let y = BODY_TOP + index as f64 * BODY_LINE;
        draw_line(context, line, start_x, y, align)?;
    }

    if columns > 0 {
        let cell_width =
            (content_width - chat_share::MEDIA_GAP * (columns - 1) as f64) / columns as f64;
        for (index, image) in images.iter().enumerate() {
            let row_index = index / columns;
            let column = index % columns;
            let visual_column = if rtl { columns - 1 - column } else { column };
            let x = margin + visual_column as f64 * (cell_width + chat_share::MEDIA_GAP);
            let y = media_top + row_index as f64 * (image_cell_height + chat_share::MEDIA_GAP);
            paint_image(
                context,
                image.as_ref(),
                (x, y),
                (cell_width, image_cell_height),
                palette,
                &labels.photo,
                META_SIZE,
                font,
            )?;
        }
    }

    let mut meta_y = media_top + image_height + chat_share::MEDIA_GAP;
    set_font(context, "400", META_SIZE, font);
    context.set_fill_style_str(&palette.secondary);
    if let Some(voice) = &row.voice {
        let line = format!(
            "{} · {}",
            labels.voice,
            chat_media::format_duration(voice.duration_ms)
        );
        draw_line(context, &line, start_x, meta_y, align)?;
        meta_y += chat_share::MEDIA_LINE_HEIGHT;
    }
    if let Some(video) = &row.video {
        let duration = chat_media::format_duration(video.duration_ms);
        let line = if duration == "0:00" {
            labels.video.clone()
        } else {
            format!("{} · {duration}", labels.video)
        };
        draw_line(context, &line, start_x, meta_y, align)?;
    }

    context.set_stroke_style_str(&palette.divider);
    context.begin_path();
    context.move_to(margin, FOOTER_RULE);
    let end_x = if rtl { margin } else { width - margin };
    context.line_to(end_x, FOOTER_RULE);
    context.stroke();

    set_font(context, "600", META_SIZE, font);
    context.set_fill_style_str(&palette.text);
    draw_line(context, "Flora", start_x, FOOTER_TOP, align)?;

    Ok(())
}

/// Draws one media cell: the bitmap with a cover crop, or a bordered
/// placeholder when the photo could not be opened.
#[allow(clippy::too_many_arguments)]
fn paint_image(
    context: &CanvasRenderingContext2d,
    image: Option<&HtmlImageElement>,
    at: (f64, f64),
    cell: (f64, f64),
    palette: &Palette,
    placeholder: &str,
    font_size: f64,
    font: &str,
) -> Result<(), ShareFailure> {
    let (x, y) = at;
    let (cell_w, cell_h) = cell;
    let Some(image) = image else {
        context.set_stroke_style_str(&palette.divider);
        context.set_line_width(1.0);
        context.stroke_rect(x, y, cell_w, cell_h);
        set_font(context, "400", font_size, font);
        context.set_fill_style_str(&palette.secondary);
        context.set_text_align("center");
        let _ = context.fill_text(placeholder, x + cell_w / 2.0, y + cell_h / 2.0);
        return Ok(());
    };
    let Some((sx, sy, sw, sh)) =
        chat_share::cover_crop((image.natural_width(), image.natural_height()), cell)
    else {
        return Ok(());
    };
    context
        .draw_image_with_html_image_element_and_sw_and_sh_and_dx_and_dy_and_dw_and_dh(
            image, sx, sy, sw, sh, x, y, cell_w, cell_h,
        )
        .map_err(|_| ShareFailure::Failed)
}

/// Reads the card palette from the live CSS custom properties and the body
/// font; the colour tokens live on `:root`, the font on `<body>`.
fn palette(window: &web_sys::Window, document: &Document) -> Option<Palette> {
    let root = document.document_element()?;
    let style = window.get_computed_style(&root).ok().flatten()?;
    let get = |name: &str| {
        style
            .get_property_value(name)
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
    };
    let font = document
        .query_selector("body")
        .ok()
        .flatten()
        .and_then(|body| window.get_computed_style(&body).ok().flatten())
        .and_then(|body| body.get_property_value("font-family").ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .or_else(|| get("font-family"))?;
    Some(Palette {
        bg: get("--flora-bg")?,
        text: get("--flora-white-template")?,
        secondary: get("--flora-text-secondary")?,
        accent: get("--flora-accent")?,
        divider: get("--flora-accent-dark")?,
        font,
    })
}

/// Sets one canvas font shorthand; the family comes from the live page font.
fn set_font(context: &CanvasRenderingContext2d, weight: &str, size: f64, family: &str) {
    context.set_font(&format!("{weight} {size}px {family}"));
}

/// Draws one text line with the card's text alignment.
fn draw_line(
    context: &CanvasRenderingContext2d,
    text: &str,
    x: f64,
    y: f64,
    align: &str,
) -> Result<(), ShareFailure> {
    context.set_text_align(align);
    context
        .fill_text(text, x, y)
        .map_err(|_| ShareFailure::Failed)
}

/// `<time>` value into a localized short date; an empty string when unparsable.
fn format_date(iso: &str) -> String {
    let date = js_sys::Date::new(&JsValue::from_str(iso));
    if date.get_time().is_nan() {
        return String::new();
    }
    let lang = web_sys::window()
        .and_then(|window| window.document())
        .and_then(|document| document.document_element())
        .and_then(|root| root.get_attribute("lang"))
        .unwrap_or_else(|| "en".to_string());
    date.to_locale_date_string(&lang, &JsValue::UNDEFINED)
        .as_string()
        .unwrap_or_default()
}

/// Local message preview name; the thread heading already carries it.
fn peer_name(document: &Document) -> Option<String> {
    document
        .get_element_by_id(view::PEER_NAME_ID)
        .and_then(|node| node.text_content())
        .map(|name| name.trim().to_string())
}

/// Loads one blob URL into an `<img>`; a broken image is `None`.
async fn load_image(url: &str) -> Option<HtmlImageElement> {
    let image = HtmlImageElement::new().ok()?;
    let promise = image_load_promise(&image, url);
    JsFuture::from(promise).await.ok()?;
    Some(image)
}

/// Promise resolved by `load` and rejected by `error` or a 10 s timeout.
fn image_load_promise(image: &HtmlImageElement, url: &str) -> js_sys::Promise {
    let image = image.clone();
    let url = url.to_string();
    js_sys::Promise::new(&mut move |resolve, reject| {
        let success = {
            let resolve = resolve.clone();
            Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let _ = resolve.call0(&JsValue::NULL);
            })
        };
        let failure = {
            let reject = reject.clone();
            Closure::<dyn FnMut(Event)>::new(move |_event: Event| {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("image load"));
            })
        };
        let _ = image.add_event_listener_with_callback("load", success.as_ref().unchecked_ref());
        let _ = image.add_event_listener_with_callback("error", failure.as_ref().unchecked_ref());
        success.forget();
        failure.forget();
        if let Some(window) = web_sys::window() {
            let timeout = Closure::once_into_js(move || {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("image timeout"));
            });
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
                timeout.unchecked_ref(),
                10_000,
            );
        }
        image.set_src(&url);
    })
}

/// Encodes the canvas as PNG; a browser that cannot produce a blob fails closed.
async fn canvas_to_png(canvas: &HtmlCanvasElement) -> Result<Blob, ShareFailure> {
    let promise = js_sys::Promise::new(&mut |resolve, reject| {
        let reject_error = reject.clone();
        let callback = Closure::once_into_js(move |blob: Option<Blob>| match blob {
            Some(blob) => {
                let _ = resolve.call1(&JsValue::NULL, blob.as_ref());
            }
            None => {
                let _ = reject.call1(&JsValue::NULL, &JsValue::from_str("share encode"));
            }
        });
        if let Err(error) = canvas.to_blob_with_type(callback.unchecked_ref(), "image/png") {
            let _ = reject_error.call1(&JsValue::NULL, &error);
        }
    });
    JsFuture::from(promise)
        .await
        .map_err(|_| ShareFailure::Failed)?
        .dyn_into::<Blob>()
        .map_err(|_| ShareFailure::Failed)
}

/// Hands the blob to the browser as a download and keeps its URL alive until the
/// next export or reset.
fn download_blob(document: &Document, blob: &Blob, filename: &str) -> Result<(), ShareFailure> {
    // A generic container forces a download in every engine: Firefox otherwise
    // treats an `image/png` blob URL as a frame navigation and applies
    // `frame-src` to it. The bytes and the `.png` name keep the file a PNG.
    let download = blob
        .slice_with_f64_and_f64_and_content_type(0.0, blob.size(), "application/octet-stream")
        .map_err(|_| ShareFailure::Failed)?;
    let url = Url::create_object_url_with_blob(&download).map_err(|_| ShareFailure::Failed)?;
    if let Some(previous) = SHARE_URL.with(|slot| slot.borrow_mut().replace(url.clone())) {
        let _ = Url::revoke_object_url(&previous);
    }
    let anchor = document
        .create_element("a")
        .ok()
        .and_then(|element| element.dyn_into::<HtmlAnchorElement>().ok())
        .ok_or(ShareFailure::Failed)?;
    anchor.set_href(&url);
    anchor.set_download(filename);
    let root = document
        .query_selector("body")
        .ok()
        .flatten()
        .or_else(|| document.document_element())
        .ok_or(ShareFailure::Failed)?;
    root.append_child(&anchor)
        .map_err(|_| ShareFailure::Failed)?;
    anchor.click();
    let _ = root.remove_child(&anchor);
    Ok(())
}

/// Blob URLs created for this export; revoked when the export ends either way.
#[derive(Default)]
struct OwnedUrls(Vec<String>);

impl OwnedUrls {
    fn push(&mut self, url: String) {
        self.0.push(url);
    }
}

impl Drop for OwnedUrls {
    fn drop(&mut self) {
        for url in &self.0 {
            let _ = Url::revoke_object_url(url);
        }
    }
}

/// The single share status line.
fn status_element(document: &Document) -> Option<web_sys::Element> {
    document.get_element_by_id(view::SHARE_STATUS_ID)
}

/// Shows/replaces the status line; `state = None` marks the busy phase.
fn set_status(document: &Document, text: &str, state: Option<&str>) {
    let Some(status) = status_element(document) else {
        return;
    };
    status.set_text_content(Some(text));
    let _ = status.remove_attribute("hidden");
    match state {
        Some(value) => {
            let _ = status.set_attribute("data-flora-share-state", value);
            let _ = status.set_attribute("aria-busy", "false");
        }
        None => {
            let _ = status.remove_attribute("data-flora-share-state");
            let _ = status.set_attribute("aria-busy", "true");
        }
    }
}

/// Whole milliseconds, saturating into `u32`.
fn millis(value: f64) -> u32 {
    if value.is_finite() && value > 0.0 {
        value.round().min(f64::from(u32::MAX)) as u32
    } else {
        0
    }
}
