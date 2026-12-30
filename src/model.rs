//! 定位 Images 顶层模型、尺寸、背景和质量，按字段替换并保留原始图片与其他字节

use memchr::memmem;
use serde::Deserialize;
use serde_json::value::RawValue;
use std::ops::Range;

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Rules {
    mode: Mode,
    source: String,
    target: String,
    size_mode: Policy,
    size_value: String,
    background_mode: Policy,
    background_value: String,
    quality_mode: Policy,
    quality_value: String,
}

#[derive(Deserialize, Default, PartialEq, Eq)]
enum Mode {
    #[default]
    #[serde(rename = "仅参数")]
    Parameters,
    #[serde(rename = "仅映射")]
    Mapping,
    #[serde(rename = "同时处理")]
    Both,
}

#[derive(Deserialize, Default, PartialEq, Eq)]
enum Policy {
    #[default]
    #[serde(rename = "保持原样")]
    Keep,
    #[serde(rename = "默认补齐")]
    Fill,
    #[serde(rename = "强制覆盖")]
    Force,
}

fn resolve_size(value: &str) -> Option<String> {
    let value = value.to_ascii_lowercase().replace('×', "x");
    let dimensions = match value.as_str() {
        "4k" => "3840x2160",
        "2k" | "16:9" => "2048x1152",
        "9:16" => "1152x2048",
        "1:1" => "2048x2048",
        "4:3" => "2048x1536",
        "3:4" => "1536x2048",
        "3:2" => "1536x1024",
        "2:3" => "1024x1536",
        other => other,
    };
    let (w, h) = dimensions.split_once('x')?;
    let w = w.parse::<u32>().ok()?;
    let h = h.parse::<u32>().ok()?;
    if w > 3840
        || h > 3840
        || !w.is_multiple_of(16)
        || !h.is_multiple_of(16)
        || w.max(h) > 3 * w.min(h)
        || !(655_360..=8_294_400).contains(&(w * h))
    {
        return None;
    }
    Some(format!("{w}x{h}"))
}

impl Rules {
    pub fn read(config: &serde_json::Value) -> Result<Self, &'static str> {
        let mut rule: Self = Self::deserialize(config).map_err(|_| "生图映射格式无效")?;
        // 与清单保持一致，替换值可安全写入 JSON 字符串和表单
        if rule.mode != Mode::Parameters && (rule.source.is_empty() || rule.target.is_empty()) {
            return Err("启用映射时必须填写来源和目标模型");
        }
        for name in [&rule.source, &rule.target] {
            if name.is_empty() {
                continue;
            }
            if name.len() > 256
                || !name
                    .as_bytes()
                    .first()
                    .is_some_and(u8::is_ascii_alphanumeric)
                || !name
                    .bytes()
                    .all(|v| v.is_ascii_alphanumeric() || b"._+/@:-".contains(&v))
            {
                return Err("模型 ID 格式无效");
            }
        }
        if rule.mode == Mode::Mapping {
            return Ok(rule);
        }
        if rule.size_mode != Policy::Keep {
            rule.size_value = resolve_size(&rule.size_value).ok_or("无效的生图尺寸或比例")?;
        }
        if rule.background_mode != Policy::Keep
            && !matches!(
                rule.background_value.as_str(),
                "auto" | "opaque" | "transparent"
            )
        {
            return Err("无效的背景参数");
        }
        if rule.quality_mode != Policy::Keep
            && !matches!(
                rule.quality_value.as_str(),
                "auto" | "low" | "medium" | "high" | "xhigh" | "max"
            )
        {
            return Err("无效的质量参数");
        }
        Ok(rule)
    }
    fn mapping_active(&self) -> bool {
        self.mode != Mode::Parameters && self.source != self.target
    }

    fn parameters_active(&self) -> bool {
        self.mode != Mode::Mapping
            && (self.size_mode != Policy::Keep
                || self.background_mode != Policy::Keep
                || self.quality_mode != Policy::Keep)
    }

    pub fn active(&self) -> bool {
        self.mapping_active() || self.parameters_active()
    }
}

pub enum Format {
    Json,
    Form(String),
}

impl Format {
    pub fn detect(header: Option<&[u8]>) -> Option<Self> {
        let Some(bytes) = header else {
            return Some(Self::Json);
        };
        let content_type = std::str::from_utf8(bytes)
            .ok()?
            .parse::<mime::Mime>()
            .ok()?;
        match content_type.essence_str() {
            "multipart/form-data" => {
                let b = content_type.get_param(mime::BOUNDARY)?.as_str();
                (!b.is_empty() && b.len() <= 70).then(|| Self::Form(b.to_owned()))
            }
            "application/json" | "text/plain" | "application/octet-stream" => Some(Self::Json),
            _ if content_type.suffix() == Some(mime::JSON) => Some(Self::Json),
            _ => None,
        }
    }

    pub fn rewrite(&self, bytes: &mut Vec<u8>, rule: &Rules) -> bool {
        if !rule.active() {
            return false;
        }
        let fields = match self {
            Self::Json => json_fields(bytes),
            Self::Form(boundary) => form_fields(bytes, boundary),
        };
        let Some(fields) = fields else { return false };
        // 先判断一次原始模型，参数和映射共用同一范围。
        let original = if let Some(span) = &fields.model {
            let raw = &bytes[span.clone()];
            if raw.len() > 256 * 6 + 2 {
                return false;
            }
            let name = match self {
                Self::Json => serde_json::from_slice::<String>(raw).ok(),
                Self::Form(_) => std::str::from_utf8(raw).ok().map(str::to_owned),
            };
            let Some(name) = name else { return false };
            Some(name)
        } else {
            None
        };
        if !rule.source.is_empty() && original.as_ref() != Some(&rule.source) {
            return false;
        }

        let mut edits = Vec::with_capacity(4);
        if rule.mapping_active()
            && let Some(span) = fields.model
        {
            edits.push((span, self.encode(&rule.target)));
        }
        if rule.parameters_active() {
            let choices = [
                ("size", &rule.size_mode, &rule.size_value, fields.size),
                (
                    "background",
                    &rule.background_mode,
                    &rule.background_value,
                    fields.background,
                ),
                (
                    "quality",
                    &rule.quality_mode,
                    &rule.quality_value,
                    fields.quality,
                ),
            ];
            let mut extra = String::new();
            for (key, mode, value, span) in choices {
                if *mode == Policy::Keep {
                    continue;
                }
                if let Some(span) = span {
                    let raw = &bytes[span.clone()];
                    if *mode == Policy::Fill && !self.missing_or_auto(raw) {
                        continue;
                    }
                    let replacement = self.encode(value);
                    if replacement.as_bytes() != raw {
                        edits.push((span, replacement));
                    }
                } else {
                    match self {
                        Self::Json => {
                            if !extra.is_empty() || fields.needs_comma {
                                extra.push(',');
                            }
                            extra.push_str(&format!(r#""{key}":"{value}""#));
                        }
                        Self::Form(boundary) => {
                            extra.push_str(&format!("\r\n--{boundary}\r\n"));
                            extra.push_str(&format!(
                                "Content-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}"
                            ));
                        }
                    }
                }
            }
            if !extra.is_empty() {
                // 无模型表单的末项可能为空，先在同一位置插入新字段，再填原末项。
                let at = fields.insert_at;
                edits.insert(0, (at..at, extra));
            }
        }
        if edits.is_empty() {
            return false;
        }
        // 仅按原文范围替换，逆序写入避免大小变化使偏移失效
        edits.sort_by_key(|(span, _)| std::cmp::Reverse(span.start));
        for (span, replacement) in edits {
            bytes.splice(span, replacement.bytes());
        }
        true
    }

    fn encode(&self, value: &str) -> String {
        match self {
            Self::Json => format!(r#""{value}""#),
            Self::Form(_) => value.to_owned(),
        }
    }

    fn missing_or_auto(&self, raw: &[u8]) -> bool {
        match self {
            Self::Json => {
                raw == b"null"
                    || (raw.len() <= 26
                        && serde_json::from_slice::<String>(raw)
                            .is_ok_and(|v| v.is_empty() || v == "auto"))
            }
            Self::Form(_) => raw.is_empty() || raw == b"auto",
        }
    }
}

struct Fields {
    model: Option<Range<usize>>,
    insert_at: usize,
    needs_comma: bool,
    size: Option<Range<usize>>,
    background: Option<Range<usize>>,
    quality: Option<Range<usize>>,
}

#[derive(Deserialize)]
struct Request<'a> {
    #[serde(borrow, default, deserialize_with = "raw_field")]
    model: Option<&'a RawValue>,
    #[serde(borrow, default, deserialize_with = "raw_field")]
    size: Option<&'a RawValue>,
    #[serde(borrow, default, deserialize_with = "raw_field")]
    background: Option<&'a RawValue>,
    #[serde(borrow, default, deserialize_with = "raw_field")]
    quality: Option<&'a RawValue>,
}

// 保留显式 null 的位置，避免插入同名字段
fn raw_field<'de: 'a, 'a, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<&'a RawValue>, D::Error> {
    let value: &'a RawValue = Deserialize::deserialize(d)?;
    Ok(Some(value))
}

fn json_fields(body: &[u8]) -> Option<Fields> {
    if body.iter().find(|v| !v.is_ascii_whitespace()) != Some(&b'{') {
        return None;
    }
    let parsed = serde_json::from_slice::<Request<'_>>(body).ok()?;
    // RawValue 直接借用原请求切片，重复的受管字段由 serde 拒绝
    let span = |v: &RawValue| {
        let start = v.get().as_ptr() as usize - body.as_ptr() as usize;
        start..start + v.get().len()
    };
    let model = parsed.model.map(span);
    // 没有 model 时在对象末尾追加，不给空对象加前置逗号。
    let insert_at = match &model {
        Some(range) => range.end,
        None => body.iter().rposition(|v| *v == b'}')?,
    };
    Some(Fields {
        needs_comma: model.is_some()
            || body[..insert_at]
                .iter()
                .any(|v| !v.is_ascii_whitespace() && *v != b'{'),
        insert_at,
        model,
        size: parsed.size.map(span),
        background: parsed.background.map(span),
        quality: parsed.quality.map(span),
    })
}

fn form_fields(body: &[u8], boundary: &str) -> Option<Fields> {
    let first = format!("--{boundary}");
    let rest = format!("\r\n{first}");
    let separator = memmem::Finder::new(rest.as_bytes());
    if !body.starts_with(first.as_bytes()) {
        return None;
    }
    let mut pos = first.len();
    let mut matched: Option<Range<usize>> = None;
    let (mut size, mut background, mut quality) = (None, None, None);
    loop {
        let tail = body.get(pos..)?;
        if tail.starts_with(b"--") {
            return Some(Fields {
                insert_at: matched
                    .as_ref()
                    .map_or(pos.checked_sub(rest.len())?, |span| span.end),
                needs_comma: false,
                model: matched,
                size,
                background,
                quality,
            });
        }
        let header = tail.strip_prefix(b"\r\n")?;
        let mut storage = [httparse::EMPTY_HEADER; 64];
        let httparse::Status::Complete((count, headers)) =
            httparse::parse_headers(header, &mut storage).ok()?
        else {
            return None;
        };
        let start = pos + 2 + count;
        let mut scan = start;
        // 图片中可能包含边界前缀，只在完整的分隔行停下
        let end = loop {
            let hit = scan + separator.find(&body[scan..])?;
            let suffix = &body[hit + rest.len()..];
            if suffix.starts_with(b"\r\n") || suffix.starts_with(b"--") {
                break hit;
            }
            scan = hit + 2;
        };
        let mut dispositions = headers
            .iter()
            .filter(|h| h.name.eq_ignore_ascii_case("content-disposition"));
        let disp = std::str::from_utf8(dispositions.next()?.value).ok()?;
        if dispositions.next().is_some() {
            return None;
        }
        // 用 MIME 参数解析处理带引号的 name 和文件名中的分号
        let decl = format!("application/{disp}").parse::<mime::Mime>().ok()?;
        if decl.essence_str() != "application/form-data" {
            return None;
        }
        let mut names = decl.params().filter(|(k, _)| *k == "name");
        let name = names.next()?.1;
        if names.next().is_some() {
            return None;
        }
        let slot = match name.as_str() {
            "model" => Some(&mut matched),
            "size" => Some(&mut size),
            "background" => Some(&mut background),
            "quality" => Some(&mut quality),
            _ => None,
        };
        if let Some(slot) = slot {
            if slot.is_some() || decl.get_param("filename").is_some() {
                return None;
            }
            *slot = Some(start..end);
        }
        pos = end + rest.len();
    }
}
