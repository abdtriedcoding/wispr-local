use std::sync::Arc;

use anyhow::{Context, Result};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::{asr::Transcriber, audio, inject};

const INDEX: &str = include_str!("web/index.html");

pub fn serve(addr: &str, transcriber: Arc<Transcriber>) -> Result<()> {
    let server =
        Server::http(addr).map_err(|e| anyhow::anyhow!("failed to bind {addr}: {e}"))?;
    println!("Web server listening on http://{addr}");
    for request in server.incoming_requests() {
        if let Err(err) = handle(request, &transcriber) {
            eprintln!("web request failed: {err:#}");
        }
    }
    Ok(())
}

fn handle(mut request: Request, transcriber: &Transcriber) -> Result<()> {
    let url = request.url().to_string();
    let method = request.method().clone();

    match (method, url.as_str()) {
        (Method::Get, "/") => respond_html(request, INDEX),
        (Method::Get, "/health") => {
            let body = serde_json::json!({
                "ok": true,
                "model": transcriber.model_name(),
                "engine": transcriber.engine_kind().label(),
                "backend": transcriber.engine_kind().backend_label(),
                "vad": transcriber.has_vad(),
                "streaming": transcriber.supports_streaming(),
            });
            respond_json(request, &body.to_string())
        }
        (Method::Get, "/devices") => {
            let devices = audio::input_device_names();
            let body = serde_json::json!({ "devices": devices });
            respond_json(request, &body.to_string())
        }
        (Method::Post, "/transcribe") => {
            let mut body = Vec::new();
            request
                .as_reader()
                .read_to_end(&mut body)
                .context("failed to read request body")?;
            let samples = audio::read_wav_bytes(&body)?;
            let started = std::time::Instant::now();
            let text = transcriber.transcribe(&samples)?;
            let elapsed = started.elapsed().as_secs_f32();
            let resp = serde_json::json!({
                "text": text,
                "elapsed": elapsed,
                "words": text.split_whitespace().count(),
            });
            respond_json(request, &resp.to_string())
        }
        (Method::Post, "/paste") => {
            let mut body = String::new();
            request
                .as_reader()
                .read_to_string(&mut body)
                .context("failed to read request body")?;
            inject::copy_to_clipboard(&body)?;
            respond_json(request, "{\"ok\":true}")
        }
        _ => {
            request.respond(Response::from_string("not found").with_status_code(404))?;
            Ok(())
        }
    }
}

fn respond_html(request: Request, body: &str) -> Result<()> {
    let header = Header::from_bytes("Content-Type", "text/html; charset=utf-8").unwrap();
    request.respond(Response::from_string(body).with_header(header))?;
    Ok(())
}

fn respond_json(request: Request, body: &str) -> Result<()> {
    let header = Header::from_bytes("Content-Type", "application/json").unwrap();
    request.respond(Response::from_string(body).with_header(header))?;
    Ok(())
}
