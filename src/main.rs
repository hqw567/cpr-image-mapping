//! 在两条原生 Images 路由上改写请求，响应与鉴权交给 CPR

mod model;
use model::Rules;
use std::sync::Arc;

use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    call::middleware::MiddlewareHeader,
    client::{
        HttpBody, HttpCall, HttpFrame, HttpRequest, HttpResponse, PluginBuilder, PluginSession,
        SessionConfig,
    },
};

const MANIFEST: &[u8] = include_bytes!("../plugin.json");

fn eligible(method: &str, uri: &str, headers: &[MiddlewareHeader]) -> bool {
    let path = uri.split('?').next().unwrap_or_default();
    method == "POST"
        && matches!(path, "/v1/images/generations" | "/v1/images/edits")
        && !headers.iter().any(|h| {
            h.name.eq_ignore_ascii_case("trailer")
                || (h.name.eq_ignore_ascii_case("content-encoding")
                    && !h.value.eq_ignore_ascii_case(b"identity"))
        })
}

async fn rewrite(request: &mut HttpRequest, rule: &Rules) -> Result<(), PluginFault> {
    if !rule.active() || !eligible(&request.method, &request.uri, &request.headers) {
        return Ok(());
    }
    let mut content_types = request
        .headers
        .iter()
        .filter(|h| h.name.eq_ignore_ascii_case("content-type"));
    let content_type = content_types.next().map(|h| h.value.as_slice());
    if content_types.next().is_some() {
        return Ok(());
    }
    let Some(format) = model::Format::detect(content_type) else {
        return Ok(());
    };
    let mut body = Vec::new();
    while let Some(frame) = request.body.read().await? {
        let HttpFrame::Data(data) = frame else {
            return Err(PluginFault::new(
                ErrorCode::InvalidInput,
                "Unexpected HTTP trailers on Images request",
            ));
        };
        body.try_reserve(data.len()).map_err(|_| {
            PluginFault::new(ErrorCode::Capacity, "Unable to buffer Images request")
        })?;
        body.extend_from_slice(&data);
    }
    if format.rewrite(&mut body, rule) {
        // 正文改写后同步已有长度，不为分块请求新增该头
        for h in &mut request.headers {
            if h.name.eq_ignore_ascii_case("content-length") {
                h.value = body.len().to_string().into_bytes();
            }
        }
    }
    request.body = HttpBody::from_bytes(body);
    Ok(())
}

async fn handle(mut call: HttpCall, rule: Arc<Rules>) -> Result<HttpResponse, PluginFault> {
    rewrite(&mut call.request, &rule).await?;
    call.next.run(call.request).await
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let session = PluginSession::accept(
        tokio::io::stdin(),
        tokio::io::stdout(),
        SessionConfig::default(),
    )
    .await?;
    let rule = Arc::new(Rules::read(&session.handshake().configuration)?);
    let plugin = PluginBuilder::from_json(MANIFEST)?
        .middleware(move |call: HttpCall| handle(call, Arc::clone(&rule)))?
        .build()?;
    session.run(plugin).await?;
    Ok(())
}

#[cfg(test)]
mod tests;
